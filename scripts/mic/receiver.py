#!/usr/bin/env python3
"""BLE microphone receiver for AI Passport (ESP32-C3).

Connects to the "Passport Mic" GATT service, decodes 16 kHz IMA-ADPCM
frames, resamples to 48 kHz and writes stereo audio to a virtual output
device (BlackHole 2ch) so any Mac app can pick the Passport up as a
system microphone.

The device streams nothing until you press OK on it (arming) while the
receiver is subscribed. Disconnects and mutes clear all buffered audio;
missing frames are concealed with silence so drops stay short.

Usage:
    receiver.py                     scan for "Passport Mic", stream to BlackHole 2ch
    receiver.py --list              list BLE and audio devices, then exit
    receiver.py --device ADDR       connect to a specific BLE address
    receiver.py --output NAME       target a different audio device
    receiver.py --mute              ask a connected device to stop streaming
"""
from __future__ import annotations

import argparse
import asyncio
import struct
import subprocess
import sys
import threading
import time
from collections import deque

import numpy as np
import sounddevice as sd
from bleak import BleakClient, BleakScanner
from bleak.backends.device import BLEDevice

SERVICE_UUID = "8c1f0001-2a0c-4d9a-bc7f-a1b2c3d4e5f0"
AUDIO_UUID = "8c1f0002-2a0c-4d9a-bc7f-a1b2c3d4e5f0"
CONTROL_UUID = "8c1f0003-2a0c-4d9a-bc7f-a1b2c3d4e5f0"
STATUS_UUID = "8c1f0004-2a0c-4d9a-bc7f-a1b2c3d4e5f0"
DEVICE_NAME = "Passport Mic"

SAMPLES_PER_BLOCK = 320  # 20 ms at 16 kHz
FRAME_BYTES = 166  # seq(2) + first(2) + index(1) + reserved(1) + 160 nibble bytes
IN_RATE = 16_000
OUT_RATE = 48_000
RATIO = OUT_RATE // IN_RATE
# Bounded jitter buffer: 25 blocks = 500 ms; overflow discards the oldest.
JITTER_BLOCKS = 25
STALE_AFTER_S = 0.3  # silence the output when the stream pauses

STEP_TABLE = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41,
    45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190,
    209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724,
    796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132,
    7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350,
    22385, 24623, 27086, 29794, 32767,
]
INDEX_TABLE = [-1, -1, -1, -1, 2, 4, 6, 8] * 2


def decode_block(block: bytes) -> np.ndarray:
    """Decode one 164-byte ADPCM block into 320 int16 samples.

    Mirrors firmware/crates/passport-core/src/adpcm.rs; every block
    restarts from the lossless first sample, so drops stay isolated.
    """
    first = struct.unpack_from("<h", block, 0)[0]
    predictor = int(first)
    index = 0
    out = np.empty(SAMPLES_PER_BLOCK, dtype=np.int16)
    out[0] = first
    k = 1
    for slot in memoryview(block)[4:]:
        for code in (slot & 0x0F, slot >> 4):
            step = STEP_TABLE[index]
            adjust = step >> 3
            if code & 4:
                adjust += step
            if code & 2:
                adjust += step >> 1
            if code & 1:
                adjust += step >> 2
            predictor = max(-32768, min(32767, predictor - adjust if code & 8 else predictor + adjust))
            index = max(0, min(88, index + INDEX_TABLE[code]))
            if k < SAMPLES_PER_BLOCK:
                out[k] = predictor
                k += 1
    return out


def resample_block(samples: np.ndarray, prev: int) -> np.ndarray:
    """16 kHz -> 48 kHz with lagging linear interpolation.

    Each input sample s_i emits three outputs: 1/3 and 2/3 of the way from
    the previous sample (s_{i-1}, or `prev` for the first) toward s_i, then
    s_i itself. The block therefore ends on its own last sample and the
    next block starts interpolating away from it, so the phase stays
    continuous across blocks with no 20 ms jump. The caller resets `prev`
    after gaps.
    """
    base = np.empty(SAMPLES_PER_BLOCK + 1, dtype=np.int32)
    base[0] = prev
    base[1:] = samples
    a = base[:-1]
    delta = base[1:] - a
    out = np.empty(SAMPLES_PER_BLOCK * RATIO, dtype=np.int16)
    # (2*delta)//3 keeps the rounding centered; clip guards the ±1 LSB
    # overshoot at the int16 rails before the narrowing cast.
    out[0::3] = np.clip(a + delta // 3, -32768, 32767)
    out[1::3] = np.clip(a + (2 * delta) // 3, -32768, 32767)
    out[2::3] = samples
    return out


class AudioBridge:
    """Bounded queue between the BLE thread and the PortAudio callback."""

    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.blocks: deque[np.ndarray] = deque(maxlen=JITTER_BLOCKS)
        self.underruns = 0
        self.dropped_by_overflow = 0

    def push(self, stereo: np.ndarray) -> None:
        with self.lock:
            if len(self.blocks) == JITTER_BLOCKS:
                self.dropped_by_overflow += 1
            self.blocks.append(stereo)

    def clear(self) -> None:
        with self.lock:
            self.blocks.clear()

    def fill(self, outdata: np.ndarray) -> None:
        want = outdata.shape[0]
        with self.lock:
            have = sum(b.shape[0] for b in self.blocks)
            if have < want:
                self.underruns += 1
                outdata[:] = 0
                # No fresh packets: drop stale audio so a mute is silent.
                self.blocks.clear()
                return
            taken = 0
            pieces: list[np.ndarray] = []
            while taken < want:
                piece = self.blocks.popleft()
                pieces.append(piece)
                taken += piece.shape[0]
            remainder = taken - want
            if remainder:
                last = pieces[-1]
                self.blocks.appendleft(last[-remainder:])
                pieces[-1] = last[:-remainder]
        flat = np.concatenate(pieces)
        outdata[:] = flat[:want]


def find_output_device(name_substr: str) -> int:
    for idx, dev in enumerate(sd.query_devices()):
        if name_substr.lower() in dev["name"].lower() and dev["max_output_channels"] >= 2:
            return idx
    raise SystemExit(f"no audio output device matching {name_substr!r} -- try --list")


def warn_conflicting_service() -> None:
    try:
        out = subprocess.run(
            ["launchctl", "list"], capture_output=True, text=True, timeout=3
        ).stdout
        if "esp32c3.microphone" in out:
            print(
                "warning: local.esp32c3.microphone (Wi-Fi mic) is running and may\n"
                "also write to BlackHole; stop it yourself if audio is garbled.",
                file=sys.stderr,
            )
    except Exception:
        pass


async def scan_and_pick(address: str | None) -> BLEDevice | str:
    if address:
        return address
    print(f"scanning for {DEVICE_NAME} ...")

    def matches(d, ad) -> bool:
        # Bleak 3.x: advertised UUIDs live on the advertisement data.
        service_uuids = list(ad.service_uuids) if ad is not None else []
        local_name = ad.local_name if ad is not None else None
        return SERVICE_UUID in service_uuids or local_name == DEVICE_NAME

    device = await BleakScanner.find_device_by_filter(matches, timeout=20.0)
    if device is None:
        raise SystemExit("no Passport Mic found -- is it advertising?")
    return device


class Receiver:
    def __init__(self, output_name: str, mute_only: bool) -> None:
        self.bridge = AudioBridge()
        # --mute only writes the control characteristic: no audio device.
        self.output_idx = None if mute_only else find_output_device(output_name)
        self.mute_only = mute_only
        self.last_seq: int | None = None
        self.tail: int | None = None
        self.concealed = 0
        self.received = 0
        self.peak = 0
        self.last_packet = 0.0
        self.stream = None
        self.stale_cleared = False

    def on_packet(self, _handle: int, data: bytearray) -> None:
        if len(data) != FRAME_BYTES:
            print(f"ignoring {len(data)}-byte packet", file=sys.stderr)
            return
        seq = struct.unpack_from("<H", data, 0)[0]
        now = time.monotonic()
        if self.last_seq is not None:
            delta = (seq - self.last_seq) & 0xFFFF
            if delta == 0 or delta > 0x8000:
                # Duplicate or reordered straggler: drop instead of
                # misreading it as a 65535-frame gap.
                return
            gap = delta - 1
            if gap:
                # Bounded concealment: push separate 960-sample blocks so the
                # 25-element buffer stays a true 500 ms bound; a longer jump
                # restarts the interpolation phase instead of dumping one
                # oversized silence array.
                for _ in range(min(gap, 5)):
                    silence = np.zeros((SAMPLES_PER_BLOCK * RATIO, 2), np.int16)
                    self.bridge.push(silence)
                self.concealed += min(gap, 5)
                # The concealed break leaves prev non-adjacent: reset phase.
                self.tail = None
        self.stale_cleared = False
        mono = decode_block(bytes(data[2:]))
        self.peak = max(self.peak, int(mono.max()), -int(mono.min()))
        prev = self.tail if self.tail is not None else int(mono[0])
        up = resample_block(mono, prev)
        self.tail = int(mono[-1])
        stereo = np.repeat(up[:, None], 2, axis=1)
        self.bridge.push(stereo)
        self.received += 1
        self.last_packet = now
        self.last_seq = seq

    def audio_callback(self, outdata, frames, _time, status) -> None:
        if status:
            print(status, file=sys.stderr)
        self.bridge.fill(outdata)

    async def run(self, device) -> None:
        async with BleakClient(device) as client:
            address = client.address
            print(f"connected to {DEVICE_NAME} at {address}")
            if self.mute_only:
                await client.write_gatt_char(CONTROL_UUID, b"\x00", response=True)
                print("requested stop; audio will not resume without OK on the device")
                return
            await client.start_notify(AUDIO_UUID, self.on_packet)
            print(
                "subscribed; press OK on the device to go on air "
                "(UP/DOWN change backlight; OK again mutes)"
            )
            self.stream = sd.OutputStream(
                device=self.output_idx,
                samplerate=OUT_RATE,
                channels=2,
                dtype="int16",
                blocksize=480,
                callback=self.audio_callback,
            )
            with self.stream:
                last_report = 0.0
                while client.is_connected:
                    await asyncio.sleep(0.1)
                    now = time.monotonic()
                    # Pause or mute on the device side: shed stale audio,
                    # sequence and phase so a restart begins clean.
                    if (
                        self.received
                        and not self.stale_cleared
                        and now - self.last_packet > STALE_AFTER_S
                    ):
                        self.bridge.clear()
                        self.last_seq = None
                        self.tail = None
                        self.stale_cleared = True
                    if now - last_report < 2.0:
                        continue
                    last_report = now
                    # Report local delivery without competing with the audio
                    # notifications for ATT buffers or blocking on a status read.
                    print(
                        f"frames={self.received} seq={self.last_seq} peak={self.peak} "
                        f"concealed={self.concealed} overflow={self.bridge.dropped_by_overflow} "
                        f"underruns={self.bridge.underruns}"
                    )
                    self.peak = 0
            print("device disconnected; exiting")


async def async_main(args) -> None:
    if args.list:
        await list_devices()
        return
    if not args.mute:
        warn_conflicting_service()
    picked = await scan_and_pick(args.device)
    receiver = Receiver(args.output, mute_only=args.mute)
    await receiver.run(picked)


async def list_devices() -> None:
    print("BLE devices (5 s scan):")
    devices = await BleakScanner.discover(timeout=5.0)
    for d in sorted(devices, key=lambda d: d.name or ""):
        marker = " <- Passport Mic" if d.name == DEVICE_NAME else ""
        print(f"  {d.address}  {d.name!r}{marker}")
    print("\nAudio output devices:")
    for idx, dev in enumerate(sd.query_devices()):
        if dev["max_output_channels"] >= 2:
            print(f"  [{idx}] {dev['name']} ({dev['max_output_channels']}ch)")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--list", action="store_true", help="list devices and exit")
    parser.add_argument("--device", help="BLE address to connect to")
    parser.add_argument("--output", default="BlackHole 2ch", help="audio output device name")
    parser.add_argument("--mute", action="store_true", help="write stop to the control char")
    args = parser.parse_args()

    try:
        asyncio.run(async_main(args))
    except KeyboardInterrupt:
        print("\nstopped by user")


if __name__ == "__main__":
    main()

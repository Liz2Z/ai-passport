"""Read and update AI Passport air-mouse tuning parameters over BLE."""
from __future__ import annotations

from dataclasses import dataclass, replace
import json
import struct

from bleak import BleakClient

from .receiver import CONTROL_UUID, STATUS_UUID, scan_and_pick

CONTROL_SET_MOUSE_CONFIG = b"\x01"
STATUS_HEADER_BYTES = 8
CONFIG_STRUCT = struct.Struct("<BB7H")
CONFIG_VERSION = 1
FLAG_INVERT_X = 1 << 0
FLAG_INVERT_Y = 1 << 1


@dataclass(frozen=True)
class MouseConfig:
    min_gain: float = 12.0
    max_gain: float = 30.0
    dead_zone: float = 0.65
    accel_low: float = 10.0
    accel_high: float = 80.0
    smooth_slow_ms: int = 30
    smooth_fast_ms: int = 4
    invert_x: bool = False
    invert_y: bool = False

    def to_bytes(self) -> bytes:
        min_g = round(self.min_gain * 10)
        max_g = round(self.max_gain * 10)
        dz = round(self.dead_zone * 100)
        al = round(self.accel_low * 10)
        ah = round(self.accel_high * 10)
        ts = int(self.smooth_slow_ms)
        tf = int(self.smooth_fast_ms)
        if not (10 <= min_g <= 1000):
            raise ValueError("min_gain must be within 1.0..100.0 px/deg")
        if not (min_g <= max_g <= 1500):
            raise ValueError("max_gain must be >= min_gain and <= 150.0 px/deg")
        if not (0 <= dz <= 1000):
            raise ValueError("dead_zone must be within 0.0..10.0 deg/s")
        if not (10 <= al <= 2000):
            raise ValueError("accel_low must be within 1.0..200.0 deg/s")
        if not (al + 10 <= ah <= 4000):
            raise ValueError("accel_high must be >= accel_low + 1.0 and <= 400.0 deg/s")
        if not (0 <= ts <= 200):
            raise ValueError("smooth_slow_ms must be within 0..200 ms")
        if not (0 <= tf <= ts):
            raise ValueError("smooth_fast_ms must be within 0..smooth_slow_ms")
        flags = (FLAG_INVERT_X if self.invert_x else 0) | (FLAG_INVERT_Y if self.invert_y else 0)
        return CONFIG_STRUCT.pack(CONFIG_VERSION, flags, min_g, max_g, dz, al, ah, ts, tf)

    @classmethod
    def from_bytes(cls, raw: bytes | bytearray) -> MouseConfig:
        if len(raw) != CONFIG_STRUCT.size:
            raise RuntimeError(f"unexpected mouse config length: {len(raw)}")
        version, flags, min_g, max_g, dz, al, ah, ts, tf = CONFIG_STRUCT.unpack(raw)
        if version != CONFIG_VERSION:
            raise RuntimeError(f"unsupported mouse config version: {version}")
        return cls(
            min_gain=round(min_g / 10.0, 1),
            max_gain=round(max_g / 10.0, 1),
            dead_zone=round(dz / 100.0, 2),
            accel_low=round(al / 10.0, 1),
            accel_high=round(ah / 10.0, 1),
            smooth_slow_ms=ts,
            smooth_fast_ms=tf,
            invert_x=bool(flags & FLAG_INVERT_X),
            invert_y=bool(flags & FLAG_INVERT_Y),
        )

    def to_dict(self) -> dict[str, object]:
        return {
            "min_gain": self.min_gain,
            "max_gain": self.max_gain,
            "dead_zone": self.dead_zone,
            "accel_low": self.accel_low,
            "accel_high": self.accel_high,
            "smooth_slow_ms": self.smooth_slow_ms,
            "smooth_fast_ms": self.smooth_fast_ms,
            "invert_x": self.invert_x,
            "invert_y": self.invert_y,
        }


PRESETS: dict[str, MouseConfig] = {
    "low": MouseConfig(
        min_gain=8.0,
        max_gain=18.0,
        dead_zone=0.80,
        accel_low=12.0,
        accel_high=95.0,
        smooth_slow_ms=40,
        smooth_fast_ms=6,
    ),
    "medium": MouseConfig(),
    "high": MouseConfig(
        min_gain=18.0,
        max_gain=45.0,
        dead_zone=0.55,
        accel_low=8.0,
        accel_high=75.0,
        smooth_slow_ms=24,
        smooth_fast_ms=3,
    ),
    "ultra": MouseConfig(
        min_gain=26.0,
        max_gain=65.0,
        dead_zone=0.50,
        accel_low=8.0,
        accel_high=70.0,
        smooth_slow_ms=20,
        smooth_fast_ms=2,
    ),
}


def _parse_status_config(raw: bytes | bytearray) -> MouseConfig:
    if len(raw) < STATUS_HEADER_BYTES + CONFIG_STRUCT.size:
        raise RuntimeError(
            "Passport status characteristic does not include mouse config yet; "
            "flash the latest firmware."
        )
    return MouseConfig.from_bytes(raw[STATUS_HEADER_BYTES : STATUS_HEADER_BYTES + CONFIG_STRUCT.size])


async def read_mouse_config(device_uuid: str | None = None) -> MouseConfig:
    picked = await scan_and_pick(device_uuid)
    async with BleakClient(picked) as client:
        raw = await client.read_gatt_char(STATUS_UUID)
        return _parse_status_config(raw)


async def write_mouse_config(cfg: MouseConfig, device_uuid: str | None = None) -> MouseConfig:
    payload = CONTROL_SET_MOUSE_CONFIG + cfg.to_bytes()
    picked = await scan_and_pick(device_uuid)
    async with BleakClient(picked) as client:
        await client.write_gatt_char(CONTROL_UUID, payload, response=True)
        raw = await client.read_gatt_char(STATUS_UUID)
        return _parse_status_config(raw)


def _parse_bool(value: str) -> bool:
    return value == "on"


async def run_cli(args) -> None:
    action = args.mouse_action
    if action == "get":
        cfg = await read_mouse_config(args.device)
        print(json.dumps(cfg.to_dict(), indent=2))
        return
    if action == "reset":
        cfg = await write_mouse_config(MouseConfig(), args.device)
        print(json.dumps(cfg.to_dict(), indent=2))
        return
    if args.preset is not None:
        cfg = PRESETS[args.preset]
    else:
        cfg = await read_mouse_config(args.device)

    updates: dict[str, object] = {}
    if args.scale is not None:
        if args.scale <= 0:
            raise ValueError("scale must be positive")
        updates["min_gain"] = round(min(100.0, max(1.0, cfg.min_gain * args.scale)), 1)
        updates["max_gain"] = round(min(150.0, max(updates["min_gain"], cfg.max_gain * args.scale)), 1)
    if args.min_gain is not None:
        updates["min_gain"] = args.min_gain
    if args.max_gain is not None:
        updates["max_gain"] = args.max_gain
    if args.dead_zone is not None:
        updates["dead_zone"] = args.dead_zone
    if args.accel_low is not None:
        updates["accel_low"] = args.accel_low
    if args.accel_high is not None:
        updates["accel_high"] = args.accel_high
    if args.smooth_slow is not None:
        updates["smooth_slow_ms"] = args.smooth_slow
    if args.smooth_fast is not None:
        updates["smooth_fast_ms"] = args.smooth_fast
    if args.invert_x is not None:
        updates["invert_x"] = _parse_bool(args.invert_x)
    if args.invert_y is not None:
        updates["invert_y"] = _parse_bool(args.invert_y)

    if updates:
        cfg = replace(cfg, **updates)
    saved = await write_mouse_config(cfg, args.device)
    print(json.dumps(saved.to_dict(), indent=2))

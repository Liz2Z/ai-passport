"""Validate this board's merged espflash image. Never accesses serial ports."""
import argparse
import hashlib
import json
import struct
from pathlib import Path

FLASH = 8 * 1024 * 1024
APP = 0x10000
TABLE = 0x8000


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def component(data):
    require(len(data) >= 24 and data[0] == 0xE9, "invalid ESP image header")
    require(data[12:14] == b"\x05\x00", "expected ESP32-C3")
    require(data[3] >> 4 == 3, "expected 8 MiB flash")
    require(data[23] == 1 and 1 <= data[1] <= 16, "invalid digest flag or segment count")
    pos, checksum = 24, 0xEF
    for _ in range(data[1]):
        require(pos + 8 <= len(data), "missing segment header")
        size = struct.unpack_from("<I", data, pos + 4)[0]
        pos += 8
        require(pos + size <= len(data), "truncated segment")
        for value in data[pos:pos + size]:
            checksum ^= value
        pos += size
    end = (pos + 16) & ~15
    require(end + 32 <= len(data), "truncated digest")
    require(data[end - 1] == checksum, "bad image checksum")
    require(hashlib.sha256(data[:end]).digest() == data[end:end + 32], "bad image digest")
    return end + 32


def verify(data):
    require(APP < len(data) <= FLASH, "unexpected image size")
    boot = component(data[:TABLE])
    table = data[TABLE:TABLE + 128]
    expected = [(1, 2, 0x9000, 0x6000, b"nvs"), (1, 1, 0xF000, 4096, b"phy_init"),
                (0, 0, APP, FLASH - APP, b"factory")]
    for i, entry in enumerate(expected):
        kind, sub, offset, size, name, flags = struct.unpack_from("<BBII16sI", table, 32*i+2)
        require(table[32*i:32*i+2] == b"\xaa\x50" and flags == 0 and
                (kind, sub, offset, size, name.rstrip(b"\0")) == entry, "partition layout mismatch")
    require(table[96:112] == b"\xeb\xeb" + b"\xff"*14 and
            hashlib.md5(table[:96], usedforsecurity=False).digest() == table[112:], "bad partition checksum")
    app = component(data[APP:])
    require(APP + app == len(data), "unexpected bytes after app")
    require(data[APP+32:APP+36] == bytes.fromhex("3254cdab"), "missing ESP app descriptor")
    return dict(chip="esp32c3", flash_bytes=FLASH, boot_bytes=boot, app_bytes=app,
                version=data[APP+48:APP+80].split(b"\0")[0].decode("ascii"),
                sha256=hashlib.sha256(data).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    args = parser.parse_args()
    try:
        report = json.dumps(verify(args.image.read_bytes()), indent=2)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    args.image.with_suffix(".json").write_text(report + "\n", encoding="utf8")
    print(report)

"""Reuse a Mac HID connection for audio instead of waiting for advertising.

Bleak 3.1.0 scans when given a UUID string. Pass a BLEDevice with the peripheral
and central-manager delegate instead. Keep the documented version pinned: this
adapter is the only place coupled to Bleak's backend.
"""
import asyncio

from CoreBluetooth import CBUUID
from Foundation import NSUUID
from bleak.backends.device import BLEDevice
from bleak.backends.corebluetooth.CentralManagerDelegate import CentralManagerDelegate


async def connected_passports(service_uuid: str, address: str | None = None) -> list[BLEDevice]:
    delegate = CentralManagerDelegate()
    try:
        await asyncio.wait_for(delegate.wait_until_ready(), timeout=60)
    except TimeoutError:
        raise RuntimeError(
            "Waiting for Mac Bluetooth authorization timed out; allow Python/T3 Code "
            "in System Settings > Privacy & Security > Bluetooth, then retry"
        ) from None
    manager = delegate.central_manager
    if address:
        identifier = NSUUID.alloc().initWithUUIDString_(address)
        peripherals = manager.retrievePeripheralsWithIdentifiers_([identifier]) if identifier else []
    else:
        peripherals = manager.retrieveConnectedPeripheralsWithServices_(
            [CBUUID.UUIDWithString_(service_uuid)]
        )
    return [
        BLEDevice(str(p.identifier().UUIDString()), str(p.name() or "Passport Mic"), (p, delegate))
        for p in peripherals
    ]

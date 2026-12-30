//! Standard HID over GATT keyboard; no shortcut execution happens on the device.
use trouble_host::prelude::*;

/// HOGP hosts read PnP ID before publishing the keyboard to the OS.
/// 0xffff is the unassigned development identity, not a commercial vendor ID.
#[gatt_service(uuid = "180a")]
pub struct DeviceInformationService {
    #[characteristic(uuid = "2a29", read, value = *b"AI Passport")]
    manufacturer: [u8; 11],
    #[characteristic(uuid = "2a50", read, value = [1, 0xff, 0xff, 1, 0, 0, 2])]
    pnp_id: [u8; 7],
}

// Boot-compatible keyboard: modifiers, reserved byte and six usage codes.
const KEYBOARD_REPORT_MAP: [u8; 63] = [
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00, 0x25, 0x01,
    0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x95, 0x05, 0x75, 0x01,
    0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x91, 0x02, 0x95, 0x01, 0x75, 0x03, 0x91, 0x01, 0x95, 0x06,
    0x75, 0x08, 0x15, 0x00, 0x25, 0x73, 0x05, 0x07, 0x19, 0x00, 0x29, 0x73, 0x81, 0x00, 0xc0,
];

#[gatt_service(uuid = "1812")]
pub struct KeyboardService {
    #[characteristic(uuid = "2a4a", read, value = [0x11, 0x01, 0x00, 0x02])]
    info: [u8; 4],
    #[characteristic(uuid = "2a4b", read, value = KEYBOARD_REPORT_MAP)]
    report_map: [u8; 63],
    #[characteristic(uuid = "2a4c", write_without_response, value = 0)]
    pub control: u8,
    #[characteristic(uuid = "2a4d", read, notify, value = [0; 8])]
    #[descriptor(uuid = "2908", read, value = [0x00, 0x01])]
    pub input: [u8; 8],
    #[characteristic(uuid = "2a4d", read, write, write_without_response, value = [0; 1])]
    #[descriptor(uuid = "2908", read, value = [0x00, 0x02])]
    output: [u8; 1],
    #[characteristic(uuid = "2a4e", read, write_without_response, value = 1)]
    pub protocol: u8,
    #[characteristic(uuid = "2a22", read, notify, value = [0; 8])]
    pub boot_input: [u8; 8],
    #[characteristic(uuid = "2a32", read, write, write_without_response, value = [0; 1])]
    boot_output: [u8; 1],
}

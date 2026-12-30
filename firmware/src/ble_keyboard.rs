//! Composite HID over GATT keyboard and relative mouse.
use trouble_host::prelude::*;

/// HOGP hosts read PnP ID before publishing the keyboard to the OS.
/// 0xffff is the unassigned development identity, not a commercial vendor ID.
#[gatt_service(uuid = "180a")]
pub struct DeviceInformationService {
    #[characteristic(uuid = "2a29", read, value = *b"AI Passport")]
    manufacturer: [u8; 11],
    #[characteristic(uuid = "2a50", read, value = [1, 0xff, 0xff, 1, 0, 1, 2])]
    pnp_id: [u8; 7],
}

// Report 1: keyboard modifiers, reserved byte and six usage codes.
// Report 2: three mouse buttons and signed relative X/Y (-127..127).
// HOGP report IDs live in the 0x2908 descriptors, not notification payloads.
const HID_REPORT_MAP: [u8; 117] = [
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x85, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00,
    0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x95, 0x05,
    0x75, 0x01, 0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x91, 0x02, 0x95, 0x01, 0x75, 0x03, 0x91, 0x01,
    0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x25, 0x73, 0x05, 0x07, 0x19, 0x00, 0x29, 0x73, 0x81, 0x00,
    0xc0, 0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x85, 0x02, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19,
    0x01, 0x29, 0x03, 0x15, 0x00, 0x25, 0x01, 0x95, 0x03, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75,
    0x05, 0x81, 0x01, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x81, 0x25, 0x7f, 0x75, 0x08, 0x95,
    0x02, 0x81, 0x06, 0xc0, 0xc0,
];

#[gatt_service(uuid = "1812")]
pub struct KeyboardService {
    #[characteristic(uuid = "2a4a", read, value = [0x11, 0x01, 0x00, 0x02])]
    info: [u8; 4],
    #[characteristic(uuid = "2a4b", read, value = HID_REPORT_MAP)]
    report_map: [u8; 117],
    #[characteristic(uuid = "2a4c", write_without_response, value = 0)]
    pub control: u8,
    #[characteristic(uuid = "2a4d", read, notify, value = [0; 8])]
    #[descriptor(uuid = "2908", read, value = [0x01, 0x01])]
    pub input: [u8; 8],
    #[characteristic(uuid = "2a4d", read, write, write_without_response, value = [0; 1])]
    #[descriptor(uuid = "2908", read, value = [0x01, 0x02])]
    output: [u8; 1],
    #[characteristic(uuid = "2a4e", read, write_without_response, value = 1)]
    pub protocol: u8,
    #[characteristic(uuid = "2a22", read, notify, value = [0; 8])]
    pub boot_input: [u8; 8],
    #[characteristic(uuid = "2a32", read, write, write_without_response, value = [0; 1])]
    boot_output: [u8; 1],
    #[characteristic(uuid = "2a4d", read, notify, value = [0; 3])]
    #[descriptor(uuid = "2908", read, value = [0x02, 0x01])]
    pub mouse_input: [u8; 3],
}

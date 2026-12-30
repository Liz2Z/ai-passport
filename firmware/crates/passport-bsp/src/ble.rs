//! On-chip BLE controller bring-up, driver level.
//!
//! Product GATT tables, naming, and session policy live in the application
//! layer (`firmware/src`); this module only binds the C3 radio controller
//! after `esp_radio::init()` and provides a board-level identity.
use esp_hal::{peripherals::BT, rng::Rng};

pub use esp_storage::FlashStorage;

/// Stable per-board static identity, so a host can reconnect after reboot.
pub fn identity_address() -> [u8; 6] {
    let mut address = esp_hal::efuse::Efuse::mac_address();
    address.reverse();
    address[5] |= 0xC0;
    address
}

/// HCI connector to the on-chip BLE controller.
pub type Connector<'d> = esp_radio::ble::controller::BleConnector<'d>;

/// Bind the controller hardware. Call after `esp_radio::init()` and hand the
/// connector to the host stack in the application layer.
pub fn connector<'d>(
    device: BT<'static>,
    radio: &'d esp_radio::Controller<'d>,
    config: esp_radio::ble::Config,
) -> Connector<'d> {
    esp_radio::ble::controller::BleConnector::new(radio, device, config)
        .expect("ble controller init")
}

/// Random static address: the top two bits are 11 per spec, the rest are
/// fresh per boot so devices do not share a hard-coded identity.
pub fn random_static_address() -> [u8; 6] {
    let rng = Rng::new();
    let mut address = [0u8; 6];
    for (i, slot) in address.iter_mut().enumerate() {
        *slot = (rng.random() >> ((i % 4) * 8)) as u8;
    }
    address[5] = (address[5] & 0x3F) | 0xC0;
    address
}

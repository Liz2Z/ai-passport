//! One Mac's bond in the existing ESP-IDF-compatible NVS partition.
//! Never log bond material. NVS writes preserve other namespaces.
extern crate alloc;
use alloc::vec::Vec;
use esp_nvs::{Key, Nvs, error::Error};
use passport_bsp::ble::FlashStorage;
use trouble_host::{
    BondInformation, Identity, IdentityResolvingKey, LongTermKey, connection::SecurityLevel,
};

const NAMESPACE: Key = Key::from_array(b"passport_hid");
const BOND: Key = Key::from_array(b"bond");
const MOUSE_CONFIG: Key = Key::from_array(b"mouse_cfg");
const UI_CONFIG: Key = Key::from_array(b"ui_cfg");

pub struct BondStore(Nvs<FlashStorage<'static>>);

impl BondStore {
    pub fn new(flash: FlashStorage<'static>) -> Result<Self, Error> {
        // firmware/partitions.csv: nvs @ 0x9000, 24 KiB. No layout change.
        Nvs::new(0x9000, 0x6000, flash).map(Self)
    }

    pub fn load(&mut self) -> Result<Option<(BondInformation, u8)>, Error> {
        let bytes: Vec<u8> = match self.0.get(&NAMESPACE, &BOND) {
            Ok(bytes) => bytes,
            Err(Error::NamespaceNotFound | Error::KeyNotFound) => return Ok(None),
            Err(e) => return Err(e),
        };
        if bytes.len() != 42 || bytes[0] != 1 || bytes[24] > 1 || bytes[41] > 7 {
            return Err(Error::CorruptedData);
        }
        let security_level = match bytes[1] {
            1 => SecurityLevel::Encrypted,
            2 => SecurityLevel::EncryptedAuthenticated,
            _ => return Err(Error::CorruptedData),
        };
        let identity = Identity {
            bd_addr: trouble_host::prelude::BdAddr::new(bytes[18..24].try_into().unwrap()),
            irk: if bytes[24] == 1 {
                Some(IdentityResolvingKey(u128::from_le_bytes(
                    bytes[25..41].try_into().unwrap(),
                )))
            } else {
                None
            },
        };
        Ok(Some((
            BondInformation::new(
                identity,
                LongTermKey(u128::from_le_bytes(bytes[2..18].try_into().unwrap())),
                security_level,
                true,
            ),
            bytes[41],
        )))
    }

    pub fn save(&mut self, bond: &BondInformation, notifications: u8) -> Result<(), Error> {
        let mut bytes = [0u8; 42];
        bytes[0] = 1; // storage format version
        bytes[1] = match bond.security_level {
            SecurityLevel::Encrypted => 1,
            SecurityLevel::EncryptedAuthenticated => 2,
            _ => return Err(Error::CorruptedData),
        };
        bytes[2..18].copy_from_slice(&bond.ltk.0.to_le_bytes());
        bytes[18..24].copy_from_slice(bond.identity.bd_addr.raw());
        if let Some(irk) = bond.identity.irk {
            bytes[24] = 1;
            bytes[25..41].copy_from_slice(&irk.0.to_le_bytes());
        }
        // Only HID CCCDs persist (keyboard, boot keyboard, mouse). Microphone never resumes
        // from storage; the receiver and a new OK press are always required.
        bytes[41] = notifications & 7;
        self.0.set(&NAMESPACE, &BOND, bytes.as_slice())
    }

    pub fn load_mouse_config(&mut self) -> Result<Option<[u8; 16]>, Error> {
        let bytes: Vec<u8> = match self.0.get(&NAMESPACE, &MOUSE_CONFIG) {
            Ok(bytes) => bytes,
            Err(Error::NamespaceNotFound | Error::KeyNotFound) => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(bytes.as_slice().try_into().ok())
    }

    pub fn save_mouse_config(&mut self, bytes: &[u8; 16]) -> Result<(), Error> {
        self.0.set(&NAMESPACE, &MOUSE_CONFIG, bytes.as_slice())
    }

    pub fn load_device_settings(&mut self) -> Result<Option<[u8; 4]>, Error> {
        let bytes: Vec<u8> = match self.0.get(&NAMESPACE, &UI_CONFIG) {
            Ok(bytes) => bytes,
            Err(Error::NamespaceNotFound | Error::KeyNotFound) => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(bytes.as_slice().try_into().ok())
    }

    pub fn save_device_settings(&mut self, bytes: &[u8; 4]) -> Result<(), Error> {
        self.0.set(&NAMESPACE, &UI_CONFIG, bytes.as_slice())
    }
}

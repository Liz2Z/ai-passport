//! Read-only CW2017 fuel gauge (FoloToy board, 7-bit I2C address 0x63).
//! SOC: 0x04 integer percent. VCELL: 0x02..03, 14 bits at 312.5 uV/LSB.
//! Preserve the gauge's existing cell profile; never estimate SOC from voltage.
use embedded_hal::i2c::I2c;
use passport_core::BatteryReading;

pub fn read<B: I2c>(bus: &mut B) -> Result<Option<BatteryReading>, B::Error> {
    let mut config = [0];
    bus.write_read(0x63, &[0x08], &mut config)?;
    if config[0] & 0xc0 == 0xc0 {
        return Ok(None); // Sleeping gauge: do not display stale register values.
    }
    let mut raw = [0; 4];
    bus.write_read(0x63, &[0x02], &mut raw)?;
    let voltage = u32::from(u16::from_be_bytes([raw[0], raw[1]]) & 0x3fff);
    let millivolts = (voltage * 3125 / 10_000) as u16;
    if raw[2] > 100 || !(2500..=4500).contains(&millivolts) {
        return Ok(None);
    }
    Ok(Some(BatteryReading {
        percent: raw[2],
        millivolts,
    }))
}

// Adapted from FoloToy components/bsp/src/bsp_motion.c (MIT).
use embedded_hal::{
    delay::DelayNs,
    i2c::{Error as _, ErrorKind, I2c},
};
use passport_core::Sample;
#[derive(Debug)]
pub enum Error<E> {
    Bus(E),
    ResetTimeout,
    WrongId,
    Rollback { enable: E, disable: E },
}
pub struct Motion {
    addr: u8,
    last: Option<[u8; 3]>,
}
impl Motion {
    pub fn init<B: I2c>(
        bus: &mut B,
        delay: &mut impl DelayNs,
    ) -> Result<Option<Self>, Error<B::Error>> {
        delay.delay_ms(20);
        for addr in [0x6a, 0x6b] {
            let mut id = [0];
            match bus.write_read(addr, &[0], &mut id) {
                Err(e) if matches!(e.kind(), ErrorKind::NoAcknowledge(_)) => continue,
                Err(e) => return Err(Error::Bus(e)),
                Ok(()) if id != [5] => continue,
                _ => (),
            }
            bus.write(addr, &[0x60, 0xb0]).map_err(Error::Bus)?;
            delay.delay_ms(20);
            let mut status = [0];
            for _ in 0..10 {
                bus.write_read(addr, &[0x4d], &mut status)
                    .map_err(Error::Bus)?;
                if status == [0x80] {
                    break;
                }
                delay.delay_ms(10);
            }
            if status != [0x80] {
                return Err(Error::ResetTimeout);
            }
            bus.write_read(addr, &[0], &mut id).map_err(Error::Bus)?;
            if id != [5] {
                return Err(Error::WrongId);
            }
            for pair in [[8, 0], [2, 0x40], [3, 0x15], [4, 0x55]] {
                bus.write(addr, &pair).map_err(Error::Bus)?;
            }
            // An enable timeout can happen after the IMU accepted the write.
            if let Err(enable) = bus.write(addr, &[8, 3]) {
                return match bus.write(addr, &[8, 0]) {
                    Ok(()) => Err(Error::Bus(enable)),
                    Err(disable) => Err(Error::Rollback { enable, disable }),
                };
            }
            delay.delay_ms(250);
            return Ok(Some(Self { addr, last: None }));
        }
        Ok(None)
    }
    pub fn read<B: I2c>(&mut self, bus: &mut B) -> Result<Option<Sample>, B::Error> {
        for _ in 0..2 {
            let (mut before, mut after, mut data) = ([0; 3], [0; 3], [0; 12]);
            bus.write_read(self.addr, &[0x30], &mut before)?;
            if self.last == Some(before) {
                return Ok(None);
            }
            bus.write_read(self.addr, &[0x35], &mut data)?;
            bus.write_read(self.addr, &[0x30], &mut after)?;
            if before == after {
                self.last = Some(before);
                return Ok(decode(data));
            }
        }
        Ok(None)
    }
    pub fn stop<B: I2c>(self, bus: &mut B) -> Result<(), B::Error> {
        bus.write(self.addr, &[8, 0])
    }
}
fn decode(data: [u8; 12]) -> Option<Sample> {
    let axis = |i: usize| i16::from_le_bytes([data[i], data[i + 1]]);
    let a = [0, 2, 4].map(axis);
    let g = [6, 8, 10].map(axis);
    if a == [0; 3]
        || a == [-1; 3]
        || a.iter().all(|&v| matches!(v, i16::MIN | i16::MAX))
        || g == [i16::MIN; 3]
    {
        return None;
    }
    Some(Sample {
        acceleration_g: a.map(|v| v as f32 / 8192.),
        gyro_dps: g.map(|v| v as f32 / 64.),
    })
}
#[test]
fn signed_units() {
    let s = decode([0, 0, 0, 0, 0, 32, 192, 255, 0, 0, 0, 0]).unwrap();
    assert_eq!(s.acceleration_g, [0., 0., 1.]);
    assert_eq!(s.gyro_dps, [-1., 0., 0.]);
    assert!(decode([0; 12]).is_none());
    assert!(decode([255; 12]).is_none());
}

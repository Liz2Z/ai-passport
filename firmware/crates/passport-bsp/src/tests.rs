// Register-level tests for both devices on the same I2C bus.
use crate::{audio, motion::Motion};
use embedded_hal::{
    delay::DelayNs,
    i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation},
};

struct Bus {
    codec: [u8; 256],
    imu: [u8; 256],
    crossing: bool,
    fail_enable: bool,
}
impl Bus {
    fn new() -> Self {
        let mut imu = [0; 256];
        imu[0] = 5;
        imu[0x4d] = 0x80;
        imu[0x3a] = 32;
        Self {
            codec: [0; 256],
            imu,
            crossing: false,
            fail_enable: false,
        }
    }
}
impl ErrorType for Bus {
    type Error = ErrorKind;
}
impl I2c for Bus {
    fn transaction(&mut self, address: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        let regs = match address {
            0x18 => &mut self.codec,
            0x6b => &mut self.imu,
            _ => return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address)),
        };
        match ops {
            [Operation::Write([reg, value])] => {
                regs[*reg as usize] = *value;
                if self.fail_enable && *reg == 8 && *value == 3 {
                    return Err(ErrorKind::Bus);
                }
            }
            [Operation::Write([reg]), Operation::Read(data)] => {
                let start = *reg as usize;
                data.copy_from_slice(&regs[start..start + data.len()]);
                if start == 0x35 && self.crossing {
                    regs[0x30] = 1;
                    regs[0x3a] = 64;
                    self.crossing = false;
                }
            }
            _ => panic!("unexpected register operation"),
        }
        Ok(())
    }
}
struct Delay;
impl DelayNs for Delay {
    fn delay_ns(&mut self, _: u32) {}
}

#[test]
fn alternate_address_and_crossed_sample() {
    let mut bus = Bus::new();
    let mut motion = Motion::init(&mut bus, &mut Delay).unwrap().unwrap();
    assert_eq!(bus.imu[8], 3);
    bus.crossing = true;
    assert_eq!(
        motion.read(&mut bus).unwrap().unwrap().acceleration_g[2],
        2.
    );
    assert!(motion.read(&mut bus).unwrap().is_none());
    motion.stop(&mut bus).unwrap();
    assert_eq!(bus.imu[8], 0);
}
#[test]
fn unknown_chip_is_never_reset() {
    let mut bus = Bus::new();
    bus.imu[0] = 0xff;
    let before = bus.imu;
    assert!(Motion::init(&mut bus, &mut Delay).unwrap().is_none());
    assert_eq!(bus.imu, before);
}
#[test]
fn codec_uses_adc_and_limits_volume() {
    let mut bus = Bus::new();
    audio::init(&mut bus, &mut Delay).unwrap();
    assert_eq!(bus.codec[0x44], 8);
    assert_eq!(bus.codec[0x32], 0);
    assert_eq!(bus.codec[0x16], 5);
    audio::volume(&mut bus, 255).unwrap();
    assert_eq!(bus.codec[0x32], 0xbf);
}

#[test]
fn ambiguous_enable_is_rolled_back() {
    let mut bus = Bus::new();
    bus.fail_enable = true;
    assert!(matches!(
        Motion::init(&mut bus, &mut Delay),
        Err(crate::motion::Error::Bus(ErrorKind::Bus))
    ));
    assert_eq!(bus.imu[8], 0);
}

#[test]
fn reset_timeout_does_not_enable_sensors() {
    let mut bus = Bus::new();
    bus.imu[0x4d] = 0;
    assert!(matches!(
        Motion::init(&mut bus, &mut Delay),
        Err(crate::motion::Error::ResetTimeout)
    ));
    assert_eq!(bus.imu[8], 0);
}

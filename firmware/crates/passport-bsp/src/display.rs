// ST7789P3 panel sequence adapted from FoloToy bsp_display.c (MIT).
use esp_hal::{
    Blocking,
    delay::Delay,
    gpio::{DriveMode, Level, Output, OutputConfig},
    ledc::{
        LSGlobalClkSource, Ledc, LowSpeed,
        channel::{self, ChannelIFace},
        timer::{self, TimerIFace},
    },
    peripherals::*,
    spi::{
        Error,
        master::{Config, Spi},
    },
    time::Rate,
};
use passport_core::{
    Tile,
    screen::{ROWS, WIDTH},
};
pub struct Display {
    spi: Spi<'static, Blocking>,
    cs: Output<'static>,
    dc: Output<'static>,
}
impl Display {
    pub fn new(
        port: SPI2<'static>,
        sck: GPIO8<'static>,
        mosi: GPIO9<'static>,
        cs: GPIO1<'static>,
        dc: GPIO20<'static>,
    ) -> Result<Self, Error> {
        let mut lcd = Self {
            cs: Output::new(cs, Level::High, OutputConfig::default()),
            dc: Output::new(dc, Level::Low, OutputConfig::default()),
            spi: Spi::new(port, Config::default().with_frequency(Rate::from_mhz(40)))
                .expect("invalid SPI2 clock configuration")
                .with_sck(sck)
                .with_mosi(mosi),
        };
        for &(cmd, data, ms) in INIT {
            lcd.command(cmd, data)?;
            if ms > 0 {
                Delay::new().delay_millis(ms);
            }
        }
        Ok(lcd)
    }
    fn transfer(&mut self, data: &[u8]) -> Result<(), Error> {
        self.cs.set_low();
        let result = self.spi.write(data);
        self.cs.set_high();
        result
    }
    fn command(&mut self, cmd: u8, data: &[u8]) -> Result<(), Error> {
        self.dc.set_low();
        self.transfer(&[cmd])?;
        self.dc.set_high();
        if !data.is_empty() {
            self.transfer(data)?;
        }
        Ok(())
    }
    /// RGB565, high byte first. Coordinates inclusive.
    fn window(&mut self, x: u16, y: u16, right: u16, bottom: u16) -> Result<(), Error> {
        let range = |a: u16, b: u16| [(a >> 8) as u8, a as u8, (b >> 8) as u8, b as u8];
        self.command(0x2a, &range(x, right))?;
        self.command(0x2b, &range(y, bottom))?;
        self.command(0x2c, &[])
    }
    pub fn flush(&mut self, tile: &Tile) -> Result<(), Error> {
        self.window(
            0,
            tile.top(),
            WIDTH as u16 - 1,
            tile.top() + ROWS as u16 - 1,
        )?;
        self.transfer(tile.bytes())
    }
}
pub fn with_backlight<R>(
    port: LEDC<'static>,
    pin: GPIO21<'static>,
    work: impl FnOnce(&dyn Fn(u8) -> bool) -> R,
) -> R {
    let mut ledc = Ledc::new(port);
    ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
    let mut t = ledc.timer::<LowSpeed>(timer::Number::Timer0);
    t.configure(timer::config::Config {
        duty: timer::config::Duty::Duty10Bit,
        clock_source: timer::LSClockSource::APBClk,
        frequency: Rate::from_khz(5),
    })
    .expect("invalid backlight PWM timer");
    let mut ch = ledc.channel(channel::Number::Channel0, pin);
    ch.configure(channel::config::Config {
        timer: &t,
        duty_pct: 0,
        drive_mode: DriveMode::PushPull,
    })
    .expect("invalid backlight PWM channel");
    work(&|percent| ch.set_duty(percent.min(100)).is_ok())
}
const INIT: &[(u8, &[u8], u32)] = &[
    (1, &[], 150),
    (0x11, &[], 120),
    (0x3a, &[0x55], 0),
    (0xB2, &[0x05, 0x05, 0x00, 0x33, 0x33], 0),
    (0xB7, &[0x35], 0),
    (0xBB, &[0x21], 0),
    (0xC0, &[0x2C], 0),
    (0xC2, &[0x01], 0),
    (0xC3, &[0x0B], 0),
    (0xC4, &[0x20], 0),
    (0xC6, &[0x0F], 0),
    (0xD0, &[0xA7, 0xA1], 0),
    (0xD0, &[0xA4, 0xA1], 0),
    (0xD6, &[0xA1], 0),
    (
        0xE0,
        &[
            0xD0, 0x04, 0x08, 0x0A, 0x09, 0x05, 0x2D, 0x43, 0x49, 0x09, 0x16, 0x15, 0x26, 0x2B,
        ],
        0,
    ),
    (
        0xE1,
        &[
            0xD0, 0x03, 0x09, 0x0A, 0x0A, 0x06, 0x2E, 0x44, 0x40, 0x3A, 0x15, 0x15, 0x26, 0x2A,
        ],
        10,
    ),
    (0x21, &[], 0),
    (0x36, &[0], 0),
    (0x29, &[], 20),
];

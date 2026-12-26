//! Single owner of GPIO, shared I2C, and synchronous peripheral scheduling.
use crate::{
    audio, buttons,
    display::{self, Display},
    motion::Motion,
};
use esp_hal::{
    Blocking,
    delay::Delay,
    i2c::master::{Config, I2c},
    peripherals::Peripherals,
    time::{Instant, Rate},
};
use esp_println::println;
use passport_core::{
    Application, Event, Tile,
    health::{MotionGate, Retry},
    input::Buttons,
    screen::STRIPS,
};

fn millis() -> u64 {
    Instant::now().duration_since_epoch().as_millis()
}

struct Panel {
    display: Option<Display>,
    tile: Tile,
    strip: usize,
    retry: Retry,
    brightness: Option<u8>,
    visible: bool,
}
impl Panel {
    fn service(&mut self, now: u64, app: &mut impl Application, light: &dyn Fn(u8) -> bool) {
        let Some(display) = &mut self.display else {
            return;
        };
        if !self.retry.ready(now) {
            return;
        }
        if self.strip == STRIPS && app.begin_frame() {
            self.strip = 0;
        }
        if self.tile.start(self.strip) {
            app.draw(&mut self.tile);
            if let Err(e) = display.flush(&self.tile) {
                println!("display strip={} error={:?}", self.strip, e);
                self.retry.failed(now);
                return;
            }
            self.strip += 1;
            self.visible |= self.strip == STRIPS;
        }
        let target = app.brightness().min(100);
        if self.visible && self.brightness != Some(target) {
            if !light(target) {
                self.retry.failed(now);
                return;
            }
            self.brightness = Some(target);
        }
        self.retry.success();
    }
}

struct Runtime<'a> {
    bus: I2c<'static, Blocking>,
    imu: Option<Motion>,
    gate: MotionGate,
    next_motion: u64,
    keys: Buttons,
    read_mv: &'a mut dyn FnMut() -> Option<u16>,
    next_tick: u64,
    panel: Panel,
    backlight: &'a dyn Fn(u8) -> bool,
    codec: Retry,
    volume: Option<u8>,
    online: Option<bool>,
}
impl Runtime<'_> {
    fn audio_status(&mut self, app: &mut impl Application, ready: bool) {
        if self.online != Some(ready) {
            self.online = Some(ready);
            app.event(Event::Audio(ready));
        }
    }
    fn service(
        &mut self,
        app: &mut impl Application,
        stream: Option<&mut audio::stream::Audio<'_>>,
    ) -> bool {
        let now = millis();
        if let Some(audio) = stream {
            if self.codec.ready(now) {
                let volume = app.volume().min(100);
                if self.volume != Some(volume) {
                    let init = if self.volume.is_none() {
                        audio::init(&mut self.bus, &mut Delay::new())
                    } else {
                        Ok(())
                    };
                    match init.and_then(|_| audio::volume(&mut self.bus, volume)) {
                        Ok(()) => {
                            self.volume = Some(volume);
                            self.codec.success();
                        }
                        Err(e) => {
                            println!("codec error={:?}", e);
                            self.volume = None;
                            self.codec.failed(now);
                        }
                    }
                }
            }
            self.audio_status(app, self.volume.is_some());
            if let Err(e) = audio.poll(app, self.volume.is_some()) {
                println!("audio DMA restart {:?}", e);
                self.audio_status(app, false);
                return false;
            }
        } else {
            self.audio_status(app, false);
        }
        let now = millis();
        if let Some(mv) = (self.read_mv)()
            && let Some(event) = self.keys.update(mv, now)
        {
            app.event(Event::Key(event));
        }
        if self.gate.expire(now) {
            app.event(Event::MotionLost);
        }
        if now >= self.next_motion
            && let Some(imu) = &mut self.imu
        {
            self.next_motion = now + 20;
            match imu.read(&mut self.bus) {
                Ok(Some(s)) if self.gate.accept(now) => app.event(Event::Motion(s)),
                Err(e) => {
                    self.next_motion = now + 500;
                    println!("imu error={:?}", e);
                }
                _ => (),
            }
        }
        if now >= self.next_tick {
            self.next_tick = now + 100;
            app.event(Event::Tick(now));
        }
        self.panel.service(now, app, self.backlight);
        Delay::new().delay_millis(1);
        true
    }
}

/// Owns all peripherals for the lifetime of the application.
pub fn run(p: Peripherals, mut app: impl Application) -> ! {
    let mut bus = I2c::new(
        p.I2C0,
        Config::default().with_frequency(Rate::from_khz(100)),
    )
    .expect("invalid I2C clock")
    .with_sda(p.GPIO10)
    .with_scl(p.GPIO7);
    let mut mv = buttons::reader(p.ADC1, p.GPIO0);
    let imu = Motion::init(&mut bus, &mut Delay::new()).unwrap_or_else(|e| {
        println!("imu init {:?}", e);
        None
    });
    println!(
        "passport {} imu={}",
        env!("CARGO_PKG_VERSION"),
        imu.is_some()
    );
    display::with_backlight(p.LEDC, p.GPIO21, |backlight| {
        let display = Display::new(p.SPI2, p.GPIO8, p.GPIO9, p.GPIO1, p.GPIO20)
            .map_err(|e| println!("panel init {:?}", e))
            .ok();
        let panel = Panel {
            display,
            tile: Tile::default(),
            strip: STRIPS,
            retry: Retry::default(),
            brightness: None,
            visible: false,
        };
        let mut rt = Runtime {
            bus,
            imu,
            gate: MotionGate::default(),
            next_motion: 0,
            keys: Buttons::default(),
            read_mv: &mut mv,
            next_tick: 0,
            panel,
            backlight,
            codec: Retry::default(),
            volume: None,
            online: None,
        };
        audio::stream::run(
            p.I2S0,
            p.DMA_CH0,
            (p.GPIO6, p.GPIO5, p.GPIO3, p.GPIO2, p.GPIO4),
            |stream| {
                if let Some(s) = stream {
                    while rt.service(&mut app, Some(s)) {}
                } else {
                    rt.service(&mut app, None);
                }
            },
        )
    })
}

//! Single owner of GPIO, shared I2C, and synchronous peripheral scheduling.
//!
//! `run` uses a blocking loop. `run_ble` polls the board alongside the
//! application-provided BLE transport. Both share [`bringup`].
use crate::{
    audio, ble,
    buttons::Reader,
    display::{self, Display},
    motion::Motion,
};
use esp_hal::{
    Blocking,
    delay::Delay,
    i2c::master::{Config, I2c},
    interrupt::software::SoftwareInterruptControl,
    ledc::{
        LSGlobalClkSource, Ledc, LowSpeed,
        channel::{self, ChannelIFace},
        timer::{self, TimerIFace},
    },
    peripherals::{
        ADC1, GPIO0, GPIO1, GPIO2, GPIO3, GPIO4, GPIO5, GPIO6, GPIO7, GPIO8, GPIO9, GPIO10, GPIO20,
        I2C0, Peripherals, SPI2,
    },
    time::{Instant, Rate},
    timer::timg::TimerGroup,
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

fn micros() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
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
        let target = app.brightness().min(100);
        if target == 0 {
            // Turning off must work even if the panel's SPI retry is pending.
            if self.brightness != Some(0) && light(0) {
                self.brightness = Some(0);
            }
            self.strip = STRIPS;
            return;
        }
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
        // Finish the new frame before lighting a dark panel, so an old frame
        // cannot flash while waking for the microphone notification.
        if self.visible && self.strip == STRIPS && self.brightness != Some(target) {
            if !light(target) {
                self.retry.failed(now);
                return;
            }
            self.brightness = Some(target);
        }
        self.retry.success();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodecState {
    Unknown,
    Sleeping,
    Awake,
}

pub(crate) struct Runtime<'a> {
    bus: I2c<'static, Blocking>,
    imu: Option<Motion>,
    gate: MotionGate,
    next_motion: u64,
    keys: Buttons,
    source: Reader,
    next_tick: u64,
    next_battery: u64,
    panel: Panel,
    backlight: &'a dyn Fn(u8) -> bool,
    codec: Retry,
    codec_state: CodecState,
    volume: Option<u8>,
    online: Option<bool>,
}
impl<'a> Runtime<'a> {
    fn new(
        bus: I2c<'static, Blocking>,
        imu: Option<Motion>,
        source: Reader,
        display: Option<Display>,
        backlight: &'a dyn Fn(u8) -> bool,
    ) -> Self {
        Self {
            bus,
            imu,
            gate: MotionGate::default(),
            next_motion: 0,
            keys: Buttons::default(),
            source,
            next_tick: 0,
            next_battery: 0,
            panel: Panel {
                display,
                tile: Tile::default(),
                strip: STRIPS,
                retry: Retry::default(),
                brightness: None,
                visible: false,
            },
            backlight,
            codec: Retry::default(),
            codec_state: CodecState::Unknown,
            volume: None,
            online: None,
        }
    }
    fn audio_status(&mut self, app: &mut impl Application, ready: bool) {
        if self.online != Some(ready) {
            self.online = Some(ready);
            app.event(Event::Audio(ready));
        }
    }
    fn sleep_codec(&mut self, now: u64, app: &mut impl Application) {
        if self.codec_state == CodecState::Sleeping || !self.codec.ready(now) {
            return;
        }
        match crate::audio::sleep(&mut self.bus) {
            Ok(()) => {
                self.codec_state = CodecState::Sleeping;
                self.volume = None;
                self.codec.success();
                self.audio_status(app, true);
            }
            Err(e) => {
                println!("codec sleep error={:?}", e);
                self.codec_state = CodecState::Unknown;
                self.volume = None;
                self.codec.failed(now);
                self.audio_status(app, false);
            }
        }
    }
    /// One service pass without pacing. Async runtimes yield between calls.
    pub(crate) fn poll(
        &mut self,
        app: &mut impl Application,
        stream: Option<&mut audio::stream::Audio<'_>>,
    ) -> audio::stream::Control {
        let now = millis();
        let want_audio = app.audio_active();
        if !want_audio {
            self.sleep_codec(now, app);
        } else if let Some(audio) = stream {
            if self.codec.ready(now) {
                let volume = app.volume().min(100);
                if self.codec_state != CodecState::Awake || self.volume != Some(volume) {
                    let init = if self.codec_state != CodecState::Awake {
                        crate::audio::init(&mut self.bus, &mut Delay::new())
                    } else {
                        Ok(())
                    };
                    match init.and_then(|_| crate::audio::volume(&mut self.bus, volume)) {
                        Ok(()) => {
                            self.codec_state = CodecState::Awake;
                            self.volume = Some(volume);
                            self.codec.success();
                        }
                        Err(e) => {
                            println!("codec error={:?}", e);
                            self.codec_state = CodecState::Unknown;
                            self.volume = None;
                            self.codec.failed(now);
                        }
                    }
                }
            }
            let awake = self.codec_state == CodecState::Awake;
            self.audio_status(app, awake);
            if let Err(e) = audio.poll(app, awake) {
                println!("audio DMA restart {:?}", e);
                let _ = crate::audio::sleep(&mut self.bus);
                self.codec_state = CodecState::Unknown;
                self.volume = None;
                self.audio_status(app, false);
                return audio::stream::Control::Restart;
            }
        }
        let now = millis();
        if let Some(mv) = self.source.read_mv()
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
                Ok(Some(s)) if self.gate.accept(now) => app.event(Event::Motion(s, micros())),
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
        if now >= self.next_battery {
            self.next_battery = now + 5000;
            let reading = crate::battery::read(&mut self.bus).unwrap_or(None);
            app.event(Event::Battery(reading));
        }
        self.panel.service(now, app, self.backlight);
        if app.audio_active() {
            audio::stream::Control::Active
        } else {
            self.sleep_codec(now, app);
            audio::stream::Control::Sleep
        }
    }
    fn service(
        &mut self,
        app: &mut impl Application,
        stream: Option<&mut audio::stream::Audio<'_>>,
    ) -> audio::stream::Control {
        let control = self.poll(app, stream);
        Delay::new().delay_millis(1);
        control
    }
}

/// Bring-up pin bundle: bus, keys, panel. One struct so [`bringup`] stays
/// within argument limits and every pin remains visible at the call site.
struct Rig {
    bus: (I2C0<'static>, GPIO10<'static>, GPIO7<'static>),
    keys: (ADC1<'static>, GPIO0<'static>),
    panel: (
        SPI2<'static>,
        GPIO8<'static>,
        GPIO9<'static>,
        GPIO1<'static>,
        GPIO20<'static>,
    ),
}

/// Bring up the shared rig: bus, codec probe, buttons, and panel.
fn bringup<'a>(rig: Rig, backlight: &'a dyn Fn(u8) -> bool) -> Runtime<'a> {
    let (i2c0, sda, scl) = rig.bus;
    let (adc, key) = rig.keys;
    let (spi, sck, mosi, cs, dc) = rig.panel;
    let mut bus = I2c::new(i2c0, Config::default().with_frequency(Rate::from_khz(100)))
        .expect("invalid I2C clock")
        .with_sda(sda)
        .with_scl(scl);
    let imu = Motion::init(&mut bus, &mut Delay::new()).unwrap_or_else(|e| {
        println!("imu init {:?}", e);
        None
    });
    println!(
        "passport {} imu={}",
        env!("CARGO_PKG_VERSION"),
        imu.is_some()
    );
    let display = Display::new(spi, sck, mosi, cs, dc)
        .map_err(|e| println!("panel init {:?}", e))
        .ok();
    Runtime::new(bus, imu, Reader::new(adc, key), display, backlight)
}

type AudioPins = (
    GPIO6<'static>,
    GPIO5<'static>,
    GPIO3<'static>,
    GPIO2<'static>,
    GPIO4<'static>,
);

/// Diagnostics boot: blocking service loop, no radio.
pub fn run(p: Peripherals, mut app: impl Application) -> ! {
    display::with_backlight(p.LEDC, p.GPIO21, |backlight| {
        let rig = Rig {
            bus: (p.I2C0, p.GPIO10, p.GPIO7),
            keys: (p.ADC1, p.GPIO0),
            panel: (p.SPI2, p.GPIO8, p.GPIO9, p.GPIO1, p.GPIO20),
        };
        let mut rt = bringup(rig, backlight);
        audio::stream::run(
            p.I2S0,
            p.DMA_CH0,
            (p.GPIO6, p.GPIO5, p.GPIO3, p.GPIO2, p.GPIO4),
            |stream| rt.service(&mut app, stream),
        )
    })
}

/// BLE microphone boot: scheduler, radio, board rig, then the application's
/// transport. The transport closure receives the HCI connector, builds its
/// own host stack and GATT table, and never returns; `link` and product
/// policy stay on the application side.
pub async fn run_ble<A, T>(p: Peripherals, mut app: A, transport: T) -> !
where
    A: Application,
    T: AsyncFnOnce(ble::Connector<'_>, ble::FlashStorage<'static>),
{
    // Radio scheduler and BLE controller.
    let timg0 = TimerGroup::new(p.TIMG0);
    let interrupts = SoftwareInterruptControl::new(p.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, interrupts.software_interrupt0);
    let radio = esp_radio::init().expect("radio scheduler init");
    let connector = ble::connector(p.BT, &radio, esp_radio::ble::Config::default());

    // Board rig. The LEDC channel borrows its timer, so the backlight
    // closure and everything using it stay in this frame.
    let mut backlight_ledc = Ledc::new(p.LEDC);
    backlight_ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
    let mut backlight_timer = backlight_ledc.timer::<LowSpeed>(timer::Number::Timer0);
    backlight_timer
        .configure(timer::config::Config {
            duty: timer::config::Duty::Duty10Bit,
            clock_source: timer::LSClockSource::APBClk,
            frequency: Rate::from_khz(5),
        })
        .expect("invalid backlight PWM timer");
    let mut backlight_channel = backlight_ledc.channel(channel::Number::Channel0, p.GPIO21);
    backlight_channel
        .configure(channel::config::Config {
            timer: &backlight_timer,
            duty_pct: 0,
            drive_mode: esp_hal::gpio::DriveMode::PushPull,
        })
        .expect("invalid backlight PWM channel");
    let light = |percent: u8| backlight_channel.set_duty(percent.min(100)).is_ok();

    let rig = Rig {
        bus: (p.I2C0, p.GPIO10, p.GPIO7),
        keys: (p.ADC1, p.GPIO0),
        panel: (p.SPI2, p.GPIO8, p.GPIO9, p.GPIO1, p.GPIO20),
    };
    let mut rt = bringup(rig, &light);
    let pins: AudioPins = (p.GPIO6, p.GPIO5, p.GPIO3, p.GPIO2, p.GPIO4);
    let audio_fut =
        audio::stream::drive(p.I2S0, p.DMA_CH0, pins, |stream| rt.poll(&mut app, stream));
    // Neither side completes while the device is alive; park on the odd
    // chance one does.
    let flash = ble::FlashStorage::new(p.FLASH);
    embassy_futures::select::select(audio_fut, transport(connector, flash)).await;
    loop {
        embassy_time::Timer::after_millis(1000).await;
    }
}

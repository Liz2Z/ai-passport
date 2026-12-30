//! Microphone and diagnostic applications. BLE transport is device-only.
#![no_std]
#![forbid(unsafe_code)]
pub mod air_mouse;
#[cfg(target_os = "none")]
mod ble_keyboard;
#[cfg(target_os = "none")]
pub mod ble_mic;
#[cfg(target_os = "none")]
mod bonding;
pub mod keyboard;
pub mod mic;
pub mod modes;
pub mod mouse;
mod view;
use mic::MicLink;
use modes::{MicNotice, Mode, OkGesture};
use passport_core::{Application, Event, FRAMES, Key, KeyEvent, Pcm, RATE, Tile, adpcm};
use view::View;

/// Hardware, microphone, Mac voice-input and air-mouse modes.
pub struct MicApp<'a> {
    link: &'a MicLink,
    live: view::MicView,
    frame: Option<view::MicView>,
    peak: u16,
    block: adpcm::Block,
    ok: OkGesture,
    now: u64,
    notice_until: u64,
    mouse: air_mouse::AirMouse,
}
impl<'a> MicApp<'a> {
    pub fn new(link: &'a MicLink) -> Self {
        Self {
            link,
            live: view::MicView::default(),
            frame: None,
            peak: 0,
            block: [0; adpcm::BLOCK_BYTES],
            ok: OkGesture::Idle,
            now: 0,
            notice_until: 0,
            mouse: air_mouse::AirMouse::default(),
        }
    }
    fn refresh(&mut self) {
        self.live.state = self.link.state();
        self.live.armed = self.link.armed();
        self.live.subscribed = self.link.subscribed();
        self.live.seq = self.link.seq();
        self.live.dropped = self.link.dropped();
        self.live.keyboard = self.link.keyboard.ready();
        self.live.pairing_code = self.link.keyboard.pairing_code();
        self.mouse.set_config(self.link.mouse.config());
        self.mouse
            .set_ready(self.link.mouse.ready() && self.link.keyboard.pairing_code().is_none());
        self.live.mouse = self.mouse.status();
    }
    fn mute(&self) {
        self.link.set_armed(false);
        self.link.clear_queue();
    }

    fn next_mode(&mut self) {
        self.mute();
        self.link.mouse.clear();
        self.mouse.on_mode_change();
        self.live.mode = self.live.mode.next();
        self.live.notice = None;
        self.live.level = 0;
        self.peak = 0;
    }

    fn short_ok(&mut self) {
        match self.live.mode {
            Mode::Hardware => return,
            Mode::VoiceInput => {
                self.link.keyboard.tap(keyboard::ENTER);
                return;
            }
            Mode::AirMouse => {
                self.mouse.toggle_pause();
                self.link.mouse.clear_motion();
                self.refresh();
                return;
            }
            Mode::Microphone => (),
        }
        let notice = if self.link.armed() {
            self.mute();
            MicNotice::Disabled
        } else if !self.live.audio {
            MicNotice::AudioOffline
        } else if !self.link.subscribed() {
            MicNotice::NoReceiver
        } else {
            self.link.clear_queue();
            self.link.set_armed(true);
            MicNotice::Enabled
        };
        self.live.notice = Some(notice);
        self.notice_until = self.now.saturating_add(2000);
        self.refresh();
    }

    fn key(&mut self, event: KeyEvent) {
        match event {
            KeyEvent::Pressed(key) => {
                self.live.key = Some(key);
                if self.live.mode == Mode::AirMouse {
                    self.mouse.suppress_click();
                    self.link.mouse.clear_motion();
                }
                let pairing = self.link.keyboard.pairing_code().is_some();
                if key == Key::Ok {
                    self.ok = if pairing {
                        self.link.keyboard.confirm_pairing();
                        OkGesture::Consumed
                    } else {
                        OkGesture::Pending
                    };
                } else if !pairing {
                    match (self.live.mode, key) {
                        (Mode::Hardware, Key::Up) => {
                            self.live.light = (self.live.light + 10).min(100)
                        }
                        (Mode::Hardware, Key::Down) => {
                            self.live.light = self.live.light.saturating_sub(10).max(10)
                        }
                        (Mode::VoiceInput, Key::Up) => self.link.keyboard.tap(keyboard::F13),
                        (Mode::VoiceInput, Key::Down) => self.link.keyboard.tap(keyboard::F14),
                        (Mode::AirMouse, Key::Up) => self.link.mouse.tap(mouse::LEFT),
                        (Mode::AirMouse, Key::Down) => self.link.mouse.tap(mouse::RIGHT),
                        _ => (),
                    }
                }
            }
            KeyEvent::Released(key) => {
                if self.live.key == Some(key) {
                    self.live.key = None;
                }
                if self.live.mode == Mode::AirMouse {
                    self.mouse.suppress_click();
                    self.link.mouse.clear_motion();
                }
                if key == Key::Ok {
                    let gesture = core::mem::take(&mut self.ok);
                    if gesture == OkGesture::Pending && self.link.keyboard.pairing_code().is_none()
                    {
                        self.short_ok();
                    }
                }
            }
            KeyEvent::LongPress(Key::Ok) => {
                let gesture = core::mem::replace(&mut self.ok, OkGesture::Consumed);
                if gesture == OkGesture::Pending && self.link.keyboard.pairing_code().is_none() {
                    self.next_mode();
                }
            }
            KeyEvent::LongPress(_) => (),
        }
    }
}
impl Application for MicApp<'_> {
    fn event(&mut self, event: Event) {
        match event {
            Event::Key(event) => self.key(event),
            Event::Audio(ready) => {
                self.live.audio = ready;
                if !ready {
                    self.mute();
                    self.peak = 0;
                    self.live.level = 0;
                }
            }
            Event::Battery(reading) => self.live.battery = reading,
            Event::Motion(sample, now_us) => {
                if self.live.mode == Mode::AirMouse {
                    self.mouse.set_config(self.link.mouse.config());
                    self.mouse.set_ready(
                        self.link.mouse.ready() && self.link.keyboard.pairing_code().is_none(),
                    );
                    if let Some([x, y]) = self.mouse.sample(sample, now_us, self.live.key.is_some())
                    {
                        self.link.mouse.move_by(x, y);
                    }
                }
            }
            Event::MotionLost => {
                self.mouse.lost();
                self.link.mouse.clear_motion();
            }
            Event::Tick(now) => {
                self.now = now;
                self.refresh();
                if self.now >= self.notice_until {
                    self.live.notice = None;
                }
                self.live.level = (core::mem::take(&mut self.peak) / 80).min(100) as u8;
            }
        }
    }
    fn capture(&mut self, input: &Pcm) {
        if !self.live.audio || self.live.mode != Mode::Microphone {
            return;
        }
        for v in input {
            self.peak = self.peak.max(v.unsigned_abs());
        }
        if self.link.armed() && self.link.subscribed() {
            adpcm::encode_block(input, &mut self.block);
            self.link.push_block(&self.block);
        }
    }
    fn render(&mut self, out: &mut Pcm) {
        // The speaker stays silent in mic mode; volume() = 0 keeps the DAC
        // muted at the codec level too.
        out.fill(0);
    }
    fn brightness(&self) -> u8 {
        if self.live.mode == Mode::Microphone
            && self.live.notice.is_none()
            && self.link.keyboard.pairing_code().is_none()
        {
            0
        } else {
            self.live.light
        }
    }
    fn volume(&self) -> u8 {
        0
    }
    fn begin_frame(&mut self) -> bool {
        self.refresh();
        if self.frame == Some(self.live) {
            return false;
        }
        self.frame = Some(self.live);
        true
    }
    fn draw(&self, tile: &mut Tile) {
        if let Some(frame) = self.frame {
            frame.draw(tile)
        }
    }
}

#[derive(Default)]
pub struct Diagnostics {
    live: View,
    frame: Option<View>,
    peak: u16,
    blocks: u8,
}

impl Application for Diagnostics {
    fn event(&mut self, event: Event) {
        match event {
            Event::Key(KeyEvent::Pressed(key)) => {
                self.live.key = Some(key);
                match key {
                    Key::Up => self.live.light = (self.live.light + 10).min(100),
                    Key::Down => self.live.light = self.live.light.saturating_sub(10).max(10),
                    Key::Ok if self.live.audio => self.blocks = 6,
                    _ => (),
                }
            }
            Event::Key(KeyEvent::Released(_)) => self.live.key = None,
            Event::Key(KeyEvent::LongPress(Key::Ok)) => self.live.light = 40,
            Event::Key(KeyEvent::LongPress(_)) => (),
            Event::Audio(ready) => {
                self.live.audio = ready;
                if !ready {
                    self.blocks = 0;
                    self.peak = 0;
                    self.live.level = 0;
                }
            }
            Event::Motion(s, _) => self.live.axes = Some(s.gyro_dps.map(|x| x as i16)),
            Event::MotionLost => self.live.axes = None,
            Event::Battery(_) => (),
            Event::Tick(_) => {
                self.live.level = (core::mem::take(&mut self.peak) / 80).min(100) as u8;
            }
        }
    }
    fn capture(&mut self, input: &Pcm) {
        if self.live.audio {
            for v in input {
                self.peak = self.peak.max(v.unsigned_abs());
            }
        }
    }
    fn render(&mut self, out: &mut Pcm) {
        out.fill(0);
        if self.blocks == 0 {
            return;
        }
        const PERIOD: usize = RATE as usize / 400;
        const _: () = assert!(FRAMES.is_multiple_of(PERIOD));
        for (i, v) in out.iter_mut().enumerate() {
            *v = if i % PERIOD < PERIOD / 2 { 1800 } else { -1800 };
        }
        self.blocks -= 1;
    }
    fn brightness(&self) -> u8 {
        self.live.light
    }
    fn volume(&self) -> u8 {
        85
    }
    fn begin_frame(&mut self) -> bool {
        if self.frame == Some(self.live) {
            return false;
        }
        self.frame = Some(self.live);
        true
    }
    fn draw(&self, tile: &mut Tile) {
        if let Some(frame) = self.frame {
            frame.draw(tile)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speaker_is_opt_in_and_bounded() {
        let mut app = Diagnostics::default();
        let press = Event::Key(KeyEvent::Pressed(Key::Ok));
        let mut out = [1; FRAMES];
        app.event(press);
        app.event(Event::Audio(true));
        app.render(&mut out);
        assert_eq!(out, [0; FRAMES]);
        app.event(press);
        for _ in 0..6 {
            app.render(&mut out);
            assert_eq!(out.iter().map(|&s| i32::from(s)).sum::<i32>(), 0);
            assert_eq!(out[0], 1800);
        }
        app.render(&mut out);
        assert_eq!(out, [0; FRAMES]);
        app.event(press);
        app.event(Event::Audio(false));
        app.render(&mut out);
        assert_eq!(out, [0; FRAMES]);
    }
    #[test]
    fn a_frame_is_consistent_and_idle_is_quiet() {
        let mut app = Diagnostics::default();
        assert!(app.begin_frame());
        let original = app.frame;
        for _ in 0..20 {
            app.event(Event::Key(KeyEvent::Pressed(Key::Down)));
        }
        assert_eq!(app.brightness(), 10);
        assert!(app.frame == original);
        assert!(app.begin_frame());
        assert!(!app.begin_frame());
    }
    #[test]
    fn mic_peak_resets_and_handles_minimum() {
        let mut app = Diagnostics::default();
        app.event(Event::Audio(true));
        app.capture(&[i16::MIN; FRAMES]);
        app.event(Event::Tick(100));
        assert_eq!(app.live.level, 100);
        app.event(Event::Tick(200));
        assert_eq!(app.live.level, 0);
    }
}

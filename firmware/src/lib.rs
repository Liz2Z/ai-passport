//! Microphone and diagnostic applications. BLE transport is device-only.
#![no_std]
#![forbid(unsafe_code)]
#[cfg(target_os = "none")]
mod ble_keyboard;
#[cfg(target_os = "none")]
pub mod ble_mic;
#[cfg(target_os = "none")]
mod bonding;
pub mod keyboard;
pub mod mic;
mod view;
use mic::MicLink;
use passport_core::{Application, Event, FRAMES, Key, KeyEvent, Pcm, RATE, Tile, adpcm};
use view::View;

/// BLE microphone product app: arms with OK, meters the mic, shows the link.
pub struct MicApp<'a> {
    link: &'a MicLink,
    live: view::MicView,
    frame: Option<view::MicView>,
    peak: u16,
    block: adpcm::Block,
}
impl<'a> MicApp<'a> {
    pub fn new(link: &'a MicLink) -> Self {
        Self {
            link,
            live: view::MicView::default(),
            frame: None,
            peak: 0,
            block: [0; adpcm::BLOCK_BYTES],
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
    }
}
impl Application for MicApp<'_> {
    fn event(&mut self, event: Event) {
        match event {
            Event::Key(KeyEvent::Pressed(key)) => {
                self.live.key = Some(key);
                if self.link.keyboard.pairing_code().is_some() {
                    if key == Key::Ok {
                        self.link.keyboard.confirm_pairing();
                    }
                    return;
                }
                match key {
                    Key::Up => self.link.keyboard.tap(keyboard::F13),
                    Key::Down => self.link.keyboard.tap(keyboard::F14),
                    // OK arms or mutes only while the host actually
                    // subscribes, so a late subscription cannot pick up a
                    // key pressed while nobody was listening.
                    Key::Ok if self.link.subscribed() => {
                        let armed = !self.link.armed();
                        self.link.set_armed(armed);
                        if !armed {
                            self.link.clear_queue();
                        }
                    }
                    Key::Ok => (),
                }
            }
            Event::Key(KeyEvent::Released(_)) => self.live.key = None,
            Event::Key(KeyEvent::LongPress(Key::Ok)) => self.live.light = 40,
            Event::Key(KeyEvent::LongPress(_)) => (),
            Event::Audio(ready) => {
                self.live.audio = ready;
                if !ready {
                    self.peak = 0;
                    self.live.level = 0;
                }
            }
            Event::Motion(_) | Event::MotionLost => (),
            Event::Tick(_) => {
                self.refresh();
                self.live.level = (core::mem::take(&mut self.peak) / 80).min(100) as u8;
            }
        }
    }
    fn capture(&mut self, input: &Pcm) {
        if !self.live.audio {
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
        self.live.light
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
            Event::Motion(s) => self.live.axes = Some(s.gyro_dps.map(|x| x as i16)),
            Event::MotionLost => self.live.axes = None,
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

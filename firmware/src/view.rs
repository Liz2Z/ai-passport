use crate::{
    air_mouse::Status as MouseStatus,
    mic::LinkState,
    modes::{MicNotice, Mode},
};
use core::fmt::Write as _;
use embedded_graphics::{
    mono_font::{
        MonoTextStyle,
        ascii::{FONT_7X13_BOLD, FONT_10X20},
    },
    pixelcolor::Rgb565 as Color,
    prelude::*,
    primitives::Rectangle,
    text::{Baseline, Text},
};
use passport_core::{BatteryReading, Key, Tile};
const BG: Color = Color::new(1, 5, 4);
const LINE: Color = Color::new(5, 13, 9);
const SOFT: Color = Color::new(18, 44, 24);
const MINT: Color = Color::new(10, 60, 25);
const GOLD: Color = Color::new(31, 45, 10);
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct View {
    pub light: u8,
    pub audio: bool,
    pub level: u8,
    pub axes: Option<[i16; 3]>,
    pub key: Option<Key>,
}
impl Default for View {
    fn default() -> Self {
        Self {
            light: 40,
            audio: false,
            level: 0,
            axes: None,
            key: None,
        }
    }
}
fn rect(t: &mut Tile, x: i32, y: i32, w: u32, h: u32, c: Color) {
    let _ = t.fill_solid(&Rectangle::new(Point::new(x, y), Size::new(w, h)), c);
}
fn text(t: &mut Tile, x: i32, y: i32, s: &str, c: Color, large: bool) {
    if y > t.top() as i32 + 7 || y + 20 <= t.top() as i32 {
        return;
    }
    let style = MonoTextStyle::new(if large { &FONT_10X20 } else { &FONT_7X13_BOLD }, c);
    let _ = Text::with_baseline(s, Point::new(x, y), style, Baseline::Top).draw(t);
}
impl View {
    pub fn draw(self, t: &mut Tile) {
        let _ = t.clear(BG);
        text(t, 16, 15, "AI Passport", Color::WHITE, true);
        text(t, 180, 19, "MOTION", MINT, false);
        for (x, c) in [(16, Color::RED), (86, Color::GREEN), (156, Color::BLUE)] {
            rect(t, x, 46, 68, 3, c);
        }
        text(t, 16, 64, "MIC / SPEAKER", SOFT, false);
        let (label, c) = if self.audio {
            ("READY", MINT)
        } else {
            ("OFFLINE", GOLD)
        };
        text(t, 175, 64, label, c, false);
        for i in 0..26 {
            rect(
                t,
                16 + i * 8,
                85,
                6,
                14,
                if i * 100 < i32::from(self.level) * 26 {
                    MINT
                } else {
                    LINE
                },
            );
        }
        text(t, 16, 118, "GYROSCOPE", SOFT, false);
        if self.axes.is_some() {
            text(t, 175, 118, "DEG / S", MINT, false)
        } else {
            text(t, 175, 118, "NO DATA", GOLD, false)
        }
        for (i, name) in ["X", "Y", "Z"].iter().enumerate() {
            let y = 142 + 19 * i as i32;
            text(t, 16, y, name, Color::WHITE, false);
            rect(t, 36, y + 5, 188, 3, LINE);
            rect(t, 129, y + 2, 2, 9, SOFT);
            if let Some(axes) = self.axes {
                let d = i32::from(axes[i]).clamp(-180, 180) * 92 / 180;
                rect(t, 128 + d, y + 2, 4, 9, MINT);
            }
        }
        rect(t, 16, 210, 208, 1, LINE);
        text(t, 16, 224, "LIGHT", SOFT, false);
        rect(t, 66, 228, 158, 5, LINE);
        rect(t, 66, 228, u32::from(self.light) * 158 / 100, 5, MINT);
        for (i, (key, name)) in [(Key::Up, "UP"), (Key::Down, "DOWN"), (Key::Ok, "OK")]
            .iter()
            .enumerate()
        {
            let x = 16 + i as i32 * 71;
            let on = self.key == Some(*key);
            rect(t, x, 252, 66, 28, if on { MINT } else { LINE });
            text(
                t,
                x + 33 - name.len() as i32 * 7 / 2,
                259,
                name,
                if on { BG } else { Color::WHITE },
                false,
            );
        }
        text(t, 16, 292, "UP/DOWN Light    OK Play tone", SOFT, false);
    }
}

/// Screen for the BLE microphone app.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MicView {
    pub mode: Mode,
    pub notice: Option<MicNotice>,
    pub battery: Option<BatteryReading>,
    pub keyboard: bool,
    pub mouse: MouseStatus,
    pub pairing_code: Option<u32>,
    pub light: u8,
    pub audio: bool,
    pub level: u8,
    pub state: LinkState,
    pub armed: bool,
    pub subscribed: bool,
    pub seq: u16,
    pub dropped: u32,
    pub key: Option<Key>,
}
impl Default for MicView {
    fn default() -> Self {
        Self {
            mode: Mode::Hardware,
            notice: None,
            battery: None,
            keyboard: false,
            mouse: MouseStatus::NoHost,
            pairing_code: None,
            light: 40,
            audio: false,
            level: 0,
            state: LinkState::Advertising,
            armed: false,
            subscribed: false,
            seq: 0,
            dropped: 0,
            key: None,
        }
    }
}
impl MicView {
    pub fn draw(self, t: &mut Tile) {
        let _ = t.clear(BG);
        text(t, 16, 15, "AI Passport", Color::WHITE, true);
        let mode_name = match self.mode {
            Mode::Hardware => "HW 1/4",
            Mode::Microphone => "MIC 2/4",
            Mode::VoiceInput => "VOICE 3/4",
            Mode::AirMouse => "MOUSE 4/4",
        };
        text(t, 147, 19, mode_name, MINT, false);
        for (x, c) in [(16, Color::RED), (86, Color::GREEN), (156, Color::BLUE)] {
            rect(t, x, 46, 68, 3, c);
        }
        if let Some(code) = self.pairing_code {
            let mut digits = heapless::String::<6>::new();
            let _ = write!(digits, "{:06}", code);
            text(t, 16, 80, "BLUETOOTH PAIRING", GOLD, false);
            text(t, 16, 120, &digits, Color::WHITE, true);
            text(t, 16, 160, "Check this code on Mac", SOFT, false);
            text(t, 16, 185, "If it matches, press OK", MINT, false);
            return;
        }
        match self.mode {
            Mode::Hardware => {
                self.draw_hardware(t);
                return;
            }
            Mode::Microphone => {
                self.draw_mic_notice(t);
                return;
            }
            Mode::AirMouse => {
                self.draw_mouse(t);
                return;
            }
            Mode::VoiceInput => (),
        }
        text(t, 16, 66, "KEYBOARD", SOFT, false);
        text(
            t,
            150,
            66,
            if self.keyboard { "READY" } else { "WAITING" },
            if self.keyboard { MINT } else { GOLD },
            false,
        );
        text(t, 16, 103, "MAC VOICE INPUT", Color::WHITE, true);
        text(t, 16, 139, "UP     F13 / Mac shortcut", SOFT, false);
        text(t, 16, 162, "DOWN   F14 / Mac shortcut", SOFT, false);
        text(t, 16, 185, "OK     Return / Enter", MINT, false);
        text(t, 16, 216, "Audio: Mac selected input", SOFT, false);
        for (i, (key, name)) in [(Key::Up, "F13"), (Key::Down, "F14"), (Key::Ok, "ENTER")]
            .iter()
            .enumerate()
        {
            let x = 16 + i as i32 * 71;
            let on = self.key == Some(*key);
            rect(t, x, 252, 66, 28, if on { MINT } else { LINE });
            text(
                t,
                x + 33 - name.len() as i32 * 7 / 2,
                259,
                name,
                if on { BG } else { Color::WHITE },
                false,
            );
        }
        text(t, 16, 287, "UP/DOWN Macro   OK Enter", SOFT, false);
        text(t, 16, 305, "HOLD OK: next mode", SOFT, false);
    }

    fn draw_mouse(self, t: &mut Tile) {
        let (label, color) = match self.mouse {
            MouseStatus::NoHost => ("NO MOUSE LINK", GOLD),
            MouseStatus::NoSensor => ("IMU OFFLINE", GOLD),
            MouseStatus::Paused => ("PAUSED", GOLD),
            MouseStatus::Calibrating => ("HOLD STILL 1 SEC", GOLD),
            MouseStatus::Tracking => ("TRACKING", MINT),
        };
        text(t, 16, 72, "AIR MOUSE", Color::WHITE, true);
        text(t, 16, 110, label, color, false);
        text(t, 16, 151, "Screen up, top forward", SOFT, false);
        text(t, 16, 174, "Turn left/right, tilt up/down", SOFT, false);
        text(t, 16, 211, "UP     Left click", SOFT, false);
        text(t, 16, 234, "DOWN   Right click", SOFT, false);
        text(t, 16, 266, "OK     Pause / resume", MINT, false);
        text(t, 16, 302, "HOLD OK: next mode", SOFT, false);
    }

    fn draw_hardware(self, t: &mut Tile) {
        text(t, 16, 66, "BATTERY", SOFT, false);
        if let Some(battery) = self.battery {
            let mut value = heapless::String::<16>::new();
            let _ = write!(value, "{}%", battery.percent);
            text(t, 16, 94, &value, Color::WHITE, true);
            rect(t, 16, 124, 208, 10, LINE);
            rect(t, 16, 124, u32::from(battery.percent) * 208 / 100, 10, MINT);
            value.clear();
            let _ = write!(value, "{} mV", battery.millivolts);
            text(t, 16, 150, &value, SOFT, false);
        } else {
            text(t, 16, 100, "UNAVAILABLE", GOLD, true);
            text(t, 16, 135, "Waiting for fuel gauge", SOFT, false);
        }
        text(t, 16, 193, "SCREEN BRIGHTNESS", SOFT, false);
        let mut light = heapless::String::<8>::new();
        let _ = write!(light, "{}%", self.light);
        text(t, 174, 193, &light, MINT, false);
        rect(t, 16, 221, 208, 8, LINE);
        rect(t, 16, 221, u32::from(self.light) * 208 / 100, 8, MINT);
        text(
            t,
            16,
            252,
            "UP: brighter  DOWN: dimmer",
            Color::WHITE,
            false,
        );
        text(t, 16, 277, "Microphone is muted", SOFT, false);
        text(t, 16, 302, "HOLD OK: next mode", SOFT, false);
    }

    fn draw_mic_notice(self, t: &mut Tile) {
        let (label, color) = match self.notice {
            Some(MicNotice::Enabled) if !self.armed => ("MIC OFF", GOLD),
            Some(MicNotice::Enabled) if self.state == LinkState::Streaming && self.audio => {
                ("MIC ON", MINT)
            }
            Some(MicNotice::Enabled) => ("STARTING...", GOLD),
            Some(MicNotice::Disabled) => ("MIC OFF", GOLD),
            Some(MicNotice::NoReceiver) => ("NO RECEIVER", GOLD),
            Some(MicNotice::AudioOffline) => ("MIC OFFLINE", GOLD),
            None => return,
        };
        text(t, 120 - label.len() as i32 * 5, 125, label, color, true);
        text(t, 16, 178, "Screen off after 2 seconds", SOFT, false);
        text(t, 16, 277, "OK: microphone on / off", SOFT, false);
        text(t, 16, 302, "HOLD OK: next mode", SOFT, false);
    }
}

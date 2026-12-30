use crate::{
    air_mouse::Status as MouseStatus,
    mic::LinkState,
    modes::{DeviceSettings, MicNotice, Mode, SettingsItem, SettingsState, VoicePhase},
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

/// Screen for the BLE microphone & air-mouse product app.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MicView {
    pub mode: Mode,
    pub settings: DeviceSettings,
    pub settings_ui: Option<SettingsState>,
    pub notice: Option<MicNotice>,
    pub voice: VoicePhase,
    pub battery: Option<BatteryReading>,
    pub keyboard: bool,
    pub mouse: MouseStatus,
    pub pairing_code: Option<u32>,
    pub audio: bool,
    pub state: LinkState,
    pub armed: bool,
    pub subscribed: bool,
    pub key: Option<Key>,
}
impl Default for MicView {
    fn default() -> Self {
        Self {
            mode: Mode::Skydive,
            settings: DeviceSettings::DEFAULT,
            settings_ui: None,
            notice: None,
            voice: VoicePhase::Idle,
            battery: None,
            keyboard: false,
            mouse: MouseStatus::NoHost,
            pairing_code: None,
            audio: false,
            state: LinkState::Advertising,
            armed: false,
            subscribed: false,
            key: None,
        }
    }
}
impl MicView {
    pub fn draw(self, t: &mut Tile) {
        let _ = t.clear(BG);
        let title = if self.settings_ui.is_some() {
            "SETTINGS"
        } else {
            match self.mode {
                Mode::Skydive => "SKYDIVE",
                Mode::Autonomous => "AUTO",
            }
        };
        text(t, 16, 15, title, Color::WHITE, true);
        self.draw_battery_badge(t);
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
        if let Some(state) = self.settings_ui {
            self.draw_settings(t, state);
            return;
        }
        match self.mode {
            Mode::Skydive => self.draw_skydive(t),
            Mode::Autonomous => self.draw_autonomous(t),
        }
    }

    fn draw_battery_badge(self, t: &mut Tile) {
        let mut badge = heapless::String::<10>::new();
        let color = if let Some(b) = self.battery {
            let _ = write!(badge, "BAT {}%", b.percent);
            if b.percent < 20 { GOLD } else { MINT }
        } else {
            let _ = write!(badge, "BAT --%");
            GOLD
        };
        let x = 224 - badge.len() as i32 * 7;
        text(t, x, 19, &badge, color, false);
    }

    fn draw_key_bar(self, t: &mut Tile, labels: [(Key, &str); 3]) {
        for (i, (key, name)) in labels.iter().enumerate() {
            let x = 16 + i as i32 * 71;
            let on = self.key == Some(*key);
            rect(t, x, 278, 66, 28, if on { MINT } else { LINE });
            text(
                t,
                x + 33 - name.len() as i32 * 7 / 2,
                285,
                name,
                if on { BG } else { Color::WHITE },
                false,
            );
        }
    }

    fn draw_skydive(self, t: &mut Tile) {
        text(t, 16, 66, "KEYBOARD", SOFT, false);
        text(
            t,
            150,
            66,
            if self.keyboard { "READY" } else { "WAITING" },
            if self.keyboard { MINT } else { GOLD },
            false,
        );
        let (mic_tag, mic_tag_color, banner, banner_color) = match self.notice {
            Some(MicNotice::NoReceiver) => ("NO RECV", GOLD, "NO RECEIVER", GOLD),
            Some(MicNotice::AudioOffline) => ("OFFLINE", GOLD, "MIC OFFLINE", GOLD),
            _ if self.armed && self.state == LinkState::Streaming && self.audio => {
                ("LIVE", MINT, "MIC ON", MINT)
            }
            _ if self.armed => ("WAKING", GOLD, "STARTING...", GOLD),
            _ if !self.audio => ("OFFLINE", GOLD, "MIC OFFLINE", GOLD),
            _ => ("SLEEP", SOFT, "MIC SLEEP", Color::WHITE),
        };
        text(t, 16, 92, "MICROPHONE", SOFT, false);
        text(t, 150, 92, mic_tag, mic_tag_color, false);
        text(t, 16, 126, banner, banner_color, true);
        rect(t, 16, 162, 208, 1, LINE);
        text(t, 16, 178, "UP     F13 / Skydive", Color::WHITE, false);
        text(t, 16, 202, "DOWN   Mic on / sleep", MINT, false);
        text(t, 16, 226, "2xOK   Autonomous mode", SOFT, false);
        text(t, 16, 248, "Hold OK 2s   Settings", SOFT, false);
        self.draw_key_bar(
            t,
            [(Key::Up, "F13"), (Key::Down, "MIC"), (Key::Ok, "2xMODE")],
        );
    }

    fn draw_autonomous(self, t: &mut Tile) {
        let (mouse_label, mouse_color) = match self.mouse {
            MouseStatus::NoHost => ("NO MOUSE LINK", GOLD),
            MouseStatus::NoSensor => ("IMU OFFLINE", GOLD),
            MouseStatus::Paused => ("PAUSED", GOLD),
            MouseStatus::Calibrating => ("HOLD STILL 1S", GOLD),
            MouseStatus::Tracking => ("TRACKING", MINT),
        };
        text(t, 16, 64, "MOUSE", SOFT, false);
        text(t, 92, 64, mouse_label, mouse_color, false);

        let (voice_label, voice_color) = match self.notice {
            Some(MicNotice::NoReceiver) => ("NO RECEIVER", GOLD),
            Some(MicNotice::AudioOffline) => ("MIC OFFLINE", GOLD),
            Some(MicNotice::NoKeyboard) => ("NO KEYBOARD", GOLD),
            _ => match self.voice {
                VoicePhase::Starting => ("STARTING...", GOLD),
                VoicePhase::Active => ("DICTATING", MINT),
                VoicePhase::Stopping => ("FINISHING...", GOLD),
                VoicePhase::Idle => ("MIC SLEEP", SOFT),
            },
        };
        text(t, 16, 90, "VOICE", SOFT, false);
        text(t, 92, 90, voice_label, voice_color, false);
        rect(t, 16, 116, 208, 1, LINE);
        text(t, 16, 130, "UP     Left click", Color::WHITE, false);
        text(t, 16, 152, "2xUP   Pause / resume", SOFT, false);
        text(t, 16, 176, "DOWN   F14 + Mic toggle", MINT, false);
        text(t, 16, 200, "OK     Return / Enter", Color::WHITE, false);
        text(t, 16, 224, "2xOK   Skydive mode", SOFT, false);
        text(t, 16, 246, "Hold OK 2s   Settings", SOFT, false);
        self.draw_key_bar(
            t,
            [(Key::Up, "CLICK"), (Key::Down, "F14+M"), (Key::Ok, "ENTER")],
        );
    }

    fn draw_settings(self, t: &mut Tile, state: SettingsState) {
        text(t, 16, 62, "BATTERY", SOFT, false);
        if let Some(battery) = self.battery {
            let mut pct = heapless::String::<8>::new();
            let _ = write!(pct, "{}%", battery.percent);
            text(t, 16, 82, &pct, Color::WHITE, true);
            let mut mv = heapless::String::<12>::new();
            let _ = write!(mv, "{} mV", battery.millivolts);
            text(t, 92, 87, &mv, SOFT, false);
            rect(t, 16, 110, 208, 8, LINE);
            rect(
                t,
                16,
                110,
                u32::from(battery.percent) * 208 / 100,
                8,
                if battery.percent < 20 { GOLD } else { MINT },
            );
        } else {
            text(t, 16, 84, "UNAVAILABLE", GOLD, true);
        }
        rect(t, 16, 130, 208, 1, LINE);

        let bright_sel = state.selected == SettingsItem::Brightness;
        let bright_edit = bright_sel && state.editing;
        if bright_sel {
            rect(t, 12, 142, 216, 48, LINE);
        }
        text(
            t,
            20,
            150,
            "BRIGHTNESS",
            if bright_sel { Color::WHITE } else { SOFT },
            false,
        );
        let mut light = heapless::String::<12>::new();
        if bright_edit {
            let _ = write!(light, "[{}%]", self.settings.brightness);
        } else {
            let _ = write!(light, "{}%", self.settings.brightness);
        }
        text(
            t,
            220 - light.len() as i32 * 7,
            150,
            &light,
            if bright_edit {
                GOLD
            } else if bright_sel {
                MINT
            } else {
                Color::WHITE
            },
            false,
        );
        rect(t, 20, 174, 200, 6, BG);
        rect(
            t,
            20,
            174,
            u32::from(self.settings.brightness) * 200 / 100,
            6,
            if bright_edit { GOLD } else { MINT },
        );

        let sleep_sel = state.selected == SettingsItem::AutoSleep;
        let sleep_edit = sleep_sel && state.editing;
        if sleep_sel {
            rect(t, 12, 200, 216, 40, LINE);
        }
        text(
            t,
            20,
            213,
            "AUTO SLEEP",
            if sleep_sel { Color::WHITE } else { SOFT },
            false,
        );
        let mut sleep = heapless::String::<12>::new();
        if sleep_edit {
            let _ = write!(sleep, "[{}s]", self.settings.sleep_secs);
        } else {
            let _ = write!(sleep, "{}s", self.settings.sleep_secs);
        }
        text(
            t,
            220 - sleep.len() as i32 * 7,
            213,
            &sleep,
            if sleep_edit {
                GOLD
            } else if sleep_sel {
                MINT
            } else {
                Color::WHITE
            },
            false,
        );

        rect(t, 16, 252, 208, 1, LINE);
        if state.editing {
            text(t, 16, 264, "UP/DN  Adjust value", GOLD, false);
            text(t, 16, 284, "OK     Confirm & save", MINT, false);
        } else {
            text(t, 16, 264, "UP/DN  Select setting", Color::WHITE, false);
            text(t, 16, 284, "OK     Edit value", MINT, false);
        }
        text(t, 16, 304, "Hold OK 2s: Exit (20s auto)", SOFT, false);
    }
}

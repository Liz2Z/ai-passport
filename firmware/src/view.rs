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
use passport_core::{Key, Tile};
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

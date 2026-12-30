//! Portable contract between applications and the board runtime.
#![no_std]
#![forbid(unsafe_code)]
pub mod adpcm;
pub mod health;
pub mod input;
pub mod screen;
pub use input::{Key, KeyEvent};
pub use screen::Tile;

pub const RATE: u32 = 16_000;
pub const FRAMES: usize = 320;
pub type Pcm = [i16; FRAMES];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub acceleration_g: [f32; 3],
    pub gyro_dps: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryReading {
    pub percent: u8,
    pub millivolts: u16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Key(KeyEvent),
    /// Motion sample and monotonic microseconds since boot.
    Motion(Sample, u64),
    MotionLost,
    Audio(bool),
    /// None clears unavailable or invalid fuel-gauge readings.
    Battery(Option<BatteryReading>),
    /// Monotonic milliseconds since boot, delivered at 10 Hz.
    Tick(u64),
}

/// All callbacks run on the same thread. Keep them bounded and nonblocking.
/// The renderer calls draw once per strip. Freeze the view in begin_frame.
pub trait Application {
    fn event(&mut self, event: Event);
    fn capture(&mut self, _input: &Pcm) {}
    fn render(&mut self, _output: &mut Pcm) {}
    fn brightness(&self) -> u8 {
        40
    }
    fn volume(&self) -> u8 {
        0
    }
    /// Return false to put the audio codec and I2S clocks into hardware sleep.
    fn audio_active(&self) -> bool {
        true
    }
    fn begin_frame(&mut self) -> bool;
    fn draw(&self, tile: &mut Tile);
}

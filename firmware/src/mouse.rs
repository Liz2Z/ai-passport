//! Relative HID mouse reports. Motion is coalesced; clicks keep both edges.
use crate::air_mouse::MouseConfig;
use core::cell::{Cell, RefCell};
use heapless::Deque;

pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub type Report = [u8; 3];

pub struct MouseLink {
    clicks: RefCell<Deque<Report, 16>>,
    delta: Cell<[i16; 2]>,
    ready: Cell<bool>,
    config: Cell<MouseConfig>,
}

impl Default for MouseLink {
    fn default() -> Self {
        Self::new()
    }
}

impl MouseLink {
    pub const fn new() -> Self {
        Self {
            clicks: RefCell::new(Deque::new()),
            delta: Cell::new([0; 2]),
            ready: Cell::new(false),
            config: Cell::new(MouseConfig::DEFAULT),
        }
    }

    pub fn config(&self) -> MouseConfig {
        self.config.get()
    }

    pub fn set_config(&self, config: MouseConfig) {
        self.config.set(config);
    }

    pub fn ready(&self) -> bool {
        self.ready.get()
    }

    pub fn set_ready(&self, ready: bool) {
        if self.ready.replace(ready) != ready {
            self.clear();
        }
    }

    /// No movement backlog: congestion drops excess displacement instead of
    /// moving the pointer long after the user stops turning the device.
    pub fn move_by(&self, x: i8, y: i8) {
        if self.ready() {
            let [old_x, old_y] = self.delta.get();
            self.delta.set([
                (old_x + i16::from(x)).clamp(-127, 127),
                (old_y + i16::from(y)).clamp(-127, 127),
            ]);
        }
    }

    pub fn tap(&self, button: u8) {
        if !self.ready() || !matches!(button, LEFT | RIGHT) {
            return;
        }
        self.clear_motion();
        let mut clicks = self.clicks.borrow_mut();
        if clicks.capacity() - clicks.len() >= 2 {
            let _ = clicks.push_back([button, 0, 0]);
            let _ = clicks.push_back([0; 3]);
        }
    }

    pub fn pop(&self) -> Option<Report> {
        if let Some(click) = self.clicks.borrow_mut().pop_front() {
            return Some(click);
        }
        let [x, y] = self.delta.replace([0; 2]);
        (x != 0 || y != 0).then_some([0, x as i8 as u8, y as i8 as u8])
    }

    pub fn clear_motion(&self) {
        self.delta.set([0; 2]);
    }

    /// Release buttons on mode changes and after a host reconnects.
    pub fn clear(&self) {
        self.clear_motion();
        let mut clicks = self.clicks.borrow_mut();
        clicks.clear();
        if self.ready() {
            let _ = clicks.push_back([0; 3]);
        }
    }
}

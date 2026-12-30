//! Application-owned one-shot macro buttons. Mac users map F13/F14 locally.
use core::cell::{Cell, RefCell};
use heapless::Deque;

pub const F13: u8 = 0x68;
pub const F14: u8 = 0x69;
pub const ENTER: u8 = 0x28;
pub type Report = [u8; 8];

pub struct KeyboardLink {
    reports: RefCell<Deque<Report, 16>>,
    ready: Cell<bool>,
    pairing_code: Cell<Option<u32>>,
    confirmed: Cell<bool>,
}

impl Default for KeyboardLink {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyboardLink {
    pub const fn new() -> Self {
        Self {
            reports: RefCell::new(Deque::new()),
            ready: Cell::new(false),
            pairing_code: Cell::new(None),
            confirmed: Cell::new(false),
        }
    }

    /// Reserve the press AND release together. A full queue drops a whole tap.
    pub fn tap(&self, usage: u8) {
        if !self.ready.get() {
            return;
        }
        let mut reports = self.reports.borrow_mut();
        if reports.capacity() - reports.len() >= 2 {
            let _ = reports.push_back([0, 0, usage, 0, 0, 0, 0, 0]);
            let _ = reports.push_back([0; 8]);
        }
    }

    pub fn pop(&self) -> Option<Report> {
        self.reports.borrow_mut().pop_front()
    }

    pub fn ready(&self) -> bool {
        self.ready.get()
    }

    pub fn set_ready(&self, ready: bool) {
        if self.ready.replace(ready) != ready {
            let mut reports = self.reports.borrow_mut();
            reports.clear();
            if ready {
                // Release any key the host may remember from the last session.
                let _ = reports.push_back([0; 8]);
            }
        }
    }

    pub fn pairing_code(&self) -> Option<u32> {
        self.pairing_code.get()
    }

    pub fn set_pairing_code(&self, code: Option<u32>) {
        self.pairing_code.set(code);
        self.confirmed.set(false);
        self.set_ready(false);
    }

    pub fn confirm_pairing(&self) {
        self.confirmed.set(true);
    }

    pub fn take_confirmation(&self) -> bool {
        self.confirmed.replace(false)
    }

    pub fn reset(&self) {
        self.set_ready(false);
        self.set_pairing_code(None);
        self.reports.borrow_mut().clear();
    }
}

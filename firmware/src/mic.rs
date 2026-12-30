//! Portable state shared between the mic application and the BLE transport.
//!
//! Everything runs on one core and one executor thread. The audio service
//! borrows the application while the BLE loop only touches this link, and no
//! borrow spans an await, so interior mutability is sufficient.
#![forbid(unsafe_code)]
use crate::modes::DeviceSettings;
use core::cell::{Cell, RefCell};
use passport_core::adpcm::{Block, FRAME_BYTES, Frame};

/// Frames buffered between the audio service and the BLE transport.
pub const QUEUE: usize = 8;

/// Coarse transport state for the user interface and the status value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    /// Advertising, waiting for a host.
    Advertising,
    /// Connected but not streaming.
    Connected,
    /// Connected, subscribed and armed: audio is leaving the device.
    Streaming,
}

/// Single-producer (audio service) single-consumer (BLE task) frame pump.
///
/// `push_block` drops the oldest frame when full so live audio stays fresh;
/// the receiver hides the sequence gap.
pub struct MicLink {
    pub keyboard: crate::keyboard::KeyboardLink,
    pub mouse: crate::mouse::MouseLink,
    slots: RefCell<[Frame; QUEUE]>,
    head: Cell<usize>,
    tail: Cell<usize>,
    dropped: Cell<u32>,
    seq: Cell<u16>,
    state: Cell<LinkState>,
    subscribed: Cell<bool>,
    armed: Cell<bool>,
    loaded_settings: Cell<Option<DeviceSettings>>,
    pending_settings: Cell<Option<DeviceSettings>>,
}
impl Default for MicLink {
    fn default() -> Self {
        Self::new()
    }
}
impl MicLink {
    pub const fn new() -> Self {
        Self {
            keyboard: crate::keyboard::KeyboardLink::new(),
            mouse: crate::mouse::MouseLink::new(),
            slots: RefCell::new([[0; FRAME_BYTES]; QUEUE]),
            head: Cell::new(0),
            tail: Cell::new(0),
            dropped: Cell::new(0),
            seq: Cell::new(0),
            state: Cell::new(LinkState::Advertising),
            subscribed: Cell::new(false),
            armed: Cell::new(false),
            loaded_settings: Cell::new(None),
            pending_settings: Cell::new(None),
        }
    }
    /// Queue one encoded block. Stamps the next sequence number.
    pub fn push_block(&self, block: &Block) {
        let mut slots = self.slots.borrow_mut();
        if self.head.get().wrapping_sub(self.tail.get()) >= QUEUE {
            // Drop the oldest frame and account it.
            self.tail.set(self.tail.get().wrapping_add(1));
            self.dropped.set(self.dropped.get().saturating_add(1));
        }
        let seq = self.seq.get().wrapping_add(1);
        self.seq.set(seq);
        let head = self.head.get();
        passport_core::adpcm::frame(seq, block, &mut slots[head % QUEUE]);
        self.head.set(head.wrapping_add(1));
    }
    /// Take the oldest frame, if any.
    pub fn pop_frame(&self, out: &mut Frame) -> bool {
        let slots = self.slots.borrow_mut();
        if self.head.get() == self.tail.get() {
            return false;
        }
        let tail = self.tail.get();
        *out = slots[tail % QUEUE];
        self.tail.set(tail.wrapping_add(1));
        true
    }
    /// Discard queued frames without resetting the sequence counter.
    pub fn clear_queue(&self) {
        self.tail.set(self.head.get());
    }
    /// Frames lost to a full queue since boot.
    pub fn dropped(&self) -> u32 {
        self.dropped.get()
    }
    /// Sequence number of the last queued frame.
    pub fn seq(&self) -> u16 {
        self.seq.get()
    }
    pub fn state(&self) -> LinkState {
        self.state.get()
    }
    /// Transport-owned. Also shown on the screen and in the status value.
    pub fn set_link_state(&self, state: LinkState) {
        self.state.set(state);
    }
    /// The host subscribed to the audio characteristic (CCCD written to 1).
    pub fn subscribed(&self) -> bool {
        self.subscribed.get()
    }
    pub fn set_subscribed(&self, on: bool) {
        self.subscribed.set(on);
    }
    /// The user allowed audio to leave the device (OK key on a connection).
    pub fn armed(&self) -> bool {
        self.armed.get()
    }
    pub fn set_armed(&self, on: bool) {
        self.armed.set(on);
    }
    /// Publish settings loaded from NVS on boot so the application adopts them.
    pub fn set_loaded_settings(&self, settings: DeviceSettings) {
        self.loaded_settings.set(Some(settings));
    }
    pub fn take_loaded_settings(&self) -> Option<DeviceSettings> {
        self.loaded_settings.take()
    }
    /// Queue updated settings for persistence in NVS.
    pub fn save_settings(&self, settings: DeviceSettings) {
        self.pending_settings.set(Some(settings));
    }
    pub fn has_settings_save(&self) -> bool {
        self.pending_settings.get().is_some()
    }
    pub fn take_settings_save(&self) -> Option<DeviceSettings> {
        self.pending_settings.take()
    }
    /// Drop per-connection decisions. Called when advertising restarts.
    pub fn reset_session(&self) {
        self.keyboard.reset();
        self.mouse.set_ready(false);
        self.mouse.clear();
        self.clear_queue();
        self.set_subscribed(false);
        self.set_armed(false);
        self.set_link_state(LinkState::Advertising);
    }
}

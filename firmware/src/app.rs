//! Two-mode product application (Skydive & Autonomous) plus persistent Settings.
use crate::{
    air_mouse, keyboard,
    mic::MicLink,
    modes::{DeviceSettings, MicNotice, Mode, SettingsItem, SettingsState, VoiceSession},
    mouse, view,
};
use passport_core::{Application, Event, Key, KeyEvent, Pcm, Tile, adpcm};

/// Compensates for 100 ms Tick quantization so physical double-clicks always
/// have at least ~300 ms between release and the second press.
const DOUBLE_CLICK_MS: u64 = 350;
const HOLD_SETTINGS_MS: u64 = 2_000;
const SETTINGS_TIMEOUT_MS: u64 = 20_000;
const NOTICE_MS: u64 = 2_500;
/// Warm-up delay so ES8311 wakes from hardware sleep and streams frames into
/// BlackHole before F14 triggers WeChat Input Method.
const VOICE_START_F14_DELAY_MS: u64 = 250;
/// Tail delays so the last spoken words reach BlackHole before F14 stops the
/// IME and trailing IME reads finish before hardware mic sleep.
const VOICE_STOP_F14_DELAY_MS: u64 = 150;
const VOICE_STOP_MUTE_DELAY_MS: u64 = 350;

/// Two-mode product application (Skydive & Autonomous) plus persistent Settings.
pub struct MicApp<'a> {
    link: &'a MicLink,
    live: view::MicView,
    frame: Option<view::MicView>,
    block: adpcm::Block,
    now: u64,
    settings: DeviceSettings,
    settings_saved: DeviceSettings,
    settings_ui: Option<SettingsState>,
    settings_idle_until: u64,
    awake_until: u64,
    was_pairing: bool,
    notice_until: u64,
    mouse: air_mouse::AirMouse,
    user_mouse_paused: bool,
    voice: VoiceSession,
    ok_hold_start: Option<u64>,
    ok_long_seen: bool,
    ok_consumed: bool,
    ok_pending_until: Option<u64>,
    up_long_seen: bool,
    up_consumed: bool,
    up_pending_until: Option<u64>,
}

impl<'a> MicApp<'a> {
    pub fn new(link: &'a MicLink) -> Self {
        let settings = DeviceSettings::DEFAULT;
        Self {
            link,
            live: view::MicView::default(),
            frame: None,
            block: [0; adpcm::BLOCK_BYTES],
            now: 0,
            settings,
            settings_saved: settings,
            settings_ui: None,
            settings_idle_until: 0,
            awake_until: settings.sleep_ms(),
            was_pairing: false,
            notice_until: 0,
            mouse: air_mouse::AirMouse::default(),
            user_mouse_paused: false,
            voice: VoiceSession::Idle,
            ok_hold_start: None,
            ok_long_seen: false,
            ok_consumed: false,
            ok_pending_until: None,
            up_long_seen: false,
            up_consumed: false,
            up_pending_until: None,
        }
    }

    fn wake_screen(&mut self) {
        self.awake_until = self.now.saturating_add(self.settings.sleep_ms());
        if self.settings_ui.is_some() {
            self.settings_idle_until = self.now.saturating_add(SETTINGS_TIMEOUT_MS);
        }
    }

    fn set_notice(&mut self, notice: MicNotice) {
        self.live.notice = Some(notice);
        self.notice_until = self.now.saturating_add(NOTICE_MS);
    }

    fn sync_mouse_pause(&mut self) {
        let paused = self.user_mouse_paused || self.voice.is_active();
        self.mouse.set_paused(paused);
        if paused {
            self.link.mouse.clear_motion();
        }
    }

    fn refresh(&mut self) {
        if let Some(loaded) = self.link.take_loaded_settings() {
            self.settings = loaded;
            self.settings_saved = loaded;
            if self.settings_ui.is_none() && self.now < self.awake_until {
                self.awake_until = self.now.saturating_add(self.settings.sleep_ms());
            }
        }
        let pairing = self.link.keyboard.pairing_code();
        if self.was_pairing && pairing.is_none() {
            self.wake_screen();
        }
        self.was_pairing = pairing.is_some();

        // Cancel active voice session cleanly if BLE dropped, receiver
        // unsubscribed, remote stopped, or audio hardware went offline.
        if self.voice.is_active()
            && (!self.live.audio || !self.link.subscribed() || !self.link.armed())
        {
            self.mute();
            self.voice = VoiceSession::Idle;
            self.sync_mouse_pause();
        }

        self.live.state = self.link.state();
        self.live.armed = self.link.armed();
        self.live.subscribed = self.link.subscribed();
        self.live.keyboard = self.link.keyboard.ready();
        self.live.pairing_code = pairing;
        self.live.settings = self.settings;
        self.live.settings_ui = self.settings_ui;
        self.live.voice = self.voice.phase();
        self.mouse.set_config(self.link.mouse.config());
        self.mouse.set_ready(
            self.link.mouse.ready()
                && pairing.is_none()
                && self.settings_ui.is_none()
                && self.live.mode == Mode::Autonomous,
        );
        self.sync_mouse_pause();
        self.live.mouse = self.mouse.status();
    }

    fn mute(&self) {
        self.link.set_armed(false);
        self.link.clear_queue();
    }

    fn stop_audio_and_voice(&mut self) {
        self.voice = VoiceSession::Idle;
        self.mute();
        self.sync_mouse_pause();
    }

    fn persist_settings(&mut self) {
        if self.settings != self.settings_saved {
            self.settings_saved = self.settings;
            self.link.save_settings(self.settings);
        }
    }

    fn clear_pending_clicks(&mut self) {
        self.ok_pending_until = None;
        self.up_pending_until = None;
        self.up_consumed = false;
        self.up_long_seen = false;
    }

    fn flush_pending_ok(&mut self) {
        if self.ok_pending_until.take().is_some() {
            self.fire_ok_single();
        }
    }

    fn flush_pending_up(&mut self) {
        if self.up_pending_until.take().is_some() {
            self.fire_up_single();
        }
    }

    fn switch_mode(&mut self) {
        self.stop_audio_and_voice();
        self.clear_pending_clicks();
        self.link.mouse.clear();
        self.mouse.on_mode_change();
        self.user_mouse_paused = false;
        self.live.mode = self.live.mode.toggle();
        self.live.notice = None;
        self.wake_screen();
        self.refresh();
    }

    fn enter_settings(&mut self) {
        self.stop_audio_and_voice();
        self.clear_pending_clicks();
        self.link.mouse.clear();
        self.mouse.on_mode_change();
        self.live.notice = None;
        self.settings_ui = Some(SettingsState::default());
        self.settings_idle_until = self.now.saturating_add(SETTINGS_TIMEOUT_MS);
        self.refresh();
    }

    fn exit_settings(&mut self) {
        self.persist_settings();
        self.settings_ui = None;
        self.clear_pending_clicks();
        self.link.mouse.clear();
        self.mouse.on_mode_change();
        self.live.notice = None;
        self.wake_screen();
        self.refresh();
    }

    fn fire_ok_single(&mut self) {
        if self.settings_ui.is_some() || self.link.keyboard.pairing_code().is_some() {
            return;
        }
        if self.live.mode == Mode::Autonomous {
            self.link.keyboard.tap(keyboard::ENTER);
            if self.voice.is_active() {
                self.stop_audio_and_voice();
            }
        }
    }

    fn fire_up_single(&mut self) {
        if self.settings_ui.is_some() || self.link.keyboard.pairing_code().is_some() {
            return;
        }
        if self.live.mode == Mode::Autonomous {
            self.link.mouse.tap(mouse::LEFT);
        }
    }

    fn toggle_skydive_mic(&mut self) {
        if self.link.armed() {
            self.mute();
            self.set_notice(MicNotice::Disabled);
        } else if !self.live.audio {
            self.set_notice(MicNotice::AudioOffline);
        } else if !self.link.subscribed() {
            self.set_notice(MicNotice::NoReceiver);
        } else {
            self.link.clear_queue();
            self.link.set_armed(true);
            self.set_notice(MicNotice::Enabled);
        }
    }

    fn toggle_autonomous_voice(&mut self) {
        match self.voice {
            VoiceSession::Idle => {
                if !self.live.audio {
                    self.set_notice(MicNotice::AudioOffline);
                } else if !self.link.subscribed() {
                    self.set_notice(MicNotice::NoReceiver);
                } else if !self.link.keyboard.ready() {
                    self.set_notice(MicNotice::NoKeyboard);
                } else {
                    self.link.clear_queue();
                    self.link.set_armed(true);
                    self.voice = VoiceSession::Starting {
                        f14_at: self.now.saturating_add(VOICE_START_F14_DELAY_MS),
                    };
                    self.live.notice = None;
                    self.sync_mouse_pause();
                }
            }
            VoiceSession::Starting { .. } => {
                self.mute();
                self.voice = VoiceSession::Idle;
                self.sync_mouse_pause();
            }
            VoiceSession::Active => {
                self.voice = VoiceSession::Stopping {
                    f14_at: self.now.saturating_add(VOICE_STOP_F14_DELAY_MS),
                    mute_at: self.now.saturating_add(VOICE_STOP_MUTE_DELAY_MS),
                    f14_sent: false,
                };
            }
            VoiceSession::Stopping { .. } => (),
        }
    }

    fn step_voice(&mut self) {
        match self.voice {
            VoiceSession::Idle | VoiceSession::Active => (),
            VoiceSession::Starting { f14_at } => {
                if self.now >= f14_at {
                    if self.link.keyboard.ready() {
                        self.link.keyboard.tap(keyboard::F14);
                        self.voice = VoiceSession::Active;
                    } else {
                        self.mute();
                        self.voice = VoiceSession::Idle;
                        self.set_notice(MicNotice::NoKeyboard);
                        self.sync_mouse_pause();
                    }
                }
            }
            VoiceSession::Stopping {
                f14_at,
                mute_at,
                mut f14_sent,
            } => {
                if !f14_sent && self.now >= f14_at {
                    if self.link.keyboard.ready() {
                        self.link.keyboard.tap(keyboard::F14);
                    }
                    f14_sent = true;
                }
                if self.now >= mute_at {
                    self.mute();
                    self.voice = VoiceSession::Idle;
                    self.sync_mouse_pause();
                } else {
                    self.voice = VoiceSession::Stopping {
                        f14_at,
                        mute_at,
                        f14_sent,
                    };
                }
            }
        }
    }

    fn settings_press(&mut self, key: Key) {
        let Some(mut state) = self.settings_ui else {
            return;
        };
        match key {
            Key::Up | Key::Down => {
                let up = key == Key::Up;
                if state.editing {
                    match state.selected {
                        SettingsItem::Brightness => self.settings.step_brightness(up),
                        SettingsItem::AutoSleep => self.settings.step_sleep(up),
                    }
                } else {
                    state.selected = state.selected.toggle();
                }
                self.settings_ui = Some(state);
            }
            Key::Ok => {
                self.ok_hold_start = Some(self.now);
                self.ok_long_seen = false;
                self.ok_consumed = false;
            }
        }
    }

    fn key(&mut self, event: KeyEvent) {
        self.wake_screen();
        let in_autonomous = self.settings_ui.is_none() && self.live.mode == Mode::Autonomous;
        match event {
            KeyEvent::Pressed(key) => {
                self.live.key = Some(key);
                if in_autonomous {
                    self.mouse.suppress_click();
                    self.link.mouse.clear_motion();
                }
                let pairing = self.link.keyboard.pairing_code().is_some();
                if pairing {
                    if key == Key::Ok {
                        self.link.keyboard.confirm_pairing();
                        self.ok_hold_start = None;
                        self.ok_long_seen = false;
                        self.ok_consumed = true;
                        self.clear_pending_clicks();
                    }
                    return;
                }
                if self.settings_ui.is_some() {
                    self.settings_press(key);
                    return;
                }
                match key {
                    Key::Ok => {
                        self.flush_pending_up();
                        if self.ok_pending_until.take().is_some() {
                            self.ok_hold_start = None;
                            self.ok_long_seen = false;
                            self.ok_consumed = true;
                            self.switch_mode();
                        } else {
                            self.ok_hold_start = Some(self.now);
                            self.ok_long_seen = false;
                            self.ok_consumed = false;
                        }
                    }
                    Key::Up => {
                        self.flush_pending_ok();
                        match self.live.mode {
                            Mode::Skydive => self.link.keyboard.tap(keyboard::F13),
                            Mode::Autonomous => {
                                if self.up_pending_until.take().is_some() {
                                    self.up_consumed = true;
                                    self.up_long_seen = false;
                                    if self.voice.is_active() {
                                        self.user_mouse_paused = false;
                                        self.stop_audio_and_voice();
                                    } else {
                                        self.user_mouse_paused = !self.user_mouse_paused;
                                        self.sync_mouse_pause();
                                    }
                                } else {
                                    self.up_consumed = false;
                                    self.up_long_seen = false;
                                }
                            }
                        }
                    }
                    Key::Down => {
                        self.flush_pending_up();
                        self.flush_pending_ok();
                        match self.live.mode {
                            Mode::Skydive => self.toggle_skydive_mic(),
                            Mode::Autonomous => self.toggle_autonomous_voice(),
                        }
                    }
                }
            }
            KeyEvent::Released(key) => {
                if self.live.key == Some(key) {
                    self.live.key = None;
                }
                if in_autonomous {
                    self.mouse.suppress_click();
                    self.link.mouse.clear_motion();
                }
                if key == Key::Ok {
                    self.ok_hold_start = None;
                    let consumed = core::mem::take(&mut self.ok_consumed);
                    let long_seen = core::mem::take(&mut self.ok_long_seen);
                    if !consumed && !long_seen && self.link.keyboard.pairing_code().is_none() {
                        if let Some(mut state) = self.settings_ui {
                            state.editing = !state.editing;
                            self.settings_ui = Some(state);
                            if !state.editing {
                                self.persist_settings();
                            }
                        } else {
                            self.ok_pending_until = Some(self.now.saturating_add(DOUBLE_CLICK_MS));
                        }
                    }
                } else if key == Key::Up && in_autonomous {
                    let consumed = core::mem::take(&mut self.up_consumed);
                    let long_seen = core::mem::take(&mut self.up_long_seen);
                    if !consumed && !long_seen && self.link.keyboard.pairing_code().is_none() {
                        self.up_pending_until = Some(self.now.saturating_add(DOUBLE_CLICK_MS));
                    }
                }
            }
            KeyEvent::LongPress(Key::Ok) => {
                if self.ok_hold_start.is_some() {
                    self.ok_long_seen = true;
                }
            }
            KeyEvent::LongPress(Key::Up) => {
                if in_autonomous && !self.up_consumed && self.link.keyboard.pairing_code().is_none()
                {
                    self.up_long_seen = true;
                    self.up_consumed = true;
                    self.fire_up_single();
                }
            }
            KeyEvent::LongPress(Key::Down) => (),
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
                    self.stop_audio_and_voice();
                }
            }
            Event::Battery(reading) => self.live.battery = reading,
            Event::Motion(sample, now_us) => {
                if self.settings_ui.is_none() && self.live.mode == Mode::Autonomous {
                    self.mouse.set_config(self.link.mouse.config());
                    self.mouse.set_ready(
                        self.link.mouse.ready() && self.link.keyboard.pairing_code().is_none(),
                    );
                    self.sync_mouse_pause();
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
                if let Some(start) = self.ok_hold_start
                    && self.now.saturating_sub(start) >= HOLD_SETTINGS_MS
                {
                    self.ok_hold_start = None;
                    self.ok_consumed = true;
                    if self.link.keyboard.pairing_code().is_none() {
                        if self.settings_ui.is_some() {
                            self.exit_settings();
                        } else {
                            self.enter_settings();
                        }
                    }
                }
                if self.settings_ui.is_some() && self.now >= self.settings_idle_until {
                    self.exit_settings();
                }
                if self.settings_ui.is_none() {
                    if self.ok_pending_until.is_some_and(|until| self.now >= until) {
                        self.ok_pending_until = None;
                        self.fire_ok_single();
                    }
                    if self.up_pending_until.is_some_and(|until| self.now >= until) {
                        self.up_pending_until = None;
                        self.fire_up_single();
                    }
                }
                self.step_voice();
                if self.now >= self.notice_until {
                    self.live.notice = None;
                }
                self.refresh();
            }
        }
    }
    fn capture(&mut self, input: &Pcm) {
        if !self.live.audio || self.settings_ui.is_some() {
            return;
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
        if self.settings_ui.is_some()
            || self.link.keyboard.pairing_code().is_some()
            || self.now < self.awake_until
        {
            self.settings.brightness
        } else {
            0
        }
    }
    fn volume(&self) -> u8 {
        0
    }
    fn audio_active(&self) -> bool {
        self.link.armed() && self.link.subscribed() && self.settings_ui.is_none()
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

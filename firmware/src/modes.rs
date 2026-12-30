//! Product modes, device settings, and user feedback, independent of board drivers.

pub const SETTINGS_BYTES: usize = 4;
const SETTINGS_VERSION: u8 = 1;
pub const SLEEP_STEPS_SECS: [u8; 6] = [5, 10, 15, 20, 30, 60];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Skydive,
    Autonomous,
}

impl Mode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Skydive => Self::Autonomous,
            Self::Autonomous => Self::Skydive,
        }
    }
}

/// Persistent user-adjustable screen settings stored in NVS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceSettings {
    /// Backlight brightness percentage: 10..=100 in 10% steps.
    pub brightness: u8,
    /// Auto screen-off inactivity timeout in seconds (from `SLEEP_STEPS_SECS`).
    pub sleep_secs: u8,
}

impl DeviceSettings {
    pub const DEFAULT: Self = Self {
        brightness: 40,
        sleep_secs: 10,
    };

    pub const fn to_bytes(self) -> [u8; SETTINGS_BYTES] {
        [SETTINGS_VERSION, self.brightness, self.sleep_secs, 0]
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != SETTINGS_BYTES || bytes[0] != SETTINGS_VERSION {
            return None;
        }
        let brightness = bytes[1];
        let sleep_secs = bytes[2];
        if !(10..=100).contains(&brightness)
            || !brightness.is_multiple_of(10)
            || !SLEEP_STEPS_SECS.contains(&sleep_secs)
        {
            return None;
        }
        Some(Self {
            brightness,
            sleep_secs,
        })
    }

    pub fn sleep_ms(self) -> u64 {
        u64::from(self.sleep_secs) * 1000
    }

    pub fn step_brightness(&mut self, up: bool) {
        self.brightness = if up {
            (self.brightness + 10).min(100)
        } else {
            self.brightness.saturating_sub(10).max(10)
        };
    }

    pub fn step_sleep(&mut self, up: bool) {
        let idx = SLEEP_STEPS_SECS
            .iter()
            .position(|&s| s == self.sleep_secs)
            .unwrap_or(1);
        let next = if up {
            (idx + 1).min(SLEEP_STEPS_SECS.len() - 1)
        } else {
            idx.saturating_sub(1)
        };
        self.sleep_secs = SLEEP_STEPS_SECS[next];
    }
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsItem {
    #[default]
    Brightness,
    AutoSleep,
}

impl SettingsItem {
    pub fn toggle(self) -> Self {
        match self {
            Self::Brightness => Self::AutoSleep,
            Self::AutoSleep => Self::Brightness,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SettingsState {
    pub selected: SettingsItem,
    pub editing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicNotice {
    Enabled,
    Disabled,
    NoReceiver,
    AudioOffline,
    NoKeyboard,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VoicePhase {
    #[default]
    Idle,
    Starting,
    Active,
    Stopping,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum VoiceSession {
    #[default]
    Idle,
    Starting {
        f14_at: u64,
    },
    Active,
    Stopping {
        f14_at: u64,
        mute_at: u64,
        f14_sent: bool,
    },
}

impl VoiceSession {
    pub(crate) fn is_active(self) -> bool {
        !matches!(self, Self::Idle)
    }

    pub(crate) fn phase(self) -> VoicePhase {
        match self {
            Self::Idle => VoicePhase::Idle,
            Self::Starting { .. } => VoicePhase::Starting,
            Self::Active => VoicePhase::Active,
            Self::Stopping { .. } => VoicePhase::Stopping,
        }
    }
}

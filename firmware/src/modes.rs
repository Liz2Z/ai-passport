//! Product modes and user feedback, independent of board drivers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Hardware,
    Microphone,
    VoiceInput,
    AirMouse,
}

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Self::Hardware => Self::Microphone,
            Self::Microphone => Self::VoiceInput,
            Self::VoiceInput => Self::AirMouse,
            Self::AirMouse => Self::Hardware,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicNotice {
    Enabled,
    Disabled,
    NoReceiver,
    AudioOffline,
}

#[derive(Default, PartialEq, Eq)]
pub(crate) enum OkGesture {
    #[default]
    Idle,
    Pending,
    Consumed,
}

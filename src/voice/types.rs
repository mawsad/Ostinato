use serde::{Deserialize, Serialize};

/// Все поддерживаемые голосовые команды (+ слот слова-активатора «Ости»)
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VoiceCommand {
    WakeWord,
    NextTrack,
    PrevTrack,
    PlayPause,
    LikeTrack,
    VolUp,
    VolDown,
    Mute,
    Wave,
    Shuffle,
}

impl VoiceCommand {
    /// Все слоты калибровки (включая слово-активатор первым)
    pub const ALL_TRAINABLE: [VoiceCommand; 10] = [
        Self::WakeWord,
        Self::NextTrack,
        Self::PrevTrack,
        Self::PlayPause,
        Self::LikeTrack,
        Self::VolUp,
        Self::VolDown,
        Self::Mute,
        Self::Wave,
        Self::Shuffle,
    ];

    /// Только исполняемые команды плеера (без активатора)
    pub const COMMANDS_ONLY: [VoiceCommand; 9] = [
        Self::NextTrack,
        Self::PrevTrack,
        Self::PlayPause,
        Self::LikeTrack,
        Self::VolUp,
        Self::VolDown,
        Self::Mute,
        Self::Wave,
        Self::Shuffle,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::WakeWord => "wake",
            Self::NextTrack => "next",
            Self::PrevTrack => "prev",
            Self::PlayPause => "play_pause",
            Self::LikeTrack => "like",
            Self::VolUp => "vol_up",
            Self::VolDown => "vol_down",
            Self::Mute => "mute",
            Self::Wave => "wave",
            Self::Shuffle => "shuffle",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        match k.trim().to_ascii_lowercase().as_str() {
            "wake" => Some(Self::WakeWord),
            "next" => Some(Self::NextTrack),
            "prev" => Some(Self::PrevTrack),
            "play_pause" => Some(Self::PlayPause),
            "like" => Some(Self::LikeTrack),
            "vol_up" => Some(Self::VolUp),
            "vol_down" => Some(Self::VolDown),
            "mute" => Some(Self::Mute),
            "wave" => Some(Self::Wave),
            "shuffle" => Some(Self::Shuffle),
            _ => None,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::WakeWord => "Активатор «Ости»",
            Self::NextTrack => "Следующий трек",
            Self::PrevTrack => "Предыдущий трек",
            Self::PlayPause => "Пауза / Играй",
            Self::LikeTrack => "Лайк треку",
            Self::VolUp => "Громче",
            Self::VolDown => "Тише",
            Self::Mute => "Без звука",
            Self::Wave => "Моя волна",
            Self::Shuffle => "Перемешать",
        }
    }

    pub fn hint_phrases_ru(self) -> &'static str {
        match self {
            Self::WakeWord => "«Ости» / «Остинато»",
            Self::NextTrack => "«дальше», «скип», «некст»",
            Self::PrevTrack => "«назад», «предыдущий»",
            Self::PlayPause => "«пауза», «стоп», «играй»",
            Self::LikeTrack => "«лайк», «нравится»",
            Self::VolUp => "«громче», «прибавь»",
            Self::VolDown => "«тише», «убавь»",
            Self::Mute => "«без звука», «мьют»",
            Self::Wave => "«волна», «моя волна»",
            Self::Shuffle => "«перемешай», «шафл»",
        }
    }

    pub fn short_feedback_ru(self) -> &'static str {
        match self {
            Self::WakeWord => "Слушаю...",
            Self::NextTrack => "Дальше",
            Self::PrevTrack => "Назад",
            Self::PlayPause => "Пауза / Плей",
            Self::LikeTrack => "Лайк ♥",
            Self::VolUp => "Громче",
            Self::VolDown => "Тише",
            Self::Mute => "Без звука",
            Self::Wave => "Моя волна",
            Self::Shuffle => "Перемешать",
        }
    }
}

/// События, приходящие из фоновых потоков голосового движка в UI-поток
#[derive(Clone, Debug)]
pub enum VoiceEvent {
    Command {
        cmd: VoiceCommand,
        source: &'static str, // "Отпечатки" или "Windows Speech"
        confidence: f32,
        heard: String,
    },
    ListeningChanged {
        listening: bool,
        duck: bool,
        label: String,
    },
    MicLevel(f32),
    RecordingDone {
        target: VoiceCommand,
        ok: bool,
        msg: String,
        sample_count: usize,
    },
    WakeForAi {
        source: &'static str,
    },
    SapiStatus(String),
    PrintsStatus(String),
    MatchTelemetry {
        label: String,
        got_pct: u32,
        need_pct: u32,
        accepted: bool,
        source: &'static str,
    },
}

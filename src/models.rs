use crate::theme::{active_palette, ThemePalette};
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

#[inline]
pub fn c_bg_void() -> Color32 { ThemePalette::c(active_palette().bg_void) }
#[inline]
pub fn c_bg_bar() -> Color32 { ThemePalette::c(active_palette().bg_bar) }
#[inline]
pub fn c_bg_main() -> Color32 { ThemePalette::c(active_palette().bg_main) }
#[inline]
pub fn c_bg_panel() -> Color32 { let p = active_palette(); ThemePalette::ca(p.bg_panel, (p.glass_alpha.clamp(0.25, 1.0) * 255.0) as u8) }
#[inline]
pub fn c_bg_card() -> Color32 { let p = active_palette(); ThemePalette::ca(p.bg_card, (p.glass_alpha.clamp(0.25, 1.0) * 255.0) as u8) }
#[inline]
pub fn c_bg_widget() -> Color32 { let p = active_palette(); ThemePalette::ca(p.bg_widget, (p.glass_alpha.clamp(0.35, 1.0) * 255.0) as u8) }
#[inline]
pub fn c_bg_hover() -> Color32 { ThemePalette::c(active_palette().bg_hover) }
#[inline]
pub fn c_neon() -> Color32 { ThemePalette::c(active_palette().accent_neon) }
#[inline]
pub fn c_bright() -> Color32 { ThemePalette::c(active_palette().accent_bright) }
#[inline]
pub fn c_deep() -> Color32 { ThemePalette::c(active_palette().accent_deep) }
#[inline]
pub fn c_text_pri() -> Color32 { ThemePalette::c(active_palette().text_primary) }
#[inline]
pub fn c_text_muted() -> Color32 { ThemePalette::c(active_palette().text_muted) }
#[inline]
pub fn c_text_gray() -> Color32 { ThemePalette::c(active_palette().text_gray) }
#[inline]
pub fn c_text_dark() -> Color32 { ThemePalette::c(active_palette().text_dark_gray) }

pub const TOKEN_WHITE: Color32 = Color32::from_rgb(235, 240, 248);

pub const CLIENT_ID_A: &str = "23cabbbdc6cd418a";
pub const CLIENT_ID_B: &str = "bb4b39c32c41195d";
pub const SECRET_A: &str = "53bc75238f0c4d08";
pub const SECRET_B: &str = "a118e51fe9203300";
pub const SIGN_SALT_A: &str = "XGRlBW9FXlekgbPr";
pub const SIGN_SALT_B: &str = "RHuSiA";
pub const LYRICS_SALT_A: &str = "p93jhgh689SB";
pub const LYRICS_SALT_B: &str = "ReK6ghtw62";

pub fn app_data_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let dir = PathBuf::from(appdata).join("Ostinato");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
        if let Ok(home) = std::env::var("HOME") {
            let dir = PathBuf::from(home).join(".config").join("Ostinato");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
        PathBuf::from(".")
    })
    .clone()
}

pub fn config_file_path() -> PathBuf {
    app_data_dir().join("ostinato_config.json")
}

pub fn custom_playlists_path() -> PathBuf {
    app_data_dir().join("custom_playlists.json")
}

pub fn audio_cache_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = app_data_dir().join("cache");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

pub fn custom_covers_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = app_data_dir().join("covers");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

pub fn local_covers_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = app_data_dir().join("local_covers");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl Default for RepeatMode {
    fn default() -> Self { Self::Off }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct WaveSettings {
    pub mood_energy: String,
    pub diversity: String,
    pub language: String,
}

impl Default for WaveSettings {
    fn default() -> Self {
        Self {
            mood_energy: "all".into(),
            diversity: "default".into(),
            language: "any".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Keybinds {
    pub play_pause: String,
    pub next_track: String,
    pub prev_track: String,
    pub like_track: String,
    pub shake_wave: String,
    pub sleep_mode: String,
    pub toggle_shuffle: String,
    pub cycle_repeat: String,
    pub vol_up: String,
    pub vol_down: String,
    pub voice_ptt: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackProvider {
    Yandex,
    YouTubeMusic,
    SoundCloud,
    Local,
}

impl Default for TrackProvider {
    fn default() -> Self { Self::Yandex }
}

impl TrackProvider {
    pub fn short_tag(self) -> &'static str {
        match self {
            Self::Yandex => "YM",
            Self::YouTubeMusic => "YTM",
            Self::SoundCloud => "SC",
            Self::Local => "LOC",
        }
    }

    pub fn badge_rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Yandex => (255, 195, 35),
            Self::YouTubeMusic => (255, 55, 85),
            Self::SoundCloud => (255, 105, 30),
            Self::Local => (130, 160, 190),
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Yandex => "Яндекс Музыка",
            Self::YouTubeMusic => "YouTube Music",
            Self::SoundCloud => "SoundCloud",
            Self::Local => "Локальные файлы",
        }
    }

    pub fn default_wave_station(self) -> (&'static str, &'static str) {
        match self {
            Self::Yandex => ("user:onyourwave", "Моя волна"),
            Self::YouTubeMusic => ("ytm:supermix", "Супермикс"),
            Self::SoundCloud | Self::Local => ("sc:flow", "Поток SoundCloud"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum VibePreset {
    Off,
    SlowedReverb,
    Nightcore,
    LoFi,
    Spatial8D,
    Muffled,
    Custom,
}

impl Default for VibePreset {
    fn default() -> Self { Self::Off }
}

impl VibePreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Выкл",
            Self::SlowedReverb => "Slowed + Reverb",
            Self::Nightcore => "Nightcore",
            Self::LoFi => "Lo-Fi",
            Self::Spatial8D => "8D",
            Self::Muffled => "Глухой",
            Self::Custom => "Свой",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct VibeSettings {
    pub preset: VibePreset,
    pub speed: f32,
    pub reverb: f32,
    pub reverb_room: f32,
    pub lofi: f32,
    pub spatial_8d: f32,
    pub muffled: f32,
    pub bass_boost: f32,
}

impl Default for VibeSettings {
    fn default() -> Self {
        Self {
            preset: VibePreset::Off,
            speed: 1.0,
            reverb: 0.0,
            reverb_room: 0.68,
            lofi: 0.0,
            spatial_8d: 0.0,
            muffled: 0.0,
            bass_boost: 0.0,
        }
    }
}

impl VibeSettings {
    pub fn from_preset(preset: VibePreset) -> Self {
        match preset {
            VibePreset::Off => Self::default(),
            VibePreset::SlowedReverb => Self {
                preset,
                speed: 0.84,
                reverb: 0.42,
                reverb_room: 0.78,
                lofi: 0.0,
                spatial_8d: 0.0,
                muffled: 0.06,
                bass_boost: 0.12,
            },
            VibePreset::Nightcore => Self {
                preset,
                speed: 1.22,
                reverb: 0.08,
                reverb_room: 0.45,
                lofi: 0.0,
                spatial_8d: 0.0,
                muffled: 0.0,
                bass_boost: 0.0,
            },
            VibePreset::LoFi => Self {
                preset,
                speed: 0.96,
                reverb: 0.22,
                reverb_room: 0.58,
                lofi: 0.65,
                spatial_8d: 0.0,
                muffled: 0.18,
                bass_boost: 0.10,
            },
            VibePreset::Spatial8D => Self {
                preset,
                speed: 1.0,
                reverb: 0.26,
                reverb_room: 0.66,
                lofi: 0.0,
                spatial_8d: 0.85,
                muffled: 0.0,
                bass_boost: 0.0,
            },
            VibePreset::Muffled => Self {
                preset,
                speed: 0.94,
                reverb: 0.34,
                reverb_room: 0.72,
                lofi: 0.15,
                spatial_8d: 0.0,
                muffled: 0.78,
                bass_boost: 0.28,
            },
            VibePreset::Custom => Self {
                preset,
                ..Self::default()
            },
        }
    }

    pub fn is_active(&self) -> bool {
        self.preset != VibePreset::Off
            || (self.speed - 1.0).abs() > 0.01
            || self.reverb > 0.01
            || self.lofi > 0.01
            || self.spatial_8d > 0.01
            || self.muffled > 0.01
            || self.bass_boost > 0.01
    }

    pub fn pill_label(&self) -> String {
        if !self.is_active() {
            return "Эффекты".to_string();
        }
        match self.preset {
            VibePreset::Custom => {
                if (self.speed - 1.0).abs() > 0.01 {
                    format!("{:.2}x", self.speed)
                } else {
                    "Эффекты".to_string()
                }
            }
            other => other.label().to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct EqSettings {
    pub enabled: bool,
    pub bands: [f32; 10],
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            bands: [0.0; 10],
        }
    }
}

impl EqSettings {
    pub fn preset_bands(name: &str) -> [f32; 10] {
        match name {
            "Бас" => [6.5, 5.2, 3.6, 1.4, 0.0, -0.5, 0.5, 1.4, 2.0, 1.5],
            "Вокал" => [-2.0, -1.5, -0.5, 1.5, 3.8, 4.5, 3.2, 1.5, 0.5, -0.5],
            "Клуб" => [5.0, 4.2, 2.0, 0.0, -1.0, 0.5, 2.5, 3.8, 4.5, 3.2],
            "Рок" => [4.0, 2.8, 1.0, -1.0, -0.5, 1.2, 3.0, 4.2, 3.5, 2.5],
            "Мягкий" => [2.2, 1.5, 0.8, 0.2, 0.0, -0.8, -1.8, -2.8, -3.5, -4.0],
            _ => [0.0; 10],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct MascotConfig {
    pub enabled: bool,
    pub desktop_mode: bool,
    pub show_in_app: bool,
    pub pack_id: String,
    pub scale: f32,
    pub alpha: f32,
    pub beat_reactive: bool,
    pub walking_enabled: bool,
    pub speech_bubbles: bool,
    pub desktop_mini_player: bool,
    pub desktop_x_frac: f32,
    pub window_perching: bool,
    pub throw_physics: bool,
    pub multi_monitor: bool,
    /// 0 = Авто (по прослушиваниям), 1 = Нет, 2 = Ушки, 3 = Очки, 4 = Голо-EQ, 5 = Корона, 6 = Аура
    pub accessory: u8,
}

impl Default for MascotConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            desktop_mode: false,
            show_in_app: true,
            pack_id: "osti_proto".into(),
            scale: 1.0,
            alpha: 0.96,
            beat_reactive: true,
            walking_enabled: true,
            speech_bubbles: true,
            desktop_mini_player: true,
            desktop_x_frac: 0.84,
            window_perching: true,
            throw_physics: true,
            multi_monitor: true,
            accessory: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct VoiceConfig {
    pub enabled: bool,
    /// 0 = Гибрид (Отпечатки + Windows Speech), 1 = Отпечатки (MFCC+DTW), 2 = Windows Speech API
    pub engine_mode: u8,
    /// 0 = Оба режима (слово «Ости» + PTT), 1 = Только Push-to-Talk, 2 = Только слово «Ости»
    pub activation_mode: u8,
    /// Приглушать музыку до 20% во время слушания команды
    pub ducking_enabled: bool,
    /// Устаревшее поле (оставлено для совместимости конфига)
    pub sensitivity: f32,
    /// Ручной порог минимальной схожести для слова-активатора «Ости» в фоне (0.45..=0.95 -> 45%..95%)
    pub wake_min_sim: f32,
    /// Ручной порог минимальной схожести для команд в PTT и после «Ости» (0.40..=0.92 -> 40%..92%)
    pub cmd_min_sim: f32,
    /// Порог шума микрофона / Noise Gate в шкале полосы уровня (0.08..=0.75)
    pub noise_gate: f32,
    /// Индекс микрофона WinMM (None = системный по умолчанию)
    pub input_device_id: Option<u32>,
    /// Язык Windows Speech API ("auto" | "ru" | "en")
    pub sapi_lang: String,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            engine_mode: 0,
            activation_mode: 0,
            ducking_enabled: true,
            sensitivity: 0.50,
            wake_min_sim: 0.74,
            cmd_min_sim: 0.66,
            noise_gate: 0.24,
            input_device_id: None,
            sapi_lang: "auto".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct AiConfig {
    pub enabled: bool,
    /// OpenAI-совместимый Base URL (Gemini OpenAI-compat, OpenRouter, OpenAI, DeepSeek, Groq, Ollama и др.)
    pub api_base_url: String,
    /// API-ключ (шифруется через Windows DPAPI при сохранении конфига)
    pub api_key: String,
    /// Название модели (например, gemini-3.5-flash-lite, gpt-4o-mini, deepseek-chat)
    pub model: String,
    /// Персонаж, которого отыгрывает ИИ (пользователь задаёт свободно или пресетом)
    pub character_role: String,
    /// Включить встроенный стандартный системный промпт живого помощника Ostinato
    pub use_default_prompt: bool,
    /// Дополнительные инструкции пользователя поверх стандартного промпта (или вместо него)
    pub custom_prompt: String,
    /// Передавать ИИ живой контекст плеера и разрешать полное управление через [ACTION:...] / [MASCOT:...]
    pub include_player_context: bool,
    pub temperature: f32,
    pub max_tokens: u32,

    /// Озвучка (TTS):
    /// 0 = Выкл, 1 = Windows TTS (0₽ офлайн), 2 = OpenAI API (/audio/speech),
    /// 3 = Edge Neural (0₽ + Pitch!), 4 = Fish Audio, 5 = ElevenLabs
    pub tts_mode: u8,
    pub tts_auto_speak: bool,
    pub tts_duck_music: bool,
    /// Отдельная громкость голоса ИИ (0.05..=1.50 -> 5%..150%)
    pub tts_volume: f32,
    pub tts_speed: f32,
    /// Gemini Native TTS (gemini-3.8-flash-tts / gemini-3.8-flash-lite-tts, 130+ языков, бесплатный тир!)
    pub tts_gemini_voice: String,
    pub tts_gemini_model: String,
    pub tts_gemini_style: String,
    /// Предпочитаемое имя системного голоса Windows (пусто = авто ru/en)
    pub tts_win_voice: String,
    /// Опциональный отдельный Base URL для OpenAI TTS (пусто = используется api_base_url)
    pub tts_base_url: String,
    /// Опциональный отдельный API-ключ для OpenAI TTS (шифруется DPAPI; пусто = используется api_key)
    pub tts_api_key: String,
    pub tts_model: String,
    pub tts_voice: String,
    /// Инструкция стиля подачи для OpenAI gpt-4o-mini-tts (напр. «говори как энергичная аниме-девочка»)
    pub tts_instructions: String,

    /// Fish Audio TTS (api.fish.audio/v1/tts — лучшие аниме-голоса + клонирование за 15 сек)
    pub tts_fish_key: String,
    pub tts_fish_ref_id: String,
    pub tts_fish_model: String,

    /// ElevenLabs TTS (api.elevenlabs.io — eleven_flash_v2_5, ~75 мс задержка)
    pub tts_el_key: String,
    pub tts_el_voice_id: String,
    pub tts_el_model: String,

    /// Если ИИ включён — перехватывать слово «Ости» и глобальный хоткей голоса для общения с ИИ (даже в играх!)
    pub voice_takeover: bool,
    /// Короткий мягкий звуковой сигнал в наушники, когда Ости начала слушать в игре
    pub voice_chime: bool,
    /// Показывать статус слушания/размышления и полный ответ ИИ в облачке над головой маскота
    pub mascot_subtitles: bool,

    /// Голосовой ввод в ИИ (STT): 0 = Авто (Gemini Audio / Windows), 1 = Whisper API, 2 = Прямое аудио в ИИ, 3 = Windows Диктовка
    pub stt_mode: u8,
    pub stt_base_url: String,
    pub stt_api_key: String,
    pub stt_model: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            api_base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(),
            api_key: String::new(),
            model: "gemini-3.5-flash-lite".into(),
            character_role: "Ости — живая, весёлая и чуть дерзкая музыкальная подруга внутри Ostinato, обожает крутые треки и болтать во время игр".into(),
            use_default_prompt: true,
            custom_prompt: String::new(),
            include_player_context: true,
            temperature: 0.85,
            max_tokens: 320,
            tts_mode: 3, // По умолчанию бесплатный Edge Neural с аниме-тональностью (и автофолбэком на Win TTS)!
            tts_auto_speak: true,
            tts_duck_music: true,
            tts_volume: 0.85,
            tts_speed: 1.06,
            tts_gemini_voice: "Zephyr".into(),
            tts_gemini_model: "gemini-3.8-flash-tts".into(),
            tts_gemini_style: "Живой, милый и энергичный аниме-голос".into(),
            tts_win_voice: String::new(),
            tts_base_url: String::new(),
            tts_api_key: String::new(),
            tts_model: "tts-1".into(),
            tts_voice: "nova".into(),
            tts_instructions: "Говори живо, эмоционально и мило, как энергичная аниме-девочка".into(),
            tts_fish_key: String::new(),
            tts_fish_ref_id: String::new(),
            tts_fish_model: "s3-pro".into(),
            tts_el_key: String::new(),
            tts_el_voice_id: String::new(),
            tts_el_model: "eleven_flash_v2_5".into(),
            voice_takeover: true,
            voice_chime: true,
            mascot_subtitles: true,
            stt_mode: 0,
            stt_base_url: String::new(),
            stt_api_key: String::new(),
            stt_model: "whisper-1".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct ProxyConfig {
    pub enabled: bool,
    /// 0 = Свой адрес (HTTP / SOCKS5), 1 = Системный прокси Windows (авто из реестра)
    pub mode: u8,
    /// Адрес прокси: http://127.0.0.1:2080, 127.0.0.1:7890, socks5://127.0.0.1:1080, http://user:pass@host:port
    pub url: String,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: 0,
            url: "http://127.0.0.1:2080".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct AppConfig {
    pub token: String,
    pub ytm_cookie: String,
    pub ytm_account_name: String,
    pub sc_oauth_token: String,
    pub sc_uid: u64,
    pub sc_account_name: String,
    pub sc_enabled: bool,
    pub onboarding_done: bool,
    pub local_folder: Option<PathBuf>,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub crossfade: bool,
    pub beat_reactive: bool,
    pub play_btn_pulse: bool,
    pub chameleon_mode: bool,
    pub chameleon_scope: u8,
    pub active_theme: String,
    pub custom_palette: ThemePalette,
    pub wave_settings: WaveSettings,
    pub keybinds: Keybinds,
    pub wave_recent_ids: Vec<String>,
    pub eq: EqSettings,
    pub normalize_volume: bool,
    pub vibe: VibeSettings,
    pub track_vibes: HashMap<String, VibeSettings>,
    pub output_device: Option<String>,
    pub sleep_toast: bool,
    pub custom_covers: HashMap<String, String>,
    pub last_track: Option<TrackItem>,
    pub last_pos_sec: f32,
    pub last_playback_ctx: Option<PlaybackContext>,
    pub last_wave_station: String,
    pub last_wave_station_label: String,
    pub last_pool: Vec<TrackItem>,
    pub last_pool_idx: Option<usize>,
    pub last_pool_is_ym_likes: bool,
    pub liked_artists_local: Vec<LikedArtistItem>,
    pub primary_provider: TrackProvider,
    pub sc_liked_tracks: Vec<TrackItem>,
    pub wave_carousel_hidden: bool,
    pub wave_pill_hidden: bool,
    pub gif_quality: u8,
    pub gif_speed: f32,
    pub last_playback_source_label: String,
    pub eula_accepted: bool,
    pub startup_sound_enabled: bool,
    pub startup_sound_path: Option<String>,
    pub mascot: MascotConfig,
    pub voice: VoiceConfig,
    pub ai: AiConfig,
    pub proxy: ProxyConfig,
    pub anticensor_enabled: bool,
    /// Приоритет чистых источников Anti-Censor: 0 = SoundCloud -> YTM, 1 = YTM -> SoundCloud
    pub anticensor_source_order: u8,
    /// Если true — окно с просьбой скинуть anticensor_db_player.json в @anymawsad отключено навсегда
    pub anticensor_share_prompt_never: bool,
    /// Порог числа помеченных треков для следующего показа окна (5 -> 15 -> 25 -> ...)
    pub anticensor_share_next_threshold: u32,
    /// Показано ли одноразовое новогоднее поздравление при первом запуске
    pub ny_greeting_seen: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            token: String::new(),
            ytm_cookie: String::new(),
            ytm_account_name: String::new(),
            sc_oauth_token: String::new(),
            sc_uid: 0,
            sc_account_name: String::new(),
            sc_enabled: true,
            onboarding_done: false,
            local_folder: None,
            volume: 0.7,
            shuffle: false,
            repeat: RepeatMode::Off,
            crossfade: true,
            beat_reactive: true,
            play_btn_pulse: false,
            chameleon_mode: false,
            chameleon_scope: 0,
            active_theme: "Neverlose Blue".into(),
            custom_palette: ThemePalette::default(),
            wave_settings: WaveSettings::default(),
            keybinds: Keybinds::default(),
            wave_recent_ids: Vec::new(),
            eq: EqSettings::default(),
            normalize_volume: false,
            vibe: VibeSettings::default(),
            track_vibes: HashMap::new(),
            output_device: None,
            sleep_toast: true,
            custom_covers: HashMap::new(),
            last_track: None,
            last_pos_sec: 0.0,
            last_playback_ctx: None,
            last_wave_station: "user:onyourwave".into(),
            last_wave_station_label: "Моя волна".into(),
            last_pool: Vec::new(),
            last_pool_idx: None,
            last_pool_is_ym_likes: false,
            liked_artists_local: Vec::new(),
            primary_provider: TrackProvider::Yandex,
            sc_liked_tracks: Vec::new(),
            wave_carousel_hidden: false,
            wave_pill_hidden: false,
            gif_quality: 50,
            gif_speed: 1.0,
            last_playback_source_label: String::new(),
            eula_accepted: false,
            startup_sound_enabled: false,
            startup_sound_path: None,
            mascot: MascotConfig::default(),
            voice: VoiceConfig::default(),
            ai: AiConfig::default(),
            proxy: ProxyConfig::default(),
            anticensor_enabled: true,
            anticensor_source_order: 0,
            anticensor_share_prompt_never: false,
            anticensor_share_next_threshold: 5,
            ny_greeting_seen: false,
        }
    }
}

static CONFIG_SAVE_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
static CONFIG_SAVE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl AppConfig {
    pub fn next_save_seq() -> u64 {
        CONFIG_SAVE_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
    }

    pub fn load() -> Self {
        let path = config_file_path();
        let bak = path.with_extension("json.bak");
        let mut cfg: Self = fs::read_to_string(&path)
            .ok()
            .and_then(|d| serde_json::from_str(&d).ok())
            .or_else(|| {
                fs::read_to_string(&bak)
                    .ok()
                    .and_then(|d| serde_json::from_str(&d).ok())
            })
            .unwrap_or_default();

        let (tok, mig1) = crate::win_sys::unprotect_secret(&cfg.token);
        let (ck, mig2) = crate::win_sys::unprotect_secret(&cfg.ytm_cookie);
        let (sc_tok, mig4) = crate::win_sys::unprotect_secret(&cfg.sc_oauth_token);
        let (ai_k, mig5) = crate::win_sys::unprotect_secret(&cfg.ai.api_key);
        let (tts_k, mig6) = crate::win_sys::unprotect_secret(&cfg.ai.tts_api_key);
        let (stt_k, mig7) = crate::win_sys::unprotect_secret(&cfg.ai.stt_api_key);
        let (prx_u, mig8) = crate::win_sys::unprotect_secret(&cfg.proxy.url);
        let (fish_k, mig9) = crate::win_sys::unprotect_secret(&cfg.ai.tts_fish_key);
        let (el_k, mig10) = crate::win_sys::unprotect_secret(&cfg.ai.tts_el_key);
        cfg.token = tok;
        cfg.ytm_cookie = ck;
        cfg.sc_oauth_token = sc_tok;
        cfg.ai.api_key = ai_k;
        cfg.ai.tts_api_key = tts_k;
        cfg.ai.stt_api_key = stt_k;
        cfg.proxy.url = prx_u;
        cfg.ai.tts_fish_key = fish_k;
        cfg.ai.tts_el_key = el_k;

        if cfg.volume <= 0.0 && cfg.token.is_empty() && cfg.ytm_cookie.is_empty() && cfg.sc_oauth_token.is_empty() {
            cfg.volume = 0.7;
        }
        cfg.volume = cfg.volume.clamp(0.0, 1.0);
        if cfg.gif_quality == 0 {
            cfg.gif_quality = 50;
        }
        cfg.gif_quality = cfg.gif_quality.clamp(25, 100);
        if !cfg.gif_speed.is_finite() || cfg.gif_speed <= 0.01 {
            cfg.gif_speed = 1.0;
        }
        cfg.gif_speed = cfg.gif_speed.clamp(0.25, 3.0);

        let sanitize_f = |v: f32, lo: f32, hi: f32, def: f32| -> f32 {
            if v.is_finite() { v.clamp(lo, hi) } else { def }
        };
        cfg.ai.tts_volume = sanitize_f(cfg.ai.tts_volume, 0.05, 1.50, 0.85);
        cfg.ai.tts_speed = sanitize_f(cfg.ai.tts_speed, 0.50, 2.00, 1.06);
        cfg.ai.temperature = sanitize_f(cfg.ai.temperature, 0.0, 1.5, 0.85);
        cfg.voice.wake_min_sim = sanitize_f(cfg.voice.wake_min_sim, 0.45, 0.95, 0.74);
        cfg.voice.cmd_min_sim = sanitize_f(cfg.voice.cmd_min_sim, 0.40, 0.92, 0.66);
        cfg.voice.noise_gate = sanitize_f(cfg.voice.noise_gate, 0.08, 0.75, 0.24);
        cfg.mascot.scale = sanitize_f(cfg.mascot.scale, 0.55, 1.75, 1.0);
        cfg.mascot.alpha = sanitize_f(cfg.mascot.alpha, 0.25, 1.0, 1.0);
        if mig1 || mig2 || mig4 || mig5 || mig6 || mig7 || mig8 || mig9 || mig10 {
            cfg.save();
        }
        cfg
    }

    pub fn save(&self) {
        let seq = Self::next_save_seq();
        self.save_with_seq(seq);
    }

    /// Атомарная потокобезопасная запись конфига: устаревший фоновый поток никогда не перезапишет более свежий save()!
    pub fn save_with_seq(&self, seq: u64) {
        let lock = CONFIG_SAVE_LOCK.get_or_init(|| std::sync::Mutex::new(()));
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if seq < CONFIG_SAVE_SEQ.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let mut to_store = self.clone();
        to_store.token = crate::win_sys::protect_secret(&to_store.token);
        to_store.ytm_cookie = crate::win_sys::protect_secret(&to_store.ytm_cookie);
        to_store.sc_oauth_token = crate::win_sys::protect_secret(&to_store.sc_oauth_token);
        to_store.ai.api_key = crate::win_sys::protect_secret(&to_store.ai.api_key);
        to_store.ai.tts_api_key = crate::win_sys::protect_secret(&to_store.ai.tts_api_key);
        to_store.ai.stt_api_key = crate::win_sys::protect_secret(&to_store.ai.stt_api_key);
        to_store.proxy.url = crate::win_sys::protect_secret(&to_store.proxy.url);
        to_store.ai.tts_fish_key = crate::win_sys::protect_secret(&to_store.ai.tts_fish_key);
        to_store.ai.tts_el_key = crate::win_sys::protect_secret(&to_store.ai.tts_el_key);
        if let Ok(json) = serde_json::to_string_pretty(&to_store) {
            let path = config_file_path();
            let bak = path.with_extension("json.bak");
            let tmp = path.with_file_name(format!("ostinato_config.{}.tmp", seq));
            if fs::write(&tmp, &json).is_ok() {
                if path.exists() {
                    let _ = fs::copy(&path, &bak);
                }
                if fs::rename(&tmp, &path).is_err() {
                    let _ = fs::copy(&tmp, &path);
                    let _ = fs::remove_file(&tmp);
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct TrackItem {
    pub id: String,
    pub provider: TrackProvider,
    pub title: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub artists: Vec<ArtistItem>,
    pub duration_sec: f32,
    pub liked: bool,
    pub cover_url: Option<String>,
    pub stream_hint: Option<String>,
    pub local_path: Option<PathBuf>,
    pub album_id: Option<String>,
    pub album_title: Option<String>,
    pub playlist_item_id: Option<String>,
}

impl Default for TrackItem {
    fn default() -> Self {
        Self {
            id: String::new(),
            provider: TrackProvider::Yandex,
            title: String::new(),
            artist: String::new(),
            artist_id: None,
            artists: Vec::new(),
            duration_sec: 180.0,
            liked: false,
            cover_url: None,
            stream_hint: None,
            local_path: None,
            album_id: None,
            album_title: None,
            playlist_item_id: None,
        }
    }
}

impl TrackItem {
    pub fn resolved_artists(&self) -> Vec<ArtistItem> {
        if !self.artists.is_empty() {
            return self.artists.clone();
        }
        let raw = self.artist.trim();
        if raw.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (i, part) in raw.split(',').enumerate() {
            let clean = part.trim();
            if clean.is_empty() {
                continue;
            }
            let id = if i == 0 {
                self.artist_id.clone().unwrap_or_default()
            } else {
                String::new()
            };
            if !out.iter().any(|a: &ArtistItem| a.name.eq_ignore_ascii_case(clean)) {
                out.push(ArtistItem {
                    id,
                    name: clean.to_string(),
                });
            }
        }
        if out.is_empty() {
            out.push(ArtistItem {
                id: self.artist_id.clone().unwrap_or_default(),
                name: raw.to_string(),
            });
        }
        out
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct CustomMixPlaylist {
    pub id: String,
    pub title: String,
    pub tracks: Vec<TrackItem>,
}

pub fn load_custom_playlists() -> Vec<CustomMixPlaylist> {
    fs::read_to_string(custom_playlists_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_custom_playlists(list: &[CustomMixPlaylist]) {
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let path = custom_playlists_path();
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::copy(&tmp, &path);
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum PlaylistSource {
    Likes,
    UserPlaylist { kind: u64, title: String, owner_uid: Option<u64> },
    YtmPlaylist { browse_id: String, title: String },
    ScPlaylist { id: String, title: String },
    CustomMix(String),
}

#[derive(Clone)]
pub struct PlaylistEntry {
    pub title: String,
    pub subtitle: String,
    pub cover_url: Option<String>,
    pub source: PlaylistSource,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ArtistItem {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct LikedArtistItem {
    pub id: String,
    pub provider: TrackProvider,
    pub name: String,
    pub avatar_url: Option<String>,
}

impl Default for LikedArtistItem {
    fn default() -> Self {
        Self {
            id: String::new(),
            provider: TrackProvider::Yandex,
            name: String::new(),
            avatar_url: None,
        }
    }
}

#[derive(Clone)]
pub struct ArtistProfile {
    pub id: String,
    pub provider: TrackProvider,
    pub name: String,
    pub avatar_url: Option<String>,
    pub monthly_listeners: Option<u64>,
    pub total_plays: Option<u64>,
    pub likes_or_followers: Option<u64>,
    pub albums: Vec<AlbumItem>,
    pub popular_tracks: Vec<TrackItem>,
}

#[derive(Clone)]
pub struct AlbumItem {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub cover_url: Option<String>,
    pub kind: Option<String>,
}

#[derive(Clone)]
pub struct LyricLine {
    pub time_sec: f32,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackContext {
    Wave,
    Playlist,
    Local,
    SearchOrArtist,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Wave,
    Likes,
    Playlists,
    Stats,
    Search,
    QueueHistory,
    LocalFiles,
    Sound,
    Accounts,
    Themes,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OobeStage {
    Intro,
    Eula,
    SelectProvider,
    SetupYandex,
    SetupYouTubeMusic,
    SetupSoundCloud,
}

#[derive(PartialEq)]
pub enum AppScreen {
    Onboarding,
    ReadyTransition(Instant),
    MainPlayer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BindAction {
    PlayPause,
    Next,
    Prev,
    Like,
    ShakeWave,
    Sleep,
    ToggleShuffle,
    CycleRepeat,
    VolUp,
    VolDown,
    VoicePtt,
}

#[derive(Deserialize)]
pub struct DeviceCodeResp {
    pub device_code: Option<String>,
    pub user_code: Option<String>,
    pub verification_url: Option<String>,
    pub interval: Option<u64>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

#[derive(Deserialize)]
pub struct TokenPollResp {
    pub access_token: Option<String>,
    pub error: Option<String>,
}

pub enum AuthMsg {
    CodeReady { code: String, url: String },
    Success(String),
    Error(String),
}

#[derive(Clone)]
pub struct GithubReleaseInfo {
    pub version: String,
    pub html_url: String,
    pub exe_download_url: Option<String>,
    pub notes: String,
}

pub enum ApiMsg {
    InitDone {
        uid: u64,
        playlists: Vec<PlaylistEntry>,
        liked_albums: Vec<AlbumItem>,
        liked_artists: Vec<LikedArtistItem>,
        liked_ids: Vec<String>,
        initial_tracks: Vec<TrackItem>,
    },
    LikesChunkAppended { tracks: Vec<TrackItem> },
    YtmInitDone {
        account_name: Option<String>,
        playlists: Vec<PlaylistEntry>,
        liked_tracks: Vec<TrackItem>,
        liked_artists: Vec<LikedArtistItem>,
    },
    YtmVerifyResult(Result<String, String>),
    YtmBrowserLoginDone(Result<(String, String), String>),
    ScInitDone {
        uid: u64,
        username: String,
        playlists: Vec<PlaylistEntry>,
        liked_tracks: Vec<TrackItem>,
        liked_artists: Vec<LikedArtistItem>,
    },
    ScVerifyResult(Result<(u64, String, String), String>),
    ScBrowserLoginDone(Result<(u64, String, String), String>),
    PlaylistLoaded { seq: u64, tracks: Vec<TrackItem> },
    SearchDone {
        seq: u64,
        artists: Vec<ArtistItem>,
        albums: Vec<AlbumItem>,
        tracks: Vec<TrackItem>,
    },
    ArtistLoaded { seq: u64, profile: ArtistProfile },
    WaveBatchReady {
        seq: u64,
        tracks: Vec<TrackItem>,
        batch_id: Option<String>,
        replace_and_play: bool,
        step_next_immediately: bool,
    },
    AudioReady {
        seq: u64,
        track: TrackItem,
        bytes: Arc<Vec<u8>>,
        crossfade: bool,
    },
    StreamReady {
        seq: u64,
        track: TrackItem,
        buffer: Arc<crate::audio::StreamBuffer>,
        ext_hint: Option<String>,
        crossfade: bool,
    },
    PreloadReady { track_id: String, bytes: Arc<Vec<u8>> },
    LyricsReady {
        track_id: String,
        synced: bool,
        lines: Vec<LyricLine>,
    },
    ExportDone(String),
    PlaylistCreated { entry: PlaylistEntry, pending_track: Option<TrackItem> },
    PlaylistDeleted { source: PlaylistSource },
    PlaylistRenamed { source: PlaylistSource, new_title: String },
    PlaylistCoverUploaded { status: String },
    CoverProcessed {
        cover_key: String,
        path: String,
        uri: String,
        bytes: Vec<u8>,
        ym_upload_kind: Option<u64>,
    },
    LocalTracksScanned(Vec<TrackItem>),
    ChameleonColorsReady {
        cover_key: String,
        neon: (u8, u8, u8),
        bright: (u8, u8, u8),
        deep: (u8, u8, u8),
    },
    PlaylistTrackOpDone { status: String, reload_source: Option<PlaylistSource> },
    UpdateAvailable(GithubReleaseInfo),
    UpdateUpToDate,
    UpdateReadyToRestart(String),
    UpdateFailed(String),
    AudioLoadError { seq: u64, msg: String },
    StatsCardCopied(Result<String, String>),
    YtLinkResolved { result: Result<TrackItem, String>, autoplay: bool },
    AntiCensorCommunitySynced {
        result: Result<Option<crate::anticensor::AntiCensorDbFile>, String>,
        silent: bool,
    },
    AntiCensorResolved {
        orig_id: String,
        orig_artist: String,
        orig_title: String,
        rep_provider: String,
        rep_id: String,
        label: String,
    },
    AiQueueReady {
        source_label: String,
        tracks: Vec<TrackItem>,
        status_msg: String,
        open_search_header: Option<String>,
    },
    Error(String),
}
// ============================================================================
// Встроенный Dev-логгер с точностью до миллисекунды (Ctrl+Shift+D / F12)
// ============================================================================

#[derive(Clone)]
pub struct DevLogEntry {
    pub ts_ms: u64,
    pub tag: String,
    pub msg: String,
}

static DEV_LOG_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
static DEV_LOG_BUF: std::sync::OnceLock<std::sync::Mutex<std::collections::VecDeque<DevLogEntry>>> =
    std::sync::OnceLock::new();

pub fn dev_log(tag: &str, msg: impl Into<String>) {
    let start = DEV_LOG_START.get_or_init(std::time::Instant::now);
    let ts_ms = start.elapsed().as_millis() as u64;
    let buf = DEV_LOG_BUF.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::with_capacity(320)));
    if let Ok(mut g) = buf.lock() {
        if g.len() >= 300 {
            g.pop_front();
        }
        g.push_back(DevLogEntry {
            ts_ms,
            tag: tag.to_string(),
            msg: msg.into(),
        });
    }
}

pub fn dev_log_snapshot() -> Vec<DevLogEntry> {
    let Some(buf) = DEV_LOG_BUF.get() else {
        return Vec::new();
    };
    buf.lock()
        .map(|g| g.iter().cloned().collect())
        .unwrap_or_default()
}

pub fn dev_log_clear() {
    if let Some(buf) = DEV_LOG_BUF.get() {
        if let Ok(mut g) = buf.lock() {
            g.clear();
        }
    }
}

pub fn format_dev_ts(ts_ms: u64) -> String {
    let total_s = ts_ms / 1000;
    let mins = total_s / 60;
    let secs = total_s % 60;
    let ms = ts_ms % 1000;
    format!("{:02}:{:02}.{:03}", mins, secs, ms)
}

pub fn dev_log_format_text() -> String {
    let entries = dev_log_snapshot();
    let mut out = String::with_capacity(entries.len() * 64);
    for e in entries {
        out.push_str(&format!("[{}] [{}] {}\n", format_dev_ts(e.ts_ms), e.tag, e.msg));
    }
    out
}

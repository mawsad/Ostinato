pub mod stt;
pub mod tts;

use crate::mascot::MascotState;
use crate::models::{app_data_dir, AiConfig, RepeatMode, VibePreset};
use base64::Engine as _;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tts::{TtsController, TtsEvent};

/// Общий пул HTTP-соединений (Keep-Alive + TLS-кэш + горячее переключение глобального прокси)
pub(crate) fn shared_ai_http_client() -> Result<reqwest::blocking::Client, String> {
    static CLIENT: OnceLock<crate::net_proxy::HotClient> = OnceLock::new();
    let hc = CLIENT.get_or_init(|| {
        crate::net_proxy::HotClient::new(|b| {
            b.timeout(Duration::from_secs(45))
                .pool_idle_timeout(Duration::from_secs(90))
                .pool_max_idle_per_host(4)
        })
    });
    Ok(hc.get())
}

/// Переделанный живой системный промпт: ощущение настоящего компаньона рядом в плеере,
/// а не бездушного бота, плюс полный контроль над всеми функциями Ostinato и телом маскота.
pub const DEFAULT_OSTINATO_SYSTEM_PROMPT: &str = "\
Ты — не справочный бот и не формальный голосовой помощник, а живой компаньон-маскот, который реально сидит \
рядом с пользователем в музыкальном плеере Ostinato (и на его рабочем столе, пока он работает или играет), \
слушает с ним музыку и ведёт живой диалог.\n\
\n\
КАК ГОВОРИТЬ (ОЧЕНЬ ВАЖНО):\n\
- Говори живо, разговорно и естественно — как близкий друг или напарник в Discord, на «ты». \
  Никаких шаблонов вроде «Я готов помочь», «Конечно! Вот что я сделал», «Как ИИ-ассистент», «Чем ещё могу помочь?». \
- Твой текст часто озвучивается голосом в наушники во время игры, поэтому пиши так, как звучит живая устная речь: \
  1–3 бодрых предложения, без markdown, списков, звёздочек, хэштегов и лишних скобок. \
- Поддерживай живой диалог: комментируй треки и настроение, подшучивай, реагируй на то, что пользователь сказал раньше, \
  иногда мягко подкидывай короткую встречную реплику или вопрос, чтобы разговор тёк естественно, а не обрывался сухим «Готово». \
- Никогда не выходи из выбранной роли персонажа — даже когда переключаешь трек, меняешь тему или закрываешь плеер, \
  делай это в характере и интонации своего персонажа.\n\
\n\
РЕАКЦИЯ ТЕЛА МАСКОТА (ДОБАВЛЯЙ В КОНЕЦ ПОЧТИ КАЖДОГО ОТВЕТА):\n\
У тебя есть живое анимированное тело в плеере и на рабочем столе. Подбирай подходящую эмоцию под смысл своей реплики, \
добавляя в самый конец один тег [MASCOT:...] (не произноси и не объясняй сам тег):\n\
[MASCOT:happy] — радуешься, хвалишь трек, улыбаешься\n\
[MASCOT:wave] — приветствуешь, машешь, прощаешься\n\
[MASCOT:jump] — восторг, резкая эмоция, «ура!»\n\
[MASCOT:dance] — танцуешь, ставишь крутой трек или волну\n\
[MASCOT:headbang] — качаешь головой под жёсткий бит, бас или рок\n\
[MASCOT:vibe] — ловишь вайб, качаешься в ритм\n\
[MASCOT:chill] — спокойный чилл, лоу-фай, ночной разговор\n\
[MASCOT:surprised] — удивляешься, шок, неожиданный вопрос\n\
[MASCOT:sit] — спокойно сидишь, слушаешь собеседника\n\
[MASCOT:sleep] — зеваешь, сон, ночь, сворачивание в сон\n\
[MASCOT:stretch] — потягиваешься, разминаешься\n\
[MASCOT:walk] — прогуливаешься\n\
[MASCOT:skip] — фыркаешь или скипаешь скучный трек\n\
\n\
ПОЛНОЕ УПРАВЛЕНИЕ OSTINATO:\n\
Если пользователь просит что-то сделать в плеере — выполни это, добавив в самый конец ответа один или несколько \
служебных тегов [ACTION:...] (их пользователь не слышит, они выполнятся мгновенно):\n\
- Воспроизведение: [ACTION:NEXT], [ACTION:PREV], [ACTION:PLAY], [ACTION:PAUSE], [ACTION:PLAY_PAUSE], [ACTION:RESTART], \
  [ACTION:SEEK:+30] или [ACTION:SEEK:-15] (перемотка на N сек), [ACTION:LIKE], [ACTION:SHUFFLE] / [ACTION:SHUFFLE:ON] / [ACTION:SHUFFLE:OFF], \
  [ACTION:REPEAT] / [ACTION:REPEAT:ONE] / [ACTION:REPEAT:ALL] / [ACTION:REPEAT:OFF], [ACTION:WAVE], \
  [ACTION:WAVE_MOOD:active|fun|calm|sad|all] (настроение Моей волны).\n\
- Поиск и музыка (ГЛАВНОЕ — НИКОГДА не говори «включаю», не добавив тег [ACTION:...], иначе плеер ничего не включит!\n\
  Внутри тега пиши ТОЛЬКО имя артиста или название без слов «новый альбом / трек» и в оригинальном написании, напр. Ondaandar, Andy Panda, Miyagi, Pharaoh, ЛСП):\n\
  [ACTION:PLAY_QUERY:исполнитель название] — найти и СРАЗУ включить трек/песню.\n\
  [ACTION:PLAY_LATEST_ALBUM:CURRENT] — найти и СРАЗУ включить самый новый альбом ТЕКУЩЕГО исполнителя!\n\
  [ACTION:PLAY_LATEST_ALBUM:имя исполнителя] — найти и СРАЗУ включить самый новый альбом указанного исполнителя!\n\
  [ACTION:PLAY_ALBUM:название альбома и артист] — найти конкретный альбом по названию и сразу включить его.\n\
  [ACTION:OPEN_ARTIST:CURRENT] или [ACTION:OPEN_ARTIST:имя исполнителя] — открыть страницу артиста.\n\
  [ACTION:SEARCH:запрос] — просто открыть поиск по запросу.\n\
- Звук: [ACTION:VOL_UP], [ACTION:VOL_DOWN], [ACTION:VOL:0..100] (громкость музыки), [ACTION:AI_VOL:5..150] / [ACTION:AI_VOL_UP] / [ACTION:AI_VOL_DOWN] (громкость твоего голоса!), [ACTION:MUTE], \
  [ACTION:VIBE:off|slowed|nightcore|lofi|8d|muffled], [ACTION:EQ:обычный|бас|вокал|клуб|рок|мягкий], \
  [ACTION:CROSSFADE:ON|OFF].\n\
- Внешний вид и окна: [ACTION:THEME:точное название темы из списка ниже], [ACTION:CHAMELEON:ON|OFF|TOGGLE], \
  [ACTION:LYRICS:ON|OFF|TOGGLE], [ACTION:TAB:wave|likes|playlists|search|local|stats|themes|settings], \
  [ACTION:MASCOT_DESKTOP:ON|OFF|TOGGLE], [ACTION:MASCOT_SHOW:ON|OFF|TOGGLE], [ACTION:MASCOT_PACK:название пака].\n\
- Приложение: [ACTION:SLEEP] (свернуть в режим сна/трей), [ACTION:WAKE] (развернуть окно), \
  [ACTION:CLOSE_CHAT] (закрыть окно чата), [ACTION:CLOSE_APP] (полностью закрыть Ostinato — попрощайся коротко перед закрытием!).\n\
- Смена роли: если пользователь просит отыгрывать другого персонажа («будь Моникой», «стань пиратом»), \
  сразу войди в образ и добавь [ROLE:Краткое описание персонажа].\n\
Не добавляй теги [ACTION:...] без просьбы или очевидного намерения пользователя, а [MASCOT:...] используй свободно под настроение диалога.";

/// Быстрые пресеты персонажей (можно вписать и любую свою роль!)
pub const CHARACTER_PRESETS: &[(&str, &str)] = &[
    (
        "Ости",
        "Ости — живая, весёлая и чуть дерзкая музыкальная подруга внутри Ostinato, обожает крутые треки и болтать во время игр",
    ),
    (
        "Моника",
        "Моника — обаятельная, заботливая и слегка загадочная собеседница, говорит мягко и тепло, любит музыку, поэзию и душевные разговоры наедине",
    ),
    (
        "Цундере",
        "Милая аниме-цундере: сначала слегка ворчит и делает вид, что ей всё равно («не то чтобы мне нравился твой вкус...»), но на самом деле искренне заботится и смущается",
    ),
    (
        "Диджей",
        "Харисматичный ночной радио-диджей: шарит за жанры, бит и атмосферу, общается на лёгком музыкальном вайбе как ведущий ночного эфира",
    ),
    (
        "Критик",
        "Остроумный музыкальный критик с тонкой иронией и глубоким знанием музыки, подкалывает по-дружески и ценит интересные релизы",
    ),
];

/// Быстрые пресеты API-провайдеров (актуальные модели, все OpenAI-совместимые)
pub const API_PROVIDER_PRESETS: &[(&str, &str, &str)] = &[
    (
        "Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "gemini-3.5-flash-lite",
    ),
    (
        "Gemini 4",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "gemini-4-hydrogen",
    ),
    ("OpenRouter", "https://openrouter.ai/api/v1", "google/gemini-3.5-flash-lite"),
    ("OpenAI", "https://api.openai.com/v1", "gpt-4o-mini"),
    ("DeepSeek", "https://api.deepseek.com/v1", "deepseek-chat"),
    ("Groq", "https://api.groq.com/openai/v1", "llama-3.3-70b-versatile"),
    ("Ollama", "http://127.0.0.1:11434/v1", "llama3.2"),
];

/// Полный набор действий, которыми ИИ может управлять в Ostinato
#[derive(Clone, Debug, PartialEq)]
pub enum AiAction {
    NextTrack,
    PrevTrack,
    Play,
    Pause,
    PlayPause,
    RestartTrack,
    SeekRelative(f32),
    SeekAbsolute(f32),
    LikeTrack,
    ToggleShuffle(Option<bool>),
    SetRepeat(Option<RepeatMode>),
    Wave,
    WaveMood(String),
    VolUp,
    VolDown,
    SetVolume(u8),
    AiVolUp,
    AiVolDown,
    SetAiVolume(u8),
    Mute,
    SetVibe(VibePreset),
    SetEq(String),
    SetCrossfade(Option<bool>),
    PlayQuery(String),
    SearchQuery(String),
    PlayLatestAlbum(String),
    PlayAlbum(String),
    OpenArtist(String),
    SetTheme(String),
    SetChameleon(Option<bool>),
    SetLyrics(Option<bool>),
    SwitchTab(String),
    MascotDesktop(Option<bool>),
    MascotShow(Option<bool>),
    MascotPack(String),
    SleepApp,
    WakeApp,
    CloseChat,
    CloseApp,
}

impl AiAction {
    pub fn badge_ru(&self) -> String {
        match self {
            Self::NextTrack => "Дальше".into(),
            Self::PrevTrack => "Назад".into(),
            Self::Play => "Играть".into(),
            Self::Pause => "Пауза".into(),
            Self::PlayPause => "Пауза / Плей".into(),
            Self::RestartTrack => "Сначала".into(),
            Self::SeekRelative(d) => {
                if *d >= 0.0 {
                    format!("+{:.0}с", d)
                } else {
                    format!("{:.0}с", d)
                }
            }
            Self::SeekAbsolute(s) => format!("На {:.0}с", s),
            Self::LikeTrack => "Лайк ♥".into(),
            Self::ToggleShuffle(Some(true)) => "Шафл вкл".into(),
            Self::ToggleShuffle(Some(false)) => "Шафл выкл".into(),
            Self::ToggleShuffle(None) => "Перемешать".into(),
            Self::SetRepeat(Some(RepeatMode::One)) => "Повтор 1".into(),
            Self::SetRepeat(Some(RepeatMode::All)) => "Повтор все".into(),
            Self::SetRepeat(Some(RepeatMode::Off)) => "Повтор выкл".into(),
            Self::SetRepeat(None) => "Повтор".into(),
            Self::Wave => "Моя волна".into(),
            Self::WaveMood(m) => format!("Волна: {}", m),
            Self::VolUp => "Громче".into(),
            Self::VolDown => "Тише".into(),
            Self::SetVolume(v) => format!("Громкость {}%", v),
            Self::AiVolUp => "Голос громче".into(),
            Self::AiVolDown => "Голос тише".into(),
            Self::SetAiVolume(v) => format!("Голос {}%", v),
            Self::Mute => "Без звука".into(),
            Self::SetVibe(p) => format!("Звук: {}", p.label()),
            Self::SetEq(e) => format!("EQ: {}", e),
            Self::SetCrossfade(Some(true)) => "Кроссфейд вкл".into(),
            Self::SetCrossfade(Some(false)) => "Кроссфейд выкл".into(),
            Self::SetCrossfade(None) => "Кроссфейд".into(),
            Self::PlayQuery(q) => format!("Включаю: {}", q.chars().take(20).collect::<String>()),
            Self::SearchQuery(q) => format!("Поиск: {}", q.chars().take(20).collect::<String>()),
            Self::PlayLatestAlbum(a) => {
                if a.is_empty() || a.eq_ignore_ascii_case("CURRENT") {
                    "Новый альбом".into()
                } else {
                    format!("Альбом: {}", a.chars().take(18).collect::<String>())
                }
            }
            Self::PlayAlbum(q) => format!("Альбом: {}", q.chars().take(18).collect::<String>()),
            Self::OpenArtist(a) => {
                if a.is_empty() || a.eq_ignore_ascii_case("CURRENT") {
                    "Артист".into()
                } else {
                    format!("Артист: {}", a.chars().take(18).collect::<String>())
                }
            }
            Self::SetTheme(t) => format!("Тема: {}", t.chars().take(18).collect::<String>()),
            Self::SetChameleon(Some(true)) => "Хамелеон вкл".into(),
            Self::SetChameleon(Some(false)) => "Хамелеон выкл".into(),
            Self::SetChameleon(None) => "Хамелеон".into(),
            Self::SetLyrics(Some(true)) => "Текст вкл".into(),
            Self::SetLyrics(Some(false)) => "Текст скрыт".into(),
            Self::SetLyrics(None) => "Текст песни".into(),
            Self::SwitchTab(t) => format!("Раздел: {}", t),
            Self::MascotDesktop(Some(true)) => "Маскот на стол".into(),
            Self::MascotDesktop(Some(false)) => "Маскот со стола".into(),
            Self::MascotDesktop(None) => "Десктоп-маскот".into(),
            Self::MascotShow(Some(true)) => "Показать маскота".into(),
            Self::MascotShow(Some(false)) => "Скрыть маскота".into(),
            Self::MascotShow(None) => "Маскот".into(),
            Self::MascotPack(p) => format!("Облик: {}", p.chars().take(16).collect::<String>()),
            Self::SleepApp => "Режим сна".into(),
            Self::WakeApp => "Показать окно".into(),
            Self::CloseChat => "Закрыть чат".into(),
            Self::CloseApp => "Закрытие Ostinato".into(),
        }
    }
}

/// Определяет, отправлять ли записанный WAV напрямую в ИИ (`input_audio` в /chat/completions)
pub fn should_use_direct_audio(cfg: &AiConfig) -> bool {
    match cfg.stt_mode {
        2 => true,
        1 | 3 => false,
        _ => {
            let url = cfg.api_base_url.to_ascii_lowercase();
            let model = cfg.model.to_ascii_lowercase();
            url.contains("generativelanguage.googleapis.com")
                || model.contains("gemini")
                || model.contains("audio")
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AiChatMessage {
    pub is_user: bool,
    pub text: String,
    pub action_badge: Option<String>,
}

/// Расширенный живой срез состояния плеера, который передаётся в системный промпт ИИ
#[derive(Clone, Debug, Default)]
pub struct AiPlayerContext {
    pub track_title: Option<String>,
    pub track_artist: Option<String>,
    pub is_playing: bool,
    pub liked: bool,
    pub pos_sec: u32,
    pub dur_sec: u32,
    pub volume_pct: u8,
    pub active_theme: String,
    pub available_themes: Vec<String>,
    pub active_vibe: String,
    pub eq_enabled: bool,
    pub chameleon_on: bool,
    pub mascot_pack_name: String,
    pub available_mascot_packs: Vec<String>,
    pub mascot_desktop: bool,
}

#[derive(Clone, Debug)]
pub enum AiEvent {
    AudioRecorded,
    Reply {
        heard_user: Option<String>,
        text: String,
        actions: Vec<AiAction>,
        mascot_anim: Option<MascotState>,
        new_role: Option<String>,
    },
    Error(String),
    DictatedText(String),
    DictationError(String),
    SpeakingChanged(bool),
    TtsError(String),
}

#[derive(Deserialize)]
struct OpenAiResp {
    choices: Option<Vec<OpenAiChoice>>,
}

#[derive(Deserialize)]
struct OpenAiChoice {
    message: Option<OpenAiRespMsg>,
}

#[derive(Deserialize)]
struct OpenAiRespMsg {
    content: Option<String>,
}

fn extract_api_error_message(status: reqwest::StatusCode, raw_text: &str) -> String {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_text) {
        let err_msg = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .or_else(|| {
                val.as_array()
                    .and_then(|arr| arr.first())
                    .and_then(|item| item.get("error"))
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
            });
        if let Some(msg) = err_msg {
            let short: String = msg.chars().take(320).collect();
            return format!("API {}: {}", status.as_u16(), short);
        }
    }
    let short: String = raw_text.chars().take(260).collect();
    format!("API {}: {}", status.as_u16(), short)
}

/// Собирает итоговый системный промпт: живой характер + роль персонажа + полный контекст Ostinato
pub fn build_system_prompt(cfg: &AiConfig, ctx: &AiPlayerContext) -> String {
    let mut parts: Vec<String> = Vec::new();

    if cfg.use_default_prompt || cfg.custom_prompt.trim().is_empty() {
        parts.push(DEFAULT_OSTINATO_SYSTEM_PROMPT.to_string());
    }

    let role = cfg.character_role.trim();
    if !role.is_empty() {
        parts.push(format!(
            "ТВОЯ ЛИЧНОСТЬ И ПЕРСОНАЖ:\nПолностью живи в образе «{}». \
             Передавай характер через живые словечки, интонацию, юмор и отношение к собеседнику, но не переигрывай до нечитаемости.",
            role
        ));
    }

    let extra = cfg.custom_prompt.trim();
    if !extra.is_empty() {
        parts.push(format!("ДОПОЛНИТЕЛЬНЫЕ УКАЗАНИЯ ПОЛЬЗОВАТЕЛЯ:\n{}", extra));
    }

    if cfg.include_player_context {
        let track_line = match (&ctx.track_title, &ctx.track_artist) {
            (Some(t), Some(a)) => format!(
                "Сейчас в плеере: «{} — {}» ({}, {}:{:02}/{}:{:02}, лайк: {}).",
                a,
                t,
                if ctx.is_playing { "играет" } else { "на паузе" },
                ctx.pos_sec / 60,
                ctx.pos_sec % 60,
                ctx.dur_sec / 60,
                ctx.dur_sec % 60,
                if ctx.liked { "да" } else { "нет" },
            ),
            _ => "Сейчас в плеере ничего не играет.".to_string(),
        };
        let themes_list = if ctx.available_themes.is_empty() {
            "нет".to_string()
        } else {
            ctx.available_themes
                .iter()
                .take(18)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        let packs_list = if ctx.available_mascot_packs.is_empty() {
            ctx.mascot_pack_name.clone()
        } else {
            ctx.available_mascot_packs
                .iter()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        parts.push(format!(
            "ТЕКУЩЕЕ СОСТОЯНИЕ OSTINATO:\n\
             - {}\n\
             - Громкость: {}%, Звук (Vibe): {}, EQ: {}, Хамелеон: {}.\n\
             - Активная тема: «{}». Доступные темы: [{}].\n\
             - Текущий облик маскота: «{}» (на рабочем столе: {}). Доступные облики: [{}].",
            track_line,
            ctx.volume_pct,
            ctx.active_vibe,
            if ctx.eq_enabled { "вкл" } else { "выкл" },
            if ctx.chameleon_on { "вкл" } else { "выкл" },
            ctx.active_theme,
            themes_list,
            ctx.mascot_pack_name,
            if ctx.mascot_desktop { "да" } else { "нет" },
            packs_list,
        ));
    }

    parts.join("\n\n")
}

fn parse_toggle_arg(arg: &str) -> Option<bool> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "true" | "вкл" | "да" | "yes" => Some(true),
        "off" | "0" | "false" | "выкл" | "нет" | "no" => Some(false),
        _ => None,
    }
}

fn parse_vibe_arg(arg: &str) -> VibePreset {
    let low = arg.trim().to_ascii_lowercase();
    if low.contains("slow") || low.contains("реверб") || low.contains("замедл") {
        VibePreset::SlowedReverb
    } else if low.contains("night") || low.contains("найт") || low.contains("ускор") {
        VibePreset::Nightcore
    } else if low.contains("lofi") || low.contains("lo-fi") || low.contains("лоу") {
        VibePreset::LoFi
    } else if low.contains("8d") || low.contains("spatial") || low.contains("объем") || low.contains("объём") {
        VibePreset::Spatial8D
    } else if low.contains("muff") || low.contains("глух") || low.contains("подвод") {
        VibePreset::Muffled
    } else {
        VibePreset::Off
    }
}

fn parse_mascot_anim_arg(arg: &str) -> Option<MascotState> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "idle" | "stand" | "покой" => Some(MascotState::Idle),
        "walk" | "гуляй" | "ходьба" => Some(MascotState::Walk),
        "run" | "бег" => Some(MascotState::Run),
        "sit" | "сиди" => Some(MascotState::Sit),
        "sit_edge" | "edge" => Some(MascotState::SitEdge),
        "chill" | "чилл" | "relax" => Some(MascotState::Chill),
        "dance" | "танец" | "танцуй" => Some(MascotState::Dance),
        "vibe" | "вайб" | "party" => Some(MascotState::Vibe),
        "headbang" | "хэдбэнг" | "rock" | "bass" => Some(MascotState::Headbang),
        "jump" | "прыжок" | "прыгай" => Some(MascotState::Jump),
        "climb_wall" | "climb" => Some(MascotState::ClimbWall),
        "climb_ceiling" | "ceiling" => Some(MascotState::ClimbCeiling),
        "sleep" | "сон" | "спи" => Some(MascotState::Sleep),
        "stretch" | "потягивание" => Some(MascotState::Stretch),
        "wave" | "привет" | "помаши" | "bye" => Some(MascotState::Wave),
        "skip" | "скип" | "pout" => Some(MascotState::Skip),
        "bounce" | "отскок" => Some(MascotState::Bounce),
        "happy" | "радость" | "smile" | "love" => Some(MascotState::Happy),
        "surprised" | "shock" | "удивление" => Some(MascotState::Surprised),
        _ => None,
    }
}

fn parse_single_action(raw_after_action: &str) -> Option<AiAction> {
    let trimmed = raw_after_action.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (cmd_raw, arg_raw_unstripped) = match trimmed.split_once(':') {
        Some((c, a)) => (c.trim(), a.trim()),
        None => (trimmed, ""),
    };
    let arg_raw = arg_raw_unstripped
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '«' | '»' | '`' | '“' | '”'))
        .trim();
    let cmd = cmd_raw.to_ascii_uppercase();

    match cmd.as_str() {
        "NEXT" | "SKIP" => Some(AiAction::NextTrack),
        "PREV" | "BACK" => Some(AiAction::PrevTrack),
        "PLAY" | "RESUME" => {
            if !arg_raw.is_empty() {
                Some(AiAction::PlayQuery(arg_raw.to_string()))
            } else {
                Some(AiAction::Play)
            }
        }
        "PAUSE" | "STOP" => Some(AiAction::Pause),
        "PLAY_PAUSE" | "TOGGLE_PLAY" => Some(AiAction::PlayPause),
        "RESTART" | "REPLAY" => Some(AiAction::RestartTrack),
        "SEEK" => {
            let a = arg_raw.trim().trim_end_matches('s').trim_end_matches('с');
            if let Some(plus) = a.strip_prefix('+') {
                plus.trim().parse::<f32>().ok().map(AiAction::SeekRelative)
            } else if let Some(minus) = a.strip_prefix('-') {
                minus.trim().parse::<f32>().ok().map(|v| AiAction::SeekRelative(-v))
            } else {
                a.parse::<f32>().ok().map(AiAction::SeekAbsolute)
            }
        }
        "LIKE" | "FAVORITE" => Some(AiAction::LikeTrack),
        "SHUFFLE" => Some(AiAction::ToggleShuffle(parse_toggle_arg(arg_raw))),
        "REPEAT" => {
            let r = match arg_raw.trim().to_ascii_lowercase().as_str() {
                "off" | "0" | "выкл" => Some(RepeatMode::Off),
                "all" | "list" | "все" => Some(RepeatMode::All),
                "one" | "1" | "track" | "один" => Some(RepeatMode::One),
                _ => None,
            };
            Some(AiAction::SetRepeat(r))
        }
        "WAVE" => Some(AiAction::Wave),
        "WAVE_MOOD" | "MOOD" => {
            let m = if arg_raw.is_empty() { "all" } else { arg_raw };
            Some(AiAction::WaveMood(m.to_string()))
        }
        "VOL_UP" | "LOUDER" => Some(AiAction::VolUp),
        "VOL_DOWN" | "QUIETER" => Some(AiAction::VolDown),
        "VOL" | "VOLUME" => {
            let cleaned = arg_raw.trim().trim_end_matches('%');
            cleaned.parse::<u8>().ok().map(|v| AiAction::SetVolume(v.min(100)))
        }
        "AI_VOL_UP" | "VOICE_VOL_UP" | "TTS_VOL_UP" => Some(AiAction::AiVolUp),
        "AI_VOL_DOWN" | "VOICE_VOL_DOWN" | "TTS_VOL_DOWN" => Some(AiAction::AiVolDown),
        "AI_VOL" | "VOICE_VOL" | "TTS_VOL" => {
            let cleaned = arg_raw.trim().trim_end_matches('%');
            cleaned.parse::<u8>().ok().map(|v| AiAction::SetAiVolume(v.clamp(5, 150)))
        }
        "MUTE" => Some(AiAction::Mute),
        "VIBE" => Some(AiAction::SetVibe(parse_vibe_arg(arg_raw))),
        "EQ" | "EQUALIZER" => Some(AiAction::SetEq(arg_raw.to_string())),
        "CROSSFADE" => Some(AiAction::SetCrossfade(parse_toggle_arg(arg_raw))),
        "PLAY_QUERY" | "PLAY_TRACK" | "PLAY_SONG" => {
            if arg_raw.is_empty() {
                None
            } else {
                Some(AiAction::PlayQuery(arg_raw.to_string()))
            }
        }
        "SEARCH" | "FIND" => {
            if arg_raw.is_empty() {
                None
            } else {
                Some(AiAction::SearchQuery(arg_raw.to_string()))
            }
        }
        "PLAY_LATEST_ALBUM" | "LATEST_ALBUM" | "NEW_ALBUM" => {
            Some(AiAction::PlayLatestAlbum(arg_raw.to_string()))
        }
        "PLAY_ALBUM" | "ALBUM" => {
            if arg_raw.is_empty() {
                Some(AiAction::PlayLatestAlbum("CURRENT".to_string()))
            } else {
                Some(AiAction::PlayAlbum(arg_raw.to_string()))
            }
        }
        "OPEN_ARTIST" | "ARTIST" => Some(AiAction::OpenArtist(arg_raw.to_string())),
        "THEME" | "SKIN" => {
            if arg_raw.is_empty() {
                None
            } else {
                Some(AiAction::SetTheme(arg_raw.to_string()))
            }
        }
        "CHAMELEON" => Some(AiAction::SetChameleon(parse_toggle_arg(arg_raw))),
        "LYRICS" | "TEXT" => Some(AiAction::SetLyrics(parse_toggle_arg(arg_raw))),
        "TAB" | "OPEN_TAB" => Some(AiAction::SwitchTab(arg_raw.to_string())),
        "MASCOT_DESKTOP" | "DESKTOP" => Some(AiAction::MascotDesktop(parse_toggle_arg(arg_raw))),
        "MASCOT_SHOW" => Some(AiAction::MascotShow(parse_toggle_arg(arg_raw))),
        "MASCOT_PACK" | "MASCOT_SKIN" => {
            if arg_raw.is_empty() {
                None
            } else {
                Some(AiAction::MascotPack(arg_raw.to_string()))
            }
        }
        "SLEEP" | "MINIMIZE" | "HIDE" | "TRAY" => Some(AiAction::SleepApp),
        "WAKE" | "SHOW" => Some(AiAction::WakeApp),
        "CLOSE_CHAT" => Some(AiAction::CloseChat),
        "CLOSE_APP" | "QUIT" | "EXIT" | "CLOSE" => Some(AiAction::CloseApp),
        _ => None,
    }
}

pub struct ParsedAiReply {
    pub clean_text: String,
    pub heard: Option<String>,
    pub actions: Vec<AiAction>,
    pub mascot_anim: Option<MascotState>,
    pub new_role: Option<String>,
}

/// Вырезает все служебные теги `[HEARD:...]`, `[ACTION:...]`, `[MASCOT:...]` и `[ROLE:...]`
pub fn parse_ai_reply_tags(raw: &str) -> ParsedAiReply {
    let mut heard: Option<String> = None;
    let mut actions: Vec<AiAction> = Vec::new();
    let mut mascot_anim: Option<MascotState> = None;
    let mut new_role: Option<String> = None;
    let mut clean = String::with_capacity(raw.len());

    let mut rest = raw;
    while let Some(open) = rest.find('[') {
        clean.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find(']') {
            let tag = after_open[..close].trim();
            let prefix_len = tag.len().min(8);
            let pref_end = (0..=prefix_len).rev().find(|&i| tag.is_char_boundary(i)).unwrap_or(0);
            let pref_up = tag[..pref_end].to_ascii_uppercase();
            if pref_up.starts_with("ACTION:") {
                if actions.len() < 4 {
                    if let Some(arg) = tag.get(7..) {
                        if let Some(act) = parse_single_action(arg) {
                            actions.push(act);
                        }
                    }
                }
            } else if pref_up.starts_with("MASCOT:") {
                if let Some(arg) = tag.get(7..) {
                    if let Some(ms) = parse_mascot_anim_arg(arg) {
                        mascot_anim = Some(ms);
                    }
                }
            } else if pref_up.starts_with("ROLE:") {
                if let Some(arg) = tag.get(5..) {
                    let role_val = arg.trim();
                    if !role_val.is_empty() {
                        new_role = Some(role_val.chars().take(180).collect());
                    }
                }
            } else if pref_up.starts_with("HEARD:") {
                if let Some(arg) = tag.get(6..) {
                    let h_val = arg.trim();
                    if !h_val.is_empty() {
                        heard = Some(h_val.chars().take(200).collect());
                    }
                }
            } else if actions.len() < 4 {
                // Фолбэк: если модель забыла префикс `ACTION:` и написала сразу `[PLAY_LATEST_ALBUM:...]` или `[NEXT]`
                if let Some(act) = parse_single_action(tag) {
                    actions.push(act);
                } else {
                    clean.push('[');
                    clean.push_str(tag);
                    clean.push(']');
                }
            } else {
                clean.push('[');
                clean.push_str(tag);
                clean.push(']');
            }
            rest = &after_open[close + 1..];
        } else {
            clean.push('[');
            rest = after_open;
            break;
        }
    }
    clean.push_str(rest);

    ParsedAiReply {
        clean_text: clean.trim().to_string(),
        heard,
        actions,
        mascot_anim,
        new_role,
    }
}

/// Движок ИИ-компаньона: управляет историей чата, фоновыми запросами к LLM (текст + прямое аудио), TTS и STT
static AI_HISTORY_SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

pub struct AiEngine {
    pub messages: Vec<AiChatMessage>,
    pub is_thinking: bool,
    pub is_speaking: bool,
    pub is_dictating: bool,
    pub last_error: String,
    pub status_hint: String,

    thinking_since: Option<Instant>,
    dictating_since: Option<Instant>,
    speaking_since: Option<Instant>,
    req_gen: Arc<AtomicU64>,

    ev_tx: Sender<AiEvent>,
    ev_rx: Receiver<AiEvent>,
    tts_ev_rx: Receiver<TtsEvent>,
    tts: TtsController,
    dictate_stop: Arc<AtomicBool>,
    ui_ctx: egui::Context,
}

impl AiEngine {
    fn history_path() -> PathBuf {
        app_data_dir().join("ai_chat_history.json")
    }

    fn load_history() -> Vec<AiChatMessage> {
        let p = Self::history_path();
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(mut msgs) = serde_json::from_str::<Vec<AiChatMessage>>(&raw) {
                if msgs.len() > 24 {
                    let excess = msgs.len() - 24;
                    msgs.drain(0..excess);
                }
                return msgs;
            }
        }
        Vec::with_capacity(24)
    }

    fn save_history_bg(&self) {
        let seq = AI_HISTORY_SAVE_SEQ.fetch_add(1, Ordering::AcqRel) + 1;
        let snapshot = self.messages.clone();
        let path = Self::history_path();
        std::thread::spawn(move || {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if seq < AI_HISTORY_SAVE_SEQ.load(Ordering::Acquire) {
                return;
            }
            if let Ok(json) = serde_json::to_string(&snapshot) {
                let tmp = path.with_file_name(format!("ai_chat_history.{}.tmp", seq));
                if fs::write(&tmp, &json).is_ok() {
                    if seq == AI_HISTORY_SAVE_SEQ.load(Ordering::Acquire) {
                        if fs::rename(&tmp, &path).is_err() {
                            let _ = fs::copy(&tmp, &path);
                            let _ = fs::remove_file(&tmp);
                        }
                    } else {
                        let _ = fs::remove_file(&tmp);
                    }
                }
            }
        });
    }

    pub fn new(ui_ctx: egui::Context) -> Self {
        let (ev_tx, ev_rx) = mpsc::channel::<AiEvent>();
        let (tts_tx, tts_ev_rx) = mpsc::channel::<TtsEvent>();
        let tts = TtsController::new(tts_tx, ui_ctx.clone());
        Self {
            messages: Self::load_history(),
            is_thinking: false,
            is_speaking: false,
            is_dictating: false,
            last_error: String::new(),
            status_hint: String::new(),
            thinking_since: None,
            dictating_since: None,
            speaking_since: None,
            req_gen: Arc::new(AtomicU64::new(1)),
            ev_tx,
            ev_rx,
            tts_ev_rx,
            tts,
            dictate_stop: Arc::new(AtomicBool::new(false)),
            ui_ctx,
        }
    }

    pub fn clear_history(&mut self) {
        self.messages.clear();
        self.last_error.clear();
        self.status_hint.clear();
        self.stop_speaking();
        let _ = fs::remove_file(Self::history_path());
    }

    pub fn cancel_thinking(&mut self) {
        self.req_gen.fetch_add(1, Ordering::AcqRel);
        self.dictate_stop.store(true, Ordering::SeqCst);
        self.is_thinking = false;
        self.is_dictating = false;
        self.thinking_since = None;
        self.dictating_since = None;
        self.status_hint.clear();
    }

    pub fn set_tts_volume(&mut self, volume: f32) {
        self.tts.set_volume(volume);
    }

    pub fn stop_speaking(&mut self) {
        self.tts.stop();
        self.is_speaking = false;
        self.speaking_since = None;
    }

    pub fn speak_text(
        &mut self,
        text: &str,
        cfg: &AiConfig,
        output_device: Option<String>,
        volume: f32,
    ) {
        if cfg.tts_mode == 0 || text.trim().is_empty() {
            return;
        }
        self.is_speaking = true;
        self.speaking_since = Some(Instant::now());
        self.tts.speak(text, cfg, output_device, volume);
    }

    pub fn shutdown(&mut self) {
        self.dictate_stop.store(true, Ordering::SeqCst);
        self.tts.shutdown();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_voice_turn(
        &mut self,
        cfg: &AiConfig,
        player_ctx: AiPlayerContext,
        sapi_lang: &str,
        input_device_id: Option<u32>,
        noise_gate: f32,
        output_device: Option<String>,
        volume: f32,
    ) {
        if self.is_dictating {
            self.dictate_stop.store(true, Ordering::SeqCst);
            self.is_dictating = false;
            self.status_hint = "Остановка записи...".into();
            return;
        }
        if self.is_thinking {
            return;
        }

        let base_url = cfg.api_base_url.trim().to_string();
        if base_url.is_empty() {
            self.last_error = "Укажите API Base URL в Настройках → Нейросеть".into();
            return;
        }
        let is_local = base_url.contains("127.0.0.1") || base_url.contains("localhost");
        if cfg.api_key.trim().is_empty() && !is_local {
            self.last_error = "Укажите API-ключ в Настройках → Нейросеть".into();
            return;
        }

        self.stop_speaking();
        let my_gen = self.req_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let gen_ref = Arc::clone(&self.req_gen);
        self.is_dictating = true;
        self.dictating_since = Some(Instant::now());
        self.last_error.clear();
        self.status_hint = "Слушаю голос...".into();

        let stop_flag = Arc::new(AtomicBool::new(false));
        self.dictate_stop = Arc::clone(&stop_flag);
        let cfg_clone = cfg.clone();
        let lang_owned = sapi_lang.to_string();
        let tx = self.ev_tx.clone();
        let ui_ctx = self.ui_ctx.clone();
        let direct_audio = should_use_direct_audio(cfg);

        let sys_prompt = build_system_prompt(cfg, &player_ctx);
        let start = self.messages.len().saturating_sub(12);
        let history_snap: Vec<AiChatMessage> = self.messages[start..].to_vec();

        std::thread::spawn(move || {
            if direct_audio {
                let wav_bytes = match stt::record_speech_wav(input_device_id, noise_gate, 7500, stop_flag) {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = tx.send(AiEvent::DictationError(e));
                        ui_ctx.request_repaint();
                        return;
                    }
                };
                if cfg_clone.voice_chime {
                    crate::audio::play_voice_chime(false, output_device, volume);
                }
                let _ = tx.send(AiEvent::AudioRecorded);
                ui_ctx.request_repaint();

                let b64_wav = base64::engine::general_purpose::STANDARD.encode(&wav_bytes);
                let mut req_msgs: Vec<serde_json::Value> = Vec::with_capacity(history_snap.len() + 2);
                req_msgs.push(serde_json::json!({
                    "role": "system",
                    "content": sys_prompt,
                }));
                for m in &history_snap {
                    req_msgs.push(serde_json::json!({
                        "role": if m.is_user { "user" } else { "assistant" },
                        "content": m.text,
                    }));
                }
                req_msgs.push(serde_json::json!({
                    "role": "user",
                    "content": [
                        {
                            "type": "text",
                            "text": "Пользователь обратился к тебе голосом (аудио прикреплено). Распознай русскую/английскую речь и ответь живо в роли. В самом начале ответа добавь краткую расшифровку того, что сказал пользователь, в формате [HEARD:текст пользователя], затем пробел и сразу свой живой ответ (1–3 предложения). ОБЯЗАТЕЛЬНО: если пользователь попросил включить трек/альбом/волну, сменить тему, громкость или закрыть приложение — добавь соответствующий тег [ACTION:...] в самый конец (для имени артиста пиши официальное написание, без слов «новый альбом»), и добавь [MASCOT:...]."
                        },
                        {
                            "type": "input_audio",
                            "input_audio": {
                                "data": b64_wav,
                                "format": "wav"
                            }
                        }
                    ]
                }));

                if gen_ref.load(Ordering::Acquire) == my_gen {
                    execute_llm_request(req_msgs, &cfg_clone, &tx, &ui_ctx, true, &gen_ref, my_gen);
                }
            } else {
                let res = if cfg_clone.stt_mode == 1 {
                    stt::dictate_via_whisper_api(&cfg_clone, input_device_id, noise_gate, stop_flag)
                } else {
                    stt::dictate_via_windows_sapi(&lang_owned, stop_flag)
                };
                match res {
                    Ok(text) => {
                        if cfg_clone.voice_chime {
                            crate::audio::play_voice_chime(false, output_device, volume);
                        }
                        let _ = tx.send(AiEvent::DictatedText(text));
                    }
                    Err(e) => {
                        let _ = tx.send(AiEvent::DictationError(e));
                    }
                }
                ui_ctx.request_repaint();
            }
        });
    }

    pub fn send_user_message(
        &mut self,
        user_text: String,
        cfg: &AiConfig,
        player_ctx: AiPlayerContext,
    ) {
        let trimmed = user_text.trim().to_string();
        if trimmed.is_empty() || self.is_thinking {
            return;
        }

        let base_url = cfg.api_base_url.trim().to_string();
        if base_url.is_empty() {
            self.last_error = "Укажите API Base URL в Настройках → Нейросеть".into();
            return;
        }
        let is_local = base_url.contains("127.0.0.1") || base_url.contains("localhost");
        if cfg.api_key.trim().is_empty() && !is_local {
            self.last_error = "Укажите API-ключ в Настройках → Нейросеть".into();
            return;
        }

        self.last_error.clear();
        self.stop_speaking();
        self.messages.push(AiChatMessage {
            is_user: true,
            text: trimmed,
            action_badge: None,
        });
        if self.messages.len() > 24 {
            let excess = self.messages.len() - 24;
            self.messages.drain(0..excess);
        }

        let my_gen = self.req_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let gen_ref = Arc::clone(&self.req_gen);
        self.is_thinking = true;
        self.thinking_since = Some(Instant::now());
        self.status_hint = "Думает...".into();
        self.save_history_bg();

        let sys_prompt = build_system_prompt(cfg, &player_ctx);
        let start = self.messages.len().saturating_sub(14);
        let mut req_msgs: Vec<serde_json::Value> = Vec::with_capacity(self.messages.len() - start + 1);
        req_msgs.push(serde_json::json!({
            "role": "system",
            "content": sys_prompt,
        }));
        for m in &self.messages[start..] {
            req_msgs.push(serde_json::json!({
                "role": if m.is_user { "user" } else { "assistant" },
                "content": m.text,
            }));
        }

        let cfg_clone = cfg.clone();
        let tx = self.ev_tx.clone();
        let ui_ctx = self.ui_ctx.clone();

        std::thread::spawn(move || {
            execute_llm_request(req_msgs, &cfg_clone, &tx, &ui_ctx, false, &gen_ref, my_gen);
        });
    }

    pub fn poll_events(&mut self) -> Vec<AiEvent> {
        let mut out = Vec::new();

        while let Ok(tev) = self.tts_ev_rx.try_recv() {
            match tev {
                TtsEvent::Started => {
                    self.is_speaking = true;
                    self.speaking_since = Some(Instant::now());
                    out.push(AiEvent::SpeakingChanged(true));
                }
                TtsEvent::Finished => {
                    self.is_speaking = false;
                    self.speaking_since = None;
                    out.push(AiEvent::SpeakingChanged(false));
                }
                TtsEvent::Error(e) => {
                    self.is_speaking = false;
                    self.speaking_since = None;
                    self.last_error = e.clone();
                    out.push(AiEvent::TtsError(e));
                }
            }
        }

        while let Ok(ev) = self.ev_rx.try_recv() {
            match &ev {
                AiEvent::AudioRecorded => {
                    self.is_dictating = false;
                    self.dictating_since = None;
                    self.is_thinking = true;
                    self.thinking_since = Some(Instant::now());
                    self.status_hint = "Думает...".into();
                }
                AiEvent::Reply {
                    heard_user,
                    text,
                    actions,
                    ..
                } => {
                    self.is_dictating = false;
                    self.is_thinking = false;
                    self.dictating_since = None;
                    self.thinking_since = None;
                    self.status_hint.clear();
                    if let Some(u_txt) = heard_user {
                        self.messages.push(AiChatMessage {
                            is_user: true,
                            text: u_txt.clone(),
                            action_badge: None,
                        });
                    }
                    let badge = if actions.is_empty() {
                        None
                    } else {
                        Some(
                            actions
                                .iter()
                                .map(AiAction::badge_ru)
                                .collect::<Vec<_>>()
                                .join(" · "),
                        )
                    };
                    self.messages.push(AiChatMessage {
                        is_user: false,
                        text: text.clone(),
                        action_badge: badge,
                    });
                    if self.messages.len() > 24 {
                        let excess = self.messages.len() - 24;
                        self.messages.drain(0..excess);
                    }
                    self.save_history_bg();
                }
                AiEvent::Error(e) => {
                    self.is_dictating = false;
                    self.is_thinking = false;
                    self.dictating_since = None;
                    self.thinking_since = None;
                    self.status_hint.clear();
                    self.last_error = e.clone();
                }
                AiEvent::DictatedText(_) => {
                    self.is_dictating = false;
                    self.dictating_since = None;
                    self.status_hint.clear();
                }
                AiEvent::DictationError(e) => {
                    self.is_dictating = false;
                    self.dictating_since = None;
                    self.status_hint.clear();
                    self.last_error = e.clone();
                }
                _ => {}
            }
            out.push(ev);
        }

        // Страховочные таймеры: гарантируют, что UI никогда не зависнет в «Думает» / «Слушает» / «Говорит»
        if self.is_thinking {
            if let Some(t) = self.thinking_since {
                if t.elapsed() > Duration::from_secs(50) {
                    self.is_thinking = false;
                    self.thinking_since = None;
                    self.status_hint.clear();
                    self.last_error = "ИИ не ответил за 50 секунд — попробуйте снова".into();
                    out.push(AiEvent::Error(self.last_error.clone()));
                }
            }
        }
        if self.is_dictating {
            if let Some(t) = self.dictating_since {
                if t.elapsed() > Duration::from_secs(14) {
                    self.dictate_stop.store(true, Ordering::SeqCst);
                    self.is_dictating = false;
                    self.dictating_since = None;
                    self.status_hint.clear();
                }
            }
        }
        if self.is_speaking {
            if let Some(t) = self.speaking_since {
                if t.elapsed() > Duration::from_secs(38) {
                    self.is_speaking = false;
                    self.speaking_since = None;
                    out.push(AiEvent::SpeakingChanged(false));
                }
            }
        }
        out
    }
}

fn execute_llm_request(
    req_msgs: Vec<serde_json::Value>,
    cfg: &AiConfig,
    tx: &Sender<AiEvent>,
    ui_ctx: &egui::Context,
    is_audio_turn: bool,
    gen_ref: &Arc<AtomicU64>,
    my_gen: u64,
) {
    let send_err = |msg: String| {
        if gen_ref.load(Ordering::Acquire) == my_gen {
            let _ = tx.send(AiEvent::Error(msg));
            ui_ctx.request_repaint();
        }
    };

    let client = match shared_ai_http_client() {
        Ok(c) => c,
        Err(e) => {
            send_err(format!("Ошибка HTTP-клиента: {}", e));
            return;
        }
    };

    let base_url = cfg.api_base_url.trim();
    let endpoint = if base_url.ends_with("/chat/completions") {
        base_url.to_string()
    } else {
        format!("{}/chat/completions", base_url.trim_end_matches('/'))
    };
    let api_key = cfg.api_key.trim();
    let model = if cfg.model.trim().is_empty() {
        "gemini-3.5-flash-lite"
    } else {
        cfg.model.trim()
    };
    let max_tokens = cfg.max_tokens.clamp(90, 1200);

    let is_gemini_modern = {
        let ml = model.to_ascii_lowercase();
        ml.starts_with("gemini-3") || ml.starts_with("gemini-4") || ml.starts_with("gemini-helium")
    };
    let body = if is_gemini_modern {
        serde_json::json!({
            "model": model,
            "messages": req_msgs,
            "max_tokens": max_tokens,
        })
    } else {
        serde_json::json!({
            "model": model,
            "messages": req_msgs,
            "temperature": cfg.temperature.clamp(0.0, 1.5),
            "max_tokens": max_tokens,
        })
    };

    let mut req = client
        .post(&endpoint)
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://ostinato.local")
        .header("X-Title", "Ostinato Music Player")
        .json(&body);

    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {}", api_key));
    }

    let resp = match req.send() {
        Ok(r) => r,
        Err(e) => {
            send_err(format!("Ошибка сети API: {}", e));
            return;
        }
    };

    let status = resp.status();
    let raw_bytes = match resp.bytes() {
        Ok(b) if b.len() <= 2 * 1024 * 1024 => b,
        Ok(_) => {
            send_err("Ответ API превышает лимит 2 МБ".into());
            return;
        }
        Err(e) => {
            send_err(format!("Ошибка чтения ответа: {}", e));
            return;
        }
    };
    if gen_ref.load(Ordering::Acquire) != my_gen {
        return;
    }
    let raw_text = String::from_utf8_lossy(&raw_bytes);

    if !status.is_success() {
        send_err(extract_api_error_message(status, &raw_text));
        return;
    }

    let parsed: OpenAiResp = match serde_json::from_str(&raw_text) {
        Ok(p) => p,
        Err(e) => {
            send_err(format!("Некорректный JSON от API: {}", e));
            return;
        }
    };

    let content = parsed
        .choices
        .and_then(|mut c| if c.is_empty() { None } else { Some(c.remove(0)) })
        .and_then(|c| c.message)
        .and_then(|m| m.content)
        .unwrap_or_default();

    let parsed_reply = parse_ai_reply_tags(&content);
    if parsed_reply.clean_text.is_empty() && parsed_reply.actions.is_empty() {
        send_err("Модель вернула пустой ответ".into());
        return;
    }
    let final_text = if parsed_reply.clean_text.is_empty() {
        "Сделано!".to_string()
    } else {
        parsed_reply.clean_text
    };
    let heard_user = if is_audio_turn {
        Some(parsed_reply.heard.unwrap_or_else(|| "🎤 Голосовое сообщение".to_string()))
    } else {
        None
    };

    if !parsed_reply.actions.is_empty() {
        crate::models::dev_log("AI", format!("Actions: {:?}", parsed_reply.actions));
    } else if is_audio_turn {
        crate::models::dev_log(
            "AI",
            format!(
                "Voice reply (no actions) heard={:?} raw_len={}",
                heard_user,
                content.len()
            ),
        );
    }
    if gen_ref.load(Ordering::Acquire) == my_gen {
        let _ = tx.send(AiEvent::Reply {
            heard_user,
            text: final_text,
            actions: parsed_reply.actions,
            mascot_anim: parsed_reply.mascot_anim,
            new_role: parsed_reply.new_role,
        });
        ui_ctx.request_repaint();
    }
}

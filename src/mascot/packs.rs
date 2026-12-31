use crate::mascot::state::{MascotPackInfo, MascotPackKind, MascotState, BUILTIN_PROTO_ID};
use crate::models::app_data_dir;
use eframe::egui::{self, ColorImage, TextureHandle};
use image::AnimationDecoder;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

pub const SKIN_MASCOT_BINDING_FILE: &str = "skin_mascot.json";
pub const SKIN_MASCOT_PACK_DIR: &str = "mascot_pack";

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct ManifestSheetSpec {
    pub file: String,
    pub frame_w: u32,
    pub frame_h: u32,
    pub rows: HashMap<String, [u32; 2]>, // state -> [row_index, frame_count]
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct MascotManifest {
    pub name: Option<String>,
    pub fps: Option<f32>,
    pub faces_right: Option<bool>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub states: HashMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<ManifestSheetSpec>,
    /// Сохраняем поля внешнего manifest.json (schemaVersion, animationSchema, sprites, preview и др.),
    /// чтобы редактор кадров не затирал метаданные веб-пака при сохранении.
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Привязка живого маскота к конкретному скину Ostinato (хранится в <skin_dir>/skin_mascot.json)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct SkinMascotBinding {
    pub pack_id: String,
    pub pack_name: String,
    pub accessory: u8,
}

impl Default for SkinMascotBinding {
    fn default() -> Self {
        Self {
            pack_id: BUILTIN_PROTO_ID.to_string(),
            pack_name: "Ости · Аудио-бот".to_string(),
            accessory: 0,
        }
    }
}

// ============================================================================
// Структуры внешнего формата animation.json (legacy_default_v1 / Shimeji web)
// ============================================================================

#[derive(Deserialize, Default)]
#[serde(default)]
struct ExternalAnimFrame {
    sprite: u32,
    #[serde(rename = "durationTicks", alias = "duration_ticks", alias = "duration")]
    duration_ticks: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ExternalAnimEntry {
    key: String,
    #[serde(rename = "type")]
    anim_type: String,
    subtype: String,
    direction: String,
    frames: Vec<ExternalAnimFrame>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ExternalAnimFile {
    animations: Vec<ExternalAnimEntry>,
}

/// Один кадр анимации с опциональной длительностью (для GIF и animation.json)
pub struct PackFrame {
    pub tex: TextureHandle,
    pub delay_sec: Option<f32>,
}

pub struct LoadedMascotPack {
    #[allow(dead_code)]
    pub id: String,
    pub name: String,
    pub kind: MascotPackKind,
    pub fps: f32,
    pub faces_right_native: bool,
    pub frames: HashMap<MascotState, Vec<PackFrame>>,
    pub aspect: f32,
}

/// Декодированный на CPU кадр (передаётся из фонового потока в UI без фризов)
pub struct DecodedFrameCpu {
    pub key: String,
    pub image: ColorImage,
    pub delay_sec: Option<f32>,
}

/// Ссылка на общий буфер кадра по ключу (дедупликация VRAM)
pub struct DecodedFrameRef {
    pub key: String,
    pub delay_sec: Option<f32>,
}

pub struct DecodedPackCpu {
    pub id: String,
    pub name: String,
    pub kind: MascotPackKind,
    pub fps: f32,
    pub faces_right_native: bool,
    pub aspect: f32,
    pub textures: HashMap<String, ColorImage>,
    pub states: HashMap<MascotState, Vec<DecodedFrameRef>>,
}

impl DecodedPackCpu {
    pub fn upload_to_gpu(self, ctx: &egui::Context, load_gen: u64) -> LoadedMascotPack {
        let mut uploaded: HashMap<String, TextureHandle> = HashMap::with_capacity(self.textures.len());
        for (key, cimg) in self.textures {
            let gpu_key = format!("g{}_{}", load_gen, key);
            let tex = ctx.load_texture(gpu_key, cimg, egui::TextureOptions::LINEAR);
            uploaded.insert(key, tex);
        }
        let mut gpu_frames = HashMap::with_capacity(self.states.len());
        for (st, refs) in self.states {
            let mut v = Vec::with_capacity(refs.len());
            for r in refs {
                if let Some(tex) = uploaded.get(&r.key) {
                    v.push(PackFrame {
                        tex: tex.clone(),
                        delay_sec: r.delay_sec,
                    });
                }
            }
            if !v.is_empty() {
                gpu_frames.insert(st, v);
            }
        }
        LoadedMascotPack {
            id: self.id,
            name: self.name,
            kind: self.kind,
            fps: self.fps,
            faces_right_native: self.faces_right_native,
            frames: gpu_frames,
            aspect: self.aspect,
        }
    }
}

impl LoadedMascotPack {
    pub fn frame_for(&self, state: MascotState, sprite_time: f64) -> Option<&TextureHandle> {
        let get_non_empty = |s: MascotState| self.frames.get(&s).filter(|v| !v.is_empty());
        let list = get_non_empty(state)
            .or_else(|| match state {
                MascotState::Headbang => get_non_empty(MascotState::Vibe).or_else(|| get_non_empty(MascotState::Dance)),
                MascotState::Vibe => get_non_empty(MascotState::Dance),
                MascotState::Chill => get_non_empty(MascotState::Dance).or_else(|| get_non_empty(MascotState::Sit)),
                MascotState::Dance => get_non_empty(MascotState::Walk),
                MascotState::Run => get_non_empty(MascotState::Walk),
                MascotState::SitEdge => get_non_empty(MascotState::Sit),
                MascotState::Sleep => get_non_empty(MascotState::Sit),
                MascotState::Stretch => get_non_empty(MascotState::Happy),
                MascotState::Wave => get_non_empty(MascotState::Happy),
                MascotState::Skip => get_non_empty(MascotState::Surprised),
                MascotState::Jump => get_non_empty(MascotState::Vibe).or_else(|| get_non_empty(MascotState::Happy)),
                MascotState::ClimbCeiling => get_non_empty(MascotState::ClimbWall).or_else(|| get_non_empty(MascotState::Walk)),
                MascotState::ClimbWall => get_non_empty(MascotState::Walk),
                MascotState::Happy => get_non_empty(MascotState::Dance),
                MascotState::Bounce => get_non_empty(MascotState::Surprised).or_else(|| get_non_empty(MascotState::Fall)),
                MascotState::Surprised => get_non_empty(MascotState::Drag),
                MascotState::Fall => get_non_empty(MascotState::Drag),
                _ => None,
            })
            .or_else(|| get_non_empty(MascotState::Idle))
            .or_else(|| self.frames.values().find(|v| !v.is_empty()))?;

        if list.len() == 1 {
            return list.first().map(|f| &f.tex);
        }

        let t = sprite_time.max(0.0);
        if list.iter().any(|f| f.delay_sec.is_some()) {
            let def_dt = 1.0 / (self.fps.clamp(1.0, 24.0) as f64);
            let total: f64 = list
                .iter()
                .map(|f| f.delay_sec.map(|d| d as f64).unwrap_or(def_dt))
                .sum::<f64>()
                .max(0.04);
            let mut cursor = t % total;
            for f in list {
                let d = f.delay_sec.map(|v| v as f64).unwrap_or(def_dt);
                if cursor <= d {
                    return Some(&f.tex);
                }
                cursor -= d;
            }
            return list.last().map(|f| &f.tex);
        }

        let spd = self.fps.clamp(1.0, 24.0) as f64;
        let idx = ((t * spd).floor() as usize) % list.len();
        list.get(idx).map(|f| &f.tex)
    }
}

/// Расширенная схема Shimeji (классические shime1..shime46) на все 21 действие
pub const SHIMEJI_MAPPINGS: &[(MascotState, &[u32])] = &[
    (MascotState::Idle, &[1]),
    (MascotState::Walk, &[1, 2, 1, 3]),
    (MascotState::Run, &[2, 3, 2, 3]),
    (MascotState::Fall, &[4, 1]),
    (MascotState::Drag, &[5, 6, 7, 8, 9, 10]),
    (MascotState::Sit, &[11, 15, 16]),
    (MascotState::SitEdge, &[11, 26, 27, 30, 31]),
    (MascotState::ClimbWall, &[12, 13, 14]),
    (MascotState::ClimbCeiling, &[23, 24, 25]),
    (MascotState::Sleep, &[20, 21, 18, 19]),
    (MascotState::Stretch, &[18, 19, 1]),
    (MascotState::Chill, &[30, 31, 32, 33]),
    (MascotState::Dance, &[26, 27, 28, 29, 2, 3]),
    (MascotState::Vibe, &[26, 27, 22, 23, 28, 29]),
    (MascotState::Headbang, &[22, 28, 29, 26]),
    (MascotState::Jump, &[22, 4]),
    (MascotState::Wave, &[26, 27, 1]),
    (MascotState::Skip, &[15, 16, 17]),
    (MascotState::Bounce, &[4, 5, 6]),
    (MascotState::Happy, &[26, 27, 1]),
    (MascotState::Surprised, &[5, 6, 4]),
];

pub fn mascots_dir() -> PathBuf {
    let dir = app_data_dir().join("mascots");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn ensure_mascots_readme() {
    let path = mascots_dir().join("README_MASCOTS.txt");
    let text = "\
Ostinato v6.3 — Спрайт-паки живого маскота (21 действие + animation.json + GIF)
==============================================================================

Поддерживаются PNG, WebP, JPG и анимированные GIF, а также готовые архивы
с animation.json + manifest.json + sprites/ (автоматический парсинг кадров
и родных таймингов durationTicks без ручной настройки!).

Доступные ключи состояний (21 действие):
  База:   idle, walk, run, sit, sit_edge, sleep, stretch
  Музыка: chill, dance, vibe, headbang
  Физика: jump, climb_wall, climb_ceiling, drag, fall, bounce
  Эмоции: wave, skip, happy, surprised

Форматы паков:
1) Веб-архив Shimeji (manifest.json + animation.json + sprites/0000.webp...)
2) Классический Shimeji (.zip или папка с shime1.png .. shime46.png)
3) Свой пак с manifest.json или простая папка кадров / .gif
";
    let _ = fs::write(path, text);
}

pub fn is_image_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| matches!(s.to_ascii_lowercase().as_str(), "png" | "webp" | "jpg" | "jpeg" | "gif"))
        .unwrap_or(false)
}

/// Отсекает превью-обложки пака (thumbnail.webp, preview.png, icon.png), чтобы они не попадали в спрайты
pub fn is_preview_image_name(path: &Path) -> bool {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(stem.as_str(), "thumbnail" | "thumb" | "preview" | "icon" | "banner" | "cover")
}

pub fn is_sprite_file(path: &Path) -> bool {
    path.is_file() && is_image_ext(path) && !is_preview_image_name(path)
}

pub fn is_gif_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("gif"))
        .unwrap_or(false)
}

pub fn resolve_pack_content_dir(dir: &Path) -> PathBuf {
    for sub in ["sprites", "img"] {
        let cand = dir.join(sub);
        if cand.is_dir() && count_images_in_dir(&cand) > 0 {
            return cand;
        }
    }
    dir.to_path_buf()
}

pub fn count_images_in_dir(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    rd.flatten().filter(|e| is_sprite_file(&e.path())).count()
}

pub fn find_animation_json_path(root_dir: &Path, content_dir: &Path) -> Option<PathBuf> {
    // 1. Проверяем путь из manifest.json -> animationSchema.path
    for mf_cand in [root_dir.join("manifest.json"), content_dir.join("manifest.json")] {
        if mf_cand.is_file() {
            if let Ok(raw) = fs::read_to_string(&mf_cand) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(rel) = val
                        .get("animationSchema")
                        .and_then(|s| s.get("path"))
                        .and_then(|p| p.as_str())
                    {
                        if is_safe_rel_path(rel) {
                            let base = mf_cand.parent().unwrap_or(root_dir);
                            let p = base.join(rel);
                            if p.is_file() {
                                return Some(p);
                            }
                        }
                    }
                }
            }
        }
    }
    // 2. Стандартное имя animation.json
    for cand in [
        root_dir.join("animation.json"),
        content_dir.join("animation.json"),
        root_dir.join("animations.json"),
    ] {
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Строит карту индекс_спрайта -> (имя_файла, полный_путь) для паков с animation.json
fn build_sprite_index_map(root_dir: &Path, content_dir: &Path) -> HashMap<u32, (String, PathBuf)> {
    let mut map: HashMap<u32, (String, PathBuf)> = HashMap::new();
    let mut scan_dirs = vec![content_dir.to_path_buf()];
    if root_dir != content_dir {
        scan_dirs.push(root_dir.to_path_buf());
    }
    for sub in ["sprites", "img"] {
        let sdir = root_dir.join(sub);
        if sdir.is_dir() && !scan_dirs.iter().any(|d| d == &sdir) {
            scan_dirs.push(sdir);
        }
    }

    for dir in scan_dirs {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            let p = ent.path();
            if !is_sprite_file(&p) {
                continue;
            }
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let num_opt = stem
                .parse::<u32>()
                .ok()
                .or_else(|| stem.strip_prefix("shime").and_then(|s| s.parse::<u32>().ok()))
                .or_else(|| stem.strip_prefix("sprite_").and_then(|s| s.parse::<u32>().ok()))
                .or_else(|| stem.strip_prefix("sprite").and_then(|s| s.parse::<u32>().ok()))
                .or_else(|| stem.strip_prefix("frame_").and_then(|s| s.parse::<u32>().ok()))
                .or_else(|| stem.strip_prefix("frame").and_then(|s| s.parse::<u32>().ok()));
            if let Some(n) = num_opt {
                if !map.contains_key(&n) {
                    let fname_opt = p.file_name().and_then(|s| s.to_str()).map(str::to_owned);
                    if let Some(fname) = fname_opt {
                        map.insert(n, (fname, p));
                    }
                }
            }
        }
    }
    map
}

/// Парсит animation.json и автоматически сопоставляет все 21 действие Ostinato с родными таймингами кадров!
/// Возвращает карту MascotState -> Vec<(имя_файла, путь, delay_sec)>.
pub fn parse_animation_json_mappings(
    root_dir: &Path,
    content_dir: &Path,
    anim_path: &Path,
) -> Option<HashMap<MascotState, Vec<(String, PathBuf, f32)>>> {
    let raw = fs::read_to_string(anim_path).ok()?;
    let parsed: ExternalAnimFile = serde_json::from_str(&raw).ok()?;
    if parsed.animations.is_empty() {
        return None;
    }

    let sprite_map = build_sprite_index_map(root_dir, content_dir);
    if sprite_map.is_empty() {
        return None;
    }

    // Приоритет выбора анимации: предпочитаем LEFT или ANY (оригинальное направление Shimeji),
    // чтобы не дублировать одинаковые спрайты из *_left и *_right.
    let find_anim = |subtypes: &[&str], key_prefixes: &[&str]| -> Option<&ExternalAnimEntry> {
        // 1. Точный поиск по subtype (LEFT/ANY приоритетнее RIGHT)
        for &sub in subtypes {
            let mut fallback_right: Option<&ExternalAnimEntry> = None;
            for a in &parsed.animations {
                if a.frames.is_empty() {
                    continue;
                }
                if a.subtype.eq_ignore_ascii_case(sub) {
                    if a.direction.eq_ignore_ascii_case("LEFT")
                        || a.direction.eq_ignore_ascii_case("ANY")
                        || a.direction.is_empty()
                    {
                        return Some(a);
                    }
                    if fallback_right.is_none() {
                        fallback_right = Some(a);
                    }
                }
            }
            if let Some(r) = fallback_right {
                return Some(r);
            }
        }
        // 2. Поиск по префиксу key
        for &kp in key_prefixes {
            let mut fallback_right: Option<&ExternalAnimEntry> = None;
            for a in &parsed.animations {
                if a.frames.is_empty() {
                    continue;
                }
                let kl = a.key.to_ascii_lowercase();
                if kl == kp || kl.starts_with(&format!("{}_", kp)) {
                    if a.direction.eq_ignore_ascii_case("LEFT")
                        || a.direction.eq_ignore_ascii_case("ANY")
                        || a.direction.is_empty()
                    {
                        return Some(a);
                    }
                    if fallback_right.is_none() {
                        fallback_right = Some(a);
                    }
                }
            }
            if let Some(r) = fallback_right {
                return Some(r);
            }
        }
        None
    };

    // Конвертируем durationTicks в секунды (стандарт Shimeji = 40 мс на тик = 25 TPS)
    let resolve_frames = |entry: &ExternalAnimEntry, speed_scale: f32| -> Vec<(String, PathBuf, f32)> {
        let mut out = Vec::with_capacity(entry.frames.len());
        for fr in entry.frames.iter().take(32) {
            if let Some((fname, path)) = sprite_map.get(&fr.sprite) {
                let ticks = fr.duration_ticks.unwrap_or(6).max(1) as f32;
                let sec = (ticks * 0.04 * speed_scale).clamp(0.05, 2.5);
                out.push((fname.clone(), path.clone(), sec));
            }
        }
        out
    };

    let mut result: HashMap<MascotState, Vec<(String, PathBuf, f32)>> = HashMap::new();
    let specs: &[(MascotState, &[&str], &[&str], f32)] = &[
        (MascotState::Idle, &["STAND", "IDLE"], &["stand", "idle"], 1.0),
        (MascotState::Walk, &["WALK"], &["walk"], 1.0),
        (MascotState::Run, &["RUN", "DASH", "SPRINT", "WALK"], &["run", "dash", "walk"], 0.62),
        (MascotState::Sit, &["SIT", "SIT_DOWN"], &["sit", "sit_down"], 1.0),
        (MascotState::SitEdge, &["IDLE_DANGLE_LEGS", "SIT_DANGLE", "SIT"], &["sit_dangle", "sit"], 1.0),
        (MascotState::Chill, &["CHILL", "SIT_LOOK_UP", "IDLE_DANGLE_LEGS"], &["chill", "sit_look_up", "sit_dangle"], 1.0),
        (MascotState::Dance, &["DANCE", "IDLE_DANGLE_LEGS", "WINK"], &["dance", "sit_dangle", "wink"], 0.85),
        (MascotState::Vibe, &["VIBE", "PARTY", "WINK", "BOUNCE"], &["vibe", "wink", "bounce"], 0.78),
        (MascotState::Headbang, &["HEADBANG", "BOUNCE", "WINK"], &["headbang", "bounce", "wink"], 0.72),
        (MascotState::Jump, &["JUMP_UP", "JUMP", "JUMP_DOWN"], &["jump_up", "jump"], 1.0),
        (MascotState::ClimbWall, &["CLIMB", "CLIMB_WALL", "DESCEND"], &["climb", "descend"], 1.0),
        (MascotState::ClimbCeiling, &["HANG", "CLIMB_CEILING"], &["climb_ceiling", "hang"], 1.0),
        (MascotState::Sleep, &["SLEEP", "SIT_DOWN", "STRETCH"], &["sleep", "sit_down", "sprawl"], 1.0),
        (MascotState::Stretch, &["STRETCH", "YAWN", "SIT_LOOK_UP"], &["sprawl", "stretch", "sit_look_up"], 1.0),
        (MascotState::Wave, &["WAVE", "GREET", "WINK"], &["wave", "wink"], 1.0),
        (MascotState::Skip, &["SKIP", "TRIP", "SIT_LOOK_UP"], &["skip", "tripping", "trip"], 1.0),
        (MascotState::Drag, &["DRAG", "RESIST"], &["drag"], 1.0),
        (MascotState::Fall, &["FALL", "JUMP_DOWN"], &["fall", "jump_down"], 1.0),
        (MascotState::Bounce, &["BOUNCE", "LAND", "TRIP"], &["bounce", "tripping"], 1.0),
        (MascotState::Happy, &["HAPPY", "PET", "WINK", "BOUNCE"], &["happy", "wink"], 0.9),
        (MascotState::Surprised, &["SURPRISED", "SHOCK", "FLING", "TRIP"], &["surprised", "fling", "tripping"], 1.0),
    ];

    for &(st, subtypes, keys, speed_scale) in specs {
        if let Some(entry) = find_anim(subtypes, keys) {
            let frames = resolve_frames(entry, speed_scale);
            if !frames.is_empty() {
                result.insert(st, frames);
            }
        }
    }

    if result.is_empty() {
        None
    } else {
        Some(result)
    }
}

fn detect_pack_info(folder_name: &str, dir: &Path) -> Option<MascotPackInfo> {
    let content_dir = resolve_pack_content_dir(dir);
    let manifest_path = if dir.join("manifest.json").is_file() {
        Some(dir.join("manifest.json"))
    } else if content_dir.join("manifest.json").is_file() {
        Some(content_dir.join("manifest.json"))
    } else {
        None
    };

    let has_anim_json = find_animation_json_path(dir, &content_dir).is_some();
    let mut display_name = folder_name.to_string();
    let mut has_custom_states = false;

    if let Some(mp) = manifest_path {
        if let Ok(raw) = fs::read_to_string(&mp) {
            if let Ok(mf) = serde_json::from_str::<MascotManifest>(&raw) {
                if let Some(nm) = mf.name.filter(|s| !s.trim().is_empty()) {
                    display_name = nm;
                }
                has_custom_states = !mf.states.is_empty() || mf.sheet.is_some();
            }
        }
    }

    let img_count = count_images_in_dir(&content_dir).max(count_images_in_dir(dir));
    if img_count == 0 && !has_custom_states {
        return None;
    }

    let kind = if has_custom_states {
        MascotPackKind::CustomManifest
    } else if has_anim_json {
        MascotPackKind::ShimejiJson
    } else {
        let is_shimeji = content_dir.join("shime1.png").is_file()
            || content_dir.join("Shime1.png").is_file()
            || content_dir.join("shime1.webp").is_file()
            || content_dir.join("shime1.gif").is_file();
        if is_shimeji {
            MascotPackKind::Shimeji
        } else {
            MascotPackKind::SimpleFrames
        }
    };

    Some(MascotPackInfo {
        id: folder_name.to_string(),
        name: display_name,
        kind,
        frame_count: img_count,
    })
}

pub fn list_available_mascot_packs() -> Vec<MascotPackInfo> {
    let mut list = vec![MascotPackInfo {
        id: BUILTIN_PROTO_ID.to_string(),
        name: "Ости · Аудио-бот".to_string(),
        kind: MascotPackKind::BuiltInProto,
        frame_count: 0,
    }];

    let root = mascots_dir();
    if let Ok(entries) = fs::read_dir(&root) {
        let mut found: Vec<MascotPackInfo> = Vec::new();
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() {
                if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                    if fname.starts_with('.') {
                        continue;
                    }
                    if let Some(info) = detect_pack_info(fname, &p) {
                        found.push(info);
                    }
                }
            }
        }
        found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        list.extend(found);
    }
    list
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.trim().trim_end_matches('.').to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

fn is_safe_rel_path(rel: &str) -> bool {
    let t = rel.trim();
    if t.is_empty() || t.starts_with('/') || t.starts_with('\\') || t.contains("..") || t.contains(':') {
        return false;
    }
    let mut has_normal = false;
    for comp in Path::new(t).components() {
        match comp {
            std::path::Component::Normal(_) => has_normal = true,
            _ => return false,
        }
    }
    has_normal
}

fn sanitize_pack_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "MascotPack".to_string()
    } else {
        let out: String = trimmed.chars().take(36).collect();
        if is_windows_reserved_name(&out) {
            format!("{}_pack", out)
        } else {
            out
        }
    }
}

pub fn import_mascot_zip(zip_path: &Path) -> Result<String, String> {
    const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
    const MAX_FILES: usize = 512;

    let file = fs::File::open(zip_path).map_err(|e| format!("Не удалось открыть архив: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Повреждённый архив: {}", e))?;

    let stem = zip_path.file_stem().and_then(|s| s.to_str()).unwrap_or("Mascot");
    let mut pack_id = sanitize_pack_name(stem);
    let staging = mascots_dir().join(format!(".tmp_import_{}", pack_id));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;

    let mut total_bytes: u64 = 0;
    let mut img_cnt = 0usize;
    let mut manifest_pack_name: Option<String> = None;

    let res: Result<(), String> = (|| {
        for i in 0..archive.len().min(MAX_FILES) {
            let entry = archive.by_index(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let entry_name = entry.name().replace('\\', "/");
            if entry_name.contains("__MACOSX/") || entry_name.contains("..") {
                continue;
            }
            let path_obj = Path::new(&entry_name);
            let raw_name = path_obj
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if raw_name.is_empty() || raw_name.starts_with("._") {
                continue;
            }
            let low = raw_name.to_ascii_lowercase();
            let is_manifest = low == "manifest.json";
            let is_anim_json = low == "animation.json" || low == "animations.json";
            let is_img = low.ends_with(".png")
                || low.ends_with(".webp")
                || low.ends_with(".jpg")
                || low.ends_with(".jpeg")
                || low.ends_with(".gif");
            if !is_manifest && !is_anim_json && !is_img {
                continue;
            }
            let rem = MAX_TOTAL_BYTES.saturating_sub(total_bytes);
            if rem == 0 {
                return Err("Архив маскота превышает 64 МБ".into());
            }
            let mut buf = Vec::new();
            entry.take(rem + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
            total_bytes = total_bytes.saturating_add(buf.len() as u64);
            if total_bytes > MAX_TOTAL_BYTES {
                return Err("Архив маскота превышает 64 МБ".into());
            }

            if is_manifest {
                if let Ok(raw_str) = std::str::from_utf8(&buf) {
                    if let Ok(mf) = serde_json::from_str::<MascotManifest>(raw_str) {
                        if let Some(nm) = mf.name.filter(|s| !s.trim().is_empty()) {
                            manifest_pack_name = Some(nm);
                        }
                    }
                }
            }

            let mut out_name = raw_name.clone();
            if is_img {
                if let Some(parent_name) = path_obj
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                {
                    let p_low = parent_name.to_ascii_lowercase();
                    let skip_parent = p_low == "img"
                        || p_low == "images"
                        || p_low == "sprites"
                        || p_low == "frames"
                        || p_low == pack_id.to_ascii_lowercase()
                        || low.starts_with(&format!("{}_", p_low));
                    if !skip_parent && (parse_state_name(&p_low).is_some() || staging.join(&out_name).exists()) {
                        let clean_p: String = parent_name
                            .chars()
                            .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                            .collect();
                        if !clean_p.is_empty() {
                            out_name = format!("{}_{}", clean_p, raw_name);
                        }
                    }
                }
                if staging.join(&out_name).exists() {
                    let st = Path::new(&out_name)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("frame");
                    let ex = Path::new(&out_name)
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("png");
                    for n in 2..=999 {
                        let cand = format!("{}_{}.{}", st, n, ex);
                        if !staging.join(&cand).exists() {
                            out_name = cand;
                            break;
                        }
                    }
                }
            }

            fs::write(staging.join(&out_name), buf).map_err(|e| e.to_string())?;
            if is_img && !is_preview_image_name(Path::new(&out_name)) {
                img_cnt += 1;
            }
        }
        if img_cnt == 0 {
            return Err("В архиве не найдено PNG/WebP/GIF кадров маскота".into());
        }
        Ok(())
    })();

    if let Err(e) = res {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }

    // Если архив назван случайным хешем (вроде 73zmvm2p.zip), но внутри manifest.json указано красивое name ("Monika") — используем его!
    if let Some(pretty) = manifest_pack_name {
        let candidate = sanitize_pack_name(&pretty);
        if !candidate.is_empty() && candidate != BUILTIN_PROTO_ID {
            pack_id = candidate;
        }
    }

    let dest_dir = mascots_dir().join(&pack_id);
    let _ = fs::remove_dir_all(&dest_dir);
    if fs::rename(&staging, &dest_dir).is_err() {
        fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
        if let Ok(rd) = fs::read_dir(&staging) {
            for e in rd.flatten() {
                let _ = fs::copy(e.path(), dest_dir.join(e.file_name()));
            }
        }
        let _ = fs::remove_dir_all(&staging);
    }
    Ok(pack_id)
}

pub fn import_mascot_folder(src_dir: &Path) -> Result<String, String> {
    let content = resolve_pack_content_dir(src_dir);
    let mut img_cnt = count_images_in_dir(&content);
    let mut state_subdirs: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(src_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(dn) = p.file_name().and_then(|s| s.to_str()) {
                    let low = dn.to_ascii_lowercase();
                    if low != "img" && low != "sprites" && parse_state_name(&low).is_some() {
                        let sub_c = count_images_in_dir(&p);
                        if sub_c > 0 {
                            img_cnt += sub_c;
                            state_subdirs.push((dn.to_string(), p));
                        }
                    }
                }
            }
        }
    }
    if img_cnt == 0 {
        return Err("В выбранной папке нет PNG/WebP/GIF кадров (или подпапки sprites/ / img/)".into());
    }
    let folder_name = src_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Mascot");
    let mut pack_id = sanitize_pack_name(folder_name);
    if let Ok(raw) = fs::read_to_string(src_dir.join("manifest.json")) {
        if let Ok(mf) = serde_json::from_str::<MascotManifest>(&raw) {
            if let Some(nm) = mf.name.filter(|s| !s.trim().is_empty()) {
                let cand = sanitize_pack_name(&nm);
                if !cand.is_empty() && cand != BUILTIN_PROTO_ID {
                    pack_id = cand;
                }
            }
        }
    }
    let dest_dir = mascots_dir().join(&pack_id);
    if dest_dir != src_dir {
        let _ = fs::remove_dir_all(&dest_dir);
        fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
        for check_dir in [src_dir, content.as_path()] {
            if let Ok(rd) = fs::read_dir(check_dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_file() {
                        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                        let low = name.to_ascii_lowercase();
                        if is_image_ext(&p)
                            || low == "manifest.json"
                            || low == "animation.json"
                            || low == "animations.json"
                        {
                            let _ = fs::copy(&p, dest_dir.join(name));
                        }
                    }
                }
            }
        }
        for (sub_name, sub_path) in state_subdirs {
            let clean_p: String = sub_name
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if let Ok(rd) = fs::read_dir(&sub_path) {
                for e in rd.flatten() {
                    let p = e.path();
                    if is_sprite_file(&p) {
                        if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                            let out_name = if fname.to_ascii_lowercase().starts_with(&format!("{}_", clean_p.to_ascii_lowercase())) {
                                fname.to_string()
                            } else {
                                format!("{}_{}", clean_p, fname)
                            };
                            let _ = fs::copy(&p, dest_dir.join(out_name));
                        }
                    }
                }
            }
        }
    }
    Ok(pack_id)
}

pub fn delete_mascot_pack(pack_id: &str) -> Result<(), String> {
    if pack_id == BUILTIN_PROTO_ID || pack_id.trim().is_empty() || pack_id.contains("..") {
        return Err("Встроенного маскота удалить нельзя".into());
    }
    let dir = mascots_dir().join(pack_id);
    if dir.is_dir() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Не удалось удалить папку: {}", e))?;
    }
    Ok(())
}

// ============================================================================
// Привязка живого маскота к скину (для хранения и экспорта вместе с .oskin)
// ============================================================================

pub fn copy_dir_recursive_safe(src: &Path, dst: &Path, max_depth: u8) {
    if max_depth == 0 || !src.is_dir() || src == dst {
        return;
    }
    let _ = fs::create_dir_all(dst);
    let Ok(rd) = fs::read_dir(src) else { return };
    for ent in rd.flatten() {
        let p = ent.path();
        let Some(name) = p.file_name() else { continue };
        let out = dst.join(name);
        if p.is_dir() {
            copy_dir_recursive_safe(&p, &out, max_depth - 1);
        } else if p.is_file() {
            let _ = fs::copy(&p, &out);
        }
    }
}

pub fn read_skin_mascot_binding(skin_dir: &Path) -> Option<SkinMascotBinding> {
    let path = skin_dir.join(SKIN_MASCOT_BINDING_FILE);
    let raw = fs::read_to_string(&path).ok()?;
    let b: SkinMascotBinding = serde_json::from_str(&raw).ok()?;
    if b.pack_id.trim().is_empty() || b.pack_id.contains("..") {
        return None;
    }
    Some(b)
}

/// Привязывает выбранного маскота к папке скина: сохраняет skin_mascot.json и
/// копирует файлы кастомного пака в <skin_dir>/mascot_pack/ для экспорта в .oskin.
pub fn bind_mascot_to_skin(
    skin_dir: &Path,
    pack_id: &str,
    pack_name: &str,
    accessory: u8,
) -> Result<(), String> {
    if pack_id.trim().is_empty() || pack_id.contains("..") {
        return Err("Некорректный идентификатор маскота".into());
    }
    fs::create_dir_all(skin_dir).map_err(|e| e.to_string())?;
    let binding = SkinMascotBinding {
        pack_id: pack_id.to_string(),
        pack_name: pack_name.to_string(),
        accessory,
    };
    let json = serde_json::to_string_pretty(&binding).map_err(|e| e.to_string())?;
    fs::write(skin_dir.join(SKIN_MASCOT_BINDING_FILE), json)
        .map_err(|e| format!("Не удалось записать привязку маскота: {}", e))?;

    let bundled_dir = skin_dir.join(SKIN_MASCOT_PACK_DIR);
    let _ = fs::remove_dir_all(&bundled_dir);
    if pack_id != BUILTIN_PROTO_ID {
        let src_pack = mascots_dir().join(pack_id);
        if src_pack.is_dir() {
            copy_dir_recursive_safe(&src_pack, &bundled_dir, 4);
        }
    }
    Ok(())
}

/// Отвязывает маскота от скина (удаляет skin_mascot.json и встроенный mascot_pack/)
pub fn unbind_mascot_from_skin(skin_dir: &Path) {
    let _ = fs::remove_file(skin_dir.join(SKIN_MASCOT_BINDING_FILE));
    let _ = fs::remove_dir_all(skin_dir.join(SKIN_MASCOT_PACK_DIR));
}

/// Если в папке скина есть привязанный маскот (и встроенный mascot_pack/),
/// гарантирует, что он установлен в mascots/<pack_id>/, и возвращает SkinMascotBinding.
pub fn ensure_skin_mascot_installed(skin_dir: &Path) -> Option<SkinMascotBinding> {
    let binding = read_skin_mascot_binding(skin_dir)?;
    if binding.pack_id != BUILTIN_PROTO_ID {
        let bundled = skin_dir.join(SKIN_MASCOT_PACK_DIR);
        let dest = mascots_dir().join(&binding.pack_id);
        if bundled.is_dir() && !dest.is_dir() {
            copy_dir_recursive_safe(&bundled, &dest, 4);
        }
    }
    Some(binding)
}

pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ac), Some(bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut an: u64 = 0;
                let mut alen = 0usize;
                while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                    an = an.saturating_mul(10).saturating_add((c as u8 - b'0') as u64);
                    alen += 1;
                    ai.next();
                }
                let mut bn: u64 = 0;
                let mut blen = 0usize;
                while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                    bn = bn.saturating_mul(10).saturating_add((c as u8 - b'0') as u64);
                    blen += 1;
                    bi.next();
                }
                match an.cmp(&bn) {
                    std::cmp::Ordering::Equal => {
                        if alen != blen {
                            return alen.cmp(&blen);
                        }
                    }
                    ord => return ord,
                }
            }
            (Some(ac), Some(bc)) => {
                ai.next();
                bi.next();
                let ord = ac.to_ascii_lowercase().cmp(&bc.to_ascii_lowercase());
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

pub fn parse_state_name(s: &str) -> Option<MascotState> {
    match s.trim().to_ascii_lowercase().as_str() {
        "idle" | "stand" | "wait" | "default" | "покой" => Some(MascotState::Idle),
        "walk" | "move" | "step" | "ходьба" => Some(MascotState::Walk),
        "run" | "sprint" | "dash" | "бег" => Some(MascotState::Run),
        "sit" | "sitting" | "сидит" => Some(MascotState::Sit),
        "sit_edge" | "sitedge" | "edge" | "dangle_legs" | "край" => Some(MascotState::SitEdge),
        "chill" | "relax" | "lofi" | "чилл" => Some(MascotState::Chill),
        "dance" | "groove" | "bop" | "танец" => Some(MascotState::Dance),
        "vibe" | "rave" | "party" | "вайб" => Some(MascotState::Vibe),
        "headbang" | "rock" | "drop" | "bass" | "хэдбэнг" => Some(MascotState::Headbang),
        "jump" | "hop" | "leap" | "прыжок" => Some(MascotState::Jump),
        "climb_wall" | "climbwall" | "climb" | "wall" | "стена" => Some(MascotState::ClimbWall),
        "climb_ceiling" | "climbceiling" | "ceiling" | "потолок" => Some(MascotState::ClimbCeiling),
        "sleep" | "nap" | "rest" | "sleepy" | "сон" => Some(MascotState::Sleep),
        "stretch" | "yawn" | "wake" | "потягивание" => Some(MascotState::Stretch),
        "wave" | "hello" | "hi" | "greet" | "привет" => Some(MascotState::Wave),
        "skip" | "next" | "pout" | "скип" => Some(MascotState::Skip),
        "drag" | "hold" | "dangle" | "grab" | "held" => Some(MascotState::Drag),
        "fall" | "drop_down" | "падение" => Some(MascotState::Fall),
        "bounce" | "bonk" | "hit" | "отскок" => Some(MascotState::Bounce),
        "happy" | "love" | "pet" | "smile" | "joy" | "радость" => Some(MascotState::Happy),
        "surprised" | "shock" | "shocked" | "dizzy" | "удивление" => Some(MascotState::Surprised),
        _ => None,
    }
}

pub fn detect_state_from_stem(stem: &str) -> Option<MascotState> {
    let low = stem.to_ascii_lowercase();
    if let Some(st) = parse_state_name(&low) {
        return Some(st);
    }
    for (pref, st) in [
        ("sit_edge", MascotState::SitEdge),
        ("climb_wall", MascotState::ClimbWall),
        ("climb_ceiling", MascotState::ClimbCeiling),
    ] {
        if low.starts_with(pref) {
            return Some(st);
        }
    }
    let prefix = low
        .split(|c: char| c == '_' || c == '-' || c == ' ' || c.is_ascii_digit())
        .next()
        .unwrap_or("");
    parse_state_name(prefix)
}

/// Декодирует статичное изображение ИЛИ все кадры анимированного GIF на CPU
pub fn decode_file_frames_cpu(
    key_prefix: &str,
    path: &Path,
    max_side: u32,
    max_gif_frames: usize,
) -> Option<(Vec<DecodedFrameCpu>, f32)> {
    if is_gif_path(path) {
        let bytes = fs::read(path).ok()?;
        let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)).ok()?;
        let mut out = Vec::new();
        let mut aspect = 1.0_f32;
        for (fi, frame_res) in decoder.into_frames().take(max_gif_frames).enumerate() {
            let Ok(frame) = frame_res else { continue };
            let (num, den) = frame.delay().numer_denom_ms();
            let raw_ms = if den == 0 { 0 } else { num / den };
            let ms = if raw_ms < 20 { 100 } else { raw_ms.min(2500) };
            let buf = frame.into_buffer();
            if fi == 0 {
                aspect = buf.width().max(1) as f32 / buf.height().max(1) as f32;
            }
            let dyn_img = image::DynamicImage::ImageRgba8(buf);
            let scaled = if dyn_img.width() > max_side || dyn_img.height() > max_side {
                dyn_img.resize(max_side, max_side, image::imageops::FilterType::CatmullRom)
            } else {
                dyn_img
            };
            let rgba = scaled.to_rgba8();
            let cimg = ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_flat_samples().as_slice(),
            );
            out.push(DecodedFrameCpu {
                key: format!("{}_g{}", key_prefix, fi),
                image: cimg,
                delay_sec: Some(ms as f32 / 1000.0),
            });
        }
        return if out.is_empty() { None } else { Some((out, aspect)) };
    }

    let img = image::open(path).ok()?;
    let (w, h) = (img.width().max(1), img.height().max(1));
    let aspect = w as f32 / h as f32;
    let scaled = if w > max_side || h > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let rgba = scaled.to_rgba8();
    let cimg = ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_flat_samples().as_slice(),
    );
    Some((
        vec![DecodedFrameCpu {
            key: key_prefix.to_owned(),
            image: cimg,
            delay_sec: None,
        }],
        aspect,
    ))
}

/// Полное чтение и декодирование пака на CPU (безопасно запускать в фоновом потоке)
pub fn decode_pack_cpu(pack_id: &str) -> Option<DecodedPackCpu> {
    if pack_id == BUILTIN_PROTO_ID || pack_id.trim().is_empty() {
        return None;
    }
    let root_dir = mascots_dir().join(pack_id);
    if !root_dir.is_dir() {
        return None;
    }
    let content_dir = resolve_pack_content_dir(&root_dir);

    let manifest_path = if root_dir.join("manifest.json").is_file() {
        Some(root_dir.join("manifest.json"))
    } else if content_dir.join("manifest.json").is_file() {
        Some(content_dir.join("manifest.json"))
    } else {
        None
    };

    let mut manifest_name: Option<String> = None;
    let mut manifest_faces_right: Option<bool> = None;
    let mut manifest_fps: Option<f32> = None;

    // 1. Ручной manifest.json с заполненными states или sheet (созданный пользователем / в Редакторе кадров)
    if let Some(mp) = manifest_path {
        if let Ok(raw) = fs::read_to_string(&mp) {
            if let Ok(mf) = serde_json::from_str::<MascotManifest>(&raw) {
                manifest_name = mf.name.clone().filter(|s| !s.trim().is_empty());
                manifest_faces_right = mf.faces_right;
                manifest_fps = mf.fps;

                if !mf.states.is_empty() || mf.sheet.is_some() {
                    let mf_dir = mp.parent().unwrap_or(&content_dir);
                    let mut textures: HashMap<String, ColorImage> = HashMap::new();
                    let mut states: HashMap<MascotState, Vec<DecodedFrameRef>> = HashMap::new();
                    let mut file_cache: HashMap<PathBuf, Vec<DecodedFrameRef>> = HashMap::new();
                    let mut aspect = 1.0_f32;
                    let mut got_aspect = false;

                    if let Some(sheet) = mf.sheet {
                        if is_safe_rel_path(&sheet.file) && sheet.frame_w > 0 && sheet.frame_h > 0 {
                            let sp = mf_dir.join(&sheet.file);
                            if let Ok(dyn_img) = image::open(&sp) {
                                let rgba_full = dyn_img.to_rgba8();
                                let (fw, fh) = (sheet.frame_w, sheet.frame_h);
                                aspect = fw as f32 / fh as f32;
                                got_aspect = true;
                                for (st_name, [row_idx, count]) in sheet.rows {
                                    let Some(st) = parse_state_name(&st_name) else { continue };
                                    let mut list = Vec::new();
                                    for col in 0..count.min(32) {
                                        let x0 = col.saturating_mul(fw);
                                        let y0 = row_idx.saturating_mul(fh);
                                        if x0.saturating_add(fw) <= rgba_full.width() && y0.saturating_add(fh) <= rgba_full.height() {
                                            let sub = image::imageops::crop_imm(&rgba_full, x0, y0, fw, fh).to_image();
                                            let cimg = ColorImage::from_rgba_unmultiplied(
                                                [fw as usize, fh as usize],
                                                sub.as_flat_samples().as_slice(),
                                            );
                                            let key = format!("msc_{}_sh_{}_{}", pack_id, st_name, col);
                                            textures.insert(key.clone(), cimg);
                                            list.push(DecodedFrameRef { key, delay_sec: None });
                                        }
                                    }
                                    if !list.is_empty() {
                                        states.insert(st, list);
                                    }
                                }
                            }
                        }
                    }

                    for (st_name, files) in mf.states {
                        let Some(st) = parse_state_name(&st_name) else { continue };
                        let mut list = Vec::new();
                        for (fi, fname) in files.iter().take(24).enumerate() {
                            if !is_safe_rel_path(fname) {
                                continue;
                            }
                            let fp = mf_dir.join(fname);
                            let alt = content_dir.join(fname);
                            let chosen = if fp.is_file() { fp } else { alt };
                            if !chosen.is_file() {
                                continue;
                            }
                            if !file_cache.contains_key(&chosen) {
                                let key = format!("msc_{}_m_{}_{}", pack_id, st_name, fi);
                                if let Some((dec_list, asp)) = decode_file_frames_cpu(&key, &chosen, 384, 64) {
                                    if !got_aspect {
                                        aspect = asp;
                                        got_aspect = true;
                                    }
                                    let mut refs = Vec::with_capacity(dec_list.len());
                                    for f in dec_list {
                                        textures.insert(f.key.clone(), f.image);
                                        refs.push(DecodedFrameRef {
                                            key: f.key,
                                            delay_sec: f.delay_sec,
                                        });
                                    }
                                    file_cache.insert(chosen.clone(), refs);
                                }
                            }
                            if let Some(refs) = file_cache.get(&chosen) {
                                for r in refs {
                                    list.push(DecodedFrameRef {
                                        key: r.key.clone(),
                                        delay_sec: r.delay_sec,
                                    });
                                }
                            }
                        }
                        if !list.is_empty() {
                            states.insert(st, list);
                        }
                    }

                    if !states.is_empty() {
                        return Some(DecodedPackCpu {
                            id: pack_id.to_string(),
                            name: manifest_name.unwrap_or_else(|| pack_id.to_string()),
                            kind: MascotPackKind::CustomManifest,
                            fps: manifest_fps.unwrap_or(7.0).clamp(1.0, 24.0),
                            faces_right_native: manifest_faces_right.unwrap_or(true),
                            aspect,
                            textures,
                            states,
                        });
                    }
                }
            }
        }
    }

    // 2. Автоматический парсинг внешнего animation.json (веб-паки Shimeji с родными durationTicks!)
    if let Some(anim_path) = find_animation_json_path(&root_dir, &content_dir) {
        if let Some(mapped) = parse_animation_json_mappings(&root_dir, &content_dir, &anim_path) {
            let mut textures: HashMap<String, ColorImage> = HashMap::new();
            let mut states: HashMap<MascotState, Vec<DecodedFrameRef>> = HashMap::new();
            let mut path_cache: HashMap<PathBuf, Vec<DecodedFrameRef>> = HashMap::new();
            let mut aspect = 1.0_f32;
            let mut got_aspect = false;
            let mut tex_seq = 0usize;

            for (st, frame_specs) in mapped {
                let mut list = Vec::with_capacity(frame_specs.len());
                for (_fname, fpath, delay_sec) in frame_specs {
                    if !path_cache.contains_key(&fpath) {
                        tex_seq += 1;
                        let key = format!("msc_{}_aj_{}", pack_id, tex_seq);
                        if let Some((dec_list, asp)) = decode_file_frames_cpu(&key, &fpath, 384, 24) {
                            if !got_aspect {
                                aspect = asp;
                                got_aspect = true;
                            }
                            let mut refs = Vec::with_capacity(dec_list.len());
                            for f in dec_list {
                                textures.insert(f.key.clone(), f.image);
                                refs.push(DecodedFrameRef {
                                    key: f.key,
                                    delay_sec: f.delay_sec,
                                });
                            }
                            path_cache.insert(fpath.clone(), refs);
                        }
                    }
                    if let Some(refs) = path_cache.get(&fpath) {
                        for r in refs {
                            list.push(DecodedFrameRef {
                                key: r.key.clone(),
                                delay_sec: Some(r.delay_sec.unwrap_or(delay_sec)),
                            });
                        }
                    }
                }
                if !list.is_empty() {
                    states.insert(st, list);
                }
            }

            if !states.is_empty() {
                return Some(DecodedPackCpu {
                    id: pack_id.to_string(),
                    name: manifest_name.unwrap_or_else(|| pack_id.to_string()),
                    kind: MascotPackKind::ShimejiJson,
                    fps: manifest_fps.unwrap_or(8.0).clamp(1.0, 24.0),
                    faces_right_native: manifest_faces_right.unwrap_or(false),
                    aspect,
                    textures,
                    states,
                });
            }
        }
    }

    // 3. Классический Shimeji (shime1.png .. shime46.png) или простая папка кадров
    let mut shime_map: HashMap<u32, PathBuf> = HashMap::new();
    let mut all_imgs: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(&content_dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if is_sprite_file(&p) {
                let stem = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if let Some(num_s) = stem.strip_prefix("shime") {
                    if let Ok(n) = num_s.parse::<u32>() {
                        shime_map.insert(n, p.clone());
                    }
                }
                all_imgs.push((stem, p));
            }
        }
    }

    if !shime_map.is_empty() {
        let mut textures: HashMap<String, ColorImage> = HashMap::new();
        let mut states: HashMap<MascotState, Vec<DecodedFrameRef>> = HashMap::new();
        let mut num_cache: HashMap<u32, Vec<DecodedFrameRef>> = HashMap::new();
        let mut aspect = 1.0_f32;
        let mut got_aspect = false;

        for &(st, nums) in SHIMEJI_MAPPINGS {
            let mut list = Vec::new();
            for &n in nums {
                if !num_cache.contains_key(&n) {
                    if let Some(p) = shime_map.get(&n) {
                        let key = format!("msc_{}_shime{}", pack_id, n);
                        if let Some((dec, asp)) = decode_file_frames_cpu(&key, p, 384, 32) {
                            if !got_aspect {
                                aspect = asp;
                                got_aspect = true;
                            }
                            let mut refs = Vec::with_capacity(dec.len());
                            for f in dec {
                                textures.insert(f.key.clone(), f.image);
                                refs.push(DecodedFrameRef {
                                    key: f.key,
                                    delay_sec: f.delay_sec,
                                });
                            }
                            num_cache.insert(n, refs);
                        }
                    }
                }
                if let Some(refs) = num_cache.get(&n) {
                    for r in refs {
                        list.push(DecodedFrameRef {
                            key: r.key.clone(),
                            delay_sec: r.delay_sec,
                        });
                    }
                }
            }
            if !list.is_empty() {
                states.insert(st, list);
            }
        }

        if !states.is_empty() {
            return Some(DecodedPackCpu {
                id: pack_id.to_string(),
                name: manifest_name.unwrap_or_else(|| pack_id.to_string()),
                kind: MascotPackKind::Shimeji,
                fps: 6.5,
                faces_right_native: false,
                aspect,
                textures,
                states,
            });
        }
    }

    all_imgs.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    let mut textures: HashMap<String, ColorImage> = HashMap::new();
    let mut states: HashMap<MascotState, Vec<DecodedFrameRef>> = HashMap::new();
    let mut aspect = 1.0_f32;
    let mut got_aspect = false;
    let mut first_fallback: Option<Vec<DecodedFrameRef>> = None;

    for (idx, (stem, path)) in all_imgs.into_iter().take(96).enumerate() {
        let parsed_st = detect_state_from_stem(&stem);
        if parsed_st.is_none() && first_fallback.is_some() {
            continue;
        }
        let key = format!("msc_{}_f_{}", pack_id, idx);
        let Some((dec_list, asp)) = decode_file_frames_cpu(&key, &path, 384, 64) else {
            continue;
        };
        if !got_aspect {
            aspect = asp;
            got_aspect = true;
        }
        let mut refs = Vec::with_capacity(dec_list.len());
        for f in dec_list {
            textures.insert(f.key.clone(), f.image);
            refs.push(DecodedFrameRef {
                key: f.key,
                delay_sec: f.delay_sec,
            });
        }
        if let Some(st) = parsed_st {
            states.entry(st).or_default().append(&mut refs);
        } else if first_fallback.is_none() {
            first_fallback = Some(refs);
        }
    }

    if states.is_empty() {
        if let Some(t0) = first_fallback {
            states.insert(MascotState::Idle, t0);
        }
    }
    if states.is_empty() {
        return None;
    }

    Some(DecodedPackCpu {
        id: pack_id.to_string(),
        name: manifest_name.unwrap_or_else(|| pack_id.to_string()),
        kind: MascotPackKind::SimpleFrames,
        fps: 7.0,
        faces_right_native: true,
        aspect,
        textures,
        states,
    })
}

/// Запускает фоновое декодирование спрайт-пака в отдельном потоке (нулевые лаги UI!)
pub fn spawn_pack_loader(pack_id: String, load_gen: u64) -> Receiver<(u64, String, Option<DecodedPackCpu>)> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let decoded = decode_pack_cpu(&pack_id);
        let _ = tx.send((load_gen, pack_id, decoded));
    });
    rx
}

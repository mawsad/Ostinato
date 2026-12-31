use crate::models::app_data_dir;
use eframe::egui::{self, Color32, FontFamily, FontId, Rounding, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(default)]
pub struct ThemePalette {
    pub bg_void: (u8, u8, u8),
    pub bg_bar: (u8, u8, u8),
    pub bg_main: (u8, u8, u8),
    pub bg_panel: (u8, u8, u8),
    pub bg_card: (u8, u8, u8),
    pub bg_widget: (u8, u8, u8),
    pub bg_hover: (u8, u8, u8),
    pub accent_neon: (u8, u8, u8),
    pub accent_bright: (u8, u8, u8),
    pub accent_deep: (u8, u8, u8),
    pub accent_subtle: (u8, u8, u8),
    pub border_dark: (u8, u8, u8),
    pub border_active: (u8, u8, u8),
    pub text_primary: (u8, u8, u8),
    pub text_muted: (u8, u8, u8),
    pub text_gray: (u8, u8, u8),
    pub text_dark_gray: (u8, u8, u8),
    pub glow_strength: f32,
    pub stage_glow_enabled: bool,
    pub stage_glow_style: u8,
    pub stage_glow_scale: f32,
    pub beat_reactivity: f32,
    pub bg_image_alpha: f32,
    pub mascot_alpha: f32,
    pub mascot_scale: f32,
    pub mascot_left: bool,
    pub mascot_bounce: bool,
    pub mascot_anchor: u8,
    pub mascot_offset_x: f32,
    pub mascot_offset_y: f32,
    pub mascot_flip_x: bool,
    pub mascot_motion: u8,
    pub mascot_motion_strength: f32,
    pub mascot_anim_custom: bool,
    pub mascot_anim_jump: f32,
    pub mascot_anim_pulse: f32,
    pub mascot_anim_float: f32,
    pub mascot_anim_sway: f32,
    pub mascot_anim_tilt: f32,
    pub mascot_anim_speed: f32,
    pub mascot_glow: f32,
    pub mascot_tint: f32,
    pub mascot_foreground: bool,
    pub glass_alpha: f32,
    pub controls_alpha: f32,
    pub beat_mode: u8,
    pub fft_enabled: bool,
    pub fft_style: u8,
    pub fft_strength: f32,
    pub bh_physics_color: bool,
    pub bh_lensing: f32,
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self::neverlose_blue()
    }
}

static ACTIVE_PALETTE: RwLock<ThemePalette> = RwLock::new(ThemePalette::neverlose_blue());
static ACTIVE_PALETTE_VER: AtomicU64 = AtomicU64::new(1);
static FONT_GEN: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static TL_PALETTE: Cell<(u64, ThemePalette)> = const { Cell::new((0, ThemePalette::neverlose_blue())) };
}

#[inline]
pub fn font_generation() -> u64 {
    FONT_GEN.load(Ordering::Relaxed)
}

#[inline]
pub fn active_palette() -> ThemePalette {
    let ver = ACTIVE_PALETTE_VER.load(Ordering::Acquire);
    TL_PALETTE.with(|cell| {
        let (cached_ver, cached_pal) = cell.get();
        if cached_ver == ver {
            cached_pal
        } else {
            let fresh = ACTIVE_PALETTE.read().map(|g| *g).unwrap_or_default();
            cell.set((ver, fresh));
            fresh
        }
    })
}

pub fn set_active_palette(pal: ThemePalette) {
    if let Ok(mut g) = ACTIVE_PALETTE.write() {
        *g = pal;
    }
    ACTIVE_PALETTE_VER.fetch_add(1, Ordering::Release);
}

impl ThemePalette {
    pub const fn neverlose_blue() -> Self {
        Self {
            bg_void: (9, 11, 16),
            bg_bar: (12, 15, 22),
            bg_main: (13, 16, 24),
            bg_panel: (16, 20, 30),
            bg_card: (20, 25, 37),
            bg_widget: (25, 31, 46),
            bg_hover: (33, 42, 62),
            accent_neon: (45, 145, 255),
            accent_bright: (236, 244, 255),
            accent_deep: (26, 78, 152),
            accent_subtle: (20, 42, 78),
            border_dark: (34, 43, 62),
            border_active: (62, 156, 255),
            text_primary: (236, 241, 250),
            text_muted: (174, 186, 206),
            text_gray: (126, 138, 158),
            text_dark_gray: (86, 97, 116),
            glow_strength: 0.68,
            stage_glow_enabled: true,
            stage_glow_style: 3,
            stage_glow_scale: 0.88,
            beat_reactivity: 0.66,
            bg_image_alpha: 0.24,
            mascot_alpha: 0.92,
            mascot_scale: 1.0,
            mascot_left: false,
            mascot_bounce: true,
            mascot_anchor: 0,
            mascot_offset_x: 0.0,
            mascot_offset_y: 0.0,
            mascot_flip_x: false,
            mascot_motion: 1,
            mascot_motion_strength: 1.0,
            mascot_anim_custom: false,
            mascot_anim_jump: 1.0,
            mascot_anim_pulse: 0.0,
            mascot_anim_float: 0.0,
            mascot_anim_sway: 0.0,
            mascot_anim_tilt: 0.0,
            mascot_anim_speed: 1.0,
            mascot_glow: 0.20,
            mascot_tint: 0.0,
            mascot_foreground: false,
            glass_alpha: 0.92,
            controls_alpha: 0.35,
            beat_mode: 0,
            fft_enabled: true,
            fft_style: 0,
            fft_strength: 0.85,
            bh_physics_color: false,
            bh_lensing: 1.0,
        }
    }

    pub const fn midnight_obsidian() -> Self {
        Self {
            bg_void: (10, 10, 12),
            bg_bar: (14, 14, 17),
            bg_main: (16, 16, 20),
            bg_panel: (20, 20, 25),
            bg_card: (25, 26, 32),
            bg_widget: (32, 33, 41),
            bg_hover: (44, 46, 56),
            accent_neon: (226, 232, 244),
            accent_bright: (250, 252, 255),
            accent_deep: (66, 72, 86),
            accent_subtle: (38, 42, 52),
            border_dark: (40, 42, 50),
            border_active: (185, 194, 212),
            text_primary: (242, 244, 248),
            text_muted: (178, 182, 192),
            text_gray: (132, 136, 148),
            text_dark_gray: (88, 92, 104),
            glow_strength: 0.54,
            stage_glow_enabled: true,
            stage_glow_style: 3,
            stage_glow_scale: 0.86,
            beat_reactivity: 0.62,
            bg_image_alpha: 0.24,
            mascot_alpha: 0.92,
            mascot_scale: 1.0,
            mascot_left: false,
            mascot_bounce: true,
            mascot_anchor: 0,
            mascot_offset_x: 0.0,
            mascot_offset_y: 0.0,
            mascot_flip_x: false,
            mascot_motion: 2,
            mascot_motion_strength: 1.0,
            mascot_anim_custom: false,
            mascot_anim_jump: 0.0,
            mascot_anim_pulse: 1.0,
            mascot_anim_float: 0.0,
            mascot_anim_sway: 0.0,
            mascot_anim_tilt: 0.0,
            mascot_anim_speed: 1.0,
            mascot_glow: 0.16,
            mascot_tint: 0.0,
            mascot_foreground: false,
            glass_alpha: 0.92,
            controls_alpha: 0.35,
            beat_mode: 0,
            fft_enabled: true,
            fft_style: 0,
            fft_strength: 0.82,
            bh_physics_color: false,
            bh_lensing: 1.0,
        }
    }

    pub const fn crimson_sakura() -> Self {
        Self {
            bg_void: (14, 10, 13),
            bg_bar: (19, 13, 18),
            bg_main: (22, 15, 20),
            bg_panel: (27, 18, 25),
            bg_card: (34, 23, 32),
            bg_widget: (43, 29, 40),
            bg_hover: (58, 38, 54),
            accent_neon: (242, 82, 138),
            accent_bright: (255, 238, 245),
            accent_deep: (132, 34, 72),
            accent_subtle: (72, 24, 46),
            border_dark: (58, 38, 52),
            border_active: (242, 82, 138),
            text_primary: (248, 238, 243),
            text_muted: (196, 168, 182),
            text_gray: (148, 124, 138),
            text_dark_gray: (102, 82, 94),
            glow_strength: 0.74,
            stage_glow_enabled: true,
            stage_glow_style: 3,
            stage_glow_scale: 0.90,
            beat_reactivity: 0.72,
            bg_image_alpha: 0.26,
            mascot_alpha: 0.92,
            mascot_scale: 1.0,
            mascot_left: false,
            mascot_bounce: true,
            mascot_anchor: 0,
            mascot_offset_x: 0.0,
            mascot_offset_y: 0.0,
            mascot_flip_x: false,
            mascot_motion: 1,
            mascot_motion_strength: 1.0,
            mascot_anim_custom: false,
            mascot_anim_jump: 1.0,
            mascot_anim_pulse: 0.0,
            mascot_anim_float: 0.0,
            mascot_anim_sway: 0.0,
            mascot_anim_tilt: 0.0,
            mascot_anim_speed: 1.0,
            mascot_glow: 0.24,
            mascot_tint: 0.0,
            mascot_foreground: false,
            glass_alpha: 0.90,
            controls_alpha: 0.35,
            beat_mode: 0,
            fft_enabled: true,
            fft_style: 0,
            fft_strength: 0.88,
            bh_physics_color: false,
            bh_lensing: 1.0,
        }
    }

    pub const fn cyber_violet() -> Self {
        Self {
            bg_void: (11, 10, 18),
            bg_bar: (15, 13, 24),
            bg_main: (17, 15, 28),
            bg_panel: (22, 19, 36),
            bg_card: (28, 24, 45),
            bg_widget: (36, 31, 56),
            bg_hover: (48, 41, 74),
            accent_neon: (158, 98, 255),
            accent_bright: (242, 236, 255),
            accent_deep: (82, 44, 152),
            accent_subtle: (48, 28, 90),
            border_dark: (48, 40, 74),
            border_active: (164, 108, 255),
            text_primary: (240, 237, 252),
            text_muted: (180, 172, 208),
            text_gray: (134, 126, 162),
            text_dark_gray: (92, 86, 118),
            glow_strength: 0.70,
            stage_glow_enabled: true,
            stage_glow_style: 3,
            stage_glow_scale: 0.88,
            beat_reactivity: 0.68,
            bg_image_alpha: 0.26,
            mascot_alpha: 0.92,
            mascot_scale: 1.0,
            mascot_left: false,
            mascot_bounce: true,
            mascot_anchor: 0,
            mascot_offset_x: 0.0,
            mascot_offset_y: 0.0,
            mascot_flip_x: false,
            mascot_motion: 1,
            mascot_motion_strength: 1.0,
            mascot_anim_custom: false,
            mascot_anim_jump: 1.0,
            mascot_anim_pulse: 0.0,
            mascot_anim_float: 0.0,
            mascot_anim_sway: 0.0,
            mascot_anim_tilt: 0.0,
            mascot_anim_speed: 1.0,
            mascot_glow: 0.22,
            mascot_tint: 0.0,
            mascot_foreground: false,
            glass_alpha: 0.90,
            controls_alpha: 0.35,
            beat_mode: 0,
            fft_enabled: true,
            fft_style: 0,
            fft_strength: 0.86,
            bh_physics_color: false,
            bh_lensing: 1.0,
        }
    }

    pub const fn emerald_matrix() -> Self {
        Self {
            bg_void: (8, 14, 12),
            bg_bar: (11, 19, 16),
            bg_main: (12, 21, 18),
            bg_panel: (16, 27, 23),
            bg_card: (21, 34, 29),
            bg_widget: (27, 43, 36),
            bg_hover: (36, 57, 48),
            accent_neon: (32, 212, 146),
            accent_bright: (234, 252, 245),
            accent_deep: (16, 104, 72),
            accent_subtle: (18, 56, 42),
            border_dark: (34, 56, 47),
            border_active: (38, 216, 152),
            text_primary: (236, 248, 242),
            text_muted: (168, 196, 184),
            text_gray: (120, 146, 136),
            text_dark_gray: (80, 104, 95),
            glow_strength: 0.68,
            stage_glow_enabled: true,
            stage_glow_style: 3,
            stage_glow_scale: 0.88,
            beat_reactivity: 0.66,
            bg_image_alpha: 0.24,
            mascot_alpha: 0.92,
            mascot_scale: 1.0,
            mascot_left: false,
            mascot_bounce: true,
            mascot_anchor: 0,
            mascot_offset_x: 0.0,
            mascot_offset_y: 0.0,
            mascot_flip_x: false,
            mascot_motion: 1,
            mascot_motion_strength: 1.0,
            mascot_anim_custom: false,
            mascot_anim_jump: 1.0,
            mascot_anim_pulse: 0.0,
            mascot_anim_float: 0.0,
            mascot_anim_sway: 0.0,
            mascot_anim_tilt: 0.0,
            mascot_anim_speed: 1.0,
            mascot_glow: 0.20,
            mascot_tint: 0.0,
            mascot_foreground: false,
            glass_alpha: 0.92,
            controls_alpha: 0.35,
            beat_mode: 0,
            fft_enabled: true,
            fft_style: 0,
            fft_strength: 0.85,
            bh_physics_color: false,
            bh_lensing: 1.0,
        }
    }

    // [TEMP NY THEME] Временная новогодняя расцветка — можно удалить этот метод и строки с [TEMP NY THEME]
    pub const fn new_year() -> Self {
        Self {
            bg_void: (8, 12, 19),
            bg_bar: (11, 17, 26),
            bg_main: (12, 19, 29),
            bg_panel: (16, 25, 37),
            bg_card: (22, 33, 48),
            bg_widget: (28, 42, 60),
            bg_hover: (38, 56, 78),
            accent_neon: (238, 72, 92),
            accent_bright: (255, 224, 146),
            accent_deep: (24, 118, 86),
            accent_subtle: (58, 26, 36),
            border_dark: (38, 54, 74),
            border_active: (244, 194, 96),
            text_primary: (244, 248, 255),
            text_muted: (176, 194, 214),
            text_gray: (124, 144, 168),
            text_dark_gray: (84, 102, 124),
            glow_strength: 0.78,
            stage_glow_enabled: true,
            stage_glow_style: 3,
            stage_glow_scale: 0.96,
            beat_reactivity: 0.70,
            bg_image_alpha: 0.24,
            mascot_alpha: 0.92,
            mascot_scale: 1.0,
            mascot_left: false,
            mascot_bounce: true,
            mascot_anchor: 0,
            mascot_offset_x: 0.0,
            mascot_offset_y: 0.0,
            mascot_flip_x: false,
            mascot_motion: 1,
            mascot_motion_strength: 1.0,
            mascot_anim_custom: false,
            mascot_anim_jump: 1.0,
            mascot_anim_pulse: 0.0,
            mascot_anim_float: 0.0,
            mascot_anim_sway: 0.0,
            mascot_anim_tilt: 0.0,
            mascot_anim_speed: 1.0,
            mascot_glow: 0.24,
            mascot_tint: 0.0,
            mascot_foreground: false,
            glass_alpha: 0.91,
            controls_alpha: 0.35,
            beat_mode: 0,
            fft_enabled: true,
            fft_style: 0,
            fft_strength: 0.88,
            bh_physics_color: false,
            bh_lensing: 1.0,
        }
    }

    #[inline]
    pub fn c(rgb: (u8, u8, u8)) -> Color32 { Color32::from_rgb(rgb.0, rgb.1, rgb.2) }
    #[inline]
    pub fn ca(rgb: (u8, u8, u8), a: u8) -> Color32 { Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, a) }

    #[inline]
    pub fn resolved_mascot_anchor(&self) -> u8 {
        if self.mascot_anchor == 0 && self.mascot_left {
            1
        } else {
            self.mascot_anchor.min(4)
        }
    }

    #[inline]
    pub fn resolved_mascot_motion(&self) -> u8 {
        if !self.mascot_bounce && self.mascot_motion == 1 {
            0
        } else {
            self.mascot_motion.min(4)
        }
    }

    /// Возвращает (jump, pulse, float, sway, tilt) с автомиграцией со старых скинов
    #[inline]
    pub fn resolved_mascot_anims(&self) -> (f32, f32, f32, f32, f32) {
        if self.mascot_anim_custom {
            (
                self.mascot_anim_jump.clamp(0.0, 2.5),
                self.mascot_anim_pulse.clamp(0.0, 2.5),
                self.mascot_anim_float.clamp(0.0, 2.5),
                self.mascot_anim_sway.clamp(0.0, 2.5),
                self.mascot_anim_tilt.clamp(0.0, 2.5),
            )
        } else {
            let s = self.mascot_motion_strength.clamp(0.2, 2.2);
            match self.resolved_mascot_motion() {
                1 => (s, 0.0, 0.0, 0.0, 0.0),
                2 => (0.0, s, 0.0, 0.0, 0.0),
                3 => (0.0, 0.0, s, 0.0, 0.0),
                4 => (s * 0.7, 0.0, 0.0, s, s * 0.55),
                _ => (0.0, 0.0, 0.0, 0.0, 0.0),
            }
        }
    }

    pub fn materialize_mascot_anims(&mut self) {
        if !self.mascot_anim_custom {
            let (j, p, f, sw, ti) = self.resolved_mascot_anims();
            self.mascot_anim_jump = j;
            self.mascot_anim_pulse = p;
            self.mascot_anim_float = f;
            self.mascot_anim_sway = sw;
            self.mascot_anim_tilt = ti;
            self.mascot_anim_custom = true;
        }
    }
}

#[inline]
pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub const SKIN_ICON_KEYS: &[&str] = &[
    "play", "pause", "prev", "next", "like", "shuffle", "repeat", "lyrics", "download", "volume",
];

struct GifStreamState {
    rx: std::sync::mpsc::Receiver<(egui::ColorImage, u64)>,
    last_frame_at: std::time::Instant,
    last_raw_delay_ms: u64,
}

#[derive(Clone)]
pub struct SkinGraphic {
    pub tex: egui::TextureHandle,
    pub aspect: f32,
    anim: Option<std::sync::Arc<std::sync::Mutex<GifStreamState>>>,
}

impl SkinGraphic {
    pub fn current_texture(&self, ctx: &egui::Context) -> &egui::TextureHandle {
        if let Some(anim_arc) = &self.anim {
            let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
            if !focused {
                // В фоне (браузер/игра поверх) экономим CPU/GPU и не гоняем лишние GIF-кадры на 60 FPS
                return &self.tex;
            }
            let mut next_img = None;
            let mut wake_after = std::time::Duration::from_millis(32);

            let spd = current_gif_speed();
            let scale_delay = |raw_ms: u64| -> std::time::Duration {
                let base = raw_ms.clamp(20, 600) as f32;
                let scaled = (base / spd).round().clamp(12.0, 2400.0) as u64;
                std::time::Duration::from_millis(scaled)
            };

            if let Ok(mut st) = anim_arc.lock() {
                let now = std::time::Instant::now();
                let due_at = st.last_frame_at + scale_delay(st.last_raw_delay_ms);
                if now >= due_at {
                    match st.rx.try_recv() {
                        Ok((cimg, delay_ms)) => {
                            next_img = Some(cimg);
                            st.last_frame_at = now;
                            st.last_raw_delay_ms = delay_ms;
                            wake_after = scale_delay(delay_ms);
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            wake_after = std::time::Duration::from_millis(18);
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            wake_after = std::time::Duration::from_secs(60);
                        }
                    }
                } else {
                    wake_after = due_at.saturating_duration_since(now);
                }
            }

            if let Some(cimg) = next_img {
                let mut tex_mut = self.tex.clone();
                tex_mut.set(cimg, egui::TextureOptions::LINEAR);
            }
            ctx.request_repaint_after(wake_after.clamp(
                std::time::Duration::from_millis(12),
                std::time::Duration::from_millis(140),
            ));
        }
        &self.tex
    }
}

#[derive(Clone, Default)]
pub struct LoadedSkinAssets {
    pub bg_tex: Option<SkinGraphic>,
    pub bg_path: Option<PathBuf>,
    pub mascot_tex: Option<SkinGraphic>,
    pub mascot_aspect: f32,
    pub mascot_idle_tex: Option<SkinGraphic>,
    pub mascot_idle_aspect: f32,
    pub font_path: Option<PathBuf>,
    pub icons: HashMap<String, SkinGraphic>,
}

pub fn skins_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = app_data_dir().join("Skins");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

pub fn active_skin_folder(active_theme: &str) -> PathBuf {
    if let Some(name) = active_theme.strip_prefix("Skin: ") {
        skins_dir().join(name)
    } else {
        static STUDIO: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        STUDIO
            .get_or_init(|| {
                let dir = skins_dir().join("StudioSkin");
                let _ = fs::create_dir_all(&dir);
                dir
            })
            .clone()
    }
}

fn is_windows_reserved_skin_name(name: &str) -> bool {
    let stem = name.trim().trim_end_matches('.').to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

pub fn sanitize_skin_name(raw: &str, fallback: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        let out: String = trimmed.chars().take(36).collect();
        if is_windows_reserved_skin_name(&out) {
            format!("{}_skin", out)
        } else {
            out
        }
    }
}

/// Подбирает уникальное имя папки скина, чтобы никогда не перезаписать существующий скин
pub fn unique_skin_folder_name(raw_base: &str) -> String {
    let base = sanitize_skin_name(raw_base, "CustomSkin");
    let root = skins_dir();
    if !root.join(&base).exists() {
        return base;
    }
    for n in 2..=999 {
        let cand = format!("{} {}", base, n);
        if !root.join(&cand).exists() {
            return cand;
        }
    }
    format!("{}_{}", base, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() % 100_000).unwrap_or(1))
}

// [TEMP NY THEME] Имя временной новогодней расцветки в списке стилей
pub const NEW_YEAR_THEME_NAME: &str = "Новогодняя";

/// Возвращает наступающий/наступивший год, если сейчас новогоднее окно по МСК (UTC+3):
/// с 25 декабря до 01.01 06:00 МСК. Начиная ровно с 01.01 06:00 МСК возвращает `None`.
pub fn new_year_greeting_year_msk() -> Option<i32> {
    let unix_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    // МСК = UTC+3 (без перехода на летнее время)
    let msk_secs = unix_secs + 3 * 3600;
    let days = msk_secs.div_euclid(86_400);
    let hour = msk_secs.rem_euclid(86_400) / 3600;

    // Алгоритм civil_from_days (Howard Hinnant) — точная дата без сторонних крейтов
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }

    if m == 12 && d >= 25 {
        Some((y + 1) as i32)
    } else if m == 1 && d == 1 && hour < 6 {
        Some(y as i32)
    } else {
        None
    }
}

pub fn list_available_skins() -> Vec<String> {
    let mut names = vec![
        "Neverlose Blue".into(),
        "Midnight Obsidian".into(),
        "Crimson Sakura".into(),
        "Cyber Violet".into(),
        "Emerald Matrix".into(),
        NEW_YEAR_THEME_NAME.into(), // [TEMP NY THEME]
    ];
    if let Ok(entries) = fs::read_dir(skins_dir()) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                    let full = format!("Skin: {}", n);
                    if !names.contains(&full) { names.push(full); }
                }
            }
        }
    }
    names
}

static GIF_QUALITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(50);
// 0x3F80_0000 = 1.0_f32 in IEEE-754
static GIF_SPEED_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);

pub fn set_gif_quality(q: u8) {
    GIF_QUALITY.store(q.clamp(25, 100), Ordering::Relaxed);
}

#[inline]
pub fn current_gif_quality() -> u8 {
    GIF_QUALITY.load(Ordering::Relaxed).clamp(25, 100)
}

pub fn set_gif_speed(speed: f32) {
    let clamped = if speed.is_finite() { speed.clamp(0.25, 3.0) } else { 1.0 };
    GIF_SPEED_BITS.store(clamped.to_bits(), Ordering::Relaxed);
}

#[inline]
pub fn current_gif_speed() -> f32 {
    let v = f32::from_bits(GIF_SPEED_BITS.load(Ordering::Relaxed));
    if v.is_finite() { v.clamp(0.25, 3.0) } else { 1.0 }
}

/// Возвращает (bg_max_px, mascot_max_px, icon_max_px) для выбранного качества GIF (25..=100)
pub fn gif_caps_for_quality(q: u8) -> (u32, u32, u32) {
    let t = ((q.clamp(25, 100) as f32) - 25.0) / 75.0; // 0.0 ..= 1.0
    // Нелинейная кривая: 25% -> 360px, 50% -> ~580px, 75% -> ~1020px, 100% -> 1920px (оригинал FullHD)
    let bg = (360.0 + 1560.0 * t.powf(1.85)).round() as u32;
    let mascot = (220.0 + 740.0 * t.powf(1.65)).round() as u32;
    let icon = (64.0 + 96.0 * t).round() as u32;
    (bg, mascot, icon)
}

pub fn gif_quality_tier_label(q: u8) -> &'static str {
    if q < 42 {
        "Эконом"
    } else if q < 70 {
        "Баланс"
    } else if q < 90 {
        "Высокое"
    } else {
        "Ультра"
    }
}

fn load_graphic_any_size(ctx: &egui::Context, name: &str, path: &Path, max_side: u32) -> Option<SkinGraphic> {
    let is_gif = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("gif"))
        .unwrap_or(false);

    if is_gif {
        use image::AnimationDecoder;
        let bytes = fs::read(path).ok()?;
        let (cimg, aspect, first_ms, is_animated) = {
            let mut frames = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes))
                .ok()?
                .into_frames();
            let first = frames.next()?.ok()?;
            let (num, den) = first.delay().numer_denom_ms();
            let ms = if den == 0 { 80 } else { (num / den).max(25) as u64 };
            let buf = first.into_buffer();
            let aspect = buf.width().max(1) as f32 / buf.height().max(1) as f32;
            let rgba = if buf.width() > max_side || buf.height() > max_side {
                let filt = if current_gif_quality() >= 70 {
                    image::imageops::FilterType::CatmullRom
                } else {
                    image::imageops::FilterType::Triangle
                };
                image::DynamicImage::ImageRgba8(buf)
                    .resize(max_side, max_side, filt)
                    .to_rgba8()
            } else {
                buf
            };
            let cimg = egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_flat_samples().as_slice(),
            );
            let animated = frames.next().is_some();
            (cimg, aspect, ms, animated)
        };

        let tex = ctx.load_texture(name.to_owned(), cimg, egui::TextureOptions::LINEAR);
        let anim = if is_animated {
            let (tx, rx) = std::sync::mpsc::sync_channel::<(egui::ColorImage, u64)>(1);
            std::thread::spawn(move || {
                use image::AnimationDecoder;
                let mut skip_first = true;
                loop {
                    let Ok(dec) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)) else {
                        break;
                    };
                    let mut produced = false;
                    for fr_res in dec.into_frames() {
                        let Ok(fr) = fr_res else { break };
                        if skip_first {
                            skip_first = false;
                            continue;
                        }
                        let (num, den) = fr.delay().numer_denom_ms();
                        let ms = if den == 0 { 80 } else { (num / den).max(25) as u64 };
                        let buf = fr.into_buffer();
                        let rgba = if buf.width() > max_side || buf.height() > max_side {
                            let filt = if max_side <= 480 && current_gif_quality() >= 70 {
                                image::imageops::FilterType::CatmullRom
                            } else {
                                image::imageops::FilterType::Triangle
                            };
                            image::DynamicImage::ImageRgba8(buf)
                                .resize(max_side, max_side, filt)
                                .to_rgba8()
                        } else {
                            buf
                        };
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_flat_samples().as_slice(),
                        );
                        produced = true;
                        if tx.send((img, ms)).is_err() {
                            return;
                        }
                    }
                    if !produced {
                        break;
                    }
                }
            });
            Some(std::sync::Arc::new(std::sync::Mutex::new(GifStreamState {
                rx,
                last_frame_at: std::time::Instant::now(),
                last_raw_delay_ms: first_ms,
            })))
        } else {
            None
        };
        return Some(SkinGraphic { tex, aspect, anim });
    }

    let dyn_img = image::open(path).ok()?;
    let (w, h) = (dyn_img.width().max(1), dyn_img.height().max(1));
    let aspect = w as f32 / h as f32;
    let scaled = if w > max_side || h > max_side {
        dyn_img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        dyn_img
    };
    let rgba = scaled.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let cimg = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_flat_samples().as_slice());
    let tex = ctx.load_texture(name.to_owned(), cimg, egui::TextureOptions::LINEAR);
    Some(SkinGraphic { tex, aspect, anim: None })
}

pub fn load_skin_assets_from_dir(ctx: &egui::Context, dir: &Path) -> LoadedSkinAssets {
    let (bg_gif_cap, mascot_gif_cap, icon_gif_cap) = gif_caps_for_quality(current_gif_quality());
    let bg_path = ["bg.gif", "bg.png", "bg.jpg", "bg.jpeg", "bg.webp", "background.gif", "background.png", "background.jpg"]
        .iter().map(|f| dir.join(f)).find(|p| p.exists());
    let bg_tex = bg_path.as_deref().and_then(|p| {
        let cap = if p.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("gif")).unwrap_or(false) { bg_gif_cap } else { 1440 };
        load_graphic_any_size(ctx, "skin_bg_tex", p, cap)
    });

    let mascot_p = ["mascot.gif", "mascot.png", "mascot.webp", "mascot.jpg", "character.gif", "character.png", "anime.gif", "anime.png"]
        .iter().map(|f| dir.join(f)).find(|p| p.exists());
    let (mascot_tex, mascot_aspect) = mascot_p.as_deref()
        .and_then(|p| {
            let cap = if p.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("gif")).unwrap_or(false) { mascot_gif_cap } else { 720 };
            load_graphic_any_size(ctx, "skin_mascot_tex", p, cap)
        })
        .map(|g| { let a = g.aspect; (Some(g), a) })
        .unwrap_or((None, 0.75));

    let mascot_idle_p = ["mascot_idle.gif", "mascot_idle.png", "mascot_idle.webp", "mascot_idle.jpg"]
        .iter().map(|f| dir.join(f)).find(|p| p.exists());
    let (mascot_idle_tex, mascot_idle_aspect) = mascot_idle_p.as_deref()
        .and_then(|p| {
            let cap = if p.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("gif")).unwrap_or(false) { mascot_gif_cap } else { 720 };
            load_graphic_any_size(ctx, "skin_mascot_idle_tex", p, cap)
        })
        .map(|g| { let a = g.aspect; (Some(g), a) })
        .unwrap_or((None, 0.75));

    let font_path = ["font.ttf", "font.otf"].iter().map(|f| dir.join(f)).find(|p| p.exists());

    let mut icons = HashMap::new();
    for &key in SKIN_ICON_KEYS {
        let p_gif = dir.join(format!("{}.gif", key));
        let p_png = dir.join(format!("{}.png", key));
        let chosen = if p_gif.exists() { Some(p_gif) } else if p_png.exists() { Some(p_png) } else { None };
        if let Some(p) = chosen {
            let cap = if p.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("gif")).unwrap_or(false) { icon_gif_cap } else { 96 };
            if let Some(g) = load_graphic_any_size(ctx, &format!("skin_ic_{}", key), &p, cap) {
                icons.insert(key.to_string(), g);
            }
        }
    }
    LoadedSkinAssets {
        bg_tex,
        bg_path,
        mascot_tex,
        mascot_aspect,
        mascot_idle_tex,
        mascot_idle_aspect,
        font_path,
        icons,
    }
}

pub fn load_theme_and_assets(ctx: &egui::Context, selected: &str, custom_override: Option<ThemePalette>) -> (ThemePalette, LoadedSkinAssets) {
    if selected == "Custom" {
        return (custom_override.unwrap_or_default(), LoadedSkinAssets::default());
    }
    if let Some(folder_name) = selected.strip_prefix("Skin: ") {
        let dir = skins_dir().join(folder_name);
        let pal = fs::read_to_string(dir.join("skin.json"))
            .ok().and_then(|s| serde_json::from_str::<ThemePalette>(&s).ok())
            .or(custom_override).unwrap_or_default();
        return (pal, load_skin_assets_from_dir(ctx, &dir));
    }
    let pal = match selected {
        "Midnight Obsidian" => ThemePalette::midnight_obsidian(),
        "Crimson Sakura" => ThemePalette::crimson_sakura(),
        "Cyber Violet" => ThemePalette::cyber_violet(),
        "Emerald Matrix" => ThemePalette::emerald_matrix(),
        NEW_YEAR_THEME_NAME => ThemePalette::new_year(), // [TEMP NY THEME]
        _ => ThemePalette::neverlose_blue(),
    };
    (pal, LoadedSkinAssets::default())
}

fn is_valid_font_bytes(b: &[u8]) -> bool {
    if b.len() < 12 {
        return false;
    }
    matches!(
        &b[0..4],
        b"\x00\x01\x00\x00" | b"OTTO" | b"ttcf" | b"true" | b"typ1"
    )
}

fn read_first_valid_font(paths: &[&str]) -> Option<Vec<u8>> {
    for p in paths {
        if let Ok(bytes) = fs::read(p) {
            if is_valid_font_bytes(&bytes) {
                return Some(bytes);
            }
        }
    }
    None
}

struct CachedSysFonts {
    regular: Option<Vec<u8>>,
    bold: Option<Vec<u8>>,
    fallbacks: Vec<(&'static str, Vec<u8>)>,
}

fn cached_system_fonts() -> &'static CachedSysFonts {
    static SYS_FONTS: std::sync::OnceLock<CachedSysFonts> = std::sync::OnceLock::new();
    SYS_FONTS.get_or_init(|| {
        let regular = read_first_valid_font(&[
            "C:\\Windows\\Fonts\\Inter-Regular.ttf",
            "C:\\Windows\\Fonts\\SegUIVar.ttf",
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]);
        let bold = read_first_valid_font(&[
            "C:\\Windows\\Fonts\\Inter-SemiBold.ttf",
            "C:\\Windows\\Fonts\\Inter-Bold.ttf",
            "C:\\Windows\\Fonts\\seguisb.ttf",
            "C:\\Windows\\Fonts\\segoeuib.ttf",
            "C:\\Windows\\Fonts\\arialbd.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ]);

        let mut fallbacks = Vec::new();
        // Японский (хирагана, катакана, кандзи)
        if let Some(f) = read_first_valid_font(&[
            "C:\\Windows\\Fonts\\YuGothM.ttc",
            "C:\\Windows\\Fonts\\YuGothR.ttc",
            "C:\\Windows\\Fonts\\meiryo.ttc",
            "C:\\Windows\\Fonts\\msgothic.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ]) {
            fallbacks.push(("cjk_jp", f));
        }
        // Китайский (упрощённый + традиционный)
        if let Some(f) = read_first_valid_font(&[
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\simhei.ttf",
            "C:\\Windows\\Fonts\\msjh.ttc",
        ]) {
            fallbacks.push(("cjk_cn", f));
        }
        // Корейский (хангыль)
        if let Some(f) = read_first_valid_font(&[
            "C:\\Windows\\Fonts\\malgun.ttf",
        ]) {
            fallbacks.push(("cjk_kr", f));
        }
        // Дополнительные символы Unicode
        if let Some(f) = read_first_valid_font(&[
            "C:\\Windows\\Fonts\\seguisym.ttf",
        ]) {
            fallbacks.push(("ui_sym", f));
        }

        CachedSysFonts {
            regular,
            bold,
            fallbacks,
        }
    })
}

pub fn apply_skin_font(ctx: &egui::Context, font_path: Option<&Path>) {
    let mut fonts = egui::FontDefinitions::default();
    let sys = cached_system_fonts();

    let mut reg_prefix: Vec<String> = Vec::new();
    let mut bold_chain: Vec<String> = Vec::new();

    if let Some(p) = font_path {
        if let Ok(bytes) = fs::read(p) {
            if is_valid_font_bytes(&bytes) {
                fonts.font_data.insert(
                    "skin_custom".to_owned(),
                    egui::FontData::from_owned(bytes).into(),
                );
                reg_prefix.push("skin_custom".to_owned());
                bold_chain.push("skin_custom".to_owned());
            }
        }
    }

    if let Some(reg) = &sys.regular {
        fonts.font_data.insert(
            "ui_regular".to_owned(),
            egui::FontData::from_static(reg.as_slice()).into(),
        );
        reg_prefix.push("ui_regular".to_owned());
    }
    if let Some(bld) = &sys.bold {
        fonts.font_data.insert(
            "ui_bold".to_owned(),
            egui::FontData::from_static(bld.as_slice()).into(),
        );
        bold_chain.push("ui_bold".to_owned());
    }

    for (key, data) in &sys.fallbacks {
        fonts.font_data.insert(
            (*key).to_owned(),
            egui::FontData::from_static(data.as_slice()).into(),
        );
        reg_prefix.push((*key).to_owned());
    }

    if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
        for (idx, name) in reg_prefix.iter().enumerate() {
            fam.insert(idx, name.clone());
        }
    }
    if let Some(prop) = fonts.families.get(&FontFamily::Proportional) {
        for f in prop {
            if !bold_chain.contains(f) {
                bold_chain.push(f.clone());
            }
        }
    }

    fonts.families.insert(FontFamily::Name("bold".into()), bold_chain);
    ctx.set_fonts(fonts);
    FONT_GEN.fetch_add(1, Ordering::Relaxed);
}

pub fn auto_palette_from_image(img_path: &Path, base: ThemePalette) -> Result<ThemePalette, String> {
    let img = image::open(img_path).map_err(|e| format!("Ошибка чтения картинки: {}", e))?.to_rgb8();
    let (w, h) = img.dimensions();
    let step_x = (w / 48).max(1);
    let step_y = (h / 48).max(1);
    let (mut sr, mut sg, mut sb, mut w_sum) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);

    for y in (0..h).step_by(step_y as usize) {
        for x in (0..w).step_by(step_x as usize) {
            let p = img.get_pixel(x, y).0;
            let (r, g, b) = (p[0] as f64, p[1] as f64, p[2] as f64);
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            let sat = if mx > 1.0 { (mx - mn) / mx } else { 0.0 };
            let lum = (r + g + b) / 3.0;
            if lum > 22.0 && lum < 245.0 {
                let weight = 0.15 + sat * sat * 3.5;
                sr += r * weight; sg += g * weight; sb += b * weight; w_sum += weight;
            }
        }
    }
    if w_sum < 0.01 { return Err("Картинка слишком тёмная или однотонная".into()); }
    let (mut nr, mut ng, mut nb) = ((sr / w_sum) as f32, (sg / w_sum) as f32, (sb / w_sum) as f32);
    let peak = nr.max(ng).max(nb).max(1.0);
    let boost = (232.0 / peak).clamp(1.0, 2.3);
    nr = (nr * boost).clamp(36.0, 255.0);
    ng = (ng * boost).clamp(36.0, 255.0);
    nb = (nb * boost).clamp(36.0, 255.0);

    let sc = |k: f32, add: f32| -> (u8, u8, u8) {
        ((nr * k + add).clamp(0.0, 255.0) as u8, (ng * k + add).clamp(0.0, 255.0) as u8, (nb * k + add).clamp(0.0, 255.0) as u8)
    };
    let mut out = base;
    out.accent_neon = (nr as u8, ng as u8, nb as u8);
    out.accent_bright = sc(0.24, 200.0);
    out.accent_deep = sc(0.42, 8.0);
    out.accent_subtle = sc(0.20, 10.0);
    out.border_active = sc(0.82, 8.0);
    out.border_dark = sc(0.14, 22.0);
    out.bg_void = sc(0.032, 7.0);
    out.bg_bar = sc(0.045, 10.0);
    out.bg_main = sc(0.055, 11.0);
    out.bg_panel = sc(0.072, 14.0);
    out.bg_card = sc(0.092, 18.0);
    out.bg_widget = sc(0.118, 22.0);
    out.bg_hover = sc(0.165, 30.0);
    out.text_primary = sc(0.12, 214.0);
    out.text_muted = sc(0.12, 142.0);
    out.text_gray = sc(0.10, 98.0);
    Ok(out)
}


/// Извлекает доминирующий насыщенный акцент (neon, bright, deep) из байтов обложки трека
/// для режима «Хамелеон» с группировкой по 18 цветовым секторам (без «серой каши» на контрастных артах).
pub fn extract_dominant_accent_from_bytes(
    bytes: &[u8],
) -> Option<((u8, u8, u8), (u8, u8, u8), (u8, u8, u8))> {
    let img = image::load_from_memory(bytes).ok()?.to_rgb8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let step_x = (w / 44).max(1) as usize;
    let step_y = (h / 44).max(1) as usize;

    const BINS: usize = 18;
    let mut bin_w = [0.0_f64; BINS];
    let mut bin_r = [0.0_f64; BINS];
    let mut bin_g = [0.0_f64; BINS];
    let mut bin_b = [0.0_f64; BINS];
    let mut total_chroma_w = 0.0_f64;

    let mut gray_r = 0.0_f64;
    let mut gray_g = 0.0_f64;
    let mut gray_b = 0.0_f64;
    let mut gray_w = 0.0_f64;

    for y in (0..h as usize).step_by(step_y) {
        for x in (0..w as usize).step_by(step_x) {
            let p = img.get_pixel(x as u32, y as u32).0;
            let rf = p[0] as f64 / 255.0;
            let gf = p[1] as f64 / 255.0;
            let bf = p[2] as f64 / 255.0;
            let mx = rf.max(gf).max(bf);
            let mn = rf.min(gf).min(bf);
            let d = mx - mn;
            let sat = if mx > 1e-4 { d / mx } else { 0.0 };
            let val = mx;

            if val > 0.10 && val < 0.96 {
                gray_r += p[0] as f64;
                gray_g += p[1] as f64;
                gray_b += p[2] as f64;
                gray_w += 1.0;
            }

            if sat < 0.16 || val < 0.15 {
                continue;
            }

            let hue = if d < 1e-5 {
                0.0
            } else if (mx - rf).abs() < 1e-5 {
                60.0 * (((gf - bf) / d).rem_euclid(6.0))
            } else if (mx - gf).abs() < 1e-5 {
                60.0 * (((bf - rf) / d) + 2.0)
            } else {
                60.0 * (((rf - gf) / d) + 4.0)
            };
            let idx = ((hue / 20.0) as usize).min(BINS - 1);
            let val_w = 0.35 + 0.65 * (1.0 - ((val - 0.62).abs() / 0.62).min(1.0));
            let w_px = sat * sat * val_w;
            bin_w[idx] += w_px;
            bin_r[idx] += p[0] as f64 * w_px;
            bin_g[idx] += p[1] as f64 * w_px;
            bin_b[idx] += p[2] as f64 * w_px;
            total_chroma_w += w_px;
        }
    }

    let (nr, ng, nb) = if total_chroma_w > 1.2 {
        // Сглаженный поиск пикового сектора с учётом двух соседних секторов
        let mut best_i = 0usize;
        let mut best_score = -1.0_f64;
        for i in 0..BINS {
            let prev = (i + BINS - 1) % BINS;
            let next = (i + 1) % BINS;
            let sc = bin_w[i] + 0.35 * (bin_w[prev] + bin_w[next]);
            if sc > best_score {
                best_score = sc;
                best_i = i;
            }
        }
        let prev = (best_i + BINS - 1) % BINS;
        let next = (best_i + 1) % BINS;
        let w_tot = (bin_w[best_i] + 0.25 * (bin_w[prev] + bin_w[next])).max(1e-5);
        let ar = ((bin_r[best_i] + 0.25 * (bin_r[prev] + bin_r[next])) / w_tot) as f32;
        let ag = ((bin_g[best_i] + 0.25 * (bin_g[prev] + bin_g[next])) / w_tot) as f32;
        let ab = ((bin_b[best_i] + 0.25 * (bin_b[prev] + bin_b[next])) / w_tot) as f32;

        // Подтягиваем яркость, чтобы неон был сочным на тёмном фоне, сохраняя чистый оттенок
        let peak = ar.max(ag).max(ab).max(1.0);
        let boost = (238.0 / peak).clamp(0.95, 2.4);
        let mut r = (ar * boost).clamp(32.0, 255.0);
        let mut g = (ag * boost).clamp(32.0, 255.0);
        let mut b = (ab * boost).clamp(32.0, 255.0);
        // Лёгкий буст насыщенности если цвет чуть пыльный
        let avg = (r + g + b) / 3.0;
        r = (avg + (r - avg) * 1.12).clamp(28.0, 255.0);
        g = (avg + (g - avg) * 1.12).clamp(28.0, 255.0);
        b = (avg + (b - avg) * 1.12).clamp(28.0, 255.0);
        (r as u8, g as u8, b as u8)
    } else if gray_w > 1.0 {
        // Монохромная обложка — мягкий благородный жемчужно-серебристый тон с лёгкой температурой арта
        let mr = (gray_r / gray_w) as f32;
        let mg = (gray_g / gray_w) as f32;
        let mb = (gray_b / gray_w) as f32;
        let warm = ((mr - mb) * 0.25).clamp(-12.0, 12.0);
        let _ = mg;
        (
            (204.0 + warm).clamp(175.0, 232.0) as u8,
            (212.0 + warm * 0.35).clamp(185.0, 236.0) as u8,
            (228.0 - warm * 0.6).clamp(185.0, 244.0) as u8,
        )
    } else {
        return None;
    };

    let neon = (nr, ng, nb);
    let bright = lerp_rgb(neon, (255, 255, 255), 0.72);
    let deep = (
        (nr as f32 * 0.44 + 8.0).clamp(12.0, 220.0) as u8,
        (ng as f32 * 0.44 + 8.0).clamp(12.0, 220.0) as u8,
        (nb as f32 * 0.44 + 8.0).clamp(12.0, 220.0) as u8,
    );
    Some((neon, bright, deep))
}

pub fn save_skin_folder(folder_name: &str, pal: &ThemePalette) -> Result<PathBuf, String> {
    let name = sanitize_skin_name(folder_name, "CustomSkin");
    let dir = skins_dir().join(&name);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(pal).map_err(|e| e.to_string())?;
    fs::write(dir.join("skin.json"), json).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn zip_write_dir_recursive(
    zip: &mut zip::ZipWriter<File>,
    opts: zip::write::SimpleFileOptions,
    dir: &Path,
    prefix: &str,
    max_depth: u8,
) -> Result<(), String> {
    if max_depth == 0 || !dir.is_dir() {
        return Ok(());
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for e in entries.flatten() {
        let p = e.path();
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else { continue };
        let rel = if prefix.is_empty() {
            fname.to_string()
        } else {
            format!("{}/{}", prefix, fname)
        };
        if p.is_dir() {
            zip_write_dir_recursive(zip, opts, &p, &rel, max_depth - 1)?;
        } else if p.is_file() {
            if let Ok(bytes) = fs::read(&p) {
                zip.start_file(&rel, opts).map_err(|e| e.to_string())?;
                zip.write_all(&bytes).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

pub fn export_skin_zip(skin_dir: &Path, pal: &ThemePalette, dest_zip: &Path) -> Result<(), String> {
    fs::create_dir_all(skin_dir).map_err(|e| e.to_string())?;
    if let Ok(json) = serde_json::to_string_pretty(pal) {
        let _ = fs::write(skin_dir.join("skin.json"), json);
    }

    // Если к скину привязан кастомный маскот — освежаем mascot_pack/ свежей версией из mascots/<pack_id>
    if let Some(binding) = crate::mascot::read_skin_mascot_binding(skin_dir) {
        if binding.pack_id != crate::mascot::BUILTIN_PROTO_ID {
            let live_pack = crate::mascot::mascots_dir().join(&binding.pack_id);
            let bundled = skin_dir.join(crate::mascot::SKIN_MASCOT_PACK_DIR);
            if live_pack.is_dir() {
                let _ = fs::remove_dir_all(&bundled);
                crate::mascot::copy_dir_recursive_safe(&live_pack, &bundled, 4);
            }
        }
    }

    let file = File::create(dest_zip).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    if let Ok(entries) = fs::read_dir(skin_dir) {
        for e in entries.flatten() {
            let p = e.path();
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else { continue };
            if p.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    zip.start_file(fname, opts).map_err(|e| e.to_string())?;
                    zip.write_all(&bytes).map_err(|e| e.to_string())?;
                }
            } else if p.is_dir() && fname == crate::mascot::SKIN_MASCOT_PACK_DIR {
                zip_write_dir_recursive(&mut zip, opts, &p, fname, 4)?;
            }
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn import_skin_zip(zip_path: &Path) -> Result<String, String> {
    const MAX_SKIN_TOTAL_BYTES: u64 = 128 * 1024 * 1024;
    const MAX_SKIN_FILES: usize = 640;

    let file = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Повреждённый архив скина: {}", e))?;

    let stem = zip_path.file_stem().and_then(|s| s.to_str()).unwrap_or("ImportedSkin");
    let folder_name = sanitize_skin_name(stem, "ImportedSkin");
    let target_dir = skins_dir().join(&folder_name);
    let staging_dir = skins_dir().join(format!(".tmp_import_{}", folder_name));
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(&staging_dir);
    }
    fs::create_dir_all(&staging_dir).map_err(|e| e.to_string())?;

    let mut total_bytes: u64 = 0;
    let mut extracted = 0usize;
    let mascot_prefix = format!("{}/", crate::mascot::SKIN_MASCOT_PACK_DIR);

    let extract_res: Result<(), String> = (|| {
        for i in 0..archive.len().min(MAX_SKIN_FILES) {
            let entry = archive.by_index(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let entry_norm = entry.name().replace('\\', "/");
            if entry_norm.contains("__MACOSX/") || entry_norm.contains("..") {
                continue;
            }

            let out_path = if let Some(sub_rel) = entry_norm
                .find(&mascot_prefix)
                .map(|idx| &entry_norm[idx..])
            {
                let mut rel_buf = PathBuf::new();
                let mut ok = true;
                for comp in Path::new(sub_rel).components() {
                    match comp {
                        std::path::Component::Normal(seg) => {
                            if let Some(s) = seg.to_str() {
                                if s.starts_with("._") {
                                    ok = false;
                                    break;
                                }
                                rel_buf.push(s);
                            } else {
                                ok = false;
                                break;
                            }
                        }
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                if !ok || rel_buf.as_os_str().is_empty() {
                    continue;
                }
                staging_dir.join(rel_buf)
            } else {
                let raw_name = Path::new(&entry_norm)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                if raw_name.is_empty()
                    || raw_name.starts_with("._")
                    || raw_name.contains("..")
                    || raw_name.contains('/')
                    || raw_name.contains('\\')
                {
                    continue;
                }
                staging_dir.join(raw_name)
            };

            let remaining = MAX_SKIN_TOTAL_BYTES.saturating_sub(total_bytes);
            if remaining == 0 {
                return Err("Архив скина превышает лимит 128 МБ".to_string());
            }
            let mut buf = Vec::new();
            entry.take(remaining + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
            total_bytes = total_bytes.saturating_add(buf.len() as u64);
            if total_bytes > MAX_SKIN_TOTAL_BYTES {
                return Err("Архив скина превышает лимит 128 МБ".to_string());
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&out_path, buf).map_err(|e| e.to_string())?;
            extracted += 1;
        }
        if extracted == 0 {
            return Err("Архив скина пуст".to_string());
        }
        Ok(())
    })();

    if let Err(e) = extract_res {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(e);
    }

    if target_dir.exists() {
        let _ = fs::remove_dir_all(&target_dir);
    }
    if fs::rename(&staging_dir, &target_dir).is_err() {
        crate::mascot::copy_dir_recursive_safe(&staging_dir, &target_dir, 6);
        let _ = fs::remove_dir_all(&staging_dir);
    }

    // Если в архиве скина был привязанный маскот — автоматически устанавливаем его в mascots/
    let _ = crate::mascot::ensure_skin_mascot_installed(&target_dir);

    Ok(format!("Skin: {}", folder_name))
}

#[inline]
fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let k = t.clamp(0.0, 1.0);
    let inv = 1.0 - k;
    (
        (a.0 as f32 * inv + b.0 as f32 * k) as u8,
        (a.1 as f32 * inv + b.1 as f32 * k) as u8,
        (a.2 as f32 * inv + b.2 as f32 * k) as u8,
    )
}


/// Предвычисленная единичная окружность (угол, cos, sin) для 60 FPS GPU-мешей без сотен sin_cos на кадр
fn unit_circle_lut(segs: usize) -> &'static [(f32, f32, f32)] {
    fn build(n: usize) -> Vec<(f32, f32, f32)> {
        (0..n)
            .map(|s| {
                let ang = (s as f32 / n as f32) * TAU;
                let (sn, cs) = ang.sin_cos();
                (ang, cs, sn)
            })
            .collect()
    }
    static LUT72: std::sync::OnceLock<Vec<(f32, f32, f32)>> = std::sync::OnceLock::new();
    static LUT64: std::sync::OnceLock<Vec<(f32, f32, f32)>> = std::sync::OnceLock::new();
    static LUT60: std::sync::OnceLock<Vec<(f32, f32, f32)>> = std::sync::OnceLock::new();
    static LUT56: std::sync::OnceLock<Vec<(f32, f32, f32)>> = std::sync::OnceLock::new();
    static LUT48: std::sync::OnceLock<Vec<(f32, f32, f32)>> = std::sync::OnceLock::new();
    static LUT44: std::sync::OnceLock<Vec<(f32, f32, f32)>> = std::sync::OnceLock::new();
    static LUT40: std::sync::OnceLock<Vec<(f32, f32, f32)>> = std::sync::OnceLock::new();
    static LUT28: std::sync::OnceLock<Vec<(f32, f32, f32)>> = std::sync::OnceLock::new();
    match segs {
        72 => LUT72.get_or_init(|| build(72)).as_slice(),
        64 => LUT64.get_or_init(|| build(64)).as_slice(),
        60 => LUT60.get_or_init(|| build(60)).as_slice(),
        56 => LUT56.get_or_init(|| build(56)).as_slice(),
        48 => LUT48.get_or_init(|| build(48)).as_slice(),
        44 => LUT44.get_or_init(|| build(44)).as_slice(),
        28 => LUT28.get_or_init(|| build(28)).as_slice(),
        _ => LUT40.get_or_init(|| build(40)).as_slice(),
    }
}

/// Тонкий верхний стеклянный блик (1px specular edge) — придаёт карточкам, пилюлям и доку глубину уровня macOS/Apple Music
#[allow(dead_code)]

/// Внутренний построитель 12-ступенчатого GPU-меша с гауссовым затуханием и двухтоновым переходом
fn build_smooth_radial_mesh(
    center: egui::Pos2,
    radius: f32,
    core_rgb: (u8, u8, u8),
    mid_rgb: (u8, u8, u8),
    outer_rgb: (u8, u8, u8),
    max_a: f32,
    plateau: bool,
) -> egui::Shape {
    if max_a < 0.8 || radius <= 2.0 {
        return egui::Shape::Noop;
    }

    // При plateau=true (под квадратной обложкой) свет держит насыщенность до краёв обложки (~0.42 радиуса),
    // а дальше 12 плотных колец дают идеально бархатное затухание без единой ступеньки
    const STOPS_COVER: [(f32, f32); 12] = [
        (0.14, 1.00),
        (0.26, 0.96),
        (0.36, 0.86),
        (0.45, 0.72),
        (0.53, 0.56),
        (0.61, 0.41),
        (0.69, 0.28),
        (0.76, 0.175),
        (0.83, 0.098),
        (0.89, 0.046),
        (0.95, 0.014),
        (1.00, 0.000),
    ];
    const STOPS_SOFT: [(f32, f32); 10] = [
        (0.10, 0.96),
        (0.20, 0.84),
        (0.31, 0.67),
        (0.42, 0.49),
        (0.54, 0.33),
        (0.66, 0.195),
        (0.77, 0.102),
        (0.86, 0.044),
        (0.94, 0.012),
        (1.00, 0.000),
    ];
    const STOPS_SMALL: [(f32, f32); 5] = [
        (0.18, 0.90),
        (0.40, 0.56),
        (0.64, 0.24),
        (0.84, 0.06),
        (1.00, 0.00),
    ];
    const STOPS_MED: [(f32, f32); 7] = [
        (0.14, 0.94),
        (0.28, 0.74),
        (0.44, 0.48),
        (0.60, 0.26),
        (0.76, 0.11),
        (0.90, 0.025),
        (1.00, 0.00),
    ];
    let (stops, segs): (&[(f32, f32)], usize) = if plateau {
        (&STOPS_COVER, 72)
    } else if radius <= 48.0 {
        (&STOPS_SMALL, 28)
    } else if radius <= 115.0 {
        (&STOPS_MED, 40)
    } else {
        (&STOPS_SOFT, 72)
    };

    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(1 + stops.len() * segs);
    mesh.indices.reserve((segs + (stops.len() - 1) * segs * 2) * 3);

    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: ThemePalette::ca(core_rgb, max_a.clamp(0.0, 220.0) as u8),
    });

    let lut = unit_circle_lut(segs);

    for &(r_frac, a_frac) in stops {
        let rad = radius * r_frac;
        let col = if a_frac <= 0.0005 {
            Color32::TRANSPARENT
        } else {
            let rgb = if r_frac < 0.48 {
                lerp_rgb(core_rgb, mid_rgb, (r_frac / 0.48).clamp(0.0, 1.0))
            } else {
                lerp_rgb(mid_rgb, outer_rgb, ((r_frac - 0.48) / 0.52).clamp(0.0, 1.0))
            };
            ThemePalette::ca(rgb, (max_a * a_frac).clamp(0.0, 220.0) as u8)
        };
        for &(_, cs, sn) in lut {
            let pos = egui::pos2(center.x + cs * rad, center.y + sn * rad);
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
    }

    for s in 0..segs {
        let next = (s + 1) % segs;
        mesh.add_triangle(0, (1 + s) as u32, (1 + next) as u32);
    }

    for ring in 0..(stops.len() - 1) {
        let r0 = 1 + ring * segs;
        let r1 = 1 + (ring + 1) * segs;
        for s in 0..segs {
            let next = (s + 1) % segs;
            let a0 = (r0 + s) as u32;
            let b0 = (r0 + next) as u32;
            let a1 = (r1 + s) as u32;
            let b1 = (r1 + next) as u32;
            mesh.add_triangle(a0, a1, b1);
            mesh.add_triangle(a0, b1, b0);
        }
    }

    egui::Shape::mesh(mesh)
}

/// Строит аппаратно-сглаженный радиальный градиент без ступенек
pub fn build_radial_glow_shape(
    center: egui::Pos2,
    radius: f32,
    rgb: (u8, u8, u8),
    intensity: f32,
) -> egui::Shape {
    if intensity <= 0.01 || radius <= 2.0 {
        return egui::Shape::Noop;
    }
    let k = intensity.clamp(0.0, 2.2);
    let max_a = (76.0 * k).clamp(0.0, 155.0);
    build_smooth_radial_mesh(center, radius, rgb, rgb, rgb, max_a, false)
}

/// Деликатный сдвиг оттенка (hue) в градусах вокруг цвета активного скина.
/// Для монохромных/серебристых тем добавляет еле заметный жемчужно-голубой/лавандовый отлив.
fn shift_hue_rgb(rgb: (u8, u8, u8), deg: f32, sat_delta: f32, val_delta: f32) -> (u8, u8, u8) {
    let rf = rgb.0 as f32 / 255.0;
    let gf = rgb.1 as f32 / 255.0;
    let bf = rgb.2 as f32 / 255.0;
    let mx = rf.max(gf).max(bf);
    let mn = rf.min(gf).min(bf);
    let d = mx - mn;

    let mut h = if d < 1e-5 {
        0.0
    } else if (mx - rf).abs() < 1e-5 {
        60.0 * (((gf - bf) / d).rem_euclid(6.0))
    } else if (mx - gf).abs() < 1e-5 {
        60.0 * (((bf - rf) / d) + 2.0)
    } else {
        60.0 * (((rf - gf) / d) + 4.0)
    };
    let mut s = if mx < 1e-5 { 0.0 } else { d / mx };
    let v = (mx + val_delta).clamp(0.0, 1.0);

    if s < 0.09 {
        h = (222.0 + deg * 1.35).rem_euclid(360.0);
        s = (0.14 + sat_delta * 0.5).clamp(0.0, 0.35);
    } else {
        h = (h + deg).rem_euclid(360.0);
        s = (s + sat_delta).clamp(0.0, 1.0);
    }

    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r1 + m) * 255.0).clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).clamp(0.0, 255.0) as u8,
    )
}

/// Органическое деформируемое облако (GPU-меш) с перетекающими лепестками и угловым переливом оттенков
#[allow(clippy::too_many_arguments)]
fn build_nebula_blob_mesh(
    center: egui::Pos2,
    radius: f32,
    core_rgb: (u8, u8, u8),
    shade_a: (u8, u8, u8),
    shade_b: (u8, u8, u8),
    outer_rgb: (u8, u8, u8),
    max_a: f32,
    phase: f32,
    beat: f32,
    swirl: f32,
    lobe_scale: f32,
    seed: f32,
    segs: usize,
    stops: &[(f32, f32)],
) -> egui::Shape {
    if max_a < 0.8 || radius <= 2.0 {
        return egui::Shape::Noop;
    }
    let segs = segs.clamp(3, 64);

    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(1 + stops.len() * segs);
    mesh.indices.reserve((segs + (stops.len() - 1) * segs * 2) * 3);

    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: ThemePalette::ca(core_rgb, max_a.clamp(0.0, 220.0) as u8),
    });

    let amp2 = (0.095 + beat * 0.055) * lobe_scale;
    let amp3 = (0.068 + beat * 0.048) * lobe_scale;
    let amp5 = (0.032 + beat * 0.026) * lobe_scale;
    let col_phase = phase * 0.65 + seed;

    let lut = unit_circle_lut(segs);
    let segs = lut.len();
    let p2 = phase * 0.85 + seed;
    let p3 = -phase * 1.25 + seed * 1.6;
    let p5 = phase * 1.75 - seed * 0.9;
    let mut ang_cache = [(0.0_f32, 0.0_f32, (0u8, 0u8, 0u8), 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32); 72];
    for (s, &(ang, cs, sn)) in lut.iter().enumerate() {
        let blend_ang = 0.5 + 0.5 * (ang + col_phase).sin();
        let (s2, c2) = (ang * 2.0 + p2).sin_cos();
        let (s3, c3) = (ang * 3.0 + p3).sin_cos();
        let (s5, c5) = (ang * 5.0 + p5).sin_cos();
        ang_cache[s] = (cs, sn, lerp_rgb(shade_a, shade_b, blend_ang), s2, c2, s3, c3, s5, c5);
    }

    for &(r_frac, a_frac) in stops {
        let base_r = radius * r_frac;
        let radial_deform_k = 0.22 + 0.78 * r_frac;
        let ang_twist = swirl * r_frac;
        let (st2, ct2) = (ang_twist * 2.0).sin_cos();
        let (st3, ct3) = (ang_twist * 3.0).sin_cos();
        let (st5, ct5) = (ang_twist * 5.0).sin_cos();
        let alpha_u8 = (max_a * a_frac).clamp(0.0, 220.0) as u8;

        for s in 0..segs {
            let (cs, sn, mid_rgb, s2, c2, s3, c3, s5, c5) = ang_cache[s];
            let w2 = (s2 * ct2 + c2 * st2) * amp2;
            let w3 = (s3 * ct3 + c3 * st3) * amp3;
            let w5 = (c5 * ct5 - s5 * st5) * amp5;
            let rad = base_r * (1.0 + (w2 + w3 + w5) * radial_deform_k);
            let pos = egui::pos2(center.x + cs * rad, center.y + sn * rad);

            let col = if a_frac <= 0.0005 {
                Color32::TRANSPARENT
            } else {
                let rgb = if r_frac < 0.42 {
                    lerp_rgb(core_rgb, mid_rgb, (r_frac / 0.42).clamp(0.0, 1.0))
                } else {
                    lerp_rgb(mid_rgb, outer_rgb, ((r_frac - 0.42) / 0.58).clamp(0.0, 1.0))
                };
                ThemePalette::ca(rgb, alpha_u8)
            };

            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
    }

    for s in 0..segs {
        let next = (s + 1) % segs;
        mesh.add_triangle(0, (1 + s) as u32, (1 + next) as u32);
    }

    for ring in 0..(stops.len() - 1) {
        let r0 = 1 + ring * segs;
        let r1 = 1 + (ring + 1) * segs;
        for s in 0..segs {
            let next = (s + 1) % segs;
            let a0 = (r0 + s) as u32;
            let b0 = (r0 + next) as u32;
            let a1 = (r1 + s) as u32;
            let b1 = (r1 + next) as u32;
            mesh.add_triangle(a0, a1, b1);
            mesh.add_triangle(a0, b1, b0);
        }
    }

    egui::Shape::mesh(mesh)
}

/// Мягкая шёлковая складка света внутри туманности (прозрачный край -> светящийся гребень -> прозрачный край)
#[allow(clippy::too_many_arguments)]
fn build_nebula_ribbon_mesh(
    center: egui::Pos2,
    base_radius: f32,
    band_half_w: f32,
    shade_a: (u8, u8, u8),
    shade_b: (u8, u8, u8),
    peak_a: f32,
    phase: f32,
    beat: f32,
    harm_a: f32,
    harm_b: f32,
    seed: f32,
) -> egui::Shape {
    if peak_a < 1.2 || base_radius <= 4.0 {
        return egui::Shape::Noop;
    }
    const SEGS: usize = 56;
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(SEGS * 3);
    mesh.indices.reserve(SEGS * 12);

    let amp_a = 0.14 + beat * 0.065;
    let amp_b = 0.08 + beat * 0.045;
    let peak_u8 = peak_a.clamp(0.0, 145.0) as u8;

    let lut = unit_circle_lut(SEGS);
    for &(ang, cs, sn) in lut {
        let mod_r = 1.0
            + (ang * harm_a + phase * 1.05 + seed).sin() * amp_a
            + (ang * harm_b - phase * 1.45 + seed * 1.9).cos() * amp_b;
        let mid_r = base_radius * mod_r;
        let local_hw = band_half_w * (0.78 + 0.35 * (ang * 2.0 - phase * 0.9 + seed).sin().abs());
        let r_in = (mid_r - local_hw).max(2.0);
        let r_out = mid_r + local_hw;

        // Переменная яркость вдоль самой ленты — создаёт эффект живых переливов и складок
        let shimmer = 0.42 + 0.58 * (0.5 + 0.5 * (ang * 2.0 + phase * 1.3 + seed).sin());
        let ridge_a = ((peak_u8 as f32) * shimmer) as u8;
        let col_blend = 0.5 + 0.5 * (ang - phase * 0.8 + seed).cos();
        let ridge_rgb = lerp_rgb(shade_a, shade_b, col_blend);

        let dir = Vec2::new(cs, sn);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + dir * r_in,
            uv: egui::epaint::WHITE_UV,
            color: Color32::TRANSPARENT,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + dir * mid_r,
            uv: egui::epaint::WHITE_UV,
            color: ThemePalette::ca(ridge_rgb, ridge_a),
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + dir * r_out,
            uv: egui::epaint::WHITE_UV,
            color: Color32::TRANSPARENT,
        });
    }

    for s in 0..SEGS {
        let next = (s + 1) % SEGS;
        let i0 = (s * 3) as u32;
        let i1 = (next * 3) as u32;
        // inner -> ridge
        mesh.add_triangle(i0, i0 + 1, i1 + 1);
        mesh.add_triangle(i0, i1 + 1, i1);
        // ridge -> outer
        mesh.add_triangle(i0 + 1, i0 + 2, i1 + 2);
        mesh.add_triangle(i0 + 1, i1 + 2, i1 + 1);
    }

    egui::Shape::mesh(mesh)
}

/// Мягкие расходящиеся лучи света из-за туманности (5 лучей, всего 20 треугольников)
fn build_nebula_rays_mesh(
    center: egui::Pos2,
    radius: f32,
    shade_a: (u8, u8, u8),
    shade_b: (u8, u8, u8),
    max_a: f32,
    phase: f32,
    beat: f32,
) -> egui::Shape {
    if max_a < 1.0 || radius <= 8.0 {
        return egui::Shape::Noop;
    }
    let mut mesh = egui::Mesh::default();
    const RAY_SPECS: [(f32, f32, f32, f32); 5] = [
        (-1.18, 1.34, 0.17, 1.00),
        (-0.42, 1.18, 0.21, 0.78),
        (0.68, 1.28, 0.19, 0.88),
        (2.05, 1.24, 0.22, 0.82),
        (3.48, 1.30, 0.18, 0.92),
    ];

    for (idx, &(base_ang, len_mul, half_w, weight)) in RAY_SPECS.iter().enumerate() {
        let ang = base_ang + (phase * 0.22 + idx as f32 * 1.1).sin() * 0.18 + phase * 0.05;
        let r_in = radius * 0.26;
        let r_mid = radius * (0.62 + beat * 0.06);
        let r_tip = radius * (len_mul + beat * 0.20);
        let pulse = 0.72 + 0.28 * (phase * 1.1 + idx as f32 * 1.7).sin();
        let a_core = (max_a * weight * pulse).clamp(0.0, 92.0) as u8;
        if a_core < 1 {
            continue;
        }
        let rgb = if idx % 2 == 0 { shade_a } else { shade_b };
        let col_mid = ThemePalette::ca(rgb, a_core);
        let col_in = ThemePalette::ca(rgb, (a_core as f32 * 0.45) as u8);

        let dir_c = Vec2::new(ang.cos(), ang.sin());
        let dir_l = Vec2::new((ang - half_w).cos(), (ang - half_w).sin());
        let dir_r = Vec2::new((ang + half_w).cos(), (ang + half_w).sin());

        let base_v = mesh.vertices.len() as u32;
        mesh.vertices.push(egui::epaint::Vertex { pos: center + dir_c * r_in, uv: egui::epaint::WHITE_UV, color: col_in });
        mesh.vertices.push(egui::epaint::Vertex { pos: center + dir_c * r_mid, uv: egui::epaint::WHITE_UV, color: col_mid });
        mesh.vertices.push(egui::epaint::Vertex { pos: center + dir_l * r_mid, uv: egui::epaint::WHITE_UV, color: Color32::TRANSPARENT });
        mesh.vertices.push(egui::epaint::Vertex { pos: center + dir_r * r_mid, uv: egui::epaint::WHITE_UV, color: Color32::TRANSPARENT });
        mesh.vertices.push(egui::epaint::Vertex { pos: center + dir_c * r_tip, uv: egui::epaint::WHITE_UV, color: Color32::TRANSPARENT });

        // 4 мягких треугольника на луч
        mesh.add_triangle(base_v, base_v + 1, base_v + 2);
        mesh.add_triangle(base_v, base_v + 3, base_v + 1);
        mesh.add_triangle(base_v + 1, base_v + 4, base_v + 2);
        mesh.add_triangle(base_v + 1, base_v + 3, base_v + 4);
    }

    egui::Shape::mesh(mesh)
}


/// Стиль 4 («Пятно»): анизотропно вытянутая ползучая капля-метабол (жидкая лава/чернила за обложкой)
#[allow(clippy::too_many_arguments)]
fn build_creeping_lobe_mesh(
    center: egui::Pos2,
    radius: f32,
    stretch_dir: Vec2,
    stretch_amt: f32,
    core_rgb: (u8, u8, u8),
    mid_rgb: (u8, u8, u8),
    outer_rgb: (u8, u8, u8),
    max_a: f32,
    phase: f32,
    beat: f32,
    seed: f32,
    segs: usize,
) -> egui::Shape {
    if max_a < 0.8 || radius <= 2.0 {
        return egui::Shape::Noop;
    }
    const STOPS: [(f32, f32); 8] = [
        (0.14, 1.00),
        (0.30, 0.92),
        (0.45, 0.74),
        (0.60, 0.50),
        (0.73, 0.28),
        (0.85, 0.12),
        (0.94, 0.03),
        (1.00, 0.00),
    ];

    let segs = segs.clamp(3, 64);
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(1 + STOPS.len() * segs);
    mesh.indices.reserve((segs + (STOPS.len() - 1) * segs * 2) * 3);

    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: ThemePalette::ca(core_rgb, max_a.clamp(0.0, 220.0) as u8),
    });

    let dir_n = if stretch_dir.length_sq() > 1e-4 {
        stretch_dir.normalized()
    } else {
        Vec2::new(1.0, 0.0)
    };
    let perp_n = Vec2::new(-dir_n.y, dir_n.x);
    let sx = 1.0 + stretch_amt;
    let sy = 1.0 / (1.0 + stretch_amt * 0.52);

    let lut = unit_circle_lut(segs);
    let segs = lut.len();
    let mut seg_cache = [(Vec2::ZERO, 0.0_f32); 72];
    for (s, &(ang, cs, sn)) in lut.iter().enumerate() {
        let w1 = (ang + phase * 0.55 + seed).sin() * (0.11 + beat * 0.05);
        let w2 = (ang * 2.0 - phase * 0.85 + seed * 1.4).cos() * (0.14 + beat * 0.075);
        let w3 = (ang * 3.0 + phase * 1.15 - seed * 0.7).sin() * (0.065 + beat * 0.04);
        seg_cache[s] = (dir_n * (cs * sx) + perp_n * (sn * sy), w1 + w2 + w3);
    }

    for &(r_frac, a_frac) in &STOPS {
        let base_r = radius * r_frac;
        let def_k = 0.28 + 0.72 * r_frac;
        let alpha_u8 = (max_a * a_frac).clamp(0.0, 220.0) as u8;
        let rgb = if r_frac < 0.45 {
            lerp_rgb(core_rgb, mid_rgb, (r_frac / 0.45).clamp(0.0, 1.0))
        } else {
            lerp_rgb(mid_rgb, outer_rgb, ((r_frac - 0.45) / 0.55).clamp(0.0, 1.0))
        };
        let col = if a_frac <= 0.0005 {
            Color32::TRANSPARENT
        } else {
            ThemePalette::ca(rgb, alpha_u8)
        };

        for s in 0..segs {
            let (axis_v, wave_sum) = seg_cache[s];
            let rad = base_r * (1.0 + wave_sum * def_k);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: center + axis_v * rad,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
    }

    for s in 0..segs {
        let next = (s + 1) % segs;
        mesh.add_triangle(0, (1 + s) as u32, (1 + next) as u32);
    }
    for ring in 0..(STOPS.len() - 1) {
        let r0 = 1 + ring * segs;
        let r1 = 1 + (ring + 1) * segs;
        for s in 0..segs {
            let next = (s + 1) % segs;
            let a0 = (r0 + s) as u32;
            let b0 = (r0 + next) as u32;
            let a1 = (r1 + s) as u32;
            let b1 = (r1 + next) as u32;
            mesh.add_triangle(a0, a1, b1);
            mesh.add_triangle(a0, b1, b0);
        }
    }
    egui::Shape::mesh(mesh)
}

/// Бесшовная суперформула Гелиса (чётная симметрия m = 4, 6, 8 — гарантированно 0 шва на 0 == 2π)
#[inline]
fn gielis_even(theta: f32, m_even: f32, n1: f32, n2: f32, n3: f32) -> f32 {
    let t = m_even * theta * 0.25;
    let a = t.cos().abs().powf(n2);
    let b = t.sin().abs().powf(n3);
    let s = a + b;
    if s < 1e-6 {
        return 1.0;
    }
    s.powf(-1.0 / n1.max(0.35)).clamp(0.46, 1.54)
}

#[inline]
fn superformula_morph(theta: f32, phase: f32, beat: f32) -> f32 {
    let u = 0.5 + 0.5 * (phase * 0.27).sin();
    let n1 = (1.65 + 0.85 * (phase * 0.31).cos() - beat * 0.28).max(0.75);
    let n2 = 1.15 + 1.20 * (0.5 + 0.5 * (phase * 0.43).sin()) + beat * 0.42;
    let n3 = 1.15 + 1.20 * (0.5 + 0.5 * (phase * 0.39 + 0.8).cos()) + beat * 0.42;
    let r4 = gielis_even(theta + phase * 0.22, 4.0, n1, n2, n3);
    let r6 = gielis_even(theta - phase * 0.17, 6.0, n1 + 0.25, n2 * 0.90, n3 * 1.05);
    let r8 = gielis_even(theta + phase * 0.13, 8.0, n1 + 0.40, n2 * 0.85, n3 * 0.95);
    (1.0 - u) * (0.64 * r4 + 0.36 * r6) + u * (0.54 * r6 + 0.46 * r8)
}

/// Стиль 5 («Сингулярность»): полярное поле суперформулы Гелиса с нелинейным вихревым закручиванием
/// и стоячими волнами интерференции Хладни (повершинная оптическая каустика + иридесцентный сдвиг спектра)
fn build_singularity_field_mesh(
    center: egui::Pos2,
    radius: f32,
    pal: ThemePalette,
    center_hue: f32,
    max_a: f32,
    phase: f32,
    beat: f32,
) -> egui::Shape {
    if max_a < 0.8 || radius <= 4.0 {
        return egui::Shape::Noop;
    }
    const SEGS: usize = 80;
    const STOPS: [(f32, f32); 11] = [
        (0.11, 0.96),
        (0.22, 0.92),
        (0.33, 0.84),
        (0.43, 0.72),
        (0.53, 0.58),
        (0.62, 0.44),
        (0.71, 0.30),
        (0.79, 0.19),
        (0.87, 0.10),
        (0.94, 0.032),
        (1.00, 0.000),
    ];

    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(1 + STOPS.len() * SEGS);
    mesh.indices.reserve((SEGS + (STOPS.len() - 1) * SEGS * 2) * 3);

    let core_rgb = lerp_rgb(
        shift_hue_rgb(pal.accent_neon, center_hue, 0.06, 0.05),
        pal.accent_bright,
        (0.32 + beat * 0.25).clamp(0.0, 0.68),
    );
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: ThemePalette::ca(core_rgb, max_a.clamp(0.0, 215.0) as u8),
    });

    // Предвычисляем 5 оттенков спектрального веера для сверхбыстрого повершинного смешивания без 900 вызовов HSV
    let spec_neg = shift_hue_rgb(pal.accent_neon, center_hue - 30.0, 0.08, 0.04);
    let spec_mid = shift_hue_rgb(pal.accent_neon, center_hue, 0.05, 0.03);
    let spec_pos = shift_hue_rgb(pal.accent_neon, center_hue + 32.0, 0.08, 0.04);
    let deep_neg = shift_hue_rgb(pal.accent_deep, center_hue - 24.0, 0.06, 0.0);
    let deep_pos = shift_hue_rgb(pal.accent_deep, center_hue + 26.0, 0.06, 0.0);

    let curl_amp = 0.44 + beat * 0.26;
    let rad_scale = radius * (1.06 + beat * 0.11);

    let mut seg_lut = [(0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32); SEGS];
    for s in 0..SEGS {
        let ang = (s as f32 / SEGS as f32) * TAU;
        let (sn, cs) = ang.sin_cos();
        let curl_mod = 1.0 + 0.35 * (ang * 2.0 - phase * 0.65).sin();
        seg_lut[s] = (ang, cs, sn, curl_mod);
    }

    for &(r_frac, a_frac) in &STOPS {
        let curl_r = r_frac.powf(1.35) * curl_amp;
        let sf_mix = 0.22 + 0.78 * r_frac;

        for &(ang, cs, sn, curl_mod) in &seg_lut {
            // Вихревое скручивание пространства-времени (curl twist)
            let ang_curl = ang + curl_r * curl_mod;
            let sf = superformula_morph(ang_curl, phase, beat);
            let warped_r = rad_scale * r_frac * (1.0 + (sf - 1.0) * 0.46 * sf_mix);

            let pos = egui::pos2(center.x + cs * warped_r, center.y + sn * warped_r);

            let col = if a_frac <= 0.0005 {
                Color32::TRANSPARENT
            } else {
                // Интерференция стоячих волн Хладни (Chladni standing-wave optical caustics)
                let psi_1 = (r_frac * 5.6 - phase * 1.85).sin() * (ang_curl * 3.0 + phase * 0.72).cos();
                let psi_2 = (r_frac * 8.4 + phase * 1.25).cos() * (ang_curl * 5.0 - phase * 1.15).sin();
                let psi = (psi_1 * 0.62 + psi_2 * 0.38).clamp(-1.0, 1.0);
                // Оптический гребень каустики (острые яркие линии узлов интерференции)
                let caustic = (1.0 - psi.abs()).powf(2.6);
                let shimmer_a = (0.64 + 0.36 * (0.5 + 0.5 * psi) + caustic * (0.34 + beat * 0.28)).clamp(0.35, 1.48);

                // Спектральная иридесценция вдоль волнового фронта
                let spec_t = (0.5 + 0.5 * psi).clamp(0.0, 1.0);
                let wave_rgb = if spec_t < 0.5 {
                    lerp_rgb(spec_neg, spec_mid, spec_t * 2.0)
                } else {
                    lerp_rgb(spec_mid, spec_pos, (spec_t - 0.5) * 2.0)
                };
                let outer_rgb = lerp_rgb(deep_neg, deep_pos, spec_t);
                let base_rgb = if r_frac < 0.48 {
                    lerp_rgb(core_rgb, wave_rgb, (r_frac / 0.48).clamp(0.0, 1.0))
                } else {
                    lerp_rgb(wave_rgb, outer_rgb, ((r_frac - 0.48) / 0.52).clamp(0.0, 1.0))
                };
                let lit_rgb = lerp_rgb(base_rgb, pal.accent_bright, (caustic * (0.28 + beat * 0.22)).clamp(0.0, 0.62));
                let alpha = (max_a * a_frac * shimmer_a).clamp(0.0, 218.0) as u8;
                ThemePalette::ca(lit_rgb, alpha)
            };

            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
    }

    for s in 0..SEGS {
        let next = (s + 1) % SEGS;
        mesh.add_triangle(0, (1 + s) as u32, (1 + next) as u32);
    }
    for ring in 0..(STOPS.len() - 1) {
        let r0 = 1 + ring * SEGS;
        let r1 = 1 + (ring + 1) * SEGS;
        for s in 0..SEGS {
            let next = (s + 1) % SEGS;
            let a0 = (r0 + s) as u32;
            let b0 = (r0 + next) as u32;
            let a1 = (r1 + s) as u32;
            let b1 = (r1 + next) as u32;
            mesh.add_triangle(a0, a1, b1);
            mesh.add_triangle(a0, b1, b0);
        }
    }
    egui::Shape::mesh(mesh)
}

/// Замкнутая светящаяся математическая нить-каустика (ленточный GPU-меш с мягкими краями и глубиной Z)
fn build_caustic_filament_ribbon(
    pts: &[(egui::Pos2, f32, Color32)],
    half_width: f32,
) -> egui::Shape {
    let n = pts.len();
    if n < 6 || half_width <= 0.3 {
        return egui::Shape::Noop;
    }
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(n * 3);
    mesh.indices.reserve(n * 12);

    for i in 0..n {
        let prev = pts[(i + n - 1) % n].0;
        let cur = pts[i].0;
        let next = pts[(i + 1) % n].0;
        let tang = next - prev;
        let len = tang.length();
        let norm = if len > 1e-4 {
            Vec2::new(-tang.y / len, tang.x / len)
        } else {
            Vec2::new(0.0, 1.0)
        };
        let hw = half_width * pts[i].1;
        let col = pts[i].2;

        mesh.vertices.push(egui::epaint::Vertex { pos: cur - norm * hw, uv: egui::epaint::WHITE_UV, color: Color32::TRANSPARENT });
        mesh.vertices.push(egui::epaint::Vertex { pos: cur, uv: egui::epaint::WHITE_UV, color: col });
        mesh.vertices.push(egui::epaint::Vertex { pos: cur + norm * hw, uv: egui::epaint::WHITE_UV, color: Color32::TRANSPARENT });
    }

    for i in 0..n {
        let nxt = (i + 1) % n;
        let i0 = (i * 3) as u32;
        let i1 = (nxt * 3) as u32;
        mesh.add_triangle(i0, i0 + 1, i1 + 1);
        mesh.add_triangle(i0, i1 + 1, i1);
        mesh.add_triangle(i0 + 1, i0 + 2, i1 + 2);
        mesh.add_triangle(i0 + 1, i1 + 2, i1 + 1);
    }
    egui::Shape::mesh(mesh)
}

/// 3D Торический узел (p=3, q=5) с эйлеровой прецессией, перспективной проекцией и глубинным затенением
#[allow(clippy::too_many_arguments)]
fn build_torus_knot_filament(
    center: egui::Pos2,
    radius: f32,
    col_front: (u8, u8, u8),
    col_back: (u8, u8, u8),
    peak_a: f32,
    phase: f32,
    beat: f32,
) -> egui::Shape {
    if peak_a < 1.5 || radius <= 8.0 {
        return egui::Shape::Noop;
    }
    const STEPS: usize = 132;
    let mut pts: Vec<(egui::Pos2, f32, Color32)> = Vec::with_capacity(STEPS);

    let ax = 0.62 * (phase * 0.31).sin() + 0.18 * beat;
    let ay = 0.58 * (phase * 0.25).cos();
    let az = phase * 0.14;
    let (sax, cax) = ax.sin_cos();
    let (say, cay) = ay.sin_cos();
    let (saz, caz) = az.sin_cos();

    let knot_r = radius * (0.76 + beat * 0.08);
    let tube_r = 0.31 + beat * 0.06;

    for i in 0..STEPS {
        let th = (i as f32 / STEPS as f32) * TAU;
        let q_ang = 5.0 * th + phase * 0.92;
        let p_ang = 3.0 * th;
        let r3 = 1.0 + tube_r * q_ang.cos();
        let x0 = r3 * p_ang.cos();
        let y0 = r3 * p_ang.sin();
        let z0 = tube_r * q_ang.sin();

        // Поворот вокруг Z -> X -> Y
        let xz = x0 * caz - y0 * saz;
        let yz = x0 * saz + y0 * caz;
        let y1 = yz * cax - z0 * sax;
        let z1 = yz * sax + z0 * cax;
        let x2 = xz * cay + z1 * say;
        let z2 = -xz * say + z1 * cay;

        let persp = 2.15 / (2.55 - z2 * 0.58);
        let pos = egui::pos2(center.x + x2 * knot_r * persp, center.y + y1 * knot_r * persp);
        let depth_t = ((z2 + 1.15) / 2.30).clamp(0.0, 1.0);
        let shimmer = 0.55 + 0.45 * (th * 5.0 - phase * 1.9).sin().abs();
        let a = (peak_a * (0.28 + 0.72 * depth_t) * shimmer).clamp(0.0, 138.0) as u8;
        let rgb = lerp_rgb(col_back, col_front, depth_t);
        pts.push((pos, 0.65 + 0.60 * depth_t, ThemePalette::ca(rgb, a)));
    }

    build_caustic_filament_ribbon(&pts, (radius * 0.036).clamp(3.0, 13.0))
}

/// Эпитрохоидная световая каустика (гармоническая спирограмма 5-го порядка)
#[allow(clippy::too_many_arguments)]
fn build_epitrochoid_filament(
    center: egui::Pos2,
    radius: f32,
    col_a: (u8, u8, u8),
    col_b: (u8, u8, u8),
    peak_a: f32,
    phase: f32,
    beat: f32,
) -> egui::Shape {
    if peak_a < 1.5 || radius <= 8.0 {
        return egui::Shape::Noop;
    }
    const STEPS: usize = 108;
    let mut pts: Vec<(egui::Pos2, f32, Color32)> = Vec::with_capacity(STEPS);

    let r_base = radius * (0.64 + beat * 0.075);
    let rho = 0.24 + 0.07 * (phase * 0.65).sin() + beat * 0.05;
    let rot = -phase * 0.28;

    for i in 0..STEPS {
        let th = (i as f32 / STEPS as f32) * TAU;
        let a1 = th + rot;
        let a2 = 5.0 * th - phase * 1.35;
        let x = (1.0 - rho) * a1.cos() + rho * a2.cos();
        let y = (1.0 - rho) * a1.sin() + rho * a2.sin();
        let pos = egui::pos2(center.x + x * r_base, center.y + y * r_base);

        let wave = 0.5 + 0.5 * (th * 4.0 + phase * 1.4).cos();
        let rgb = lerp_rgb(col_a, col_b, wave);
        let a = (peak_a * (0.42 + 0.58 * wave)).clamp(0.0, 128.0) as u8;
        pts.push((pos, 0.72 + 0.45 * wave, ThemePalette::ca(rgb, a)));
    }

    build_caustic_filament_ribbon(&pts, (radius * 0.030).clamp(2.6, 11.0))
}


/// Туманность v2: спокойная, вязкая и «странная» эфирная волна с нечётными гармониками и плавающим сдвигом спектра
#[allow(clippy::too_many_arguments)]
fn build_nebula_v2_layer(
    center: egui::Pos2,
    radius: f32,
    inner_rgb: (u8, u8, u8),
    mid_a_rgb: (u8, u8, u8),
    mid_b_rgb: (u8, u8, u8),
    outer_rgb: (u8, u8, u8),
    max_a: f32,
    phase: f32,
    sub: f32,
    seed: f32,
    twist_dir: f32,
    segs: usize,
) -> egui::Shape {
    if max_a < 0.8 || radius <= 3.0 {
        return egui::Shape::Noop;
    }
    const STOPS_V2: [(f32, f32); 10] = [
        (0.10, 0.96),
        (0.22, 0.92),
        (0.35, 0.80),
        (0.47, 0.64),
        (0.58, 0.46),
        (0.69, 0.30),
        (0.79, 0.17),
        (0.88, 0.08),
        (0.95, 0.022),
        (1.00, 0.000),
    ];

    let segs = segs.clamp(8, 72);
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(1 + STOPS_V2.len() * segs);
    mesh.indices.reserve((segs + (STOPS_V2.len() - 1) * segs * 2) * 3);

    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: ThemePalette::ca(inner_rgb, max_a.clamp(0.0, 210.0) as u8),
    });

    let breathe = sub.clamp(0.0, 1.5);
    let a1 = 0.085 + breathe * 0.055;
    let a2 = 0.095 + breathe * 0.048;
    let a3 = 0.052 + breathe * 0.036;
    let a5 = 0.026 + breathe * 0.020;

    let lut = unit_circle_lut(segs);
    let segs = lut.len();
    let p1 = phase * 0.41 + seed;
    let p2 = -phase * 0.618 + seed * 1.37;
    let p3 = phase * 0.295 - seed * 2.11;
    let p5 = -phase * 0.471 + seed * 0.73;
    let swirl_base = 0.48 + breathe * 0.28 + 0.14 * (phase * 0.33 + seed).sin();
    let mut ang_base = [(0.0_f32, 0.0_f32, (0u8, 0u8, 0u8), 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32); 72];
    for (s, &(ang, cs, sn)) in lut.iter().enumerate() {
        let col_w = 0.5
            + 0.34 * (ang + phase * 0.38 * twist_dir + seed).sin()
            + 0.16 * (ang * 2.0 - phase * 0.618 + seed * 1.7).cos();
        let (s1, c1) = (ang + p1).sin_cos();
        let (s2, c2) = (ang * 2.0 + p2).sin_cos();
        let (s3, c3) = (ang * 3.0 + p3).sin_cos();
        let (s5, c5) = (ang * 5.0 + p5).sin_cos();
        let (sr, cr) = (ang * 2.0 * twist_dir + seed).sin_cos();
        ang_base[s] = (cs, sn, lerp_rgb(mid_a_rgb, mid_b_rgb, col_w.clamp(0.0, 1.0)), s1, c1, s2, c2, s3, c3, s5, c5, sr, cr);
    }

    for &(r_frac, a_frac) in &STOPS_V2 {
        let base_r = radius * r_frac;
        let warp_k = 0.25 + 0.75 * r_frac.powf(1.15);
        let swirl = twist_dir * r_frac * swirl_base;
        let (st1, ct1) = swirl.sin_cos();
        let (st2, ct2) = (swirl * 2.0).sin_cos();
        let (st3, ct3) = (swirl * 3.0).sin_cos();
        let (st5, ct5) = (swirl * 5.0).sin_cos();
        let (s_rip, c_rip) = (r_frac * 6.8 - phase * 0.92 + swirl * 2.0 * twist_dir).sin_cos();

        for s in 0..segs {
            let (cs, sn, mid_rgb, s1, c1, s2, c2, s3, c3, s5, c5, sr, cr) = ang_base[s];
            let w1 = (s1 * ct1 + c1 * st1) * a1;
            let w2 = (c2 * ct2 - s2 * st2) * a2;
            let w3 = (s3 * ct3 + c3 * st3) * a3;
            let w5 = (c5 * ct5 - s5 * st5) * a5;
            let ripple = 0.84 + 0.16 * (sr * c_rip + cr * s_rip);
            let rad = base_r * (1.0 + (w1 + w2 + w3 + w5) * warp_k);
            let pos = egui::pos2(center.x + cs * rad, center.y + sn * rad);

            let col = if a_frac <= 0.0005 {
                Color32::TRANSPARENT
            } else {
                let rgb = if r_frac < 0.44 {
                    lerp_rgb(inner_rgb, mid_rgb, (r_frac / 0.44).clamp(0.0, 1.0))
                } else {
                    lerp_rgb(mid_rgb, outer_rgb, ((r_frac - 0.44) / 0.56).clamp(0.0, 1.0))
                };
                let alpha = (max_a * a_frac * ripple).clamp(0.0, 212.0) as u8;
                ThemePalette::ca(rgb, alpha)
            };

            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
    }

    for s in 0..segs {
        let next = (s + 1) % segs;
        mesh.add_triangle(0, (1 + s) as u32, (1 + next) as u32);
    }
    for ring in 0..(STOPS_V2.len() - 1) {
        let r0 = 1 + ring * segs;
        let r1 = 1 + (ring + 1) * segs;
        for s in 0..segs {
            let next = (s + 1) % segs;
            let a0 = (r0 + s) as u32;
            let b0 = (r0 + next) as u32;
            let a1 = (r1 + s) as u32;
            let b1 = (r1 + next) as u32;
            mesh.add_triangle(a0, a1, b1);
            mesh.add_triangle(a0, b1, b0);
        }
    }
    egui::Shape::mesh(mesh)
}

/// Строит свет за обложкой в выбранном стиле:
/// 7 = Туманность v2 (спокойная, гипнотическая и «странная» туманность с вязкой реакцией на саб-бас)
/// 0 = Мягкий Glow (объёмный двухтоновый GPU-свет с лёгким дрейфом ауры)
/// 2 = Орбита (мягкий GPU-свет + тонкие пульсирующие кольца)
/// 3 (и legacy 1) = Туманность (живое перетекающее облако с шёлковыми переливами, лучами и сдвигом оттенка под бит)
/// 4 = Пятно (ползучее органическое метабол-пятно с вытянутыми каплями и глянцевым бликом)
/// 5 = Сингулярность (суперформула Гелиса + каустики стоячих волн Хладни + 3D торический узел (3,5) + эпитрохоида)
pub fn build_stage_glow_shape(
    center: egui::Pos2,
    radius: f32,
    pal: ThemePalette,
    intensity: f32,
    beat: f32,
    time_sec: f32,
    hue_shift_deg: f32,
) -> egui::Shape {
    if intensity <= 0.01 || radius <= 2.0 {
        return egui::Shape::Noop;
    }
    let k = intensity.clamp(0.0, 2.2);
    let scaled_r = (radius * pal.stage_glow_scale.clamp(0.50, 1.90)).max(24.0);

    match pal.stage_glow_style {
        // 7: Туманность v2 (спокойная, глубокая, вязкая и «странная» реакция на саб-бас)
        7 => {
            let phase = time_sec;
            let sub = beat.clamp(0.0, 1.6);

            let slow_hue = hue_shift_deg + (phase * 0.21).sin() * 14.0 + (phase * 0.13 + 1.4).cos() * 8.0;
            let ether_main = shift_hue_rgb(pal.accent_neon, slow_hue, 0.04 + sub * 0.04, 0.01);
            let ether_cool = shift_hue_rgb(pal.accent_neon, slow_hue + 38.0, 0.08, -0.02);
            let ether_warm = shift_hue_rgb(pal.accent_neon, slow_hue - 32.0, 0.06, -0.03);
            let deep_abyss = shift_hue_rgb(pal.accent_deep, slow_hue - 18.0, 0.05, -0.05);
            let deep_other = shift_hue_rgb(pal.accent_deep, slow_hue + 28.0, 0.06, -0.04);
            let pale_core = lerp_rgb(ether_main, pal.accent_bright, (0.18 + sub * 0.22).clamp(0.0, 0.50));
            let veil_a = lerp_rgb(ether_cool, pal.accent_bright, 0.34);
            let veil_b = lerp_rgb(ether_warm, pal.accent_bright, 0.28);

            let drift_r = scaled_r * (0.095 + sub * 0.055);
            let orbit_a = Vec2::new((phase * 0.27).sin() * drift_r, (phase * 0.43 + 0.6).cos() * drift_r * 0.82);
            let orbit_b = Vec2::new((phase * 0.31 + 2.4).cos() * drift_r * 1.08, (phase * 0.23 + 1.9).sin() * drift_r * 0.90);
            let shadow_drift = Vec2::new((phase * 0.19 + 4.1).sin() * scaled_r * 0.15, (phase * 0.29 + 0.9).cos() * scaled_r * 0.12);

            let abyss_veil = build_nebula_v2_layer(
                center + orbit_a * 0.55,
                scaled_r * (1.36 + sub * 0.12),
                ether_main,
                deep_abyss,
                deep_other,
                pal.bg_main,
                (48.0 * k).clamp(0.0, 96.0),
                phase * 0.72,
                sub,
                0.7,
                -1.0,
                56,
            );
            let phantom_a = build_nebula_v2_layer(
                center + orbit_a,
                scaled_r * (1.02 + sub * 0.10),
                pale_core,
                ether_cool,
                ether_main,
                deep_other,
                (76.0 * k).clamp(0.0, 146.0),
                phase * 0.92,
                sub,
                1.9,
                1.0,
                64,
            );
            let phantom_b = build_nebula_v2_layer(
                center + orbit_b,
                scaled_r * (0.94 + sub * 0.09),
                ether_warm,
                ether_main,
                ether_warm,
                deep_abyss,
                (62.0 * k).clamp(0.0, 124.0),
                -phase * 0.81,
                sub,
                3.4,
                -1.0,
                60,
            );
            let dark_pocket = build_smooth_radial_mesh(
                center + shadow_drift,
                scaled_r * (0.46 + sub * 0.06),
                pal.bg_main,
                deep_abyss,
                pal.bg_main,
                (44.0 * k.min(1.3)).clamp(0.0, 68.0),
                false,
            );
            let silk_1 = build_nebula_ribbon_mesh(
                center + orbit_a * 0.35,
                scaled_r * (0.62 + sub * 0.08),
                scaled_r * (0.16 + sub * 0.03),
                veil_a,
                ether_cool,
                ((22.0 + sub * 32.0) * k).clamp(0.0, 86.0),
                phase * 0.54,
                sub * 0.55,
                2.0,
                3.0,
                1.1,
            );
            let silk_2 = build_nebula_ribbon_mesh(
                center + orbit_b * 0.35,
                scaled_r * (0.78 + sub * 0.095),
                scaled_r * (0.13 + sub * 0.025),
                veil_b,
                ether_warm,
                ((16.0 + sub * 24.0) * k).clamp(0.0, 68.0),
                -phase * 0.46,
                sub * 0.48,
                3.0,
                5.0,
                2.8,
            );

            egui::Shape::Vec(vec![abyss_veil, phantom_a, phantom_b, dark_pocket, silk_1, silk_2])
        }
        // 4: Пятно (ползучее жидкое метабол-пятно, перетекающее за обложкой)
        4 => {
            let phase = time_sec;
            let b = beat.clamp(0.0, 1.8);
            let center_hue = hue_shift_deg + (phase * 0.30).sin() * 7.0;
            let main_rgb = shift_hue_rgb(pal.accent_neon, center_hue, b * 0.05, b * 0.03);
            let lobe_a_rgb = shift_hue_rgb(pal.accent_neon, center_hue - 18.0, 0.06, 0.02);
            let lobe_b_rgb = shift_hue_rgb(pal.accent_neon, center_hue + 20.0, 0.06, 0.02);
            let deep_rgb = shift_hue_rgb(pal.accent_deep, center_hue - 10.0, 0.04, 0.0);
            let core_rgb = lerp_rgb(main_rgb, pal.accent_bright, (0.26 + b * 0.24).clamp(0.0, 0.62));
            let gloss_rgb = lerp_rgb(lobe_b_rgb, pal.accent_bright, 0.56);

            // Траектории 3 ползучих «ложноножек» (медленный органический Лиссажу-дрейф + всплеск на басу)
            let reach = scaled_r * (0.29 + b * 0.11);
            let p1 = Vec2::new((phase * 0.43).sin() * reach, (phase * 0.31 + 0.7).cos() * reach * 0.92);
            let v1 = Vec2::new((phase * 0.43).cos() * 0.43, -(phase * 0.31 + 0.7).sin() * 0.31);

            let p2 = Vec2::new((phase * 0.37 + 2.2).cos() * reach * 1.05, (phase * 0.49 + 1.4).sin() * reach * 0.88);
            let v2 = Vec2::new(-(phase * 0.37 + 2.2).sin() * 0.37, (phase * 0.49 + 1.4).cos() * 0.49);

            let p3 = Vec2::new((phase * 0.29 + 4.3).sin() * reach * 0.96, (phase * 0.41 + 3.1).cos() * reach * 1.04);
            let v3 = Vec2::new((phase * 0.29 + 4.3).cos() * 0.29, -(phase * 0.41 + 3.1).sin() * 0.41);

            let under_wash = build_creeping_lobe_mesh(
                center + (p1 + p2) * 0.22,
                scaled_r * (1.20 + b * 0.08),
                v1 + v2,
                0.18 + b * 0.08,
                main_rgb,
                deep_rgb,
                pal.accent_deep,
                (44.0 * k).clamp(0.0, 92.0),
                phase * 0.65,
                b,
                0.3,
                48,
            );
            let main_stain = build_creeping_lobe_mesh(
                center + p3 * 0.18,
                scaled_r * (0.92 + b * 0.09),
                v3,
                0.22 + b * 0.11,
                core_rgb,
                main_rgb,
                deep_rgb,
                (86.0 * k).clamp(0.0, 168.0),
                phase * 0.85,
                b,
                1.2,
                56,
            );
            let lobe_1 = build_creeping_lobe_mesh(
                center + p1,
                scaled_r * (0.64 + b * 0.095),
                v1,
                0.38 + b * 0.16,
                lobe_a_rgb,
                main_rgb,
                deep_rgb,
                (68.0 * k).clamp(0.0, 138.0),
                phase * 1.05,
                b,
                2.4,
                44,
            );
            let lobe_2 = build_creeping_lobe_mesh(
                center + p2,
                scaled_r * (0.58 + b * 0.09),
                v2,
                0.42 + b * 0.16,
                lobe_b_rgb,
                main_rgb,
                deep_rgb,
                (62.0 * k).clamp(0.0, 130.0),
                -phase * 0.92,
                b,
                3.7,
                44,
            );
            let lobe_3 = build_creeping_lobe_mesh(
                center + p3,
                scaled_r * (0.52 + b * 0.08),
                v3,
                0.34 + b * 0.14,
                gloss_rgb,
                lobe_a_rgb,
                main_rgb,
                (42.0 * k).clamp(0.0, 98.0),
                phase * 1.15,
                b,
                5.1,
                40,
            );

            egui::Shape::Vec(vec![under_wash, main_stain, lobe_1, lobe_2, lobe_3])
        }
        // 5: Сингулярность (суперформула Гелиса + стоячие каустики Хладни + 3D торический узел (3,5) + эпитрохоида)
        5 => {
            let phase = time_sec;
            let b = beat.clamp(0.0, 1.8);
            let center_hue = hue_shift_deg + (phase * 0.42).sin() * 10.0;

            let spec_a = shift_hue_rgb(pal.accent_neon, center_hue - 26.0, 0.08, 0.04);
            let spec_b = shift_hue_rgb(pal.accent_neon, center_hue + 28.0, 0.08, 0.04);
            let silk_front = lerp_rgb(spec_b, pal.accent_bright, (0.48 + b * 0.25).clamp(0.0, 0.85));
            let silk_back = shift_hue_rgb(pal.accent_deep, center_hue - 18.0, 0.06, 0.06);
            let epi_a = lerp_rgb(spec_a, pal.accent_bright, 0.42);
            let epi_b = lerp_rgb(spec_b, pal.accent_bright, 0.36);

            // 1. Внешнее глубокое вихревое гало
            let outer_halo = build_smooth_radial_mesh(
                center,
                scaled_r * (1.30 + b * 0.09),
                shift_hue_rgb(pal.accent_neon, center_hue, 0.03, 0.0),
                pal.accent_deep,
                pal.accent_deep,
                (40.0 * k).clamp(0.0, 86.0),
                false,
            );

            // 2. Главная квантовая плазма: суперформула Гелиса + каустики Хладни + curl-вихрь
            let field = build_singularity_field_mesh(
                center,
                scaled_r,
                pal,
                center_hue,
                (94.0 * k).clamp(0.0, 178.0),
                phase,
                b,
            );

            // 3. 3D Торический узел (3, 5) с прецессией и глубинным светом
            let knot = build_torus_knot_filament(
                center,
                scaled_r,
                silk_front,
                silk_back,
                ((42.0 + b * 54.0) * k).clamp(0.0, 134.0),
                phase,
                b,
            );

            // 4. Внутренняя эпитрохоидная световая каустика 5-го порядка
            let epi = build_epitrochoid_filament(
                center,
                scaled_r,
                epi_a,
                epi_b,
                ((34.0 + b * 46.0) * k).clamp(0.0, 118.0),
                phase,
                b,
            );

            // 5. Тонкое релятивистское фотонное кольцо на границе суперформулы
            const RING_SEGS: usize = 72;
            let mut ring_pts: Vec<(egui::Pos2, f32, Color32)> = Vec::with_capacity(RING_SEGS);
            let ring_base = scaled_r * (0.56 + b * 0.055);
            let ring_peak = ((28.0 + b * 44.0) * k).clamp(0.0, 112.0);
            for s in 0..RING_SEGS {
                let ang = (s as f32 / RING_SEGS as f32) * TAU;
                let sf = superformula_morph(ang + phase * 0.25, phase, b);
                let rr = ring_base * (0.86 + 0.14 * sf);
                let pos = egui::pos2(center.x + ang.cos() * rr, center.y + ang.sin() * rr);
                let node = 0.45 + 0.55 * (ang * 6.0 - phase * 2.2).cos().abs();
                let rgb = lerp_rgb(epi_a, pal.accent_bright, node * 0.55);
                ring_pts.push((pos, 0.75 + 0.45 * node, ThemePalette::ca(rgb, (ring_peak * node) as u8)));
            }
            let photon_ring = build_caustic_filament_ribbon(&ring_pts, (scaled_r * 0.022).clamp(2.2, 8.0));

            egui::Shape::Vec(vec![outer_halo, field, knot, epi, photon_ring])
        }
        // 2: Орбита (бархатный GPU-свет + 3 тонких световых кольца)
        2 => {
            let core_rgb = lerp_rgb(pal.accent_neon, pal.accent_bright, 0.25);
            let outer_rgb = lerp_rgb(pal.accent_neon, pal.accent_deep, 0.45);
            let max_a = (78.0 * k).clamp(0.0, 150.0);
            let mut shapes = Vec::with_capacity(5);
            shapes.push(build_smooth_radial_mesh(
                center,
                scaled_r * (1.02 + beat * 0.05),
                core_rgb,
                pal.accent_neon,
                outer_rgb,
                max_a,
                true,
            ));
            for (idx, &(rf, base_a)) in [(0.56_f32, 34.0_f32), (0.74, 21.0), (0.91, 11.0)].iter().enumerate() {
                let breathe = 1.0 + beat * (0.045 + idx as f32 * 0.018);
                let a = (base_a * k * (0.8 + beat * 0.55)).clamp(0.0, 96.0) as u8;
                if a > 1 {
                    let ring_rgb = if idx == 0 { core_rgb } else { pal.accent_neon };
                    shapes.push(egui::Shape::circle_stroke(
                        center,
                        scaled_r * rf * breathe,
                        egui::Stroke::new(1.15_f32, ThemePalette::ca(ring_rgb, a)),
                    ));
                }
            }
            egui::Shape::Vec(shapes)
        }
        // 3 (и legacy 1): Туманность (органическое облако в стиле «Моей волны» с реакцией на бит и переливом близких оттенков)
        1 | 3 => {
            const STOPS_HALO: [(f32, f32); 7] = [
                (0.14, 0.92),
                (0.32, 0.72),
                (0.50, 0.46),
                (0.66, 0.25),
                (0.80, 0.11),
                (0.92, 0.03),
                (1.00, 0.00),
            ];
            const STOPS_BODY: [(f32, f32); 9] = [
                (0.14, 1.00),
                (0.28, 0.94),
                (0.41, 0.80),
                (0.53, 0.60),
                (0.65, 0.39),
                (0.76, 0.21),
                (0.86, 0.095),
                (0.94, 0.028),
                (1.00, 0.00),
            ];

            let phase = time_sec;
            let b_clamped = beat.clamp(0.0, 1.8);
            // Базовый сдвиг оттенка + мягкое дыхание по времени, чтобы цвет слегка «играл» в близких тонах
            let center_hue = hue_shift_deg + (phase * 0.35).sin() * 6.0;
            let main_rgb = shift_hue_rgb(pal.accent_neon, center_hue, b_clamped * 0.04, b_clamped * 0.03);
            let shade_a = shift_hue_rgb(pal.accent_neon, center_hue - 16.0, 0.05, 0.02);
            let shade_b = shift_hue_rgb(pal.accent_neon, center_hue + 18.0, 0.04, 0.02);
            let deep_a = shift_hue_rgb(pal.accent_deep, center_hue - 14.0, 0.04, 0.0);
            let deep_b = shift_hue_rgb(pal.accent_deep, center_hue + 16.0, 0.04, 0.0);
            let core_rgb = lerp_rgb(main_rgb, pal.accent_bright, (0.24 + b_clamped * 0.22).clamp(0.0, 0.62));
            let silk_a = lerp_rgb(shade_b, pal.accent_bright, 0.42);
            let silk_b = lerp_rgb(shade_a, pal.accent_bright, 0.36);

            let drift = Vec2::new(
                (phase * 0.48).sin() * scaled_r * 0.045,
                (phase * 0.37).cos() * scaled_r * 0.038,
            );

            // 1. Широкая глубокая дымка
            let wide_halo = build_nebula_blob_mesh(
                center + drift,
                scaled_r * (1.28 + b_clamped * 0.09),
                main_rgb,
                deep_a,
                deep_b,
                pal.accent_deep,
                (46.0 * k).clamp(0.0, 96.0),
                phase * 0.72,
                b_clamped,
                -0.18,
                0.85,
                0.4,
                48,
                &STOPS_HALO,
            );

            // 2. Мягкие лучи света позади облака
            let rays = build_nebula_rays_mesh(
                center,
                scaled_r,
                silk_a,
                silk_b,
                ((26.0 + b_clamped * 32.0) * k).clamp(0.0, 82.0),
                phase,
                b_clamped,
            );

            // 3. Основное перетекающее облако
            let main_body = build_nebula_blob_mesh(
                center,
                scaled_r * (1.03 + b_clamped * 0.11),
                core_rgb,
                shade_a,
                shade_b,
                deep_b,
                (90.0 * k).clamp(0.0, 172.0),
                phase,
                b_clamped,
                0.24 + b_clamped * 0.14,
                1.05,
                1.7,
                64,
                &STOPS_BODY,
            );

            // 4. Две встречно плывущие шёлковые световые складки (как переливы внутри «Моей волны»)
            let ribbon_1 = build_nebula_ribbon_mesh(
                center + drift * 0.35,
                scaled_r * (0.55 + b_clamped * 0.06),
                scaled_r * (0.14 + b_clamped * 0.025),
                silk_a,
                main_rgb,
                ((34.0 + b_clamped * 42.0) * k).clamp(0.0, 118.0),
                phase * 0.95,
                b_clamped,
                3.0,
                2.0,
                0.8,
            );
            let ribbon_2 = build_nebula_ribbon_mesh(
                center - drift * 0.35,
                scaled_r * (0.69 + b_clamped * 0.075),
                scaled_r * (0.12 + b_clamped * 0.02),
                silk_b,
                shade_b,
                ((24.0 + b_clamped * 32.0) * k).clamp(0.0, 92.0),
                -phase * 0.80,
                b_clamped,
                4.0,
                2.0,
                2.5,
            );

            egui::Shape::Vec(vec![wide_halo, rays, main_body, ribbon_1, ribbon_2])
        }
        // 0: Мягкий Glow (объёмная двухтоновая подсветка сцены)
        _ => {
            let core_rgb = lerp_rgb(pal.accent_neon, pal.accent_bright, 0.30);
            let outer_rgb = lerp_rgb(pal.accent_neon, pal.accent_deep, 0.42);
            let drift_x = (time_sec * 0.55).sin() * (scaled_r * 0.045);
            let drift_y = (time_sec * 0.41).cos() * (scaled_r * 0.035);

            // Широкая глубокая подложка (добавляет объём и мягкое заполнение сцены)
            let wide_wash = build_smooth_radial_mesh(
                egui::pos2(center.x + drift_x, center.y + drift_y),
                scaled_r * (1.22 + beat * 0.07),
                pal.accent_neon,
                outer_rgb,
                pal.accent_deep,
                (44.0 * k).clamp(0.0, 95.0),
                false,
            );
            // Основной сочный свет, пикующий прямо у краёв обложки
            let main_bloom = build_smooth_radial_mesh(
                center,
                scaled_r * (0.98 + beat * 0.06),
                core_rgb,
                pal.accent_neon,
                outer_rgb,
                (92.0 * k).clamp(0.0, 172.0),
                true,
            );
            egui::Shape::Vec(vec![wide_wash, main_bloom])
        }
    }
}

/// Плавное радиальное свечение на базе GPU-меша (без ступенек и «мишеней»)
pub fn paint_radial_glow(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    rgb: (u8, u8, u8),
    intensity: f32,
) {
    let shape = build_radial_glow_shape(center, radius, rgb, intensity);
    if !matches!(shape, egui::Shape::Noop) {
        painter.add(shape);
    }
}

/// Строит плавное внешнее свечение строго по контуру скруглённого прямоугольника (GPU-меш, без ступенек)
fn build_rounded_bloom_mesh(
    rect: egui::Rect,
    rounding: Rounding,
    rgb: (u8, u8, u8),
    spread: f32,
    max_a: f32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let max_r = (rect.width().min(rect.height()) * 0.5).max(0.0);
    let r_nw = rounding.nw.min(max_r);
    let r_ne = rounding.ne.min(max_r);
    let r_se = rounding.se.min(max_r);
    let r_sw = rounding.sw.min(max_r);

    // Предвычисленные единичные нормали 4 скруглённых углов (0 вызовов sin_cos в горячем цикле теней и свечений)
    const ARC_STEPS: usize = 6;
    static CORNER_DIRS: std::sync::OnceLock<[[Vec2; ARC_STEPS + 1]; 4]> = std::sync::OnceLock::new();
    let dirs_lut = CORNER_DIRS.get_or_init(|| {
        let ranges = [
            (-std::f32::consts::FRAC_PI_2, 0.0_f32),
            (0.0_f32, std::f32::consts::FRAC_PI_2),
            (std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
            (std::f32::consts::PI, 1.5 * std::f32::consts::PI),
        ];
        let mut out = [[Vec2::ZERO; ARC_STEPS + 1]; 4];
        for (ci, &(a0, a1)) in ranges.iter().enumerate() {
            for i in 0..=ARC_STEPS {
                let ang = a0 + (a1 - a0) * (i as f32 / ARC_STEPS as f32);
                let (sn, cs) = ang.sin_cos();
                out[ci][i] = Vec2::new(cs, sn);
            }
        }
        out
    });

    let corners = [
        (egui::pos2(rect.right() - r_ne, rect.top() + r_ne), r_ne),
        (egui::pos2(rect.right() - r_se, rect.bottom() - r_se), r_se),
        (egui::pos2(rect.left() + r_sw, rect.bottom() - r_sw), r_sw),
        (egui::pos2(rect.left() + r_nw, rect.top() + r_nw), r_nw),
    ];

    let mut base_pts = [(egui::Pos2::ZERO, Vec2::ZERO); 4 * (ARC_STEPS + 1)];
    let mut bp_i = 0usize;
    for (ci, &(c, rad)) in corners.iter().enumerate() {
        for &dir in &dirs_lut[ci] {
            base_pts[bp_i] = (c + dir * rad, dir);
            bp_i += 1;
        }
    }

    let n = base_pts.len();
    const RINGS: [(f32, f32); 5] = [
        (-1.0, 1.00),
        (0.18, 0.66),
        (0.42, 0.30),
        (0.70, 0.09),
        (1.00, 0.00),
    ];

    mesh.vertices.reserve(RINGS.len() * n);
    mesh.indices.reserve((RINGS.len() - 1) * n * 6);

    for &(dist_frac, a_frac) in &RINGS {
        let dist = if dist_frac < 0.0 { -1.0 } else { spread * dist_frac };
        let col = if a_frac <= 0.001 {
            Color32::TRANSPARENT
        } else {
            ThemePalette::ca(rgb, (max_a * a_frac) as u8)
        };
        for &(pt, dir) in &base_pts {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pt + dir * dist,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
    }

    for ring in 0..(RINGS.len() - 1) {
        let r0 = ring * n;
        let r1 = (ring + 1) * n;
        for i in 0..n {
            let next = (i + 1) % n;
            let a0 = (r0 + i) as u32;
            let b0 = (r0 + next) as u32;
            let a1 = (r1 + i) as u32;
            let b1 = (r1 + next) as u32;
            mesh.add_triangle(a0, a1, b1);
            mesh.add_triangle(a0, b1, b0);
        }
    }
    mesh
}

/// Бесшовное свечение вокруг обложки и кнопок (GPU-градиент без резких ступенек)
pub fn paint_neon_glow(
    painter: &egui::Painter,
    rect: egui::Rect,
    rounding: Rounding,
    rgb: (u8, u8, u8),
    intensity: f32,
) {
    if intensity <= 0.015 {
        return;
    }
    let k = intensity.clamp(0.0, 2.2);
    let spread = (24.0 + 18.0 * k).min(52.0);
    let max_a = (62.0 * k).clamp(0.0, 130.0);
    let mesh = build_rounded_bloom_mesh(rect, rounding, rgb, spread, max_a);
    painter.add(egui::Shape::mesh(mesh));
}

/// Мягкая тень глубины под карточками и обложками (GPU-градиент)
pub fn paint_soft_shadow(
    painter: &egui::Painter,
    rect: egui::Rect,
    rounding: Rounding,
    strength: f32,
) {
    if strength <= 0.01 {
        return;
    }
    let k = strength.clamp(0.0, 1.5);
    let shifted = rect.translate(Vec2::new(0.0, 7.0));
    let mesh = build_rounded_bloom_mesh(shifted, rounding, (0, 0, 0), 22.0 * k, 88.0 * k);
    painter.add(egui::Shape::mesh(mesh));
}

pub fn paint_scroll_fades(painter: &egui::Painter, rect: egui::Rect, bg: (u8, u8, u8), h: f32) {
    let glass = active_palette().glass_alpha.clamp(0.2, 1.0);
    let solid = ThemePalette::ca(bg, (235.0 * glass) as u8);
    let clear = Color32::TRANSPARENT;

    // Верхний плавный градиент
    let mut top_m = egui::Mesh::default();
    let t0 = rect.left_top();
    let t1 = rect.right_top();
    let t2 = egui::pos2(rect.right(), rect.top() + h);
    let t3 = egui::pos2(rect.left(), rect.top() + h);
    for (pos, color) in [(t0, solid), (t1, solid), (t2, clear), (t3, clear)] {
        top_m.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color });
    }
    top_m.add_triangle(0, 1, 2);
    top_m.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(top_m));

    // Нижний плавный градиент
    let mut bot_m = egui::Mesh::default();
    let b0 = egui::pos2(rect.left(), rect.bottom() - h);
    let b1 = egui::pos2(rect.right(), rect.bottom() - h);
    let b2 = rect.right_bottom();
    let b3 = rect.left_bottom();
    for (pos, color) in [(b0, clear), (b1, clear), (b2, solid), (b3, solid)] {
        bot_m.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color });
    }
    bot_m.add_triangle(0, 1, 2);
    bot_m.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(bot_m));
}
/// Обладает сложной многослойной оптикой для экрана приветствия (OOBE):
/// глубокий полуночный градиент + два асимметричных органических облака (Nebula v2) с разведёнными оттенками
/// (убирает эффект «плоского жёлтого пятна», превращая даже яркий жёлтый в благородное шампань-золото + индиго)
/// + две шёлковые световые ленты + тонкая атмосферная пыль и виньетка.
pub fn paint_oobe_luxury_backdrop(
    painter: &egui::Painter,
    rect: egui::Rect,
    raw_accent: (u8, u8, u8),
    t_sec: f32,
) {
    let pal = active_palette();
    let base_void = pal.bg_void;

    // 1. Гармонизация цвета: не даём ядовито-жёлтому/кислотному превратиться в «пятно»
    let is_warm_yellow = raw_accent.0 > 195 && raw_accent.1 > 155 && raw_accent.2 < 80;
    let refined_primary = if is_warm_yellow {
        // Благородное шампань-золото с лёгкой примесью тёплого янтаря
        lerp_rgb(shift_hue_rgb(raw_accent, -14.0, -0.22, -0.10), (225, 178, 128), 0.32)
    } else {
        shift_hue_rgb(raw_accent, 0.0, -0.10, -0.05)
    };
    let cool_counter = if is_warm_yellow {
        // Глубокий полуночный индиго-сапфир в противовес золоту — классическая премиум-пара
        (78, 96, 212)
    } else {
        lerp_rgb(shift_hue_rgb(raw_accent, 52.0, -0.08, -0.10), (88, 76, 198), 0.38)
    };
    let warm_veil = shift_hue_rgb(refined_primary, -26.0, -0.06, -0.08);
    let deep_shadow = lerp_rgb(base_void, cool_counter, 0.22);
    let pearl_tint = lerp_rgb(refined_primary, (242, 240, 255), 0.42);

    // 2. Базовый вертикальный полуночный градиент (бархат сверху и снизу, еле заметная глубина по центру)
    let mid_canvas = lerp_rgb(base_void, deep_shadow, 0.34);
    let mut bg_mesh = egui::Mesh::default();
    let y_mid = rect.top() + rect.height() * 0.44;
    let rows = [
        (rect.top(), ThemePalette::c(base_void)),
        (y_mid, ThemePalette::c(mid_canvas)),
        (rect.bottom(), ThemePalette::c(base_void)),
    ];
    for &(y, col) in &rows {
        bg_mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.left(), y), uv: egui::epaint::WHITE_UV, color: col });
        bg_mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.right(), y), uv: egui::epaint::WHITE_UV, color: col });
    }
    bg_mesh.add_triangle(0, 1, 3);
    bg_mesh.add_triangle(0, 3, 2);
    bg_mesh.add_triangle(2, 3, 5);
    bg_mesh.add_triangle(2, 5, 4);
    painter.add(egui::Shape::mesh(bg_mesh));

    let dim = rect.width().max(rect.height()).max(400.0);
    let phase = t_sec * 0.48;
    let breath = 0.08 * (t_sec * 0.55).sin();

    // 3. Асимметричная туманность #1 (верхний-левый сектор: тёплый акцент + мягкий перламутр)
    let c1 = egui::pos2(
        rect.left() + rect.width() * (0.24 + 0.06 * (t_sec * 0.22).sin()),
        rect.top() + rect.height() * (0.18 + 0.05 * (t_sec * 0.19 + 0.8).cos()),
    );
    let cloud_a = build_nebula_v2_layer(
        c1,
        dim * (0.50 + breath * 0.22),
        pearl_tint,
        refined_primary,
        warm_veil,
        base_void,
        36.0,
        phase * 0.72,
        0.16,
        1.1,
        1.0,
        52,
    );

    // 4. Асимметричная туманность #2 (нижний-правый сектор: прохладный индиго-противовес)
    let c2 = egui::pos2(
        rect.left() + rect.width() * (0.78 + 0.05 * (t_sec * 0.20 + 2.1).cos()),
        rect.top() + rect.height() * (0.84 + 0.05 * (t_sec * 0.17 + 1.3).sin()),
    );
    let cloud_b = build_nebula_v2_layer(
        c2,
        dim * (0.56 + breath * 0.18),
        cool_counter,
        lerp_rgb(cool_counter, refined_primary, 0.28),
        deep_shadow,
        base_void,
        42.0,
        -phase * 0.64,
        0.14,
        2.9,
        -1.0,
        52,
    );

    // 5. Едва заметная центральная студийная подсветка (даёт объём карточкам без «прожектора»)
    let soft_center = build_smooth_radial_mesh(
        egui::pos2(rect.center().x, rect.center().y - rect.height() * 0.04),
        dim * 0.44,
        lerp_rgb(refined_primary, cool_counter, 0.52),
        deep_shadow,
        base_void,
        18.0,
        false,
    );

    // 6. Две шёлковые световые вуали, лениво перетекающие в глубине сцены
    let silk_a = build_nebula_ribbon_mesh(
        egui::pos2(rect.center().x - rect.width() * 0.06, rect.center().y - rect.height() * 0.08),
        dim * 0.34,
        dim * 0.085,
        pearl_tint,
        refined_primary,
        16.0,
        phase * 0.46,
        0.10,
        2.0,
        3.0,
        0.7,
    );
    let silk_b = build_nebula_ribbon_mesh(
        egui::pos2(rect.center().x + rect.width() * 0.08, rect.center().y + rect.height() * 0.10),
        dim * 0.38,
        dim * 0.075,
        cool_counter,
        lerp_rgb(cool_counter, pearl_tint, 0.35),
        14.0,
        -phase * 0.40,
        0.08,
        3.0,
        5.0,
        2.4,
    );

    painter.add(egui::Shape::Vec(vec![cloud_a, cloud_b, soft_center, silk_a, silk_b]));

    // 7. Деликатные парящие частицы студийного света (14 микро-пылинок)
    for i in 0..14u32 {
        let fi = i as f32;
        let rx = ((fi * 0.618_034 + 0.13).fract() + 0.025 * (t_sec * (0.28 + (i % 4) as f32 * 0.06) + fi * 1.9).sin()).clamp(0.03, 0.97);
        let speed = 0.012 + (i % 5) as f32 * 0.0035;
        let ry = (1.0 - (fi * 0.381_966 + t_sec * speed).fract()).clamp(0.03, 0.97);
        let edge_vis = (rx.min(1.0 - rx) * 7.0).min(1.0) * (ry.min(1.0 - ry) * 6.0).min(1.0);
        let twinkle = 0.45 + 0.55 * (t_sec * (0.9 + (i % 3) as f32 * 0.35) + fi * 2.3).sin();
        let a = (edge_vis * twinkle * 34.0).clamp(0.0, 40.0) as u8;
        if a > 3 {
            let p = egui::pos2(rect.left() + rx * rect.width(), rect.top() + ry * rect.height());
            let r_dot = 1.0 + (i % 3) as f32 * 0.35;
            let col = if i % 3 == 0 {
                ThemePalette::ca(pearl_tint, a)
            } else {
                Color32::from_white_alpha(a)
            };
            painter.circle_filled(p, r_dot, col);
        }
    }

    // 8. Мягкая верхняя и нижняя виньетка (усиливает глубину и контраст текста)
    let vig_h = (rect.height() * 0.18).clamp(54.0, 140.0);
    let vig_dark = ThemePalette::ca(base_void, 145);
    let mut vig = egui::Mesh::default();
    for (y0, y1, c0, c1) in [
        (rect.top(), rect.top() + vig_h, vig_dark, Color32::TRANSPARENT),
        (rect.bottom() - vig_h, rect.bottom(), Color32::TRANSPARENT, vig_dark),
    ] {
        let b = vig.vertices.len() as u32;
        vig.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.left(), y0), uv: egui::epaint::WHITE_UV, color: c0 });
        vig.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.right(), y0), uv: egui::epaint::WHITE_UV, color: c0 });
        vig.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.right(), y1), uv: egui::epaint::WHITE_UV, color: c1 });
        vig.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.left(), y1), uv: egui::epaint::WHITE_UV, color: c1 });
        vig.add_triangle(b, b + 1, b + 2);
        vig.add_triangle(b, b + 2, b + 3);
    }
    painter.add(egui::Shape::mesh(vig));
}

/// Тонкий верхний стеклянный блик (1px specular edge) + мягкий внутренний угол для премиальных карточек OOBE
pub fn paint_oobe_glass_card(
    painter: &egui::Painter,
    rect: egui::Rect,
    rounding: Rounding,
    base_rgb: (u8, u8, u8),
    accent_rgb: (u8, u8, u8),
    accent_mix: f32,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.015 {
        return;
    }
    paint_soft_shadow(painter, rect, rounding, (0.52 + accent_mix * 0.25) * a);

    // Стеклянный корпус карточки
    let fill = ThemePalette::ca(base_rgb, (226.0 * a) as u8);
    painter.rect_filled(rect, rounding, fill);

    // Внутренний акцентный отблеск строится строго по скруглённому контуру карточки —
    // ни один пиксель не вылезает за скругление углов!
    if accent_mix > 0.02 {
        let inner = rect.shrink(0.75);
        let max_r = (inner.width().min(inner.height()) * 0.5).max(0.0);
        let r_nw = (rounding.nw - 0.75).clamp(0.0, max_r);
        let r_ne = (rounding.ne - 0.75).clamp(0.0, max_r);
        let r_se = (rounding.se - 0.75).clamp(0.0, max_r);
        let r_sw = (rounding.sw - 0.75).clamp(0.0, max_r);

        const ARC_STEPS: usize = 7;
        let corners = [
            (egui::pos2(inner.right() - r_ne, inner.top() + r_ne), r_ne, -std::f32::consts::FRAC_PI_2, 0.0_f32),
            (egui::pos2(inner.right() - r_se, inner.bottom() - r_se), r_se, 0.0_f32, std::f32::consts::FRAC_PI_2),
            (egui::pos2(inner.left() + r_sw, inner.bottom() - r_sw), r_sw, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
            (egui::pos2(inner.left() + r_nw, inner.top() + r_nw), r_nw, std::f32::consts::PI, 1.5 * std::f32::consts::PI),
        ];

        let mut perim = Vec::with_capacity(4 * (ARC_STEPS + 1));
        for &(c, rad, a0, a1) in &corners {
            for i in 0..=ARC_STEPS {
                let t = i as f32 / ARC_STEPS as f32;
                let ang = a0 + (a1 - a0) * t;
                let (sn, cs) = ang.sin_cos();
                perim.push(c + Vec2::new(cs, sn) * rad);
            }
        }

        let hub = egui::pos2(inner.left() + inner.width() * 0.18, inner.top() + inner.height() * 0.18);
        let max_dist = (inner.width() * 0.74).max(inner.height() * 0.82).max(40.0);
        let soft_acc = lerp_rgb(accent_rgb, (245, 242, 255), 0.16);
        let peak_a = (34.0 * accent_mix * a).clamp(0.0, 44.0);

        let eval_col = |p: egui::Pos2| -> Color32 {
            let d = (p - hub).length() / max_dist;
            let k = (1.0 - d).clamp(0.0, 1.0);
            let smooth_k = k * k * (3.0 - 2.0 * k);
            let rgb_mix = lerp_rgb(accent_rgb, soft_acc, smooth_k * 0.65);
            ThemePalette::ca(rgb_mix, (peak_a * smooth_k) as u8)
        };

        let n = perim.len();
        let mut wash_mesh = egui::Mesh::default();
        wash_mesh.vertices.reserve(1 + n * 3);
        wash_mesh.vertices.push(egui::epaint::Vertex {
            pos: hub,
            uv: egui::epaint::WHITE_UV,
            color: eval_col(hub),
        });
        // 3 концентрических кольца от центра отблеска к точному скруглённому периметру для бархатного градиента
        const RINGS: [f32; 3] = [0.34, 0.68, 1.0];
        for &rt in &RINGS {
            for &pt in &perim {
                let p = egui::pos2(hub.x + (pt.x - hub.x) * rt, hub.y + (pt.y - hub.y) * rt);
                wash_mesh.vertices.push(egui::epaint::Vertex {
                    pos: p,
                    uv: egui::epaint::WHITE_UV,
                    color: eval_col(p),
                });
            }
        }
        // Веер от центра к первому кольцу
        for i in 0..n {
            let next = (i + 1) % n;
            wash_mesh.add_triangle(0, (1 + i) as u32, (1 + next) as u32);
        }
        // Полосы между кольцами
        for ring in 0..2usize {
            let r0 = 1 + ring * n;
            let r1 = 1 + (ring + 1) * n;
            for i in 0..n {
                let next = (i + 1) % n;
                let a0 = (r0 + i) as u32;
                let a1 = (r0 + next) as u32;
                let b0 = (r1 + i) as u32;
                let b1 = (r1 + next) as u32;
                wash_mesh.add_triangle(a0, b0, b1);
                wash_mesh.add_triangle(a0, b1, a1);
            }
        }
        painter.add(egui::Shape::mesh(wash_mesh));
    }

    // Тонкая кромка стекла: холодный 1px контур с мягким акцентом при ховере/активности
    let idle_rim = Color32::from_white_alpha((22.0 * a) as u8);
    let act_rim = ThemePalette::ca(accent_rgb, (135.0 * a) as u8);
    let rim_col = Color32::from_rgba_unmultiplied(
        (idle_rim.r() as f32 + (act_rim.r() as f32 - idle_rim.r() as f32) * accent_mix).round() as u8,
        (idle_rim.g() as f32 + (act_rim.g() as f32 - idle_rim.g() as f32) * accent_mix).round() as u8,
        (idle_rim.b() as f32 + (act_rim.b() as f32 - idle_rim.b() as f32) * accent_mix).round() as u8,
        (idle_rim.a() as f32 + (act_rim.a() as f32 - idle_rim.a() as f32) * accent_mix).round() as u8,
    );
    painter.rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, rim_col));

    // Верхний анодированный 1px световой блик (сигнатурный штрих Apple / Linear)
    let x0 = rect.left() + rounding.nw.max(12.0) + 6.0;
    let x2 = rect.right() - rounding.ne.max(12.0) - 6.0;
    if x2 > x0 + 36.0 {
        let xm = x0 + (x2 - x0) * 0.38;
        let y0 = rect.top() + 0.5;
        let y1 = rect.top() + 1.5;
        let mid_c = Color32::from_white_alpha(((46.0 + accent_mix * 40.0) * a).min(95.0) as u8);
        let mut spec = egui::Mesh::default();
        for &(x, c) in &[(x0, Color32::TRANSPARENT), (xm, mid_c), (x2, Color32::TRANSPARENT)] {
            spec.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, y0), uv: egui::epaint::WHITE_UV, color: c });
            spec.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, y1), uv: egui::epaint::WHITE_UV, color: c });
        }
        spec.add_triangle(0, 2, 3);
        spec.add_triangle(0, 3, 1);
        spec.add_triangle(2, 4, 5);
        spec.add_triangle(2, 5, 3);
        painter.add(egui::Shape::mesh(spec));
    }
}

/// Тонкая световая линия-акцент под заголовком (плавно раскрывается из центра)
pub fn paint_oobe_luminous_hairline(
    painter: &egui::Painter,
    center: egui::Pos2,
    half_width: f32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    if half_width < 4.0 || alpha <= 0.02 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let x0 = center.x - half_width;
    let xm = center.x;
    let x2 = center.x + half_width;
    let core_rgb = lerp_rgb(rgb, (255, 255, 255), 0.55);

    // Мягкий ореол 5px
    let halo_c = ThemePalette::ca(rgb, (42.0 * a) as u8);
    let mut halo = egui::Mesh::default();
    for &(x, c) in &[(x0, Color32::TRANSPARENT), (xm, halo_c), (x2, Color32::TRANSPARENT)] {
        halo.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, center.y - 2.5), uv: egui::epaint::WHITE_UV, color: Color32::TRANSPARENT });
        halo.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, center.y), uv: egui::epaint::WHITE_UV, color: c });
        halo.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, center.y + 2.5), uv: egui::epaint::WHITE_UV, color: Color32::TRANSPARENT });
    }
    for k in 0..2u32 {
        let b = k * 3;
        let n = (k + 1) * 3;
        halo.add_triangle(b, b + 1, n + 1);
        halo.add_triangle(b, n + 1, n);
        halo.add_triangle(b + 1, b + 2, n + 2);
        halo.add_triangle(b + 1, n + 2, n + 1);
    }
    painter.add(egui::Shape::mesh(halo));

    // Острая жемчужная нить 1.2px
    let core_c = ThemePalette::ca(core_rgb, (205.0 * a) as u8);
    let mut line = egui::Mesh::default();
    for &(x, c) in &[(x0, Color32::TRANSPARENT), (xm, core_c), (x2, Color32::TRANSPARENT)] {
        line.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, center.y - 0.6), uv: egui::epaint::WHITE_UV, color: c });
        line.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, center.y + 0.6), uv: egui::epaint::WHITE_UV, color: c });
    }
    line.add_triangle(0, 2, 3);
    line.add_triangle(0, 3, 1);
    line.add_triangle(2, 4, 5);
    line.add_triangle(2, 5, 3);
    painter.add(egui::Shape::mesh(line));
}

/// Строит единую Shape стеклянной карточки OOBE (для отложенной вставки в bg_slot строго под контентом)
pub fn build_oobe_glass_card_shape(
    rect: egui::Rect,
    rounding: Rounding,
    base_rgb: (u8, u8, u8),
    accent_rgb: (u8, u8, u8),
    accent_mix: f32,
    alpha: f32,
) -> egui::Shape {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.015 {
        return egui::Shape::Noop;
    }
    let mut shapes = Vec::with_capacity(5);
    let shifted = rect.translate(Vec2::new(0.0, 8.0));
    let sh_k = ((0.55 + accent_mix * 0.25) * a).clamp(0.0, 1.4);
    shapes.push(egui::Shape::mesh(build_rounded_bloom_mesh(
        shifted,
        rounding,
        (0, 0, 0),
        24.0 * sh_k,
        92.0 * sh_k,
    )));
    shapes.push(egui::Shape::rect_filled(
        rect,
        rounding,
        ThemePalette::ca(base_rgb, (226.0 * a) as u8),
    ));

    // Тонкая кромка стекла
    let idle_rim = Color32::from_white_alpha((22.0 * a) as u8);
    let act_rim = ThemePalette::ca(accent_rgb, (128.0 * a) as u8);
    let rim_col = Color32::from_rgba_unmultiplied(
        (idle_rim.r() as f32 + (act_rim.r() as f32 - idle_rim.r() as f32) * accent_mix).round() as u8,
        (idle_rim.g() as f32 + (act_rim.g() as f32 - idle_rim.g() as f32) * accent_mix).round() as u8,
        (idle_rim.b() as f32 + (act_rim.b() as f32 - idle_rim.b() as f32) * accent_mix).round() as u8,
        (idle_rim.a() as f32 + (act_rim.a() as f32 - idle_rim.a() as f32) * accent_mix).round() as u8,
    );
    shapes.push(egui::Shape::rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, rim_col)));

    // Верхний анодированный 1px блик
    let x0 = rect.left() + rounding.nw.max(12.0) + 8.0;
    let x2 = rect.right() - rounding.ne.max(12.0) - 8.0;
    if x2 > x0 + 40.0 {
        let xm = x0 + (x2 - x0) * 0.42;
        let y0 = rect.top() + 0.5;
        let y1 = rect.top() + 1.5;
        let mid_c = Color32::from_white_alpha(((46.0 + accent_mix * 36.0) * a).min(92.0) as u8);
        let mut spec = egui::Mesh::default();
        for &(x, c) in &[(x0, Color32::TRANSPARENT), (xm, mid_c), (x2, Color32::TRANSPARENT)] {
            spec.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, y0), uv: egui::epaint::WHITE_UV, color: c });
            spec.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, y1), uv: egui::epaint::WHITE_UV, color: c });
        }
        spec.add_triangle(0, 2, 3);
        spec.add_triangle(0, 3, 1);
        spec.add_triangle(2, 4, 5);
        spec.add_triangle(2, 5, 3);
        shapes.push(egui::Shape::mesh(spec));
    }

    egui::Shape::Vec(shapes)
}

/// Тонкая стеклянная полоска прогресса со скользящей световой кометой (в стиле Fluent / Apple)
pub fn paint_oobe_sweep_bar(
    painter: &egui::Painter,
    center: egui::Pos2,
    width: f32,
    rgb: (u8, u8, u8),
    t_sec: f32,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.02 || width < 20.0 {
        return;
    }
    let track = egui::Rect::from_center_size(center, Vec2::new(width, 2.5));
    painter.rect_filled(track, Rounding::same(1.25), Color32::from_white_alpha((24.0 * a) as u8));

    let cyc = (t_sec * 0.85).fract();
    // Плавный ease-in-out проход кометы слева направо
    let u = cyc * cyc * (3.0 - 2.0 * cyc);
    let comet_w = width * 0.42;
    let cx = track.left() - comet_w * 0.3 + u * (width + comet_w * 0.6);
    let x0 = (cx - comet_w * 0.5).max(track.left());
    let x2 = (cx + comet_w * 0.5).min(track.right());
    if x2 > x0 + 4.0 {
        let xm = (x0 + x2) * 0.5;
        let core = lerp_rgb(rgb, (255, 255, 255), 0.48);
        let mid_c = ThemePalette::ca(core, (235.0 * a) as u8);
        let mut m = egui::Mesh::default();
        for &(x, c) in &[(x0, Color32::TRANSPARENT), (xm, mid_c), (x2, Color32::TRANSPARENT)] {
            m.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, track.top()), uv: egui::epaint::WHITE_UV, color: c });
            m.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, track.bottom()), uv: egui::epaint::WHITE_UV, color: c });
        }
        m.add_triangle(0, 2, 3);
        m.add_triangle(0, 3, 1);
        m.add_triangle(2, 4, 5);
        m.add_triangle(2, 5, 3);
        painter.add(egui::Shape::mesh(m));
    }
}

mod audiobot;
mod desktop;
mod editor;
mod in_app;
mod packs;
mod state;

pub use editor::MascotFrameEditor;
pub use packs::{
    bind_mascot_to_skin, copy_dir_recursive_safe, delete_mascot_pack, ensure_mascots_readme,
    ensure_skin_mascot_installed, import_mascot_folder, import_mascot_zip,
    list_available_mascot_packs, mascots_dir, read_skin_mascot_binding, unbind_mascot_from_skin,
    SkinMascotBinding, SKIN_MASCOT_PACK_DIR,
};
pub use state::{MascotAccessory, MascotPackInfo, MascotPackKind, MascotState, BUILTIN_PROTO_ID};

use crate::models::{MascotConfig, TrackItem};
use crate::ui_widgets::truncate_ellipsis;
use crate::win_sys::{
    enumerate_visible_window_rects, find_own_window_by_title, get_primary_work_area,
    get_virtual_screen_bounds, get_work_area_for_point, DesktopWindowRect,
};
use eframe::egui::{self, Vec2};
use packs::{spawn_pack_loader, DecodedPackCpu, LoadedMascotPack};
use state::{BeatTempoTracker, MascotAiBanner, MascotBehaviorInstance};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct MascotActions {
    pub toggle_play: bool,
    pub next_track: bool,
    pub prev_track: bool,
    pub toggle_like: bool,
    pub wake_app: bool,
    pub disable_desktop_mode: bool,
    pub open_editor: bool,
    pub open_ai_chat: bool,
    pub config_changed: bool,
}

#[derive(Clone)]
pub struct MascotTrackSnapshot {
    pub title: String,
    pub artist: String,
    pub liked: bool,
    pub can_like: bool,
    pub provider_rgb: (u8, u8, u8),
    pub progress: f32,
}

pub struct MascotEngine {
    // Позиция, физика и независимое поведение ВНУТРИ окна плеера
    pub app: MascotBehaviorInstance,
    pub app_x_frac: f32,
    pub app_y_offset: f32,
    pub app_vx: f32,
    pub app_vy: f32,
    pub app_dragging: bool,
    pub app_ctx_menu_open: bool,

    // Позиция, физика и независимое поведение НА РАБОЧЕМ СТОЛЕ
    pub desk: MascotBehaviorInstance,
    pub desk_x: f32,
    pub desk_y: f32,
    pub desk_vx: f32,
    pub desk_vy: f32,
    pub desk_inited: bool,
    pub desk_dragging: bool,
    pub desk_drag_anchor: Vec2,
    pub desk_last_cursor: Option<(i32, i32)>,
    pub(crate) desk_last_size: Vec2,
    pub(crate) desk_last_ppp: f32,
    pub(crate) desk_passthrough: bool,
    pub(crate) desk_dwm_frames: u8,
    pub(crate) desk_styled_hwnd: isize,
    pub(crate) desk_hwnd_check_at: Instant,
    pub(crate) desk_vp_gen: u64,
    pub(crate) desk_perched_hwnd: Option<isize>,
    pub(crate) desk_perch_last_left: f32,
    pub(crate) desk_climb_side: i8,
    pub desk_hud_open: bool,
    pub desk_ctx_menu_open: bool,
    pub(crate) desk_hud_leave_at: Option<Instant>,

    // Кэши Win32 (рабочая область, мультимонитор, видимые окна)
    work_area_cache: ((i32, i32, i32, i32), Instant),
    virt_bounds_cache: ((i32, i32, i32, i32), Instant),
    windows_cache: (Vec<DesktopWindowRect>, Instant),

    // Общий BPM-трекер темпа музыки
    pub(crate) tempo: BeatTempoTracker,

    // Кэш паков и фоновая загрузка текстур (без фризов UI)
    pub available_packs: Vec<MascotPackInfo>,
    loaded_pack_id: String,
    pub(crate) loaded_pack: Option<LoadedMascotPack>,
    pack_load_gen: u64,
    pack_load_rx: Option<Receiver<(u64, String, Option<DecodedPackCpu>)>>,
}

impl Default for MascotEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl MascotEngine {
    pub fn new() -> Self {
        let available_packs = list_available_mascot_packs();
        let now = Instant::now();
        Self {
            app: MascotBehaviorInstance::new(0x5EED_C0DE),
            app_x_frac: 0.84,
            app_y_offset: 0.0,
            app_vx: 0.0,
            app_vy: 0.0,
            app_dragging: false,
            app_ctx_menu_open: false,

            desk: MascotBehaviorInstance::new(0xBEEF_CAFE),
            desk_x: 0.0,
            desk_y: 0.0,
            desk_vx: 0.0,
            desk_vy: 0.0,
            desk_inited: false,
            desk_dragging: false,
            desk_drag_anchor: Vec2::ZERO,
            desk_last_cursor: None,
            desk_last_size: Vec2::ZERO,
            desk_last_ppp: 1.0,
            desk_passthrough: false,
            desk_dwm_frames: 0,
            desk_styled_hwnd: 0,
            desk_hwnd_check_at: now,
            desk_vp_gen: 0,
            desk_perched_hwnd: None,
            desk_perch_last_left: 0.0,
            desk_climb_side: 0,
            desk_hud_open: false,
            desk_ctx_menu_open: false,
            desk_hud_leave_at: None,

            work_area_cache: (get_primary_work_area(), now),
            virt_bounds_cache: (get_virtual_screen_bounds(), now),
            windows_cache: (Vec::new(), now.checked_sub(Duration::from_secs(5)).unwrap_or(now)),

            tempo: BeatTempoTracker::new(),

            available_packs,
            loaded_pack_id: String::new(),
            loaded_pack: None,
            pack_load_gen: 0,
            pack_load_rx: None,
        }
    }

    pub fn refresh_packs(&mut self) {
        self.available_packs = list_available_mascot_packs();
        self.loaded_pack_id.clear();
    }

    pub fn force_reload_pack(&mut self) {
        self.loaded_pack_id.clear();
        self.loaded_pack = None;
        self.pack_load_rx = None;
    }

    pub fn reset_desktop_viewport(&mut self) {
        if self.desk_inited || self.desk_styled_hwnd != 0 || self.desk_dwm_frames > 0 {
            self.desk_vp_gen = self.desk_vp_gen.wrapping_add(1);
        }
        self.desk_inited = false;
        self.desk_dragging = false;
        self.desk_hud_open = false;
        self.desk_ctx_menu_open = false;
        self.desk_passthrough = false;
        self.desk_dwm_frames = 0;
        self.desk_styled_hwnd = 0;
        self.desk_perched_hwnd = None;
        self.desk_perch_last_left = 0.0;
        self.desk_last_size = Vec2::ZERO;
    }

    pub fn is_loading_pack(&self) -> bool {
        self.pack_load_rx.is_some()
    }

    pub(crate) fn ensure_pack_loaded(&mut self, ctx: &egui::Context, pack_id: &str) {
        if let Some(rx) = &self.pack_load_rx {
            match rx.try_recv() {
                Ok((load_gen, pid, decoded_opt)) => {
                    self.pack_load_rx = None;
                    if load_gen == self.pack_load_gen && pid == self.loaded_pack_id {
                        self.loaded_pack = decoded_opt.map(|d| d.upload_to_gpu(ctx, load_gen));
                        ctx.request_repaint();
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.pack_load_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(32));
                }
            }
        }

        if self.loaded_pack_id != pack_id {
            self.loaded_pack_id = pack_id.to_string();
            self.pack_load_gen = self.pack_load_gen.wrapping_add(1);
            self.loaded_pack = None;
            if pack_id == BUILTIN_PROTO_ID || pack_id.trim().is_empty() {
                self.pack_load_rx = None;
            } else {
                self.pack_load_rx = Some(spawn_pack_loader(pack_id.to_string(), self.pack_load_gen));
                ctx.request_repaint_after(Duration::from_millis(32));
            }
        }
    }

    #[allow(dead_code)]
    pub fn active_pack_display_name(&self) -> &str {
        self.loaded_pack
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("Ости")
    }

    pub fn active_pack_kind(&self) -> MascotPackKind {
        self.loaded_pack
            .as_ref()
            .map(|p| p.kind)
            .unwrap_or(MascotPackKind::BuiltInProto)
    }

    pub(crate) fn cached_work_area_at(&mut self, multi_monitor: bool, x_px: i32, y_px: i32) -> (i32, i32, i32, i32) {
        let ttl = if self.desk_dragging {
            Duration::from_millis(60)
        } else {
            Duration::from_millis(350)
        };
        if self.work_area_cache.1.elapsed() >= ttl {
            let area = if multi_monitor {
                get_work_area_for_point(x_px, y_px)
            } else {
                get_primary_work_area()
            };
            self.work_area_cache = (area, Instant::now());
        }
        self.work_area_cache.0
    }

    pub(crate) fn cached_virtual_bounds(&mut self) -> (i32, i32, i32, i32) {
        if self.virt_bounds_cache.1.elapsed() >= Duration::from_secs(2) {
            self.virt_bounds_cache = (get_virtual_screen_bounds(), Instant::now());
        }
        self.virt_bounds_cache.0
    }

    pub(crate) fn invalidate_windows_cache(&mut self) {
        let now = Instant::now();
        self.windows_cache.1 = now.checked_sub(Duration::from_secs(5)).unwrap_or(now);
    }

    pub(crate) fn cached_visible_windows(&mut self) -> &[DesktopWindowRect] {
        if self.windows_cache.1.elapsed() >= Duration::from_millis(160) {
            let excl = if self.desk_styled_hwnd != 0 {
                self.desk_styled_hwnd
            } else {
                find_own_window_by_title(state::DESKTOP_MASCOT_TITLE)
            };
            self.windows_cache = (enumerate_visible_window_rects(excl), Instant::now());
        }
        &self.windows_cache.0
    }

    pub fn on_track_liked(&mut self, cfg: &MascotConfig) {
        if !cfg.enabled {
            return;
        }
        for inst in [&mut self.app, &mut self.desk] {
            if !matches!(
                inst.state,
                MascotState::Drag | MascotState::Fall | MascotState::Jump | MascotState::ClimbWall | MascotState::ClimbCeiling
            ) {
                inst.trigger_state(MascotState::Happy, 2.6);
                inst.impulse_squash(1.16, 1.4);
            }
            for _ in 0..4 {
                inst.spawn_particle(0, 26.0);
            }
            if cfg.speech_bubbles {
                inst.say("Топ трек! ♥", 2.4);
            }
        }
    }

    pub fn on_track_changed(&mut self, cfg: &MascotConfig, track: &TrackItem) {
        if !cfg.enabled {
            return;
        }
        let msg = format!("♪ {}", truncate_ellipsis(&track.title, 22));
        for (is_desk, inst) in [(false, &mut self.app), (true, &mut self.desk)] {
            inst.pause_elapsed = 0.0;
            if inst.state == MascotState::Sleep {
                inst.trigger_state(MascotState::Stretch, 1.3);
            } else if !matches!(
                inst.state,
                MascotState::Skip | MascotState::Drag | MascotState::Fall | MascotState::Jump | MascotState::ClimbWall | MascotState::ClimbCeiling
            ) {
                inst.trigger_state(MascotState::Wave, 1.2);
            }
            inst.impulse_squash(1.10, 0.9);
            inst.spawn_particle(1, 20.0);
            if cfg.speech_bubbles && is_desk && cfg.desktop_mode {
                inst.say(msg.clone(), 2.8);
            }
        }
    }

    /// Реакция на ручной скип трека (кнопка Далее / хоткей)
    pub fn on_track_skipped(&mut self, cfg: &MascotConfig) {
        if !cfg.enabled {
            return;
        }
        const SKIP_LINES: &[&str] = &[
            "Эй, я только растанцевалась!",
            "Ладно, давай следующий~",
            "Скип! Ищем бэнгер ⏭",
            "Не зашло? Окей~",
        ];
        for inst in [&mut self.app, &mut self.desk] {
            if !matches!(inst.state, MascotState::Drag | MascotState::Fall | MascotState::Jump | MascotState::ClimbWall | MascotState::ClimbCeiling) {
                inst.trigger_state(MascotState::Skip, 1.5);
                inst.impulse_squash(0.90, -1.0);
                inst.impulse_antenna(2.2);
                inst.spawn_particle(5, 18.0);
                if cfg.speech_bubbles {
                    let msg = SKIP_LINES[inst.phrase_idx % SKIP_LINES.len()];
                    inst.phrase_idx = inst.phrase_idx.wrapping_add(1);
                    inst.say(msg, 2.0);
                }
            }
        }
    }

    /// Показывает живой индикатор «Слушаю» (звуковая волна над головой + подсветка антенны)
    pub fn set_voice_listening(&mut self, cfg: &MascotConfig, active: bool, label: &str, show_banner: bool) {
        let clean = label.trim().trim_end_matches("...").trim();
        let lbl = if clean.is_empty() { "Слушаю" } else { clean };
        for inst in [&mut self.app, &mut self.desk] {
            inst.voice_listening = active;
            if active && cfg.enabled && show_banner {
                inst.ai_banner = Some(MascotAiBanner::Listening {
                    label: lbl.to_string(),
                    started: Instant::now(),
                });
            } else if !active {
                if matches!(inst.ai_banner, Some(MascotAiBanner::Listening { .. })) {
                    inst.ai_banner = None;
                }
            }
        }
    }

    /// Короткая визуальная реакция Ости на выполненную голосовую команду
    pub fn on_voice_command(&mut self, cfg: &MascotConfig, label: &str) {
        if !cfg.enabled {
            return;
        }
        for inst in [&mut self.app, &mut self.desk] {
            inst.voice_listening = false;
            if matches!(inst.ai_banner, Some(MascotAiBanner::Listening { .. })) {
                inst.ai_banner = None;
            }
            if !matches!(
                inst.state,
                MascotState::Drag | MascotState::Fall | MascotState::Jump | MascotState::ClimbWall | MascotState::ClimbCeiling
            ) {
                inst.trigger_state(MascotState::Wave, 1.3);
                inst.impulse_squash(1.12, 1.0);
            }
            inst.spawn_particle(4, 20.0);
            if cfg.speech_bubbles && !label.is_empty() {
                inst.say(format!("♪ {}", label), 2.1);
            }
        }
    }

    /// Показывает живой индикатор «Думаю» с анимированными точками, пока ИИ готовит ответ
    pub fn on_ai_thinking(&mut self, cfg: &MascotConfig, show_banner: bool) {
        if !cfg.enabled {
            return;
        }
        for inst in [&mut self.app, &mut self.desk] {
            inst.voice_listening = true;
            if show_banner {
                inst.ai_banner = Some(MascotAiBanner::Thinking {
                    started: Instant::now(),
                });
            }
        }
    }

    /// Показывает полный многострочный ответ ИИ над головой маскота + отыгрывает анимацию тела!
    pub fn on_ai_reply(
        &mut self,
        cfg: &MascotConfig,
        reply_text: &str,
        speaking: bool,
        mood_state: Option<MascotState>,
        show_banner: bool,
    ) {
        if !cfg.enabled {
            return;
        }
        let collapsed: String = reply_text.split_whitespace().collect::<Vec<_>>().join(" ");
        let char_cnt = collapsed.chars().count();
        let display_text = if char_cnt > 280 {
            let cut: String = collapsed.chars().take(277).collect();
            format!("{}...", cut.trim_end())
        } else {
            collapsed
        };
        let read_dur = (4.8 + display_text.chars().count() as f32 * 0.068).clamp(5.8, 16.5);

        let chosen = mood_state.unwrap_or(MascotState::Happy);
        let (dur, sx, sv, p_kind) = match chosen {
            MascotState::Jump => (1.8, 1.24, 2.4, 4u8),
            MascotState::Dance | MascotState::Vibe | MascotState::Headbang => (5.2, 1.15, 1.5, 0),
            MascotState::Chill => (5.5, 0.96, -0.5, 0),
            MascotState::Sleep => (9.0, 0.90, -0.8, 2),
            MascotState::Sit | MascotState::SitEdge => (6.0, 0.94, -0.6, 4),
            MascotState::Walk | MascotState::Run => (4.2, 1.08, 0.8, 4),
            MascotState::Surprised => (2.0, 1.22, 2.0, 3),
            MascotState::Wave => (2.8, 1.12, 1.0, 4),
            MascotState::Skip => (1.8, 0.88, -1.2, 5),
            MascotState::Stretch => (2.6, 1.16, 1.1, 4),
            _ => (2.5, 1.14, 1.2, 1),
        };

        if chosen == MascotState::Jump {
            self.app_vy = -440.0;
            self.desk_perched_hwnd = None;
            self.desk_vy = -520.0;
            self.desk_vx = if self.desk.facing_right { 85.0 } else { -85.0 };
        }

        for inst in [&mut self.app, &mut self.desk] {
            inst.voice_listening = speaking;
            if !matches!(
                inst.state,
                MascotState::Drag | MascotState::Fall | MascotState::ClimbWall | MascotState::ClimbCeiling
            ) {
                if chosen == MascotState::Jump {
                    inst.state = MascotState::Jump;
                    inst.air_bounce_t = 0.0;
                } else {
                    if chosen == MascotState::Sleep {
                        inst.pause_elapsed = 30.0;
                    }
                    inst.trigger_state(chosen, dur);
                }
                inst.impulse_squash(sx, sv);
            }
            inst.spawn_particle(p_kind, 22.0);
            if show_banner && !display_text.is_empty() {
                inst.ai_banner = Some(MascotAiBanner::Reply {
                    text: display_text.clone(),
                    started: Instant::now(),
                    duration_sec: read_dur,
                });
            } else if matches!(
                inst.ai_banner,
                Some(MascotAiBanner::Listening { .. } | MascotAiBanner::Thinking { .. })
            ) {
                inst.ai_banner = None;
            }
        }
    }

    pub fn set_ai_speaking(&mut self, active: bool) {
        for inst in [&mut self.app, &mut self.desk] {
            inst.voice_listening = active;
            if !active {
                if let Some(MascotAiBanner::Reply { started, duration_sec, .. }) = &mut inst.ai_banner {
                    // После окончания озвучки держим текст ещё минимум 1.8 сек, чтобы дочитать без резкого исчезновения
                    let min_end = started.elapsed().as_secs_f32() + 1.8;
                    if *duration_sec < min_end {
                        *duration_sec = min_end;
                    }
                }
            }
        }
    }

    pub fn clear_ai_banner(&mut self) {
        for inst in [&mut self.app, &mut self.desk] {
            inst.voice_listening = false;
            inst.ai_banner = None;
        }
    }

    pub fn has_active_ai_banner(&self) -> bool {
        self.app.ai_banner.is_some() || self.desk.ai_banner.is_some()
    }
}

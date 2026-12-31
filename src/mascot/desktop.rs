use crate::mascot::audiobot::{paint_character, paint_effects};
use crate::mascot::state::{MascotAccessory, MascotState, BUILTIN_PROTO_ID, DESKTOP_MASCOT_TITLE};
use crate::mascot::{MascotActions, MascotEngine, MascotTrackSnapshot};
use crate::models::{c_neon, c_text_gray, c_text_muted, c_text_pri, MascotConfig};
use crate::theme::{active_palette, font_bold, paint_soft_shadow, ThemePalette};
use crate::ui_widgets::{animate_btn_feel, lerp_color, smoothstep, truncate_ellipsis};
use crate::win_sys::{
    configure_transparent_overlay_window, find_own_window_by_title, get_cursor_pos_screen,
    get_window_rect_if_visible, is_primary_mouse_down, DesktopWindowRect,
};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

/// Проверяет, перекрыта ли точка (x_px, y_px) окном с более высоким Z-order (раньше в списке EnumWindows)
fn is_edge_occluded(win_rects: &[DesktopWindowRect], idx: usize, skip_hwnd: Option<isize>, x_px: f32, y_px: f32) -> bool {
    for higher in &win_rects[..idx] {
        if Some(higher.hwnd) == skip_hwnd {
            continue;
        }
        let hl = higher.left as f32;
        let ht = higher.top as f32;
        let hr = higher.right as f32;
        let hb = higher.bottom as f32;
        if x_px >= hl && x_px <= hr && y_px >= ht - 6.0 && y_px <= hb {
            return true;
        }
    }
    false
}

impl MascotEngine {
    /// Рендер живого маскота ПОВЕРХ РАБОЧЕГО СТОЛА:
    /// - синхронизированный mixed-DPI масштаб (`desk_last_ppp`) и точные границы экрана;
    /// - Z-order проверка окон + сопровождение перетаскиваемого окна по X и Y;
    /// - упругие броски и видимый mid-air Bounce;
    /// - адаптивный стеклянный мини-плеер и плавное ПКМ-меню с динамическим hover-мостом.
    #[allow(clippy::too_many_arguments)]
    pub fn render_desktop_viewport(
        &mut self,
        ctx: &egui::Context,
        cfg: &mut MascotConfig,
        is_playing: bool,
        beat: f32,
        sub_bass: f32,
        eq_bands: [f32; 3],
        track: Option<MascotTrackSnapshot>,
        total_plays: usize,
    ) -> MascotActions {
        let mut actions = MascotActions::default();
        if !cfg.enabled || !cfg.desktop_mode {
            self.reset_desktop_viewport();
            return actions;
        }

        let vp_id = egui::ViewportId::from_hash_of(("ostinato_desktop_mascot_vp", self.desk_vp_gen));
        let char_h = (118.0 * cfg.scale.clamp(0.55, 1.75)).clamp(68.0, 210.0);
        let win_w = (char_h * 1.25).max(284.0);
        let win_h = char_h + 190.0;
        let foot_offset_y = win_h - 8.0;
        let char_pad_x = (win_w * 0.5 - char_h * 0.34).max(0.0);
        let char_top_pad = (foot_offset_y - char_h).max(0.0);

        let ppp = if self.desk_inited && self.desk_last_ppp >= 0.5 {
            self.desk_last_ppp
        } else {
            ctx.pixels_per_point().max(1.0)
        };
        let probe_x_px = if self.desk_inited {
            ((self.desk_x + win_w * 0.5) * ppp) as i32
        } else {
            400
        };
        let probe_y_px = if self.desk_inited {
            ((self.desk_y + win_h * 0.5) * ppp) as i32
        } else {
            400
        };

        let (wl_px, wt_px, wr_px, wb_px) = self.cached_work_area_at(cfg.multi_monitor, probe_x_px, probe_y_px);
        let (vl_px, _vt_px, vr_px, _vb_px) = if cfg.multi_monitor {
            self.cached_virtual_bounds()
        } else {
            (wl_px, wt_px, wr_px, wb_px)
        };

        let work_l = wl_px as f32 / ppp;
        let work_t = wt_px as f32 / ppp;
        let work_r = wr_px as f32 / ppp;
        let work_b = wb_px as f32 / ppp;

        let virt_l = vl_px as f32 / ppp;
        let virt_r = vr_px as f32 / ppp;

        let screen_l = if cfg.multi_monitor { virt_l } else { work_l };
        let screen_r = if cfg.multi_monitor { virt_r } else { work_r };

        let min_win_x = screen_l - char_pad_x;
        let max_win_x = (screen_r - win_w + char_pad_x).max(min_win_x + 1.0);
        let floor_win_y = (work_b - win_h).max(work_t - char_top_pad);
        let ceil_win_y = work_t - (char_top_pad - 6.0);

        let prim_min_x = work_l - char_pad_x;
        let prim_max_x = (work_r - win_w + char_pad_x).max(prim_min_x + 1.0);

        if !self.desk_inited {
            self.desk_x = prim_min_x + (prim_max_x - prim_min_x) * cfg.desktop_x_frac.clamp(0.0, 1.0);
            self.desk_y = floor_win_y;
            self.desk_vx = 0.0;
            self.desk_vy = 0.0;
            self.desk_perched_hwnd = None;
            self.desk_perch_last_left = 0.0;
            self.desk_last_ppp = ctx.pixels_per_point().max(1.0);
            self.desk_inited = true;
            self.desk_dwm_frames = 0;
            self.desk_passthrough = false;
        }

        let builder = egui::ViewportBuilder::default()
            .with_title(DESKTOP_MASCOT_TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([win_w, win_h])
            .with_position([self.desk_x, self.desk_y]);

        let root_frame_nr = ctx.cumulative_pass_nr();
        ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, _class| {
            // После успешного применения DWM-стилей проверяем HWND не чаще раза в 2 сек вместо 60 FPS
            if self.desk_dwm_frames < 5 || self.desk_hwnd_check_at.elapsed() >= Duration::from_secs(2) {
                self.desk_hwnd_check_at = Instant::now();
                let cur_hwnd = find_own_window_by_title(DESKTOP_MASCOT_TITLE);
                if cur_hwnd != 0 && cur_hwnd != self.desk_styled_hwnd {
                    self.desk_dwm_frames = 0;
                }
            }
            if self.desk_dwm_frames < 5 {
                if let Some(hwnd) = configure_transparent_overlay_window(DESKTOP_MASCOT_TITLE) {
                    self.desk_styled_hwnd = hwnd;
                    self.desk_dwm_frames = self.desk_dwm_frames.saturating_add(1);
                }
            }

            self.ensure_pack_loaded(vp_ctx, &cfg.pack_id);
            let want_sz = Vec2::new(win_w, win_h);
            if (self.desk_last_size - want_sz).length_sq() > 1.0 {
                self.desk_last_size = want_sz;
                self.desk_dwm_frames = 0;
                vp_ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want_sz));
                if !self.desk_dragging && !matches!(self.desk.state, MascotState::Fall | MascotState::Jump) {
                    self.desk_x = self.desk_x.clamp(min_win_x, max_win_x);
                    if self.desk_perched_hwnd.is_none() {
                        self.desk_y = floor_win_y;
                    }
                    vp_ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(self.desk_x, self.desk_y)));
                }
            }
            let vp_ppp = vp_ctx.pixels_per_point().max(1.0);
            self.desk_last_ppp = vp_ppp;
            // Защита от NaN/Inf при смене мониторов, DPI или выходе из сна
            if !self.desk_x.is_finite() || !self.desk_y.is_finite() {
                self.desk_x = (min_win_x + max_win_x) * 0.5;
                self.desk_y = floor_win_y;
            }
            if !self.desk_vx.is_finite() || !self.desk_vy.is_finite() {
                self.desk_vx = 0.0;
                self.desk_vy = 0.0;
            }
            let dt = vp_ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
            self.tempo.update(root_frame_nr, beat, is_playing, dt);
            let tempo_mult = self.tempo.tempo_mult;

            // Запрашиваем и клонируем список окон Windows только когда маскот реально в воздухе или на окне!
            let need_win_rects = cfg.window_perching
                && (self.desk_perched_hwnd.is_some()
                    || self.desk_dragging
                    || self.desk_y < floor_win_y - 1.0
                    || matches!(self.desk.state, MascotState::Fall | MascotState::Jump));
            let mut win_rects: Vec<DesktopWindowRect> = if need_win_rects {
                self.cached_visible_windows().to_vec()
            } else {
                if !cfg.window_perching {
                    self.desk_perched_hwnd = None;
                }
                Vec::new()
            };

            if self.desk_dragging {
                self.desk_perched_hwnd = None;
                #[cfg(target_os = "windows")]
                let still_down = is_primary_mouse_down();
                #[cfg(not(target_os = "windows"))]
                let still_down = vp_ctx.input(|i| i.pointer.primary_down());

                if !still_down {
                    self.desk_dragging = false;
                    self.desk_last_cursor = None;
                    if !cfg.throw_physics {
                        self.desk_vx = 0.0;
                        self.desk_vy = 0.0;
                    }
                    if self.desk_y < floor_win_y - 4.0 || (cfg.throw_physics && self.desk_vy < -150.0) {
                        self.desk.state = if self.desk_vy < -150.0 {
                            MascotState::Jump
                        } else {
                            MascotState::Fall
                        };
                        if !cfg.throw_physics {
                            self.desk_vy = 0.0;
                        }
                    } else if self.desk.state != MascotState::Surprised {
                        self.desk.state = if is_playing { MascotState::Dance } else { MascotState::Idle };
                    }
                    cfg.desktop_x_frac = ((self.desk_x - prim_min_x) / (prim_max_x - prim_min_x).max(1.0)).clamp(0.0, 1.0);
                } else if let Some((cx_px, cy_px)) = get_cursor_pos_screen() {
                    let cx = cx_px as f32 / vp_ppp;
                    let cy = cy_px as f32 / vp_ppp;
                    let next_x = (cx - self.desk_drag_anchor.x).clamp(min_win_x - 16.0, max_win_x + 16.0);
                    let next_y = (cy - self.desk_drag_anchor.y).clamp(ceil_win_y - 14.0, floor_win_y);
                    let dx = next_x - self.desk_x;
                    let dy = next_y - self.desk_y;
                    let inst_vx = (dx / dt.max(0.008)).clamp(-880.0, 880.0);
                    let inst_vy = (dy / dt.max(0.008)).clamp(-880.0, 880.0);
                    self.desk_vx = self.desk_vx * 0.55 + inst_vx * 0.45;
                    self.desk_vy = self.desk_vy * 0.55 + inst_vy * 0.45;
                    self.desk.shake_energy = (self.desk.shake_energy + dx.hypot(dy) * 0.019).min(1.8);
                    self.desk.check_shake_surprise(cfg.speech_bubbles);
                    self.desk_x = next_x;
                    self.desk_y = next_y;
                    self.desk_last_cursor = Some((cx_px, cy_px));
                    vp_ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(self.desk_x, self.desk_y)));
                }
            } else {
                let mut moved = false;

                if self.desk_y > floor_win_y + 1.0 {
                    self.desk_y = floor_win_y;
                    moved = true;
                }

                // Мгновенно (0 мс) проверяем окно-опору через Win32: если закрылось/свернулось/перекрыто —
                // сразу сбрасываем опору, обновляем список окон ниже и падаем до следующей опоры!
                let mut active_perch_bounds: Option<(f32, f32, f32)> = None;
                let mut ignore_dead_hwnd: Option<isize> = None;
                if let Some(phwnd) = self.desk_perched_hwnd {
                    if let Some(live_w) = get_window_rect_if_visible(phwnd) {
                        let wl = live_w.left as f32 / vp_ppp;
                        let wt = live_w.top as f32 / vp_ppp;
                        let wr = live_w.right as f32 / vp_ppp;

                        let win_dx = wl - self.desk_perch_last_left;
                        if win_dx.abs() > 0.3 && win_dx.abs() < 360.0 {
                            self.desk_x = (self.desk_x + win_dx).clamp(min_win_x, max_win_x);
                            moved = true;
                        }
                        self.desk_perch_last_left = wl;

                        let foot_x = self.desk_x + win_w * 0.5;
                        let target_win_y = wt - foot_offset_y;
                        let occluded = if let Some(w_idx) = win_rects.iter().position(|w| w.hwnd == phwnd) {
                            is_edge_occluded(&win_rects, w_idx, None, foot_x * vp_ppp, wt * vp_ppp)
                        } else {
                            false
                        };
                        let ok_x = foot_x >= wl + 12.0 && foot_x <= wr - 12.0;
                        let ok_y = wt >= work_t + 28.0 && wt <= work_b - 24.0 && (target_win_y - self.desk_y).abs() < 140.0;
                        if ok_x && ok_y && !occluded {
                            if (self.desk_y - target_win_y).abs() > 0.5 {
                                self.desk_y = target_win_y;
                                moved = true;
                            }
                            active_perch_bounds = Some((wl, wt, wr));
                        } else {
                            self.desk_perched_hwnd = None;
                            self.desk_ctx_menu_open = false;
                            self.desk.state = MascotState::Fall;
                            self.desk_vy = 0.0;
                            self.desk.spawn_particle(3, 14.0);
                            if cfg.window_perching {
                                self.invalidate_windows_cache();
                                win_rects = self.cached_visible_windows().to_vec();
                            }
                        }
                    } else {
                        // Окно закрыто или свёрнуто — мгновенно начинаем падение и ищем следующую опору ниже!
                        ignore_dead_hwnd = Some(phwnd);
                        self.desk_perched_hwnd = None;
                        self.desk_ctx_menu_open = false;
                        self.desk.state = MascotState::Fall;
                        self.desk_vy = 0.0;
                        self.desk.spawn_particle(3, 14.0);
                        if cfg.speech_bubbles {
                            self.desk.say("Ой, окно пропало!", 1.8);
                        }
                        if cfg.window_perching {
                            self.invalidate_windows_cache();
                            win_rects = self.cached_visible_windows().to_vec();
                        }
                    }
                }

                if self.desk.state == MascotState::ClimbWall {
                    self.desk_perched_hwnd = None;
                    let climb_v = 58.0 * cfg.scale.clamp(0.75, 1.35);
                    self.desk_y -= climb_v * dt;
                    self.desk_vx = 0.0;
                    self.desk_vy = -climb_v;
                    let wall_x = if self.desk_climb_side < 0 { min_win_x } else { max_win_x };
                    self.desk_x = wall_x;
                    if self.desk_y <= ceil_win_y {
                        self.desk_y = ceil_win_y;
                        self.desk.state = MascotState::ClimbCeiling;
                        self.desk.facing_right = self.desk_climb_side < 0;
                        self.desk.state_timer = 0.0;
                        self.desk.next_decision_in = 2.4 + self.desk.next_rand_f32() * 3.0;
                    } else if self.desk.state_timer > 6.5 {
                        self.desk.state = MascotState::Fall;
                        self.desk_vy = 0.0;
                        self.desk_vx = if self.desk_climb_side < 0 { 115.0 } else { -115.0 };
                    }
                    moved = true;
                } else if self.desk.state == MascotState::ClimbCeiling {
                    let spd = 50.0 * cfg.scale.clamp(0.75, 1.35);
                    let signed = if self.desk.facing_right { spd } else { -spd };
                    self.desk_x += signed * dt;
                    self.desk_vx = signed;
                    self.desk_vy = 0.0;
                    self.desk_y = ceil_win_y;
                    let hit_edge = (self.desk.facing_right && self.desk_x >= max_win_x)
                        || (!self.desk.facing_right && self.desk_x <= min_win_x);
                    if hit_edge || self.desk.state_timer >= self.desk.next_decision_in {
                        self.desk_x = self.desk_x.clamp(min_win_x, max_win_x);
                        self.desk.state = MascotState::Fall;
                        self.desk_vy = 0.0;
                        self.desk_vx = if self.desk.facing_right { 75.0 } else { -75.0 };
                        self.desk.spawn_particle(4, 16.0);
                    }
                    moved = true;
                } else if active_perch_bounds.is_none()
                    && (self.desk_y < floor_win_y - 0.5
                        || matches!(self.desk.state, MascotState::Fall | MascotState::Jump)
                        || self.desk.air_bounce_t > 0.0)
                {
                    let prev_foot_y = self.desk_y + foot_offset_y;
                    if self.desk.air_bounce_t <= 0.0 {
                        if self.desk_vy >= 0.0 && self.desk.state == MascotState::Jump {
                            self.desk.state = MascotState::Fall;
                        } else if self.desk.state != MascotState::Jump {
                            self.desk.state = MascotState::Fall;
                        }
                    }
                    self.desk_vy += 1380.0 * dt;
                    self.desk_y += self.desk_vy * dt;
                    self.desk_x += self.desk_vx * dt;
                    self.desk_vx *= 0.985;

                    if self.desk_y < ceil_win_y {
                        self.desk_y = ceil_win_y;
                        if self.desk_vy < -90.0 && cfg.throw_physics {
                            self.desk_vy = -self.desk_vy * 0.42;
                            self.desk.impulse_squash(0.78, 2.5);
                            self.desk.bounce_flash = 0.85;
                            self.desk.spawn_particle(3, 18.0);
                        } else {
                            self.desk_vy = 0.0;
                        }
                    }

                    if cfg.throw_physics {
                        if self.desk_x < min_win_x {
                            self.desk_x = min_win_x;
                            if self.desk_vx.abs() > 160.0 {
                                self.desk_vx = -self.desk_vx * 0.58;
                                self.desk.facing_right = true;
                                self.desk.trigger_air_bounce(1.0);
                            } else {
                                self.desk_vx = 0.0;
                            }
                        } else if self.desk_x > max_win_x {
                            self.desk_x = max_win_x;
                            if self.desk_vx.abs() > 160.0 {
                                self.desk_vx = -self.desk_vx * 0.58;
                                self.desk.facing_right = false;
                                self.desk.trigger_air_bounce(-1.0);
                            } else {
                                self.desk_vx = 0.0;
                            }
                        }
                    } else {
                        self.desk_x = self.desk_x.clamp(min_win_x, max_win_x);
                    }

                    let mut landed_on_window = false;
                    if cfg.window_perching && self.desk_vy > 0.0 {
                        let foot_x = self.desk_x + win_w * 0.5;
                        let new_foot_y = self.desk_y + foot_offset_y;
                        // Ищем САМУЮ ВЕРХНЮЮ (ближайшую по падению) неперекрытую опору в диапазоне [prev_foot_y..new_foot_y]
                        let mut best_support: Option<(isize, f32, f32)> = None; // (hwnd, wl, wt)
                        for (w_idx, w) in win_rects.iter().enumerate() {
                            if Some(w.hwnd) == ignore_dead_hwnd {
                                continue;
                            }
                            let wl = w.left as f32 / vp_ppp;
                            let wt = w.top as f32 / vp_ppp;
                            let wr = w.right as f32 / vp_ppp;
                            if wt >= work_t + 28.0
                                && wt <= work_b - 28.0
                                && foot_x >= wl + 20.0
                                && foot_x <= wr - 20.0
                                && wt >= prev_foot_y - 4.0
                                && wt <= new_foot_y + 4.0
                                && !is_edge_occluded(&win_rects, w_idx, ignore_dead_hwnd, foot_x * vp_ppp, wt * vp_ppp)
                            {
                                let is_higher = best_support.map(|(_, _, bwt)| wt < bwt).unwrap_or(true);
                                if is_higher {
                                    best_support = Some((w.hwnd, wl, wt));
                                }
                            }
                        }
                        if let Some((hwnd, wl, wt)) = best_support {
                            self.desk_y = wt - foot_offset_y;
                            self.desk_vy = 0.0;
                            self.desk_vx = 0.0;
                            self.desk_perched_hwnd = Some(hwnd);
                            self.desk_perch_last_left = wl;
                            self.desk.air_bounce_t = 0.0;
                            self.desk.impulse_squash(0.84, 1.2);
                            self.desk.land_ring_t = 0.02;
                            self.desk.state = if is_playing { MascotState::Dance } else { MascotState::SitEdge };
                            self.desk.state_timer = 0.0;
                            self.desk.next_decision_in = 4.0 + self.desk.next_rand_f32() * 5.0;
                            landed_on_window = true;
                        }
                    }

                    if !landed_on_window && self.desk_y >= floor_win_y {
                        self.desk_y = floor_win_y;
                        let hard_hit = self.desk_vy > 560.0;
                        self.desk_vy = 0.0;
                        self.desk_vx = 0.0;
                        self.desk.air_bounce_t = 0.0;
                        self.desk.impulse_squash(if hard_hit { 0.78 } else { 0.85 }, if hard_hit { 1.8 } else { 1.0 });
                        self.desk.land_ring_t = 0.02;
                        if hard_hit && cfg.throw_physics {
                            self.desk.bounce_flash = 1.0;
                            self.desk.trigger_state(MascotState::Bounce, 0.52);
                            self.desk.spawn_particle(4, 22.0);
                        } else {
                            self.desk.state = if is_playing { MascotState::Dance } else { MascotState::Idle };
                            self.desk.state_timer = 0.0;
                        }
                    }
                    moved = true;
                } else if matches!(self.desk.state, MascotState::Walk | MascotState::Run)
                    && !self.desk_hud_open
                    && !self.desk_ctx_menu_open
                {
                    let base_spd = if self.desk.state == MascotState::Run { 122.0 } else { 56.0 };
                    let spd = base_spd * cfg.scale.clamp(0.7, 1.4);
                    let signed = if self.desk.facing_right { spd } else { -spd };
                    self.desk_x += signed * dt;
                    self.desk_vx = signed;
                    self.desk_vy = 0.0;

                    if let Some((wl, _wt, wr)) = active_perch_bounds {
                        let foot_x = self.desk_x + win_w * 0.5;
                        if foot_x <= wl + 22.0 {
                            if self.desk.next_rand_f32() < 0.35 {
                                self.desk_perched_hwnd = None;
                                self.desk.state = MascotState::Fall;
                                self.desk_vx = -80.0;
                                self.desk_vy = -120.0;
                            } else {
                                self.desk_x = wl + 22.0 - win_w * 0.5;
                                self.desk.facing_right = true;
                                self.desk.impulse_antenna(-2.2);
                            }
                        } else if foot_x >= wr - 22.0 {
                            if self.desk.next_rand_f32() < 0.35 {
                                self.desk_perched_hwnd = None;
                                self.desk.state = MascotState::Fall;
                                self.desk_vx = 80.0;
                                self.desk_vy = -120.0;
                            } else {
                                self.desk_x = wr - 22.0 - win_w * 0.5;
                                self.desk.facing_right = false;
                                self.desk.impulse_antenna(2.2);
                            }
                        }
                    } else if self.desk_x <= min_win_x {
                        self.desk_x = min_win_x;
                        if cfg.window_perching && self.desk.next_rand_f32() < 0.36 {
                            self.desk.state = MascotState::ClimbWall;
                            self.desk_climb_side = -1;
                            self.desk.facing_right = false;
                            self.desk.state_timer = 0.0;
                        } else {
                            self.desk.facing_right = true;
                            self.desk.impulse_antenna(-2.2);
                        }
                    } else if self.desk_x >= max_win_x {
                        self.desk_x = max_win_x;
                        if cfg.window_perching && self.desk.next_rand_f32() < 0.36 {
                            self.desk.state = MascotState::ClimbWall;
                            self.desk_climb_side = 1;
                            self.desk.facing_right = true;
                            self.desk.state_timer = 0.0;
                        } else {
                            self.desk.facing_right = false;
                            self.desk.impulse_antenna(2.2);
                        }
                    }
                    moved = true;
                } else {
                    self.desk_vx *= 0.85;
                    self.desk_vy *= 0.85;
                }

                if moved {
                    cfg.desktop_x_frac = ((self.desk_x - prim_min_x) / (prim_max_x - prim_min_x).max(1.0)).clamp(0.0, 1.0);
                    vp_ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(self.desk_x, self.desk_y)));
                }
            }

            let vel_k = 1.0 - (-dt * 8.0).exp();
            self.desk.trail_vel += (Vec2::new(self.desk_vx, self.desk_vy) - self.desk.trail_vel) * vel_k;

            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
                .show(vp_ctx, |ui| {
                    let r = ui.max_rect();
                    let foot = Pos2::new(r.center().x, r.bottom() - 8.0);
                    let char_hit = Rect::from_min_size(
                        Pos2::new(foot.x - char_h * 0.48, foot.y - char_h),
                        Vec2::new(char_h * 0.96, char_h),
                    );

                    // Смещаем HUD и меню внутрь экрана, если Ости прижалась к левому/правому краю
                    let panel_shift_x = if self.desk_x < screen_l + 4.0 {
                        (screen_l + 4.0 - self.desk_x).min(char_pad_x)
                    } else if self.desk_x + win_w > screen_r - 4.0 {
                        -((self.desk_x + win_w) - (screen_r - 4.0)).min(char_pad_x)
                    } else {
                        0.0
                    };
                    let panel_cx = (r.center().x + panel_shift_x).clamp(r.left() + 114.0, r.right() - 114.0);
                    let hud_y = (foot.y - char_h - 46.0).max(r.top() + 42.0);
                    let hud_rect = Rect::from_center_size(Pos2::new(panel_cx, hud_y), Vec2::new(222.0, 74.0));
                    let menu_y = (foot.y - char_h - 78.0).max(r.top() + 78.0);
                    let menu_rect = Rect::from_center_size(Pos2::new(panel_cx, menu_y), Vec2::new(212.0, 150.0));

                    let ptr_opt = get_cursor_pos_screen()
                        .map(|(cx, cy)| Pos2::new(cx as f32 / vp_ppp - self.desk_x, cy as f32 / vp_ppp - self.desk_y))
                        .or_else(|| vp_ctx.input(|i| i.pointer.hover_pos()));

                    let over_char = ptr_opt.map(|p| char_hit.expand(10.0).contains(p)).unwrap_or(false);
                    let over_menu = self.desk_ctx_menu_open
                        && ptr_opt.map(|p| menu_rect.expand(10.0).contains(p)).unwrap_or(false);
                    let over_hud = self.desk_hud_open
                        && !self.desk_ctx_menu_open
                        && ptr_opt.map(|p| hud_rect.expand2(Vec2::new(10.0, 16.0)).contains(p)).unwrap_or(false);

                    // Динамический hover-мост от Ости к смещённому HUD/меню (без мёртвых зон у краёв)
                    let active_panel = if self.desk_ctx_menu_open { menu_rect } else { hud_rect };
                    let bridge_l = char_hit.center().x.min(panel_cx) - 54.0;
                    let bridge_r = char_hit.center().x.max(panel_cx) + 54.0;
                    let bridge = Rect::from_min_max(
                        Pos2::new(bridge_l, active_panel.bottom() - 4.0),
                        Pos2::new(bridge_r, char_hit.top() + 14.0),
                    );
                    let over_bridge = (self.desk_hud_open || self.desk_ctx_menu_open)
                        && ptr_opt.map(|p| bridge.contains(p)).unwrap_or(false);

                    let hovering_any = over_char || over_hud || over_menu || over_bridge;

                    let want_passthrough = !hovering_any && !self.desk_dragging;
                    if self.desk_passthrough != want_passthrough {
                        self.desk_passthrough = want_passthrough;
                        vp_ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(want_passthrough));
                    }

                    if self.desk_ctx_menu_open {
                        self.desk_hud_open = false;
                        if !hovering_any {
                            let left_at = *self.desk_hud_leave_at.get_or_insert_with(Instant::now);
                            if left_at.elapsed() >= Duration::from_millis(650) {
                                self.desk_ctx_menu_open = false;
                                self.desk_hud_leave_at = None;
                            }
                        } else {
                            self.desk_hud_leave_at = None;
                        }
                    } else if hovering_any && !self.desk_dragging {
                        self.desk_hud_open = true;
                        self.desk_hud_leave_at = None;
                    } else if self.desk_hud_open {
                        let left_at = *self.desk_hud_leave_at.get_or_insert_with(Instant::now);
                        if self.desk_dragging || left_at.elapsed() >= Duration::from_millis(280) {
                            self.desk_hud_open = false;
                            self.desk_hud_leave_at = None;
                        }
                    }

                    let resp = ui.interact(char_hit, ui.id().with("osti_desk_char_hit"), Sense::click_and_drag());
                    if resp.hovered() || self.desk_dragging {
                        vp_ctx.set_cursor_icon(if self.desk_dragging {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::PointingHand
                        });
                    }
                    if resp.drag_started() {
                        self.desk_dragging = true;
                        self.desk_hud_open = false;
                        self.desk_ctx_menu_open = false;
                        self.desk_perched_hwnd = None;
                        self.desk.air_bounce_t = 0.0;
                        if self.desk_passthrough {
                            self.desk_passthrough = false;
                            vp_ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(false));
                        }
                        if let Some((cx_px, cy_px)) = get_cursor_pos_screen() {
                            let cx = cx_px as f32 / vp_ppp;
                            let cy = cy_px as f32 / vp_ppp;
                            self.desk_drag_anchor = Vec2::new(cx - self.desk_x, cy - self.desk_y);
                        } else if let Some(lp) = resp.interact_pointer_pos() {
                            self.desk_drag_anchor = lp.to_vec2();
                        }
                    }
                    if resp.clicked() {
                        self.desk_ctx_menu_open = false;
                        self.desk.on_pet_click(cfg, is_playing);
                    }
                    if resp.double_clicked() {
                        actions.wake_app = true;
                    }
                    if resp.secondary_clicked() {
                        self.desk_ctx_menu_open = !self.desk_ctx_menu_open;
                        self.desk_hud_open = false;
                        self.desk_hud_leave_at = None;
                    }

                    self.desk.update_gaze_towards(dt, Pos2::new(foot.x, foot.y - char_h * 0.55), ptr_opt, hovering_any);
                    let want_jump = self.desk.step_ai(
                        dt,
                        cfg,
                        is_playing,
                        beat,
                        sub_bass,
                        tempo_mult,
                        hovering_any || self.desk_ctx_menu_open,
                        self.desk_dragging,
                        self.desk_perched_hwnd.is_some(),
                        cfg.throw_physics || cfg.window_perching,
                    );
                    if want_jump && !self.desk_dragging {
                        self.desk_perched_hwnd = None;
                        self.desk.state = MascotState::Jump;
                        self.desk.state_timer = 0.0;
                        self.desk_vy = -560.0;
                        self.desk_vx = if self.desk.facing_right { 120.0 } else { -120.0 };
                        self.desk.impulse_squash(1.24, 2.4);
                    }

                    let accessory = MascotAccessory::resolve(cfg.accessory, total_plays);
                    let drawn = paint_character(
                        &self.desk,
                        self.loaded_pack.as_ref(),
                        ui.painter(),
                        foot,
                        char_h,
                        cfg,
                        is_playing,
                        beat,
                        eq_bands,
                        accessory,
                    );
                    if (!self.desk_hud_open || !cfg.desktop_mini_player) && !self.desk_ctx_menu_open {
                        paint_effects(&self.desk, ui.painter(), Pos2::new(drawn.center().x, drawn.top()), r, cfg);
                    }

                    // Плавное анимированное контекстное меню по ПКМ (fade + slide-up + статус)
                    let show_menu = self.desk_ctx_menu_open && !self.desk_dragging;
                    let menu_a = smoothstep(vp_ctx.animate_bool_with_time(
                        egui::Id::new("osti_desk_ctx_menu_fade"),
                        show_menu,
                        0.14,
                    ));
                    if menu_a > 0.02 {
                        let pal = active_palette();
                        let draw_menu = menu_rect.translate(Vec2::new(0.0, (1.0 - menu_a) * 7.0));
                        let rnd = Rounding::same(13.0);
                        paint_soft_shadow(ui.painter(), draw_menu, rnd, 0.78 * menu_a);
                        ui.painter().rect(
                            draw_menu,
                            rnd,
                            ThemePalette::ca(pal.bg_bar, (246.0 * menu_a) as u8),
                            Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, (130.0 * menu_a) as u8)),
                        );

                        ui.painter().text(
                            Pos2::new(draw_menu.left() + 10.0, draw_menu.top() + 11.5),
                            egui::Align2::LEFT_CENTER,
                            format!("Ости · {}", self.desk.state.label_ru()),
                            font_bold(10.0),
                            c_text_gray().gamma_multiply(menu_a),
                        );

                        let draw_item = |ui: &mut egui::Ui, ir: Rect, id: &str, lbl: &str, danger: bool| -> bool {
                            let bresp = ui.interact(ir, ui.id().with(id), if show_menu { Sense::click() } else { Sense::hover() });
                            if show_menu && bresp.hovered() {
                                vp_ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let (bh, _, _) = animate_btn_feel(vp_ctx, &bresp, show_menu);
                            if bh > 0.02 {
                                let bg = if danger {
                                    Color32::from_rgba_unmultiplied(220, 68, 82, (bh * 125.0 * menu_a) as u8)
                                } else {
                                    ThemePalette::ca(pal.accent_neon, (bh * 72.0 * menu_a) as u8)
                                };
                                ui.painter().rect_filled(ir, Rounding::same(6.0), bg);
                            }
                            let fg = if danger {
                                lerp_color(Color32::from_rgb(245, 125, 135), Color32::WHITE, bh).gamma_multiply(menu_a)
                            } else {
                                lerp_color(c_text_muted(), Color32::WHITE, bh).gamma_multiply(menu_a)
                            };
                            ui.painter().text(ir.center(), egui::Align2::CENTER_CENTER, lbl, FontId::proportional(10.8), fg);
                            show_menu && bresp.clicked()
                        };

                        let pad = 7.0;
                        let top_off = 22.0;
                        let col_w = (draw_menu.width() - pad * 3.0) * 0.5;
                        let row_h = 21.0;
                        let cell = |row: usize, col: usize| -> Rect {
                            Rect::from_min_size(
                                Pos2::new(
                                    draw_menu.left() + pad + col as f32 * (col_w + pad),
                                    draw_menu.top() + top_off + row as f32 * (row_h + 4.0),
                                ),
                                Vec2::new(col_w, row_h),
                            )
                        };

                        let chat_r = Rect::from_min_size(
                            Pos2::new(draw_menu.left() + pad, draw_menu.top() + top_off),
                            Vec2::new(draw_menu.width() - pad * 2.0, row_h),
                        );
                        if draw_item(ui, chat_r, "dm_act_ai", "Чат с ИИ-маскотом", false) {
                            actions.wake_app = true;
                            actions.open_ai_chat = true;
                            self.desk_ctx_menu_open = false;
                        }

                        if draw_item(ui, cell(1, 0), "dm_act_sit", "Посидеть", false) {
                            self.desk.trigger_state(
                                if self.desk_perched_hwnd.is_some() { MascotState::SitEdge } else { MascotState::Sit },
                                6.5,
                            );
                            self.desk_ctx_menu_open = false;
                        }
                        if draw_item(ui, cell(1, 1), "dm_act_walk", "Погулять", false) {
                            self.desk.trigger_state(MascotState::Walk, 4.5);
                            self.desk_ctx_menu_open = false;
                        }
                        if draw_item(ui, cell(2, 0), "dm_act_jump", "Прыжок!", false) {
                            self.desk_perched_hwnd = None;
                            self.desk.air_bounce_t = 0.0;
                            self.desk.state = MascotState::Jump;
                            self.desk_vy = -560.0;
                            self.desk_vx = if self.desk.facing_right { 110.0 } else { -110.0 };
                            self.desk.impulse_squash(1.24, 2.4);
                            self.desk_ctx_menu_open = false;
                        }
                        if draw_item(ui, cell(2, 1), "dm_act_wave", "Помахать", false) {
                            self.desk.trigger_state(MascotState::Wave, 2.5);
                            if cfg.speech_bubbles {
                                self.desk.say("Привет~ ♪", 2.2);
                            }
                            self.desk_ctx_menu_open = false;
                        }
                        if draw_item(ui, cell(3, 0), "dm_act_sleep", "Спать", false) {
                            self.desk.pause_elapsed = 30.0;
                            self.desk.trigger_state(MascotState::Sleep, 12.0);
                            self.desk_ctx_menu_open = false;
                        }
                        if cfg.pack_id != BUILTIN_PROTO_ID {
                            if draw_item(ui, cell(3, 1), "dm_act_ed", "Редактор", false) {
                                actions.wake_app = true;
                                actions.open_editor = true;
                                self.desk_ctx_menu_open = false;
                            }
                        } else if draw_item(ui, cell(3, 1), "dm_act_wake", "Открыть плеер", false) {
                            actions.wake_app = true;
                            self.desk_ctx_menu_open = false;
                        }

                        let bot_r = Rect::from_min_size(
                            Pos2::new(draw_menu.left() + pad, draw_menu.top() + top_off + 4.0 * (row_h + 4.0)),
                            Vec2::new(draw_menu.width() - pad * 2.0, row_h),
                        );
                        if draw_item(ui, bot_r, "dm_act_off", "Убрать с рабочего стола", true) {
                            actions.disable_desktop_mode = true;
                            self.desk_ctx_menu_open = false;
                        }
                    }

                    // Стеклянный мини-плеер при наведении на Ости
                    let show_hud = cfg.desktop_mini_player
                        && self.desk_hud_open
                        && !self.desk_dragging
                        && !self.desk_ctx_menu_open;
                    let hud_a = smoothstep(vp_ctx.animate_bool_with_time(
                        egui::Id::new("osti_desk_hud_fade"),
                        show_hud,
                        0.15,
                    ));
                    if hud_a > 0.02 {
                        let pal = active_palette();
                        let draw_hud = hud_rect.translate(Vec2::new(0.0, (1.0 - hud_a) * 8.0));
                        let rnd = Rounding::same(14.0);
                        paint_soft_shadow(ui.painter(), draw_hud, rnd, 0.72 * hud_a);
                        ui.painter().rect(
                            draw_hud,
                            rnd,
                            ThemePalette::ca(pal.bg_bar, (242.0 * hud_a) as u8),
                            Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, (125.0 * hud_a) as u8)),
                        );

                        let (title_s, prov_rgb, liked, can_like) = match &track {
                            Some(t) => (
                                format!("{} — {}", t.title, t.artist),
                                t.provider_rgb,
                                t.liked,
                                t.can_like,
                            ),
                            None => ("Ostinato · Ости".to_string(), pal.accent_neon, false, false),
                        };
                        let top_y = draw_hud.top() + 18.0;
                        ui.painter().circle_filled(
                            Pos2::new(draw_hud.left() + 14.0, top_y),
                            3.4,
                            ThemePalette::ca(prov_rgb, (245.0 * hud_a) as u8),
                        );
                        ui.painter().text(
                            Pos2::new(draw_hud.left() + 24.0, top_y),
                            egui::Align2::LEFT_CENTER,
                            truncate_ellipsis(&title_s, 23),
                            font_bold(11.4),
                            Color32::from_white_alpha((248.0 * hud_a) as u8),
                        );

                        let wake_r = Rect::from_center_size(Pos2::new(draw_hud.right() - 16.0, top_y), Vec2::splat(20.0));
                        let wake_resp = ui.interact(wake_r, ui.id().with("dm_wake"), Sense::click());
                        if wake_resp.hovered() {
                            vp_ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let (wh, _, _) = animate_btn_feel(vp_ctx, &wake_resp, true);
                        if wh > 0.02 {
                            ui.painter().circle_filled(wake_r.center(), 9.5, Color32::from_white_alpha((wh * 32.0 * hud_a) as u8));
                        }
                        ui.painter().text(
                            wake_r.center(),
                            egui::Align2::CENTER_CENTER,
                            "↗",
                            font_bold(11.5),
                            lerp_color(c_text_muted(), Color32::WHITE, wh).gamma_multiply(hud_a),
                        );
                        if wake_resp.clicked() {
                            actions.wake_app = true;
                        }

                        let cy = draw_hud.bottom() - 22.0;
                        let cx = draw_hud.center().x;

                        let draw_mini_ctrl = |ui: &mut egui::Ui, id: &str, center: Pos2, rad: f32, primary: bool, kind: u8| -> bool {
                            let br = Rect::from_center_size(center, Vec2::splat(rad * 2.0));
                            let bresp = ui.interact(br, ui.id().with(id), Sense::click());
                            if bresp.hovered() {
                                vp_ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let (bh, bp, _) = animate_btn_feel(vp_ctx, &bresp, true);
                            let dr = rad + bh * 1.1 - bp * 1.4;
                            let bg = if primary {
                                lerp_color(c_neon(), Color32::WHITE, 0.08 + bh * 0.16).gamma_multiply(hud_a)
                            } else {
                                lerp_color(
                                    ThemePalette::ca(pal.bg_widget, (175.0 * hud_a) as u8),
                                    ThemePalette::ca(pal.bg_hover, (235.0 * hud_a) as u8),
                                    bh,
                                )
                            };
                            ui.painter().circle_filled(center, dr, bg);
                            let lum = 0.299 * pal.accent_neon.0 as f32 + 0.587 * pal.accent_neon.1 as f32 + 0.114 * pal.accent_neon.2 as f32;
                            let fg = if primary {
                                (if lum > 175.0 { Color32::from_rgb(14, 15, 20) } else { Color32::WHITE }).gamma_multiply(hud_a)
                            } else {
                                lerp_color(c_text_pri(), Color32::WHITE, bh).gamma_multiply(hud_a)
                            };
                            let p = ui.painter();
                            match kind {
                                0 => {
                                    p.rect_filled(Rect::from_center_size(Pos2::new(center.x - 4.2, center.y), Vec2::new(1.8, 8.6)), Rounding::same(0.8), fg);
                                    p.add(egui::Shape::convex_polygon(
                                        vec![Pos2::new(center.x + 4.4, center.y - 4.4), Pos2::new(center.x + 4.4, center.y + 4.4), Pos2::new(center.x - 2.2, center.y)],
                                        fg, Stroke::NONE,
                                    ));
                                }
                                1 => {
                                    if is_playing {
                                        p.rect_filled(Rect::from_center_size(Pos2::new(center.x - 3.0, center.y), Vec2::new(2.5, 10.0)), Rounding::same(1.0), fg);
                                        p.rect_filled(Rect::from_center_size(Pos2::new(center.x + 3.0, center.y), Vec2::new(2.5, 10.0)), Rounding::same(1.0), fg);
                                    } else {
                                        p.add(egui::Shape::convex_polygon(
                                            vec![Pos2::new(center.x - 2.6, center.y - 5.2), Pos2::new(center.x - 2.6, center.y + 5.2), Pos2::new(center.x + 5.8, center.y)],
                                            fg, Stroke::NONE,
                                        ));
                                    }
                                }
                                2 => {
                                    p.rect_filled(Rect::from_center_size(Pos2::new(center.x + 4.2, center.y), Vec2::new(1.8, 8.6)), Rounding::same(0.8), fg);
                                    p.add(egui::Shape::convex_polygon(
                                        vec![Pos2::new(center.x - 4.4, center.y - 4.4), Pos2::new(center.x - 4.4, center.y + 4.4), Pos2::new(center.x + 2.2, center.y)],
                                        fg, Stroke::NONE,
                                    ));
                                }
                                _ => {
                                    let hc = if liked {
                                        c_neon().gamma_multiply(hud_a)
                                    } else if can_like {
                                        fg
                                    } else {
                                        c_text_gray().gamma_multiply(hud_a * 0.5)
                                    };
                                    p.circle_filled(Pos2::new(center.x - 2.4, center.y - 1.4), 2.7, hc);
                                    p.circle_filled(Pos2::new(center.x + 2.4, center.y - 1.4), 2.7, hc);
                                    p.add(egui::Shape::convex_polygon(
                                        vec![Pos2::new(center.x - 5.0, center.y - 0.2), Pos2::new(center.x + 5.0, center.y - 0.2), Pos2::new(center.x, center.y + 5.2)],
                                        hc, Stroke::NONE,
                                    ));
                                }
                            }
                            bresp.clicked()
                        };

                        if draw_mini_ctrl(ui, "dm_prev", Pos2::new(cx - 56.0, cy), 14.0, false, 0) {
                            actions.prev_track = true;
                        }
                        if draw_mini_ctrl(ui, "dm_play", Pos2::new(cx - 14.0, cy), 17.5, true, 1) {
                            actions.toggle_play = true;
                        }
                        if draw_mini_ctrl(ui, "dm_next", Pos2::new(cx + 28.0, cy), 14.0, false, 2) {
                            actions.next_track = true;
                        }
                        if draw_mini_ctrl(ui, "dm_like", Pos2::new(cx + 66.0, cy), 13.5, false, 3) && can_like {
                            actions.toggle_like = true;
                        }

                        if let Some(t_snap) = &track {
                            let prog = t_snap.progress.clamp(0.0, 1.0);
                            let bar_r = Rect::from_min_max(
                                Pos2::new(draw_hud.left() + 14.0, draw_hud.bottom() - 3.5),
                                Pos2::new(draw_hud.right() - 14.0, draw_hud.bottom() - 1.3),
                            );
                            ui.painter().rect_filled(
                                bar_r,
                                Rounding::same(1.1),
                                Color32::from_white_alpha((22.0 * hud_a) as u8),
                            );
                            let fw = bar_r.width() * prog;
                            if fw > 1.5 {
                                ui.painter().rect_filled(
                                    Rect::from_min_size(bar_r.min, Vec2::new(fw, bar_r.height())),
                                    Rounding::same(1.1),
                                    c_neon().gamma_multiply(hud_a),
                                );
                            }
                        }
                    }
                });

            let ms = if self.desk_dragging
                || matches!(
                    self.desk.state,
                    MascotState::Fall | MascotState::Jump | MascotState::Bounce | MascotState::Run | MascotState::ClimbWall | MascotState::ClimbCeiling
                )
                || self.desk.land_ring_t > 0.0
                || self.desk.air_bounce_t > 0.0
                || (self.desk_hud_open && is_playing)
            {
                16
            } else if self.desk.ai_banner.is_some() || self.desk.state == MascotState::Walk || (is_playing && cfg.beat_reactive) || self.desk_hud_open || self.desk_ctx_menu_open {
                28
            } else if is_playing {
                45
            } else if self.desk.state == MascotState::Sleep {
                120
            } else {
                72
            };
            vp_ctx.request_repaint_after(Duration::from_millis(ms));
        });

        actions
    }
}

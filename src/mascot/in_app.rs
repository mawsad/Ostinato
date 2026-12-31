use crate::mascot::audiobot::{paint_character, paint_effects};
use crate::mascot::state::{MascotAccessory, MascotState, BUILTIN_PROTO_ID};
use crate::mascot::{MascotActions, MascotEngine};
use crate::models::{c_neon, c_text_gray, c_text_muted, MascotConfig};
use crate::theme::{active_palette, font_bold, paint_soft_shadow, ThemePalette};
use crate::ui_widgets::{animate_btn_feel, lerp_color, smoothstep};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use std::time::Duration;

impl MascotEngine {
    /// Рендер живого маскота ВНУТРИ сцены плеера Ostinato
    /// (независимое поведение, 2nd-order пружины, бросок с отскоками, плавное ПКМ-меню)
    #[allow(clippy::too_many_arguments)]
    pub fn render_in_app(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        stage_rect: Rect,
        cfg: &mut MascotConfig,
        is_playing: bool,
        beat: f32,
        sub_bass: f32,
        eq_bands: [f32; 3],
        total_plays: usize,
    ) -> MascotActions {
        let mut actions = MascotActions::default();
        if !cfg.enabled || !cfg.show_in_app || stage_rect.width() < 180.0 || stage_rect.height() < 180.0 {
            return actions;
        }
        self.ensure_pack_loaded(ctx, &cfg.pack_id);
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        self.tempo.update(ctx.cumulative_pass_nr(), beat, is_playing, dt);
        let tempo_mult = self.tempo.tempo_mult;

        let char_h = (114.0 * cfg.scale.clamp(0.55, 1.75)).clamp(64.0, 210.0);
        let margin_x = (char_h * 0.44).max(46.0);
        let min_x = stage_rect.left() + margin_x;
        let max_x = (stage_rect.right() - margin_x).max(min_x + 1.0);
        let floor_y = stage_rect.bottom() - 12.0;
        let max_up = -(stage_rect.height() - char_h - 24.0).max(0.0);

        let mut x = min_x + (max_x - min_x) * self.app_x_frac.clamp(0.0, 1.0);
        let mut y = (floor_y + self.app_y_offset).clamp(stage_rect.top() + char_h, floor_y);

        if !self.app_dragging {
            if self.app_y_offset < -0.5
                || matches!(self.app.state, MascotState::Fall | MascotState::Jump)
                || self.app.air_bounce_t > 0.0
            {
                if self.app.air_bounce_t <= 0.0 {
                    if self.app_vy >= 0.0 && self.app.state == MascotState::Jump {
                        self.app.state = MascotState::Fall;
                    } else if self.app.state != MascotState::Jump {
                        self.app.state = MascotState::Fall;
                    }
                }
                self.app_vy += 1280.0 * dt;
                self.app_y_offset += self.app_vy * dt;
                x += self.app_vx * dt;
                self.app_vx *= 0.985;

                if self.app_y_offset < max_up {
                    self.app_y_offset = max_up;
                    if self.app_vy < -80.0 && cfg.throw_physics {
                        self.app_vy = -self.app_vy * 0.42;
                        self.app.impulse_squash(0.78, 2.5);
                        self.app.bounce_flash = 0.85;
                        self.app.spawn_particle(3, 18.0);
                    } else {
                        self.app_vy = 0.0;
                    }
                }

                if cfg.throw_physics {
                    if x < min_x {
                        x = min_x;
                        if self.app_vx.abs() > 140.0 {
                            self.app_vx = -self.app_vx * 0.56;
                            self.app.facing_right = true;
                            self.app.trigger_air_bounce(1.0);
                        } else {
                            self.app_vx = 0.0;
                        }
                    } else if x > max_x {
                        x = max_x;
                        if self.app_vx.abs() > 140.0 {
                            self.app_vx = -self.app_vx * 0.56;
                            self.app.facing_right = false;
                            self.app.trigger_air_bounce(-1.0);
                        } else {
                            self.app_vx = 0.0;
                        }
                    }
                } else {
                    x = x.clamp(min_x, max_x);
                }

                if self.app_y_offset >= 0.0 {
                    self.app_y_offset = 0.0;
                    let hard_hit = self.app_vy > 520.0;
                    self.app_vy = 0.0;
                    self.app_vx = 0.0;
                    self.app.air_bounce_t = 0.0;
                    self.app.impulse_squash(if hard_hit { 0.68 } else { 0.76 }, if hard_hit { 3.6 } else { 2.0 });
                    self.app.land_ring_t = 0.02;
                    if hard_hit && cfg.throw_physics {
                        self.app.bounce_flash = 1.0;
                        self.app.trigger_state(MascotState::Bounce, 0.52);
                        self.app.spawn_particle(4, 22.0);
                    } else {
                        self.app.state = if is_playing { MascotState::Dance } else { MascotState::Idle };
                        self.app.state_timer = 0.0;
                    }
                }
            } else if matches!(self.app.state, MascotState::Walk | MascotState::Run) && !self.app_ctx_menu_open {
                let base_spd = if self.app.state == MascotState::Run { 112.0 } else { 52.0 };
                let speed = base_spd * cfg.scale.clamp(0.7, 1.4);
                let signed = if self.app.facing_right { speed } else { -speed };
                x += signed * dt;
                self.app_vx = signed;
                if x <= min_x {
                    x = min_x;
                    self.app.facing_right = true;
                    self.app.impulse_antenna(-2.2);
                } else if x >= max_x {
                    x = max_x;
                    self.app.facing_right = false;
                    self.app.impulse_antenna(2.2);
                }
            } else {
                self.app_vx *= 0.85;
            }
            self.app_x_frac = ((x - min_x) / (max_x - min_x).max(1.0)).clamp(0.0, 1.0);
            y = floor_y + self.app_y_offset;
        }

        if !self.app_x_frac.is_finite() {
            self.app_x_frac = 0.5;
        }
        if !self.app_y_offset.is_finite() || !self.app_vx.is_finite() || !self.app_vy.is_finite() {
            self.app_y_offset = 0.0;
            self.app_vx = 0.0;
            self.app_vy = 0.0;
        }
        let vel_k = 1.0 - (-dt * 8.0).exp();
        self.app.trail_vel += (Vec2::new(self.app_vx, self.app_vy) - self.app.trail_vel) * vel_k;

        let hit_rect = Rect::from_min_size(
            Pos2::new(x - char_h * 0.48, y - char_h),
            Vec2::new(char_h * 0.96, char_h),
        );
        let resp = ui.interact(hit_rect, ui.id().with("osti_app_mascot_hit"), Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(if resp.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::PointingHand
            });
        }

        if resp.drag_started() {
            self.app_dragging = true;
            self.app_ctx_menu_open = false;
            self.app_vx = 0.0;
            self.app_vy = 0.0;
            self.app.air_bounce_t = 0.0;
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            x = (x + d.x).clamp(min_x, max_x);
            self.app_x_frac = ((x - min_x) / (max_x - min_x).max(1.0)).clamp(0.0, 1.0);
            self.app_y_offset = (self.app_y_offset + d.y).clamp(max_up, 0.0);
            let inst_vx = (d.x / dt.max(0.008)).clamp(-720.0, 720.0);
            let inst_vy = (d.y / dt.max(0.008)).clamp(-720.0, 720.0);
            self.app_vx = self.app_vx * 0.55 + inst_vx * 0.45;
            self.app_vy = self.app_vy * 0.55 + inst_vy * 0.45;
            self.app.shake_energy = (self.app.shake_energy + d.length() * 0.020).min(1.8);
            self.app.check_shake_surprise(cfg.speech_bubbles);
            y = floor_y + self.app_y_offset;
        }
        if resp.drag_stopped() {
            self.app_dragging = false;
            if !cfg.throw_physics {
                self.app_vx = 0.0;
                self.app_vy = 0.0;
            }
            if self.app_y_offset < -4.0 || (cfg.throw_physics && self.app_vy < -140.0) {
                self.app.state = if self.app_vy < -140.0 { MascotState::Jump } else { MascotState::Fall };
                if !cfg.throw_physics {
                    self.app_vy = 0.0;
                }
            } else if self.app.state != MascotState::Surprised {
                self.app.state = if is_playing { MascotState::Dance } else { MascotState::Idle };
            }
        }
        if resp.clicked() {
            self.app_ctx_menu_open = false;
            self.app.on_pet_click(cfg, is_playing);
        }
        if resp.secondary_clicked() {
            self.app_ctx_menu_open = !self.app_ctx_menu_open;
        }

        let ptr_app = ctx.input(|i| i.pointer.hover_pos());
        self.app.update_gaze_towards(dt, Pos2::new(x, y - char_h * 0.55), ptr_app, resp.hovered());
        let want_jump = self.app.step_ai(
            dt,
            cfg,
            is_playing,
            beat,
            sub_bass,
            tempo_mult,
            resp.hovered() || self.app_ctx_menu_open,
            self.app_dragging,
            false,
            cfg.throw_physics,
        );
        if want_jump && !self.app_dragging && self.app_y_offset >= -1.0 {
            self.app.state = MascotState::Jump;
            self.app.state_timer = 0.0;
            self.app_vy = -440.0;
            self.app_vx = if self.app.facing_right { 95.0 } else { -95.0 };
            self.app.impulse_squash(1.24, 2.4);
        }

        let accessory = MascotAccessory::resolve(cfg.accessory, total_plays);
        let drawn = paint_character(
            &self.app,
            self.loaded_pack.as_ref(),
            ui.painter(),
            Pos2::new(x, y),
            char_h,
            cfg,
            is_playing,
            beat,
            eq_bands,
            accessory,
        );
        if !self.app_ctx_menu_open {
            paint_effects(&self.app, ui.painter(), Pos2::new(drawn.center().x, drawn.top()), stage_rect, cfg);
        }
        if self.app.ai_banner.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(28));
        }

        // Плавное анимированное ПКМ-меню (fade + slide-up + индикатор текущего действия)
        let menu_a = smoothstep(ctx.animate_bool_with_time(
            egui::Id::new("osti_app_ctx_menu_fade"),
            self.app_ctx_menu_open,
            0.14,
        ));
        if menu_a > 0.02 {
            let menu_w = 200.0_f32;
            let menu_h = 146.0_f32;
            let mx = x.clamp(stage_rect.left() + menu_w * 0.5 + 8.0, stage_rect.right() - menu_w * 0.5 - 8.0);
            let my = (drawn.top() - menu_h * 0.5 - 10.0).max(stage_rect.top() + menu_h * 0.5 + 8.0);
            let menu_r = Rect::from_center_size(Pos2::new(mx, my + (1.0 - menu_a) * 6.0), Vec2::new(menu_w, menu_h));
            let pal = active_palette();
            paint_soft_shadow(ui.painter(), menu_r, Rounding::same(12.0), 0.72 * menu_a);
            ui.painter().rect(
                menu_r,
                Rounding::same(12.0),
                ThemePalette::ca(pal.bg_bar, (244.0 * menu_a) as u8),
                Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, (120.0 * menu_a) as u8)),
            );

            ui.painter().text(
                Pos2::new(menu_r.left() + 10.0, menu_r.top() + 11.5),
                egui::Align2::LEFT_CENTER,
                format!("Ости · {}", self.app.state.label_ru()),
                font_bold(10.0),
                c_text_gray().gamma_multiply(menu_a),
            );

            let mut close_menu = false;
            let interactive = self.app_ctx_menu_open;
            let draw_item = |ui: &mut egui::Ui, r: Rect, id: &str, lbl: &str, danger: bool| -> bool {
                let ir = ui.interact(r, ui.id().with(id), if interactive { Sense::click() } else { Sense::hover() });
                if interactive && ir.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let (h, _, _) = animate_btn_feel(ctx, &ir, interactive);
                if h > 0.02 {
                    let fill = if danger {
                        Color32::from_rgba_unmultiplied(220, 68, 82, (h * 110.0 * menu_a) as u8)
                    } else {
                        ThemePalette::ca(pal.accent_neon, (h * 68.0 * menu_a) as u8)
                    };
                    ui.painter().rect_filled(r, Rounding::same(6.0), fill);
                }
                let fg = if danger {
                    lerp_color(Color32::from_rgb(240, 120, 130), Color32::WHITE, h).gamma_multiply(menu_a)
                } else {
                    lerp_color(c_text_muted(), Color32::WHITE, h).gamma_multiply(menu_a)
                };
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, lbl, FontId::proportional(10.8), fg);
                interactive && ir.clicked()
            };

            let pad = 7.0;
            let top_off = 22.0;
            let col_w = (menu_r.width() - pad * 3.0) * 0.5;
            let row_h = 20.5;
            let cell = |row: usize, col: usize| -> Rect {
                Rect::from_min_size(
                    Pos2::new(
                        menu_r.left() + pad + col as f32 * (col_w + pad),
                        menu_r.top() + top_off + row as f32 * (row_h + 4.0),
                    ),
                    Vec2::new(col_w, row_h),
                )
            };

            let chat_r = Rect::from_min_size(
                Pos2::new(menu_r.left() + pad, menu_r.top() + top_off),
                Vec2::new(menu_r.width() - pad * 2.0, row_h),
            );
            if draw_item(ui, chat_r, "am_ai_chat", "Чат с ИИ-маскотом", false) {
                actions.open_ai_chat = true;
                close_menu = true;
            }

            if draw_item(ui, cell(1, 0), "am_sit", "Посидеть", false) {
                self.app.trigger_state(MascotState::Sit, 6.0);
                close_menu = true;
            }
            if draw_item(ui, cell(1, 1), "am_walk", "Погулять", false) {
                self.app.trigger_state(MascotState::Walk, 4.5);
                close_menu = true;
            }
            if draw_item(ui, cell(2, 0), "am_jump", "Прыжок!", false) {
                self.app.state = MascotState::Jump;
                self.app.air_bounce_t = 0.0;
                self.app_vy = -460.0;
                self.app.impulse_squash(1.24, 2.4);
                close_menu = true;
            }
            if draw_item(ui, cell(2, 1), "am_wave", "Помахать", false) {
                self.app.trigger_state(MascotState::Wave, 2.4);
                if cfg.speech_bubbles {
                    self.app.say("Привет~ ♪", 2.2);
                }
                close_menu = true;
            }
            if draw_item(ui, cell(3, 0), "am_sleep", "Спать", false) {
                self.app.pause_elapsed = 30.0;
                self.app.trigger_state(MascotState::Sleep, 12.0);
                close_menu = true;
            }
            if draw_item(ui, cell(3, 1), "am_desk", if cfg.desktop_mode { "С десктопа" } else { "На десктоп" }, false) {
                cfg.desktop_mode = !cfg.desktop_mode;
                actions.config_changed = true;
                close_menu = true;
            }

            let bot_r = Rect::from_min_size(
                Pos2::new(menu_r.left() + pad, menu_r.top() + top_off + 4.0 * (row_h + 4.0)),
                Vec2::new(menu_r.width() - pad * 2.0, row_h),
            );
            let is_custom = cfg.pack_id != BUILTIN_PROTO_ID;
            if is_custom {
                let half = (bot_r.width() - pad) * 0.5;
                let left_b = Rect::from_min_size(bot_r.min, Vec2::new(half, row_h));
                let right_b = Rect::from_min_size(Pos2::new(bot_r.left() + half + pad, bot_r.top()), Vec2::new(half, row_h));
                if draw_item(ui, left_b, "am_ed", "Редактор", false) {
                    actions.open_editor = true;
                    close_menu = true;
                }
                if draw_item(ui, right_b, "am_hide", "Скрыть", true) {
                    cfg.show_in_app = false;
                    actions.config_changed = true;
                    close_menu = true;
                }
            } else if draw_item(ui, bot_r, "am_hide_full", "Скрыть внутри окна", true) {
                cfg.show_in_app = false;
                actions.config_changed = true;
                close_menu = true;
            }

            if self.app_ctx_menu_open && ctx.input(|i| i.pointer.primary_clicked() || i.pointer.secondary_clicked()) {
                if let Some(p) = ptr_app {
                    if !menu_r.contains(p) && !hit_rect.contains(p) {
                        close_menu = true;
                    }
                }
            }
            if close_menu {
                self.app_ctx_menu_open = false;
            }
        }

        if self.is_loading_pack() {
            let dot_a = ((ctx.input(|i| i.time) as f32 * 5.0).sin() * 0.5 + 0.5) * 200.0;
            ui.painter().text(
                Pos2::new(drawn.center().x, drawn.top() - 8.0),
                egui::Align2::CENTER_CENTER,
                "Загрузка...",
                font_bold(9.5),
                c_neon().gamma_multiply(smoothstep(dot_a / 200.0)),
            );
        }

        if ctx.input(|i| i.viewport().focused.unwrap_or(true)) {
            let ms = if self.app_dragging
                || matches!(self.app.state, MascotState::Fall | MascotState::Jump | MascotState::Bounce | MascotState::Run)
                || self.app.land_ring_t > 0.0
                || self.app.air_bounce_t > 0.0
            {
                16
            } else if (is_playing && cfg.beat_reactive) || self.app.state == MascotState::Walk || resp.hovered() || menu_a > 0.02 {
                28
            } else if is_playing {
                45
            } else if self.app.state == MascotState::Sleep {
                120
            } else {
                68
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        }

        actions
    }
}

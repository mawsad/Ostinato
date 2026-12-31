use super::{OstinatoApp, WaveCarouselCard};
use crate::audio::{AudioCmd, FFT_BANDS};
use crate::black_hole::{build_black_hole_shape, create_black_hole_noise_texture, srgb_u8_norm, srgb_u8_to_linear, BlackHoleUniforms};
use crate::models::*;
use crate::theme::*;
use crate::ui_widgets::*;
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Sense, Stroke, Vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone)]
struct KaraokeLayoutCache {
    key: (String, usize, i32, i32),
    widths: Vec<f32>,
    heights: Vec<f32>,
    centers: Vec<f32>,
}

impl OstinatoApp {
    fn ensure_black_hole_textures(&mut self, ctx: &egui::Context, full_r: egui::Rect) -> (egui::TextureId, egui::TextureId, [i32; 2]) {
        if self.bh_noise_tex.is_none() {
            self.bh_noise_tex = Some(create_black_hole_noise_texture(ctx));
        }
        let ppp = ctx.pixels_per_point().max(1.0);
        let want_w = ((full_r.width() * ppp * 0.52).round() as usize).clamp(160, 1024);
        let want_h = ((full_r.height() * ppp * 0.52).round() as usize).clamp(120, 640);
        let need_alloc = self.bh_fbo_tex.is_none()
            || self.bh_fbo_size[0].abs_diff(want_w) > 8
            || self.bh_fbo_size[1].abs_diff(want_h) > 8;
        if need_alloc {
            let blank = egui::ColorImage::new([want_w, want_h], Color32::TRANSPARENT);
            self.bh_fbo_tex = Some(ctx.load_texture("os_bh_fbo_rt", blank, egui::TextureOptions::LINEAR));
            self.bh_fbo_size = [want_w, want_h];
        }
        let noise_id = self
            .bh_noise_tex
            .as_ref()
            .map(|t| t.id())
            .unwrap_or(egui::TextureId::default());
        let fbo_id = self
            .bh_fbo_tex
            .as_ref()
            .map(|t| t.id())
            .unwrap_or(egui::TextureId::default());
        (noise_id, fbo_id, [self.bh_fbo_size[0] as i32, self.bh_fbo_size[1] as i32])
    }

    #[allow(clippy::too_many_arguments)]
    fn make_black_hole_uniforms(
        &mut self,
        ctx: &egui::Context,
        full_r: egui::Rect,
        center: egui::Pos2,
        cover_side: f32,
        glow_pal: ThemePalette,
        brightness: f32,
        alpha_k: f32,
        real_time: f32,
        beat: f32,
        bg_tex_id: Option<egui::TextureId>,
        bg_alpha: f32,
        opaque_bg: bool,
    ) -> BlackHoleUniforms {
        let (noise_tex_id, fbo_tex_id, fbo_size) = self.ensure_black_hole_textures(ctx, full_r);
        let w = full_r.width().max(1.0);
        let h = full_r.height().max(1.0);
        let cx = ((center.x - full_r.left()) / w).clamp(0.0, 1.0);
        let cy = (1.0 - (center.y - full_r.top()) / h).clamp(0.0, 1.0);
        BlackHoleUniforms {
            center_uv: [cx, cy],
            aspect: w / h,
            cover_radius: (cover_side * 0.5) / h,
            scale: glow_pal.stage_glow_scale.clamp(0.50, 1.90),
            brightness,
            time: self.bh_time,
            real_time,
            alpha: alpha_k,
            beat,
            bass: self.bh_bass,
            mid: self.bh_mid,
            high: self.bh_high,
            energy: self.bh_energy,
            shockwaves: self.bh_shockwaves,
            fft: self.smooth_fft,
            accent_neon: srgb_u8_to_linear(glow_pal.accent_neon),
            accent_bright: srgb_u8_to_linear(glow_pal.accent_bright),
            accent_deep: srgb_u8_to_linear(glow_pal.accent_deep),
            bg_main: srgb_u8_norm(glow_pal.bg_main),
            physics_color: if glow_pal.bh_physics_color { 1.0 } else { 0.0 },
            lensing: glow_pal.bh_lensing.clamp(0.0, 1.5),
            bg_tex_id,
            bg_alpha,
            opaque_bg: if opaque_bg { 1.0 } else { 0.0 },
            noise_tex_id,
            fbo_tex_id,
            fbo_size,
        }
    }

    pub(super) fn render_clickable_artists_row(
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        id_prefix: &str,
        prov: TrackProvider,
        artists: &[ArtistItem],
        fallback_text: &str,
        font_sz: f32,
        max_w: f32,
        alpha_k: f32,
        can_click: bool,
    ) -> Option<ArtistItem> {
        let font = FontId::proportional(font_sz);
        let show_dot = can_click && prov != TrackProvider::Local;

        let list: Vec<ArtistItem> = if !artists.is_empty() {
            artists.to_vec()
        } else {
            vec![ArtistItem {
                id: String::new(),
                name: fallback_text.to_string(),
            }]
        };

        let comma_w = ui.fonts(|f| f.layout_no_wrap(", ".into(), font.clone(), Color32::WHITE).size().x);
        let mut widths: Vec<f32> = Vec::with_capacity(list.len());
        let mut labels: Vec<String> = Vec::with_capacity(list.len());
        let budget = (max_w - if show_dot { 18.0 } else { 0.0 }).max(80.0);
        let per_cap = ((budget / list.len().max(1) as f32) / (font_sz * 0.52)).max(12.0) as usize;

        let mut total_w = 0.0_f32;
        for (i, a) in list.iter().enumerate() {
            let lbl = truncate_ellipsis(&a.name, per_cap.max(26));
            let w = ui.fonts(|f| f.layout_no_wrap(lbl.clone(), font.clone(), Color32::WHITE).size().x);
            if i > 0 {
                total_w += comma_w;
            }
            total_w += w;
            widths.push(w);
            labels.push(lbl);
        }
        let full_w = (total_w + if show_dot { 14.0 } else { 0.0 }).min(max_w);
        let (row_r, _) = ui.allocate_exact_size(Vec2::new(full_w + 8.0, font_sz + 8.0), Sense::hover());

        let mut x = row_r.center().x - (total_w + if show_dot { 14.0 } else { 0.0 }) * 0.5;
        let cy = row_r.center().y;
        let mut clicked: Option<ArtistItem> = None;

        for (i, (a, (lbl, w))) in list.iter().zip(labels.into_iter().zip(widths.into_iter())).enumerate() {
            if i > 0 {
                ui.painter().text(
                    egui::pos2(x, cy),
                    egui::Align2::LEFT_CENTER,
                    ", ",
                    font.clone(),
                    c_text_gray().gamma_multiply(alpha_k),
                );
                x += comma_w;
            }
            let item_r = egui::Rect::from_min_size(
                egui::pos2(x - 1.0, row_r.top()),
                Vec2::new(w + 2.0, row_r.height()),
            );
            let resp = ui.interact(
                item_r,
                ui.id().with((id_prefix, i, &a.name)),
                if can_click { Sense::click() } else { Sense::hover() },
            );
            if can_click && resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let hov_t = smoothstep(ctx.animate_bool_with_time(resp.id.with("ah"), can_click && resp.hovered(), 0.14));
            let col = lerp_color(c_text_muted(), Color32::WHITE, hov_t).gamma_multiply(alpha_k);
            ui.painter().text(egui::pos2(x, cy), egui::Align2::LEFT_CENTER, lbl, font.clone(), col);
            if hov_t > 0.04 {
                let uy = cy + font_sz * 0.5 + 1.0;
                ui.painter().line_segment(
                    [egui::pos2(x, uy), egui::pos2(x + w, uy)],
                    Stroke::new(1.0_f32, Color32::from_white_alpha((hov_t * 175.0 * alpha_k) as u8)),
                );
            }
            if can_click && resp.clicked() {
                clicked = Some(a.clone());
            }
            x += w;
        }

        if show_dot {
            ui.painter().circle_filled(
                egui::pos2(x + 8.0, cy + 0.5),
                3.1,
                ThemePalette::ca(prov.badge_rgb(), (255.0 * alpha_k) as u8),
            );
        }

        clicked
    }

    pub(super) fn render_fullscreen_karaoke(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, anim: f32) {
        let pal = active_palette();
        let full_r = ui.max_rect();
        let beat = if self.config.beat_reactive { self.smooth_beat } else { 0.0 };
        let alpha_k = smoothstep(anim);
        let slide_y = (1.0 - alpha_k) * 20.0;

        // Адаптивный масштаб: 1.0 на компактном окне (~1060×640) и плавный рост до ~1.6-1.95x на 1080p/1440p/4K
        let k_scale = ((full_r.width() / 1060.0).min(full_r.height() / 640.0)).clamp(0.86, 2.0);
        let ks_sqrt = k_scale.sqrt();

        if let Some(bg_g) = &self.skin_assets.bg_tex {
            let flash = if pal.beat_mode == 2 { beat * 0.10 } else { 0.0 };
            let a = ((pal.bg_image_alpha * 0.6 + flash).clamp(0.0, 1.0) * 255.0 * alpha_k) as u8;
            egui::Image::from_texture(bg_g.current_texture(ctx))
                .tint(Color32::from_white_alpha(a))
                .paint_at(ui, full_r);
        }
        ui.painter().rect_filled(full_r, Rounding::ZERO, ThemePalette::ca(pal.bg_void, (178.0 * alpha_k) as u8));
        let karaoke_bg_painter = ui.painter().with_clip_rect(full_r);
        let karaoke_glow_slot = karaoke_bg_painter.add(egui::Shape::Noop);

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_lyrics = false;
        }

        let close_sz = (34.0 * ks_sqrt).clamp(32.0, 44.0);
        ui.add_space(14.0 * ks_sqrt + slide_y);
        ui.horizontal(|ui| {
            let drag_w = (ui.available_width() - close_sz - 34.0).max(40.0);
            let (_, drag_resp) = ui.allocate_exact_size(Vec2::new(drag_w, close_sz), Sense::click_and_drag());
            if drag_resp.double_clicked() {
                let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            } else if drag_resp.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(22.0 * ks_sqrt);
                let (close_r, close_resp) = ui.allocate_exact_size(Vec2::splat(close_sz), Sense::click());
                if close_resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let (hov_t, press_t, _) = animate_btn_feel(ctx, &close_resp, true);
                let dr = close_r.shrink(press_t * 1.4);
                let bg = lerp_color(Color32::from_white_alpha(12), Color32::from_white_alpha(28), hov_t);
                ui.painter().rect(
                    dr,
                    Rounding::same((10.0 * ks_sqrt).clamp(9.0, 14.0)),
                    bg.gamma_multiply(alpha_k),
                    Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (130.0 * alpha_k) as u8)),
                );
                let c = dr.center();
                let arm = 5.0 * ks_sqrt;
                let st_col = lerp_color(c_text_muted(), Color32::WHITE, hov_t).gamma_multiply(alpha_k);
                let st = Stroke::new((1.65 * ks_sqrt).clamp(1.5, 2.2), st_col);
                ui.painter().line_segment([egui::pos2(c.x - arm, c.y - arm), egui::pos2(c.x + arm, c.y + arm)], st);
                ui.painter().line_segment([egui::pos2(c.x + arm, c.y - arm), egui::pos2(c.x - arm, c.y + arm)], st);
                if close_resp.clicked() {
                    self.show_lyrics = false;
                }
            });
        });

        let avail_w = ui.available_width();
        let avail_h = ui.available_height();

        // Центрированная двухколоночная сцена, пропорционально масштабирующаяся на любой экран
        let left_col_w = (360.0 * k_scale).min(avail_w * 0.37).clamp(275.0, 620.0);
        let col_gap = (56.0 * k_scale).clamp(28.0, 110.0);
        let right_col_w = (540.0 * k_scale)
            .min(avail_w - left_col_w - col_gap - 64.0)
            .clamp(270.0, 1040.0);
        let content_w = left_col_w + col_gap + right_col_w;
        let side_pad = ((avail_w - content_w) * 0.5).max(28.0);

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(side_pad);
            ui.allocate_ui_with_layout(Vec2::new(left_col_w, avail_h - 20.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                let cover_sz = (left_col_w - 44.0 * k_scale).min(avail_h * 0.52).clamp(195.0, 540.0);
                let title_sz = (20.0 * k_scale).clamp(18.0, 34.0);
                let artist_sz = (14.0 * k_scale).clamp(13.0, 22.0);
                let b_like_sz = (36.0 * k_scale).clamp(32.0, 56.0);
                let b_nav_sz = (38.0 * k_scale).clamp(34.0, 58.0);
                let b_play_sz = (46.0 * k_scale).clamp(42.0, 72.0);
                let gap_btn = (12.0 * k_scale).clamp(8.0, 22.0);

                let block_h = cover_sz
                    + 18.0 * k_scale
                    + title_sz
                    + 4.0 * k_scale
                    + artist_sz
                    + 14.0 * k_scale
                    + 22.0 * ks_sqrt
                    + 16.0 * k_scale
                    + b_play_sz;
                ui.add_space(((avail_h - 20.0 - block_h) * 0.45).max(12.0));

                let (slot_rect, _) = ui.allocate_exact_size(Vec2::splat(cover_sz), Sense::hover());
                let draw_r = slot_rect.expand(beat * 2.4 * ks_sqrt);
                let rnd = Rounding::same((18.0 * k_scale).clamp(14.0, 28.0));
                let glow_pal = self.stage_glow_palette();
                let use_bh_kar = pal.stage_glow_enabled
                    && pal.stage_glow_style == 6
                    && !self.black_hole_gl.lock().map(|r| r.is_failed()).unwrap_or(true);
                if pal.stage_glow_enabled {
                    if use_bh_kar {
                        let real_t = ctx.input(|i| i.time) as f32;
                        let bh_u = self.make_black_hole_uniforms(
                            ctx,
                            full_r,
                            draw_r.center(),
                            cover_sz,
                            glow_pal,
                            (0.62 + beat * 0.52) * pal.glow_strength,
                            alpha_k,
                            real_t,
                            beat,
                            None,
                            0.0,
                            false,
                        );
                        karaoke_bg_painter.set(
                            karaoke_glow_slot,
                            build_black_hole_shape(full_r, Arc::clone(&self.black_hole_gl), bh_u),
                        );
                    } else {
                        let is_v2 = pal.stage_glow_style == 7;
                        let stage_t = if is_v2 {
                            self.nebula_v2_phase
                        } else if matches!(pal.stage_glow_style, 1 | 3 | 4 | 5) {
                            self.nebula_phase
                        } else {
                            ctx.input(|i| i.time) as f32
                        };
                        let glow_beat = if is_v2 {
                            if self.config.beat_reactive { self.smooth_sub_bass } else { 0.0 }
                        } else {
                            beat
                        };
                        let glow_rad = (cover_sz * if is_v2 { 1.62 } else { 1.48 }).min(full_r.height() * 0.72);
                        let glow_int = if is_v2 {
                            (0.54 + glow_beat * 0.44) * pal.glow_strength * alpha_k
                        } else {
                            (0.48 + glow_beat * 0.68) * pal.glow_strength * alpha_k
                        };
                        karaoke_bg_painter.set(
                            karaoke_glow_slot,
                            build_stage_glow_shape(
                                draw_r.center(),
                                glow_rad,
                                glow_pal,
                                glow_int,
                                glow_beat,
                                stage_t,
                                self.nebula_hue_offset,
                            ),
                        );
                    }
                }
                paint_soft_shadow(ui.painter(), draw_r, rnd, 0.85 * alpha_k);
                let kar_neon_mul = if use_bh_kar { 0.32 } else { 1.0 };
                paint_neon_glow(ui.painter(), draw_r, rnd, glow_pal.accent_neon, (0.28 + beat * 0.85) * pal.glow_strength * alpha_k * kar_neon_mul);

                if let Some(url) = self.current_track.as_ref().and_then(|t| t.cover_url.clone()) {
                    paint_uri_image(ui, url, draw_r, rnd, Color32::from_white_alpha((255.0 * alpha_k) as u8));
                } else {
                    ui.painter().rect(draw_r, rnd, c_bg_void().gamma_multiply(alpha_k), Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (115.0 * alpha_k) as u8)));
                }

                ui.add_space(18.0 * k_scale);
                let mut karaoke_nav_artist: Option<(TrackProvider, Option<String>, String)> = None;
                if let Some(tr) = self.current_track.clone() {
                    let max_t_ch = ((left_col_w - 12.0) / (title_sz * 0.54)).max(22.0) as usize;
                    ui.label(
                        RichText::new(truncate_ellipsis(&tr.title, max_t_ch))
                            .font(font_bold(title_sz))
                            .color(Color32::from_white_alpha((255.0 * alpha_k) as u8)),
                    );
                    ui.add_space(4.0 * k_scale);
                    let artists_list = tr.resolved_artists();
                    let can_click = tr.provider != TrackProvider::Local;
                    if let Some(picked) = Self::render_clickable_artists_row(
                        ui,
                        ctx,
                        "kar_art",
                        tr.provider,
                        &artists_list,
                        &tr.artist,
                        artist_sz,
                        (left_col_w - 20.0).max(160.0),
                        alpha_k,
                        can_click,
                    ) {
                        let aid = if picked.id.is_empty() { None } else { Some(picked.id) };
                        karaoke_nav_artist = Some((tr.provider, aid, picked.name));
                    }
                }
                if let Some((prov, aid, aname)) = karaoke_nav_artist {
                    self.navigate_to_artist(prov, aid, aname, ctx);
                }

                ui.add_space(14.0 * k_scale);
                // Полоса перемотки пропорционально ширине обложки
                let k_dur = self.current_track.as_ref().map(|t| t.duration_sec.max(1.0)).unwrap_or(100.0);
                let k_bar_w = (cover_sz * 0.94).clamp(170.0, 500.0);
                let k_bar_h = (3.6 * ks_sqrt).clamp(3.2, 5.4);
                let time_sz = (10.5 * ks_sqrt).clamp(10.0, 14.0);
                let (ks_r, ks_resp) = ui.allocate_exact_size(Vec2::new(k_bar_w, 16.0 * ks_sqrt), Sense::click_and_drag());
                if ks_resp.hovered() || ks_resp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if (ks_resp.clicked() || ks_resp.dragged()) && ks_r.width() > 0.0 {
                    if let Some(p) = ks_resp.interact_pointer_pos() {
                        let ratio = ((p.x - ks_r.left()) / ks_r.width()).clamp(0.0, 1.0);
                        let t = (ratio * k_dur).min((k_dur - 0.8).max(0.0));
                        self.current_pos = t;
                        if ks_resp.clicked() || ks_resp.drag_stopped() {
                            self.commit_seek(t);
                        }
                    }
                }
                let k_line = egui::Rect::from_center_size(ks_r.center(), Vec2::new(k_bar_w, k_bar_h));
                let k_track_col = lerp_color(c_bg_main(), c_text_pri(), 0.28).gamma_multiply(alpha_k);
                ui.painter().rect_filled(k_line, Rounding::same((k_bar_h * 0.42).min(2.0)), k_track_col);
                let k_fw = k_bar_w * (self.current_pos / k_dur).clamp(0.0, 1.0);
                if k_fw >= 2.0 {
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(k_line.min, Vec2::new(k_fw, k_bar_h)),
                        Rounding::same((k_bar_h * 0.42).min(2.0)),
                        c_neon().gamma_multiply(alpha_k),
                    );
                }
                ui.painter().text(
                    egui::pos2(k_line.left(), k_line.bottom() + 9.0 * ks_sqrt),
                    egui::Align2::LEFT_CENTER,
                    format_time(self.current_pos),
                    FontId::proportional(time_sz),
                    c_text_gray().gamma_multiply(alpha_k),
                );
                ui.painter().text(
                    egui::pos2(k_line.right(), k_line.bottom() + 9.0 * ks_sqrt),
                    egui::Align2::RIGHT_CENTER,
                    format_time(k_dur),
                    FontId::proportional(time_sz),
                    c_text_gray().gamma_multiply(alpha_k),
                );

                ui.add_space(16.0 * k_scale);
                let liked = self.current_track.as_ref().map(|t| t.liked).unwrap_or(false);
                let is_ym = self.can_like_current();
                let b_flank_sz = b_like_sz;
                let ctrl_w = b_flank_sz * 2.0 + b_nav_sz * 2.0 + b_play_sz + gap_btn * 4.0;
                let (_, row_r) = ui.allocate_space(Vec2::new(ctrl_w, b_play_sz + 4.0));
                let cy = row_r.center().y;
                let mut cx = row_r.left();
                let (mut fs_lk, mut fs_pv, mut fs_pl, mut fs_nx) = (false, false, false, false);
                let (fs_vol_clk, fs_vol_hov) = {
                    let ic_map = &self.skin_assets.icons;
                    let ic = |k: &str| ic_map.get(k);
                    let r_lk = egui::Rect::from_center_size(egui::pos2(cx + b_like_sz * 0.5, cy), Vec2::splat(b_like_sz));
                    cx += b_like_sz + gap_btn;
                    let r_pv = egui::Rect::from_center_size(egui::pos2(cx + b_nav_sz * 0.5, cy), Vec2::splat(b_nav_sz));
                    cx += b_nav_sz + gap_btn;
                    let r_pl = egui::Rect::from_center_size(egui::pos2(cx + b_play_sz * 0.5, cy), Vec2::splat(b_play_sz));
                    cx += b_play_sz + gap_btn;
                    let r_nx = egui::Rect::from_center_size(egui::pos2(cx + b_nav_sz * 0.5, cy), Vec2::splat(b_nav_sz));
                    cx += b_nav_sz + gap_btn;
                    let r_vl = egui::Rect::from_center_size(egui::pos2(cx + b_flank_sz * 0.5, cy), Vec2::splat(b_flank_sz));

                    if draw_media_icon_btn_ex(ui, "fs_like", r_lk, MediaIcon::Heart(liked), false, !is_ym, true, 0.0, ic("like")).clicked() {
                        fs_lk = true;
                    }
                    if draw_media_icon_btn_ex(ui, "fs_prev", r_pv, MediaIcon::Prev, false, false, false, 0.0, ic("prev")).clicked() {
                        fs_pv = true;
                    }
                    let (p_ic, p_key) = if self.is_playing { (MediaIcon::Pause, "pause") } else { (MediaIcon::Play, "play") };
                    let play_beat = if self.config.beat_reactive && self.config.play_btn_pulse { beat } else { 0.0 };
                    if draw_media_icon_btn_ex(ui, "fs_play", r_pl, p_ic, true, false, false, play_beat, ic(p_key)).clicked() {
                        fs_pl = true;
                    }
                    if draw_media_icon_btn_ex(ui, "fs_next", r_nx, MediaIcon::Next, false, false, false, 0.0, ic("next")).clicked() {
                        fs_nx = true;
                    }
                    let vr = draw_media_icon_btn_ex(ui, "fs_vol", r_vl, MediaIcon::Volume(self.config.volume), false, false, true, 0.0, ic("volume"));
                    show_nl_tooltip(&vr, &format!("Громкость {}% · колёсико или клик", (self.config.volume * 100.0).round() as u32));
                    (vr.clicked(), vr.hovered())
                };
                if fs_lk { self.toggle_current_like(); }
                if fs_pv { self.step_prev_or_restart(ctx); }
                if fs_pl { self.toggle_play_pause(ctx); }
                if fs_nx { self.step_next(false, false, ctx); }
                if fs_vol_clk {
                    if self.config.volume > 0.01 {
                        self.pre_mute_volume = self.config.volume;
                        self.config.volume = 0.0;
                    } else {
                        self.config.volume = self.pre_mute_volume.clamp(0.1, 1.0);
                    }
                    let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
                    self.mark_config_dirty();
                }
                if fs_vol_hov {
                    let raw = ui.input(|i| i.raw_scroll_delta.y);
                    if raw.abs() > 0.01 {
                        self.adjust_volume_step((raw * 0.0012).clamp(-0.05, 0.05));
                    }
                }
            });

            ui.add_space(col_gap);
            ui.allocate_ui_with_layout(Vec2::new(right_col_w, avail_h - 20.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                let status_sz = (17.0 * k_scale).clamp(15.5, 26.0);
                if self.lyrics_loading {
                    ui.add_space((avail_h - 60.0) * 0.45);
                    ui.label(RichText::new("Загрузка текста...").font(font_bold(status_sz)).color(c_text_muted().gamma_multiply(alpha_k)));
                    return;
                }
                if self.lyrics_lines.is_empty() {
                    ui.add_space((avail_h - 80.0) * 0.45);
                    ui.label(RichText::new("Текст для этого трека отсутствует").font(font_bold(status_sz)).color(c_text_muted().gamma_multiply(alpha_k)));
                    ui.add_space(5.0 * ks_sqrt);
                    let retry_font = FontId::proportional((11.0 * ks_sqrt).clamp(10.5, 14.5));
                    let retry_txt = "Повторить поиск";
                    let r_sz = ui.fonts(|f| f.layout_no_wrap(retry_txt.into(), retry_font.clone(), Color32::WHITE).size());
                    let (r_rect, r_resp) = ui.allocate_exact_size(Vec2::new(r_sz.x + 4.0, r_sz.y + 4.0), Sense::click());
                    if r_resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let rh = smoothstep(ctx.animate_bool_with_time(r_resp.id.with("lrc_rt"), r_resp.hovered(), 0.14));
                    let r_col = lerp_color(
                        Color32::from_rgba_unmultiplied(150, 158, 172, (135.0 * alpha_k) as u8),
                        Color32::from_rgba_unmultiplied(235, 240, 248, (230.0 * alpha_k) as u8),
                        rh,
                    );
                    ui.painter().text(
                        egui::pos2(r_rect.left(), r_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        retry_txt,
                        retry_font,
                        r_col,
                    );
                    if rh > 0.04 {
                        let uy = r_rect.bottom() - 1.5;
                        ui.painter().line_segment(
                            [egui::pos2(r_rect.left(), uy), egui::pos2(r_rect.left() + r_sz.x, uy)],
                            Stroke::new(1.0_f32, Color32::from_white_alpha((rh * 145.0 * alpha_k) as u8)),
                        );
                    }
                    if r_resp.clicked() {
                        self.lyrics_track_id = None;
                        self.request_lyrics_for_current(ctx);
                    }
                    return;
                }
                if !self.lyrics_synced {
                    let plain_sz = (19.0 * k_scale).clamp(17.0, 30.0);
                    egui::ScrollArea::vertical().id_salt("fs_plain_lrc").show(ui, |ui| {
                        ui.add_space(28.0 * ks_sqrt);
                        for ln in &self.lyrics_lines {
                            ui.label(RichText::new(&ln.text).font(font_bold(plain_sz)).color(c_text_pri().gamma_multiply(alpha_k)));
                            ui.add_space(12.0 * k_scale);
                        }
                    });
                    return;
                }

                let cur_t = self.current_pos + 0.15;
                let act_idx = self.lyrics_lines.iter().rposition(|l| l.time_sec <= cur_t);
                let act_idx_i = act_idx.map(|i| i as isize).unwrap_or(-1);

                let text_zone_left = full_r.left() + side_pad + left_col_w + col_gap;
                let max_text_w = (right_col_w - 16.0).max(240.0);
                // Фиксированный чёткий размер шрифта для всех строк:
                // 0 перестроений переносов строк и 0 дрожания хинтинга шрифта в egui!
                let lrc_font_sz = (25.5 * k_scale).clamp(21.5, 42.0);
                let font_id = font_bold(lrc_font_sz);
                let line_gap = (28.0 * k_scale).clamp(20.0, 48.0);
                let avg_step = lrc_font_sz * 1.25 + line_gap;

                // Кэшируем точные высоты и Y-центры всех строк документа один раз на трек/размер окна
                let track_key = self.lyrics_track_id.clone().unwrap_or_default();
                let layout_key = (
                    track_key.clone(),
                    self.lyrics_lines.len(),
                    max_text_w.round() as i32,
                    (lrc_font_sz * 10.0).round() as i32,
                );
                let cache_id = egui::Id::new("karaoke_layout_cache_v1");
                let cached_opt = ctx.data(|d| d.get_temp::<std::sync::Arc<KaraokeLayoutCache>>(cache_id));
                let cached_hit = cached_opt.filter(|c| c.key == layout_key);
                let layout_changed = cached_hit.is_none();
                let layout = if let Some(cached) = cached_hit {
                    cached
                } else {
                    let n = self.lyrics_lines.len();
                    let mut widths = Vec::with_capacity(n);
                    let mut heights = Vec::with_capacity(n);
                    let mut centers = Vec::with_capacity(n);
                    let mut cursor_y = 0.0_f32;
                    for (i, ln) in self.lyrics_lines.iter().enumerate() {
                        let mut m_job = egui::text::LayoutJob::default();
                        m_job.wrap.max_width = max_text_w;
                        m_job.append(
                            &ln.text,
                            0.0,
                            egui::TextFormat {
                                font_id: font_id.clone(),
                                color: Color32::WHITE,
                                ..Default::default()
                            },
                        );
                        let sz = ui.fonts(|f| f.layout_job(m_job)).rect.size();
                        let h = sz.y.max(lrc_font_sz * 1.15);
                        if i == 0 {
                            centers.push(0.0);
                            cursor_y = h * 0.5;
                        } else {
                            let cy = cursor_y + line_gap + h * 0.5;
                            centers.push(cy);
                            cursor_y = cy + h * 0.5;
                        }
                        widths.push(sz.x);
                        heights.push(h);
                    }
                    let built = std::sync::Arc::new(KaraokeLayoutCache {
                        key: layout_key,
                        widths,
                        heights,
                        centers,
                    });
                    ctx.data_mut(|d| d.insert_temp(cache_id, std::sync::Arc::clone(&built)));
                    built
                };

                let target_y = match act_idx {
                    Some(i) if i < layout.centers.len() => layout.centers[i],
                    _ => -avg_step,
                };

                // Критически демпфированная пружина 2-го порядка: плавный разгон с нулевой скорости
                // и бархатное торможение без рывков, телепортов и перелётов
                let spring_id = egui::Id::new("karaoke_spring_state_v2");
                let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.045);
                let (prev_y, prev_vel) = if layout_changed {
                    (target_y, 0.0_f32)
                } else {
                    ctx.data(|d| d.get_temp::<(f32, f32)>(spring_id)).unwrap_or((target_y, 0.0))
                };

                let (smooth_scroll_y, next_vel) = if (target_y - prev_y).abs() > avg_step * 6.5 {
                    (target_y, 0.0)
                } else {
                    let omega = 10.2_f32;
                    let disp = prev_y - target_y;
                    let exp_t = (-omega * dt).exp();
                    let ny = target_y + (disp * (1.0 + omega * dt) + prev_vel * dt) * exp_t;
                    let nv = (prev_vel * (1.0 - omega * dt) - omega * omega * disp * dt) * exp_t;
                    if (ny - target_y).abs() < 0.08 && nv.abs() < 1.2 {
                        (target_y, 0.0)
                    } else {
                        (ny, nv)
                    }
                };
                ctx.data_mut(|d| d.insert_temp(spring_id, (smooth_scroll_y, next_vel)));

                // VSync-перерисовка во время скольжения или воспроизведения (0% нагрузки на паузе после остановки)
                if self.is_playing || (target_y - smooth_scroll_y).abs() > 0.1 || next_vel.abs() > 1.0 {
                    ctx.request_repaint();
                }

                let total_dur = self.current_track.as_ref().map(|t| t.duration_sec).unwrap_or(180.0);
                let center_y = full_r.center().y;
                let half_view_h = (avail_h * 0.45).max(160.0);
                let fade_band = (half_view_h * 0.36).max(60.0);
                let mut seek_to: Option<f32> = None;

                // Индикатор вступления до первой строки (плавно уезжает вверх вместе с текстом)
                if act_idx.is_none() || (-avg_step - smooth_scroll_y).abs() < half_view_h {
                    let intro_dy = -avg_step - smooth_scroll_y;
                    let intro_abs = intro_dy.abs();
                    if intro_abs < half_view_h && act_idx.is_none() {
                        let intro_fade = smoothstep(((half_view_h - intro_abs) / fade_band).clamp(0.0, 1.0));
                        let phase = (ctx.input(|i| i.time) * 3.0) as f32;
                        let row_y = center_y + intro_dy;
                        for di in 0..3 {
                            let p_k = ((phase - di as f32 * 0.6).sin() * 0.5 + 0.5).clamp(0.2, 1.0);
                            let dx = (8.0 + di as f32 * 16.0) * k_scale;
                            ui.painter().circle_filled(
                                egui::pos2(text_zone_left + dx, row_y),
                                (3.5 + p_k * 1.5) * ks_sqrt,
                                ThemePalette::ca(pal.accent_neon, (220.0 * intro_fade * alpha_k * p_k) as u8),
                            );
                        }
                    }
                }

                for idx_u in 0..self.lyrics_lines.len() {
                    let dy = layout.centers[idx_u] - smooth_scroll_y;
                    let abs_dy = dy.abs();
                    if abs_dy > half_view_h + 36.0 {
                        continue;
                    }

                    let edge_fade = smoothstep(((half_view_h + 24.0 - abs_dy) / fade_band).clamp(0.0, 1.0));
                    if edge_fade <= 0.004 {
                        continue;
                    }

                    let ln = &self.lyrics_lines[idx_u];
                    let row_y = center_y + dy;
                    let is_current = act_idx == Some(idx_u);
                    let row_id = ui.id().with(("fs_lrc_row", &track_key, idx_u));

                    let pad_x = 12.0 * ks_sqrt;
                    let pad_y = 7.0 * ks_sqrt;
                    let row_w = layout.widths[idx_u];
                    let row_h = layout.heights[idx_u];
                    let pad_rect = egui::Rect::from_min_size(
                        egui::pos2(text_zone_left - pad_x, row_y - row_h * 0.5 - pad_y),
                        Vec2::new(row_w + pad_x * 2.1, row_h + pad_y * 2.0),
                    );
                    let resp = ui.interact(pad_rect, row_id, Sense::click());
                    let hov_t = smoothstep(ctx.animate_bool_with_time(row_id.with("hv"), resp.hovered(), 0.14));
                    let act_anim = smoothstep(ctx.animate_bool_with_time(row_id.with("act_t"), is_current, 0.26));
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if hov_t > 0.02 {
                        ui.painter().rect_filled(
                            pad_rect,
                            Rounding::same((12.0 * ks_sqrt).clamp(10.0, 18.0)),
                            Color32::from_white_alpha((14.0 * hov_t * alpha_k) as u8),
                        );
                    }

                    // Непрерывный оптический блюр по расстоянию от центра (без скачков при смене строки)
                    let norm_dist = abs_dy / avg_step.max(1.0);
                    let raw_blur = smoothstep(((norm_dist - 0.38) / 1.65).clamp(0.0, 1.0));
                    let blur_t = raw_blur * (1.0 - act_anim) * (1.0 - hov_t * 0.90);

                    let base_inactive_a = (112.0 * edge_fade * alpha_k) * (1.0 - blur_t * 0.22);
                    let muted_col = Color32::from_rgba_unmultiplied(
                        152,
                        158,
                        170,
                        (base_inactive_a * (1.0 - blur_t * 0.52)).clamp(0.0, 255.0) as u8,
                    );
                    let hover_col = Color32::from_rgba_unmultiplied(
                        215,
                        222,
                        234,
                        (185.0 * edge_fade * alpha_k).clamp(0.0, 255.0) as u8,
                    );
                    let rest_col = lerp_color(muted_col, hover_col, hov_t * 0.72);

                    let active_unread_col = Color32::from_rgba_unmultiplied(
                        164,
                        170,
                        182,
                        (124.0 * edge_fade * alpha_k).clamp(0.0, 255.0) as u8,
                    );
                    let active_lit_col = Color32::from_rgba_unmultiplied(
                        255,
                        255,
                        255,
                        (255.0 * edge_fade * alpha_k).clamp(0.0, 255.0) as u8,
                    );

                    let word_prog = if is_current {
                        let next_t = self.lyrics_lines.get(idx_u + 1).map(|n| n.time_sec).unwrap_or(total_dur);
                        ((cur_t - ln.time_sec) / (next_t - ln.time_sec).max(0.35)).clamp(0.0, 1.0)
                    } else if (idx_u as isize) < act_idx_i {
                        1.0
                    } else {
                        0.0
                    };

                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = max_text_w;
                    if act_anim > 0.005 {
                        let words: Vec<&str> = ln.text.split_whitespace().collect();
                        let lit_exact = words.len() as f32 * word_prog;
                        for (wi, w) in words.iter().enumerate() {
                            let w_lit = if is_current {
                                smoothstep((lit_exact - wi as f32).clamp(0.0, 1.0))
                            } else if (idx_u as isize) < act_idx_i {
                                1.0
                            } else {
                                0.0
                            };
                            let act_w_col = lerp_color(active_unread_col, active_lit_col, w_lit);
                            let word_col = lerp_color(rest_col, act_w_col, act_anim);
                            let piece = if wi + 1 < words.len() { format!("{} ", w) } else { (*w).to_string() };
                            job.append(&piece, 0.0, egui::TextFormat { font_id: font_id.clone(), color: word_col, ..Default::default() });
                        }
                    } else {
                        job.append(&ln.text, 0.0, egui::TextFormat { font_id: font_id.clone(), color: rest_col, ..Default::default() });
                    }

                    let galley = ui.fonts(|f| f.layout_job(job));
                    let tight_size = galley.rect.size();
                    let draw_pos = egui::pos2(
                        text_zone_left - galley.rect.left(),
                        row_y - galley.rect.top() - tight_size.y * 0.5,
                    );

                    if blur_t > 0.03 {
                        let blur_a = (base_inactive_a * 0.155 * blur_t).clamp(2.0, 26.0) as u8;
                        let blur_col = Color32::from_rgba_unmultiplied(154, 160, 174, blur_a);
                        let mut b_job = egui::text::LayoutJob::default();
                        b_job.wrap.max_width = max_text_w;
                        b_job.append(
                            &ln.text,
                            0.0,
                            egui::TextFormat {
                                font_id: font_id.clone(),
                                color: blur_col,
                                ..Default::default()
                            },
                        );
                        let b_galley = ui.fonts(|f| f.layout_job(b_job));
                        let r = (0.8 + blur_t * 2.1) * ks_sqrt;
                        const OFFSETS: [(f32, f32); 6] = [
                            (1.0, 0.0),
                            (-1.0, 0.0),
                            (0.5, 0.866),
                            (-0.5, 0.866),
                            (0.5, -0.866),
                            (-0.5, -0.866),
                        ];
                        for &(ox, oy) in &OFFSETS {
                            ui.painter().galley(
                                egui::pos2(draw_pos.x + ox * r, draw_pos.y + oy * r),
                                std::sync::Arc::clone(&b_galley),
                                Color32::WHITE,
                            );
                        }
                    }

                    ui.painter().galley(draw_pos, galley, Color32::WHITE);

                    if resp.clicked() {
                        seek_to = Some(ln.time_sec);
                    }
                }

                if let Some(t) = seek_to {
                    self.commit_seek(t);
                }
            });
        });
    }

    pub(super) fn render_main_player(&mut self, ctx: &egui::Context) {
        let lrc_anim = ctx.animate_bool_with_time(
            egui::Id::new("fullscreen_karaoke_fade"),
            self.show_lyrics,
            0.28,
        );
        if lrc_anim > 0.005 {
            egui::Area::new(egui::Id::new("fullscreen_karaoke_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(0.0, 0.0))
                .show(ctx, |ui| {
                    let screen_r = ctx.screen_rect();
                    ui.set_min_size(screen_r.size());
                    ui.set_max_size(screen_r.size());
                    ui.painter().rect_filled(screen_r, Rounding::ZERO, c_bg_main().gamma_multiply(lrc_anim));
                    self.render_fullscreen_karaoke(ui, ctx, lrc_anim);
                });
            if self.show_lyrics {
                if lrc_anim < 0.995 {
                    ctx.request_repaint();
                }
                return;
            }
            ctx.request_repaint();
        }

        egui::SidePanel::left("os_left_nav")
            .resizable(false)
            .exact_width(60.0)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(c_bg_void()).inner_margin(egui::Margin::symmetric(10.0, 9.0)))
            .show(ctx, |ui| {
                let mut active_btn_rect: Option<egui::Rect> = None;
                let pal_nav = active_palette();

                ui.vertical_centered(|ui| {
                    ui.add_space(3.0);
                    let (logo_r, logo_resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                    if logo_resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    show_nl_tooltip(&logo_resp, "Плеер");
                    let (lh, lp, _) = animate_btn_feel(ctx, &logo_resp, true);
                    if lh > 0.03 {
                        paint_radial_glow(ui.painter(), logo_r.center(), 24.0, pal_nav.accent_neon, lh * 0.42);
                    }
                    paint_ostinato_logo(
                        ui.painter(),
                        logo_r.center(),
                        12.5 + lh * 0.8 - lp * 0.9,
                        lerp_color(c_neon(), Color32::WHITE, lh * 0.25),
                    );
                    if logo_resp.clicked() {
                        self.go_to_player_home(true);
                    }
                    ui.add_space(10.0);

                    // Адаптивный сайдбар с приоритетами: Настройки, Мне нравится, Моя волна, Поиск, Коллекция и Топ
                    // остаются всегда, а второстепенные иконки (Локальные, Очередь, Скины и т.д.) при сжатии окна
                    // автоматически прячутся в компактное меню «•••» прямо над Настройками.
                    // (tab, tooltip, group_id, priority: меньше = важнее)
                    const NAV_ITEMS: [(LeftTab, &str, u8, u8); 10] = [
                        (LeftTab::Search, "Поиск", 0, 3),
                        (LeftTab::Wave, "Моя волна", 0, 2),
                        (LeftTab::Likes, "Мне нравится", 0, 1),
                        (LeftTab::Playlists, "Коллекция", 0, 4),
                        (LeftTab::QueueHistory, "Очередь и история", 0, 10),
                        (LeftTab::Stats, "Мои итоги", 1, 8),
                        (LeftTab::LocalFiles, "Локальные файлы", 1, 11),
                        (LeftTab::Sound, "Звук", 2, 6),
                        (LeftTab::Accounts, "Аккаунты", 2, 7),
                        (LeftTab::Themes, "Студия скинов", 2, 9),
                    ];

                    let avail_for_nav = ui.available_height();
                    let btn_step = 42.0_f32;
                    let settings_reserve = 46.0_f32;
                    let mut visible_mask = [true; 10];

                    let calc_needed = |mask: &[bool; 10], has_overflow: bool| -> f32 {
                        let mut h = settings_reserve + if has_overflow { btn_step } else { 0.0 };
                        let mut last_grp: Option<u8> = None;
                        for (i, item) in NAV_ITEMS.iter().enumerate() {
                            if !mask[i] {
                                continue;
                            }
                            if let Some(lg) = last_grp {
                                if lg != item.2 {
                                    h += 13.0;
                                }
                            }
                            last_grp = Some(item.2);
                            h += btn_step;
                        }
                        h
                    };

                    // Скрываем по одному начиная с самого низкого приоритета (не трогая активную вкладку)
                    if calc_needed(&visible_mask, false) > avail_for_nav {
                        let mut drop_order: Vec<usize> = (0..NAV_ITEMS.len()).collect();
                        drop_order.sort_by(|&a, &b| NAV_ITEMS[b].3.cmp(&NAV_ITEMS[a].3));
                        for idx in drop_order {
                            if NAV_ITEMS[idx].0 == self.active_tab {
                                continue;
                            }
                            if calc_needed(&visible_mask, true) <= avail_for_nav {
                                break;
                            }
                            visible_mask[idx] = false;
                        }
                    }

                    let mut hidden_items: Vec<(LeftTab, &str)> = Vec::new();
                    let mut last_rendered_grp: Option<u8> = None;

                    for (i, &(tab, tip, grp_id, _)) in NAV_ITEMS.iter().enumerate() {
                        if !visible_mask[i] {
                            hidden_items.push((tab, tip));
                            continue;
                        }
                        if let Some(lg) = last_rendered_grp {
                            if lg != grp_id {
                                ui.add_space(3.0);
                                let (sr, _) = ui.allocate_exact_size(Vec2::new(24.0, 6.0), Sense::hover());
                                ui.painter().line_segment(
                                    [egui::pos2(sr.left(), sr.center().y), egui::pos2(sr.right(), sr.center().y)],
                                    Stroke::new(1.1_f32, ThemePalette::ca(pal_nav.text_gray, 85)),
                                );
                                ui.add_space(5.0);
                            }
                        }
                        last_rendered_grp = Some(grp_id);

                        let is_act = self.active_tab == tab;
                        let (clicked, btn_r) = draw_side_nav_btn_ex(ui, tab, is_act, tip, false);
                        if is_act {
                            active_btn_rect = Some(btn_r);
                        }
                        if clicked {
                            if tab != LeftTab::Themes {
                                self.mascot_edit_mode = false;
                            }
                            if self.active_tab != tab {
                                if matches!(self.active_tab, LeftTab::Likes | LeftTab::Wave) {
                                    self.last_stage_tab = self.active_tab;
                                }
                                if matches!(tab, LeftTab::Likes | LeftTab::Wave) {
                                    self.last_stage_tab = tab;
                                }
                                self.active_tab = tab;
                                if tab == LeftTab::Stats {
                                    self.stats_period_changed_at = Instant::now();
                                }
                                self.last_mem_gc_at = Instant::now() - Duration::from_secs(10);
                            }
                        }
                        ui.add_space(4.0);
                    }

                    let bottom_need = 42.0 + if hidden_items.is_empty() { 0.0 } else { 42.0 };
                    let rem_h = (ui.available_height() - bottom_need).max(2.0);
                    ui.add_space(rem_h);

                    if !hidden_items.is_empty() {
                        let (mr, mresp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
                        if mresp.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        show_nl_tooltip(&mresp, "Ещё разделы");
                        let (mh, mp, _) = animate_btn_feel(ctx, &mresp, true);
                        let mdr = mr.shrink(mp * 1.5);
                        if mh > 0.02 || self.nav_overflow_open {
                            ui.painter().rect_filled(
                                mdr,
                                Rounding::same(11.0),
                                Color32::from_white_alpha((10.0 + mh * 16.0) as u8),
                            );
                        }
                        let mc = mdr.center();
                        let dot_col = lerp_color(c_text_gray(), Color32::WHITE, mh);
                        for dx in [-5.0_f32, 0.0, 5.0] {
                            ui.painter().circle_filled(egui::pos2(mc.x + dx, mc.y), 1.8, dot_col);
                        }
                        if mresp.clicked() {
                            self.nav_overflow_open = !self.nav_overflow_open;
                        }
                        if self.nav_overflow_open {
                            let pop_h = hidden_items.len() as f32 * 32.0 + 12.0;
                            let pop_pos = egui::pos2(mr.right() + 10.0, (mr.bottom() - pop_h).max(40.0));
                            let mut pick_tab: Option<LeftTab> = None;
                            let mut pop_rect = egui::Rect::NOTHING;
                            egui::Area::new(egui::Id::new("nav_overflow_menu"))
                                .order(egui::Order::Foreground)
                                .fixed_pos(pop_pos)
                                .show(ctx, |ui| {
                                    let fr = egui::Frame::none()
                                        .fill(c_bg_panel())
                                        .stroke(hairline_stroke(14))
                                        .rounding(Rounding::same(12.0))
                                        .inner_margin(egui::Margin::same(6.0))
                                        .show(ui, |ui| {
                                            ui.set_width(168.0);
                                            for &(htab, htip) in &hidden_items {
                                                if list_item_row(ui, htip, self.active_tab == htab) {
                                                    pick_tab = Some(htab);
                                                }
                                            }
                                        });
                                    pop_rect = fr.response.rect;
                                    paint_soft_shadow(ui.painter(), pop_rect, Rounding::same(12.0), 0.65);
                                });
                            if let Some(t) = pick_tab {
                                self.nav_overflow_open = false;
                                if t != LeftTab::Themes {
                                    self.mascot_edit_mode = false;
                                }
                                if matches!(self.active_tab, LeftTab::Likes | LeftTab::Wave) {
                                    self.last_stage_tab = self.active_tab;
                                }
                                self.active_tab = t;
                                if t == LeftTab::Stats {
                                    self.stats_period_changed_at = Instant::now();
                                }
                            } else if ctx.input(|i| i.pointer.any_pressed()) {
                                if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                                    if !pop_rect.expand(4.0).contains(pos) && !mr.contains(pos) {
                                        self.nav_overflow_open = false;
                                    }
                                }
                            }
                        }
                        ui.add_space(4.0);
                    } else {
                        self.nav_overflow_open = false;
                    }

                    let set_act = self.active_tab == LeftTab::Settings;
                    let (set_clk, set_r) = draw_side_nav_btn_ex(ui, LeftTab::Settings, set_act, "Настройки", false);
                    if set_act {
                        active_btn_rect = Some(set_r);
                    }
                    if set_clk {
                        self.mascot_edit_mode = false;
                        self.nav_overflow_open = false;
                        self.active_tab = LeftTab::Settings;
                    }
                });

                // Единый плавно скользящий вертикальный индикатор активной вкладки
                if let Some(target_r) = active_btn_rect {
                    let ind_id = egui::Id::new("os_nav_indicator_y");
                    let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
                    let cur_y = ctx.data(|d| d.get_temp::<f32>(ind_id)).unwrap_or(target_r.center().y);
                    let mut next_y = cur_y + (target_r.center().y - cur_y) * (1.0 - (-dt * 20.0).exp());
                    if (target_r.center().y - next_y).abs() < 0.35 {
                        next_y = target_r.center().y;
                    } else {
                        ctx.request_repaint();
                    }
                    ctx.data_mut(|d| d.insert_temp(ind_id, next_y));

                    let vel = (target_r.center().y - cur_y).abs();
                    let ind_h = (18.0 + (vel * 0.14).min(10.0)).min(28.0);
                    let ind_rect = egui::Rect::from_center_size(
                        egui::pos2((target_r.left() - 4.5).max(3.5), next_y),
                        Vec2::new(3.0, ind_h),
                    );
                    ui.painter().rect_filled(ind_rect, Rounding::same(1.5), c_neon());
                }
            });

        if matches!(self.active_tab, LeftTab::Search | LeftTab::Playlists | LeftTab::Stats) {
            self.render_bottom_dock_player(ctx);
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(c_bg_main()).inner_margin(22.0))
                .show(ctx, |ui| {
                    let enter_el = self.view_enter_at.elapsed().as_secs_f32();
                    let enter_t = if enter_el < 0.17 {
                        ctx.request_repaint();
                        1.0 - (1.0 - (enter_el / 0.17).clamp(0.0, 1.0)).powi(3)
                    } else {
                        1.0
                    };
                    let slide_y = (1.0 - enter_t) * 7.0;
                    if slide_y > 0.2 {
                        ui.add_space(slide_y);
                    }

                    // Широкие мониторы: комфортный центрированный контейнер (max 1220px)
                    let avail = ui.available_size();
                    let max_w = avail.x.min(1220.0).max(320.0);
                    let side_pad = ((avail.x - max_w) * 0.5).max(0.0);

                    ui.horizontal_top(|ui| {
                        if side_pad > 0.5 {
                            ui.add_space(side_pad);
                        }
                        ui.allocate_ui_with_layout(
                            Vec2::new(max_w, (avail.y - slide_y).max(120.0)),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| match self.active_tab {
                                LeftTab::Search => self.render_fullscreen_search(ui, ctx),
                                LeftTab::Stats => self.render_fullscreen_stats(ui, ctx),
                                _ => self.render_fullscreen_library(ui, ctx),
                            },
                        );
                    });
                });
            return;
        }

        let sp_t = smoothstep(self.sub_panel_open_t);
        if sp_t > 0.012 {
            let fully_open = self.active_tab != LeftTab::Wave && self.sub_panel_open_t >= 0.992;
            let anim_w = (self.sub_panel_saved_w * sp_t).max(2.0);
            let show_tab = if self.active_tab != LeftTab::Wave {
                self.active_tab
            } else {
                self.last_sub_panel_tab
            };
            let pad = (15.0 * sp_t).round();
            let panel = if fully_open {
                egui::SidePanel::left("os_sub_panel")
                    .resizable(true)
                    .default_width(self.sub_panel_saved_w)
                    .width_range(250.0..=420.0)
                    .show_separator_line(false)
                    .frame(egui::Frame::none().fill(c_bg_panel()).inner_margin(15.0))
            } else {
                egui::SidePanel::left("os_sub_panel")
                    .resizable(false)
                    .exact_width(anim_w)
                    .show_separator_line(false)
                    .frame(egui::Frame::none().fill(c_bg_panel()).inner_margin(pad))
            };
            let sp_resp = panel.show(ctx, |ui| {
                if fully_open {
                    let sp_el = self.sub_panel_enter_at.elapsed().as_secs_f32();
                    if sp_el < 0.16 {
                        ctx.request_repaint();
                        let t = 1.0 - (1.0 - (sp_el / 0.16).clamp(0.0, 1.0)).powi(3);
                        let sy = (1.0 - t) * 7.0;
                        if sy > 0.15 {
                            ui.add_space(sy);
                        }
                    }
                }
                if anim_w >= 110.0 {
                    match show_tab {
                        LeftTab::Likes => self.render_sub_likes(ui, ctx),
                        LeftTab::QueueHistory => self.render_sub_queue_history(ui, ctx),
                        LeftTab::LocalFiles => self.render_sub_local(ui, ctx),
                        LeftTab::Sound => self.render_sub_sound(ui, ctx),
                        LeftTab::Accounts => self.render_sub_accounts(ui, ctx),
                        LeftTab::Themes => self.render_sub_themes(ui, ctx),
                        LeftTab::Settings => self.render_sub_settings(ui, ctx),
                        LeftTab::Wave | LeftTab::Search | LeftTab::Playlists | LeftTab::Stats => {}
                    }
                }
                // Мягкое затухание боковой панели во время скольжения в «Мою волну»
                if !fully_open {
                    let fade_a = ((1.0 - sp_t) * 215.0).clamp(0.0, 215.0) as u8;
                    ui.painter().rect_filled(ui.max_rect(), Rounding::ZERO, ThemePalette::ca(active_palette().bg_panel, fade_a));
                }
            });
            if fully_open {
                let w = sp_resp.response.rect.width();
                if (248.0..=422.0).contains(&w) {
                    self.sub_panel_saved_w = w;
                }
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(c_bg_main()))
            .show(ctx, |ui| {
                self.render_right_player(ui, ctx);
            });
    }

    pub(super) fn render_bottom_dock_player(&mut self, ctx: &egui::Context) {
        let Some(cur) = self.current_track.clone() else { return };
        let beat = if self.config.beat_reactive { self.smooth_beat } else { 0.0 };

        egui::TopBottomPanel::bottom("os_bottom_dock")
            .exact_height(78.0)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(c_bg_main()).inner_margin(egui::Margin { left: 10.0, right: 10.0, top: 2.0, bottom: 8.0 }))
            .show(ctx, |ui| {
                let raw_r = ui.max_rect();
                let dock_w = raw_r.width().min(1220.0).max(320.0);
                let full_r = egui::Rect::from_center_size(raw_r.center(), Vec2::new(dock_w, raw_r.height()));
                let dock_rnd = Rounding::same(14.0);
                let pal_dk = active_palette();
                let dock_fill = lerp_color(c_bg_bar(), ThemePalette::ca(pal_dk.accent_deep, 255), 0.12);
                paint_soft_shadow(ui.painter(), full_r, dock_rnd, 0.68);
                ui.painter().rect(
                    full_r,
                    dock_rnd,
                    dock_fill,
                    Stroke::new(1.0_f32, ThemePalette::ca(pal_dk.border_dark, 95)),
                );
                let _ = dock_rnd;
                let dur = cur.duration_sec.max(1.0);
                let seek_r = egui::Rect::from_min_size(
                    egui::pos2(full_r.left() + 14.0, full_r.top()),
                    Vec2::new((full_r.width() - 28.0).max(40.0), 8.0),
                );
                let s_resp = ui.interact(seek_r.expand2(Vec2::new(0.0, 6.0)), ui.id().with("dock_seek"), Sense::click_and_drag());
                let is_holding = s_resp.dragged() || s_resp.is_pointer_button_down_on();
                if s_resp.hovered() || is_holding {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("dock_seek_dragging"), is_holding));

                if is_holding && seek_r.width() > 0.0 {
                    if let Some(p) = s_resp.interact_pointer_pos().or_else(|| ctx.input(|i| i.pointer.latest_pos())) {
                        let t = (((p.x - seek_r.left()) / seek_r.width()).clamp(0.0, 1.0) * dur).min((dur - 0.8).max(0.0));
                        self.current_pos = t;
                    }
                }
                if (s_resp.clicked() || s_resp.drag_stopped()) && seek_r.width() > 0.0 {
                    if let Some(p) = s_resp.interact_pointer_pos().or_else(|| ctx.input(|i| i.pointer.latest_pos())) {
                        let t = (((p.x - seek_r.left()) / seek_r.width()).clamp(0.0, 1.0) * dur).min((dur - 0.8).max(0.0));
                        self.commit_seek(t);
                    }
                }

                let pal = active_palette();
                let is_hov = s_resp.hovered() || is_holding;
                let sh_t = smoothstep(ctx.animate_bool_with_time(s_resp.id.with("dk_sh"), is_hov, 0.14));
                let bar_h = 2.6 + sh_t * 2.2;
                let bg_line = egui::Rect::from_min_size(
                    egui::pos2(full_r.left() + 14.0, full_r.top() + 0.5),
                    Vec2::new((full_r.width() - 28.0).max(40.0), bar_h),
                );
                let bar_rnd = Rounding::same(bar_h * 0.5);
                ui.painter().rect_filled(bg_line, bar_rnd, lerp_color(dock_fill, Color32::WHITE, 0.09));

                let cur_ratio = (self.current_pos / dur).clamp(0.0, 1.0);
                let prog_w = bg_line.width() * cur_ratio;
                let cur_x = bg_line.left() + prog_w;

                let hover_pos_opt = if is_hov {
                    ctx.input(|i| i.pointer.hover_pos())
                        .or_else(|| s_resp.interact_pointer_pos())
                        .or_else(|| ctx.input(|i| i.pointer.latest_pos()))
                } else {
                    None
                };

                if let Some(hp) = hover_pos_opt {
                    let hr = ((hp.x - bg_line.left()) / bg_line.width().max(1.0)).clamp(0.0, 1.0);
                    let hx = bg_line.left() + bg_line.width() * hr;
                    let hl_r = egui::Rect::from_min_max(
                        egui::pos2(cur_x.min(hx), bg_line.top()),
                        egui::pos2(cur_x.max(hx), bg_line.bottom()),
                    );
                    ui.painter().rect_filled(hl_r, bar_rnd, ThemePalette::ca(pal.accent_neon, 85));
                }

                if prog_w > 0.5 {
                    ui.painter().rect_filled(egui::Rect::from_min_size(bg_line.min, Vec2::new(prog_w, bar_h)), bar_rnd, c_neon());
                }

                if !self.avatar_lightbox_open && !self.show_lyrics && (sh_t > 0.04 || hover_pos_opt.is_some()) {
                    let ov_painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("dock_seek_overlay"),
                    ));
                    if sh_t > 0.04 {
                        let knob_r = 5.0 * sh_t;
                        let knob_x = cur_x.clamp(bg_line.left() + knob_r, bg_line.right() - knob_r);
                        let knob_c = egui::pos2(knob_x, bg_line.center().y);
                        ov_painter.circle_filled(knob_c, knob_r + 3.0, ThemePalette::ca(pal.accent_neon, (sh_t * 65.0) as u8));
                        ov_painter.circle_filled(knob_c, knob_r, Color32::WHITE);
                    }
                    if let Some(hp) = hover_pos_opt {
                        let hr = ((hp.x - bg_line.left()) / bg_line.width().max(1.0)).clamp(0.0, 1.0);
                        let hx = bg_line.left() + bg_line.width() * hr;
                        let badge_x = hx.clamp(full_r.left() + 26.0, full_r.right() - 26.0);
                        let bdg = egui::Rect::from_center_size(
                            egui::pos2(badge_x, full_r.top() - 16.0),
                            Vec2::new(46.0, 21.0),
                        );
                        paint_soft_shadow(&ov_painter, bdg, Rounding::same(7.0), 0.45 * sh_t);
                        ov_painter.rect(bdg, Rounding::same(7.0), c_bg_bar(), hairline_stroke(24));
                        ov_painter.text(
                            bdg.center(),
                            egui::Align2::CENTER_CENTER,
                            format_time(hr * dur),
                            FontId::proportional(10.8),
                            Color32::WHITE,
                        );
                    }
                }

                let inner = full_r.shrink2(Vec2::new(20.0, 8.0));
                let cy = inner.center().y + 2.0;
                let cov_r = egui::Rect::from_center_size(egui::pos2(inner.left() + 22.0, cy), Vec2::splat(44.0));
                let cov_resp = ui.interact(cov_r, ui.id().with("dock_cov"), Sense::click());
                if cov_resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let (ch_d, cp_d, _) = animate_btn_feel(ctx, &cov_resp, true);
                let draw_cov_r = cov_r.expand(ch_d * 1.4 - cp_d * 1.4);
                if let Some(url) = &cur.cover_url {
                    paint_uri_image(ui, cover_url_sized(url, 96), draw_cov_r, Rounding::same(7.0), Color32::WHITE);
                } else {
                    ui.painter().rect(draw_cov_r, Rounding::same(7.0), c_bg_widget(), hairline_stroke(18));
                }
                if cov_resp.clicked() {
                    self.go_to_player_home(false);
                }

                let t_str = truncate_ellipsis(&cur.title, 28);
                let a_str = truncate_ellipsis(&cur.artist, 30);
                ui.painter().text(egui::pos2(cov_r.right() + 12.0, cy - 8.5), egui::Align2::LEFT_CENTER, t_str, font_bold(13.0), Color32::WHITE);
                let a_font = FontId::proportional(11.4);
                let a_pos = egui::pos2(cov_r.right() + 12.0, cy + 9.0);
                let a_sz = ui.fonts(|f| f.layout_no_wrap(a_str.clone(), a_font.clone(), Color32::WHITE).size());
                let a_rect = egui::Rect::from_min_size(
                    egui::pos2(a_pos.x - 2.0, a_pos.y - a_sz.y * 0.5 - 2.0),
                    Vec2::new(a_sz.x + 6.0, a_sz.y + 4.0),
                );
                let a_resp = ui.interact(a_rect, ui.id().with("dock_artist_btn"), Sense::click());
                if a_resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                let ah_t = smoothstep(ctx.animate_bool_with_time(a_resp.id.with("dk_ah"), a_resp.hovered(), 0.12));
                let a_col = lerp_color(c_text_gray(), Color32::WHITE, ah_t);
                ui.painter().text(a_pos, egui::Align2::LEFT_CENTER, a_str, a_font, a_col);
                if cur.provider != TrackProvider::Local {
                    ui.painter().circle_filled(
                        egui::pos2(a_pos.x + a_sz.x + 7.5, cy + 9.5),
                        3.0,
                        ThemePalette::c(cur.provider.badge_rgb()),
                    );
                }
                if ah_t > 0.04 {
                    let uy = a_pos.y + a_sz.y * 0.5 + 0.5;
                    ui.painter().line_segment(
                        [egui::pos2(a_pos.x, uy), egui::pos2(a_pos.x + a_sz.x, uy)],
                        Stroke::new(1.0_f32, Color32::from_white_alpha((ah_t * 175.0) as u8)),
                    );
                }
                if a_resp.clicked() {
                    self.open_track_artist_or_picker(&cur, ctx);
                }

                let cx = full_r.center().x;
                let is_ym = self.can_like_current();
                let dk_more_r = egui::Rect::from_center_size(egui::pos2(cx + 126.0, cy), Vec2::splat(32.0));
                let sl_r = egui::Rect::from_center_size(egui::pos2(inner.right() - 48.0, cy), Vec2::new(82.0, 18.0));
                let vr = egui::Rect::from_center_size(egui::pos2(sl_r.left() - 22.0, cy), Vec2::splat(30.0));

                let (dk_lk, dk_pv, dk_pl, dk_nx, dk_lr, dk_mr_hov, dk_mr_clk, v_resp) = {
                    let ic_map = &self.skin_assets.icons;
                    let ic = |k: &str| ic_map.get(k);
                    let lk = draw_media_icon_btn_ex(ui, "dk_lk", egui::Rect::from_center_size(egui::pos2(cx - 88.0, cy), Vec2::splat(32.0)), MediaIcon::Heart(cur.liked), false, !is_ym, true, 0.0, ic("like")).clicked();
                    let pv = draw_media_icon_btn_ex(ui, "dk_pv", egui::Rect::from_center_size(egui::pos2(cx - 46.0, cy), Vec2::splat(34.0)), MediaIcon::Prev, false, false, false, 0.0, ic("prev")).clicked();
                    let (p_ic, p_k) = if self.is_playing { (MediaIcon::Pause, "pause") } else { (MediaIcon::Play, "play") };
                    let play_beat = if self.config.beat_reactive && self.config.play_btn_pulse { beat } else { 0.0 };
                    let pl = draw_media_icon_btn_ex(ui, "dk_pl", egui::Rect::from_center_size(egui::pos2(cx, cy), Vec2::splat(40.0)), p_ic, true, false, false, play_beat, ic(p_k)).clicked();
                    let nx = draw_media_icon_btn_ex(ui, "dk_nx", egui::Rect::from_center_size(egui::pos2(cx + 46.0, cy), Vec2::splat(34.0)), MediaIcon::Next, false, false, false, 0.0, ic("next")).clicked();
                    let lr = draw_media_icon_btn_ex(ui, "dk_lr", egui::Rect::from_center_size(egui::pos2(cx + 88.0, cy), Vec2::splat(32.0)), MediaIcon::Lyrics(self.show_lyrics), false, false, true, 0.0, ic("lyrics")).clicked();
                    let dm = draw_media_icon_btn_ex(ui, "dk_mr", dk_more_r, MediaIcon::More(self.player_more_open), false, false, true, 0.0, ic("more"));
                    let vr_r = draw_media_icon_btn_ex(ui, "dk_vl", vr, MediaIcon::Volume(self.config.volume), false, false, true, 0.0, ic("volume"));
                    (lk, pv, pl, nx, lr, dm.hovered(), dm.clicked(), vr_r)
                };

                if dk_lk { self.toggle_current_like(); }
                if dk_pv { self.step_prev_or_restart(ctx); }
                if dk_pl { self.toggle_play_pause(ctx); }
                if dk_nx { self.step_next(false, false, ctx); }
                if dk_lr {
                    self.show_lyrics = !self.show_lyrics;
                    if self.show_lyrics { self.request_lyrics_for_current(ctx); }
                }
                if dk_mr_hov {
                    self.player_more_anchor = dk_more_r.center();
                    if !self.player_more_open {
                        self.player_more_open = true;
                        ctx.request_repaint();
                    }
                    self.player_more_leave_at = None;
                }
                if dk_mr_clk {
                    self.player_more_anchor = dk_more_r.center();
                    self.player_more_open = true;
                    self.player_more_pinned = !self.player_more_pinned;
                    self.player_more_leave_at = None;
                }

                let sl_resp = ui.interact(sl_r, ui.id().with("dk_vol_sl"), Sense::click_and_drag());
                if sl_resp.hovered() || sl_resp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if sl_resp.clicked() || sl_resp.dragged() {
                    if let Some(p) = sl_resp.interact_pointer_pos() {
                        self.config.volume = ((p.x - sl_r.left()) / sl_r.width()).clamp(0.0, 1.0);
                        self.display_volume = self.config.volume;
                        let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
                        self.mark_config_dirty();
                    }
                }
                let cy_sl = sl_r.center().y.round();
                let tr_r = egui::Rect::from_min_max(
                    egui::pos2(sl_r.left().round(), cy_sl - 2.0),
                    egui::pos2(sl_r.right().round(), cy_sl + 2.0),
                );
                let tr_col = lerp_color(c_bg_bar(), c_text_pri(), 0.28);
                ui.painter().rect_filled(tr_r, Rounding::same(1.5), tr_col);
                let vol_clamped = self.display_volume.clamp(0.0, 1.0);
                let vw = (tr_r.width() * vol_clamped).round();
                if vw >= 2.0 {
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(tr_r.min, Vec2::new(vw, tr_r.height())),
                        Rounding::same((vw * 0.4).min(1.5)),
                        c_neon(),
                    );
                }
                ui.painter().circle_filled(
                    egui::pos2(tr_r.left() + tr_r.width() * vol_clamped, tr_r.center().y),
                    4.6,
                    Color32::WHITE,
                );

                if v_resp.clicked() {
                    if self.config.volume > 0.01 {
                        self.pre_mute_volume = self.config.volume;
                        self.config.volume = 0.0;
                    } else {
                        self.config.volume = self.pre_mute_volume.clamp(0.1, 1.0);
                    }
                    let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
                    self.mark_config_dirty();
                }
                if v_resp.hovered() || sl_resp.hovered() {
                    let raw = ui.input(|i| i.raw_scroll_delta.y);
                    if raw.abs() > 0.01 {
                        self.adjust_volume_step((raw * 0.0012).clamp(-0.05, 0.05));
                    }
                }

                let time_txt = format!("{} / {}", format_time(self.current_pos), format_time(dur));
                paint_tabular_time(ui.painter(), egui::pos2(vr.left() - 10.0, cy), egui::Align2::RIGHT_CENTER, &time_txt, FontId::proportional(11.3), c_text_gray());
            });
    }

    pub(super) fn render_mascot_layer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, full_r: egui::Rect, beat: f32) {
        let (m_g, aspect) = if !self.is_playing {
            if let Some(idle_g) = self.skin_assets.mascot_idle_tex.clone() {
                (idle_g, self.skin_assets.mascot_idle_aspect)
            } else if let Some(main_g) = self.skin_assets.mascot_tex.clone() {
                (main_g, self.skin_assets.mascot_aspect)
            } else {
                return;
            }
        } else if let Some(main_g) = self.skin_assets.mascot_tex.clone() {
            (main_g, self.skin_assets.mascot_aspect)
        } else if let Some(idle_g) = self.skin_assets.mascot_idle_tex.clone() {
            (idle_g, self.skin_assets.mascot_idle_aspect)
        } else {
            return;
        };

        let mut pal = active_palette();
        let t_now = ctx.input(|i| i.time) as f32;
        let (a_jump, a_pulse, a_float, a_sway, a_tilt) = pal.resolved_mascot_anims();
        let spd = pal.mascot_anim_speed.clamp(0.35, 2.4);
        let active_beat = if self.is_playing { beat } else { 0.0 };

        let mut dx_anim = 0.0_f32;
        let mut dy_anim = 0.0_f32;
        let mut scale_anim = 1.0_f32;
        let mut tilt_rad = 0.0_f32;

        if a_jump > 0.01 {
            dy_anim -= active_beat * 11.0 * a_jump;
        }
        if a_pulse > 0.01 {
            scale_anim += active_beat * 0.075 * a_pulse;
        }
        if a_float > 0.01 {
            let amp = if self.is_playing { 7.5 + active_beat * 3.0 } else { 5.0 };
            dy_anim += (t_now * 1.85 * spd).sin() * amp * a_float;
        }
        if a_sway > 0.01 {
            let amp = if self.is_playing { 4.0 + active_beat * 6.5 } else { 2.5 };
            dx_anim += (t_now * 2.3 * spd).sin() * amp * a_sway;
        }
        if a_tilt > 0.01 {
            let deg = if self.is_playing { 2.8 + active_beat * 4.2 } else { 1.4 };
            tilt_rad += ((t_now * 2.1 * spd).sin() * deg * a_tilt).to_radians();
        }

        if (a_float > 0.01 || a_sway > 0.01 || a_tilt > 0.01)
            && ctx.input(|i| i.viewport().focused.unwrap_or(true))
        {
            ctx.request_repaint_after(Duration::from_millis(if self.is_playing { 28 } else { 55 }));
        }

        let mh = (full_r.height() * 0.52 * pal.mascot_scale * scale_anim).clamp(90.0, 620.0);
        let mw = mh * aspect.clamp(0.32, 2.0);

        let anchor = pal.resolved_mascot_anchor();
        let (base_x, base_y) = match anchor {
            1 => (full_r.left() + 8.0, full_r.bottom() - mh),
            2 => (full_r.right() - mw - 8.0, full_r.top() + 36.0),
            3 => (full_r.left() + 8.0, full_r.top() + 36.0),
            4 => (full_r.center().x - mw * 0.5, full_r.bottom() - mh),
            _ => (full_r.right() - mw - 8.0, full_r.bottom() - mh),
        };

        let mr = egui::Rect::from_min_size(
            egui::pos2(base_x + pal.mascot_offset_x + dx_anim, base_y + pal.mascot_offset_y + dy_anim),
            Vec2::new(mw, mh),
        );

        // Плавный GPU-ореол за маскотом с реакцией на бит
        if pal.mascot_glow > 0.02 {
            let glow_k = pal.mascot_glow * (0.65 + active_beat * 0.85);
            paint_radial_glow(
                ui.painter(),
                mr.center(),
                mr.width().max(mr.height()) * 0.58,
                pal.accent_neon,
                glow_k,
            );
        }

        // Тонировка маскота под цвет темы
        let base_white = Color32::WHITE;
        let tinted = lerp_color(base_white, c_neon(), pal.mascot_tint.clamp(0.0, 0.55));
        let final_tint = Color32::from_rgba_unmultiplied(
            tinted.r(),
            tinted.g(),
            tinted.b(),
            (pal.mascot_alpha.clamp(0.05, 1.0) * 255.0) as u8,
        );

        let tex_id = m_g.current_texture(ctx).id();
        let (u0, u1) = if pal.mascot_flip_x { (1.0_f32, 0.0_f32) } else { (0.0_f32, 1.0_f32) };
        if tilt_rad.abs() > 0.0005 {
            // Плавный поворот вокруг нижней центральной точки (естественное качание в ритм)
            let pivot = egui::pos2(mr.center().x, mr.bottom());
            let (s, c) = tilt_rad.sin_cos();
            let rot = |p: egui::Pos2| -> egui::Pos2 {
                let d = p - pivot;
                egui::pos2(pivot.x + d.x * c - d.y * s, pivot.y + d.x * s + d.y * c)
            };
            let mut mesh = egui::Mesh::with_texture(tex_id);
            let verts = [
                (rot(mr.left_top()), egui::pos2(u0, 0.0)),
                (rot(mr.right_top()), egui::pos2(u1, 0.0)),
                (rot(mr.right_bottom()), egui::pos2(u1, 1.0)),
                (rot(mr.left_bottom()), egui::pos2(u0, 1.0)),
            ];
            for (pos, uv) in verts {
                mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: final_tint });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ui.painter().add(egui::Shape::mesh(mesh));
        } else {
            let uv = egui::Rect::from_min_max(egui::pos2(u0, 0.0), egui::pos2(u1, 1.0));
            ui.painter().image(tex_id, mr, uv, final_tint);
        }

        // Интерактивное перетаскивание и зум мышкой в режиме настройки маскота
        if self.mascot_edit_mode && self.active_tab == LeftTab::Themes {
            let m_resp = ui.interact(mr, ui.id().with("mascot_drag_handle"), Sense::click_and_drag());
            if m_resp.hovered() || m_resp.dragged() {
                ctx.set_cursor_icon(if m_resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
            }
            ui.painter().rect_stroke(mr, Rounding::same(8.0), Stroke::new(1.5_f32, c_neon()));
            let badge = egui::Rect::from_center_size(egui::pos2(mr.center().x, mr.top() + 14.0), Vec2::new(132.0, 20.0));
            ui.painter().rect_filled(badge, Rounding::same(6.0), Color32::from_black_alpha(185));
            ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, "Перетащите / Колёсико", FontId::proportional(10.0), Color32::WHITE);

            let mut changed = false;
            if m_resp.dragged() {
                let d = m_resp.drag_delta();
                pal.mascot_offset_x = (pal.mascot_offset_x + d.x).clamp(-260.0, 260.0);
                pal.mascot_offset_y = (pal.mascot_offset_y + d.y).clamp(-260.0, 260.0);
                changed = true;
            }
            if m_resp.hovered() {
                let scroll = ui.input(|i| i.raw_scroll_delta.y);
                if scroll.abs() > 0.1 {
                    pal.mascot_scale = (pal.mascot_scale + scroll * 0.0012).clamp(0.30, 1.95);
                    changed = true;
                }
            }
            if changed {
                self.base_palette.mascot_offset_x = pal.mascot_offset_x;
                self.base_palette.mascot_offset_y = pal.mascot_offset_y;
                self.base_palette.mascot_scale = pal.mascot_scale;
                self.config.custom_palette = self.base_palette;
                self.apply_effective_palette(ctx, false);
                if self.config.active_theme.starts_with("Skin: ") {
                    self.skin_dirty_at = Some(Instant::now());
                } else {
                    self.config.active_theme = "Custom".into();
                }
                self.mark_config_dirty();
            }
        }
    }

    pub(super) fn render_right_player(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = active_palette();
        let full_r = ui.max_rect();
        let beat = if self.config.beat_reactive { self.smooth_beat } else { 0.0 };

        let use_bh_stage = pal.stage_glow_enabled
            && pal.stage_glow_style == 6
            && !self.black_hole_gl.lock().map(|r| r.is_failed()).unwrap_or(true);
        let bh_bg_alpha = (pal.bg_image_alpha + if pal.beat_mode == 2 { beat * 0.14 } else { 0.0 }).clamp(0.0, 1.0);
        let bh_bg_tex_id = if let Some(bg_g) = &self.skin_assets.bg_tex {
            let tex = bg_g.current_texture(ctx);
            if !use_bh_stage {
                let a = (bh_bg_alpha * 255.0) as u8;
                egui::Image::from_texture(tex).tint(Color32::from_white_alpha(a)).paint_at(ui, full_r);
            }
            Some(tex.id())
        } else {
            None
        };

        // Резервируем слоты под свет сцены, живой FFT-спектр и мягкую подложку читаемости текста
        let stage_bg_painter = ui.painter().with_clip_rect(full_r);
        let stage_glow_slot = stage_bg_painter.add(egui::Shape::Noop);
        let fft_bg_slot = stage_bg_painter.add(egui::Shape::Noop);
        if self.skin_assets.bg_tex.is_some() || pal.stage_glow_enabled {
            let scrim_top = full_r.top() + full_r.height() * 0.50;
            let scrim_mid = full_r.top() + full_r.height() * 0.74;
            let base = pal.bg_main;
            let c0 = Color32::from_rgba_unmultiplied(base.0, base.1, base.2, 0);
            let c1 = Color32::from_rgba_unmultiplied(base.0, base.1, base.2, if self.skin_assets.bg_tex.is_some() { 135 } else { 80 });
            let c2 = Color32::from_rgba_unmultiplied(base.0, base.1, base.2, if self.skin_assets.bg_tex.is_some() { 205 } else { 140 });
            let mut mesh = egui::Mesh::default();
            let x0 = full_r.left();
            let x1 = full_r.right();
            let uv = egui::Pos2::ZERO;
            mesh.colored_vertex(egui::pos2(x0, scrim_top), c0);
            mesh.colored_vertex(egui::pos2(x1, scrim_top), c0);
            mesh.colored_vertex(egui::pos2(x0, scrim_mid), c1);
            mesh.colored_vertex(egui::pos2(x1, scrim_mid), c1);
            mesh.colored_vertex(egui::pos2(x0, full_r.bottom()), c2);
            mesh.colored_vertex(egui::pos2(x1, full_r.bottom()), c2);
            let _ = uv;
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 3, 2);
            mesh.add_triangle(2, 3, 4);
            mesh.add_triangle(3, 5, 4);
            stage_bg_painter.add(egui::Shape::mesh(mesh));
        }

        if !pal.mascot_foreground {
            self.render_mascot_layer(ui, ctx, full_r, beat);
        }

        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let scale = (avail_h / 540.0).min(avail_w / 620.0).clamp(0.92, 1.85);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            if self.active_tab != LeftTab::Wave {
                let (_, def_lbl) = self.effective_primary_provider().default_wave_station();
                let w_lbl = if self.playback_ctx == PlaybackContext::Wave { "Обновить поток" } else { def_lbl };
                if pill_action_btn(ui, w_lbl, self.playback_ctx == PlaybackContext::Wave) {
                    self.launch_or_shake_wave(ctx);
                }
            }
            let vibe_lbl = self.active_vibe.pill_label();
            let vibe_acc = self.active_vibe.is_active() || self.active_tab == LeftTab::Sound;
            if pill_action_btn(ui, &vibe_lbl, vibe_acc) {
                self.mascot_edit_mode = false;
                self.active_tab = if self.active_tab == LeftTab::Sound {
                    match self.last_stage_tab {
                        LeftTab::Wave => LeftTab::Wave,
                        _ => LeftTab::Likes,
                    }
                } else {
                    if matches!(self.active_tab, LeftTab::Likes | LeftTab::Wave) {
                        self.last_stage_tab = self.active_tab;
                    }
                    LeftTab::Sound
                };
            }
            if !self.user_queue.is_empty() && pill_action_btn(ui, &format!("Очередь: {}", self.user_queue.len()), false) {
                self.active_tab = LeftTab::QueueHistory;
                self.queue_subtab_history = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0);
                if pill_action_btn(ui, "Сон", false) {
                    self.toggle_sleep_mode(ctx);
                }
            });
        });

        let cover_side = (avail_h * 0.42).min(avail_w * 0.55).clamp(192.0, 400.0);
        let title_sz = (20.5 * scale).clamp(18.5, 32.0);
        let artist_sz = (13.5 * scale).clamp(13.0, 19.0);
        let btn_sm = (35.0 * scale).clamp(33.0, 48.0);
        let btn_lg = (48.0 * scale).clamp(44.0, 66.0);
        let gap_y = (16.5 * scale).clamp(11.0, 28.0);

        let content_h = cover_side + gap_y * 2.7 + title_sz + artist_sz + 28.0 + btn_lg;
        ui.add_space(((avail_h - 38.0 - content_h) * 0.45).max(8.0));

        let mut stage_cover_left = full_r.center().x - cover_side * 0.5;
        let mut stage_seek_left = full_r.center().x - 260.0;
        let mut stage_seek_top = full_r.bottom() - 148.0;

        ui.vertical_centered(|ui| {
            let cover_size = Vec2::splat(cover_side);
            let rounding = Rounding::same((16.0 * scale).clamp(14.0, 24.0));

            {
                let (slot_rect, resp) = ui.allocate_exact_size(cover_size, Sense::click());
                stage_cover_left = slot_rect.left();
                let (cov_hov, cov_prs, _) = animate_btn_feel(ctx, &resp, self.current_track.is_some());
                let tr_el = self.track_transition_start.elapsed().as_secs_f32();
                let tr_dur = 0.28_f32;
                let tr_prog = if tr_el < tr_dur {
                    ctx.request_repaint();
                    let p = (tr_el / tr_dur).clamp(0.0, 1.0);
                    1.0 - (1.0 - p).powi(3)
                } else {
                    1.0
                };
                let pop_in = -(1.0 - tr_prog) * (cover_side * 0.036);
                let slide_dx = (1.0 - tr_prog) * 20.0 * self.track_slide_dir;
                let cover_pulse = if pal.stage_glow_style == 7 {
                    if self.config.beat_reactive { self.smooth_sub_bass * 1.9 } else { 0.0 }
                } else {
                    beat * 2.8
                };
                let breath = cover_pulse * scale + cov_hov * 1.8 - cov_prs * 3.0 + pop_in;
                let draw_r = slot_rect.expand(breath).translate(Vec2::new(slide_dx, 0.0));

                // Кольца ритма (режим 1) — плавные расходящиеся волны при ударах баса
                if pal.beat_mode == 1 && !self.beat_ripples.is_empty() {
                    for &prog in &self.beat_ripples {
                        let ease_p = 1.0 - (1.0 - prog).powi(2);
                        let exp = 6.0 + ease_p * 44.0 * scale;
                        let a = ((1.0 - prog).powf(1.6) * 95.0 * pal.glow_strength).clamp(0.0, 110.0) as u8;
                        if a > 1 {
                            let rr = draw_r.expand(exp);
                            ui.painter().rect_stroke(
                                rr,
                                Rounding::same(rounding.nw + exp * 0.45),
                                Stroke::new(1.6_f32, ThemePalette::ca(pal.accent_neon, a)),
                            );
                        }
                    }
                }

                let glow_pal = self.stage_glow_palette();
                if pal.stage_glow_enabled {
                    if use_bh_stage {
                        let real_t = ctx.input(|i| i.time) as f32;
                        let bh_bright = if pal.beat_mode == 2 {
                            (0.90 + beat * 0.82) * pal.glow_strength
                        } else {
                            (0.76 + beat * 0.52) * pal.glow_strength
                        };
                        let bh_u = self.make_black_hole_uniforms(
                            ctx,
                            full_r,
                            draw_r.center(),
                            cover_side,
                            glow_pal,
                            bh_bright,
                            1.0,
                            real_t,
                            beat,
                            bh_bg_tex_id,
                            bh_bg_alpha,
                            true,
                        );
                        stage_bg_painter.set(
                            stage_glow_slot,
                            build_black_hole_shape(full_r, Arc::clone(&self.black_hole_gl), bh_u),
                        );
                    } else {
                        let is_v2 = pal.stage_glow_style == 7;
                        let stage_t = if is_v2 {
                            self.nebula_v2_phase
                        } else if matches!(pal.stage_glow_style, 1 | 3 | 4 | 5) {
                            self.nebula_phase
                        } else {
                            ctx.input(|i| i.time) as f32
                        };
                        let glow_beat = if is_v2 {
                            if self.config.beat_reactive { self.smooth_sub_bass } else { 0.0 }
                        } else {
                            beat
                        };
                        let stage_k = if is_v2 {
                            if pal.beat_mode == 2 {
                                (0.60 + glow_beat * 0.64) * pal.glow_strength
                            } else {
                                (0.48 + glow_beat * 0.42) * pal.glow_strength
                            }
                        } else if pal.beat_mode == 2 {
                            (0.56 + glow_beat * 1.05) * pal.glow_strength
                        } else {
                            (0.38 + glow_beat * 0.56) * pal.glow_strength
                        };
                        let stage_rad = (cover_side * if is_v2 { 1.66 } else { 1.54 })
                            .min(full_r.width().min(full_r.height()) * if is_v2 { 0.72 } else { 0.64 });
                        stage_bg_painter.set(
                            stage_glow_slot,
                            build_stage_glow_shape(draw_r.center(), stage_rad, glow_pal, stage_k, glow_beat, stage_t, self.nebula_hue_offset),
                        );
                    }
                }
                if pal.fft_enabled {
                    stage_bg_painter.set(
                        fft_bg_slot,
                        self.build_fft_stage_shape(full_r, draw_r, pal, scale),
                    );
                }
                paint_soft_shadow(ui.painter(), draw_r, rounding, 1.0);

                // Плавный кроссфейд со старой обложкой при переключении трека
                if tr_prog < 0.995 {
                    if let Some(old_url) = self.prev_cover_url.clone() {
                        let old_a = ((1.0 - tr_prog) * 235.0).clamp(0.0, 235.0) as u8;
                        let old_r = slot_rect
                            .expand(beat * 2.0 * scale - tr_prog * 5.0)
                            .translate(Vec2::new(-tr_prog * 14.0 * self.track_slide_dir, 0.0));
                        paint_uri_image(ui, old_url, old_r, rounding, Color32::from_white_alpha(old_a));
                    }
                }

                if let Some(url) = self.current_track.as_ref().and_then(|t| t.cover_url.clone()) {
                    let cur_a = (tr_prog * 255.0).clamp(0.0, 255.0) as u8;
                    paint_uri_image(ui, url, draw_r, rounding, Color32::from_white_alpha(cur_a));
                    // Тонкий стеклянный кант-блик по контуру обложки (Apple Music / Arc polish)
                    let rim_a = ((22.0 + cov_hov * 28.0) * tr_prog).min(64.0) as u8;
                    ui.painter().rect_stroke(draw_r.shrink(0.5), rounding, Stroke::new(1.0_f32, Color32::from_white_alpha(rim_a)));
                    let _ = cov_hov;
                    // Деликатное пульсирующее свечение кромки ТОЛЬКО во время реальной буферизации аудио
                    if self.is_track_buffering() {
                        let t_ld = ctx.input(|i| i.time) as f32;
                        let p_ld = (t_ld * 3.4).sin() * 0.5 + 0.5;
                        ui.painter().rect_stroke(
                            draw_r,
                            rounding,
                            Stroke::new(1.6_f32, ThemePalette::ca(pal.accent_neon, (60.0 + p_ld * 115.0) as u8)),
                        );
                        ctx.request_repaint_after(Duration::from_millis(20));
                    }
                } else {
                    ui.painter().rect(draw_r, rounding, c_bg_card(), hairline_stroke(20));
                    let c = draw_r.center();
                    let t_now = ctx.input(|i| i.time) as f32;
                    for i in 0..9 {
                        let off = (i as f32 - 4.0) * 11.0 * scale;
                        let wave = if self.is_playing {
                            ((t_now * 5.0 + i as f32 * 0.9).sin().abs() * 14.0 + beat * 38.0) * scale
                        } else {
                            4.0
                        };
                        let h = (10.0 * scale + wave).clamp(6.0, cover_side * 0.62);
                        let br = egui::Rect::from_center_size(egui::pos2(c.x + off, c.y), Vec2::new(5.0 * scale, h));
                        ui.painter().rect_filled(br, Rounding::same(2.5), lerp_color(c_deep(), c_neon(), (0.4 + beat * 0.6).clamp(0.0, 1.0)));
                    }
                }
                if resp.hovered() && self.current_track.is_some() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                show_nl_tooltip(&resp, "Открыть текст трека");
                if resp.clicked() && self.current_track.is_some() {
                    self.show_lyrics = true;
                    self.request_lyrics_for_current(ctx);
                }
            }

            ui.add_space(gap_y * 0.85);
            let (prov, title, artist, artists_vec, duration, liked) = if let Some(t) = &self.current_track {
                (t.provider, t.title.clone(), t.artist.clone(), t.resolved_artists(), t.duration_sec.max(1.0), t.liked)
            } else {
                (TrackProvider::Yandex, "Выберите трек".into(), "Ostinato".into(), Vec::new(), 100.0, false)
            };

            let txt_el = self.track_transition_start.elapsed().as_secs_f32();
            let txt_prog = if txt_el < 0.24 {
                ctx.request_repaint();
                1.0 - (1.0 - (txt_el / 0.24).clamp(0.0, 1.0)).powi(3)
            } else {
                1.0
            };
            let max_ch = ((avail_w * 0.82) / (title_sz * 0.54)).max(24.0) as usize;
            let short_t = truncate_ellipsis(&title, max_ch);

            let title_col = Color32::from_white_alpha((255.0 * (0.25 + 0.75 * txt_prog)) as u8);
            ui.label(RichText::new(short_t).font(font_bold(title_sz)).color(title_col));
            ui.add_space(4.0);

            // Каждый артист на фите кликается отдельно!
            let can_open_artist = self.current_track.is_some() && prov != TrackProvider::Local;
            if let Some(picked) = Self::render_clickable_artists_row(
                ui,
                ctx,
                "main_art",
                prov,
                &artists_vec,
                &artist,
                artist_sz,
                (avail_w * 0.82).max(160.0),
                0.25 + 0.75 * txt_prog,
                can_open_artist,
            ) {
                let aid = if picked.id.is_empty() { None } else { Some(picked.id) };
                self.navigate_to_artist(prov, aid, picked.name, ctx);
            }

            ui.add_space(gap_y);

            // --- Ползунок перемотки (полностью без дёргания и отскока назад) ---
            let bar_w = (avail_w * 0.74).clamp(210.0, 760.0);
            let (_, row_rect) = ui.allocate_space(Vec2::new(bar_w + 96.0, 24.0));
            stage_seek_left = row_rect.left();
            stage_seek_top = row_rect.top();
            let left_t = egui::Rect::from_min_size(row_rect.min, Vec2::new(42.0, 24.0));
            let right_t = egui::Rect::from_min_size(egui::pos2(row_rect.max.x - 42.0, row_rect.min.y), Vec2::new(42.0, 24.0));
            let seek_rect = egui::Rect::from_center_size(row_rect.center(), Vec2::new(bar_w, 22.0));
            let tf = (11.5 * scale.sqrt()).clamp(11.3, 13.5);
            paint_tabular_time(ui.painter(), left_t.left_center(), egui::Align2::LEFT_CENTER, &format_time(self.current_pos), FontId::proportional(tf), c_text_gray());
            paint_tabular_time(ui.painter(), right_t.right_center(), egui::Align2::RIGHT_CENTER, &format_time(duration), FontId::proportional(tf), c_text_gray());

            let seek_resp = ui.interact(seek_rect, ui.id().with("os_seek_bar"), Sense::click_and_drag());
            let is_holding = seek_resp.dragged() || seek_resp.is_pointer_button_down_on();
            if seek_resp.hovered() || is_holding {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("seek_dragging"), is_holding));
            let max_seek = (duration - 0.8).max(0.0);

            if is_holding && seek_rect.width() > 0.0 {
                if let Some(p) = seek_resp.interact_pointer_pos().or_else(|| ctx.input(|i| i.pointer.latest_pos())) {
                    self.current_pos = (((p.x - seek_rect.left()) / seek_rect.width()).clamp(0.0, 1.0) * duration).min(max_seek);
                }
            }
            if (seek_resp.clicked() || seek_resp.drag_stopped()) && seek_rect.width() > 0.0 {
                if let Some(p) = seek_resp.interact_pointer_pos().or_else(|| ctx.input(|i| i.pointer.latest_pos())) {
                    let target = (((p.x - seek_rect.left()) / seek_rect.width()).clamp(0.0, 1.0) * duration).min(max_seek);
                    self.commit_seek(target);
                }
            }

            let is_hov = seek_resp.hovered() || is_holding;
            let sh_t = smoothstep(ctx.animate_bool_with_time(seek_resp.id.with("sk_hov"), is_hov, 0.14));
            let th = (4.0 + sh_t * 2.2 + beat * 0.9) * scale.sqrt();
            let bg_line = egui::Rect::from_center_size(seek_rect.center(), Vec2::new(bar_w, th));
            ui.painter().rect_filled(bg_line, Rounding::same(th * 0.5), Color32::from_white_alpha(20));

            let cur_ratio = (self.current_pos / duration).clamp(0.0, 1.0);
            let cur_x = bg_line.left() + bar_w * cur_ratio;
            if is_hov {
                if let Some(hp) = ctx.input(|i| i.pointer.hover_pos()).or_else(|| seek_resp.interact_pointer_pos()) {
                    let hr = ((hp.x - bg_line.left()) / bar_w).clamp(0.0, 1.0);
                    let hx = bg_line.left() + bar_w * hr;
                    let hl_r = egui::Rect::from_min_max(egui::pos2(cur_x.min(hx), bg_line.top()), egui::pos2(cur_x.max(hx), bg_line.bottom()));
                    ui.painter().rect_filled(hl_r, Rounding::same(th * 0.5), ThemePalette::ca(pal.accent_neon, 85));
                    let bdg = egui::Rect::from_center_size(egui::pos2(hx, bg_line.top() - 19.0 - sh_t * 2.0), Vec2::new(48.0, 22.0));
                    paint_soft_shadow(ui.painter(), bdg, Rounding::same(7.0), 0.48 * sh_t);
                    ui.painter().rect(bdg, Rounding::same(7.0), c_bg_bar(), hairline_stroke(24));

                    ui.painter().text(bdg.center(), egui::Align2::CENTER_CENTER, format_time(hr * duration), FontId::proportional(10.8), Color32::WHITE);
                }
            }
            if bar_w * cur_ratio > 0.5 {
                let fr = egui::Rect::from_min_size(bg_line.min, Vec2::new(bar_w * cur_ratio, th));
                if beat > 0.12 || sh_t > 0.08 {
                    let glow_bar = fr.expand2(Vec2::new(0.0, 2.6));
                    ui.painter().rect_filled(glow_bar, Rounding::same(glow_bar.height() * 0.5), ThemePalette::ca(pal.accent_neon, ((24.0 + beat * 52.0) * pal.glow_strength).min(88.0) as u8));
                }
                ui.painter().rect_filled(fr, Rounding::same(th * 0.5), c_neon());
                if sh_t <= 0.25 && self.is_playing {
                    let tip_c = egui::pos2(cur_x, bg_line.center().y);
                    ui.painter().circle_filled(tip_c, th * 0.85, ThemePalette::ca(pal.accent_bright, (90.0 * (1.0 - sh_t * 3.0).clamp(0.0, 1.0)) as u8));
                }
            }
            if sh_t > 0.04 {
                let knob_r = (5.4 * sh_t) * scale.sqrt();
                let knob_c = egui::pos2(cur_x, bg_line.center().y);
                ui.painter().circle_filled(knob_c, knob_r + 3.0, ThemePalette::ca(pal.accent_neon, (sh_t * 65.0) as u8));
                ui.painter().circle_filled(knob_c, knob_r, Color32::WHITE);
            }

            ui.add_space(gap_y * 0.95);
            self.render_media_controls_row(ui, ctx, btn_sm, btn_lg, liked, beat);
        });

        if pal.mascot_foreground {
            self.render_mascot_layer(ui, ctx, full_r, beat);
        }

        // Живой интерактивный маскот (Ости) — отдельная механика, независимая от Стикера / GIF
        if self.config.mascot.enabled && self.config.mascot.show_in_app {
            let m_beat = if self.config.mascot.beat_reactive { self.smooth_beat } else { 0.0 };
            let m_sub = if self.config.mascot.beat_reactive { self.smooth_sub_bass } else { 0.0 };
            let eq3 = self.mascot_eq_bands();
            let total_plays = self.listening_stats.events.len();
            let acts = self.mascot_engine.render_in_app(
                ui,
                ctx,
                full_r,
                &mut self.config.mascot,
                self.is_playing,
                m_beat,
                m_sub,
                eq3,
                total_plays,
            );
            if acts.config_changed {
                self.mark_config_dirty();
            }
            if acts.open_editor {
                let pid = self.config.mascot.pack_id.clone();
                if let Err(e) = self.mascot_editor.open_pack(ctx, &pid) {
                    self.set_status(e, Some(4));
                }
            }
            if acts.open_ai_chat {
                self.ai_chat_open = true;
            }
        }

        let wave_reveal = smoothstep(1.0 - self.sub_panel_open_t);
        if self.active_tab == LeftTab::Wave || wave_reveal > 0.02 {
            self.render_wave_stage_overlay(ui, ctx, full_r, stage_cover_left, stage_seek_left, stage_seek_top, wave_reveal);
        }
    }

    /// Рисует компактный векторный глазик (открытый / перечёркнутый) для скрытия карусели и плашки Волны
    fn paint_wave_eye_icon(painter: &egui::Painter, c: egui::Pos2, open: bool, col: Color32) {
        let st = Stroke::new(1.35_f32, col);
        let pts_top: Vec<egui::Pos2> = (0..=8)
            .map(|i| {
                let t = (i as f32 / 8.0) * 2.0 - 1.0;
                egui::pos2(c.x + t * 6.4, c.y - (1.0 - t * t) * 3.8)
            })
            .collect();
        let pts_bot: Vec<egui::Pos2> = (0..=8)
            .map(|i| {
                let t = (i as f32 / 8.0) * 2.0 - 1.0;
                egui::pos2(c.x + t * 6.4, c.y + (1.0 - t * t) * 3.8)
            })
            .collect();
        painter.add(egui::Shape::line(pts_top, st));
        painter.add(egui::Shape::line(pts_bot, st));
        if open {
            painter.circle_filled(c, 2.0, col);
        } else {
            painter.circle_stroke(c, 1.8, Stroke::new(1.1_f32, col));
            painter.line_segment(
                [egui::pos2(c.x - 5.6, c.y + 5.0), egui::pos2(c.x + 5.6, c.y - 5.0)],
                Stroke::new(1.45_f32, col),
            );
        }
    }

    /// Рисует иконку музыкальной ноты внутри карточек карусели (в стиле референса Яндекс Музыки)
    fn paint_wave_note_icon(painter: &egui::Painter, c: egui::Pos2, col: Color32, scale: f32) {
        let st = Stroke::new(1.5 * scale, col);
        painter.line_segment([egui::pos2(c.x - 3.0 * scale, c.y + 4.0 * scale), egui::pos2(c.x - 3.0 * scale, c.y - 4.6 * scale)], st);
        painter.line_segment([egui::pos2(c.x + 4.4 * scale, c.y + 2.8 * scale), egui::pos2(c.x + 4.4 * scale, c.y - 5.6 * scale)], st);
        painter.line_segment([egui::pos2(c.x - 3.0 * scale, c.y - 4.6 * scale), egui::pos2(c.x + 4.4 * scale, c.y - 5.6 * scale)], Stroke::new(1.8 * scale, col));
        painter.circle_filled(egui::pos2(c.x - 5.0 * scale, c.y + 4.2 * scale), 2.5 * scale, col);
        painter.circle_filled(egui::pos2(c.x + 2.4 * scale, c.y + 3.0 * scale), 2.5 * scale, col);
    }

    fn ensure_wave_cards_cache(&mut self, active_prov: TrackProvider) {
        let cur_art_key = self
            .current_track
            .as_ref()
            .filter(|t| t.provider == active_prov)
            .map(|t| format!("{}:{}", t.artist_id.as_deref().unwrap_or(""), t.artist))
            .unwrap_or_default();
        let likes_len = match active_prov {
            TrackProvider::Yandex => self.ym_liked_artists.len() * 1000 + self.liked_tracks.len(),
            TrackProvider::YouTubeMusic => self.ytm_liked_artists.len() * 1000 + self.ytm_liked_tracks.len(),
            _ => self.sc_liked_artists.len() * 1000 + self.sc_cloud_liked_tracks.len() + self.config.sc_liked_tracks.len(),
        };
        let hist_len = self.history.len();
        let key = (active_prov, cur_art_key, likes_len, hist_len);
        if self.wave_cards_cache_key == key && !self.wave_cards_cache.is_empty() {
            return;
        }
        let same_prov = self.wave_cards_cache_key.0 == active_prov && !self.wave_cards_cache.is_empty();
        // Запоминаем карточку, к которой сейчас привязана рулетка, чтобы при обновлении списка
        // (смена трека / добавление артиста / изменение длины) выбранный артист НИКОГДА не улетал вверх!
        let anchor_card: Option<(String, Option<(&'static str, &'static str)>)> = if same_prov {
            let old_len = self.wave_cards_cache.len() as i32;
            let tgt_slot = self.wave_carousel_scroll_target.round() as i32;
            let old_idx = tgt_slot.rem_euclid(old_len) as usize;
            self.wave_cards_cache
                .get(old_idx)
                .map(|c| (c.station.clone(), c.ym_mood))
        } else {
            None
        };
        let prev_offset = self.wave_carousel_scroll - self.wave_carousel_scroll_target;
        self.wave_cards_cache_key = key;

        let mut cards: Vec<WaveCarouselCard> = Vec::with_capacity(14);
        match active_prov {
            TrackProvider::Yandex => {
                cards.push(WaveCarouselCard {
                    station: "user:onyourwave".into(),
                    label: "Моя волна".into(),
                    top_sub: None,
                    pill_label: "Моя волна".into(),
                    is_artist: false,
                    avatar_url: None,
                    ym_mood: Some(("all", "default")),
                });
                cards.push(WaveCarouselCard {
                    station: "genre:rap".into(),
                    label: "Йо, рэп".into(),
                    top_sub: None,
                    pill_label: "Йо, рэп".into(),
                    is_artist: false,
                    avatar_url: None,
                    ym_mood: None,
                });
                cards.push(WaveCarouselCard {
                    station: "genre:alternative".into(),
                    label: "Альтернатива".into(),
                    top_sub: None,
                    pill_label: "Альтернатива".into(),
                    is_artist: false,
                    avatar_url: None,
                    ym_mood: None,
                });
                cards.push(WaveCarouselCard {
                    station: "genre:electronics".into(),
                    label: "Хочется электроники".into(),
                    top_sub: None,
                    pill_label: "Электроника".into(),
                    is_artist: false,
                    avatar_url: None,
                    ym_mood: None,
                });
                cards.push(WaveCarouselCard {
                    station: "user:onyourwave".into(),
                    label: "Спокойная".into(),
                    top_sub: None,
                    pill_label: "Моя волна · Спокойная".into(),
                    is_artist: false,
                    avatar_url: None,
                    ym_mood: Some(("calm", "default")),
                });
                cards.push(WaveCarouselCard {
                    station: "user:onyourwave".into(),
                    label: "Незнакомое".into(),
                    top_sub: None,
                    pill_label: "Моя волна · Новое".into(),
                    is_artist: false,
                    avatar_url: None,
                    ym_mood: Some(("all", "discover")),
                });
                cards.push(WaveCarouselCard {
                    station: "user:onyourwave".into(),
                    label: "Бодрая".into(),
                    top_sub: None,
                    pill_label: "Моя волна · Бодрая".into(),
                    is_artist: false,
                    avatar_url: None,
                    ym_mood: Some(("active", "default")),
                });

                // Стабильный порядок артистов: сначала любимые исполнители и треки,
                // и только если текущий артист ещё не в списке — аккуратно добавляем его в конец,
                // не сдвигая и не перетасовывая остальных!
                let mut seen_art: Vec<String> = Vec::new();
                for a in &self.ym_liked_artists {
                    if seen_art.len() >= 6 { break; }
                    if !a.id.is_empty() && !seen_art.contains(&a.id) {
                        seen_art.push(a.id.clone());
                        cards.push(WaveCarouselCard {
                            station: format!("artist:{}", a.id),
                            label: a.name.clone(),
                            top_sub: Some("В стиле артиста"),
                            pill_label: format!("В стиле: {}", a.name),
                            is_artist: true,
                            avatar_url: a.avatar_url.clone(),
                            ym_mood: None,
                        });
                    }
                }
                for tr in self.liked_tracks.iter().take(24) {
                    if seen_art.len() >= 6 { break; }
                    if let Some(aid) = tr.artist_id.as_deref().filter(|s| !s.is_empty()) {
                        if !seen_art.iter().any(|x| x.as_str() == aid) {
                            let nm = tr.artist.split(',').next().unwrap_or(&tr.artist).trim().to_string();
                            seen_art.push(aid.to_string());
                            cards.push(WaveCarouselCard {
                                station: format!("artist:{}", aid),
                                label: nm.clone(),
                                top_sub: Some("В стиле артиста"),
                                pill_label: format!("В стиле: {}", nm),
                                is_artist: true,
                                avatar_url: tr.cover_url.clone(),
                                ym_mood: None,
                            });
                        }
                    }
                }
                if let Some(cur) = &self.current_track {
                    if cur.provider == TrackProvider::Yandex {
                        if let Some(aid) = cur.artist_id.as_deref().filter(|s| !s.is_empty()) {
                            if !seen_art.iter().any(|x| x.as_str() == aid) {
                                let nm = cur.artist.split(',').next().unwrap_or(&cur.artist).trim().to_string();
                                seen_art.push(aid.to_string());
                                cards.push(WaveCarouselCard {
                                    station: format!("artist:{}", aid),
                                    label: nm.clone(),
                                    top_sub: Some("В стиле артиста"),
                                    pill_label: format!("В стиле: {}", nm),
                                    is_artist: true,
                                    avatar_url: cur.cover_url.clone(),
                                    ym_mood: None,
                                });
                            }
                        }
                    }
                }
            }
            TrackProvider::YouTubeMusic => {
                for (st, lbl, pill) in [
                    ("ytm:supermix", "Супермикс", "Супермикс"),
                    ("ytm:discover", "Микс открытий", "Микс открытий"),
                    ("ytm:mood:focus", "Фокус", "Радио · Фокус"),
                    ("ytm:mood:energy", "Энергия", "Радио · Энергия"),
                    ("ytm:mood:relax", "Релакс", "Радио · Релакс"),
                    ("ytm:mood:workout", "Тренировка", "Радио · Тренировка"),
                    ("ytm:mood:hiphop", "Хип-хоп", "Радио · Хип-хоп"),
                ] {
                    cards.push(WaveCarouselCard {
                        station: st.into(),
                        label: lbl.into(),
                        top_sub: None,
                        pill_label: pill.into(),
                        is_artist: false,
                        avatar_url: None,
                        ym_mood: None,
                    });
                }
                let mut seen_art: Vec<String> = Vec::new();
                for a in &self.ytm_liked_artists {
                    if seen_art.len() >= 6 { break; }
                    let k = a.name.to_lowercase();
                    if !seen_art.contains(&k) {
                        seen_art.push(k);
                        cards.push(WaveCarouselCard {
                            station: format!("ytm:artist:{}|{}", a.id, a.name),
                            label: a.name.clone(),
                            top_sub: Some("В стиле артиста"),
                            pill_label: format!("В стиле: {}", a.name),
                            is_artist: true,
                            avatar_url: a.avatar_url.clone(),
                            ym_mood: None,
                        });
                    }
                }
                for tr in self.ytm_liked_tracks.iter().chain(self.history.iter()).take(32) {
                    if seen_art.len() >= 6 { break; }
                    if tr.provider == TrackProvider::YouTubeMusic {
                        let nm = tr.artist.split(',').next().unwrap_or(&tr.artist).trim().to_string();
                        let k = nm.to_lowercase();
                        if !nm.is_empty() && !seen_art.contains(&k) {
                            seen_art.push(k);
                            let aid = tr.artist_id.clone().unwrap_or_default();
                            cards.push(WaveCarouselCard {
                                station: format!("ytm:artist:{}|{}", aid, nm),
                                label: nm.clone(),
                                top_sub: Some("В стиле артиста"),
                                pill_label: format!("В стиле: {}", nm),
                                is_artist: true,
                                avatar_url: tr.cover_url.clone(),
                                ym_mood: None,
                            });
                        }
                    }
                }
            }
            _ => {
                for (st, lbl, pill) in [
                    ("sc:flow", "Поток по вкусу", "Поток SoundCloud"),
                    ("sc:tag:phonk", "#phonk", "Станция · #phonk"),
                    ("sc:tag:electronic", "#electronic", "Станция · #electronic"),
                    ("sc:tag:hiphop", "#hiphop", "Станция · #hiphop"),
                    ("sc:tag:ambient", "#ambient", "Станция · #ambient"),
                    ("sc:tag:dnb", "#dnb", "Станция · #dnb"),
                    ("sc:tag:lofi", "#lofi", "Станция · #lofi"),
                ] {
                    cards.push(WaveCarouselCard {
                        station: st.into(),
                        label: lbl.into(),
                        top_sub: None,
                        pill_label: pill.into(),
                        is_artist: false,
                        avatar_url: None,
                        ym_mood: None,
                    });
                }
                let mut seen_art: Vec<String> = Vec::new();
                for a in &self.sc_liked_artists {
                    if seen_art.len() >= 6 { break; }
                    let k = a.name.to_lowercase();
                    if !seen_art.contains(&k) {
                        seen_art.push(k);
                        cards.push(WaveCarouselCard {
                            station: format!("sc:artist:{}|{}", a.id, a.name),
                            label: a.name.clone(),
                            top_sub: Some("В стиле артиста"),
                            pill_label: format!("В стиле: {}", a.name),
                            is_artist: true,
                            avatar_url: a.avatar_url.clone(),
                            ym_mood: None,
                        });
                    }
                }
                for tr in self
                    .sc_cloud_liked_tracks
                    .iter()
                    .chain(self.config.sc_liked_tracks.iter())
                    .chain(self.history.iter())
                    .take(36)
                {
                    if seen_art.len() >= 6 { break; }
                    if tr.provider == TrackProvider::SoundCloud {
                        let nm = tr.artist.trim().to_string();
                        let k = nm.to_lowercase();
                        if !nm.is_empty() && !seen_art.contains(&k) {
                            seen_art.push(k);
                            let aid = tr.artist_id.clone().unwrap_or_default();
                            cards.push(WaveCarouselCard {
                                station: format!("sc:artist:{}|{}", aid, nm),
                                label: nm.clone(),
                                top_sub: Some("В стиле артиста"),
                                pill_label: format!("В стиле: {}", nm),
                                is_artist: true,
                                avatar_url: tr.cover_url.clone(),
                                ym_mood: None,
                            });
                        }
                    }
                }
            }
        }

        // Перепривязываем позицию рулетки к той же карточке-якорю с сохранением текущего дробного смещения!
        if let Some((ref anc_st, anc_mood)) = anchor_card {
            if let Some(new_idx) = cards
                .iter()
                .position(|c| c.station == *anc_st && c.ym_mood == anc_mood)
            {
                let new_target = new_idx as f32;
                self.wave_carousel_scroll_target = new_target;
                self.wave_carousel_scroll = new_target + prev_offset;
            }
        }
        self.wave_cards_cache = cards;
    }

    #[allow(clippy::too_many_arguments)]
    fn render_wave_stage_overlay(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        full_r: egui::Rect,
        cover_left: f32,
        seek_left: f32,
        seek_top: f32,
        wave_reveal: f32,
    ) {
        let pal = active_palette();
        let active_prov = self.effective_primary_provider();
        let in_wave_ctx = self.playback_ctx == PlaybackContext::Wave;
        let pill_prov = if in_wave_ctx {
            self.active_wave_provider()
        } else {
            self.current_track
                .as_ref()
                .map(|t| t.provider)
                .unwrap_or(active_prov)
        };
        let prov_rgb = pill_prov.badge_rgb();
        let car_rgb = active_prov.badge_rgb();
        let ptr_pos = ctx.input(|i| i.pointer.hover_pos());
        let t_now = ctx.input(|i| i.time) as f32;
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let wave_playing = in_wave_ctx && self.is_playing;
        let rev = wave_reveal.clamp(0.0, 1.0);

        self.ensure_wave_cards_cache(active_prov);

        // =====================================================================
        // 1. ВЕРХНЯЯ ПЛАШКА РЕЖИМА — ПОКАЗЫВАЕТ РЕАЛЬНЫЙ ИСТОЧНИК ВОСПРОИЗВЕДЕНИЯ
        // =====================================================================
        let raw_source = self.display_playback_source().to_string();
        let show_reset_x = in_wave_ctx && !self.is_default_wave_station();
        let (prefix_txt, main_txt): (Option<String>, String) = if let Some(rest) =
            raw_source.strip_prefix("В стиле: ")
        {
            (Some("В стиле".to_string()), rest.trim().to_string())
        } else if let Some(rest) = raw_source.strip_prefix("Волна: ") {
            (Some("В стиле".to_string()), rest.trim().to_string())
        } else if let Some((l, r)) = raw_source.split_once(" · ") {
            (Some(l.trim().to_string()), r.trim().to_string())
        } else {
            (None, raw_source)
        };

        let prefix_font = FontId::proportional(11.4);
        let main_font = font_bold(12.6);
        let max_pill_w = (full_r.width() - 260.0).clamp(146.0, 360.0);
        let reset_t = smoothstep(ctx.animate_bool_with_time(
            egui::Id::new("wave_pill_reset_slot"),
            show_reset_x,
            0.22,
        ));
        let fixed_chrome = 36.0 + 18.0 + 26.0 + reset_t * 25.0;
        let text_budget = (max_pill_w - fixed_chrome).max(68.0);

        let prefix_w = prefix_txt
            .as_deref()
            .map(|p| ui.fonts(|f| f.layout_no_wrap(format!("{} · ", p), prefix_font.clone(), Color32::WHITE).size().x))
            .unwrap_or(0.0);
        let (clipped_main, main_w) = truncate_to_width(ui, &main_txt, &main_font, (text_budget - prefix_w).max(46.0));
        let target_pill_w = (fixed_chrome + prefix_w + main_w).clamp(144.0, max_pill_w);

        if (self.wave_pill_anim_w - target_pill_w).abs() > 0.35 {
            let wk = 1.0 - (-dt * 15.0).exp();
            self.wave_pill_anim_w += (target_pill_w - self.wave_pill_anim_w) * wk;
            ctx.request_repaint();
        } else {
            self.wave_pill_anim_w = target_pill_w;
        }

        let pill_h = 34.0_f32;
        let base_pill_center = egui::pos2(full_r.center().x, full_r.top() + 24.0);
        let base_pill_rect = egui::Rect::from_center_size(base_pill_center, Vec2::new(self.wave_pill_anim_w, pill_h));

        let pill_hover_zone = base_pill_rect.expand2(Vec2::new(30.0, 18.0));
        let pill_zone_hov = ptr_pos.map(|p| pill_hover_zone.contains(p)).unwrap_or(false);

        let pill_present = !self.config.wave_pill_hidden || pill_zone_hov;
        let pill_slide_t = smoothstep(ctx.animate_bool_with_time(
            egui::Id::new("wave_pill_slide_t"),
            pill_present,
            0.22,
        ));
        let pill_target_alpha = if !self.config.wave_pill_hidden {
            1.0_f32
        } else if pill_zone_hov {
            0.42_f32
        } else {
            0.0_f32
        };
        let pill_alpha = ctx.animate_value_with_time(
            egui::Id::new("wave_top_pill_alpha"),
            pill_target_alpha,
            0.20,
        ) * rev;
        let pill_rect = base_pill_rect
            .translate(Vec2::new(0.0, -(1.0 - pill_slide_t) * 10.0))
            .shrink((1.0 - pill_slide_t) * 1.8);

        let mut do_reset_wave = false;
        let mut do_toggle_pill_hide = false;
        let mut do_shake_wave = false;

        if pill_alpha > 0.015 {
            let pill_rnd = Rounding::same(pill_rect.height() * 0.5);
            if wave_playing && pill_alpha > 0.25 {
                paint_neon_glow(
                    ui.painter(),
                    pill_rect,
                    pill_rnd,
                    prov_rgb,
                    (0.14 + self.smooth_beat * 0.16) * pill_alpha * pal.glow_strength.clamp(0.2, 1.2),
                );
            }
            paint_soft_shadow(ui.painter(), pill_rect, pill_rnd, 0.55 * pill_alpha);

            let right_controls_w = 34.0 + reset_t * 25.0;
            let main_pill_r = egui::Rect::from_min_max(
                pill_rect.min,
                egui::pos2((pill_rect.right() - right_controls_w).max(pill_rect.left() + 40.0), pill_rect.bottom()),
            );
            let mp_resp = ui.interact(main_pill_r, ui.id().with("wv_pill_main"), Sense::click());
            if mp_resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            show_nl_tooltip(
                &mp_resp,
                if in_wave_ctx {
                    "Нажмите, чтобы обновить поток"
                } else {
                    "Нажмите, чтобы включить волну"
                },
            );
            let (mh, mp, mc) = animate_btn_feel(ctx, &mp_resp, true);

            let draw_pill = pill_rect.shrink(mp * 1.0);
            let draw_rnd = Rounding::same(draw_pill.height() * 0.5);
            let base_fill = lerp_color(ThemePalette::c(pal.bg_bar), ThemePalette::c(pal.bg_hover), mh * 0.55);
            let base_fill = if mc > 0.02 { lerp_color(base_fill, Color32::WHITE, mc * 0.12) } else { base_fill };
            let bg_col = Color32::from_rgba_unmultiplied(
                base_fill.r(),
                base_fill.g(),
                base_fill.b(),
                (224.0 * pill_alpha) as u8,
            );
            let brd_col = if self.playback_ctx == PlaybackContext::Wave {
                ThemePalette::ca(prov_rgb, ((95.0 + mh * 65.0) * pill_alpha) as u8)
            } else {
                ThemePalette::ca(pal.border_dark, ((110.0 + mh * 55.0) * pill_alpha) as u8)
            };
            ui.painter().rect_filled(draw_pill, draw_rnd, bg_col);
            ui.painter().rect_stroke(draw_pill, draw_rnd, Stroke::new(1.0_f32, brd_col));

            if self.wave_loading {
                let prog = (t_now * 1.15).fract();
                let shimmer_w = draw_pill.width() * 0.42;
                let sx = draw_pill.left() - shimmer_w + prog * (draw_pill.width() + shimmer_w * 2.0);
                let pill_clip = ui.painter().with_clip_rect(draw_pill.shrink(1.0));
                let sh_r = egui::Rect::from_min_size(egui::pos2(sx, draw_pill.top()), Vec2::new(shimmer_w, draw_pill.height()));
                pill_clip.rect_filled(
                    sh_r,
                    draw_rnd,
                    ThemePalette::ca(prov_rgb, (36.0 * pill_alpha) as u8),
                );
                ctx.request_repaint_after(Duration::from_millis(16));
            }

            let ind_c = egui::pos2(draw_pill.left() + 17.0, draw_pill.center().y);
            if self.is_playing {
                for (bi, dx) in [-4.0_f32, 0.0, 4.0].iter().enumerate() {
                    let h = 3.5 + ((t_now * 6.2 + bi as f32 * 1.6).sin() * 0.5 + 0.5) * 7.5 + self.smooth_beat * 2.6;
                    let br = egui::Rect::from_center_size(egui::pos2(ind_c.x + *dx, ind_c.y), Vec2::new(2.0, h.min(13.0)));
                    ui.painter().rect_filled(br, Rounding::same(1.0), ThemePalette::ca(prov_rgb, (245.0 * pill_alpha) as u8));
                }
            } else {
                let p = (t_now * 2.2).sin() * 0.5 + 0.5;
                ui.painter().circle_filled(ind_c, 5.2 + p * 1.4, ThemePalette::ca(prov_rgb, ((18.0 + p * 22.0) * pill_alpha) as u8));
                ui.painter().circle_filled(ind_c, 3.4, ThemePalette::ca(prov_rgb, (240.0 * pill_alpha) as u8));
            }

            let txt_clip_r = egui::Rect::from_min_max(
                egui::pos2(draw_pill.left() + 30.0, draw_pill.top()),
                egui::pos2((draw_pill.right() - right_controls_w - 2.0).max(draw_pill.left() + 34.0), draw_pill.bottom()),
            );
            let txt_painter = ui.painter().with_clip_rect(txt_clip_r);
            let mut tx = txt_clip_r.left() + 2.0;
            if let Some(ref pref) = prefix_txt {
                let pref_str = format!("{} · ", pref);
                txt_painter.text(
                    egui::pos2(tx, draw_pill.center().y),
                    egui::Align2::LEFT_CENTER,
                    &pref_str,
                    prefix_font,
                    c_text_muted().gamma_multiply(pill_alpha * 0.92),
                );
                tx += prefix_w;
            }
            txt_painter.text(
                egui::pos2(tx, draw_pill.center().y),
                egui::Align2::LEFT_CENTER,
                clipped_main,
                main_font,
                lerp_color(c_text_pri(), Color32::WHITE, 0.70 + mh * 0.30).gamma_multiply(pill_alpha),
            );
            if mp_resp.clicked() {
                do_shake_wave = true;
            }

            let div_x = draw_pill.right() - right_controls_w + 3.0;
            ui.painter().line_segment(
                [egui::pos2(div_x, draw_pill.top() + 9.0), egui::pos2(div_x, draw_pill.bottom() - 9.0)],
                Stroke::new(1.0_f32, Color32::from_white_alpha((26.0 * pill_alpha) as u8)),
            );

            let eye_r = egui::Rect::from_center_size(
                egui::pos2(draw_pill.right() - 17.0, draw_pill.center().y),
                Vec2::splat(23.0),
            );
            let eye_resp = ui.interact(eye_r, ui.id().with("wv_pill_eye"), Sense::click());
            if eye_resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            show_nl_tooltip(
                &eye_resp,
                if self.config.wave_pill_hidden { "Показать плашку" } else { "Скрыть плашку" },
            );
            let (eh, ep, _) = animate_btn_feel(ctx, &eye_resp, true);
            let eye_vis = (pill_alpha + eh * 0.65).clamp(0.0, 1.0);
            if eh > 0.02 {
                ui.painter().circle_filled(eye_r.center(), 10.2 - ep * 0.9, Color32::from_white_alpha((32.0 * eh * eye_vis) as u8));
            }
            Self::paint_wave_eye_icon(
                ui.painter(),
                eye_r.center(),
                !self.config.wave_pill_hidden,
                lerp_color(c_text_muted(), Color32::WHITE, eh).gamma_multiply(eye_vis),
            );
            if eye_resp.clicked() {
                do_toggle_pill_hide = true;
            }

            if reset_t > 0.04 {
                let x_r = egui::Rect::from_center_size(
                    egui::pos2(eye_r.left() - 12.5 * reset_t, draw_pill.center().y),
                    Vec2::splat(22.0),
                );
                let x_resp = ui.interact(x_r, ui.id().with("wv_pill_reset"), Sense::click());
                if x_resp.hovered() && reset_t > 0.5 {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                show_nl_tooltip(&x_resp, "Вернуться к обычной волне");
                let (xh, xp, _) = animate_btn_feel(ctx, &x_resp, reset_t > 0.5);
                let x_vis = ((pill_alpha + xh * 0.55).clamp(0.0, 1.0)) * reset_t;
                if xh > 0.02 {
                    ui.painter().circle_filled(x_r.center(), 9.6 - xp * 0.9, Color32::from_white_alpha((30.0 * xh * x_vis) as u8));
                }
                let xc = x_r.center();
                let arm = (3.6 - xp * 0.4) * (0.6 + 0.4 * reset_t);
                let xst = Stroke::new(1.45_f32, lerp_color(c_text_muted(), Color32::WHITE, xh).gamma_multiply(x_vis));
                ui.painter().line_segment([egui::pos2(xc.x - arm, xc.y - arm), egui::pos2(xc.x + arm, xc.y + arm)], xst);
                ui.painter().line_segment([egui::pos2(xc.x + arm, xc.y - arm), egui::pos2(xc.x - arm, xc.y + arm)], xst);
                if x_resp.clicked() && reset_t > 0.5 {
                    do_reset_wave = true;
                }
            }
        }

        // =====================================================================
        // 2. АДАПТИВНАЯ ДУГОВАЯ РУЛЕТКА (НА БОЛЬШОМ ОКНЕ РАСКРЫВАЕТСЯ ПО ВСЕЙ ВЫСОТЕ!)
        // =====================================================================
        let car_top = full_r.top() + 52.0;
        let avail_left = (cover_left - full_r.left() - 22.0).max(0.0);
        let panel_w_cand = avail_left.clamp(212.0, 318.0);
        // Проверяем по реальной координате полосы перемотки: если рулетка стоит целиком левее таймлайна,
        // ей НИЧТО не мешает снизу — раскрываем её почти до самого нижнего края окна!
        let clears_seek_x = (full_r.left() + 8.0 + panel_w_cand) <= (seek_left - 18.0);
        let safe_bot = if clears_seek_x {
            full_r.bottom() - 22.0
        } else {
            (seek_top - 16.0).min(full_r.bottom() - 146.0)
        };
        let avail_wheel_h = (safe_bot - (car_top + 34.0)).max(0.0);

        // На очень маленьком/узком экране сворачиваем рулетку в компактную кнопку «Потоки»
        let is_compact = avail_left < 212.0 || avail_wheel_h < 205.0;
        if !is_compact && self.wave_compact_drawer_open {
            self.wave_compact_drawer_open = false;
        }

        let mut do_toggle_car_hide = false;
        let mut launch_card: Option<(usize, WaveCarouselCard)> = None;
        let cards_len = self.wave_cards_cache.len();

        let mut render_wheel = false;
        let mut car_rect = egui::Rect::NOTHING;
        let mut car_alpha = 0.0_f32;
        let mut is_hov_car = false;
        let mut drawer_mode = false;
        let mut close_drawer = false;

        if is_compact {
            let btn_r = egui::Rect::from_min_size(egui::pos2(full_r.left() + 12.0, car_top + 2.0), Vec2::new(88.0, 27.0));
            let bresp = ui.interact(btn_r, ui.id().with("wv_compact_btn"), Sense::click());
            if bresp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let (bh, bp, _) = animate_btn_feel(ctx, &bresp, true);
            let dr = btn_r.shrink(bp * 1.1);
            let btn_bg = if self.wave_compact_drawer_open {
                ThemePalette::ca(car_rgb, (44.0 * rev) as u8)
            } else {
                ThemePalette::ca(pal.bg_bar, ((170.0 + bh * 58.0) * rev) as u8)
            };
            let btn_brd = if self.wave_compact_drawer_open {
                ThemePalette::ca(car_rgb, (145.0 * rev) as u8)
            } else {
                ThemePalette::ca(pal.border_dark, ((75.0 + bh * 85.0) * rev) as u8)
            };
            ui.painter().rect(dr, Rounding::same(13.5), btn_bg, Stroke::new(1.0_f32, btn_brd));
            let ic_x = dr.left() + 15.0;
            let ic_y = dr.center().y;
            let ic_col = if self.wave_compact_drawer_open {
                ThemePalette::ca(car_rgb, (245.0 * rev) as u8)
            } else {
                lerp_color(c_text_muted(), Color32::WHITE, bh).gamma_multiply(rev)
            };
            for (dx, h) in [(-4.0_f32, 4.5_f32), (0.0, 9.5), (4.0, 6.5)] {
                ui.painter().line_segment(
                    [egui::pos2(ic_x + dx, ic_y - h * 0.5), egui::pos2(ic_x + dx, ic_y + h * 0.5)],
                    Stroke::new(1.6_f32, ic_col),
                );
            }
            ui.painter().text(
                egui::pos2(dr.left() + 28.0, ic_y),
                egui::Align2::LEFT_CENTER,
                "Потоки",
                FontId::proportional(11.4),
                lerp_color(c_text_pri(), Color32::WHITE, bh).gamma_multiply(rev),
            );
            if bresp.clicked() {
                self.wave_compact_drawer_open = !self.wave_compact_drawer_open;
            }

            let drw_t = smoothstep(ctx.animate_bool_with_time(
                egui::Id::new("wv_compact_drw_t"),
                self.wave_compact_drawer_open,
                0.20,
            ));
            if drw_t > 0.015 {
                let drawer_w = 270.0_f32.min(full_r.width() - 28.0);
                let base_drw = egui::Rect::from_min_max(
                    egui::pos2(full_r.left() + 10.0, car_top + 36.0),
                    egui::pos2(full_r.left() + 10.0 + drawer_w, (full_r.bottom() - 16.0).max(car_top + 210.0)),
                );
                let slide_x = -(1.0 - drw_t) * 28.0;
                car_rect = base_drw.translate(Vec2::new(slide_x, 0.0));
                car_alpha = drw_t * rev;
                drawer_mode = true;
                render_wheel = true;
                is_hov_car = ptr_pos.map(|p| car_rect.expand(6.0).contains(p)).unwrap_or(false);

                paint_soft_shadow(ui.painter(), car_rect, Rounding::same(16.0), 0.72 * car_alpha);
                ui.painter().rect(
                    car_rect,
                    Rounding::same(16.0),
                    ThemePalette::ca(pal.bg_bar, (238.0 * car_alpha) as u8),
                    Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (130.0 * car_alpha) as u8)),
                );

                if self.wave_compact_drawer_open && ctx.input(|i| i.pointer.any_pressed()) {
                    if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                        if !car_rect.expand(4.0).contains(p) && !btn_r.expand(4.0).contains(p) {
                            close_drawer = true;
                        }
                    }
                }
            }
        } else {
            let panel_w = panel_w_cand;
            let base_car_rect = egui::Rect::from_min_max(
                egui::pos2(full_r.left() + 8.0, car_top),
                egui::pos2(full_r.left() + 8.0 + panel_w, safe_bot),
            );

            let peek_id = egui::Id::new("wave_car_peeking");
            let was_peeking = ctx.data(|d| d.get_temp::<bool>(peek_id).unwrap_or(false));
            let trigger_rect = if !self.config.wave_carousel_hidden || was_peeking {
                base_car_rect.expand2(Vec2::new(10.0, 6.0))
            } else {
                egui::Rect::from_min_max(
                    egui::pos2(full_r.left(), car_top),
                    egui::pos2(full_r.left() + 52.0, safe_bot),
                )
            };
            is_hov_car = ptr_pos.map(|p| trigger_rect.contains(p)).unwrap_or(false);
            ctx.data_mut(|d| d.insert_temp(peek_id, self.config.wave_carousel_hidden && is_hov_car));

            let car_present = !self.config.wave_carousel_hidden || is_hov_car;
            let car_slide_t = smoothstep(ctx.animate_bool_with_time(
                egui::Id::new("wave_car_slide_t"),
                car_present,
                0.22,
            ));
            let car_target_alpha = if !self.config.wave_carousel_hidden {
                1.0_f32
            } else if is_hov_car {
                0.40_f32
            } else {
                0.0_f32
            };
            car_alpha = ctx.animate_value_with_time(
                egui::Id::new("wave_carousel_alpha"),
                car_target_alpha,
                0.20,
            ) * rev;
            let slide_dx = -(1.0 - car_slide_t) * 24.0;
            car_rect = base_car_rect.translate(Vec2::new(slide_dx, 0.0));
            render_wheel = car_alpha > 0.015 && car_rect.height() > 150.0;
        }

        if render_wheel && cards_len > 0 {
            if !drawer_mode {
                let car_eye_r = egui::Rect::from_center_size(
                    egui::pos2(car_rect.left() + 18.0, car_rect.top() + 14.0),
                    Vec2::splat(27.0),
                );
                let car_eye_resp = ui.interact(car_eye_r, ui.id().with("wv_car_eye"), Sense::click());
                if car_eye_resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                show_nl_tooltip(
                    &car_eye_resp,
                    if self.config.wave_carousel_hidden { "Показать карусель" } else { "Скрыть карусель" },
                );
                let (ceh, cep, _) = animate_btn_feel(ctx, &car_eye_resp, true);
                let eye_vis = (car_alpha + ceh * 0.65).clamp(0.0, 1.0);
                let eye_dr = car_eye_r.shrink(cep * 1.1);
                ui.painter().rect_filled(
                    eye_dr,
                    Rounding::same(9.0),
                    ThemePalette::ca(pal.bg_bar, ((160.0 + ceh * 85.0) * eye_vis) as u8),
                );
                ui.painter().rect_stroke(
                    eye_dr,
                    Rounding::same(9.0),
                    Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, ((75.0 + ceh * 110.0) * eye_vis) as u8)),
                );
                Self::paint_wave_eye_icon(
                    ui.painter(),
                    car_eye_r.center(),
                    !self.config.wave_carousel_hidden,
                    lerp_color(c_text_muted(), Color32::WHITE, ceh).gamma_multiply(eye_vis),
                );
                if car_eye_resp.clicked() {
                    do_toggle_car_hide = true;
                }
            }

            let wheel_top_pad = if drawer_mode { 10.0 } else { 34.0 };
            let wheel_rect = egui::Rect::from_min_max(
                egui::pos2(car_rect.left(), car_rect.top() + wheel_top_pad),
                egui::pos2(car_rect.right(), car_rect.bottom() - 8.0),
            );

            let drag_resp = ui.interact(wheel_rect, ui.id().with("wv_wheel_drag"), Sense::drag());
            if drag_resp.dragged() {
                let dy = drag_resp.drag_delta().y;
                if dy.abs() > 0.05 {
                    self.wave_carousel_scroll_target -= dy / 76.0;
                    self.wave_carousel_last_scroll = Instant::now();
                }
            }
            if is_hov_car {
                let scr_y = ui.input(|i| i.raw_scroll_delta.y);
                if scr_y.abs() > 0.1 {
                    let step = (-scr_y / 110.0).clamp(-1.8, 1.8);
                    self.wave_carousel_scroll_target += step;
                    self.wave_carousel_last_scroll = Instant::now();
                }
            }

            if !drag_resp.dragged() && self.wave_carousel_last_scroll.elapsed() >= Duration::from_millis(170) {
                let snapped = self.wave_carousel_scroll_target.round();
                let snap_diff = snapped - self.wave_carousel_scroll_target;
                if snap_diff.abs() > 0.002 {
                    self.wave_carousel_scroll_target += snap_diff * (1.0 - (-dt * 12.0).exp());
                    ctx.request_repaint();
                } else {
                    self.wave_carousel_scroll_target = snapped;
                }
            }

            let pos_diff = self.wave_carousel_scroll_target - self.wave_carousel_scroll;
            if pos_diff.abs() > 0.0015 {
                let k = 1.0 - (-dt * 14.0).exp();
                self.wave_carousel_scroll += pos_diff * k;
                ctx.request_repaint();
            } else {
                self.wave_carousel_scroll = self.wave_carousel_scroll_target;
            }

            let n_f = cards_len as f32;
            if self.wave_carousel_scroll.abs() > n_f * 100.0 && pos_diff.abs() < 0.01 {
                let shift = (self.wave_carousel_scroll / n_f).trunc() * n_f;
                self.wave_carousel_scroll -= shift;
                self.wave_carousel_scroll_target -= shift;
            }

            let wheel_painter = ui.painter().with_clip_rect(wheel_rect);
            let mid_y = wheel_rect.center().y;
            let half_h = (wheel_rect.height() * 0.5).max(75.0);
            let wheel_scale = (wheel_rect.height() / 420.0).clamp(0.92, 1.26);
            let step_y = (68.0 * wheel_scale).clamp(58.0, 86.0);
            let arc_span = (wheel_rect.width() - 186.0).clamp(20.0, 56.0);
            let rail_base_x = wheel_rect.left() + 14.0;
            let max_slots_each_side: i32 = ((half_h / (step_y * 0.88)).ceil() as i32).clamp(2, 6);

            let base_slot = self.wave_carousel_scroll.floor() as i32;
            let frac = self.wave_carousel_scroll - base_slot as f32;

            let mut rel_offsets: Vec<i32> = (-max_slots_each_side..=max_slots_each_side + 1).collect();
            rel_offsets.sort_by(|&a, &b| {
                let da = (a as f32 - frac).abs();
                let db = (b as f32 - frac).abs();
                db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
            });

            // -----------------------------------------------------------------
            // ПРОХОД 1: Собираем ТОЛЬКО целиком помещающиеся карточки (0 обрывов по краям!)
            // и находим точные координаты активной (выбранной) точки на дуге.
            // -----------------------------------------------------------------
            struct VisibleWheelSlot {
                rel: i32,
                idx: usize,
                dist: f32,
                item_cy: f32,
                rail_x: f32,
                row_left: f32,
                row_h: f32,
                icon_side: f32,
                depth_scale: f32,
                focus_k: f32,
                item_a: f32,
                is_selected: bool,
            }

            let rail_half_h = (half_h - 14.0).max(40.0);
            let rail_x_at_y = |y: f32| -> f32 {
                let u = ((y - mid_y) / rail_half_h).clamp(-1.0, 1.0);
                let curve = (1.0 - u * u).max(0.0).powf(1.28);
                rail_base_x + curve * arc_span
            };

            let mut visible_slots: Vec<VisibleWheelSlot> = Vec::with_capacity(rel_offsets.len());
            // Ищем точку, ближайшую к центру дуги (|dist| минимален):
            // когда начинаешь крутить, текущая точка чуть уезжает вверх/вниз и глоу едет с ней,
            // а как только следующая точка входит в центр — глоу плавно перетекает прямо к ней!
            let mut center_dot: Option<(f32, f32, f32)> = None; // (abs_dist, item_cy, item_a)

            for &rel in &rel_offsets {
                let dist = rel as f32 - frac;
                let abs_d = dist.abs();
                if abs_d > (max_slots_each_side as f32 + 0.35) {
                    continue;
                }

                let norm = (dist / (max_slots_each_side as f32 + 0.18)).clamp(-1.12, 1.12);
                let persp_y = dist * step_y * (1.0 - 0.085 * norm * norm);
                let item_cy = mid_y + persp_y;

                let focus_k = (1.0 - (abs_d / (max_slots_each_side as f32 * 0.88).max(2.1)).clamp(0.0, 1.0)).powf(1.30);
                let depth_scale = (0.76 + 0.30 * focus_k) * wheel_scale.sqrt();
                let icon_side = (46.0 * depth_scale).clamp(36.0, 58.0);
                let row_h = (54.0 * depth_scale).clamp(40.0, 68.0);

                // Строгая защита от обрыва карточек на любом масштабе
                let top_clear = (item_cy - row_h * 0.5) - (wheel_rect.top() + 4.0);
                let bot_clear = (wheel_rect.bottom() - 4.0) - (item_cy + row_h * 0.5);
                let clearance = top_clear.min(bot_clear);
                if clearance <= 0.5 {
                    continue;
                }
                let edge_fade = smoothstep((clearance / (step_y * 0.85)).clamp(0.0, 1.0));
                let item_a = car_alpha * edge_fade;
                if item_a <= 0.015 {
                    continue;
                }

                let rail_x = rail_x_at_y(item_cy);
                let row_left = rail_x + 12.0;

                let idx = (base_slot + rel).rem_euclid(cards_len as i32) as usize;
                let card = &self.wave_cards_cache[idx];
                let is_selected = in_wave_ctx
                    && if let Some((m, d)) = card.ym_mood {
                        self.wave_station == card.station
                            && self.config.wave_settings.mood_energy == m
                            && self.config.wave_settings.diversity == d
                    } else {
                        self.wave_station == card.station
                    };

                if center_dot.map(|(best_d, _, _)| abs_d < best_d).unwrap_or(true) {
                    center_dot = Some((abs_d, item_cy, item_a));
                }

                visible_slots.push(VisibleWheelSlot {
                    rel,
                    idx,
                    dist,
                    item_cy,
                    rail_x,
                    row_left,
                    row_h,
                    icon_side,
                    depth_scale,
                    focus_k,
                    item_a,
                    is_selected,
                });
            }

            // -----------------------------------------------------------------
            // ПЛАВНО ПЕРЕТЕКАЮЩИЙ ГЛОУ В НОВУЮ ЦЕНТРАЛЬНУЮ ТОЧКУ:
            // Сначала глоу слегка тянется вверх/вниз за уходящей точкой, а как только
            // новая точка занимает центр — свет мягко перетекает по дуге прямо в неё!
            // -----------------------------------------------------------------
            let glow_u_id = egui::Id::new("wv_center_glow_u");
            let target_glow_u = center_dot
                .map(|(_, cy, _)| ((cy - mid_y) / rail_half_h).clamp(-0.92, 0.92))
                .unwrap_or(0.0);
            let prev_glow_u = ctx.data(|d| d.get_temp::<f32>(glow_u_id).unwrap_or(target_glow_u));
            let du = target_glow_u - prev_glow_u;
            let glow_u = if du.abs() > 0.0012 {
                ctx.request_repaint();
                // Мягкое «перетекание» вдоль дуги
                prev_glow_u + du * (1.0 - (-dt * 11.0).exp())
            } else {
                target_glow_u
            };
            ctx.data_mut(|d| d.insert_temp(glow_u_id, glow_u));

            // Сила перетекания (0 = глоу спокойно лежит в центральной точке, >0 = перетекает в новую)
            let transfer_k = (du.abs() / 0.24).clamp(0.0, 1.0);
            let lock_k = 1.0 - transfer_k * 0.45;
            let glow_vis = center_dot
                .map(|(_, _, a)| a)
                .unwrap_or(car_alpha);

            // -----------------------------------------------------------------
            // БЕСШОВНАЯ ОПТИЧЕСКАЯ GPU-ЛЕНТА С ЖИВЫМ ПЕРЕТЕКАНИЕМ СВЕТА ПО ДУГЕ
            // (0 делений, 0 стыков между сегментами — чистый стеклянно-неоновый луч)
            // -----------------------------------------------------------------
            if car_alpha > 0.12 {
                const RAIL_STEPS: usize = 56;
                let glow_band = 0.30 + transfer_k * 0.24;
                let vis_ratio = (glow_vis / car_alpha.max(0.01)).clamp(0.0, 1.0);
                let white_hot = (
                    (car_rgb.0 as f32 + (255.0 - car_rgb.0 as f32) * 0.74).round() as u8,
                    (car_rgb.1 as f32 + (255.0 - car_rgb.1 as f32) * 0.74).round() as u8,
                    (car_rgb.2 as f32 + (255.0 - car_rgb.2 as f32) * 0.74).round() as u8,
                );

                let build_arc_ribbon = |width_fn: &dyn Fn(f32, f32, f32) -> f32,
                                        color_fn: &dyn Fn(f32, f32, f32) -> Color32|
                 -> egui::Shape {
                    let mut mesh = egui::Mesh::default();
                    mesh.vertices.reserve((RAIL_STEPS + 1) * 3);
                    mesh.indices.reserve(RAIL_STEPS * 12);
                    for k in 0..=RAIL_STEPS {
                        let u = (k as f32 / RAIL_STEPS as f32) * 2.0 - 1.0;
                        let one_minus_u2 = (1.0 - u * u).max(0.0);
                        let curve = one_minus_u2.powf(1.28);
                        let pos = egui::pos2(rail_base_x + curve * arc_span, mid_y + u * rail_half_h);

                        // Точная аналитическая нормаль к дуге (гладкая лента без заломов)
                        let dx = -2.56 * arc_span * u * one_minus_u2.powf(0.28);
                        let dy = rail_half_h;
                        let inv_len = 1.0 / (dx * dx + dy * dy).sqrt().max(1.0);
                        let normal = Vec2::new(dy * inv_len, -dx * inv_len);

                        let tip_fade = smoothstep((1.0 - (u.abs() - 0.56).max(0.0) / 0.44).clamp(0.0, 1.0));
                        let dist_g = (u - glow_u).abs();
                        // Гауссова огибающая света вокруг перетекающего фокуса
                        let g_norm = dist_g / glow_band.max(0.12);
                        let prox = (-g_norm * g_norm * 2.6).exp() * vis_ratio;

                        let hw = width_fn(u, tip_fade, prox);
                        let col = color_fn(u, tip_fade, prox);
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: pos - normal * hw,
                            uv: egui::epaint::WHITE_UV,
                            color: Color32::TRANSPARENT,
                        });
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos,
                            uv: egui::epaint::WHITE_UV,
                            color: col,
                        });
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: pos + normal * hw,
                            uv: egui::epaint::WHITE_UV,
                            color: Color32::TRANSPARENT,
                        });
                    }
                    for k in 0..RAIL_STEPS {
                        let a = (k * 3) as u32;
                        let b = ((k + 1) * 3) as u32;
                        mesh.add_triangle(a, a + 1, b + 1);
                        mesh.add_triangle(a, b + 1, b);
                        mesh.add_triangle(a + 1, a + 2, b + 2);
                        mesh.add_triangle(a + 1, b + 2, b + 1);
                    }
                    egui::Shape::mesh(mesh)
                };

                // Слой 1: Широкий шёлковый ореол, вытягивающийся в полёте и собирающийся в фокусе (спокойный, без дёргания под бит)
                let halo_ribbon = build_arc_ribbon(
                    &|_u, tip, prox| (3.2 + prox * 8.2) * (0.35 + 0.65 * tip),
                    &|_u, tip, prox| {
                        let a = (prox * 62.0 * lock_k * tip * car_alpha).min(96.0) as u8;
                        ThemePalette::ca(car_rgb, a)
                    },
                );

                // Слой 2: Тончайшая стеклянная нить самой дуги (плавно угасает в иголку на концах)
                let base_filament = build_arc_ribbon(
                    &|_u, tip, prox| (1.35 + prox * 1.15) * (0.25 + 0.75 * tip),
                    &|_u, tip, prox| {
                        let base_col = Color32::from_white_alpha((34.0 * tip * car_alpha) as u8);
                        let lit_col = ThemePalette::ca(car_rgb, (230.0 * tip * car_alpha) as u8);
                        lerp_color(base_col, lit_col, prox.powf(0.8))
                    },
                );

                // Слой 3: Острое жемчужно-белое световое ядро строго в сердце движущегося луча
                let core_filament = build_arc_ribbon(
                    &|_u, tip, prox| (0.9 + prox * 1.45) * tip,
                    &|_u, tip, prox| {
                        let core_k = prox.powf(2.2) * lock_k;
                        let a = (core_k * 235.0 * tip * car_alpha).min(240.0) as u8;
                        ThemePalette::ca(white_hot, a)
                    },
                );

                wheel_painter.add(halo_ribbon);
                wheel_painter.add(base_filament);
                wheel_painter.add(core_filament);

                // Деликатное локальное сияние в точке фокуса (ровное, без пульсации под бит)
                if glow_vis > 0.04 {
                    let u_cl = glow_u.clamp(-0.96, 0.96);
                    let curve = (1.0 - u_cl * u_cl).max(0.0).powf(1.28);
                    let beacon_pos = egui::pos2(rail_base_x + curve * arc_span, mid_y + u_cl * rail_half_h);
                    paint_radial_glow(
                        &wheel_painter,
                        beacon_pos,
                        18.0 * wheel_scale * (0.88 + 0.12 * lock_k),
                        car_rgb,
                        0.24 * glow_vis * lock_k,
                    );
                }
            }

            let mut spin_delta: Option<f32> = None;

            for slot in visible_slots {
                let VisibleWheelSlot {
                    rel,
                    idx,
                    dist,
                    item_cy,
                    rail_x,
                    row_left,
                    row_h,
                    icon_side,
                    depth_scale,
                    focus_k,
                    item_a,
                    is_selected,
                } = slot;

                let card = &self.wave_cards_cache[idx];

                let _ = rail_x;

                let row_w = (wheel_rect.right() - row_left - 6.0).max(122.0);
                let row_r = egui::Rect::from_min_size(
                    egui::pos2(row_left, item_cy - row_h * 0.5),
                    Vec2::new(row_w, row_h),
                );
                let hit_r = row_r.intersect(wheel_rect);
                let interactive = hit_r.height() > 16.0 && item_a > 0.12;
                let resp = if interactive {
                    ui.interact(hit_r, ui.id().with(("wv_rot_it", active_prov.short_tag(), idx, rel)), Sense::click())
                } else {
                    ui.interact(egui::Rect::NOTHING, ui.id().with(("wv_rot_sk", idx, rel)), Sense::hover())
                };
                if resp.hovered() && interactive {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let (ih, ip, ic) = animate_btn_feel(ctx, &resp, interactive);

                // Чистый «дорогой» дизайн без громоздких серых прямоугольников за каждой карточкой:
                // в покое иконки и текст воздушно парят над сценой, а подсветка появляется только
                // шёпотом на ховере или деликатным акцентным свечением у активного потока.
                if ih > 0.02 || ic > 0.02 {
                    let bg_row = row_r.shrink(ip * 1.0);
                    let row_col = if is_selected {
                        ThemePalette::ca(car_rgb, ((18.0 * ih + 20.0 * ic) * item_a) as u8)
                    } else {
                        Color32::from_white_alpha(((14.0 * ih + 18.0 * ic) * item_a) as u8)
                    };
                    wheel_painter.rect_filled(bg_row, Rounding::same(14.0 * depth_scale.min(1.2)), row_col);
                }

                let ic_center = egui::pos2(row_left + 4.0 + icon_side * 0.5 + ih * 3.0, item_cy);
                let ic_r = egui::Rect::from_center_size(ic_center, Vec2::splat(icon_side + ih * 2.2 - ip * 2.0));
                let ic_rnd = if card.is_artist {
                    Rounding::same(ic_r.width() * 0.5)
                } else {
                    Rounding::same((10.0 * depth_scale).clamp(8.0, 13.0))
                };

                if is_selected || ih > 0.04 || (card.is_artist && focus_k > 0.45) {
                    let halo_a = ((if is_selected { 0.40 } else if card.is_artist { focus_k * 0.18 } else { 0.0 } + ih * 0.24) * item_a).clamp(0.0, 0.74);
                    paint_radial_glow(&wheel_painter, ic_center, icon_side * 1.02, car_rgb, halo_a);
                }

                let box_bg = if is_selected {
                    lerp_color(ThemePalette::c(pal.bg_card), ThemePalette::c(car_rgb), 0.30)
                } else {
                    lerp_color(ThemePalette::c(pal.bg_bar), ThemePalette::c(pal.bg_hover), ih * 0.8 + focus_k * 0.2)
                };
                let box_bg = if ic > 0.02 { lerp_color(box_bg, Color32::WHITE, ic * 0.16) } else { box_bg };
                wheel_painter.rect_filled(ic_r, ic_rnd, Color32::from_rgba_unmultiplied(box_bg.r(), box_bg.g(), box_bg.b(), (232.0 * item_a) as u8));

                if let Some(av) = &card.avatar_url {
                    let prev_clip = ui.clip_rect();
                    ui.set_clip_rect(wheel_rect);
                    paint_uri_image(
                        ui,
                        cover_url_sized(av, 96),
                        ic_r,
                        ic_rnd,
                        Color32::from_white_alpha((250.0 * item_a) as u8),
                    );
                    ui.set_clip_rect(prev_clip);
                } else if is_selected && wave_playing {
                    for (bi, dx) in [-6.0_f32, 0.0, 6.0].iter().enumerate() {
                        let bh = (4.8 + ((t_now * 5.2 + bi as f32 * 1.65).sin() * 0.5 + 0.5) * 10.5) * depth_scale;
                        let br = egui::Rect::from_center_size(
                            egui::pos2(ic_center.x + *dx * depth_scale, ic_center.y),
                            Vec2::new(2.7 * depth_scale, bh.min(20.0 * depth_scale)),
                        );
                        wheel_painter.rect_filled(br, Rounding::same(1.3), Color32::from_white_alpha((245.0 * item_a) as u8));
                    }
                } else {
                    let note_col = if is_selected {
                        Color32::WHITE
                    } else {
                        lerp_color(c_text_muted(), Color32::WHITE, ih.max(focus_k * 0.45))
                    };
                    Self::paint_wave_note_icon(&wheel_painter, ic_center, note_col.gamma_multiply(item_a), (depth_scale * 0.96).clamp(0.74, 1.18));
                }

                let ring_col = if is_selected {
                    ThemePalette::ca(car_rgb, (238.0 * item_a) as u8)
                } else if card.is_artist {
                    Color32::from_white_alpha(((42.0 + ih * 92.0 + focus_k * 38.0) * item_a) as u8)
                } else {
                    Color32::from_white_alpha(((26.0 + ih * 78.0 + focus_k * 22.0) * item_a) as u8)
                };
                wheel_painter.rect_stroke(ic_r, ic_rnd, Stroke::new(if is_selected { 1.75_f32 } else { 1.0_f32 }, ring_col));

                let tx = ic_r.right() + 11.0 * depth_scale.min(1.15);
                let title_sz = (13.0 * (0.85 + 0.15 * focus_k) * wheel_scale.sqrt()).clamp(11.0, 15.0);
                let sub_sz = (10.2 * (0.86 + 0.14 * focus_k) * wheel_scale.sqrt()).clamp(9.2, 11.4);
                let max_ch = ((row_r.right() - tx - 4.0) / (title_sz * 0.54)).max(8.0) as usize;
                let title_col = if is_selected {
                    Color32::WHITE
                } else {
                    lerp_color(c_text_pri(), Color32::WHITE, ih.max(focus_k * 0.55))
                }
                .gamma_multiply(item_a);

                let sub_col = if is_selected {
                    ThemePalette::ca(car_rgb, (220.0 * item_a) as u8)
                } else {
                    c_text_muted().gamma_multiply(item_a * 0.82)
                };
                if let Some(sub) = card.top_sub {
                    wheel_painter.text(
                        egui::pos2(tx, item_cy - 8.0 * depth_scale.min(1.15)),
                        egui::Align2::LEFT_CENTER,
                        sub,
                        FontId::proportional(sub_sz),
                        sub_col,
                    );
                    wheel_painter.text(
                        egui::pos2(tx, item_cy + 7.4 * depth_scale.min(1.15)),
                        egui::Align2::LEFT_CENTER,
                        truncate_ellipsis(&card.label, max_ch),
                        font_bold(title_sz),
                        title_col,
                    );
                } else {
                    if is_selected {
                        wheel_painter.text(
                            egui::pos2(tx, item_cy - 7.8 * depth_scale.min(1.15)),
                            egui::Align2::LEFT_CENTER,
                            if wave_playing { "Сейчас играет" } else { "Выбрано" },
                            FontId::proportional(sub_sz),
                            sub_col,
                        );
                        wheel_painter.text(
                            egui::pos2(tx, item_cy + 7.2 * depth_scale.min(1.15)),
                            egui::Align2::LEFT_CENTER,
                            truncate_ellipsis(&card.label, max_ch),
                            font_bold(title_sz),
                            title_col,
                        );
                    } else {
                        wheel_painter.text(
                            egui::pos2(tx, item_cy),
                            egui::Align2::LEFT_CENTER,
                            truncate_ellipsis(&card.label, max_ch),
                            font_bold(title_sz),
                            title_col,
                        );
                    }
                }

                if resp.clicked() && interactive {
                    spin_delta = Some(dist);
                    launch_card = Some((idx, card.clone()));
                    if drawer_mode {
                        close_drawer = true;
                    }
                }
            }

            if let Some(d) = spin_delta {
                self.wave_carousel_scroll_target = (self.wave_carousel_scroll + d).round();
                self.wave_carousel_last_scroll = Instant::now();
            }
        }

        if close_drawer {
            self.wave_compact_drawer_open = false;
        }
        if do_toggle_pill_hide {
            self.config.wave_pill_hidden = !self.config.wave_pill_hidden;
            self.mark_config_dirty();
        }
        if do_toggle_car_hide {
            self.config.wave_carousel_hidden = !self.config.wave_carousel_hidden;
            self.mark_config_dirty();
        }
        if do_reset_wave {
            self.reset_wave_to_default(ctx);
        } else if do_shake_wave {
            if in_wave_ctx {
                self.launch_or_shake_wave(ctx);
            } else {
                self.reset_wave_to_default(ctx);
            }
        } else if let Some((_idx, card)) = launch_card {
            if let Some((mood, div)) = card.ym_mood {
                self.config.wave_settings.mood_energy = mood.into();
                self.config.wave_settings.diversity = div.into();
                self.mark_config_dirty();
            }
            self.launch_wave_for_station(card.station, card.pill_label, ctx);
        }
    }

    pub(super) fn build_fft_stage_shape(
        &self,
        full_r: egui::Rect,
        cover_r: egui::Rect,
        pal: ThemePalette,
        scale: f32,
    ) -> egui::Shape {
        let energy: f32 = self.smooth_fft.iter().copied().sum();
        if energy < 0.02 {
            return egui::Shape::Noop;
        }
        let mut shapes = Vec::with_capacity(FFT_BANDS * 2);

        match pal.fft_style {
            // 1: Вокруг обложки — деликатные радиальные лучи по кругу
            1 => {
                let c = cover_r.center();
                let base_r = cover_r.width() * 0.56 + 6.0;
                let max_len = (cover_r.width() * 0.24).clamp(24.0, 72.0);
                let total_bars = FFT_BANDS * 2;
                for i in 0..total_bars {
                    let b_idx = if i < FFT_BANDS { i } else { total_bars - 1 - i };
                    let v = self.smooth_fft[b_idx].clamp(0.0, 1.0);
                    if v < 0.025 {
                        continue;
                    }
                    let ang = (i as f32 / total_bars as f32) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    let dir = Vec2::new(ang.cos(), ang.sin());
                    let len = 4.0 + v * max_len;
                    let p0 = c + dir * base_r;
                    let p1 = c + dir * (base_r + len);
                    let col = lerp_color(
                        ThemePalette::ca(pal.accent_neon, (60.0 + v * 135.0) as u8),
                        ThemePalette::ca(pal.accent_bright, (90.0 + v * 145.0) as u8),
                        v * 0.65,
                    );
                    shapes.push(egui::Shape::line_segment(
                        [p0, p1],
                        Stroke::new((2.6 * scale).clamp(2.2, 4.4), col),
                    ));
                }
            }
            // 2: Волна — компактная симметричная линия прямо над нижней границей сцены
            2 => {
                let w = (full_r.width() * 0.68).clamp(220.0, 620.0);
                let base_y = full_r.bottom() - 18.0;
                let max_h = (34.0 * scale).clamp(22.0, 56.0);
                let total = FFT_BANDS * 2;
                let step = w / total as f32;
                let bar_w = (step * 0.54).clamp(2.4, 7.0);
                let left_x = full_r.center().x - w * 0.5;
                for i in 0..total {
                    let dist_from_center = (i as f32 - (total as f32 - 1.0) * 0.5).abs();
                    let band_i = ((dist_from_center / (total as f32 * 0.5)) * (FFT_BANDS - 1) as f32)
                        .round()
                        .clamp(0.0, (FFT_BANDS - 1) as f32) as usize;
                    let v = self.smooth_fft[band_i].clamp(0.0, 1.0);
                    let edge_fade = 1.0 - (dist_from_center / (total as f32 * 0.52)).powi(2).clamp(0.0, 0.85);
                    let h = (2.5 + v * max_h * edge_fade).max(2.0);
                    let x = left_x + (i as f32 + 0.5) * step;
                    let r = egui::Rect::from_center_size(egui::pos2(x, base_y), Vec2::new(bar_w, h));
                    let a = ((36.0 + v * 145.0) * edge_fade).clamp(0.0, 200.0) as u8;
                    let col = lerp_color(
                        ThemePalette::ca(pal.accent_neon, a),
                        ThemePalette::ca(pal.accent_bright, a),
                        v * 0.5,
                    );
                    shapes.push(egui::Shape::rect_filled(r, Rounding::same(bar_w * 0.5), col));
                }
            }
            // 0: Снизу — мягкий стеклянный спектр вдоль нижнего края сцены
            _ => {
                let pad_x = 24.0;
                let span_w = (full_r.width() - pad_x * 2.0).max(120.0);
                let step = span_w / FFT_BANDS as f32;
                let bar_w = (step * 0.58).clamp(4.0, 18.0);
                let max_h = (full_r.height() * 0.14).clamp(32.0, 96.0);
                for i in 0..FFT_BANDS {
                    let v = self.smooth_fft[i].clamp(0.0, 1.0);
                    if v < 0.015 {
                        continue;
                    }
                    let frac = i as f32 / (FFT_BANDS - 1) as f32;
                    let edge_fade = (1.0 - ((frac - 0.5).abs() * 2.0).powi(3) * 0.55).clamp(0.35, 1.0);
                    let h = (3.0 + v * max_h * edge_fade).max(3.0);
                    let cx = full_r.left() + pad_x + (i as f32 + 0.5) * step;
                    let r = egui::Rect::from_min_max(
                        egui::pos2(cx - bar_w * 0.5, full_r.bottom() - h),
                        egui::pos2(cx + bar_w * 0.5, full_r.bottom()),
                    );
                    let a = ((26.0 + v * 92.0) * edge_fade).clamp(0.0, 130.0) as u8;
                    let col = lerp_color(
                        ThemePalette::ca(pal.accent_neon, a),
                        ThemePalette::ca(pal.accent_bright, a),
                        v * 0.45,
                    );
                    shapes.push(egui::Shape::rect_filled(
                        r,
                        Rounding { nw: bar_w * 0.45, ne: bar_w * 0.45, sw: 0.0, se: 0.0 },
                        col,
                    ));
                }
            }
        }
        egui::Shape::Vec(shapes)
    }

    pub(super) fn render_media_controls_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        btn_sm: f32,
        btn_lg: f32,
        liked: bool,
        beat: f32,
    ) {
        let flank_sz = (btn_sm * 0.90).clamp(32.0, 44.0);
        let spacing = (btn_sm * 0.28).clamp(8.0, 15.0);
        let group_gap = (btn_sm * 0.65).clamp(18.0, 32.0);
        let is_wave = self.playback_ctx == PlaybackContext::Wave;
        let total_w = flank_sz * 4.0
            + btn_sm * 2.0
            + btn_lg
            + spacing * 4.0
            + group_gap * 2.0;

        let (_, ctrl_rect) = ui.allocate_space(Vec2::new(total_w, btn_lg + 8.0));
        let cy = ctrl_rect.center().y;
        let mut x = ctrl_rect.left();
        let is_ym = self.can_like_current();
        let has_tr = self.current_track.is_some();
        let more_active = self.player_more_open || (!is_wave && (self.config.shuffle || self.config.repeat != RepeatMode::Off));
        let lrc_r = egui::Rect::from_center_size(egui::pos2(x + flank_sz * 0.5, cy), Vec2::splat(flank_sz));
        x += flank_sz + spacing;
        let like_r = egui::Rect::from_center_size(egui::pos2(x + flank_sz * 0.5, cy), Vec2::splat(flank_sz));
        x += flank_sz + group_gap;
        let prev_r = egui::Rect::from_center_size(egui::pos2(x + btn_sm * 0.5, cy), Vec2::splat(btn_sm));
        x += btn_sm + spacing;
        let play_r = egui::Rect::from_center_size(egui::pos2(x + btn_lg * 0.5, cy), Vec2::splat(btn_lg));
        x += btn_lg + spacing;
        let next_r = egui::Rect::from_center_size(egui::pos2(x + btn_sm * 0.5, cy), Vec2::splat(btn_sm));
        x += btn_sm + group_gap;
        let more_r = egui::Rect::from_center_size(egui::pos2(x + flank_sz * 0.5, cy), Vec2::splat(flank_sz));
        x += flank_sz + spacing;
        let vb_r = egui::Rect::from_center_size(egui::pos2(x + flank_sz * 0.5, cy), Vec2::splat(flank_sz));

        let (clk_lrc, clk_like, clk_prev, clk_play, clk_next, mr_hov, mr_clk, clk_vol) = {
            let ic_map = &self.skin_assets.icons;
            let ic = |k: &str| ic_map.get(k);
            let r_lrc = draw_media_icon_btn_ex(ui, "b_lrc", lrc_r, MediaIcon::Lyrics(self.show_lyrics), false, !has_tr, true, 0.0, ic("lyrics"));
            show_nl_tooltip(&r_lrc, "Текст трека");
            let r_like = draw_media_icon_btn_ex(ui, "b_like", like_r, MediaIcon::Heart(liked), false, !is_ym, true, 0.0, ic("like"));
            show_nl_tooltip(&r_like, "Мне нравится");
            let r_prev = draw_media_icon_btn_ex(ui, "b_prev", prev_r, MediaIcon::Prev, false, false, false, 0.0, ic("prev"));
            let (p_ic, p_key) = if self.is_playing { (MediaIcon::Pause, "pause") } else { (MediaIcon::Play, "play") };
            let play_beat = if self.config.beat_reactive && self.config.play_btn_pulse { beat } else { 0.0 };
            let r_play = draw_media_icon_btn_ex(ui, "b_play", play_r, p_ic, true, false, false, play_beat, ic(p_key));
            // Элегантный орбитальный спиннер вокруг кнопки Play ТОЛЬКО во время реальной буферизации трека
            if has_tr && self.is_track_buffering() {
                let t_sp = ctx.input(|i| i.time) as f32 * 4.4;
                let spin_r = play_r.width() * 0.5 + 4.5;
                let c = play_r.center();
                let mut arc_pts = Vec::with_capacity(18);
                for k in 0..=16 {
                    let a = t_sp + (k as f32 / 16.0) * 2.15;
                    arc_pts.push(egui::pos2(c.x + a.cos() * spin_r, c.y + a.sin() * spin_r));
                }
                ui.painter().add(egui::Shape::line(arc_pts, Stroke::new(2.1_f32, c_bright())));
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            let r_next = draw_media_icon_btn_ex(ui, "b_next", next_r, MediaIcon::Next, false, false, false, 0.0, ic("next"));
            let r_more = draw_media_icon_btn_ex(ui, "b_more", more_r, MediaIcon::More(more_active), false, !has_tr, true, 0.0, ic("more"));
            let r_vol = draw_media_icon_btn_ex(ui, "b_vol", vb_r, MediaIcon::Volume(self.config.volume), false, false, true, 0.0, ic("volume"));
            (r_lrc.clicked(), r_like.clicked(), r_prev.clicked(), r_play.clicked(), r_next.clicked(), r_more.hovered(), r_more.clicked(), r_vol.clicked())
        };

        if clk_lrc {
            self.show_lyrics = !self.show_lyrics;
            if self.show_lyrics { self.request_lyrics_for_current(ctx); }
        }
        if clk_like { self.toggle_current_like(); }
        if clk_prev { self.step_prev_or_restart(ctx); }
        if clk_play { self.toggle_play_pause(ctx); }
        if clk_next { self.step_next(false, false, ctx); }
        if has_tr && mr_hov {
            self.player_more_anchor = more_r.center();
            if !self.player_more_open {
                self.player_more_open = true;
                ctx.request_repaint();
            }
            self.player_more_leave_at = None;
        }
        if has_tr && mr_clk {
            self.player_more_anchor = more_r.center();
            self.player_more_open = true;
            self.player_more_pinned = !self.player_more_pinned;
            self.player_more_leave_at = None;
        }

        let pop_r = egui::Rect::from_center_size(egui::pos2(vb_r.center().x, vb_r.top() - 66.0), Vec2::new(36.0, 114.0));
        let ptr = ctx.input(|i| i.pointer.hover_pos());
        let drag_v = ui.input(|i| i.pointer.primary_down()) && ctx.data(|d| d.get_temp::<bool>(egui::Id::new("v_drag")).unwrap_or(false));

        if clk_vol {
            if self.config.volume > 0.01 {
                self.pre_mute_volume = self.config.volume;
                self.config.volume = 0.0;
            } else {
                self.config.volume = self.pre_mute_volume.clamp(0.1, 1.0);
            }
            let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
            self.mark_config_dirty();
        }
        let show_vol = ptr.map(|p| vb_r.union(pop_r).expand(6.0).contains(p)).unwrap_or(false) || drag_v;
        let vol_anim = smoothstep(ctx.animate_bool_with_time(egui::Id::new("vol_pop_anim"), show_vol, 0.14));
        if vol_anim > 0.02 {
            let anim_pos = egui::pos2(pop_r.min.x, pop_r.min.y + (1.0 - vol_anim) * 8.0);
            egui::Area::new(egui::Id::new("vol_hover_popup")).order(egui::Order::Foreground).fixed_pos(anim_pos).show(ctx, |ui| {
                let (pr, presp) = ui.allocate_exact_size(pop_r.size(), Sense::click_and_drag());
                if presp.hovered() || presp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                ui.painter().rect(pr, Rounding::same(18.0), c_bg_bar().gamma_multiply(vol_anim), Stroke::new(1.0_f32, ThemePalette::ca(active_palette().border_dark, (160.0 * vol_anim) as u8)));
                let (ty, by) = (pr.top() + 14.0, pr.bottom() - 14.0);
                let h = (by - ty).max(1.0);
                if presp.drag_started() {
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("v_drag"), true));
                }
                if presp.clicked() || presp.dragged() {
                    if let Some(pos) = presp.interact_pointer_pos() {
                        self.config.volume = 1.0 - ((pos.y - ty) / h).clamp(0.0, 1.0);
                        self.display_volume = self.config.volume;
                        let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
                        self.mark_config_dirty();
                    }
                }
                if !ui.input(|i| i.pointer.primary_down()) {
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("v_drag"), false));
                }
                let scr = ui.input(|i| i.smooth_scroll_delta.y);
                if scr.abs() > 0.1 {
                    self.config.volume = (self.config.volume + scr * 0.002).clamp(0.0, 1.0);
                    let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
                    self.mark_config_dirty();
                }
                let cx = pr.center().x.round();
                let track_half = 2.0_f32;
                let track_r = egui::Rect::from_min_max(
                    egui::pos2(cx - track_half, ty.round()),
                    egui::pos2(cx + track_half, by.round()),
                );
                let track_col = lerp_color(c_bg_bar(), c_text_pri(), 0.36).gamma_multiply(vol_anim);
                ui.painter().rect_filled(track_r, Rounding::same(1.5), track_col);
                let vol_clamped = self.display_volume.clamp(0.0, 1.0);
                let fh = (track_r.height() * vol_clamped).round();
                if fh >= 2.0 {
                    let fill_r = egui::Rect::from_min_max(
                        egui::pos2(cx - track_half, track_r.bottom() - fh),
                        egui::pos2(cx + track_half, track_r.bottom()),
                    );
                    ui.painter().rect_filled(
                        fill_r,
                        Rounding::same((fh * 0.4).min(1.5)),
                        c_neon().gamma_multiply(vol_anim),
                    );
                }
                let knob_y = track_r.bottom() - track_r.height() * vol_clamped;
                ui.painter().circle_filled(
                    egui::pos2(cx, knob_y),
                    4.5 * vol_anim,
                    Color32::WHITE.gamma_multiply(vol_anim),
                );
            });
        }
    }
}
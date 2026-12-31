use super::OstinatoApp;
use crate::models::*;
use crate::stats::{civil_from_days, month_short_ru};
use crate::theme::*;
use crate::ui_widgets::*;
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

fn format_mins_ru(secs: f64) -> String {
    let mins = (secs / 60.0).round().max(1.0) as usize;
    if mins >= 60 {
        let h = mins / 60;
        let m = mins % 60;
        if m == 0 {
            format!("{} ч", h)
        } else {
            format!("{} ч {} м", h, m)
        }
    } else {
        format!("{} мин", mins)
    }
}

fn plural_days_ru(n: usize) -> String {
    format!("{} дн.", n)
}

/// Строит премиальную стеклянную поверхность карточки (GPU-меш градиент + тонкий контур + верхний блик)
fn build_luxury_card_shape(
    rect: egui::Rect,
    rnd: Rounding,
    base_fill: Color32,
    accent: Color32,
    wash_strength: f32,
    top_accent_bar: bool,
) -> egui::Shape {
    let mut shapes: Vec<egui::Shape> = Vec::with_capacity(5);
    shapes.push(egui::Shape::rect_filled(rect, rnd, base_fill));

    if wash_strength > 0.005 {
        let top_left_c = lerp_color(base_fill, accent, wash_strength);
        let mid_left_c = lerp_color(base_fill, accent, wash_strength * 0.42);
        let split_x = rect.left() + (rect.width() * 0.50).min(430.0);
        let pad = rnd.nw.min(16.0);
        let mut mesh = egui::Mesh::default();
        let rows = [
            (rect.left() + pad, split_x, rect.top(), top_left_c, base_fill),
            (rect.left(), split_x, rect.top() + pad, top_left_c, base_fill),
            (rect.left(), split_x, rect.center().y, mid_left_c, base_fill),
            (rect.left(), split_x, rect.bottom() - pad, base_fill, base_fill),
            (rect.left() + pad, split_x, rect.bottom(), base_fill, base_fill),
        ];
        for (lx, rx, y, cl, cr) in rows {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: egui::pos2(lx, y),
                uv: egui::epaint::WHITE_UV,
                color: cl,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: egui::pos2(rx, y),
                uv: egui::epaint::WHITE_UV,
                color: cr,
            });
        }
        for r in 0..4u32 {
            let b = r * 2;
            mesh.add_triangle(b, b + 1, b + 3);
            mesh.add_triangle(b, b + 3, b + 2);
        }
        shapes.push(egui::Shape::mesh(mesh));
    }

    let rim_col = lerp_color(base_fill, Color32::WHITE, 0.075);
    shapes.push(egui::Shape::rect_stroke(rect, rnd, Stroke::new(1.0_f32, rim_col)));

    if top_accent_bar {
        let bar_col = lerp_color(base_fill, accent, 0.78);
        shapes.push(egui::Shape::line_segment(
            [
                egui::pos2(rect.left() + 24.0, rect.top() + 1.0),
                egui::pos2(rect.left() + 92.0, rect.top() + 1.0),
            ],
            Stroke::new(2.0_f32, bar_col),
        ));
    }

    egui::Shape::Vec(shapes)
}

/// Идеально симметричная векторная кнопка «Слушать топ» (без кривого Unicode-глифа ▶)
fn draw_stats_play_pill(
    ui: &mut egui::Ui,
    _id_s: &str,
    label: &str,
    card_bg: Color32,
    hover_bg: Color32,
    accent: Color32,
) -> bool {
    let font = FontId::proportional(11.4);
    let txt_w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x);
    let btn_w = (26.0 + txt_w + 12.0).max(96.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(btn_w, 26.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let dr = rect.translate(Vec2::new(0.0, -hov_t * 0.6)).shrink(press_t * 1.1);
    let rnd = Rounding::same(dr.height() * 0.5);

    let bg_idle = lerp_color(card_bg, hover_bg, 0.55);
    let bg_hov = lerp_color(hover_bg, accent, 0.24);
    let mut bg = lerp_color(bg_idle, bg_hov, hov_t);
    if click_t > 0.02 {
        bg = lerp_color(bg, Color32::WHITE, click_t * 0.14);
    }
    let brd = lerp_color(
        lerp_color(card_bg, Color32::WHITE, 0.10),
        lerp_color(hover_bg, accent, 0.65),
        hov_t,
    );
    ui.painter().rect(dr, rnd, bg, Stroke::new(1.0_f32, brd));

    // Оптически выверенный равносторонний векторный треугольник Play строго по вертикальному центру
    let cy = dr.center().y;
    let tri_cx = dr.left() + 14.5;
    let icon_col = lerp_color(c_text_pri(), accent, hov_t * 0.75);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(tri_cx - 2.6, cy - 4.1),
            egui::pos2(tri_cx - 2.6, cy + 4.1),
            egui::pos2(tri_cx + 4.4, cy),
        ],
        icon_col,
        Stroke::NONE,
    ));
    let txt_col = lerp_color(c_text_muted(), Color32::WHITE, 0.35 + hov_t * 0.65);
    ui.painter().text(
        egui::pos2(tri_cx + 9.5, cy),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        txt_col,
    );
    resp.clicked()
}

fn paint_luxury_card_shell(
    painter: &egui::Painter,
    rect: egui::Rect,
    rnd: Rounding,
    base_fill: Color32,
    accent: Color32,
    wash_strength: f32,
    top_accent_bar: bool,
) {
    let sh = build_luxury_card_shape(rect, rnd, base_fill, accent, wash_strength, top_accent_bar);
    painter.with_clip_rect(rect).add(sh);
}

/// Рисует сглаженную GPU-дугу (Donut Ring) с закруглёнными торцами
fn paint_donut_arc(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    thickness: f32,
    start_ang: f32,
    sweep_ang: f32,
    segments: usize,
    color: Color32,
    round_caps: bool,
) {
    if sweep_ang.abs() < 0.01 || segments == 0 {
        return;
    }
    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let a = start_ang + sweep_ang * (i as f32 / segments as f32);
        pts.push(egui::pos2(center.x + a.cos() * radius, center.y + a.sin() * radius));
    }
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(thickness, color)));
    if round_caps && !pts.is_empty() {
        let cap_r = thickness * 0.5;
        painter.circle_filled(pts[0], cap_r, color);
        if let Some(&last) = pts.last() {
            painter.circle_filled(last, cap_r, color);
        }
    }
}

/// Рисует виниловую пластинку с микро-бороздками и акцентным центром (для #1 Spotlight)
fn paint_vinyl_disc(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    spin_rad: f32,
    accent: Color32,
    void_bg: Color32,
) {
    let disc_base = lerp_color(void_bg, Color32::from_rgb(18, 20, 26), 0.72);
    let groove_col = lerp_color(disc_base, Color32::WHITE, 0.08);
    let rim_col = lerp_color(disc_base, Color32::WHITE, 0.16);
    painter.circle_filled(center, radius, disc_base);
    painter.circle_stroke(center, radius, Stroke::new(1.0_f32, rim_col));

    // Тонкие концентрические виниловые бороздки
    for frac in [0.84_f32, 0.72, 0.60, 0.48] {
        painter.circle_stroke(center, radius * frac, Stroke::new(0.75_f32, groove_col));
    }

    // Две вращающиеся световые блик-дуги на виниле
    let glint = lerp_color(disc_base, Color32::WHITE, 0.22);
    for base_a in [spin_rad, spin_rad + std::f32::consts::PI] {
        paint_donut_arc(painter, center, radius * 0.72, 1.3, base_a, 0.52, 8, glint, true);
    }

    // Акцентное яблоко винила и центральное отверстие
    painter.circle_filled(center, radius * 0.30, lerp_color(disc_base, accent, 0.78));
    painter.circle_filled(center, radius * 0.09, void_bg);
}

/// Плавная кривая Catmull-Rom с подавлением выбросов
fn sample_smooth_hourly_curve(hourly: &[usize; 24], max_val: f32, substeps: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(23 * substeps + 1);
    let get = |i: isize| -> f32 {
        let idx = i.clamp(0, 23) as usize;
        hourly[idx] as f32 / max_val.max(1.0)
    };
    for i in 0..23isize {
        let p0 = get(i - 1);
        let p1 = get(i);
        let p2 = get(i + 1);
        let p3 = get(i + 2);
        for s in 0..substeps {
            let t = s as f32 / substeps as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let v = 0.5
                * ((2.0 * p1)
                    + (-p0 + p2) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                    + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
            let hi = p1.max(p2);
            let lo = p1.min(p2);
            out.push(v.clamp((lo - 0.03).max(0.0), (hi + 0.05).min(1.0)));
        }
    }
    out.push(get(23).clamp(0.0, 1.0));
    out
}

/// Пружинно-скользящая подсветка строки списка (Linear / macOS style)
fn animate_sliding_row_pill(
    ctx: &egui::Context,
    id_salt: &str,
    target_rect: Option<egui::Rect>,
) -> Option<(egui::Rect, f32)> {
    let y_id = egui::Id::new((id_salt, "pill_y"));
    let h_id = egui::Id::new((id_salt, "pill_h"));
    let x_id = egui::Id::new((id_salt, "pill_x"));
    let w_id = egui::Id::new((id_salt, "pill_w"));
    let a_id = egui::Id::new((id_salt, "pill_a"));

    let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
    let alpha_target = if target_rect.is_some() { 1.0_f32 } else { 0.0_f32 };
    let prev_a = ctx.data(|d| d.get_temp::<f32>(a_id)).unwrap_or(0.0);
    let next_a = prev_a + (alpha_target - prev_a) * (1.0 - (-dt * 18.0).exp());
    let next_a = if (alpha_target - next_a).abs() < 0.01 { alpha_target } else { ctx.request_repaint(); next_a };
    ctx.data_mut(|d| d.insert_temp(a_id, next_a));

    if let Some(tr) = target_rect {
        let cur_y = ctx.data(|d| d.get_temp::<f32>(y_id)).unwrap_or(tr.top());
        let cur_h = ctx.data(|d| d.get_temp::<f32>(h_id)).unwrap_or(tr.height());
        let k = if prev_a < 0.05 { 1.0 } else { 1.0 - (-dt * 24.0).exp() };
        let ny = cur_y + (tr.top() - cur_y) * k;
        let nh = cur_h + (tr.height() - cur_h) * k;
        let ny = if (tr.top() - ny).abs() < 0.3 { tr.top() } else { ctx.request_repaint(); ny };
        let nh = if (tr.height() - nh).abs() < 0.3 { tr.height() } else { ctx.request_repaint(); nh };
        ctx.data_mut(|d| {
            d.insert_temp(y_id, ny);
            d.insert_temp(h_id, nh);
            d.insert_temp(x_id, tr.left());
            d.insert_temp(w_id, tr.width());
        });
        if next_a > 0.01 {
            return Some((egui::Rect::from_min_size(egui::pos2(tr.left(), ny), Vec2::new(tr.width(), nh)), next_a));
        }
    } else if next_a > 0.01 {
        let (x, y, w, h) = ctx.data(|d| {
            (
                d.get_temp::<f32>(x_id).unwrap_or(0.0),
                d.get_temp::<f32>(y_id).unwrap_or(0.0),
                d.get_temp::<f32>(w_id).unwrap_or(0.0),
                d.get_temp::<f32>(h_id).unwrap_or(0.0),
            )
        });
        if w > 1.0 && h > 1.0 {
            return Some((egui::Rect::from_min_size(egui::pos2(x, y), Vec2::new(w, h)), next_a));
        }
    }
    None
}

impl OstinatoApp {
    fn cached_stats_summary(&mut self) -> crate::stats::StatsSummary {
        let ver = self.listening_stats.version;
        let per = self.stats_period;
        if let Some((c_ver, c_per, ref sum)) = self.stats_cache {
            if c_ver == ver && c_per == per {
                return sum.clone();
            }
        }
        let sum = self.listening_stats.summarize(per);
        self.stats_cache = Some((ver, per, sum.clone()));
        sum
    }

    fn resolve_artist_avatar_url(&self, name: &str, fallback_cover: Option<&str>) -> Option<String> {
        let lower = name.trim().to_lowercase();
        if let Some(la) = self
            .liked_artists
            .iter()
            .find(|a| a.name.trim().to_lowercase() == lower && a.avatar_url.is_some())
        {
            return la.avatar_url.clone();
        }
        fallback_cover.map(|s| s.to_string())
    }

    pub(super) fn render_fullscreen_stats(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = active_palette();
        let card_bg = c_bg_card();
        let void_bg = c_bg_void();
        let hover_bg = c_bg_hover();
        let accent = c_neon();

        let accent_lum = 0.299 * pal.accent_neon.0 as f32
            + 0.587 * pal.accent_neon.1 as f32
            + 0.114 * pal.accent_neon.2 as f32;
        let on_accent_fg = if accent_lum > 175.0 {
            Color32::from_rgb(12, 14, 18)
        } else {
            Color32::WHITE
        };
        let subtle_pill_bg = lerp_color(card_bg, accent, 0.14);
        let subtle_pill_fg = lerp_color(Color32::WHITE, accent, 0.45);
        let bar_muted = lerp_color(card_bg, accent, 0.30);
        let bar_strong = lerp_color(card_bg, accent, 0.88);
        let divider_col = lerp_color(card_bg, Color32::WHITE, 0.072);

        let period_caption = match self.stats_period {
            0 => "Итоги · 7 дней",
            1 => "Итоги · 30 дней",
            _ => "Итоги · Всё время",
        };
        let period_days_total = match self.stats_period {
            0 => 7usize,
            1 => 30usize,
            _ => 0usize,
        };

        // Каскадная анимация появления блоков и набора цифр при открытии / смене периода
        let enter_el = self.stats_period_changed_at.elapsed().as_secs_f32();
        let stage_t = |delay: f32, dur: f32| -> f32 {
            let p = ((enter_el - delay) / dur).clamp(0.0, 1.0);
            1.0 - (1.0 - p).powi(3)
        };
        if enter_el < 0.62 {
            ctx.request_repaint();
        }
        let anim_r1 = stage_t(0.0, 0.34);
        let anim_r2 = stage_t(0.05, 0.38);
        let anim_r3 = stage_t(0.10, 0.38);
        let anim_r4 = stage_t(0.14, 0.40);

        if let Some(until) = self.stats_reset_confirm_until {
            if Instant::now() >= until {
                self.stats_reset_confirm_until = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        let summary = self.cached_stats_summary();
        let mut share_clicked = false;

        // =============================================================
        // ШАПКА
        // =============================================================
        ui.horizontal(|ui| {
            ui.label(RichText::new("Мои итоги").font(font_bold(23.0)).color(Color32::WHITE));
            ui.add_space(16.0);
            if let Some(pick) = segmented_tabs(
                ui,
                "stats_period_seg",
                &["7 дней", "30 дней", "Всё время"],
                self.stats_period as usize,
            ) {
                self.stats_period = pick as u8;
                self.stats_period_changed_at = Instant::now();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.listening_stats.events.is_empty() {
                    let confirming = self.stats_reset_confirm_until.is_some();
                    let rst_lbl = if confirming { "Точно сбросить?" } else { "Сбросить" };
                    if small_text_btn(ui, rst_lbl) {
                        if confirming {
                            self.listening_stats.clear();
                            self.stats_cache = None;
                            self.stats_reset_confirm_until = None;
                            self.set_status("Статистика очищена", Some(3));
                        } else {
                            self.stats_reset_confirm_until = Some(Instant::now() + Duration::from_secs(4));
                        }
                    }
                    ui.add_space(6.0);
                    if summary.total_plays > 0 && pill_action_btn(ui, "Поделиться", false) {
                        share_clicked = true;
                    }
                }
            });
        });
        ui.add_space(16.0);

        if share_clicked {
            self.export_stats_card_to_clipboard(&summary, ctx);
        }

        if summary.total_plays == 0 {
            ui.add_space(76.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Пока тихо").font(font_bold(20.0)).color(Color32::WHITE));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Послушайте пару треков — здесь соберутся ваши итоги, календарь активности и топ артистов.")
                        .size(12.6)
                        .color(c_text_muted()),
                );
            });
            return;
        }

        let total_secs_anim = summary.total_secs * (0.20 + 0.80 * anim_r1 as f64);
        let total_hours = summary.total_secs / 3600.0;
        let (hero_val, hero_unit) = if total_hours >= 10.0 {
            (format!("{:.0}", total_secs_anim / 3600.0), "часов в музыке")
        } else if total_hours >= 1.0 {
            (format!("{:.1}", total_secs_anim / 3600.0), "часа в музыке")
        } else {
            let m = (total_secs_anim / 60.0).round().max(1.0) as usize;
            (format!("{}", m), "минут в музыке")
        };

        let phase_names = ["Утро", "День", "Вечер", "Ночь"];
        let fav_phase_idx = summary
            .phase_counts
            .iter()
            .enumerate()
            .max_by_key(|(_, &v)| v)
            .map(|(i, _)| i)
            .unwrap_or(2);

        // Предвычисляем URL аватаров артистов, чтобы не заимствовать `self` внутри UI-замыканий
        let artist_avatars: Vec<Option<String>> = summary
            .top_artists
            .iter()
            .map(|a| self.resolve_artist_avatar_url(&a.name, a.cover_url.as_deref()))
            .collect();

        let mut play_track_req: Option<TrackItem> = None;
        let mut enqueue_track_req: Option<TrackItem> = None;
        let mut play_all_top_req = false;
        let mut play_artist_req: Option<String> = None;
        let mut open_artist_req: Option<(TrackProvider, String)> = None;
        let current_playing_id = self.current_track.as_ref().map(|t| t.id.clone());
        let is_playing_now = self.is_playing;

        let sc = egui::ScrollArea::vertical().id_salt("stats_main_sc").show(ui, |ui| {
            let avail_w = ui.available_width();
            let wide_layout = avail_w >= 760.0;
            let gap = 14.0_f32;

            // =============================================================
            // ROW 1 — EDITORIAL HERO SPLIT: Replay Signature (56%) + #1 Vinyl Spotlight (44%)
            // =============================================================
            let draw_hero_left = |ui: &mut egui::Ui, card_w: f32| {
                let hero_h = 172.0_f32;
                let (hr_raw, _) = ui.allocate_exact_size(Vec2::new(card_w, hero_h), Sense::hover());
                let hr = hr_raw.translate(Vec2::new(0.0, (1.0 - anim_r1) * 8.0));
                paint_soft_shadow(ui.painter(), hr, Rounding::same(16.0), 0.40);
                paint_luxury_card_shell(ui.painter(), hr, Rounding::same(16.0), card_bg, accent, 0.10, true);

                let pad_x = 22.0_f32;
                let top_y = hr.top() + 21.0;

                ui.painter().text(
                    egui::pos2(hr.left() + pad_x, top_y),
                    egui::Align2::LEFT_CENTER,
                    period_caption,
                    font_bold(9.6),
                    c_text_gray(),
                );
                let arch_w = (summary.archetype_title.chars().count() as f32 * 6.5 + 24.0).clamp(96.0, 196.0);
                let arch_r = egui::Rect::from_center_size(
                    egui::pos2(hr.right() - pad_x - arch_w * 0.5, top_y),
                    Vec2::new(arch_w, 22.0),
                );
                ui.painter().rect_filled(arch_r, Rounding::same(11.0), subtle_pill_bg);
                ui.painter().text(
                    arch_r.center(),
                    egui::Align2::CENTER_CENTER,
                    summary.archetype_title,
                    font_bold(10.4),
                    subtle_pill_fg,
                );

                // Крупная цифра времени + дельта
                let num_font = font_bold(46.0);
                let num_galley = ui.fonts(|f| f.layout_no_wrap(hero_val.clone(), num_font.clone(), Color32::WHITE));
                let num_y = hr.top() + 69.0;
                ui.painter().galley(
                    egui::pos2(hr.left() + pad_x, num_y - num_galley.size().y * 0.52),
                    std::sync::Arc::clone(&num_galley),
                    Color32::WHITE,
                );
                let unit_x = hr.left() + pad_x + num_galley.size().x + 12.0;
                ui.painter().text(
                    egui::pos2(unit_x, num_y + 7.5),
                    egui::Align2::LEFT_CENTER,
                    hero_unit,
                    FontId::proportional(14.2),
                    c_text_muted(),
                );

                if let Some(delta) = summary.delta_pct {
                    let d_txt = if delta >= 0 { format!("+{}%", delta) } else { format!("{}%", delta) };
                    let d_col = if delta >= 0 {
                        Color32::from_rgb(76, 206, 134)
                    } else {
                        Color32::from_rgb(235, 112, 118)
                    };
                    let d_bg = lerp_color(card_bg, d_col, 0.14);
                    let dw = (d_txt.chars().count() as f32 * 6.5 + 14.0).max(44.0);
                    let dr = egui::Rect::from_center_size(
                        egui::pos2(unit_x + dw * 0.5, num_y - 12.0),
                        Vec2::new(dw, 18.0),
                    );
                    ui.painter().rect_filled(dr, Rounding::same(9.0), d_bg);
                    ui.painter().text(dr.center(), egui::Align2::CENTER_CENTER, d_txt, font_bold(10.0), d_col);
                }

                // Нижняя 4-колоночная полоса метрик
                let div_y = hr.bottom() - 56.0;
                ui.painter().line_segment(
                    [egui::pos2(hr.left() + pad_x, div_y), egui::pos2(hr.right() - pad_x, div_y)],
                    Stroke::new(1.0_f32, divider_col),
                );
                let strip_w = (hr.width() - pad_x * 2.0).max(160.0);
                let col_w = strip_w / 4.0;
                let kpis = [
                    (summary.total_plays.to_string(), "Прослушиваний"),
                    (summary.unique_tracks.to_string(), "Уникальных"),
                    (summary.unique_artists.to_string(), "Артистов"),
                    (plural_days_ru(summary.streak_days), "Серия дней"),
                ];
                for (ki, (val, lbl)) in kpis.iter().enumerate() {
                    let kx = hr.left() + pad_x + col_w * ki as f32;
                    if ki > 0 {
                        ui.painter().line_segment(
                            [egui::pos2(kx - 10.0, div_y + 12.0), egui::pos2(kx - 10.0, hr.bottom() - 14.0)],
                            Stroke::new(1.0_f32, divider_col),
                        );
                    }
                    ui.painter().text(
                        egui::pos2(kx, div_y + 19.0),
                        egui::Align2::LEFT_CENTER,
                        val,
                        font_bold(15.6),
                        Color32::WHITE,
                    );
                    ui.painter().text(
                        egui::pos2(kx, div_y + 37.5),
                        egui::Align2::LEFT_CENTER,
                        *lbl,
                        FontId::proportional(10.4),
                        c_text_gray(),
                    );
                }
            };

            let draw_hero_right = |ui: &mut egui::Ui, card_w: f32, play_out: &mut Option<TrackItem>| {
                let hero_h = 172.0_f32;
                let (sr_raw, sresp) = ui.allocate_exact_size(Vec2::new(card_w, hero_h), Sense::click());
                let sr = sr_raw.translate(Vec2::new(0.0, (1.0 - anim_r1) * 8.0));
                if sresp.hovered() && !summary.top_tracks.is_empty() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let sh = smoothstep(ctx.animate_bool_with_time(
                    sresp.id.with("hero_spot_h"),
                    sresp.hovered() && !summary.top_tracks.is_empty(),
                    0.16,
                ));
                let card_rnd = Rounding::same(16.0);
                paint_soft_shadow(ui.painter(), sr, card_rnd, 0.40 + sh * 0.15);
                let base_c = lerp_color(card_bg, hover_bg, sh * 0.28);
                ui.painter().rect_filled(sr, card_rnd, base_c);

                if let Some(top1) = summary.top_tracks.first() {
                    let is_top1_playing =
                        is_playing_now && current_playing_id.as_deref() == Some(top1.track.id.as_str());

                    // 1. Деликатный фоновый арт #1 трека в правой части карточки + плавная маска слева
                    if let Some(u) = &top1.track.cover_url {
                        let bg_rect = egui::Rect::from_min_max(
                            egui::pos2(sr.right() - sr.height() * 1.15, sr.top()),
                            sr.max,
                        );
                        paint_uri_image(
                            ui,
                            cover_url_sized(u, 220),
                            bg_rect,
                            Rounding { nw: 0.0, ne: 16.0, se: 16.0, sw: 0.0 },
                            Color32::from_white_alpha((30.0 + sh * 18.0) as u8),
                        );
                        // Горизонтальная маска растворения фона в цвет карточки (текст всегда 100% чёткий)
                        let mut fade = egui::Mesh::default();
                        let fx0 = bg_rect.left();
                        let fx1 = bg_rect.left() + bg_rect.width() * 0.58;
                        let fx2 = bg_rect.right();
                        let c_solid = base_c;
                        let c_mid = ThemePalette::ca((base_c.r(), base_c.g(), base_c.b()), 195);
                        let c_edge = ThemePalette::ca((base_c.r(), base_c.g(), base_c.b()), 135);
                        for &(x, col) in &[(fx0, c_solid), (fx1, c_mid), (fx2, c_edge)] {
                            fade.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, sr.top()), uv: egui::epaint::WHITE_UV, color: col });
                            fade.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, sr.bottom()), uv: egui::epaint::WHITE_UV, color: col });
                        }
                        fade.add_triangle(0, 2, 3);
                        fade.add_triangle(0, 3, 1);
                        fade.add_triangle(2, 4, 5);
                        fade.add_triangle(2, 5, 3);
                        ui.painter().with_clip_rect(sr).add(egui::Shape::mesh(fade));
                    }

                    // Тонкий стеклянный контур + верхний блик поверх фона
                    let rim = lerp_color(base_c, Color32::WHITE, 0.075 + sh * 0.04);
                    ui.painter().rect_stroke(sr, card_rnd, Stroke::new(1.0_f32, rim));

                    // 2. Виниловый диск позади обложки (выезжает на hover и мягко крутится при воспроизведении!)
                    let cov_side = 108.0_f32;
                    let cov_center = egui::pos2(sr.left() + 22.0 + cov_side * 0.5, sr.center().y);
                    let vinyl_shift = 20.0 + sh * 14.0 + if is_top1_playing { 6.0 } else { 0.0 };
                    let spin = if is_top1_playing {
                        ctx.request_repaint_after(Duration::from_millis(32));
                        (ctx.input(|i| i.time) as f32 * 1.15) % std::f32::consts::TAU
                    } else {
                        0.45 + sh * 0.6
                    };
                    paint_vinyl_disc(
                        ui.painter(),
                        egui::pos2(cov_center.x + vinyl_shift, cov_center.y),
                        cov_side * 0.45,
                        spin,
                        accent,
                        void_bg,
                    );

                    // 3. Парящая обложка #1 трека
                    let cov_r = egui::Rect::from_center_size(
                        egui::pos2(cov_center.x, cov_center.y - sh * 2.0),
                        Vec2::splat(cov_side),
                    );
                    let cov_rnd = Rounding::same(13.0);
                    paint_soft_shadow(ui.painter(), cov_r, cov_rnd, 0.72);
                    if let Some(u) = &top1.track.cover_url {
                        paint_uri_image(ui, cover_url_sized(u, 220), cov_r, cov_rnd, Color32::WHITE);
                    } else {
                        ui.painter().rect_filled(cov_r, cov_rnd, void_bg);
                    }
                    ui.painter().rect_stroke(
                        cov_r,
                        cov_rnd,
                        Stroke::new(0.85_f32, lerp_color(base_c, Color32::WHITE, 0.16)),
                    );

                    let tx = cov_r.right() + 30.0;
                    let text_w = (sr.right() - tx - 18.0).max(90.0);

                    ui.painter().text(
                        egui::pos2(tx, sr.top() + 25.0),
                        egui::Align2::LEFT_CENTER,
                        "Главный трек периода",
                        font_bold(9.4),
                        subtle_pill_fg,
                    );

                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = text_w;
                    job.wrap.max_rows = 2;
                    job.append(
                        &top1.track.title,
                        0.0,
                        egui::TextFormat {
                            font_id: font_bold(16.2),
                            color: Color32::WHITE,
                            ..Default::default()
                        },
                    );
                    let t_galley = ui.fonts(|f| f.layout_job(job));
                    let t_pos = egui::pos2(tx, sr.top() + 38.0);
                    let t_h = t_galley.size().y;
                    ui.painter().galley(t_pos, t_galley, Color32::WHITE);

                    let artist_y = (t_pos.y + t_h + 11.0).min(sr.bottom() - 52.0);
                    let max_art_ch = ((text_w / 6.8).max(10.0)) as usize;
                    ui.painter().text(
                        egui::pos2(tx, artist_y),
                        egui::Align2::LEFT_CENTER,
                        truncate_ellipsis(&top1.track.artist, max_art_ch),
                        FontId::proportional(12.2),
                        c_text_muted(),
                    );

                    // Кнопка «Слушать» / «Играет»
                    let btn_w = 100.0_f32;
                    let btn_r = egui::Rect::from_min_size(
                        egui::pos2(tx, sr.bottom() - 44.0),
                        Vec2::new(btn_w, 28.0),
                    );
                    let btn_bg = lerp_color(lerp_color(card_bg, accent, 0.88), accent, sh);
                    ui.painter().rect_filled(btn_r, Rounding::same(14.0), btn_bg);
                    let tri_c = egui::pos2(btn_r.left() + 18.0, btn_r.center().y);
                    if is_top1_playing {
                        ui.painter().rect_filled(
                            egui::Rect::from_center_size(egui::pos2(tri_c.x - 2.2, tri_c.y), Vec2::new(2.2, 8.4)),
                            Rounding::same(1.0),
                            on_accent_fg,
                        );
                        ui.painter().rect_filled(
                            egui::Rect::from_center_size(egui::pos2(tri_c.x + 2.2, tri_c.y), Vec2::new(2.2, 8.4)),
                            Rounding::same(1.0),
                            on_accent_fg,
                        );
                    } else {
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(tri_c.x - 2.6, tri_c.y - 4.4),
                                egui::pos2(tri_c.x - 2.6, tri_c.y + 4.4),
                                egui::pos2(tri_c.x + 4.8, tri_c.y),
                            ],
                            on_accent_fg,
                            Stroke::NONE,
                        ));
                    }
                    ui.painter().text(
                        egui::pos2(btn_r.left() + 31.0, btn_r.center().y),
                        egui::Align2::LEFT_CENTER,
                        if is_top1_playing { "Играет" } else { "Слушать" },
                        font_bold(11.4),
                        on_accent_fg,
                    );

                    let meta_str = format!("{}× · {}", top1.plays, format_mins_ru(top1.total_secs));
                    if sr.right() - btn_r.right() > 64.0 {
                        paint_tabular_time(
                            ui.painter(),
                            egui::pos2(btn_r.right() + 10.0, btn_r.center().y),
                            egui::Align2::LEFT_CENTER,
                            &meta_str,
                            FontId::proportional(11.0),
                            c_text_gray(),
                        );
                    }

                    if sresp.clicked() {
                        *play_out = Some(top1.track.clone());
                    }
                }
            };

            if wide_layout {
                let left_w = ((avail_w - gap) * 0.56).max(360.0);
                let right_w = (avail_w - gap - left_w).max(310.0);
                ui.horizontal_top(|ui| {
                    draw_hero_left(ui, left_w);
                    ui.add_space(gap);
                    draw_hero_right(ui, right_w, &mut play_track_req);
                });
            } else {
                draw_hero_left(ui, avail_w);
                ui.add_space(gap);
                draw_hero_right(ui, avail_w, &mut play_track_req);
            }

            ui.add_space(gap);

            // =============================================================
            // ROW 2 — LUMINOUS OLED SPLINE «РИТМ ДНЯ» (60%) + DONUT RING «ПРОФИЛЬ ВКУСА» (40%)
            // =============================================================
            let draw_rhythm_spline = |ui: &mut egui::Ui, card_w: f32| {
                let card_h = 216.0_f32;
                let (cr_raw, _) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::hover());
                let cr_all = cr_raw.translate(Vec2::new(0.0, (1.0 - anim_r2) * 8.0));
                paint_soft_shadow(ui.painter(), cr_all, Rounding::same(16.0), 0.32);
                paint_luxury_card_shell(ui.painter(), cr_all, Rounding::same(16.0), card_bg, accent, 0.0, false);

                let pad = 18.0_f32;
                ui.painter().text(
                    egui::pos2(cr_all.left() + pad, cr_all.top() + 20.0),
                    egui::Align2::LEFT_CENTER,
                    "Ритм дня",
                    font_bold(14.5),
                    Color32::WHITE,
                );
                let peak_h = summary
                    .hourly
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, &v)| v)
                    .map(|(h, _)| h)
                    .unwrap_or(12);
                ui.painter().text(
                    egui::pos2(cr_all.right() - pad, cr_all.top() + 20.0),
                    egui::Align2::RIGHT_CENTER,
                    format!("Пик в {:02}:00 · {}×", peak_h, summary.hourly[peak_h]),
                    FontId::proportional(11.2),
                    c_text_gray(),
                );

                let plot = egui::Rect::from_min_max(
                    egui::pos2(cr_all.left() + pad, cr_all.top() + 44.0),
                    egui::pos2(cr_all.right() - pad, cr_all.bottom() - 62.0),
                );
                let grid_col = lerp_color(card_bg, Color32::WHITE, 0.055);
                for frac in [0.0_f32, 0.5, 1.0] {
                    let gy = plot.bottom() - plot.height() * frac;
                    ui.painter().line_segment(
                        [egui::pos2(plot.left(), gy), egui::pos2(plot.right(), gy)],
                        Stroke::new(1.0_f32, grid_col),
                    );
                }

                let max_h = summary.hourly.iter().copied().max().unwrap_or(1).max(1) as f32;
                let substeps = 4usize;
                let samples = sample_smooth_hourly_curve(&summary.hourly, max_h, substeps);
                let n = samples.len();
                let mut curve_pts: Vec<egui::Pos2> = Vec::with_capacity(n);
                let mut area_mesh = egui::Mesh::default();
                let top_fill_col = lerp_color(card_bg, accent, 0.36);

                for (i, &val) in samples.iter().enumerate() {
                    let frac_x = i as f32 / (n - 1).max(1) as f32;
                    let x = plot.left() + plot.width() * frac_x;
                    let h_val = (val * anim_r2).clamp(0.0, 1.0);
                    let y = plot.bottom() - h_val * (plot.height() - 6.0);
                    curve_pts.push(egui::pos2(x, y));

                    let crest_col = lerp_color(card_bg, top_fill_col, h_val.powf(0.62));
                    area_mesh.vertices.push(egui::epaint::Vertex {
                        pos: egui::pos2(x, y),
                        uv: egui::epaint::WHITE_UV,
                        color: crest_col,
                    });
                    area_mesh.vertices.push(egui::epaint::Vertex {
                        pos: egui::pos2(x, plot.bottom()),
                        uv: egui::epaint::WHITE_UV,
                        color: card_bg,
                    });
                }
                for i in 0..(n.saturating_sub(1)) as u32 {
                    let b = i * 2;
                    area_mesh.add_triangle(b, b + 2, b + 3);
                    area_mesh.add_triangle(b, b + 3, b + 1);
                }

                ui.painter().add(egui::Shape::mesh(area_mesh));
                // Двухпроходный OLED-сплайн: мягкий ореол + чёткая световая линия
                let glow_line_col = lerp_color(card_bg, accent, 0.32);
                ui.painter().add(egui::Shape::line(curve_pts.clone(), Stroke::new(5.5_f32, glow_line_col)));
                ui.painter().add(egui::Shape::line(curve_pts, Stroke::new(2.2_f32, bar_strong)));

                // Постоянный маркер пикового часа с деликатной пунктирной направляющей
                if summary.hourly[peak_h] > 0 {
                    let px = plot.left() + plot.width() * (peak_h as f32 / 23.0);
                    let py = plot.bottom() - anim_r2 * (plot.height() - 6.0);
                    let mut dy = py + 6.0;
                    let dash_col = lerp_color(card_bg, accent, 0.30);
                    while dy < plot.bottom() - 2.0 {
                        let y2 = (dy + 3.0).min(plot.bottom());
                        ui.painter().line_segment([egui::pos2(px, dy), egui::pos2(px, y2)], Stroke::new(1.0_f32, dash_col));
                        dy += 6.5;
                    }
                    ui.painter().circle_filled(egui::pos2(px, py), 5.5, lerp_color(card_bg, accent, 0.32));
                    ui.painter().circle_filled(egui::pos2(px, py), 2.8, Color32::WHITE);
                }

                for h in [0usize, 6, 12, 18, 23] {
                    let x = plot.left() + plot.width() * (h as f32 / 23.0);
                    ui.painter().text(
                        egui::pos2(x, plot.bottom() + 11.0),
                        egui::Align2::CENTER_CENTER,
                        format!("{:02}:00", h),
                        FontId::proportional(9.4),
                        c_text_gray(),
                    );
                }

                // Плавный интерактивный скраб по графику
                if let Some(hp) = ctx.input(|i| i.pointer.hover_pos()) {
                    if plot.expand2(Vec2::new(6.0, 10.0)).contains(hp) {
                        let norm = ((hp.x - plot.left()) / plot.width().max(1.0)).clamp(0.0, 1.0);
                        let hh = (norm * 23.0).round() as usize;
                        let target_x = plot.left() + plot.width() * (hh as f32 / 23.0);
                        let smooth_x = ctx.animate_value_with_time(
                            ui.id().with("rhythm_scrub_x"),
                            target_x,
                            0.08,
                        );
                        let val_h = (summary.hourly[hh] as f32 / max_h) * anim_r2;
                        let dot_y = plot.bottom() - val_h * (plot.height() - 6.0);

                        ui.painter().line_segment(
                            [egui::pos2(smooth_x, plot.top()), egui::pos2(smooth_x, plot.bottom())],
                            Stroke::new(1.1_f32, lerp_color(card_bg, accent, 0.55)),
                        );
                        ui.painter().circle_filled(egui::pos2(smooth_x, dot_y), 7.2, lerp_color(card_bg, accent, 0.40));
                        ui.painter().circle_filled(egui::pos2(smooth_x, dot_y), 3.8, Color32::WHITE);

                        let cnt = summary.hourly[hh];
                        let tip = if cnt > 0 {
                            format!("{:02}:00 · {}× · {}", hh, cnt, format_mins_ru(summary.hourly_secs[hh]))
                        } else {
                            format!("{:02}:00 · тишина", hh)
                        };
                        let tw = (tip.chars().count() as f32 * 6.0 + 20.0).clamp(94.0, 198.0);
                        let tx = smooth_x.clamp(plot.left() + tw * 0.5, plot.right() - tw * 0.5);
                        let tip_r = egui::Rect::from_center_size(
                            egui::pos2(tx, (dot_y - 22.0).max(plot.top() + 8.0)),
                            Vec2::new(tw, 23.0),
                        );
                        paint_soft_shadow(ui.painter(), tip_r, Rounding::same(7.0), 0.45);
                        ui.painter().rect(
                            tip_r,
                            Rounding::same(7.0),
                            c_bg_bar(),
                            Stroke::new(1.0_f32, divider_col),
                        );
                        ui.painter().text(
                            tip_r.center(),
                            egui::Align2::CENTER_CENTER,
                            tip,
                            FontId::proportional(10.3),
                            Color32::WHITE,
                        );
                    }
                }

                // Нижняя 4-фазная полоса
                let tot_f = summary.total_plays.max(1) as f32;
                let phase_y0 = cr_all.bottom() - 36.0;
                let phase_w = (cr_all.width() - pad * 2.0) / 4.0;
                for (pi, name) in phase_names.iter().enumerate() {
                    let pct = ((summary.phase_counts[pi] as f32 / tot_f) * 100.0).round() as usize;
                    let is_top = pi == fav_phase_idx;
                    let cell = egui::Rect::from_min_size(
                        egui::pos2(cr_all.left() + pad + phase_w * pi as f32 + 2.0, phase_y0),
                        Vec2::new(phase_w - 4.0, 24.0),
                    );
                    if is_top {
                        ui.painter().rect_filled(cell, Rounding::same(7.0), lerp_color(card_bg, accent, 0.15));
                    }
                    ui.painter().text(
                        cell.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("{}  {}%", name, pct),
                        if is_top { font_bold(10.6) } else { FontId::proportional(10.4) },
                        if is_top { Color32::WHITE } else { c_text_gray() },
                    );
                }
            };

            let draw_dna_card = |ui: &mut egui::Ui, card_w: f32| {
                let card_h = 216.0_f32;
                let (dr_raw, _) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::hover());
                let dr = dr_raw.translate(Vec2::new(0.0, (1.0 - anim_r2) * 8.0));
                paint_soft_shadow(ui.painter(), dr, Rounding::same(16.0), 0.32);
                paint_luxury_card_shell(ui.painter(), dr, Rounding::same(16.0), card_bg, accent, 0.0, false);

                let pad = 18.0_f32;
                let inner_w = (dr.width() - pad * 2.0).max(120.0);
                let x0 = dr.left() + pad;
                let x1 = dr.right() - pad;

                ui.painter().text(
                    egui::pos2(x0, dr.top() + 20.0),
                    egui::Align2::LEFT_CENTER,
                    "Профиль вкуса",
                    font_bold(14.5),
                    Color32::WHITE,
                );
                ui.painter().text(
                    egui::pos2(x0, dr.top() + 37.0),
                    egui::Align2::LEFT_CENTER,
                    summary.archetype_sub,
                    FontId::proportional(10.8),
                    c_text_gray(),
                );

                // GPU Donut Ring (Новизна vs Репит) + боковая расшифровка
                let ring_r = 31.0_f32;
                let ring_c = egui::pos2(x0 + ring_r + 6.0, dr.top() + 86.0);
                let disc_pct = summary.discovery_pct;
                let rep_pct = 100u8.saturating_sub(disc_pct);
                let ring_track_col = lerp_color(card_bg, void_bg, 0.72);
                paint_donut_arc(
                    ui.painter(),
                    ring_c,
                    ring_r,
                    7.2,
                    0.0,
                    std::f32::consts::TAU,
                    48,
                    ring_track_col,
                    false,
                );
                let sweep = (disc_pct as f32 / 100.0) * std::f32::consts::TAU * anim_r2;
                if sweep > 0.02 {
                    paint_donut_arc(
                        ui.painter(),
                        ring_c,
                        ring_r,
                        7.2,
                        -std::f32::consts::FRAC_PI_2,
                        sweep,
                        48,
                        bar_strong,
                        true,
                    );
                }
                ui.painter().text(
                    egui::pos2(ring_c.x, ring_c.y - 4.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{}%", ((disc_pct as f32) * anim_r2).round() as u8),
                    font_bold(14.0),
                    Color32::WHITE,
                );
                ui.painter().text(
                    egui::pos2(ring_c.x, ring_c.y + 10.0),
                    egui::Align2::CENTER_CENTER,
                    "новизна",
                    FontId::proportional(9.0),
                    c_text_gray(),
                );

                // Правая колонка от кольца: Новизна / Репит / Источники
                let rx = ring_c.x + ring_r + 18.0;
                let rw = (x1 - rx).max(80.0);

                ui.painter().circle_filled(egui::pos2(rx + 4.0, dr.top() + 67.0), 3.4, bar_strong);
                ui.painter().text(
                    egui::pos2(rx + 13.0, dr.top() + 67.0),
                    egui::Align2::LEFT_CENTER,
                    format!("Новые  {}%", disc_pct),
                    font_bold(11.0),
                    Color32::WHITE,
                );
                ui.painter().circle_filled(egui::pos2(rx + 4.0, dr.top() + 85.0), 3.4, ring_track_col);
                ui.painter().text(
                    egui::pos2(rx + 13.0, dr.top() + 85.0),
                    egui::Align2::LEFT_CENTER,
                    format!("Репит  {}%", rep_pct),
                    FontId::proportional(10.8),
                    c_text_muted(),
                );

                // Полоска источников в стиле macOS Storage
                let p_track = egui::Rect::from_min_size(egui::pos2(rx, dr.top() + 102.0), Vec2::new(rw, 5.5));
                ui.painter().rect_filled(p_track, Rounding::same(2.75), void_bg);
                let prov_meta: [(&str, Color32); 4] = [
                    ("Яндекс", Color32::from_rgb(245, 196, 56)),
                    ("YouTube", Color32::from_rgb(255, 78, 69)),
                    ("SC", Color32::from_rgb(255, 119, 0)),
                    ("Файлы", Color32::from_rgb(126, 141, 166)),
                ];
                let tot_p = summary.total_plays.max(1) as f32;
                let mut cur_px = p_track.left();
                let mut legend_parts: Vec<(&str, Color32, usize)> = Vec::new();
                for (pi, &(lbl, col)) in prov_meta.iter().enumerate() {
                    let c = summary.provider_counts[pi];
                    if c == 0 {
                        continue;
                    }
                    let frac = c as f32 / tot_p;
                    let seg_w = (rw * frac * anim_r2).max(4.0);
                    let seg_r = egui::Rect::from_min_size(
                        egui::pos2(cur_px, p_track.top()),
                        Vec2::new((seg_w - 2.0).max(2.0).min(p_track.right() - cur_px), 5.5),
                    );
                    ui.painter().rect_filled(seg_r, Rounding::same(2.75), col);
                    cur_px += seg_w;
                    legend_parts.push((lbl, col, (frac * 100.0).round() as usize));
                }
                let mut leg_x = rx;
                let leg_y = dr.top() + 118.0;
                for (lbl, col, pct) in legend_parts.iter().take(2) {
                    ui.painter().circle_filled(egui::pos2(leg_x + 3.0, leg_y), 2.8, *col);
                    let txt = format!("{} {}%", lbl, pct);
                    ui.painter().text(
                        egui::pos2(leg_x + 9.0, leg_y),
                        egui::Align2::LEFT_CENTER,
                        &txt,
                        FontId::proportional(9.8),
                        c_text_gray(),
                    );
                    leg_x += (txt.chars().count() as f32 * 5.6 + 15.0).min(rw * 0.56);
                    if leg_x > x1 - 32.0 {
                        break;
                    }
                }

                // Нижняя строка: Средний трек + Активных дней + Рекорд
                let bot_div_y = dr.bottom() - 50.0;
                ui.painter().line_segment(
                    [egui::pos2(x0, bot_div_y), egui::pos2(x1, bot_div_y)],
                    Stroke::new(1.0_f32, divider_col),
                );
                let col_w = inner_w / 2.0;
                ui.painter().line_segment(
                    [egui::pos2(x0 + col_w, bot_div_y + 10.0), egui::pos2(x0 + col_w, dr.bottom() - 12.0)],
                    Stroke::new(1.0_f32, divider_col),
                );
                paint_tabular_time(
                    ui.painter(),
                    egui::pos2(x0, bot_div_y + 18.0),
                    egui::Align2::LEFT_CENTER,
                    &format_time(summary.avg_track_secs),
                    font_bold(14.0),
                    Color32::WHITE,
                );
                ui.painter().text(
                    egui::pos2(x0, bot_div_y + 34.5),
                    egui::Align2::LEFT_CENTER,
                    "Средний трек",
                    FontId::proportional(10.0),
                    c_text_gray(),
                );

                let days_val = if period_days_total > 0 {
                    format!("{} из {}", summary.active_days.min(period_days_total), period_days_total)
                } else {
                    format!("{}", summary.active_days)
                };
                ui.painter().text(
                    egui::pos2(x0 + col_w + 14.0, bot_div_y + 18.0),
                    egui::Align2::LEFT_CENTER,
                    days_val,
                    font_bold(14.0),
                    Color32::WHITE,
                );
                ui.painter().text(
                    egui::pos2(x0 + col_w + 14.0, bot_div_y + 34.5),
                    egui::Align2::LEFT_CENTER,
                    "Активных дней",
                    FontId::proportional(10.0),
                    c_text_gray(),
                );
            };

            if wide_layout {
                let left_w = ((avail_w - gap) * 0.60).max(370.0);
                let right_w = (avail_w - gap - left_w).max(270.0);
                ui.horizontal_top(|ui| {
                    draw_rhythm_spline(ui, left_w);
                    ui.add_space(gap);
                    draw_dna_card(ui, right_w);
                });
            } else {
                draw_rhythm_spline(ui, avail_w);
                ui.add_space(gap);
                draw_dna_card(ui, avail_w);
            }

            ui.add_space(gap);

            // =============================================================
            // ROW 3 — КАЛЕНДАРЬ АКТИВНОСТИ (GitHub × Linear Dark 12–20 недель)
            // =============================================================
            {
                let hm_h = 148.0_f32;
                let (hr_raw, _) = ui.allocate_exact_size(Vec2::new(avail_w, hm_h), Sense::hover());
                let hr = hr_raw.translate(Vec2::new(0.0, (1.0 - anim_r3) * 8.0));
                paint_soft_shadow(ui.painter(), hr, Rounding::same(16.0), 0.28);
                paint_luxury_card_shell(ui.painter(), hr, Rounding::same(16.0), card_bg, accent, 0.0, false);

                let pad = 18.0_f32;
                ui.painter().text(
                    egui::pos2(hr.left() + pad, hr.top() + 20.0),
                    egui::Align2::LEFT_CENTER,
                    "Календарь активности",
                    font_bold(14.5),
                    Color32::WHITE,
                );

                // Правый блок в шапке: Серия + Рекорд + 5-уровневая мини-легенда
                let streak_txt = format!(
                    "Серия {}  ·  Рекорд {}",
                    plural_days_ru(summary.streak_days),
                    plural_days_ru(summary.best_streak_days)
                );
                ui.painter().text(
                    egui::pos2(hr.right() - pad - 88.0, hr.top() + 20.0),
                    egui::Align2::RIGHT_CENTER,
                    streak_txt,
                    FontId::proportional(11.0),
                    c_text_muted(),
                );
                let lvl_cols = [
                    lerp_color(card_bg, void_bg, 0.65),
                    lerp_color(card_bg, accent, 0.22),
                    lerp_color(card_bg, accent, 0.44),
                    lerp_color(card_bg, accent, 0.68),
                    lerp_color(card_bg, accent, 0.94),
                ];
                for (li, &lc) in lvl_cols.iter().enumerate() {
                    let lr = egui::Rect::from_center_size(
                        egui::pos2(hr.right() - pad - 60.0 + li as f32 * 13.0, hr.top() + 20.0),
                        Vec2::splat(9.5),
                    );
                    ui.painter().rect_filled(lr, Rounding::same(2.6), lc);
                }

                // Адаптивная сетка недель (12..20 колонок по ширине окна)
                let total_weeks = summary.heatmap_days.len() / 7;
                let left_lbl_w = 24.0_f32;
                let grid_w = (hr.width() - pad * 2.0 - left_lbl_w).max(160.0);
                let cell_gap = 4.0_f32;
                let cell_s = 10.5_f32;
                let max_fit_weeks = ((grid_w + cell_gap) / (cell_s + cell_gap)).floor() as usize;
                let show_weeks = max_fit_weeks.clamp(10, total_weeks.max(10)).min(total_weeks);
                let start_week = total_weeks.saturating_sub(show_weeks);

                let used_grid_w = show_weeks as f32 * cell_s + show_weeks.saturating_sub(1) as f32 * cell_gap;
                let grid_x0 = hr.left() + pad + left_lbl_w + ((grid_w - used_grid_w) * 0.5).max(0.0);
                let grid_y0 = hr.top() + 48.0;

                // Метки дней недели слева (Пн, Ср, Пт)
                for &(row_i, lbl) in &[(0usize, "Пн"), (2, "Ср"), (4, "Пт")] {
                    let ry = grid_y0 + row_i as f32 * (cell_s + cell_gap) + cell_s * 0.5;
                    ui.painter().text(
                        egui::pos2(grid_x0 - 8.0, ry),
                        egui::Align2::RIGHT_CENTER,
                        lbl,
                        FontId::proportional(9.2),
                        c_text_gray(),
                    );
                }

                let max_day_plays = summary
                    .heatmap_days
                    .iter()
                    .map(|d| d.plays)
                    .max()
                    .unwrap_or(1)
                    .max(1) as f32;
                let ptr = ctx.input(|i| i.pointer.hover_pos());
                let mut hov_cell: Option<(egui::Rect, crate::stats::HeatmapDay)> = None;
                let mut prev_month = 0u32;

                for w_off in 0..show_weeks {
                    let w_idx = start_week + w_off;
                    let cx = grid_x0 + w_off as f32 * (cell_s + cell_gap);

                    // Метка месяца над первой неделей нового месяца
                    if let Some(first_d) = summary.heatmap_days.get(w_idx * 7) {
                        let (_, m, _) = civil_from_days(first_d.day_index);
                        if m != prev_month && w_off + 1 < show_weeks {
                            ui.painter().text(
                                egui::pos2(cx, grid_y0 - 9.0),
                                egui::Align2::LEFT_CENTER,
                                month_short_ru(m),
                                FontId::proportional(9.4),
                                c_text_gray(),
                            );
                            prev_month = m;
                        }
                    }

                    for row in 0..7usize {
                        let Some(&day) = summary.heatmap_days.get(w_idx * 7 + row) else { continue };
                        let cy = grid_y0 + row as f32 * (cell_s + cell_gap);
                        let cell_r = egui::Rect::from_min_size(egui::pos2(cx, cy), Vec2::splat(cell_s));
                        if day.day_index > summary.today_day_index {
                            continue;
                        }
                        let col = if day.plays == 0 {
                            lvl_cols[0]
                        } else {
                            let ratio = (day.plays as f32 / max_day_plays).clamp(0.0, 1.0);
                            let idx = if ratio < 0.25 {
                                1
                            } else if ratio < 0.55 {
                                2
                            } else if ratio < 0.82 {
                                3
                            } else {
                                4
                            };
                            lerp_color(lvl_cols[0], lvl_cols[idx], anim_r3)
                        };
                        ui.painter().rect_filled(cell_r, Rounding::same(3.0), col);

                        if day.day_index == summary.today_day_index {
                            ui.painter().rect_stroke(
                                cell_r.expand(0.6),
                                Rounding::same(3.4),
                                Stroke::new(1.0_f32, lerp_color(card_bg, Color32::WHITE, 0.55)),
                            );
                        }
                        if ptr.map(|p| cell_r.expand(1.5).contains(p)).unwrap_or(false) {
                            hov_cell = Some((cell_r, day));
                        }
                    }
                }

                if let Some((cell_r, day)) = hov_cell {
                    ui.painter().rect_stroke(
                        cell_r.expand(1.2),
                        Rounding::same(3.6),
                        Stroke::new(1.3_f32, Color32::WHITE),
                    );
                    let (_, m, d) = civil_from_days(day.day_index);
                    let tip = if day.plays > 0 {
                        format!("{} {} · {}× · {}", d, month_short_ru(m), day.plays, format_mins_ru(day.secs))
                    } else {
                        format!("{} {} · нет прослушиваний", d, month_short_ru(m))
                    };
                    let tw = (tip.chars().count() as f32 * 5.9 + 20.0).clamp(112.0, 220.0);
                    let tx = cell_r.center().x.clamp(hr.left() + pad + tw * 0.5, hr.right() - pad - tw * 0.5);
                    let ty = (cell_r.top() - 18.0).max(hr.top() + 18.0);
                    let tip_r = egui::Rect::from_center_size(egui::pos2(tx, ty), Vec2::new(tw, 22.0));
                    paint_soft_shadow(ui.painter(), tip_r, Rounding::same(7.0), 0.48);
                    ui.painter().rect(
                        tip_r,
                        Rounding::same(7.0),
                        c_bg_bar(),
                        Stroke::new(1.0_f32, divider_col),
                    );
                    ui.painter().text(
                        tip_r.center(),
                        egui::Align2::CENTER_CENTER,
                        tip,
                        FontId::proportional(10.2),
                        Color32::WHITE,
                    );
                }
            }

            ui.add_space(gap);

            // =============================================================
            // ROW 4 — ТОП ТРЕКОВ (57%) + ТОП АРТИСТОВ (43%) СО СКОЛЬЗЯЩЕЙ ПОДСВЕТКОЙ
            // =============================================================
            let draw_top_tracks = |ui: &mut egui::Ui,
                                   play_out: &mut Option<TrackItem>,
                                   enq_out: &mut Option<TrackItem>,
                                   play_all_out: &mut bool| {
                let bg_slot = ui.painter().add(egui::Shape::Noop);
                let pill_slot = ui.painter().add(egui::Shape::Noop);
                let mut hovered_row_rect: Option<egui::Rect> = None;

                let fr = egui::Frame::none()
                    .fill(Color32::TRANSPARENT)
                    .rounding(Rounding::same(16.0))
                    .inner_margin(egui::Margin::symmetric(18.0, 16.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Топ треков").font(font_bold(15.0)).color(Color32::WHITE));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if !summary.top_tracks.is_empty()
                                    && draw_stats_play_pill(ui, "st_play_top_btn", "Слушать топ", card_bg, hover_bg, accent)
                                {
                                    *play_all_out = true;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        ui.spacing_mut().item_spacing.y = 3.0;

                        let max_t = summary.top_tracks.first().map(|t| t.plays).unwrap_or(1).max(1);
                        let min_t = summary.top_tracks.last().map(|t| t.plays).unwrap_or(1);
                        let has_diff = max_t > min_t && max_t > 1;

                        for (idx, item) in summary.top_tracks.iter().enumerate() {
                            let tr = &item.track;
                            let is_cur = current_playing_id.as_deref() == Some(tr.id.as_str());
                            let (rr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::click());
                            let ptr_in = ctx
                                .input(|i| i.pointer.hover_pos())
                                .map(|p| rr.contains(p))
                                .unwrap_or(false);
                            if ptr_in {
                                hovered_row_rect = Some(rr);
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let ht = smoothstep(ctx.animate_bool_with_time(resp.id.with("st_tr4"), ptr_in, 0.12));

                            if is_cur {
                                ui.painter().rect_filled(rr, Rounding::same(10.0), lerp_color(card_bg, accent, 0.11));
                            }

                            let rank_col = match idx {
                                0 => Color32::from_rgb(246, 204, 96),
                                1 => Color32::from_rgb(212, 220, 232),
                                2 => Color32::from_rgb(220, 152, 102),
                                _ => c_text_gray(),
                            };
                            ui.painter().text(
                                egui::pos2(rr.left() + 14.0, rr.center().y),
                                egui::Align2::CENTER_CENTER,
                                format!("{:02}", idx + 1),
                                font_bold(12.0),
                                rank_col,
                            );

                            let cov_r = egui::Rect::from_center_size(
                                egui::pos2(rr.left() + 52.0, rr.center().y),
                                Vec2::splat(40.0),
                            );
                            let cov_rnd = Rounding::same(8.0);
                            if let Some(u) = &tr.cover_url {
                                paint_uri_image(ui, cover_url_sized(u, 96), cov_r, cov_rnd, Color32::WHITE);
                            } else {
                                ui.painter().rect(
                                    cov_r,
                                    cov_rnd,
                                    lerp_color(void_bg, hover_bg, 0.35),
                                    Stroke::new(1.0_f32, lerp_color(card_bg, Color32::WHITE, 0.08)),
                                );
                                let nc = cov_r.center();
                                let nst = Stroke::new(1.3_f32, c_text_dark());
                                ui.painter().line_segment([egui::pos2(nc.x - 2.4, nc.y + 3.4), egui::pos2(nc.x - 2.4, nc.y - 3.8)], nst);
                                ui.painter().line_segment([egui::pos2(nc.x + 3.6, nc.y + 2.4), egui::pos2(nc.x + 3.6, nc.y - 4.6)], nst);
                                ui.painter().line_segment([egui::pos2(nc.x - 2.4, nc.y - 3.8), egui::pos2(nc.x + 3.6, nc.y - 4.6)], Stroke::new(1.6_f32, c_text_dark()));
                                ui.painter().circle_filled(egui::pos2(nc.x - 4.2, nc.y + 3.6), 2.0, c_text_dark());
                                ui.painter().circle_filled(egui::pos2(nc.x + 1.8, nc.y + 2.6), 2.0, c_text_dark());
                            }

                            if is_cur && is_playing_now {
                                ui.painter().rect_filled(cov_r, cov_rnd, Color32::from_black_alpha(145));
                                let c = cov_r.center();
                                let t_now = ctx.input(|i| i.time) as f32;
                                for (bi, dx) in [-4.8_f32, 0.0, 4.8].iter().enumerate() {
                                    let h = 4.0 + ((t_now * 6.5 + bi as f32 * 1.7).sin() * 0.5 + 0.5) * 10.0;
                                    let br = egui::Rect::from_center_size(
                                        egui::pos2(c.x + *dx, c.y + (12.0 - h) * 0.22),
                                        Vec2::new(2.5, h),
                                    );
                                    ui.painter().rect_filled(br, Rounding::same(1.25), accent);
                                }
                                ctx.request_repaint_after(Duration::from_millis(45));
                            } else if ht > 0.05 {
                                ui.painter().rect_filled(cov_r, cov_rnd, Color32::from_black_alpha((ht * 140.0) as u8));
                                let c = cov_r.center();
                                let pc = Color32::from_white_alpha((ht * 245.0) as u8);
                                ui.painter().add(egui::Shape::convex_polygon(
                                    vec![
                                        egui::pos2(c.x - 3.2, c.y - 5.0),
                                        egui::pos2(c.x - 3.2, c.y + 5.0),
                                        egui::pos2(c.x + 5.2, c.y),
                                    ],
                                    pc,
                                    Stroke::NONE,
                                ));
                            }

                            // Кнопка «+» (включить следующим) появляется при наведении
                            let mut enq_clicked = false;
                            let mut enq_hovered = false;
                            if ht > 0.06 {
                                let qr = egui::Rect::from_center_size(
                                    egui::pos2(rr.right() - 62.0 + (1.0 - ht) * 6.0, rr.center().y),
                                    Vec2::splat(24.0),
                                );
                                let qresp = ui.interact(qr, ui.id().with(("st_enq", idx)), Sense::click());
                                if qresp.hovered() {
                                    enq_hovered = true;
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                show_nl_tooltip(&qresp, "Включить следующим");
                                let qh = smoothstep(ctx.animate_bool_with_time(qresp.id.with("qh"), qresp.hovered(), 0.11));
                                let qbg = lerp_color(lerp_color(card_bg, hover_bg, 0.8), accent, qh * 0.85);
                                ui.painter().circle_filled(qr.center(), 11.0, qbg);
                                let qfg = lerp_color(c_text_pri(), on_accent_fg, qh);
                                let qc = qr.center();
                                ui.painter().line_segment(
                                    [egui::pos2(qc.x - 4.0, qc.y), egui::pos2(qc.x + 4.0, qc.y)],
                                    Stroke::new(1.5_f32, qfg),
                                );
                                ui.painter().line_segment(
                                    [egui::pos2(qc.x, qc.y - 4.0), egui::pos2(qc.x, qc.y + 4.0)],
                                    Stroke::new(1.5_f32, qfg),
                                );
                                if qresp.clicked() {
                                    enq_clicked = true;
                                    *enq_out = Some(tr.clone());
                                }
                            }

                            let text_x = cov_r.right() + 13.0;
                            let right_reserve = if ht > 0.06 { 94.0_f32 } else { 78.0_f32 };
                            let max_ch = (((rr.right() - text_x - right_reserve) / 6.7).max(10.0)) as usize;
                            ui.painter().text(
                                egui::pos2(text_x, rr.center().y - 8.5),
                                egui::Align2::LEFT_CENTER,
                                truncate_ellipsis(&tr.title, max_ch),
                                if is_cur || idx == 0 { font_bold(12.8) } else { FontId::proportional(12.6) },
                                Color32::WHITE,
                            );

                            let art_short = truncate_ellipsis(&tr.artist, max_ch + 2);
                            let art_font = FontId::proportional(10.8);
                            let art_w = ui.fonts(|f| f.layout_no_wrap(art_short.clone(), art_font.clone(), Color32::WHITE).size().x);
                            ui.painter().text(
                                egui::pos2(text_x, rr.center().y + 8.5),
                                egui::Align2::LEFT_CENTER,
                                art_short,
                                art_font,
                                c_text_muted(),
                            );
                            if tr.provider != TrackProvider::Local {
                                ui.painter().circle_filled(
                                    egui::pos2(text_x + art_w + 7.5, rr.center().y + 9.0),
                                    2.8,
                                    ThemePalette::c(tr.provider.badge_rgb()),
                                );
                            }

                            paint_tabular_time(
                                ui.painter(),
                                egui::pos2(rr.right() - 10.0, rr.center().y - 7.5),
                                egui::Align2::RIGHT_CENTER,
                                &format!("{}×", item.plays),
                                font_bold(12.0),
                                if idx == 0 || is_cur { Color32::WHITE } else { c_text_pri() },
                            );
                            ui.painter().text(
                                egui::pos2(rr.right() - 10.0, rr.center().y + 8.5),
                                egui::Align2::RIGHT_CENTER,
                                format_mins_ru(item.total_secs),
                                FontId::proportional(10.0),
                                c_text_gray(),
                            );

                            if has_diff {
                                let ratio = (item.plays as f32 / max_t as f32).clamp(0.10, 1.0) * anim_r4;
                                let uw = (rr.right() - 10.0 - text_x).max(40.0) * ratio;
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(egui::pos2(text_x, rr.bottom() - 2.5), Vec2::new(uw, 1.8)),
                                    Rounding::same(0.9),
                                    if idx == 0 { bar_strong } else { bar_muted },
                                );
                            }

                            if resp.clicked() && !enq_clicked && !enq_hovered {
                                *play_out = Some(tr.clone());
                            }
                        }
                    });

                let r = fr.response.rect;
                ui.painter().set(
                    bg_slot,
                    build_luxury_card_shape(r, Rounding::same(16.0), card_bg, accent, 0.0, false),
                );
                if let Some((pr, pa)) = animate_sliding_row_pill(ctx, "stats_tracks_pill", hovered_row_rect) {
                    ui.painter().set(
                        pill_slot,
                        egui::Shape::rect_filled(
                            pr,
                            Rounding::same(10.0),
                            lerp_color(card_bg, hover_bg, pa * 0.85),
                        ),
                    );
                }
            };

            let draw_top_artists = |ui: &mut egui::Ui,
                                    art_out: &mut Option<(TrackProvider, String)>,
                                    play_art_out: &mut Option<String>| {
                let bg_slot = ui.painter().add(egui::Shape::Noop);
                let pill_slot = ui.painter().add(egui::Shape::Noop);
                let mut hovered_row_rect: Option<egui::Rect> = None;

                let fr = egui::Frame::none()
                    .fill(Color32::TRANSPARENT)
                    .rounding(Rounding::same(16.0))
                    .inner_margin(egui::Margin::symmetric(18.0, 16.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Топ артистов").font(font_bold(15.0)).color(Color32::WHITE));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{} всего", summary.unique_artists))
                                        .size(11.0)
                                        .color(c_text_gray()),
                                );
                            });
                        });
                        ui.add_space(10.0);

                        let max_a = summary.top_artists.first().map(|a| a.plays).unwrap_or(1).max(1);
                        let min_a = summary.top_artists.last().map(|a| a.plays).unwrap_or(1);
                        let has_diff = max_a > min_a && max_a > 1;

                        // #1 Артист — портретный спотлайт + кнопка быстрого запуска ▶
                        if let Some(first) = summary.top_artists.first() {
                            let (sr, sresp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 68.0), Sense::click());
                            if sresp.hovered() && first.provider != TrackProvider::Local {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let sh = smoothstep(ctx.animate_bool_with_time(sresp.id.with("ar_top1"), sresp.hovered(), 0.13));
                            let spot_c = lerp_color(lerp_color(card_bg, accent, 0.085), hover_bg, sh * 0.55);
                            ui.painter().rect_filled(sr, Rounding::same(12.0), spot_c);

                            let av_side = 48.0_f32;
                            let av_r = egui::Rect::from_center_size(
                                egui::pos2(sr.left() + 34.0, sr.center().y),
                                Vec2::splat(av_side),
                            );
                            let av_rnd = Rounding::same(av_side * 0.5);
                            if let Some(av_url) = artist_avatars.first().and_then(|o| o.as_deref()) {
                                paint_uri_image(ui, cover_url_sized(av_url, 128), av_r, av_rnd, Color32::WHITE);
                            } else {
                                ui.painter().circle_filled(av_r.center(), av_side * 0.5, lerp_color(void_bg, accent, 0.25));
                                let init = first.name.chars().find(|c| c.is_alphanumeric()).unwrap_or('#').to_uppercase().to_string();
                                ui.painter().text(av_r.center(), egui::Align2::CENTER_CENTER, init, font_bold(16.0), Color32::WHITE);
                            }
                            ui.painter().circle_stroke(av_r.center(), av_side * 0.5, Stroke::new(1.3_f32, lerp_color(card_bg, accent, 0.70)));

                            // Кнопка ▶ справа на карточке #1 артиста (играет его треки из истории)
                            let pb_r = egui::Rect::from_center_size(
                                egui::pos2(sr.right() - 24.0, sr.center().y),
                                Vec2::splat(30.0),
                            );
                            let pb_resp = ui.interact(pb_r, ui.id().with("ar1_play_btn"), Sense::click());
                            if pb_resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            show_nl_tooltip(&pb_resp, "Слушать треки артиста");
                            let pbh = smoothstep(ctx.animate_bool_with_time(pb_resp.id.with("pbh"), pb_resp.hovered(), 0.12));
                            let pb_bg = lerp_color(lerp_color(card_bg, accent, 0.22), accent, pbh);
                            let pb_fg = lerp_color(Color32::WHITE, on_accent_fg, pbh);
                            ui.painter().circle_filled(pb_r.center(), 14.0 + pbh * 1.2, pb_bg);
                            let pc = pb_r.center();
                            ui.painter().add(egui::Shape::convex_polygon(
                                vec![
                                    egui::pos2(pc.x - 2.7, pc.y - 4.6),
                                    egui::pos2(pc.x - 2.7, pc.y + 4.6),
                                    egui::pos2(pc.x + 5.1, pc.y),
                                ],
                                pb_fg,
                                Stroke::NONE,
                            ));
                            let mut pb_clicked = false;
                            if pb_resp.clicked() {
                                pb_clicked = true;
                                *play_art_out = Some(first.name.clone());
                            }

                            let tx = av_r.right() + 13.0;
                            let max_ch = (((pb_r.left() - tx - 10.0) / 7.0).max(10.0)) as usize;
                            ui.painter().text(
                                egui::pos2(tx, sr.top() + 18.0),
                                egui::Align2::LEFT_CENTER,
                                "Главный артист",
                                font_bold(9.4),
                                subtle_pill_fg,
                            );
                            ui.painter().text(
                                egui::pos2(tx, sr.center().y + 2.5),
                                egui::Align2::LEFT_CENTER,
                                truncate_ellipsis(&first.name, max_ch),
                                font_bold(14.8),
                                Color32::WHITE,
                            );
                            ui.painter().text(
                                egui::pos2(tx, sr.bottom() - 14.5),
                                egui::Align2::LEFT_CENTER,
                                format!("{}× · {}", first.plays, format_mins_ru(first.total_secs)),
                                FontId::proportional(10.6),
                                c_text_muted(),
                            );
                            if sresp.clicked() && !pb_clicked && !pb_resp.hovered() && first.provider != TrackProvider::Local {
                                *art_out = Some((first.provider, first.name.clone()));
                            }
                            ui.add_space(6.0);
                        }

                        // Артисты #2..#8 со скользящей подсветкой
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for (offset, item) in summary.top_artists.iter().skip(1).enumerate() {
                            let rank = offset + 2;
                            let row_h = if has_diff { 46.0 } else { 42.0 };
                            let (rr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
                            let ptr_in = ctx
                                .input(|i| i.pointer.hover_pos())
                                .map(|p| rr.contains(p))
                                .unwrap_or(false);
                            if ptr_in {
                                hovered_row_rect = Some(rr);
                                if item.provider != TrackProvider::Local {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                            }
                            let ht = smoothstep(ctx.animate_bool_with_time(resp.id.with("st_ar4"), ptr_in, 0.12));

                            ui.painter().text(
                                egui::pos2(rr.left() + 13.0, rr.center().y),
                                egui::Align2::CENTER_CENTER,
                                format!("{:02}", rank),
                                font_bold(11.4),
                                if rank <= 3 { c_text_pri() } else { c_text_gray() },
                            );

                            let av_side = 30.0_f32;
                            let av_r = egui::Rect::from_center_size(
                                egui::pos2(rr.left() + 44.0, rr.center().y),
                                Vec2::splat(av_side),
                            );
                            let av_rnd = Rounding::same(av_side * 0.5);
                            if let Some(av_url) = artist_avatars.get(offset + 1).and_then(|o| o.as_deref()) {
                                paint_uri_image(ui, cover_url_sized(av_url, 96), av_r, av_rnd, Color32::WHITE);
                            } else {
                                ui.painter().circle_filled(av_r.center(), av_side * 0.5, lerp_color(void_bg, hover_bg, 0.5));
                                let init = item.name.chars().find(|c| c.is_alphanumeric()).unwrap_or('#').to_uppercase().to_string();
                                ui.painter().text(av_r.center(), egui::Align2::CENTER_CENTER, init, font_bold(11.0), c_text_pri());
                            }

                            let tx = av_r.right() + 11.0;
                            let max_ch = (((rr.right() - tx - 70.0) / 6.7).max(10.0)) as usize;
                            ui.painter().text(
                                egui::pos2(tx, rr.center().y - if has_diff { 5.0 } else { 0.0 }),
                                egui::Align2::LEFT_CENTER,
                                truncate_ellipsis(&item.name, max_ch),
                                FontId::proportional(12.2),
                                lerp_color(c_text_pri(), Color32::WHITE, ht),
                            );

                            paint_tabular_time(
                                ui.painter(),
                                egui::pos2(rr.right() - 10.0, rr.center().y - if has_diff { 5.0 } else { 0.0 }),
                                egui::Align2::RIGHT_CENTER,
                                &format!("{}×", item.plays),
                                FontId::proportional(11.6),
                                c_text_gray(),
                            );

                            if has_diff {
                                let ratio = (item.plays as f32 / max_a as f32).clamp(0.08, 1.0) * anim_r4;
                                let bar_r = egui::Rect::from_min_max(
                                    egui::pos2(tx, rr.bottom() - 8.5),
                                    egui::pos2(rr.right() - 10.0, rr.bottom() - 6.5),
                                );
                                ui.painter().rect_filled(bar_r, Rounding::same(1.0), void_bg);
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(bar_r.min, Vec2::new(bar_r.width() * ratio, 2.0)),
                                    Rounding::same(1.0),
                                    bar_muted,
                                );
                            }

                            if resp.clicked() && item.provider != TrackProvider::Local {
                                *art_out = Some((item.provider, item.name.clone()));
                            }
                        }
                    });

                let r = fr.response.rect;
                ui.painter().set(
                    bg_slot,
                    build_luxury_card_shape(r, Rounding::same(16.0), card_bg, accent, 0.0, false),
                );
                if let Some((pr, pa)) = animate_sliding_row_pill(ctx, "stats_artists_pill", hovered_row_rect) {
                    ui.painter().set(
                        pill_slot,
                        egui::Shape::rect_filled(
                            pr,
                            Rounding::same(10.0),
                            lerp_color(card_bg, hover_bg, pa * 0.85),
                        ),
                    );
                }
            };

            if wide_layout {
                let left_w = ((avail_w - gap) * 0.57).max(360.0);
                let right_w = (avail_w - gap - left_w).max(260.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(left_w, 10.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        draw_top_tracks(ui, &mut play_track_req, &mut enqueue_track_req, &mut play_all_top_req);
                    });
                    ui.add_space(gap);
                    ui.allocate_ui_with_layout(Vec2::new(right_w, 10.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        draw_top_artists(ui, &mut open_artist_req, &mut play_artist_req);
                    });
                });
            } else {
                draw_top_tracks(ui, &mut play_track_req, &mut enqueue_track_req, &mut play_all_top_req);
                ui.add_space(gap);
                draw_top_artists(ui, &mut open_artist_req, &mut play_artist_req);
            }

            ui.add_space(20.0);
        });
        paint_scroll_fades(ui.painter(), sc.inner_rect, pal.bg_main, 14.0);

        if play_all_top_req && !summary.top_tracks.is_empty() {
            let pool: Vec<TrackItem> = summary.top_tracks.into_iter().map(|t| t.track).collect();
            self.set_playback_source("Мои итоги · Топ треков");
            self.start_track_from_pool(pool, 0, PlaybackContext::Playlist, ctx);
        } else if let Some(tr) = play_track_req {
            let pool: Vec<TrackItem> = summary.top_tracks.into_iter().map(|t| t.track).collect();
            let idx = pool.iter().position(|t| t.id == tr.id).unwrap_or(0);
            self.set_playback_source("Мои итоги · Топ треков");
            self.start_track_from_pool(pool, idx, PlaybackContext::Playlist, ctx);
        } else if let Some(tr) = enqueue_track_req {
            self.enqueue_next(tr);
            self.set_status("Добавлено следующим в очередь", Some(3));
        } else if let Some(art_name) = play_artist_req {
            let pool = self.listening_stats.artist_tracks(self.stats_period, &art_name);
            if !pool.is_empty() {
                self.set_playback_source(format!("Итоги · {}", truncate_ellipsis(&art_name, 22)));
                self.start_track_from_pool(pool, 0, PlaybackContext::Playlist, ctx);
            }
        } else if let Some((prov, name)) = open_artist_req {
            self.navigate_to_artist(prov, None, name, ctx);
        }
    }
}

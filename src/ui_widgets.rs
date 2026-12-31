use crate::models::*;
use crate::theme::{active_palette, font_bold, font_generation, paint_neon_glow, paint_soft_shadow, SkinGraphic, ThemePalette};
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Sense, Stroke, Vec2};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

#[inline]
pub fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[inline]
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let k = t.clamp(0.0, 1.0);
    let inv = 1.0 - k;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * k) as u8,
        (a.g() as f32 * inv + b.g() as f32 * k) as u8,
        (a.b() as f32 * inv + b.b() as f32 * k) as u8,
        (a.a() as f32 * inv + b.a() as f32 * k) as u8,
    )
}

thread_local! {
    static UI_IS_PLAYING: Cell<bool> = const { Cell::new(false) };
}

pub fn set_ui_playing_state(playing: bool) {
    UI_IS_PLAYING.with(|c| c.set(playing));
}

#[inline]
pub fn ui_is_playing() -> bool {
    UI_IS_PLAYING.with(|c| c.get())
}

/// Рисует таймер (`01:42` или `01:42 / 03:58`) с фиксированной шириной цифр — без дрожания по горизонтали
pub fn paint_tabular_time(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    let sz = font.size;
    let char_adv = |ch: char| -> f32 {
        match ch {
            '0'..='9' => sz * 0.56,
            ':' => sz * 0.28,
            '/' => sz * 0.42,
            ' ' => sz * 0.26,
            _ => sz * 0.54,
        }
    };
    let total_w: f32 = text.chars().map(char_adv).sum();
    let start_x = match align.x() {
        egui::Align::Min => pos.x,
        egui::Align::Center => pos.x - total_w * 0.5,
        egui::Align::Max => pos.x - total_w,
    };
    let center_y = match align.y() {
        egui::Align::Min => pos.y + sz * 0.5,
        egui::Align::Center => pos.y,
        egui::Align::Max => pos.y - sz * 0.5,
    };
    let mut x = start_x;
    for ch in text.chars() {
        let adv = char_adv(ch);
        if ch != ' ' {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            painter.text(
                egui::pos2(x + adv * 0.5, center_y),
                egui::Align2::CENTER_CENTER,
                s,
                font.clone(),
                color,
            );
        }
        x += adv;
    }
}

/// Современная строка настройки со скользящим свитч-тумблером (вместо старых кнопок «Вкл/Выкл»)
pub fn settings_toggle_row(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    let pal = active_palette();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov_t = smoothstep(ui.ctx().animate_bool_with_time(resp.id.with("st_h"), resp.hovered(), 0.12));
    if hov_t > 0.02 {
        ui.painter().rect_filled(
            rect,
            Rounding::same(9.0),
            Color32::from_white_alpha((hov_t * 14.0) as u8),
        );
    }

    let toggled = resp.clicked();
    if toggled {
        *value = !*value;
    }

    let on_t = smoothstep(ui.ctx().animate_bool_with_time(resp.id.with("st_v"), *value, 0.16));
    let txt_col = lerp_color(c_text_pri(), Color32::WHITE, hov_t * 0.6 + on_t * 0.3);
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.2),
        txt_col,
    );

    let sw_w = 34.0_f32;
    let sw_h = 19.0_f32;
    let sw_r = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 8.0 - sw_w * 0.5, rect.center().y),
        Vec2::new(sw_w, sw_h),
    );
    let track_col = lerp_color(
        Color32::from_white_alpha(28),
        ThemePalette::ca(pal.accent_neon, 225),
        on_t,
    );
    ui.painter().rect_filled(sw_r, Rounding::same(sw_h * 0.5), track_col);

    let knob_r = 7.0_f32;
    let pad = (sw_h - knob_r * 2.0) * 0.5;
    let kx = sw_r.left() + pad + knob_r + (sw_w - pad * 2.0 - knob_r * 2.0) * on_t;
    let kc = egui::pos2(kx, sw_r.center().y);
    ui.painter().circle_filled(egui::pos2(kc.x, kc.y + 0.8), knob_r, Color32::from_black_alpha(55));
    ui.painter().circle_filled(kc, knob_r, Color32::WHITE);

    toggled
}

pub fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
    if max_chars <= 1 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    while out.ends_with(' ') || out.ends_with('-') || out.ends_with('—') {
        out.pop();
    }
    out.push('…');
    out
}

/// Быстрый регистронезависимый поиск подстроки (`needle_lower` уже в нижнем регистре)
pub fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let hb = haystack.as_bytes();
        let nb = needle_lower.as_bytes();
        if nb.len() > hb.len() {
            return false;
        }
        return hb.windows(nb.len()).any(|w| {
            w.iter().zip(nb.iter()).all(|(&a, &b)| a.to_ascii_lowercase() == b)
        });
    }
    thread_local! {
        static SEARCH_SCRATCH: RefCell<(Vec<char>, Vec<char>)> =
            RefCell::new((Vec::with_capacity(64), Vec::with_capacity(128)));
    }
    SEARCH_SCRATCH.with(|cell| {
        let mut guard = cell.borrow_mut();
        let (needle_chars, stack) = &mut *guard;
        needle_chars.clear();
        needle_chars.extend(needle_lower.chars());
        if needle_chars.is_empty() {
            return true;
        }
        stack.clear();
        for ch in haystack.chars() {
            for lc in ch.to_lowercase() {
                stack.push(lc);
            }
        }
        if needle_chars.len() > stack.len() {
            return false;
        }
        stack.windows(needle_chars.len()).any(|win| win == needle_chars.as_slice())
    })
}

thread_local! {
    static CLICK_PULSES: RefCell<HashMap<egui::Id, f64>> = RefCell::new(HashMap::with_capacity(8));
}

/// Плавная вспышка/отклик при клике на кнопку (затухает за ~240 мс) — 0 блокировок egui в простое
pub fn animate_click_pulse(ctx: &egui::Context, id: egui::Id, clicked: bool) -> f32 {
    if !clicked && CLICK_PULSES.with(|m| m.borrow().is_empty()) {
        return 0.0;
    }
    let now = ctx.input(|i| i.time);
    if clicked {
        CLICK_PULSES.with(|m| {
            let mut map = m.borrow_mut();
            if map.len() > 32 {
                map.retain(|_, &mut ts| (now - ts) < 0.24);
            }
            map.insert(id, now);
        });
        ctx.request_repaint();
        return 1.0;
    }
    let ts_opt = CLICK_PULSES.with(|m| m.borrow().get(&id).copied());
    let Some(ts) = ts_opt else {
        return 0.0;
    };
    let el = (now - ts) as f32;
    let dur = 0.24_f32;
    if el < 0.0 || el >= dur {
        CLICK_PULSES.with(|m| { m.borrow_mut().remove(&id); });
        return 0.0;
    }
    ctx.request_repaint();
    let k = 1.0 - (el / dur);
    k * k
}

/// Возвращает (hover_t, press_t, click_pulse_t) с плавными кривыми
pub fn animate_btn_feel(ctx: &egui::Context, resp: &egui::Response, enabled: bool) -> (f32, f32, f32) {
    let hov_t = smoothstep(ctx.animate_bool_with_time(
        resp.id.with("os_hov"),
        enabled && resp.hovered(),
        0.14,
    ));
    let press_t = smoothstep(ctx.animate_bool_with_time(
        resp.id.with("os_prs"),
        enabled && resp.is_pointer_button_down_on(),
        0.075,
    ));
    let click_t = animate_click_pulse(ctx, resp.id, enabled && resp.clicked());
    (hov_t, press_t, click_t)
}

/// Мягкая рамка в тон текущей темы (без резких белых контуров)
pub fn hairline_stroke(alpha: u8) -> Stroke {
    let pal = active_palette();
    let a = ((alpha as f32 / 22.0).clamp(0.30, 1.25) * 96.0).clamp(0.0, 155.0) as u8;
    Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, a))
}

/// Векторная эмблема Ostinato (виниловое кольцо + центр) для левой панели
pub fn paint_ostinato_logo(painter: &egui::Painter, center: egui::Pos2, outer_r: f32, col: Color32) {
    let ring_r = outer_r * 0.72;
    let ring_w = (outer_r * 0.22).clamp(2.0, 3.6);
    painter.circle_stroke(center, ring_r, Stroke::new(ring_w, col));
    painter.circle_filled(center, (outer_r * 0.24).clamp(2.2, 4.2), col);
}

/// Чистая текстовая кнопка «← Назад» со скольжением стрелки при наведении (без лишней пилюли)
pub fn draw_back_link_btn(ui: &mut egui::Ui, label: &str) -> bool {
    let font = FontId::proportional(12.2);
    let txt_w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(txt_w + 26.0, 26.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, _) = animate_btn_feel(ui.ctx(), &resp, true);
    let dr = rect.shrink(press_t * 0.8);
    if hov_t > 0.02 {
        ui.painter().rect_filled(dr, Rounding::same(8.0), Color32::from_white_alpha((hov_t * 14.0) as u8));
    }
    let col = lerp_color(c_text_muted(), Color32::WHITE, hov_t);
    let ax = dr.left() + 8.0 - hov_t * 2.2;
    let cy = dr.center().y;
    let st = Stroke::new(1.45_f32, col);
    ui.painter().line_segment([egui::pos2(ax, cy), egui::pos2(ax + 8.5, cy)], st);
    ui.painter().line_segment([egui::pos2(ax + 3.5, cy - 3.6), egui::pos2(ax, cy)], st);
    ui.painter().line_segment([egui::pos2(ax + 3.5, cy + 3.6), egui::pos2(ax, cy)], st);
    ui.painter().text(
        egui::pos2(dr.left() + 21.0, cy),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        col,
    );
    resp.clicked()
}

/// Единый сегментированный переключатель вкладок со скользящей активной капсулой внутри
pub fn segmented_tabs(
    ui: &mut egui::Ui,
    id_salt: &str,
    labels: &[&str],
    active: usize,
) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    let pal = active_palette();
    let font = FontId::proportional(11.6);
    let pad_x = 12.0_f32;
    let h = 28.0_f32;
    let inner_pad = 3.0_f32;

    let widths: Vec<f32> = labels
        .iter()
        .map(|lbl| {
            let tw = ui.fonts(|f| f.layout_no_wrap((*lbl).to_string(), font.clone(), Color32::WHITE).size().x);
            (tw + pad_x * 2.0).max(58.0)
        })
        .collect();
    let total_w: f32 = widths.iter().sum::<f32>() + inner_pad * 2.0;

    let (outer_r, _) = ui.allocate_exact_size(Vec2::new(total_w, h), Sense::hover());
    ui.painter().rect(
        outer_r,
        Rounding::same(h * 0.5),
        ThemePalette::ca(pal.bg_void, 195),
        Stroke::NONE,
    );

    let act_idx = active.min(labels.len() - 1);
    let mut target_x = outer_r.left() + inner_pad;
    for w in widths.iter().take(act_idx) {
        target_x += *w;
    }
    let target_w = widths[act_idx];

    let anim_x = ui.ctx().animate_value_with_time(
        ui.id().with((id_salt, "seg_x")),
        target_x - outer_r.left(),
        0.16,
    );
    let anim_w = ui.ctx().animate_value_with_time(
        ui.id().with((id_salt, "seg_w")),
        target_w,
        0.16,
    );

    let pill_r = egui::Rect::from_min_size(
        egui::pos2(outer_r.left() + anim_x, outer_r.top() + inner_pad),
        Vec2::new(anim_w, h - inner_pad * 2.0),
    );
    ui.painter().rect(
        pill_r,
        Rounding::same((h - inner_pad * 2.0) * 0.5),
        ThemePalette::ca(pal.bg_hover, 240),
        Stroke::NONE,
    );

    let mut clicked = None;
    let mut cur_x = outer_r.left() + inner_pad;
    for (idx, (&lbl, &w)) in labels.iter().zip(widths.iter()).enumerate() {
        let seg_r = egui::Rect::from_min_size(
            egui::pos2(cur_x, outer_r.top() + inner_pad),
            Vec2::new(w, h - inner_pad * 2.0),
        );
        let resp = ui.interact(seg_r, ui.id().with((id_salt, "seg_i", idx)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
        let is_act = idx == act_idx;
        if !is_act && (hov_t > 0.02 || click_t > 0.02) {
            let hr = seg_r.shrink(press_t * 1.0);
            let h_a = (hov_t * 18.0 + click_t * 28.0).min(55.0) as u8;
            ui.painter().rect_filled(hr, Rounding::same((h - inner_pad * 2.0) * 0.5), Color32::from_white_alpha(h_a));
        }
        let fg = if is_act {
            Color32::WHITE
        } else {
            lerp_color(c_text_muted(), Color32::WHITE, hov_t)
        };
        let txt_pos = egui::pos2(seg_r.center().x, seg_r.center().y + press_t * 0.6);
        ui.painter().text(txt_pos, egui::Align2::CENTER_CENTER, lbl, font.clone(), fg);
        if resp.clicked() && !is_act {
            clicked = Some(idx);
        }
        cur_x += w;
    }
    clicked
}

/// Фирменная цветная точка сервиса по короткому тегу ("YM" / "YTM" / "SC")
/// Подбирает оптимальное разрешение обложки под реальный размер виджета,
/// чтобы миниатюры 34x34 не съедали по 1.5–2.5 МБ RAM каждая.
pub fn cover_url_sized(url: &str, max_px: u32) -> String {
    if url.starts_with("file://") || url.starts_with("bytes://") {
        return url.to_string();
    }
    if max_px <= 110 {
        if url.contains("400x400") {
            return url.replace("400x400", "100x100");
        }
        if url.contains("-t500x500") {
            return url.replace("-t500x500", "-large");
        }
        if url.contains("=w544-h544") {
            return url.replace("=w544-h544", "=w96-h96");
        }
        if url.contains("=w400-h400") {
            return url.replace("=w400-h400", "=w96-h96");
        }
        if url.contains("=s544") {
            return url.replace("=s544", "=s96");
        }
    } else if max_px <= 230 {
        if url.contains("400x400") {
            return url.replace("400x400", "200x200");
        }
        if url.contains("-t500x500") {
            return url.replace("-t500x500", "-t300x300");
        }
        if url.contains("=w544-h544") {
            return url.replace("=w544-h544", "=w226-h226");
        }
        if url.contains("=s544") {
            return url.replace("=s544", "=s226");
        }
    }
    url.to_string()
}

struct ImageLruState {
    frame: u64,
    seen: HashMap<String, u64>,
    ready_at: HashMap<String, f64>,
}

thread_local! {
    static IMAGE_LRU: RefCell<ImageLruState> = RefCell::new(ImageLruState {
        frame: 1,
        seen: HashMap::with_capacity(64),
        ready_at: HashMap::with_capacity(64),
    });
}

pub fn image_lru_begin_frame() {
    IMAGE_LRU.with(|lru| {
        let mut st = lru.borrow_mut();
        st.frame = st.frame.wrapping_add(1).max(1);
    });
}

pub fn clear_image_lru() {
    IMAGE_LRU.with(|lru| {
        let mut st = lru.borrow_mut();
        st.seen.clear();
        st.seen.shrink_to_fit();
        st.ready_at.clear();
        st.ready_at.shrink_to_fit();
    });
}

/// Тёмный skeleton-shimmer на время загрузки обложки (вместо белых спиннеров egui)
pub fn paint_skeleton_shimmer(ui: &mut egui::Ui, rect: egui::Rect, rounding: Rounding) {
    let pal = active_palette();
    let t = ui.ctx().input(|i| i.time) as f32;
    let phase = ((t * 2.8 + (rect.left() + rect.top()) * 0.008).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    let base = ThemePalette::ca(pal.bg_card, 232);
    let hi = ThemePalette::ca(pal.bg_widget, 236);
    let col = lerp_color(base, hi, phase * 0.65);
    ui.painter().rect_filled(rect, rounding, col);
    let sheen_a = (6.0 + phase * 12.0) as u8;
    ui.painter().rect_stroke(rect, rounding, Stroke::new(1.0_f32, Color32::from_white_alpha(sheen_a)));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(36));
}

pub fn paint_uri_image(
    ui: &mut egui::Ui,
    uri: String,
    rect: egui::Rect,
    rounding: Rounding,
    tint: Color32,
) {
    IMAGE_LRU.with(|lru| {
        let mut st = lru.borrow_mut();
        let f = st.frame;
        if let Some(slot) = st.seen.get_mut(&uri) {
            *slot = f;
        } else {
            st.seen.insert(uri.clone(), f);
        }
    });

    let poll = egui::Image::from_uri(uri.as_str()).load_for_size(ui.ctx(), rect.size());
    match poll {
        Ok(egui::load::TexturePoll::Ready { texture }) => {
            let now = ui.ctx().input(|i| i.time);
            let fade = IMAGE_LRU.with(|lru| {
                let mut st = lru.borrow_mut();
                let first = if let Some(&ts) = st.ready_at.get(&uri) {
                    ts
                } else {
                    st.ready_at.insert(uri, now);
                    now
                };
                let el = (now - first) as f32;
                if el >= 0.14 || el < 0.0 {
                    1.0_f32
                } else {
                    smoothstep(el / 0.14)
                }
            });
            if fade < 0.995 {
                let pal = active_palette();
                ui.painter().rect_filled(rect, rounding, ThemePalette::ca(pal.bg_card, 220));
                ui.ctx().request_repaint();
            }
            let eff_tint = if fade < 0.995 { tint.gamma_multiply(fade) } else { tint };
            egui::Image::from_texture(texture)
                .rounding(rounding)
                .tint(eff_tint)
                .paint_at(ui, rect);
        }
        Ok(egui::load::TexturePoll::Pending { .. }) => {
            paint_skeleton_shimmer(ui, rect, rounding);
        }
        Err(_) => {
            let pal = active_palette();
            ui.painter().rect_filled(rect, rounding, ThemePalette::ca(pal.bg_card, 235));
            let r = (rect.width().min(rect.height()) * 0.24).clamp(4.0, 18.0);
            ui.painter().circle_stroke(rect.center(), r, Stroke::new(1.2_f32, ThemePalette::ca(pal.border_dark, 110)));
        }
    }
}

/// Выгружает из кэша egui/GPU обложки, которые ушли за пределы экрана или остались на других вкладках
pub fn evict_stale_images(
    ctx: &egui::Context,
    keep_max: usize,
    stale_frames: u64,
    protected: &[String],
) -> usize {
    let mut to_evict: Vec<String> = Vec::new();
    IMAGE_LRU.with(|lru| {
        let mut st = lru.borrow_mut();
        let now_f = st.frame;
        let mut stale: Vec<(String, u64)> = Vec::new();
        for (u, &last_f) in &st.seen {
            if u.starts_with("bytes://") || protected.iter().any(|p| p == u) {
                continue;
            }
            let age = now_f.saturating_sub(last_f);
            if age >= stale_frames {
                to_evict.push(u.clone());
            } else if age >= 12 {
                stale.push((u.clone(), last_f));
            }
        }
        let remaining = st.seen.len().saturating_sub(to_evict.len());
        if remaining > keep_max {
            stale.sort_by_key(|(_, f)| *f);
            let need = remaining - keep_max;
            for (u, _) in stale.into_iter().take(need) {
                to_evict.push(u);
            }
        }
        for u in &to_evict {
            st.seen.remove(u);
            st.ready_at.remove(u);
        }
    });
    let count = to_evict.len();
    for u in to_evict {
        ctx.forget_image(&u);
    }
    count
}

pub fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).font(font_bold(11.0)).color(c_text_gray()));
}

pub fn subtle_divider(ui: &mut egui::Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), ui.cursor().top(), hairline_stroke(14));
}

pub fn setup_ostinato_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(c_text_pri());
    visuals.panel_fill = c_bg_main();
    visuals.window_fill = c_bg_panel();
    visuals.extreme_bg_color = c_bg_void();
    visuals.faint_bg_color = c_bg_widget();
    visuals.code_bg_color = c_bg_void();
    visuals.warn_fg_color = c_bright();
    visuals.error_fg_color = c_neon();
    visuals.hyperlink_color = c_neon();

    visuals.window_stroke = hairline_stroke(16);
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.resize_corner_size = 0.0;

    visuals.selection.bg_fill = ThemePalette::ca(active_palette().accent_neon, 70);
    visuals.selection.stroke = Stroke::new(1.0_f32, c_neon());
    visuals.text_cursor.stroke = Stroke::new(1.5_f32, TOKEN_WHITE);

    visuals.widgets.noninteractive.bg_fill = c_bg_panel();
    visuals.widgets.noninteractive.weak_bg_fill = c_bg_void();
    visuals.widgets.noninteractive.bg_stroke = hairline_stroke(14);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, c_text_pri());
    visuals.widgets.noninteractive.rounding = Rounding::same(8.0_f32);

    visuals.widgets.inactive.bg_fill = c_bg_widget();
    visuals.widgets.inactive.weak_bg_fill = c_bg_widget();
    visuals.widgets.inactive.bg_stroke = hairline_stroke(16);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, c_text_pri());
    visuals.widgets.inactive.rounding = Rounding::same(8.0_f32);

    visuals.widgets.hovered.bg_fill = c_bg_hover();
    visuals.widgets.hovered.weak_bg_fill = c_bg_hover();
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ThemePalette::ca(active_palette().accent_neon, 140));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TOKEN_WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(8.0_f32);

    visuals.widgets.active.bg_fill = c_deep();
    visuals.widgets.active.weak_bg_fill = c_deep();
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, c_neon());
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TOKEN_WHITE);
    visuals.widgets.active.rounding = Rounding::same(8.0_f32);

    visuals.widgets.open.bg_fill = c_bg_void();
    visuals.widgets.open.weak_bg_fill = c_bg_void();
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, c_neon());
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TOKEN_WHITE);
    visuals.widgets.open.rounding = Rounding::same(8.0_f32);

    ctx.set_visuals(visuals);

    thread_local! {
        static STYLE_INITED: Cell<bool> = const { Cell::new(false) };
    }
    if !STYLE_INITED.with(|c| c.replace(true)) {
        let mut style = (*ctx.style()).clone();
        style.spacing.window_margin = egui::Margin::ZERO;
        style.spacing.scroll.floating = true;
        style.spacing.scroll.bar_width = 4.0;
        style.spacing.scroll.bar_inner_margin = 2.0;
        style.spacing.scroll.bar_outer_margin = 2.0;
        style.spacing.scroll.foreground_color = false;
        ctx.set_style(style);
        ctx.options_mut(|o| {
            o.warn_on_id_clash = false;
        });
    }
}

thread_local! {
    static ACTIVE_TIP_ID: Cell<Option<egui::Id>> = const { Cell::new(None) };
}

pub fn show_nl_tooltip(resp: &egui::Response, text: &str) {
    let is_hov = resp.hovered() && !resp.is_pointer_button_down_on();
    if !is_hov {
        if ACTIVE_TIP_ID.with(|c| c.get() == Some(resp.id)) {
            ACTIVE_TIP_ID.with(|c| c.set(None));
            resp.ctx.data_mut(|d| d.remove::<(f64, egui::Pos2)>(resp.id.with("nl_hov_state")));
        }
        return;
    }

    ACTIVE_TIP_ID.with(|c| c.set(Some(resp.id)));
    let hover_id = resp.id.with("nl_hov_state");
    let (now, ptr_opt) = resp.ctx.input(|i| (i.time, i.pointer.hover_pos()));

    {
        let Some(ptr) = ptr_opt else { return };
        let (start_time, last_pos) = resp
            .ctx
            .data_mut(|d| *d.get_temp_mut_or_insert_with(hover_id, || (now, ptr)));

        if ptr.distance(last_pos) > 1.5 {
            resp.ctx.data_mut(|d| d.insert_temp(hover_id, (now, ptr)));
            resp.ctx.request_repaint_after(std::time::Duration::from_millis(80));
            return;
        }
        let elapsed = now - start_time;
        if elapsed < 0.48 {
            resp.ctx.request_repaint_after(std::time::Duration::from_millis(80));
            return;
        }
        let alpha = smoothstep(((elapsed - 0.48) / 0.14) as f32);
        if alpha < 1.0 {
            resp.ctx.request_repaint();
        }

        let screen_w = resp.ctx.screen_rect().width();
        let approx_w = text.chars().count() as f32 * 6.8 + 24.0;
        let pos_x = (ptr.x + 12.0).min((screen_w - approx_w - 8.0).max(8.0));
        let pos_y = (ptr.y - 34.0 + (1.0 - alpha) * 4.0).max(8.0);

        let a_u8 = (alpha * 242.0) as u8;
        let pal = active_palette();
        let bg = Color32::from_rgba_unmultiplied(pal.bg_bar.0, pal.bg_bar.1, pal.bg_bar.2, a_u8);
        let brd = ThemePalette::ca(pal.border_dark, (alpha * 165.0) as u8);
        let txt_c = Color32::from_rgba_unmultiplied(238, 242, 248, (alpha * 255.0) as u8);

        egui::Area::new(resp.id.with("nl_clean_tip"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .fixed_pos(egui::pos2(pos_x, pos_y))
            .show(&resp.ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                egui::Frame::none()
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, brd))
                    .rounding(Rounding::same(8.0_f32))
                    .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).size(11.5).color(txt_c));
                    });
            });
    }
}

pub enum MediaIcon {
    Shuffle(bool),
    Heart(bool),
    Prev,
    Play,
    Pause,
    Next,
    Repeat(RepeatMode),
    Volume(f32),
    Lyrics(bool),
    Download,
    More(bool),
    Dislike,
}

pub fn draw_media_icon_btn_ex(
    ui: &mut egui::Ui,
    id_str: &str,
    rect: egui::Rect,
    icon: MediaIcon,
    primary: bool,
    disabled: bool,
    ghost: bool,
    beat_pulse: f32,
    custom_tex: Option<&SkinGraphic>,
) -> egui::Response {
    let sense = if disabled { Sense::hover() } else { Sense::click() };
    let resp = ui.interact(rect, ui.id().with(id_str), sense);
    let enabled = !disabled;
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, enabled);
    let pal = active_palette();

    let is_toggled = matches!(
        icon,
        MediaIcon::Shuffle(true)
            | MediaIcon::Lyrics(true)
            | MediaIcon::More(true)
            | MediaIcon::Repeat(RepeatMode::All)
            | MediaIcon::Repeat(RepeatMode::One)
    );
    let is_heart_on = matches!(icon, MediaIcon::Heart(true));

    // Лёгкая пружина сжатия при нажатии + микро-дыхание под бит для главной кнопки
    let beat_grow = if primary && enabled { beat_pulse * 1.4 } else { 0.0 };
    let scale_delta = hov_t * 0.75 + beat_grow - press_t * 2.3;
    let draw_rect = rect.expand(scale_delta);
    let rnd = Rounding::same(draw_rect.width() * 0.5);

    if primary && enabled {
        let glow_k = (0.18 + hov_t * 0.32 + beat_pulse * 0.28) * pal.glow_strength.clamp(0.2, 1.4);
        paint_neon_glow(ui.painter(), draw_rect, rnd, pal.accent_neon, glow_k);
        paint_soft_shadow(ui.painter(), draw_rect, rnd, 0.36 + hov_t * 0.16);
        let base_bg = lerp_color(c_neon(), Color32::WHITE, 0.06 + hov_t * 0.14 + click_t * 0.18);
        let fill = lerp_color(base_bg, c_deep(), press_t * 0.22);
        ui.painter().rect_filled(draw_rect, rnd, fill);
        ui.painter().rect_stroke(draw_rect.shrink(0.5), rnd, Stroke::new(1.0_f32, Color32::from_white_alpha((32.0 + hov_t * 28.0) as u8)));
    } else if disabled {
        if !ghost {
            ui.painter().rect_filled(draw_rect, rnd, ThemePalette::ca(pal.bg_widget, 90));
        }
    } else {
        let ca = pal.controls_alpha.clamp(0.0, 1.0);
        let ghost_a = (ca * 215.0) as u8;
        let solid_a = (65.0 + ca * 175.0).clamp(0.0, 240.0) as u8;
        let idle_bg = if is_toggled {
            ThemePalette::ca(pal.accent_neon, (30.0 + ca * 35.0) as u8)
        } else if ghost {
            if ghost_a > 0 { ThemePalette::ca(pal.bg_widget, ghost_a) } else { Color32::TRANSPARENT }
        } else {
            ThemePalette::ca(pal.bg_widget, solid_a)
        };
        let hov_bg = if is_toggled {
            ThemePalette::ca(pal.accent_neon, (52.0 + ca * 40.0) as u8)
        } else {
            ThemePalette::ca(pal.bg_hover, if ghost { (145.0 + ca * 95.0).min(240.0) as u8 } else { 235 })
        };
        let fill = lerp_color(idle_bg, hov_bg, hov_t);
        if fill.a() > 0 {
            ui.painter().rect_filled(draw_rect, rnd, fill);
        }
        if !ghost || is_toggled || hov_t > 0.05 || ghost_a > 12 {
            let idle_brd = if is_toggled {
                ThemePalette::ca(pal.accent_neon, 115)
            } else if ghost {
                ThemePalette::ca(pal.border_dark, (ca * 150.0) as u8)
            } else {
                ThemePalette::ca(pal.border_dark, (70.0 + ca * 115.0) as u8)
            };
            let hov_brd = if is_toggled {
                ThemePalette::ca(pal.accent_neon, 175)
            } else {
                ThemePalette::ca(pal.border_dark, 195)
            };
            let brd = lerp_color(idle_brd, hov_brd, hov_t);
            if brd.a() > 0 {
                ui.painter().rect_stroke(draw_rect, rnd, Stroke::new(1.0_f32, brd));
            }
        }
    }

    // Мягкое кольцо-вспышка при клике
    if click_t > 0.02 && enabled {
        let ring_r = draw_rect.expand((1.0 - click_t) * 6.0);
        let ring_col = if primary {
            ThemePalette::ca(pal.accent_neon, (click_t * 120.0) as u8)
        } else {
            Color32::from_white_alpha((click_t * 55.0) as u8)
        };
        ui.painter().rect_stroke(ring_r, Rounding::same(ring_r.width() * 0.5), Stroke::new(1.4_f32, ring_col));
    }

    // Контрастный цвет иконки внутри кнопки
    let primary_fg = {
        let lum = 0.299 * pal.accent_neon.0 as f32 + 0.587 * pal.accent_neon.1 as f32 + 0.114 * pal.accent_neon.2 as f32;
        if lum > 175.0 { Color32::from_rgb(12, 14, 18) } else { Color32::WHITE }
    };
    let fg = if disabled {
        c_text_dark()
    } else if primary {
        primary_fg
    } else if is_toggled {
        lerp_color(c_neon(), Color32::WHITE, hov_t * 0.3)
    } else {
        lerp_color(if ghost { c_text_muted() } else { c_text_pri() }, Color32::WHITE, hov_t)
    };

    if let Some(gfx) = custom_tex {
        let tex = gfx.current_texture(ui.ctx());
        let img_rect = draw_rect.shrink(draw_rect.width() * 0.22);
        let tint = if disabled {
            Color32::from_white_alpha(80)
        } else if is_heart_on || is_toggled {
            c_neon()
        } else {
            lerp_color(Color32::from_white_alpha(225), Color32::WHITE, hov_t)
        };
        egui::Image::from_texture(tex).tint(tint).paint_at(ui, img_rect);
        if matches!(icon, MediaIcon::Repeat(RepeatMode::One)) {
            ui.painter().text(draw_rect.center(), egui::Align2::CENTER_CENTER, "1", font_bold(9.5), c_bright());
        }
        return resp;
    }

    let c = draw_rect.center();
    let s = (rect.width() / 38.0).clamp(0.82, 1.5);
    let p = ui.painter();

    match icon {
        MediaIcon::Play | MediaIcon::Pause => {
            let is_pause = matches!(icon, MediaIcon::Pause);
            let m_t = smoothstep(ui.ctx().animate_bool_with_time(
                resp.id.with("pp_morph"),
                is_pause,
                0.17,
            ));
            if m_t <= 0.02 {
                p.add(egui::Shape::convex_polygon(
                    vec![
                        egui::pos2(c.x - 3.2 * s, c.y - 6.6 * s),
                        egui::pos2(c.x - 3.2 * s, c.y + 6.6 * s),
                        egui::pos2(c.x + 7.2 * s, c.y),
                    ],
                    fg,
                    Stroke::NONE,
                ));
            } else if m_t >= 0.98 {
                p.rect_filled(
                    egui::Rect::from_center_size(egui::pos2(c.x - 3.8 * s, c.y), Vec2::new(3.1 * s, 12.6 * s)),
                    Rounding::same(1.4),
                    fg,
                );
                p.rect_filled(
                    egui::Rect::from_center_size(egui::pos2(c.x + 3.8 * s, c.y), Vec2::new(3.1 * s, 12.6 * s)),
                    Rounding::same(1.4),
                    fg,
                );
            } else {
                // Плавный морфинг Play (треугольник из 2 половинок) <-> Pause (2 столбика)
                let lerp_pt = |a: (f32, f32), b: (f32, f32)| -> egui::Pos2 {
                    egui::pos2(
                        c.x + (a.0 + (b.0 - a.0) * m_t) * s,
                        c.y + (a.1 + (b.1 - a.1) * m_t) * s,
                    )
                };
                // Левая половинка: левый срез треугольника -> левый столбик паузы
                p.add(egui::Shape::convex_polygon(
                    vec![
                        lerp_pt((-3.2, -6.6), (-5.35, -6.3)),
                        lerp_pt((1.8, -3.4), (-2.25, -6.3)),
                        lerp_pt((1.8, 3.4), (-2.25, 6.3)),
                        lerp_pt((-3.2, 6.6), (-5.35, 6.3)),
                    ],
                    fg,
                    Stroke::NONE,
                ));
                // Правая половинка: острие треугольника -> правый столбик паузы
                p.add(egui::Shape::convex_polygon(
                    vec![
                        lerp_pt((1.6, -3.5), (2.25, -6.3)),
                        lerp_pt((7.2, -0.1), (5.35, -6.3)),
                        lerp_pt((7.2, 0.1), (5.35, 6.3)),
                        lerp_pt((1.6, 3.5), (2.25, 6.3)),
                    ],
                    fg,
                    Stroke::NONE,
                ));
            }
        }
        MediaIcon::Prev => {
            p.rect_filled(egui::Rect::from_center_size(egui::pos2(c.x - 5.4 * s, c.y), Vec2::new(2.1 * s, 10.6 * s)), Rounding::same(1.0), fg);
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x + 5.4 * s, c.y - 5.4 * s),
                    egui::pos2(c.x + 5.4 * s, c.y + 5.4 * s),
                    egui::pos2(c.x - 2.9 * s, c.y),
                ],
                fg,
                Stroke::NONE,
            ));
        }
        MediaIcon::Next => {
            p.rect_filled(egui::Rect::from_center_size(egui::pos2(c.x + 5.4 * s, c.y), Vec2::new(2.1 * s, 10.6 * s)), Rounding::same(1.0), fg);
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 5.4 * s, c.y - 5.4 * s),
                    egui::pos2(c.x - 5.4 * s, c.y + 5.4 * s),
                    egui::pos2(c.x + 2.9 * s, c.y),
                ],
                fg,
                Stroke::NONE,
            ));
        }
        MediaIcon::Heart(active) => {
            let act_t = ui.ctx().animate_bool_with_time(resp.id.with("hrt_act"), active, 0.24);
            let pop = if active && act_t < 0.995 {
                (act_t * std::f32::consts::PI).sin() * 0.30
            } else {
                0.0
            };
            let hs = s * (1.0 + pop);
            if active && act_t > 0.05 && act_t < 0.95 {
                let burst_r = (8.0 + act_t * 10.5) * s;
                let burst_a = ((1.0 - act_t) * 140.0) as u8;
                p.circle_stroke(c, burst_r, Stroke::new(1.4_f32, ThemePalette::ca(pal.accent_neon, burst_a)));
            }
            let h_col = if disabled {
                c_text_dark()
            } else {
                let base_off = lerp_color(c_text_muted(), Color32::WHITE, hov_t);
                let base_on = lerp_color(c_neon(), Color32::WHITE, hov_t * 0.2);
                lerp_color(base_off, base_on, smoothstep(act_t))
            };
            p.circle_filled(egui::pos2(c.x - 3.0 * hs, c.y - 1.9 * hs), 3.4 * hs, h_col);
            p.circle_filled(egui::pos2(c.x + 3.0 * hs, c.y - 1.9 * hs), 3.4 * hs, h_col);
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 6.2 * hs, c.y - 0.4 * hs),
                    egui::pos2(c.x + 6.2 * hs, c.y - 0.4 * hs),
                    egui::pos2(c.x, c.y + 6.3 * hs),
                ],
                h_col,
                Stroke::NONE,
            ));
        }
        MediaIcon::Shuffle(active) => {
            let col = if disabled { c_text_dark() } else if active { c_neon() } else { fg };
            let st = Stroke::new(1.55 * s, col);
            p.line_segment([egui::pos2(c.x - 5.8 * s, c.y - 3.8 * s), egui::pos2(c.x + 4.8 * s, c.y + 3.8 * s)], st);
            p.line_segment([egui::pos2(c.x - 5.8 * s, c.y + 3.8 * s), egui::pos2(c.x + 4.8 * s, c.y - 3.8 * s)], st);
            p.circle_filled(egui::pos2(c.x + 5.4 * s, c.y - 3.8 * s), 1.6 * s, col);
            p.circle_filled(egui::pos2(c.x + 5.4 * s, c.y + 3.8 * s), 1.6 * s, col);
        }
        MediaIcon::Repeat(mode) => {
            let col = if disabled { c_text_dark() } else if mode != RepeatMode::Off { c_neon() } else { fg };
            p.rect_stroke(egui::Rect::from_center_size(c, Vec2::new(11.6 * s, 8.2 * s)), Rounding::same(3.0 * s), Stroke::new(1.5 * s, col));
            if mode == RepeatMode::One {
                p.text(c, egui::Align2::CENTER_CENTER, "1", font_bold(9.0 * s), col);
            }
        }
        MediaIcon::Volume(v) => {
            p.rect_filled(egui::Rect::from_center_size(egui::pos2(c.x - 4.4 * s, c.y), Vec2::new(3.0 * s, 5.4 * s)), Rounding::same(1.0), fg);
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 3.4 * s, c.y - 2.7 * s),
                    egui::pos2(c.x + 1.4 * s, c.y - 6.0 * s),
                    egui::pos2(c.x + 1.4 * s, c.y + 6.0 * s),
                    egui::pos2(c.x - 3.4 * s, c.y + 2.7 * s),
                ],
                fg,
                Stroke::NONE,
            ));
            if v > 0.02 {
                p.line_segment([egui::pos2(c.x + 4.4 * s, c.y - 3.2 * s), egui::pos2(c.x + 4.4 * s, c.y + 3.2 * s)], Stroke::new(1.55 * s, fg));
                if v > 0.45 {
                    p.line_segment([egui::pos2(c.x + 7.2 * s, c.y - 5.0 * s), egui::pos2(c.x + 7.2 * s, c.y + 5.0 * s)], Stroke::new(1.35 * s, fg.gamma_multiply(0.65)));
                }
            } else {
                p.line_segment([egui::pos2(c.x + 3.6 * s, c.y - 2.4 * s), egui::pos2(c.x + 7.2 * s, c.y + 2.4 * s)], Stroke::new(1.5 * s, c_text_gray()));
                p.line_segment([egui::pos2(c.x + 7.2 * s, c.y - 2.4 * s), egui::pos2(c.x + 3.6 * s, c.y + 2.4 * s)], Stroke::new(1.5 * s, c_text_gray()));
            }
        }
        MediaIcon::Lyrics(active) => {
            let st = Stroke::new(1.55 * s, if active { c_neon() } else { fg });
            p.line_segment([egui::pos2(c.x - 5.4 * s, c.y - 4.0 * s), egui::pos2(c.x + 5.4 * s, c.y - 4.0 * s)], st);
            p.line_segment([egui::pos2(c.x - 5.4 * s, c.y), egui::pos2(c.x + 3.2 * s, c.y)], st);
            p.line_segment([egui::pos2(c.x - 5.4 * s, c.y + 4.0 * s), egui::pos2(c.x + 1.2 * s, c.y + 4.0 * s)], st);
        }
        MediaIcon::Download => {
            let st = Stroke::new(1.55 * s, fg);
            p.line_segment([egui::pos2(c.x, c.y - 5.6 * s), egui::pos2(c.x, c.y + 2.4 * s)], st);
            p.line_segment([egui::pos2(c.x - 3.6 * s, c.y - 0.9 * s), egui::pos2(c.x, c.y + 2.6 * s)], st);
            p.line_segment([egui::pos2(c.x + 3.6 * s, c.y - 0.9 * s), egui::pos2(c.x, c.y + 2.6 * s)], st);
            p.line_segment([egui::pos2(c.x - 5.2 * s, c.y + 5.4 * s), egui::pos2(c.x + 5.2 * s, c.y + 5.4 * s)], st);
        }
        MediaIcon::More(active) => {
            let col = if active { c_neon() } else { fg };
            for dx in [-4.8 * s, 0.0, 4.8 * s] {
                p.circle_filled(egui::pos2(c.x + dx, c.y), 1.65 * s, col);
            }
        }
        MediaIcon::Dislike => {
            let st = Stroke::new(1.45 * s, fg);
            p.circle_stroke(egui::pos2(c.x - 2.6 * s, c.y - 1.6 * s), 2.7 * s, st);
            p.circle_stroke(egui::pos2(c.x + 2.6 * s, c.y - 1.6 * s), 2.7 * s, st);
            p.line_segment([egui::pos2(c.x - 4.8 * s, c.y - 0.1 * s), egui::pos2(c.x, c.y + 5.2 * s)], st);
            p.line_segment([egui::pos2(c.x + 4.8 * s, c.y - 0.1 * s), egui::pos2(c.x, c.y + 5.2 * s)], st);
            p.line_segment(
                [egui::pos2(c.x - 6.0 * s, c.y - 5.5 * s), egui::pos2(c.x + 6.0 * s, c.y + 5.5 * s)],
                Stroke::new(1.7 * s, lerp_color(fg, Color32::from_rgb(255, 110, 115), hov_t)),
            );
        }
    }
    resp
}

#[allow(dead_code)]
pub fn draw_side_nav_btn_ex(
    ui: &mut egui::Ui,
    tab: LeftTab,
    active: bool,
    tip: &str,
    draw_indicator: bool,
) -> (bool, egui::Rect) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    show_nl_tooltip(&resp, tip);

    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let act_t = smoothstep(ui.ctx().animate_bool_with_time(resp.id.with("nav_act"), active, 0.16));
    let pal = active_palette();

    let draw_r = rect.shrink(press_t * 1.8);
    let rnd = Rounding::same(11.0_f32);

    let idle_bg = lerp_color(Color32::TRANSPARENT, ThemePalette::ca(pal.accent_neon, 26), act_t);
    let hover_bg = lerp_color(Color32::from_white_alpha(12), ThemePalette::ca(pal.accent_neon, 40), act_t);
    let mut bg = lerp_color(idle_bg, hover_bg, hov_t);
    if click_t > 0.02 {
        bg = lerp_color(bg, ThemePalette::ca(pal.accent_neon, 62), click_t * 0.45);
    }
    if bg.a() > 0 {
        ui.painter().rect_filled(draw_r, rnd, bg);
    }

    if draw_indicator && act_t > 0.04 {
        let ind_h = 6.0 + 13.0 * act_t;
        let ind = egui::Rect::from_center_size(egui::pos2(rect.left() - 4.0, rect.center().y), Vec2::new(3.0, ind_h));
        ui.painter().rect_filled(ind, Rounding::same(1.5), ThemePalette::ca(pal.accent_neon, (act_t * 255.0) as u8));
    }

    let col = lerp_color(
        lerp_color(c_text_gray(), c_text_pri(), hov_t),
        c_neon(),
        act_t,
    );
    let c = draw_r.center();
    let p = ui.painter();
    let st = Stroke::new(1.55_f32, col);

    match tab {
        LeftTab::Wave => {
            for (dx, h) in [(-5.8_f32, 5.5_f32), (-1.9, 12.5), (1.9, 8.5), (5.8, 13.5)] {
                p.line_segment([egui::pos2(c.x + dx, c.y - h * 0.5), egui::pos2(c.x + dx, c.y + h * 0.5)], Stroke::new(1.9_f32, col));
            }
        }
        LeftTab::Playlists => {
            for y in [-4.8_f32, 0.0, 4.8] {
                p.line_segment([egui::pos2(c.x - 6.0, c.y + y), egui::pos2(c.x + 6.0, c.y + y)], st);
            }
        }
        LeftTab::Search => {
            let lc = egui::pos2(c.x - 1.4, c.y - 1.4);
            p.circle_stroke(lc, 4.8, st);
            p.line_segment([egui::pos2(lc.x + 3.5, lc.y + 3.5), egui::pos2(c.x + 6.2, c.y + 6.2)], Stroke::new(1.85_f32, col));
        }
        LeftTab::QueueHistory => {
            p.line_segment([egui::pos2(c.x - 6.0, c.y - 4.2), egui::pos2(c.x + 6.0, c.y - 4.2)], st);
            p.line_segment([egui::pos2(c.x - 6.0, c.y + 0.5), egui::pos2(c.x + 3.2, c.y + 0.5)], st);
            p.line_segment([egui::pos2(c.x - 6.0, c.y + 5.2), egui::pos2(c.x + 1.0, c.y + 5.2)], st);
            p.circle_filled(egui::pos2(c.x + 5.2, c.y + 4.4), 2.0, col);
        }
        LeftTab::LocalFiles => {
            let r = egui::Rect::from_center_size(egui::pos2(c.x, c.y + 1.0), Vec2::new(13.2, 9.4));
            p.rect_stroke(r, Rounding::same(2.2), st);
            p.line_segment([egui::pos2(r.left() + 1.2, r.top() - 2.0), egui::pos2(r.left() + 5.8, r.top() - 2.0)], st);
        }
        LeftTab::Sound => {
            for (dx, knob_y) in [(-4.8_f32, -2.2_f32), (0.0, 2.4), (4.8, -1.0)] {
                p.line_segment([egui::pos2(c.x + dx, c.y - 6.0), egui::pos2(c.x + dx, c.y + 6.0)], Stroke::new(1.4_f32, col));
                p.circle_filled(egui::pos2(c.x + dx, c.y + knob_y), 2.1, col);
            }
        }
        LeftTab::Accounts => {
            p.circle_stroke(egui::pos2(c.x, c.y - 3.0), 3.2, st);
            p.rect_stroke(egui::Rect::from_center_size(egui::pos2(c.x, c.y + 4.5), Vec2::new(11.4, 5.2)), Rounding::same(2.6), st);
        }
        LeftTab::Themes => {
            p.circle_stroke(c, 6.2, st);
            p.circle_filled(egui::pos2(c.x - 2.0, c.y - 1.9), 1.35, col);
            p.circle_filled(egui::pos2(c.x + 2.2, c.y - 1.4), 1.35, col);
            p.circle_filled(egui::pos2(c.x, c.y + 2.3), 1.5, col);
        }
        LeftTab::Stats => {
            // 3 восходящих столбика статистики («Мои итоги»)
            let bars = [(-4.8_f32, 6.0_f32), (0.0, 10.5), (4.8, 13.5)];
            for (dx, h) in bars {
                let r = egui::Rect::from_min_max(
                    egui::pos2(c.x + dx - 1.5, c.y + 6.8 - h),
                    egui::pos2(c.x + dx + 1.5, c.y + 6.8),
                );
                p.rect_filled(r, Rounding::same(1.3), col);
            }
        }
        LeftTab::Settings => {
            p.circle_stroke(c, 5.4, st);
            p.circle_filled(c, 1.9, col);
        }
        LeftTab::Likes => {
            p.circle_filled(egui::pos2(c.x - 2.8, c.y - 1.8), 3.1, col);
            p.circle_filled(egui::pos2(c.x + 2.8, c.y - 1.8), 3.1, col);
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 5.9, c.y - 0.3),
                    egui::pos2(c.x + 5.9, c.y - 0.3),
                    egui::pos2(c.x, c.y + 5.9),
                ],
                col,
                Stroke::NONE,
            ));
        }
    }
    (resp.clicked(), rect)
}

pub fn eye_toggle_btn(ui: &mut egui::Ui, open: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 26.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, _) = animate_btn_feel(ui.ctx(), &resp, true);
    let draw_r = rect.shrink(press_t * 1.2);
    let bg = lerp_color(c_bg_widget(), c_bg_hover(), hov_t);
    ui.painter().rect(draw_r, Rounding::same(7.0), bg, hairline_stroke((16.0 + hov_t * 20.0) as u8));
    let c = draw_r.center();
    let col = if open { c_neon() } else { lerp_color(c_text_gray(), TOKEN_WHITE, hov_t) };
    ui.painter().circle_stroke(c, 4.3, Stroke::new(1.4_f32, col));
    if open {
        ui.painter().circle_filled(c, 1.7, col);
    } else {
        ui.painter().line_segment([egui::pos2(c.x - 4.8, c.y + 4.8), egui::pos2(c.x + 4.8, c.y - 4.8)], Stroke::new(1.4_f32, col));
    }
    resp.clicked()
}

pub fn win_bar_btn(ui: &mut egui::Ui, kind: u8) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 22.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, _) = animate_btn_feel(ui.ctx(), &resp, true);
    let draw_r = rect.shrink(press_t * 1.0);
    let hov_bg = if kind == 2 {
        Color32::from_rgba_unmultiplied(220, 56, 72, 200)
    } else {
        Color32::from_white_alpha(20)
    };
    let bg = lerp_color(Color32::TRANSPARENT, hov_bg, hov_t);
    if bg.a() > 0 {
        ui.painter().rect_filled(draw_r, Rounding::same(6.0), bg);
    }
    let col = lerp_color(c_text_gray(), Color32::WHITE, hov_t);
    let c = draw_r.center();
    let s = Stroke::new(1.35_f32, col);
    match kind {
        0 => {
            ui.painter().line_segment([egui::pos2(c.x - 4.5, c.y + 1.5), egui::pos2(c.x + 4.5, c.y + 1.5)], s);
        }
        1 => {
            ui.painter().rect_stroke(egui::Rect::from_center_size(c, Vec2::splat(8.2)), Rounding::same(1.5), s);
        }
        _ => {
            ui.painter().line_segment([egui::pos2(c.x - 3.8, c.y - 3.8), egui::pos2(c.x + 3.8, c.y + 3.8)], s);
            ui.painter().line_segment([egui::pos2(c.x + 3.8, c.y - 3.8), egui::pos2(c.x - 3.8, c.y + 3.8)], s);
        }
    }
    resp
}

pub fn pill_action_btn(ui: &mut egui::Ui, label: &str, accent: bool) -> bool {
    let w = (label.chars().count() as f32 * 6.9 + 26.0).max(76.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let pal = active_palette();
    let draw_r = rect.translate(Vec2::new(0.0, -hov_t * 0.9)).shrink(press_t * 1.4);
    let rnd = Rounding::same(14.0);

    let lum = 0.299 * pal.accent_neon.0 as f32 + 0.587 * pal.accent_neon.1 as f32 + 0.114 * pal.accent_neon.2 as f32;
    let soft_accent = if lum > 228.0 {
        Color32::from_rgb(232, 236, 242)
    } else {
        ThemePalette::ca(pal.accent_neon, 238)
    };
    if accent && hov_t > 0.04 {
        paint_neon_glow(ui.painter(), draw_r, rnd, pal.accent_neon, hov_t * 0.24 * pal.glow_strength.clamp(0.2, 1.3));
    }
    let bg = if accent {
        lerp_color(soft_accent, lerp_color(soft_accent, Color32::WHITE, 0.14), hov_t)
    } else {
        lerp_color(ThemePalette::ca(pal.bg_widget, 182), ThemePalette::ca(pal.bg_hover, 232), hov_t)
    };
    let bg = if click_t > 0.02 { lerp_color(bg, Color32::WHITE, click_t * 0.14) } else { bg };
    let stroke = if accent {
        Stroke::NONE
    } else {
        Stroke::new(1.0_f32, lerp_color(ThemePalette::ca(pal.border_dark, 72), ThemePalette::ca(pal.accent_neon, 120), hov_t))
    };
    ui.painter().rect(draw_r, rnd, bg, stroke);

    let accent_fg = if lum > 175.0 { Color32::from_rgb(14, 15, 20) } else { Color32::WHITE };
    let col = if accent {
        accent_fg
    } else {
        lerp_color(c_text_pri(), Color32::WHITE, hov_t)
    };
    let font = if accent { font_bold(11.6) } else { FontId::proportional(11.6) };
    ui.painter().text(draw_r.center(), egui::Align2::CENTER_CENTER, label, font, col);
    resp.clicked()
}

pub fn full_width_btn(ui: &mut egui::Ui, label: &str, height: f32, accent: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let pal = active_palette();
    let draw_r = rect.translate(Vec2::new(0.0, -hov_t * 0.7)).shrink(press_t * 1.4);
    let rnd = Rounding::same(10.0);

    let lum = 0.299 * pal.accent_neon.0 as f32 + 0.587 * pal.accent_neon.1 as f32 + 0.114 * pal.accent_neon.2 as f32;
    let soft_accent = if lum > 228.0 {
        Color32::from_rgb(232, 236, 242)
    } else {
        ThemePalette::ca(pal.accent_neon, 238)
    };
    if accent && hov_t > 0.05 {
        paint_neon_glow(ui.painter(), draw_r, rnd, pal.accent_neon, hov_t * 0.20 * pal.glow_strength.clamp(0.2, 1.2));
    }
    let bg = if accent {
        lerp_color(soft_accent, lerp_color(soft_accent, Color32::WHITE, 0.14), hov_t)
    } else {
        lerp_color(ThemePalette::ca(pal.bg_widget, 205), ThemePalette::ca(pal.bg_hover, 240), hov_t)
    };
    let bg = if click_t > 0.02 { lerp_color(bg, Color32::WHITE, click_t * 0.14) } else { bg };
    let stroke = if accent {
        Stroke::NONE
    } else {
        Stroke::new(1.0_f32, lerp_color(ThemePalette::ca(pal.border_dark, 68), ThemePalette::ca(pal.accent_neon, 125), hov_t))
    };
    ui.painter().rect(draw_r, rnd, bg, stroke);

    let accent_fg = if lum > 175.0 { Color32::from_rgb(14, 15, 20) } else { Color32::WHITE };
    let col = if accent {
        accent_fg
    } else {
        lerp_color(c_text_pri(), Color32::WHITE, hov_t)
    };
    let font = if accent { font_bold(11.8) } else { FontId::proportional(11.8) };
    ui.painter().text(draw_r.center(), egui::Align2::CENTER_CENTER, label, font, col);
    resp.clicked()
}

pub struct RowAction {
    pub play: bool,
    pub play_next: bool,
    pub add_queue: bool,
    pub add_mix: bool,
    pub open_artist: bool,
    pub remove: bool,
}

pub fn list_item_row(ui: &mut egui::Ui, text: &str, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 29.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let sel_t = smoothstep(ui.ctx().animate_bool_with_time(resp.id.with("li_sel"), selected, 0.14));
    let draw_r = rect.shrink(press_t * 0.9);
    let pal = active_palette();

    let idle = lerp_color(Color32::TRANSPARENT, ThemePalette::ca(pal.accent_neon, 26), sel_t);
    let hovered = lerp_color(Color32::from_white_alpha(12), ThemePalette::ca(pal.accent_neon, 40), sel_t);
    let mut bg = lerp_color(idle, hovered, hov_t);
    if click_t > 0.02 {
        bg = lerp_color(bg, ThemePalette::ca(pal.accent_neon, 68), click_t * 0.55);
    }
    if bg.a() > 0 {
        ui.painter().rect_filled(draw_r, Rounding::same(7.0), bg);
    }
    if sel_t > 0.04 {
        let bar_h = (draw_r.height() - 12.0) * sel_t;
        let bar = egui::Rect::from_center_size(
            egui::pos2(draw_r.left() + 3.4, draw_r.center().y),
            Vec2::new(2.8, bar_h.max(3.0)),
        );
        ui.painter().rect_filled(bar, Rounding::same(1.5), ThemePalette::ca(pal.accent_neon, (sel_t * 255.0) as u8));
    }
    let col = lerp_color(lerp_color(c_text_muted(), TOKEN_WHITE, hov_t), Color32::WHITE, sel_t);
    let max_chars = ((draw_r.width() - 22.0) / 6.7).max(12.0) as usize;
    let clipped = truncate_ellipsis(text, max_chars);
    ui.painter().text(
        egui::pos2(draw_r.left() + 11.0, draw_r.center().y),
        egui::Align2::LEFT_CENTER,
        clipped,
        FontId::proportional(12.2),
        col,
    );
    resp.clicked()
}

thread_local! {
    static TRUNC_CACHE: RefCell<HashMap<u64, (String, f32)>> = RefCell::new(HashMap::with_capacity(128));
}

pub fn clear_trunc_cache() {
    TRUNC_CACHE.with(|c| {
        let mut map = c.borrow_mut();
        map.clear();
        map.shrink_to_fit();
    });
}

pub fn truncate_to_width(ui: &egui::Ui, s: &str, font: &FontId, max_w: f32) -> (String, f32) {
    if max_w <= 8.0 || s.is_empty() {
        return (String::new(), 0.0);
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut hasher);
    (font.size * 10.0).round().to_bits().hash(&mut hasher);
    max_w.round().to_bits().hash(&mut hasher);
    font_generation().hash(&mut hasher);
    let key = hasher.finish();

    if let Some(hit) = TRUNC_CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }

    let full_w = ui.fonts(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x);
    let result = if full_w <= max_w {
        (s.to_string(), full_w)
    } else {
        let chars: Vec<char> = s.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        let mut best = String::new();
        let mut best_w = 0.0_f32;
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let mut cand: String = chars[..mid].iter().collect();
            while cand.ends_with(' ') || cand.ends_with('-') || cand.ends_with('—') {
                cand.pop();
            }
            cand.push('…');
            let w = ui.fonts(|f| f.layout_no_wrap(cand.clone(), font.clone(), Color32::WHITE).size().x);
            if w <= max_w {
                best = cand;
                best_w = w;
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        (best, best_w)
    };

    TRUNC_CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() >= 512 {
            map.clear();
        }
        map.insert(key, result.clone());
    });
    result
}

#[allow(dead_code)]
fn draw_row_mini_btn(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    kind: u8,
    tip: &str,
    alpha_mul: f32,
) -> bool {
    let resp = ui.interact(rect, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    show_nl_tooltip(&resp, tip);
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let dr = rect.shrink(press_t * 1.2);
    let pal_m = active_palette();
    let a = alpha_mul.clamp(0.0, 1.0);
    let mut bg = lerp_color(ThemePalette::ca(pal_m.bg_widget, 165), ThemePalette::ca(pal_m.accent_neon, 50), hov_t);
    if click_t > 0.02 {
        bg = lerp_color(bg, Color32::WHITE, click_t * 0.22);
    }
    let brd = lerp_color(ThemePalette::ca(pal_m.border_dark, 120), ThemePalette::ca(pal_m.accent_neon, 150), hov_t);
    ui.painter().rect(dr, Rounding::same(6.0), bg.gamma_multiply(a), Stroke::new(1.0_f32, brd.gamma_multiply(a)));

    let col = lerp_color(c_text_muted(), Color32::WHITE, hov_t).gamma_multiply(a);
    let c = dr.center();
    let p = ui.painter();
    let st = Stroke::new(1.35_f32, col);

    match kind {
        0 => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 4.0, c.y - 3.6),
                    egui::pos2(c.x - 4.0, c.y + 3.6),
                    egui::pos2(c.x + 1.5, c.y),
                ],
                col,
                Stroke::NONE,
            ));
            p.line_segment([egui::pos2(c.x + 3.5, c.y - 3.6), egui::pos2(c.x + 3.5, c.y + 3.6)], st);
        }
        1 => {
            p.line_segment([egui::pos2(c.x - 4.5, c.y - 3.0), egui::pos2(c.x + 3.5, c.y - 3.0)], st);
            p.line_segment([egui::pos2(c.x - 4.5, c.y + 0.5), egui::pos2(c.x + 0.5, c.y + 0.5)], st);
            p.line_segment([egui::pos2(c.x + 2.5, c.y + 0.2), egui::pos2(c.x + 2.5, c.y + 4.8)], st);
            p.line_segment([egui::pos2(c.x + 0.2, c.y + 2.5), egui::pos2(c.x + 4.8, c.y + 2.5)], st);
        }
        2 => {
            p.line_segment([egui::pos2(c.x, c.y - 3.8), egui::pos2(c.x, c.y + 3.8)], st);
            p.line_segment([egui::pos2(c.x - 3.8, c.y), egui::pos2(c.x + 3.8, c.y)], st);
        }
        _ => {
            let rm_st = Stroke::new(1.45_f32, lerp_color(c_text_muted(), Color32::from_rgb(255, 105, 115), hov_t).gamma_multiply(a));
            p.line_segment([egui::pos2(c.x - 3.6, c.y - 3.6), egui::pos2(c.x + 3.6, c.y + 3.6)], rm_st);
            p.line_segment([egui::pos2(c.x + 3.6, c.y - 3.6), egui::pos2(c.x - 3.6, c.y + 3.6)], rm_st);
        }
    }
    resp.clicked()
}

pub fn track_row_with_queue(
    ui: &mut egui::Ui,
    id_salt: usize,
    prov: TrackProvider,
    title: &str,
    artist: &str,
    cover_url: Option<&str>,
    dur_sec: f32,
    is_current: bool,
    wide_mode: bool,
) -> RowAction {
    track_row_with_queue_ex(ui, id_salt, prov, title, artist, cover_url, dur_sec, is_current, wide_mode, false)
}

pub fn track_row_with_queue_ex(
    ui: &mut egui::Ui,
    id_salt: usize,
    prov: TrackProvider,
    title: &str,
    artist: &str,
    cover_url: Option<&str>,
    dur_sec: f32,
    is_current: bool,
    wide_mode: bool,
    removable: bool,
) -> RowAction {
    track_row_impl(ui, id_salt, prov, title, artist, cover_url, dur_sec, is_current, wide_mode, removable, "Удалить из плейлиста", None, false)
}

/// Строка трека в «Мне нравится» с быстрой кнопкой снятия лайка (для YM, YTM и SoundCloud)
pub fn track_row_liked(
    ui: &mut egui::Ui,
    id_salt: usize,
    prov: TrackProvider,
    title: &str,
    artist: &str,
    cover_url: Option<&str>,
    dur_sec: f32,
    is_current: bool,
) -> RowAction {
    track_row_impl(ui, id_salt, prov, title, artist, cover_url, dur_sec, is_current, false, true, "Убрать из «Мне нравится»", None, false)
}

/// Строка трека внутри альбома: номер трека (01, 02...) вместо дублирующейся обложки + Play при наведении / живой эквалайзер
pub fn track_row_album(
    ui: &mut egui::Ui,
    id_salt: usize,
    track_num: usize,
    prov: TrackProvider,
    title: &str,
    artist: &str,
    dur_sec: f32,
    is_current: bool,
    is_playing_audio: bool,
) -> RowAction {
    track_row_impl(ui, id_salt, prov, title, artist, None, dur_sec, is_current, true, false, "Удалить из плейлиста", Some(track_num), is_playing_audio)
}

#[allow(clippy::too_many_arguments)]
fn track_row_impl(
    ui: &mut egui::Ui,
    id_salt: usize,
    prov: TrackProvider,
    title: &str,
    artist: &str,
    cover_url: Option<&str>,
    dur_sec: f32,
    is_current: bool,
    wide_mode: bool,
    removable: bool,
    remove_tip: &str,
    album_track_num: Option<usize>,
    is_playing_audio: bool,
) -> RowAction {
    let row_h = if wide_mode { 52.0 } else { 46.0 };
    let cov_side = if album_track_num.is_some() { 30.0 } else if wide_mode { 38.0 } else { 34.0 };
    let avail_w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, row_h), Sense::hover());

    let ptr = ui.input(|i| i.pointer.hover_pos());
    let row_hovered = ptr.map(|p| rect.contains(p)).unwrap_or(false);
    let hov_t = smoothstep(ui.ctx().animate_bool_with_time(
        ui.id().with(("tr_hov", id_salt)),
        row_hovered,
        0.12,
    ));

    // Без плашки YM/YTM/SC справа — только время (50px) или 3-4 кнопки при наведении
    let btn_area_w = if row_hovered {
        if removable { 114.0 } else { 88.0 }
    } else {
        50.0
    };
    let text_left_pad = 10.0 + cov_side + 10.0;
    let text_max_w = (avail_w - btn_area_w - text_left_pad - 8.0).max(48.0);
    let main_rect = egui::Rect::from_min_size(rect.min, Vec2::new((avail_w - btn_area_w).max(60.0), row_h));

    let title_font = FontId::proportional(if wide_mode { 14.8 } else { 13.8 });
    let artist_font = FontId::proportional(if wide_mode { 12.0 } else { 11.2 });
    let has_prov_dot = prov != TrackProvider::Local;
    let dot_reserve = if has_prov_dot { 14.0 } else { 0.0 };

    // Точное обрезание по пиксельной ширине — название и артист никогда не налезают на время или кнопки
    let (clipped_title, _) = truncate_to_width(ui, title, &title_font, text_max_w);
    let (clipped_artist, artist_w) = truncate_to_width(ui, artist, &artist_font, (text_max_w - dot_reserve).max(32.0));
    let artist_h = artist_font.size * 1.15;

    let text_x = rect.left() + text_left_pad;
    let title_y = rect.center().y - if wide_mode { 8.5 } else { 7.5 };
    let artist_y = rect.center().y + if wide_mode { 9.5 } else { 8.5 };

    let can_click_artist = !artist.trim().is_empty() && prov != TrackProvider::Local;
    let artist_hit = egui::Rect::from_min_size(
        egui::pos2(text_x - 2.0, artist_y - artist_h * 0.5 - 2.0),
        Vec2::new(artist_w + 6.0, artist_h + 4.0),
    );

    let main_resp = ui.interact(main_rect, ui.id().with(("tr_m", id_salt)), Sense::click());
    let artist_resp = if can_click_artist {
        Some(ui.interact(artist_hit, ui.id().with(("tr_art", id_salt)), Sense::click()))
    } else {
        None
    };

    let art_hov = artist_resp.as_ref().map(|r| r.hovered()).unwrap_or(false);
    if main_resp.hovered() || art_hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let art_hov_t = smoothstep(ui.ctx().animate_bool_with_time(
        ui.id().with(("tr_ah", id_salt)),
        art_hov,
        0.12,
    ));
    let press_t = smoothstep(ui.ctx().animate_bool_with_time(
        ui.id().with(("tr_prs", id_salt)),
        main_resp.is_pointer_button_down_on() && !art_hov,
        0.075,
    ));
    let click_t = animate_click_pulse(ui.ctx(), main_resp.id, main_resp.clicked() && !art_hov);
    let draw_r = rect.shrink(press_t * 0.9);
    let pal = active_palette();

    let idle_bg = if is_current {
        ThemePalette::ca(pal.accent_neon, 22)
    } else {
        Color32::TRANSPARENT
    };
    let hover_bg = if is_current {
        ThemePalette::ca(pal.accent_neon, 36)
    } else {
        Color32::from_white_alpha(14)
    };
    let mut bg = lerp_color(idle_bg, hover_bg, hov_t);
    if click_t > 0.02 {
        bg = lerp_color(bg, ThemePalette::ca(pal.accent_neon, 62), click_t * 0.55);
    }
    if bg.a() > 0 {
        ui.painter().rect_filled(draw_r, Rounding::same(9.0), bg);
    }

    if is_current {
        let bar = egui::Rect::from_min_size(
            egui::pos2(draw_r.left() + 2.0, draw_r.top() + 9.0),
            Vec2::new(3.0, row_h - 18.0),
        );
        ui.painter().rect_filled(bar, Rounding::same(1.5), c_neon());
    }

    if wide_mode && !is_current && hov_t < 0.25 {
        let sep_a = ((1.0 - hov_t * 4.0).clamp(0.0, 1.0) * 10.0) as u8;
        if sep_a > 0 {
            ui.painter().line_segment(
                [egui::pos2(draw_r.left() + text_left_pad, draw_r.bottom()), egui::pos2(draw_r.right() - 10.0, draw_r.bottom())],
                Stroke::new(1.0_f32, Color32::from_white_alpha(sep_a)),
            );
        }
    }

    // Левый слот: номер трека (в альбоме) или мини-обложка (в плейлисте / поиске)
    let cov_r = egui::Rect::from_center_size(
        egui::pos2(draw_r.left() + 10.0 + cov_side * 0.5, draw_r.center().y),
        Vec2::splat(cov_side),
    );
    if let Some(num) = album_track_num {
        let c = cov_r.center();
        if hov_t > 0.45 && !art_hov {
            let tri_col = Color32::WHITE.gamma_multiply(((hov_t - 0.35) / 0.65).clamp(0.0, 1.0));
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 4.0, c.y - 5.2),
                    egui::pos2(c.x - 4.0, c.y + 5.2),
                    egui::pos2(c.x + 5.2, c.y),
                ],
                tri_col,
                Stroke::NONE,
            ));
        } else if is_current && is_playing_audio {
            let t = ui.ctx().input(|i| i.time) as f32;
            for (bi, dx) in [-4.5_f32, 0.0, 4.5].iter().enumerate() {
                let h = 4.0 + ((t * 6.5 + bi as f32 * 1.7).sin() * 0.5 + 0.5) * 9.0;
                let br = egui::Rect::from_center_size(egui::pos2(c.x + *dx, c.y + (12.0 - h) * 0.25), Vec2::new(2.4, h));
                ui.painter().rect_filled(br, Rounding::same(1.2), c_neon());
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(45));
        } else {
            let num_col = if is_current {
                c_neon()
            } else {
                c_text_gray().gamma_multiply(1.0 - hov_t * 0.6)
            };
            ui.painter().text(
                c,
                egui::Align2::CENTER_CENTER,
                format!("{:02}", num),
                if is_current { font_bold(12.2) } else { FontId::proportional(12.0) },
                num_col,
            );
        }
    } else {
        let cov_rnd = Rounding::same(6.5);
        if let Some(url) = cover_url {
            let thumb_uri = cover_url_sized(url, 96);
            paint_uri_image(ui, thumb_uri, cov_r, cov_rnd, Color32::WHITE);
        } else {
            ui.painter().rect_filled(cov_r, cov_rnd, c_bg_void());
            ui.painter().circle_stroke(
                cov_r.center(),
                cov_side * 0.24,
                Stroke::new(1.3_f32, if is_current { c_neon() } else { c_text_dark() }),
            );
        }
        let playing_now = is_playing_audio || ui_is_playing();
        if is_current && playing_now {
            ui.painter().rect_filled(cov_r, cov_rnd, Color32::from_black_alpha(132));
            let c = cov_r.center();
            let t = ui.ctx().input(|i| i.time) as f32;
            for (bi, dx) in [-4.5_f32, 0.0, 4.5].iter().enumerate() {
                let h = 4.0 + ((t * 6.5 + bi as f32 * 1.7).sin() * 0.5 + 0.5) * 9.5;
                let br = egui::Rect::from_center_size(egui::pos2(c.x + *dx, c.y + (12.0 - h) * 0.22), Vec2::new(2.4, h));
                ui.painter().rect_filled(br, Rounding::same(1.2), c_neon());
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(45));
        } else if hov_t > 0.06 {
            ui.painter().rect_filled(cov_r, cov_rnd, Color32::from_black_alpha((hov_t * 115.0) as u8));
            let c = cov_r.center();
            let pc = Color32::from_white_alpha((hov_t * 240.0) as u8);
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 3.0, c.y - 4.6),
                    egui::pos2(c.x - 3.0, c.y + 4.6),
                    egui::pos2(c.x + 5.0, c.y),
                ],
                pc,
                Stroke::NONE,
            ));
        }
    }

    let title_col = if is_current {
        Color32::WHITE
    } else {
        lerp_color(c_text_pri(), Color32::WHITE, hov_t)
    };
    let artist_col = lerp_color(
        if is_current { c_text_muted() } else { c_text_gray() },
        Color32::WHITE,
        art_hov_t,
    );

    let draw_text_x = draw_r.left() + text_left_pad;
    ui.painter().text(
        egui::pos2(draw_text_x, title_y),
        egui::Align2::LEFT_CENTER,
        clipped_title,
        title_font,
        title_col,
    );
    ui.painter().text(
        egui::pos2(draw_text_x, artist_y),
        egui::Align2::LEFT_CENTER,
        clipped_artist,
        artist_font,
        artist_col,
    );

    // Аккуратный цветной кружок сервиса сразу после имени артиста (жёлтый YM / оранжевый SC / красный YTM)
    if has_prov_dot && artist_w > 1.0 {
        let (r, g, b) = prov.badge_rgb();
        let dot_center = egui::pos2(draw_text_x + artist_w + 7.5, artist_y + 0.5);
        ui.painter().circle_filled(dot_center, 3.0, Color32::from_rgb(r, g, b));
    }

    if art_hov_t > 0.04 {
        let ul_y = artist_y + artist_h * 0.5 + 0.5;
        ui.painter().line_segment(
            [egui::pos2(draw_text_x, ul_y), egui::pos2(draw_text_x + artist_w, ul_y)],
            Stroke::new(1.0_f32, Color32::from_white_alpha((art_hov_t * 175.0) as u8)),
        );
    }

    let mut play_next = false;
    let mut add_queue = false;
    let mut add_mix = false;
    let mut remove = false;

    if hov_t > 0.05 {
        let shift = if removable { 26.0 } else { 0.0 };
        let slide_x = (1.0 - hov_t) * 6.0;
        let b1 = egui::Rect::from_center_size(egui::pos2(draw_r.right() - 70.0 - shift + slide_x, draw_r.center().y), Vec2::new(22.0, 22.0));
        let b2 = egui::Rect::from_center_size(egui::pos2(draw_r.right() - 44.0 - shift + slide_x, draw_r.center().y), Vec2::new(22.0, 22.0));
        let b3 = egui::Rect::from_center_size(egui::pos2(draw_r.right() - 18.0 - shift + slide_x, draw_r.center().y), Vec2::new(22.0, 22.0));

        play_next = draw_row_mini_btn(ui, b1, ui.id().with(("tr_n", id_salt)), 0, "Включить следующим", hov_t);
        add_queue = draw_row_mini_btn(ui, b2, ui.id().with(("tr_q", id_salt)), 1, "Добавить в очередь", hov_t);
        add_mix = draw_row_mini_btn(ui, b3, ui.id().with(("tr_mx", id_salt)), 2, "Добавить в плейлист", hov_t);
        if removable {
            let b4 = egui::Rect::from_center_size(egui::pos2(draw_r.right() - 18.0 + slide_x, draw_r.center().y), Vec2::new(22.0, 22.0));
            remove = draw_row_mini_btn(ui, b4, ui.id().with(("tr_rm", id_salt)), 3, remove_tip, hov_t);
        }
    }
    if hov_t < 0.92 {
        paint_tabular_time(
            ui.painter(),
            egui::pos2(draw_r.right() - 8.0, draw_r.center().y),
            egui::Align2::RIGHT_CENTER,
            &format_time(dur_sec),
            FontId::proportional(11.0),
            c_text_gray().gamma_multiply(1.0 - hov_t),
        );
    }

    let open_artist = artist_resp.as_ref().map(|r| r.clicked()).unwrap_or(false);
    if main_resp.secondary_clicked() {
        play_next = true;
    }
    RowAction {
        play: main_resp.clicked() && !open_artist,
        play_next,
        add_queue,
        add_mix,
        open_artist,
        remove,
    }
}

pub fn small_text_btn(ui: &mut egui::Ui, label: &str) -> bool {
    let font = FontId::proportional(11.0);
    let text_w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x);
    let w = (text_w + 14.0).max(24.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 21.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let dr = rect.shrink(press_t * 0.9);
    let bg_a = ((hov_t * 18.0 + click_t * 28.0).min(52.0)) as u8;
    if bg_a > 0 {
        ui.painter().rect_filled(dr, Rounding::same(6.0), Color32::from_white_alpha(bg_a));
    }
    let col = lerp_color(lerp_color(c_text_gray(), Color32::WHITE, hov_t), c_neon(), click_t * 0.5);
    ui.painter().text(dr.center(), egui::Align2::CENTER_CENTER, label, font, col);
    resp.clicked()
}

pub fn dark_text_input(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &mut String,
    hint: &str,
    password: bool,
    _use_token_white: bool,
) -> egui::Response {
    let pal = active_palette();
    egui::Frame::none()
        .fill(ThemePalette::ca(pal.bg_void, 215))
        .stroke(hairline_stroke(18))
        .rounding(Rounding::same(9.0))
        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
        .show(ui, |ui| {
            let inner_w = (width - 24.0).max(40.0);
            let r = ui.add_sized(
                [inner_w, height],
                egui::TextEdit::singleline(text)
                    .frame(false)
                    .password(password)
                    .text_color(TOKEN_WHITE)
                    .hint_text(RichText::new(hint).color(c_text_gray())),
            );
            let foc_t = smoothstep(ui.ctx().animate_bool_with_time(
                r.id.with("inp_foc"),
                r.has_focus(),
                0.15,
            ));
            let hov_t = smoothstep(ui.ctx().animate_bool_with_time(
                r.id.with("inp_hov"),
                r.hovered(),
                0.14,
            ));
            let outer = r.rect.expand2(Vec2::new(12.0, 6.0));
            if foc_t > 0.02 || hov_t > 0.02 {
                let brd = lerp_color(
                    ThemePalette::ca(pal.border_dark, (hov_t * 195.0) as u8),
                    ThemePalette::ca(pal.accent_neon, (foc_t * 210.0) as u8),
                    foc_t,
                );
                ui.painter().rect_stroke(outer, Rounding::same(9.0), Stroke::new(1.2_f32, brd));
            }
            r
        })
        .inner
}

pub fn artist_chip_card(ui: &mut egui::Ui, name: &str) -> bool {
    let w = (name.chars().count() as f32 * 7.6 + 56.0).clamp(136.0, 238.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let draw_r = rect.translate(Vec2::new(0.0, -hov_t * 1.4)).shrink(press_t * 1.4);
    let pal = active_palette();

    let bg = lerp_color(lerp_color(c_bg_card(), c_bg_hover(), hov_t), ThemePalette::ca(pal.accent_neon, 65), click_t * 0.45);
    let brd = lerp_color(ThemePalette::ca(pal.border_dark, 95), ThemePalette::ca(pal.accent_neon, 150), hov_t);
    ui.painter().rect(draw_r, Rounding::same(20.0), bg, Stroke::new(1.0_f32, brd));

    let badge_c = egui::pos2(draw_r.left() + 20.0, draw_r.center().y);
    let av_bg = lerp_color(ThemePalette::ca(pal.accent_neon, 42), ThemePalette::ca(pal.accent_neon, 195), hov_t);
    ui.painter().circle_filled(badge_c, 12.0, av_bg);
    let init = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('#')
        .to_uppercase()
        .to_string();
    let lum = 0.299 * pal.accent_neon.0 as f32 + 0.587 * pal.accent_neon.1 as f32 + 0.114 * pal.accent_neon.2 as f32;
    let init_col = if hov_t > 0.5 && lum > 175.0 {
        Color32::from_rgb(16, 18, 24)
    } else {
        Color32::WHITE
    };
    ui.painter().text(badge_c, egui::Align2::CENTER_CENTER, init, font_bold(11.6), init_col);

    let clipped = truncate_ellipsis(name, 22);
    ui.painter().text(
        egui::pos2(draw_r.left() + 39.0, draw_r.center().y),
        egui::Align2::LEFT_CENTER,
        clipped,
        if hov_t > 0.3 { font_bold(12.6) } else { FontId::proportional(12.6) },
        lerp_color(c_text_pri(), Color32::WHITE, hov_t),
    );
    resp.clicked()
}

#[allow(dead_code)]
pub fn format_time(sec: f32) -> String {
    let total = sec.max(0.0) as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

pub fn wave_filter_chip(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let w = (label.chars().count() as f32 * 6.8 + 22.0).max(58.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let sel_t = smoothstep(ui.ctx().animate_bool_with_time(resp.id.with("wf_sel"), selected, 0.14));
    let pal = active_palette();
    let draw_r = rect.translate(Vec2::new(0.0, -hov_t * 0.8)).shrink(press_t * 1.1);
    let rnd = Rounding::same(9.0);

    let idle_col = lerp_color(ThemePalette::c(pal.bg_widget), ThemePalette::c(pal.bg_hover), hov_t * 0.85);
    let sel_col = lerp_color(ThemePalette::c(pal.bg_card), ThemePalette::c(pal.accent_neon), 0.24 + hov_t * 0.08);
    let mut bg = lerp_color(idle_col, sel_col, sel_t);
    if click_t > 0.02 {
        bg = lerp_color(bg, Color32::WHITE, click_t * 0.14);
    }
    let brd = lerp_color(
        lerp_color(ThemePalette::c(pal.bg_widget), ThemePalette::c(pal.border_dark), 0.6 + hov_t * 0.4),
        lerp_color(ThemePalette::c(pal.bg_card), ThemePalette::c(pal.accent_neon), 0.72),
        sel_t,
    );
    ui.painter().rect_filled(draw_r, rnd, bg);
    ui.painter().rect_stroke(draw_r, rnd, Stroke::new(1.0_f32, brd));

    let col = lerp_color(
        lerp_color(c_text_muted(), Color32::WHITE, hov_t),
        Color32::WHITE,
        sel_t,
    );
    ui.painter().text(
        draw_r.center(),
        egui::Align2::CENTER_CENTER,
        label,
        if sel_t > 0.5 { font_bold(11.3) } else { FontId::proportional(11.3) },
        col,
    );
    resp.clicked()
}

pub fn media_cover_card(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    subtitle: &str,
    badge: Option<&str>,
    cover_url: Option<&str>,
    card_w: f32,
    action_icon: Option<(&str, bool)>,
) -> (bool, bool) {
    let img_side = card_w - 16.0;
    let card_h = img_side + 74.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
    if !ui.is_rect_visible(rect.expand(40.0)) {
        return (false, false);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let pal = active_palette();

    let draw_r = rect.translate(Vec2::new(0.0, -hov_t * 3.2)).shrink(press_t * 1.8);
    let card_rnd = Rounding::same(13.0);

    paint_soft_shadow(ui.painter(), draw_r, card_rnd, 0.30 + hov_t * 0.52);
    let bg = lerp_color(lerp_color(c_bg_card(), c_bg_hover(), hov_t), ThemePalette::ca(pal.accent_neon, 55), click_t * 0.4);
    let card_brd = lerp_color(ThemePalette::ca(pal.border_dark, 52), ThemePalette::ca(pal.accent_neon, 128), hov_t);
    ui.painter().rect(draw_r, card_rnd, bg, Stroke::new(1.0_f32, card_brd));

    let img_rect = egui::Rect::from_min_size(draw_r.min + Vec2::splat(8.0), Vec2::splat(img_side));
    let img_rnd = Rounding::same(8.0);
    if let Some(url) = cover_url {
        let card_uri = cover_url_sized(url, 200);
        paint_uri_image(ui, card_uri, img_rect, img_rnd, Color32::WHITE);
        ui.painter().rect_stroke(img_rect, img_rnd, Stroke::new(1.0_f32, Color32::from_white_alpha((16.0 + hov_t * 18.0) as u8)));
    } else {
        ui.painter().rect_filled(img_rect, img_rnd, c_bg_void());
        ui.painter().circle_stroke(
            img_rect.center(),
            img_side * 0.24,
            Stroke::new(1.5_f32, lerp_color(c_deep(), c_neon(), hov_t)),
        );
    }

    if let Some(tag) = badge {
        let bw = (tag.chars().count() as f32 * 6.2 + 12.0).max(28.0);
        let br = egui::Rect::from_min_size(egui::pos2(img_rect.right() - bw - 6.0, img_rect.top() + 6.0), Vec2::new(bw, 17.0));
        ui.painter().rect_filled(br, Rounding::same(6.0), Color32::from_black_alpha(168));
        ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, tag, FontId::proportional(9.6), Color32::from_white_alpha(232));
    }

    // Всплывающая кнопка ▶ в правом нижнем углу обложки при наведении
    if hov_t > 0.03 {
        let slide_y = (1.0 - hov_t) * 7.0;
        let p_rad = 15.0 * (0.86 + hov_t * 0.14);
        let p_c = egui::pos2(img_rect.right() - 21.0, img_rect.bottom() - 21.0 + slide_y);
        ui.painter().circle_filled(egui::pos2(p_c.x, p_c.y + 2.5), p_rad, Color32::from_black_alpha((hov_t * 115.0) as u8));
        ui.painter().circle_filled(p_c, p_rad, ThemePalette::ca(pal.accent_neon, (hov_t * 240.0) as u8));
        let lum = 0.299 * pal.accent_neon.0 as f32 + 0.587 * pal.accent_neon.1 as f32 + 0.114 * pal.accent_neon.2 as f32;
        let tri_col = if lum > 175.0 {
            Color32::from_rgba_unmultiplied(12, 14, 18, (hov_t * 255.0) as u8)
        } else {
            Color32::from_white_alpha((hov_t * 255.0) as u8)
        };
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(p_c.x - 3.6, p_c.y - 5.4),
                egui::pos2(p_c.x - 3.6, p_c.y + 5.4),
                egui::pos2(p_c.x + 6.0, p_c.y),
            ],
            tri_col,
            Stroke::NONE,
        ));
    }

    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = img_side;
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = false;
    job.append(
        title,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(12.2),
            color: lerp_color(c_text_pri(), Color32::WHITE, hov_t),
            ..Default::default()
        },
    );
    let galley = ui.fonts(|f| f.layout_job(job));
    let title_pos = egui::pos2(img_rect.left(), img_rect.bottom() + 8.0);
    let sub_y = title_pos.y + galley.rect.height() + 4.0;
    ui.painter().galley(title_pos, galley, Color32::WHITE);

    let max_sub = if action_icon.is_some() { 18 } else { 22 };
    let sub_short = truncate_ellipsis(subtitle, max_sub);
    ui.painter().text(egui::pos2(img_rect.left(), sub_y), egui::Align2::LEFT_TOP, sub_short, FontId::proportional(10.6), c_text_gray());

    let mut act_clicked = false;
    if let Some((icon_txt, active)) = action_icon {
        let br = egui::Rect::from_min_size(egui::pos2(draw_r.right() - 26.0, draw_r.bottom() - 24.0), Vec2::splat(20.0));
        let b_resp = ui.interact(br, ui.id().with((id_salt, "act")), Sense::click());
        if b_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let (bh_t, bp_t, _) = animate_btn_feel(ui.ctx(), &b_resp, true);
        let c = br.shrink(bp_t * 1.0).center();
        let col = if active {
            lerp_color(c_neon(), Color32::WHITE, bh_t * 0.2)
        } else {
            lerp_color(c_text_gray(), Color32::WHITE, bh_t)
        };
        if bh_t > 0.04 {
            ui.painter().circle_filled(c, 10.5, Color32::from_white_alpha((bh_t * 28.0) as u8));
        }
        if icon_txt == "•••" {
            for dx in [-4.2_f32, 0.0, 4.2] {
                ui.painter().circle_filled(egui::pos2(c.x + dx, c.y), 1.45, col);
            }
        } else if icon_txt == "✕" {
            let st = Stroke::new(1.5_f32, col);
            ui.painter().line_segment([egui::pos2(c.x - 3.6, c.y - 3.6), egui::pos2(c.x + 3.6, c.y + 3.6)], st);
            ui.painter().line_segment([egui::pos2(c.x + 3.6, c.y - 3.6), egui::pos2(c.x - 3.6, c.y + 3.6)], st);
        } else {
            ui.painter().circle_filled(egui::pos2(c.x - 2.4, c.y - 1.5), 2.7, col);
            ui.painter().circle_filled(egui::pos2(c.x + 2.4, c.y - 1.5), 2.7, col);
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 5.0, c.y - 0.3),
                    egui::pos2(c.x + 5.0, c.y - 0.3),
                    egui::pos2(c.x, c.y + 5.2),
                ],
                col,
                Stroke::NONE,
            ));
        }
        act_clicked = b_resp.clicked();
    }
    if resp.secondary_clicked() {
        act_clicked = true;
    }

    let _ = pal;
    (resp.clicked() && !act_clicked, act_clicked)
}


/// 10-полосный графический эквалайзер (-12..+12 дБ) с плавной кривой АЧХ.
/// Поддерживает перетаскивание вдоль всех полос сразу и двойной клик для сброса полосы в 0 дБ.
pub fn draw_eq_widget(ui: &mut egui::Ui, bands: &mut [f32; 10], enabled: bool) -> bool {
    const LABELS: [&str; 10] = ["32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
    let avail_w = ui.available_width().max(220.0);
    let total_h = 166.0;
    let (card_r, _) = ui.allocate_exact_size(Vec2::new(avail_w, total_h), Sense::hover());
    let pal = active_palette();

    ui.painter().rect(
        card_r,
        Rounding::same(12.0),
        ThemePalette::ca(pal.bg_void, 215),
        hairline_stroke(16),
    );

    let pad_left = 28.0;
    let pad_right = 10.0;
    let top_y = card_r.top() + 18.0;
    let bot_y = card_r.bottom() - 26.0;
    let mid_y = (top_y + bot_y) * 0.5;
    let track_h = (bot_y - top_y).max(32.0);
    let plot_left = card_r.left() + pad_left;
    let plot_right = card_r.right() - pad_right;
    let plot_w = (plot_right - plot_left).max(100.0);
    let col_w = plot_w / 10.0;

    let plot_rect = egui::Rect::from_min_max(
        egui::pos2(plot_left, top_y - 8.0),
        egui::pos2(plot_right, bot_y + 8.0),
    );
    let resp = ui.interact(plot_rect, ui.id().with("eq_curve_plot"), Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let x_to_band = |x: f32| -> usize {
        (((x - plot_left) / col_w).floor() as isize).clamp(0, 9) as usize
    };
    let y_to_db = |y: f32| -> f32 {
        let norm = 1.0 - ((y - top_y) / track_h).clamp(0.0, 1.0);
        (((norm * 24.0 - 12.0) * 2.0).round() * 0.5).clamp(-12.0, 12.0)
    };
    let db_to_y = |db: f32| -> f32 {
        let norm = (db.clamp(-12.0, 12.0) + 12.0) / 24.0;
        bot_y - norm * track_h
    };

    let last_drag_id = ui.id().with("eq_last_drag_pt");
    let mut changed = false;

    if resp.double_clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let idx = x_to_band(p.x);
            if bands[idx].abs() > 0.01 {
                bands[idx] = 0.0;
                changed = true;
            }
        }
        ui.ctx().data_mut(|d| d.remove::<(usize, f32)>(last_drag_id));
    } else if resp.clicked() || resp.dragged() {
        if let Some(p) = resp.interact_pointer_pos() {
            let idx = x_to_band(p.x);
            let db = y_to_db(p.y);
            if resp.dragged() {
                if let Some((prev_i, prev_db)) = ui.ctx().data(|d| d.get_temp::<(usize, f32)>(last_drag_id)) {
                    if prev_i != idx {
                        let (lo, hi) = if prev_i < idx { (prev_i, idx) } else { (idx, prev_i) };
                        let span = (hi - lo) as f32;
                        for k in lo..=hi {
                            let t = if prev_i < idx {
                                (k - prev_i) as f32 / span
                            } else {
                                (prev_i - k) as f32 / span
                            };
                            let interp = ((prev_db + (db - prev_db) * t) * 2.0).round() * 0.5;
                            if (bands[k] - interp).abs() > 0.01 {
                                bands[k] = interp.clamp(-12.0, 12.0);
                                changed = true;
                            }
                        }
                    }
                }
            }
            if (bands[idx] - db).abs() > 0.01 {
                bands[idx] = db;
                changed = true;
            }
            ui.ctx().data_mut(|d| d.insert_temp(last_drag_id, (idx, db)));
        }
    } else {
        ui.ctx().data_mut(|d| d.remove::<(usize, f32)>(last_drag_id));
    }

    let hover_band = resp
        .interact_pointer_pos()
        .or_else(|| resp.hover_pos())
        .filter(|p| plot_rect.contains(*p))
        .map(|p| x_to_band(p.x));

    // Сетка уровней (+12, +6, 0, -6, -12 дБ)
    for &(db, alpha, lbl) in &[
        (12.0_f32, 14u8, Some("+12")),
        (6.0, 8, None),
        (0.0, 30, Some("0")),
        (-6.0, 8, None),
        (-12.0, 14, Some("-12")),
    ] {
        let gy = db_to_y(db);
        ui.painter().hline(
            plot_left..=plot_right,
            gy,
            Stroke::new(1.0_f32, Color32::from_white_alpha(alpha)),
        );
        if let Some(txt) = lbl {
            ui.painter().text(
                egui::pos2(plot_left - 5.0, gy),
                egui::Align2::RIGHT_CENTER,
                txt,
                FontId::proportional(8.8),
                c_text_dark(),
            );
        }
    }

    // Координаты 10 узлов кривой
    let mut pts = [egui::Pos2::ZERO; 10];
    for i in 0..10 {
        let cx = plot_left + col_w * (i as f32 + 0.5);
        pts[i] = egui::pos2(cx, db_to_y(bands[i]));
    }

    // Вертикальные направляющие + подсветка наведённой колонки
    for i in 0..10 {
        let cx = pts[i].x;
        let is_hov = hover_band == Some(i);
        if is_hov {
            let col_r = egui::Rect::from_min_max(
                egui::pos2(cx - col_w * 0.44, top_y - 4.0),
                egui::pos2(cx + col_w * 0.44, bot_y + 4.0),
            );
            ui.painter().rect_filled(col_r, Rounding::same(6.0), Color32::from_white_alpha(9));
        }
        ui.painter().vline(
            cx,
            top_y..=bot_y,
            Stroke::new(1.0_f32, Color32::from_white_alpha(if is_hov { 24 } else { 11 })),
        );
    }

    // Сглаженная кривая АЧХ (Catmull-Rom)
    let mut curve: Vec<egui::Pos2> = Vec::with_capacity(9 * 6 + 1);
    for seg in 0..9usize {
        let p0 = pts[seg.saturating_sub(1)];
        let p1 = pts[seg];
        let p2 = pts[seg + 1];
        let p3 = pts[(seg + 2).min(9)];
        let steps = 6usize;
        for st in 0..steps {
            let t = st as f32 / steps as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let x = p1.x + (p2.x - p1.x) * t;
            let y_raw = 0.5
                * ((2.0 * p1.y)
                    + (-p0.y + p2.y) * t
                    + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
                    + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
            curve.push(egui::pos2(x, y_raw.clamp(top_y, bot_y)));
        }
    }
    curve.push(pts[9]);

    // Полупрозрачная заливка между кривой и нулевой линией
    let fill_rgb = if enabled { pal.accent_neon } else { pal.text_dark_gray };
    let top_col = ThemePalette::ca(fill_rgb, if enabled { 56 } else { 22 });
    let mid_col = ThemePalette::ca(fill_rgb, 0);
    let mut area_mesh = egui::Mesh::default();
    for i in 0..(curve.len() - 1) {
        let a = curve[i];
        let b = curve[i + 1];
        let base_v = area_mesh.vertices.len() as u32;
        area_mesh.vertices.push(egui::epaint::Vertex { pos: a, uv: egui::epaint::WHITE_UV, color: top_col });
        area_mesh.vertices.push(egui::epaint::Vertex { pos: b, uv: egui::epaint::WHITE_UV, color: top_col });
        area_mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(b.x, mid_y), uv: egui::epaint::WHITE_UV, color: mid_col });
        area_mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(a.x, mid_y), uv: egui::epaint::WHITE_UV, color: mid_col });
        area_mesh.add_triangle(base_v, base_v + 1, base_v + 2);
        area_mesh.add_triangle(base_v, base_v + 2, base_v + 3);
    }
    ui.painter().add(egui::Shape::mesh(area_mesh));

    // Свечение и основная линия кривой
    if enabled {
        ui.painter().add(egui::Shape::line(
            curve.clone(),
            Stroke::new(4.5_f32, ThemePalette::ca(pal.accent_neon, 42)),
        ));
    }
    let line_col = if enabled { c_neon() } else { c_text_dark() };
    ui.painter().add(egui::Shape::line(curve, Stroke::new(2.0_f32, line_col)));

    // Узловые точки и подписи частот
    for i in 0..10 {
        let pt = pts[i];
        let is_hov = hover_band == Some(i);
        let r = if is_hov { 4.8 } else { 3.3 };
        if enabled && is_hov {
            ui.painter().circle_filled(pt, r + 3.2, ThemePalette::ca(pal.accent_neon, 75));
        }
        ui.painter().circle_filled(
            pt,
            r,
            if enabled {
                if is_hov { Color32::WHITE } else { c_bright() }
            } else {
                c_text_gray()
            },
        );
        if enabled {
            ui.painter().circle_stroke(pt, r, Stroke::new(1.2_f32, c_neon()));
        }

        ui.painter().text(
            egui::pos2(pt.x, card_r.bottom() - 11.0),
            egui::Align2::CENTER_CENTER,
            LABELS[i],
            FontId::proportional(9.2),
            if is_hov { Color32::WHITE } else { c_text_gray() },
        );
    }

    // Мгновенный бейдж с точным значением дБ у наведённой полосы
    if let Some(hi) = hover_band {
        let val = bands[hi];
        let sign = if val > 0.05 { "+" } else { "" };
        let txt = format!("{} Гц · {}{:.1} дБ", LABELS[hi], sign, val);
        ui.painter().text(
            egui::pos2(card_r.right() - 10.0, card_r.top() + 8.5),
            egui::Align2::RIGHT_CENTER,
            txt,
            FontId::proportional(9.6),
            if enabled { c_neon() } else { c_text_muted() },
        );
    }

    changed
}

pub fn section_link_header(ui: &mut egui::Ui, title: &str, count: usize) -> bool {
    let font = font_bold(16.0);
    let cnt_font = FontId::proportional(13.5);
    let title_w = ui.fonts(|f| f.layout_no_wrap(title.to_string(), font.clone(), Color32::WHITE).size().x);
    let cnt_str = if count > 0 { Some(count.to_string()) } else { None };
    let cnt_w = cnt_str
        .as_ref()
        .map(|s| ui.fonts(|f| f.layout_no_wrap(s.clone(), cnt_font.clone(), Color32::WHITE).size().x) + 8.0)
        .unwrap_or(0.0);
    let total_w = title_w + cnt_w + 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, 26.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, true);
    let col = lerp_color(Color32::from_white_alpha(235), Color32::WHITE, (hov_t + click_t).min(1.0));
    let p = ui.painter();
    let base_y = rect.center().y + press_t * 0.6;
    p.text(egui::pos2(rect.left(), base_y), egui::Align2::LEFT_CENTER, title, font, col);
    if let Some(cs) = cnt_str {
        let cnt_col = lerp_color(c_text_gray(), c_text_muted(), hov_t);
        p.text(egui::pos2(rect.left() + title_w + 8.0, base_y + 0.5), egui::Align2::LEFT_CENTER, cs, cnt_font, cnt_col);
    }
    let chev_x = rect.left() + title_w + cnt_w + 10.0 + hov_t * 3.5 - press_t * 1.0;
    let chev_col = lerp_color(c_text_muted(), c_neon(), (hov_t + click_t).min(1.0));
    let st = Stroke::new(1.8_f32, chev_col);
    p.line_segment([egui::pos2(chev_x - 3.0, base_y - 4.5), egui::pos2(chev_x + 2.2, base_y)], st);
    p.line_segment([egui::pos2(chev_x + 2.2, base_y), egui::pos2(chev_x - 3.0, base_y + 4.5)], st);
    resp.clicked()
}

#[allow(dead_code)]
pub fn popup_menu_item_ex(
    ui: &mut egui::Ui,
    icon_kind: u8,
    label: &str,
    right_hint: Option<&str>,
    has_submenu: bool,
    danger: bool,
    active: bool,
    alpha_mul: f32,
) -> egui::Response {
    let a = alpha_mul.clamp(0.0, 1.0);
    let w = ui.available_width().max(168.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
    if resp.hovered() && a > 0.3 {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (hov_t, press_t, click_t) = animate_btn_feel(ui.ctx(), &resp, a > 0.3);
    let act_t = smoothstep(ui.ctx().animate_bool_with_time(resp.id.with("pm_act"), active, 0.14));
    let draw_r = rect.shrink(press_t * 1.0);
    let pal = active_palette();

    let mut bg = if danger {
        Color32::from_rgba_unmultiplied(235, 70, 80, (hov_t * 42.0) as u8)
    } else {
        let base_hov = Color32::from_white_alpha((hov_t * 20.0) as u8);
        let act_bg = ThemePalette::ca(pal.accent_neon, (30.0 + hov_t * 24.0) as u8);
        lerp_color(base_hov, act_bg, act_t)
    };
    if click_t > 0.02 {
        bg = lerp_color(bg, Color32::WHITE, click_t * 0.20);
    }
    if bg.a() > 0 {
        ui.painter().rect_filled(draw_r, Rounding::same(8.0), bg.gamma_multiply(a));
    }

    let base_fg = if danger {
        lerp_color(Color32::from_rgb(245, 110, 118), Color32::from_rgb(255, 148, 154), hov_t)
    } else {
        lerp_color(lerp_color(c_text_pri(), Color32::WHITE, hov_t), c_neon(), act_t)
    }
    .gamma_multiply(a);
    let icon_col = if danger {
        base_fg
    } else {
        lerp_color(lerp_color(c_text_muted(), Color32::WHITE, hov_t), c_neon(), act_t).gamma_multiply(a)
    };

    let p = ui.painter();
    let ic = egui::pos2(draw_r.left() + 17.0, draw_r.center().y);
    let st = Stroke::new(1.45_f32, icon_col);
    match icon_kind {
        0 => {
            for (dx, h) in [(-4.2_f32, 3.0_f32), (-1.4, 5.8), (1.4, 4.2), (4.2, 6.2)] {
                p.line_segment([egui::pos2(ic.x + dx, ic.y - h), egui::pos2(ic.x + dx, ic.y + h)], st);
            }
        }
        1 => {
            p.rect_stroke(egui::Rect::from_center_size(ic, Vec2::new(10.0, 6.8)), Rounding::same(2.6), st);
            p.line_segment([egui::pos2(ic.x + 2.4, ic.y - 5.2), egui::pos2(ic.x + 5.2, ic.y - 3.4)], st);
        }
        2 => {
            p.line_segment([egui::pos2(ic.x - 5.0, ic.y - 3.4), egui::pos2(ic.x + 5.0, ic.y + 3.4)], st);
            p.line_segment([egui::pos2(ic.x - 5.0, ic.y + 3.4), egui::pos2(ic.x + 5.0, ic.y - 3.4)], st);
        }
        3 => {
            for dy in [-3.8_f32, 0.0, 3.8] {
                p.line_segment([egui::pos2(ic.x - 5.0, ic.y + dy), egui::pos2(ic.x + 5.0, ic.y + dy)], st);
            }
        }
        4 => {
            p.line_segment([egui::pos2(ic.x - 5.0, ic.y - 3.0), egui::pos2(ic.x + 5.0, ic.y - 3.0)], st);
            p.circle_filled(egui::pos2(ic.x - 1.5, ic.y - 3.0), 2.1, icon_col);
            p.line_segment([egui::pos2(ic.x - 5.0, ic.y + 3.0), egui::pos2(ic.x + 5.0, ic.y + 3.0)], st);
            p.circle_filled(egui::pos2(ic.x + 2.0, ic.y + 3.0), 2.1, icon_col);
        }
        5 => {
            p.line_segment([egui::pos2(ic.x - 4.6, ic.y), egui::pos2(ic.x + 4.6, ic.y)], st);
            p.line_segment([egui::pos2(ic.x, ic.y - 4.6), egui::pos2(ic.x, ic.y + 4.6)], st);
        }
        6 => {
            p.line_segment([egui::pos2(ic.x, ic.y - 4.8), egui::pos2(ic.x, ic.y + 2.2)], st);
            p.line_segment([egui::pos2(ic.x - 3.2, ic.y - 0.8), egui::pos2(ic.x, ic.y + 2.4)], st);
            p.line_segment([egui::pos2(ic.x + 3.2, ic.y - 0.8), egui::pos2(ic.x, ic.y + 2.4)], st);
            p.line_segment([egui::pos2(ic.x - 4.5, ic.y + 4.8), egui::pos2(ic.x + 4.5, ic.y + 4.8)], st);
        }
        7 => {
            p.circle_stroke(ic, 5.2, st);
            p.circle_filled(ic, 1.5, icon_col);
        }
        8 => {
            p.circle_stroke(egui::pos2(ic.x, ic.y - 2.4), 2.6, st);
            p.line_segment([egui::pos2(ic.x - 4.4, ic.y + 4.8), egui::pos2(ic.x + 4.4, ic.y + 4.8)], st);
            p.line_segment([egui::pos2(ic.x - 4.4, ic.y + 4.8), egui::pos2(ic.x - 2.4, ic.y + 1.8)], st);
            p.line_segment([egui::pos2(ic.x + 4.4, ic.y + 4.8), egui::pos2(ic.x + 2.4, ic.y + 1.8)], st);
        }
        9 => {
            p.line_segment([egui::pos2(ic.x - 4.2, ic.y + 4.2), egui::pos2(ic.x + 3.8, ic.y - 3.8)], st);
            p.line_segment([egui::pos2(ic.x - 4.8, ic.y + 4.8), egui::pos2(ic.x - 2.2, ic.y + 4.2)], st);
        }
        10 => {
            p.line_segment([egui::pos2(ic.x - 3.8, ic.y - 3.8), egui::pos2(ic.x + 3.8, ic.y + 3.8)], st);
            p.line_segment([egui::pos2(ic.x + 3.8, ic.y - 3.8), egui::pos2(ic.x - 3.8, ic.y + 3.8)], st);
        }
        11 => {
            p.circle_filled(egui::pos2(ic.x - 2.0, ic.y - 1.2), 2.3, icon_col);
            p.circle_filled(egui::pos2(ic.x + 2.0, ic.y - 1.2), 2.3, icon_col);
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(ic.x - 4.2, ic.y - 0.2),
                    egui::pos2(ic.x + 4.2, ic.y - 0.2),
                    egui::pos2(ic.x, ic.y + 4.4),
                ],
                icon_col,
                Stroke::NONE,
            ));
        }
        13 => {
            // Иконка изображения (сменить обложку)
            p.rect_stroke(egui::Rect::from_center_size(ic, Vec2::new(10.8, 9.2)), Rounding::same(2.0), st);
            p.circle_filled(egui::pos2(ic.x - 2.2, ic.y - 1.8), 1.2, icon_col);
            p.line_segment([egui::pos2(ic.x - 4.4, ic.y + 3.2), egui::pos2(ic.x - 0.8, ic.y + 0.2)], st);
            p.line_segment([egui::pos2(ic.x - 0.8, ic.y + 0.2), egui::pos2(ic.x + 1.4, ic.y + 2.0)], st);
            p.line_segment([egui::pos2(ic.x + 1.4, ic.y + 2.0), egui::pos2(ic.x + 4.4, ic.y - 0.6)], st);
        }
        14 => {
            // Перечёркнутое сердце («Не нравится»)
            p.circle_stroke(egui::pos2(ic.x - 2.2, ic.y - 1.4), 2.3, st);
            p.circle_stroke(egui::pos2(ic.x + 2.2, ic.y - 1.4), 2.3, st);
            p.line_segment([egui::pos2(ic.x - 4.2, ic.y - 0.1), egui::pos2(ic.x, ic.y + 4.6)], st);
            p.line_segment([egui::pos2(ic.x + 4.2, ic.y - 0.1), egui::pos2(ic.x, ic.y + 4.6)], st);
            p.line_segment([egui::pos2(ic.x - 5.2, ic.y - 4.8), egui::pos2(ic.x + 5.2, ic.y + 4.8)], Stroke::new(1.55_f32, icon_col));
        }
        15 => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * (std::f32::consts::PI / 5.0);
                let r = if i % 2 == 0 { 5.4 } else { 2.4 };
                pts.push(egui::pos2(ic.x + ang.cos() * r, ic.y + ang.sin() * r));
            }
            p.add(egui::Shape::closed_line(pts, st));
        }
        16 => {
            // Щит Anti-Censor
            let pts = vec![
                egui::pos2(ic.x, ic.y - 5.4),
                egui::pos2(ic.x + 4.8, ic.y - 3.4),
                egui::pos2(ic.x + 4.2, ic.y + 1.4),
                egui::pos2(ic.x, ic.y + 5.4),
                egui::pos2(ic.x - 4.2, ic.y + 1.4),
                egui::pos2(ic.x - 4.8, ic.y - 3.4),
            ];
            p.add(egui::Shape::closed_line(pts, st));
            p.line_segment([egui::pos2(ic.x - 2.0, ic.y + 0.2), egui::pos2(ic.x - 0.3, ic.y + 2.0)], st);
            p.line_segment([egui::pos2(ic.x - 0.3, ic.y + 2.0), egui::pos2(ic.x + 2.4, ic.y - 1.6)], st);
        }
        _ => {
            p.circle_filled(ic, 2.2, icon_col);
        }
    }

    let right_pad = if has_submenu { 22.0 } else if right_hint.is_some() { 58.0 } else { 10.0 };
    let max_ch = ((draw_r.width() - 34.0 - right_pad) / 6.3).max(10.0) as usize;
    p.text(
        egui::pos2(draw_r.left() + 34.0, draw_r.center().y),
        egui::Align2::LEFT_CENTER,
        truncate_ellipsis(label, max_ch),
        FontId::proportional(12.2),
        base_fg,
    );

    if let Some(hint) = right_hint {
        let rx = if has_submenu { draw_r.right() - 22.0 } else { draw_r.right() - 10.0 };
        p.text(
            egui::pos2(rx, draw_r.center().y),
            egui::Align2::RIGHT_CENTER,
            hint,
            FontId::proportional(10.8),
            lerp_color(c_text_gray(), c_neon(), act_t).gamma_multiply(a),
        );
    }

    if has_submenu {
        let cx = draw_r.right() - 12.0 + hov_t * 1.5;
        let cy = draw_r.center().y;
        let cst = Stroke::new(1.4_f32, lerp_color(lerp_color(c_text_gray(), Color32::WHITE, hov_t), c_neon(), act_t).gamma_multiply(a));
        p.line_segment([egui::pos2(cx - 2.0, cy - 3.5), egui::pos2(cx + 2.0, cy)], cst);
        p.line_segment([egui::pos2(cx + 2.0, cy), egui::pos2(cx - 2.0, cy + 3.5)], cst);
    }

    resp
}

pub struct QueueRowAction {
    pub play: bool,
    pub move_up: bool,
    pub move_down: bool,
    pub remove: bool,
}

pub fn queue_item_row(
    ui: &mut egui::Ui,
    idx: usize,
    total: usize,
    text: &str,
) -> QueueRowAction {
    let avail_w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 30.0), Sense::hover());
    let ptr = ui.input(|i| i.pointer.hover_pos());
    let row_hov = ptr.map(|p| rect.contains(p)).unwrap_or(false);
    let hov_t = smoothstep(ui.ctx().animate_bool_with_time(
        ui.id().with(("q_row_h", idx)),
        row_hov,
        0.12,
    ));

    let btns_w = if row_hov { 68.0 } else { 4.0 };
    let main_rect = egui::Rect::from_min_size(rect.min, Vec2::new((avail_w - btns_w).max(60.0), 30.0));
    let main_resp = ui.interact(main_rect, ui.id().with(("q_row_m", idx)), Sense::click());
    if main_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let press_t = smoothstep(ui.ctx().animate_bool_with_time(
        ui.id().with(("q_row_p", idx)),
        main_resp.is_pointer_button_down_on(),
        0.075,
    ));
    let draw_r = rect.shrink(press_t * 0.8);
    if hov_t > 0.01 {
        ui.painter().rect_filled(
            draw_r,
            Rounding::same(7.0),
            Color32::from_white_alpha((hov_t * 14.0) as u8),
        );
    }
    let max_chars = (((avail_w - btns_w) - 18.0) / 6.6).max(10.0) as usize;
    let clipped = truncate_ellipsis(text, max_chars);
    ui.painter().text(
        egui::pos2(draw_r.left() + 9.0, draw_r.center().y),
        egui::Align2::LEFT_CENTER,
        clipped,
        FontId::proportional(12.0),
        lerp_color(c_text_muted(), Color32::WHITE, hov_t),
    );

    let mut move_up = false;
    let mut move_down = false;
    let mut remove = false;
    if hov_t > 0.05 {
        let cy = draw_r.center().y;
        let pal = active_palette();
        let draw_mini = |ui: &mut egui::Ui, r: egui::Rect, id: egui::Id, kind: u8, enabled: bool, tip: &str| -> bool {
            let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
            if enabled && resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if enabled {
                show_nl_tooltip(&resp, tip);
            }
            let (bh, bp, _) = animate_btn_feel(ui.ctx(), &resp, enabled);
            let dr = r.shrink(bp * 1.0);
            let bg = lerp_color(ThemePalette::ca(pal.bg_widget, 160), ThemePalette::ca(pal.accent_neon, 50), bh);
            ui.painter().rect_filled(dr, Rounding::same(5.0), bg.gamma_multiply(hov_t));
            let c = dr.center();
            let fg = if !enabled {
                c_text_dark().gamma_multiply(hov_t * 0.6)
            } else if kind == 2 {
                lerp_color(c_text_muted(), Color32::from_rgb(255, 105, 115), bh).gamma_multiply(hov_t)
            } else {
                lerp_color(c_text_muted(), Color32::WHITE, bh).gamma_multiply(hov_t)
            };
            let st = Stroke::new(1.35_f32, fg);
            match kind {
                0 => {
                    ui.painter().line_segment([egui::pos2(c.x - 3.2, c.y + 1.5), egui::pos2(c.x, c.y - 2.0)], st);
                    ui.painter().line_segment([egui::pos2(c.x, c.y - 2.0), egui::pos2(c.x + 3.2, c.y + 1.5)], st);
                }
                1 => {
                    ui.painter().line_segment([egui::pos2(c.x - 3.2, c.y - 1.5), egui::pos2(c.x, c.y + 2.0)], st);
                    ui.painter().line_segment([egui::pos2(c.x, c.y + 2.0), egui::pos2(c.x + 3.2, c.y - 1.5)], st);
                }
                _ => {
                    ui.painter().line_segment([egui::pos2(c.x - 3.0, c.y - 3.0), egui::pos2(c.x + 3.0, c.y + 3.0)], st);
                    ui.painter().line_segment([egui::pos2(c.x + 3.0, c.y - 3.0), egui::pos2(c.x - 3.0, c.y + 3.0)], st);
                }
            }
            enabled && resp.clicked()
        };

        let r_up = egui::Rect::from_center_size(egui::pos2(draw_r.right() - 54.0, cy), Vec2::splat(19.0));
        let r_dn = egui::Rect::from_center_size(egui::pos2(draw_r.right() - 33.0, cy), Vec2::splat(19.0));
        let r_rm = egui::Rect::from_center_size(egui::pos2(draw_r.right() - 12.0, cy), Vec2::splat(19.0));
        move_up = draw_mini(ui, r_up, ui.id().with(("q_up", idx)), 0, idx > 0, "Выше");
        move_down = draw_mini(ui, r_dn, ui.id().with(("q_dn", idx)), 1, idx + 1 < total, "Ниже");
        remove = draw_mini(ui, r_rm, ui.id().with(("q_rm", idx)), 2, true, "Убрать из очереди");
    }

    QueueRowAction {
        play: main_resp.clicked(),
        move_up,
        move_down,
        remove,
    }
}

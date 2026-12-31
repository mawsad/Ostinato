use crate::mascot::packs::LoadedMascotPack;
use crate::mascot::state::{MascotAccessory, MascotAiBanner, MascotBehaviorInstance, MascotState};
use crate::models::MascotConfig;
use crate::theme::{active_palette, font_bold, paint_radial_glow, paint_soft_shadow, ThemePalette};
use crate::ui_widgets::{lerp_color, smoothstep};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Rounding, Stroke, Vec2};

/// Вспомогательная отрисовка закруглённой капсулы (ножки, ручки, детали корпуса)
pub fn paint_capsule(
    painter: &egui::Painter,
    a: Pos2,
    b: Pos2,
    radius: f32,
    fill: Color32,
    rim: Option<(f32, Color32)>,
) {
    if let Some((sw, sc)) = rim {
        let outer = radius + sw;
        painter.line_segment([a, b], Stroke::new(outer * 2.0, sc));
        painter.circle_filled(a, outer, sc);
        painter.circle_filled(b, outer, sc);
    }
    painter.line_segment([a, b], Stroke::new(radius * 2.0, fill));
    painter.circle_filled(a, radius, fill);
    painter.circle_filled(b, radius, fill);
}

/// Вспомогательная отрисовка дуги по углу (для наушников, улыбок, звуковых волн)
pub fn paint_arc(
    painter: &egui::Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    ang_start: f32,
    ang_end: f32,
    steps: usize,
    stroke: Stroke,
) {
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = ang_start + (ang_end - ang_start) * t;
        pts.push(Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry));
    }
    painter.add(egui::Shape::line(pts, stroke));
}

/// Органичный коэффициент раскрытия глаз (1.0 = открыты, 0.08 = закрыты):
/// мягкое моргание с редким естественным двойным морганием.
fn organic_blink_open(anim_time: f32) -> f32 {
    let cycle = 4.6_f32;
    let cyc_idx = (anim_time / cycle).floor() as u32;
    let t = anim_time % cycle;
    let double_blink = cyc_idx % 4 == 2;
    let eval_blink = |local_t: f32| -> f32 {
        if (0.0..=0.16).contains(&local_t) {
            let u = (local_t / 0.16).clamp(0.0, 1.0);
            ((u - 0.5).abs() * 2.0).clamp(0.08, 1.0)
        } else {
            1.0
        }
    };
    let b1 = eval_blink(t - 4.18);
    if double_blink {
        b1.min(eval_blink(t - 4.40))
    } else {
        b1
    }
}

/// Рисует либо загруженный спрайт-пак (Shimeji / кастомный пак / GIF), либо фирменного аудио-бота Ости
#[allow(clippy::too_many_arguments)]
pub fn paint_character(
    inst: &MascotBehaviorInstance,
    loaded_pack: Option<&LoadedMascotPack>,
    painter: &egui::Painter,
    foot_center: Pos2,
    height: f32,
    cfg: &MascotConfig,
    is_playing: bool,
    beat: f32,
    eq_bands: [f32; 3],
    accessory: MascotAccessory,
) -> Rect {
    let alpha = cfg.alpha.clamp(0.25, 1.0);
    let beat_k = if cfg.beat_reactive && is_playing { beat.clamp(0.0, 1.0) } else { 0.0 };
    let db = inst.dance_blend.clamp(0.0, 1.0);
    let mp = inst.music_phase;

    // Спрайт-паки рисуем чисто и стабильно: без тряски от бита и без поворотов!
    if let Some(pack) = loaded_pack {
        if let Some(tex) = pack.frame_for(inst.state, inst.sprite_time) {
            let spr_hop = match inst.state {
                MascotState::Walk => inst.walk_phase.sin().abs() * 2.8,
                MascotState::Run => inst.walk_phase.sin().abs() * 4.5,
                MascotState::Happy => (inst.anim_time * 6.5).sin().abs() * 4.5,
                _ => 0.0,
            };
            let eff_sy = inst.squash_y.clamp(0.76, 1.22);
            let eff_sx = (1.0 / eff_sy.sqrt()).clamp(0.88, 1.16);
            let draw_h = height * eff_sy;
            let draw_w = height * pack.aspect.clamp(0.4, 2.0) * eff_sx;
            let draw_foot = Pos2::new(foot_center.x, foot_center.y - spr_hop);

            if !matches!(
                inst.state,
                MascotState::Drag
                    | MascotState::Fall
                    | MascotState::Jump
                    | MascotState::ClimbWall
                    | MascotState::ClimbCeiling
                    | MascotState::Bounce
            ) {
                let edge_dim = if inst.state == MascotState::SitEdge { 0.62 } else { 1.0 };
                let shadow_k = (1.0 - (spr_hop / 48.0).clamp(0.0, 0.5)) * alpha * edge_dim;
                let sh_w = height * 0.54 * shadow_k;
                let sh_r = Rect::from_center_size(
                    Pos2::new(foot_center.x, foot_center.y + 1.0),
                    Vec2::new(sh_w, 7.0 * shadow_k),
                );
                painter.rect_filled(
                    sh_r,
                    Rounding::same(4.0),
                    Color32::from_black_alpha((78.0 * shadow_k) as u8),
                );
            }

            let rect = Rect::from_min_size(
                Pos2::new(draw_foot.x - draw_w * 0.5, draw_foot.y - draw_h),
                Vec2::new(draw_w, draw_h),
            );
            let flip_x = inst.facing_right != pack.faces_right_native;
            let (u0, u1) = if flip_x { (1.0_f32, 0.0_f32) } else { (0.0_f32, 1.0_f32) };
            let tint = Color32::from_white_alpha((alpha * 255.0) as u8);
            let uv = Rect::from_min_max(Pos2::new(u0, 0.0), Pos2::new(u1, 1.0));
            painter.image(tex.id(), rect, uv, tint);
            return rect;
        }
    }

    // Встроенный аудио-бот Ости: плавный ритмичный грув без тряски и без поворотов на бит
    let raw_hop = match inst.state {
        MascotState::Chill => ((mp * 2.2).sin().abs() as f32) * 1.4,
        MascotState::Dance => ((mp * 3.8).sin().abs() as f32) * 2.8,
        MascotState::Vibe => ((mp * 5.0).sin().abs() as f32) * 3.8,
        MascotState::Headbang => ((mp * 5.6).sin().abs() as f32) * 3.4,
        MascotState::Walk => inst.walk_phase.sin().abs() * 3.6,
        MascotState::Run => inst.walk_phase.sin().abs() * 6.0,
        MascotState::Happy | MascotState::Wave => (inst.anim_time * 7.2).sin().abs() * 6.0,
        MascotState::Stretch => (inst.anim_time * 2.4).sin().abs() * 3.0,
        _ => 0.0,
    };
    let beat_hop = if inst.state.is_musical() { raw_hop * db } else { raw_hop };
    let stretch_sy = if inst.state == MascotState::Stretch { 1.07 } else { 1.0 };
    let eff_sy = (inst.squash_y * stretch_sy).clamp(0.76, 1.24);
    let eff_sx = (1.0 / eff_sy.sqrt()).clamp(0.86, 1.18);
    let draw_foot = Pos2::new(foot_center.x, foot_center.y - beat_hop);

    if !matches!(
        inst.state,
        MascotState::Drag
            | MascotState::Fall
            | MascotState::Jump
            | MascotState::ClimbWall
            | MascotState::ClimbCeiling
            | MascotState::Bounce
    ) {
        let edge_dim = if inst.state == MascotState::SitEdge { 0.62 } else { 1.0 };
        let shadow_k = (1.0 - (beat_hop / 48.0).clamp(0.0, 0.5)) * alpha * edge_dim;
        let sh_w = height * 0.56 * shadow_k;
        let sh_r = Rect::from_center_size(
            Pos2::new(foot_center.x, foot_center.y + 1.0),
            Vec2::new(sh_w, 7.5 * shadow_k),
        );
        painter.rect_filled(
            sh_r,
            Rounding::same(4.0),
            Color32::from_black_alpha((82.0 * shadow_k) as u8),
        );
    }

    paint_audiobot(
        inst,
        painter,
        foot_center,
        draw_foot,
        height,
        eff_sx,
        eff_sy,
        alpha,
        beat_k,
        eq_bands,
        is_playing,
        accessory,
    )
}

/// Детально проработанный фирменный аудио-бот Ости:
/// плавные переходы поз (sit_blend / sleep_blend / dance_blend), 21 действие,
/// инерция головы, аналоговые VU-чаши и 5 ненавязчивых процедурных аксессуаров.
#[allow(clippy::too_many_arguments)]
fn paint_audiobot(
    inst: &MascotBehaviorInstance,
    painter: &egui::Painter,
    foot_center: Pos2,
    draw_foot: Pos2,
    height: f32,
    eff_sx: f32,
    eff_sy: f32,
    alpha: f32,
    beat_k: f32,
    eq_bands: [f32; 3],
    is_playing: bool,
    accessory: MascotAccessory,
) -> Rect {
    let mp = inst.music_phase;
    let pal = active_palette();
    let s = (height / 118.0).clamp(0.45, 2.2);
    let dir = if inst.facing_right { 1.0_f32 } else { -1.0_f32 };
    let is_sleep = inst.state == MascotState::Sleep;
    let db = inst.dance_blend.clamp(0.0, 1.0);
    let sb = smoothstep(inst.sit_blend.clamp(0.0, 1.0));
    let dim_k = 1.0 - inst.sleep_blend.clamp(0.0, 1.0) * 0.45;
    let flash_k = inst.bounce_flash.clamp(0.0, 1.0);

    let c_shell_dark = ThemePalette::ca(pal.bg_void, (246.0 * alpha) as u8);
    let c_shell_main = ThemePalette::ca(pal.bg_bar, (248.0 * alpha) as u8);
    let c_shell_hi = lerp_color(ThemePalette::c(pal.bg_widget), Color32::WHITE, 0.16).gamma_multiply(alpha);
    let c_joint = ThemePalette::ca(pal.bg_widget, (242.0 * alpha) as u8);
    let c_neon_main = lerp_color(
        ThemePalette::ca(pal.accent_neon, ((215.0 + beat_k * 40.0).min(255.0) * alpha * dim_k) as u8),
        Color32::from_white_alpha((250.0 * alpha) as u8),
        flash_k * 0.45,
    );
    let c_neon_soft = ThemePalette::ca(pal.accent_neon, (115.0 * alpha * dim_k) as u8);
    let c_neon_bright = ThemePalette::ca(pal.accent_bright, (250.0 * alpha * dim_k) as u8);
    let c_outline = Color32::from_rgba_unmultiplied(10, 12, 18, (235.0 * alpha) as u8);

    let sit_drop = sb * 12.0 * s;
    let breath_y = match inst.state {
        MascotState::Sleep => (inst.anim_time * 1.5).sin() * 1.6 * s,
        MascotState::Chill => ((mp * 2.2).sin() as f32) * 2.0 * s * db,
        MascotState::Dance | MascotState::Vibe => -((mp * 4.2).sin().abs() as f32) * 2.4 * s * db,
        MascotState::Headbang => ((mp * 5.4).sin() as f32) * 2.8 * s * db,
        MascotState::Stretch => -4.2 * s,
        _ => (inst.anim_time * 2.4).sin() * 1.8 * s,
    };

    let wall_hug_x = if inst.state == MascotState::ClimbWall {
        dir * 4.5 * s
    } else {
        0.0
    };
    let torso_center = Pos2::new(
        draw_foot.x + wall_hug_x * 0.55,
        draw_foot.y - 29.0 * s + sit_drop * 0.85 + breath_y * 0.50,
    );
    let head_nod = if inst.state == MascotState::Headbang {
        ((mp * 5.4).sin() as f32) * 2.4 * s * db
    } else {
        0.0
    };
    let head_center = Pos2::new(
        draw_foot.x + wall_hug_x,
        draw_foot.y - 63.5 * s + sit_drop + breath_y + head_nod,
    );

    // 0. Аксессуар AuraTrail: скоростные искорки
    if accessory == MascotAccessory::AuraTrail && inst.sleep_blend < 0.85 {
        let vis = (1.0 - inst.sleep_blend) * alpha;
        let vel_shift = Vec2::new(
            (-inst.trail_vel.x * 0.032).clamp(-18.0, 18.0) * s,
            (-inst.trail_vel.y * 0.025).clamp(-14.0, 14.0) * s,
        );
        for k in 0..4 {
            let ang = inst.anim_time * (2.0 + k as f32 * 0.35) + k as f32 * 1.57;
            let lag = 0.35 + k as f32 * 0.22;
            let ox = head_center.x + ang.cos() * (38.0 + beat_k * 7.0) * s + vel_shift.x * lag;
            let oy = torso_center.y - 14.0 * s + ang.sin() * (20.0 + beat_k * 4.0) * s + vel_shift.y * lag;
            let star_a = ((0.50 + 0.45 * (ang * 1.7).sin()) * 195.0 * vis) as u8;
            let col = ThemePalette::ca(pal.accent_bright, star_a);
            painter.circle_filled(Pos2::new(ox, oy), (2.1 + beat_k * 1.1) * s, col);
        }
    }

    // 1. Неоновое отражение на полу + импульсное кольцо приземления
    if !matches!(
        inst.state,
        MascotState::Drag
            | MascotState::Fall
            | MascotState::Jump
            | MascotState::ClimbWall
            | MascotState::ClimbCeiling
    ) {
        let floor_glow_a = (0.14 + beat_k * 0.34 + inst.hover_glow * 0.14 + flash_k * 0.18) * alpha * dim_k;
        paint_radial_glow(
            painter,
            Pos2::new(foot_center.x, foot_center.y - 1.0),
            32.0 * s * (1.0 + beat_k * 0.25 + inst.hover_glow * 0.12),
            pal.accent_neon,
            floor_glow_a,
        );
        if inst.land_ring_t > 0.01 && inst.land_ring_t < 0.99 {
            let lr = smoothstep(inst.land_ring_t);
            let ring_w = (26.0 + lr * 48.0) * s;
            let ring_h = (6.0 + lr * 8.0) * s;
            let ring_a = ((1.0 - lr) * 185.0 * alpha) as u8;
            let rr = Rect::from_center_size(Pos2::new(foot_center.x, foot_center.y), Vec2::new(ring_w, ring_h));
            painter.rect_stroke(
                rr,
                Rounding::same(ring_h * 0.5),
                Stroke::new(1.5 * s, ThemePalette::ca(pal.accent_bright, ring_a)),
            );
        }
    }

    // 2. Мягкая аура за головой-визором
    paint_radial_glow(
        painter,
        head_center,
        46.0 * s * (1.0 + beat_k * 0.28 + inst.hover_glow * 0.16 + flash_k * 0.22),
        pal.accent_neon,
        (0.24 + beat_k * 0.34 + inst.hover_glow * 0.16 + flash_k * 0.20) * alpha * dim_k,
    );

    // 3. Линии скорости (Run) / Звуковые дуги от наушников
    if inst.state == MascotState::Run {
        let streak_a = (130.0 * alpha) as u8;
        let sc = ThemePalette::ca(pal.accent_bright, streak_a);
        for row in 0..3 {
            let ly = torso_center.y - 18.0 * s + row as f32 * 13.0 * s;
            let lx = torso_center.x - dir * (28.0 + ((inst.anim_time * 16.0 + row as f32 * 4.0) % 12.0)) * s;
            painter.line_segment(
                [Pos2::new(lx, ly), Pos2::new(lx - dir * 14.0 * s, ly)],
                Stroke::new(1.6 * s, sc),
            );
        }
    } else if is_playing
        && (matches!(inst.state, MascotState::Vibe | MascotState::Headbang) || beat_k > 0.36)
        && !is_sleep
    {
        let wave_k = ((beat_k - 0.15) * 1.4).clamp(0.18, 1.0);
        let rate = if inst.state == MascotState::Headbang { 7.5 } else { 5.2 };
        let wave_shift = ((inst.anim_time * rate).fract()) * 11.0 * s;
        let wave_a = ((1.0 - (inst.anim_time * rate).fract()) * 185.0 * wave_k * alpha) as u8;
        let w_col = ThemePalette::ca(pal.accent_bright, wave_a);
        for side in [-1.0_f32, 1.0_f32] {
            let wx = head_center.x + side * (36.0 * s + wave_shift);
            let (a0, a1) = if side > 0.0 {
                (-0.62, 0.62)
            } else {
                (std::f32::consts::PI - 0.62, std::f32::consts::PI + 0.62)
            };
            paint_arc(
                painter,
                Pos2::new(wx, head_center.y),
                9.0 * s,
                14.0 * s,
                a0,
                a1,
                8,
                Stroke::new(1.8 * s, w_col),
            );
        }
    }

    // 4. Артикулированные ножки и ботинки с неоновой подошвой
    let hip_y = torso_center.y + 10.0 * s;
    for (idx, side) in [-1.0_f32, 1.0_f32].iter().enumerate() {
        let hip = Pos2::new(torso_center.x + *side * 8.5 * s, hip_y);
        let foot_p = match inst.state {
            MascotState::Walk => {
                let ph = inst.walk_phase + if idx == 0 { 0.0 } else { std::f32::consts::PI };
                let sx = ph.sin() * 10.0 * s;
                let lift = (-ph.cos()).max(0.0) * 6.5 * s;
                Pos2::new(hip.x + sx, draw_foot.y - 6.0 * s - lift)
            }
            MascotState::Run => {
                let ph = inst.walk_phase + if idx == 0 { 0.0 } else { std::f32::consts::PI };
                let sx = ph.sin() * 15.5 * s;
                let lift = (-ph.cos()).max(0.0) * 10.5 * s;
                Pos2::new(hip.x + sx, draw_foot.y - 6.0 * s - lift)
            }
            MascotState::ClimbWall => {
                let ph = inst.walk_phase + if idx == 0 { 0.0 } else { std::f32::consts::PI };
                Pos2::new(hip.x + dir * 7.5 * s, hip.y + 10.5 * s + ph.sin() * 6.5 * s)
            }
            MascotState::ClimbCeiling => {
                let ph = inst.walk_phase + if idx == 0 { 0.0 } else { std::f32::consts::PI };
                Pos2::new(hip.x + ph.sin() * 8.0 * s, hip.y + 14.0 * s)
            }
            MascotState::Drag | MascotState::Bounce => {
                let kick = (inst.anim_time * 13.0 + idx as f32 * 2.2).sin() * 9.0 * s;
                Pos2::new(hip.x + kick, hip.y + 16.0 * s)
            }
            MascotState::Fall => Pos2::new(hip.x + *side * 5.5 * s, hip.y + 13.5 * s),
            MascotState::Jump => Pos2::new(hip.x + *side * 6.5 * s, hip.y + 8.0 * s),
            MascotState::SitEdge => {
                let dangle = (inst.anim_time * 3.8 + idx as f32 * 1.9).sin() * 5.5 * s;
                Pos2::new(hip.x + dangle * sb, draw_foot.y + 4.5 * s * sb)
            }
            MascotState::Sit | MascotState::Sleep => {
                Pos2::new(hip.x + dir * 7.0 * s * sb + *side * 2.0 * s, draw_foot.y - 5.5 * s)
            }
            MascotState::Chill => {
                let tap = (((mp * 2.8 + idx as f64 * 1.5).sin() as f32).max(0.0)) * 2.4 * s * db;
                Pos2::new(hip.x + *side * 2.0 * s, draw_foot.y - 6.0 * s - tap)
            }
            MascotState::Dance | MascotState::Vibe | MascotState::Headbang => {
                let spd = if inst.state == MascotState::Headbang { 6.2 } else { 5.0 };
                let tap = (((mp * spd + idx as f64 * std::f64::consts::PI).sin() as f32).max(0.0))
                    * 3.8
                    * s
                    * db;
                Pos2::new(hip.x + *side * 2.5 * s, draw_foot.y - 6.0 * s - tap)
            }
            MascotState::Happy | MascotState::Wave => {
                let hop_s = (inst.anim_time * 9.5).sin().abs() * 3.5 * s;
                Pos2::new(hip.x + *side * (2.5 * s + hop_s), draw_foot.y - 6.0 * s)
            }
            _ => Pos2::new(hip.x + *side * 1.2 * s, draw_foot.y - 6.0 * s),
        };
        paint_capsule(painter, hip, foot_p, 4.1 * s, c_joint, Some((1.2 * s, c_outline)));
        let shoe_r = Rect::from_center_size(
            Pos2::new(foot_p.x + dir * 2.2 * s, foot_p.y + 1.4 * s),
            Vec2::new(13.0 * s, 7.6 * s),
        );
        painter.rect_filled(shoe_r, Rounding::same(3.6 * s), c_shell_main);
        painter.rect_stroke(shoe_r, Rounding::same(3.6 * s), Stroke::new(1.2 * s, c_outline));
        let sole = Rect::from_min_max(
            Pos2::new(shoe_r.left() + 1.5 * s, shoe_r.bottom() - 2.3 * s),
            Pos2::new(shoe_r.right() - 1.5 * s, shoe_r.bottom() - 0.5 * s),
        );
        painter.rect_filled(sole, Rounding::same(1.0 * s), c_neon_main);
    }

    // 5. Корпус-торс с нагрудным 3-полосным мини-эквалайзером
    let torso_sz = Vec2::new(34.0 * s * eff_sx, 25.0 * s * eff_sy);
    let torso_r = Rect::from_center_size(torso_center, torso_sz);
    let torso_rnd = Rounding::same(10.0 * s);
    painter.rect_filled(torso_r, torso_rnd, c_shell_main);
    let torso_shade = Rect::from_min_max(
        Pos2::new(torso_r.left() + 2.0 * s, torso_r.center().y + 2.0 * s),
        Pos2::new(torso_r.right() - 2.0 * s, torso_r.bottom() - 1.5 * s),
    );
    painter.rect_filled(
        torso_shade,
        Rounding::same(6.0 * s),
        Color32::from_black_alpha((55.0 * alpha) as u8),
    );
    painter.rect_stroke(torso_r, torso_rnd, Stroke::new(1.6 * s, c_neon_soft));

    let chest_box = Rect::from_center_size(
        Pos2::new(torso_center.x + dir * 1.5 * s, torso_center.y + 1.0 * s),
        Vec2::new(16.0 * s, 10.5 * s),
    );
    painter.rect_filled(chest_box, Rounding::same(3.2 * s), c_shell_dark);
    for bi in 0..3 {
        let bx = chest_box.center().x + (bi as f32 - 1.0) * 4.2 * s;
        let bar_norm = if is_sleep {
            0.20
        } else if is_playing {
            let band_v = eq_bands[bi].clamp(0.0, 1.0);
            let micro = ((inst.anim_time * (5.2 + bi as f32 * 1.7) + bi as f32 * 1.1).sin() * 0.5 + 0.5) * 0.14;
            (0.22 + band_v * 0.78 + micro).clamp(0.20, 1.0)
        } else {
            0.26 + ((inst.anim_time * 2.2 + bi as f32).sin() * 0.5 + 0.5) * 0.20
        };
        let bh = (7.4 * bar_norm * s).max(2.0 * s);
        let br = Rect::from_min_max(
            Pos2::new(bx - 1.3 * s, chest_box.bottom() - 1.6 * s - bh),
            Pos2::new(bx + 1.3 * s, chest_box.bottom() - 1.6 * s),
        );
        painter.rect_filled(br, Rounding::same(1.0 * s), c_neon_bright);
    }

    // 6. Артикулированные ручки с неоновыми манжетами
    for (idx, side) in [-1.0_f32, 1.0_f32].iter().enumerate() {
        let shoulder = Pos2::new(
            torso_center.x + *side * (torso_sz.x * 0.5 + 1.0 * s),
            torso_center.y - 4.0 * s,
        );
        let hand = match inst.state {
            MascotState::Walk => {
                let ph = inst.walk_phase + if idx == 0 { std::f32::consts::PI } else { 0.0 };
                Pos2::new(
                    shoulder.x + *side * 4.5 * s + ph.sin() * 7.5 * s,
                    shoulder.y + 12.5 * s - ph.sin().abs() * 2.5 * s,
                )
            }
            MascotState::Run => {
                let ph = inst.walk_phase + if idx == 0 { std::f32::consts::PI } else { 0.0 };
                Pos2::new(
                    shoulder.x + *side * 5.0 * s + ph.sin() * 12.0 * s,
                    shoulder.y + 8.0 * s - ph.cos().abs() * 4.5 * s,
                )
            }
            MascotState::ClimbWall => {
                let ph = inst.walk_phase + if idx == 0 { std::f32::consts::PI } else { 0.0 };
                Pos2::new(shoulder.x + dir * 12.5 * s, shoulder.y - 10.5 * s + ph.sin() * 9.0 * s)
            }
            MascotState::ClimbCeiling => {
                let ph = inst.walk_phase + if idx == 0 { std::f32::consts::PI } else { 0.0 };
                Pos2::new(shoulder.x + *side * 7.0 * s + ph.sin() * 6.5 * s, shoulder.y - 21.0 * s)
            }
            MascotState::Chill => {
                let ph = (mp * 2.4) as f32 + idx as f32 * 1.4;
                Pos2::new(shoulder.x + *side * 7.0 * s, shoulder.y + 7.5 * s + ph.sin() * 3.5 * s * db)
            }
            MascotState::Dance => {
                let ph = (mp * 4.6) as f32 + idx as f32 * std::f32::consts::PI;
                Pos2::new(
                    shoulder.x + *side * (9.0 * s + ph.cos() * 2.5 * s * db),
                    shoulder.y + (2.0 - ph.sin() * 8.5 * db) * s,
                )
            }
            MascotState::Vibe => {
                let pump = ((mp * 5.6) as f32 + idx as f32 * 0.9).sin() * 5.2 * s * db;
                Pos2::new(shoulder.x + *side * 12.0 * s, shoulder.y - 11.5 * s * db - pump)
            }
            MascotState::Headbang => {
                let pump = ((mp * 6.0) as f32).sin() * 5.4 * s * db;
                Pos2::new(shoulder.x + *side * 13.5 * s, shoulder.y - 9.0 * s * db + pump)
            }
            MascotState::Stretch => Pos2::new(shoulder.x + *side * 9.5 * s, shoulder.y - 19.0 * s),
            MascotState::Wave => {
                if (dir > 0.0 && idx == 1) || (dir < 0.0 && idx == 0) {
                    let wave = (inst.anim_time * 14.0).sin() * 6.5 * s;
                    Pos2::new(shoulder.x + *side * 12.0 * s + wave, shoulder.y - 16.5 * s)
                } else {
                    Pos2::new(shoulder.x + *side * 6.0 * s, shoulder.y + 11.0 * s)
                }
            }
            MascotState::Skip => {
                if idx == 1 {
                    let shoo = (inst.anim_time * 11.0).sin() * 5.0 * s;
                    Pos2::new(shoulder.x + 12.5 * s + shoo, shoulder.y - 3.5 * s)
                } else {
                    Pos2::new(shoulder.x - 4.5 * s, shoulder.y + 9.5 * s)
                }
            }
            MascotState::Happy => {
                let wave = (inst.anim_time * 13.0 + idx as f32 * 1.4).sin() * 5.5 * s;
                Pos2::new(shoulder.x + *side * 11.5 * s, shoulder.y - 9.0 * s + wave)
            }
            MascotState::Drag | MascotState::Bounce => {
                let flail = (inst.anim_time * 14.0 + idx as f32 * 2.5).sin() * 6.5 * s;
                Pos2::new(shoulder.x + *side * 13.0 * s, shoulder.y - 7.5 * s + flail)
            }
            MascotState::Fall | MascotState::Jump => Pos2::new(shoulder.x + *side * 12.5 * s, shoulder.y - 12.0 * s),
            MascotState::Sit | MascotState::SitEdge | MascotState::Sleep => {
                Pos2::new(shoulder.x + dir * 4.0 * s * sb - *side * 3.0 * s * sb, shoulder.y + 11.5 * s)
            }
            _ => {
                let gentle = (inst.anim_time * 2.4 + idx as f32).sin() * 1.8 * s;
                Pos2::new(shoulder.x + *side * 6.0 * s, shoulder.y + 12.0 * s + gentle)
            }
        };
        paint_capsule(painter, shoulder, hand, 3.6 * s, c_joint, Some((1.1 * s, c_outline)));
        let wrist = Pos2::new(
            shoulder.x + (hand.x - shoulder.x) * 0.72,
            shoulder.y + (hand.y - shoulder.y) * 0.72,
        );
        painter.circle_filled(wrist, 2.3 * s, c_neon_main);
        painter.circle_filled(hand, 3.4 * s, c_shell_hi);
    }

    // 7. Пружинистая антенна-маячок сверху головы
    let head_w = 60.0 * s * eff_sx;
    let head_h = 50.0 * s * eff_sy;
    let head_rect = Rect::from_center_size(head_center, Vec2::new(head_w, head_h));
    let ant_base = Pos2::new(head_center.x, head_rect.top() - 4.0 * s);
    let ant_mid = Pos2::new(ant_base.x + inst.antenna_sway * 10.0 * s, ant_base.y - 9.0 * s);
    let ant_tip = Pos2::new(ant_base.x + inst.antenna_sway * 21.0 * s, ant_base.y - 17.5 * s);
    painter.add(egui::Shape::line(vec![ant_base, ant_mid, ant_tip], Stroke::new(2.4 * s, c_shell_hi)));
    let orb_r = (4.0 + beat_k * 1.8) * s;
    paint_radial_glow(
        painter,
        ant_tip,
        orb_r * 3.4,
        pal.accent_bright,
        (0.45 + beat_k * 0.55) * alpha * dim_k,
    );
    painter.circle_filled(ant_tip, orb_r, c_neon_bright);
    painter.circle_filled(
        Pos2::new(ant_tip.x - 1.0 * s, ant_tip.y - 1.0 * s),
        orb_r * 0.38,
        Color32::from_white_alpha((220.0 * alpha * dim_k) as u8),
    );
    if inst.voice_listening {
        let pulse = (inst.anim_time * 3.8).fract();
        let ring_r = (orb_r + 2.0 * s) + pulse * 14.0 * s;
        let ring_a = ((1.0 - pulse) * 215.0 * alpha) as u8;
        let ring_col = Color32::from_rgba_unmultiplied(110, 235, 255, ring_a);
        painter.circle_stroke(ant_tip, ring_r, Stroke::new(1.6_f32 * s, ring_col));
        paint_radial_glow(painter, ant_tip, orb_r * 4.8, (110, 235, 255), 0.55 * alpha);
    }

    // 8. Верхняя дужка студийных наушников
    let hb_rx = head_w * 0.55;
    let hb_ry = head_h * 0.58;
    let hb_c = Pos2::new(head_center.x, head_center.y - 2.0 * s);
    paint_arc(painter, hb_c, hb_rx, hb_ry, std::f32::consts::PI, std::f32::consts::TAU, 20, Stroke::new(6.8 * s, c_outline));
    paint_arc(painter, hb_c, hb_rx, hb_ry, std::f32::consts::PI, std::f32::consts::TAU, 20, Stroke::new(4.8 * s, c_shell_main));
    paint_arc(painter, hb_c, hb_rx, hb_ry, std::f32::consts::PI + 0.35, std::f32::consts::TAU - 0.35, 16, Stroke::new(1.8 * s, c_neon_main));

    // Аксессуары на голове
    match accessory {
        MascotAccessory::CatEars => {
            let twitch_cycle = inst.anim_time % 5.6;
            let twitch_r = if twitch_cycle > 5.32 {
                ((twitch_cycle - 5.32) / 0.28 * std::f32::consts::PI).sin() * 3.2 * s
            } else {
                0.0
            };
            for side in [-1.0_f32, 1.0_f32] {
                let tw = if side > 0.0 { twitch_r } else { 0.0 } + beat_k * 1.4 * s;
                let bx = head_center.x + side * head_w * 0.30;
                let by = head_rect.top() - 1.0 * s;
                let outer = vec![
                    Pos2::new(bx - side * 8.0 * s, by + 3.0 * s),
                    Pos2::new(bx + side * (6.5 * s + tw * 0.5), by - 14.0 * s + tw * 0.4),
                    Pos2::new(bx + side * 11.5 * s, by + 4.0 * s),
                ];
                let inner = vec![
                    Pos2::new(bx - side * 4.5 * s, by + 2.0 * s),
                    Pos2::new(bx + side * (5.2 * s + tw * 0.4), by - 8.8 * s + tw * 0.3),
                    Pos2::new(bx + side * 8.0 * s, by + 2.5 * s),
                ];
                painter.add(egui::Shape::convex_polygon(outer, c_shell_main, Stroke::new(1.4 * s, c_outline)));
                painter.add(egui::Shape::convex_polygon(inner, c_neon_main, Stroke::NONE));
            }
        }
        MascotAccessory::HoloEq => {
            let holo_y = head_rect.top() - 25.0 * s + (inst.anim_time * 3.0).sin() * 2.0 * s;
            painter.line_segment(
                [Pos2::new(head_center.x - 16.5 * s, holo_y + 1.4 * s), Pos2::new(head_center.x + 16.5 * s, holo_y + 1.4 * s)],
                Stroke::new(1.1 * s, ThemePalette::ca(pal.accent_neon, (110.0 * alpha * dim_k) as u8)),
            );
            let bar_vals = [
                eq_bands[0],
                (eq_bands[0] + eq_bands[1]) * 0.5,
                eq_bands[1],
                (eq_bands[1] + eq_bands[2]) * 0.5,
                eq_bands[2],
            ];
            for (i, &bv) in bar_vals.iter().enumerate() {
                let bx = head_center.x + (i as f32 - 2.0) * 6.2 * s;
                let idle_v = 0.25 + ((inst.anim_time * 3.4 + i as f32 * 0.9).sin() * 0.5 + 0.5) * 0.30;
                let v = if is_playing { (0.20 + bv * 0.85).clamp(0.20, 1.0) } else { idle_v };
                let bh = (12.0 * v * s).max(2.5 * s);
                let br = Rect::from_min_max(
                    Pos2::new(bx - 1.8 * s, holo_y - bh),
                    Pos2::new(bx + 1.8 * s, holo_y),
                );
                painter.rect_filled(br, Rounding::same(1.3 * s), c_neon_bright);
            }
        }
        MascotAccessory::NeonCrown => {
            let cy = head_rect.top() - 16.0 * s + (inst.anim_time * 2.8).sin() * 2.2 * s;
            let cw = 26.0 * s;
            let crown_col = Color32::from_rgba_unmultiplied(255, 212, 74, (240.0 * alpha * dim_k) as u8);
            let pts = vec![
                Pos2::new(head_center.x - cw * 0.5, cy + 8.0 * s),
                Pos2::new(head_center.x - cw * 0.55, cy - 3.0 * s),
                Pos2::new(head_center.x - cw * 0.22, cy + 2.5 * s),
                Pos2::new(head_center.x, cy - 7.5 * s),
                Pos2::new(head_center.x + cw * 0.22, cy + 2.5 * s),
                Pos2::new(head_center.x + cw * 0.55, cy - 3.0 * s),
                Pos2::new(head_center.x + cw * 0.5, cy + 8.0 * s),
                Pos2::new(head_center.x - cw * 0.5, cy + 8.0 * s),
            ];
            paint_radial_glow(painter, Pos2::new(head_center.x, cy), 22.0 * s, (255, 200, 60), 0.35 * alpha * dim_k);
            painter.add(egui::Shape::line(pts, Stroke::new(2.2 * s, crown_col)));
            painter.circle_filled(Pos2::new(head_center.x, cy - 8.5 * s), 2.1 * s, c_neon_bright);
        }
        _ => {}
    }

    // 9. Корпус головы-визора
    let head_rnd = Rounding::same(21.0 * s);
    painter.rect_filled(head_rect.expand(1.2 * s), head_rnd, c_outline);
    painter.rect_filled(head_rect, head_rnd, c_shell_main);
    let lower_bevel = Rect::from_min_max(
        Pos2::new(head_rect.left() + 3.0 * s, head_rect.center().y + 6.0 * s),
        Pos2::new(head_rect.right() - 3.0 * s, head_rect.bottom() - 2.0 * s),
    );
    painter.rect_filled(
        lower_bevel,
        Rounding::same(14.0 * s),
        Color32::from_black_alpha((48.0 * alpha) as u8),
    );
    painter.line_segment(
        [
            Pos2::new(head_rect.left() + 14.0 * s, head_rect.top() + 3.0 * s),
            Pos2::new(head_rect.right() - 14.0 * s, head_rect.top() + 3.0 * s),
        ],
        Stroke::new(1.6 * s, Color32::from_white_alpha((45.0 * alpha) as u8)),
    );
    let rim_w = (1.9 + beat_k * 0.6 + flash_k * 0.7) * s;
    painter.rect_stroke(head_rect, head_rnd, Stroke::new(rim_w, c_neon_main));

    // 10. Студийные чаши наушников по бокам + плавные аналоговые VU-индикаторы
    for (ci, side) in [-1.0_f32, 1.0_f32].iter().enumerate() {
        let cx = head_center.x + *side * (head_w * 0.5 + 3.5 * s);
        let pad = Rect::from_center_size(
            Pos2::new(cx - *side * 3.2 * s, head_center.y + 1.0 * s),
            Vec2::new(5.5 * s, 26.0 * s),
        );
        painter.rect_filled(pad, Rounding::same(2.6 * s), c_shell_dark);
        let cup = Rect::from_center_size(
            Pos2::new(cx, head_center.y + 1.0 * s),
            Vec2::new(10.5 * s, 24.5 * s),
        );
        painter.rect_filled(cup.expand(0.9 * s), Rounding::same(5.2 * s), c_outline);
        painter.rect_filled(cup, Rounding::same(4.6 * s), c_joint);
        painter.rect_stroke(cup, Rounding::same(4.6 * s), Stroke::new(1.4 * s, c_neon_soft));

        let band_lvl = if is_sleep {
            0.16
        } else if is_playing {
            let b = if ci == 0 { eq_bands[0] } else { eq_bands[2].max(eq_bands[1] * 0.7) };
            (0.24 + b * 0.76).clamp(0.20, 1.0)
        } else {
            0.22 + ((inst.anim_time * 1.9 + ci as f32).sin() * 0.5 + 0.5) * 0.14
        };
        let vu_h = 15.0 * s;
        let vu_track = Rect::from_center_size(
            Pos2::new(cup.center().x + *side * 0.6 * s, cup.center().y),
            Vec2::new(3.6 * s, vu_h),
        );
        painter.rect_filled(vu_track, Rounding::same(1.8 * s), Color32::from_white_alpha((22.0 * alpha) as u8));
        let fill_h = (vu_h * band_lvl).max(3.0 * s);
        let vu_fill = Rect::from_min_max(
            Pos2::new(vu_track.left(), vu_track.bottom() - fill_h),
            Pos2::new(vu_track.right(), vu_track.bottom()),
        );
        painter.rect_filled(vu_fill, Rounding::same(1.8 * s), if band_lvl > 0.72 { c_neon_bright } else { c_neon_main });
    }

    // 11. OLED-экранчик лица
    let gaze_px_x = if is_sleep { dir * 1.4 * s } else { inst.gaze_smooth.x * 4.4 * s };
    let gaze_px_y = if is_sleep { 0.8 * s } else { inst.gaze_smooth.y * 2.6 * s };
    let screen_r = Rect::from_center_size(
        Pos2::new(head_center.x + gaze_px_x * 0.40, head_center.y + 2.0 * s + gaze_px_y * 0.25),
        Vec2::new(head_w * 0.76, head_h * 0.64),
    );
    let scr_rnd = Rounding::same(12.5 * s);
    painter.rect_filled(screen_r, scr_rnd, c_shell_dark);
    if inst.sleep_blend < 0.85 {
        paint_radial_glow(
            painter,
            screen_r.center(),
            screen_r.width() * 0.46,
            pal.accent_neon,
            (0.11 + beat_k * 0.08 + inst.hover_glow * 0.06) * alpha * dim_k,
        );
    }
    painter.rect_stroke(
        screen_r,
        scr_rnd,
        Stroke::new(1.2 * s, Color32::from_white_alpha(((26.0 + inst.hover_glow * 34.0) * alpha) as u8)),
    );

    let sheen = vec![
        Pos2::new(screen_r.left() + 6.0 * s, screen_r.top() + 2.5 * s),
        Pos2::new(screen_r.left() + 18.0 * s, screen_r.top() + 2.5 * s),
        Pos2::new(screen_r.left() + 9.0 * s, screen_r.top() + 11.5 * s),
        Pos2::new(screen_r.left() + 3.0 * s, screen_r.top() + 9.5 * s),
    ];
    painter.add(egui::Shape::convex_polygon(
        sheen,
        Color32::from_white_alpha((18.0 * alpha) as u8),
        Stroke::NONE,
    ));

    // 12. Живые OLED-эмоции лица для всех 21 состояний
    let fc = Pos2::new(
        screen_r.center().x + gaze_px_x * 0.55,
        screen_r.center().y - 1.0 * s + gaze_px_y * 0.65,
    );
    let ex = 10.5 * s;
    let eye_col = c_neon_bright;
    let eye_st = Stroke::new(2.2 * s, eye_col);
    let mouth_st = Stroke::new(1.7 * s, c_neon_main);
    let blush_pink = Color32::from_rgba_unmultiplied(255, 118, 168, (115.0 * alpha) as u8);
    let blink_open = organic_blink_open(inst.anim_time);

    match inst.state {
        MascotState::Sleep => {
            for sx in [-ex, ex] {
                paint_arc(
                    painter,
                    Pos2::new(fc.x + sx, fc.y - 1.0 * s),
                    4.4 * s,
                    3.0 * s,
                    0.15,
                    std::f32::consts::PI - 0.15,
                    8,
                    Stroke::new(2.0 * s, c_neon_main),
                );
            }
            let b_rad = (2.2 + ((inst.anim_time * 1.5).sin() * 0.5 + 0.5) * 1.8) * s;
            painter.circle_stroke(Pos2::new(fc.x + 1.5 * s, fc.y + 6.8 * s), b_rad, Stroke::new(1.3 * s, c_neon_soft));
        }
        MascotState::Happy | MascotState::Wave | MascotState::Stretch => {
            for sx in [-ex, ex] {
                paint_arc(
                    painter,
                    Pos2::new(fc.x + sx, fc.y + 2.0 * s),
                    4.8 * s,
                    4.2 * s,
                    std::f32::consts::PI + 0.2,
                    std::f32::consts::TAU - 0.2,
                    8,
                    eye_st,
                );
                painter.circle_filled(Pos2::new(fc.x + sx * 1.32, fc.y + 4.8 * s), 3.2 * s, blush_pink);
            }
            paint_arc(painter, Pos2::new(fc.x - 2.3 * s, fc.y + 6.2 * s), 2.3 * s, 2.0 * s, 0.1, std::f32::consts::PI - 0.1, 6, mouth_st);
            paint_arc(painter, Pos2::new(fc.x + 2.3 * s, fc.y + 6.2 * s), 2.3 * s, 2.0 * s, 0.1, std::f32::consts::PI - 0.1, 6, mouth_st);
        }
        MascotState::Vibe | MascotState::Headbang => {
            painter.line_segment([Pos2::new(fc.x - ex - 4.4 * s, fc.y - 4.0 * s), Pos2::new(fc.x - ex + 3.4 * s, fc.y)], eye_st);
            painter.line_segment([Pos2::new(fc.x - ex + 3.4 * s, fc.y), Pos2::new(fc.x - ex - 4.4 * s, fc.y + 4.0 * s)], eye_st);
            painter.line_segment([Pos2::new(fc.x + ex + 4.4 * s, fc.y - 4.0 * s), Pos2::new(fc.x + ex - 3.4 * s, fc.y)], eye_st);
            painter.line_segment([Pos2::new(fc.x + ex - 3.4 * s, fc.y), Pos2::new(fc.x + ex + 4.4 * s, fc.y + 4.0 * s)], eye_st);
            for sx in [-ex * 1.35, ex * 1.35] {
                painter.rect_filled(
                    Rect::from_center_size(Pos2::new(fc.x + sx, fc.y + 5.2 * s), Vec2::new(4.4 * s, 2.0 * s)),
                    Rounding::same(1.0 * s),
                    blush_pink,
                );
            }
            let mh = (3.6 + beat_k * 2.8) * s;
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(fc.x, fc.y + 7.2 * s), Vec2::new(7.8 * s, mh)),
                Rounding::same(2.6 * s),
                c_neon_main,
            );
        }
        MascotState::Skip => {
            for sx in [-ex, ex] {
                painter.line_segment(
                    [Pos2::new(fc.x + sx - 4.2 * s, fc.y), Pos2::new(fc.x + sx + 4.2 * s, fc.y)],
                    eye_st,
                );
            }
            let brow_st = Stroke::new(1.4 * s, c_neon_soft);
            painter.line_segment([Pos2::new(fc.x - ex - 3.5 * s, fc.y - 5.2 * s), Pos2::new(fc.x - ex + 3.0 * s, fc.y - 3.8 * s)], brow_st);
            painter.line_segment([Pos2::new(fc.x + ex + 3.5 * s, fc.y - 5.2 * s), Pos2::new(fc.x + ex - 3.0 * s, fc.y - 3.8 * s)], brow_st);
            paint_arc(
                painter,
                Pos2::new(fc.x, fc.y + 8.6 * s),
                3.6 * s,
                2.2 * s,
                std::f32::consts::PI + 0.25,
                std::f32::consts::TAU - 0.25,
                8,
                mouth_st,
            );
        }
        MascotState::Drag | MascotState::Surprised | MascotState::Bounce => {
            if inst.shake_energy > 0.50 || inst.state == MascotState::Bounce {
                let ang = inst.anim_time * 15.0;
                for sx in [-ex, ex] {
                    let ec = Pos2::new(fc.x + sx, fc.y);
                    let dx = ang.cos() * 4.3 * s;
                    let dy = ang.sin() * 4.3 * s;
                    painter.line_segment([Pos2::new(ec.x - dx, ec.y - dy), Pos2::new(ec.x + dx, ec.y + dy)], eye_st);
                    painter.line_segment([Pos2::new(ec.x + dy, ec.y - dx), Pos2::new(ec.x - dy, ec.y + dx)], eye_st);
                }
            } else {
                for sx in [-ex, ex] {
                    painter.circle_stroke(Pos2::new(fc.x + sx, fc.y), 4.4 * s, eye_st);
                    painter.circle_filled(Pos2::new(fc.x + sx, fc.y), 1.6 * s, eye_col);
                }
            }
            let pts = vec![
                Pos2::new(fc.x - 4.2 * s, fc.y + 7.2 * s),
                Pos2::new(fc.x - 1.4 * s, fc.y + 5.6 * s),
                Pos2::new(fc.x + 1.4 * s, fc.y + 8.2 * s),
                Pos2::new(fc.x + 4.2 * s, fc.y + 6.6 * s),
            ];
            painter.add(egui::Shape::line(pts, mouth_st));
        }
        MascotState::Fall | MascotState::Jump => {
            for sx in [-ex, ex] {
                painter.circle_filled(Pos2::new(fc.x + sx, fc.y + 1.0 * s), 3.7 * s, eye_col);
                painter.circle_filled(Pos2::new(fc.x + sx - 1.0 * s, fc.y - 0.2 * s), 1.3 * s, Color32::WHITE);
            }
            painter.circle_stroke(Pos2::new(fc.x, fc.y + 7.4 * s), 2.5 * s, mouth_st);
        }
        MascotState::Sit | MascotState::SitEdge | MascotState::Chill => {
            for sx in [-ex, ex] {
                let eh = (5.4 * blink_open).max(1.5) * s;
                let er = Rect::from_center_size(Pos2::new(fc.x + sx, fc.y + 1.0 * s), Vec2::new(6.8 * s, eh));
                painter.rect_filled(er, Rounding::same(2.8 * s), eye_col);
                painter.line_segment(
                    [Pos2::new(er.left() - 0.6 * s, er.top()), Pos2::new(er.right() + 0.6 * s, er.top())],
                    Stroke::new(1.8 * s, c_shell_dark),
                );
            }
            paint_arc(painter, Pos2::new(fc.x, fc.y + 6.4 * s), 3.4 * s, 2.0 * s, 0.2, std::f32::consts::PI - 0.2, 8, mouth_st);
        }
        _ => {
            let beat_stretch = if inst.state == MascotState::Dance { beat_k * 3.8 * db } else { beat_k * 2.0 };
            let eh = ((9.6 + beat_stretch) * blink_open).clamp(1.6, 13.5) * s;
            let ew = (6.4 + (1.0 - blink_open) * 2.0) * s;
            for sx in [-ex, ex] {
                let ec = Pos2::new(fc.x + sx, fc.y);
                let er = Rect::from_center_size(ec, Vec2::new(ew, eh));
                painter.rect_filled(er, Rounding::same(3.2 * s), eye_col);
                if blink_open > 0.55 {
                    painter.circle_filled(
                        Pos2::new(ec.x - 1.2 * s, ec.y - eh * 0.24),
                        1.55 * s,
                        Color32::from_white_alpha((235.0 * alpha) as u8),
                    );
                }
            }
            if inst.state == MascotState::Dance {
                let open_k = (((mp * 5.2).sin() as f32) * 0.5 + 0.5) * (0.45 + beat_k * 0.45) * db;
                if open_k > 0.42 {
                    painter.rect_filled(
                        Rect::from_center_size(
                            Pos2::new(fc.x, fc.y + 7.2 * s),
                            Vec2::new(5.6 * s, (2.2 + open_k * 2.6) * s),
                        ),
                        Rounding::same(2.0 * s),
                        c_neon_main,
                    );
                } else {
                    paint_arc(painter, Pos2::new(fc.x, fc.y + 6.4 * s), 3.8 * s, 2.3 * s, 0.15, std::f32::consts::PI - 0.15, 8, mouth_st);
                }
            } else {
                paint_arc(painter, Pos2::new(fc.x, fc.y + 6.2 * s), 3.8 * s, 2.2 * s, 0.18, std::f32::consts::PI - 0.18, 8, mouth_st);
            }
        }
    }

    // Аксессуар Пиксельные очки поверх визора (с плавным бликом)
    if accessory == MascotAccessory::PixelGlasses && !is_sleep {
        let g_col = Color32::from_rgba_unmultiplied(12, 14, 22, (238.0 * alpha) as u8);
        let g_rim = c_neon_bright;
        let bridge = Rect::from_center_size(Pos2::new(fc.x, fc.y - 1.2 * s), Vec2::new(7.0 * s, 2.4 * s));
        painter.rect_filled(bridge, Rounding::ZERO, g_col);
        let shimmer = ((inst.anim_time * 0.8).fract() * 1.6 - 0.3).clamp(0.0, 1.0);
        for sx in [-ex, ex] {
            let lens = Rect::from_center_size(Pos2::new(fc.x + sx, fc.y), Vec2::new(13.0 * s, 7.2 * s));
            painter.rect_filled(lens, Rounding::same(1.5 * s), g_col);
            painter.rect_stroke(lens, Rounding::same(1.5 * s), Stroke::new(1.2 * s, g_rim));
            let gx = lens.left() + 1.8 * s + shimmer * 5.2 * s;
            let glint = Rect::from_min_size(Pos2::new(gx, lens.top() + 1.5 * s), Vec2::new(3.0 * s, 2.0 * s));
            painter.rect_filled(glint, Rounding::ZERO, Color32::from_white_alpha((205.0 * alpha) as u8));
        }
    }

    Rect::from_min_max(
        Pos2::new(head_center.x - head_w * 0.68, ant_tip.y - orb_r - 2.0 * s),
        Pos2::new(head_center.x + head_w * 0.68, foot_center.y),
    )
}

/// Отрисовка частиц (♥, ♪, z, !, ✦, ⏭) и облачка реплик (с аккуратным хвостиком и защитой от обрезки)
pub fn paint_effects(
    inst: &MascotBehaviorInstance,
    painter: &egui::Painter,
    head_top: Pos2,
    bounds: Rect,
    cfg: &MascotConfig,
) {
    let pal = active_palette();
    let alpha = cfg.alpha.clamp(0.25, 1.0);

    for p in &inst.particles {
        let t = (p.life / p.max_life).clamp(0.0, 1.0);
        let a = ((1.0 - t) * 235.0 * alpha) as u8;
        let pos = Pos2::new(head_top.x + p.x, head_top.y + p.y);
        let (txt, col, sz) = match p.kind {
            0 => ("♥", Color32::from_rgba_unmultiplied(255, 110, 155, a), 13.0 + t * 2.0),
            1 => ("♪", ThemePalette::ca(pal.accent_neon, a), 13.0),
            2 => ("z", ThemePalette::ca(pal.text_muted, a), 11.0 + t * 4.0),
            3 => ("!", Color32::from_rgba_unmultiplied(255, 196, 72, a), 14.0 + t * 2.0),
            4 => ("✦", ThemePalette::ca(pal.accent_bright, a), 12.0 + t * 2.0),
            _ => ("⏭", ThemePalette::ca(pal.text_muted, a), 11.5),
        };
        painter.text(pos, egui::Align2::CENTER_CENTER, txt, font_bold(sz), col);
    }

    // 1. Приоритетный живой оверлей ИИ / Голоса над головой (работает и без озвучки, и с ней, и на любых спрайт-паках!)
    if let Some(banner) = &inst.ai_banner {
        match banner {
            MascotAiBanner::Listening { label, started } => {
                let el = started.elapsed().as_secs_f32();
                let fi = smoothstep(el / 0.14);
                let ba = (fi * alpha).clamp(0.0, 1.0);
                if ba > 0.03 {
                    let lbl = if label.trim().is_empty() { "Слушаю" } else { label.trim() };
                    let text_g = painter.layout_no_wrap(
                        lbl.to_string(),
                        font_bold(11.2),
                        Color32::from_white_alpha((248.0 * ba) as u8),
                    );
                    let wave_w = 22.0_f32;
                    let pad_x = 11.0_f32;
                    let bw = (pad_x + wave_w + 7.0 + text_g.size().x + pad_x).clamp(96.0, (bounds.width() - 14.0).max(96.0));
                    let bh = 28.0_f32;
                    let cx = head_top
                        .x
                        .clamp(bounds.left() + bw * 0.5 + 6.0, bounds.right() - bw * 0.5 - 6.0);
                    let bot_y = (head_top.y - 10.0 - (1.0 - fi) * 5.0).max(bounds.top() + bh + 6.0);
                    let br = Rect::from_min_size(Pos2::new(cx - bw * 0.5, bot_y - bh), Vec2::new(bw, bh));

                    let cyan = Color32::from_rgba_unmultiplied(100, 232, 255, (235.0 * ba) as u8);
                    let fill_c = ThemePalette::ca(pal.bg_bar, (244.0 * ba) as u8);
                    let pulse_a = (135.0 + 75.0 * (el * 5.5).sin().abs()) * ba;
                    let stroke_c = Color32::from_rgba_unmultiplied(100, 232, 255, pulse_a as u8);

                    paint_soft_shadow(painter, br, Rounding::same(10.0), 0.55 * ba);
                    painter.rect(br, Rounding::same(10.0), fill_c, Stroke::new(1.2_f32, stroke_c));

                    let tx = head_top.x.clamp(br.left() + 14.0, br.right() - 14.0);
                    let tail = vec![
                        Pos2::new(tx - 4.5, br.bottom() - 0.5),
                        Pos2::new(tx + 4.5, br.bottom() - 0.5),
                        Pos2::new(tx, br.bottom() + 5.0),
                    ];
                    painter.add(egui::Shape::convex_polygon(tail, fill_c, Stroke::NONE));

                    // 4 живые полоски звуковой волны
                    let bar_base_x = br.left() + pad_x;
                    let bar_cy = br.center().y;
                    for i in 0..4 {
                        let phase = el * 9.5 + i as f32 * 1.15;
                        let h = 4.5 + (phase.sin() * 0.5 + 0.5) * 9.5;
                        let bx = bar_base_x + i as f32 * 5.2;
                        let bar_r = Rect::from_center_size(Pos2::new(bx + 1.4, bar_cy), Vec2::new(2.8, h));
                        painter.rect_filled(bar_r, Rounding::same(1.4), cyan);
                    }

                    let text_pos = Pos2::new(bar_base_x + wave_w + 6.0, br.center().y - text_g.size().y * 0.5);
                    painter.galley(text_pos, text_g, Color32::WHITE);
                }
            }
            MascotAiBanner::Thinking { started } => {
                let el = started.elapsed().as_secs_f32();
                let fi = smoothstep(el / 0.14);
                let ba = (fi * alpha).clamp(0.0, 1.0);
                if ba > 0.03 {
                    let text_g = painter.layout_no_wrap(
                        "Думаю".to_string(),
                        font_bold(11.2),
                        Color32::from_white_alpha((242.0 * ba) as u8),
                    );
                    let dots_w = 24.0_f32;
                    let pad_x = 11.0_f32;
                    let bw = (pad_x + text_g.size().x + 6.0 + dots_w + pad_x).clamp(92.0, (bounds.width() - 14.0).max(92.0));
                    let bh = 28.0_f32;
                    let cx = head_top
                        .x
                        .clamp(bounds.left() + bw * 0.5 + 6.0, bounds.right() - bw * 0.5 - 6.0);
                    let bot_y = (head_top.y - 10.0 - (1.0 - fi) * 5.0).max(bounds.top() + bh + 6.0);
                    let br = Rect::from_min_size(Pos2::new(cx - bw * 0.5, bot_y - bh), Vec2::new(bw, bh));

                    let fill_c = ThemePalette::ca(pal.bg_bar, (244.0 * ba) as u8);
                    let stroke_c = ThemePalette::ca(pal.accent_neon, (165.0 * ba) as u8);
                    paint_soft_shadow(painter, br, Rounding::same(10.0), 0.55 * ba);
                    painter.rect(br, Rounding::same(10.0), fill_c, Stroke::new(1.1_f32, stroke_c));

                    let tx = head_top.x.clamp(br.left() + 14.0, br.right() - 14.0);
                    let tail = vec![
                        Pos2::new(tx - 4.5, br.bottom() - 0.5),
                        Pos2::new(tx + 4.5, br.bottom() - 0.5),
                        Pos2::new(tx, br.bottom() + 5.0),
                    ];
                    painter.add(egui::Shape::convex_polygon(tail, fill_c, Stroke::NONE));

                    let text_x = br.left() + pad_x;
                    let text_w = text_g.size().x;
                    let text_pos = Pos2::new(text_x, br.center().y - text_g.size().y * 0.5);
                    painter.galley(text_pos, text_g, Color32::WHITE);

                    // 3 прыгающие неоновые точки
                    let dot_start_x = text_x + text_w + 8.0;
                    for i in 0..3 {
                        let hop = ((el * 7.2 - i as f32 * 0.85).sin()).max(0.0);
                        let dc = ThemePalette::ca(pal.accent_bright, ((130.0 + hop * 125.0) * ba) as u8);
                        painter.circle_filled(
                            Pos2::new(dot_start_x + i as f32 * 6.5, br.center().y + 1.5 - hop * 3.8),
                            2.1 + hop * 0.45,
                            dc,
                        );
                    }
                }
            }
            MascotAiBanner::Reply { text, started, duration_sec } => {
                let el = started.elapsed().as_secs_f32();
                let fi = smoothstep(el / 0.18);
                let fo = if inst.voice_listening {
                    1.0_f32
                } else {
                    smoothstep((*duration_sec - el) / 0.35)
                };
                let ba = (fi * fo * alpha).clamp(0.0, 1.0);
                if ba > 0.03 {
                    let max_bw = (bounds.width() - 14.0).clamp(150.0, 304.0);
                    let pad_x = 11.0_f32;
                    let pad_y = 8.0_f32;
                    let wrap_w = (max_bw - pad_x * 2.0).max(110.0);
                    let font = FontId::proportional(11.4);
                    let text_col = Color32::from_white_alpha((246.0 * ba) as u8);

                    // Полный layout задаёт финальный размер облачка (нулевое дёргание при печати!)
                    let full_galley = painter.layout(text.clone(), font.clone(), text_col, wrap_w);
                    let total_chars = text.chars().count();
                    let shown_chars = ((el * 54.0).floor() as usize).clamp(1, total_chars.max(1));
                    let visible_galley = if shown_chars >= total_chars {
                        full_galley.clone()
                    } else {
                        let byte_end = text
                            .char_indices()
                            .nth(shown_chars)
                            .map(|(b, _)| b)
                            .unwrap_or(text.len());
                        let sub = text.get(..byte_end).unwrap_or(text.as_str()).to_string();
                        painter.layout(sub, font, text_col, wrap_w)
                    };

                    let bw = (full_galley.size().x + pad_x * 2.0).clamp(86.0, max_bw);
                    let max_bh = (head_top.y - bounds.top() - 16.0).clamp(44.0, 168.0);
                    let bh = (full_galley.size().y + pad_y * 2.0 + 3.0).clamp(30.0, max_bh);

                    let cx = head_top
                        .x
                        .clamp(bounds.left() + bw * 0.5 + 6.0, bounds.right() - bw * 0.5 - 6.0);
                    let bot_y = (head_top.y - 10.0 - (1.0 - fi) * 6.0).max(bounds.top() + bh + 6.0);
                    let br = Rect::from_min_size(Pos2::new(cx - bw * 0.5, bot_y - bh), Vec2::new(bw, bh));

                    let fill_c = ThemePalette::ca(pal.bg_bar, (246.0 * ba) as u8);
                    let stroke_c = ThemePalette::ca(pal.accent_neon, (155.0 * ba) as u8);
                    paint_soft_shadow(painter, br, Rounding::same(11.0), 0.62 * ba);
                    painter.rect(br, Rounding::same(11.0), fill_c, Stroke::new(1.1_f32, stroke_c));

                    let tx = head_top.x.clamp(br.left() + 14.0, br.right() - 14.0);
                    let tail = vec![
                        Pos2::new(tx - 5.0, br.bottom() - 0.5),
                        Pos2::new(tx + 5.0, br.bottom() - 0.5),
                        Pos2::new(tx, br.bottom() + 5.5),
                    ];
                    painter.add(egui::Shape::convex_polygon(tail, fill_c, Stroke::NONE));

                    let text_clip = br.shrink2(Vec2::new(pad_x - 1.0, pad_y - 1.0));
                    let text_pos = Pos2::new(br.left() + pad_x, br.top() + pad_y);
                    painter.with_clip_rect(text_clip).galley(text_pos, visible_galley, Color32::WHITE);

                    // Тонкая неоновая полоска-таймер чтения по нижнему краю облачка
                    let prog_frac = if inst.voice_listening {
                        0.45 + 0.35 * (el * 4.5).sin().abs()
                    } else {
                        (1.0 - el / duration_sec.max(0.5)).clamp(0.0, 1.0)
                    };
                    let bar_w = (br.width() - 20.0).max(0.0) * prog_frac;
                    if bar_w > 2.0 {
                        let pbar = Rect::from_min_size(
                            Pos2::new(br.left() + 10.0, br.bottom() - 3.2),
                            Vec2::new(bar_w, 1.8),
                        );
                        painter.rect_filled(pbar, Rounding::same(1.0), ThemePalette::ca(pal.accent_neon, (145.0 * ba) as u8));
                    }
                }
            }
        }
    } else if cfg.speech_bubbles {
        if let Some((txt, at, dur)) = &inst.speech {
            let el = at.elapsed().as_secs_f32();
            let fi = smoothstep(el / 0.16);
            let fo = smoothstep((*dur - el) / 0.25);
            let ba = (fi * fo * alpha).clamp(0.0, 1.0);
            if ba > 0.03 {
                let max_bw = (bounds.width() - 16.0).clamp(110.0, 206.0);
                let approx_w = (txt.chars().count() as f32 * 6.5 + 22.0).clamp(64.0, max_bw);
                let cx = head_top
                    .x
                    .clamp(bounds.left() + approx_w * 0.5 + 6.0, bounds.right() - approx_w * 0.5 - 6.0);
                let cy = (head_top.y - 18.0 - (1.0 - fi) * 6.0).max(bounds.top() + 16.0);
                let br = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(approx_w, 24.0));
                let fill_c = ThemePalette::ca(pal.bg_bar, (238.0 * ba) as u8);
                let stroke_c = ThemePalette::ca(pal.accent_neon, (135.0 * ba) as u8);

                paint_soft_shadow(painter, br, Rounding::same(9.0), 0.45 * ba);
                painter.rect(br, Rounding::same(9.0), fill_c, Stroke::new(1.0_f32, stroke_c));
                let tx = head_top.x.clamp(br.left() + 12.0, br.right() - 12.0);
                let tail = vec![
                    Pos2::new(tx - 4.0, br.bottom() - 0.5),
                    Pos2::new(tx + 4.0, br.bottom() - 0.5),
                    Pos2::new(tx, br.bottom() + 4.5),
                ];
                painter.add(egui::Shape::convex_polygon(tail, fill_c, Stroke::NONE));

                painter.text(
                    br.center(),
                    egui::Align2::CENTER_CENTER,
                    txt,
                    FontId::proportional(11.0),
                    Color32::from_white_alpha((245.0 * ba) as u8),
                );
            }
        }
    }
}

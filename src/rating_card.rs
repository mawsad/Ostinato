use crate::models::config_file_path;
use image::{imageops::FilterType, Rgba, RgbaImage};
use std::fs;
use std::time::Duration;

fn blend_px(img: &mut RgbaImage, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
    if a == 0 || x < 0 || y < 0 {
        return;
    }
    let (ux, uy) = (x as u32, y as u32);
    if ux >= img.width() || uy >= img.height() {
        return;
    }
    let dst = img.get_pixel_mut(ux, uy);
    if a == 255 {
        *dst = Rgba([r, g, b, 255]);
        return;
    }
    let alpha = a as f32 / 255.0;
    let inv = 1.0 - alpha;
    dst[0] = (r as f32 * alpha + dst[0] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[1] = (g as f32 * alpha + dst[1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[2] = (b as f32 * alpha + dst[2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[3] = 255;
}

fn fill_rounded_rect(
    img: &mut RgbaImage,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    radius: f32,
    col: (u8, u8, u8, u8),
) {
    let cx0 = x0 as f32 + w as f32 * 0.5;
    let cy0 = y0 as f32 + h as f32 * 0.5;
    let hw = w as f32 * 0.5 - radius;
    let hh = h as f32 * 0.5 - radius;
    for y in y0..(y0 + h) {
        let dy = (y as f32 + 0.5 - cy0).abs() - hh;
        for x in x0..(x0 + w) {
            let dx = (x as f32 + 0.5 - cx0).abs() - hw;
            let outside = dx.max(0.0).hypot(dy.max(0.0));
            let inside = dx.max(dy).min(0.0);
            let sdf = outside + inside - radius;
            if sdf <= 0.75 {
                let cov = (0.75 - sdf).clamp(0.0, 1.0);
                let aa = (col.3 as f32 * cov).round() as u8;
                blend_px(img, x, y, col.0, col.1, col.2, aa);
            }
        }
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_uppercase().next().unwrap_or(' ') {
        'A' | 'А' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' | 'В' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' | 'С' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' | 'Е' | 'Ё' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' | 'Н' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' | 'К' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' | 'М' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' | 'О' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' | 'Р' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' | 'Т' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' | 'Х' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        // Кириллица (уникальные буквы)
        'Б' => [0x1F, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x1E],
        'Г' => [0x1F, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10],
        'Д' => [0x06, 0x0A, 0x0A, 0x0A, 0x0A, 0x1F, 0x11],
        'Ж' => [0x15, 0x15, 0x0E, 0x04, 0x0E, 0x15, 0x15],
        'З' => [0x0E, 0x11, 0x01, 0x06, 0x01, 0x11, 0x0E],
        'И' => [0x11, 0x11, 0x13, 0x15, 0x19, 0x11, 0x11],
        'Й' => [0x0E, 0x00, 0x11, 0x13, 0x15, 0x19, 0x11],
        'Л' => [0x07, 0x09, 0x09, 0x09, 0x09, 0x09, 0x11],
        'П' => [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11],
        'У' => [0x11, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'Ф' => [0x04, 0x0E, 0x15, 0x15, 0x15, 0x0E, 0x04],
        'Ц' => [0x12, 0x12, 0x12, 0x12, 0x12, 0x1F, 0x01],
        'Ч' => [0x11, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x01],
        'Ш' => [0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x1F],
        'Щ' => [0x15, 0x15, 0x15, 0x15, 0x15, 0x1F, 0x01],
        'Ъ' => [0x18, 0x08, 0x08, 0x0E, 0x09, 0x09, 0x0E],
        'Ы' => [0x11, 0x11, 0x11, 0x1D, 0x13, 0x13, 0x1D],
        'Ь' => [0x10, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x1E],
        'Э' => [0x0E, 0x11, 0x01, 0x07, 0x01, 0x11, 0x0E],
        'Ю' => [0x12, 0x15, 0x15, 0x1D, 0x15, 0x15, 0x12],
        'Я' => [0x0F, 0x11, 0x11, 0x0F, 0x05, 0x09, 0x11],
        // Цифры и знаки
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x0E, 0x11, 0x01, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x04],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '-' | '—' | '–' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
        '·' => [0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '\'' => [0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
        _ => [0x00; 7],
    }
}

fn draw_text(img: &mut RgbaImage, x0: i32, y0: i32, text: &str, scale: i32, col: (u8, u8, u8, u8), max_w: i32) {
    let mut x = x0;
    let step = 6 * scale;
    for ch in text.chars() {
        if x + 5 * scale > x0 + max_w {
            break;
        }
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            blend_px(
                                img,
                                x + rx * scale + sx,
                                y0 + ry as i32 * scale + sy,
                                col.0,
                                col.1,
                                col.2,
                                col.3,
                            );
                        }
                    }
                }
            }
        }
        x += step;
    }
}

pub fn render_and_copy_stats_card(
    period_label: &str,
    hero_val: &str,
    hero_unit: &str,
    archetype: &str,
    total_plays: usize,
    unique_artists: usize,
    streak_days: usize,
    top_track_title: &str,
    top_track_artist: &str,
    top_track_cover: &str,
    top_tracks: &[(String, String, usize)],
    top_artists: &[(String, usize)],
    hourly: &[usize; 24],
    accent_rgb: (u8, u8, u8),
) -> Result<String, String> {
    const W: u32 = 1080;
    const H: u32 = 600;
    let mut img = RgbaImage::new(W, H);

    // 1. Премиальный тёмный фон с мягким направленным градиентом
    for y in 0..H {
        let fy = y as f32 / H as f32;
        for x in 0..W {
            let fx = x as f32 / W as f32;
            let d1 = ((fx - 0.14).powi(2) + (fy - 0.18).powi(2)).sqrt();
            let g1 = (-(d1 / 0.48).powi(2)).exp() * 0.22;
            let d2 = ((fx - 0.88).powi(2) + (fy - 0.82).powi(2)).sqrt();
            let g2 = (-(d2 / 0.44).powi(2)).exp() * 0.14;

            let r = (7.0 + fy * 6.0 + (g1 + g2) * accent_rgb.0 as f32).clamp(0.0, 255.0) as u8;
            let g = (9.0 + fy * 8.0 + (g1 + g2) * accent_rgb.1 as f32).clamp(0.0, 255.0) as u8;
            let b = (14.0 + fy * 11.0 + (g1 + g2) * accent_rgb.2 as f32).clamp(0.0, 255.0) as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }

    // 2. Внутренняя матовая карточка + тонкая акцентная линия сверху
    fill_rounded_rect(&mut img, 28, 28, (W - 56) as i32, (H - 56) as i32, 24.0, (15, 18, 26, 215));
    fill_rounded_rect(&mut img, 64, 28, 120, 3, 1.5, (accent_rgb.0, accent_rgb.1, accent_rgb.2, 210));

    // 3. Шапка
    draw_text(&mut img, 64, 56, "OSTINATO REPLAY", 3, (accent_rgb.0, accent_rgb.1, accent_rgb.2, 240), 360);
    draw_text(&mut img, 760, 60, period_label, 2, (160, 170, 190, 220), 260);

    // 4. Главная цифра + архетип + 3 метрики
    draw_text(&mut img, 64, 110, hero_val, 8, (255, 255, 255, 255), 300);
    draw_text(&mut img, 64, 180, hero_unit, 3, (172, 180, 198, 230), 420);
    fill_rounded_rect(&mut img, 64, 218, 260, 32, 10.0, (accent_rgb.0, accent_rgb.1, accent_rgb.2, 36));
    draw_text(&mut img, 78, 227, archetype, 2, (255, 255, 255, 240), 236);

    let meta_s = format!("{} ТРЕКОВ · {} АРТИСТОВ · {} ДН", total_plays, unique_artists, streak_days);
    draw_text(&mut img, 64, 266, &meta_s, 2, (148, 156, 176, 225), 500);

    // 5. Обложка #1 трека справа сверху
    let cov_x = 640i32;
    let cov_y = 104i32;
    let cov_s = 176i32;
    fill_rounded_rect(&mut img, cov_x - 3, cov_y + 8, cov_s + 6, cov_s + 6, 20.0, (0, 0, 0, 120));
    let fetched_cov = if top_track_cover.starts_with("http://") || top_track_cover.starts_with("https://") {
        let client = crate::net_proxy::apply_global_proxy(
            reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(4))
                .user_agent("Ostinato/5.1"),
        )
        .build()
        .ok();
        client
            .and_then(|c| c.get(top_track_cover).send().ok())
            .and_then(|r| r.error_for_status().ok())
            .and_then(|r| r.bytes().ok())
            .and_then(|b| image::load_from_memory(&b).ok())
            .map(|im| im.resize_to_fill(cov_s as u32, cov_s as u32, FilterType::Triangle).to_rgba8())
    } else {
        None
    };
    if let Some(cov_img) = fetched_cov {
        let rad = 18.0_f32;
        let half = cov_s as f32 * 0.5;
        for py in 0..cov_s {
            let dy = (py as f32 + 0.5 - half).abs() - (half - rad);
            for px in 0..cov_s {
                let dx = (px as f32 + 0.5 - half).abs() - (half - rad);
                let sdf = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - rad;
                if sdf <= 0.75 {
                    let cov = (0.75 - sdf).clamp(0.0, 1.0);
                    let src = cov_img.get_pixel(px as u32, py as u32);
                    blend_px(&mut img, cov_x + px, cov_y + py, src[0], src[1], src[2], (cov * 255.0) as u8);
                }
            }
        }
    } else {
        fill_rounded_rect(&mut img, cov_x, cov_y, cov_s, cov_s, 18.0, (24, 28, 40, 255));
    }

    draw_text(&mut img, 836, 114, "ГЛАВНЫЙ ТРЕК", 2, (accent_rgb.0, accent_rgb.1, accent_rgb.2, 230), 190);
    draw_text(&mut img, 836, 148, top_track_title, 3, (255, 255, 255, 255), 192);
    draw_text(&mut img, 836, 186, top_track_artist, 2, (172, 180, 198, 225), 192);

    // 6. Нижняя сетка: Топ-3 трека (слева) + Топ-3 артиста (справа)
    fill_rounded_rect(&mut img, 64, 314, 464, 174, 16.0, (11, 13, 20, 210));
    draw_text(&mut img, 84, 332, "ТОП ТРЕКОВ", 2, (150, 160, 182, 225), 200);
    for (i, (t, a, c)) in top_tracks.iter().take(3).enumerate() {
        let y = 366 + i as i32 * 38;
        let line = format!("0{}  {} - {}", i + 1, t, a);
        draw_text(&mut img, 84, y, &line, 2, (240, 244, 252, 240), 360);
        let cnt_s = format!("{}X", c);
        draw_text(&mut img, 468, y, &cnt_s, 2, (accent_rgb.0, accent_rgb.1, accent_rgb.2, 235), 48);
    }

    fill_rounded_rect(&mut img, 552, 314, 464, 174, 16.0, (11, 13, 20, 210));
    draw_text(&mut img, 572, 332, "ТОП АРТИСТОВ", 2, (150, 160, 182, 225), 220);
    for (i, (a, c)) in top_artists.iter().take(3).enumerate() {
        let y = 366 + i as i32 * 38;
        let line = format!("0{}  {}", i + 1, a);
        draw_text(&mut img, 572, y, &line, 2, (240, 244, 252, 240), 360);
        let cnt_s = format!("{}X", c);
        draw_text(&mut img, 956, y, &cnt_s, 2, (accent_rgb.0, accent_rgb.1, accent_rgb.2, 235), 48);
    }

    // 7. 24-часовая звуковая волна внизу карточки
    let max_h = hourly.iter().copied().max().unwrap_or(1).max(1) as f32;
    for h in 0..24 {
        let ratio = hourly[h] as f32 / max_h;
        let bh = if hourly[h] > 0 { (ratio * 38.0).round().max(6.0) as i32 } else { 3 };
        let bx = 64 + h as i32 * 40;
        let by = 548 - bh;
        let col = if hourly[h] > 0 {
            (accent_rgb.0, accent_rgb.1, accent_rgb.2, (120.0 + ratio * 135.0) as u8)
        } else {
            (255, 255, 255, 24)
        };
        fill_rounded_rect(&mut img, bx, by, 26, bh, 4.0, col);
    }

    let copied = crate::win_sys::copy_rgba_to_clipboard_win32(img.as_raw(), W, H);
    let cards_dir = config_file_path()
        .parent()
        .map(|p| p.join("cards"))
        .unwrap_or_else(|| std::path::PathBuf::from("cards"));
    let _ = fs::create_dir_all(&cards_dir);
    let out_path = cards_dir.join("ostinato_replay.png");
    let _ = img.save(&out_path);

    if copied {
        Ok("Итоги скопированы в буфер (Ctrl+V в Telegram / Discord)".into())
    } else {
        Ok(format!("Итоги сохранены: {}", out_path.display()))
    }
}

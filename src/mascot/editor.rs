use crate::mascot::packs::{
    decode_file_frames_cpu, detect_state_from_stem, find_animation_json_path, is_gif_path,
    is_sprite_file, mascots_dir, natural_cmp, parse_animation_json_mappings, parse_state_name,
    resolve_pack_content_dir, MascotManifest, SHIMEJI_MAPPINGS,
};
use crate::mascot::state::{MascotState, BUILTIN_PROTO_ID};
use crate::models::{c_bg_card, c_bg_hover, c_bg_void, c_neon, c_text_gray, c_text_muted};
use crate::theme::{active_palette, font_bold, paint_radial_glow, paint_soft_shadow, ThemePalette};
use crate::ui_widgets::{
    animate_btn_feel, dark_text_input, hairline_stroke, lerp_color, pill_action_btn,
    section_header, show_nl_tooltip, small_text_btn, smoothstep, wave_filter_chip,
};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, TextureHandle, Vec2};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

struct EditorThumb {
    frames: Vec<(TextureHandle, Option<f32>)>,
    aspect: f32,
    is_gif: bool,
}

impl EditorThumb {
    fn first_tex(&self) -> Option<&TextureHandle> {
        self.frames.first().map(|(t, _)| t)
    }

    fn anim_tex(&self, t: f32, fallback_fps: f32) -> Option<&TextureHandle> {
        if self.frames.len() <= 1 {
            return self.first_tex();
        }
        let def_dt = 1.0 / fallback_fps.clamp(1.0, 20.0);
        let total: f32 = self.frames.iter().map(|(_, d)| d.unwrap_or(def_dt)).sum::<f32>().max(0.04);
        let mut cursor = t % total;
        for (tex, d) in &self.frames {
            let dt = d.unwrap_or(def_dt);
            if cursor <= dt {
                return Some(tex);
            }
            cursor -= dt;
        }
        self.frames.last().map(|(t, _)| t)
    }
}

fn load_editor_thumb(ctx: &egui::Context, key: &str, path: &Path) -> Option<EditorThumb> {
    let is_gif = is_gif_path(path);
    let max_frames = if is_gif { 16 } else { 1 };
    let (decoded, aspect) = decode_file_frames_cpu(key, path, 160, max_frames)?;
    let frames: Vec<(TextureHandle, Option<f32>)> = decoded
        .into_iter()
        .map(|f| {
            let tex = ctx.load_texture(f.key, f.image, egui::TextureOptions::LINEAR);
            (tex, f.delay_sec)
        })
        .collect();
    if frames.is_empty() {
        return None;
    }
    Some(EditorThumb { frames, aspect, is_gif })
}

pub struct MascotFrameEditor {
    pub open: bool,
    pub pack_id: String,
    pub pack_name: String,
    pub fps: f32,
    pub faces_right: bool,
    pub selected_state: MascotState,
    /// 0 = Все, 1 = База, 2 = Музыка, 3 = Физика, 4 = Эмоции
    pub category_filter: u8,
    pub states: HashMap<MascotState, Vec<String>>,
    pub all_files: Vec<String>,
    thumbs: HashMap<String, EditorThumb>,
    pub filter_query: String,
    pub preview_flip: bool,
    pub status_msg: String,
    manifest_extra: HashMap<String, serde_json::Value>,
}

impl Default for MascotFrameEditor {
    fn default() -> Self {
        Self {
            open: false,
            pack_id: String::new(),
            pack_name: String::new(),
            fps: 6.5,
            faces_right: true,
            selected_state: MascotState::Idle,
            category_filter: 0,
            states: HashMap::new(),
            all_files: Vec::new(),
            thumbs: HashMap::new(),
            filter_query: String::new(),
            preview_flip: false,
            status_msg: String::new(),
            manifest_extra: HashMap::new(),
        }
    }
}

impl MascotFrameEditor {
    pub fn close(&mut self) {
        self.open = false;
        self.thumbs.clear();
        self.filter_query.clear();
        self.status_msg.clear();
        self.manifest_extra.clear();
    }

    pub fn open_pack(&mut self, ctx: &egui::Context, pack_id: &str) -> Result<(), String> {
        if pack_id == BUILTIN_PROTO_ID || pack_id.trim().is_empty() {
            return Err("Выберите импортированный спрайт-пак".into());
        }
        let root_dir = mascots_dir().join(pack_id);
        if !root_dir.is_dir() {
            return Err("Папка маскота не найдена на диске".into());
        }
        let content_dir = resolve_pack_content_dir(&root_dir);

        let mut files: Vec<String> = Vec::new();
        if let Ok(rd) = fs::read_dir(&content_dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if is_sprite_file(&p) {
                    if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                        files.push(name.to_string());
                    }
                }
            }
        }
        files.sort_by(|a, b| natural_cmp(a, b));
        if files.is_empty() {
            return Err("В папке маскота нет PNG/WebP/JPG/GIF кадров".into());
        }

        let mut thumbs = HashMap::with_capacity(files.len());
        for (idx, fname) in files.iter().enumerate() {
            let p = content_dir.join(fname);
            let key = format!("msc_ed_{}_{}_{}", pack_id, idx, fname);
            if let Some(th) = load_editor_thumb(ctx, &key, &p) {
                thumbs.insert(fname.clone(), th);
            }
        }

        self.pack_id = pack_id.to_string();
        self.pack_name = pack_id.to_string();
        self.fps = 6.5;
        self.faces_right = true;
        self.selected_state = MascotState::Idle;
        self.category_filter = 0;
        self.states.clear();
        self.all_files = files;
        self.thumbs = thumbs;
        self.filter_query.clear();
        self.preview_flip = false;
        self.status_msg.clear();
        self.manifest_extra.clear();

        let manifest_path = if root_dir.join("manifest.json").is_file() {
            Some(root_dir.join("manifest.json"))
        } else if content_dir.join("manifest.json").is_file() {
            Some(content_dir.join("manifest.json"))
        } else {
            None
        };

        let mut loaded_from_manifest = false;
        if let Some(mp) = manifest_path {
            if let Ok(raw) = fs::read_to_string(&mp) {
                if let Ok(mf) = serde_json::from_str::<MascotManifest>(&raw) {
                    self.manifest_extra = mf.extra;
                    if let Some(nm) = mf.name.filter(|s| !s.trim().is_empty()) {
                        self.pack_name = nm;
                    }
                    if let Some(f) = mf.fps {
                        self.fps = f.clamp(1.0, 20.0);
                    }
                    if let Some(fr) = mf.faces_right {
                        self.faces_right = fr;
                    }
                    for (st_name, list) in mf.states {
                        if let Some(st) = parse_state_name(&st_name) {
                            let valid: Vec<String> = list
                                .into_iter()
                                .filter(|f| self.all_files.iter().any(|x| x == f))
                                .collect();
                            if !valid.is_empty() {
                                self.states.insert(st, valid);
                            }
                        }
                    }
                    loaded_from_manifest = !self.states.is_empty();
                }
            }
        }

        if !loaded_from_manifest {
            if self.has_animation_json() {
                self.auto_assign_animation_json();
            } else if self.has_shimeji_named_files() {
                self.auto_assign_shimeji();
            } else {
                self.auto_assign_by_names();
                if self.states.is_empty() {
                    if let Some(first) = self.all_files.first().cloned() {
                        self.states.insert(MascotState::Idle, vec![first]);
                    }
                }
            }
        }

        self.open = true;
        Ok(())
    }

    fn has_animation_json(&self) -> bool {
        let root_dir = mascots_dir().join(&self.pack_id);
        let content_dir = resolve_pack_content_dir(&root_dir);
        find_animation_json_path(&root_dir, &content_dir).is_some()
    }

    pub fn auto_assign_animation_json(&mut self) {
        let root_dir = mascots_dir().join(&self.pack_id);
        let content_dir = resolve_pack_content_dir(&root_dir);
        let Some(anim_path) = find_animation_json_path(&root_dir, &content_dir) else {
            self.status_msg = "animation.json не найден".into();
            return;
        };
        let Some(mapped) = parse_animation_json_mappings(&root_dir, &content_dir, &anim_path) else {
            self.status_msg = "Не удалось распознать кадры из animation.json".into();
            return;
        };
        self.states.clear();
        self.faces_right = false;
        for (st, frames) in mapped {
            let names: Vec<String> = frames
                .into_iter()
                .map(|(fname, _, _)| fname)
                .filter(|f| self.all_files.iter().any(|x| x == f))
                .collect();
            if !names.is_empty() {
                self.states.insert(st, names);
            }
        }
        self.status_msg = format!(
            "Заполнено из animation.json · {}/{}",
            self.states.len(),
            MascotState::ALL.len()
        );
    }

    fn has_shimeji_named_files(&self) -> bool {
        self.all_files.iter().any(|f| {
            let low = f.to_ascii_lowercase();
            low.starts_with("shime1.") || low.starts_with("shime01.")
        })
    }

    pub fn auto_assign_by_names(&mut self) {
        self.states.clear();
        for fname in &self.all_files {
            let stem = Path::new(fname)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if let Some(st) = detect_state_from_stem(stem) {
                self.states.entry(st).or_default().push(fname.clone());
            }
        }
        self.status_msg = if self.states.is_empty() {
            "По именам файлов действия не определились — выберите кадры вручную".into()
        } else {
            format!(
                "Найдено действий по именам: {} из {}",
                self.states.len(),
                MascotState::ALL.len()
            )
        };
    }

    pub fn auto_assign_shimeji(&mut self) {
        let mut by_num: HashMap<u32, String> = HashMap::new();
        for fname in &self.all_files {
            let stem = Path::new(fname)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let num_opt = stem
                .strip_prefix("shime")
                .and_then(|s| s.parse::<u32>().ok())
                .or_else(|| stem.parse::<u32>().ok());
            if let Some(n) = num_opt {
                by_num.entry(n).or_insert_with(|| fname.clone());
            }
        }
        if by_num.is_empty() {
            self.status_msg = "Нумерованные кадры не найдены".into();
            return;
        }
        self.states.clear();
        self.faces_right = false;
        for &(st, nums) in SHIMEJI_MAPPINGS {
            let list: Vec<String> = nums
                .iter()
                .filter_map(|n| by_num.get(n).cloned())
                .collect();
            if !list.is_empty() {
                self.states.insert(st, list);
            }
        }
        self.status_msg = format!(
            "Заполнено по схеме Shimeji · {}/{}",
            self.states.len(),
            MascotState::ALL.len()
        );
    }

    pub fn save_manifest(&self) -> Result<(), String> {
        let root_dir = mascots_dir().join(&self.pack_id);
        if !root_dir.is_dir() {
            return Err("Папка маскота не найдена".into());
        }
        let mut states_map: HashMap<String, Vec<String>> = HashMap::new();
        for &st in &MascotState::ALL {
            if let Some(list) = self.states.get(&st) {
                if !list.is_empty() {
                    states_map.insert(st.key().to_string(), list.clone());
                }
            }
        }
        if states_map.is_empty() {
            return Err("Назначьте хотя бы один кадр".into());
        }
        let mf = MascotManifest {
            name: Some(if self.pack_name.trim().is_empty() {
                self.pack_id.clone()
            } else {
                self.pack_name.trim().to_string()
            }),
            fps: Some((self.fps * 10.0).round() / 10.0),
            faces_right: Some(self.faces_right),
            states: states_map,
            sheet: None,
            extra: self.manifest_extra.clone(),
        };
        let json = serde_json::to_string_pretty(&mf).map_err(|e| e.to_string())?;
        let dest = root_dir.join("manifest.json");
        fs::write(&dest, json).map_err(|e| format!("Ошибка записи manifest.json: {}", e))?;
        let img_mf = root_dir.join("img").join("manifest.json");
        if img_mf.is_file() {
            let _ = fs::remove_file(img_mf);
        }
        Ok(())
    }

    /// Модальный редактор кадров маскота (21 действие + категории + превью анимированных GIF).
    pub fn render_modal(&mut self, ctx: &egui::Context) -> Option<String> {
        let anim_id = egui::Id::new("mascot_frame_editor_exp");
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let prev = ctx.data(|d| d.get_temp::<f32>(anim_id)).unwrap_or(0.0);
        let target = if self.open { 1.0_f32 } else { 0.0_f32 };
        let spd = if self.open { 20.0_f32 } else { 28.0_f32 };
        let mut anim = prev + (target - prev) * (1.0 - (-dt * spd).exp());
        if (target - anim).abs() < 0.008 {
            anim = target;
        } else {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(anim_id, anim));

        if anim <= 0.005 {
            return None;
        }

        if self.open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close();
            ctx.request_repaint();
            return None;
        }

        let pal = active_palette();
        let screen = ctx.screen_rect();

        let mut bg_clicked = false;
        egui::Area::new(egui::Id::new("mascot_editor_bg"))
            .order(egui::Order::Middle)
            .interactable(self.open)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let resp = ui.interact(screen, ui.id().with("msc_ed_dim"), Sense::click());
                ui.painter().rect_filled(
                    screen,
                    Rounding::ZERO,
                    Color32::from_black_alpha((165.0 * anim) as u8),
                );
                if self.open && resp.clicked() {
                    bg_clicked = true;
                }
            });
        if bg_clicked {
            self.close();
            ctx.request_repaint();
            return None;
        }

        if !self.open {
            return None;
        }

        let modal_w = (screen.width() - 52.0).clamp(650.0, 910.0);
        let modal_h = (screen.height() - 56.0).clamp(480.0, 660.0);
        let mut do_save = false;
        let mut do_close = false;

        egui::Area::new(egui::Id::new("mascot_editor_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, (1.0 - anim) * 16.0))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(pal.bg_panel, (250.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (135.0 * anim) as u8)))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(18.0)
                    .show(ui, |ui| {
                        let inner_w = modal_w - 36.0;
                        let inner_h = modal_h - 36.0;
                        ui.set_width(inner_w);
                        ui.set_height(inner_h);

                        // --- 1. Шапка ---
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Редактор кадров")
                                    .font(font_bold(15.5))
                                    .color(Color32::WHITE),
                            );
                            ui.add_space(4.0);
                            dark_text_input(ui, 138.0, 18.0, &mut self.pack_name, "Имя пака", false, true);
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} файлов · {}/{} действий",
                                    self.all_files.len(),
                                    self.states.len(),
                                    MascotState::ALL.len()
                                ))
                                .size(10.8)
                                .color(c_text_gray()),
                            );

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (xr, xresp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                                if xresp.hovered() {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let (xh, xp, _) = animate_btn_feel(ctx, &xresp, true);
                                let xdr = xr.shrink(xp * 1.0);
                                if xh > 0.02 {
                                    ui.painter().rect_filled(xdr, Rounding::same(8.0), Color32::from_white_alpha((xh * 22.0) as u8));
                                }
                                let xc = xdr.center();
                                let xst = Stroke::new(1.5_f32, lerp_color(c_text_muted(), Color32::WHITE, xh));
                                ui.painter().line_segment([Pos2::new(xc.x - 4.0, xc.y - 4.0), Pos2::new(xc.x + 4.0, xc.y + 4.0)], xst);
                                ui.painter().line_segment([Pos2::new(xc.x + 4.0, xc.y - 4.0), Pos2::new(xc.x - 4.0, xc.y + 4.0)], xst);
                                if xresp.clicked() {
                                    do_close = true;
                                }

                                ui.add_space(6.0);
                                let dir_lbl = if self.faces_right { "→" } else { "←" };
                                if wave_filter_chip(ui, dir_lbl, false) {
                                    self.faces_right = !self.faces_right;
                                }
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(format!("{:.0} fps", self.fps))
                                        .size(10.8)
                                        .color(c_text_muted()),
                                );
                                ui.scope(|ui| {
                                    ui.spacing_mut().slider_width = 72.0;
                                    ui.add(egui::Slider::new(&mut self.fps, 1.0..=16.0).show_value(false));
                                });
                                ui.add_space(6.0);
                                if small_text_btn(ui, "Сброс") {
                                    self.states.clear();
                                    self.status_msg.clear();
                                }
                                if small_text_btn(ui, "Авто") {
                                    if self.has_animation_json() {
                                        self.auto_assign_animation_json();
                                    } else if self.has_shimeji_named_files() {
                                        self.auto_assign_shimeji();
                                    } else {
                                        self.auto_assign_by_names();
                                    }
                                }
                            });
                        });

                        ui.add_space(10.0);

                        // --- 2. Основная двухколоночная область ---
                        let body_h = (inner_h - 86.0).max(260.0);
                        let left_w = 192.0_f32;
                        let right_w = (inner_w - left_w - 14.0).max(340.0);

                        ui.horizontal_top(|ui| {
                            // === ЛЕВАЯ КОЛОНКА: Категории + 21 действие + живое превью ===
                            ui.allocate_ui_with_layout(
                                Vec2::new(left_w, body_h),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                                        for (code, lbl) in [
                                            (0u8, "Все"),
                                            (1, "База"),
                                            (2, "Муз"),
                                            (3, "Физ"),
                                            (4, "Эмо"),
                                        ] {
                                            if wave_filter_chip(ui, lbl, self.category_filter == code) {
                                                self.category_filter = code;
                                                if code != 0 && self.selected_state.category_idx() != code {
                                                    if let Some(&first_st) = MascotState::ALL.iter().find(|s| s.category_idx() == code) {
                                                        self.selected_state = first_st;
                                                    }
                                                }
                                            }
                                        }
                                    });
                                    ui.add_space(6.0);

                                    let list_h = (body_h - 168.0).max(130.0);
                                    egui::ScrollArea::vertical()
                                        .id_salt("msc_ed_states_sc")
                                        .max_height(list_h)
                                        .show(ui, |ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            let pill_slot = ui.painter().add(egui::Shape::Noop);
                                            let mut sel_rect: Option<Rect> = None;

                                            for &st in &MascotState::ALL {
                                                if self.category_filter != 0 && st.category_idx() != self.category_filter {
                                                    continue;
                                                }
                                                let cnt = self.states.get(&st).map(|v| v.len()).unwrap_or(0);
                                                let is_sel = self.selected_state == st;
                                                let (rr, resp) = ui.allocate_exact_size(
                                                    Vec2::new(ui.available_width(), 28.0),
                                                    Sense::click(),
                                                );
                                                if resp.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                                }
                                                show_nl_tooltip(&resp, st.desc_ru());
                                                let (hov_t, prs_t, _) = animate_btn_feel(ctx, &resp, true);
                                                let dr = rr.shrink(prs_t * 0.8);

                                                if is_sel {
                                                    sel_rect = Some(dr);
                                                } else if hov_t > 0.02 {
                                                    ui.painter().rect_filled(
                                                        dr,
                                                        Rounding::same(8.0),
                                                        Color32::from_white_alpha((hov_t * 14.0) as u8),
                                                    );
                                                }

                                                let fg = if is_sel {
                                                    Color32::WHITE
                                                } else {
                                                    lerp_color(c_text_muted(), Color32::WHITE, hov_t)
                                                };
                                                ui.painter().text(
                                                    Pos2::new(dr.left() + 12.0, dr.center().y),
                                                    egui::Align2::LEFT_CENTER,
                                                    st.label_ru(),
                                                    if is_sel { font_bold(11.4) } else { FontId::proportional(11.3) },
                                                    fg,
                                                );

                                                if cnt > 0 {
                                                    let br = Rect::from_center_size(
                                                        Pos2::new(dr.right() - 14.0, dr.center().y),
                                                        Vec2::new(20.0, 16.0),
                                                    );
                                                    ui.painter().rect_filled(
                                                        br,
                                                        Rounding::same(5.5),
                                                        ThemePalette::ca(pal.accent_neon, if is_sel { 175 } else { 58 }),
                                                    );
                                                    ui.painter().text(
                                                        br.center(),
                                                        egui::Align2::CENTER_CENTER,
                                                        cnt.to_string(),
                                                        FontId::proportional(9.6),
                                                        Color32::WHITE,
                                                    );
                                                }

                                                if resp.clicked() {
                                                    self.selected_state = st;
                                                }
                                            }

                                            if let Some(tr) = sel_rect {
                                                let y_id = egui::Id::new("msc_ed_sel_y");
                                                let py = ctx.data(|d| d.get_temp::<f32>(y_id)).unwrap_or(tr.top());
                                                let dy = tr.top() - py;
                                                let cy = if dy.abs() > 0.3 && dy.abs() < 320.0 {
                                                    ctx.request_repaint();
                                                    py + dy * (1.0 - (-dt * 22.0).exp())
                                                } else {
                                                    tr.top()
                                                };
                                                ctx.data_mut(|d| d.insert_temp(y_id, cy));
                                                let sr = Rect::from_min_size(Pos2::new(tr.left(), cy), tr.size());
                                                let bar = Rect::from_min_size(
                                                    Pos2::new(sr.left() + 2.5, sr.top() + 6.0),
                                                    Vec2::new(2.6, sr.height() - 12.0),
                                                );
                                                ui.painter().set(
                                                    pill_slot,
                                                    egui::Shape::Vec(vec![
                                                        egui::Shape::rect_filled(sr, Rounding::same(8.0), ThemePalette::ca(pal.accent_neon, 40)),
                                                        egui::Shape::rect_filled(bar, Rounding::same(1.3), c_neon()),
                                                    ]),
                                                );
                                            }
                                        });

                                    ui.add_space(10.0);
                                    egui::Frame::none()
                                        .fill(c_bg_void())
                                        .stroke(hairline_stroke(12))
                                        .rounding(Rounding::same(12.0))
                                        .inner_margin(8.0)
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            let (pr, presp) = ui.allocate_exact_size(
                                                Vec2::new(ui.available_width(), 112.0),
                                                Sense::click(),
                                            );
                                            if presp.hovered() {
                                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            show_nl_tooltip(&presp, "Клик — отразить превью");
                                            if presp.clicked() {
                                                self.preview_flip = !self.preview_flip;
                                            }

                                            let t_now = ctx.input(|i| i.time) as f32;
                                            let preview_sample = self.states.get(&self.selected_state).and_then(|list| {
                                                if list.is_empty() {
                                                    return None;
                                                }
                                                if list.len() == 1 {
                                                    let th = self.thumbs.get(&list[0])?;
                                                    if th.frames.len() > 1 {
                                                        ctx.request_repaint_after(Duration::from_millis(24));
                                                    }
                                                    let tex = th.anim_tex(t_now, self.fps)?;
                                                    return Some((tex.id(), th.aspect));
                                                }
                                                let idx = ((t_now * self.fps.clamp(1.0, 20.0)).floor() as usize) % list.len();
                                                ctx.request_repaint_after(Duration::from_millis(24));
                                                let th = self.thumbs.get(&list[idx])?;
                                                let tex = th.anim_tex(t_now, self.fps)?;
                                                Some((tex.id(), th.aspect))
                                            });

                                            if let Some((tex_id, asp)) = preview_sample {
                                                paint_radial_glow(ui.painter(), pr.center(), 54.0, pal.accent_neon, 0.16);
                                                let max_h = pr.height() - 10.0;
                                                let max_w = pr.width() - 12.0;
                                                let mut dh = max_h;
                                                let mut dw = dh * asp.clamp(0.35, 2.2);
                                                if dw > max_w {
                                                    dw = max_w;
                                                    dh = dw / asp.clamp(0.35, 2.2);
                                                }
                                                let ir = Rect::from_center_size(pr.center(), Vec2::new(dw, dh));
                                                let (u0, u1) = if self.preview_flip { (1.0, 0.0) } else { (0.0, 1.0) };
                                                ui.painter().image(
                                                    tex_id,
                                                    ir,
                                                    Rect::from_min_max(Pos2::new(u0, 0.0), Pos2::new(u1, 1.0)),
                                                    Color32::WHITE,
                                                );
                                            } else {
                                                ui.painter().text(
                                                    pr.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "Пусто",
                                                    FontId::proportional(11.0),
                                                    c_text_gray(),
                                                );
                                            }
                                        });
                                },
                            );

                            ui.add_space(14.0);

                            // === ПРАВАЯ КОЛОНКА: Цепочка кадров + Сетка архива ===
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, body_h),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    let st = self.selected_state;

                                    egui::Frame::none()
                                        .fill(c_bg_card())
                                        .stroke(hairline_stroke(12))
                                        .rounding(Rounding::same(12.0))
                                        .inner_margin(10.0)
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(st.label_ru())
                                                        .font(font_bold(12.6))
                                                        .color(Color32::WHITE),
                                                );
                                                ui.add_space(6.0);
                                                ui.label(
                                                    egui::RichText::new(st.desc_ru())
                                                        .size(10.4)
                                                        .color(c_text_gray()),
                                                );
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    if self.states.get(&st).map(|v| !v.is_empty()).unwrap_or(false)
                                                        && small_text_btn(ui, "Очистить")
                                                    {
                                                        self.states.remove(&st);
                                                    }
                                                });
                                            });
                                            ui.add_space(6.0);

                                            let assigned = self.states.get(&st).cloned().unwrap_or_default();
                                            if assigned.is_empty() {
                                                let (er, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::hover());
                                                ui.painter().rect_filled(er, Rounding::same(8.0), ThemePalette::ca(pal.bg_void, 130));
                                                ui.painter().text(
                                                    er.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "Выберите кадры или .gif ниже",
                                                    FontId::proportional(10.8),
                                                    c_text_gray(),
                                                );
                                            } else {
                                                let mut swap_req: Option<(usize, usize)> = None;
                                                let mut remove_req: Option<usize> = None;
                                                let ptr_now = ctx.input(|i| i.pointer.hover_pos());
                                                egui::ScrollArea::horizontal()
                                                    .id_salt(("msc_ed_seq_h", st.key()))
                                                    .max_height(80.0)
                                                    .show(ui, |ui| {
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 6.0;
                                                            let total_a = assigned.len();
                                                            for (idx, fname) in assigned.iter().enumerate() {
                                                                let card_w = 64.0_f32;
                                                                let card_h = 74.0_f32;
                                                                let (cr, _) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::hover());
                                                                let is_hov = ptr_now.map(|p| cr.contains(p)).unwrap_or(false);
                                                                let ch = smoothstep(ctx.animate_bool_with_time(
                                                                    ui.id().with(("seq_c_h", st.key(), idx)),
                                                                    is_hov,
                                                                    0.12,
                                                                ));
                                                                let dr = cr.translate(Vec2::new(0.0, -ch * 1.5));
                                                                ui.painter().rect(
                                                                    dr,
                                                                    Rounding::same(9.0),
                                                                    c_bg_void(),
                                                                    Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, (75.0 + ch * 115.0) as u8)),
                                                                );
                                                                if let Some(th) = self.thumbs.get(fname) {
                                                                    if let Some(tex) = th.first_tex() {
                                                                        let mut dh = 48.0_f32;
                                                                        let mut dw = dh * th.aspect.clamp(0.4, 2.0);
                                                                        if dw > 54.0 {
                                                                            dw = 54.0;
                                                                            dh = dw / th.aspect.clamp(0.4, 2.0);
                                                                        }
                                                                        let ir = Rect::from_center_size(
                                                                            Pos2::new(dr.center().x, dr.center().y - ch * 4.0),
                                                                            Vec2::new(dw, dh),
                                                                        );
                                                                        ui.painter().image(
                                                                            tex.id(),
                                                                            ir,
                                                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                                            Color32::WHITE,
                                                                        );
                                                                    }
                                                                }
                                                                ui.painter().text(
                                                                    Pos2::new(dr.left() + 5.0, dr.top() + 8.0),
                                                                    egui::Align2::LEFT_CENTER,
                                                                    format!("{}", idx + 1),
                                                                    FontId::proportional(9.0),
                                                                    c_text_gray(),
                                                                );
                                                                if ch > 0.05 {
                                                                    let by = dr.bottom() - 10.5;
                                                                    let bar_bg = Rect::from_min_max(
                                                                        Pos2::new(dr.left() + 2.0, dr.bottom() - 20.0),
                                                                        Pos2::new(dr.right() - 2.0, dr.bottom() - 2.0),
                                                                    );
                                                                    ui.painter().rect_filled(
                                                                        bar_bg,
                                                                        Rounding::same(6.0),
                                                                        Color32::from_black_alpha((175.0 * ch) as u8),
                                                                    );
                                                                    let draw_mini = |ui: &mut egui::Ui, pos: Pos2, lbl: &str, id_s: (&str, usize), danger: bool| -> bool {
                                                                        let r = Rect::from_center_size(pos, Vec2::new(18.0, 16.0));
                                                                        let resp = ui.interact(r, ui.id().with(id_s), Sense::click());
                                                                        if resp.hovered() {
                                                                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                                                            ui.painter().rect_filled(
                                                                                r,
                                                                                Rounding::same(4.0),
                                                                                if danger {
                                                                                    Color32::from_rgba_unmultiplied(220, 68, 82, 175)
                                                                                } else {
                                                                                    Color32::from_white_alpha(32)
                                                                                },
                                                                            );
                                                                        }
                                                                        ui.painter().text(
                                                                            r.center(),
                                                                            egui::Align2::CENTER_CENTER,
                                                                            lbl,
                                                                            FontId::proportional(10.0),
                                                                            Color32::from_white_alpha((245.0 * ch) as u8),
                                                                        );
                                                                        resp.clicked()
                                                                    };
                                                                    if idx > 0 && draw_mini(ui, Pos2::new(dr.left() + 12.0, by), "‹", ("mv_l", idx), false) {
                                                                        swap_req = Some((idx, idx - 1));
                                                                    }
                                                                    if draw_mini(ui, Pos2::new(dr.center().x, by), "✕", ("rm_f", idx), true) {
                                                                        remove_req = Some(idx);
                                                                    }
                                                                    if idx + 1 < total_a && draw_mini(ui, Pos2::new(dr.right() - 12.0, by), "›", ("mv_r", idx), false) {
                                                                        swap_req = Some((idx, idx + 1));
                                                                    }
                                                                }
                                                            }
                                                        });
                                                    });
                                                if let Some((a, b)) = swap_req {
                                                    if let Some(list) = self.states.get_mut(&st) {
                                                        if a < list.len() && b < list.len() {
                                                            list.swap(a, b);
                                                        }
                                                    }
                                                } else if let Some(ri) = remove_req {
                                                    if let Some(list) = self.states.get_mut(&st) {
                                                        if ri < list.len() {
                                                            list.remove(ri);
                                                        }
                                                    }
                                                }
                                            }
                                        });

                                    ui.add_space(10.0);

                                    ui.horizontal(|ui| {
                                        section_header(ui, "Кадры и GIF");
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            dark_text_input(ui, 152.0, 18.0, &mut self.filter_query, "Поиск...", false, true);
                                        });
                                    });
                                    ui.add_space(6.0);

                                    let q_low = self.filter_query.trim().to_ascii_lowercase();
                                    let grid_h = (ui.available_height() - 2.0).max(120.0);
                                    let cur_assigned = self.states.get(&st).cloned().unwrap_or_default();
                                    let mut add_file: Option<String> = None;
                                    let mut set_only_file: Option<String> = None;

                                    egui::Frame::none()
                                        .fill(ThemePalette::ca(pal.bg_void, 190))
                                        .stroke(hairline_stroke(10))
                                        .rounding(Rounding::same(12.0))
                                        .inner_margin(8.0)
                                        .show(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .id_salt("msc_ed_all_grid_sc")
                                                .max_height(grid_h - 16.0)
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    let tile_w = 78.0_f32;
                                                    let tile_h = 80.0_f32;
                                                    let gap = 7.0_f32;
                                                    let cols = ((ui.available_width() + gap) / (tile_w + gap))
                                                        .floor()
                                                        .max(2.0) as usize;

                                                    let filtered: Vec<&String> = self
                                                        .all_files
                                                        .iter()
                                                        .filter(|f| q_low.is_empty() || f.to_ascii_lowercase().contains(&q_low))
                                                        .collect();

                                                    for (row_i, chunk) in filtered.chunks(cols).enumerate() {
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = gap;
                                                            for (col_i, fname) in chunk.iter().enumerate() {
                                                                let used_cnt = cur_assigned.iter().filter(|x| x.as_str() == fname.as_str()).count();
                                                                let (tr, resp) = ui.allocate_exact_size(
                                                                    Vec2::new(tile_w, tile_h),
                                                                    Sense::click(),
                                                                );
                                                                if resp.hovered() {
                                                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                                                }
                                                                let tip_txt = if let Some(th) = self.thumbs.get(*fname).filter(|t| t.is_gif) {
                                                                    format!("{} · GIF {} кадр. · ЛКМ добавить · ПКМ один", fname, th.frames.len())
                                                                } else {
                                                                    format!("{} · ЛКМ добавить · ПКМ один", fname)
                                                                };
                                                                show_nl_tooltip(&resp, &tip_txt);
                                                                let (ht, pt, ct) = animate_btn_feel(ctx, &resp, true);
                                                                let dr = tr
                                                                    .translate(Vec2::new(0.0, -ht * 2.0))
                                                                    .shrink(pt * 1.4);
                                                                let mut bg = if used_cnt > 0 {
                                                                    lerp_color(c_bg_card(), ThemePalette::ca(pal.accent_neon, 44), 0.55 + ht * 0.35)
                                                                } else {
                                                                    lerp_color(ThemePalette::ca(pal.bg_card, 175), c_bg_hover(), ht)
                                                                };
                                                                if ct > 0.02 {
                                                                    bg = lerp_color(bg, Color32::WHITE, ct * 0.16);
                                                                }
                                                                let brd = if used_cnt > 0 {
                                                                    Stroke::new(1.25_f32, ThemePalette::ca(pal.accent_neon, 190))
                                                                } else if ht > 0.04 {
                                                                    Stroke::new(1.0_f32, Color32::from_white_alpha((ht * 36.0) as u8))
                                                                } else {
                                                                    Stroke::NONE
                                                                };
                                                                ui.painter().rect(dr, Rounding::same(10.0), bg, brd);

                                                                if let Some(th) = self.thumbs.get(*fname) {
                                                                    if let Some(tex) = th.first_tex() {
                                                                        let mut dh = 62.0_f32;
                                                                        let mut dw = dh * th.aspect.clamp(0.4, 2.0);
                                                                        if dw > tile_w - 12.0 {
                                                                            dw = tile_w - 12.0;
                                                                            dh = dw / th.aspect.clamp(0.4, 2.0);
                                                                        }
                                                                        let ir = Rect::from_center_size(dr.center(), Vec2::new(dw, dh));
                                                                        ui.painter().image(
                                                                            tex.id(),
                                                                            ir,
                                                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                                            Color32::WHITE,
                                                                        );
                                                                    }
                                                                    if th.is_gif {
                                                                        let g_bdg = Rect::from_min_size(
                                                                            Pos2::new(dr.left() + 4.0, dr.top() + 4.0),
                                                                            Vec2::new(24.0, 13.0),
                                                                        );
                                                                        ui.painter().rect_filled(
                                                                            g_bdg,
                                                                            Rounding::same(4.0),
                                                                            Color32::from_black_alpha(185),
                                                                        );
                                                                        ui.painter().text(
                                                                            g_bdg.center(),
                                                                            egui::Align2::CENTER_CENTER,
                                                                            "GIF",
                                                                            font_bold(8.2),
                                                                            c_neon(),
                                                                        );
                                                                    }
                                                                }

                                                                if used_cnt > 0 {
                                                                    let bdg = Rect::from_center_size(
                                                                        Pos2::new(dr.right() - 11.0, dr.top() + 11.0),
                                                                        Vec2::new(17.0, 15.0),
                                                                    );
                                                                    ui.painter().rect_filled(bdg, Rounding::same(5.0), c_neon());
                                                                    let txt = if used_cnt == 1 {
                                                                        "✓".to_string()
                                                                    } else {
                                                                        format!("{}", used_cnt)
                                                                    };
                                                                    let lum = 0.299 * pal.accent_neon.0 as f32
                                                                        + 0.587 * pal.accent_neon.1 as f32
                                                                        + 0.114 * pal.accent_neon.2 as f32;
                                                                    let fg = if lum > 175.0 { Color32::from_rgb(14, 15, 20) } else { Color32::WHITE };
                                                                    ui.painter().text(bdg.center(), egui::Align2::CENTER_CENTER, txt, font_bold(9.2), fg);
                                                                }

                                                                if resp.clicked() {
                                                                    add_file = Some((*fname).clone());
                                                                } else if resp.secondary_clicked() {
                                                                    set_only_file = Some((*fname).clone());
                                                                }
                                                                let _ = (row_i, col_i);
                                                            }
                                                        });
                                                        ui.add_space(gap);
                                                    }
                                                });
                                        });

                                    if let Some(f) = add_file {
                                        let entry = self.states.entry(st).or_default();
                                        if entry.len() < 24 {
                                            entry.push(f);
                                        }
                                    } else if let Some(f) = set_only_file {
                                        self.states.insert(st, vec![f]);
                                    }
                                },
                            );
                        });

                        ui.add_space(10.0);

                        // --- 3. Нижняя строка ---
                        ui.horizontal(|ui| {
                            if !self.status_msg.is_empty() {
                                ui.label(egui::RichText::new(&self.status_msg).size(11.0).color(c_text_muted()));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if pill_action_btn(ui, "Сохранить", true) {
                                    do_save = true;
                                }
                                ui.add_space(6.0);
                                if pill_action_btn(ui, "Отмена", false) {
                                    do_close = true;
                                }
                            });
                        });
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(16.0), 0.85 * anim);
            });

        if do_save {
            match self.save_manifest() {
                Ok(()) => {
                    let saved_id = self.pack_id.clone();
                    self.close();
                    ctx.request_repaint();
                    return Some(saved_id);
                }
                Err(e) => {
                    self.status_msg = e;
                }
            }
        } else if do_close {
            self.close();
            ctx.request_repaint();
        }
        None
    }
}

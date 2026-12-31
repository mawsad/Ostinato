use super::{CardMenuTarget, OstinatoApp};
use crate::models::*;
use crate::theme::*;
use crate::ui_widgets::*;
use crate::win_sys::{capture_key_combo, KeyCapture};
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

impl OstinatoApp {
    pub(super) fn modal_exp_ease(ctx: &egui::Context, id_str: &str, is_open: bool) -> f32 {
        let anim_id = egui::Id::new(id_str);
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let prev = ctx.data(|d| d.get_temp::<f32>(anim_id)).unwrap_or(0.0);
        let target = if is_open { 1.0_f32 } else { 0.0_f32 };
        let spd = if is_open { 22.0_f32 } else { 28.0_f32 };
        let mut anim = prev + (target - prev) * (1.0 - (-dt * spd).exp());
        if (target - anim).abs() < 0.008 {
            anim = target;
        } else {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(anim_id, anim));
        anim
    }

    pub(super) fn paint_modal_backdrop(ctx: &egui::Context, id_str: &str, ease: f32) -> bool {
        let mut bg_clicked = false;
        egui::Area::new(egui::Id::new(id_str))
            .order(egui::Order::Middle)
            .fixed_pos(egui::pos2(0.0, 0.0))
            .show(ctx, |ui| {
                let sr = ctx.screen_rect();
                ui.set_min_size(sr.size());
                let resp = ui.interact(sr, ui.id().with("dim_bg"), Sense::click());
                ui.painter().rect_filled(
                    sr,
                    Rounding::ZERO,
                    Color32::from_black_alpha((188.0 * ease) as u8),
                );
                if resp.clicked() {
                    bg_clicked = true;
                }
            });
        bg_clicked
    }

    pub(super) fn render_mix_modal(&mut self, ctx: &egui::Context) {
        let is_open = self.pending_mix_track.is_some();
        let anim = Self::modal_exp_ease(ctx, "mix_modal_anim", is_open);
        if anim <= 0.005 {
            return;
        }
        let Some(track) = self.pending_mix_track.clone() else { return };
        if anim < 0.995 {
            ctx.request_repaint();
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if Self::paint_modal_backdrop(ctx, "mix_modal_bg", anim) {
            close = true;
        }

        let can_ym = track.provider == TrackProvider::Yandex && self.ym_uid.is_some();
        let can_ytm = track.provider == TrackProvider::YouTubeMusic
            && (self.ytm_connected || !self.config.ytm_cookie.trim().is_empty());

        if (self.new_pl_target == TrackProvider::Yandex && !can_ym)
            || (self.new_pl_target == TrackProvider::YouTubeMusic && !can_ytm)
        {
            self.new_pl_target = TrackProvider::Local;
        }

        let mut chosen_src: Option<PlaylistSource> = None;
        let mut create_req: Option<(TrackProvider, String)> = None;
        let y_off = (1.0 - anim) * 10.0;

        egui::Area::new(egui::Id::new("mix_add_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, y_off))
            .show(ctx, |ui| {
                let outer = egui::Frame::none()
                    .fill(ThemePalette::ca(active_palette().bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(active_palette().border_dark, (160.0 * anim) as u8)))
                    .rounding(Rounding::same(14.0))
                    .inner_margin(20.0);
                let fr = outer.show(ui, |ui| {
                    ui.set_width(356.0);
                    ui.label(RichText::new("Добавить в плейлист").font(font_bold(15.0)).color(Color32::WHITE.gamma_multiply(anim)));
                    ui.add_space(4.0);
                    let sub = truncate_ellipsis(&format!("{} — {}", track.artist, track.title), 46);
                    ui.label(RichText::new(sub).size(11.5).color(c_text_gray().gamma_multiply(anim)));
                    ui.add_space(12.0);

                    egui::ScrollArea::vertical().id_salt("mix_modal_sc").max_height(210.0).show(ui, |ui| {
                        if can_ym {
                            let ym_list: Vec<&PlaylistEntry> = self
                                .ym_cloud_playlists
                                .iter()
                                .filter(|p| self.is_playlist_editable(&p.source))
                                .collect();
                            if !ym_list.is_empty() {
                                section_header(ui, "Яндекс Музыка");
                                ui.add_space(4.0);
                                for pl in ym_list {
                                    let lbl = format!("{}  ({})", truncate_ellipsis(&pl.title, 26), truncate_ellipsis(&pl.subtitle, 16));
                                    if full_width_btn(ui, &lbl, 30.0, false) {
                                        chosen_src = Some(pl.source.clone());
                                    }
                                    ui.add_space(4.0);
                                }
                                ui.add_space(6.0);
                            }
                        }

                        if can_ytm {
                            let ytm_list: Vec<&PlaylistEntry> = self
                                .ytm_playlists
                                .iter()
                                .filter(|p| self.is_playlist_editable(&p.source))
                                .collect();
                            if !ytm_list.is_empty() {
                                section_header(ui, "YouTube Music");
                                ui.add_space(4.0);
                                for pl in ytm_list {
                                    let lbl = truncate_ellipsis(&pl.title, 38);
                                    if full_width_btn(ui, &lbl, 30.0, false) {
                                        chosen_src = Some(pl.source.clone());
                                    }
                                    ui.add_space(4.0);
                                }
                                ui.add_space(6.0);
                            }
                        }

                        if !self.custom_playlists.is_empty() {
                            section_header(ui, "Локальные миксы");
                            ui.add_space(4.0);
                            for mx in &self.custom_playlists {
                                let lbl = format!("{}  ({} тр.)", mx.title, mx.tracks.len());
                                if full_width_btn(ui, &lbl, 30.0, false) {
                                    chosen_src = Some(PlaylistSource::CustomMix(mx.id.clone()));
                                }
                                ui.add_space(4.0);
                            }
                        }
                    });

                    ui.add_space(8.0);
                    subtle_divider(ui);
                    ui.add_space(8.0);

                    if can_ym || can_ytm {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Создать в:").size(11.0).color(c_text_gray()));
                            if wave_filter_chip(ui, "Микс", self.new_pl_target == TrackProvider::Local) {
                                self.new_pl_target = TrackProvider::Local;
                            }
                            if can_ym && wave_filter_chip(ui, "Яндекс", self.new_pl_target == TrackProvider::Yandex) {
                                self.new_pl_target = TrackProvider::Yandex;
                            }
                            if can_ytm && wave_filter_chip(ui, "YouTube", self.new_pl_target == TrackProvider::YouTubeMusic) {
                                self.new_pl_target = TrackProvider::YouTubeMusic;
                            }
                        });
                        ui.add_space(6.0);
                    }

                    ui.horizontal(|ui| {
                        let r = dark_text_input(ui, 246.0, 20.0, &mut self.new_mix_name, "Название нового плейлиста...", false, true);
                        let enter_ok = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (pill_action_btn(ui, "Создать", true) || enter_ok) && !self.new_mix_name.trim().is_empty() {
                            let name = self.new_mix_name.clone();
                            self.new_mix_name.clear();
                            create_req = Some((self.new_pl_target, name));
                        }
                    });
                    ui.add_space(8.0);
                    if full_width_btn(ui, "Отмена", 28.0, false) {
                        close = true;
                    }
                });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(14.0), 0.7 * anim);
            });

        if let Some(src) = chosen_src {
            self.add_track_to_platform_playlist(src, track, ctx);
            close = true;
        } else if let Some((target, name)) = create_req {
            self.create_platform_playlist(target, &name, Some(track), ctx);
            close = true;
        }
        if close {
            self.pending_mix_track = None;
        }
    }

    pub(super) fn render_delete_playlist_modal(&mut self, ctx: &egui::Context) {
        let is_open = self.pending_delete_playlist.is_some();
        let anim = Self::modal_exp_ease(ctx, "del_pl_modal_anim", is_open);
        if anim <= 0.005 {
            return;
        }
        let Some(entry) = self.pending_delete_playlist.clone() else { return };
        if anim < 0.995 {
            ctx.request_repaint();
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if Self::paint_modal_backdrop(ctx, "del_pl_modal_bg", anim) {
            close = true;
        }
        let mut confirm = false;

        let plat_name = match &entry.source {
            PlaylistSource::UserPlaylist { .. } => "в Яндекс Музыке",
            PlaylistSource::YtmPlaylist { .. } => "в YouTube Music",
            PlaylistSource::ScPlaylist { .. } => "в SoundCloud",
            PlaylistSource::CustomMix(_) => "локально",
            PlaylistSource::Likes => "",
        };

        egui::Area::new(egui::Id::new("pl_delete_confirm_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, (1.0 - anim) * 10.0))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(active_palette().bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(active_palette().border_dark, (160.0 * anim) as u8)))
                    .rounding(Rounding::same(14.0))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(330.0);
                        ui.label(RichText::new("Удалить плейлист?").font(font_bold(15.5)).color(Color32::WHITE.gamma_multiply(anim)));
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("Плейлист «{}» будет удалён {}.", entry.title, plat_name))
                                .size(12.0)
                                .color(c_text_muted().gamma_multiply(anim)),
                        );
                        ui.add_space(16.0);
                        ui.columns(2, |cols| {
                            if full_width_btn(&mut cols[0], "Отмена", 32.0, false) {
                                close = true;
                            }
                            if full_width_btn(&mut cols[1], "Удалить", 32.0, true) {
                                confirm = true;
                                close = true;
                            }
                        });
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(14.0), 0.7 * anim);
            });

        if confirm {
            self.delete_platform_playlist(entry.source, ctx);
        }
        if close {
            self.pending_delete_playlist = None;
        }
    }

    pub(super) fn render_rename_playlist_modal(&mut self, ctx: &egui::Context) {
        let is_open = self.renaming_playlist.is_some();
        let anim = Self::modal_exp_ease(ctx, "rename_pl_modal_anim", is_open);
        if anim <= 0.005 {
            return;
        }
        let Some((src, mut draft)) = self.renaming_playlist.clone() else { return };
        if anim < 0.995 {
            ctx.request_repaint();
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if Self::paint_modal_backdrop(ctx, "rename_pl_modal_bg", anim) {
            close = true;
        }
        let mut commit = false;

        egui::Area::new(egui::Id::new("pl_rename_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, (1.0 - anim) * 10.0))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(active_palette().bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(active_palette().border_dark, (160.0 * anim) as u8)))
                    .rounding(Rounding::same(14.0))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(340.0);
                        ui.label(RichText::new("Переименовать плейлист").font(font_bold(15.5)).color(Color32::WHITE.gamma_multiply(anim)));
                        ui.add_space(10.0);
                        let r = dark_text_input(ui, 300.0, 22.0, &mut draft, "Новое название...", false, true);
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !draft.trim().is_empty() {
                            commit = true;
                            close = true;
                        }
                        ui.add_space(14.0);
                        ui.columns(2, |cols| {
                            if full_width_btn(&mut cols[0], "Отмена", 32.0, false) {
                                close = true;
                            }
                            if full_width_btn(&mut cols[1], "Сохранить", 32.0, true) && !draft.trim().is_empty() {
                                commit = true;
                                close = true;
                            }
                        });
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(14.0), 0.7 * anim);
            });

        if commit {
            self.rename_platform_playlist(src, draft, ctx);
        } else if !close {
            self.renaming_playlist = Some((src, draft));
        }
        if close {
            self.renaming_playlist = None;
        }
    }

    pub(super) fn render_add_track_to_playlist_modal(&mut self, ctx: &egui::Context) {
        let is_open = self.adding_track_to_playlist.is_some();
        let anim = Self::modal_exp_ease(ctx, "add_tr_modal_anim", is_open);
        if anim <= 0.005 {
            return;
        }
        let Some(entry) = self.adding_track_to_playlist.clone() else { return };
        if anim < 0.995 {
            ctx.request_repaint();
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if Self::paint_modal_backdrop(ctx, "add_tr_modal_bg", anim) {
            close = true;
        }
        let mut picked_track: Option<TrackItem> = None;

        let q_low = self.add_track_search.trim().to_lowercase();
        let filtered_idx: Vec<usize> = self
            .add_track_candidates
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                q_low.is_empty()
                    || contains_ignore_case(&t.title, &q_low)
                    || contains_ignore_case(&t.artist, &q_low)
            })
            .map(|(i, _)| i)
            .take(80)
            .collect();

        egui::Area::new(egui::Id::new("pl_add_track_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, (1.0 - anim) * 10.0))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(active_palette().bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(active_palette().border_dark, (160.0 * anim) as u8)))
                    .rounding(Rounding::same(14.0))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(390.0);
                        ui.label(
                            RichText::new(format!("Добавить трек в «{}»", truncate_ellipsis(&entry.title, 26)))
                                .font(font_bold(15.0))
                                .color(Color32::WHITE.gamma_multiply(anim)),
                        );
                        ui.add_space(8.0);
                        dark_text_input(ui, 350.0, 20.0, &mut self.add_track_search, "Поиск по названию или артисту...", false, true);
                        ui.add_space(10.0);

                        if filtered_idx.is_empty() {
                            ui.label(
                                RichText::new("Подходящие треки не найдены.\nВы также можете добавить любой трек через меню «•••» во время прослушивания.")
                                    .size(11.6)
                                    .color(c_text_gray().gamma_multiply(anim)),
                            );
                        } else {
                            egui::ScrollArea::vertical().id_salt("add_tr_modal_sc").max_height(260.0).show(ui, |ui| {
                                for &idx in &filtered_idx {
                                    let tr = &self.add_track_candidates[idx];
                                    let lbl = format!("{} — {}", tr.artist, tr.title);
                                    if list_item_row(ui, &truncate_ellipsis(&lbl, 46), false) {
                                        picked_track = Some(tr.clone());
                                    }
                                }
                            });
                        }
                        ui.add_space(10.0);
                        if full_width_btn(ui, "Готово", 30.0, false) {
                            close = true;
                        }
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(14.0), 0.7 * anim);
            });

        if let Some(tr) = picked_track {
            self.add_track_to_platform_playlist(entry.source, tr, ctx);
            close = true;
        }
        if close {
            self.adding_track_to_playlist = None;
            self.add_track_search.clear();
            self.add_track_candidates.clear();
        }
    }

    pub(super) fn render_card_context_menu(&mut self, ctx: &egui::Context) {
        if let Some(cur_m) = &self.card_menu_popup {
            self.card_menu_last = Some(cur_m.clone());
        }
        let is_open = self.card_menu_popup.is_some();
        let anim = smoothstep(ctx.animate_bool_with_time(
            egui::Id::new("card_ctx_menu_anim"),
            is_open,
            0.10,
        ));
        if anim <= 0.005 {
            if !is_open {
                self.card_menu_last = None;
            }
            return;
        }
        let Some((target, raw_pos)) = self.card_menu_last.clone() else { return };
        if anim < 0.995 {
            ctx.request_repaint();
        }

        let screen = ctx.screen_rect();
        let menu_w = 228.0;
        let menu_h = 240.0;
        let pos = egui::pos2(
            raw_pos.x.min(screen.right() - menu_w - 10.0).max(screen.left() + 10.0),
            raw_pos.y.min(screen.bottom() - menu_h - 10.0).max(screen.top() + 36.0) + (1.0 - anim) * 7.0,
        );

        let mut close = is_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut menu_rect = egui::Rect::NOTHING;
        let mut act_open_pl: Option<PlaylistEntry> = None;
        let mut act_rename_pl: Option<PlaylistEntry> = None;
        let mut act_cover: Option<(String, Option<u64>)> = None;
        let mut act_reset_cover: Option<String> = None;
        let mut act_add_tr_pl: Option<PlaylistEntry> = None;
        let mut act_del_pl: Option<PlaylistEntry> = None;
        let mut act_unlike_pl: Option<(PlaylistSource, u64, u64, String)> = None;
        let mut act_queue_mix: Option<String> = None;
        let mut act_open_al: Option<AlbumItem> = None;
        let mut act_toggle_al: Option<String> = None;
        let mut act_artist_al: Option<AlbumItem> = None;

        let pal = active_palette();
        egui::Area::new(egui::Id::new("card_ctx_menu"))
            .order(egui::Order::Tooltip)
            .interactable(is_open)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let frame_r = egui::Frame::none()
                    .fill(c_bg_bar().gamma_multiply(anim))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (170.0 * anim) as u8)))
                    .rounding(Rounding::same(12.0))
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.set_width(menu_w - 12.0);
                        match &target {
                            CardMenuTarget::Playlist(entry) => {
                                let editable = self.is_playlist_editable(&entry.source);
                                let cov_key = Self::playlist_cover_key(&entry.source);
                                let has_custom_cov = self.custom_cover_uris.contains_key(&cov_key);
                                let ym_upload_kind = if editable {
                                    if let PlaylistSource::UserPlaylist { kind, .. } = &entry.source {
                                        Some(*kind)
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };

                                if popup_menu_item_ex(ui, 7, "Открыть плейлист", None, false, false, false, anim).clicked() {
                                    act_open_pl = Some(entry.clone());
                                    close = true;
                                }
                                if editable {
                                    if popup_menu_item_ex(ui, 9, "Переименовать", None, false, false, false, anim).clicked() {
                                        act_rename_pl = Some(entry.clone());
                                        close = true;
                                    }
                                    if popup_menu_item_ex(ui, 5, "Добавить трек", None, false, false, false, anim).clicked() {
                                        act_add_tr_pl = Some(entry.clone());
                                        close = true;
                                    }
                                }
                                if popup_menu_item_ex(ui, 13, "Сменить обложку...", None, false, false, false, anim).clicked() {
                                    act_cover = Some((cov_key.clone(), ym_upload_kind));
                                    close = true;
                                }
                                if has_custom_cov {
                                    if popup_menu_item_ex(ui, 1, "Сбросить обложку", None, false, false, false, anim).clicked() {
                                        act_reset_cover = Some(cov_key.clone());
                                        close = true;
                                    }
                                }
                                if let PlaylistSource::CustomMix(mid) = &entry.source {
                                    if popup_menu_item_ex(ui, 3, "Добавить всё в очередь", None, false, false, false, anim).clicked() {
                                        act_queue_mix = Some(mid.clone());
                                        close = true;
                                    }
                                }
                                if editable {
                                    ui.add_space(3.0);
                                    subtle_divider(ui);
                                    ui.add_space(3.0);
                                    if popup_menu_item_ex(ui, 10, "Удалить плейлист", None, false, true, false, anim).clicked() {
                                        act_del_pl = Some(entry.clone());
                                        close = true;
                                    }
                                } else if let PlaylistSource::UserPlaylist { kind, owner_uid: Some(o_uid), title } = &entry.source {
                                    if *kind != 3 && self.ym_uid.is_some() {
                                        ui.add_space(3.0);
                                        subtle_divider(ui);
                                        ui.add_space(3.0);
                                        if popup_menu_item_ex(ui, 10, "Убрать из коллекции", None, false, true, false, anim).clicked() {
                                            act_unlike_pl = Some((entry.source.clone(), *o_uid, *kind, title.clone()));
                                            close = true;
                                        }
                                    }
                                }
                            }
                            CardMenuTarget::Album(al) => {
                                let is_liked = !self.unliked_album_ids.contains(&al.id);
                                let cov_key = Self::album_cover_key(&al.id);
                                let has_custom_cov = self.custom_cover_uris.contains_key(&cov_key);

                                if popup_menu_item_ex(ui, 7, "Открыть альбом", None, false, false, false, anim).clicked() {
                                    act_open_al = Some(al.clone());
                                    close = true;
                                }
                                if popup_menu_item_ex(ui, 8, "Перейти к исполнителю", None, false, false, false, anim).clicked() {
                                    act_artist_al = Some(al.clone());
                                    close = true;
                                }
                                if popup_menu_item_ex(ui, 13, "Сменить обложку...", None, false, false, false, anim).clicked() {
                                    act_cover = Some((cov_key.clone(), None));
                                    close = true;
                                }
                                if has_custom_cov {
                                    if popup_menu_item_ex(ui, 1, "Сбросить обложку", None, false, false, false, anim).clicked() {
                                        act_reset_cover = Some(cov_key.clone());
                                        close = true;
                                    }
                                }
                                ui.add_space(3.0);
                                subtle_divider(ui);
                                ui.add_space(3.0);
                                let lbl = if is_liked { "Убрать из коллекции" } else { "Вернуть в коллекцию" };
                                if popup_menu_item_ex(ui, 11, lbl, None, false, is_liked, !is_liked, anim).clicked() {
                                    act_toggle_al = Some(al.id.clone());
                                    close = true;
                                }
                            }
                        }
                    });
                menu_rect = frame_r.response.rect;
                paint_soft_shadow(ui.painter(), menu_rect, Rounding::same(12.0), 0.65 * anim);
            });

        if is_open && !close && ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !menu_rect.expand(4.0).contains(p) {
                    close = true;
                }
            }
        }

        if let Some(entry) = act_open_pl {
            if let Some(idx) = self.playlists.iter().position(|p| p.source == entry.source) {
                self.select_playlist(idx, ctx);
            }
        } else if let Some(entry) = act_rename_pl {
            self.renaming_playlist = Some((entry.source, entry.title));
        } else if let Some((ckey, ym_kind)) = act_cover {
            self.pick_and_set_custom_cover(ckey, ym_kind, ctx);
        } else if let Some(ckey) = act_reset_cover {
            self.reset_custom_cover(&ckey, ctx);
        } else if let Some(entry) = act_add_tr_pl {
            self.open_add_track_modal(entry);
        } else if let Some(mid) = act_queue_mix {
            if let Some(mx) = self.custom_playlists.iter().find(|m| m.id == mid).cloned() {
                for t in mx.tracks {
                    self.enqueue_last(t);
                }
                self.sync_status = format!("Микс «{}» добавлен в очередь", mx.title);
            }
        } else if let Some(entry) = act_del_pl {
            if matches!(entry.source, PlaylistSource::CustomMix(_)) {
                self.delete_platform_playlist(entry.source, ctx);
            } else {
                self.pending_delete_playlist = Some(entry);
            }
        } else if let Some((src, o_uid, kind, title)) = act_unlike_pl {
            self.unlike_saved_ym_playlist(src, o_uid, kind, title, ctx);
        } else if let Some(al) = act_open_al {
            self.open_library_album(al, ctx);
        } else if let Some(aid) = act_toggle_al {
            self.toggle_library_album_like(&aid);
        } else if let Some(al) = act_artist_al {
            let prov = if al.id.starts_with("ytm_al_") {
                TrackProvider::YouTubeMusic
            } else if al.id.starts_with("sc_pl_") {
                TrackProvider::SoundCloud
            } else {
                TrackProvider::Yandex
            };
            let first_name = al.artist.split(',').next().unwrap_or(&al.artist).trim().to_string();
            self.navigate_to_artist(prov, None, first_name, ctx);
        }

        if close {
            self.card_menu_popup = None;
        }
    }

    pub(super) fn render_artist_picker_popup(&mut self, ctx: &egui::Context) {
        if let Some(cur_a) = &self.artist_picker_popup {
            self.artist_picker_last = Some(cur_a.clone());
        }
        let is_open = self.artist_picker_popup.is_some();
        let anim = smoothstep(ctx.animate_bool_with_time(
            egui::Id::new("feat_picker_anim"),
            is_open,
            0.10,
        ));
        if anim <= 0.005 {
            if !is_open {
                self.artist_picker_last = None;
            }
            return;
        }
        let Some((prov, artists, raw_pos)) = self.artist_picker_last.clone() else { return };
        if anim < 0.995 {
            ctx.request_repaint();
        }

        let screen = ctx.screen_rect();
        let w = 220.0;
        let h = (artists.len() as f32 * 34.0 + 40.0).min(260.0);
        let pos = egui::pos2(
            raw_pos.x.min(screen.right() - w - 10.0).max(screen.left() + 10.0),
            raw_pos.y.min(screen.bottom() - h - 10.0).max(screen.top() + 36.0) + (1.0 - anim) * 7.0,
        );

        let mut close = is_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut chosen: Option<ArtistItem> = None;
        let mut popup_rect = egui::Rect::NOTHING;
        let pal = active_palette();

        egui::Area::new(egui::Id::new("feat_artist_picker"))
            .order(egui::Order::Tooltip)
            .interactable(is_open)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(c_bg_bar().gamma_multiply(anim))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (170.0 * anim) as u8)))
                    .rounding(Rounding::same(12.0))
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.set_width(w - 12.0);
                        ui.add_space(2.0);
                        ui.label(RichText::new("  Выберите исполнителя").size(10.8).color(c_text_gray().gamma_multiply(anim)));
                        ui.add_space(4.0);
                        for a in &artists {
                            if popup_menu_item_ex(ui, 8, &a.name, None, false, false, false, anim).clicked() {
                                chosen = Some(a.clone());
                                close = true;
                            }
                        }
                    });
                popup_rect = fr.response.rect;
                paint_soft_shadow(ui.painter(), popup_rect, Rounding::same(12.0), 0.65 * anim);
            });

        if is_open && !close && ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !popup_rect.expand(4.0).contains(p) {
                    close = true;
                }
            }
        }

        if let Some(a) = chosen {
            let aid = if a.id.is_empty() { None } else { Some(a.id) };
            self.navigate_to_artist(prov, aid, a.name, ctx);
        }
        if close {
            self.artist_picker_popup = None;
        }
    }

    pub(super) fn render_player_more_menu(&mut self, ctx: &egui::Context) {
        let open_id = egui::Id::new("player_more_open_exp");
        let sub_id_key = egui::Id::new("player_more_sub_exp");

        let Some(cur) = self.current_track.clone() else {
            self.player_more_open = false;
            self.player_more_pinned = false;
            self.player_more_sub = 0;
            self.player_more_last_sub = 0;
            self.player_more_leave_at = None;
            self.player_more_sub_leave_at = None;
            ctx.data_mut(|d| {
                d.insert_temp(open_id, 0.0_f32);
                d.insert_temp(sub_id_key, 0.0_f32);
            });
            return;
        };

        // Экспоненциальный ease-out: мгновенный лёгкий старт без "тяжёлой" S-кривой smoothstep
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let prev_open = ctx.data(|d| d.get_temp::<f32>(open_id)).unwrap_or(0.0);
        let target_open = if self.player_more_open { 1.0_f32 } else { 0.0_f32 };
        let open_spd = if self.player_more_open { 28.0_f32 } else { 36.0_f32 };
        let mut open_anim = prev_open + (target_open - prev_open) * (1.0 - (-dt * open_spd).exp());
        if (target_open - open_anim).abs() < 0.012 {
            open_anim = target_open;
        }
        ctx.data_mut(|d| d.insert_temp(open_id, open_anim));

        if open_anim <= 0.004 {
            if !self.player_more_open {
                self.player_more_sub = 0;
                self.player_more_last_sub = 0;
                self.player_more_leave_at = None;
                self.player_more_sub_leave_at = None;
                ctx.data_mut(|d| d.insert_temp(sub_id_key, 0.0_f32));
            }
            return;
        }
        if (target_open - open_anim).abs() > 0.001 {
            ctx.request_repaint();
        }

        let is_wave = self.playback_ctx == PlaybackContext::Wave;
        let is_local = cur.local_path.is_some();
        let can_ym_wave = match cur.provider {
            TrackProvider::Yandex => !self.config.token.trim().is_empty(),
            TrackProvider::YouTubeMusic | TrackProvider::SoundCloud => true,
            TrackProvider::Local => false,
        };
        let artists = cur.resolved_artists();
        let multi_artists = artists.len() > 1;
        let has_album = cur.album_id.is_some();

        let want_sub = self.player_more_open
            && (self.player_more_sub == 1 || (self.player_more_sub == 2 && multi_artists));
        if want_sub {
            self.player_more_last_sub = self.player_more_sub;
        }
        let prev_sub = ctx.data(|d| d.get_temp::<f32>(sub_id_key)).unwrap_or(0.0);
        let target_sub = if want_sub { 1.0_f32 } else { 0.0_f32 };
        let sub_spd = if want_sub { 26.0_f32 } else { 34.0_f32 };
        let mut sub_anim = prev_sub + (target_sub - prev_sub) * (1.0 - (-dt * sub_spd).exp());
        if (target_sub - sub_anim).abs() < 0.012 {
            sub_anim = target_sub;
        }
        ctx.data_mut(|d| d.insert_temp(sub_id_key, sub_anim));
        if (target_sub - sub_anim).abs() > 0.001 {
            ctx.request_repaint();
        }

        let screen = ctx.screen_rect();
        let left_w = 232.0_f32;
        let right_full_w = 216.0_f32;
        let pad = 7.0_f32;
        let div_gap = 11.0_f32 * sub_anim;
        let right_w = right_full_w * sub_anim;
        let panel_w = pad * 2.0 + left_w + div_gap + right_w;
        let expanded_max_w = pad * 2.0 + left_w + 11.0 + right_full_w;

        let mut est_rows = 6.0_f32;
        let mut est_divs = 1.0_f32;
        if can_ym_wave {
            est_rows += 2.0;
            est_divs += 1.0;
        }
        if !is_local {
            est_rows += 1.0;
        }
        if cur.provider == TrackProvider::Yandex {
            est_rows += 1.0;
        }
        if has_album || (!artists.is_empty() && !is_local) {
            est_divs += 1.0;
        }
        if has_album {
            est_rows += 1.0;
        }
        if !is_local && !artists.is_empty() {
            est_rows += 1.0;
        }
        let fallback_h = est_rows * 34.0 + est_divs * 7.0 + pad * 2.0;
        let prev_h_id = egui::Id::new("player_more_measured_h");
        let cached_h = ctx.data(|d| d.get_temp::<f32>(prev_h_id)).unwrap_or(fallback_h);
        let use_h = if (cached_h - fallback_h).abs() < 48.0 { cached_h } else { fallback_h };

        let anchor = self.player_more_anchor;
        let max_mx = (screen.right() - expanded_max_w - 10.0).max(screen.left() + 10.0);
        let mx = (anchor.x - left_w * 0.5).clamp(screen.left() + 10.0, max_mx);
        let base_my = if anchor.y - use_h - 24.0 >= screen.top() + 36.0 {
            anchor.y - use_h - 24.0
        } else {
            (anchor.y + 22.0).min(screen.bottom() - use_h - 10.0)
        };
        let my = base_my + (1.0 - open_anim) * 4.0;

        let mut close = self.player_more_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut unified_rect = egui::Rect::from_min_size(egui::pos2(mx, my), Vec2::new(panel_w, use_h));
        let mut hovered_other_left = false;
        let mut hovered_right_col = false;
        let mut req_sub: Option<u8> = None;

        let mut do_wave_track = false;
        let mut do_dislike = false;
        let mut do_repeat = false;
        let mut do_shuffle = false;
        let mut do_queue = false;
        let mut do_sound = false;
        let mut do_download = false;
        let mut do_toggle_censor = false;
        let mut do_album = false;
        let mut do_artist: Option<ArtistItem> = None;
        let mut do_add_pl: Option<PlaylistSource> = None;
        let mut do_open_mix_modal = false;

        let pal = active_palette();
        let show_sub_kind = if want_sub { self.player_more_sub } else { self.player_more_last_sub };

        egui::Area::new(egui::Id::new("player_more_menu_area"))
            .order(egui::Order::Tooltip)
            .interactable(self.player_more_open)
            .fixed_pos(egui::pos2(mx, my))
            .show(ctx, |ui| {
                let sh_slot = ui.painter().add(egui::Shape::Noop);
                let bg_slot = ui.painter().add(egui::Shape::Noop);
                let div_slot = ui.painter().add(egui::Shape::Noop);

                // --- Левая основная колонка ---
                let left_origin = egui::pos2(mx + pad, my + pad);
                let left_resp = ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(left_origin, Vec2::new(left_w, 600.0))),
                    |ui| {
                        ui.set_width(left_w);
                        ui.spacing_mut().item_spacing.y = 2.0;

                        if can_ym_wave {
                            let r = popup_menu_item_ex(ui, 0, "Моя волна по треку", None, false, false, false, open_anim);
                            if r.hovered() { hovered_other_left = true; }
                            if r.clicked() { do_wave_track = true; close = true; }

                            let r_dis = popup_menu_item_ex(ui, 14, "Не нравится", None, false, false, false, open_anim);
                            if r_dis.hovered() { hovered_other_left = true; }
                            if r_dis.clicked() { do_dislike = true; close = true; }

                            ui.add_space(3.0);
                            subtle_divider(ui);
                            ui.add_space(3.0);
                        }

                        let rep_hint = if is_wave {
                            "Волна"
                        } else {
                            match self.config.repeat {
                                RepeatMode::Off => "Выкл",
                                RepeatMode::All => "Все",
                                RepeatMode::One => "Один",
                            }
                        };
                        let rep_act = !is_wave && self.config.repeat != RepeatMode::Off;
                        let r_rep = popup_menu_item_ex(ui, 1, "Повторять", Some(rep_hint), false, false, rep_act, open_anim);
                        if r_rep.hovered() { hovered_other_left = true; }
                        if r_rep.clicked() && !is_wave { do_repeat = true; }

                        let shuf_act = !is_wave && self.config.shuffle;
                        let shuf_hint = if is_wave { "Волна" } else if shuf_act { "Вкл" } else { "Выкл" };
                        let r_sh = popup_menu_item_ex(ui, 2, "Перемешать", Some(shuf_hint), false, false, shuf_act, open_anim);
                        if r_sh.hovered() { hovered_other_left = true; }
                        if r_sh.clicked() && !is_wave { do_shuffle = true; }

                        let q_hint = if self.user_queue.is_empty() { None } else { Some(self.user_queue.len().to_string()) };
                        let r_q = popup_menu_item_ex(ui, 3, "Открыть очередь", q_hint.as_deref(), false, false, false, open_anim);
                        if r_q.hovered() { hovered_other_left = true; }
                        if r_q.clicked() { do_queue = true; close = true; }

                        let snd_hint = if self.active_vibe.is_active() {
                            Some(self.active_vibe.pill_label())
                        } else if self.config.eq.enabled {
                            Some("EQ".to_string())
                        } else {
                            None
                        };
                        let r_s = popup_menu_item_ex(ui, 4, "Настройки звука", snd_hint.as_deref(), false, false, self.active_vibe.is_active() || self.config.eq.enabled, open_anim);
                        if r_s.hovered() { hovered_other_left = true; }
                        if r_s.clicked() { do_sound = true; close = true; }

                        ui.add_space(3.0);
                        subtle_divider(ui);
                        ui.add_space(3.0);

                        let r_pl = popup_menu_item_ex(ui, 5, "Добавить в плейлист", None, true, false, self.player_more_sub == 1, open_anim);
                        if r_pl.hovered() || r_pl.clicked() {
                            req_sub = Some(1);
                        }

                        if !is_local {
                            let r_dl = popup_menu_item_ex(ui, 6, "Сохранить на диск", None, false, false, false, open_anim);
                            if r_dl.hovered() { hovered_other_left = true; }
                            if r_dl.clicked() { do_download = true; close = true; }
                        }

                        if cur.provider == TrackProvider::Yandex {
                            let ac_player = self.anticensor.is_marked_by_player(&cur);
                            let ac_comm = self.anticensor.is_in_community_db(&cur);
                            let ac_lbl = if ac_player {
                                "Снять пометку цензуры"
                            } else {
                                "Пометить как цензуру"
                            };
                            let ac_hint = if ac_player {
                                Some("В БД")
                            } else if ac_comm {
                                Some("Общая")
                            } else {
                                None
                            };
                            let r_ac = popup_menu_item_ex(
                                ui,
                                16,
                                ac_lbl,
                                ac_hint,
                                false,
                                false,
                                ac_player || ac_comm,
                                open_anim,
                            );
                            if r_ac.hovered() { hovered_other_left = true; }
                            if r_ac.clicked() { do_toggle_censor = true; close = true; }
                        }

                        if has_album || (!artists.is_empty() && !is_local) {
                            ui.add_space(3.0);
                            subtle_divider(ui);
                            ui.add_space(3.0);
                        }

                        if has_album {
                            let r_al = popup_menu_item_ex(ui, 7, "Перейти к альбому", None, false, false, false, open_anim);
                            if r_al.hovered() { hovered_other_left = true; }
                            if r_al.clicked() { do_album = true; close = true; }
                        }

                        if !is_local && !artists.is_empty() {
                            let r_ar = popup_menu_item_ex(ui, 8, "Перейти к исполнителю", None, multi_artists, false, self.player_more_sub == 2, open_anim);
                            if r_ar.hovered() {
                                if multi_artists {
                                    req_sub = Some(2);
                                } else {
                                    hovered_other_left = true;
                                }
                            }
                            if r_ar.clicked() {
                                if multi_artists {
                                    req_sub = Some(2);
                                } else {
                                    do_artist = artists.first().cloned();
                                    close = true;
                                }
                            }
                        }
                    },
                );

                let left_h = left_resp.response.rect.height().max(240.0);
                let panel_h = left_h + pad * 2.0;
                ctx.data_mut(|d| d.insert_temp(prev_h_id, panel_h));

                unified_rect = egui::Rect::from_min_size(egui::pos2(mx, my), Vec2::new(panel_w, panel_h));
                let rnd = Rounding::same(14.0);

                // Лёгкая тень + чистый альфа-фэйд фона (без потемнения gamma_multiply)
                let shadow_shapes = vec![
                    egui::Shape::rect_filled(unified_rect.expand(7.0), Rounding::same(19.0), Color32::from_black_alpha((22.0 * open_anim) as u8)),
                    egui::Shape::rect_filled(unified_rect.expand(3.0), Rounding::same(16.0), Color32::from_black_alpha((38.0 * open_anim) as u8)),
                ];
                let bg_col = Color32::from_rgba_unmultiplied(
                    pal.bg_bar.0,
                    pal.bg_bar.1,
                    pal.bg_bar.2,
                    (248.0 * open_anim) as u8,
                );
                ui.painter().set(sh_slot, egui::Shape::Vec(shadow_shapes));
                ui.painter().set(
                    bg_slot,
                    egui::Shape::Vec(vec![
                        egui::Shape::rect_filled(unified_rect, rnd, bg_col),
                        egui::Shape::rect_stroke(
                            unified_rect,
                            rnd,
                            Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (170.0 * open_anim) as u8)),
                        ),
                    ]),
                );

                // --- Правая интегрированная колонка внутри той же сплошной карточки ---
                if sub_anim > 0.02 && (show_sub_kind == 1 || (show_sub_kind == 2 && multi_artists)) {
                    let sub_a = open_anim * sub_anim;
                    let div_x = mx + pad + left_w + 5.0;
                    ui.painter().set(
                        div_slot,
                        egui::Shape::line_segment(
                            [egui::pos2(div_x, my + pad + 4.0), egui::pos2(div_x, my + pad + left_h - 4.0)],
                            Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (115.0 * sub_a) as u8)),
                        ),
                    );

                    let right_origin = egui::pos2(div_x + 6.0, my + pad);
                    let clip_r = egui::Rect::from_min_size(right_origin, Vec2::new(right_w.max(1.0), left_h))
                        .intersect(ctx.screen_rect());

                    ui.allocate_new_ui(
                        egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(right_origin, Vec2::new(right_full_w, left_h))),
                        |ui| {
                            ui.set_clip_rect(clip_r);
                            ui.set_width(right_full_w);
                            ui.spacing_mut().item_spacing.y = 2.0;

                            let hdr = if show_sub_kind == 1 {
                                "В плейлист"
                            } else {
                                "Исполнители"
                            };
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!("  {}", hdr))
                                    .font(font_bold(11.2))
                                    .color(c_text_gray().gamma_multiply(sub_a)),
                            );
                            ui.add_space(4.0);

                            if show_sub_kind == 1 {
                                let can_ym = cur.provider == TrackProvider::Yandex && self.ym_uid.is_some();
                                let can_ytm = cur.provider == TrackProvider::YouTubeMusic
                                    && (self.ytm_connected || !self.config.ytm_cookie.trim().is_empty());
                                let scroll_max_h = (left_h - 70.0).max(110.0);
                                let mut shown_cnt = 0usize;

                                egui::ScrollArea::vertical()
                                    .id_salt("more_pl_sub_sc")
                                    .max_height(scroll_max_h)
                                    .show(ui, |ui| {
                                        ui.set_width((right_full_w - 4.0).max(170.0));
                                        if can_ym {
                                            for pl in &self.ym_cloud_playlists {
                                                if self.is_playlist_editable(&pl.source) {
                                                    shown_cnt += 1;
                                                    if popup_menu_item_ex(ui, 12, &pl.title, Some("YM"), false, false, false, sub_a).clicked() {
                                                        do_add_pl = Some(pl.source.clone());
                                                        close = true;
                                                    }
                                                }
                                            }
                                        }
                                        if can_ytm {
                                            for pl in &self.ytm_playlists {
                                                if self.is_playlist_editable(&pl.source) {
                                                    shown_cnt += 1;
                                                    if popup_menu_item_ex(ui, 12, &pl.title, Some("YTM"), false, false, false, sub_a).clicked() {
                                                        do_add_pl = Some(pl.source.clone());
                                                        close = true;
                                                    }
                                                }
                                            }
                                        }
                                        for mx_pl in &self.custom_playlists {
                                            shown_cnt += 1;
                                            if popup_menu_item_ex(ui, 12, &mx_pl.title, Some("Микс"), false, false, false, sub_a).clicked() {
                                                do_add_pl = Some(PlaylistSource::CustomMix(mx_pl.id.clone()));
                                                close = true;
                                            }
                                        }
                                        if shown_cnt == 0 {
                                            ui.add_space(6.0);
                                            ui.label(
                                                RichText::new("  Нет подходящих плейлистов")
                                                    .size(11.0)
                                                    .color(c_text_gray().gamma_multiply(sub_a)),
                                            );
                                            ui.add_space(6.0);
                                        }
                                    });
                                ui.add_space(4.0);
                                subtle_divider(ui);
                                ui.add_space(4.0);
                                if popup_menu_item_ex(ui, 5, "Создать новый...", None, false, false, false, sub_a).clicked() {
                                    do_open_mix_modal = true;
                                    close = true;
                                }
                            } else if show_sub_kind == 2 {
                                for a in &artists {
                                    if popup_menu_item_ex(ui, 8, &a.name, None, false, false, false, sub_a).clicked() {
                                        do_artist = Some(a.clone());
                                        close = true;
                                    }
                                }
                            }
                        },
                    );

                    if let Some(p) = ctx.input(|i| i.pointer.hover_pos()) {
                        if clip_r.expand(4.0).contains(p) {
                            hovered_right_col = true;
                        }
                    }
                }
            });

        // Плавная защита подменю при переходе по диагонали (80 мс)
        if let Some(sub_id) = req_sub {
            self.player_more_sub = sub_id;
            self.player_more_sub_leave_at = None;
        } else if hovered_right_col {
            self.player_more_sub_leave_at = None;
        } else if hovered_other_left && self.player_more_sub != 0 {
            let started = *self.player_more_sub_leave_at.get_or_insert_with(Instant::now);
            ctx.request_repaint_after(Duration::from_millis(16));
            if started.elapsed() >= Duration::from_millis(80) {
                self.player_more_sub = 0;
                self.player_more_sub_leave_at = None;
            }
        }

        // Точная геометрия удержания: само меню + сама кнопка ••• + узкий мостик строго над кнопкой (никаких мёртвых зон под плейлистами или сбоку!)
        let btn_zone = egui::Rect::from_center_size(anchor, Vec2::splat(34.0));
        let bridge = if unified_rect.bottom() <= anchor.y {
            egui::Rect::from_min_max(
                egui::pos2(anchor.x - 17.0, unified_rect.bottom() - 2.0),
                egui::pos2(anchor.x + 17.0, anchor.y),
            )
        } else {
            egui::Rect::from_min_max(
                egui::pos2(anchor.x - 17.0, anchor.y),
                egui::pos2(anchor.x + 17.0, unified_rect.top() + 2.0),
            )
        };
        let ptr = ctx.input(|i| i.pointer.hover_pos());
        let inside_any = ptr
            .map(|p| unified_rect.expand(3.0).contains(p) || btn_zone.contains(p) || bridge.contains(p))
            .unwrap_or(false);

        if inside_any {
            self.player_more_leave_at = None;
        } else if self.player_more_open && !self.player_more_pinned {
            let left_at = *self.player_more_leave_at.get_or_insert_with(Instant::now);
            ctx.request_repaint_after(Duration::from_millis(16));
            if left_at.elapsed() >= Duration::from_millis(65) {
                close = true;
            }
        }

        if self.player_more_open && !close && ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                let hit = unified_rect.expand(3.0).contains(p) || btn_zone.contains(p);
                if !hit {
                    close = true;
                }
            }
        }

        if do_wave_track {
            let lbl = format!("В стиле: {}", truncate_ellipsis(&cur.title, 22));
            let st = match cur.provider {
                TrackProvider::YouTubeMusic => {
                    let vid = cur.id.strip_prefix("ytm_").unwrap_or(&cur.id);
                    format!("ytm:track:{}", vid)
                }
                TrackProvider::SoundCloud => {
                    let sid = cur.id.strip_prefix("sc_").unwrap_or(&cur.id);
                    format!("sc:track:{}", sid)
                }
                _ => {
                    let clean_id = cur.id.split(':').next().unwrap_or(&cur.id);
                    format!("track:{}", clean_id)
                }
            };
            self.launch_wave_for_station(st, lbl, ctx);
        } else if do_dislike {
            self.dislike_current_wave_track(ctx);
        } else if do_repeat {
            self.cycle_repeat();
        } else if do_shuffle {
            self.toggle_shuffle();
        } else if do_queue {
            self.active_tab = LeftTab::QueueHistory;
            self.queue_subtab_history = false;
        } else if do_sound {
            self.mascot_edit_mode = false;
            self.active_tab = LeftTab::Sound;
        } else if do_download {
            self.export_current_mp3(ctx);
        } else if do_toggle_censor {
            self.toggle_current_track_censored(ctx);
        } else if do_album {
            self.open_track_album(&cur, ctx);
        } else if let Some(a) = do_artist {
            let aid = if a.id.is_empty() { None } else { Some(a.id) };
            self.navigate_to_artist(cur.provider, aid, a.name, ctx);
        } else if let Some(src) = do_add_pl {
            self.add_track_to_platform_playlist(src, cur, ctx);
        } else if do_open_mix_modal {
            self.pending_mix_track = Some(cur);
        }

        if close {
            self.player_more_open = false;
            self.player_more_pinned = false;
            self.player_more_leave_at = None;
            self.player_more_sub_leave_at = None;
        }
    }

    pub(super) fn hd_avatar_url(raw: &str) -> String {
        if raw.contains("400x400") {
            return raw.replace("400x400", "1000x1000");
        }
        if raw.contains("200x200") {
            return raw.replace("200x200", "1000x1000");
        }
        if raw.contains("=w544-h544") {
            return raw.replace("=w544-h544", "=w900-h900");
        }
        if raw.contains("=s544") {
            return raw.replace("=s544", "=s900");
        }
        raw.to_string()
    }

    pub(super) fn render_avatar_lightbox(&mut self, ctx: &egui::Context) {
        let anim = ctx.animate_bool_with_time(
            egui::Id::new("avatar_lightbox_anim"),
            self.avatar_lightbox_open,
            0.22,
        );
        if anim <= 0.004 {
            if !self.avatar_lightbox_open {
                if let Some((hd_url, _, _)) = self.avatar_lightbox_data.take() {
                    ctx.forget_image(&hd_url);
                    self.pending_ws_trim = true;
                }
            }
            return;
        }
        let Some((hd_url, artist_name, prov_rgb)) = self.avatar_lightbox_data.clone() else {
            self.avatar_lightbox_open = false;
            return;
        };

        ctx.request_repaint();
        let pal = active_palette();
        let ease = smoothstep(anim);
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));

        egui::Area::new(egui::Id::new("artist_avatar_lightbox"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(0.0, 0.0))
            .show(ctx, |ui| {
                let screen_r = ctx.screen_rect();
                ui.set_min_size(screen_r.size());
                ui.set_max_size(screen_r.size());

                // Затемнение фона в стиле Ostinato
                ui.painter().rect_filled(
                    screen_r,
                    Rounding::ZERO,
                    ThemePalette::ca(pal.bg_void, (224.0 * ease) as u8),
                );

                let base_side = (screen_r.height() - 128.0)
                    .min(screen_r.width() - 140.0)
                    .clamp(240.0, 740.0);
                let side = base_side * (0.86 + 0.14 * ease);
                let photo_center = egui::pos2(
                    screen_r.center().x,
                    screen_r.center().y - 12.0 + (1.0 - ease) * 14.0,
                );
                let photo_r = egui::Rect::from_center_size(photo_center, Vec2::splat(side));
                let photo_rnd = Rounding::same(20.0);

                let close_r = egui::Rect::from_min_size(
                    egui::pos2(screen_r.right() - 56.0, screen_r.top() + 20.0),
                    Vec2::splat(36.0),
                );

                // Регистрируем интерактивные зоны в порядке приоритета (кнопка закрытия -> фото -> фон)
                let close_resp = ui.interact(close_r, ui.id().with("av_lb_close"), Sense::click());
                let _photo_resp = ui.interact(photo_r, ui.id().with("av_lb_photo"), Sense::click());
                let bg_resp = ui.interact(screen_r, ui.id().with("av_lb_bg"), Sense::click());

                if close_resp.hovered() || bg_resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                // Мягкое свечение и тень за большим фото
                paint_radial_glow(
                    ui.painter(),
                    photo_r.center(),
                    side * 0.86,
                    prov_rgb,
                    0.50 * ease * pal.glow_strength,
                );
                paint_soft_shadow(ui.painter(), photo_r, photo_rnd, 1.0 * ease);
                paint_neon_glow(
                    ui.painter(),
                    photo_r,
                    photo_rnd,
                    prov_rgb,
                    0.26 * ease * pal.glow_strength,
                );

                // Само HD-фото исполнителя
                paint_uri_image(
                    ui,
                    hd_url,
                    photo_r,
                    photo_rnd,
                    Color32::from_white_alpha((255.0 * ease) as u8),
                );
                ui.painter().rect_stroke(
                    photo_r,
                    photo_rnd,
                    Stroke::new(1.1_f32, ThemePalette::ca(prov_rgb, (75.0 * ease) as u8)),
                );

                // Имя исполнителя и цветная точка сервиса под фото
                let name_font = font_bold(18.5);
                let name_col = Color32::from_white_alpha((245.0 * ease) as u8);
                let name_galley = ui.fonts(|f| f.layout_no_wrap(artist_name, name_font, name_col));
                let name_sz = name_galley.size();
                let name_y = photo_r.bottom() + 26.0;
                let total_w = name_sz.x + 14.0;
                let start_x = photo_r.center().x - total_w * 0.5;
                ui.painter().galley(
                    egui::pos2(start_x, name_y - name_sz.y * 0.5),
                    name_galley,
                    name_col,
                );
                ui.painter().circle_filled(
                    egui::pos2(start_x + name_sz.x + 8.5, name_y + 0.5),
                    3.5,
                    ThemePalette::ca(prov_rgb, (245.0 * ease) as u8),
                );

                // Кнопка закрытия ✕ в правом верхнем углу
                let (hov_t, press_t, _) = animate_btn_feel(ctx, &close_resp, true);
                let dr = close_r.shrink(press_t * 1.4);
                let c_bg = lerp_color(
                    ThemePalette::ca(pal.bg_widget, 185),
                    ThemePalette::ca(pal.bg_hover, 235),
                    hov_t,
                );
                ui.painter().rect(
                    dr,
                    Rounding::same(10.0),
                    c_bg.gamma_multiply(ease),
                    Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (150.0 * ease) as u8)),
                );
                let cc = dr.center();
                let st_col = lerp_color(c_text_muted(), Color32::WHITE, hov_t).gamma_multiply(ease);
                let st = Stroke::new(1.7_f32, st_col);
                ui.painter().line_segment([egui::pos2(cc.x - 5.2, cc.y - 5.2), egui::pos2(cc.x + 5.2, cc.y + 5.2)], st);
                ui.painter().line_segment([egui::pos2(cc.x + 5.2, cc.y - 5.2), egui::pos2(cc.x - 5.2, cc.y + 5.2)], st);

                if close_resp.clicked() || bg_resp.clicked() {
                    close = true;
                }
            });

        if close {
            self.avatar_lightbox_open = false;
        }
    }

    pub(super) fn render_keybinds_modal(&mut self, ctx: &egui::Context) {
        let anim = Self::modal_exp_ease(ctx, "keybinds_modal_exp", self.keybinds_modal_open);
        if anim <= 0.004 {
            return;
        }
        if !self.keybinds_modal_open && anim <= 0.01 {
            return;
        }

        if let Some(action_id) = self.rebinding_action.clone() {
            match capture_key_combo(ctx) {
                KeyCapture::Combo(combo) => {
                    for (sid, sval) in [
                        ("play_pause", &mut self.config.keybinds.play_pause),
                        ("next", &mut self.config.keybinds.next_track),
                        ("prev", &mut self.config.keybinds.prev_track),
                        ("like", &mut self.config.keybinds.like_track),
                        ("wave", &mut self.config.keybinds.shake_wave),
                        ("sleep", &mut self.config.keybinds.sleep_mode),
                        ("shuffle", &mut self.config.keybinds.toggle_shuffle),
                        ("repeat", &mut self.config.keybinds.cycle_repeat),
                        ("vol_up", &mut self.config.keybinds.vol_up),
                        ("vol_down", &mut self.config.keybinds.vol_down),
                        ("voice_ptt", &mut self.config.keybinds.voice_ptt),
                    ] {
                        if sid == action_id.as_str() {
                            *sval = combo.clone();
                        } else if *sval == combo {
                            sval.clear();
                        }
                    }
                    self.rebinding_action = None;
                    self.mark_config_dirty();
                    self.reload_global_hotkeys();
                }
                KeyCapture::Cleared => {
                    for (sid, sval) in [
                        ("play_pause", &mut self.config.keybinds.play_pause),
                        ("next", &mut self.config.keybinds.next_track),
                        ("prev", &mut self.config.keybinds.prev_track),
                        ("like", &mut self.config.keybinds.like_track),
                        ("wave", &mut self.config.keybinds.shake_wave),
                        ("sleep", &mut self.config.keybinds.sleep_mode),
                        ("shuffle", &mut self.config.keybinds.toggle_shuffle),
                        ("repeat", &mut self.config.keybinds.cycle_repeat),
                        ("vol_up", &mut self.config.keybinds.vol_up),
                        ("vol_down", &mut self.config.keybinds.vol_down),
                        ("voice_ptt", &mut self.config.keybinds.voice_ptt),
                    ] {
                        if sid == action_id.as_str() {
                            sval.clear();
                        }
                    }
                    self.rebinding_action = None;
                    self.mark_config_dirty();
                    self.reload_global_hotkeys();
                }
                KeyCapture::Cancelled => {
                    self.rebinding_action = None;
                }
                KeyCapture::None => {}
            }
        }

        let mut close = self.rebinding_action.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if Self::paint_modal_backdrop(ctx, "keybinds_modal_bg", anim) {
            close = true;
        }

        let pal = active_palette();
        let screen = ctx.screen_rect();
        let modal_w = (screen.width() - 64.0).clamp(400.0, 500.0);
        let y_off = (1.0 - anim) * 12.0;
        let mut clear_one: Option<&'static str> = None;
        let mut clear_all = false;

        egui::Area::new(egui::Id::new("ostinato_keybinds_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, y_off))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(pal.bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (85.0 * anim) as u8)))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(modal_w - 40.0);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Горячие клавиши").font(font_bold(16.5)).color(Color32::WHITE));
                                ui.label(
                                    RichText::new("Глобальные комбинации работают даже в свёрнутом окне")
                                        .size(11.2)
                                        .color(c_text_gray()),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if small_text_btn(ui, "Сбросить все") {
                                    clear_all = true;
                                }
                            });
                        });
                        ui.add_space(12.0);

                        let rows: [(&str, &'static str, String); 11] = [
                            ("Пауза / Воспроизведение", "play_pause", self.config.keybinds.play_pause.clone()),
                            ("Следующий трек", "next", self.config.keybinds.next_track.clone()),
                            ("Предыдущий трек", "prev", self.config.keybinds.prev_track.clone()),
                            ("Громкость +5%", "vol_up", self.config.keybinds.vol_up.clone()),
                            ("Громкость -5%", "vol_down", self.config.keybinds.vol_down.clone()),
                            ("Мне нравится", "like", self.config.keybinds.like_track.clone()),
                            ("Обновить волну", "wave", self.config.keybinds.shake_wave.clone()),
                            ("Режим сна", "sleep", self.config.keybinds.sleep_mode.clone()),
                            ("Перемешивание", "shuffle", self.config.keybinds.toggle_shuffle.clone()),
                            ("Повтор", "repeat", self.config.keybinds.cycle_repeat.clone()),
                            ("Голос · Push-to-Talk", "voice_ptt", self.config.keybinds.voice_ptt.clone()),
                        ];

                        egui::ScrollArea::vertical()
                            .id_salt("kb_modal_sc")
                            .max_height((screen.height() * 0.56).clamp(240.0, 420.0))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 5.0;
                                let ptr_now = ctx.input(|i| i.pointer.hover_pos());
                                let t_now = ctx.input(|i| i.time) as f32;
                                for (lbl, id, val) in rows {
                                    let wait = self.rebinding_action.as_deref() == Some(id);
                                    let has_val = !val.trim().is_empty();
                                    let (rr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::hover());
                                    let row_hov = ptr_now.map(|p| rr.contains(p)).unwrap_or(false);
                                    let rh = smoothstep(ctx.animate_bool_with_time(ui.id().with(("kb_rh", id)), row_hov || wait, 0.12));
                                    let row_bg = lerp_color(c_bg_card(), c_bg_hover(), rh * 0.35);
                                    ui.painter().rect_filled(rr, Rounding::same(9.0), row_bg);
                                    ui.painter().text(
                                        egui::pos2(rr.left() + 12.0, rr.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        lbl,
                                        FontId::proportional(12.2),
                                        lerp_color(c_text_pri(), Color32::WHITE, rh * 0.65),
                                    );

                                    let mut right_edge = rr.right() - 8.0;
                                    if has_val && !wait {
                                        let clr_r = egui::Rect::from_center_size(
                                            egui::pos2(right_edge - 11.0, rr.center().y),
                                            Vec2::splat(22.0),
                                        );
                                        let clr_resp = ui.interact(clr_r, ui.id().with(("kb_clr", id)), Sense::click());
                                        if clr_resp.hovered() {
                                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        show_nl_tooltip(&clr_resp, "Убрать бинд");
                                        let (ch, cp, cc) = animate_btn_feel(ctx, &clr_resp, true);
                                        if ch > 0.02 || cc > 0.02 {
                                            ui.painter().circle_filled(
                                                clr_r.center(),
                                                (9.6 - cp * 1.2).max(6.0),
                                                Color32::from_white_alpha((ch * 22.0 + cc * 30.0).min(60.0) as u8),
                                            );
                                        }
                                        let xc = clr_r.center();
                                        let arm = 3.2 - cp * 0.4;
                                        let xst = Stroke::new(1.3_f32, lerp_color(c_text_gray(), Color32::WHITE, ch));
                                        ui.painter().line_segment([egui::pos2(xc.x - arm, xc.y - arm), egui::pos2(xc.x + arm, xc.y + arm)], xst);
                                        ui.painter().line_segment([egui::pos2(xc.x + arm, xc.y - arm), egui::pos2(xc.x - arm, xc.y + arm)], xst);
                                        if clr_resp.clicked() {
                                            clear_one = Some(id);
                                        }
                                        right_edge -= 26.0;
                                    }

                                    let btn_txt = if wait {
                                        "Нажмите клавиши...".to_string()
                                    } else if has_val {
                                        val
                                    } else {
                                        "Назначить".to_string()
                                    };
                                    let btn_w = (btn_txt.chars().count() as f32 * 6.8 + 22.0).clamp(96.0, 178.0);
                                    let br = egui::Rect::from_center_size(
                                        egui::pos2(right_edge - btn_w * 0.5, rr.center().y),
                                        Vec2::new(btn_w, 24.0),
                                    );
                                    let bresp = ui.interact(br, ui.id().with(("kb_btn", id)), Sense::click());
                                    if bresp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    let (bh, bp, bc) = animate_btn_feel(ctx, &bresp, true);
                                    let bdr = br.shrink(bp * 1.1);
                                    let wait_pulse = if wait {
                                        ctx.request_repaint();
                                        0.5 + 0.5 * (t_now * 5.0).sin()
                                    } else {
                                        0.0
                                    };
                                    let mut bg = if wait {
                                        lerp_color(ThemePalette::c(pal.bg_card), ThemePalette::c(pal.accent_neon), 0.22 + wait_pulse * 0.14)
                                    } else if has_val {
                                        lerp_color(ThemePalette::c(pal.bg_void), ThemePalette::c(pal.bg_hover), bh * 0.78)
                                    } else {
                                        lerp_color(ThemePalette::c(pal.bg_widget), ThemePalette::c(pal.bg_hover), bh)
                                    };
                                    if bc > 0.02 {
                                        bg = lerp_color(bg, Color32::WHITE, bc * 0.15);
                                    }
                                    let brd = if wait {
                                        ThemePalette::ca(pal.accent_neon, (175.0 + wait_pulse * 80.0) as u8)
                                    } else {
                                        lerp_color(
                                            ThemePalette::ca(pal.border_dark, 85),
                                            ThemePalette::ca(pal.accent_neon, 155),
                                            bh * 0.75,
                                        )
                                    };
                                    ui.painter().rect_filled(bdr, Rounding::same(7.0), bg);
                                    ui.painter().rect_stroke(bdr, Rounding::same(7.0), Stroke::new(1.0_f32, brd));
                                    ui.painter().text(
                                        bdr.center(),
                                        egui::Align2::CENTER_CENTER,
                                        btn_txt,
                                        if wait || has_val { font_bold(11.0) } else { FontId::proportional(11.0) },
                                        if wait || has_val { Color32::WHITE } else { lerp_color(c_text_muted(), Color32::WHITE, bh) },
                                    );
                                    if bresp.clicked() {
                                        self.rebinding_action = if wait { None } else { Some(id.to_string()) };
                                    }
                                }
                            });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Del — сбросить · Esc — отмена").size(10.6).color(c_text_dark()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if pill_action_btn(ui, "Готово", true) {
                                    close = true;
                                }
                            });
                        });
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(16.0), 0.85 * anim);
            });

        if clear_all {
            self.config.keybinds = Keybinds::default();
            self.rebinding_action = None;
            self.mark_config_dirty();
            self.reload_global_hotkeys();
            self.set_status("Все горячие клавиши сброшены", Some(3));
        } else if let Some(cid) = clear_one {
            for (sid, sval) in [
                ("play_pause", &mut self.config.keybinds.play_pause),
                ("next", &mut self.config.keybinds.next_track),
                ("prev", &mut self.config.keybinds.prev_track),
                ("like", &mut self.config.keybinds.like_track),
                ("wave", &mut self.config.keybinds.shake_wave),
                ("sleep", &mut self.config.keybinds.sleep_mode),
                ("shuffle", &mut self.config.keybinds.toggle_shuffle),
                ("repeat", &mut self.config.keybinds.cycle_repeat),
                ("vol_up", &mut self.config.keybinds.vol_up),
                ("vol_down", &mut self.config.keybinds.vol_down),
                ("voice_ptt", &mut self.config.keybinds.voice_ptt),
            ] {
                if sid == cid {
                    sval.clear();
                }
            }
            self.mark_config_dirty();
            self.reload_global_hotkeys();
        }
        if close {
            self.keybinds_modal_open = false;
            self.rebinding_action = None;
        }
    }

    pub(super) fn render_yt_link_modal(&mut self, ctx: &egui::Context) {
        let anim = Self::modal_exp_ease(ctx, "yt_link_modal_exp", self.yt_link_modal_open);
        if anim <= 0.005 {
            return;
        }
        if anim < 0.995 {
            ctx.request_repaint();
        }
        let mut close = self.yt_link_modal_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if Self::paint_modal_backdrop(ctx, "yt_link_modal_bg", anim) {
            close = true;
        }

        let pal = active_palette();
        let mut do_resolve: Option<bool> = None;
        let mut play_resolved: Option<TrackItem> = None;
        let mut queue_resolved: Option<TrackItem> = None;
        let mut mix_resolved: Option<TrackItem> = None;

        egui::Area::new(egui::Id::new("yt_link_import_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, (1.0 - anim) * 10.0))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(pal.bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (160.0 * anim) as u8)))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(22.0)
                    .show(ui, |ui| {
                        ui.set_width(430.0);
                        ui.horizontal(|ui| {
                            let (dr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            ui.painter().circle_filled(dr.center(), 4.5, ThemePalette::c(TrackProvider::YouTubeMusic.badge_rgb()));
                            ui.label(
                                RichText::new("Встроить видео с YouTube")
                                    .font(font_bold(16.0))
                                    .color(Color32::WHITE.gamma_multiply(anim)),
                            );
                        });
                        ui.add_space(5.0);
                        ui.label(
                            RichText::new("Вставьте ссылку на любое видео или Shorts — звук подключится как обычный трек с эффектами, очередью и миксами.")
                                .size(11.6)
                                .color(c_text_muted().gamma_multiply(anim)),
                        );
                        ui.add_space(12.0);

                        let inp = dark_text_input(
                            ui,
                            386.0,
                            24.0,
                            &mut self.yt_link_input,
                            "https://www.youtube.com/watch?v=... или https://youtu.be/...",
                            false,
                            true,
                        );
                        if inp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.yt_link_busy {
                            do_resolve = Some(true);
                        }

                        ui.add_space(10.0);
                        ui.columns(2, |cols| {
                            let lbl_play = if self.yt_link_busy { "Загрузка..." } else { "Включить сразу" };
                            if full_width_btn(&mut cols[0], lbl_play, 32.0, true) && !self.yt_link_busy {
                                do_resolve = Some(true);
                            }
                            if full_width_btn(&mut cols[1], "Найти как трек", 32.0, false) && !self.yt_link_busy {
                                do_resolve = Some(false);
                            }
                        });

                        if !self.yt_link_error.is_empty() {
                            ui.add_space(8.0);
                            ui.label(RichText::new(&self.yt_link_error).size(11.4).color(Color32::from_rgb(255, 120, 128)));
                        }

                        if let Some(tr) = self.yt_link_result.clone() {
                            ui.add_space(12.0);
                            egui::Frame::none()
                                .fill(c_bg_card())
                                .stroke(hairline_stroke(16))
                                .rounding(Rounding::same(11.0))
                                .inner_margin(10.0)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (cr, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                                        if let Some(u) = &tr.cover_url {
                                            paint_uri_image(ui, cover_url_sized(u, 96), cr, Rounding::same(7.0), Color32::WHITE);
                                        } else {
                                            ui.painter().rect_filled(cr, Rounding::same(7.0), c_bg_void());
                                        }
                                        ui.add_space(8.0);
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(truncate_ellipsis(&tr.title, 34)).font(font_bold(12.5)).color(Color32::WHITE));
                                            ui.label(
                                                RichText::new(format!("{} · {}", truncate_ellipsis(&tr.artist, 26), format_time(tr.duration_sec)))
                                                    .size(11.0)
                                                    .color(c_text_gray()),
                                            );
                                        });
                                    });
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        if pill_action_btn(ui, "Слушать", true) {
                                            play_resolved = Some(tr.clone());
                                        }
                                        if pill_action_btn(ui, "В очередь", false) {
                                            queue_resolved = Some(tr.clone());
                                        }
                                        if pill_action_btn(ui, "В микс", false) {
                                            mix_resolved = Some(tr.clone());
                                        }
                                    });
                                });
                        }

                        ui.add_space(10.0);
                        if full_width_btn(ui, "Закрыть", 28.0, false) {
                            close = true;
                        }
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(16.0), 0.78 * anim);
            });

        if let Some(autoplay) = do_resolve {
            let url = self.yt_link_input.clone();
            self.trigger_yt_link_import(url, autoplay, ctx);
        } else if let Some(tr) = play_resolved {
            self.yt_link_modal_open = false;
            self.set_playback_source("YouTube · Видео");
            self.start_track_from_pool(vec![tr], 0, PlaybackContext::SearchOrArtist, ctx);
        } else if let Some(tr) = queue_resolved {
            self.enqueue_last(tr);
            self.set_status("Видео YouTube добавлено в очередь", Some(3));
        } else if let Some(tr) = mix_resolved {
            self.yt_link_modal_open = false;
            self.pending_mix_track = Some(tr);
        }

        if close {
            self.yt_link_modal_open = false;
        }
    }


    pub(super) fn render_anticensor_share_modal(&mut self, ctx: &egui::Context) {
        let anim = Self::modal_exp_ease(
            ctx,
            "anticensor_share_modal_exp",
            self.anticensor_share_modal_open,
        );
        if anim <= 0.005 {
            return;
        }
        if anim < 0.995 {
            ctx.request_repaint();
        }

        let mut action: u8 = 0; // 1 = close (+10), 2 = never
        if self.anticensor_share_modal_open {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                action = 1;
            }
            if Self::paint_modal_backdrop(ctx, "anticensor_share_modal_bg", anim) {
                action = 1;
            }
        } else {
            let _ = Self::paint_modal_backdrop(ctx, "anticensor_share_modal_bg", anim);
        }

        let pal = active_palette();
        let count = self.anticensor.player_count();

        egui::Area::new(egui::Id::new("anticensor_share_modal"))
            .order(egui::Order::Foreground)
            .interactable(self.anticensor_share_modal_open)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, (1.0 - anim) * 10.0))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(pal.bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(
                        1.0_f32,
                        ThemePalette::ca(pal.border_dark, (165.0 * anim) as u8),
                    ))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(22.0)
                    .show(ui, |ui| {
                        ui.set_width(420.0);
                        ui.horizontal(|ui| {
                            let (dr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            ui.painter().circle_filled(dr.center(), 4.5, c_neon().gamma_multiply(anim));
                            ui.label(
                                RichText::new("Помоги улучшить базу Anti-Censor")
                                    .font(font_bold(15.8))
                                    .color(Color32::WHITE.gamma_multiply(anim)),
                            );
                        });
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "Вы уже пометили {} трек(ов) с цензурой в файле anticensor_db_player.json.\n\n\
                                 Скиньте этот файл лично в Telegram {} — мы добавим ваши находки в общую базу, \
                                 и это поможет всему сообществу Ostinato слушать оригиналы без цензуры.",
                                count,
                                crate::anticensor::SHARE_TG_HANDLE
                            ))
                            .size(12.1)
                            .color(c_text_pri().gamma_multiply(anim)),
                        );

                        ui.add_space(14.0);
                        ui.columns(2, |cols| {
                            if full_width_btn(&mut cols[0], "Открыть @anymawsad", 32.0, true) {
                                let _ = open::that(crate::anticensor::SHARE_TG_URL);
                            }
                            if full_width_btn(&mut cols[1], "Показать файл БД", 32.0, false) {
                                crate::anticensor::reveal_player_db_in_explorer();
                            }
                        });

                        ui.add_space(12.0);
                        subtle_divider(ui);
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            if small_text_btn(ui, "Никогда не показывать") {
                                action = 2;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if pill_action_btn(ui, "Закрыть", false) {
                                    action = 1;
                                }
                            });
                        });
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(16.0), 0.78 * anim);
            });

        if self.anticensor_share_modal_open {
            match action {
                1 => self.dismiss_anticensor_share_modal(false),
                2 => self.dismiss_anticensor_share_modal(true),
                _ => {}
            }
        }
    }

    pub(super) fn render_ny_greeting_modal(&mut self, ctx: &egui::Context) {
        let anim = Self::modal_exp_ease(ctx, "ny_greeting_modal_exp", self.ny_greeting_open);
        if anim <= 0.005 {
            return;
        }
        if self.ny_greeting_open {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if anim < 0.995 {
            ctx.request_repaint();
        }

        let mut action: u8 = 0; // 1 = close, 2 = apply NY theme & close
        if self.ny_greeting_open {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                action = 1;
            }
            if Self::paint_modal_backdrop(ctx, "ny_greeting_modal_bg", anim) {
                action = 1;
            }
        } else {
            let _ = Self::paint_modal_backdrop(ctx, "ny_greeting_modal_bg", anim);
        }

        let pal = active_palette();
        let t_now = ctx.input(|i| i.time) as f32;
        let yr = self.ny_greeting_year;
        let already_ny = self.config.active_theme == crate::theme::NEW_YEAR_THEME_NAME;
        let gold_rgb = (255u8, 214u8, 128u8);
        let crimson_rgb = (238u8, 72u8, 92u8);
        let pine_rgb = (38u8, 156u8, 108u8);

        egui::Area::new(egui::Id::new("ny_greeting_modal"))
            .order(egui::Order::Foreground)
            .interactable(self.ny_greeting_open)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, (1.0 - anim) * 12.0))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(pal.bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(
                        1.15_f32,
                        ThemePalette::ca(gold_rgb, (135.0 * anim) as u8),
                    ))
                    .rounding(Rounding::same(18.0))
                    .inner_margin(24.0)
                    .show(ui, |ui| {
                        ui.set_width(418.0);

                        // Декоративная ёлочка и сияние в шапке
                        let (hero_r, _) = ui.allocate_exact_size(Vec2::new(418.0, 58.0), Sense::hover());
                        let hp = ui.painter();
                        let cx = hero_r.center().x;
                        let cy = hero_r.center().y + 4.0;

                        // Мягкое золотисто-рубиновое свечение
                        paint_radial_glow(hp, egui::pos2(cx, cy), 46.0, gold_rgb, 0.22 * anim);
                        paint_radial_glow(hp, egui::pos2(cx - 26.0, cy + 4.0), 34.0, crimson_rgb, 0.16 * anim);

                        // Минималистичная векторная ёлочка из 3 ярусов + золотая звезда
                        let pine_col = ThemePalette::ca(pine_rgb, (235.0 * anim) as u8);
                        let pine_hi = ThemePalette::ca((62, 186, 132), (235.0 * anim) as u8);
                        let gold_col = ThemePalette::ca(gold_rgb, (250.0 * anim) as u8);
                        let red_col = ThemePalette::ca(crimson_rgb, (240.0 * anim) as u8);

                        hp.rect_filled(
                            egui::Rect::from_center_size(egui::pos2(cx, cy + 20.0), Vec2::new(5.0, 7.0)),
                            Rounding::same(1.5),
                            ThemePalette::ca((140, 96, 66), (220.0 * anim) as u8),
                        );
                        hp.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(cx, cy - 3.0),
                                egui::pos2(cx - 19.0, cy + 17.5),
                                egui::pos2(cx + 19.0, cy + 17.5),
                            ],
                            pine_col,
                            Stroke::NONE,
                        ));
                        hp.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(cx, cy - 12.0),
                                egui::pos2(cx - 15.0, cy + 6.5),
                                egui::pos2(cx + 15.0, cy + 6.5),
                            ],
                            pine_hi,
                            Stroke::NONE,
                        ));
                        hp.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(cx, cy - 21.0),
                                egui::pos2(cx - 10.5, cy - 4.5),
                                egui::pos2(cx + 10.5, cy - 4.5),
                            ],
                            pine_col,
                            Stroke::NONE,
                        ));

                        let tw1 = 0.65 + 0.35 * (t_now * 3.2).sin();
                        let tw2 = 0.65 + 0.35 * (t_now * 3.2 + 2.1).sin();
                        let tw3 = 0.65 + 0.35 * (t_now * 3.2 + 4.2).sin();
                        hp.circle_filled(egui::pos2(cx - 5.5, cy - 5.0), 2.1, red_col.gamma_multiply(tw1));
                        hp.circle_filled(egui::pos2(cx + 6.5, cy + 2.5), 2.2, gold_col.gamma_multiply(tw2));
                        hp.circle_filled(egui::pos2(cx - 8.5, cy + 11.5), 2.3, gold_col.gamma_multiply(tw3));
                        hp.circle_filled(egui::pos2(cx + 9.0, cy + 12.5), 2.1, red_col.gamma_multiply(tw1));
                        let star_r = 4.2 + 0.6 * (t_now * 2.6).sin();
                        hp.circle_filled(egui::pos2(cx, cy - 22.5), star_r, gold_col);

                        ui.add_space(6.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(format!("С Новым {} годом!", yr))
                                    .font(font_bold(20.0))
                                    .color(Color32::WHITE.gamma_multiply(anim)),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(
                                    "Спасибо, что слушаете музыку вместе с Ostinato.
                                     Пусть в новом году всегда находятся любимые треки,
                                     вайб попадает в настроение, а рядом будут свои люди!",
                                )
                                .size(12.4)
                                .color(c_text_pri().gamma_multiply(anim)),
                            );
                        });

                        ui.add_space(16.0);
                        if already_ny {
                            if full_width_btn(ui, "Спасибо, к музыке", 34.0, true) {
                                action = 1;
                            }
                        } else {
                            ui.columns(2, |cols| {
                                if full_width_btn(&mut cols[0], "Новогодняя тема", 34.0, true) {
                                    action = 2;
                                }
                                if full_width_btn(&mut cols[1], "К музыке", 34.0, false) {
                                    action = 1;
                                }
                            });
                        }
                    });

                let card_r = fr.response.rect;
                paint_soft_shadow(ui.painter(), card_r, Rounding::same(18.0), 0.82 * anim);

                // Лёгкий падающий снег строго внутри границ карточки (0 аллокаций)
                let snow_p = ui.painter().with_clip_rect(card_r.shrink(2.0));
                for idx in 0..22u32 {
                    let f = idx as f32;
                    let seed_x = ((idx.wrapping_mul(2_654_435_761) >> 16) as f32) / 65_535.0;
                    let seed_y = ((idx.wrapping_mul(2_246_822_519) >> 16) as f32) / 65_535.0;
                    let spd = 0.08 + (idx % 5) as f32 * 0.022;
                    let y_frac = (seed_y + t_now * spd).fract();
                    let sway = (t_now * (1.1 + (idx % 3) as f32 * 0.35) + f * 1.7).sin() * 9.0;
                    let sx = card_r.left() + 12.0 + seed_x * (card_r.width() - 24.0) + sway;
                    let sy = card_r.top() + y_frac * card_r.height();
                    let r = 1.15 + (idx % 3) as f32 * 0.55;
                    let fade_edge = (y_frac * 5.0).min(1.0).min(((1.0 - y_frac) * 5.0).min(1.0));
                    let alpha = (95.0 * fade_edge * anim) as u8;
                    if alpha > 2 {
                        snow_p.circle_filled(
                            egui::pos2(sx, sy),
                            r,
                            Color32::from_rgba_unmultiplied(235, 244, 255, alpha),
                        );
                    }
                }
            });

        if self.ny_greeting_open {
            match action {
                1 => self.dismiss_ny_greeting(false, ctx),
                2 => self.dismiss_ny_greeting(true, ctx),
                _ => {}
            }
        }
    }

    pub(super) fn render_dev_console_modal(&mut self, ctx: &egui::Context) {
        let anim = Self::modal_exp_ease(ctx, "dev_console_modal_anim", self.dev_console_open);
        if anim <= 0.005 {
            return;
        }
        if !self.dev_console_open {
            // При закрытии не блокируем клики по интерфейсу
            return;
        }
        let pal = active_palette();
        let screen = ctx.screen_rect();
        if Self::paint_modal_backdrop(ctx, "dev_console_bg", anim) {
            self.dev_console_open = false;
        }

        let modal_w = (screen.width() - 48.0).clamp(520.0, 860.0);
        let modal_h = (screen.height() - 72.0).clamp(360.0, 620.0);
        let mut close = false;
        let mut do_copy = false;
        let mut do_clear = false;
        let mut do_reset_ytm = false;
        let mut do_update_ytdlp = false;

        egui::Area::new(egui::Id::new("dev_console_box"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, (1.0 - anim) * 14.0))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(pal.bg_panel, (248.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_active, (110.0 * anim) as u8)))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(18.0)
                    .show(ui, |ui| {
                        ui.set_width(modal_w - 36.0);
                        ui.set_height(modal_h - 36.0);

                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Dev Console · Диагностика и тайминги").font(font_bold(14.5)).color(Color32::WHITE));
                            ui.add_space(8.0);
                            if let Some(ms) = self.last_ttfs_ms {
                                let col = if ms < 1200 {
                                    Color32::from_rgb(80, 214, 146)
                                } else if ms < 3500 {
                                    Color32::from_rgb(245, 196, 80)
                                } else {
                                    Color32::from_rgb(245, 96, 108)
                                };
                                ui.label(RichText::new(format!("Последний старт: {} мс", ms)).font(font_bold(11.6)).color(col));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if small_text_btn(ui, "Закрыть (Esc)") {
                                    close = true;
                                }
                                ui.add_space(6.0);
                                ui.label(RichText::new("Ctrl+Shift+D / F12").size(10.5).color(c_text_gray()));
                            });
                        });

                        ui.add_space(6.0);
                        let summary = crate::ytmusic::ytm_diag_summary();
                        let buf_info = match &self.active_stream_buf {
                            Some(sb) => format!(
                                "StreamBuf: {} КБ (fin={}, loaded={})",
                                sb.buffered_len() / 1024,
                                sb.is_finished(),
                                self.track_audio_loaded
                            ),
                            None => format!("StreamBuf: idle (loaded={})", self.track_audio_loaded),
                        };
                        egui::Frame::none()
                            .fill(ThemePalette::ca(pal.bg_void, 210))
                            .stroke(hairline_stroke(16))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(&summary).font(FontId::monospace(11.0)).color(c_text_pri()));
                                ui.label(RichText::new(&buf_info).font(FontId::monospace(10.8)).color(c_text_muted()));
                            });

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                            for (idx, lbl) in [(0u8, "Все"), (1, "YTM"), (2, "SC"), (3, "AUDIO"), (4, "PLAY")] {
                                if wave_filter_chip(ui, lbl, self.dev_console_filter == idx) {
                                    self.dev_console_filter = idx;
                                }
                            }
                            ui.add_space(10.0);
                            if pill_action_btn(ui, "Копировать логи", true) {
                                do_copy = true;
                            }
                            if pill_action_btn(ui, "Очистить", false) {
                                do_clear = true;
                            }
                            if pill_action_btn(ui, "Сбросить кэш YTM", false) {
                                do_reset_ytm = true;
                            }
                            if pill_action_btn(ui, "Обновить yt-dlp", false) {
                                do_update_ytdlp = true;
                            }
                        });

                        ui.add_space(8.0);
                        let filter_tag: Option<&str> = match self.dev_console_filter {
                            1 => Some("YTM"),
                            2 => Some("SC"),
                            3 => Some("AUDIO"),
                            4 => Some("PLAY"),
                            _ => None,
                        };
                        let entries = dev_log_snapshot();
                        let list_h = (ui.available_height() - 4.0).max(160.0);
                        egui::Frame::none()
                            .fill(ThemePalette::ca(pal.bg_void, 232))
                            .stroke(hairline_stroke(14))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(8.0)
                            .show(ui, |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt("dev_console_log_scroll")
                                    .max_height(list_h)
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let mut shown = 0usize;
                                        for e in &entries {
                                            if let Some(ft) = filter_tag {
                                                if e.tag != ft {
                                                    continue;
                                                }
                                            }
                                            shown += 1;
                                            let tag_col = match e.tag.as_str() {
                                                "YTM" => Color32::from_rgb(255, 108, 122),
                                                "SC" => Color32::from_rgb(255, 152, 68),
                                                "AUDIO" => Color32::from_rgb(108, 220, 165),
                                                "PLAY" => Color32::from_rgb(122, 184, 255),
                                                _ => c_text_muted(),
                                            };
                                            let is_err = e.msg.contains("ERR")
                                                || e.msg.contains("FAIL")
                                                || e.msg.contains("ERROR")
                                                || e.msg.contains("err=");
                                            let msg_col = if is_err {
                                                Color32::from_rgb(255, 134, 134)
                                            } else if e.msg.contains("WIN") || e.msg.contains("READY") || e.msg.contains("HIT") {
                                                Color32::from_rgb(142, 236, 178)
                                            } else {
                                                c_text_pri()
                                            };
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                ui.label(RichText::new(format_dev_ts(e.ts_ms)).font(FontId::monospace(10.5)).color(c_text_gray()));
                                                ui.label(RichText::new(format!("[{}]", e.tag)).font(FontId::monospace(10.5)).color(tag_col));
                                                ui.label(RichText::new(&e.msg).font(FontId::monospace(10.8)).color(msg_col));
                                            });
                                        }
                                        if shown == 0 {
                                            ui.label(
                                                RichText::new("Логи пока пусты — включите любой трек, и здесь появятся миллисекундные тайминги каждого шага.")
                                                    .size(11.4)
                                                    .color(c_text_gray()),
                                            );
                                        }
                                    });
                            });
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(16.0), 0.78 * anim);
            });

        if do_copy {
            let mut full_txt = format!("=== Ostinato Dev Log ===\n{}\n\n", crate::ytmusic::ytm_diag_summary());
            full_txt.push_str(&dev_log_format_text());
            ctx.copy_text(full_txt);
            self.set_status("Dev-логи скопированы в буфер обмена", Some(3));
        }
        if do_clear {
            dev_log_clear();
        }
        if do_reset_ytm {
            crate::ytmusic::reset_ytm_direct_cache();
            self.set_status("Кэш и кулдаун YTM сброшены", Some(3));
        }
        if do_update_ytdlp {
            crate::ytmusic::force_update_ytdlp_bg();
            self.set_status("Обновление yt-dlp запущено в фоне...", Some(4));
        }
        if close {
            self.dev_console_open = false;
        }
    }
    pub(super) fn render_ai_chat_modal(&mut self, ctx: &egui::Context) {
        let anim = Self::modal_exp_ease(ctx, "ai_chat_modal_exp", self.ai_chat_open);
        if anim <= 0.005 {
            return;
        }

        let mut close = self.ai_chat_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if Self::paint_modal_backdrop(ctx, "ai_chat_modal_bg", anim) {
            close = true;
        }

        let pal = active_palette();
        let screen = ctx.screen_rect();
        let modal_w = (screen.width() - 56.0).clamp(420.0, 580.0);
        let modal_h = (screen.height() - 64.0).clamp(400.0, 590.0);
        let y_off = (1.0 - anim) * 14.0;

        let mut send_req: Option<String> = None;
        let mut replay_tts: Option<String> = None;
        let mut do_stop_tts = false;
        let mut do_cancel_thinking = false;
        let mut do_clear = false;
        let mut do_open_settings = false;
        let mut do_toggle_mic = false;

        egui::Area::new(egui::Id::new("ostinato_ai_chat_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, y_off))
            .show(ctx, |ui| {
                let fr = egui::Frame::none()
                    .fill(ThemePalette::ca(pal.bg_panel, (252.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (110.0 * anim) as u8)))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(18.0)
                    .show(ui, |ui| {
                        let inner_w = modal_w - 36.0;
                        let inner_h = modal_h - 36.0;
                        ui.set_width(inner_w);
                        ui.set_height(inner_h);

                        // --- 1. Шапка окна чата ---
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Чат с ИИ-маскотом")
                                    .font(font_bold(15.5))
                                    .color(Color32::WHITE),
                            );
                            ui.add_space(6.0);
                            let st_txt = if self.ai_engine.is_thinking {
                                "Думает..."
                            } else if self.ai_engine.is_speaking {
                                "Говорит..."
                            } else if self.ai_engine.is_dictating {
                                "Слушает микрофон..."
                            } else if self.config.ai.api_key.trim().is_empty()
                                && !self.config.ai.api_base_url.contains("127.0.0.1")
                                && !self.config.ai.api_base_url.contains("localhost")
                            {
                                "Укажите API-ключ"
                            } else {
                                "Онлайн"
                            };
                            let st_col = if self.ai_engine.is_thinking || self.ai_engine.is_speaking || self.ai_engine.is_dictating {
                                Color32::from_rgb(110, 235, 255)
                            } else if st_txt == "Онлайн" {
                                c_neon()
                            } else {
                                Color32::from_rgb(245, 185, 85)
                            };
                            ui.label(RichText::new(st_txt).size(10.6).color(st_col));

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if small_text_btn(ui, "✕") {
                                    close = true;
                                }
                                if small_text_btn(ui, "API") {
                                    do_open_settings = true;
                                }
                                if !self.ai_engine.messages.is_empty() && small_text_btn(ui, "Очистить") {
                                    do_clear = true;
                                }
                                if self.ai_engine.is_speaking {
                                    if wave_filter_chip(ui, "Стоп звук", true) {
                                        do_stop_tts = true;
                                    }
                                } else {
                                    let tts_on = self.config.ai.tts_mode != 0 && self.config.ai.tts_auto_speak;
                                    if wave_filter_chip(ui, if tts_on { "Озвучка ✓" } else { "Озвучка" }, tts_on) {
                                        if tts_on {
                                            self.config.ai.tts_auto_speak = false;
                                        } else {
                                            if self.config.ai.tts_mode == 0 {
                                                self.config.ai.tts_mode = 3;
                                            }
                                            self.config.ai.tts_auto_speak = true;
                                        }
                                        self.mark_config_dirty();
                                    }
                                }
                            });
                        });

                        ui.add_space(8.0);

                        // --- 2. Строка выбора персонажа (роли ИИ) ---
                        egui::Frame::none()
                            .fill(ThemePalette::ca(pal.bg_card, 185))
                            .stroke(hairline_stroke(14))
                            .rounding(Rounding::same(11.0))
                            .inner_margin(8.0)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Персонаж:").size(10.8).color(c_text_muted()));
                                    let rw = (ui.available_width() - 4.0).max(140.0);
                                    if dark_text_input(
                                        ui,
                                        rw,
                                        18.0,
                                        &mut self.config.ai.character_role,
                                        "Любой персонаж...",
                                        false,
                                        true,
                                    )
                                    .changed()
                                    {
                                        self.mark_config_dirty();
                                    }
                                });
                                ui.add_space(5.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                    for &(short_nm, full_role) in crate::ai::CHARACTER_PRESETS {
                                        let is_cur = self
                                            .config
                                            .ai
                                            .character_role
                                            .to_lowercase()
                                            .starts_with(&short_nm.to_lowercase());
                                        if wave_filter_chip(ui, short_nm, is_cur) {
                                            self.config.ai.character_role = full_role.to_string();
                                            self.mark_config_dirty();
                                            self.set_status(format!("Персонаж: {}", short_nm), Some(2));
                                        }
                                    }
                                });
                            });

                        ui.add_space(8.0);

                        // --- 3. Лента сообщений ---
                        let feed_h = (inner_h - 178.0).max(140.0);
                        egui::Frame::none()
                            .fill(ThemePalette::ca(pal.bg_void, 200))
                            .stroke(hairline_stroke(10))
                            .rounding(Rounding::same(12.0))
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::ScrollArea::vertical()
                                    .id_salt("ai_chat_feed_sc")
                                    .max_height(feed_h)
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        if self.ai_engine.messages.is_empty() {
                                            ui.add_space(14.0);
                                            ui.vertical_centered(|ui| {
                                                ui.label(
                                                    RichText::new("Поговорите с маскотом или попросите управлять плеером")
                                                        .size(12.0)
                                                        .color(c_text_muted()),
                                                );
                                                ui.add_space(8.0);
                                            });
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                                                for &(chip_lbl, chip_prompt) in &[
                                                    ("Новый альбом артиста", "Найди самый новый альбом этого исполнителя и включи!"),
                                                    ("Поболтай со мной", "Привет! Как настроение, что скажешь про этот трек?"),
                                                    ("Включи Nightcore", "Поставь Nightcore и потанцуй!"),
                                                    ("Смени тему", "Поставь тему Crimson Sakura"),
                                                ] {
                                                    if wave_filter_chip(ui, chip_lbl, false) && !self.ai_engine.is_thinking {
                                                        send_req = Some(chip_prompt.to_string());
                                                    }
                                                }
                                            });
                                            ui.add_space(10.0);
                                        } else {
                                            // Рендерим напрямую по ссылке без клонирования Vec сообщений каждый кадр!
                                            for msg in &self.ai_engine.messages {
                                                let max_bw = (ui.available_width() * 0.84).max(180.0);
                                                if msg.is_user {
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                                        egui::Frame::none()
                                                            .fill(ThemePalette::ca(pal.accent_neon, 48))
                                                            .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, 115)))
                                                            .rounding(Rounding::same(11.0))
                                                            .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                                                            .show(ui, |ui| {
                                                                ui.set_max_width(max_bw);
                                                                ui.label(
                                                                    RichText::new(&msg.text)
                                                                        .size(12.0)
                                                                        .color(Color32::WHITE),
                                                                );
                                                            });
                                                    });
                                                } else {
                                                    ui.horizontal_top(|ui| {
                                                        egui::Frame::none()
                                                            .fill(ThemePalette::ca(pal.bg_card, 230))
                                                            .stroke(hairline_stroke(16))
                                                            .rounding(Rounding::same(11.0))
                                                            .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                                                            .show(ui, |ui| {
                                                                ui.set_max_width(max_bw);
                                                                ui.vertical(|ui| {
                                                                    ui.label(
                                                                        RichText::new(&msg.text)
                                                                            .size(12.0)
                                                                            .color(Color32::from_rgb(238, 242, 248)),
                                                                    );
                                                                    ui.add_space(3.0);
                                                                    ui.horizontal(|ui| {
                                                                        if let Some(badge) = &msg.action_badge {
                                                                            ui.label(
                                                                                RichText::new(format!("⚡ {}", badge))
                                                                                    .size(9.8)
                                                                                    .color(c_neon()),
                                                                            );
                                                                            ui.add_space(6.0);
                                                                        }
                                                                        if self.config.ai.tts_mode != 0 && small_text_btn(ui, "▶ Озвучить") {
                                                                            replay_tts = Some(msg.text.clone());
                                                                        }
                                                                    });
                                                                });
                                                            });
                                                    });
                                                }
                                                ui.add_space(6.0);
                                            }
                                            if self.ai_engine.is_thinking {
                                                ui.label(
                                                    RichText::new("Маскот печатает...")
                                                        .size(10.8)
                                                        .color(c_text_gray()),
                                                );
                                            }
                                        }
                                    });
                            });

                        if !self.ai_engine.last_error.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&self.ai_engine.last_error)
                                    .size(10.4)
                                    .color(Color32::from_rgb(245, 118, 128)),
                            );
                        }

                        ui.add_space(8.0);

                        // --- 4. Поле ввода + Голос + Отправить ---
                        ui.horizontal(|ui| {
                            let mic_lbl = if self.ai_engine.is_dictating { "Стоп" } else { "Голос" };
                            if wave_filter_chip(ui, mic_lbl, self.ai_engine.is_dictating) && !self.ai_engine.is_thinking {
                                do_toggle_mic = true;
                            }
                            let inp_w = (ui.available_width() - 96.0).max(120.0);
                            let inp_resp = dark_text_input(
                                ui,
                                inp_w,
                                22.0,
                                &mut self.ai_chat_input,
                                "Напишите маскоту...",
                                false,
                                true,
                            );
                            let enter_pressed = inp_resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
                            if self.ai_engine.is_thinking {
                                if pill_action_btn(ui, "Отмена", false) {
                                    do_cancel_thinking = true;
                                }
                            } else if (enter_pressed || pill_action_btn(ui, "Отправить", true))
                                && !self.ai_chat_input.trim().is_empty()
                            {
                                send_req = Some(std::mem::take(&mut self.ai_chat_input));
                                inp_resp.request_focus();
                            }
                        });
                    });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(16.0), 0.85 * anim);
            });

        if do_clear {
            self.ai_engine.clear_history();
        }
        if do_stop_tts {
            self.ai_engine.stop_speaking();
        }
        if do_cancel_thinking {
            self.ai_engine.cancel_thinking();
            self.mascot_engine.clear_ai_banner();
        }
        if let Some(txt) = replay_tts {
            self.ai_engine.speak_text(
                &txt,
                &self.config.ai,
                self.config.output_device.clone(),
                self.config.ai.tts_volume,
            );
        }
        if do_toggle_mic {
            self.start_voice_ai_turn(ctx);
        }
        if let Some(msg) = send_req {
            self.send_ai_chat_message(msg, ctx);
        }
        if do_open_settings {
            self.ai_chat_open = false;
            self.show_lyrics = false;
            self.active_tab = LeftTab::Settings;
            self.settings_tab = 1;
            self.settings_show_ai_api = true;
        }
        if close {
            self.ai_chat_open = false;
        }
    }
}

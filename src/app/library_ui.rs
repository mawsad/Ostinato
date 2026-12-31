use super::{CardMenuTarget, OstinatoApp};
use crate::models::*;
use crate::theme::*;
use crate::ui_widgets::*;
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Sense, Stroke, Vec2};

impl OstinatoApp {
    pub(super) fn render_sub_likes(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Мне нравится").font(font_bold(15.0)).color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_text_btn(ui, "Обновить") {
                    self.trigger_ym_init(ctx.clone());
                    self.trigger_ytm_init(ctx.clone());
                    self.trigger_sc_init(ctx.clone());
                }
            });
        });

        let has_ym = !self.liked_tracks.is_empty();
        let has_ytm = !self.ytm_liked_tracks.is_empty();
        let has_sc = self.has_any_sc_likes();
        let active_sources = (has_ym as u8) + (has_ytm as u8) + (has_sc as u8);
        let prim = self.effective_primary_provider();
        let show_chips = active_sources > 1
            || (active_sources >= 1 && self.likes_filter.is_some() && self.visible_likes.is_empty());

        if show_chips {
            ui.add_space(6.0);
            let mut changed_f = false;
            let ordered_provs = match prim {
                TrackProvider::YouTubeMusic => [TrackProvider::YouTubeMusic, TrackProvider::Yandex, TrackProvider::SoundCloud],
                TrackProvider::SoundCloud => [TrackProvider::SoundCloud, TrackProvider::YouTubeMusic, TrackProvider::Yandex],
                _ => [TrackProvider::Yandex, TrackProvider::YouTubeMusic, TrackProvider::SoundCloud],
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                for p in ordered_provs {
                    let has_p = match p {
                        TrackProvider::Yandex => has_ym,
                        TrackProvider::YouTubeMusic => has_ytm,
                        TrackProvider::SoundCloud => has_sc,
                        _ => false,
                    };
                    if (has_p || p == prim) && wave_filter_chip(
                        ui,
                        match p {
                            TrackProvider::Yandex => "Яндекс",
                            TrackProvider::YouTubeMusic => "YouTube",
                            TrackProvider::SoundCloud => "SoundCloud",
                            _ => "Локальные",
                        },
                        self.likes_filter == Some(p),
                    ) {
                        self.likes_filter = Some(p);
                        changed_f = true;
                    }
                }
                if active_sources > 1 && wave_filter_chip(ui, "Все", self.likes_filter.is_none()) {
                    self.likes_filter = None;
                    changed_f = true;
                }
            });
            if changed_f {
                self.rebuild_visible_likes();
            }
        }

        ui.add_space(6.0);
        let lr = dark_text_input(ui, ui.available_width(), 18.0, &mut self.likes_search_query, "Поиск...", false, true);
        if self.focus_search_next {
            lr.request_focus();
            self.focus_search_next = false;
        }
        if lr.changed() {
            self.rebuild_visible_likes();
        }
        ui.add_space(5.0);
        ui.label(RichText::new(format!("Треков: {}", self.visible_likes.len())).size(11.0).color(c_text_gray()));
        ui.add_space(4.0);

        let (mut p_idx, mut n_tr, mut q_tr, mut m_tr, mut a_tr, mut rm_tr) = (None, None, None, None, None, None);
        let total = self.visible_likes.len();
        if total == 0 {
            ui.add_space(16.0);
            let empty_msg = if !self.likes_search_query.trim().is_empty() {
                "Ничего не найдено по запросу".to_string()
            } else if let Some(fp) = self.likes_filter {
                format!("В «Мне нравится» ({}) пока нет треков", fp.display_name())
            } else {
                "Список «Мне нравится» пока пуст".to_string()
            };
            ui.label(RichText::new(empty_msg).size(12.0).color(c_text_gray()));
            if active_sources > 0 && self.likes_filter.is_some() && self.likes_search_query.trim().is_empty() {
                ui.add_space(8.0);
                if pill_action_btn(ui, "Показать все сервисы", false) {
                    self.likes_filter = None;
                    self.rebuild_visible_likes();
                }
            }
            return;
        }

        let sc = egui::ScrollArea::vertical().id_salt("likes_tr_sc").show_rows(ui, 46.0, total, |ui, range| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for i in range {
                let tr = &self.visible_likes[i];
                let is_c = self.current_track.as_ref().map(|t| t.id == tr.id).unwrap_or(false);
                let act = track_row_liked(ui, i, tr.provider, &tr.title, &tr.artist, tr.cover_url.as_deref(), tr.duration_sec, is_c);
                if act.open_artist { a_tr = Some(tr.clone()); }
                if act.play { p_idx = Some(i); }
                if act.play_next { n_tr = Some(tr.clone()); }
                if act.add_queue { q_tr = Some(tr.clone()); }
                if act.add_mix { m_tr = Some(tr.clone()); }
                if act.remove { rm_tr = Some(tr.clone()); }
            }
        });
        paint_scroll_fades(ui.painter(), sc.inner_rect, active_palette().bg_panel, 12.0);

        if let Some(tr) = rm_tr {
            self.unlike_track(tr);
        } else if let Some(tr) = a_tr {
            self.open_track_artist_or_picker(&tr, ctx);
        } else if let Some(idx) = p_idx {
            let pool = self.visible_likes.clone();
            let is_ym_full = self.likes_search_query.trim().is_empty()
                && (self.likes_filter == Some(TrackProvider::Yandex)
                    || (self.likes_filter.is_none() && prim == TrackProvider::Yandex && !has_ytm && !has_sc));
            self.set_playback_source("Мне нравится");
            self.start_track_from_pool(pool, idx, PlaybackContext::Playlist, ctx);
            self.active_pool_is_ym_likes = is_ym_full;
        }
        if let Some(t) = n_tr { self.enqueue_next(t); }
        if let Some(t) = q_tr { self.enqueue_last(t); }
        if let Some(t) = m_tr { self.pending_mix_track = Some(t); }
    }

    pub(super) fn render_fullscreen_library(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.viewing_collection {
            self.render_collection_details(ui, ctx);
            return;
        }
        let lib_f = self.library_provider_filter;
        let prim_lib = self.effective_primary_provider();
        let pl_matches_lib = |src: &PlaylistSource| -> bool {
            match src {
                PlaylistSource::CustomMix(_) | PlaylistSource::Likes => true,
                PlaylistSource::UserPlaylist { .. } => lib_f.is_none() || lib_f == Some(TrackProvider::Yandex),
                PlaylistSource::YtmPlaylist { .. } => lib_f.is_none() || lib_f == Some(TrackProvider::YouTubeMusic),
                PlaylistSource::ScPlaylist { .. } => lib_f.is_none() || lib_f == Some(TrackProvider::SoundCloud),
            }
        };
        let show_ym_albums = lib_f.is_none() || lib_f == Some(TrackProvider::Yandex);
        let vis_pl_cnt = self.playlists.iter().filter(|p| pl_matches_lib(&p.source)).count();
        let vis_al_cnt = if show_ym_albums {
            self.liked_albums.iter().filter(|a| !self.unliked_album_ids.contains(&a.id)).count()
        } else {
            0
        };
        let vis_ar_cnt = self
            .liked_artists
            .iter()
            .filter(|a| lib_f.map(|p| a.provider == p).unwrap_or(true))
            .count();

        let active_sec_cnt = match self.library_section {
            1 => vis_al_cnt,
            2 => vis_ar_cnt,
            _ => vis_pl_cnt,
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new("Коллекция").font(font_bold(20.0)).color(Color32::WHITE));
            ui.add_space(12.0);
            if let Some(pick) = segmented_tabs(ui, "lib_sec_seg", &["Плейлисты", "Альбомы", "Исполнители"], self.library_section as usize) {
                self.library_section = pick as u8;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill_action_btn(ui, "Обновить", false) {
                    self.trigger_ym_init(ctx.clone());
                    self.trigger_ytm_init(ctx.clone());
                    self.trigger_sc_init(ctx.clone());
                }
                if let Some(vm) = segmented_tabs(ui, "lib_view_seg", &["Сетка", "Список"], usize::from(self.library_compact_view)) {
                    self.library_compact_view = vm == 1;
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Всего: {}", active_sec_cnt))
                        .size(11.4)
                        .color(c_text_gray()),
                );
            });
        });
        ui.add_space(8.0);
        let has_ym_lib = !self.ym_cloud_playlists.is_empty()
            || !self.liked_albums.is_empty()
            || !self.ym_liked_artists.is_empty()
            || self.ym_uid.is_some();
        let has_ytm_lib = !self.ytm_playlists.is_empty()
            || !self.ytm_liked_artists.is_empty()
            || self.ytm_connected
            || !self.config.ytm_cookie.trim().is_empty();
        let has_sc_lib = !self.sc_playlists.is_empty()
            || !self.sc_liked_artists.is_empty()
            || self.sc_connected
            || !self.config.sc_oauth_token.trim().is_empty();
        let lib_sources = (has_ym_lib as u8) + (has_ytm_lib as u8) + (has_sc_lib as u8);
        if lib_sources > 1 {
            let ordered_lib = match prim_lib {
                TrackProvider::YouTubeMusic => [TrackProvider::YouTubeMusic, TrackProvider::Yandex, TrackProvider::SoundCloud],
                TrackProvider::SoundCloud => [TrackProvider::SoundCloud, TrackProvider::YouTubeMusic, TrackProvider::Yandex],
                _ => [TrackProvider::Yandex, TrackProvider::YouTubeMusic, TrackProvider::SoundCloud],
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                for p in ordered_lib {
                    let has_p = match p {
                        TrackProvider::Yandex => has_ym_lib,
                        TrackProvider::YouTubeMusic => has_ytm_lib,
                        TrackProvider::SoundCloud => has_sc_lib,
                        _ => false,
                    };
                    if (has_p || p == prim_lib) && wave_filter_chip(ui, p.display_name(), self.library_provider_filter == Some(p)) {
                        self.library_provider_filter = Some(p);
                    }
                }
                if wave_filter_chip(ui, "Все сервисы", self.library_provider_filter.is_none()) {
                    self.library_provider_filter = None;
                }
            });
            ui.add_space(6.0);
        }

        ui.horizontal_wrapped(|ui| {
            let lfr = dark_text_input(ui, 215.0, 20.0, &mut self.library_filter_query, "Поиск по коллекции...", false, true);
            if self.focus_search_next { lfr.request_focus(); self.focus_search_next = false; }
            if self.library_section == 0 {
                let ym_ok = self.ym_uid.is_some();
                let ytm_ok = self.ytm_connected || !self.config.ytm_cookie.trim().is_empty();
                if (self.new_pl_target == TrackProvider::Yandex && !ym_ok)
                    || (self.new_pl_target == TrackProvider::YouTubeMusic && !ytm_ok)
                {
                    self.new_pl_target = TrackProvider::Local;
                }
                ui.add_space(8.0);
                let r = dark_text_input(ui, 205.0, 20.0, &mut self.new_mix_name, "Новый плейлист...", false, true);
                if wave_filter_chip(ui, "Микс", self.new_pl_target == TrackProvider::Local) {
                    self.new_pl_target = TrackProvider::Local;
                }
                if ym_ok && wave_filter_chip(ui, "Яндекс", self.new_pl_target == TrackProvider::Yandex) {
                    self.new_pl_target = TrackProvider::Yandex;
                }
                if ytm_ok && wave_filter_chip(ui, "YouTube", self.new_pl_target == TrackProvider::YouTubeMusic) {
                    self.new_pl_target = TrackProvider::YouTubeMusic;
                }
                let enter_ok = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (pill_action_btn(ui, "Создать", true) || enter_ok) && !self.new_mix_name.trim().is_empty() {
                    let n = self.new_mix_name.clone();
                    self.new_mix_name.clear();
                    let target = self.new_pl_target;
                    self.create_platform_playlist(target, &n, None, ctx);
                }
            }
        });
        ui.add_space(12.0);

        let q_low = self.library_filter_query.trim().to_lowercase();
        let mut open_pl: Option<usize> = None;
        let mut open_al: Option<AlbumItem> = None;
        let mut open_ar: Option<LikedArtistItem> = None;
        let mut unlike_ar: Option<LikedArtistItem> = None;
        let mut open_menu: Option<(CardMenuTarget, egui::Pos2)> = None;
        let ptr_pos = ctx.input(|i| i.pointer.latest_pos()).unwrap_or_else(|| ctx.screen_rect().center());

        let sc = egui::ScrollArea::vertical().id_salt("fs_lib_grid").show(ui, |ui| {
            if self.library_section == 0 {
                if self.library_compact_view {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (idx, pl) in self.playlists.iter().enumerate() {
                        if !pl_matches_lib(&pl.source) {
                            continue;
                        }
                        if !q_low.is_empty()
                            && !contains_ignore_case(&pl.title, &q_low)
                            && !contains_ignore_case(&pl.subtitle, &q_low)
                        {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            let row_w = (ui.available_width() - 40.0).max(120.0);
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(row_w, 40.0), Sense::click());
                            if !ui.is_rect_visible(r.expand(48.0)) {
                                ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                                return;
                            }
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let ht = smoothstep(ctx.animate_bool_with_time(resp.id.with("c_pl_h"), resp.hovered(), 0.11));
                            if ht > 0.02 {
                                ui.painter().rect_filled(r, Rounding::same(8.0), Color32::from_white_alpha((ht * 14.0) as u8));
                            }
                            let cov = egui::Rect::from_min_size(egui::pos2(r.left() + 4.0, r.top() + 4.0), Vec2::splat(32.0));
                            if let Some(u) = &pl.cover_url {
                                paint_uri_image(ui, cover_url_sized(u, 96), cov, Rounding::same(5.0), Color32::WHITE);
                            } else {
                                ui.painter().rect_filled(cov, Rounding::same(5.0), c_bg_card());
                            }
                            ui.painter().text(egui::pos2(cov.right() + 10.0, r.center().y - 6.0), egui::Align2::LEFT_CENTER, truncate_ellipsis(&pl.title, 44), font_bold(12.5), Color32::WHITE);
                            ui.painter().text(egui::pos2(cov.right() + 10.0, r.center().y + 8.0), egui::Align2::LEFT_CENTER, truncate_ellipsis(&pl.subtitle, 44), FontId::proportional(10.8), c_text_gray());
                            if resp.clicked() { open_pl = Some(idx); }
                            if resp.secondary_clicked() { open_menu = Some((CardMenuTarget::Playlist(pl.clone()), ptr_pos)); }

                            let (mr, mresp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                            if mresp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.painter().circle_filled(mr.center(), 13.0, Color32::from_white_alpha(20));
                            }
                            for dx in [-4.5_f32, 0.0, 4.5] {
                                ui.painter().circle_filled(egui::pos2(mr.center().x + dx, mr.center().y), 1.5, c_text_muted());
                            }
                            if mresp.clicked() { open_menu = Some((CardMenuTarget::Playlist(pl.clone()), mr.center())); }
                        });
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                        for (idx, pl) in self.playlists.iter().enumerate() {
                            if !pl_matches_lib(&pl.source) {
                                continue;
                            }
                            if !q_low.is_empty()
                                && !contains_ignore_case(&pl.title, &q_low)
                                && !contains_ignore_case(&pl.subtitle, &q_low)
                            {
                                continue;
                            }
                            let tag = match &pl.source {
                                PlaylistSource::CustomMix(_) => Some("Микс"),
                                PlaylistSource::UserPlaylist { .. } => Some("YM"),
                                PlaylistSource::YtmPlaylist { .. } => Some("YTM"),
                                PlaylistSource::ScPlaylist { .. } => Some("SC"),
                                PlaylistSource::Likes => None,
                            };
                            let (open, menu_clk) = media_cover_card(
                                ui,
                                &format!("lib_pl_{}", idx),
                                &pl.title,
                                &pl.subtitle,
                                tag,
                                pl.cover_url.as_deref(),
                                156.0,
                                Some(("•••", false)),
                            );
                            if menu_clk {
                                open_menu = Some((CardMenuTarget::Playlist(pl.clone()), ptr_pos));
                            } else if open {
                                open_pl = Some(idx);
                            }
                        }
                    });
                }
            } else if self.library_section == 1 {
            if !show_ym_albums || vis_al_cnt == 0 {
                ui.add_space(28.0);
                let msg = if !show_ym_albums {
                    format!(
                        "Сохранённые альбомы доступны для Яндекс Музыки. Переключите фильтр на «Все сервисы» или «Яндекс Музыка», чтобы увидеть их."
                    )
                } else {
                    "Пока нет сохранённых альбомов.".to_string()
                };
                ui.label(RichText::new(msg).size(12.5).color(c_text_gray()));
            } else if self.library_compact_view {
                ui.spacing_mut().item_spacing.y = 4.0;
                for al in &self.liked_albums {
                    if self.unliked_album_ids.contains(&al.id) {
                        continue;
                    }
                    if !q_low.is_empty()
                        && !contains_ignore_case(&al.title, &q_low)
                        && !contains_ignore_case(&al.artist, &q_low)
                    {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        let row_w = (ui.available_width() - 40.0).max(120.0);
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(row_w, 40.0), Sense::click());
                        if !ui.is_rect_visible(r.expand(48.0)) {
                            ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                            return;
                        }
                        if resp.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let ht = smoothstep(ctx.animate_bool_with_time(resp.id.with("c_al_h"), resp.hovered(), 0.11));
                        if ht > 0.02 {
                            ui.painter().rect_filled(r, Rounding::same(8.0), Color32::from_white_alpha((ht * 14.0) as u8));
                        }
                        let cov = egui::Rect::from_min_size(egui::pos2(r.left() + 4.0, r.top() + 4.0), Vec2::splat(32.0));
                        let al_cov = self.resolve_album_cover(&al.id, al.cover_url.as_deref());
                        if let Some(u) = al_cov.as_deref() {
                            paint_uri_image(ui, cover_url_sized(u, 96), cov, Rounding::same(5.0), Color32::WHITE);
                        } else {
                            ui.painter().rect_filled(cov, Rounding::same(5.0), c_bg_card());
                        }
                        let sub = match al.year {
                            Some(y) => format!("{} · {}", al.artist, y),
                            None => al.artist.clone(),
                        };
                        ui.painter().text(egui::pos2(cov.right() + 10.0, r.center().y - 6.0), egui::Align2::LEFT_CENTER, truncate_ellipsis(&al.title, 44), font_bold(12.5), Color32::WHITE);
                        ui.painter().text(egui::pos2(cov.right() + 10.0, r.center().y + 8.0), egui::Align2::LEFT_CENTER, truncate_ellipsis(&sub, 44), FontId::proportional(10.8), c_text_gray());
                        if resp.clicked() { open_al = Some(al.clone()); }
                        if resp.secondary_clicked() { open_menu = Some((CardMenuTarget::Album(al.clone()), ptr_pos)); }

                        let (mr, mresp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                        if mresp.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().circle_filled(mr.center(), 13.0, Color32::from_white_alpha(20));
                        }
                        for dx in [-4.5_f32, 0.0, 4.5] {
                            ui.painter().circle_filled(egui::pos2(mr.center().x + dx, mr.center().y), 1.5, c_text_muted());
                        }
                        if mresp.clicked() { open_menu = Some((CardMenuTarget::Album(al.clone()), mr.center())); }
                    });
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                    for al in &self.liked_albums {
                        if self.unliked_album_ids.contains(&al.id) {
                            continue;
                        }
                        if !q_low.is_empty()
                            && !contains_ignore_case(&al.title, &q_low)
                            && !contains_ignore_case(&al.artist, &q_low)
                        {
                            continue;
                        }
                        let yr = al.year.map(|y| y.to_string());
                        let al_cov = self.resolve_album_cover(&al.id, al.cover_url.as_deref());
                        let (open, menu_clk) = media_cover_card(
                            ui,
                            &format!("lib_al_{}", al.id),
                            &al.title,
                            &al.artist,
                            yr.as_deref(),
                            al_cov.as_deref(),
                            156.0,
                            Some(("•••", false)),
                        );
                        if menu_clk {
                            open_menu = Some((CardMenuTarget::Album(al.clone()), ptr_pos));
                        } else if open {
                            open_al = Some(al.clone());
                        }
                    }
                });
            }
            } else {
                // Раздел 2: Любимые исполнители (круглая сетка аватаров / компактный список)
                if vis_ar_cnt == 0 {
                    ui.add_space(28.0);
                    ui.label(
                        RichText::new("Пока нет любимых исполнителей.
Откройте страницу любого артиста и нажмите на сердечко.")
                            .size(12.5)
                            .color(c_text_gray()),
                    );
                } else if self.library_compact_view {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for ar in &self.liked_artists {
                        if lib_f.map(|p| ar.provider != p).unwrap_or(false) {
                            continue;
                        }
                        if !q_low.is_empty() && !contains_ignore_case(&ar.name, &q_low) {
                            continue;
                        }
                        let (pr, pg, pb) = ar.provider.badge_rgb();
                        ui.horizontal(|ui| {
                            let row_w = (ui.available_width() - 40.0).max(120.0);
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(row_w, 42.0), Sense::click());
                            if !ui.is_rect_visible(r.expand(48.0)) {
                                ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                                return;
                            }
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let ht = smoothstep(ctx.animate_bool_with_time(resp.id.with("c_ar_h"), resp.hovered(), 0.11));
                            if ht > 0.02 {
                                ui.painter().rect_filled(r, Rounding::same(9.0), Color32::from_white_alpha((ht * 14.0) as u8));
                            }
                            let av = egui::Rect::from_min_size(egui::pos2(r.left() + 5.0, r.top() + 5.0), Vec2::splat(32.0));
                            let rnd = Rounding::same(16.0);
                            if let Some(u) = &ar.avatar_url {
                                paint_uri_image(ui, cover_url_sized(u, 96), av, rnd, Color32::WHITE);
                            } else {
                                ui.painter().rect_filled(av, rnd, c_bg_card());
                                let ini: String = ar.name.chars().take(1).collect();
                                ui.painter().text(av.center(), egui::Align2::CENTER_CENTER, ini.to_uppercase(), font_bold(13.0), Color32::WHITE);
                            }
                            ui.painter().text(
                                egui::pos2(av.right() + 10.0, r.center().y - 6.0),
                                egui::Align2::LEFT_CENTER,
                                truncate_ellipsis(&ar.name, 44),
                                font_bold(12.6),
                                Color32::WHITE,
                            );
                            let p_ru = match ar.provider {
                                TrackProvider::Yandex => "Яндекс Музыка",
                                TrackProvider::YouTubeMusic => "YouTube Music",
                                TrackProvider::SoundCloud => "SoundCloud",
                                TrackProvider::Local => "Локально",
                            };
                            ui.painter().circle_filled(egui::pos2(av.right() + 13.5, r.center().y + 8.5), 2.8, Color32::from_rgb(pr, pg, pb));
                            ui.painter().text(
                                egui::pos2(av.right() + 21.0, r.center().y + 8.0),
                                egui::Align2::LEFT_CENTER,
                                p_ru,
                                FontId::proportional(10.6),
                                c_text_gray(),
                            );
                            if resp.clicked() {
                                open_ar = Some(ar.clone());
                            }

                            let (hr, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                            let hresp = draw_media_icon_btn_ex(
                                ui,
                                &format!("lib_ar_ul_l_{}_{}", ar.provider.short_tag(), ar.id),
                                hr,
                                MediaIcon::Heart(true),
                                false,
                                false,
                                true,
                                0.0,
                                self.skin_assets.icons.get("like"),
                            );
                            show_nl_tooltip(&hresp, "Убрать из любимых");
                            if hresp.clicked() {
                                unlike_ar = Some(ar.clone());
                            }
                        });
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                        for ar in &self.liked_artists {
                            if lib_f.map(|p| ar.provider != p).unwrap_or(false) {
                                continue;
                            }
                            if !q_low.is_empty() && !contains_ignore_case(&ar.name, &q_low) {
                                continue;
                            }
                            let card_w = 152.0_f32;
                            let card_h = 190.0_f32;
                            let (cr, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                            if !ui.is_rect_visible(cr.expand(48.0)) {
                                continue;
                            }
                            let (hov_t, prs_t, _) = animate_btn_feel(ctx, &resp, true);
                            let dr = cr.translate(Vec2::new(0.0, -hov_t * 2.5)).shrink(prs_t * 1.6);
                            let card_rnd = Rounding::same(13.0);
                            let (pr, pg, pb) = ar.provider.badge_rgb();

                            let fill = lerp_color(c_bg_card(), c_bg_hover(), hov_t);
                            let brd = lerp_color(
                                ThemePalette::ca(active_palette().border_dark, 110),
                                ThemePalette::ca((pr, pg, pb), 155),
                                hov_t * 0.75,
                            );
                            ui.painter().rect(dr, card_rnd, fill, Stroke::new(1.0_f32, brd));

                            let av_side = 104.0_f32;
                            let av_r = egui::Rect::from_center_size(
                                egui::pos2(dr.center().x, dr.top() + 16.0 + av_side * 0.5),
                                Vec2::splat(av_side),
                            );
                            let av_rnd = Rounding::same(av_side * 0.5);
                            if hov_t > 0.04 {
                                paint_radial_glow(ui.painter(), av_r.center(), av_side * 0.72, (pr, pg, pb), hov_t * 0.36);
                            }
                            paint_soft_shadow(ui.painter(), av_r, av_rnd, 0.55);
                            if let Some(u) = &ar.avatar_url {
                                paint_uri_image(ui, cover_url_sized(u, 200), av_r, av_rnd, Color32::WHITE);
                            } else {
                                ui.painter().rect_filled(av_r, av_rnd, c_bg_void());
                                let ini: String = ar.name.chars().take(1).collect();
                                ui.painter().text(av_r.center(), egui::Align2::CENTER_CENTER, ini.to_uppercase(), font_bold(30.0), Color32::WHITE);
                            }
                            ui.painter().rect_stroke(
                                av_r,
                                av_rnd,
                                Stroke::new(1.0_f32, ThemePalette::ca((pr, pg, pb), (55.0 + hov_t * 115.0) as u8)),
                            );

                            ui.painter().text(
                                egui::pos2(dr.center().x, av_r.bottom() + 20.0),
                                egui::Align2::CENTER_CENTER,
                                truncate_ellipsis(&ar.name, 17),
                                font_bold(12.6),
                                Color32::WHITE,
                            );
                            let p_ru = match ar.provider {
                                TrackProvider::Yandex => "Яндекс Музыка",
                                TrackProvider::YouTubeMusic => "YouTube Music",
                                TrackProvider::SoundCloud => "SoundCloud",
                                TrackProvider::Local => "Локально",
                            };
                            ui.painter().text(
                                egui::pos2(dr.center().x, av_r.bottom() + 38.0),
                                egui::Align2::CENTER_CENTER,
                                p_ru,
                                FontId::proportional(10.6),
                                c_text_gray(),
                            );

                            // Кнопка сердечка в углу карточки (видна при наведении)
                            let h_r = egui::Rect::from_center_size(
                                egui::pos2(dr.right() - 18.0, dr.top() + 18.0),
                                Vec2::splat(26.0),
                            );
                            let h_id = ui.id().with(("lib_ar_h", ar.provider.short_tag(), &ar.id));
                            let h_resp = ui.interact(h_r, h_id, Sense::click());
                            let show_h = resp.hovered() || h_resp.hovered();
                            if show_h {
                                let hh = smoothstep(ctx.animate_bool_with_time(h_id.with("hh"), h_resp.hovered(), 0.12));
                                ui.painter().circle_filled(
                                    h_r.center(),
                                    12.0,
                                    Color32::from_black_alpha((130.0 + hh * 55.0) as u8),
                                );
                                let hc = lerp_color(c_neon(), Color32::from_rgb(255, 110, 125), hh);
                                ui.painter().text(h_r.center(), egui::Align2::CENTER_CENTER, "♥", FontId::proportional(12.5), hc);
                                if h_resp.hovered() {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    show_nl_tooltip(&h_resp, "Убрать из любимых");
                                }
                            }
                            if h_resp.clicked() {
                                unlike_ar = Some(ar.clone());
                            } else if resp.clicked() {
                                open_ar = Some(ar.clone());
                            } else if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                        }
                    });
                }
            }
        });
        paint_scroll_fades(ui.painter(), sc.inner_rect, active_palette().bg_main, 14.0);
        if let Some(m) = open_menu {
            self.card_menu_popup = Some(m);
        } else if let Some(ar) = unlike_ar {
            self.toggle_artist_like(ar);
        } else if let Some(ar) = open_ar {
            let aid = if ar.id.is_empty() { None } else { Some(ar.id) };
            self.navigate_to_artist(ar.provider, aid, ar.name, ctx);
            self.return_to_library_from_artist = true;
        } else if let Some(i) = open_pl {
            self.select_playlist(i, ctx);
        } else if let Some(a) = open_al {
            self.open_library_album(a, ctx);
        }
    }

    pub(super) fn render_collection_details(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = active_palette();

        ui.horizontal(|ui| {
            let back_lbl = if self.return_to_search_from_collection { "Назад" } else { "К коллекции" };
            if draw_back_link_btn(ui, back_lbl) {
                if self.return_to_search_from_collection {
                    self.return_to_search_from_collection = false;
                    if self.can_navigate_back() {
                        self.navigate_back(ctx);
                    } else {
                        self.viewing_collection = false;
                        self.active_tab = LeftTab::Search;
                    }
                } else {
                    self.viewing_collection = false;
                }
            }
            ui.add_space(6.0);
            let mut change_cover_req: Option<(String, Option<u64>)> = None;
            let mut unlike_saved_req: Option<(PlaylistSource, u64, u64, String)> = None;
            let mut toggle_al_req: Option<String> = None;

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(src) = self.collection_source.clone() {
                    let cov_key = Self::playlist_cover_key(&src);
                    if self.is_playlist_editable(&src) {
                        let ym_kind = if let PlaylistSource::UserPlaylist { kind, .. } = &src { Some(*kind) } else { None };
                        let entry = PlaylistEntry {
                            title: self.collection_title.clone(),
                            subtitle: self.collection_subtitle.clone(),
                            cover_url: self.collection_cover.clone(),
                            source: src.clone(),
                        };
                        let del_lbl = if matches!(src, PlaylistSource::CustomMix(_)) {
                            "Удалить микс"
                        } else {
                            "Удалить"
                        };
                        if small_text_btn(ui, del_lbl) {
                            if matches!(src, PlaylistSource::CustomMix(_)) {
                                self.delete_platform_playlist(src, ctx);
                                return;
                            } else {
                                self.pending_delete_playlist = Some(entry.clone());
                            }
                        }
                        if small_text_btn(ui, "+ Трек") {
                            self.open_add_track_modal(entry.clone());
                        }
                        if small_text_btn(ui, "Обложка") {
                            change_cover_req = Some((cov_key, ym_kind));
                        }
                        if small_text_btn(ui, "Переименовать") {
                            self.renaming_playlist = Some((src.clone(), self.collection_title.clone()));
                        }
                    } else {
                        if let PlaylistSource::UserPlaylist { kind, owner_uid: Some(o_uid), title } = src.clone() {
                            if kind != 3 && self.ym_uid.is_some() && small_text_btn(ui, "Убрать") {
                                unlike_saved_req = Some((src, o_uid, kind, title));
                            }
                        }
                        if small_text_btn(ui, "Обложка") {
                            change_cover_req = Some((cov_key, None));
                        }
                    }
                } else if let Some(aid) = self.collection_album_id.clone() {
                    let cov_key = Self::album_cover_key(&aid);
                    if self.liked_albums.iter().any(|a| a.id == aid) {
                        let is_liked = !self.unliked_album_ids.contains(&aid);
                        let lbl = if is_liked { "Убрать из коллекции" } else { "Вернуть в коллекцию" };
                        if small_text_btn(ui, lbl) {
                            toggle_al_req = Some(aid);
                        }
                    }
                    if small_text_btn(ui, "Обложка") {
                        change_cover_req = Some((cov_key, None));
                    }
                }
            });

            if let Some((ckey, ymk)) = change_cover_req {
                self.pick_and_set_custom_cover(ckey, ymk, ctx);
            } else if let Some((src, o_uid, kind, title)) = unlike_saved_req {
                self.unlike_saved_ym_playlist(src, o_uid, kind, title, ctx);
            } else if let Some(aid) = toggle_al_req {
                self.toggle_library_album_like(&aid);
            }
        });
        ui.add_space(10.0);

        let is_album_view = self.collection_album_id.is_some();

        // --- Премиальная шапка альбома / плейлиста ---
        let mut clicked_cover_change: Option<(String, Option<u64>)> = None;
        let hero_bg_slot = ui.painter().add(egui::Shape::Noop);
        let hero_resp = egui::Frame::none()
            .fill(Color32::TRANSPARENT)
            .rounding(Rounding::same(16.0))
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let cov_sz = Vec2::splat(124.0);
                    let (cr, cov_resp) = ui.allocate_exact_size(cov_sz, Sense::click());
                    if cov_resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let (ch_t, cp_t, _) = animate_btn_feel(ctx, &cov_resp, true);
                    let draw_cr = cr.expand(ch_t * 1.6 - cp_t * 2.0);
                    let rnd = Rounding::same(13.0);
                    paint_radial_glow(ui.painter(), draw_cr.center(), 96.0, pal.accent_neon, 0.24 + ch_t * 0.14);
                    paint_soft_shadow(ui.painter(), draw_cr, rnd, 0.72 + ch_t * 0.25);
                    if let Some(url) = &self.collection_cover {
                        paint_uri_image(ui, cover_url_sized(url, 200), draw_cr, rnd, Color32::WHITE);
                    } else {
                        ui.painter().rect(draw_cr, rnd, c_bg_card(), hairline_stroke(14));
                    }
                    if ch_t > 0.04 {
                        ui.painter().rect_filled(draw_cr, rnd, Color32::from_black_alpha((125.0 * ch_t) as u8));
                        ui.painter().text(
                            draw_cr.center(),
                            egui::Align2::CENTER_CENTER,
                            "Сменить\nобложку",
                            font_bold(11.5),
                            Color32::from_white_alpha((245.0 * ch_t) as u8),
                        );
                    }
                    if cov_resp.clicked() {
                        if let Some(src) = &self.collection_source {
                            let ymk = if self.is_playlist_editable(src) {
                                if let PlaylistSource::UserPlaylist { kind, .. } = src { Some(*kind) } else { None }
                            } else {
                                None
                            };
                            clicked_cover_change = Some((Self::playlist_cover_key(src), ymk));
                        } else if let Some(aid) = &self.collection_album_id {
                            clicked_cover_change = Some((Self::album_cover_key(aid), None));
                        }
                    }

                    ui.add_space(18.0);
                    ui.vertical(|ui| {
                        ui.add_space(4.0);
                        let kind_tag = if is_album_view {
                            "Альбом"
                        } else if self.collection_mix_id.is_some() {
                            "Локальный микс"
                        } else {
                            "Плейлист"
                        };
                        ui.label(RichText::new(kind_tag).font(font_bold(10.0)).color(c_text_gray()));
                        ui.add_space(2.0);
                        ui.label(RichText::new(&self.collection_title).font(font_bold(24.0)).color(Color32::WHITE));
                        ui.add_space(4.0);
                        let meta_line = if self.playlist_tracks.is_empty() {
                            self.collection_subtitle.clone()
                        } else {
                            let total_s: f32 = self.playlist_tracks.iter().map(|t| t.duration_sec).sum();
                            let mins = (total_s / 60.0).round() as u32;
                            format!("{}  ·  {} тр.  ·  {} мин", self.collection_subtitle, self.playlist_tracks.len(), mins)
                        };
                        ui.label(RichText::new(meta_line).size(12.6).color(c_text_muted()));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if !self.playlist_tracks.is_empty() && pill_action_btn(ui, "Слушать всё", true) {
                                let pool = self.playlist_tracks.clone();
                                let src_lbl = if self.collection_album_id.is_some() {
                                    format!("Альбом · {}", truncate_ellipsis(&self.collection_title, 24))
                                } else if self.collection_mix_id.is_some() {
                                    format!("Микс · {}", truncate_ellipsis(&self.collection_title, 24))
                                } else {
                                    format!("Плейлист · {}", truncate_ellipsis(&self.collection_title, 24))
                                };
                                self.set_playback_source(src_lbl);
                                self.start_track_from_pool(pool, 0, PlaybackContext::Playlist, ctx);
                            }
                        });
                    });
                });
            });

        let hr = hero_resp.response.rect;
        ui.painter().set(
            hero_bg_slot,
            egui::Shape::Vec(vec![
                egui::Shape::rect_filled(hr, Rounding::same(16.0), c_bg_card()),
                egui::Shape::rect_stroke(hr, Rounding::same(16.0), Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, 55))),
            ]),
        );

        if let Some((ckey, ymk)) = clicked_cover_change {
            self.pick_and_set_custom_cover(ckey, ymk, ctx);
        }
        ui.add_space(14.0);

        let can_remove = self
            .collection_source
            .as_ref()
            .map(|s| self.is_playlist_editable(s))
            .unwrap_or(false);
        let (mut p_idx, mut n_tr, mut q_tr, mut m_tr, mut a_tr, mut rm_tr) = (None, None, None, None, None, None);
        let total = self.playlist_tracks.len();
        let is_playing_now = self.is_playing;
        let sc = egui::ScrollArea::vertical().id_salt("col_tr_sc").show_rows(ui, 52.0, total, |ui, range| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for i in range {
                let tr = &self.playlist_tracks[i];
                let is_c = self.current_track.as_ref().map(|t| t.id == tr.id).unwrap_or(false);
                let act = if is_album_view {
                    track_row_album(ui, i + 10_000, i + 1, tr.provider, &tr.title, &tr.artist, tr.duration_sec, is_c, is_playing_now)
                } else {
                    track_row_with_queue_ex(ui, i + 10_000, tr.provider, &tr.title, &tr.artist, tr.cover_url.as_deref(), tr.duration_sec, is_c, true, can_remove)
                };
                if act.remove { rm_tr = Some(tr.clone()); }
                if act.open_artist { a_tr = Some(tr.clone()); }
                if act.play { p_idx = Some(i); }
                if act.play_next { n_tr = Some(tr.clone()); }
                if act.add_queue { q_tr = Some(tr.clone()); }
                if act.add_mix { m_tr = Some(tr.clone()); }
            }
        });
        paint_scroll_fades(ui.painter(), sc.inner_rect, active_palette().bg_main, 14.0);

        if let Some(t) = rm_tr {
            self.remove_track_from_current_playlist(t, ctx);
        } else if let Some(tr) = a_tr {
            self.open_track_artist_or_picker(&tr, ctx);
        } else if let Some(idx) = p_idx {
            let pool = self.playlist_tracks.clone();
            let src_lbl = if self.collection_album_id.is_some() {
                format!("Альбом · {}", truncate_ellipsis(&self.collection_title, 24))
            } else if self.collection_mix_id.is_some() {
                format!("Микс · {}", truncate_ellipsis(&self.collection_title, 24))
            } else {
                format!("Плейлист · {}", truncate_ellipsis(&self.collection_title, 24))
            };
            self.set_playback_source(src_lbl);
            self.start_track_from_pool(pool, idx, PlaybackContext::Playlist, ctx);
        }
        if let Some(t) = n_tr { self.enqueue_next(t); }
        if let Some(t) = q_tr { self.enqueue_last(t); }
        if let Some(t) = m_tr { self.pending_mix_track = Some(t); }
    }
}
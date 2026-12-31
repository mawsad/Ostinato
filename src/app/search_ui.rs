use super::OstinatoApp;
use crate::models::*;
use crate::theme::*;
use crate::ui_widgets::*;
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Sense, Stroke, Vec2};

impl OstinatoApp {
    pub(super) fn render_fullscreen_search(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.viewing_sublist && (self.artist_loading || self.viewing_artist.is_some()) {
            self.render_artist_profile(ui, ctx);
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Поиск").font(font_bold(20.0)).color(Color32::WHITE));
            ui.add_space(12.0);
            let cur_pi = match self.search_provider {
                TrackProvider::YouTubeMusic => 1,
                TrackProvider::SoundCloud => 2,
                _ => 0,
            };
            if let Some(pick) = segmented_tabs(ui, "search_prov_seg", &["Яндекс Музыка", "YouTube Music", "SoundCloud"], cur_pi) {
                self.search_provider = match pick {
                    1 => TrackProvider::YouTubeMusic,
                    2 => TrackProvider::SoundCloud,
                    _ => TrackProvider::Yandex,
                };
                if !self.search_query.trim().is_empty() {
                    self.trigger_search(ctx);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill_action_btn(ui, "Сон", false) {
                    self.toggle_sleep_mode(ctx);
                }
                ui.add_space(6.0);
                let yt_hl = self.search_provider == TrackProvider::YouTubeMusic;
                if pill_action_btn(ui, "+ Видео YouTube", yt_hl) {
                    self.yt_link_modal_open = true;
                    self.yt_link_error.clear();
                }
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let iw = (ui.available_width() - 108.0).max(150.0);
            let hint_txt = if self.search_provider == TrackProvider::YouTubeMusic {
                "Трек, артист или ссылка на видео YouTube (watch?v=... / youtu.be/...)..."
            } else {
                "Название трека, ремикса, артиста или ссылка на YouTube..."
            };
            let r = dark_text_input(ui, iw, 26.0, &mut self.search_query, hint_txt, false, true);
            if self.focus_search_next { r.request_focus(); self.focus_search_next = false; }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.trigger_search(ctx);
            }
            if pill_action_btn(ui, "Найти", true) {
                self.trigger_search(ctx);
            }
        });
        ui.add_space(14.0);

        if self.viewing_sublist {
            if self.artist_loading || self.viewing_artist.is_some() {
                self.render_artist_profile(ui, ctx);
                return;
            }
            if draw_back_link_btn(ui, "Назад к поиску") {
                self.viewing_sublist = false;
                self.viewing_artist = None;
                self.viewing_artist_releases = false;
                if !self.last_search_tracks.is_empty() {
                    self.search_tracks = self.last_search_tracks.clone();
                    self.search_header = self.last_search_header.clone();
                } else {
                    self.search_tracks.clear();
                    self.search_header.clear();
                }
            }
            ui.add_space(10.0);
        } else if self.search_provider != TrackProvider::Local {
            if !self.search_artists.is_empty() {
                section_header(ui, "Артисты");
                ui.add_space(5.0);
                let mut ch: Option<(String, String)> = None;
                ui.horizontal_wrapped(|ui| {
                    for a in &self.search_artists {
                        if artist_chip_card(ui, &a.name) {
                            ch = Some((a.id.clone(), a.name.clone()));
                        }
                    }
                });
                if let Some((id, nm)) = ch {
                    self.open_artist_profile(self.search_provider, Some(id), nm, ctx);
                }
                ui.add_space(10.0);
            }
            if !self.search_albums.is_empty() {
                section_header(ui, "Альбомы");
                ui.add_space(6.0);
                let mut ch: Option<AlbumItem> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                    for al in &self.search_albums {
                        let sub = match al.year {
                            Some(y) => format!("{} · {}", al.artist, y),
                            None => al.artist.clone(),
                        };
                        if media_cover_card(ui, &format!("srch_al_{}", al.id), &al.title, &sub, al.year.map(|y| y.to_string()).as_deref(), al.cover_url.as_deref(), 148.0, None).0 {
                            ch = Some(al.clone());
                        }
                    }
                });
                if let Some(al) = ch {
                    self.open_any_album(al, true, ctx);
                }
                ui.add_space(10.0);
            }
        }
        if !self.search_header.is_empty() {
            ui.label(RichText::new(&self.search_header).font(font_bold(12.5)).color(c_text_muted()));
            ui.add_space(6.0);
        }

        let (mut ap, mut an, mut aq, mut am, mut aa) = (None, None, None, None, None);
        let total = self.search_tracks.len();
        let sc_out = egui::ScrollArea::vertical().id_salt("fs_search_sc").show_rows(ui, 52.0, total, |ui, range| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for i in range {
                let tr = &self.search_tracks[i];
                let is_cur = self.current_track.as_ref().map(|c| c.id == tr.id).unwrap_or(false);
                let res = track_row_with_queue(ui, i, tr.provider, &tr.title, &tr.artist, tr.cover_url.as_deref(), tr.duration_sec, is_cur, true);
                if res.open_artist { aa = Some(tr.clone()); }
                if res.play { ap = Some(i); }
                if res.play_next { an = Some(tr.clone()); }
                if res.add_queue { aq = Some(tr.clone()); }
                if res.add_mix { am = Some(tr.clone()); }
            }
        });
        paint_scroll_fades(ui.painter(), sc_out.inner_rect, active_palette().bg_main, 14.0);

        if let Some(tr) = aa { self.open_track_artist_or_picker(&tr, ctx); }
        else if let Some(idx) = ap {
            let p = self.search_tracks.clone();
            let lbl = if self.search_header.starts_with("Видео с YouTube") {
                "YouTube · Видео".to_string()
            } else {
                format!("Поиск · {}", self.search_provider.short_tag())
            };
            self.set_playback_source(lbl);
            self.start_track_from_pool(p, idx, PlaybackContext::SearchOrArtist, ctx);
        }
        if let Some(t) = an { self.enqueue_next(t); }
        if let Some(t) = aq { self.enqueue_last(t); }
        if let Some(t) = am { self.pending_mix_track = Some(t); }
    }

    pub(super) fn format_grouped_u64(n: u64) -> String {
        let s = n.to_string();
        let mut out = String::with_capacity(s.len() + s.len() / 3);
        let len = s.len();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && (len - i) % 3 == 0 {
                out.push(' ');
            }
            out.push(ch);
        }
        out
    }

    pub(super) fn ru_plural(n: u64, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
        let m100 = n % 100;
        let m10 = n % 10;
        if (11..=19).contains(&m100) {
            many
        } else if m10 == 1 {
            one
        } else if (2..=4).contains(&m10) {
            few
        } else {
            many
        }
    }

    pub(super) fn render_artist_all_releases(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, profile: &ArtistProfile) {
        ui.horizontal(|ui| {
            if draw_back_link_btn(ui, "Назад к исполнителю") {
                self.viewing_artist_releases = false;
            }
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!("{} — все релизы", profile.name))
                    .font(font_bold(17.5))
                    .color(Color32::WHITE),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("Всего: {}", profile.albums.len()))
                        .size(11.4)
                        .color(c_text_gray()),
                );
            });
        });
        ui.add_space(10.0);

        let is_single = |al: &AlbumItem| {
            matches!(
                al.kind.as_deref(),
                Some("single") | Some("ep") | Some("mini-album")
            )
        };
        let singles_cnt = profile.albums.iter().filter(|a| is_single(a)).count();
        let albums_cnt = profile.albums.len().saturating_sub(singles_cnt);

        ui.horizontal(|ui| {
            if wave_filter_chip(ui, &format!("Все {}", profile.albums.len()), self.artist_releases_filter == 0) {
                self.artist_releases_filter = 0;
            }
            if albums_cnt > 0 && wave_filter_chip(ui, &format!("Альбомы {}", albums_cnt), self.artist_releases_filter == 1) {
                self.artist_releases_filter = 1;
            }
            if singles_cnt > 0 && wave_filter_chip(ui, &format!("Синглы и EP {}", singles_cnt), self.artist_releases_filter == 2) {
                self.artist_releases_filter = 2;
            }
        });
        ui.add_space(12.0);

        let vis_indices: Vec<usize> = profile
            .albums
            .iter()
            .enumerate()
            .filter_map(|(i, al)| {
                if self.artist_releases_filter == 1 && is_single(al) {
                    return None;
                }
                if self.artist_releases_filter == 2 && !is_single(al) {
                    return None;
                }
                Some(i)
            })
            .collect();

        let card_w = 156.0_f32;
        let gap = 14.0_f32;
        let card_h = (card_w - 16.0) + 74.0;
        let cols = (((ui.available_width() + gap) / (card_w + gap)).floor() as usize).max(1);
        let total_rows = if vis_indices.is_empty() {
            0
        } else {
            (vis_indices.len() - 1) / cols + 1
        };

        let mut open_al: Option<AlbumItem> = None;
        let sc = ui
            .scope(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
                egui::ScrollArea::vertical()
                    .id_salt("artist_all_rel_grid")
                    .show_rows(ui, card_h, total_rows, |ui, row_range| {
                        for row in row_range {
                            let start = row * cols;
                            let end = (start + cols).min(vis_indices.len());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for &idx in &vis_indices[start..end] {
                                    let al = &profile.albums[idx];
                                    let yr = al.year.map(|y| y.to_string());
                                    let kind_ru = if is_single(al) { "Сингл" } else { "Альбом" };
                                    let sub = match &yr {
                                        Some(y) => format!("{} · {}", y, kind_ru),
                                        None => kind_ru.to_string(),
                                    };
                                    if media_cover_card(
                                        ui,
                                        &format!("art_all_al_{}", al.id),
                                        &al.title,
                                        &sub,
                                        yr.as_deref(),
                                        al.cover_url.as_deref(),
                                        card_w,
                                        None,
                                    )
                                    .0
                                    {
                                        open_al = Some(al.clone());
                                    }
                                }
                            });
                        }
                    })
            })
            .inner;
        paint_scroll_fades(ui.painter(), sc.inner_rect, active_palette().bg_main, 14.0);
        if let Some(al) = open_al {
            self.open_any_album(al, true, ctx);
        }
    }

    pub(super) fn render_artist_all_tracks(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, profile: &ArtistProfile) {
        let mut play_all = false;
        ui.horizontal(|ui| {
            if draw_back_link_btn(ui, "Назад к исполнителю") {
                self.viewing_artist_tracks = false;
                self.artist_tracks_query.clear();
            }
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!("{} — все треки", profile.name))
                    .font(font_bold(17.5))
                    .color(Color32::WHITE),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !profile.popular_tracks.is_empty() && pill_action_btn(ui, "Слушать все", true) {
                    play_all = true;
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Всего: {}", profile.popular_tracks.len()))
                        .size(11.4)
                        .color(c_text_gray()),
                );
            });
        });
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let iw = (ui.available_width() - 96.0).clamp(180.0, 420.0);
            let r = dark_text_input(
                ui,
                iw,
                22.0,
                &mut self.artist_tracks_query,
                "Поиск внутри треков артиста...",
                false,
                true,
            );
            if self.focus_search_next {
                r.request_focus();
                self.focus_search_next = false;
            }
            if !self.artist_tracks_query.is_empty() && small_text_btn(ui, "Сбросить") {
                self.artist_tracks_query.clear();
            }
        });
        ui.add_space(10.0);

        let q_low = self.artist_tracks_query.trim().to_lowercase();
        let filtered_idx: Option<Vec<usize>> = if q_low.is_empty() {
            None
        } else {
            Some(
                profile
                    .popular_tracks
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| {
                        if contains_ignore_case(&t.title, &q_low) || contains_ignore_case(&t.artist, &q_low) {
                            Some(i)
                        } else {
                            None
                        }
                    })
                    .collect(),
            )
        };
        let total = filtered_idx
            .as_ref()
            .map(|v| v.len())
            .unwrap_or(profile.popular_tracks.len());

        if !q_low.is_empty() {
            ui.label(RichText::new(format!("Найдено: {}", total)).size(11.4).color(c_text_gray()));
            ui.add_space(6.0);
        }

        let (mut ap, mut an, mut aq, mut am, mut aa) = (None, None, None, None, None);
        if total == 0 {
            ui.add_space(24.0);
            ui.label(RichText::new("По этому запросу треков не найдено").size(12.5).color(c_text_gray()));
        } else {
            let sc = egui::ScrollArea::vertical().id_salt("artist_all_tracks_sc").show_rows(ui, 52.0, total, |ui, range| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for i in range {
                    let real_idx = filtered_idx.as_ref().map(|v| v[i]).unwrap_or(i);
                    let tr = &profile.popular_tracks[real_idx];
                    let is_cur = self.current_track.as_ref().map(|c| c.id == tr.id).unwrap_or(false);
                    let res = track_row_with_queue(
                        ui,
                        i + 40_000,
                        tr.provider,
                        &tr.title,
                        &tr.artist,
                        tr.cover_url.as_deref(),
                        tr.duration_sec,
                        is_cur,
                        true,
                    );
                    if res.open_artist && (tr.resolved_artists().len() > 1 || tr.artist_id.as_deref() != Some(profile.id.as_str())) {
                        aa = Some(tr.clone());
                    }
                    if res.play { ap = Some(i); }
                    if res.play_next { an = Some(tr.clone()); }
                    if res.add_queue { aq = Some(tr.clone()); }
                    if res.add_mix { am = Some(tr.clone()); }
                }
            });
            paint_scroll_fades(ui.painter(), sc.inner_rect, active_palette().bg_main, 14.0);
        }

        let build_pool = || -> Vec<TrackItem> {
            match &filtered_idx {
                None => profile.popular_tracks.clone(),
                Some(idxs) => idxs.iter().map(|&i| profile.popular_tracks[i].clone()).collect(),
            }
        };

        if play_all && total > 0 {
            self.set_playback_source(format!("Артист · {}", truncate_ellipsis(&profile.name, 22)));
            self.start_track_from_pool(build_pool(), 0, PlaybackContext::SearchOrArtist, ctx);
        } else if let Some(tr) = aa {
            self.open_track_artist_or_picker(&tr, ctx);
        } else if let Some(idx) = ap {
            self.set_playback_source(format!("Артист · {}", truncate_ellipsis(&profile.name, 22)));
            self.start_track_from_pool(build_pool(), idx, PlaybackContext::SearchOrArtist, ctx);
        }
        if let Some(t) = an { self.enqueue_next(t); }
        if let Some(t) = aq { self.enqueue_last(t); }
        if let Some(t) = am { self.pending_mix_track = Some(t); }
    }

    pub(super) fn render_artist_profile(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.artist_loading && self.viewing_artist.is_none() {
            ui.horizontal(|ui| {
                if draw_back_link_btn(ui, "Назад к поиску") {
                    self.viewing_sublist = false;
                    self.viewing_artist = None;
                    self.artist_loading = false;
                }
            });
            ui.add_space(36.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Загрузка профиля исполнителя...").font(font_bold(15.0)).color(c_text_muted()));
            });
            return;
        }

        let Some(profile) = self.viewing_artist.clone() else { return };

        if self.viewing_artist_releases {
            self.render_artist_all_releases(ui, ctx, &profile);
            return;
        }
        if self.viewing_artist_tracks {
            self.render_artist_all_tracks(ui, ctx, &profile);
            return;
        }

        ui.horizontal(|ui| {
            let back_lbl = if self.return_to_library_from_artist {
                "К коллекции"
            } else {
                "Назад к поиску"
            };
            if draw_back_link_btn(ui, back_lbl) {
                let back_lib = self.return_to_library_from_artist;
                self.return_to_library_from_artist = false;
                self.viewing_sublist = false;
                self.viewing_artist = None;
                self.viewing_artist_releases = false;
                self.artist_loading = false;
                if back_lib {
                    self.active_tab = LeftTab::Playlists;
                    self.library_section = 2;
                } else if !self.last_search_tracks.is_empty() {
                    self.search_tracks = self.last_search_tracks.clone();
                    self.search_header = self.last_search_header.clone();
                }
            }
        });
        ui.add_space(12.0);

        let mut play_popular = false;
        let mut toggle_like_artist = false;
        let mut start_artist_wave = false;
        let artist_is_liked = self.is_artist_liked(profile.provider, &profile.id);
        let mut open_album_item: Option<AlbumItem> = None;
        let mut open_avatar_hd: Option<(String, String, (u8, u8, u8))> = None;
        let mut open_all_releases = false;
        let mut open_all_tracks = false;
        let mut ap: Option<usize> = None;
        let mut an: Option<TrackItem> = None;
        let mut aq: Option<TrackItem> = None;
        let mut am: Option<TrackItem> = None;
        let mut aa: Option<TrackItem> = None;

        let sc_out = egui::ScrollArea::vertical().id_salt("artist_profile_sc").show(ui, |ui| {
            // --- Полноширинный Hero-баннер исполнителя ---
            let (r, g, b) = profile.provider.badge_rgb();
            let pal_a = active_palette();
            let hero_bg_slot = ui.painter().add(egui::Shape::Noop);
            let hero_w = (ui.available_width()).max(260.0);
            let hero_fr = egui::Frame::none()
                .fill(Color32::TRANSPARENT)
                .rounding(Rounding::same(16.0))
                .inner_margin(20.0)
                .show(ui, |ui| {
                    ui.set_width((hero_w - 40.0).max(220.0));
                    ui.horizontal(|ui| {
                        let av_side = 112.0;
                        let has_av = profile.avatar_url.is_some();
                        let (av_r, av_resp) = ui.allocate_exact_size(
                            Vec2::splat(av_side),
                            if has_av { Sense::click() } else { Sense::hover() },
                        );
                        if has_av && av_resp.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let (av_hov, av_prs, _) = animate_btn_feel(ctx, &av_resp, has_av);
                        let draw_av = av_r.expand(av_hov * 2.4 - av_prs * 2.2);
                        let av_rnd = Rounding::same(draw_av.width() * 0.5);
                        paint_radial_glow(ui.painter(), draw_av.center(), av_side * 0.80, pal_a.accent_neon, 0.16 + av_hov * 0.14);
                        paint_soft_shadow(ui.painter(), draw_av, av_rnd, 0.65);

                        if let Some(url) = &profile.avatar_url {
                            paint_uri_image(ui, cover_url_sized(url, 200), draw_av, av_rnd, Color32::WHITE);
                            let rim_a = (55.0 + av_hov * 100.0).min(175.0) as u8;
                            ui.painter().rect_stroke(draw_av, av_rnd, Stroke::new(1.1 + av_hov * 0.4, ThemePalette::ca(pal_a.border_dark, rim_a)));
                            show_nl_tooltip(&av_resp, "Открыть фото");
                            if av_resp.clicked() {
                                open_avatar_hd = Some((Self::hd_avatar_url(url), profile.name.clone(), (r, g, b)));
                            }
                        } else {
                            ui.painter().rect_filled(av_r, av_rnd, c_bg_void());
                            ui.painter().rect_stroke(av_r, av_rnd, Stroke::new(1.2_f32, ThemePalette::ca((r, g, b), 130)));
                            let initial: String = profile.name.chars().take(1).collect();
                            ui.painter().text(av_r.center(), egui::Align2::CENTER_CENTER, initial.to_uppercase(), font_bold(34.0), Color32::WHITE);
                        }

                        ui.add_space(18.0);
                        ui.vertical(|ui| {
                            ui.add_space(4.0);
                            // Бейдж сервиса
                            let prov_lbl = match profile.provider {
                                TrackProvider::Yandex => "Яндекс Музыка",
                                TrackProvider::SoundCloud => "SoundCloud",
                                TrackProvider::YouTubeMusic => "YouTube Music",
                                TrackProvider::Local => "Локально",
                            };
                            let bdg_w = (prov_lbl.chars().count() as f32 * 6.0 + 26.0).max(96.0);
                            let (bdg_r, _) = ui.allocate_exact_size(Vec2::new(bdg_w, 20.0), Sense::hover());
                            ui.painter().rect_filled(bdg_r, Rounding::same(7.0), ThemePalette::ca(pal_a.bg_void, 165));
                            ui.painter().rect_stroke(bdg_r, Rounding::same(7.0), Stroke::new(1.0_f32, ThemePalette::ca(pal_a.border_dark, 55)));
                            ui.painter().circle_filled(egui::pos2(bdg_r.left() + 9.5, bdg_r.center().y), 2.8, Color32::from_rgb(r, g, b));
                            ui.painter().text(egui::pos2(bdg_r.left() + 18.0, bdg_r.center().y), egui::Align2::LEFT_CENTER, prov_lbl, FontId::proportional(10.4), c_text_muted());

                            ui.add_space(4.0);
                            ui.label(RichText::new(&profile.name).font(font_bold(27.0)).color(Color32::WHITE));
                            ui.add_space(4.0);

                            // Статистика прослушиваний / слушателей / подписчиков
                            let mut stat_parts: Vec<String> = Vec::new();
                            if let Some(m) = profile.monthly_listeners {
                                stat_parts.push(format!(
                                    "{} {} в месяц",
                                    Self::format_grouped_u64(m),
                                    Self::ru_plural(m, "слушатель", "слушателя", "слушателей")
                                ));
                            }
                            if let Some(p) = profile.total_plays {
                                stat_parts.push(format!(
                                    "{} {}",
                                    Self::format_grouped_u64(p),
                                    Self::ru_plural(p, "прослушивание", "прослушивания", "прослушиваний")
                                ));
                            }
                            if let Some(fl) = profile.likes_or_followers {
                                let unit = match profile.provider {
                                    TrackProvider::Yandex => Self::ru_plural(fl, "лайк", "лайка", "лайков"),
                                    _ => Self::ru_plural(fl, "подписчик", "подписчика", "подписчиков"),
                                };
                                stat_parts.push(format!("{} {}", Self::format_grouped_u64(fl), unit));
                            }
                            if !stat_parts.is_empty() {
                                ui.label(RichText::new(stat_parts.join("  ·  ")).size(12.6).color(c_text_muted()));
                                ui.add_space(10.0);
                            } else {
                                ui.add_space(6.0);
                            }

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if !profile.popular_tracks.is_empty() && pill_action_btn(ui, "Слушать популярное", true) {
                                    play_popular = true;
                                }
                                let (hr, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                                let like_resp = draw_media_icon_btn_ex(
                                    ui,
                                    "art_prof_like",
                                    hr,
                                    MediaIcon::Heart(artist_is_liked),
                                    false,
                                    false,
                                    false,
                                    0.0,
                                    self.skin_assets.icons.get("like"),
                                );
                                show_nl_tooltip(
                                    &like_resp,
                                    if artist_is_liked { "Убрать из любимых" } else { "Добавить в любимых" },
                                );
                                if like_resp.clicked() {
                                    toggle_like_artist = true;
                                }
                                let can_artist_wave = match profile.provider {
                                    TrackProvider::Yandex => !self.config.token.trim().is_empty(),
                                    TrackProvider::YouTubeMusic | TrackProvider::SoundCloud => true,
                                    TrackProvider::Local => false,
                                };
                                if can_artist_wave && pill_action_btn(ui, "Волна", false) {
                                    start_artist_wave = true;
                                }
                            });
                        });

                        if hero_w >= 640.0 {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_space(6.0);
                                let draw_stat_tile = |ui: &mut egui::Ui, id_s: &str, val: String, lbl: &str, tip: &str| -> bool {
                                    let (tr, _) = ui.allocate_exact_size(Vec2::new(84.0, 56.0), Sense::hover());
                                    let resp = ui.interact(tr, ui.id().with(id_s), Sense::click());
                                    if resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    show_nl_tooltip(&resp, tip);
                                    let (th, tp, tc) = animate_btn_feel(ctx, &resp, true);
                                    let dr = tr.translate(Vec2::new(0.0, -th * 1.4)).shrink(tp * 1.3);
                                    let mut bg = lerp_color(
                                        ThemePalette::ca(pal_a.bg_void, 150),
                                        ThemePalette::ca(pal_a.bg_hover, 210),
                                        th,
                                    );
                                    if tc > 0.02 {
                                        bg = lerp_color(bg, Color32::WHITE, tc * 0.14);
                                    }
                                    let brd = lerp_color(
                                        ThemePalette::ca(pal_a.border_dark, 55),
                                        ThemePalette::ca(pal_a.accent_neon, 150),
                                        th,
                                    );
                                    ui.painter().rect_filled(dr, Rounding::same(11.0), bg);
                                    ui.painter().rect_stroke(dr, Rounding::same(11.0), Stroke::new(1.0_f32, brd));
                                    ui.painter().text(
                                        egui::pos2(dr.center().x, dr.center().y - 9.0),
                                        egui::Align2::CENTER_CENTER,
                                        val,
                                        font_bold(17.0),
                                        Color32::WHITE,
                                    );
                                    ui.painter().text(
                                        egui::pos2(dr.center().x, dr.center().y + 11.0),
                                        egui::Align2::CENTER_CENTER,
                                        lbl,
                                        FontId::proportional(10.2),
                                        lerp_color(c_text_gray(), c_text_pri(), th),
                                    );
                                    resp.clicked()
                                };
                                if !profile.popular_tracks.is_empty()
                                    && draw_stat_tile(ui, "art_stat_tr", profile.popular_tracks.len().to_string(), "треков", "Открыть все треки")
                                {
                                    open_all_tracks = true;
                                }
                                if !profile.albums.is_empty() {
                                    ui.add_space(6.0);
                                    if draw_stat_tile(ui, "art_stat_al", profile.albums.len().to_string(), "релизов", "Открыть все релизы") {
                                        open_all_releases = true;
                                    }
                                }
                            });
                        }
                    });
                });
            let hr = hero_fr.response.rect;
            ui.painter().set(
                hero_bg_slot,
                egui::Shape::Vec(vec![
                    egui::Shape::rect_filled(hr, Rounding::same(16.0), c_bg_card()),
                    egui::Shape::rect_stroke(hr, Rounding::same(16.0), Stroke::new(1.0_f32, ThemePalette::ca(pal_a.border_dark, 65))),
                ]),
            );

            // --- Популярные альбомы > (кликабельный заголовок как в Я.Музыке, открывает сетку всех релизов) ---
            if !profile.albums.is_empty() {
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    if section_link_header(ui, "Популярные альбомы", profile.albums.len()) {
                        open_all_releases = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if profile.albums.len() > 6 && small_text_btn(ui, "Все релизы >") {
                            open_all_releases = true;
                        }
                    });
                });
                ui.add_space(8.0);
                let fit_count = ((ui.available_width() / 160.0).floor() as usize).clamp(3, 8);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                    for al in profile.albums.iter().take(fit_count) {
                        let yr = al.year.map(|y| y.to_string());
                        let kind_ru = if matches!(al.kind.as_deref(), Some("single") | Some("ep")) {
                            "Сингл"
                        } else {
                            "Альбом"
                        };
                        let sub = match &yr {
                            Some(y) => format!("{} · {}", y, kind_ru),
                            None => al.artist.clone(),
                        };
                        if media_cover_card(
                            ui,
                            &format!("art_al_{}", al.id),
                            &al.title,
                            &sub,
                            yr.as_deref(),
                            al.cover_url.as_deref(),
                            148.0,
                            None,
                        )
                        .0
                        {
                            open_album_item = Some(al.clone());
                        }
                    }
                });
            }

            // --- Популярные треки (Топ-5 + «Смотреть все» со встроенным поиском) ---
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if section_link_header(ui, "Популярные треки", profile.popular_tracks.len()) {
                    open_all_tracks = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if profile.popular_tracks.len() > 5 && small_text_btn(ui, "Смотреть все >") {
                        open_all_tracks = true;
                    }
                });
            });
            ui.add_space(8.0);
            if profile.popular_tracks.is_empty() {
                ui.label(RichText::new("У этого исполнителя нет доступных треков").size(12.0).color(c_text_gray()));
            } else {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (i, tr) in profile.popular_tracks.iter().take(5).enumerate() {
                    let is_cur = self.current_track.as_ref().map(|c| c.id == tr.id).unwrap_or(false);
                    let res = track_row_with_queue(
                        ui,
                        i + 30_000,
                        tr.provider,
                        &tr.title,
                        &tr.artist,
                        tr.cover_url.as_deref(),
                        tr.duration_sec,
                        is_cur,
                        true,
                    );
                    if res.open_artist && (tr.resolved_artists().len() > 1 || tr.artist_id.as_deref() != Some(profile.id.as_str())) {
                        aa = Some(tr.clone());
                    }
                    if res.play { ap = Some(i); }
                    if res.play_next { an = Some(tr.clone()); }
                    if res.add_queue { aq = Some(tr.clone()); }
                    if res.add_mix { am = Some(tr.clone()); }
                }
                if profile.popular_tracks.len() > 5 {
                    ui.add_space(8.0);
                    if pill_action_btn(ui, "Смотреть все треки", false) {
                        open_all_tracks = true;
                    }
                }
            }
            ui.add_space(28.0);
        });
        paint_scroll_fades(ui.painter(), sc_out.inner_rect, active_palette().bg_main, 14.0);

        if let Some(av_data) = open_avatar_hd {
            self.avatar_lightbox_data = Some(av_data);
            self.avatar_lightbox_open = true;
        }
        if toggle_like_artist {
            self.toggle_artist_like(LikedArtistItem {
                id: profile.id.clone(),
                provider: profile.provider,
                name: profile.name.clone(),
                avatar_url: profile.avatar_url.clone(),
            });
        } else if start_artist_wave {
            let lbl = format!("В стиле: {}", truncate_ellipsis(&profile.name, 22));
            let st = match profile.provider {
                TrackProvider::YouTubeMusic => format!("ytm:artist:{}|{}", profile.id, profile.name),
                TrackProvider::SoundCloud => format!("sc:artist:{}|{}", profile.id, profile.name),
                _ => format!("artist:{}", profile.id),
            };
            self.active_tab = LeftTab::Wave;
            self.last_stage_tab = LeftTab::Wave;
            self.launch_wave_for_station(st, lbl, ctx);
        } else if open_all_releases {
            self.viewing_artist_releases = true;
            self.artist_releases_filter = 0;
        } else if open_all_tracks {
            self.viewing_artist_tracks = true;
            self.artist_tracks_query.clear();
        } else if play_popular {
            self.set_playback_source(format!("Артист · {}", truncate_ellipsis(&profile.name, 22)));
            self.start_track_from_pool(profile.popular_tracks.clone(), 0, PlaybackContext::SearchOrArtist, ctx);
        } else if let Some(al) = open_album_item {
            self.open_any_album(al, true, ctx);
        } else if let Some(tr) = aa {
            self.open_track_artist_or_picker(&tr, ctx);
        } else if let Some(idx) = ap {
            self.set_playback_source(format!("Артист · {}", truncate_ellipsis(&profile.name, 22)));
            self.start_track_from_pool(profile.popular_tracks.clone(), idx, PlaybackContext::SearchOrArtist, ctx);
        }
        if let Some(t) = an { self.enqueue_next(t); }
        if let Some(t) = aq { self.enqueue_last(t); }
        if let Some(t) = am { self.pending_mix_track = Some(t); }
    }
}
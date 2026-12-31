use super::OstinatoApp;
use crate::models::*;
use crate::theme::*;
use crate::ui_widgets::*;
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Sense, Stroke, Vec2};

#[derive(Clone)]
enum PaletteAction {
    TogglePlay,
    NextTrack,
    PrevTrack,
    LaunchWave,
    ToggleLyrics,
    ToggleShuffle,
    CycleRepeat,
    ToggleDevConsole,
    ToggleSleep,
    ToggleMascot,
    ToggleDesktopMascot,
    OpenMascotSettings,
    ToggleVoiceControl,
    OpenAiChat,
    ToggleProxy,
    OpenSettingsTab(u8),
    ToggleMascotSubtitles,
    SwitchTab(LeftTab),
    SetVibe(VibePreset),
    SetEq(&'static str),
    ApplySkin(String),
    SetOutputDevice(Option<String>),
    SelectPlaylist(usize),
    PlayTrack { pool_is_likes: bool, idx: usize },
    OpenYtLinkModal,
    SetPrimaryProvider(TrackProvider),
    ToggleCurrentCensored,
    OpenAntiCensorDbFolder,
}

#[derive(Clone)]
struct PaletteItem {
    title: String,
    subtitle: String,
    badge: &'static str,
    action: PaletteAction,
}

impl OstinatoApp {
    pub fn open_command_palette(&mut self) {
        self.cmd_palette_open = true;
        self.cmd_palette_query.clear();
        self.cmd_palette_sel = 0;
        self.cmd_palette_focus = true;
        self.player_more_open = false;
        self.player_more_pinned = false;
        self.card_menu_popup = None;
        self.artist_picker_popup = None;
    }

    pub(super) fn render_command_palette(&mut self, ctx: &egui::Context) {
        let anim = Self::modal_exp_ease(ctx, "cmd_palette_exp", self.cmd_palette_open);
        if anim <= 0.004 {
            return;
        }
        if !self.cmd_palette_open && anim <= 0.01 {
            return;
        }

        if Self::paint_modal_backdrop(ctx, "cmd_palette_bg", anim) {
            self.cmd_palette_open = false;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cmd_palette_open = false;
            return;
        }

        let q = self.cmd_palette_query.trim().to_lowercase();
        let mut items: Vec<PaletteItem> = Vec::with_capacity(48);

        let push_if = |items: &mut Vec<PaletteItem>, title: String, subtitle: String, badge: &'static str, action: PaletteAction| {
            if q.is_empty()
                || contains_ignore_case(&title, &q)
                || contains_ignore_case(&subtitle, &q)
                || contains_ignore_case(badge, &q)
            {
                items.push(PaletteItem { title, subtitle, badge, action });
            }
        };

        // 1. Быстрые действия
        push_if(&mut items, if self.is_playing { "Пауза".into() } else { "Воспроизвести".into() }, "Управление плеером".into(), "Space", PaletteAction::TogglePlay);
        push_if(&mut items, "Следующий трек".into(), "Пропустить текущий".into(), "→", PaletteAction::NextTrack);
        push_if(&mut items, "Предыдущий трек".into(), "Вернуться назад".into(), "←", PaletteAction::PrevTrack);
        push_if(&mut items, "Запустить волну / поток".into(), self.wave_station_label.clone(), "Волна", PaletteAction::LaunchWave);
        push_if(&mut items, "Встроить видео с YouTube по ссылке".into(), "Слушать звук из любого YouTube-видео как трек".into(), "YouTube", PaletteAction::OpenYtLinkModal);
        if let Some(cur) = &self.current_track {
            if cur.provider == TrackProvider::Yandex {
                let marked = self.anticensor.is_marked_by_player(cur);
                push_if(
                    &mut items,
                    if marked { "Снять пометку цензуры с трека".into() } else { "Пометить трек как зацензуренный".into() },
                    "Сохранить в anticensor_db_player.json".into(),
                    "Anti-Censor",
                    PaletteAction::ToggleCurrentCensored,
                );
            }
        }
        push_if(&mut items, "Открыть файл anticensor_db_player.json".into(), "Личная база Anti-Censor в Проводнике".into(), "Anti-Censor", PaletteAction::OpenAntiCensorDbFolder);
        push_if(&mut items, "Основной сервис: Яндекс Музыка".into(), "Сделать Яндекс Музыку главной".into(), "Сервис", PaletteAction::SetPrimaryProvider(TrackProvider::Yandex));
        push_if(&mut items, "Основной сервис: YouTube Music".into(), "Сделать YouTube Music главным".into(), "Сервис", PaletteAction::SetPrimaryProvider(TrackProvider::YouTubeMusic));
        push_if(&mut items, "Основной сервис: SoundCloud".into(), "Сделать SoundCloud главным".into(), "Сервис", PaletteAction::SetPrimaryProvider(TrackProvider::SoundCloud));
        push_if(&mut items, "Текст трека".into(), "Полноэкранный текст".into(), "L", PaletteAction::ToggleLyrics);
        push_if(&mut items, "Мои итоги".into(), "Статистика прослушиваний".into(), "Итоги", PaletteAction::SwitchTab(LeftTab::Stats));
        push_if(&mut items, "Коллекция".into(), "Плейлисты, альбомы и артисты".into(), "Раздел", PaletteAction::SwitchTab(LeftTab::Playlists));
        push_if(&mut items, "Мне нравится".into(), format!("Треков: {}", self.visible_likes.len()), "Раздел", PaletteAction::SwitchTab(LeftTab::Likes));
        push_if(&mut items, "Поиск музыки".into(), "Яндекс · YouTube · SoundCloud".into(), "Ctrl+F", PaletteAction::SwitchTab(LeftTab::Search));
        push_if(&mut items, "Звук и эквалайзер".into(), self.active_vibe.pill_label(), "Звук", PaletteAction::SwitchTab(LeftTab::Sound));
        push_if(&mut items, "Студия скинов".into(), self.config.active_theme.clone(), "Скин", PaletteAction::SwitchTab(LeftTab::Themes));
        push_if(&mut items, "Аккаунты".into(), "Подключения сервисов".into(), "Раздел", PaletteAction::SwitchTab(LeftTab::Accounts));
        push_if(&mut items, "Настройки".into(), "Автозапуск, вывод звука, хоткеи".into(), "Раздел", PaletteAction::SwitchTab(LeftTab::Settings));
        push_if(&mut items, if self.config.shuffle { "Выключить перемешивание".into() } else { "Включить перемешивание".into() }, "Режим очереди".into(), "Опция", PaletteAction::ToggleShuffle);
        push_if(&mut items, "Переключить повтор".into(), match self.config.repeat { RepeatMode::Off => "Выкл".into(), RepeatMode::All => "Весь список".into(), RepeatMode::One => "Один трек".into() }, "Опция", PaletteAction::CycleRepeat);
        push_if(&mut items, "Dev-консоль".into(), "Ctrl+Shift+D / F12".into(), "Диагностика", PaletteAction::ToggleDevConsole);
        push_if(&mut items, "Режим сна".into(), "Минимальное потребление ОЗУ".into(), "Сон", PaletteAction::ToggleSleep);
        push_if(&mut items, if self.config.mascot.enabled { "Скрыть маскота Ости".into() } else { "Показать маскота Ости".into() }, "Живой компаньон".into(), "Ости", PaletteAction::ToggleMascot);
        push_if(&mut items, if self.config.mascot.desktop_mode { "Убрать Ости с рабочего стола".into() } else { "Ости поверх рабочего стола".into() }, "Ходит по панели задач + мини-плеер".into(), "Десктоп", PaletteAction::ToggleDesktopMascot);
        push_if(&mut items, "Настройки маскота Ости".into(), "Студия скинов · вкладка Маскот".into(), "Визуал", PaletteAction::OpenMascotSettings);
        push_if(&mut items, if self.config.voice.enabled { "Выключить голосовые команды".into() } else { "Включить голосовые команды".into() }, "Windows Speech + Отпечатки".into(), "Голос", PaletteAction::ToggleVoiceControl);
        push_if(&mut items, "Чат с ИИ-маскотом".into(), "Общение, выбор персонажа и управление плеером".into(), "ИИ", PaletteAction::OpenAiChat);
        push_if(&mut items, if self.config.ai.mascot_subtitles { "Скрыть текст ИИ над маскотом".into() } else { "Показать текст ИИ над маскотом".into() }, "Статус «Слушаю», «Думаю» и субтитры ответа".into(), "ИИ", PaletteAction::ToggleMascotSubtitles);
        push_if(&mut items, if self.config.proxy.enabled { "Выключить глобальный прокси".into() } else { "Включить глобальный прокси".into() }, "Весь сетевой трафик".into(), "Сеть", PaletteAction::ToggleProxy);
        push_if(&mut items, "Настройки · ИИ и озвучка".into(), "Модель, персонаж, Gemini TTS / Fish / ElevenLabs".into(), "ИИ", PaletteAction::OpenSettingsTab(1));
        push_if(&mut items, "Настройки · Голосовые команды".into(), "Микрофон, пороги схожести, калибровка".into(), "Голос", PaletteAction::OpenSettingsTab(2));
        push_if(&mut items, "Настройки · Прокси и сеть".into(), "HTTP / SOCKS5 и системный прокси Windows".into(), "Сеть", PaletteAction::OpenSettingsTab(3));

        // 2. Пресеты звука Vibe & EQ
        for preset in [
            VibePreset::Off,
            VibePreset::SlowedReverb,
            VibePreset::Nightcore,
            VibePreset::LoFi,
            VibePreset::Spatial8D,
            VibePreset::Muffled,
        ] {
            let lbl = if preset == VibePreset::Off {
                "Выключить эффекты Vibe".to_string()
            } else {
                format!("Vibe: {}", preset.label())
            };
            push_if(&mut items, lbl, "Эффект звучания".into(), "Vibe", PaletteAction::SetVibe(preset));
        }
        for eq_name in ["Обычный", "Бас", "Вокал", "Клуб", "Рок", "Мягкий"] {
            push_if(&mut items, format!("EQ: {}", eq_name), "Пресет эквалайзера".into(), "EQ", PaletteAction::SetEq(eq_name));
        }

        // 3. Скины и темы
        for sk in &self.available_skins {
            push_if(&mut items, format!("Скин: {}", sk), "Оформление".into(), "Скин", PaletteAction::ApplySkin(sk.clone()));
        }
        for built_in in ["Neverlose Blue", "Void Crimson", "Emerald Mist", "Amethyst Haze", "Obsidian Gold", "Snow Light"] {
            if !self.available_skins.iter().any(|s| s == built_in) {
                push_if(&mut items, format!("Тема: {}", built_in), "Встроенная палитра".into(), "Тема", PaletteAction::ApplySkin(built_in.to_string()));
            }
        }

        // 4. Устройства вывода
        push_if(&mut items, "Вывод: Системное по умолчанию".into(), "Аудиоустройство".into(), "Вывод", PaletteAction::SetOutputDevice(None));
        for dev in &self.audio_devices {
            push_if(&mut items, format!("Вывод: {}", dev), "Аудиоустройство".into(), "Вывод", PaletteAction::SetOutputDevice(Some(dev.clone())));
        }

        // 5. Плейлисты
        for (i, pl) in self.playlists.iter().enumerate().take(24) {
            push_if(&mut items, pl.title.clone(), pl.subtitle.clone(), "Плейлист", PaletteAction::SelectPlaylist(i));
        }

        // 6. Треки из «Мне нравится» и локальной папки (когда введён запрос или как топ-подсказки)
        if !q.is_empty() {
            let mut matched_tracks = 0usize;
            for (i, tr) in self.visible_likes.iter().enumerate() {
                if contains_ignore_case(&tr.title, &q) || contains_ignore_case(&tr.artist, &q) {
                    items.push(PaletteItem {
                        title: tr.title.clone(),
                        subtitle: tr.artist.clone(),
                        badge: tr.provider.short_tag(),
                        action: PaletteAction::PlayTrack { pool_is_likes: true, idx: i },
                    });
                    matched_tracks += 1;
                    if matched_tracks >= 14 {
                        break;
                    }
                }
            }
            for (i, tr) in self.local_tracks.iter().enumerate() {
                if contains_ignore_case(&tr.title, &q) || contains_ignore_case(&tr.artist, &q) {
                    items.push(PaletteItem {
                        title: tr.title.clone(),
                        subtitle: tr.artist.clone(),
                        badge: "Локально",
                        action: PaletteAction::PlayTrack { pool_is_likes: false, idx: i },
                    });
                    matched_tracks += 1;
                    if matched_tracks >= 20 {
                        break;
                    }
                }
            }
        }

        items.truncate(64);
        if items.is_empty() {
            self.cmd_palette_sel = 0;
        } else if self.cmd_palette_sel >= items.len() {
            self.cmd_palette_sel = items.len() - 1;
        }

        let (key_down, key_up, key_enter) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::Enter),
            )
        });
        if key_down && !items.is_empty() {
            self.cmd_palette_sel = (self.cmd_palette_sel + 1) % items.len();
        } else if key_up && !items.is_empty() {
            self.cmd_palette_sel = if self.cmd_palette_sel == 0 { items.len() - 1 } else { self.cmd_palette_sel - 1 };
        }

        let mut chosen: Option<PaletteAction> = None;
        if key_enter {
            if let Some(it) = items.get(self.cmd_palette_sel) {
                chosen = Some(it.action.clone());
            }
        }

        let pal = active_palette();
        let screen = ctx.screen_rect();
        let modal_w = (screen.width() - 64.0).clamp(400.0, 560.0);
        let top_y = screen.top() + (screen.height() * 0.14).clamp(48.0, 120.0) + (1.0 - anim) * 14.0;
        let pos = egui::pos2(screen.center().x - modal_w * 0.5, top_y);

        egui::Area::new(egui::Id::new("ostinato_cmd_palette"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let frame = egui::Frame::none()
                    .fill(ThemePalette::ca(pal.bg_panel, (248.0 * anim) as u8))
                    .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (85.0 * anim) as u8)))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(egui::Margin::same(14.0));
                let fr = frame.show(ui, |ui| {
                    ui.set_width(modal_w - 28.0);
                    let r = dark_text_input(
                        ui,
                        ui.available_width(),
                        28.0,
                        &mut self.cmd_palette_query,
                        "Команда, трек, плейлист, скин или пресет...",
                        false,
                        true,
                    );
                    if self.cmd_palette_focus {
                        r.request_focus();
                        self.cmd_palette_focus = false;
                    }
                    if r.changed() {
                        self.cmd_palette_sel = 0;
                    }
                    ui.add_space(10.0);

                    if items.is_empty() {
                        ui.add_space(12.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Ничего не найдено").size(12.2).color(c_text_gray()));
                        });
                        ui.add_space(12.0);
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("cmd_pal_sc")
                            .max_height((screen.height() * 0.48).clamp(200.0, 380.0))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                let pointer_moved = ctx.input(|i| i.pointer.delta().length_sq() > 0.25);
                                let sel_slot = ui.painter().add(egui::Shape::Noop);
                                let mut sel_target_rect: Option<egui::Rect> = None;
                                for (idx, item) in items.iter().enumerate() {
                                    let is_sel = idx == self.cmd_palette_sel;
                                    let (rr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
                                    if resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                        if pointer_moved {
                                            self.cmd_palette_sel = idx;
                                        }
                                    }
                                    if is_sel {
                                        sel_target_rect = Some(rr);
                                        if key_down || key_up {
                                            resp.scroll_to_me(Some(egui::Align::Center));
                                        }
                                    }
                                    ui.painter().text(
                                        egui::pos2(rr.left() + 14.0, rr.top() + 13.0),
                                        egui::Align2::LEFT_CENTER,
                                        truncate_ellipsis(&item.title, 44),
                                        if is_sel { font_bold(12.6) } else { FontId::proportional(12.4) },
                                        if is_sel { Color32::WHITE } else { c_text_pri() },
                                    );
                                    ui.painter().text(
                                        egui::pos2(rr.left() + 14.0, rr.top() + 28.5),
                                        egui::Align2::LEFT_CENTER,
                                        truncate_ellipsis(&item.subtitle, 48),
                                        FontId::proportional(10.6),
                                        c_text_gray(),
                                    );

                                    let bw = (item.badge.chars().count() as f32 * 6.2 + 14.0).max(38.0);
                                    let br = egui::Rect::from_center_size(
                                        egui::pos2(rr.right() - bw * 0.5 - 10.0, rr.center().y),
                                        Vec2::new(bw, 20.0),
                                    );
                                    ui.painter().rect_filled(
                                        br,
                                        Rounding::same(6.0),
                                        Color32::from_white_alpha(if is_sel { 22 } else { 12 }),
                                    );
                                    ui.painter().text(
                                        br.center(),
                                        egui::Align2::CENTER_CENTER,
                                        item.badge,
                                        FontId::proportional(9.8),
                                        if is_sel { Color32::WHITE } else { c_text_muted() },
                                    );

                                    if resp.clicked() {
                                        chosen = Some(item.action.clone());
                                    }
                                }
                                if let Some(tr) = sel_target_rect {
                                    let y_id = egui::Id::new("cmd_pal_sel_y");
                                    let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
                                    let prev_y = ctx.data(|d| d.get_temp::<f32>(y_id)).unwrap_or(tr.top());
                                    let dy = tr.top() - prev_y;
                                    let cur_y = if dy.abs() > 0.35 && dy.abs() < 320.0 {
                                        ctx.request_repaint();
                                        prev_y + dy * (1.0 - (-dt * 24.0).exp())
                                    } else {
                                        tr.top()
                                    };
                                    ctx.data_mut(|d| d.insert_temp(y_id, cur_y));
                                    let slide_r = egui::Rect::from_min_size(egui::pos2(tr.left(), cur_y), tr.size());
                                    let bar = egui::Rect::from_min_size(
                                        egui::pos2(slide_r.left() + 3.0, slide_r.top() + 9.0),
                                        Vec2::new(2.6, 22.0),
                                    );
                                    ui.painter().set(
                                        sel_slot,
                                        egui::Shape::Vec(vec![
                                            egui::Shape::rect_filled(slide_r, Rounding::same(9.0), ThemePalette::ca(pal.accent_neon, 36)),
                                            egui::Shape::rect_filled(bar, Rounding::same(1.3), c_neon()),
                                        ]),
                                    );
                                }
                            });
                    }
                });
                paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(16.0), 0.75 * anim);
            });

        if let Some(act) = chosen {
            self.cmd_palette_open = false;
            match act {
                PaletteAction::TogglePlay => self.toggle_play_pause(ctx),
                PaletteAction::NextTrack => self.step_next(false, false, ctx),
                PaletteAction::PrevTrack => self.step_prev_or_restart(ctx),
                PaletteAction::LaunchWave => self.launch_or_shake_wave(ctx),
                PaletteAction::ToggleLyrics => {
                    if self.current_track.is_some() {
                        self.show_lyrics = !self.show_lyrics;
                        if self.show_lyrics {
                            self.request_lyrics_for_current(ctx);
                        }
                    }
                }
                PaletteAction::ToggleShuffle => self.toggle_shuffle(),
                PaletteAction::CycleRepeat => self.cycle_repeat(),
                PaletteAction::ToggleDevConsole => self.dev_console_open = !self.dev_console_open,
                PaletteAction::ToggleSleep => self.toggle_sleep_mode(ctx),
                PaletteAction::ToggleMascot => {
                    self.config.mascot.enabled = !self.config.mascot.enabled;
                    self.mark_config_dirty();
                }
                PaletteAction::ToggleDesktopMascot => {
                    if !self.config.mascot.enabled { self.config.mascot.enabled = true; }
                    self.config.mascot.desktop_mode = !self.config.mascot.desktop_mode;
                    self.mark_config_dirty();
                }
                PaletteAction::OpenMascotSettings => {
                    self.show_lyrics = false;
                    self.mascot_edit_mode = false;
                    self.active_tab = LeftTab::Themes;
                    self.theme_studio_tab = 2;
                }
                PaletteAction::ToggleVoiceControl => {
                    self.config.voice.enabled = !self.config.voice.enabled;
                    self.mark_config_dirty();
                }
                PaletteAction::OpenAiChat => {
                    self.ai_chat_open = true;
                }
                PaletteAction::ToggleProxy => {
                    self.config.proxy.enabled = !self.config.proxy.enabled;
                    self.apply_proxy_settings(ctx);
                    self.set_status(
                        if self.config.proxy.enabled { "Глобальный прокси включён" } else { "Глобальный прокси выключен" },
                        Some(3),
                    );
                }
                PaletteAction::OpenSettingsTab(tab_idx) => {
                    self.show_lyrics = false;
                    self.mascot_edit_mode = false;
                    self.active_tab = LeftTab::Settings;
                    self.settings_tab = tab_idx;
                }
                PaletteAction::ToggleMascotSubtitles => {
                    self.config.ai.mascot_subtitles = !self.config.ai.mascot_subtitles;
                    if !self.config.ai.mascot_subtitles {
                        self.mascot_engine.clear_ai_banner();
                    }
                    self.mark_config_dirty();
                }
                PaletteAction::SwitchTab(tab) => {
                    self.show_lyrics = false;
                    self.mascot_edit_mode = false;
                    if matches!(tab, LeftTab::Likes | LeftTab::Wave) {
                        self.last_stage_tab = tab;
                    }
                    self.active_tab = tab;
                    if tab == LeftTab::Stats {
                        self.stats_period_changed_at = std::time::Instant::now();
                    }
                }
                PaletteAction::SetVibe(preset) => {
                    self.active_vibe = VibeSettings::from_preset(preset);
                    self.config.vibe = self.active_vibe.clone();
                    if let Some(cur) = &self.current_track {
                        self.config.track_vibes.remove(&cur.id);
                    }
                    self.sync_audio_dsp();
                    self.sync_discord_presence();
                    self.mark_config_dirty();
                    self.set_status(format!("Звук: {}", preset.label()), Some(3));
                }
                PaletteAction::SetEq(name) => {
                    self.config.eq.bands = EqSettings::preset_bands(name);
                    self.config.eq.enabled = name != "Обычный";
                    self.sync_audio_dsp();
                    self.mark_config_dirty();
                    self.set_status(format!("EQ: {}", name), Some(3));
                }
                PaletteAction::ApplySkin(sk) => {
                    self.apply_selected_theme(&sk, ctx);
                    self.set_status(format!("Тема: {}", sk), Some(3));
                }
                PaletteAction::SetOutputDevice(dev) => {
                    self.config.output_device = dev.clone();
                    self.mark_config_dirty();
                    let _ = self.audio_tx.send(crate::audio::AudioCmd::SetOutputDevice(dev));
                    self.set_status("Устройство вывода обновлено", Some(3));
                }
                PaletteAction::SelectPlaylist(idx) => {
                    self.active_tab = LeftTab::Playlists;
                    self.select_playlist(idx, ctx);
                }
                PaletteAction::OpenYtLinkModal => {
                    self.yt_link_modal_open = true;
                    self.yt_link_error.clear();
                }
                PaletteAction::SetPrimaryProvider(prov) => {
                    self.set_primary_provider(prov, ctx);
                }
                PaletteAction::ToggleCurrentCensored => {
                    self.toggle_current_track_censored(ctx);
                }
                PaletteAction::OpenAntiCensorDbFolder => {
                    crate::anticensor::reveal_player_db_in_explorer();
                }
                PaletteAction::PlayTrack { pool_is_likes, idx } => {
                    if pool_is_likes {
                        let pool = self.visible_likes.clone();
                        self.set_playback_source("Мне нравится");
                        self.start_track_from_pool(pool, idx, PlaybackContext::Playlist, ctx);
                        self.active_pool_is_ym_likes = true;
                    } else {
                        let pool = self.local_tracks.clone();
                        self.set_playback_source("Локальные файлы");
                        self.start_track_from_pool(pool, idx, PlaybackContext::Local, ctx);
                    }
                }
            }
        }
    }
}

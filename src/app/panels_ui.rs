use super::{FileDialogKind, OstinatoApp};
use crate::api::extract_token;
use crate::audio::{audio_cache_stats, clear_audio_cache, list_audio_output_devices, AudioCmd};
use crate::models::*;
use crate::theme::*;
use crate::ui_widgets::*;
use crate::ytmusic::clear_ytm_login_profile;
use eframe::egui::{self, Color32, FontId, RichText, Rounding, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

impl OstinatoApp {
    pub(super) fn paint_oobe_ambient_bg(
        painter: &egui::Painter,
        rect: egui::Rect,
        accent_rgb: (u8, u8, u8),
        t_sec: f32,
    ) {
        paint_oobe_luxury_backdrop(painter, rect, accent_rgb, t_sec);
    }

    fn paint_oobe_step_dots(painter: &egui::Painter, rect: egui::Rect, step_idx: u8, total: u8, accent_rgb: (u8, u8, u8), alpha: f32) {
        if alpha <= 0.02 || total == 0 {
            return;
        }
        let cy = rect.bottom() - 22.0;
        let spacing = 14.0_f32;
        let total_w = (total as f32 - 1.0) * spacing;
        let x0 = rect.center().x - total_w * 0.5;
        for i in 0..total {
            let cx = x0 + i as f32 * spacing;
            if i == step_idx {
                let pill = egui::Rect::from_center_size(egui::pos2(cx, cy), Vec2::new(16.0, 4.5));
                painter.rect_filled(pill, Rounding::same(2.25), ThemePalette::ca(accent_rgb, (235.0 * alpha) as u8));
            } else {
                painter.circle_filled(egui::pos2(cx, cy), 2.4, Color32::from_white_alpha((64.0 * alpha) as u8));
            }
        }
    }

    pub(super) fn render_onboarding(&mut self, ctx: &egui::Context) {
        let pal = active_palette();
        let t_now = ctx.input(|i| i.time) as f32;
        let target_rgb = match self.oobe_stage {
            OobeStage::SetupYandex => TrackProvider::Yandex.badge_rgb(),
            OobeStage::SetupYouTubeMusic => TrackProvider::YouTubeMusic.badge_rgb(),
            OobeStage::SetupSoundCloud => TrackProvider::SoundCloud.badge_rgb(),
            OobeStage::SelectProvider => self.config.primary_provider.badge_rgb(),
            OobeStage::Intro | OobeStage::Eula => pal.accent_neon,
        };
        // Плавная интерполяция оттенка фона при переключении шага/сервиса
        let rgb_id = egui::Id::new("oobe_ambient_rgb");
        let cur_rgb_f: [f32; 3] = ctx.data(|d| {
            d.get_temp::<[f32; 3]>(rgb_id)
                .unwrap_or([target_rgb.0 as f32, target_rgb.1 as f32, target_rgb.2 as f32])
        });
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let ck = 1.0 - (-dt * 4.5).exp();
        let next_rgb_f = [
            cur_rgb_f[0] + (target_rgb.0 as f32 - cur_rgb_f[0]) * ck,
            cur_rgb_f[1] + (target_rgb.1 as f32 - cur_rgb_f[1]) * ck,
            cur_rgb_f[2] + (target_rgb.2 as f32 - cur_rgb_f[2]) * ck,
        ];
        ctx.data_mut(|d| d.insert_temp(rgb_id, next_rgb_f));
        let amb_rgb = (
            next_rgb_f[0].round().clamp(0.0, 255.0) as u8,
            next_rgb_f[1].round().clamp(0.0, 255.0) as u8,
            next_rgb_f[2].round().clamp(0.0, 255.0) as u8,
        );

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(c_bg_void()))
            .show(ctx, |ui| {
                let full_r = ui.max_rect();
                Self::paint_oobe_ambient_bg(ui.painter(), full_r, amb_rgb, t_now);
                ctx.request_repaint_after(Duration::from_millis(24));

                match self.oobe_stage {
                    // =========================================================
                    // ШАГ 0: КИНЕМАТОГРАФИЧНОЕ ПРИВЕТСТВИЕ В СТИЛЕ WINDOWS 10
                    // =========================================================
                    OobeStage::Intro => {
                        ctx.request_repaint();
                        let el = self.oobe_started_at.elapsed().as_secs_f32();
                        let skip_key = ctx.input(|i| {
                            i.key_pressed(egui::Key::Escape)
                                || i.key_pressed(egui::Key::Space)
                                || i.key_pressed(egui::Key::Enter)
                                || (el > 0.30 && i.pointer.primary_clicked())
                        });
                        let total_dur = 3.65_f32;
                        if skip_key || el >= total_dur {
                            let next = if !self.config.eula_accepted || self.oobe_force_show_eula {
                                OobeStage::Eula
                            } else {
                                OobeStage::SelectProvider
                            };
                            self.set_oobe_stage(next);
                            return;
                        }

                        // Фаза 1 (0.00..1.45с): «Привет.» — культовая пауза и дыхание как в Windows 10 OOBE
                        if el < 1.50 {
                            let fi = smoothstep(el / 0.45);
                            let fo = smoothstep((1.45 - el) / 0.36);
                            let a = (fi * fo).clamp(0.0, 1.0);
                            let y_off = (1.0 - fi) * 14.0 - (1.0 - fo) * 6.0;
                            let c = egui::pos2(full_r.center().x, full_r.center().y - 4.0 + y_off);
                            ui.painter().text(
                                c,
                                egui::Align2::CENTER_CENTER,
                                "Привет.",
                                font_bold(46.0),
                                Color32::from_white_alpha((a * 255.0) as u8),
                            );
                            paint_oobe_luminous_hairline(
                                ui.painter(),
                                egui::pos2(c.x, c.y + 34.0),
                                74.0 * fi,
                                amb_rgb,
                                a * 0.85,
                            );
                        } else {
                            // Фаза 2 (1.50..3.65с): «Добро пожаловать в Ostinato.»
                            let t2 = el - 1.50;
                            let fi = smoothstep(t2 / 0.48);
                            let fo = smoothstep((total_dur - el) / 0.42);
                            let a = (fi * fo).clamp(0.0, 1.0);
                            let y_off = (1.0 - fi) * 14.0 - (1.0 - fo) * 6.0;
                            let c = egui::pos2(full_r.center().x, full_r.center().y - 10.0 + y_off);

                            ui.painter().text(
                                c,
                                egui::Align2::CENTER_CENTER,
                                "Добро пожаловать в Ostinato.",
                                font_bold(33.0),
                                Color32::from_white_alpha((a * 255.0) as u8),
                            );
                            paint_oobe_luminous_hairline(
                                ui.painter(),
                                egui::pos2(c.x, c.y + 26.0),
                                128.0 * fi,
                                amb_rgb,
                                a * 0.90,
                            );
                            let sub_a = (smoothstep((t2 - 0.22) / 0.45) * fo).clamp(0.0, 1.0);
                            ui.painter().text(
                                egui::pos2(c.x, c.y + 46.0),
                                egui::Align2::CENTER_CENTER,
                                "Яндекс Музыка  ·  YouTube Music  ·  SoundCloud",
                                FontId::proportional(13.6),
                                ThemePalette::ca(pal.text_muted, (sub_a * 225.0) as u8),
                            );
                        }

                        let hint_a = smoothstep((el - 0.9) / 0.5) * smoothstep((total_dur - el) / 0.4);
                        if hint_a > 0.02 {
                            ui.painter().text(
                                egui::pos2(full_r.center().x, full_r.bottom() - 28.0),
                                egui::Align2::CENTER_CENTER,
                                "Нажмите, чтобы пропустить",
                                FontId::proportional(11.0),
                                ThemePalette::ca(pal.text_gray, (hint_a * 160.0) as u8),
                            );
                        }
                    }

                    // =========================================================
                    // ШАГ 1: ЛИЦЕНЗИОННОЕ СОГЛАШЕНИЕ И ОТКАЗ ОТ ОТВЕТСТВЕННОСТИ
                    // =========================================================
                    OobeStage::Eula => {
                        let st_el = self.oobe_stage_at.elapsed().as_secs_f32();
                        let ease = smoothstep(st_el / 0.40);
                        if ease < 1.0 {
                            ctx.request_repaint();
                        }
                        let slide_y = (1.0 - ease) * 16.0;
                        let card_w = (full_r.width() - 64.0).clamp(420.0, 650.0);
                        let scroll_h = (full_r.height() - 320.0).clamp(160.0, 310.0);
                        let est_h = scroll_h + 230.0;
                        let top_pad = ((full_r.height() - est_h) * 0.45).max(18.0) + slide_y;

                        let mut do_accept = false;
                        let mut do_decline = false;

                        ui.vertical_centered(|ui| {
                            ui.add_space(top_pad);
                            let eula_bg_slot = ui.painter().add(egui::Shape::Noop);
                            let fr = egui::Frame::none()
                                .fill(Color32::TRANSPARENT)
                                .rounding(Rounding::same(18.0))
                                .inner_margin(egui::Margin::symmetric(28.0, 24.0))
                                .show(ui, |ui| {
                                    ui.set_width(card_w);

                                    // Аккуратный бейдж + заголовок
                                    ui.horizontal(|ui| {
                                        let (br, _) = ui.allocate_exact_size(Vec2::new(178.0, 22.0), Sense::hover());
                                        ui.painter().rect(
                                            br,
                                            Rounding::same(11.0),
                                            ThemePalette::ca(amb_rgb, (28.0 * ease) as u8),
                                            Stroke::new(1.0_f32, ThemePalette::ca(amb_rgb, (95.0 * ease) as u8)),
                                        );
                                        ui.painter().text(
                                            br.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "Лицензионное соглашение",
                                            font_bold(10.6),
                                            ThemePalette::ca(amb_rgb, (240.0 * ease) as u8),
                                        );
                                    });
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("Условия использования Ostinato")
                                            .font(font_bold(22.0))
                                            .color(Color32::from_white_alpha((255.0 * ease) as u8)),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new("Пожалуйста, ознакомьтесь с правовой информацией перед началом работы.")
                                            .size(12.2)
                                            .color(c_text_muted().gamma_multiply(ease)),
                                    );
                                    ui.add_space(14.0);

                                    // Прокручиваемый текст юридического соглашения
                                    egui::Frame::none()
                                        .fill(ThemePalette::ca(pal.bg_void, (215.0 * ease) as u8))
                                        .stroke(Stroke::new(1.0_f32, ThemePalette::ca(pal.border_dark, (110.0 * ease) as u8)))
                                        .rounding(Rounding::same(12.0))
                                        .inner_margin(egui::Margin::symmetric(16.0, 12.0))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            let sc = egui::ScrollArea::vertical()
                                                .id_salt("oobe_eula_scroll")
                                                .max_height(scroll_h)
                                                .show(ui, |ui| {
                                                    let clauses: &[(&str, &str)] = &[
                                                        (
                                                            "1. Независимый статус и товарные знаки",
                                                            "Ostinato является независимым неофициальным клиентским программным обеспечением (графическим интерфейсом). Приложение не связано, не аффилировано, не одобрено и не спонсируется ООО «Яндекс», Google LLC (YouTube / YouTube Music), SoundCloud Global Limited & Co. KG или иными правообладателями. Все товарные знаки, логотипы, названия и медиаматериалы принадлежат их законным владельцам.",
                                                        ),
                                                        (
                                                            "2. Отсутствие хостинга и распространения контента",
                                                            "Ostinato не размещает на собственных серверах, не распространяет и не продаёт аудиозаписи или иные объекты авторского права. Программа лишь обращается к внешним публичным и пользовательским интерфейсам (API) напрямую с устройства пользователя от его имени и с использованием его собственных учётных записей.",
                                                        ),
                                                        (
                                                            "3. Ответственность пользователя",
                                                            "Пользователь самостоятельно несёт полную ответственность за соблюдение применимого законодательства об авторском праве и смежных правах, пользовательских соглашений подключаемых сервисов, а также за сохранность своих токенов, cookie-файлов и локальных аудиофайлов. Вы подтверждаете, что используете приложение исключительно в личных некоммерческих целях.",
                                                        ),
                                                        (
                                                            "4. Предоставление «КАК ЕСТЬ» (AS IS)",
                                                            "Программное обеспечение предоставляется на условиях «КАК ЕСТЬ» без каких-либо явных или подразумеваемых гарантий, включая гарантии бесперебойной работы, совместимости, точности или пригодности для конкретных целей. Сторонние сервисы могут в любой момент изменить или ограничить свои API без уведомления.",
                                                        ),
                                                        (
                                                            "5. Полное ограничение ответственности",
                                                            "Разработчик ни при каких обстоятельствах не несёт ответственности за любые прямые, косвенные, случайные или сопутствующие убытки, возникшие в результате использования или невозможности использования приложения, включая временные или постоянные ограничения сторонних аккаунтов, потерю данных или прерывание доступа.",
                                                        ),
                                                        (
                                                            "6. Конфиденциальность и локальное хранение",
                                                            "Все учётные данные (OAuth-токены, cookie-сессии, настройки и кэш) хранятся строго локально на вашем устройстве с использованием системного шифрования Windows DPAPI и никогда не передаются разработчику. При добровольной отправке оценок сообщества используется исключительно обезличенный односторонний криптографический хэш SHA-256.",
                                                        ),
                                                        (
                                                            "7. Сторонние компоненты с открытым кодом",
                                                            "Для отдельных функций могут использоваться независимые компоненты с открытым исходным кодом (в том числе yt-dlp, QuickJS и библиотеки экосистемы Rust), распространяемые на условиях их собственных лицензий (Unlicense, MIT, Apache-2.0).",
                                                        ),
                                                    ];
                                                    for (ci, (hdr, body)) in clauses.iter().enumerate() {
                                                        if ci > 0 {
                                                            ui.add_space(10.0);
                                                        }
                                                        ui.label(
                                                            RichText::new(*hdr)
                                                                .font(font_bold(11.8))
                                                                .color(Color32::WHITE.gamma_multiply(ease)),
                                                        );
                                                        ui.add_space(2.0);
                                                        ui.label(
                                                            RichText::new(*body)
                                                                .size(11.1)
                                                                .color(c_text_muted().gamma_multiply(ease)),
                                                        );
                                                    }
                                                });
                                            paint_scroll_fades(ui.painter(), sc.inner_rect, pal.bg_void, 14.0);
                                        });

                                    ui.add_space(14.0);

                                    // Интерактивная строка согласия с кастомным анимированным чекбоксом
                                    let (chk_r, chk_resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                                    if chk_resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if chk_resp.clicked() {
                                        self.eula_checkbox_checked = !self.eula_checkbox_checked;
                                    }
                                    let ch_h = smoothstep(ctx.animate_bool_with_time(chk_resp.id.with("h"), chk_resp.hovered(), 0.12));
                                    let ch_on = smoothstep(ctx.animate_bool_with_time(chk_resp.id.with("on"), self.eula_checkbox_checked, 0.16));
                                    let row_bg = lerp_color(
                                        Color32::from_white_alpha((ch_h * 10.0 * ease) as u8),
                                        ThemePalette::ca(amb_rgb, ((20.0 + ch_h * 12.0) * ease) as u8),
                                        ch_on,
                                    );
                                    if row_bg.a() > 0 {
                                        ui.painter().rect_filled(chk_r, Rounding::same(9.0), row_bg);
                                    }
                                    let box_r = egui::Rect::from_center_size(
                                        egui::pos2(chk_r.left() + 16.0, chk_r.center().y),
                                        Vec2::splat(18.0),
                                    );
                                    let box_bg = lerp_color(c_bg_void(), ThemePalette::c(amb_rgb), ch_on).gamma_multiply(ease);
                                    let box_brd = lerp_color(
                                        lerp_color(c_text_gray(), Color32::WHITE, ch_h),
                                        ThemePalette::c(amb_rgb),
                                        ch_on,
                                    ).gamma_multiply(ease);
                                    ui.painter().rect(box_r, Rounding::same(5.5), box_bg, Stroke::new(1.3_f32, box_brd));
                                    if ch_on > 0.08 {
                                        let c = box_r.center();
                                        let lum = 0.299 * amb_rgb.0 as f32 + 0.587 * amb_rgb.1 as f32 + 0.114 * amb_rgb.2 as f32;
                                        let tick_col = if lum > 175.0 { Color32::from_rgb(14, 15, 20) } else { Color32::WHITE }
                                            .gamma_multiply(ch_on * ease);
                                        let st = Stroke::new(2.0_f32, tick_col);
                                        ui.painter().line_segment([egui::pos2(c.x - 4.0, c.y + 0.2), egui::pos2(c.x - 1.0, c.y + 3.4)], st);
                                        ui.painter().line_segment([egui::pos2(c.x - 1.0, c.y + 3.4), egui::pos2(c.x + 4.4, c.y - 3.2)], st);
                                    }
                                    ui.painter().text(
                                        egui::pos2(box_r.right() + 10.0, chk_r.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        "Я прочитал(а) и полностью принимаю условия соглашения",
                                        if self.eula_checkbox_checked { font_bold(12.0) } else { FontId::proportional(12.0) },
                                        lerp_color(c_text_pri(), Color32::WHITE, ch_on.max(ch_h)).gamma_multiply(ease),
                                    );

                                    ui.add_space(14.0);
                                    ui.horizontal(|ui| {
                                        let cancel_lbl = if self.config.onboarding_done { "Вернуться" } else { "Выход" };
                                        if pill_action_btn(ui, cancel_lbl, false) {
                                            do_decline = true;
                                        }
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let can_go = self.eula_checkbox_checked;
                                            let (ar, aresp) = ui.allocate_exact_size(Vec2::new(196.0, 32.0), Sense::click());
                                            if can_go && aresp.hovered() {
                                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            let (ah, ap, _) = animate_btn_feel(ctx, &aresp, can_go);
                                            let adr = ar.translate(Vec2::new(0.0, -ah * 0.8)).shrink(ap * 1.2);
                                            let rnd = Rounding::same(16.0);
                                            if can_go {
                                                paint_neon_glow(ui.painter(), adr, rnd, amb_rgb, (0.18 + ah * 0.28) * ease);
                                            }
                                            let fill = if can_go {
                                                lerp_color(ThemePalette::ca(amb_rgb, 236), Color32::WHITE, ah * 0.14)
                                            } else {
                                                ThemePalette::ca(pal.bg_widget, 130)
                                            }
                                            .gamma_multiply(ease);
                                            ui.painter().rect_filled(adr, rnd, fill);
                                            let lum = 0.299 * amb_rgb.0 as f32 + 0.587 * amb_rgb.1 as f32 + 0.114 * amb_rgb.2 as f32;
                                            let fg = if can_go {
                                                if lum > 175.0 { Color32::from_rgb(14, 15, 20) } else { Color32::WHITE }
                                            } else {
                                                c_text_dark()
                                            }
                                            .gamma_multiply(ease);
                                            ui.painter().text(
                                                adr.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "Принять и продолжить",
                                                font_bold(12.0),
                                                fg,
                                            );
                                            if can_go && aresp.clicked() {
                                                do_accept = true;
                                            }
                                        });
                                    });
                                });
                            ui.painter().set(
                                eula_bg_slot,
                                build_oobe_glass_card_shape(
                                    fr.response.rect,
                                    Rounding::same(18.0),
                                    pal.bg_panel,
                                    amb_rgb,
                                    0.32,
                                    ease,
                                ),
                            );
                        });

                        Self::paint_oobe_step_dots(ui.painter(), full_r, 0, 2, amb_rgb, ease);

                        if do_accept {
                            self.config.eula_accepted = true;
                            self.oobe_force_show_eula = false;
                            self.mark_config_dirty();
                            self.set_oobe_stage(OobeStage::SelectProvider);
                        } else if do_decline {
                            if self.config.onboarding_done {
                                self.oobe_force_show_eula = false;
                                self.screen = AppScreen::MainPlayer;
                            } else {
                                self.graceful_shutdown(ctx);
                            }
                        }
                    }

                    // =========================================================
                    // ШАГ 2: ВЫБОР ПОДКЛЮЧАЕМЫХ СЕРВИСОВ + ОСНОВНОЙ СЕРВИС
                    // =========================================================
                    OobeStage::SelectProvider => {
                        let st_el = self.oobe_stage_at.elapsed().as_secs_f32();
                        let ease = smoothstep(st_el / 0.38);
                        if st_el < 0.65 {
                            ctx.request_repaint();
                        }
                        let slide_y = (1.0 - ease) * 14.0;

                        let ym_ok = !self.config.token.trim().is_empty();
                        let ytm_ok = !self.config.ytm_cookie.trim().is_empty();
                        let sc_ok = !self.config.sc_oauth_token.trim().is_empty();
                        let any_connected = ym_ok || ytm_ok || sc_ok;

                        let content_h = 430.0;
                        let top_pad = ((full_r.height() - content_h) * 0.42).max(18.0) + slide_y;

                        ui.vertical_centered(|ui| {
                            ui.add_space(top_pad);
                            ui.label(
                                RichText::new("Настройте свою музыку")
                                    .font(font_bold(27.0))
                                    .color(Color32::from_white_alpha((ease * 255.0) as u8)),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Подключите нужные сервисы — можно один, два или сразу все три")
                                    .font(FontId::proportional(13.0))
                                    .color(ThemePalette::ca(pal.text_muted, (ease * 230.0) as u8)),
                            );
                            ui.add_space(22.0);

                            let card_w = ((full_r.width() - 120.0) / 3.0).clamp(210.0, 274.0);
                            let card_h = 186.0;
                            let total_w = card_w * 3.0 + 28.0;
                            let mut next_stage: Option<OobeStage> = None;

                            ui.allocate_ui_with_layout(
                                Vec2::new(total_w, card_h + 10.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 14.0;
                                    let ym_st = if ym_ok { "Подключено" } else { "Войти по коду" };
                                    let ytm_st = if ytm_ok {
                                        self.ytm_account_name.as_deref().unwrap_or("Подключено")
                                    } else {
                                        "Войти в 1 клик"
                                    };
                                    let sc_st = if sc_ok {
                                        self.sc_account_name.as_deref().unwrap_or("Подключено")
                                    } else {
                                        "Войти / гость"
                                    };

                                    let cards = [
                                        ("YM", TrackProvider::Yandex.badge_rgb(), "Яндекс Музыка", "Моя волна, лайки,\nплейлисты и альбомы", ym_st, ym_ok, OobeStage::SetupYandex),
                                        ("YTM", TrackProvider::YouTubeMusic.badge_rgb(), "YouTube Music", "Аккаунт Google, супермикс,\nплейлисты и видео", ytm_st, ytm_ok, OobeStage::SetupYouTubeMusic),
                                        ("SC", TrackProvider::SoundCloud.badge_rgb(), "SoundCloud", "Ремиксы, поток по вкусу,\nлайки и андеграунд", sc_st, sc_ok, OobeStage::SetupSoundCloud),
                                    ];

                                    for (ci, (tag, rgb, title, desc, status_txt, connected, target)) in cards.into_iter().enumerate() {
                                        let card_ease = smoothstep((st_el - ci as f32 * 0.065) / 0.36);
                                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                                        if resp.hovered() {
                                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        let (hov_t, press_t, _) = animate_btn_feel(ctx, &resp, true);
                                        let entry_y = (1.0 - card_ease) * 14.0;
                                        let r = rect
                                            .translate(Vec2::new(0.0, entry_y - hov_t * 4.0))
                                            .shrink(press_t * 2.0);
                                        let rnd = Rounding::same(16.0);

                                        let accent_mix = (if connected { 0.55 } else { 0.14 } + hov_t * 0.45).clamp(0.0, 1.0);
                                        let base_rgb = if hov_t > 0.02 { pal.bg_card } else { pal.bg_panel };
                                        paint_oobe_glass_card(
                                            ui.painter(),
                                            r,
                                            rnd,
                                            base_rgb,
                                            rgb,
                                            accent_mix,
                                            card_ease,
                                        );

                                        // Верхний ряд: чёткий контрастный бейдж сервиса + статус подключения
                                        let badge = egui::Rect::from_min_size(
                                            egui::pos2(r.left() + 18.0, r.top() + 18.0),
                                            Vec2::new(42.0, 22.0),
                                        );
                                        ui.painter().rect_filled(badge, Rounding::same(7.0), ThemePalette::ca(pal.bg_void, (175.0 * card_ease) as u8));
                                        ui.painter().rect(
                                            badge,
                                            Rounding::same(7.0),
                                            ThemePalette::ca(rgb, (28.0 * card_ease) as u8),
                                            Stroke::new(1.0_f32, ThemePalette::ca(rgb, (105.0 * card_ease) as u8)),
                                        );
                                        let badge_txt_col = lerp_color(ThemePalette::c(rgb), Color32::WHITE, 0.22).gamma_multiply(card_ease);
                                        ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, tag, font_bold(10.5), badge_txt_col);

                                        if connected {
                                            let dot_p = egui::pos2(r.right() - 22.0, badge.center().y);
                                            ui.painter().circle_filled(dot_p, 6.0, ThemePalette::ca(rgb, (38.0 * card_ease) as u8));
                                            ui.painter().circle_filled(dot_p, 3.2, ThemePalette::ca(rgb, (245.0 * card_ease) as u8));
                                        }

                                        ui.painter().text(
                                            egui::pos2(r.left() + 18.0, r.top() + 62.0),
                                            egui::Align2::LEFT_CENTER,
                                            title,
                                            font_bold(16.0),
                                            Color32::from_white_alpha((255.0 * card_ease) as u8),
                                        );
                                        ui.painter().text(
                                            egui::pos2(r.left() + 18.0, r.top() + 82.0),
                                            egui::Align2::LEFT_TOP,
                                            desc,
                                            FontId::proportional(11.6),
                                            c_text_muted().gamma_multiply(card_ease * 0.92),
                                        );

                                        // Нижняя строка статуса / действия
                                        let div_y = r.bottom() - 42.0;
                                        ui.painter().line_segment(
                                            [egui::pos2(r.left() + 18.0, div_y), egui::pos2(r.right() - 18.0, div_y)],
                                            Stroke::new(1.0_f32, Color32::from_white_alpha((16.0 * card_ease) as u8)),
                                        );
                                        let st_col = if connected {
                                            ThemePalette::ca(rgb, (245.0 * card_ease) as u8)
                                        } else {
                                            lerp_color(c_text_pri(), Color32::WHITE, hov_t).gamma_multiply(card_ease)
                                        };
                                        ui.painter().text(
                                            egui::pos2(r.left() + 18.0, r.bottom() - 21.0),
                                            egui::Align2::LEFT_CENTER,
                                            truncate_ellipsis(status_txt, 22),
                                            if connected { font_bold(11.6) } else { FontId::proportional(11.6) },
                                            st_col,
                                        );
                                        ui.painter().text(
                                            egui::pos2(r.right() - 18.0 + hov_t * 3.0, r.bottom() - 21.0),
                                            egui::Align2::RIGHT_CENTER,
                                            "→",
                                            font_bold(13.0),
                                            lerp_color(c_text_gray(), ThemePalette::c(rgb), hov_t).gamma_multiply(card_ease),
                                        );

                                        if resp.clicked() {
                                            next_stage = Some(target);
                                        }
                                    }
                                },
                            );

                            if let Some(st) = next_stage {
                                match st {
                                    OobeStage::SetupYandex => self.config.primary_provider = TrackProvider::Yandex,
                                    OobeStage::SetupYouTubeMusic => self.config.primary_provider = TrackProvider::YouTubeMusic,
                                    OobeStage::SetupSoundCloud => self.config.primary_provider = TrackProvider::SoundCloud,
                                    _ => {}
                                }
                                self.set_oobe_stage(st);
                            }

                            ui.add_space(16.0);

                            // Премиальный блок выбора основного сервиса с пометкой про Настройки
                            let prim_ease = smoothstep((st_el - 0.14) / 0.36);
                            let prim_bg_slot = ui.painter().add(egui::Shape::Noop);
                            let prim_fr = egui::Frame::none()
                                .fill(Color32::TRANSPARENT)
                                .rounding(Rounding::same(15.0))
                                .inner_margin(egui::Margin::symmetric(18.0, 13.0))
                                .show(ui, |ui| {
                                    ui.set_width((total_w - 36.0).max(260.0));
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("Основной сервис")
                                                .font(font_bold(13.0))
                                                .color(Color32::from_white_alpha((250.0 * prim_ease) as u8)),
                                        );
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(
                                                RichText::new("Волна · Поиск · «Мне нравится»")
                                                    .size(10.8)
                                                    .color(c_text_gray().gamma_multiply(prim_ease)),
                                            );
                                        });
                                    });
                                    ui.add_space(8.0);
                                    ui.columns(3, |cols| {
                                        for (ci, (prov, lbl)) in [
                                            (TrackProvider::Yandex, "Яндекс Музыка"),
                                            (TrackProvider::YouTubeMusic, "YouTube Music"),
                                            (TrackProvider::SoundCloud, "SoundCloud"),
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        {
                                            let is_sel = self.config.primary_provider == prov;
                                            let rgb = prov.badge_rgb();
                                            let col_ui = &mut cols[ci];
                                            let (pr, presp) = col_ui.allocate_exact_size(
                                                Vec2::new(col_ui.available_width(), 34.0),
                                                Sense::click(),
                                            );
                                            if presp.hovered() {
                                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            let (ph, pp, _) = animate_btn_feel(ctx, &presp, true);
                                            let sel_t = smoothstep(ctx.animate_bool_with_time(presp.id.with("ob_pr"), is_sel, 0.16));
                                            let pdr = pr.shrink(pp * 1.1);
                                            let pbg = lerp_color(
                                                ThemePalette::ca(pal.bg_void, ((155.0 + ph * 65.0) * prim_ease) as u8),
                                                ThemePalette::ca(rgb, ((38.0 + ph * 18.0) * prim_ease) as u8),
                                                sel_t,
                                            );
                                            let pbrd = lerp_color(
                                                ThemePalette::ca(pal.border_dark, ((75.0 + ph * 60.0) * prim_ease) as u8),
                                                ThemePalette::ca(rgb, (175.0 * prim_ease) as u8),
                                                sel_t,
                                            );
                                            col_ui.painter().rect(pdr, Rounding::same(10.0), pbg, Stroke::new(1.1_f32, pbrd));
                                            col_ui.painter().circle_filled(
                                                egui::pos2(pdr.left() + 14.0, pdr.center().y),
                                                4.0,
                                                ThemePalette::ca(rgb, (245.0 * prim_ease) as u8),
                                            );
                                            col_ui.painter().text(
                                                egui::pos2(pdr.left() + 25.0, pdr.center().y),
                                                egui::Align2::LEFT_CENTER,
                                                lbl,
                                                if is_sel { font_bold(12.0) } else { FontId::proportional(12.0) },
                                                if is_sel {
                                                    Color32::from_white_alpha((255.0 * prim_ease) as u8)
                                                } else {
                                                    lerp_color(c_text_pri(), Color32::WHITE, ph).gamma_multiply(prim_ease)
                                                },
                                            );
                                            if presp.clicked() {
                                                self.config.primary_provider = prov;
                                            }
                                        }
                                    });
                                    ui.add_space(7.0);
                                    ui.label(
                                        RichText::new("Этот выбор можно изменить в любой момент в Настройках.")
                                            .size(11.0)
                                            .color(c_text_muted().gamma_multiply(prim_ease * 0.90)),
                                    );
                                });
                            ui.painter().set(
                                prim_bg_slot,
                                build_oobe_glass_card_shape(
                                    prim_fr.response.rect,
                                    Rounding::same(15.0),
                                    pal.bg_panel,
                                    amb_rgb,
                                    0.22,
                                    prim_ease,
                                ),
                            );

                            ui.add_space(18.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(total_w, 38.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    if pill_action_btn(ui, "Локальная папка", false) {
                                        self.spawn_file_dialog(
                                            ctx,
                                            FileDialogKind::OobeLocalFolder,
                                            "Выбрать папку с музыкой",
                                            None,
                                            &[],
                                            1,
                                            None,
                                        );
                                    }
                                    ui.add_space(8.0);
                                    if small_text_btn(ui, "Соглашение") {
                                        self.set_oobe_stage(OobeStage::Eula);
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let cta = if any_connected { "Открыть Ostinato" } else { "Продолжить без входа" };
                                        if pill_action_btn(ui, cta, true) {
                                            self.finish_oobe_to_player(ctx);
                                        }
                                    });
                                },
                            );
                        });

                        Self::paint_oobe_step_dots(ui.painter(), full_r, 1, 2, amb_rgb, ease);
                    }

                    OobeStage::SetupYandex => {
                        let st_el = self.oobe_stage_at.elapsed().as_secs_f32();
                        let ease = smoothstep(st_el / 0.34);
                        if ease < 1.0 { ctx.request_repaint(); }
                        ui.vertical_centered(|ui| {
                            let top_pad = ((full_r.height() - 350.0) * 0.44).max(24.0) + (1.0 - ease) * 14.0;
                            ui.add_space(top_pad);
                            let fr = egui::Frame::none()
                                .fill(ThemePalette::ca(pal.bg_panel, (240.0 * ease) as u8))
                                .stroke(Stroke::new(1.0_f32, ThemePalette::ca(TrackProvider::Yandex.badge_rgb(), (90.0 * ease) as u8)))
                                .rounding(Rounding::same(18.0))
                                .inner_margin(26.0)
                                .show(ui, |ui| {
                                    ui.set_width((full_r.width() - 60.0).min(450.0));
                                    ui.horizontal(|ui| {
                                        if pill_action_btn(ui, "Назад", false) {
                                            self.device_code_text = None;
                                            self.set_oobe_stage(OobeStage::SelectProvider);
                                        }
                                        ui.add_space(8.0);
                                        ui.label(RichText::new("Яндекс Музыка").font(font_bold(18.0)).color(Color32::WHITE));
                                    });
                                    ui.add_space(10.0);
                                    ui.label(RichText::new("Вход по коду в браузере или OAuth-токен").size(12.2).color(c_text_muted()));
                                    ui.add_space(16.0);

                                    if let Some(code) = self.device_code_text.clone() {
                                        let is_copied = self.copied_feedback_until.map(|u| Instant::now() < u).unwrap_or(false);
                                        egui::Frame::none()
                                            .fill(c_bg_void())
                                            .stroke(Stroke::new(1.2_f32, if is_copied { Color32::WHITE } else { c_neon() }))
                                            .rounding(Rounding::same(10.0))
                                            .inner_margin(16.0)
                                            .show(ui, |ui| {
                                                ui.label(RichText::new(if is_copied { "Код скопирован" } else { "Введите этот код в браузере:" }).size(11.5).color(c_text_gray()));
                                                ui.label(RichText::new(&code).font(font_bold(30.0)).color(Color32::WHITE));
                                                ui.add_space(10.0);
                                                ui.horizontal(|ui| {
                                                    if pill_action_btn(ui, if is_copied { "Скопировано" } else { "Скопировать" }, is_copied) {
                                                        ctx.copy_text(code.clone());
                                                        self.copied_feedback_until = Some(Instant::now() + Duration::from_secs(2));
                                                    }
                                                    if let Some(url) = &self.device_verify_url {
                                                        if pill_action_btn(ui, "Открыть сайт", true) {
                                                            let _ = open::that(url);
                                                        }
                                                    }
                                                });
                                            });
                                    } else if !self.manual_mode {
                                        if full_width_btn(ui, "Получить код Яндекс Музыки", 38.0, true) {
                                            self.start_device_auth(ctx.clone());
                                        }
                                    } else {
                                        dark_text_input(ui, ui.available_width(), 22.0, &mut self.token_input, "Токен Яндекса y0_AgAAAA...", false, true);
                                        ui.add_space(10.0);
                                        if !self.token_input.trim().is_empty() && full_width_btn(ui, "Сохранить токен", 36.0, true) {
                                            self.config.token = extract_token(&self.token_input);
                                            self.config.save();
                                            self.trigger_ym_init(ctx.clone());
                                            self.set_oobe_stage(OobeStage::SelectProvider);
                                        }
                                    }

                                    if !self.auth_status.is_empty() {
                                        ui.add_space(10.0);
                                        ui.label(RichText::new(&self.auth_status).size(11.8).color(c_neon()));
                                    }

                                    ui.add_space(14.0);
                                    let m_txt = if self.manual_mode { "Войти по коду устройства" } else { "Ввести токен вручную" };
                                    if full_width_btn(ui, m_txt, 32.0, false) {
                                        self.manual_mode = !self.manual_mode;
                                        self.device_code_text = None;
                                    }
                                });
                            paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(18.0), 0.70 * ease);
                        });
                    }

                    OobeStage::SetupYouTubeMusic => {
                        let st_el = self.oobe_stage_at.elapsed().as_secs_f32();
                        let ease = smoothstep(st_el / 0.34);
                        if ease < 1.0 { ctx.request_repaint(); }
                        ui.vertical_centered(|ui| {
                            let top_pad = ((full_r.height() - 360.0) * 0.44).max(20.0) + (1.0 - ease) * 14.0;
                            ui.add_space(top_pad);
                            let fr = egui::Frame::none()
                                .fill(ThemePalette::ca(pal.bg_panel, (240.0 * ease) as u8))
                                .stroke(Stroke::new(1.0_f32, ThemePalette::ca(TrackProvider::YouTubeMusic.badge_rgb(), (90.0 * ease) as u8)))
                                .rounding(Rounding::same(18.0))
                                .inner_margin(26.0)
                                .show(ui, |ui| {
                                    ui.set_width((full_r.width() - 60.0).min(460.0));
                                    ui.horizontal(|ui| {
                                        if pill_action_btn(ui, "Назад", false) {
                                            self.set_oobe_stage(OobeStage::SelectProvider);
                                        }
                                        ui.add_space(8.0);
                                        ui.label(RichText::new("YouTube Music").font(font_bold(18.0)).color(Color32::WHITE));
                                    });
                                    ui.add_space(10.0);

                                    if !self.ytm_manual_mode {
                                        ui.label(RichText::new(
                                            "Войдите в Google в открывшемся окне"
                                        ).size(12.2).color(c_text_muted()));
                                        ui.add_space(16.0);

                                        if self.oobe_busy {
                                            if full_width_btn(ui, "Отменить вход", 36.0, false) {
                                                self.cancel_ytm_browser_login();
                                                self.oobe_status = "Вход отменён".into();
                                            }
                                        } else if full_width_btn(ui, "Войти в YouTube Music", 40.0, true) {
                                            self.start_ytm_browser_login(ctx.clone());
                                        }
                                    } else {
                                        ui.label(RichText::new(
                                            "Вручную: music.youtube.com → F12 → Network → Cookie"
                                        ).size(11.8).color(c_text_muted()));
                                        ui.add_space(10.0);
                                        ui.horizontal(|ui| {
                                            let w = (ui.available_width() - 36.0).max(120.0);
                                            dark_text_input(ui, w, 24.0, &mut self.ytm_cookie_input, "Вставьте Cookie (SAPISID=...)", !self.show_ytm_cookie, true);
                                            if eye_toggle_btn(ui, self.show_ytm_cookie) {
                                                self.show_ytm_cookie = !self.show_ytm_cookie;
                                            }
                                        });
                                        ui.add_space(10.0);
                                        let btn_lbl = if self.oobe_busy { "Проверка..." } else { "Проверить и войти" };
                                        if full_width_btn(ui, btn_lbl, 34.0, true) && !self.oobe_busy {
                                            let raw = self.ytm_cookie_input.clone();
                                            self.trigger_ytm_verify(raw, ctx.clone());
                                        }
                                    }

                                    if !self.oobe_status.is_empty() {
                                        ui.add_space(10.0);
                                        ui.label(RichText::new(&self.oobe_status).size(12.0).color(c_neon()));
                                    }

                                    ui.add_space(14.0);
                                    ui.columns(2, |cols| {
                                        let m_lbl = if self.ytm_manual_mode { "Вход в 1 клик" } else { "Ввести Cookie" };
                                        if full_width_btn(&mut cols[0], m_lbl, 30.0, false) {
                                            self.cancel_ytm_browser_login();
                                            self.ytm_manual_mode = !self.ytm_manual_mode;
                                        }
                                        if full_width_btn(&mut cols[1], "Без входа (поиск)", 30.0, false) {
                                            self.search_provider = TrackProvider::YouTubeMusic;
                                            self.set_oobe_stage(OobeStage::SelectProvider);
                                        }
                                    });
                                });
                            paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(18.0), 0.70 * ease);
                        });
                    }

                    OobeStage::SetupSoundCloud => {
                        let st_el = self.oobe_stage_at.elapsed().as_secs_f32();
                        let ease = smoothstep(st_el / 0.34);
                        if ease < 1.0 { ctx.request_repaint(); }
                        ui.vertical_centered(|ui| {
                            let top_pad = ((full_r.height() - 360.0) * 0.44).max(20.0) + (1.0 - ease) * 14.0;
                            ui.add_space(top_pad);
                            let fr = egui::Frame::none()
                                .fill(ThemePalette::ca(pal.bg_panel, (240.0 * ease) as u8))
                                .stroke(Stroke::new(1.0_f32, ThemePalette::ca(TrackProvider::SoundCloud.badge_rgb(), (90.0 * ease) as u8)))
                                .rounding(Rounding::same(18.0))
                                .inner_margin(26.0)
                                .show(ui, |ui| {
                                    ui.set_width((full_r.width() - 60.0).min(460.0));
                                    ui.horizontal(|ui| {
                                        if pill_action_btn(ui, "Назад", false) {
                                            self.set_oobe_stage(OobeStage::SelectProvider);
                                        }
                                        ui.add_space(8.0);
                                        ui.label(RichText::new("SoundCloud").font(font_bold(18.0)).color(Color32::WHITE));
                                    });
                                    ui.add_space(10.0);

                                    if !self.sc_manual_mode {
                                        ui.label(
                                            RichText::new("Войдите в аккаунт SoundCloud для синхронизации лайков, плейлистов и подписок")
                                                .size(12.2)
                                                .color(c_text_muted()),
                                        );
                                        ui.add_space(16.0);

                                        if self.oobe_busy {
                                            if full_width_btn(ui, "Отменить вход", 36.0, false) {
                                                self.cancel_sc_browser_login();
                                                self.oobe_status = "Вход отменён".into();
                                            }
                                        } else if full_width_btn(ui, "Войти в SoundCloud", 40.0, true) {
                                            self.start_sc_browser_login(ctx.clone());
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new("Вручную: soundcloud.com → F12 → Application → Cookies → oauth_token")
                                                .size(11.6)
                                                .color(c_text_muted()),
                                        );
                                        ui.add_space(10.0);
                                        ui.horizontal(|ui| {
                                            let w = (ui.available_width() - 36.0).max(120.0);
                                            dark_text_input(ui, w, 24.0, &mut self.sc_token_input, "Вставьте oauth_token...", !self.show_sc_token, true);
                                            if eye_toggle_btn(ui, self.show_sc_token) {
                                                self.show_sc_token = !self.show_sc_token;
                                            }
                                        });
                                        ui.add_space(10.0);
                                        let btn_lbl = if self.oobe_busy { "Проверка..." } else { "Проверить и войти" };
                                        if full_width_btn(ui, btn_lbl, 34.0, true) && !self.oobe_busy {
                                            let raw = self.sc_token_input.clone();
                                            self.trigger_sc_verify(raw, ctx.clone());
                                        }
                                    }

                                    if !self.oobe_status.is_empty() {
                                        ui.add_space(10.0);
                                        ui.label(RichText::new(&self.oobe_status).size(12.0).color(c_neon()));
                                    }

                                    ui.add_space(14.0);
                                    ui.columns(2, |cols| {
                                        let m_lbl = if self.sc_manual_mode { "Вход в 1 клик" } else { "Ввести токен" };
                                        if full_width_btn(&mut cols[0], m_lbl, 30.0, false) {
                                            self.cancel_sc_browser_login();
                                            self.sc_manual_mode = !self.sc_manual_mode;
                                        }
                                        if full_width_btn(&mut cols[1], "Без входа (гость)", 30.0, false) {
                                            self.config.primary_provider = TrackProvider::SoundCloud;
                                            self.set_oobe_stage(OobeStage::SelectProvider);
                                        }
                                    });
                                });
                            paint_soft_shadow(ui.painter(), fr.response.rect, Rounding::same(18.0), 0.70 * ease);
                        });
                    }
                }
            });
    }

    /// Финальный экран в стиле Windows 10 OOBE: «Подготавливаем всё для вас...» → «Настраиваем ваш звук и волну...» → «Всё готово.»
    pub(super) fn render_ready_transition(&mut self, ctx: &egui::Context, start: Instant) {
        let el = start.elapsed().as_secs_f32();
        let total_dur = 4.20_f32;
        let skip = ctx.input(|i| {
            i.key_pressed(egui::Key::Escape)
                || i.key_pressed(egui::Key::Space)
                || i.key_pressed(egui::Key::Enter)
                || (el > 0.35 && i.pointer.primary_clicked())
        });
        if skip || el >= total_dur {
            self.screen = AppScreen::MainPlayer;
            return;
        }
        let pal = active_palette();
        let t_now = ctx.input(|i| i.time) as f32;
        let prim_rgb = self.config.primary_provider.badge_rgb();

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(c_bg_void()))
            .show(ctx, |ui| {
                let full_r = ui.max_rect();
                let glow_rgb = if el >= 2.55 { pal.accent_neon } else { prim_rgb };
                Self::paint_oobe_ambient_bg(ui.painter(), full_r, glow_rgb, t_now);

                let c_base = full_r.center();
                if el < 1.40 {
                    let fi = smoothstep(el / 0.42);
                    let fo = smoothstep((1.40 - el) / 0.34);
                    let a = (fi * fo).clamp(0.0, 1.0);
                    let c = egui::pos2(c_base.x, c_base.y - 6.0 + (1.0 - fi) * 12.0 - (1.0 - fo) * 6.0);
                    ui.painter().text(
                        c,
                        egui::Align2::CENTER_CENTER,
                        "Подготавливаем всё для вас...",
                        font_bold(29.0),
                        Color32::from_white_alpha((a * 255.0) as u8),
                    );
                    paint_oobe_sweep_bar(
                        ui.painter(),
                        egui::pos2(c_base.x, c_base.y + 34.0),
                        116.0,
                        glow_rgb,
                        t_now,
                        a * 0.90,
                    );
                } else if el < 2.60 {
                    let t2 = el - 1.40;
                    let fi = smoothstep(t2 / 0.38);
                    let fo = smoothstep((2.60 - el) / 0.34);
                    let a = (fi * fo).clamp(0.0, 1.0);
                    let c = egui::pos2(c_base.x, c_base.y - 6.0 + (1.0 - fi) * 12.0 - (1.0 - fo) * 6.0);
                    ui.painter().text(
                        c,
                        egui::Align2::CENTER_CENTER,
                        "Настраиваем ваш звук и волну...",
                        font_bold(29.0),
                        Color32::from_white_alpha((a * 255.0) as u8),
                    );
                    paint_oobe_sweep_bar(
                        ui.painter(),
                        egui::pos2(c_base.x, c_base.y + 34.0),
                        116.0,
                        glow_rgb,
                        t_now,
                        a * 0.90,
                    );
                } else {
                    let t3 = el - 2.60;
                    let fi = smoothstep(t3 / 0.44);
                    let fo = smoothstep((total_dur - el) / 0.48);
                    let a = (fi * fo).clamp(0.0, 1.0);
                    let c = egui::pos2(c_base.x, c_base.y - 10.0 + (1.0 - fi) * 14.0 - (1.0 - fo) * 8.0);
                    ui.painter().text(
                        c,
                        egui::Align2::CENTER_CENTER,
                        "Всё готово.",
                        font_bold(42.0),
                        Color32::from_white_alpha((a * 255.0) as u8),
                    );
                    paint_oobe_luminous_hairline(
                        ui.painter(),
                        egui::pos2(c.x, c.y + 30.0),
                        96.0 * fi,
                        pal.accent_neon,
                        a * 0.92,
                    );
                    let sub_a = (smoothstep((t3 - 0.18) / 0.36) * fo).clamp(0.0, 1.0);
                    ui.painter().text(
                        egui::pos2(c.x, c.y + 50.0),
                        egui::Align2::CENTER_CENTER,
                        "Ostinato",
                        font_bold(13.2),
                        ThemePalette::ca(pal.accent_neon, (sub_a * 225.0) as u8),
                    );
                }
            });
        ctx.request_repaint();
    }

    fn render_compact_track_tile(
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        id_salt: (&str, usize),
        tr: &TrackItem,
        is_active: bool,
    ) -> bool {
        let pal = active_palette();
        let avail_w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 42.0), Sense::hover());
        let resp = ui.interact(rect, ui.id().with(id_salt), Sense::click());
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let (hov_t, press_t, click_t) = animate_btn_feel(ctx, &resp, true);
        let draw_r = rect.shrink(press_t * 1.0);
        let mut bg = if is_active {
            lerp_color(ThemePalette::c(pal.bg_card), ThemePalette::c(pal.accent_neon), 0.16 + hov_t * 0.09)
        } else if hov_t > 0.02 {
            Color32::from_white_alpha((hov_t * 16.0) as u8)
        } else {
            Color32::TRANSPARENT
        };
        if click_t > 0.02 {
            bg = lerp_color(bg, ThemePalette::ca(pal.accent_neon, 80), click_t * 0.45);
        }
        if bg.a() > 0 {
            ui.painter().rect_filled(draw_r, Rounding::same(8.0), bg);
        }
        if is_active {
            let bar = egui::Rect::from_min_size(egui::pos2(draw_r.left() + 2.0, draw_r.top() + 9.0), Vec2::new(2.5, 24.0));
            ui.painter().rect_filled(bar, Rounding::same(1.2), c_neon());
        }

        let cov_r = egui::Rect::from_min_size(
            egui::pos2(draw_r.left() + 8.0, draw_r.top() + 5.0),
            Vec2::splat(32.0),
        )
        .expand(hov_t * 0.6 - press_t * 0.5);
        if let Some(u) = &tr.cover_url {
            paint_uri_image(ui, cover_url_sized(u, 96), cov_r, Rounding::same(6.0), Color32::WHITE);
        } else {
            ui.painter().rect_filled(cov_r, Rounding::same(6.0), c_bg_void());
            ui.painter().circle_stroke(cov_r.center(), 7.5, Stroke::new(1.2_f32, c_text_dark()));
        }
        if !is_active && hov_t > 0.05 {
            ui.painter().rect_filled(cov_r, Rounding::same(6.0), Color32::from_black_alpha((125.0 * hov_t) as u8));
            let c = cov_r.center();
            let s = 3.2 + hov_t * 1.1;
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - s * 0.65, c.y - s),
                    egui::pos2(c.x - s * 0.65, c.y + s),
                    egui::pos2(c.x + s * 1.1, c.y),
                ],
                Color32::from_white_alpha((240.0 * hov_t) as u8),
                Stroke::NONE,
            ));
        }

        let tx = cov_r.right() + 9.0 + hov_t * 1.5;
        let max_ch = ((draw_r.right() - tx - 8.0) / 6.4).max(10.0) as usize;
        ui.painter().text(
            egui::pos2(tx, draw_r.center().y - 6.5),
            egui::Align2::LEFT_CENTER,
            truncate_ellipsis(&tr.title, max_ch),
            if is_active { font_bold(12.2) } else { FontId::proportional(12.2) },
            if is_active { Color32::WHITE } else { lerp_color(c_text_pri(), Color32::WHITE, hov_t) },
        );
        ui.painter().text(
            egui::pos2(tx, draw_r.center().y + 7.5),
            egui::Align2::LEFT_CENTER,
            truncate_ellipsis(&tr.artist, max_ch),
            FontId::proportional(10.6),
            lerp_color(c_text_gray(), c_text_muted(), hov_t),
        );
        resp.clicked()
    }

    #[allow(dead_code)]
    pub(super) fn render_sub_queue_history(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Очередь").font(font_bold(15.0)).color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.queue_subtab_history && !self.user_queue.is_empty() {
                    if small_text_btn(ui, "Очистить") {
                        self.user_queue.clear();
                    }
                } else if self.queue_subtab_history && !self.history.is_empty() {
                    if small_text_btn(ui, "Очистить") {
                        self.history.clear();
                    }
                }
            });
        });
        ui.add_space(6.0);

        let q_lbl = if self.user_queue.is_empty() {
            "Далее".to_string()
        } else {
            format!("Далее (+{})", self.user_queue.len())
        };
        let h_lbl = if self.history.is_empty() {
            "История".to_string()
        } else {
            format!("История ({})", self.history.len())
        };
        if let Some(pick) = segmented_tabs(
            ui,
            "qh_seg",
            &[q_lbl.as_str(), h_lbl.as_str()],
            usize::from(self.queue_subtab_history),
        ) {
            self.queue_subtab_history = pick == 1;
        }
        ui.add_space(10.0);

        if !self.queue_subtab_history {
            // Собираем список ближайших треков из активного пула / Моей волны
            enum UpcomingRef {
                Wave(usize),
                Pool { pool_idx: usize, shuf_pos: Option<usize> },
            }
            let mut upcoming: Vec<(UpcomingRef, TrackItem)> = Vec::new();
            if self.playback_ctx == PlaybackContext::Wave {
                for (i, tr) in self.wave_buffer.iter().take(20).enumerate() {
                    upcoming.push((UpcomingRef::Wave(i), tr.clone()));
                }
            } else {
                let len = self.active_pool.len();
                if len > 0 {
                    if self.config.shuffle && self.shuffle_order.len() == len {
                        for step in 1..=20 {
                            let pos = self.shuffle_ptr + step;
                            if pos < len {
                                if let Some(&pidx) = self.shuffle_order.get(pos) {
                                    if let Some(tr) = self.active_pool.get(pidx) {
                                        upcoming.push((UpcomingRef::Pool { pool_idx: pidx, shuf_pos: Some(pos) }, tr.clone()));
                                    }
                                }
                            } else {
                                break;
                            }
                        }
                    } else {
                        let cur_i = self.current_pool_idx.unwrap_or(0);
                        for idx in (cur_i + 1)..len.min(cur_i + 21) {
                            if let Some(tr) = self.active_pool.get(idx) {
                                upcoming.push((UpcomingRef::Pool { pool_idx: idx, shuf_pos: None }, tr.clone()));
                            }
                        }
                    }
                }
            }

            let (mut play_i, mut up_i, mut dn_i, mut del_i) = (None, None, None, None);
            let mut jump_upcoming: Option<usize> = None;
            let mut toggle_shuf = false;
            let mut toggle_rep = false;

            let sc = egui::ScrollArea::vertical().id_salt("uq_sc").show(ui, |ui| {
                if let Some(cur) = self.current_track.clone() {
                    section_header(ui, "Сейчас играет");
                    ui.add_space(5.0);
                    Self::render_compact_track_tile(ui, ctx, ("q_now", 0), &cur, true);
                    if self.playback_ctx != PlaybackContext::Wave {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if wave_filter_chip(ui, "Перемешать", self.config.shuffle) {
                                toggle_shuf = true;
                            }
                            let rep_lbl = match self.config.repeat {
                                RepeatMode::Off => "Повтор: выкл",
                                RepeatMode::All => "Повтор: все",
                                RepeatMode::One => "Повтор: 1",
                            };
                            if wave_filter_chip(ui, rep_lbl, self.config.repeat != RepeatMode::Off) {
                                toggle_rep = true;
                            }
                        });
                    }
                    ui.add_space(10.0);
                }

                if !self.user_queue.is_empty() {
                    section_header(ui, &format!("Добавлено вами ({})", self.user_queue.len()));
                    ui.add_space(4.0);
                    let q_len = self.user_queue.len();
                    for (i, tr) in self.user_queue.iter().enumerate() {
                        let qa = queue_item_row(ui, i, q_len, &format!("{}. {} — {}", i + 1, tr.artist, tr.title));
                        if qa.play { play_i = Some(i); }
                        if qa.move_up { up_i = Some(i); }
                        if qa.move_down { dn_i = Some(i); }
                        if qa.remove { del_i = Some(i); }
                    }
                    ui.add_space(10.0);
                }

                if !upcoming.is_empty() {
                    let src_title = match self.playback_ctx {
                        PlaybackContext::Wave => format!("Далее в волне ({})", upcoming.len()),
                        PlaybackContext::Local => format!("Далее в папке ({})", upcoming.len()),
                        PlaybackContext::SearchOrArtist => format!("Далее в подборке ({})", upcoming.len()),
                        PlaybackContext::Playlist => format!("Далее в плейлисте ({})", upcoming.len()),
                    };
                    section_header(ui, &src_title);
                    ui.add_space(5.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (idx, (_, tr)) in upcoming.iter().enumerate() {
                        if Self::render_compact_track_tile(ui, ctx, ("q_up", idx), tr, false) {
                            jump_upcoming = Some(idx);
                        }
                    }
                } else if self.user_queue.is_empty() && self.current_track.is_none() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Очередь пока пуста.\nЗапустите трек, плейлист или Мою волну — здесь появится список «Далее».")
                            .size(11.6)
                            .color(c_text_gray()),
                    );
                }
                ui.add_space(12.0);
            });
            paint_scroll_fades(ui.painter(), sc.inner_rect, active_palette().bg_panel, 12.0);

            if toggle_shuf {
                self.toggle_shuffle();
            } else if toggle_rep {
                self.cycle_repeat();
            } else if let Some(i) = del_i {
                self.user_queue.remove(i);
            } else if let Some(i) = up_i {
                if i > 0 && i < self.user_queue.len() {
                    self.user_queue.swap(i, i - 1);
                }
            } else if let Some(i) = dn_i {
                if i + 1 < self.user_queue.len() {
                    self.user_queue.swap(i, i + 1);
                }
            } else if let Some(i) = play_i {
                if let Some(ch) = self.user_queue.remove(i) {
                    self.play_track_direct(ch, true, false, ctx);
                }
            } else if let Some(u_idx) = jump_upcoming {
                if let Some((uref, tr)) = upcoming.into_iter().nth(u_idx) {
                    match uref {
                        UpcomingRef::Wave(wi) => {
                            if let Some(removed) = self.wave_buffer.remove(wi) {
                                self.record_wave_track_id(&removed.id);
                                self.play_track_direct(removed, true, false, ctx);
                                if self.wave_buffer.len() <= 2 {
                                    self.refill_wave_if_low(false, ctx);
                                }
                            }
                        }
                        UpcomingRef::Pool { pool_idx, shuf_pos } => {
                            self.current_pool_idx = Some(pool_idx);
                            if let Some(sp) = shuf_pos {
                                self.shuffle_ptr = sp;
                            }
                            self.play_track_direct(tr, true, false, ctx);
                        }
                    }
                }
            }
        } else {
            let mut ch: Option<TrackItem> = None;
            let sc = egui::ScrollArea::vertical().id_salt("uh_sc").show(ui, |ui| {
                if self.history.is_empty() {
                    ui.label(RichText::new("История прослушиваний пока пуста").size(11.6).color(c_text_gray()));
                } else {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (i, tr) in self.history.iter().enumerate() {
                        let is_cur = self.current_track.as_ref().map(|c| c.id == tr.id).unwrap_or(false);
                        if Self::render_compact_track_tile(ui, ctx, ("q_hs", i), tr, is_cur) {
                            ch = Some(tr.clone());
                        }
                    }
                }
                ui.add_space(12.0);
            });
            paint_scroll_fades(ui.painter(), sc.inner_rect, active_palette().bg_panel, 12.0);
            if let Some(t) = ch {
                self.play_track_direct(t, true, false, ctx);
            }
        }
    }

    pub(super) fn render_sub_local(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(RichText::new("Локальная папка").font(font_bold(15.0)).color(Color32::WHITE));
        ui.add_space(8.0);
        if full_width_btn(ui, "Выбрать папку с музыкой", 34.0, true) {
            self.spawn_file_dialog(
                ctx,
                FileDialogKind::LocalMusicFolder,
                "Выбрать папку с музыкой",
                None,
                &[],
                1,
                None,
            );
        }
        ui.add_space(8.0);
        let (mut pi, mut nt, mut qt, mut mt) = (None, None, None, None);
        let total = self.local_tracks.len();
        egui::ScrollArea::vertical().id_salt("loc_sc").show_rows(ui, 46.0, total, |ui, range| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for i in range {
                let tr = &self.local_tracks[i];
                let ic = self.current_track.as_ref().map(|t| t.id == tr.id).unwrap_or(false);
                let a = track_row_with_queue(ui, i + 50_000, tr.provider, &tr.title, &tr.artist, tr.cover_url.as_deref(), tr.duration_sec, ic, false);
                if a.play { pi = Some(i); }
                if a.play_next { nt = Some(tr.clone()); }
                if a.add_queue { qt = Some(tr.clone()); }
                if a.add_mix { mt = Some(tr.clone()); }
            }
        });
        if let Some(idx) = pi {
            let p = self.local_tracks.clone();
            self.set_playback_source("Локальные файлы");
            self.start_track_from_pool(p, idx, PlaybackContext::Local, ctx);
        }
        if let Some(t) = nt { self.enqueue_next(t); }
        if let Some(t) = qt { self.enqueue_last(t); }
        if let Some(t) = mt { self.pending_mix_track = Some(t); }
    }

    pub(super) fn render_sub_sound(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Звук").font(font_bold(15.0)).color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if (self.active_vibe.is_active() || self.config.eq.enabled) && small_text_btn(ui, "Сбросить") {
                    self.active_vibe = VibeSettings::default();
                    self.config.vibe = VibeSettings::default();
                    self.config.eq = EqSettings::default();
                    self.sync_audio_dsp();
                    self.sync_discord_presence();
                    self.mark_config_dirty();
                }
            });
        });
        ui.add_space(8.0);

        let mut dsp_changed = false;
        let mut speed_changed = false;

        egui::ScrollArea::vertical().id_salt("sound_studio_sc").show(ui, |ui| {
            // --- 10-полосный эквалайзер ---
            ui.horizontal(|ui| {
                section_header(ui, "Эквалайзер");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if wave_filter_chip(ui, if self.config.eq.enabled { "Вкл" } else { "Выкл" }, self.config.eq.enabled) {
                        self.config.eq.enabled = !self.config.eq.enabled;
                        dsp_changed = true;
                    }
                    if self.config.eq.bands.iter().any(|&v| v.abs() > 0.05) && small_text_btn(ui, "В ноль") {
                        self.config.eq.bands = [0.0; 10];
                        dsp_changed = true;
                    }
                });
            });
            ui.add_space(6.0);

            if draw_eq_widget(ui, &mut self.config.eq.bands, self.config.eq.enabled) {
                if !self.config.eq.enabled {
                    self.config.eq.enabled = true;
                }
                dsp_changed = true;
            }
            ui.add_space(7.0);
            ui.horizontal_wrapped(|ui| {
                for name in ["Обычный", "Бас", "Вокал", "Клуб", "Рок", "Мягкий"] {
                    let target = EqSettings::preset_bands(name);
                    let is_cur = if name == "Обычный" {
                        !self.config.eq.enabled
                            || self.config.eq.bands.iter().all(|v| v.abs() < 0.25)
                    } else {
                        self.config.eq.enabled
                            && self.config.eq.bands.iter().zip(target.iter()).all(|(a, b)| (a - b).abs() < 0.25)
                    };
                    if wave_filter_chip(ui, name, is_cur) {
                        self.config.eq.bands = target;
                        self.config.eq.enabled = name != "Обычный";
                        dsp_changed = true;
                    }
                }
            });

            ui.add_space(10.0);
            let norm_lbl = if self.config.normalize_volume {
                "Выравнивание громкости: Вкл"
            } else {
                "Выравнивание громкости: Выкл"
            };
            if full_width_btn(ui, norm_lbl, 28.0, self.config.normalize_volume) {
                self.config.normalize_volume = !self.config.normalize_volume;
                dsp_changed = true;
            }

            ui.add_space(12.0);
            subtle_divider(ui);
            ui.add_space(10.0);

            // --- Эффекты (скорость, реверб, Lo-Fi, 8D) ---
            ui.horizontal(|ui| {
                section_header(ui, "Эффекты");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if (self.active_vibe.speed - 1.0).abs() > 0.01 {
                        ui.label(
                            RichText::new(format!("{:.2}x", self.active_vibe.speed))
                                .size(10.8)
                                .color(c_neon()),
                        );
                    }
                });
            });
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                for preset in [
                    VibePreset::Off,
                    VibePreset::SlowedReverb,
                    VibePreset::Nightcore,
                    VibePreset::LoFi,
                    VibePreset::Spatial8D,
                    VibePreset::Muffled,
                ] {
                    if wave_filter_chip(ui, preset.label(), self.active_vibe.preset == preset) {
                        self.active_vibe = VibeSettings::from_preset(preset);
                        self.config.vibe = self.active_vibe;
                        if let Some(tid) = self.current_track.as_ref().map(|t| t.id.clone()) {
                            if self.config.track_vibes.contains_key(&tid) {
                                self.config.track_vibes.insert(tid, self.active_vibe);
                            }
                        }
                        dsp_changed = true;
                        speed_changed = true;
                    }
                }
            });

            ui.add_space(8.0);
            let mut custom_edit = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Скорость").size(11.2).color(c_text_muted()));
                if ui.add(egui::Slider::new(&mut self.active_vibe.speed, 0.65..=1.45).show_value(false)).changed() {
                    custom_edit = true;
                    speed_changed = true;
                }
                ui.label(RichText::new(format!("{:.2}x", self.active_vibe.speed)).size(10.5).color(c_text_gray()));
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Бас-буст").size(11.2).color(c_text_muted()));
                if ui.add(egui::Slider::new(&mut self.active_vibe.bass_boost, 0.0..=1.0).show_value(false)).changed() {
                    custom_edit = true;
                }
                ui.label(RichText::new(format!("{}%", (self.active_vibe.bass_boost * 100.0).round() as u32)).size(10.5).color(c_text_gray()));
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Реверб").size(11.2).color(c_text_muted()));
                if ui.add(egui::Slider::new(&mut self.active_vibe.reverb, 0.0..=0.95).show_value(false)).changed() {
                    custom_edit = true;
                }
                ui.label(RichText::new(format!("{}%", (self.active_vibe.reverb * 100.0).round() as u32)).size(10.5).color(c_text_gray()));
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if small_text_btn(ui, if self.show_vibe_advanced { "Скрыть" } else { "Ещё настройки" }) {
                    self.show_vibe_advanced = !self.show_vibe_advanced;
                }
            });

            if self.show_vibe_advanced {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Эхо").size(11.0).color(c_text_muted()));
                    custom_edit |= ui.add(egui::Slider::new(&mut self.active_vibe.reverb_room, 0.20..=1.0).show_value(false)).changed();
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Lo-Fi").size(11.0).color(c_text_muted()));
                    custom_edit |= ui.add(egui::Slider::new(&mut self.active_vibe.lofi, 0.0..=1.0).show_value(false)).changed();
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("8D").size(11.0).color(c_text_muted()));
                    custom_edit |= ui.add(egui::Slider::new(&mut self.active_vibe.spatial_8d, 0.0..=1.0).show_value(false)).changed();
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Приглушить").size(11.0).color(c_text_muted()));
                    custom_edit |= ui.add(egui::Slider::new(&mut self.active_vibe.muffled, 0.0..=1.0).show_value(false)).changed();
                });
            }

            if custom_edit {
                self.active_vibe.preset = if self.active_vibe.is_active() {
                    VibePreset::Custom
                } else {
                    VibePreset::Off
                };
                self.config.vibe = self.active_vibe;
                if let Some(tid) = self.current_track.as_ref().map(|t| t.id.clone()) {
                    if self.config.track_vibes.contains_key(&tid) {
                        self.config.track_vibes.insert(tid, self.active_vibe);
                    }
                }
                dsp_changed = true;
            }

            if let Some(cur_id) = self.current_track.as_ref().map(|t| t.id.clone()) {
                ui.add_space(8.0);
                let is_pinned = self.config.track_vibes.contains_key(&cur_id);
                let pin_lbl = if is_pinned {
                    "Убрать эффект с трека"
                } else {
                    "Сохранить для трека"
                };
                if full_width_btn(ui, pin_lbl, 27.0, is_pinned) {
                    if is_pinned {
                        self.config.track_vibes.remove(&cur_id);
                        self.sync_status = "Эффект убран с трека".into();
                    } else {
                        if self.config.track_vibes.len() >= 200 {
                            if let Some(old_k) = self.config.track_vibes.keys().next().cloned() {
                                self.config.track_vibes.remove(&old_k);
                            }
                        }
                        self.config.track_vibes.insert(cur_id, self.active_vibe);
                        self.sync_status = "Эффект сохранён для трека".into();
                    }
                    self.mark_config_dirty();
                }
            }
        });

        if dsp_changed {
            self.sync_audio_dsp();
            if speed_changed {
                self.sync_discord_presence();
            }
            self.mark_config_dirty();
        }
    }

    pub(super) fn render_sub_accounts(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Аккаунты").font(font_bold(15.0)).color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_text_btn(ui, "Обновить всё") {
                    self.trigger_ym_init(ctx.clone());
                    self.trigger_ytm_init(ctx.clone());
                    self.trigger_sc_init(ctx.clone());
                }
            });
        });
        ui.add_space(8.0);

        let sc_out = egui::ScrollArea::vertical().id_salt("accounts_sc").show(ui, |ui| {
            let draw_card_hdr = |ui: &mut egui::Ui, prov: TrackProvider, status_txt: &str, connected: bool| {
                ui.horizontal(|ui| {
                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().circle_filled(dr.center(), 4.0, ThemePalette::c(prov.badge_rgb()));
                    ui.label(RichText::new(prov.display_name()).font(font_bold(13.0)).color(Color32::WHITE));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(truncate_ellipsis(status_txt, 18))
                                .size(10.6)
                                .color(if connected { c_neon() } else { c_text_gray() }),
                        );
                    });
                });
            };

            // 1. Яндекс Музыка
            let ym_connected = self.ym_uid.is_some();
            let ym_has_tok = !self.config.token.trim().is_empty();
            let ym_st = if ym_connected {
                "Подключено"
            } else if ym_has_tok {
                "Токен сохранён"
            } else {
                "Не подключен"
            };
            Self::studio_card(ui, |ui| {
                draw_card_hdr(ui, TrackProvider::Yandex, ym_st, ym_connected);
                ui.add_space(7.0);
                if full_width_btn(ui, if ym_connected { "Переподключить по коду" } else { "Войти по коду устройства" }, 29.0, !ym_connected) {
                    self.open_oobe(OobeStage::SetupYandex);
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    if small_text_btn(ui, if self.manual_mode { "Скрыть токен" } else { "Токен вручную" }) {
                        self.manual_mode = !self.manual_mode;
                    }
                    if ym_has_tok {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if small_text_btn(ui, "Выйти") {
                                self.disconnect_yandex();
                            }
                        });
                    }
                });
                if self.manual_mode {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 34.0).max(60.0);
                        if dark_text_input(ui, w, 18.0, &mut self.token_input, "OAuth-токен y0_AgAAAA...", !self.show_token, true).changed() {
                            self.config.token = extract_token(&self.token_input);
                            self.mark_config_dirty();
                            self.trigger_ym_init(ctx.clone());
                        }
                        if eye_toggle_btn(ui, self.show_token) {
                            self.show_token = !self.show_token;
                        }
                    });
                }
            });

            ui.add_space(8.0);

            // 2. YouTube Music
            let ytm_has = !self.config.ytm_cookie.trim().is_empty();
            let ytm_active = self.ytm_connected || ytm_has;
            let ytm_st = if self.ytm_connected {
                self.ytm_account_name.clone().unwrap_or_else(|| "Подключено".to_string())
            } else if ytm_has {
                self.ytm_account_name.clone().unwrap_or_else(|| "Сессия сохранена".to_string())
            } else {
                "Гостевой режим".to_string()
            };
            Self::studio_card(ui, |ui| {
                draw_card_hdr(ui, TrackProvider::YouTubeMusic, &ytm_st, ytm_active);
                ui.add_space(7.0);
                if self.ytm_login_cancel.is_some() {
                    if full_width_btn(ui, "Отменить вход...", 29.0, false) {
                        self.cancel_ytm_browser_login();
                        self.set_status("Вход YouTube Music отменён", Some(3));
                    }
                } else if full_width_btn(
                    ui,
                    if ytm_active { "Сменить аккаунт Google" } else { "Войти в YouTube Music" },
                    29.0,
                    !ytm_active,
                ) {
                    self.start_ytm_browser_login(ctx.clone());
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    if small_text_btn(ui, if self.ytm_manual_mode { "Скрыть Cookie" } else { "Cookie вручную" }) {
                        self.ytm_manual_mode = !self.ytm_manual_mode;
                    }
                    if ytm_has {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if small_text_btn(ui, "Выйти") {
                                self.cancel_ytm_browser_login();
                                clear_ytm_login_profile();
                                self.config.ytm_cookie.clear();
                                self.config.ytm_account_name.clear();
                                self.ytm_cookie_input.clear();
                                self.ytm_connected = false;
                                self.ytm_account_name = None;
                                self.ytm_playlists.clear();
                                self.ytm_liked_tracks.clear();
                                self.ytm_liked_artists.clear();
                                self.rebuild_liked_artists();
                                self.rebuild_combined_playlists();
                                self.rebuild_visible_likes();
                                self.mark_config_dirty();
                                self.set_status("YouTube Music отключён", Some(3));
                            }
                        });
                    }
                });
                if self.ytm_manual_mode {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 34.0).max(60.0);
                        dark_text_input(ui, w, 18.0, &mut self.ytm_cookie_input, "Cookie с music.youtube.com", !self.show_ytm_cookie, true);
                        if eye_toggle_btn(ui, self.show_ytm_cookie) {
                            self.show_ytm_cookie = !self.show_ytm_cookie;
                        }
                    });
                    ui.add_space(5.0);
                    if full_width_btn(ui, "Проверить Cookie", 26.0, false) {
                        let raw = self.ytm_cookie_input.clone();
                        self.trigger_ytm_verify(raw, ctx.clone());
                    }
                }
            });

            ui.add_space(8.0);

            // 3. SoundCloud (1 клик через браузер + ручной oauth_token)
            let sc_has = !self.config.sc_oauth_token.trim().is_empty();
            let sc_active = self.sc_connected || sc_has;
            let sc_st = if self.sc_connected {
                self.sc_account_name.clone().unwrap_or_else(|| "Подключено".to_string())
            } else if sc_has {
                self.sc_account_name.clone().unwrap_or_else(|| "Сессия сохранена".to_string())
            } else {
                "Гостевой режим".to_string()
            };
            Self::studio_card(ui, |ui| {
                draw_card_hdr(ui, TrackProvider::SoundCloud, &sc_st, sc_active);
                ui.add_space(7.0);
                if self.sc_login_cancel.is_some() {
                    if full_width_btn(ui, "Отменить вход...", 29.0, false) {
                        self.cancel_sc_browser_login();
                        self.set_status("Вход SoundCloud отменён", Some(3));
                    }
                } else if full_width_btn(
                    ui,
                    if sc_active { "Сменить аккаунт SoundCloud" } else { "Войти в SoundCloud" },
                    29.0,
                    !sc_active,
                ) {
                    self.start_sc_browser_login(ctx.clone());
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    if small_text_btn(ui, if self.sc_manual_mode { "Скрыть токен" } else { "Токен вручную" }) {
                        self.sc_manual_mode = !self.sc_manual_mode;
                    }
                    if sc_has {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if small_text_btn(ui, "Выйти") {
                                self.disconnect_soundcloud();
                            }
                        });
                    }
                });
                if self.sc_manual_mode {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 34.0).max(60.0);
                        dark_text_input(ui, w, 18.0, &mut self.sc_token_input, "oauth_token с soundcloud.com", !self.show_sc_token, true);
                        if eye_toggle_btn(ui, self.show_sc_token) {
                            self.show_sc_token = !self.show_sc_token;
                        }
                    });
                    ui.add_space(5.0);
                    if full_width_btn(ui, "Проверить токен", 26.0, false) {
                        let raw = self.sc_token_input.clone();
                        self.trigger_sc_verify(raw, ctx.clone());
                    }
                }
            });

            ui.add_space(10.0);
            if full_width_btn(ui, "Экран приветствия", 28.0, false) {
                self.open_oobe(OobeStage::Intro);
            }
            ui.add_space(8.0);
        });
        paint_scroll_fades(ui.painter(), sc_out.inner_rect, active_palette().bg_panel, 12.0);
    }

    fn studio_card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::none()
            .fill(c_bg_card())
            .stroke(hairline_stroke(14))
            .rounding(Rounding::same(11.0))
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width((ui.available_width()).max(120.0));
                add_contents(ui);
            });
    }

    fn studio_slider_row(
        ui: &mut egui::Ui,
        label: &str,
        val: &mut f32,
        range: std::ops::RangeInclusive<f32>,
        value_txt: &str,
    ) -> bool {
        let mut changed = false;
        let total_w = ui.available_width().max(160.0);
        let label_w = 94.0_f32;
        let val_font = FontId::proportional(10.4);
        let measured_val_w = ui.fonts(|f| {
            f.layout_no_wrap(value_txt.to_string(), val_font.clone(), Color32::WHITE)
                .size()
                .x
        });
        let val_w = (measured_val_w + 10.0).clamp(44.0, (total_w * 0.42).max(48.0));
        // Запас под радиус ручки слайдера справа (+24px), чтобы на 100% проценты никогда не налезали
        let slider_w = (total_w - label_w - val_w - 24.0).max(48.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_sized(
                [label_w, 18.0],
                egui::Label::new(RichText::new(label).size(11.0).color(c_text_muted()))
                    .truncate(),
            );
            ui.scope(|ui| {
                ui.spacing_mut().slider_width = slider_w;
                changed = ui
                    .add(egui::Slider::new(val, range).show_value(false))
                    .changed();
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(value_txt).font(val_font).color(c_text_gray()));
            });
        });
        changed
    }

    /// Двухстрочный чистый блок «Качество GIF» (название слева, % и тир справа, ниже ползунок во всю ширину)
    fn render_gif_quality_control(&mut self, ui: &mut egui::Ui, _compact_hint: bool) {
        let q_u8 = self.config.gif_quality.clamp(25, 100);
        let mut gif_q_f = q_u8 as f32;
        let tier_col = if q_u8 >= 90 {
            Color32::from_rgb(255, 132, 122)
        } else if q_u8 >= 75 {
            Color32::from_rgb(245, 198, 92)
        } else {
            c_text_muted()
        };

        ui.horizontal(|ui| {
            ui.label(RichText::new("Качество GIF").size(11.6).color(c_text_pri()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{}% {}", q_u8, gif_quality_tier_label(q_u8)))
                        .font(font_bold(10.6))
                        .color(tier_col),
                );
            });
        });
        ui.add_space(4.0);
        let full_w = (ui.available_width() - 14.0).max(80.0);
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = full_w;
            if ui
                .add(egui::Slider::new(&mut gif_q_f, 25.0..=100.0).show_value(false))
                .changed()
            {
                let nq = gif_q_f.round().clamp(25.0, 100.0) as u8;
                if nq != self.config.gif_quality {
                    self.config.gif_quality = nq;
                    self.gif_quality_reload_at = Some(Instant::now());
                    self.mark_config_dirty();
                }
            }
        });
        if q_u8 >= 75 {
            ui.add_space(4.0);
            let (warn_col, warn_txt) = if q_u8 >= 90 {
                (
                    Color32::from_rgb(255, 132, 122),
                    "Осторожно: при 90–100% тяжёлые GIF могут сильно нагружать ОЗУ, видеопамять и процессор.",
                )
            } else {
                (
                    Color32::from_rgb(245, 198, 92),
                    "Внимание: высокое качество GIF заметно увеличивает расход ОЗУ и нагрузку на CPU.",
                )
            };
            egui::Frame::none()
                .fill(Color32::from_rgba_unmultiplied(warn_col.r(), warn_col.g(), warn_col.b(), 20))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(warn_col.r(), warn_col.g(), warn_col.b(), 85)))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(warn_txt).size(10.3).color(warn_col));
                });
        }
        ui.add_space(8.0);
        let mut gif_spd = self.config.gif_speed.clamp(0.25, 3.0);
        let is_default_spd = (gif_spd - 1.0).abs() < 0.025;
        let spd_col = if is_default_spd { c_text_muted() } else { c_neon() };
        let spd_lbl = if (gif_spd - 1.0).abs() < 0.025 {
            "1.00× Обычная".to_string()
        } else if gif_spd < 1.0 {
            format!("{:.2}× Медленнее", gif_spd)
        } else {
            format!("{:.2}× Быстрее", gif_spd)
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new("Скорость GIF").size(11.6).color(c_text_pri()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !is_default_spd && small_text_btn(ui, "1×") {
                    self.config.gif_speed = 1.0;
                    set_gif_speed(1.0);
                    self.mark_config_dirty();
                }
                ui.label(RichText::new(spd_lbl).font(font_bold(10.6)).color(spd_col));
            });
        });
        ui.add_space(4.0);
        let spd_w = (ui.available_width() - 14.0).max(80.0);
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = spd_w;
            if ui
                .add(egui::Slider::new(&mut gif_spd, 0.25..=3.0).show_value(false))
                .changed()
            {
                let mut snapped = (gif_spd * 20.0).round() / 20.0; // шаг 0.05×
                if (snapped - 1.0).abs() <= 0.03 {
                    snapped = 1.0;
                }
                snapped = snapped.clamp(0.25, 3.0);
                if (snapped - self.config.gif_speed).abs() > 0.001 {
                    self.config.gif_speed = snapped;
                    set_gif_speed(snapped);
                    self.mark_config_dirty();
                }
            }
        });
    }

    fn studio_spoiler_row(ui: &mut egui::Ui, ctx: &egui::Context, id_salt: &str, label: &str, open: bool) -> bool {
        let w = ui.available_width().max(120.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let (hov_t, press_t, _) = animate_btn_feel(ctx, &resp, true);
        let dr = rect.shrink(press_t * 0.8);
        if hov_t > 0.02 || open {
            let bg_a = ((hov_t * 14.0) + if open { 8.0 } else { 0.0 }) as u8;
            ui.painter().rect_filled(dr, Rounding::same(6.0), Color32::from_white_alpha(bg_a));
        }
        let fg = lerp_color(if open { c_text_pri() } else { c_text_gray() }, Color32::WHITE, hov_t);
        ui.painter().text(
            egui::pos2(dr.left() + 6.0, dr.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.0),
            fg,
        );
        ui.painter().text(
            egui::pos2(dr.right() - 8.0, dr.center().y),
            egui::Align2::CENTER_CENTER,
            if open { "▴" } else { "▾" },
            FontId::proportional(11.0),
            fg,
        );
        let _ = id_salt;
        resp.clicked()
    }

    fn studio_tab_bar(ui: &mut egui::Ui, ctx: &egui::Context, active: &mut u8) {
        let pal = active_palette();
        let avail_w = ui.available_width().max(180.0);
        let (bar_r, _) = ui.allocate_exact_size(Vec2::new(avail_w, 30.0), Sense::hover());
        ui.painter().rect(
            bar_r,
            Rounding::same(9.0),
            ThemePalette::ca(pal.bg_void, 210),
            hairline_stroke(14),
        );

        let inner = bar_r.shrink(3.0);
        let labels = ["Вид", "Стикер", "Маскот", "Ритм"];
        let seg_w = inner.width() / labels.len() as f32;
        let act_clamped = (*active as usize).min(labels.len() - 1);
        let target_x = seg_w * act_clamped as f32;
        let pill_x_id = ui.id().with("sk_tab_pill_x");
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let prev_x = ctx.data(|d| d.get_temp::<f32>(pill_x_id)).unwrap_or(target_x);
        let dx = target_x - prev_x;
        let anim_x = if dx.abs() > 0.25 {
            ctx.request_repaint();
            prev_x + dx * (1.0 - (-dt * 20.0).exp())
        } else {
            target_x
        };
        ctx.data_mut(|d| d.insert_temp(pill_x_id, anim_x));

        let pill_r = egui::Rect::from_min_size(
            egui::pos2(inner.left() + anim_x, inner.top()),
            Vec2::new(seg_w, inner.height()),
        );
        ui.painter().rect_filled(pill_r, Rounding::same(6.5), ThemePalette::ca(pal.accent_neon, 50));
        ui.painter().rect_stroke(
            pill_r,
            Rounding::same(6.5),
            Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, 155)),
        );

        for (idx, lbl) in labels.iter().enumerate() {
            let i_u8 = idx as u8;
            let seg_r = egui::Rect::from_min_size(
                egui::pos2(inner.left() + seg_w * idx as f32, inner.top()),
                Vec2::new(seg_w, inner.height()),
            );
            let resp = ui.interact(seg_r, ui.id().with(("sk_tab", idx)), Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let (hov_t, press_t, _) = animate_btn_feel(ctx, &resp, true);
            let is_sel = *active == i_u8;
            let sel_t = smoothstep(ctx.animate_bool_with_time(resp.id.with("sel"), is_sel, 0.14));
            let dr = seg_r.shrink(press_t * 1.0);
            if !is_sel && hov_t > 0.02 {
                ui.painter().rect_filled(dr, Rounding::same(6.5), Color32::from_white_alpha((hov_t * 16.0) as u8));
            }
            let fg = lerp_color(lerp_color(c_text_muted(), Color32::WHITE, hov_t), Color32::WHITE, sel_t);
            ui.painter().text(
                dr.center(),
                egui::Align2::CENTER_CENTER,
                *lbl,
                if is_sel { font_bold(10.8) } else { FontId::proportional(10.8) },
                fg,
            );
            if resp.clicked() {
                *active = i_u8;
            }
        }
    }

    pub(super) fn render_sub_themes(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // --- 1. Закреплённая шапка студии ---
        ui.horizontal(|ui| {
            ui.label(RichText::new("Студия скинов").font(font_bold(15.0)).color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_text_btn(ui, "Папка") {
                    let _ = open::that(skins_dir());
                }
            });
        });
        ui.add_space(7.0);

        let mut pal = self.base_palette;
        let mut edited = false;

        // Компактный селектор активного скина (клик раскрывает список пресетов)
        let cur_label = self
            .config
            .active_theme
            .strip_prefix("Skin: ")
            .unwrap_or(&self.config.active_theme)
            .to_string();
        let is_custom_folder = self.config.active_theme.starts_with("Skin: ");
        let sel_w = ui.available_width().max(160.0);
        let (sel_r, sel_resp) = ui.allocate_exact_size(Vec2::new(sel_w, 32.0), Sense::click());
        if sel_resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let (sh_t, sp_t, _) = animate_btn_feel(ctx, &sel_resp, true);
        let sdr = sel_r.shrink(sp_t * 1.1);
        let sel_bg = lerp_color(c_bg_card(), c_bg_hover(), sh_t);
        let sel_brd = if self.show_skin_presets {
            Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, 165))
        } else {
            hairline_stroke((16.0 + sh_t * 14.0) as u8)
        };
        ui.painter().rect(sdr, Rounding::same(9.0), sel_bg, sel_brd);
        ui.painter().circle_filled(
            egui::pos2(sdr.left() + 13.0, sdr.center().y),
            4.2,
            ThemePalette::c(pal.accent_neon),
        );
        let max_ch = ((sdr.width() - 56.0) / 6.7).max(10.0) as usize;
        ui.painter().text(
            egui::pos2(sdr.left() + 25.0, sdr.center().y),
            egui::Align2::LEFT_CENTER,
            truncate_ellipsis(&cur_label, max_ch),
            font_bold(12.0),
            Color32::WHITE,
        );
        let chev = if self.show_skin_presets { "▴" } else { "▾" };
        ui.painter().text(
            egui::pos2(sdr.right() - 12.0, sdr.center().y),
            egui::Align2::CENTER_CENTER,
            chev,
            FontId::proportional(11.5),
            c_text_muted(),
        );
        if sel_resp.clicked() {
            self.show_skin_presets = !self.show_skin_presets;
        }

        // Раскрывающийся список скинов + кнопки действий
        if self.show_skin_presets {
            ui.add_space(5.0);
            Self::studio_card(ui, |ui| {
                let mut pick_skin: Option<String> = None;
                egui::ScrollArea::vertical()
                    .id_salt("sk_list_pop")
                    .max_height(162.0)
                    .show(ui, |ui| {
                        for sk in &self.available_skins {
                            let disp = sk.strip_prefix("Skin: ").unwrap_or(sk);
                            let tag = if sk.starts_with("Skin: ") {
                                format!("{}  · скин", disp)
                            } else {
                                disp.to_string()
                            };
                            if list_item_row(ui, &tag, &self.config.active_theme == sk) {
                                pick_skin = Some(sk.clone());
                            }
                        }
                    });
                if let Some(s) = pick_skin {
                    self.apply_selected_theme(&s, ctx);
                    self.show_skin_presets = false;
                }

                ui.add_space(6.0);
                subtle_divider(ui);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let iw = (ui.available_width() - 78.0).max(70.0);
                    dark_text_input(ui, iw, 18.0, &mut self.new_skin_name, "Сохранить как...", false, true);
                    if small_text_btn(ui, "Сохранить") {
                        let pref = self.new_skin_name.clone();
                        if self.create_clean_skin(&pref, is_custom_folder, ctx).is_some() {
                            self.set_status(format!("Сохранён {}", self.config.active_theme), Some(3));
                            self.show_skin_presets = false;
                        }
                    }
                });
            });
            pal = self.base_palette;
        }

        ui.add_space(6.0);
        ui.columns(3, |cols| {
            if full_width_btn(&mut cols[0], "+ Новый", 26.0, true) {
                let pref = self.new_skin_name.clone();
                if self.create_clean_skin(&pref, false, ctx).is_some() {
                    self.set_status(format!("Создан {}", self.config.active_theme), Some(3));
                }
            }
            if full_width_btn(&mut cols[1], "Импорт", 26.0, false) {
                self.spawn_file_dialog(
                    ctx,
                    FileDialogKind::ImportSkinZip,
                    "Импорт скина Ostinato",
                    Some("Ostinato Skin"),
                    &["oskin", "zip"],
                    0,
                    None,
                );
            }
            if full_width_btn(&mut cols[2], "Экспорт", 26.0, false) {
                let base_name = self
                    .config
                    .active_theme
                    .strip_prefix("Skin: ")
                    .unwrap_or_else(|| {
                        let trimmed = self.new_skin_name.trim();
                        if trimmed.is_empty() { "OstinatoSkin" } else { trimmed }
                    });
                let def_name = format!("{}.oskin", base_name);
                let dir = active_skin_folder(&self.config.active_theme);
                let cur_pal = self.base_palette;
                let has_bound_mascot = self.config.active_theme.starts_with("Skin: ")
                    && crate::mascot::read_skin_mascot_binding(&dir).is_some();
                self.spawn_file_dialog(
                    ctx,
                    FileDialogKind::ExportSkinZip {
                        skin_dir: dir,
                        pal: cur_pal,
                        has_bound_mascot,
                    },
                    "Экспорт скина Ostinato",
                    Some("Ostinato Skin"),
                    &["oskin", "zip"],
                    2,
                    Some(def_name),
                );
            }
        });

        // --- 2. Закреплённый переключатель 3 разделов: Вид | Маскот | Ритм ---
        ui.add_space(9.0);
        Self::studio_tab_bar(ui, ctx, &mut self.theme_studio_tab);
        if self.theme_studio_tab != 1 {
            self.mascot_edit_mode = false;
        }
        ui.add_space(9.0);

        // --- 3. Прокручиваемое содержимое выбранного раздела ---
        let sc = egui::ScrollArea::vertical().id_salt("sk_studio_sc").show(ui, |ui| {
            match self.theme_studio_tab {
                // ==============================================================
                // ВКЛАДКА 0: ВИД (Фон, стекло, палитра)
                // ==============================================================
                0 => {
                    let has_bg = self.skin_assets.bg_path.is_some();
                    Self::studio_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            section_header(ui, "Фон и стекло");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if has_bg && small_text_btn(ui, "Убрать") {
                                    let dir = active_skin_folder(&self.config.active_theme);
                                    for old in [
                                        "bg.gif", "bg.png", "bg.jpg", "bg.jpeg", "bg.webp",
                                        "background.gif", "background.png", "background.jpg",
                                    ] {
                                        let _ = std::fs::remove_file(dir.join(old));
                                    }
                                    self.reload_current_skin_assets(ctx);
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.columns(2, |cols| {
                            let bg_lbl = if has_bg { "Сменить фон..." } else { "Выбрать фон..." };
                            if full_width_btn(&mut cols[0], bg_lbl, 27.0, true) {
                                self.spawn_file_dialog(
                                    ctx,
                                    FileDialogKind::SkinBgImage,
                                    "Выбрать фон скина",
                                    Some("Images / GIF"),
                                    &["png", "jpg", "jpeg", "webp", "gif"],
                                    0,
                                    None,
                                );
                            }
                            if full_width_btn(&mut cols[1], "Авто-цвета", 27.0, false) {
                                if let Some(bp) = self.skin_assets.bg_path.clone() {
                                    match auto_palette_from_image(&bp, pal) {
                                        Ok(np) => {
                                            pal = np;
                                            edited = true;
                                            self.set_status("Палитра подобрана под фон", Some(3));
                                        }
                                        Err(e) => self.set_status(e, Some(4)),
                                    }
                                } else {
                                    self.set_status("Сначала выберите картинку фона", Some(3));
                                }
                            }
                        });

                        ui.add_space(8.0);
                        if has_bg {
                            let bg_pct = format!("{}%", (pal.bg_image_alpha * 100.0).round() as u32);
                            edited |= Self::studio_slider_row(ui, "Яркость фона", &mut pal.bg_image_alpha, 0.05..=0.85, &bg_pct);
                        }
                        let gl_pct = format!("{}%", (pal.glass_alpha * 100.0).round() as u32);
                        edited |= Self::studio_slider_row(ui, "Плотность", &mut pal.glass_alpha, 0.40..=1.0, &gl_pct);
                        let ct_pct = format!("{}%", (pal.controls_alpha * 100.0).round() as u32);
                        edited |= Self::studio_slider_row(ui, "Подложка", &mut pal.controls_alpha, 0.0..=1.0, &ct_pct);
                        ui.add_space(6.0);
                        subtle_divider(ui);
                        ui.add_space(6.0);
                        self.render_gif_quality_control(ui, false);
                    });

                    ui.add_space(8.0);
                    Self::studio_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            section_header(ui, "Палитра цветов");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let ch_lbl = if self.config.chameleon_mode { "Хамелеон: Вкл" } else { "Хамелеон" };
                                if wave_filter_chip(ui, ch_lbl, self.config.chameleon_mode) {
                                    self.set_chameleon_mode(!self.config.chameleon_mode, ctx);
                                }
                            });
                        });
                        if self.config.chameleon_mode {
                            ui.add_space(5.0);
                            ui.horizontal_wrapped(|ui| {
                                if wave_filter_chip(ui, "Только туманность", self.config.chameleon_scope == 1) {
                                    self.set_chameleon_scope(1, ctx);
                                }
                                if wave_filter_chip(ui, "Весь интерфейс", self.config.chameleon_scope == 0) {
                                    self.set_chameleon_scope(0, ctx);
                                }
                            });
                        }
                        ui.add_space(6.0);
                        for (lbl, rgb) in [
                            ("Основной акцент", &mut pal.accent_neon),
                            ("Яркий акцент", &mut pal.accent_bright),
                            ("Глубокий акцент", &mut pal.accent_deep),
                            ("Фон окна", &mut pal.bg_main),
                            ("Фон панелей", &mut pal.bg_panel),
                        ] {
                            let mut arr = [rgb.0, rgb.1, rgb.2];
                            ui.horizontal(|ui| {
                                if ui.color_edit_button_srgb(&mut arr).changed() {
                                    *rgb = (arr[0], arr[1], arr[2]);
                                    edited = true;
                                }
                                ui.add_space(4.0);
                                ui.label(RichText::new(lbl).size(11.3).color(c_text_pri()));
                            });
                            ui.add_space(2.0);
                        }
                    });
                }

                // ==============================================================
                // ВКЛАДКА 1: МАСКОТ (Персонаж, положение, анимации)
                // ==============================================================
                1 => {
                    let has_mascot = self.skin_assets.mascot_tex.is_some()
                        || self.skin_assets.mascot_idle_tex.is_some();

                    Self::studio_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            section_header(ui, "Стикер / GIF на экране");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if has_mascot && small_text_btn(ui, "Убрать") {
                                    self.mascot_edit_mode = false;
                                    let dir = active_skin_folder(&self.config.active_theme);
                                    for old in [
                                        "mascot.gif", "mascot.png", "mascot.webp", "mascot.jpg",
                                        "mascot_idle.gif", "mascot_idle.png", "mascot_idle.webp", "mascot_idle.jpg",
                                        "character.gif", "character.png", "anime.gif", "anime.png",
                                    ] {
                                        let _ = std::fs::remove_file(dir.join(old));
                                    }
                                    self.reload_current_skin_assets(ctx);
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.columns(2, |cols| {
                            let m_lbl = if self.skin_assets.mascot_tex.is_some() { "Заменить..." } else { "Выбрать..." };
                            if full_width_btn(&mut cols[0], m_lbl, 27.0, true) {
                                self.spawn_file_dialog(
                                    ctx,
                                    FileDialogKind::SkinStickerMain,
                                    "Выбрать стикер / GIF",
                                    Some("PNG/WebP/GIF"),
                                    &["png", "webp", "gif"],
                                    0,
                                    None,
                                );
                            }
                            let idle_lbl = if self.skin_assets.mascot_idle_tex.is_some() { "Пауза ✓" } else { "На паузе..." };
                            if full_width_btn(&mut cols[1], idle_lbl, 27.0, false) {
                                self.spawn_file_dialog(
                                    ctx,
                                    FileDialogKind::SkinStickerIdle,
                                    "Выбрать стикер на паузе",
                                    Some("PNG/WebP/GIF"),
                                    &["png", "webp", "gif"],
                                    0,
                                    None,
                                );
                            }
                        });

                        if has_mascot {
                            ui.add_space(6.0);
                            let move_lbl = if self.mascot_edit_mode {
                                "Готово (перетаскивайте на сцене)"
                            } else {
                                "Двигать мышкой на сцене"
                            };
                            if full_width_btn(ui, move_lbl, 27.0, self.mascot_edit_mode) {
                                self.mascot_edit_mode = !self.mascot_edit_mode;
                            }
                            if self.mascot_edit_mode {
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new("Тяните стикер ЛКМ, колёсико меняет размер.")
                                        .size(10.4)
                                        .color(c_neon()),
                                );
                            }
                        } else {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Любая гифка, арт или стикер поверх сцены")
                                    .size(11.0)
                                    .color(c_text_gray()),
                            );
                        }
                    });

                    if has_mascot {
                        ui.add_space(8.0);
                        Self::studio_card(ui, |ui| {
                            ui.horizontal(|ui| {
                                section_header(ui, "Положение");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if (pal.mascot_offset_x.abs() > 0.5 || pal.mascot_offset_y.abs() > 0.5)
                                        && small_text_btn(ui, "Сброс поз.")
                                    {
                                        pal.mascot_offset_x = 0.0;
                                        pal.mascot_offset_y = 0.0;
                                        edited = true;
                                    }
                                });
                            });
                            ui.add_space(5.0);
                            let cur_anchor = pal.resolved_mascot_anchor();
                            ui.horizontal_wrapped(|ui| {
                                for (code, lbl) in [
                                    (0u8, "Право-низ"),
                                    (1, "Лево-низ"),
                                    (4, "Центр"),
                                    (2, "Право-верх"),
                                    (3, "Лево-верх"),
                                ] {
                                    if wave_filter_chip(ui, lbl, cur_anchor == code) {
                                        pal.mascot_anchor = code;
                                        pal.mascot_left = code == 1 || code == 3;
                                        edited = true;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                if wave_filter_chip(ui, "Отразить", pal.mascot_flip_x) {
                                    pal.mascot_flip_x = !pal.mascot_flip_x;
                                    edited = true;
                                }
                                let layer_lbl = if pal.mascot_foreground { "Поверх UI" } else { "На фоне" };
                                if wave_filter_chip(ui, layer_lbl, pal.mascot_foreground) {
                                    pal.mascot_foreground = !pal.mascot_foreground;
                                    edited = true;
                                }
                            });
                            ui.add_space(6.0);
                            let alpha_s = format!("{}%", (pal.mascot_alpha * 100.0).round() as u32);
                            edited |= Self::studio_slider_row(ui, "Видимость", &mut pal.mascot_alpha, 0.12..=1.0, &alpha_s);

                            ui.add_space(4.0);
                            if Self::studio_spoiler_row(ui, ctx, "m_adv", "Размер, X/Y, ореол", self.mascot_show_advanced) {
                                self.mascot_show_advanced = !self.mascot_show_advanced;
                            }

                            if self.mascot_show_advanced {
                                ui.add_space(4.0);
                                let sc_s = format!("{:.2}x", pal.mascot_scale);
                                edited |= Self::studio_slider_row(ui, "Размер", &mut pal.mascot_scale, 0.30..=1.95, &sc_s);
                                let ox_s = format!("{:.0}", pal.mascot_offset_x);
                                edited |= Self::studio_slider_row(ui, "Сдвиг X", &mut pal.mascot_offset_x, -260.0..=260.0, &ox_s);
                                let oy_s = format!("{:.0}", pal.mascot_offset_y);
                                edited |= Self::studio_slider_row(ui, "Сдвиг Y", &mut pal.mascot_offset_y, -260.0..=260.0, &oy_s);
                                let gl_s = format!("{}%", (pal.mascot_glow * 100.0).round() as u32);
                                edited |= Self::studio_slider_row(ui, "Ореол", &mut pal.mascot_glow, 0.0..=1.4, &gl_s);
                                let tn_s = format!("{}%", (pal.mascot_tint * 100.0).round() as u32);
                                edited |= Self::studio_slider_row(ui, "Тонировка", &mut pal.mascot_tint, 0.0..=0.50, &tn_s);
                            }
                        });

                        ui.add_space(8.0);
                        Self::studio_card(ui, |ui| {
                            ui.horizontal(|ui| {
                                section_header(ui, "Анимации");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let (j, p, fl, sw, ti) = pal.resolved_mascot_anims();
                                    if (j + p + fl + sw + ti) > 0.01 && small_text_btn(ui, "Сброс") {
                                        pal.mascot_anim_custom = true;
                                        pal.mascot_anim_jump = 0.0;
                                        pal.mascot_anim_pulse = 0.0;
                                        pal.mascot_anim_float = 0.0;
                                        pal.mascot_anim_sway = 0.0;
                                        pal.mascot_anim_tilt = 0.0;
                                        pal.mascot_bounce = false;
                                        edited = true;
                                    }
                                });
                            });
                            ui.add_space(5.0);
                            let (cur_j, cur_p, cur_fl, cur_sw, cur_ti) = pal.resolved_mascot_anims();
                            ui.horizontal_wrapped(|ui| {
                                if wave_filter_chip(ui, "Прыжок", cur_j > 0.01) {
                                    pal.materialize_mascot_anims();
                                    pal.mascot_anim_jump = if cur_j > 0.01 { 0.0 } else { 1.0 };
                                    edited = true;
                                }
                                if wave_filter_chip(ui, "Дыхание", cur_p > 0.01) {
                                    pal.materialize_mascot_anims();
                                    pal.mascot_anim_pulse = if cur_p > 0.01 { 0.0 } else { 1.0 };
                                    edited = true;
                                }
                                if wave_filter_chip(ui, "Парение", cur_fl > 0.01) {
                                    pal.materialize_mascot_anims();
                                    pal.mascot_anim_float = if cur_fl > 0.01 { 0.0 } else { 1.0 };
                                    edited = true;
                                }
                                if wave_filter_chip(ui, "Покачивание", cur_sw > 0.01) {
                                    pal.materialize_mascot_anims();
                                    pal.mascot_anim_sway = if cur_sw > 0.01 { 0.0 } else { 1.0 };
                                    edited = true;
                                }
                                if wave_filter_chip(ui, "Наклон", cur_ti > 0.01) {
                                    pal.materialize_mascot_anims();
                                    pal.mascot_anim_tilt = if cur_ti > 0.01 { 0.0 } else { 1.0 };
                                    edited = true;
                                }
                            });

                            let (aj, ap, afl, asw, ati) = pal.resolved_mascot_anims();
                            if aj + ap + afl + asw + ati > 0.01 {
                                ui.add_space(6.0);
                            }
                            if aj > 0.01 {
                                pal.materialize_mascot_anims();
                                let s = format!("{:.1}x", pal.mascot_anim_jump);
                                edited |= Self::studio_slider_row(ui, "Прыжок", &mut pal.mascot_anim_jump, 0.1..=2.4, &s);
                            }
                            if ap > 0.01 {
                                pal.materialize_mascot_anims();
                                let s = format!("{:.1}x", pal.mascot_anim_pulse);
                                edited |= Self::studio_slider_row(ui, "Дыхание", &mut pal.mascot_anim_pulse, 0.1..=2.4, &s);
                            }
                            if afl > 0.01 {
                                pal.materialize_mascot_anims();
                                let s = format!("{:.1}x", pal.mascot_anim_float);
                                edited |= Self::studio_slider_row(ui, "Парение", &mut pal.mascot_anim_float, 0.1..=2.4, &s);
                            }
                            if asw > 0.01 {
                                pal.materialize_mascot_anims();
                                let s = format!("{:.1}x", pal.mascot_anim_sway);
                                edited |= Self::studio_slider_row(ui, "Покачивание", &mut pal.mascot_anim_sway, 0.1..=2.4, &s);
                            }
                            if ati > 0.01 {
                                pal.materialize_mascot_anims();
                                let s = format!("{:.1}x", pal.mascot_anim_tilt);
                                edited |= Self::studio_slider_row(ui, "Наклон", &mut pal.mascot_anim_tilt, 0.1..=2.4, &s);
                            }
                            if afl > 0.01 || asw > 0.01 || ati > 0.01 {
                                let s = format!("{:.1}x", pal.mascot_anim_speed);
                                edited |= Self::studio_slider_row(ui, "Скорость волн", &mut pal.mascot_anim_speed, 0.35..=2.4, &s);
                            }
                        });
                    }
                }

                // ==============================================================
                // ВКЛАДКА 2: МАСКОТ (Живой аудио-бот Ости + спрайт-паки / Shimeji)
                // ==============================================================
                2 => {
                    Self::studio_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            section_header(ui, "Живой маскот");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(self.mascot_engine.active_pack_kind().badge())
                                        .size(10.2)
                                        .color(c_text_gray()),
                                );
                            });
                        });
                        ui.add_space(6.0);
                        if settings_toggle_row(ui, "Включить маскота", &mut self.config.mascot.enabled) {
                            self.mark_config_dirty();
                        }
                        if self.config.mascot.enabled {
                            if settings_toggle_row(
                                ui,
                                "На рабочем столе",
                                &mut self.config.mascot.desktop_mode,
                            ) {
                                self.mark_config_dirty();
                                if self.config.mascot.desktop_mode {
                                    self.set_status("Ости на рабочем столе — наведите для мини-плеера", Some(4));
                                }
                            }
                            if self.config.mascot.desktop_mode {
                                if settings_toggle_row(
                                    ui,
                                    "Мини-плеер при наведении",
                                    &mut self.config.mascot.desktop_mini_player,
                                ) {
                                    self.mark_config_dirty();
                                }
                            }
                            if settings_toggle_row(
                                ui,
                                "Показывать внутри окна Ostinato",
                                &mut self.config.mascot.show_in_app,
                            ) {
                                self.mark_config_dirty();
                            }
                            ui.add_space(6.0);
                            if full_width_btn(ui, "Открыть чат с ИИ-маскотом...", 27.0, true) {
                                self.ai_chat_open = true;
                            }
                        }
                    });

                    if self.config.mascot.enabled {
                        ui.add_space(8.0);
                        Self::studio_card(ui, |ui| {
                            section_header(ui, "Размер и поведение");
                            ui.add_space(6.0);
                            let sc_s = format!("{:.2}x", self.config.mascot.scale);
                            if Self::studio_slider_row(ui, "Размер", &mut self.config.mascot.scale, 0.55..=1.70, &sc_s) {
                                self.mark_config_dirty();
                            }
                            let al_s = format!("{}%", (self.config.mascot.alpha * 100.0).round() as u32);
                            if Self::studio_slider_row(ui, "Видимость", &mut self.config.mascot.alpha, 0.35..=1.0, &al_s) {
                                self.mark_config_dirty();
                            }
                            ui.add_space(7.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                                if wave_filter_chip(ui, "В такт биту", self.config.mascot.beat_reactive) {
                                    self.config.mascot.beat_reactive = !self.config.mascot.beat_reactive;
                                    self.mark_config_dirty();
                                }
                                if wave_filter_chip(ui, "Ходьба", self.config.mascot.walking_enabled) {
                                    self.config.mascot.walking_enabled = !self.config.mascot.walking_enabled;
                                    self.mark_config_dirty();
                                }
                                if wave_filter_chip(ui, "Реплики", self.config.mascot.speech_bubbles) {
                                    self.config.mascot.speech_bubbles = !self.config.mascot.speech_bubbles;
                                    self.mark_config_dirty();
                                }
                                if wave_filter_chip(ui, "Бросок и отскок", self.config.mascot.throw_physics) {
                                    self.config.mascot.throw_physics = !self.config.mascot.throw_physics;
                                    self.mark_config_dirty();
                                }
                                if self.config.mascot.desktop_mode {
                                    if wave_filter_chip(ui, "Окна и стены", self.config.mascot.window_perching) {
                                        self.config.mascot.window_perching = !self.config.mascot.window_perching;
                                        self.mark_config_dirty();
                                    }
                                    if wave_filter_chip(ui, "Все мониторы", self.config.mascot.multi_monitor) {
                                        self.config.mascot.multi_monitor = !self.config.mascot.multi_monitor;
                                        self.mark_config_dirty();
                                    }
                                }
                            });

                            if self.config.mascot.pack_id == crate::mascot::BUILTIN_PROTO_ID {
                                let total_plays = self.listening_stats.events.len();
                                let (rank_name, next_goal) = crate::mascot::MascotAccessory::rank_title(total_plays);
                                ui.add_space(9.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Аксессуар Ости")
                                            .size(11.0)
                                            .color(c_text_muted()),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let rank_txt = if let Some(goal) = next_goal {
                                            format!("{} · {}/{}", rank_name, total_plays, goal)
                                        } else {
                                            format!("{} · {} ♪", rank_name, total_plays)
                                        };
                                        ui.label(RichText::new(rank_txt).size(10.0).color(c_text_gray()));
                                    });
                                });
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                                    for code in 0u8..=6u8 {
                                        let req = crate::mascot::MascotAccessory::unlock_plays(code);
                                        let unlocked = code <= 1 || total_plays >= req;
                                        let lbl = if unlocked {
                                            crate::mascot::MascotAccessory::label_ru(code).to_string()
                                        } else {
                                            format!("{} ({}♪)", crate::mascot::MascotAccessory::label_ru(code), req)
                                        };
                                        if wave_filter_chip(ui, &lbl, self.config.mascot.accessory == code) {
                                            if unlocked {
                                                self.config.mascot.accessory = code;
                                                self.mark_config_dirty();
                                            } else {
                                                self.set_status(
                                                    format!("Откроется после {} прослушиваний · сейчас {}", req, total_plays),
                                                    Some(3),
                                                );
                                            }
                                        }
                                    }
                                });
                            }

                        });

                        ui.add_space(8.0);
                        Self::studio_card(ui, |ui| {
                            ui.horizontal(|ui| {
                                section_header(ui, "Модель / Спрайт-пак");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if small_text_btn(ui, "Обновить") {
                                        self.mascot_engine.refresh_packs();
                                    }
                                    if small_text_btn(ui, "Папка") {
                                        crate::mascot::ensure_mascots_readme();
                                        let _ = open::that(crate::mascot::mascots_dir());
                                    }
                                });
                            });
                            ui.add_space(6.0);
                            let packs_snapshot = self.mascot_engine.available_packs.clone();
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                                for pk in &packs_snapshot {
                                    let is_sel = self.config.mascot.pack_id == pk.id;
                                    let lbl = if pk.frame_count > 0 {
                                        format!("{} ({})", truncate_ellipsis(&pk.name, 16), pk.frame_count)
                                    } else {
                                        pk.name.clone()
                                    };
                                    if wave_filter_chip(ui, &lbl, is_sel) {
                                        self.config.mascot.pack_id = pk.id.clone();
                                        self.mark_config_dirty();
                                    }
                                }
                            });
                            let is_custom_pack = self.config.mascot.pack_id != crate::mascot::BUILTIN_PROTO_ID;
                            if is_custom_pack {
                                ui.add_space(7.0);
                                if full_width_btn(ui, "Редактор кадров...", 28.0, true) {
                                    let pid = self.config.mascot.pack_id.clone();
                                    if let Err(e) = self.mascot_editor.open_pack(ctx, &pid) {
                                        self.set_status(e, Some(4));
                                    }
                                }
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if small_text_btn(ui, "Удалить выбранный пак") {
                                            let pid = self.config.mascot.pack_id.clone();
                                            match crate::mascot::delete_mascot_pack(&pid) {
                                                Ok(()) => {
                                                    self.config.mascot.pack_id = crate::mascot::BUILTIN_PROTO_ID.into();
                                                    self.mascot_engine.refresh_packs();
                                                    self.mascot_engine.force_reload_pack();
                                                    self.mark_config_dirty();
                                                    self.set_status(format!("Пак «{}» удалён", pid), Some(3));
                                                }
                                                Err(e) => self.set_status(e, Some(4)),
                                            }
                                        }
                                    });
                                });
                            }
                            ui.add_space(7.0);
                            ui.columns(2, |cols| {
                                if full_width_btn(&mut cols[0], "+ Архив", 26.0, !is_custom_pack) {
                                    self.spawn_file_dialog(
                                        ctx,
                                        FileDialogKind::MascotZip,
                                        "Выбрать архив маскота",
                                        Some("Mascot / Shimeji ZIP"),
                                        &["zip"],
                                        0,
                                        None,
                                    );
                                }
                                if full_width_btn(&mut cols[1], "+ Папка кадров", 26.0, false) {
                                    self.spawn_file_dialog(
                                        ctx,
                                        FileDialogKind::MascotFolder,
                                        "Выбрать папку с кадрами маскота",
                                        None,
                                        &[],
                                        1,
                                        None,
                                    );
                                }
                            });

                            // --- Привязка маскота к активному скину (экспорт в .oskin + автосмена) ---
                            ui.add_space(9.0);
                            let cur_skin_dir = active_skin_folder(&self.config.active_theme);
                            let bound_opt = self.cached_skin_mascot_binding();
                            let cur_pack_name = packs_snapshot
                                .iter()
                                .find(|p| p.id == self.config.mascot.pack_id)
                                .map(|p| p.name.clone())
                                .unwrap_or_else(|| self.config.mascot.pack_id.clone());

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Привязка к скину")
                                        .size(11.0)
                                        .color(c_text_muted()),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let st_lbl = match &bound_opt {
                                        Some(b) if b.pack_id == self.config.mascot.pack_id => "Привязан · в .oskin ✓".to_string(),
                                        Some(b) => format!("В скине: {}", truncate_ellipsis(&b.pack_name, 14)),
                                        None => "Свободный".to_string(),
                                    };
                                    let st_col = match &bound_opt {
                                        Some(b) if b.pack_id == self.config.mascot.pack_id => c_neon(),
                                        _ => c_text_gray(),
                                    };
                                    ui.label(RichText::new(st_lbl).size(9.8).color(st_col));
                                });
                            });
                            ui.add_space(4.0);

                            match &bound_opt {
                                None => {
                                    if full_width_btn(ui, "Привязать маскота к скину", 26.0, false) {
                                        let dir = self.ensure_editable_skin_dir();
                                        let pid = self.config.mascot.pack_id.clone();
                                        let acc = self.config.mascot.accessory;
                                        match crate::mascot::bind_mascot_to_skin(&dir, &pid, &cur_pack_name, acc) {
                                            Ok(()) => {
                                                self.invalidate_skin_mascot_cache();
                                                self.set_status(
                                                    format!("«{}» привязан к скину", cur_pack_name),
                                                    Some(4),
                                                );
                                            }
                                            Err(e) => self.set_status(e, Some(5)),
                                        }
                                    }
                                }
                                Some(b) if b.pack_id == self.config.mascot.pack_id => {
                                    if full_width_btn(ui, "Отвязать маскота от скина", 26.0, false) {
                                        crate::mascot::unbind_mascot_from_skin(&cur_skin_dir);
                                        self.invalidate_skin_mascot_cache();
                                        self.set_status(
                                            "Маскот отвязан — останется при переключении скинов",
                                            Some(4),
                                        );
                                    }
                                }
                                Some(_) => {
                                    ui.columns(2, |cols| {
                                        if full_width_btn(&mut cols[0], "Привязать текущего", 26.0, true) {
                                            let dir = self.ensure_editable_skin_dir();
                                            let pid = self.config.mascot.pack_id.clone();
                                            let acc = self.config.mascot.accessory;
                                            match crate::mascot::bind_mascot_to_skin(&dir, &pid, &cur_pack_name, acc) {
                                                Ok(()) => {
                                                    self.invalidate_skin_mascot_cache();
                                                    self.set_status(
                                                        format!("Привязка скина обновлена: «{}»", cur_pack_name),
                                                        Some(4),
                                                    );
                                                }
                                                Err(e) => self.set_status(e, Some(5)),
                                            }
                                        }
                                        if full_width_btn(&mut cols[1], "Отвязать", 26.0, false) {
                                            crate::mascot::unbind_mascot_from_skin(&cur_skin_dir);
                                        self.invalidate_skin_mascot_cache();
                                            self.set_status(
                                                "Маскот отвязан — останется при переключении скинов",
                                                Some(4),
                                            );
                                        }
                                    });
                                }
                            }

                        });
                    }
                }

                // ==============================================================
                // ВКЛАДКА 3: РИТМ И СТИЛЬ (Свет, бит, спектр, шрифт, иконки)
                // ==============================================================
                _ => {
                    Self::studio_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            section_header(ui, "Свет за обложкой");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if wave_filter_chip(ui, if pal.stage_glow_enabled { "Вкл" } else { "Выкл" }, pal.stage_glow_enabled) {
                                    pal.stage_glow_enabled = !pal.stage_glow_enabled;
                                    edited = true;
                                }
                            });
                        });
                        if pal.stage_glow_enabled {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for (st, lbl) in [
                                    (3u8, "Туманность"),
                                    (7, "Туманность v2"),
                                    (4, "Пятно"),
                                    (5, "Сингулярность"),
                                    (6, "Чёрная дыра"),
                                    (0, "Мягкий Glow"),
                                    (2, "Орбита"),
                                ] {
                                    let is_cur = pal.stage_glow_style == st || (st == 3 && pal.stage_glow_style == 1);
                                    if wave_filter_chip(ui, lbl, is_cur) {
                                        pal.stage_glow_style = st;
                                        edited = true;
                                    }
                                }
                            });
                            if pal.stage_glow_style == 6 {
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if wave_filter_chip(ui, "Тема / Хамелеон", !pal.bh_physics_color) {
                                        pal.bh_physics_color = false;
                                        edited = true;
                                    }
                                    if wave_filter_chip(ui, "Гаргантюа", pal.bh_physics_color) {
                                        pal.bh_physics_color = true;
                                        edited = true;
                                    }
                                });
                                ui.add_space(4.0);
                                let ln_s = format!("{}%", (pal.bh_lensing * 100.0).round() as u32);
                                edited |= Self::studio_slider_row(ui, "Грав. линза", &mut pal.bh_lensing, 0.0..=1.5, &ln_s);
                            }
                            ui.add_space(6.0);
                            let sc_s = format!("{}%", (pal.stage_glow_scale * 100.0).round() as u32);
                            edited |= Self::studio_slider_row(ui, "Размер света", &mut pal.stage_glow_scale, 0.55..=1.80, &sc_s);
                            let gl_s = format!("{}%", (pal.glow_strength * 100.0).round() as u32);
                            edited |= Self::studio_slider_row(ui, "Яркость", &mut pal.glow_strength, 0.0..=1.8, &gl_s);
                        }
                    });

                    ui.add_space(8.0);
                    Self::studio_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            section_header(ui, "Реакция на бит");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if wave_filter_chip(ui, if self.config.beat_reactive { "Вкл" } else { "Выкл" }, self.config.beat_reactive) {
                                    self.config.beat_reactive = !self.config.beat_reactive;
                                    self.mark_config_dirty();
                                }
                            });
                        });
                        if self.config.beat_reactive {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for (m, lbl) in [(0u8, "Пульсация"), (1, "Кольца ритма"), (2, "Свет сцены")] {
                                    if wave_filter_chip(ui, lbl, pal.beat_mode == m) {
                                        pal.beat_mode = m;
                                        edited = true;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            let br_s = format!("{}%", (pal.beat_reactivity * 100.0).round() as u32);
                            edited |= Self::studio_slider_row(ui, "Отклик баса", &mut pal.beat_reactivity, 0.0..=2.0, &br_s);
                            ui.add_space(6.0);
                            if settings_toggle_row(ui, "Пульсация кнопки Play", &mut self.config.play_btn_pulse) {
                                self.mark_config_dirty();
                            }
                        }

                        ui.add_space(8.0);
                        subtle_divider(ui);
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            section_header(ui, "Аудиоспектр");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if wave_filter_chip(ui, if pal.fft_enabled { "Вкл" } else { "Выкл" }, pal.fft_enabled) {
                                    pal.fft_enabled = !pal.fft_enabled;
                                    edited = true;
                                }
                            });
                        });
                        if pal.fft_enabled {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for (st, lbl) in [(0u8, "Снизу"), (1, "Вокруг"), (2, "Волна")] {
                                    if wave_filter_chip(ui, lbl, pal.fft_style == st) {
                                        pal.fft_style = st;
                                        edited = true;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            let ff_s = format!("{}%", (pal.fft_strength * 100.0).round() as u32);
                            edited |= Self::studio_slider_row(ui, "Высота", &mut pal.fft_strength, 0.30..=2.0, &ff_s);
                        }
                    });

                    ui.add_space(8.0);
                    Self::studio_card(ui, |ui| {
                        let has_font = self.skin_assets.font_path.is_some();
                        ui.horizontal(|ui| {
                            section_header(ui, "Шрифт и иконки");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if has_font && small_text_btn(ui, "Сброс шрифта") {
                                    let dir = active_skin_folder(&self.config.active_theme);
                                    let _ = std::fs::remove_file(dir.join("font.ttf"));
                                    let _ = std::fs::remove_file(dir.join("font.otf"));
                                    self.reload_current_skin_assets(ctx);
                                }
                            });
                        });
                        ui.add_space(6.0);
                        let f_lbl = if has_font { "Сменить шрифт" } else { "Выбрать шрифт" };
                        if full_width_btn(ui, f_lbl, 27.0, false) {
                            self.spawn_file_dialog(
                                ctx,
                                FileDialogKind::SkinFont,
                                "Выбрать шрифт",
                                Some("Font"),
                                &["ttf", "otf"],
                                0,
                                None,
                            );
                        }

                        ui.add_space(6.0);
                        let ic_cnt = self.skin_assets.icons.len();
                        let ic_lbl = format!("Свои иконки кнопок · {}/8", ic_cnt);
                        if Self::studio_spoiler_row(ui, ctx, "sk_ic", &ic_lbl, self.show_skin_icons) {
                            self.show_skin_icons = !self.show_skin_icons;
                        }

                        if self.show_skin_icons {
                            ui.add_space(5.0);
                            ui.horizontal_wrapped(|ui| {
                                for &(key, ru) in &[
                                    ("play", "Play"), ("pause", "Pause"), ("prev", "Prev"), ("next", "Next"),
                                    ("like", "Like"), ("shuffle", "Shuf"), ("repeat", "Rep"), ("lyrics", "Lrc"),
                                ] {
                                    let has = self.skin_assets.icons.contains_key(key);
                                    if wave_filter_chip(ui, ru, has) {
                                        self.spawn_file_dialog(
                                            ctx,
                                            FileDialogKind::SkinIcon { key },
                                            "Выбрать иконку кнопки",
                                            Some("Icon (PNG/GIF)"),
                                            &["png", "gif"],
                                            0,
                                            None,
                                        );
                                    }
                                }
                            });
                            if ic_cnt > 0 {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if small_text_btn(ui, "Сбросить иконки") {
                                            let dir = active_skin_folder(&self.config.active_theme);
                                            for &k in SKIN_ICON_KEYS {
                                                let _ = std::fs::remove_file(dir.join(format!("{}.png", k)));
                                                let _ = std::fs::remove_file(dir.join(format!("{}.gif", k)));
                                            }
                                            self.reload_current_skin_assets(ctx);
                                        }
                                    });
                                });
                            }
                        }
                    });
                }
            }
            ui.add_space(8.0);
        });
        paint_scroll_fades(ui.painter(), sc.inner_rect, active_palette().bg_panel, 12.0);

        if edited {
            self.base_palette = pal;
            self.config.custom_palette = pal;
            if !self.config.chameleon_mode {
                self.snap_chameleon_to_base();
            }
            self.apply_effective_palette(ctx, true);
            if self.config.active_theme.starts_with("Skin: ") {
                self.skin_dirty_at = Some(Instant::now());
            } else {
                self.config.active_theme = "Custom".into();
            }
            self.mark_config_dirty();
        }
    }

    fn settings_tab_bar(ui: &mut egui::Ui, ctx: &egui::Context, active: &mut u8) {
        let pal = active_palette();
        let avail_w = ui.available_width().max(180.0);
        let (bar_r, _) = ui.allocate_exact_size(Vec2::new(avail_w, 30.0), Sense::hover());
        ui.painter().rect(
            bar_r,
            Rounding::same(9.0),
            ThemePalette::ca(pal.bg_void, 210),
            hairline_stroke(14),
        );

        let inner = bar_r.shrink(3.0);
        let labels = ["Общие", "ИИ", "Голос", "Сеть"];
        let seg_w = inner.width() / labels.len() as f32;
        let act_clamped = (*active as usize).min(labels.len() - 1);
        let target_x = seg_w * act_clamped as f32;
        let pill_x_id = ui.id().with("set_tab_pill_x");
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let prev_x = ctx.data(|d| d.get_temp::<f32>(pill_x_id)).unwrap_or(target_x);
        let dx = target_x - prev_x;
        let anim_x = if dx.abs() > 0.25 {
            ctx.request_repaint();
            prev_x + dx * (1.0 - (-dt * 20.0).exp())
        } else {
            target_x
        };
        ctx.data_mut(|d| d.insert_temp(pill_x_id, anim_x));

        let pill_r = egui::Rect::from_min_size(
            egui::pos2(inner.left() + anim_x, inner.top()),
            Vec2::new(seg_w, inner.height()),
        );
        ui.painter().rect_filled(pill_r, Rounding::same(6.5), ThemePalette::ca(pal.accent_neon, 50));
        ui.painter().rect_stroke(
            pill_r,
            Rounding::same(6.5),
            Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, 155)),
        );

        for (idx, lbl) in labels.iter().enumerate() {
            let i_u8 = idx as u8;
            let seg_r = egui::Rect::from_min_size(
                egui::pos2(inner.left() + seg_w * idx as f32, inner.top()),
                Vec2::new(seg_w, inner.height()),
            );
            let resp = ui.interact(seg_r, ui.id().with(("set_tab", idx)), Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let (hov_t, press_t, _) = animate_btn_feel(ctx, &resp, true);
            let is_sel = *active == i_u8;
            let sel_t = smoothstep(ctx.animate_bool_with_time(resp.id.with("sel"), is_sel, 0.14));
            let dr = seg_r.shrink(press_t * 1.0);
            if !is_sel && hov_t > 0.02 {
                ui.painter().rect_filled(dr, Rounding::same(6.5), Color32::from_white_alpha((hov_t * 16.0) as u8));
            }
            let fg = lerp_color(lerp_color(c_text_muted(), Color32::WHITE, hov_t), Color32::WHITE, sel_t);
            ui.painter().text(
                dr.center(),
                egui::Align2::CENTER_CENTER,
                *lbl,
                if is_sel { font_bold(10.8) } else { FontId::proportional(10.8) },
                fg,
            );
            if resp.clicked() {
                *active = i_u8;
            }
        }
    }

    pub(super) fn render_sub_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Настройки").font(font_bold(15.0)).color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).size(11.0).color(c_text_gray()));
            });
        });
        ui.add_space(7.0);
        Self::settings_tab_bar(ui, ctx, &mut self.settings_tab);
        ui.add_space(8.0);

        let sc_id = match self.settings_tab {
            1 => "settings_ai_sc",
            2 => "settings_voice_sc",
            3 => "settings_net_sc",
            _ => "settings_gen_sc",
        };
        let set_sc = egui::ScrollArea::vertical().id_salt(sc_id).show(ui, |ui| {
            match self.settings_tab {
                1 => self.render_settings_ai(ui, ctx),
                2 => self.render_settings_voice(ui, ctx),
                3 => self.render_settings_network(ui, ctx),
                _ => self.render_settings_general(ui, ctx),
            }
            ui.add_space(10.0);
        });
        paint_scroll_fades(ui.painter(), set_sc.inner_rect, active_palette().bg_panel, 12.0);
    }

    // =========================================================================
    // ВКЛАДКА 0: ОБЩИЕ
    // =========================================================================
    fn render_settings_general(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section_header(ui, "Основной сервис");
        ui.add_space(5.0);
        let mut pick_primary: Option<TrackProvider> = None;
        let pal_set = active_palette();
        egui::Frame::none()
            .fill(ThemePalette::ca(pal_set.bg_card, 205))
            .stroke(hairline_stroke(14))
            .rounding(Rounding::same(12.0))
            .inner_margin(egui::Margin::same(6.0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (prov, lbl, sub) in [
                    (
                        TrackProvider::Yandex,
                        "Яндекс Музыка",
                        if self.ym_uid.is_some() { "Подключено" } else if !self.config.token.trim().is_empty() { "Токен сохранён" } else { "Нужен вход" },
                    ),
                    (
                        TrackProvider::YouTubeMusic,
                        "YouTube Music",
                        if self.ytm_connected || !self.config.ytm_cookie.trim().is_empty() { "Подключено" } else { "Гостевой" },
                    ),
                    (
                        TrackProvider::SoundCloud,
                        "SoundCloud",
                        if self.sc_connected || !self.config.sc_oauth_token.trim().is_empty() { "Подключено" } else { "Гостевой" },
                    ),
                ] {
                    let is_sel = self.config.primary_provider == prov;
                    let rgb = prov.badge_rgb();
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let (h, pr, _) = animate_btn_feel(ctx, &resp, true);
                    let sel_t = smoothstep(ctx.animate_bool_with_time(resp.id.with("prim_sel"), is_sel, 0.16));
                    let dr = r.shrink(pr * 1.0);
                    let bg = lerp_color(
                        Color32::from_white_alpha((h * 14.0) as u8),
                        ThemePalette::ca(rgb, (34.0 + h * 16.0) as u8),
                        sel_t,
                    );
                    if bg.a() > 0 {
                        ui.painter().rect_filled(dr, Rounding::same(9.0), bg);
                    }
                    if sel_t > 0.04 {
                        ui.painter().rect_stroke(
                            dr,
                            Rounding::same(9.0),
                            Stroke::new(1.0_f32, ThemePalette::ca(rgb, (145.0 * sel_t) as u8)),
                        );
                    }
                    ui.painter().circle_filled(egui::pos2(dr.left() + 14.0, dr.center().y), 4.0, ThemePalette::c(rgb));
                    ui.painter().text(
                        egui::pos2(dr.left() + 26.0, dr.center().y),
                        egui::Align2::LEFT_CENTER,
                        lbl,
                        if is_sel { font_bold(12.2) } else { FontId::proportional(12.2) },
                        if is_sel { Color32::WHITE } else { lerp_color(c_text_pri(), Color32::WHITE, h) },
                    );
                    ui.painter().text(
                        egui::pos2(dr.right() - 10.0, dr.center().y),
                        egui::Align2::RIGHT_CENTER,
                        sub,
                        FontId::proportional(10.2),
                        if is_sel { ThemePalette::c(rgb) } else { c_text_gray() },
                    );
                    if resp.clicked() && !is_sel {
                        pick_primary = Some(prov);
                    }
                }
            });
        if let Some(p) = pick_primary {
            self.set_primary_provider(p, ctx);
        }

        ui.add_space(8.0);
        Self::studio_card(ui, |ui| {
            if settings_toggle_row(ui, "Кроссфейд", &mut self.config.crossfade) {
                self.mark_config_dirty();
            }
            let mut auto_val = self.autostart_cached;
            if settings_toggle_row(ui, "Автозапуск в трей", &mut auto_val) {
                if crate::win_sys::set_autostart_enabled(auto_val) {
                    self.autostart_cached = auto_val;
                    self.set_status(
                        if auto_val { "Автозапуск включён" } else { "Автозапуск выключен" },
                        Some(3),
                    );
                } else {
                    self.set_status("Не удалось обновить автозапуск", Some(4));
                }
            }
            if settings_toggle_row(ui, "Звук запуска", &mut self.config.startup_sound_enabled) {
                self.mark_config_dirty();
            }
            if self.config.startup_sound_enabled {
                let custom_name = self.cached_startup_sound_name();
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    let lbl = custom_name
                        .as_deref()
                        .map(|n| truncate_ellipsis(n, 16))
                        .unwrap_or_else(|| "Не выбран".to_string());
                    ui.label(RichText::new(lbl).size(10.0).color(c_text_gray()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if custom_name.is_some() && small_text_btn(ui, "×") {
                            if let Some(old_p) = self.config.startup_sound_path.take() {
                                let _ = std::fs::remove_file(old_p);
                            }
                            self.config.startup_sound_enabled = false;
                            self.startup_sound_name_cache = None;
                            self.mark_config_dirty();
                        }
                        if small_text_btn(ui, if custom_name.is_some() { "Файл" } else { "Выбрать" }) {
                            self.spawn_file_dialog(
                                ctx,
                                FileDialogKind::StartupSound,
                                "Выбрать звук запуска",
                                Some("Audio"),
                                &["wav", "mp3", "ogg", "flac", "m4a"],
                                0,
                                None,
                            );
                        }
                        if custom_name.is_some() && small_text_btn(ui, "Тест") {
                            self.play_startup_sound_now();
                        }
                    });
                });
                ui.add_space(3.0);
            }
            if settings_toggle_row(ui, "Уведомления в сне", &mut self.config.sleep_toast) {
                self.mark_config_dirty();
            }
            if self.config.sleep_toast {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_text_btn(ui, "Тест уведомления") {
                            let demo = self.current_track.clone().unwrap_or_else(|| TrackItem {
                                id: "demo".into(),
                                provider: TrackProvider::Yandex,
                                title: "Ostinato".into(),
                                artist: "Пример уведомления".into(),
                                ..Default::default()
                            });
                            self.maybe_show_sleep_toast(&demo, true);
                        }
                    });
                });
            }
            ui.add_space(4.0);
            subtle_divider(ui);
            ui.add_space(5.0);
            self.render_gif_quality_control(ui, true);
            ui.add_space(3.0);
            let mut cham_val = self.config.chameleon_mode;
            if settings_toggle_row(ui, "Хамелеон", &mut cham_val) {
                self.set_chameleon_mode(cham_val, ctx);
            }
            if self.config.chameleon_mode {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    if wave_filter_chip(ui, "Только фон", self.config.chameleon_scope == 1) {
                        self.set_chameleon_scope(1, ctx);
                    }
                    if wave_filter_chip(ui, "Весь интерфейс", self.config.chameleon_scope == 0) {
                        self.set_chameleon_scope(0, ctx);
                    }
                });
            }
        });

        ui.add_space(8.0);
        Self::studio_card(ui, |ui| {
            let out_title = match self.config.output_device.as_deref() {
                None => "Вывод: По умолчанию".to_string(),
                Some(name) => format!("Вывод: {}", truncate_ellipsis(name, 22)),
            };
            if Self::studio_spoiler_row(ui, ctx, "set_out_dev_sp", &out_title, self.settings_show_audio_dev) {
                self.settings_show_audio_dev = !self.settings_show_audio_dev;
                if self.settings_show_audio_dev {
                    self.audio_devices = list_audio_output_devices();
                }
            }
            if self.settings_show_audio_dev {
                ui.add_space(4.0);
                let mut chosen_dev: Option<Option<String>> = None;
                egui::ScrollArea::vertical().id_salt("audio_dev_sc").max_height(84.0).show(ui, |ui| {
                    if list_item_row(ui, "По умолчанию", self.config.output_device.is_none()) {
                        chosen_dev = Some(None);
                    }
                    for dev in &self.audio_devices {
                        let sel = self.config.output_device.as_deref() == Some(dev.as_str());
                        if list_item_row(ui, dev, sel) {
                            chosen_dev = Some(Some(dev.clone()));
                        }
                    }
                });
                if let Some(new_dev) = chosen_dev {
                    self.config.output_device = new_dev.clone();
                    self.mark_config_dirty();
                    let _ = self.audio_tx.send(AudioCmd::SetOutputDevice(new_dev));
                    self.set_status("Устройство вывода обновлено", Some(3));
                }
            }

            ui.add_space(6.0);
            subtle_divider(ui);
            ui.add_space(6.0);

            if self.cache_stats_cache.2.elapsed() >= Duration::from_secs(4) {
                let (cnt, bytes) = audio_cache_stats();
                self.cache_stats_cache = (cnt, bytes, Instant::now());
            }
            let (c_cnt, c_bytes, _) = self.cache_stats_cache;
            let mb = c_bytes as f64 / (1024.0 * 1024.0);
            ui.horizontal(|ui| {
                section_header(ui, "Кэш аудио");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if c_cnt > 0 && small_text_btn(ui, "Очистить") {
                        let (rm_cnt, freed) = clear_audio_cache();
                        self.cache_stats_cache = (0, 0, Instant::now());
                        self.set_status(format!("Очищено: {} тр. · {:.1} МБ", rm_cnt, freed as f64 / (1024.0 * 1024.0)), Some(4));
                    }
                    ui.label(RichText::new(format!("{} тр. · {:.1} МБ", c_cnt, mb)).size(10.2).color(c_text_gray()));
                });
            });
        });


        ui.add_space(8.0);
        Self::studio_card(ui, |ui| {
            let p_cnt = self.anticensor.player_count();
            let c_cnt = self.anticensor.community_count();
            ui.horizontal(|ui| {
                section_header(ui, "Anti-Censor");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Моя: {} · Общая: {}", p_cnt, c_cnt))
                            .size(10.2)
                            .color(c_text_gray()),
                    );
                });
            });
            ui.add_space(4.0);
            if settings_toggle_row(ui, "Подменять зацензуренные треки", &mut self.config.anticensor_enabled) {
                self.mark_config_dirty();
                if self.config.anticensor_enabled && !self.anticensor_syncing {
                    self.trigger_anticensor_community_sync(ctx.clone(), false);
                }
            }
            if self.config.anticensor_enabled {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if wave_filter_chip(ui, "SoundCloud → YTM", self.config.anticensor_source_order == 0) {
                        if self.config.anticensor_source_order != 0 {
                            self.config.anticensor_source_order = 0;
                            crate::anticensor::clear_resolved_cache();
                            self.mark_config_dirty();
                        }
                    }
                    if wave_filter_chip(ui, "YTM → SoundCloud", self.config.anticensor_source_order == 1) {
                        if self.config.anticensor_source_order != 1 {
                            self.config.anticensor_source_order = 1;
                            crate::anticensor::clear_resolved_cache();
                            self.mark_config_dirty();
                        }
                    }
                });
            }
            ui.add_space(4.0);
            let mut share_remind = !self.config.anticensor_share_prompt_never;
            if settings_toggle_row(ui, "Напоминать отправить БД", &mut share_remind) {
                self.config.anticensor_share_prompt_never = !share_remind;
                self.config_dirty_at = None;
                self.config.save();
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                if small_text_btn(ui, "Файл БД") {
                    crate::anticensor::reveal_player_db_in_explorer();
                }
                let sync_lbl = if self.anticensor_syncing { "Обновление..." } else { "Обновить БД" };
                if small_text_btn(ui, sync_lbl) && !self.anticensor_syncing {
                    self.trigger_anticensor_community_sync(ctx.clone(), false);
                }
                if small_text_btn(ui, "Скинуть @anymawsad") {
                    let _ = open::that(crate::anticensor::SHARE_TG_URL);
                }
            });
            if let Some((ref ac_tid, ref ac_src)) = self.anticensor_active_source {
                if self.current_track.as_ref().map(|t| &t.id == ac_tid).unwrap_or(false) {
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(format!("Сейчас играет оригинал через {}", ac_src))
                            .size(10.0)
                            .color(c_neon()),
                    );
                }
            }
            if !self.anticensor_sync_status.is_empty() {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(&self.anticensor_sync_status)
                        .size(10.0)
                        .color(c_text_muted()),
                );
            }
        });

        ui.add_space(8.0);
        Self::studio_card(ui, |ui| {
            let bound_cnt = [
                &self.config.keybinds.play_pause,
                &self.config.keybinds.next_track,
                &self.config.keybinds.prev_track,
                &self.config.keybinds.vol_up,
                &self.config.keybinds.vol_down,
                &self.config.keybinds.like_track,
                &self.config.keybinds.shake_wave,
                &self.config.keybinds.sleep_mode,
                &self.config.keybinds.toggle_shuffle,
                &self.config.keybinds.cycle_repeat,
                &self.config.keybinds.voice_ptt,
            ]
            .iter()
            .filter(|s| !s.trim().is_empty())
            .count();
            ui.horizontal(|ui| {
                section_header(ui, "Горячие клавиши");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{}/11", bound_cnt)).size(10.2).color(c_text_gray()));
                });
            });
            ui.add_space(5.0);
            if full_width_btn(ui, "Настроить клавиши", 27.0, false) {
                self.keybinds_modal_open = true;
                self.rebinding_action = None;
            }


            ui.add_space(7.0);
            subtle_divider(ui);
            ui.add_space(7.0);

            ui.horizontal(|ui| {
                section_header(ui, "Обновления");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(upd) = self.update_available.clone() {
                        let lbl = if self.update_installing {
                            "Установка...".to_string()
                        } else {
                            format!("Обновить до {}", upd.version)
                        };
                        if wave_filter_chip(ui, &lbl, true) && !self.update_installing {
                            self.install_available_update(ctx.clone());
                        }
                    } else {
                        let lbl = if self.update_checking { "Проверка..." } else { "Проверить" };
                        if small_text_btn(ui, lbl) && !self.update_checking {
                            self.trigger_update_check(ctx.clone(), false);
                        }
                    }
                });
            });
            if !self.update_status.is_empty() {
                ui.add_space(3.0);
                ui.label(RichText::new(&self.update_status).size(10.0).color(c_text_muted()));
            }
        });
    }

    // =========================================================================
    // ВКЛАДКА 1: ИИ И ОЗВУЧКА
    // =========================================================================
    fn render_settings_ai(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Карточка 1: ИИ и персонаж
        Self::studio_card(ui, |ui| {
            ui.horizontal(|ui| {
                section_header(ui, "ИИ-помощник");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let badge = if self.ai_engine.is_speaking {
                        "Говорит..."
                    } else if self.ai_engine.is_thinking {
                        "Думает..."
                    } else if self.config.ai.enabled {
                        "Активен"
                    } else {
                        "Выкл"
                    };
                    let bcol = if self.ai_engine.is_speaking || self.ai_engine.is_thinking {
                        Color32::from_rgb(110, 235, 255)
                    } else if self.config.ai.enabled {
                        c_neon()
                    } else {
                        c_text_gray()
                    };
                    ui.label(RichText::new(badge).size(10.2).color(bcol));
                });
            });
            ui.add_space(4.0);
            if settings_toggle_row(ui, "Включить ИИ", &mut self.config.ai.enabled) {
                self.mark_config_dirty();
            }

            if self.config.ai.enabled {
                ui.add_space(5.0);
                if full_width_btn(ui, "Открыть чат", 27.0, true) {
                    self.ai_chat_open = true;
                }
                ui.add_space(4.0);
                if settings_toggle_row(ui, "Голос в играх", &mut self.config.ai.voice_takeover) {
                    self.mark_config_dirty();
                }
                if self.config.ai.voice_takeover {
                    if settings_toggle_row(ui, "Звуковой сигнал", &mut self.config.ai.voice_chime) {
                        self.mark_config_dirty();
                    }
                }
                if settings_toggle_row(ui, "Текст над маскотом", &mut self.config.ai.mascot_subtitles) {
                    if !self.config.ai.mascot_subtitles {
                        self.mascot_engine.clear_ai_banner();
                    }
                    self.mark_config_dirty();
                }

                ui.add_space(5.0);
                subtle_divider(ui);
                ui.add_space(5.0);

                ui.label(RichText::new("Персонаж").size(10.1).color(c_text_gray()));
                ui.add_space(3.0);
                if dark_text_input(
                    ui,
                    ui.available_width(),
                    20.0,
                    &mut self.config.ai.character_role,
                    "Опишите роль...",
                    false,
                    true,
                )
                .changed()
                {
                    self.mark_config_dirty();
                }
                ui.add_space(4.0);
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
                        }
                    }
                });

                ui.add_space(5.0);
                if Self::studio_spoiler_row(ui, ctx, "ai_prompt_sp", "Промпт и контекст", self.ai_show_prompt_settings) {
                    self.ai_show_prompt_settings = !self.ai_show_prompt_settings;
                }
                if self.ai_show_prompt_settings {
                    ui.add_space(4.0);
                    if settings_toggle_row(ui, "Стандартный промпт", &mut self.config.ai.use_default_prompt) {
                        self.mark_config_dirty();
                    }
                    if settings_toggle_row(ui, "Управление плеером", &mut self.config.ai.include_player_context) {
                        self.mark_config_dirty();
                    }
                    ui.add_space(3.0);
                    if dark_text_input(
                        ui,
                        ui.available_width(),
                        20.0,
                        &mut self.config.ai.custom_prompt,
                        "Дополнительные указания...",
                        false,
                        true,
                    )
                    .changed()
                    {
                        self.mark_config_dirty();
                    }
                }
            }
        });

        if !self.config.ai.enabled {
            return;
        }

        // Карточка 2: Озвучка и распознавание речи
        ui.add_space(8.0);
        Self::studio_card(ui, |ui| {
            section_header(ui, "Озвучка");
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for (code, lbl) in [
                    (0u8, "Выкл"),
                    (3, "Gemini"),
                    (1, "Windows"),
                    (4, "Fish"),
                    (5, "ElevenLabs"),
                    (2, "OpenAI"),
                ] {
                    if wave_filter_chip(ui, lbl, self.config.ai.tts_mode == code) {
                        self.config.ai.tts_mode = code;
                        self.ai_engine.last_error.clear();
                        self.mark_config_dirty();
                    }
                }
            });

            if self.config.ai.tts_mode != 0 {
                ui.add_space(5.0);
                if settings_toggle_row(ui, "Автоозвучка", &mut self.config.ai.tts_auto_speak) {
                    self.mark_config_dirty();
                }
                if settings_toggle_row(ui, "Приглушать музыку", &mut self.config.ai.tts_duck_music) {
                    self.mark_config_dirty();
                }
                let tts_vol_txt = format!("{}%", (self.config.ai.tts_volume * 100.0).round() as u32);
                if Self::studio_slider_row(
                    ui,
                    "Громкость",
                    &mut self.config.ai.tts_volume,
                    0.05..=1.50,
                    &tts_vol_txt,
                ) {
                    self.ai_engine.set_tts_volume(self.config.ai.tts_volume);
                    self.mark_config_dirty();
                }

                if self.config.ai.tts_mode != 3 {
                    let spd_txt = format!("{:.2}x", self.config.ai.tts_speed);
                    if Self::studio_slider_row(ui, "Скорость", &mut self.config.ai.tts_speed, 0.70..=1.50, &spd_txt) {
                        self.mark_config_dirty();
                    }
                }

                if self.config.ai.tts_mode == 3 {
                    // Gemini 3.8 Flash TTS — нативный, работает через прокси и твой Gemini-ключ!
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for &(v_lbl, v_id) in crate::ai::tts::GEMINI_VOICE_PRESETS {
                            if wave_filter_chip(ui, v_lbl, self.config.ai.tts_gemini_voice == v_id) {
                                self.config.ai.tts_gemini_voice = v_id.to_string();
                                self.mark_config_dirty();
                            }
                        }
                    });
                    ui.add_space(5.0);
                    ui.label(RichText::new("Стиль голоса").size(10.0).color(c_text_gray()));
                    ui.add_space(2.0);
                    if dark_text_input(
                        ui,
                        ui.available_width(),
                        20.0,
                        &mut self.config.ai.tts_gemini_style,
                        "Милый энергичный аниме-голос...",
                        false,
                        true,
                    )
                    .changed()
                    {
                        self.mark_config_dirty();
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for (lbl, mid) in [
                            ("3.8 Flash", "gemini-3.8-flash-tts"),
                            ("3.8 Lite", "gemini-3.8-flash-lite-tts"),
                        ] {
                            if wave_filter_chip(ui, lbl, self.config.ai.tts_gemini_model == mid) {
                                self.config.ai.tts_gemini_model = mid.to_string();
                                self.mark_config_dirty();
                            }
                        }
                    });
                } else if self.config.ai.tts_mode == 1 {
                    ui.add_space(4.0);
                    if dark_text_input(
                        ui,
                        ui.available_width(),
                        20.0,
                        &mut self.config.ai.tts_win_voice,
                        "Irina / Pavel / Zira",
                        false,
                        true,
                    )
                    .changed()
                    {
                        self.mark_config_dirty();
                    }
                } else if self.config.ai.tts_mode == 4 {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let kw = (ui.available_width() - 34.0).max(80.0);
                        if dark_text_input(ui, kw, 20.0, &mut self.config.ai.tts_fish_key, "API-ключ Fish Audio", !self.ai_show_fish_key, true).changed() {
                            self.mark_config_dirty();
                        }
                        if eye_toggle_btn(ui, self.ai_show_fish_key) {
                            self.ai_show_fish_key = !self.ai_show_fish_key;
                        }
                    });
                    ui.add_space(4.0);
                    if dark_text_input(ui, ui.available_width(), 20.0, &mut self.config.ai.tts_fish_ref_id, "Reference ID голоса...", false, true).changed() {
                        self.mark_config_dirty();
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for m in ["s3-pro", "s2-pro"] {
                            if wave_filter_chip(ui, m, self.config.ai.tts_fish_model == m) {
                                self.config.ai.tts_fish_model = m.to_string();
                                self.mark_config_dirty();
                            }
                        }
                    });
                } else if self.config.ai.tts_mode == 5 {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let kw = (ui.available_width() - 34.0).max(80.0);
                        if dark_text_input(ui, kw, 20.0, &mut self.config.ai.tts_el_key, "API-ключ ElevenLabs", !self.ai_show_el_key, true).changed() {
                            self.mark_config_dirty();
                        }
                        if eye_toggle_btn(ui, self.ai_show_el_key) {
                            self.ai_show_el_key = !self.ai_show_el_key;
                        }
                    });
                    ui.add_space(4.0);
                    if dark_text_input(ui, ui.available_width(), 20.0, &mut self.config.ai.tts_el_voice_id, "Voice ID...", false, true).changed() {
                        self.mark_config_dirty();
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for (lbl, mid) in [("Flash v2.5", "eleven_flash_v2_5"), ("Multi v2", "eleven_multilingual_v2")] {
                            if wave_filter_chip(ui, lbl, self.config.ai.tts_el_model == mid) {
                                self.config.ai.tts_el_model = mid.to_string();
                                self.mark_config_dirty();
                            }
                        }
                    });
                } else if self.config.ai.tts_mode == 2 {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for v in ["nova", "shimmer", "alloy", "echo", "onyx"] {
                            if wave_filter_chip(ui, v, self.config.ai.tts_voice == v) {
                                self.config.ai.tts_voice = v.to_string();
                                self.mark_config_dirty();
                            }
                        }
                    });
                    ui.add_space(4.0);
                    if dark_text_input(ui, ui.available_width(), 20.0, &mut self.config.ai.tts_instructions, "Стиль подачи...", false, true).changed() {
                        self.mark_config_dirty();
                    }
                    ui.add_space(4.0);
                    if Self::studio_spoiler_row(ui, ctx, "ai_tts_adv", "Свой URL и ключ TTS", self.ai_show_advanced_tts) {
                        self.ai_show_advanced_tts = !self.ai_show_advanced_tts;
                    }
                    if self.ai_show_advanced_tts {
                        ui.add_space(4.0);
                        if dark_text_input(ui, ui.available_width(), 20.0, &mut self.config.ai.tts_base_url, "TTS Base URL", false, true).changed() {
                            self.mark_config_dirty();
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let kw = (ui.available_width() - 34.0).max(80.0);
                            if dark_text_input(ui, kw, 20.0, &mut self.config.ai.tts_api_key, "TTS API-ключ", !self.ai_show_tts_key, true).changed() {
                                self.mark_config_dirty();
                            }
                            if eye_toggle_btn(ui, self.ai_show_tts_key) {
                                self.ai_show_tts_key = !self.ai_show_tts_key;
                            }
                        });
                        ui.add_space(4.0);
                        if dark_text_input(ui, ui.available_width(), 20.0, &mut self.config.ai.tts_model, "tts-1 / gpt-4o-mini-tts", false, true).changed() {
                            self.mark_config_dirty();
                        }
                    }
                }

                ui.add_space(6.0);
                let test_btn_lbl = if self.ai_engine.is_speaking { "Стоп" } else { "Проверить голос" };
                if full_width_btn(ui, test_btn_lbl, 25.0, false) {
                    if self.ai_engine.is_speaking {
                        self.ai_engine.stop_speaking();
                    } else {
                        self.ai_engine.last_error.clear();
                        self.ai_engine.speak_text(
                            "Привет! Как звучит мой новый голос в Ostinato?",
                            &self.config.ai,
                            self.config.output_device.clone(),
                            self.config.ai.tts_volume,
                        );
                    }
                }
                if !self.ai_engine.last_error.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&self.ai_engine.last_error)
                            .size(9.9)
                            .color(Color32::from_rgb(245, 118, 128)),
                    );
                }
            }

            ui.add_space(6.0);
            subtle_divider(ui);
            ui.add_space(6.0);

            ui.label(RichText::new("Слушать через").size(10.1).color(c_text_gray()));
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for (code, lbl) in [
                    (0u8, "Авто"),
                    (2, "Аудио в ИИ"),
                    (1, "Whisper"),
                    (3, "Windows"),
                ] {
                    if wave_filter_chip(ui, lbl, self.config.ai.stt_mode == code) {
                        self.config.ai.stt_mode = code;
                        self.mark_config_dirty();
                    }
                }
            });
            if self.config.ai.stt_mode == 1 {
                ui.add_space(4.0);
                if dark_text_input(ui, ui.available_width(), 20.0, &mut self.config.ai.stt_model, "whisper-1", false, true).changed() {
                    self.mark_config_dirty();
                }
            }
        });

        // Карточка 3: API (сворачивается после настройки)
        ui.add_space(8.0);
        Self::studio_card(ui, |ui| {
            let api_hdr = if self.config.ai.model.trim().is_empty() {
                "API".to_string()
            } else {
                format!("API · {}", truncate_ellipsis(self.config.ai.model.trim(), 24))
            };
            if Self::studio_spoiler_row(ui, ctx, "set_ai_api_sp", &api_hdr, self.settings_show_ai_api) {
                self.settings_show_ai_api = !self.settings_show_ai_api;
            }
            if self.settings_show_ai_api {
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    for &(pname, purl, pmodel) in crate::ai::API_PROVIDER_PRESETS {
                        let is_sel = self.config.ai.api_base_url.trim().eq_ignore_ascii_case(purl)
                            && self.config.ai.model.trim().eq_ignore_ascii_case(pmodel);
                        if wave_filter_chip(ui, pname, is_sel) {
                            self.config.ai.api_base_url = purl.to_string();
                            self.config.ai.model = pmodel.to_string();
                            self.mark_config_dirty();
                            self.set_status(format!("API: {} · {}", pname, pmodel), Some(3));
                        }
                    }
                });

                ui.add_space(5.0);
                ui.label(RichText::new("Base URL").size(9.9).color(c_text_gray()));
                if dark_text_input(
                    ui,
                    ui.available_width(),
                    20.0,
                    &mut self.config.ai.api_base_url,
                    "https://generativelanguage.googleapis.com/v1beta/openai",
                    false,
                    true,
                )
                .changed()
                {
                    self.mark_config_dirty();
                }

                ui.add_space(4.0);
                ui.label(RichText::new("API-ключ").size(9.9).color(c_text_gray()));
                ui.horizontal(|ui| {
                    let kw = (ui.available_width() - 34.0).max(80.0);
                    if dark_text_input(
                        ui,
                        kw,
                        20.0,
                        &mut self.config.ai.api_key,
                        "sk-...",
                        !self.ai_show_api_key,
                        true,
                    )
                    .changed()
                    {
                        self.mark_config_dirty();
                    }
                    if eye_toggle_btn(ui, self.ai_show_api_key) {
                        self.ai_show_api_key = !self.ai_show_api_key;
                    }
                });

                ui.add_space(4.0);
                ui.label(RichText::new("Модель").size(9.9).color(c_text_gray()));
                if dark_text_input(
                    ui,
                    ui.available_width(),
                    20.0,
                    &mut self.config.ai.model,
                    "gemini-3.5-flash-lite",
                    false,
                    true,
                )
                .changed()
                {
                    self.mark_config_dirty();
                }
            }
        });
    }

    // =========================================================================
    // ВКЛАДКА 2: ГОЛОС
    // =========================================================================
    fn render_settings_voice(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        Self::studio_card(ui, |ui| {
            ui.horizontal(|ui| {
                section_header(ui, "Голос");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let badge = if self.voice_engine.is_listening {
                        "Слушаю..."
                    } else if self.config.voice.enabled {
                        match self.config.voice.engine_mode {
                            1 => "Отпечатки",
                            2 => "Win Speech",
                            _ => "Гибрид",
                        }
                    } else {
                        "Выкл"
                    };
                    let bcol = if self.voice_engine.is_listening {
                        Color32::from_rgb(110, 235, 255)
                    } else if self.config.voice.enabled {
                        c_neon()
                    } else {
                        c_text_gray()
                    };
                    ui.label(RichText::new(badge).size(10.2).color(bcol));
                });
            });
            ui.add_space(4.0);
            if settings_toggle_row(ui, "Включить голос", &mut self.config.voice.enabled) {
                self.mark_config_dirty();
            }

            if self.config.voice.enabled || self.voice_show_calibration {
                ui.add_space(5.0);
                ui.label(RichText::new("Движок").size(10.0).color(c_text_gray()));
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    for (code, lbl) in [(0u8, "Гибрид"), (1, "Отпечатки"), (2, "Win Speech")] {
                        if wave_filter_chip(ui, lbl, self.config.voice.engine_mode == code) {
                            self.config.voice.engine_mode = code;
                            self.mark_config_dirty();
                        }
                    }
                });

                ui.add_space(5.0);
                ui.label(RichText::new("Активация").size(10.0).color(c_text_gray()));
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    for (code, lbl) in [(0u8, "Оба"), (1, "Только PTT"), (2, "Только «Ости»")] {
                        if wave_filter_chip(ui, lbl, self.config.voice.activation_mode == code) {
                            self.config.voice.activation_mode = code;
                            self.mark_config_dirty();
                        }
                    }
                });

                if self.config.voice.engine_mode != 1 {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Язык:").size(10.0).color(c_text_gray()));
                        for (code, lbl) in [("auto", "Авто"), ("ru", "RU"), ("en", "EN")] {
                            if wave_filter_chip(ui, lbl, self.config.voice.sapi_lang == code) {
                                self.config.voice.sapi_lang = code.to_string();
                                self.mark_config_dirty();
                            }
                        }
                    });
                }

                ui.add_space(4.0);
                if settings_toggle_row(ui, "Приглушать музыку", &mut self.config.voice.ducking_enabled) {
                    self.mark_config_dirty();
                }
            }
        });

        if !(self.config.voice.enabled || self.voice_show_calibration) {
            return;
        }

        ui.add_space(8.0);
        Self::studio_card(ui, |ui| {
            section_header(ui, "Микрофон и пороги");
            ui.add_space(5.0);

            let wake_sim_txt = format!("≥{}%", (self.config.voice.wake_min_sim * 100.0).round() as u32);
            if Self::studio_slider_row(ui, "Схожесть «Ости»", &mut self.config.voice.wake_min_sim, 0.45..=0.95, &wake_sim_txt) {
                self.mark_config_dirty();
            }
            let cmd_sim_txt = format!("≥{}%", (self.config.voice.cmd_min_sim * 100.0).round() as u32);
            if Self::studio_slider_row(ui, "Схожесть команд", &mut self.config.voice.cmd_min_sim, 0.40..=0.92, &cmd_sim_txt) {
                self.mark_config_dirty();
            }
            let gate_txt = format!("{}%", (self.config.voice.noise_gate * 100.0).round() as u32);
            if Self::studio_slider_row(ui, "Порог шума", &mut self.config.voice.noise_gate, 0.08..=0.75, &gate_txt) {
                self.mark_config_dirty();
            }

            ui.add_space(5.0);
            let lvl = self.voice_engine.mic_level.clamp(0.0, 1.0);
            let gate_norm = self.config.voice.noise_gate.clamp(0.08, 0.75);
            let (mr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
            let bar_r = egui::Rect::from_min_size(
                egui::Pos2::new(mr.left(), mr.center().y - 3.0),
                Vec2::new(mr.width(), 6.0),
            );
            ui.painter().rect_filled(bar_r, Rounding::same(3.0), Color32::from_white_alpha(18));
            let fw = bar_r.width() * lvl;
            if fw > 1.5 {
                let col = if self.voice_engine.is_listening {
                    Color32::from_rgb(110, 235, 255)
                } else if lvl >= gate_norm {
                    c_neon()
                } else {
                    Color32::from_white_alpha(75)
                };
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(bar_r.min, Vec2::new(fw, bar_r.height())),
                    Rounding::same(3.0),
                    col,
                );
            }
            let gx = bar_r.left() + bar_r.width() * gate_norm;
            ui.painter().line_segment(
                [egui::Pos2::new(gx, mr.top()), egui::Pos2::new(gx, mr.bottom())],
                Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 210, 95, 210)),
            );

            ui.add_space(4.0);
            if let Some((lbl, got_pct, need_pct, accepted, src)) = self.voice_engine.last_telemetry.clone() {
                let status_txt = if accepted {
                    format!("✓ «{}» {}% ≥ {}% · {}", lbl, got_pct, need_pct, src)
                } else {
                    format!("✕ «{}» {}% < {}% · {}", lbl, got_pct, need_pct, src)
                };
                let tcol = if accepted { c_neon() } else { c_text_gray() };
                ui.label(RichText::new(status_txt).size(9.9).color(tcol));
                let (sr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
                let sbar = egui::Rect::from_min_size(
                    egui::Pos2::new(sr.left(), sr.center().y - 2.0),
                    Vec2::new(sr.width(), 4.0),
                );
                ui.painter().rect_filled(sbar, Rounding::same(2.0), Color32::from_white_alpha(16));
                let fill_w = sbar.width() * (got_pct as f32 / 100.0).clamp(0.0, 1.0);
                if fill_w > 1.5 {
                    let fc = if accepted { c_neon() } else { Color32::from_rgba_unmultiplied(235, 130, 95, 185) };
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(sbar.min, Vec2::new(fill_w, sbar.height())),
                        Rounding::same(2.0),
                        fc,
                    );
                }
                let tx = sbar.left() + sbar.width() * (need_pct as f32 / 100.0).clamp(0.0, 1.0);
                ui.painter().line_segment(
                    [egui::Pos2::new(tx, sr.top()), egui::Pos2::new(tx, sr.bottom())],
                    Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 210)),
                );
            }

            if self.config.voice.enabled && self.config.voice.activation_mode != 2 {
                ui.add_space(6.0);
                let ptt_hk = if self.config.keybinds.voice_ptt.trim().is_empty() {
                    "не задан".to_string()
                } else {
                    self.config.keybinds.voice_ptt.clone()
                };
                let hold_lbl = if self.voice_engine.is_listening {
                    "Говорите..."
                } else {
                    "Удерживайте для теста"
                };
                let (pr, presp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click_and_drag());
                if presp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let down_now = presp.is_pointer_button_down_on();
                let prev_ui_ptt_id = egui::Id::new("ostinato_ui_ptt_hold");
                let was_down = ctx.data(|d| d.get_temp::<bool>(prev_ui_ptt_id)).unwrap_or(false);
                if down_now != was_down {
                    ctx.data_mut(|d| d.insert_temp(prev_ui_ptt_id, down_now));
                    self.voice_engine.set_ptt(down_now);
                }
                let pal = active_palette();
                let bg = if down_now || self.voice_engine.is_listening {
                    ThemePalette::ca(pal.accent_neon, 75)
                } else if presp.hovered() {
                    c_bg_hover()
                } else {
                    c_bg_card()
                };
                ui.painter().rect(
                    pr,
                    Rounding::same(8.0),
                    bg,
                    Stroke::new(1.0_f32, ThemePalette::ca(pal.accent_neon, if down_now { 210 } else { 70 })),
                );
                ui.painter().text(
                    pr.center(),
                    egui::Align2::CENTER_CENTER,
                    hold_lbl,
                    font_bold(10.8),
                    Color32::WHITE,
                );
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Хоткей: {}", ptt_hk)).size(9.8).color(c_text_gray()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_text_btn(ui, "Клавиши") {
                            self.keybinds_modal_open = true;
                            self.rebinding_action = None;
                        }
                    });
                });
            }

            if self.config.voice.engine_mode != 2 {
                ui.add_space(5.0);
                let mic_title = match self.config.voice.input_device_id {
                    None => "Микрофон: По умолчанию".to_string(),
                    Some(id) => {
                        let nm = self
                            .voice_engine
                            .input_devices
                            .iter()
                            .find(|(d, _)| *d == id)
                            .map(|(_, n)| n.as_str())
                            .unwrap_or("Выбранный");
                        format!("Микрофон: {}", truncate_ellipsis(nm, 22))
                    }
                };
                if Self::studio_spoiler_row(ui, ctx, "voice_mic_sp", &mic_title, self.voice_show_mics) {
                    self.voice_show_mics = !self.voice_show_mics;
                    if self.voice_show_mics {
                        self.voice_engine.refresh_input_devices();
                    }
                }
                if self.voice_show_mics {
                    ui.add_space(4.0);
                    let mut chosen_mic: Option<Option<u32>> = None;
                    let devs = self.voice_engine.input_devices.clone();
                    egui::ScrollArea::vertical().id_salt("voice_mic_sc").max_height(84.0).show(ui, |ui| {
                        if list_item_row(ui, "По умолчанию", self.config.voice.input_device_id.is_none()) {
                            chosen_mic = Some(None);
                        }
                        for (id, name) in &devs {
                            if list_item_row(ui, name, self.config.voice.input_device_id == Some(*id)) {
                                chosen_mic = Some(Some(*id));
                            }
                        }
                    });
                    if let Some(m) = chosen_mic {
                        self.config.voice.input_device_id = m;
                        self.mark_config_dirty();
                        self.set_status("Микрофон обновлён", Some(3));
                    }
                }
            }
        });

        ui.add_space(8.0);
        Self::studio_card(ui, |ui| {
            let trained_n = self.voice_engine.trained_commands_count();
            let wake_n = self
                .voice_engine
                .take_counts
                .get(&crate::voice::VoiceCommand::WakeWord)
                .copied()
                .unwrap_or(0);
            let cal_lbl = format!("Калибровка · {}/5 · {}/9", wake_n, trained_n);
            if Self::studio_spoiler_row(ui, ctx, "voice_cal_sp", &cal_lbl, self.voice_show_calibration) {
                self.voice_show_calibration = !self.voice_show_calibration;
            }
            if self.voice_show_calibration {
                ui.add_space(5.0);
                let rec_active = self.voice_engine.recording_cmd;
                for &vcmd in &crate::voice::VoiceCommand::ALL_TRAINABLE {
                    let cnt = self.voice_engine.take_counts.get(&vcmd).copied().unwrap_or(0);
                    let is_rec_this = rec_active.map(|(c, _)| c == vcmd).unwrap_or(false);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(vcmd.label_ru())
                                    .size(10.8)
                                    .color(if cnt > 0 { Color32::WHITE } else { c_text_muted() }),
                            );
                            ui.label(RichText::new(vcmd.hint_phrases_ru()).size(9.4).color(c_text_gray()));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if cnt > 0 && rec_active.is_none() && small_text_btn(ui, "×") {
                                self.voice_engine.clear_command_takes(vcmd);
                            }
                            let btn_txt = if is_rec_this {
                                "Запись..."
                            } else if cnt >= 5 {
                                "Обновить"
                            } else {
                                "Записать"
                            };
                            if wave_filter_chip(ui, btn_txt, is_rec_this) && rec_active.is_none() {
                                self.voice_engine.start_record_take(vcmd);
                            }
                            let cnt_col = if cnt >= 2 { c_neon() } else if cnt == 1 { Color32::from_rgb(240, 200, 90) } else { c_text_gray() };
                            ui.label(RichText::new(format!("{}/5", cnt)).size(10.0).color(cnt_col));
                        });
                    });
                    ui.add_space(3.0);
                }
                ui.add_space(4.0);
                if rec_active.is_none() && full_width_btn(ui, "Сбросить отпечатки", 24.0, false) {
                    self.voice_engine.clear_all_takes();
                    self.set_status("Отпечатки удалены", Some(3));
                }
            }
        });
    }

    // =========================================================================
    // ВКЛАДКА 3: СЕТЬ
    // =========================================================================
    fn render_settings_network(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        Self::studio_card(ui, |ui| {
            ui.horizontal(|ui| {
                section_header(ui, "Прокси");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let active_u = crate::net_proxy::active_proxy_url();
                    let (badge, bcol) = if self.config.proxy.enabled {
                        if active_u.is_some() {
                            ("Активен", c_neon())
                        } else {
                            ("Не найден", Color32::from_rgb(245, 185, 85))
                        }
                    } else {
                        ("Выкл", c_text_gray())
                    };
                    ui.label(RichText::new(badge).size(10.2).color(bcol));
                });
            });
            ui.add_space(4.0);
            if settings_toggle_row(ui, "Глобальный прокси", &mut self.config.proxy.enabled) {
                self.apply_proxy_settings(ctx);
                if self.config.proxy.enabled {
                    if let Some(u) = crate::net_proxy::active_proxy_url() {
                        self.set_status(format!("Прокси: {}", u), Some(3));
                    }
                } else {
                    self.set_status("Прокси выключен", Some(3));
                }
            }

            if self.config.proxy.enabled {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for (code, lbl) in [(0u8, "Свой адрес"), (1, "Системный Windows")] {
                        if wave_filter_chip(ui, lbl, self.config.proxy.mode == code) {
                            self.config.proxy.mode = code;
                            self.apply_proxy_settings(ctx);
                        }
                    }
                });

                if self.config.proxy.mode == 0 {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Адрес").size(10.0).color(c_text_gray()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if small_text_btn(ui, "Из Windows") {
                                if let Some(sys_u) = crate::net_proxy::detect_windows_system_proxy() {
                                    self.proxy_sys_cached = Some(sys_u.clone());
                                    self.config.proxy.url = sys_u.clone();
                                    self.apply_proxy_settings(ctx);
                                    self.set_status(format!("Прокси: {}", sys_u), Some(3));
                                } else {
                                    self.set_status("Системный прокси не включён", Some(4));
                                }
                            }
                        });
                    });
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        let pw = (ui.available_width() - 34.0).max(80.0);
                        let prx_resp = dark_text_input(
                            ui,
                            pw,
                            20.0,
                            &mut self.config.proxy.url,
                            "http://127.0.0.1:2080 или socks5://...",
                            !self.proxy_show_url,
                            true,
                        );
                        if prx_resp.changed() {
                            self.mark_config_dirty();
                        }
                        if prx_resp.lost_focus() {
                            self.apply_proxy_settings(ctx);
                        }
                        if eye_toggle_btn(ui, self.proxy_show_url) {
                            self.proxy_show_url = !self.proxy_show_url;
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for &(lbl, preset_u) in &[
                            ("2080", "http://127.0.0.1:2080"),
                            ("7890", "http://127.0.0.1:7890"),
                            ("10809", "http://127.0.0.1:10809"),
                            ("1080 SOCKS5", "socks5h://127.0.0.1:1080"),
                        ] {
                            let sel = self.config.proxy.url.trim().eq_ignore_ascii_case(preset_u);
                            if wave_filter_chip(ui, lbl, sel) {
                                self.config.proxy.url = preset_u.to_string();
                                self.apply_proxy_settings(ctx);
                            }
                        }
                    });
                } else {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let sys_lbl = match &self.proxy_sys_cached {
                            Some(u) => truncate_ellipsis(u, 28),
                            None => "Не найден в Windows".to_string(),
                        };
                        let col = if self.proxy_sys_cached.is_some() { c_neon() } else { Color32::from_rgb(245, 185, 85) };
                        ui.label(RichText::new(sys_lbl).size(10.2).color(col));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if small_text_btn(ui, "Обновить") {
                                self.proxy_sys_cached = crate::net_proxy::detect_windows_system_proxy();
                                self.apply_proxy_settings(ctx);
                            }
                        });
                    });
                }

                ui.add_space(6.0);
                let testing = self.proxy_test_rx.is_some();
                if full_width_btn(ui, if testing { "Проверка..." } else { "Проверить" }, 25.0, false) && !testing {
                    self.trigger_proxy_test(ctx);
                }
                if !self.proxy_test_status.is_empty() {
                    ui.add_space(4.0);
                    let scol = if self.proxy_test_status.starts_with('✓') {
                        c_neon()
                    } else if self.proxy_test_status.starts_with('✕') {
                        Color32::from_rgb(245, 118, 128)
                    } else {
                        c_text_muted()
                    };
                    ui.label(RichText::new(&self.proxy_test_status).size(10.0).color(scol));
                }
            }
        });
    }
}

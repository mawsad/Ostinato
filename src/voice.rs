pub mod mfcc;
pub mod mic_win;
pub mod sapi_win;
pub mod types;

pub use mic_win::list_audio_input_devices;
pub use types::{VoiceCommand, VoiceEvent};

use crate::models::VoiceConfig;
use eframe::egui;
use mfcc::{
    best_self_similarity_pct, extract_mfcc_sequence, is_speech_like, match_command_diag,
    match_one_breath_wake_cmd, match_wake_word_diag, HighPass100, VoicePrintBank, FEAT_DIM,
    MAX_TAKES_PER_CMD,
};
use mic_win::{WinMicCapture, VOICE_SAMPLE_RATE};
use sapi_win::SapiBridgeProcess;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

enum WorkerMsg {
    SyncConfig(VoiceConfig),
    Suspend { paused: bool, release_mic: bool },
    SetAiTakeover(bool),
    Ptt(bool),
    TapListen,
    RecordTake(VoiceCommand),
    ClearCmd(VoiceCommand),
    ClearAll,
    Shutdown,
}

/// Единый контроллер голосового управления Ostinato:
/// объединяет Windows Speech API и локальные голосовые отпечатки MFCC+Cosine DTW (чистый Rust),
/// поддерживает удержание PTT, одно нажатие глобального хоткея (Tap-to-Listen), слово-активатор «Ости»
/// и живую диагностику распознавания.
pub struct VoiceEngine {
    ctrl_tx: Sender<WorkerMsg>,
    ev_rx: Receiver<VoiceEvent>,

    last_synced: Option<VoiceConfig>,
    last_suspended: (bool, bool),
    last_ai_takeover: bool,
    pub input_devices: Vec<(u32, String)>,
    pub take_counts: HashMap<VoiceCommand, usize>,

    pub is_listening: bool,
    pub want_ducking: bool,
    pub listening_label: String,
    pub recording_cmd: Option<(VoiceCommand, Instant)>,
    pub mic_level: f32,
    pub sapi_status: String,
    pub prints_status: String,
    pub last_heard: String,
    /// (метка, полученный %, требуемый %, принято?, источник)
    pub last_telemetry: Option<(String, u32, u32, bool, &'static str)>,

    last_fired_at: Option<(VoiceCommand, Instant)>,
}

impl VoiceEngine {
    pub fn new(initial_cfg: &VoiceConfig, ui_ctx: egui::Context) -> Self {
        let bank = VoicePrintBank::load();
        let take_counts = bank.counts_map();
        let input_devices = list_audio_input_devices();

        let (ctrl_tx, ctrl_rx) = mpsc::channel::<WorkerMsg>();
        let (ev_tx, ev_rx) = mpsc::channel::<VoiceEvent>();

        let cfg_clone = initial_cfg.clone();
        std::thread::spawn(move || {
            run_voice_worker(cfg_clone, bank, ctrl_rx, ev_tx, ui_ctx);
        });

        Self {
            ctrl_tx,
            ev_rx,
            last_synced: Some(initial_cfg.clone()),
            last_suspended: (false, false),
            last_ai_takeover: false,
            input_devices,
            take_counts,
            is_listening: false,
            want_ducking: false,
            listening_label: String::new(),
            recording_cmd: None,
            mic_level: 0.0,
            sapi_status: "Ожидание включения".into(),
            prints_status: "Ожидание включения".into(),
            last_heard: String::new(),
            last_telemetry: None,
            last_fired_at: None,
        }
    }

    pub fn refresh_input_devices(&mut self) {
        self.input_devices = list_audio_input_devices();
    }

    pub fn sync_config(&mut self, cfg: &VoiceConfig) {
        if self.last_synced.as_ref() != Some(cfg) {
            self.last_synced = Some(cfg.clone());
            let _ = self.ctrl_tx.send(WorkerMsg::SyncConfig(cfg.clone()));
            if !cfg.enabled {
                self.is_listening = false;
                self.want_ducking = false;
                self.listening_label.clear();
                self.mic_level = 0.0;
            }
        }
    }

    /// Временно приостанавливает распознавание (например, пока ИИ говорит TTS или идёт диктовка Whisper,
    /// чтобы маскот не срабатывал сам на свой голос и не конфликтовал за микрофон).
    pub fn set_suspended(&mut self, paused: bool, release_mic: bool) {
        let pair = (paused, release_mic);
        if self.last_suspended != pair {
            self.last_suspended = pair;
            let _ = self.ctrl_tx.send(WorkerMsg::Suspend { paused, release_mic });
            if paused {
                self.is_listening = false;
                self.want_ducking = false;
                self.listening_label.clear();
                if release_mic {
                    self.mic_level = 0.0;
                }
            }
        }
    }

    /// Если true — при распознавании слова «Ости» движок сразу освобождает микрофон и передаёт управление ИИ.
    pub fn set_ai_takeover(&mut self, enabled: bool) {
        if self.last_ai_takeover != enabled {
            self.last_ai_takeover = enabled;
            let _ = self.ctrl_tx.send(WorkerMsg::SetAiTakeover(enabled));
        }
    }

    /// Удержание кнопки PTT в UI (нажал -> говоришь -> отпустил)
    pub fn set_ptt(&mut self, pressed: bool) {
        let _ = self.ctrl_tx.send(WorkerMsg::Ptt(pressed));
    }

    /// Одно нажатие глобального хоткея (Tap-to-Listen: открывает окно слушания на 3.6 сек с автоокончанием речи)
    pub fn trigger_tap_listen(&mut self) {
        let _ = self.ctrl_tx.send(WorkerMsg::TapListen);
    }

    pub fn start_record_take(&mut self, cmd: VoiceCommand) {
        self.recording_cmd = Some((cmd, Instant::now()));
        let _ = self.ctrl_tx.send(WorkerMsg::RecordTake(cmd));
    }

    pub fn clear_command_takes(&mut self, cmd: VoiceCommand) {
        self.take_counts.insert(cmd, 0);
        let _ = self.ctrl_tx.send(WorkerMsg::ClearCmd(cmd));
    }

    pub fn clear_all_takes(&mut self) {
        for &c in &VoiceCommand::ALL_TRAINABLE {
            self.take_counts.insert(c, 0);
        }
        let _ = self.ctrl_tx.send(WorkerMsg::ClearAll);
    }

    pub fn trained_commands_count(&self) -> usize {
        VoiceCommand::COMMANDS_ONLY
            .iter()
            .filter(|c| self.take_counts.get(c).copied().unwrap_or(0) > 0)
            .count()
    }

    pub fn shutdown(&self) {
        let _ = self.ctrl_tx.send(WorkerMsg::Shutdown);
    }

    pub fn poll_events(&mut self) -> Vec<VoiceEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.ev_rx.try_recv() {
            match &ev {
                VoiceEvent::MicLevel(lvl) => {
                    self.mic_level = self.mic_level * 0.55 + (*lvl).clamp(0.0, 1.0) * 0.45;
                }
                VoiceEvent::ListeningChanged { listening, duck, label } => {
                    self.is_listening = *listening;
                    self.want_ducking = *duck;
                    self.listening_label = label.clone();
                    out.push(ev);
                }
                VoiceEvent::WakeForAi { .. } => {
                    self.is_listening = false;
                    self.want_ducking = false;
                    self.listening_label.clear();
                    out.push(ev);
                }
                VoiceEvent::SapiStatus(s) => {
                    self.sapi_status = s.clone();
                }
                VoiceEvent::PrintsStatus(s) => {
                    self.prints_status = s.clone();
                }
                VoiceEvent::MatchTelemetry {
                    label,
                    got_pct,
                    need_pct,
                    accepted,
                    source,
                } => {
                    self.last_telemetry = Some((label.clone(), *got_pct, *need_pct, *accepted, *source));
                }
                VoiceEvent::RecordingDone { target, sample_count, .. } => {
                    self.recording_cmd = None;
                    self.take_counts.insert(*target, *sample_count);
                    out.push(ev);
                }
                VoiceEvent::Command { cmd, source, heard, .. } => {
                    let is_dup = self
                        .last_fired_at
                        .map(|(prev_c, at)| prev_c == *cmd && at.elapsed() < Duration::from_millis(1150))
                        .unwrap_or(false);
                    if !is_dup {
                        self.last_fired_at = Some((*cmd, Instant::now()));
                        self.is_listening = false;
                        self.want_ducking = false;
                        self.listening_label.clear();
                        self.last_heard = if heard.is_empty() {
                            format!("{} ({})", cmd.short_feedback_ru(), source)
                        } else {
                            format!("«{}» → {} · {}", heard, cmd.short_feedback_ru(), source)
                        };
                        out.push(ev);
                    }
                }
            }
        }
        if let Some((_, started)) = self.recording_cmd {
            if started.elapsed() > Duration::from_secs(4) {
                self.recording_cmd = None;
            }
        }
        out
    }
}

fn noise_gate_to_rms(gate: f32) -> f32 {
    let g = gate.clamp(0.06, 0.80);
    // Обратная формула к UI-шкале: norm = (rms * 7.5)^0.72 -> rms = norm^(1/0.72) / 7.5
    (g.powf(1.0 / 0.72) / 7.5).clamp(0.004, 0.12)
}

fn mode_to_sapi_str(activation_mode: u8) -> &'static str {
    match activation_mode {
        1 => "ptt",
        2 => "wake",
        _ => "both",
    }
}

fn prints_idle_status(bank: &VoicePrintBank) -> String {
    let cmds = VoiceCommand::COMMANDS_ONLY
        .iter()
        .filter(|c| bank.take_count(**c) > 0)
        .count();
    let has_w = bank.has_wake_word();
    if cmds == 0 && !has_w {
        "Отпечатки: запишите 2–3 дубля команд ниже".into()
    } else if !has_w {
        format!("Отпечатки: {} ком. · запишите «Ости» для активации голосом", cmds)
    } else {
        format!("Отпечатки: готовы · «Ости» + {} ком.", cmds)
    }
}

fn run_voice_worker(
    mut cfg: VoiceConfig,
    mut bank: VoicePrintBank,
    ctrl_rx: Receiver<WorkerMsg>,
    ev_tx: Sender<VoiceEvent>,
    ui_ctx: egui::Context,
) {
    let mut templates: HashMap<VoiceCommand, Vec<Vec<[f32; FEAT_DIM]>>> = bank.compile_templates();
    let mut mic: Option<WinMicCapture> = None;
    let mut mic_dev_opened: Option<u32> = None;
    let mut sapi: Option<SapiBridgeProcess> = None;
    let mut sapi_lang_opened = String::new();

    // Состояния захвата для Отпечатков (MFCC + Cosine DTW)
    let mut suspended = false;
    let mut ai_takeover = false;
    let mut suspend_release_mic = false;
    let mut echo_guard_until: Option<Instant> = None;
    let mut last_sent_mic_lvl: f32 = 0.0;
    let mut ptt_started_at: Option<Instant> = None;
    let mut ptt_buf: Vec<f32> = Vec::with_capacity(VOICE_SAMPLE_RATE as usize * 3);
    let mut wake_window_until: Option<Instant> = None;
    let mut record_target: Option<(VoiceCommand, Instant, Vec<f32>)> = None;

    // Непрерывный VAD для отпечатков (pre-roll 250 мс + активная фраза)
    let pre_roll_cap = (VOICE_SAMPLE_RATE as usize) / 4;
    let mut pre_roll: VecDeque<f32> = VecDeque::with_capacity(pre_roll_cap + 1024);
    let mut vad_active = false;
    let mut vad_onset_chunks: u8 = 0;
    let mut vad_active_ms: u32 = 0;
    let mut vad_peak_rms: f32 = 0.0;
    let mut vad_buf: Vec<f32> = Vec::with_capacity(VOICE_SAMPLE_RATE as usize * 2);
    let mut vad_silence_ms: u32 = 0;
    let mut noise_floor: f32 = 0.005;
    let mut chunk_buf: Vec<f32> = Vec::with_capacity(2048);
    let mut hp_filter = HighPass100::new();
    let mut last_level_sent = Instant::now();
    let mut last_wake_trigger = Instant::now()
        .checked_sub(Duration::from_secs(5))
        .unwrap_or_else(Instant::now);

    let sync_backends = |cfg: &VoiceConfig,
                         mic: &mut Option<WinMicCapture>,
                         mic_dev_opened: &mut Option<u32>,
                         sapi: &mut Option<SapiBridgeProcess>,
                         sapi_lang_opened: &mut String,
                         record_active: bool,
                         release_mic_now: bool,
                         suspended_now: bool,
                         bank: &VoicePrintBank,
                         ev_tx: &Sender<VoiceEvent>,
                         ui_ctx: &egui::Context| {
        let want_prints_mic = !release_mic_now
            && (record_active || (cfg.enabled && (cfg.engine_mode == 0 || cfg.engine_mode == 1)));
        let want_sapi = cfg.enabled && (cfg.engine_mode == 0 || cfg.engine_mode == 2);

        if want_prints_mic {
            if mic.is_none() || *mic_dev_opened != cfg.input_device_id {
                *mic = None;
                match WinMicCapture::open(cfg.input_device_id) {
                    Ok(cap) => {
                        *mic = Some(cap);
                        *mic_dev_opened = cfg.input_device_id;
                        let _ = ev_tx.send(VoiceEvent::PrintsStatus(prints_idle_status(bank)));
                    }
                    Err(e) => {
                        let _ = ev_tx.send(VoiceEvent::PrintsStatus(e));
                    }
                }
            } else {
                let _ = ev_tx.send(VoiceEvent::PrintsStatus(prints_idle_status(bank)));
            }
        } else {
            if mic.is_some() {
                *mic = None;
                let _ = ev_tx.send(VoiceEvent::MicLevel(0.0));
            }
            if !cfg.enabled {
                let _ = ev_tx.send(VoiceEvent::PrintsStatus("Выключено".into()));
            } else if cfg.engine_mode == 2 {
                let _ = ev_tx.send(VoiceEvent::PrintsStatus("Отключено".into()));
            }
        }

        if want_sapi {
            let need_respawn = sapi.is_none() || *sapi_lang_opened != cfg.sapi_lang;
            if need_respawn {
                *sapi = None;
                let _ = ev_tx.send(VoiceEvent::SapiStatus("Windows Speech: запуск...".into()));
                match SapiBridgeProcess::spawn(
                    &cfg.sapi_lang,
                    mode_to_sapi_str(cfg.activation_mode),
                    cfg.wake_min_sim,
                    cfg.cmd_min_sim,
                    cfg.noise_gate,
                    ev_tx.clone(),
                    ui_ctx.clone(),
                ) {
                    Ok(mut proc_h) => {
                        if suspended_now {
                            proc_h.send_line("SUSPEND:1");
                        }
                        *sapi = Some(proc_h);
                        *sapi_lang_opened = cfg.sapi_lang.clone();
                    }
                    Err(e) => {
                        let _ = ev_tx.send(VoiceEvent::SapiStatus(e));
                    }
                }
            } else if let Some(sp) = sapi.as_mut() {
                let gate_lv = (cfg.noise_gate.clamp(0.05, 0.75) * 65.0).round() as i32;
                sp.send_line(&format!("MODE:{}", mode_to_sapi_str(cfg.activation_mode)));
                sp.send_line(&format!("WAKE_CONF:{:.2}", cfg.wake_min_sim.clamp(0.45, 0.95)));
                sp.send_line(&format!("CMD_CONF:{:.2}", cfg.cmd_min_sim.clamp(0.40, 0.92)));
                sp.send_line(&format!("GATE:{}", gate_lv));
                sp.send_line(if suspended_now { "SUSPEND:1" } else { "SUSPEND:0" });
            }
        } else {
            *sapi = None;
            if !cfg.enabled {
                let _ = ev_tx.send(VoiceEvent::SapiStatus("Выключено".into()));
            } else if cfg.engine_mode == 1 {
                let _ = ev_tx.send(VoiceEvent::SapiStatus("Отключено".into()));
            }
        }
    };

    let finish_ptt_recognition = |ptt_buf: &mut Vec<f32>,
                                  cfg: &VoiceConfig,
                                  templates: &HashMap<VoiceCommand, Vec<Vec<[f32; FEAT_DIM]>>>,
                                  ev_tx: &Sender<VoiceEvent>| {
        if !(cfg.engine_mode == 0 || cfg.engine_mode == 1) {
            ptt_buf.clear();
            return;
        }
        if ptt_buf.len() < 1600 {
            let _ = ev_tx.send(VoiceEvent::PrintsStatus(
                "Отпечатки: слишком короткое нажатие — держите кнопку, пока говорите".into(),
            ));
            ptt_buf.clear();
            return;
        }
        if let Some(seq) = extract_mfcc_sequence(ptt_buf) {
            let rep = match_command_diag(&seq, templates, cfg.cmd_min_sim, false);
            let need_pct = ((1.0 - rep.threshold).clamp(0.0, 1.0) * 100.0).round() as u32;
            if let Some((cmd, conf)) = rep.winner {
                let got_pct = (conf * 100.0).round() as u32;
                let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                    label: cmd.short_feedback_ru().to_string(),
                    got_pct,
                    need_pct,
                    accepted: true,
                    source: "Отпечатки",
                });
                let _ = ev_tx.send(VoiceEvent::PrintsStatus(format!(
                    "Отпечатки: ✓ «{}» · {}%",
                    cmd.short_feedback_ru(),
                    got_pct
                )));
                let _ = ev_tx.send(VoiceEvent::Command {
                    cmd,
                    source: "Отпечатки",
                    confidence: conf,
                    heard: cmd.short_feedback_ru().to_string(),
                });
            } else if let Some(cand) = rep.best_candidate {
                let sim_pct = ((1.0 - rep.best_dist).clamp(0.0, 1.0) * 100.0).round() as u32;
                let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                    label: cand.short_feedback_ru().to_string(),
                    got_pct: sim_pct,
                    need_pct,
                    accepted: false,
                    source: "Отпечатки",
                });
                let reason = if rep.rejected_by_margin {
                    format!(
                        "Отпечатки: спорно · «{}» {}%, запишите ещё дубль",
                        cand.short_feedback_ru(),
                        sim_pct
                    )
                } else {
                    format!(
                        "Отпечатки: ближе «{}» {}%, порог {}%",
                        cand.short_feedback_ru(),
                        sim_pct,
                        need_pct
                    )
                };
                let _ = ev_tx.send(VoiceEvent::PrintsStatus(reason));
            } else {
                let _ = ev_tx.send(VoiceEvent::PrintsStatus(
                    "Отпечатки: сначала запишите дубли команд в калибровке".into(),
                ));
            }
        } else {
            let _ = ev_tx.send(VoiceEvent::PrintsStatus(
                "Отпечатки: слишком тихо — проверьте микрофон".into(),
            ));
        }
        ptt_buf.clear();
        ui_ctx.request_repaint();
    };

    sync_backends(
        &cfg,
        &mut mic,
        &mut mic_dev_opened,
        &mut sapi,
        &mut sapi_lang_opened,
        false,
        suspend_release_mic,
        suspended,
        &bank,
        &ev_tx,
        &ui_ctx,
    );

    loop {
        while let Ok(msg) = ctrl_rx.try_recv() {
            match msg {
                WorkerMsg::Shutdown => {
                    drop(sapi);
                    drop(mic);
                    return;
                }
                WorkerMsg::SyncConfig(new_cfg) => {
                    cfg = new_cfg;
                    if !cfg.enabled {
                        ptt_started_at = None;
                        wake_window_until = None;
                        vad_active = false;
                        vad_buf.clear();
                        ptt_buf.clear();
                    }
                    sync_backends(
                        &cfg,
                        &mut mic,
                        &mut mic_dev_opened,
                        &mut sapi,
                        &mut sapi_lang_opened,
                        record_target.is_some(),
                        suspend_release_mic,
                        suspended,
                        &bank,
                        &ev_tx,
                        &ui_ctx,
                    );
                }
                WorkerMsg::Suspend { paused, release_mic } => {
                    let was_paused = suspended;
                    suspended = paused;
                    suspend_release_mic = paused && release_mic;
                    if paused {
                        ptt_started_at = None;
                        wake_window_until = None;
                        vad_active = false;
                        vad_onset_chunks = 0;
                        vad_buf.clear();
                        ptt_buf.clear();
                    } else if was_paused {
                        // 450 мс защитное окно после окончания речи ИИ (убирает хвост эха TTS)
                        echo_guard_until = Some(Instant::now() + Duration::from_millis(450));
                    }
                    sync_backends(
                        &cfg,
                        &mut mic,
                        &mut mic_dev_opened,
                        &mut sapi,
                        &mut sapi_lang_opened,
                        record_target.is_some(),
                        suspend_release_mic,
                        suspended,
                        &bank,
                        &ev_tx,
                        &ui_ctx,
                    );
                }
                WorkerMsg::SetAiTakeover(en) => {
                    ai_takeover = en;
                }
                WorkerMsg::TapListen => {
                    if !cfg.enabled || cfg.activation_mode == 2 {
                        continue;
                    }
                    ptt_started_at = None;
                    ptt_buf.clear();
                    vad_active = false;
                    vad_buf.clear();
                    vad_silence_ms = 0;
                    wake_window_until = Some(Instant::now() + Duration::from_millis(3800));
                    if let Some(sp) = sapi.as_mut() {
                        sp.send_line("TAP");
                    }
                    let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                        listening: true,
                        duck: cfg.ducking_enabled,
                        label: "Слушаю команду...".into(),
                    });
                }
                WorkerMsg::Ptt(pressed) => {
                    if !cfg.enabled || cfg.activation_mode == 2 {
                        continue;
                    }
                    if pressed && ptt_started_at.is_none() {
                        ptt_started_at = Some(Instant::now());
                        ptt_buf.clear();
                        wake_window_until = None;
                        vad_active = false;
                        vad_buf.clear();
                        if (cfg.engine_mode == 0 || cfg.engine_mode == 1) && mic.is_none() {
                            if let Ok(cap) = WinMicCapture::open(cfg.input_device_id) {
                                mic = Some(cap);
                                mic_dev_opened = cfg.input_device_id;
                            }
                        }
                        if let Some(sp) = sapi.as_mut() {
                            sp.send_line("PTT:1");
                        }
                        let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                            listening: true,
                            duck: cfg.ducking_enabled,
                            label: "Слушаю...".into(),
                        });
                    } else if !pressed && ptt_started_at.is_some() {
                        ptt_started_at = None;
                        if let Some(sp) = sapi.as_mut() {
                            sp.send_line("PTT:0");
                        }
                        let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                            listening: false,
                            duck: false,
                            label: String::new(),
                        });
                        finish_ptt_recognition(&mut ptt_buf, &cfg, &templates, &ev_tx);
                    }
                }
                WorkerMsg::RecordTake(cmd) => {
                    record_target = Some((cmd, Instant::now(), Vec::with_capacity(VOICE_SAMPLE_RATE as usize * 2)));
                    ptt_started_at = None;
                    wake_window_until = None;
                    sync_backends(
                        &cfg,
                        &mut mic,
                        &mut mic_dev_opened,
                        &mut sapi,
                        &mut sapi_lang_opened,
                        true,
                        false,
                        suspended,
                        &bank,
                        &ev_tx,
                        &ui_ctx,
                    );
                    let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                        listening: true,
                        duck: cfg.ducking_enabled,
                        label: format!("Запись: {}...", cmd.label_ru()),
                    });
                }
                WorkerMsg::ClearCmd(cmd) => {
                    bank.clear_cmd(cmd);
                    templates = bank.compile_templates();
                    let _ = ev_tx.send(VoiceEvent::PrintsStatus(prints_idle_status(&bank)));
                }
                WorkerMsg::ClearAll => {
                    bank.clear_all();
                    templates.clear();
                    let _ = ev_tx.send(VoiceEvent::PrintsStatus("Отпечатки очищены".into()));
                }
            }
        }

        // Страховочный таймер PTT (если кнопка потеряла событие отпускания — автозавершаем через 3.5 сек)
        if let Some(started) = ptt_started_at {
            if started.elapsed() >= Duration::from_millis(3500) {
                ptt_started_at = None;
                if let Some(sp) = sapi.as_mut() {
                    sp.send_line("PTT:0");
                }
                let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                    listening: false,
                    duck: false,
                    label: String::new(),
                });
                finish_ptt_recognition(&mut ptt_buf, &cfg, &templates, &ev_tx);
            }
        }

        if let Some(until) = wake_window_until {
            if Instant::now() >= until && !vad_active {
                wake_window_until = None;
                vad_buf.clear();
                let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                    listening: false,
                    duck: false,
                    label: String::new(),
                });
                ui_ctx.request_repaint();
            }
        }

        if let Some(cap) = mic.as_mut() {
            chunk_buf.clear();
            let got = cap.read_available(45, &mut chunk_buf);
            if got == 0 {
                continue;
            }
            // ВЧ-фильтр 100 Гц очищает микрофон от сетевого фона 50/60 Гц, ударов по столу и гула кулеров
            hp_filter.process_in_place(&mut chunk_buf);

            let mut sum_sq = 0.0_f32;
            for &s in &chunk_buf {
                sum_sq += s * s;
            }
            let rms = (sum_sq / chunk_buf.len() as f32).sqrt();
            if last_level_sent.elapsed() >= Duration::from_millis(55) {
                last_level_sent = Instant::now();
                let norm_lvl = ((rms * 7.5).powf(0.72)).clamp(0.0, 1.0);
                if norm_lvl > 0.005 || last_sent_mic_lvl > 0.005 {
                    last_sent_mic_lvl = norm_lvl;
                    let _ = ev_tx.send(VoiceEvent::MicLevel(norm_lvl));
                }
            }

            // Режим А: Запись калибровочного дубля (1.75 секунды)
            if let Some((target_cmd, started, ref mut rec_buf)) = record_target {
                rec_buf.extend_from_slice(&chunk_buf);
                if started.elapsed() >= Duration::from_millis(1750) || rec_buf.len() >= VOICE_SAMPLE_RATE as usize * 2 {
                    let samples = std::mem::take(rec_buf);
                    record_target = None;
                    let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                        listening: false,
                        duck: false,
                        label: String::new(),
                    });
                    if let Some(seq) = extract_mfcc_sequence(&samples) {
                        let self_sim = best_self_similarity_pct(&seq, target_cmd, &templates);
                        let cnt = bank.add_take(target_cmd, &seq);
                        templates = bank.compile_templates();
                        let msg = if let Some(sp) = self_sim {
                            format!(
                                "Дубль {}/{} для «{}» · {}%",
                                cnt,
                                MAX_TAKES_PER_CMD,
                                target_cmd.label_ru(),
                                sp
                            )
                        } else {
                            format!(
                                "Записан дубль {}/{} для «{}»",
                                cnt,
                                MAX_TAKES_PER_CMD,
                                target_cmd.label_ru()
                            )
                        };
                        let _ = ev_tx.send(VoiceEvent::RecordingDone {
                            target: target_cmd,
                            ok: true,
                            msg,
                            sample_count: cnt,
                        });
                        let _ = ev_tx.send(VoiceEvent::PrintsStatus(prints_idle_status(&bank)));
                        ui_ctx.request_repaint();
                    } else {
                        let cnt = bank.take_count(target_cmd);
                        let _ = ev_tx.send(VoiceEvent::RecordingDone {
                            target: target_cmd,
                            ok: false,
                            msg: "Слишком тихо или коротко — скажите фразу чётче".into(),
                            sample_count: cnt,
                        });
                        ui_ctx.request_repaint();
                    }
                    sync_backends(
                        &cfg,
                        &mut mic,
                        &mut mic_dev_opened,
                        &mut sapi,
                        &mut sapi_lang_opened,
                        false,
                        suspend_release_mic,
                        suspended,
                        &bank,
                        &ev_tx,
                        &ui_ctx,
                    );
                }
                continue;
            }

            // Режим Б: Удерживаемый Push-to-Talk
            if ptt_started_at.is_some() {
                if ptt_buf.len() < VOICE_SAMPLE_RATE as usize * 3 {
                    ptt_buf.extend_from_slice(&chunk_buf);
                }
                continue;
            }

            // Режим В: VAD-прослушка (работает и в окне Tap-to-Listen, и в постоянном режиме «Ости»)
            let in_echo_guard = echo_guard_until
                .map(|t| Instant::now() < t)
                .unwrap_or(false);
            if !in_echo_guard {
                echo_guard_until = None;
            }
            let in_active_window = wake_window_until.is_some();
            let continuous_allowed = !suspended
                && !in_echo_guard
                && cfg.enabled
                && (cfg.engine_mode == 0 || cfg.engine_mode == 1)
                && (in_active_window || cfg.activation_mode == 0 || cfg.activation_mode == 2);

            if !continuous_allowed {
                continue;
            }

            for &s in &chunk_buf {
                if pre_roll.len() >= pre_roll_cap {
                    pre_roll.pop_front();
                }
                pre_roll.push_back(s);
            }

            let chunk_ms = ((chunk_buf.len() as u32) * 1000 / VOICE_SAMPLE_RATE).max(10);
            let user_gate_rms = noise_gate_to_rms(cfg.noise_gate);
            // В окне после «Ости»/Tap чуть мягче, в фоне строго >= пользовательского Noise Gate И >= 3.2× фонового шума
            let adaptive_thr = if in_active_window {
                (noise_floor * 2.6).max(user_gate_rms * 0.72)
            } else {
                (noise_floor * 3.2).max(user_gate_rms)
            };
            let vad_thr = adaptive_thr.clamp(0.005, 0.14);

            if !vad_active {
                if rms <= vad_thr {
                    vad_onset_chunks = 0;
                    noise_floor = (noise_floor * 0.965 + rms * 0.035).clamp(0.002, 0.055);
                } else {
                    vad_onset_chunks = vad_onset_chunks.saturating_add(1);
                    // Анти-щелчок: требуем 3 подряд блока (~96 мс) выше порога (2 блока в активном окне),
                    // чтобы клики мышки, клавиатура и короткие вдохи вообще не запускали распознавание!
                    let need_chunks = if in_active_window { 2 } else { 3 };
                    if vad_onset_chunks >= need_chunks {
                        vad_active = true;
                        vad_onset_chunks = 0;
                        vad_silence_ms = 0;
                        vad_active_ms = chunk_ms * need_chunks as u32;
                        vad_peak_rms = rms;
                        vad_buf.clear();
                        vad_buf.extend(pre_roll.iter().copied());
                    }
                }
            } else {
                vad_buf.extend_from_slice(&chunk_buf);
                if rms > vad_peak_rms {
                    vad_peak_rms = rms;
                }
                if rms > vad_thr * 0.74 {
                    vad_silence_ms = 0;
                    vad_active_ms = vad_active_ms.saturating_add(chunk_ms);
                } else {
                    vad_silence_ms = vad_silence_ms.saturating_add(chunk_ms);
                }

                let too_long = vad_buf.len() >= VOICE_SAMPLE_RATE as usize * 2;
                let ended = vad_silence_ms >= 320 || too_long;
                if ended {
                    vad_active = false;
                    vad_silence_ms = 0;
                    let spoken_ms = vad_active_ms;
                    let peak = vad_peak_rms;
                    vad_active_ms = 0;
                    vad_peak_rms = 0.0;
                    let min_spoken_ms = if in_active_window { 130 } else { 185 };
                    let peak_ok = peak >= vad_thr * if in_active_window { 1.15 } else { 1.32 };
                    if spoken_ms >= min_spoken_ms && peak_ok && is_speech_like(&vad_buf, vad_thr * 0.85) {
                      if let Some(seq) = extract_mfcc_sequence(&vad_buf) {
                        if wake_window_until.is_some() {
                            // Окно команды (после «Ости» или после Tap-хоткея)
                            let rep = match_command_diag(&seq, &templates, cfg.cmd_min_sim, false);
                            let need_pct = ((1.0 - rep.threshold).clamp(0.0, 1.0) * 100.0).round() as u32;
                            if let Some((cmd, conf)) = rep.winner {
                                let got_pct = (conf * 100.0).round() as u32;
                                wake_window_until = None;
                                let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                                    listening: false,
                                    duck: false,
                                    label: String::new(),
                                });
                                let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                    label: cmd.short_feedback_ru().to_string(),
                                    got_pct,
                                    need_pct,
                                    accepted: true,
                                    source: "Отпечатки",
                                });
                                let _ = ev_tx.send(VoiceEvent::PrintsStatus(format!(
                                    "Отпечатки: ✓ «{}» · {}%",
                                    cmd.short_feedback_ru(),
                                    got_pct
                                )));
                                let _ = ev_tx.send(VoiceEvent::Command {
                                    cmd,
                                    source: "Отпечатки",
                                    confidence: conf,
                                    heard: cmd.short_feedback_ru().to_string(),
                                });
                            } else if let Some(cand) = rep.best_candidate {
                                let sim_pct = ((1.0 - rep.best_dist).clamp(0.0, 1.0) * 100.0).round() as u32;
                                let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                    label: cand.short_feedback_ru().to_string(),
                                    got_pct: sim_pct,
                                    need_pct,
                                    accepted: false,
                                    source: "Отпечатки",
                                });
                                let _ = ev_tx.send(VoiceEvent::PrintsStatus(format!(
                                    "Отпечатки: ближе «{}» {}%, порог {}%",
                                    cand.short_feedback_ru(),
                                    sim_pct,
                                    need_pct
                                )));
                            }
                        } else if bank.has_wake_word()
                            && last_wake_trigger.elapsed() >= Duration::from_millis(1100)
                        {
                            if ai_takeover {
                                // Режим ИИ-перехвата: ловим «Ости», мгновенно освобождаем микрофон и передаём ход нейронке!
                                let (wake_ok, wake_d, wake_thr) =
                                    match_wake_word_diag(&seq, &templates, cfg.wake_min_sim);
                                let sim_pct = ((1.0 - wake_d).clamp(0.0, 1.0) * 100.0).round() as u32;
                                let need_pct = ((1.0 - wake_thr).clamp(0.0, 1.0) * 100.0).round() as u32;
                                if wake_ok.is_some() {
                                    last_wake_trigger = Instant::now();
                                    suspended = true;
                                    suspend_release_mic = true;
                                    mic = None;
                                    if let Some(sp) = sapi.as_mut() {
                                        sp.send_line("SUSPEND:1");
                                    }
                                    let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                        label: "Ости → ИИ".into(),
                                        got_pct: sim_pct,
                                        need_pct,
                                        accepted: true,
                                        source: "Отпечатки",
                                    });
                                    let _ = ev_tx.send(VoiceEvent::PrintsStatus(format!(
                                        "Отпечатки: «Ости» {}% → ИИ",
                                        sim_pct
                                    )));
                                    let _ = ev_tx.send(VoiceEvent::WakeForAi {
                                        source: "Отпечатки",
                                    });
                                } else if wake_d.is_finite() && sim_pct + 18 >= need_pct {
                                    let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                        label: "Ости".into(),
                                        got_pct: sim_pct,
                                        need_pct,
                                        accepted: false,
                                        source: "Отпечатки",
                                    });
                                    let _ = ev_tx.send(VoiceEvent::PrintsStatus(format!(
                                        "Отпечатки: «Ости» {}%, порог {}%",
                                        sim_pct, need_pct
                                    )));
                                }
                            } else if let Some((cmd, conf)) =
                                match_one_breath_wake_cmd(&seq, &templates, cfg.wake_min_sim, cfg.cmd_min_sim)
                            {
                                let got_pct = (conf * 100.0).round() as u32;
                                let need_pct = (cfg.cmd_min_sim.clamp(0.40, 0.92) * 100.0).round() as u32;
                                last_wake_trigger = Instant::now();
                                let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                    label: format!("Ости {}", cmd.short_feedback_ru()),
                                    got_pct,
                                    need_pct,
                                    accepted: true,
                                    source: "Отпечатки",
                                });
                                let _ = ev_tx.send(VoiceEvent::PrintsStatus(format!(
                                    "Отпечатки: ✓ «Ости, {}» · {}%",
                                    cmd.short_feedback_ru(),
                                    got_pct
                                )));
                                let _ = ev_tx.send(VoiceEvent::Command {
                                    cmd,
                                    source: "Отпечатки",
                                    confidence: conf,
                                    heard: format!("Ости {}", cmd.short_feedback_ru()),
                                });
                            } else {
                                // 2) Отдельное слово-активатор «Ости» (включая хвостовое «... Ости»)
                                let (wake_ok, wake_d, wake_thr) =
                                    match_wake_word_diag(&seq, &templates, cfg.wake_min_sim);
                                let sim_pct = ((1.0 - wake_d).clamp(0.0, 1.0) * 100.0).round() as u32;
                                let need_pct = ((1.0 - wake_thr).clamp(0.0, 1.0) * 100.0).round() as u32;
                                if wake_ok.is_some() {
                                    last_wake_trigger = Instant::now();
                                    wake_window_until = Some(Instant::now() + Duration::from_millis(3500));
                                    let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                        label: "Ости".into(),
                                        got_pct: sim_pct,
                                        need_pct,
                                        accepted: true,
                                        source: "Отпечатки",
                                    });
                                    let _ = ev_tx.send(VoiceEvent::PrintsStatus(format!(
                                        "Отпечатки: «Ости» {}% — говорите команду",
                                        sim_pct
                                    )));
                                    let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                                        listening: true,
                                        duck: cfg.ducking_enabled,
                                        label: "Слушаю...".into(),
                                    });
                                } else if wake_d.is_finite() && sim_pct + 18 >= need_pct {
                                    let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                        label: "Ости".into(),
                                        got_pct: sim_pct,
                                        need_pct,
                                        accepted: false,
                                        source: "Отпечатки",
                                    });
                                    let _ = ev_tx.send(VoiceEvent::PrintsStatus(format!(
                                        "Отпечатки: «Ости» {}%, порог {}%",
                                        sim_pct, need_pct
                                    )));
                                }
                            }
                        }
                      }
                    }
                    vad_buf.clear();
                    ui_ctx.request_repaint();
                }
            }
        } else {
            let need_timer = ptt_started_at.is_some()
                || wake_window_until.is_some()
                || record_target.is_some();
            let recv_res = if need_timer {
                ctrl_rx.recv_timeout(Duration::from_millis(120))
            } else {
                ctrl_rx
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            match recv_res {
                Ok(msg) => match msg {
                    WorkerMsg::Shutdown => {
                        drop(sapi);
                        return;
                    }
                    WorkerMsg::SyncConfig(new_cfg) => {
                        cfg = new_cfg;
                        sync_backends(
                            &cfg,
                            &mut mic,
                            &mut mic_dev_opened,
                            &mut sapi,
                            &mut sapi_lang_opened,
                            record_target.is_some(),
                            suspend_release_mic,
                            suspended,
                            &bank,
                            &ev_tx,
                            &ui_ctx,
                        );
                    }
                    WorkerMsg::Suspend { paused, release_mic } => {
                        let was_paused = suspended;
                        suspended = paused;
                        suspend_release_mic = paused && release_mic;
                        if !paused && was_paused {
                            echo_guard_until = Some(Instant::now() + Duration::from_millis(450));
                        }
                        sync_backends(
                            &cfg,
                            &mut mic,
                            &mut mic_dev_opened,
                            &mut sapi,
                            &mut sapi_lang_opened,
                            record_target.is_some(),
                            suspend_release_mic,
                            suspended,
                            &bank,
                            &ev_tx,
                            &ui_ctx,
                        );
                    }
                    WorkerMsg::SetAiTakeover(en) => {
                        ai_takeover = en;
                    }
                    WorkerMsg::TapListen => {
                        if cfg.enabled && cfg.activation_mode != 2 {
                            if let Some(sp) = sapi.as_mut() {
                                sp.send_line("TAP");
                            }
                            wake_window_until = Some(Instant::now() + Duration::from_millis(3800));
                            let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                                listening: true,
                                duck: cfg.ducking_enabled,
                                label: "Слушаю команду...".into(),
                            });
                        }
                    }
                    WorkerMsg::Ptt(pressed) => {
                        if cfg.enabled && cfg.activation_mode != 2 {
                            if let Some(sp) = sapi.as_mut() {
                                sp.send_line(if pressed { "PTT:1" } else { "PTT:0" });
                            }
                            let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                                listening: pressed,
                                duck: pressed && cfg.ducking_enabled,
                                label: if pressed { "Слушаю...".into() } else { String::new() },
                            });
                        }
                    }
                    WorkerMsg::RecordTake(cmd) => {
                        record_target = Some((cmd, Instant::now(), Vec::with_capacity(VOICE_SAMPLE_RATE as usize * 2)));
                        sync_backends(
                            &cfg,
                            &mut mic,
                            &mut mic_dev_opened,
                            &mut sapi,
                            &mut sapi_lang_opened,
                            true,
                            false,
                            suspended,
                            &bank,
                            &ev_tx,
                            &ui_ctx,
                        );
                        let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                            listening: true,
                            duck: cfg.ducking_enabled,
                            label: format!("Запись: {}...", cmd.label_ru()),
                        });
                    }
                    WorkerMsg::ClearCmd(cmd) => {
                        bank.clear_cmd(cmd);
                        templates = bank.compile_templates();
                    }
                    WorkerMsg::ClearAll => {
                        bank.clear_all();
                        templates.clear();
                    }
                },
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    drop(sapi);
                    return;
                }
            }
        }
    }
}

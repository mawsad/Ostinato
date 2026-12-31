use crate::ai::shared_ai_http_client;
use crate::models::AiConfig;
use base64::Engine as _;
use eframe::egui;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum TtsEvent {
    Started,
    Finished,
    Error(String),
}

/// Выразительные студийные голоса Gemini 3.8 Flash TTS (130+ языков включая русский)
pub const GEMINI_VOICE_PRESETS: &[(&str, &str)] = &[
    ("Zephyr", "Zephyr"),
    ("Leda", "Leda"),
    ("Achernar", "Achernar"),
    ("Sulafat", "Sulafat"),
    ("Aoede", "Aoede"),
    ("Puck", "Puck"),
];

/// Чистит текст перед озвучкой (убирает markdown, ссылки, служебные теги и лишние символы)
pub fn sanitize_for_speech(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_bracket = false;
    for ch in raw.chars() {
        match ch {
            '[' => in_bracket = true,
            ']' => in_bracket = false,
            '*' | '_' | '`' | '#' | '~' | '>' | '♪' | '♥' | '✦' | '⏭' => {
                if !in_bracket {
                    out.push(' ');
                }
            }
            '\n' | '\r' | '\t' => {
                if !in_bracket {
                    out.push(' ');
                }
            }
            _ => {
                if !in_bracket {
                    out.push(ch);
                }
            }
        }
    }
    let collapsed: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(700).collect()
}

/// Оборачивает сырой 16-бит моно PCM (если API вернул audio/L16) в стандартный 44-байтовый WAV
fn wrap_pcm16_mono_wav(pcm: &[u8], sample_rate: u32) -> Vec<u8> {
    let data_bytes = pcm.len() as u32;
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36u32.saturating_add(data_bytes)).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

fn parse_rate_from_mime(mime: &str) -> u32 {
    for part in mime.split(';') {
        let p = part.trim();
        if let Some(val) = p
            .strip_prefix("rate=")
            .or_else(|| p.strip_prefix("RATE="))
        {
            if let Ok(r) = val.trim().parse::<u32>() {
                if (8000..=48000).contains(&r) {
                    return r;
                }
            }
        }
    }
    24_000
}

#[cfg(target_os = "windows")]
mod win_sapi_tts {
    use super::TtsEvent;
    use crate::win_sys::{bind_child_to_kill_job, ProcessTreeGuard};
    use base64::Engine as _;
    use eframe::egui;
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::mpsc::Sender;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    const PS_TTS_SCRIPT: &str = r#"
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
[Console]::InputEncoding  = [System.Text.UTF8Encoding]::new($false)
$ErrorActionPreference = 'Stop'

$code = @'
using System;
using System.Globalization;
using System.Speech.Synthesis;
using System.Text;

public static class OstinatoTtsBridge {
    private static SpeechSynthesizer _synth;
    private static Prompt _currentPrompt;
    private static readonly object _lock = new object();

    private static void SelectVoiceForText(string text, string prefVoice) {
        if (_synth == null) return;
        try {
            if (!string.IsNullOrWhiteSpace(prefVoice)) {
                foreach (var v in _synth.GetInstalledVoices()) {
                    if (v.Enabled && v.VoiceInfo.Name.IndexOf(prefVoice, StringComparison.OrdinalIgnoreCase) >= 0) {
                        _synth.SelectVoice(v.VoiceInfo.Name);
                        return;
                    }
                }
            }
            bool hasCyrillic = false;
            foreach (char c in text) {
                if (c >= '\u0400' && c <= '\u04FF') { hasCyrillic = true; break; }
            }
            string wantPrefix = hasCyrillic ? "ru" : "en";
            foreach (var v in _synth.GetInstalledVoices()) {
                if (v.Enabled && v.VoiceInfo.Culture.Name.StartsWith(wantPrefix, StringComparison.OrdinalIgnoreCase)) {
                    _synth.SelectVoice(v.VoiceInfo.Name);
                    return;
                }
            }
        } catch {}
    }

    public static void Run() {
        try {
            _synth = new SpeechSynthesizer();
            _synth.SetOutputToDefaultAudioDevice();
            _synth.SpeakCompleted += (s, e) => {
                bool isLatest = false;
                lock (_lock) {
                    if (e != null && object.ReferenceEquals(e.Prompt, _currentPrompt)) {
                        _currentPrompt = null;
                        isLatest = true;
                    }
                }
                if (isLatest) {
                    Console.WriteLine("DONE");
                    Console.Out.Flush();
                }
            };
            Console.WriteLine("READY");
            Console.Out.Flush();

            string line;
            while ((line = Console.ReadLine()) != null) {
                line = line.Trim();
                if (line == "QUIT") break;
                if (line == "STOP") {
                    lock (_lock) { _currentPrompt = null; }
                    try { _synth.SpeakAsyncCancelAll(); } catch {}
                    Console.WriteLine("DONE");
                    Console.Out.Flush();
                } else if (line.StartsWith("VOL:")) {
                    int nv;
                    if (int.TryParse(line.Substring(4), NumberStyles.Integer, CultureInfo.InvariantCulture, out nv)) {
                        try { _synth.Volume = Math.Max(0, Math.Min(100, nv)); } catch {}
                    }
                } else if (line.StartsWith("SPEAK:")) {
                    var parts = line.Substring(6).Split(':');
                    if (parts.Length >= 4) {
                        int rate = 0;
                        int vol = 90;
                        int.TryParse(parts[0], NumberStyles.Integer, CultureInfo.InvariantCulture, out rate);
                        int.TryParse(parts[1], NumberStyles.Integer, CultureInfo.InvariantCulture, out vol);
                        string pref = "";
                        string text = "";
                        try { pref = Encoding.UTF8.GetString(Convert.FromBase64String(parts[2])); } catch {}
                        try { text = Encoding.UTF8.GetString(Convert.FromBase64String(parts[3])); } catch {}
                        if (!string.IsNullOrWhiteSpace(text)) {
                            try { _synth.SpeakAsyncCancelAll(); } catch {}
                            SelectVoiceForText(text, pref);
                            _synth.Rate = Math.Max(-6, Math.Min(6, rate));
                            _synth.Volume = Math.Max(10, Math.Min(100, vol));
                            Console.WriteLine("STARTED");
                            Console.Out.Flush();
                            var pr = _synth.SpeakAsync(text);
                            lock (_lock) { _currentPrompt = pr; }
                        }
                    }
                }
            }
            try { _synth.SpeakAsyncCancelAll(); } catch {}
            try { _synth.Dispose(); } catch {}
        } catch (Exception ex) {
            Console.WriteLine("ERR:" + ex.Message.Replace("\r", " ").Replace("\n", " "));
            Console.Out.Flush();
        }
    }
}
'@

Add-Type -TypeDefinition $code -ReferencedAssemblies 'System.Speech'
[OstinatoTtsBridge]::Run()
"#;

    pub struct WinSapiTtsProcess {
        child: Child,
        stdin: Option<ChildStdin>,
        _guard: ProcessTreeGuard,
    }

    impl WinSapiTtsProcess {
        pub fn spawn(ev_tx: Sender<TtsEvent>, ui_ctx: egui::Context) -> Result<Self, String> {
            let utf16le: Vec<u8> = PS_TTS_SCRIPT
                .encode_utf16()
                .flat_map(|u| u.to_le_bytes())
                .collect();
            let encoded = base64::engine::general_purpose::STANDARD.encode(&utf16le);

            let mut cmd = Command::new("powershell.exe");
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-STA",
                "-EncodedCommand",
                &encoded,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);

            let mut child = cmd
                .spawn()
                .map_err(|e| format!("Windows TTS: {}", e))?;
            let guard = bind_child_to_kill_job(&child);
            let stdin = child.stdin.take();

            if let Some(stdout) = child.stdout.take() {
                std::thread::spawn(move || {
                    let reader = BufReader::new(stdout);
                    for line_res in reader.lines() {
                        let Ok(line) = line_res else { break };
                        let t = line.trim();
                        if t == "STARTED" {
                            let _ = ev_tx.send(TtsEvent::Started);
                            ui_ctx.request_repaint();
                        } else if t == "DONE" {
                            let _ = ev_tx.send(TtsEvent::Finished);
                            ui_ctx.request_repaint();
                        } else if let Some(err) = t.strip_prefix("ERR:") {
                            let _ = ev_tx.send(TtsEvent::Error(format!("Windows TTS: {}", err)));
                            ui_ctx.request_repaint();
                        }
                    }
                });
            }

            Ok(Self {
                child,
                stdin,
                _guard: guard,
            })
        }

        pub fn speak(&mut self, text: &str, pref_voice: &str, speed: f32, volume: f32) -> bool {
            let rate = ((speed.clamp(0.65, 1.55) - 1.0) * 10.0).round() as i32;
            let vol = (volume.clamp(0.05, 1.0) * 100.0).round() as i32;
            let pref_b64 = base64::engine::general_purpose::STANDARD.encode(pref_voice.as_bytes());
            let text_b64 = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
            if let Some(st) = self.stdin.as_mut() {
                if writeln!(st, "SPEAK:{}:{}:{}:{}", rate, vol, pref_b64, text_b64).is_ok()
                    && st.flush().is_ok()
                {
                    return true;
                }
            }
            false
        }

        pub fn set_volume(&mut self, volume: f32) {
            let vol = (volume.clamp(0.0, 1.0) * 100.0).round() as i32;
            if let Some(st) = self.stdin.as_mut() {
                let _ = writeln!(st, "VOL:{}", vol);
                let _ = st.flush();
            }
        }

        pub fn stop(&mut self) {
            if let Some(st) = self.stdin.as_mut() {
                let _ = writeln!(st, "STOP");
                let _ = st.flush();
            }
        }
    }

    impl Drop for WinSapiTtsProcess {
        fn drop(&mut self) {
            if let Some(st) = self.stdin.as_mut() {
                let _ = writeln!(st, "QUIT");
                let _ = st.flush();
            }
            self.stdin = None;
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod win_sapi_tts {
    use super::TtsEvent;
    use eframe::egui;
    use std::sync::mpsc::Sender;
    pub struct WinSapiTtsProcess;
    impl WinSapiTtsProcess {
        pub fn spawn(_ev_tx: Sender<TtsEvent>, _ui_ctx: egui::Context) -> Result<Self, String> {
            Err("Windows TTS доступен только на Windows".into())
        }
        pub fn speak(&mut self, _text: &str, _pref_voice: &str, _speed: f32, _volume: f32) -> bool {
            false
        }
        pub fn set_volume(&mut self, _volume: f32) {}
        pub fn stop(&mut self) {}
    }
}

use win_sapi_tts::WinSapiTtsProcess;

const MAX_TTS_AUDIO_BYTES: usize = 10 * 1024 * 1024;

/// Контроллер озвучки ответов ИИ-маскота:
/// 1 = Windows TTS (офлайн), 2 = OpenAI API (/audio/speech),
/// 3 = Gemini 3.8 Flash TTS (бесплатный тир, 30 голосов + стиль, через глобальный прокси),
/// 4 = Fish Audio, 5 = ElevenLabs.
fn format_gemini_tts_error(status: reqwest::StatusCode, raw_str: &str) -> String {
    if status.as_u16() == 429 {
        let retry_sec = raw_str
            .find("retry in ")
            .or_else(|| raw_str.find("Retry in "))
            .and_then(|pos| {
                let tail = raw_str.get(pos + 9..)?;
                let num_s: String = tail
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                num_s.parse::<f32>().ok()
            })
            .map(|s| s.ceil().max(1.0) as u32);
        if let Some(sec) = retry_sec {
            return format!("Лимит озвучки Gemini · повторите через ~{} сек", sec);
        }
        return "Лимит озвучки Gemini (Free Tier) · подождите минуту".into();
    }
    let msg = serde_json::from_str::<serde_json::Value>(raw_str)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| raw_str.chars().take(140).collect());
    let short: String = msg.chars().take(160).collect();
    format!("Gemini TTS {}: {}", status.as_u16(), short)
}

pub struct TtsController {
    sapi: Option<WinSapiTtsProcess>,
    api_cancel: Arc<AtomicBool>,
    tts_gen: Arc<AtomicU64>,
    live_vol_bits: Arc<AtomicU32>,
    ev_tx: Sender<TtsEvent>,
    ui_ctx: egui::Context,
}

impl TtsController {
    pub fn new(ev_tx: Sender<TtsEvent>, ui_ctx: egui::Context) -> Self {
        Self {
            sapi: None,
            api_cancel: Arc::new(AtomicBool::new(false)),
            tts_gen: Arc::new(AtomicU64::new(1)),
            live_vol_bits: Arc::new(AtomicU32::new(0.85_f32.to_bits())),
            ev_tx,
            ui_ctx,
        }
    }

    /// Мгновенно обновляет громкость голоса ИИ (даже прямо во время воспроизведения фразы!)
    pub fn set_volume(&mut self, volume: f32) {
        let clamped = if volume.is_finite() { volume.clamp(0.0, 1.50) } else { 0.85 };
        self.live_vol_bits.store(clamped.to_bits(), Ordering::Relaxed);
        if let Some(s) = self.sapi.as_mut() {
            s.set_volume(clamped);
        }
    }

    pub fn stop(&mut self) {
        self.tts_gen.fetch_add(1, Ordering::AcqRel);
        self.api_cancel.store(true, Ordering::SeqCst);
        if let Some(s) = self.sapi.as_mut() {
            s.stop();
        }
        let _ = self.ev_tx.send(TtsEvent::Finished);
    }

    pub fn shutdown(&mut self) {
        self.tts_gen.fetch_add(1, Ordering::AcqRel);
        self.api_cancel.store(true, Ordering::SeqCst);
        self.sapi = None;
    }

    fn speak_win_sapi(&mut self, clean: &str, cfg: &AiConfig, volume: f32) {
        if self.sapi.is_none() {
            match WinSapiTtsProcess::spawn(self.ev_tx.clone(), self.ui_ctx.clone()) {
                Ok(p) => self.sapi = Some(p),
                Err(e) => {
                    let _ = self.ev_tx.send(TtsEvent::Error(e));
                    let _ = self.ev_tx.send(TtsEvent::Finished);
                    return;
                }
            }
        }
        if let Some(s) = self.sapi.as_mut() {
            if !s.speak(clean, &cfg.tts_win_voice, cfg.tts_speed, volume) {
                self.sapi = WinSapiTtsProcess::spawn(self.ev_tx.clone(), self.ui_ctx.clone()).ok();
                if let Some(s2) = self.sapi.as_mut() {
                    if !s2.speak(clean, &cfg.tts_win_voice, cfg.tts_speed, volume) {
                        let _ = self.ev_tx.send(TtsEvent::Finished);
                    }
                } else {
                    let _ = self.ev_tx.send(TtsEvent::Finished);
                }
            }
        }
    }

    pub fn speak(
        &mut self,
        raw_text: &str,
        cfg: &AiConfig,
        output_device: Option<String>,
        volume: f32,
    ) {
        let clean = sanitize_for_speech(raw_text);
        if clean.is_empty() || cfg.tts_mode == 0 {
            let _ = self.ev_tx.send(TtsEvent::Finished);
            return;
        }

        let clamped_vol = if volume.is_finite() { volume.clamp(0.0, 1.50) } else { 0.85 };
        self.live_vol_bits.store(clamped_vol.to_bits(), Ordering::Relaxed);
        let my_gen = self.tts_gen.fetch_add(1, Ordering::AcqRel) + 1;
        self.api_cancel.store(true, Ordering::SeqCst);
        if let Some(s) = self.sapi.as_mut() {
            s.stop();
        }

        match cfg.tts_mode {
            // 1 = Windows TTS (офлайн)
            1 => {
                self.speak_win_sapi(&clean, cfg, volume);
            }
            // 3 = Gemini 3.8 Flash TTS (нативный REST + твой Gemini-ключ + HTTP/SOCKS5 прокси!)
            3 => {
                let api_key = if !cfg.tts_api_key.trim().is_empty() {
                    cfg.tts_api_key.trim().to_string()
                } else {
                    cfg.api_key.trim().to_string()
                };
                if api_key.is_empty() {
                    let _ = self.ev_tx.send(TtsEvent::Error(
                        "Gemini TTS: укажите Gemini API-ключ в разделе API".into(),
                    ));
                    let _ = self.ev_tx.send(TtsEvent::Finished);
                    return;
                }
                let model = if cfg.tts_gemini_model.trim().is_empty() {
                    "gemini-3.8-flash-tts".to_string()
                } else {
                    cfg.tts_gemini_model.trim().to_string()
                };
                let voice = if cfg.tts_gemini_voice.trim().is_empty() {
                    "Zephyr".to_string()
                } else {
                    cfg.tts_gemini_voice.trim().to_string()
                };
                let style = cfg.tts_gemini_style.trim().to_string();

                let cancel = Arc::new(AtomicBool::new(false));
                self.api_cancel = Arc::clone(&cancel);
                let gen_ref = Arc::clone(&self.tts_gen);
                let vol_ref = Arc::clone(&self.live_vol_bits);
                let ev_tx = self.ev_tx.clone();
                let ui_ctx = self.ui_ctx.clone();

                std::thread::spawn(move || {
                    let still_mine = || gen_ref.load(Ordering::Acquire) == my_gen;
                    if !still_mine() || cancel.load(Ordering::SeqCst) {
                        return;
                    }
                    let _ = ev_tx.send(TtsEvent::Started);
                    ui_ctx.request_repaint();

                    let client = match shared_ai_http_client() {
                        Ok(c) => c,
                        Err(e) => {
                            if still_mine() {
                                let _ = ev_tx.send(TtsEvent::Error(format!("Gemini TTS: {}", e)));
                                let _ = ev_tx.send(TtsEvent::Finished);
                                ui_ctx.request_repaint();
                            }
                            return;
                        }
                    };

                    let mut part = serde_json::json!({ "text": clean });
                    if !style.is_empty() {
                        part["speechMetadata"] = serde_json::json!({ "style": style });
                    }
                    let payload = serde_json::json!({
                        "contents": [{ "parts": [part] }],
                        "generationConfig": {
                            "responseModalities": ["AUDIO"],
                            "speechConfig": {
                                "voiceConfig": {
                                    "prebuiltVoiceConfig": {
                                        "voiceName": voice
                                    }
                                }
                            }
                        }
                    });

                    // При 429 автоматически пробуем запасную TTS-модель (3.8 Flash <-> 3.8 Lite), удваивая бесплатный лимит!
                    let alt_model = if model == "gemini-3.8-flash-tts" {
                        Some("gemini-3.8-flash-lite-tts")
                    } else if model == "gemini-3.8-flash-lite-tts" {
                        Some("gemini-3.8-flash-tts")
                    } else {
                        None
                    };
                    let mut models_to_try: Vec<&str> = vec![model.as_str()];
                    if let Some(am) = alt_model {
                        models_to_try.push(am);
                    }

                    let mut final_raw: Option<String> = None;
                    let mut last_err_msg: Option<String> = None;

                    for try_m in models_to_try {
                        if !still_mine() || cancel.load(Ordering::SeqCst) {
                            return;
                        }
                        let url = format!(
                            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
                            try_m
                        );
                        let resp = match client
                            .post(&url)
                            .header("x-goog-api-key", &api_key)
                            .header("Content-Type", "application/json")
                            .json(&payload)
                            .send()
                        {
                            Ok(r) => r,
                            Err(e) => {
                                last_err_msg = Some(format!("Gemini TTS сеть: {}", e));
                                break;
                            }
                        };
                        let status = resp.status();
                        let raw_bytes = match resp.bytes() {
                            Ok(b) if b.len() <= MAX_TTS_AUDIO_BYTES * 2 => b,
                            Ok(_) => {
                                last_err_msg = Some("Gemini TTS: ответ слишком большой".into());
                                break;
                            }
                            Err(e) => {
                                last_err_msg = Some(format!("Gemini TTS чтение: {}", e));
                                break;
                            }
                        };
                        if !still_mine() || cancel.load(Ordering::SeqCst) {
                            return;
                        }
                        let raw_s = String::from_utf8_lossy(&raw_bytes).into_owned();
                        if status.is_success() {
                            final_raw = Some(raw_s);
                            break;
                        }
                        last_err_msg = Some(format_gemini_tts_error(status, &raw_s));
                        // Переключаемся на вторую модель только при 429 (квота) или 404/503
                        if !matches!(status.as_u16(), 429 | 404 | 503) {
                            break;
                        }
                    }

                    let Some(raw_str) = final_raw else {
                        if still_mine() {
                            let _ = ev_tx.send(TtsEvent::Error(
                                last_err_msg.unwrap_or_else(|| "Gemini TTS недоступен".into()),
                            ));
                            let _ = ev_tx.send(TtsEvent::Finished);
                            ui_ctx.request_repaint();
                        }
                        return;
                    };

                    let parsed: serde_json::Value = match serde_json::from_str(&raw_str) {
                        Ok(v) => v,
                        Err(e) => {
                            let _ = ev_tx.send(TtsEvent::Error(format!("Gemini TTS JSON: {}", e)));
                            let _ = ev_tx.send(TtsEvent::Finished);
                            ui_ctx.request_repaint();
                            return;
                        }
                    };

                    let mut found_audio: Option<(String, String)> = None;
                    if let Some(parts) = parsed["candidates"][0]["content"]["parts"].as_array() {
                        for p in parts {
                            if let Some(data_b64) = p["inlineData"]["data"].as_str() {
                                if !data_b64.is_empty() {
                                    let mime = p["inlineData"]["mimeType"]
                                        .as_str()
                                        .unwrap_or("audio/wav")
                                        .to_string();
                                    found_audio = Some((data_b64.to_string(), mime));
                                    break;
                                }
                            }
                        }
                    }

                    let Some((b64, mime)) = found_audio else {
                        let _ = ev_tx.send(TtsEvent::Error("Gemini TTS не вернул аудио".into()));
                        let _ = ev_tx.send(TtsEvent::Finished);
                        ui_ctx.request_repaint();
                        return;
                    };

                    let decoded = match base64::engine::general_purpose::STANDARD.decode(b64.as_bytes()) {
                        Ok(d) if !d.is_empty() => d,
                        _ => {
                            let _ = ev_tx.send(TtsEvent::Error("Gemini TTS: ошибка декодирования аудио".into()));
                            let _ = ev_tx.send(TtsEvent::Finished);
                            ui_ctx.request_repaint();
                            return;
                        }
                    };

                    // Если вернулся сырой PCM (audio/L16) без RIFF-заголовка — оборачиваем в WAV
                    let wav_bytes = if decoded.starts_with(b"RIFF") || mime.contains("mpeg") || mime.contains("mp3") {
                        decoded
                    } else {
                        let sr = parse_rate_from_mime(&mime);
                        wrap_pcm16_mono_wav(&decoded, sr)
                    };

                    if still_mine() && !cancel.load(Ordering::SeqCst) {
                        if let Err(e) = crate::audio::play_tts_bytes_blocking(
                            wav_bytes,
                            output_device.as_deref(),
                            &vol_ref,
                            &cancel,
                        ) {
                            if still_mine() {
                                let _ = ev_tx.send(TtsEvent::Error(format!("Gemini TTS аудио: {}", e)));
                            }
                        }
                    }
                    if still_mine() {
                        let _ = ev_tx.send(TtsEvent::Finished);
                        ui_ctx.request_repaint();
                    }
                });
            }
            // 2 = OpenAI API TTS
            2 => {
                let base_raw = if cfg.tts_base_url.trim().is_empty() {
                    cfg.api_base_url.trim()
                } else {
                    cfg.tts_base_url.trim()
                };
                let key_raw = if cfg.tts_api_key.trim().is_empty() {
                    cfg.api_key.trim()
                } else {
                    cfg.tts_api_key.trim()
                };
                if base_raw.is_empty() {
                    let _ = self.ev_tx.send(TtsEvent::Error("OpenAI TTS: укажите Base URL".into()));
                    let _ = self.ev_tx.send(TtsEvent::Finished);
                    return;
                }
                let url = if base_raw.ends_with("/audio/speech") {
                    base_raw.to_string()
                } else {
                    format!("{}/audio/speech", base_raw.trim_end_matches('/'))
                };
                let model = if cfg.tts_model.trim().is_empty() {
                    "tts-1".to_string()
                } else {
                    cfg.tts_model.trim().to_string()
                };
                let voice = if cfg.tts_voice.trim().is_empty() {
                    "nova".to_string()
                } else {
                    cfg.tts_voice.trim().to_string()
                };
                let speed = cfg.tts_speed.clamp(0.5, 2.0);
                let instructions = cfg.tts_instructions.trim().to_string();
                let api_key = key_raw.to_string();
                let cancel = Arc::new(AtomicBool::new(false));
                self.api_cancel = Arc::clone(&cancel);
                let gen_ref = Arc::clone(&self.tts_gen);
                let vol_ref = Arc::clone(&self.live_vol_bits);
                let ev_tx = self.ev_tx.clone();
                let ui_ctx = self.ui_ctx.clone();

                std::thread::spawn(move || {
                    if gen_ref.load(Ordering::Acquire) != my_gen {
                        return;
                    }
                    let _ = ev_tx.send(TtsEvent::Started);
                    ui_ctx.request_repaint();
                    let client = match shared_ai_http_client() {
                        Ok(c) => c,
                        Err(e) => {
                            if gen_ref.load(Ordering::Acquire) == my_gen {
                                let _ = ev_tx.send(TtsEvent::Error(format!("OpenAI TTS: {}", e)));
                                let _ = ev_tx.send(TtsEvent::Finished);
                                ui_ctx.request_repaint();
                            }
                            return;
                        }
                    };

                    let mut payload = serde_json::json!({
                        "model": model,
                        "input": clean,
                        "voice": voice,
                        "response_format": "mp3",
                        "speed": speed,
                    });
                    if !instructions.is_empty() && model.to_ascii_lowercase().contains("gpt-4o") {
                        payload["instructions"] = serde_json::Value::String(instructions);
                    }

                    let mut req = client
                        .post(&url)
                        .header("Content-Type", "application/json")
                        .json(&payload);
                    if !api_key.is_empty() {
                        req = req.header("Authorization", format!("Bearer {}", api_key));
                    }

                    Self::finish_http_tts(
                        req,
                        output_device,
                        &vol_ref,
                        &cancel,
                        &gen_ref,
                        my_gen,
                        &ev_tx,
                        &ui_ctx,
                        "OpenAI TTS",
                    );
                });
            }
            // 4 = Fish Audio API
            4 => {
                let api_key = cfg.tts_fish_key.trim().to_string();
                if api_key.is_empty() {
                    let _ = self.ev_tx.send(TtsEvent::Error("Fish Audio: укажите API-ключ".into()));
                    let _ = self.ev_tx.send(TtsEvent::Finished);
                    return;
                }
                let ref_id = cfg.tts_fish_ref_id.trim().to_string();
                let model = if cfg.tts_fish_model.trim().is_empty() {
                    "s3-pro".to_string()
                } else {
                    cfg.tts_fish_model.trim().to_string()
                };
                let speed = cfg.tts_speed.clamp(0.5, 2.0);
                let cancel = Arc::new(AtomicBool::new(false));
                self.api_cancel = Arc::clone(&cancel);
                let gen_ref = Arc::clone(&self.tts_gen);
                let vol_ref = Arc::clone(&self.live_vol_bits);
                let ev_tx = self.ev_tx.clone();
                let ui_ctx = self.ui_ctx.clone();

                std::thread::spawn(move || {
                    if gen_ref.load(Ordering::Acquire) != my_gen {
                        return;
                    }
                    let _ = ev_tx.send(TtsEvent::Started);
                    ui_ctx.request_repaint();
                    let client = match shared_ai_http_client() {
                        Ok(c) => c,
                        Err(e) => {
                            if gen_ref.load(Ordering::Acquire) == my_gen {
                                let _ = ev_tx.send(TtsEvent::Error(format!("Fish Audio: {}", e)));
                                let _ = ev_tx.send(TtsEvent::Finished);
                                ui_ctx.request_repaint();
                            }
                            return;
                        }
                    };
                    let mut payload = serde_json::json!({
                        "text": clean,
                        "format": "mp3",
                        "mp3_bitrate": 128,
                        "latency": "balanced",
                        "prosody": {
                            "speed": speed,
                            "volume": 0
                        }
                    });
                    if !ref_id.is_empty() {
                        payload["reference_id"] = serde_json::Value::String(ref_id);
                    }
                    let req = client
                        .post("https://api.fish.audio/v1/tts")
                        .header("Authorization", format!("Bearer {}", api_key))
                        .header("Content-Type", "application/json")
                        .header("model", &model)
                        .json(&payload);

                    Self::finish_http_tts(
                        req,
                        output_device,
                        &vol_ref,
                        &cancel,
                        &gen_ref,
                        my_gen,
                        &ev_tx,
                        &ui_ctx,
                        "Fish Audio",
                    );
                });
            }
            // 5 = ElevenLabs API
            5 => {
                let api_key = cfg.tts_el_key.trim().to_string();
                let voice_id = cfg.tts_el_voice_id.trim().to_string();
                if api_key.is_empty() || voice_id.is_empty() {
                    let _ = self.ev_tx.send(TtsEvent::Error(
                        "ElevenLabs: укажите API-ключ и Voice ID".into(),
                    ));
                    let _ = self.ev_tx.send(TtsEvent::Finished);
                    return;
                }
                let model_id = if cfg.tts_el_model.trim().is_empty() {
                    "eleven_flash_v2_5".to_string()
                } else {
                    cfg.tts_el_model.trim().to_string()
                };
                let speed = cfg.tts_speed.clamp(0.7, 1.2);
                let cancel = Arc::new(AtomicBool::new(false));
                self.api_cancel = Arc::clone(&cancel);
                let gen_ref = Arc::clone(&self.tts_gen);
                let vol_ref = Arc::clone(&self.live_vol_bits);
                let ev_tx = self.ev_tx.clone();
                let ui_ctx = self.ui_ctx.clone();

                std::thread::spawn(move || {
                    if gen_ref.load(Ordering::Acquire) != my_gen {
                        return;
                    }
                    let _ = ev_tx.send(TtsEvent::Started);
                    ui_ctx.request_repaint();
                    let client = match shared_ai_http_client() {
                        Ok(c) => c,
                        Err(e) => {
                            if gen_ref.load(Ordering::Acquire) == my_gen {
                                let _ = ev_tx.send(TtsEvent::Error(format!("ElevenLabs: {}", e)));
                                let _ = ev_tx.send(TtsEvent::Finished);
                                ui_ctx.request_repaint();
                            }
                            return;
                        }
                    };
                    let url = format!(
                        "https://api.elevenlabs.io/v1/text-to-speech/{}?output_format=mp3_44100_128",
                        voice_id
                    );
                    let payload = serde_json::json!({
                        "text": clean,
                        "model_id": model_id,
                        "voice_settings": {
                            "stability": 0.45,
                            "similarity_boost": 0.78,
                            "style": 0.35,
                            "speed": speed
                        }
                    });
                    let req = client
                        .post(&url)
                        .header("xi-api-key", &api_key)
                        .header("Content-Type", "application/json")
                        .json(&payload);

                    Self::finish_http_tts(
                        req,
                        output_device,
                        &vol_ref,
                        &cancel,
                        &gen_ref,
                        my_gen,
                        &ev_tx,
                        &ui_ctx,
                        "ElevenLabs",
                    );
                });
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_http_tts(
        req: reqwest::blocking::RequestBuilder,
        output_device: Option<String>,
        live_vol_bits: &AtomicU32,
        cancel: &Arc<AtomicBool>,
        gen_ref: &Arc<AtomicU64>,
        my_gen: u64,
        ev_tx: &Sender<TtsEvent>,
        ui_ctx: &egui::Context,
        tag: &str,
    ) {
        let still_mine = || gen_ref.load(Ordering::Acquire) == my_gen;
        let resp = match req.send() {
            Ok(r) => r,
            Err(e) => {
                if still_mine() {
                    let _ = ev_tx.send(TtsEvent::Error(format!("{} сеть: {}", tag, e)));
                    let _ = ev_tx.send(TtsEvent::Finished);
                    ui_ctx.request_repaint();
                }
                return;
            }
        };
        if !resp.status().is_success() {
            if still_mine() {
                let code = resp.status();
                let body = resp.text().unwrap_or_default();
                let short: String = body.chars().take(140).collect();
                let _ = ev_tx.send(TtsEvent::Error(format!("{} {}: {}", tag, code, short)));
                let _ = ev_tx.send(TtsEvent::Finished);
                ui_ctx.request_repaint();
            }
            return;
        }
        let bytes = match resp.bytes() {
            Ok(b) if b.len() <= MAX_TTS_AUDIO_BYTES => b.to_vec(),
            Ok(_) => {
                if still_mine() {
                    let _ = ev_tx.send(TtsEvent::Error(format!("{}: аудио превышает 10 МБ", tag)));
                    let _ = ev_tx.send(TtsEvent::Finished);
                    ui_ctx.request_repaint();
                }
                return;
            }
            Err(e) => {
                if still_mine() {
                    let _ = ev_tx.send(TtsEvent::Error(format!("{} чтение: {}", tag, e)));
                    let _ = ev_tx.send(TtsEvent::Finished);
                    ui_ctx.request_repaint();
                }
                return;
            }
        };
        if still_mine() && !cancel.load(Ordering::SeqCst) {
            if let Err(e) = crate::audio::play_tts_bytes_blocking(
                bytes,
                output_device.as_deref(),
                live_vol_bits,
                cancel,
            ) {
                if still_mine() {
                    let _ = ev_tx.send(TtsEvent::Error(format!("{} аудио: {}", tag, e)));
                }
            }
        }
        if still_mine() {
            let _ = ev_tx.send(TtsEvent::Finished);
            ui_ctx.request_repaint();
        }
    }
}

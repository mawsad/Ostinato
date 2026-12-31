use crate::ai::shared_ai_http_client;
use crate::models::AiConfig;
use crate::voice::mfcc::HighPass100;
use crate::voice::mic_win::{WinMicCapture, VOICE_SAMPLE_RATE};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Кодирует 16 кГц моно f32 сэмплы в валидный WAV-файл в памяти (44-байтовый заголовок RIFF/WAVE)
pub fn encode_pcm16_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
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
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Записывает свободную голосовую фразу пользователя с микрофона (16 кГц, ВЧ-фильтр 100 Гц,
/// pre-roll 300 мс, адаптивный порог по noise_gate, авто-остановка через ~850 мс паузы после речи).
pub fn record_speech_wav(
    input_device_id: Option<u32>,
    noise_gate: f32,
    max_duration_ms: u64,
    stop_flag: Arc<AtomicBool>,
) -> Result<Vec<u8>, String> {
    // Короткая пауза, чтобы VoiceEngine успел закрыть WinMM-хэндл (если был открыт)
    std::thread::sleep(Duration::from_millis(55));
    let mut mic = WinMicCapture::open(input_device_id)?;
    let mut hp = HighPass100::new();

    let pre_cap = (VOICE_SAMPLE_RATE as usize * 300) / 1000;
    let mut pre_roll: VecDeque<f32> = VecDeque::with_capacity(pre_cap + 1024);
    let mut pcm: Vec<f32> = Vec::with_capacity(VOICE_SAMPLE_RATE as usize * 6);
    let mut chunk: Vec<f32> = Vec::with_capacity(1024);

    // Чуть мягче пользовательского Noise Gate, чтобы не резать тихие окончания слов
    let gate_rms = ((noise_gate.clamp(0.08, 0.75).powf(1.0 / 0.72) / 7.5) * 0.70).clamp(0.006, 0.045);

    let started = Instant::now();
    let max_dur = Duration::from_millis(max_duration_ms.clamp(2500, 12_000));
    let mut heard_speech = false;
    let mut speech_ms: u32 = 0;
    let mut silence_ms: u32 = 0;

    while started.elapsed() < max_dur && !stop_flag.load(Ordering::SeqCst) {
        chunk.clear();
        let got = mic.read_available(40, &mut chunk);
        if got == 0 {
            continue;
        }
        hp.process_in_place(&mut chunk);

        let mut sq = 0.0_f32;
        for &s in &chunk {
            sq += s * s;
        }
        let rms = (sq / chunk.len() as f32).sqrt();
        let chunk_ms = ((chunk.len() as u32) * 1000 / VOICE_SAMPLE_RATE).max(16);

        if !heard_speech {
            for &s in &chunk {
                if pre_roll.len() >= pre_cap {
                    pre_roll.pop_front();
                }
                pre_roll.push_back(s);
            }
            if rms > gate_rms {
                heard_speech = true;
                speech_ms = chunk_ms;
                silence_ms = 0;
                pcm.extend(pre_roll.iter().copied());
            } else if started.elapsed() > Duration::from_millis(4200) {
                // Если 4.2 секунды полная тишина — выходим без лишнего ожидания
                break;
            }
        } else {
            pcm.extend_from_slice(&chunk);
            if rms > gate_rms * 0.72 {
                speech_ms = speech_ms.saturating_add(chunk_ms);
                silence_ms = 0;
            } else {
                silence_ms = silence_ms.saturating_add(chunk_ms);
                if speech_ms >= 220 && silence_ms >= 850 {
                    break;
                }
            }
        }
    }
    drop(mic);

    if !heard_speech || pcm.len() < VOICE_SAMPLE_RATE as usize / 4 {
        return Err("Речь не услышана — скажите фразу чуть громче".into());
    }
    Ok(encode_pcm16_wav(&pcm, VOICE_SAMPLE_RATE))
}

/// Записывает фразу и расшифровывает через OpenAI/Groq-совместимый Whisper API (/audio/transcriptions)
pub fn dictate_via_whisper_api(
    cfg: &AiConfig,
    input_device_id: Option<u32>,
    noise_gate: f32,
    stop_flag: Arc<AtomicBool>,
) -> Result<String, String> {
    let base_raw = if cfg.stt_base_url.trim().is_empty() {
        cfg.api_base_url.trim()
    } else {
        cfg.stt_base_url.trim()
    };
    let key_raw = if cfg.stt_api_key.trim().is_empty() {
        cfg.api_key.trim()
    } else {
        cfg.stt_api_key.trim()
    };
    if base_raw.is_empty() {
        return Err("Whisper STT: укажите API Base URL".into());
    }

    let wav_bytes = record_speech_wav(input_device_id, noise_gate, 7500, stop_flag)?;
    let url = if base_raw.ends_with("/audio/transcriptions") {
        base_raw.to_string()
    } else {
        format!("{}/audio/transcriptions", base_raw.trim_end_matches('/'))
    };
    let model = if cfg.stt_model.trim().is_empty() {
        "whisper-1".to_string()
    } else {
        cfg.stt_model.trim().to_string()
    };

    let boundary = "----OstinatoVoiceBoundary987654321";
    let mut body: Vec<u8> = Vec::with_capacity(wav_bytes.len() + 512);
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{}\r\n",
            boundary, model
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\nru\r\n",
            boundary
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\r\nContent-Type: audio/wav\r\n\r\n",
            boundary
        )
        .as_bytes(),
    );
    body.extend_from_slice(&wav_bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

    let client = shared_ai_http_client().map_err(|e| format!("HTTP клиент STT: {}", e))?;
    let mut req = client
        .post(&url)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={}", boundary),
        )
        .body(body);
    if !key_raw.is_empty() {
        req = req.header("Authorization", format!("Bearer {}", key_raw));
    }

    let resp = req.send().map_err(|e| format!("Whisper сеть: {}", e))?;
    if !resp.status().is_success() {
        let st = resp.status();
        let txt = resp.text().unwrap_or_default();
        let short: String = txt.chars().take(180).collect();
        return Err(format!("Whisper {}: {}", st, short));
    }

    let val: serde_json::Value = resp
        .json()
        .map_err(|e| format!("Whisper ответ: {}", e))?;
    let text = val["text"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        Err("Не удалось разобрать речь".into())
    } else {
        Ok(text)
    }
}

/// Одноразовая свободная диктовка через встроенный Windows Speech API (только установленные в SAPI языки, обычно EN)
#[cfg(target_os = "windows")]
pub fn dictate_via_windows_sapi(pref_lang: &str, stop_flag: Arc<AtomicBool>) -> Result<String, String> {
    use crate::win_sys::bind_child_to_kill_job;
    use base64::Engine as _;
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let clean_lang = match pref_lang.trim().to_ascii_lowercase().as_str() {
        "ru" | "ru-ru" => "ru",
        "en" | "en-us" => "en",
        _ => "auto",
    };

    let script = format!(
        r#"
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$installed = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers()
if ($null -eq $installed -or $installed.Count -eq 0) {{ Write-Output 'ERR:Нет языкового пакета речи Windows — выберите «Аудио в ИИ (Gemini)» или Whisper API'; exit 0 }}
$chosen = $null
$pref = '{lang}'
if ($pref -eq 'ru' -or $pref -eq 'auto') {{
    foreach ($ri in $installed) {{ if ($ri.Culture.Name.StartsWith('ru', [System.StringComparison]::OrdinalIgnoreCase)) {{ $chosen = $ri; break }} }}
}}
if ($null -eq $chosen -and ($pref -eq 'en' -or $pref -eq 'auto')) {{
    foreach ($ri in $installed) {{ if ($ri.Culture.Name.StartsWith('en', [System.StringComparison]::OrdinalIgnoreCase)) {{ $chosen = $ri; break }} }}
}}
if ($null -eq $chosen) {{ $chosen = $installed[0] }}
$rec = New-Object System.Speech.Recognition.SpeechRecognitionEngine($chosen)
$rec.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
$rec.SetInputToDefaultAudioDevice()
$rec.InitialSilenceTimeout = [TimeSpan]::FromSeconds(5)
$rec.EndSilenceTimeout = [TimeSpan]::FromMilliseconds(750)
$res = $rec.Recognize([TimeSpan]::FromSeconds(8))
$rec.Dispose()
if ($null -ne $res -and -not [string]::IsNullOrWhiteSpace($res.Text)) {{
    Write-Output ('OK:' + $res.Text.Trim())
}} else {{
    Write-Output 'ERR:Речь не распознана (для русского используйте «Авто / Аудио в ИИ» с Gemini или Whisper API)'
}}
"#,
        lang = clean_lang
    );

    let utf16le: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(&utf16le);

    let mut child = Command::new("powershell.exe")
        .args([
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
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Windows диктовка: {}", e))?;
    let _guard = bind_child_to_kill_job(&child);

    let started = Instant::now();
    loop {
        if stop_flag.load(Ordering::SeqCst) || started.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Диктовка остановлена".into());
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(45)),
            Err(e) => return Err(format!("Windows диктовка: {}", e)),
        }
    }

    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    for line in out.lines() {
        let t = line.trim();
        if let Some(ok) = t.strip_prefix("OK:") {
            return Ok(ok.trim().to_string());
        }
        if let Some(err) = t.strip_prefix("ERR:") {
            return Err(err.trim().to_string());
        }
    }
    Err("Речь не распознана (для русского выберите «Авто / Аудио в ИИ» с Gemini или Whisper API)".into())
}

#[cfg(not(target_os = "windows"))]
pub fn dictate_via_windows_sapi(_pref_lang: &str, _stop_flag: Arc<AtomicBool>) -> Result<String, String> {
    Err("Windows диктовка доступна только на Windows".into())
}

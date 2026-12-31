use crate::voice::types::{VoiceCommand, VoiceEvent};
use eframe::egui;
use std::sync::mpsc::Sender;

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use crate::win_sys::{bind_child_to_kill_job, ProcessTreeGuard};
    use base64::Engine as _;
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, ChildStdin, Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// Встроенный C#-мост над системным Windows System.Speech.Recognition (0 МБ внешних DLL).
    /// Запускается в скрытом изолированном STA-потоке powershell.exe и привязывается к Windows Job Object.
    const PS_SAPI_SCRIPT: &str = r#"
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
[Console]::InputEncoding  = [System.Text.UTF8Encoding]::new($false)
$ErrorActionPreference = 'Stop'

$code = @'
using System;
using System.Globalization;
using System.Speech.Recognition;
using System.Threading;

public static class OstinatoSapiBridge {
    private static SpeechRecognitionEngine _rec;
    private static Grammar _gWake;
    private static Grammar _gCmd;
    private static Grammar _gReject;
    private static readonly object _lock = new object();
    private static string _mode = "both"; // both | ptt | wake
    private static bool _pttActive = false;
    private static bool _suspended = false;
    private static DateTime _wakeUntil = DateTime.MinValue;
    private static float _wakeMinConf = 0.74f;
    private static float _cmdMinConf = 0.66f;
    private static int _minAudioLevel = 14;
    private static volatile int _peakAudioLevel = 0;
    private static bool _running = false;
    private static bool _wantRunning = false;
    private static bool _wantWakeGrammar = true;
    private static bool _wantCmdGrammar = false;

    private static Grammar BuildWakeGrammar(CultureInfo ci, bool isRu) {
        var ch = new Choices();
        if (isRu) {
            foreach (var w in new[] { "ости", "остинато", "эй ости", "слушай ости" }) {
                ch.Add(new SemanticResultValue(w, "wake"));
            }
            // Команды в одно дыхание: «Ости дальше», «Ости пауза» и т.д.
            var pairs = new Tuple<string, string>[] {
                Tuple.Create("ости дальше", "next"),
                Tuple.Create("ости следующий", "next"),
                Tuple.Create("ости скип", "next"),
                Tuple.Create("ости назад", "prev"),
                Tuple.Create("ости предыдущий", "prev"),
                Tuple.Create("ости пауза", "play_pause"),
                Tuple.Create("ости стоп", "play_pause"),
                Tuple.Create("ости играй", "play_pause"),
                Tuple.Create("ости включи", "play_pause"),
                Tuple.Create("ости лайк", "like"),
                Tuple.Create("ости нравится", "like"),
                Tuple.Create("ости громче", "vol_up"),
                Tuple.Create("ости тише", "vol_down"),
                Tuple.Create("ости без звука", "mute"),
                Tuple.Create("ости волна", "wave"),
                Tuple.Create("ости перемешай", "shuffle"),
                Tuple.Create("ости скипни", "next"),
                Tuple.Create("ости переключи", "next"),
                Tuple.Create("ости лайкни", "like"),
                Tuple.Create("ости погромче", "vol_up"),
                Tuple.Create("ости потише", "vol_down"),
                Tuple.Create("ости выруби звук", "mute"),
                Tuple.Create("ости вруби", "play_pause"),
                Tuple.Create("ости останови", "play_pause")
            };
            foreach (var p in pairs) {
                ch.Add(new SemanticResultValue(p.Item1, p.Item2));
            }
        } else {
            foreach (var w in new[] { "osti", "ostinato", "hey osti" }) {
                ch.Add(new SemanticResultValue(w, "wake"));
            }
            var pairs = new Tuple<string, string>[] {
                Tuple.Create("osti next", "next"),
                Tuple.Create("osti skip", "next"),
                Tuple.Create("osti back", "prev"),
                Tuple.Create("osti previous", "prev"),
                Tuple.Create("osti pause", "play_pause"),
                Tuple.Create("osti play", "play_pause"),
                Tuple.Create("osti stop", "play_pause"),
                Tuple.Create("osti like", "like"),
                Tuple.Create("osti louder", "vol_up"),
                Tuple.Create("osti quieter", "vol_down"),
                Tuple.Create("osti mute", "mute"),
                Tuple.Create("osti wave", "wave"),
                Tuple.Create("osti shuffle", "shuffle")
            };
            foreach (var p in pairs) {
                ch.Add(new SemanticResultValue(p.Item1, p.Item2));
            }
        }
        var gb = new GrammarBuilder(ch);
        gb.Culture = ci;
        return new Grammar(gb) { Name = "wake" };
    }

    private static Grammar BuildCmdGrammar(CultureInfo ci, bool isRu) {
        var ch = new Choices();
        if (isRu) {
            var pairs = new Tuple<string, string>[] {
                Tuple.Create("дальше", "next"),
                Tuple.Create("следующий", "next"),
                Tuple.Create("следующий трек", "next"),
                Tuple.Create("скип", "next"),
                Tuple.Create("переключи", "next"),
                Tuple.Create("назад", "prev"),
                Tuple.Create("предыдущий", "prev"),
                Tuple.Create("предыдущий трек", "prev"),
                Tuple.Create("пауза", "play_pause"),
                Tuple.Create("стоп", "play_pause"),
                Tuple.Create("играй", "play_pause"),
                Tuple.Create("продолжи", "play_pause"),
                Tuple.Create("включи", "play_pause"),
                Tuple.Create("лайк", "like"),
                Tuple.Create("нравится", "like"),
                Tuple.Create("сохрани", "like"),
                Tuple.Create("громче", "vol_up"),
                Tuple.Create("прибавь", "vol_up"),
                Tuple.Create("тише", "vol_down"),
                Tuple.Create("убавь", "vol_down"),
                Tuple.Create("без звука", "mute"),
                Tuple.Create("выключи звук", "mute"),
                Tuple.Create("волна", "wave"),
                Tuple.Create("моя волна", "wave"),
                Tuple.Create("обнови волну", "wave"),
                Tuple.Create("перемешай", "shuffle"),
                Tuple.Create("вперемешку", "shuffle"),
                Tuple.Create("переключи трек", "next"),
                Tuple.Create("следующая песня", "next"),
                Tuple.Create("скипни", "next"),
                Tuple.Create("прошлый трек", "prev"),
                Tuple.Create("верни трек", "prev"),
                Tuple.Create("поставь на паузу", "play_pause"),
                Tuple.Create("останови", "play_pause"),
                Tuple.Create("вруби", "play_pause"),
                Tuple.Create("лайкни", "like"),
                Tuple.Create("добавь в любимые", "like"),
                Tuple.Create("погромче", "vol_up"),
                Tuple.Create("потише", "vol_down"),
                Tuple.Create("выруби звук", "mute"),
                Tuple.Create("включи волну", "wave")
            };
            foreach (var p in pairs) {
                ch.Add(new SemanticResultValue(p.Item1, p.Item2));
            }
        } else {
            var pairs = new Tuple<string, string>[] {
                Tuple.Create("next", "next"),
                Tuple.Create("next track", "next"),
                Tuple.Create("skip", "next"),
                Tuple.Create("back", "prev"),
                Tuple.Create("previous", "prev"),
                Tuple.Create("pause", "play_pause"),
                Tuple.Create("play", "play_pause"),
                Tuple.Create("stop", "play_pause"),
                Tuple.Create("resume", "play_pause"),
                Tuple.Create("like", "like"),
                Tuple.Create("louder", "vol_up"),
                Tuple.Create("volume up", "vol_up"),
                Tuple.Create("quieter", "vol_down"),
                Tuple.Create("volume down", "vol_down"),
                Tuple.Create("mute", "mute"),
                Tuple.Create("wave", "wave"),
                Tuple.Create("shuffle", "shuffle")
            };
            foreach (var p in pairs) {
                ch.Add(new SemanticResultValue(p.Item1, p.Item2));
            }
        }
        var gb = new GrammarBuilder(ch);
        gb.Culture = ci;
        return new Grammar(gb) { Name = "cmd" };
    }

    private static void SyncEngineState() {
        lock (_lock) {
            if (_rec == null) return;
            bool inWakeWin = !_suspended && DateTime.UtcNow < _wakeUntil;
            bool needWake = !_suspended && (_mode == "both" || _mode == "wake") && !_pttActive && !inWakeWin;
            bool needCmd = !_suspended && (_pttActive || inWakeWin);
            _wantWakeGrammar = needWake;
            _wantCmdGrammar = needCmd;
            _wantRunning = needWake || needCmd;
            if (_wantRunning && !_running) {
                try {
                    _gWake.Enabled = _wantWakeGrammar;
                    _gCmd.Enabled = _wantCmdGrammar;
                    _rec.RecognizeAsync(RecognizeMode.Multiple);
                    _running = true;
                } catch {}
            } else if (!_wantRunning && _running) {
                try {
                    _rec.RecognizeAsyncStop();
                    _running = false;
                } catch {}
            } else if (_running) {
                try { _rec.RequestRecognizerUpdate(); } catch {}
            }
        }
    }

    public static void Run(string prefLang) {
        try {
            var installed = SpeechRecognitionEngine.InstalledRecognizers();
            if (installed == null || installed.Count == 0) {
                Console.WriteLine("STATUS:NO_RECOGNIZER");
                Console.Out.Flush();
                return;
            }
            RecognizerInfo chosen = null;
            if (prefLang == "ru" || prefLang == "auto") {
                foreach (var ri in installed) {
                    if (ri.Culture.Name.StartsWith("ru", StringComparison.OrdinalIgnoreCase)) { chosen = ri; break; }
                }
            }
            if (chosen == null && (prefLang == "en" || prefLang == "auto")) {
                foreach (var ri in installed) {
                    if (ri.Culture.Name.StartsWith("en", StringComparison.OrdinalIgnoreCase)) { chosen = ri; break; }
                }
            }
            if (chosen == null) chosen = installed[0];

            bool isRu = chosen.Culture.Name.StartsWith("ru", StringComparison.OrdinalIgnoreCase);
            _rec = new SpeechRecognitionEngine(chosen);
            _gWake = BuildWakeGrammar(chosen.Culture, isRu);
            _gCmd = BuildCmdGrammar(chosen.Culture, isRu);
            _rec.LoadGrammar(_gWake);
            _rec.LoadGrammar(_gCmd);
            // Мусорная DictationGrammar (низкий вес) перехватывает постороннюю речь/шум/музыку,
            // чтобы SAPI НЕ натягивал тишину и посторонние слова на короткую грамматику команд!
            try {
                _gReject = new DictationGrammar();
                _gReject.Name = "reject";
                _gReject.Weight = 0.22f;
                _rec.LoadGrammar(_gReject);
            } catch {
                _gReject = null;
            }
            _rec.SetInputToDefaultAudioDevice();
            _rec.EndSilenceTimeout = TimeSpan.FromMilliseconds(320);
            _rec.EndSilenceTimeoutAmbiguous = TimeSpan.FromMilliseconds(420);

            _rec.AudioLevelUpdated += (s, e) => {
                int lv = e.AudioLevel;
                if (lv > _peakAudioLevel) _peakAudioLevel = lv;
            };
            _rec.SpeechDetected += (s, e) => {
                _peakAudioLevel = _rec.AudioLevel;
            };

            _rec.RecognizerUpdateReached += (s, e) => {
                lock (_lock) {
                    if (_gWake != null) _gWake.Enabled = _wantWakeGrammar;
                    if (_gCmd != null) _gCmd.Enabled = _wantCmdGrammar;
                    if (_gReject != null) _gReject.Enabled = _wantWakeGrammar || _wantCmdGrammar;
                }
            };

            _rec.SpeechRecognized += (s, e) => {
                if (e == null || e.Result == null) return;
                int peakLv = _peakAudioLevel;
                _peakAudioLevel = 0;
                if (e.Result.Grammar != null && e.Result.Grammar.Name == "reject") return;

                float conf = e.Result.Confidence;
                string val = e.Result.Semantics != null && e.Result.Semantics.Value != null
                    ? e.Result.Semantics.Value.ToString()
                    : "";
                string text = (e.Result.Text ?? "").Replace("\r", " ").Replace("\n", " ");
                float wThr;
                float cThr;
                int minLv;
                bool activeWake;
                lock (_lock) {
                    wThr = _wakeMinConf;
                    cThr = _cmdMinConf;
                    minLv = _minAudioLevel;
                    activeWake = DateTime.UtcNow < _wakeUntil || _pttActive;
                }
                if (string.IsNullOrEmpty(val)) return;

                // Анти-тишина: если микрофон не преодолел порог громкости — это фантом от шума/музыки!
                if (!activeWake && peakLv < minLv) return;
                if (activeWake && peakLv < Math.Max(4, minLv / 2)) return;

                // Анти-щелчок: реальная фраза не может длиться 40 мс
                if (e.Result.Audio != null) {
                    double durMs = e.Result.Audio.Duration.TotalMilliseconds;
                    double minDur = (!activeWake && val != "wake") ? 460.0 : 210.0;
                    if (durMs < minDur) return;
                }

                // Прямое соответствие ручным ползункам % схожести (в фоне для слитных команд +0.05)
                float effThr = (val == "wake")
                    ? wThr
                    : (activeWake ? cThr : Math.Min(0.95f, Math.Max(wThr, cThr + 0.05f)));
                if (conf < effThr) {
                    if (activeWake) {
                        Console.WriteLine("REJECT:" + conf.ToString("0.00", CultureInfo.InvariantCulture) + ":" + effThr.ToString("0.00", CultureInfo.InvariantCulture) + ":" + text);
                        Console.Out.Flush();
                    }
                    return;
                }

                if (val == "wake") {
                    lock (_lock) { _wakeUntil = DateTime.UtcNow.AddMilliseconds(3400); }
                    Console.WriteLine("WAKE:" + conf.ToString("0.00", CultureInfo.InvariantCulture) + ":" + text);
                    Console.Out.Flush();
                    SyncEngineState();
                } else {
                    lock (_lock) { _wakeUntil = DateTime.MinValue; }
                    Console.WriteLine("CMD:" + val + ":" + conf.ToString("0.00", CultureInfo.InvariantCulture) + ":" + text);
                    Console.Out.Flush();
                    SyncEngineState();
                }
            };

            Console.WriteLine("STATUS:OK:" + chosen.Culture.Name);
            Console.Out.Flush();
            SyncEngineState();

            var timer = new Timer(_ => {
                bool expired = false;
                lock (_lock) {
                    if (_wakeUntil != DateTime.MinValue && DateTime.UtcNow >= _wakeUntil) {
                        _wakeUntil = DateTime.MinValue;
                        expired = true;
                    }
                }
                if (expired) {
                    Console.WriteLine("WAKE_END");
                    Console.Out.Flush();
                    SyncEngineState();
                }
            }, null, 250, 250);

            string line;
            while ((line = Console.ReadLine()) != null) {
                line = line.Trim();
                if (line == "QUIT") break;
                if (line.StartsWith("MODE:")) {
                    lock (_lock) { _mode = line.Substring(5); }
                    SyncEngineState();
                } else if (line == "PTT:1") {
                    lock (_lock) { _pttActive = true; }
                    SyncEngineState();
                } else if (line == "PTT:0") {
                    // Даём SAPI 650мс дообработать конец сказанной фразы после отпускания кнопки!
                    lock (_lock) {
                        _pttActive = false;
                        _wakeUntil = DateTime.UtcNow.AddMilliseconds(650);
                    }
                    SyncEngineState();
                } else if (line == "SUSPEND:1") {
                    lock (_lock) {
                        _suspended = true;
                        _pttActive = false;
                        _wakeUntil = DateTime.MinValue;
                    }
                    SyncEngineState();
                } else if (line == "SUSPEND:0") {
                    lock (_lock) { _suspended = false; }
                    SyncEngineState();
                } else if (line == "TAP") {
                    lock (_lock) {
                        if (!_suspended) _wakeUntil = DateTime.UtcNow.AddMilliseconds(3800);
                    }
                    SyncEngineState();
                } else if (line.StartsWith("WAKE_CONF:")) {
                    float wv;
                    if (float.TryParse(line.Substring(10), NumberStyles.Float, CultureInfo.InvariantCulture, out wv)) {
                        lock (_lock) {
                            _wakeMinConf = Math.Max(0.42f, Math.Min(0.95f, wv));
                        }
                    }
                } else if (line.StartsWith("CMD_CONF:")) {
                    float cv;
                    if (float.TryParse(line.Substring(9), NumberStyles.Float, CultureInfo.InvariantCulture, out cv)) {
                        lock (_lock) {
                            _cmdMinConf = Math.Max(0.38f, Math.Min(0.94f, cv));
                        }
                    }
                } else if (line.StartsWith("GATE:")) {
                    int gv;
                    if (int.TryParse(line.Substring(5), NumberStyles.Integer, CultureInfo.InvariantCulture, out gv)) {
                        lock (_lock) {
                            _minAudioLevel = Math.Max(4, Math.Min(65, gv));
                        }
                    }
                }
            }
            timer.Dispose();
            try { _rec.RecognizeAsyncCancel(); } catch {}
            try { _rec.Dispose(); } catch {}
        } catch (Exception ex) {
            Console.WriteLine("ERR:" + ex.Message.Replace("\r", " ").Replace("\n", " "));
            Console.Out.Flush();
        }
    }
}
'@

Add-Type -TypeDefinition $code -ReferencedAssemblies 'System.Speech'
[OstinatoSapiBridge]::Run('__LANG__')
"#;

    pub struct SapiBridgeProcess {
        child: Child,
        stdin: Option<ChildStdin>,
        _guard: ProcessTreeGuard,
    }

    impl SapiBridgeProcess {
        pub fn spawn(pref_lang: &str, mode_str: &str, wake_min_sim: f32, cmd_min_sim: f32, noise_gate: f32, ev_tx: Sender<VoiceEvent>, ui_ctx: egui::Context) -> Result<Self, String> {
            let clean_lang = match pref_lang.trim().to_ascii_lowercase().as_str() {
                "ru" | "ru-ru" => "ru",
                "en" | "en-us" => "en",
                _ => "auto",
            };
            let script = PS_SAPI_SCRIPT.replace("__LANG__", clean_lang);
            let utf16le: Vec<u8> = script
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
                .map_err(|e| format!("Не удалось запустить Windows Speech: {}", e))?;
            let guard = bind_child_to_kill_job(&child);
            let mut stdin = child.stdin.take();
            if let Some(st) = stdin.as_mut() {
                let gate_lv = (noise_gate.clamp(0.05, 0.75) * 65.0).round() as i32;
                let _ = writeln!(st, "MODE:{}", mode_str);
                let _ = writeln!(st, "WAKE_CONF:{:.2}", wake_min_sim.clamp(0.45, 0.95));
                let _ = writeln!(st, "CMD_CONF:{:.2}", cmd_min_sim.clamp(0.40, 0.92));
                let _ = writeln!(st, "GATE:{}", gate_lv);
                let _ = st.flush();
            }

            if let Some(stdout) = child.stdout.take() {
                std::thread::spawn(move || {
                    let reader = BufReader::new(stdout);
                    for line_res in reader.lines() {
                        let Ok(line) = line_res else { break };
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let mut wake_ui = true;
                        if let Some(rest) = trimmed.strip_prefix("STATUS:OK:") {
                            let hint = if rest.to_ascii_lowercase().starts_with("ru") {
                                format!("Windows Speech ({} · русский готов)", rest)
                            } else {
                                format!("Windows Speech ({} · команды на англ. или Отпечатки)", rest)
                            };
                            let _ = ev_tx.send(VoiceEvent::SapiStatus(hint));
                        } else if trimmed == "STATUS:NO_RECOGNIZER" {
                            let _ = ev_tx.send(VoiceEvent::SapiStatus(
                                "Windows Speech: нет языкового пакета речи (работают Отпечатки)".into(),
                            ));
                        } else if let Some(err) = trimmed.strip_prefix("ERR:") {
                            let _ = ev_tx.send(VoiceEvent::SapiStatus(format!("Windows Speech: {}", err)));
                        } else if let Some(rest) = trimmed.strip_prefix("WAKE:") {
                            let heard = rest.split_once(':').map(|(_, t)| t).unwrap_or("Ости");
                            let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                                listening: true,
                                duck: true,
                                label: format!("Слушаю... ({})", heard),
                            });
                        } else if trimmed == "WAKE_END" {
                            let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                                listening: false,
                                duck: false,
                                label: String::new(),
                            });
                        } else if let Some(rest) = trimmed.strip_prefix("REJECT:") {
                            let mut parts = rest.splitn(3, ':');
                            let got = parts.next().and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
                            let need = parts.next().and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.65);
                            let heard = parts.next().unwrap_or("").to_string();
                            let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                label: heard,
                                got_pct: (got.clamp(0.0, 1.0) * 100.0).round() as u32,
                                need_pct: (need.clamp(0.0, 1.0) * 100.0).round() as u32,
                                accepted: false,
                                source: "Win Speech",
                            });
                        } else if let Some(rest) = trimmed.strip_prefix("CMD:") {
                            let mut parts = rest.splitn(3, ':');
                            let key = parts.next().unwrap_or("");
                            let conf = parts.next().and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.75);
                            let heard = parts.next().unwrap_or("").to_string();
                            if let Some(vcmd) = VoiceCommand::from_key(key) {
                                let _ = ev_tx.send(VoiceEvent::ListeningChanged {
                                    listening: false,
                                    duck: false,
                                    label: String::new(),
                                });
                                let _ = ev_tx.send(VoiceEvent::MatchTelemetry {
                                    label: vcmd.short_feedback_ru().to_string(),
                                    got_pct: (conf.clamp(0.0, 1.0) * 100.0).round() as u32,
                                    need_pct: (cmd_min_sim.clamp(0.40, 0.92) * 100.0).round() as u32,
                                    accepted: true,
                                    source: "Win Speech",
                                });
                                let _ = ev_tx.send(VoiceEvent::Command {
                                    cmd: vcmd,
                                    source: "Windows Speech",
                                    confidence: conf,
                                    heard,
                                });
                            }
                        } else {
                            wake_ui = false;
                        }
                        if wake_ui {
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

        pub fn send_line(&mut self, line: &str) {
            if let Some(st) = self.stdin.as_mut() {
                let _ = writeln!(st, "{}", line);
                let _ = st.flush();
            }
        }
    }

    impl Drop for SapiBridgeProcess {
        fn drop(&mut self) {
            self.send_line("QUIT");
            self.stdin = None;
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;
    pub struct SapiBridgeProcess;
    impl SapiBridgeProcess {
        pub fn spawn(_pref_lang: &str, _mode_str: &str, _wake_min_sim: f32, _cmd_min_sim: f32, _noise_gate: f32, ev_tx: Sender<VoiceEvent>, _ui_ctx: egui::Context) -> Result<Self, String> {
            let _ = ev_tx.send(VoiceEvent::SapiStatus("Windows Speech доступен только на Windows".into()));
            Err("Windows Speech доступен только на Windows".into())
        }
        pub fn send_line(&mut self, _line: &str) {}
    }
}

pub use imp::SapiBridgeProcess;

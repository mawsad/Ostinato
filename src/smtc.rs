use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Clone, Debug)]
pub enum SmtcCmd {
    UpdateTrack {
        title: String,
        artist: String,
        album: Option<String>,
        cover_url: Option<String>,
        duration_sec: f32,
        playing: bool,
        pos_sec: f32,
    },
    UpdatePlayback {
        playing: bool,
        pos_sec: f32,
    },
    Clear,
}

#[derive(Clone, Copy, Debug)]
pub enum SmtcEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Prev,
    Stop,
    Seek(f32),
}

#[cfg(target_os = "windows")]
pub fn spawn_smtc() -> (Sender<SmtcCmd>, Receiver<SmtcEvent>) {
    use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
    use std::ffi::c_void;
    use std::thread;
    use std::time::Duration;

    let (cmd_tx, cmd_rx) = mpsc::channel::<SmtcCmd>();
    let (ev_tx, ev_rx) = mpsc::channel::<SmtcEvent>();

    thread::spawn(move || {
        // Ждём захвата HWND главного окна (capture_own_hwnd вызывается в update())
        let mut hwnd_raw: u64 = 0;
        let mut latest_pending: Option<SmtcCmd> = None;

        for _ in 0..150 {
            while let Ok(c) = cmd_rx.try_recv() {
                latest_pending = Some(c);
            }
            hwnd_raw = crate::win_sys::get_main_hwnd();
            if hwnd_raw != 0 {
                break;
            }
            thread::sleep(Duration::from_millis(120));
        }
        if hwnd_raw == 0 {
            return;
        }

        let cfg = PlatformConfig {
            dbus_name: "ostinato",
            display_name: "Ostinato",
            hwnd: Some(hwnd_raw as usize as *mut c_void),
        };
        let Ok(mut controls) = MediaControls::new(cfg) else {
            return;
        };

        let ev_tx_cb = ev_tx.clone();
        if controls
            .attach(move |event: MediaControlEvent| {
                let mapped = match event {
                    MediaControlEvent::Play => Some(SmtcEvent::Play),
                    MediaControlEvent::Pause => Some(SmtcEvent::Pause),
                    MediaControlEvent::Toggle => Some(SmtcEvent::Toggle),
                    MediaControlEvent::Next => Some(SmtcEvent::Next),
                    MediaControlEvent::Previous => Some(SmtcEvent::Prev),
                    MediaControlEvent::Stop => Some(SmtcEvent::Stop),
                    MediaControlEvent::SetPosition(pos) => {
                        Some(SmtcEvent::Seek(pos.0.as_secs_f32()))
                    }
                    _ => None,
                };
                if let Some(ev) = mapped {
                    let _ = ev_tx_cb.send(ev);
                }
            })
            .is_err()
        {
            return;
        }

        let apply_cmd = |controls: &mut MediaControls, cmd: SmtcCmd| match cmd {
            SmtcCmd::UpdateTrack {
                title,
                artist,
                album,
                cover_url,
                duration_sec,
                playing,
                pos_sec,
            } => {
                let valid_cover = cover_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| u.starts_with("https://") || u.starts_with("http://"));
                let _ = controls.set_metadata(MediaMetadata {
                    title: Some(if title.trim().is_empty() { "Ostinato" } else { title.as_str() }),
                    artist: Some(if artist.trim().is_empty() { "Ostinato" } else { artist.as_str() }),
                    album: album.as_deref().filter(|s| !s.trim().is_empty()),
                    cover_url: valid_cover,
                    duration: if duration_sec > 1.0 {
                        Some(Duration::from_secs_f32(duration_sec))
                    } else {
                        None
                    },
                });
                let prog = Some(MediaPosition(Duration::from_secs_f32(pos_sec.max(0.0))));
                let pb = if playing {
                    MediaPlayback::Playing { progress: prog }
                } else {
                    MediaPlayback::Paused { progress: prog }
                };
                let _ = controls.set_playback(pb);
            }
            SmtcCmd::UpdatePlayback { playing, pos_sec } => {
                let prog = Some(MediaPosition(Duration::from_secs_f32(pos_sec.max(0.0))));
                let pb = if playing {
                    MediaPlayback::Playing { progress: prog }
                } else {
                    MediaPlayback::Paused { progress: prog }
                };
                let _ = controls.set_playback(pb);
            }
            SmtcCmd::Clear => {
                let _ = controls.set_playback(MediaPlayback::Stopped);
            }
        };

        if let Some(pending) = latest_pending.take() {
            apply_cmd(&mut controls, pending);
        }

        while let Ok(cmd) = cmd_rx.recv() {
            let mut latest = cmd;
            while let Ok(newer) = cmd_rx.try_recv() {
                latest = newer;
            }
            apply_cmd(&mut controls, latest);
        }
    });

    (cmd_tx, ev_rx)
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_smtc() -> (Sender<SmtcCmd>, Receiver<SmtcEvent>) {
    let (cmd_tx, _cmd_rx) = mpsc::channel::<SmtcCmd>();
    let (_ev_tx, ev_rx) = mpsc::channel::<SmtcEvent>();
    (cmd_tx, ev_rx)
}

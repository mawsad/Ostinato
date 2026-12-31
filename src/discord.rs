use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DISCORD_APP_ID: &str = "1571703761502609458";
const GITHUB_URL: &str = "https://github.com/mawsad/Ostinato";
const TG_URL: &str = "https://t.me/ostinat_o";
const RPC_ICON_BASE: &str = "https://raw.githubusercontent.com/mawsad/Ostinato/assets/rpc";

pub enum DiscordCmd {
    Playing {
        title: String,
        artist: String,
        album: Option<String>,
        provider: &'static str,
        duration_sec: f32,
        pos_sec: f32,
        cover_url: Option<String>,
        accent_rgb: (u8, u8, u8),
    },
    Paused {
        title: String,
        artist: String,
        album: Option<String>,
        provider: &'static str,
        cover_url: Option<String>,
        accent_rgb: (u8, u8, u8),
    },
    Clear,
}

#[inline]
fn quantize_51(c: u8) -> u8 {
    ((c as f32 / 51.0).round() as u8).min(5) * 51
}

fn rpc_icon_url(rgb: (u8, u8, u8)) -> String {
    let (qr, qg, qb) = (quantize_51(rgb.0), quantize_51(rgb.1), quantize_51(rgb.2));
    format!("{}/ic_{}_{}_{}.png", RPC_ICON_BASE, qr, qg, qb)
}

fn safe_rpc_str(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() < 2 {
        format!("{} ", if trimmed.is_empty() { "—" } else { trimmed })
    } else {
        trimmed.chars().take(120).collect()
    }
}

fn clean_search_query(artist: &str, title: &str) -> String {
    let primary_artist = artist
        .split(&[',', '&', '×'][..])
        .next()
        .unwrap_or(artist)
        .trim();
    let clean_title = title
        .split('(')
        .next()
        .unwrap_or(title)
        .split('[')
        .next()
        .unwrap_or(title)
        .trim();
    format!("{} {}", primary_artist, clean_title)
        .trim()
        .to_string()
}

fn fetch_itunes_cover(http: &reqwest::blocking::Client, query: &str, country: &str) -> Option<String> {
    let resp = http
        .get("https://itunes.apple.com/search")
        .query(&[
            ("term", query),
            ("media", "music"),
            ("entity", "song"),
            ("country", country),
            ("limit", "1"),
        ])
        .send()
        .ok()?
        .error_for_status()
        .ok()?;
    let v: serde_json::Value = resp.json().ok()?;
    v["results"]
        .as_array()?
        .first()?
        .get("artworkUrl100")?
        .as_str()
        .map(|u| u.replace("100x100bb", "512x512bb"))
        .filter(|u| u.starts_with("https://"))
}

fn fetch_deezer_cover(http: &reqwest::blocking::Client, query: &str) -> Option<String> {
    let resp = http
        .get("https://api.deezer.com/search")
        .query(&[("q", query), ("limit", "1")])
        .send()
        .ok()?
        .error_for_status()
        .ok()?;
    let v: serde_json::Value = resp.json().ok()?;
    let album = v["data"].as_array()?.first()?.get("album")?;
    album
        .get("cover_big")
        .or_else(|| album.get("cover_medium"))
        .or_else(|| album.get("cover"))
        .and_then(|x| x.as_str())
        .filter(|u| u.starts_with("https://"))
        .map(|s| s.to_string())
}

/// Подтягивает надёжный публичный HTTPS-URL обложки для Discord Rich Presence (как в Spotify):
/// - YouTube Music / SoundCloud: сразу прямой HTTPS-URL обложки (Discord грузит googleusercontent/sndcdn мгновенно)
/// - Яндекс Музыка / Локальные треки: ищем 512x512 обложку через iTunes (RU -> US) и Deezer (CDN Discord-friendly),
///   кэшируем в памяти, а если трек совсем редкий — пробуем прямой HTTPS-URL обложки (иначе логотип Ostinato).
fn resolve_discord_cover(
    http: &reqwest::blocking::Client,
    cache: &mut HashMap<String, Option<String>>,
    provider: &str,
    artist: &str,
    title: &str,
    cover_url: Option<&str>,
) -> Option<String> {
    let direct_http = cover_url
        .map(str::trim)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .map(|u| {
            // Для Discord нужен URL без пробелов и нормального размера (<= 256 байт)
            if u.contains("avatars.yandex.net") && u.contains("200x200") {
                u.replace("200x200", "400x400")
            } else {
                u.to_string()
            }
        })
        .filter(|u| u.len() <= 250);

    if provider != "YM" && provider != "LOCAL" && direct_http.is_some() {
        return direct_http;
    }

    let key = format!("{}||{}", artist.trim().to_lowercase(), title.trim().to_lowercase());
    if let Some(cached) = cache.get(&key) {
        return cached.clone().or(direct_http);
    }

    let query = clean_search_query(artist, title);
    let fetched = if query.chars().count() >= 2 {
        fetch_itunes_cover(http, &query, "RU")
            .or_else(|| fetch_itunes_cover(http, &query, "US"))
            .or_else(|| fetch_deezer_cover(http, &query))
    } else {
        None
    };

    if cache.len() > 260 {
        cache.clear();
    }
    cache.insert(key, fetched.clone());
    fetched.or(direct_http)
}

pub fn spawn_discord_rpc() -> Sender<DiscordCmd> {
    let (tx, rx): (Sender<DiscordCmd>, Receiver<DiscordCmd>) = mpsc::channel();
    thread::spawn(move || {
        let Ok(mut client) = DiscordIpcClient::new(DISCORD_APP_ID) else { return };
        let http_hot = crate::net_proxy::HotClient::new(|b| {
            b.timeout(Duration::from_millis(2600))
                .user_agent("Ostinato/5.0")
        });
        let mut cover_cache: HashMap<String, Option<String>> = HashMap::new();
        let mut connected = false;

        while let Ok(cmd) = rx.recv() {
            let mut latest_cmd = cmd;
            while let Ok(newer) = rx.try_recv() {
                latest_cmd = newer;
            }
            if !connected {
                if client.connect().is_ok() {
                    connected = true;
                } else {
                    continue;
                }
            }

            let buttons = vec![
                activity::Button::new("Скачать Ostinato", GITHUB_URL),
                activity::Button::new("Telegram", TG_URL),
            ];

            let res = match latest_cmd {
                DiscordCmd::Playing {
                    title,
                    artist,
                    album,
                    provider,
                    duration_sec,
                    pos_sec,
                    cover_url,
                    accent_rgb,
                } => {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let start_ts = now - (pos_sec.max(0.0) as i64);
                    let end_ts = start_ts + (duration_sec.max(1.0) as i64);
                    let details_str = safe_rpc_str(&title);
                    let state_str = safe_rpc_str(&format!("{} · {}", artist, provider));
                    let hover_str = safe_rpc_str(
                        album
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(&title),
                    );
                    let icon_url = rpc_icon_url(accent_rgb);
                    let resolved_cov = resolve_discord_cover(
                        &http_hot.get(),
                        &mut cover_cache,
                        provider,
                        &artist,
                        &title,
                        cover_url.as_deref(),
                    );

                    let assets = if let Some(cov) = resolved_cov.as_deref() {
                        activity::Assets::new()
                            .large_image(cov)
                            .large_text(&hover_str)
                            .small_image(&icon_url)
                            .small_text("Ostinato")
                    } else {
                        activity::Assets::new()
                            .large_image(&icon_url)
                            .large_text("Ostinato")
                    };

                    let act = activity::Activity::new()
                        .activity_type(activity::ActivityType::Listening)
                        .details(&details_str)
                        .state(&state_str)
                        .timestamps(activity::Timestamps::new().start(start_ts).end(end_ts))
                        .assets(assets)
                        .buttons(buttons);
                    client.set_activity(act)
                }
                DiscordCmd::Paused {
                    title,
                    artist,
                    album,
                    provider,
                    cover_url,
                    accent_rgb,
                } => {
                    let details_str = safe_rpc_str(&title);
                    let state_str = safe_rpc_str(&format!("Пауза — {}", artist));
                    let hover_str = safe_rpc_str(
                        album
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(&title),
                    );
                    let icon_url = rpc_icon_url(accent_rgb);
                    let resolved_cov = resolve_discord_cover(
                        &http_hot.get(),
                        &mut cover_cache,
                        provider,
                        &artist,
                        &title,
                        cover_url.as_deref(),
                    );

                    let assets = if let Some(cov) = resolved_cov.as_deref() {
                        activity::Assets::new()
                            .large_image(cov)
                            .large_text(&hover_str)
                            .small_image(&icon_url)
                            .small_text("Ostinato · Пауза")
                    } else {
                        activity::Assets::new()
                            .large_image(&icon_url)
                            .large_text("Ostinato · Пауза")
                    };

                    let act = activity::Activity::new()
                        .activity_type(activity::ActivityType::Listening)
                        .details(&details_str)
                        .state(&state_str)
                        .assets(assets)
                        .buttons(buttons);
                    client.set_activity(act)
                }
                DiscordCmd::Clear => client.clear_activity(),
            };

            if res.is_err() {
                let _ = client.close();
                connected = false;
            }
        }
    });
    tx
}

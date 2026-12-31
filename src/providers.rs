use crate::api::{download_track_mp3, stream_ym_track_mp3};
use crate::audio::{has_valid_audio_magic, read_cached_mp3, save_cached_mp3, verify_decodable_bytes, StreamBuffer};
use crate::models::{app_data_dir, AlbumItem, ApiMsg, ArtistItem, ArtistProfile, LikedArtistItem, PlaylistEntry, PlaylistSource, TrackItem, TrackProvider};
use crate::ytmusic::{cdp_ws_call, download_ytm_audio, find_chromium_browser, local_cdp_http_client, stream_ytm_audio};
use std::io::Read;
use std::sync::Arc;
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

fn sc_http_client() -> reqwest::blocking::Client {
    static CL: OnceLock<crate::net_proxy::HotClient> = OnceLock::new();
    CL.get_or_init(|| {
        crate::net_proxy::HotClient::new(|b| {
            let mut b = b
                .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36")
                .connect_timeout(Duration::from_secs(7))
                .timeout(Duration::from_secs(20))
                .pool_max_idle_per_host(6);
            if crate::net_proxy::active_proxy_url().is_none() {
                b = b.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
            }
            b
        })
    })
    .get()
}

static SC_CLIENT_ID: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn sc_media_url_cache() -> &'static Mutex<std::collections::HashMap<String, (String, std::time::Instant)>> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, (String, std::time::Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn get_cached_sc_media_url(track_id: &str) -> Option<String> {
    let mut map = sc_media_url_cache().lock().ok()?;
    let now = std::time::Instant::now();
    if let Some((u, exp)) = map.get(track_id) {
        if now < *exp {
            return Some(u.clone());
        }
    }
    map.remove(track_id);
    None
}

fn put_cached_sc_media_url(track_id: String, media_url: String) {
    if track_id.is_empty() || media_url.is_empty() {
        return;
    }
    if let Ok(mut map) = sc_media_url_cache().lock() {
        let now = std::time::Instant::now();
        if map.len() > 240 {
            map.retain(|_, (_, exp)| now < *exp);
        }
        map.insert(track_id, (media_url, now + Duration::from_secs(20 * 60)));
    }
}

fn evict_cached_sc_media_url(track_id: &str) {
    if let Ok(mut map) = sc_media_url_cache().lock() {
        map.remove(track_id);
    }
}

/// Прогревает client_id SoundCloud в фоне при запуске приложения, чтобы первый трек стартовал без задержки
pub fn spawn_warm_sc_client_id_bg() {
    static WARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if WARMED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let _ = get_sc_client_id();
    });
}

/// Фоновый предрезолв прямых медиа-ссылок SoundCloud для ближайших треков (мгновенный старт при переключении)
pub fn prefetch_sc_urls(tracks: Vec<(String, String)>) {
    if tracks.is_empty() {
        return;
    }
    static SC_PREF_TX: OnceLock<std::sync::mpsc::Sender<Vec<(String, String)>>> = OnceLock::new();
    let tx = SC_PREF_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<(String, String)>>();
        std::thread::spawn(move || {
            while let Ok(mut latest) = rx.recv() {
                std::thread::sleep(Duration::from_millis(120));
                while let Ok(newer) = rx.try_recv() {
                    latest = newer;
                }
                let todo: Vec<(String, String)> = latest
                    .into_iter()
                    .filter(|(id, hint)| {
                        id.starts_with("sc_")
                            && !hint.is_empty()
                            && get_cached_sc_media_url(id).is_none()
                            && crate::audio::cached_audio_path(id).is_none()
                    })
                    .take(3)
                    .collect();
                if todo.is_empty() {
                    continue;
                }
                std::thread::scope(|s| {
                    for (tid, hint) in &todo {
                        s.spawn(move || {
                            if let Ok(murl) = resolve_sc_transcoding_url(hint) {
                                put_cached_sc_media_url(tid.clone(), murl);
                            }
                        });
                    }
                });
            }
        });
        tx
    });
    let _ = tx.send(tracks);
}

static SC_CLIENT_ID_FETCH_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn sc_client_id_cache_path() -> std::path::PathBuf {
    app_data_dir().join("sc_client_id.txt")
}

pub fn invalidate_sc_client_id() {
    if let Some(lock) = SC_CLIENT_ID.get() {
        if let Ok(mut g) = lock.lock() {
            *g = None;
        }
    }
    let _ = std::fs::remove_file(sc_client_id_cache_path());
}

pub fn get_sc_client_id() -> Result<String, String> {
    let lock = SC_CLIENT_ID.get_or_init(|| Mutex::new(None));
    if let Ok(g) = lock.lock() {
        if let Some(cid) = g.clone() {
            return Ok(cid);
        }
    }
    let _fetch_guard = SC_CLIENT_ID_FETCH_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Ok(g) = lock.lock() {
        if let Some(cid) = g.clone() {
            return Ok(cid);
        }
    }
    // Быстрый дисковый кэш client_id (24 ч) — старт SoundCloud без парсинга 24 JS-файлов!
    let cache_p = sc_client_id_cache_path();
    if let Ok(meta) = std::fs::metadata(&cache_p) {
        let fresh = meta
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .map(|e| e < Duration::from_secs(24 * 3600))
            .unwrap_or(false);
        if fresh {
            if let Ok(saved) = std::fs::read_to_string(&cache_p) {
                let cand = saved.trim();
                if (28..=40).contains(&cand.len()) && cand.chars().all(|c| c.is_ascii_alphanumeric()) {
                    if let Ok(mut g) = lock.lock() {
                        *g = Some(cand.to_string());
                    }
                    return Ok(cand.to_string());
                }
            }
        }
    }
    let cl = sc_http_client();
    let sc_main = "https://soundcloud.com";
    let resp = cl
        .get(sc_main)
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .map_err(|e| format!("SC главная: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("SC главная HTTP {}", resp.status().as_u16()));
    }
    let html = resp.text().map_err(|e| format!("SC HTML: {}", e))?;

    let cdn_prefix = "https://a-v2.sndcdn.com/";
    let mut script_urls = Vec::new();
    for chunk in html.split(cdn_prefix).skip(1) {
        if let Some(end) = chunk.find(".js") {
            let tail = &chunk[..end];
            if tail.len() < 120 && !tail.contains('<') && !tail.contains('"') && !tail.contains('\'') {
                let full = format!("{}{}.js", cdn_prefix, tail);
                if !script_urls.contains(&full) {
                    script_urls.push(full);
                }
            }
        }
    }

    for url in script_urls.into_iter().rev().take(24) {
        if let Ok(js) = cl.get(&url).send().and_then(|r| r.text()) {
            for marker in ["client_id:\"", "client_id=\"", "client_id: \""] {
                if let Some(idx) = js.find(marker) {
                    let rest = &js[idx + marker.len()..];
                    if let Some(q_end) = rest.find('"') {
                        let cand = &rest[..q_end];
                        if (28..=40).contains(&cand.len())
                            && cand.chars().all(|c| c.is_ascii_alphanumeric())
                        {
                            if let Ok(mut g) = lock.lock() {
                                *g = Some(cand.to_string());
                            }
                            let _ = std::fs::write(sc_client_id_cache_path(), cand);
                            return Ok(cand.to_string());
                        }
                    }
                }
            }
        }
    }
    Err("SC: не удалось извлечь client_id из скриптов сайта".into())
}

fn collect_sc_transcodings(item: &Value) -> Vec<String> {
    let track_auth = item["track_authorization"].as_str().unwrap_or("");
    let mut scored: Vec<(u8, String)> = Vec::new();

    if let Some(tr_arr) = item["media"]["transcodings"].as_array() {
        for tr in tr_arr {
            let proto = tr["format"]["protocol"].as_str().unwrap_or("");
            let mime = tr["format"]["mime_type"].as_str().unwrap_or("");
            let Some(u) = tr["url"].as_str() else { continue };
            if u.is_empty() || proto.contains("encrypted") || tr["snipped"].as_bool() == Some(true) {
                continue;
            }
            let prio: u8 = if proto == "progressive" && mime.contains("mpeg") {
                0
            } else if proto == "hls" && mime.contains("mpeg") {
                1
            } else if proto == "progressive" {
                2
            } else if proto == "hls" && (mime.contains("mp4") || mime.contains("aac")) {
                3
            } else if proto == "hls" && !mime.contains("opus") {
                4
            } else {
                5
            };
            let full = if !track_auth.is_empty() && !u.contains("track_authorization=") {
                let sep = if u.contains('?') { '&' } else { '?' };
                format!("{}{}track_authorization={}", u, sep, track_auth)
            } else {
                u.to_string()
            };
            scored.push((prio, full));
        }
    }

    scored.sort_by_key(|(p, _)| *p);
    let mut out = Vec::new();
    for (_, u) in scored {
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

fn upgrade_sc_image(raw: &str) -> String {
    raw.replace("-large", "-t500x500")
        .replace("-t50x50", "-t500x500")
        .replace("-small", "-t500x500")
}

fn parse_sc_year(item: &Value) -> Option<u32> {
    let raw = item["release_date"]
        .as_str()
        .or_else(|| item["created_at"].as_str())?;
    let head = raw.get(..4)?;
    head.parse::<u32>().ok().filter(|&y| (1950..=2100).contains(&y))
}

fn parse_sc_track_obj(item: &Value) -> Option<TrackItem> {
    let id_num = item["id"].as_u64()?;
    let title = item["title"].as_str().unwrap_or("SoundCloud Track").to_string();
    let artist = item["user"]["username"].as_str().unwrap_or("SC Artist").to_string();
    let artist_id = item["user"]["id"]
        .as_u64()
        .or_else(|| item["user_id"].as_u64())
        .map(|uid| format!("sc_u_{}", uid));
    let dur_ms = item["duration"].as_f64().unwrap_or(180_000.0).max(1000.0);
    let cover_url = item["artwork_url"]
        .as_str()
        .or_else(|| item["user"]["avatar_url"].as_str())
        .map(upgrade_sc_image);

    let transcodings = collect_sc_transcodings(item);
    let first_hint = transcodings.into_iter().next()?;

    let artists = vec![ArtistItem {
        id: artist_id.clone().unwrap_or_default(),
        name: artist.clone(),
    }];
    Some(TrackItem {
        id: format!("sc_{}", id_num),
        provider: TrackProvider::SoundCloud,
        title,
        artist,
        artist_id,
        artists,
        duration_sec: (dur_ms / 1000.0) as f32,
        liked: false,
        cover_url,
        stream_hint: Some(first_hint),
        local_path: None,
        album_id: None,
        album_title: None,
        playlist_item_id: None,
    })
}

pub fn search_soundcloud(query: &str) -> Result<Vec<TrackItem>, String> {
    let cl = sc_http_client();
    let web_search = "https://soundcloud.com/search/sounds";
    if let Ok(resp) = cl
        .get(web_search)
        .query(&[("q", query)])
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .send()
    {
        if let Ok(html) = resp.text() {
            if let Some(pos) = html.find("window.__sc_hydration = ") {
                let after = &html[pos + "window.__sc_hydration = ".len()..];
                if let Some(end) = after.find(";</script>") {
                    if let Ok(hyd) = serde_json::from_str::<Value>(&after[..end]) {
                        let mut out = Vec::new();
                        if let Some(arr) = hyd.as_array() {
                            for entry in arr {
                                if entry["hydratable"].as_str() == Some("search") {
                                    if let Some(col) = entry["data"]["collection"].as_array() {
                                        for item in col {
                                            if let Some(tr) = parse_sc_track_obj(item) {
                                                out.push(tr);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if !out.is_empty() {
                            return Ok(out);
                        }
                    }
                }
            }
        }
    }

    let api_search = "https://api-v2.soundcloud.com/search/tracks";
    for attempt in 0..2 {
        let cid = get_sc_client_id()?;
        let resp = cl
            .get(api_search)
            .query(&[("q", query), ("client_id", cid.as_str()), ("limit", "60")])
            .header("Origin", "https://soundcloud.com")
            .header("Referer", "https://soundcloud.com/")
            .send()
            .map_err(|e| format!("SC поиск: {}", e))?;
        if matches!(resp.status().as_u16(), 401 | 403) && attempt == 0 {
            invalidate_sc_client_id();
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("SC поиск HTTP {}", resp.status().as_u16()));
        }
        let v: Value = resp.json().map_err(|e| format!("SC поиск JSON: {}", e))?;
        let mut out = Vec::new();
        if let Some(arr) = v["collection"].as_array() {
            for item in arr {
                if let Some(tr) = parse_sc_track_obj(item) {
                    out.push(tr);
                }
            }
        }
        return Ok(out);
    }
    Err("SC: ошибка авторизации client_id".into())
}

fn sc_api_get_json(url: &str, extra_params: &[(&str, &str)]) -> Result<Value, String> {
    let cl = sc_http_client();
    for attempt in 0..2 {
        let cid = get_sc_client_id()?;
        let mut params: Vec<(&str, &str)> = Vec::with_capacity(extra_params.len() + 1);
        params.extend_from_slice(extra_params);
        if !url.contains("client_id=") {
            params.push(("client_id", cid.as_str()));
        }

        let resp = cl
            .get(url)
            .query(&params)
            .header("Origin", "https://soundcloud.com")
            .header("Referer", "https://soundcloud.com/")
            .send()
            .map_err(|e| format!("SC API: {}", e))?;
        let code = resp.status().as_u16();
        if matches!(code, 401 | 403) && attempt == 0 {
            invalidate_sc_client_id();
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("SC API HTTP {}", code));
        }
        return resp.json::<Value>().map_err(|e| format!("SC API JSON: {}", e));
    }
    Err("SC: ошибка авторизации client_id".into())
}

fn sc_api_get_collection_paginated(
    url: &str,
    initial_params: &[(&str, &str)],
    max_pages: usize,
) -> Vec<Value> {
    let mut out = Vec::new();
    let mut cur_url = url.to_string();
    let mut first = true;
    for _ in 0..max_pages {
        let params: &[(&str, &str)] = if first { initial_params } else { &[] };
        first = false;
        let Ok(v) = sc_api_get_json(&cur_url, params) else {
            break;
        };
        let Some(arr) = v["collection"].as_array() else {
            break;
        };
        if arr.is_empty() {
            break;
        }
        out.extend(arr.iter().cloned());
        let Some(next) = v["next_href"].as_str().map(str::trim) else {
            break;
        };
        if next.is_empty() || next == cur_url || !next.starts_with("https://api-v2.soundcloud.com/") {
            break;
        }
        cur_url = next.to_string();
    }
    out
}

pub fn search_soundcloud_all(query: &str) -> Result<(Vec<ArtistItem>, Vec<TrackItem>), String> {
    let (users_res, tracks_res) = std::thread::scope(|s| {
        let h_users = s.spawn(|| {
            sc_api_get_json(
                "https://api-v2.soundcloud.com/search/users",
                &[("q", query), ("limit", "10")],
            )
        });
        let h_tracks = s.spawn(|| search_soundcloud(query));
        (
            h_users.join().ok().and_then(|r| r.ok()),
            h_tracks.join().map_err(|_| "SC поток поиска упал".to_string()).and_then(|r| r),
        )
    });

    let tracks = tracks_res?;
    let mut artists: Vec<ArtistItem> = Vec::new();
    if let Some(uv) = users_res {
        if let Some(arr) = uv["collection"].as_array() {
            for u in arr.iter().take(10) {
                if let (Some(uid), Some(name)) = (u["id"].as_u64(), u["username"].as_str()) {
                    let id = format!("sc_u_{}", uid);
                    if !artists.iter().any(|a| a.id == id) {
                        artists.push(ArtistItem { id, name: name.to_string() });
                    }
                }
            }
        }
    }
    if artists.is_empty() {
        for tr in &tracks {
            if let Some(aid) = &tr.artist_id {
                if !artists.iter().any(|a| &a.id == aid) {
                    artists.push(ArtistItem {
                        id: aid.clone(),
                        name: tr.artist.clone(),
                    });
                }
            }
            if artists.len() >= 10 {
                break;
            }
        }
    }
    Ok((artists, tracks))
}

fn parse_sc_album_obj(item: &Value, fallback_artist: &str) -> Option<AlbumItem> {
    let pid = item["id"].as_u64()?;
    let title = item["title"].as_str()?.trim().to_string();
    if title.is_empty() {
        return None;
    }
    let artist = item["user"]["username"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_artist)
        .to_string();
    let year = parse_sc_year(item);
    let cover_url = item["artwork_url"]
        .as_str()
        .or_else(|| {
            item["tracks"]
                .as_array()
                .and_then(|arr| arr.iter().find_map(|t| t["artwork_url"].as_str()))
        })
        .or_else(|| item["user"]["avatar_url"].as_str())
        .map(upgrade_sc_image);

    let kind = item["set_type"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .or_else(|| {
            if item["is_album"].as_bool() == Some(true) {
                Some("album".to_string())
            } else {
                Some("single".to_string())
            }
        });
    Some(AlbumItem {
        id: format!("sc_pl_{}", pid),
        title,
        artist,
        year,
        cover_url,
        kind,
    })
}

pub fn fetch_sc_artist_profile(
    artist_id: Option<&str>,
    fallback_name: &str,
) -> Result<ArtistProfile, String> {
    // 1. Определяем числовой user_id
    let (uid_str, preloaded_user): (String, Option<Value>) =
        if let Some(raw_id) = artist_id.and_then(|s| s.strip_prefix("sc_u_")) {
            if !raw_id.is_empty() && raw_id.chars().all(|c| c.is_ascii_digit()) {
                (raw_id.to_string(), None)
            } else {
                (String::new(), None)
            }
        } else {
            (String::new(), None)
        };

    let (uid, mut user_val) = if !uid_str.is_empty() {
        (uid_str, preloaded_user)
    } else {
        let sv = sc_api_get_json(
            "https://api-v2.soundcloud.com/search/users",
            &[("q", fallback_name), ("limit", "6")],
        )?;
        let arr = sv["collection"]
            .as_array()
            .ok_or_else(|| format!("SC: исполнитель «{}» не найден", fallback_name))?;
        let low_q = fallback_name.trim().to_lowercase();
        let chosen = arr
            .iter()
            .find(|u| u["username"].as_str().map(|s| s.trim().to_lowercase() == low_q).unwrap_or(false))
            .or_else(|| arr.first())
            .ok_or_else(|| format!("SC: исполнитель «{}» не найден", fallback_name))?;
        let uid_num = chosen["id"]
            .as_u64()
            .ok_or_else(|| "SC: некорректный ID артиста".to_string())?;
        (uid_num.to_string(), Some(chosen.clone()))
    };

    let user_ep = format!("https://api-v2.soundcloud.com/users/{}", uid);
    let top_ep = format!("https://api-v2.soundcloud.com/users/{}/toptracks", uid);
    let all_tracks_ep = format!("https://api-v2.soundcloud.com/users/{}/tracks", uid);
    let albums_ep = format!("https://api-v2.soundcloud.com/users/{}/albums", uid);
    let pl_ep = format!("https://api-v2.soundcloud.com/users/{}/playlists_without_albums", uid);

    let (u_res, top_items, mut all_items, alb_items, pl_items) = std::thread::scope(|s| {
        let h_u = s.spawn(|| {
            if user_val.is_none() {
                sc_api_get_json(&user_ep, &[]).ok()
            } else {
                None
            }
        });
        let h_top = s.spawn(|| sc_api_get_collection_paginated(&top_ep, &[("limit", "200")], 3));
        let h_all = s.spawn(|| sc_api_get_collection_paginated(&all_tracks_ep, &[("limit", "200")], 25));
        let h_alb = s.spawn(|| sc_api_get_collection_paginated(&albums_ep, &[("limit", "200")], 15));
        let h_pl = s.spawn(|| sc_api_get_collection_paginated(&pl_ep, &[("limit", "200")], 10));
        (
            h_u.join().ok().flatten(),
            h_top.join().unwrap_or_default(),
            h_all.join().unwrap_or_default(),
            h_alb.join().unwrap_or_default(),
            h_pl.join().unwrap_or_default(),
        )
    });

    if let Some(u) = u_res {
        user_val = Some(u);
    }
    let user_obj = user_val.unwrap_or(Value::Null);
    let name = user_obj["username"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_name)
        .to_string();
    let avatar_url = user_obj["avatar_url"].as_str().map(upgrade_sc_image);
    let likes_or_followers = user_obj["followers_count"].as_u64().filter(|&n| n > 0);

    all_items.sort_by(|a, b| {
        let pa = a["playback_count"].as_u64().unwrap_or(0);
        let pb = b["playback_count"].as_u64().unwrap_or(0);
        pb.cmp(&pa)
    });

    let mut popular_tracks = Vec::with_capacity(top_items.len() + all_items.len());
    let mut seen_tids: std::collections::HashSet<String> =
        std::collections::HashSet::with_capacity(top_items.len() + all_items.len());
    let mut plays_sum: u64 = 0;
    for item in top_items.iter().chain(all_items.iter()) {
        if let Some(tr) = parse_sc_track_obj(item) {
            if seen_tids.insert(tr.id.clone()) {
                plays_sum = plays_sum.saturating_add(item["playback_count"].as_u64().unwrap_or(0));
                popular_tracks.push(tr);
            }
        }
    }

    let mut albums = Vec::with_capacity(alb_items.len() + pl_items.len());
    let mut seen_aids: std::collections::HashSet<String> =
        std::collections::HashSet::with_capacity(alb_items.len() + pl_items.len());
    for item in alb_items.iter().chain(pl_items.iter()) {
        if let Some(al) = parse_sc_album_obj(item, &name) {
            if seen_aids.insert(al.id.clone()) {
                albums.push(al);
            }
        }
    }

    Ok(ArtistProfile {
        id: format!("sc_u_{}", uid),
        provider: TrackProvider::SoundCloud,
        name,
        avatar_url,
        monthly_listeners: None,
        total_plays: if plays_sum > 0 { Some(plays_sum) } else { None },
        likes_or_followers,
        albums,
        popular_tracks,
    })
}

pub fn fetch_sc_album_tracks(playlist_id_raw: &str) -> Result<Vec<TrackItem>, String> {
    let pid = playlist_id_raw.strip_prefix("sc_pl_").unwrap_or(playlist_id_raw);
    let url = format!("https://api-v2.soundcloud.com/playlists/{}", pid);
    let v = sc_api_get_json(&url, &[])?;

    let Some(arr) = v["tracks"].as_array() else {
        return Ok(Vec::new());
    };

    // SoundCloud часто отдаёт полные объекты только для первых ~5 треков альбома, а остальные — как { "id": 12345 }
    let mut ordered_ids: Vec<u64> = Vec::with_capacity(arr.len());
    let mut full_map: std::collections::HashMap<u64, TrackItem> = std::collections::HashMap::new();
    let mut missing_ids: Vec<u64> = Vec::new();

    for item in arr {
        let Some(tid) = item["id"].as_u64() else { continue };
        ordered_ids.push(tid);
        if let Some(tr) = parse_sc_track_obj(item) {
            full_map.insert(tid, tr);
        } else {
            missing_ids.push(tid);
        }
    }

    for chunk in missing_ids.chunks(40) {
        let csv = chunk
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        if let Ok(tv) = sc_api_get_json("https://api-v2.soundcloud.com/tracks", &[("ids", csv.as_str())]) {
            if let Some(t_arr) = tv.as_array() {
                for item in t_arr {
                    if let (Some(tid), Some(tr)) = (item["id"].as_u64(), parse_sc_track_obj(item)) {
                        full_map.insert(tid, tr);
                    }
                }
            }
        }
    }

    let mut out = Vec::with_capacity(ordered_ids.len());
    for tid in ordered_ids {
        if let Some(tr) = full_map.remove(&tid) {
            out.push(tr);
        }
    }
    Ok(out)
}

pub fn download_hls_or_direct(
    client: &reqwest::blocking::Client,
    media_url: &str,
) -> Result<Vec<u8>, String> {
    if !media_url.contains(".m3u8") {
        let b = client
            .get(media_url)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.bytes())
            .map_err(|e| format!("SC direct: {}", e))?;
        return Ok(b.to_vec());
    }
    let m3u_text = client
        .get(media_url)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.text())
        .map_err(|e| format!("SC HLS m3u8: {}", e))?;

    if m3u_text.contains("#EXT-X-KEY") && !m3u_text.contains("METHOD=NONE") {
        return Err("SC поток защищён шифрованием".into());
    }

    let base_prefix = media_url.rsplit_once('/').map(|(b, _)| b).unwrap_or("");
    let resolve_rel = |u: &str| -> String {
        if u.starts_with("http://") || u.starts_with("https://") {
            u.to_string()
        } else {
            format!("{}/{}", base_prefix, u.trim_start_matches('/'))
        }
    };

    let mut seg_urls: Vec<String> = Vec::new();
    // Для fMP4/CMAF HLS (SoundCloud AAC) обязателен init-сегмент из #EXT-X-MAP:URI="..." (ftyp + moov)
    for line in m3u_text.lines().map(str::trim) {
        if line.starts_with("#EXT-X-MAP:") {
            if let Some(pos) = line.find("URI=\"") {
                let rest = &line[pos + 5..];
                if let Some(end) = rest.find('"') {
                    let init_uri = &rest[..end];
                    if !init_uri.is_empty() {
                        seg_urls.push(resolve_rel(init_uri));
                    }
                }
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            seg_urls.push(resolve_rel(line));
        }
    }

    let mut combined = Vec::with_capacity(3 * 1024 * 1024);
    for chunk in seg_urls.chunks(6) {
        let parts: Vec<Option<Vec<u8>>> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|url| {
                    s.spawn(move || {
                        client
                            .get(url)
                            .send()
                            .ok()?
                            .error_for_status()
                            .ok()?
                            .bytes()
                            .ok()
                            .map(|b| b.to_vec())
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        for seg_bytes in parts.into_iter().flatten() {
            combined.extend_from_slice(&seg_bytes);
        }
    }

    if combined.len() < 8192 {
        return Err("SC поток HLS пуст или защищён шифрованием".into());
    }
    Ok(combined)
}

fn fetch_fresh_sc_transcodings(track_id_num: &str) -> Result<Vec<String>, String> {
    let cl = sc_http_client();
    let api_url = format!("https://api-v2.soundcloud.com/tracks/{}", track_id_num);
    for attempt in 0..2 {
        let cid = get_sc_client_id()?;
        let resp = cl
            .get(&api_url)
            .query(&[("client_id", cid.as_str())])
            .header("Origin", "https://soundcloud.com")
            .header("Referer", "https://soundcloud.com/")
            .send()
            .map_err(|e| format!("SC track info: {}", e))?;
        if matches!(resp.status().as_u16(), 401 | 403) && attempt == 0 {
            invalidate_sc_client_id();
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("SC track HTTP {}", resp.status().as_u16()));
        }
        let v: Value = resp.json().map_err(|e| format!("SC track JSON: {}", e))?;
        let list = collect_sc_transcodings(&v);
        if !list.is_empty() {
            return Ok(list);
        }
        return Err("SC: у трека нет доступных потоков".into());
    }
    Err("SC: ошибка client_id при обновлении трека".into())
}

fn resolve_sc_transcoding_url(trans_url: &str) -> Result<String, String> {
    let sep = if trans_url.contains('?') { "&" } else { "?" };
    let mut last_err = String::from("SC resolve: пустой ответ");

    for attempt in 0..2 {
        let cid = get_sc_client_id()?;
        let resolve_url = format!("{}{}client_id={}", trans_url, sep, cid);
        let resp = sc_http_client()
            .get(&resolve_url)
            .header("Origin", "https://soundcloud.com")
            .header("Referer", "https://soundcloud.com/")
            .send()
            .map_err(|e| format!("SC resolve: {}", e))?;
        let code = resp.status().as_u16();
        if matches!(code, 401 | 403) && attempt == 0 {
            last_err = format!("SC resolve HTTP {}", code);
            invalidate_sc_client_id();
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("SC resolve HTTP {}", code));
        }
        let v: Value = resp.json().map_err(|e| format!("SC resolve JSON: {}", e))?;
        if let Some(u) = v["url"].as_str() {
            if !u.is_empty() {
                return Ok(u.to_string());
            }
        }
        break;
    }
    Err(last_err)
}

fn download_soundcloud_audio(track: &TrackItem) -> Result<Vec<u8>, String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(hint) = &track.stream_hint {
        if !hint.is_empty() {
            candidates.push(hint.clone());
        }
    }

    let mut last_err = String::from("SC: нет доступного потока");

    // 1. Сначала пробуем сохранённую ссылку из поиска
    for trans_url in &candidates {
        match resolve_sc_transcoding_url(trans_url) {
            Ok(media_url) => match download_hls_or_direct(&sc_http_client(), &media_url) {
                Ok(raw) => match verify_decodable_bytes(raw) {
                    Ok(valid) => return Ok(valid),
                    Err(e) => last_err = format!("SC {}", e),
                },
                Err(e) => last_err = e,
            },
            Err(e) => last_err = e,
        }
    }

    // 2. Если получили 404/403 (устаревший transcoding или track_authorization) —
    // переспрашиваем свежие метаданные трека напрямую по API и пробуем все форматы (progressive/HLS)
    if let Some(id_num) = track.id.strip_prefix("sc_") {
        if let Ok(fresh_list) = fetch_fresh_sc_transcodings(id_num) {
            for trans_url in fresh_list {
                if candidates.contains(&trans_url) {
                    continue;
                }
                match resolve_sc_transcoding_url(&trans_url) {
                    Ok(media_url) => match download_hls_or_direct(&sc_http_client(), &media_url) {
                        Ok(raw) => match verify_decodable_bytes(raw) {
                            Ok(valid) => return Ok(valid),
                            Err(e) => last_err = format!("SC {}", e),
                        },
                        Err(e) => last_err = e,
                    },
                    Err(e) => last_err = e,
                }
            }
        }
    }

    Err(last_err)
}

pub fn download_any_track_bytes(
    track: &TrackItem,
    ym_token: &str,
    ytm_cookie: &str,
) -> Result<Vec<u8>, String> {
    if let Some(cached) = read_cached_mp3(&track.id) {
        return Ok(cached);
    }
    let bytes = match track.provider {
        TrackProvider::Yandex => download_track_mp3(ym_token, &track.id)?,
        TrackProvider::YouTubeMusic => download_ytm_audio(&track.id, ytm_cookie)?,
        TrackProvider::SoundCloud => {
            let b = download_soundcloud_audio(track)?;
            save_cached_mp3(&track.id, &b);
            b
        }
        TrackProvider::Local => return Err("Локальный файл читается напрямую".into()),
    };
    Ok(bytes)
}


fn stream_sc_media_url<F: FnOnce(Option<String>)>(
    media_url: &str,
    buf: &Arc<StreamBuffer>,
    ready_cb: &mut Option<F>,
) -> Result<(), String> {
    let client = sc_http_client();
    if !media_url.contains(".m3u8") {
        let mut resp = client
            .get(media_url)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("SC stream: {}", e))?;
        buf.set_total_len(resp.content_length());
        let mut chunk = [0u8; 32 * 1024];
        loop {
            if buf.is_cancelled() {
                return Ok(());
            }
            match resp.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    buf.push(&chunk[..n]);
                    if ready_cb.is_some() && buf.buffered_len() >= 48 * 1024 {
                        if let Some(cb) = ready_cb.take() {
                            cb(Some("mp3".to_string()));
                        }
                    }
                }
                Err(e) => {
                    buf.fail(e.to_string());
                    return Err(format!("SC stream read: {}", e));
                }
            }
        }
        buf.finish();
        if let Some(cb) = ready_cb.take() {
            if buf.buffered_len() > 8192 {
                cb(Some("mp3".to_string()));
            } else {
                return Err("SC поток пуст".into());
            }
        }
        return Ok(());
    }

    // HLS (.m3u8): качаем init-сегмент + первые сегменты для быстрого старта, остальное догружаем фоном
    let m3u_text = client
        .get(media_url)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.text())
        .map_err(|e| format!("SC HLS m3u8: {}", e))?;

    if m3u_text.contains("#EXT-X-KEY") && !m3u_text.contains("METHOD=NONE") {
        return Err("SC поток защищён шифрованием".into());
    }

    let base_prefix = media_url.rsplit_once('/').map(|(b, _)| b).unwrap_or("");
    let resolve_rel = |u: &str| -> String {
        if u.starts_with("http://") || u.starts_with("https://") {
            u.to_string()
        } else {
            format!("{}/{}", base_prefix, u.trim_start_matches('/'))
        }
    };

    let mut seg_urls: Vec<String> = Vec::new();
    for line in m3u_text.lines().map(str::trim) {
        if line.starts_with("#EXT-X-MAP:") {
            if let Some(pos) = line.find("URI=\"") {
                let rest = &line[pos + 5..];
                if let Some(end) = rest.find('"') {
                    let init_uri = &rest[..end];
                    if !init_uri.is_empty() {
                        seg_urls.push(resolve_rel(init_uri));
                    }
                }
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            seg_urls.push(resolve_rel(line));
        }
    }
    if seg_urls.is_empty() {
        return Err("SC HLS пустой плейлист".into());
    }

    let has_init_map = m3u_text.contains("#EXT-X-MAP:");
    let hls_ext: Option<String> = if has_init_map
        || media_url.contains("mp4")
        || media_url.contains("aac")
        || seg_urls.first().map(|u| u.contains(".m4s") || u.contains(".mp4")).unwrap_or(false)
    {
        Some("m4a".to_string())
    } else {
        Some("mp3".to_string())
    };
    let first_batch_n = if has_init_map { 2.min(seg_urls.len()) } else { 1.min(seg_urls.len()) };
    let mut checked_magic = false;
    let mut offset = 0usize;

    while offset < seg_urls.len() {
        if buf.is_cancelled() {
            return Ok(());
        }
        // Первый мини-батч (1-2 сегмента) для мгновенного старта звука, затем 6 сегментов параллельно!
        let step = if offset == 0 { first_batch_n } else { 6 };
        let end = (offset + step).min(seg_urls.len());
        let chunk = &seg_urls[offset..end];
        offset = end;

        let client_ref = &client;
        let parts: Vec<Option<Vec<u8>>> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|url| {
                    s.spawn(move || {
                        if buf.is_cancelled() {
                            return None;
                        }
                        client_ref
                            .get(url)
                            .send()
                            .ok()?
                            .error_for_status()
                            .ok()?
                            .bytes()
                            .ok()
                            .map(|b| b.to_vec())
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        for seg_bytes in parts.into_iter().flatten() {
            if !checked_magic {
                checked_magic = true;
                if !has_valid_audio_magic(&seg_bytes) {
                    return Err("SC HLS неподдерживаемый формат".into());
                }
            }
            buf.push(&seg_bytes);
        }
        if ready_cb.is_some() && buf.buffered_len() >= 40 * 1024 {
            if let Some(cb) = ready_cb.take() {
                cb(hls_ext.clone());
            }
        }
    }

    buf.finish();
    if let Some(cb) = ready_cb.take() {
        if buf.buffered_len() > 8192 {
            cb(hls_ext);
        } else {
            return Err("SC поток HLS пуст".into());
        }
    }
    Ok(())
}

pub fn stream_soundcloud_audio<F: FnOnce(Option<String>)>(
    track: &TrackItem,
    buf: &Arc<StreamBuffer>,
    on_ready: F,
) -> Result<Option<Vec<u8>>, String> {
    let t0 = std::time::Instant::now();
    let mut ready_cb = Some(on_ready);

    // 1. Мгновенный старт по предзагруженной прямой media_url (0ms на резолв!)
    if let Some(cached_url) = get_cached_sc_media_url(&track.id) {
        crate::models::dev_log("SC", format!("{} URL cache HIT (0ms)", track.id));
        if stream_sc_media_url(&cached_url, buf, &mut ready_cb).is_ok() {
            buf.save_to_cache_if_finished(&track.id, 60 * 1024 * 1024);
            return Ok(None);
        }
        if buf.is_cancelled() {
            return Ok(None);
        }
        if ready_cb.is_none() {
            return Err("SC поток прервался".into());
        }
        evict_cached_sc_media_url(&track.id);
    }

    // 2. Резолв по сохранённому stream_hint -> сразу потоковый старт
    if let Some(hint) = track.stream_hint.as_deref().filter(|s| !s.is_empty()) {
        if let Ok(media_url) = resolve_sc_transcoding_url(hint) {
            crate::models::dev_log("SC", format!("{} transcoding resolved in {}ms", track.id, t0.elapsed().as_millis()));
            put_cached_sc_media_url(track.id.clone(), media_url.clone());
            if stream_sc_media_url(&media_url, buf, &mut ready_cb).is_ok() {
                buf.save_to_cache_if_finished(&track.id, 60 * 1024 * 1024);
                return Ok(None);
            }
            if buf.is_cancelled() {
                return Ok(None);
            }
            if ready_cb.is_none() {
                return Err("SC поток прервался".into());
            }
            evict_cached_sc_media_url(&track.id);
        }
    }

    // 3. Если hint устарел — берём свежие transcodings и ТОЖЕ стримим, не дожидаясь полного файла!
    if let Some(id_num) = track.id.strip_prefix("sc_") {
        if let Ok(fresh_list) = fetch_fresh_sc_transcodings(id_num) {
            for trans_url in fresh_list.into_iter().take(2) {
                if buf.is_cancelled() {
                    return Ok(None);
                }
                if let Ok(media_url) = resolve_sc_transcoding_url(&trans_url) {
                    put_cached_sc_media_url(track.id.clone(), media_url.clone());
                    if stream_sc_media_url(&media_url, buf, &mut ready_cb).is_ok() {
                        buf.save_to_cache_if_finished(&track.id, 60 * 1024 * 1024);
                        return Ok(None);
                    }
                    if buf.is_cancelled() {
                        return Ok(None);
                    }
                    if ready_cb.is_none() {
                        return Err("SC поток прервался".into());
                    }
                    evict_cached_sc_media_url(&track.id);
                }
            }
        }
    }

    // 4. Крайний резерв: полная загрузка
    let bytes = download_soundcloud_audio(track)?;
    save_cached_mp3(&track.id, &bytes);
    Ok(Some(bytes))
}

/// Мгновенный потоковый старт трека любого провайдера.
/// Если стриминг сработал — вызывает `on_ready(ext_hint)` после первых ~160–512 КБ и возвращает `Ok(None)`.
/// Если потребовался резервный полный буфер — возвращает `Ok(Some(bytes))`.
pub fn stream_any_track<F: FnOnce(Option<String>)>(
    track: &TrackItem,
    ym_token: &str,
    ytm_cookie: &str,
    buf: &Arc<StreamBuffer>,
    on_ready: F,
) -> Result<Option<Vec<u8>>, String> {
    if let Some(cached) = read_cached_mp3(&track.id) {
        return Ok(Some(cached));
    }
    match track.provider {
        TrackProvider::Yandex => {
            stream_ym_track_mp3(ym_token, &track.id, buf, on_ready)?;
            Ok(None)
        }
        TrackProvider::YouTubeMusic => stream_ytm_audio(&track.id, ytm_cookie, buf, on_ready),
        TrackProvider::SoundCloud => stream_soundcloud_audio(track, buf, on_ready),
        TrackProvider::Local => Err("Локальный файл читается напрямую".into()),
    }
}
pub fn fetch_sc_related_tracks(track_id_raw: &str, limit: usize) -> Result<Vec<TrackItem>, String> {
    let tid = track_id_raw.strip_prefix("sc_").unwrap_or(track_id_raw).trim();
    if tid.is_empty() || !tid.chars().all(|c| c.is_ascii_digit()) {
        return Err("SC: некорректный ID трека для радио".into());
    }
    let lim = limit.clamp(8, 35).to_string();
    let url = format!("https://api-v2.soundcloud.com/tracks/{}/related", tid);
    let v = sc_api_get_json(&url, &[("limit", lim.as_str())])?;
    let mut out = Vec::new();
    if let Some(arr) = v["collection"].as_array() {
        for item in arr {
            if let Some(tr) = parse_sc_track_obj(item) {
                if !out.iter().any(|x: &TrackItem| x.id == tr.id) {
                    out.push(tr);
                }
            }
        }
    }
    Ok(out)
}

pub fn fetch_sc_wave_batch(
    station: &str,
    seed_tracks: &[TrackItem],
    seen_ids: &[String],
) -> Result<Vec<TrackItem>, String> {
    fn push_unique(out: &mut Vec<TrackItem>, list: Vec<TrackItem>) {
        for tr in list {
            if !out.iter().any(|x| x.id == tr.id) {
                out.push(tr);
            }
        }
    }
    let mut out: Vec<TrackItem> = Vec::new();

    if let Some(tid) = station.strip_prefix("sc:track:") {
        if let Ok(rel) = fetch_sc_related_tracks(tid, 24) {
            push_unique(&mut out, rel);
        }
    } else if let Some(rest) = station.strip_prefix("sc:artist:") {
        let (aid_part, name_part) = rest.split_once('|').unwrap_or((rest, rest));
        let aid_opt = if aid_part.is_empty() { None } else { Some(aid_part) };
        if let Ok(prof) = fetch_sc_artist_profile(aid_opt, name_part) {
            let first_seed = prof.popular_tracks.first().map(|t| t.id.clone());
            push_unique(&mut out, prof.popular_tracks);
            if let Some(sid) = first_seed {
                if let Ok(rel) = fetch_sc_related_tracks(&sid, 18) {
                    push_unique(&mut out, rel);
                }
            }
        }
    } else if let Some(tag) = station.strip_prefix("sc:tag:") {
        let query = match tag {
            "phonk" => "phonk drift",
            "electronic" => "electronic house techno",
            "hiphop" => "underground hip hop rap",
            "ambient" => "ambient chillwave atmospheric",
            "dnb" => "drum and bass liquid dnb",
            "indie" => "indie rock shoegaze",
            "lofi" => "lofi chill beats",
            other => other,
        };
        if let Ok(found) = search_soundcloud(query) {
            if let Some(seed) = found.iter().find(|t| !seen_ids.contains(&t.id)).or_else(|| found.first()) {
                let sid = seed.id.clone();
                if let Ok(rel) = fetch_sc_related_tracks(&sid, 18) {
                    push_unique(&mut out, rel);
                }
            }
            push_unique(&mut out, found);
        }
    } else {
        let sc_seeds: Vec<&TrackItem> = seed_tracks
            .iter()
            .filter(|t| t.provider == TrackProvider::SoundCloud)
            .collect();
        if !sc_seeds.is_empty() {
            let idx = (seen_ids.len() + sc_seeds.len() / 2) % sc_seeds.len();
            let chosen = sc_seeds[idx];
            if let Ok(rel) = fetch_sc_related_tracks(&chosen.id, 24) {
                push_unique(&mut out, rel);
            }
            if out.len() < 8 && sc_seeds.len() > 1 {
                let alt = sc_seeds[(idx + 1) % sc_seeds.len()];
                if let Ok(rel2) = fetch_sc_related_tracks(&alt.id, 16) {
                    push_unique(&mut out, rel2);
                }
            }
        } else {
            let fallback_queries = [
                "electronic wave chill",
                "underground rap beats",
                "ambient synthwave",
                "phonk remix",
            ];
            let q = fallback_queries[seen_ids.len() % fallback_queries.len()];
            if let Ok(found) = search_soundcloud(q) {
                push_unique(&mut out, found);
            }
        }
    }

    if out.is_empty() {
        return Err("SoundCloud: не удалось подобрать треки для потока".into());
    }

    let mut fresh: Vec<TrackItem> = Vec::new();
    let mut old: Vec<TrackItem> = Vec::new();
    for tr in out {
        if seen_ids.contains(&tr.id) {
            old.push(tr);
        } else {
            fresh.push(tr);
        }
    }
    fresh.extend(old);
    Ok(fresh)
}

// ============================================================================
// Авторизация аккаунта SoundCloud (1 клик через браузер CDP + ручной oauth_token)
// ============================================================================

pub fn clean_sc_oauth_token(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("OAuth ")
        .or_else(|| trimmed.strip_prefix("oauth "))
        .or_else(|| trimmed.strip_prefix("Bearer "))
        .unwrap_or(trimmed)
        .trim();
    if let Some(pos) = stripped.find("oauth_token=") {
        let rest = &stripped[pos + "oauth_token=".len()..];
        let end = rest.find(';').unwrap_or(rest.len());
        return rest[..end].trim().trim_matches('"').to_string();
    }
    let cleaned = stripped.trim_matches('"').replace("%2D", "-").replace("%2d", "-");
    cleaned
}

pub fn sc_login_profile_dir() -> std::path::PathBuf {
    app_data_dir().join("sc_login_profile")
}

pub fn clear_sc_login_profile() {
    let _ = std::fs::remove_dir_all(sc_login_profile_dir());
}

fn sc_auth_get_json(token: &str, url: &str, extra_params: &[(&str, &str)]) -> Result<Value, String> {
    let clean = clean_sc_oauth_token(token);
    if clean.is_empty() {
        return Err("Пустой OAuth-токен SoundCloud".into());
    }
    let cl = sc_http_client();
    let auth_hdr = format!("OAuth {}", clean);
    for attempt in 0..2 {
        let cid = get_sc_client_id()?;
        let mut params: Vec<(&str, &str)> = Vec::with_capacity(extra_params.len() + 1);
        params.extend_from_slice(extra_params);
        if !url.contains("client_id=") {
            params.push(("client_id", cid.as_str()));
        }

        let resp = cl
            .get(url)
            .query(&params)
            .header("Authorization", &auth_hdr)
            .header("Origin", "https://soundcloud.com")
            .header("Referer", "https://soundcloud.com/")
            .send()
            .map_err(|e| format!("SC Auth API: {}", e))?;
        let code = resp.status().as_u16();
        if code == 401 {
            return Err("Недействительный или истёкший токен SoundCloud".into());
        }
        if code == 403 && attempt == 0 {
            invalidate_sc_client_id();
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("SC Auth API HTTP {}", code));
        }
        return resp.json::<Value>().map_err(|e| format!("SC Auth JSON: {}", e));
    }
    Err("SC: ошибка client_id при авторизованном запросе".into())
}

fn sc_auth_get_collection_paginated(
    token: &str,
    url: &str,
    initial_params: &[(&str, &str)],
    max_pages: usize,
) -> Vec<Value> {
    let mut out = Vec::new();
    let mut cur_url = url.to_string();
    let mut first = true;
    for _ in 0..max_pages {
        let params: &[(&str, &str)] = if first { initial_params } else { &[] };
        first = false;
        let Ok(v) = sc_auth_get_json(token, &cur_url, params) else {
            break;
        };
        let Some(arr) = v["collection"].as_array() else {
            break;
        };
        if arr.is_empty() {
            break;
        }
        out.extend(arr.iter().cloned());
        let Some(next) = v["next_href"].as_str().map(str::trim) else {
            break;
        };
        if next.is_empty() || next == cur_url || !next.starts_with("https://api-v2.soundcloud.com/") {
            break;
        }
        cur_url = next.to_string();
    }
    out
}

pub fn verify_sc_oauth_token(token: &str) -> Result<(u64, String), String> {
    let clean = clean_sc_oauth_token(token);
    if clean.len() < 12 {
        return Err("Вставьте корректный oauth_token SoundCloud".into());
    }
    let v = sc_auth_get_json(&clean, "https://api-v2.soundcloud.com/me", &[])?;
    let uid = v["id"]
        .as_u64()
        .ok_or_else(|| "Не удалось определить профиль SoundCloud".to_string())?;
    let username = v["username"]
        .as_str()
        .or_else(|| v["full_name"].as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("SoundCloud User")
        .to_string();
    Ok((uid, username))
}

fn cdp_poll_sc_oauth_token(port: u16) -> Option<(bool, String, String)> {
    let cl = local_cdp_http_client();
    let targets: Value = cl
        .get(format!("http://127.0.0.1:{}/json", port))
        .send()
        .ok()?
        .json()
        .ok()?;
    let arr = targets.as_array()?;

    let mut chosen_ws: Option<String> = None;
    let mut on_sc = false;
    for t in arr {
        if t["type"].as_str() != Some("page") {
            continue;
        }
        let url = t["url"].as_str().unwrap_or("");
        let ws = t["webSocketDebuggerUrl"].as_str().unwrap_or("");
        if ws.is_empty() {
            continue;
        }
        if url.contains("soundcloud.com") && !url.contains("/signin") {
            chosen_ws = Some(ws.to_string());
            on_sc = true;
            break;
        } else if chosen_ws.is_none() {
            chosen_ws = Some(ws.to_string());
        }
    }
    let ws_url = chosen_ws?;

    let resp = cdp_ws_call(&ws_url, r#"{"id":1,"method":"Storage.getCookies","params":{}}"#, 1)
        .or_else(|_| cdp_ws_call(&ws_url, r#"{"id":1,"method":"Network.getAllCookies","params":{}}"#, 1))
        .ok()?;

    let cookies = resp["result"]["cookies"].as_array()?;
    for c in cookies {
        let domain = c["domain"].as_str().unwrap_or("").trim_start_matches('.');
        if !(domain == "soundcloud.com" || domain.ends_with(".soundcloud.com")) {
            continue;
        }
        let name = c["name"].as_str().unwrap_or("");
        let val = c["value"].as_str().unwrap_or("").trim();
        if name == "oauth_token" && val.len() >= 12 {
            return Some((on_sc, val.to_string(), ws_url));
        }
    }
    None
}

pub fn spawn_sc_browser_login(
    tx: std::sync::mpsc::Sender<ApiMsg>,
    ctx: eframe::egui::Context,
    cancel: Arc<std::sync::atomic::AtomicBool>,
) {
    std::thread::spawn(move || {
        use std::sync::atomic::Ordering;
        use std::time::Instant;

        let Some(browser) = find_chromium_browser() else {
            let _ = tx.send(ApiMsg::ScBrowserLoginDone(Err(
                "Не найден Edge или Chrome. Используйте ручной ввод oauth_token.".into(),
            )));
            ctx.request_repaint();
            return;
        };

        let port = match std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()) {
            Ok(addr) => addr.port(),
            Err(e) => {
                let _ = tx.send(ApiMsg::ScBrowserLoginDone(Err(format!(
                    "Не удалось выделить порт: {}",
                    e
                ))));
                ctx.request_repaint();
                return;
            }
        };

        let profile_dir = sc_login_profile_dir();
        let _ = std::fs::create_dir_all(&profile_dir);

        let mut chrome_cmd = std::process::Command::new(&browser);
        chrome_cmd
            .arg("--app=https://soundcloud.com/signin")
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg(format!("--remote-debugging-port={}", port))
            .arg("--remote-allow-origins=*")
            .arg("--window-size=560,740")
            .arg("--no-first-run")
            .arg("--no-default-browser-check");
        if let Some(p) = crate::net_proxy::active_proxy_url_for_browser() {
            chrome_cmd.arg(format!("--proxy-server={}", p));
        }
        let mut child = match chrome_cmd.spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(ApiMsg::ScBrowserLoginDone(Err(format!(
                    "Не удалось открыть окно входа: {}",
                    e
                ))));
                ctx.request_repaint();
                return;
            }
        };

        let started = Instant::now();
        let mut last_verify_at = Instant::now() - Duration::from_secs(10);

        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
            if started.elapsed() > Duration::from_secs(240) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = tx.send(ApiMsg::ScBrowserLoginDone(Err(
                    "Время ожидания входа SoundCloud истекло.".into(),
                )));
                ctx.request_repaint();
                return;
            }
            if let Ok(Some(_)) = child.try_wait() {
                let _ = tx.send(ApiMsg::ScBrowserLoginDone(Err(
                    "Окно входа SoundCloud было закрыто до завершения авторизации.".into(),
                )));
                ctx.request_repaint();
                return;
            }

            if last_verify_at.elapsed() >= Duration::from_millis(1400) {
                if let Some((_on_sc, tok_str, ws_url)) = cdp_poll_sc_oauth_token(port) {
                    last_verify_at = Instant::now();
                    if let Ok((uid, username)) = verify_sc_oauth_token(&tok_str) {
                        let _ = cdp_ws_call(&ws_url, r#"{"id":2,"method":"Browser.close"}"#, 2);
                        std::thread::sleep(Duration::from_millis(180));
                        let _ = child.kill();
                        let _ = child.wait();
                        // Не удаляем sc_login_profile после входа — профиль чистится только по кнопке «Выйти»
                        let _ = tx.send(ApiMsg::ScBrowserLoginDone(Ok((uid, username, tok_str))));
                        ctx.request_repaint();
                        return;
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

fn parse_sc_playlist_entry(item: &Value) -> Option<PlaylistEntry> {
    let pl = item.get("playlist").unwrap_or(item);
    let pid = pl["id"].as_u64()?;
    let title = pl["title"].as_str()?.trim().to_string();
    if title.is_empty() {
        return None;
    }
    let owner = pl["user"]["username"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("SoundCloud");
    let cnt = pl["track_count"].as_u64().unwrap_or(0);
    let subtitle = if cnt > 0 {
        format!("{} · {} тр.", owner, cnt)
    } else {
        owner.to_string()
    };
    let cover_url = pl["artwork_url"]
        .as_str()
        .or_else(|| {
            pl["tracks"]
                .as_array()
                .and_then(|arr| arr.iter().find_map(|t| t["artwork_url"].as_str()))
        })
        .or_else(|| pl["user"]["avatar_url"].as_str())
        .map(upgrade_sc_image);
    Some(PlaylistEntry {
        title: title.clone(),
        subtitle,
        cover_url,
        source: PlaylistSource::ScPlaylist {
            id: format!("sc_pl_{}", pid),
            title,
        },
    })
}

pub fn fetch_sc_init(
    token: &str,
) -> Result<(u64, String, Vec<PlaylistEntry>, Vec<TrackItem>, Vec<LikedArtistItem>), String> {
    let clean = clean_sc_oauth_token(token);
    let mut last_err = String::new();
    let mut verified: Option<(u64, String)> = None;
    for attempt in 0..3 {
        match verify_sc_oauth_token(&clean) {
            Ok(pair) => {
                verified = Some(pair);
                break;
            }
            Err(e) => {
                let is_unauth = e.contains("Недействительный") || e.contains("401");
                last_err = e;
                if is_unauth || attempt == 2 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(650 * (attempt as u64 + 1)));
            }
        }
    }
    let (uid, username) = verified.ok_or(last_err)?;

    let likes_url = format!("https://api-v2.soundcloud.com/users/{}/track_likes", uid);
    let pls_url = format!("https://api-v2.soundcloud.com/users/{}/playlists/liked_and_owned", uid);
    let follow_url = format!("https://api-v2.soundcloud.com/users/{}/followings", uid);

    let (likes_arr, pls_arr, fol_arr) = std::thread::scope(|s| {
        let c1 = clean.as_str();
        let c2 = clean.as_str();
        let c3 = clean.as_str();
        let h1 = s.spawn(move || sc_auth_get_collection_paginated(c1, &likes_url, &[("limit", "200")], 25));
        let h2 = s.spawn(move || sc_auth_get_collection_paginated(c2, &pls_url, &[("limit", "200")], 15));
        let h3 = s.spawn(move || sc_auth_get_collection_paginated(c3, &follow_url, &[("limit", "200")], 15));
        (
            h1.join().unwrap_or_default(),
            h2.join().unwrap_or_default(),
            h3.join().unwrap_or_default(),
        )
    });

    let mut liked_tracks = Vec::with_capacity(likes_arr.len());
    let mut seen_lt: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(likes_arr.len());
    for item in &likes_arr {
        let tr_obj = item.get("track").unwrap_or(item);
        if let Some(mut tr) = parse_sc_track_obj(tr_obj) {
            tr.liked = true;
            if seen_lt.insert(tr.id.clone()) {
                liked_tracks.push(tr);
            }
        }
    }

    let mut playlists = Vec::with_capacity(pls_arr.len());
    for item in &pls_arr {
        if let Some(pe) = parse_sc_playlist_entry(item) {
            if !playlists.iter().any(|x: &PlaylistEntry| x.source == pe.source) {
                playlists.push(pe);
            }
        }
    }

    let mut liked_artists = Vec::with_capacity(fol_arr.len());
    let mut seen_la: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(fol_arr.len());
    for u in &fol_arr {
        if let (Some(aid), Some(name)) = (u["id"].as_u64(), u["username"].as_str()) {
            let clean_name = name.trim();
            if clean_name.is_empty() {
                continue;
            }
            let id = format!("sc_u_{}", aid);
            if seen_la.insert(id.clone()) {
                liked_artists.push(LikedArtistItem {
                    id,
                    provider: TrackProvider::SoundCloud,
                    name: clean_name.to_string(),
                    avatar_url: u["avatar_url"].as_str().map(upgrade_sc_image),
                });
            }
        }
    }

    Ok((uid, username, playlists, liked_tracks, liked_artists))
}

pub fn set_sc_like_remote(token: &str, uid: u64, track_id: &str, like: bool) {
    let clean = clean_sc_oauth_token(token);
    if clean.is_empty() || uid == 0 {
        return;
    }
    let tid = track_id.strip_prefix("sc_").unwrap_or(track_id).trim();
    if tid.is_empty() || !tid.chars().all(|c| c.is_ascii_digit()) {
        return;
    }
    let Ok(cid) = get_sc_client_id() else { return };
    let url = format!("https://api-v2.soundcloud.com/users/{}/track_likes/{}", uid, tid);
    let cl = sc_http_client();
    let req = if like { cl.put(&url) } else { cl.delete(&url) };
    match req
        .query(&[("client_id", cid.as_str())])
        .header("Authorization", format!("OAuth {}", clean))
        .header("Origin", "https://soundcloud.com")
        .header("Referer", "https://soundcloud.com/")
        .send()
    {
        Ok(r) => crate::models::dev_log("SC", format!("track_like({}) {} HTTP {}", like, tid, r.status().as_u16())),
        Err(e) => crate::models::dev_log("SC", format!("track_like({}) {} ERR: {}", like, tid, e)),
    }
}

pub fn set_sc_artist_follow_remote(token: &str, artist_id: &str, follow: bool) {
    let clean = clean_sc_oauth_token(token);
    if clean.is_empty() {
        return;
    }
    let aid = artist_id.strip_prefix("sc_u_").unwrap_or(artist_id).trim();
    if aid.is_empty() || !aid.chars().all(|c| c.is_ascii_digit()) {
        return;
    }
    let Ok(cid) = get_sc_client_id() else { return };
    let url = format!("https://api-v2.soundcloud.com/me/followings/{}", aid);
    let cl = sc_http_client();
    let req = if follow { cl.put(&url) } else { cl.delete(&url) };
    let _ = req
        .query(&[("client_id", cid.as_str())])
        .header("Authorization", format!("OAuth {}", clean))
        .header("Origin", "https://soundcloud.com")
        .header("Referer", "https://soundcloud.com/")
        .send();
}

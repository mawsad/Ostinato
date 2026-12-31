use crate::audio::{read_cached_mp3, save_cached_mp3, StreamBuffer};
use std::io::Read;
use std::sync::Arc;
use crate::models::{
    AlbumItem, ArtistItem, ArtistProfile, AuthMsg, DeviceCodeResp, GithubReleaseInfo, LikedArtistItem, LyricLine,
    PlaylistEntry, PlaylistSource, TokenPollResp, TrackItem, TrackProvider, WaveSettings,
    CLIENT_ID_A, CLIENT_ID_B, LYRICS_SALT_A, LYRICS_SALT_B, SECRET_A, SECRET_B, SIGN_SALT_A,
    SIGN_SALT_B,
};
use base64::Engine;
use hmac::{Hmac, Mac};
use md5::{Digest, Md5};
use serde_json::Value;
use sha2::Sha256;
use std::sync::mpsc::Sender;
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

type HmacSha256 = Hmac<Sha256>;

pub fn ym_api_base() -> String {
    format!("https://{}.{}.net", "api.music", "yandex")
}

pub fn shared_ym_client() -> reqwest::blocking::Client {
    static CLIENT: OnceLock<crate::net_proxy::HotClient> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::net_proxy::HotClient::new(|b| {
                let policy = reqwest::redirect::Policy::custom(|attempt| {
                    let host = attempt.url().host_str().unwrap_or("");
                    if host.contains("dzen.ru") || host.contains("sso.") {
                        attempt.stop()
                    } else if attempt.previous().len() > 5 {
                        attempt.stop()
                    } else {
                        attempt.follow()
                    }
                });
                b.redirect(policy)
                    .user_agent("Yandex-Music-API")
                    .timeout(Duration::from_secs(20))
                    .pool_max_idle_per_host(3)
            })
        })
        .get()
}

pub fn parse_track_value(v: &Value, liked_set: &[String]) -> Option<TrackItem> {
    let liked_lookup: std::collections::HashSet<&str> = liked_set.iter().map(|s| s.as_str()).collect();
    parse_track_value_hs(v, &liked_lookup)
}

fn parse_track_value_hs(v: &Value, liked_lookup: &std::collections::HashSet<&str>) -> Option<TrackItem> {
    let t = if v.get("track").is_some() {
        &v["track"]
    } else {
        v
    };
    if t["available"].as_bool() == Some(false) {
        return None;
    }
    let id = match &t["id"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let title = t["title"].as_str().unwrap_or("Без названия").to_string();

    let mut artist_id: Option<String> = None;
    let mut artist_names = Vec::new();
    let mut artists_items: Vec<ArtistItem> = Vec::new();
    if let Some(arr) = t["artists"].as_array() {
        for a in arr {
            let aid_str = match &a["id"] {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            };
            if artist_id.is_none() {
                artist_id = aid_str.clone();
            }
            if let Some(name) = a["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                artist_names.push(name.to_string());
                if !artists_items.iter().any(|x| x.name == name) {
                    artists_items.push(ArtistItem {
                        id: aid_str.unwrap_or_default(),
                        name: name.to_string(),
                    });
                }
            }
        }
    }

    let artist = if artist_names.is_empty() {
        "Неизвестен".to_string()
    } else {
        artist_names.join(", ")
    };
    let dur_ms = t["durationMs"].as_f64().unwrap_or(180_000.0).max(1000.0);
    let liked = liked_lookup.contains(id.as_str());
    let cover_url = t["coverUri"]
        .as_str()
        .or_else(|| t["ogImage"].as_str())
        .map(|u| format!("https://{}", u.replace("%%", "400x400")));

    let first_al = t["albums"].as_array().and_then(|arr| arr.first());
    let album_id = first_al.and_then(|al| match &al["id"] {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    });
    let album_title = first_al
        .and_then(|al| al["title"].as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Some(TrackItem {
        id,
        provider: TrackProvider::Yandex,
        title,
        artist,
        artist_id,
        artists: artists_items,
        duration_sec: (dur_ms / 1000.0) as f32,
        liked,
        cover_url,
        stream_hint: None,
        local_path: None,
        album_id,
        album_title,
        playlist_item_id: None,
    })
}

pub fn parse_album_value(v: &Value) -> Option<AlbumItem> {
    let al = if v.get("album").is_some() { &v["album"] } else { v };
    let id = match &al["id"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let title = al["title"].as_str()?.to_string();

    let mut artists = Vec::new();
    if let Some(arr) = al["artists"].as_array() {
        for a in arr {
            if let Some(name) = a["name"].as_str() {
                artists.push(name.to_string());
            }
        }
    }
    let artist = if artists.is_empty() {
        "Исполнитель".to_string()
    } else {
        artists.join(", ")
    };

    let year = al["year"].as_u64().map(|y| y as u32);
    let cover_url = al["coverUri"]
        .as_str()
        .or_else(|| al["ogImage"].as_str())
        .map(|u| format!("https://{}", u.replace("%%", "400x400")));

    let kind = al["type"]
        .as_str()
        .or_else(|| al["metaType"].as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());

    Some(AlbumItem {
        id,
        title,
        artist,
        year,
        cover_url,
        kind,
    })
}

pub fn search_ym_all(
    token: &str,
    query: &str,
    liked_set: &[String],
) -> Result<(Vec<ArtistItem>, Vec<AlbumItem>, Vec<TrackItem>), String> {
    let client = shared_ym_client();
    let url = format!("{}/search", ym_api_base());
    let auth = format!("OAuth {}", token);

    let v: Value = client
        .get(&url)
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .query(&[
            ("text", query),
            ("type", "all"),
            ("page", "0"),
            ("nocorrect", "false"),
        ])
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;

    let mut artists = Vec::new();
    if let Some(arr) = v["result"]["artists"]["results"].as_array() {
        for a in arr.iter().take(10) {
            let aid = match &a["id"] {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            };
            if let (Some(id), Some(name)) = (aid, a["name"].as_str()) {
                artists.push(ArtistItem {
                    id,
                    name: name.to_string(),
                });
            }
        }
    }
    let mut albums = Vec::new();
    if let Some(arr) = v["result"]["albums"]["results"].as_array() {
        for al in arr.iter().take(12) {
            if let Some(parsed_al) = parse_album_value(al) {
                albums.push(parsed_al);
            }
        }
    }
        
    let liked_hs: std::collections::HashSet<&str> = liked_set.iter().map(|s| s.as_str()).collect();
    let mut tracks = Vec::new();
    if let Some(arr) = v["result"]["tracks"]["results"].as_array() {
        for item in arr {
            if let Some(tr) = parse_track_value_hs(item, &liked_hs) {
                tracks.push(tr);
            }
        }
    }

    Ok((artists, albums, tracks))
}

pub fn fetch_album_tracks(
    token: &str,
    album_id: &str,
    liked_set: &[String],
) -> Result<Vec<TrackItem>, String> {
    let client = shared_ym_client();
    let url = format!("{}/albums/{}/with-tracks", ym_api_base(), album_id);
    let auth = format!("OAuth {}", token);

    let v: Value = client
        .get(&url)
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;

    let liked_hs: std::collections::HashSet<&str> = liked_set.iter().map(|s| s.as_str()).collect();
    let mut out = Vec::new();
    if let Some(volumes) = v["result"]["volumes"].as_array() {
        for vol in volumes {
            if let Some(arr) = vol.as_array() {
                for item in arr {
                    if let Some(tr) = parse_track_value_hs(item, &liked_hs) {
                        out.push(tr);
                    }
                }
            }
        }
    }
    Ok(out)
}


fn format_ym_image_uri(raw: &str, size: &str) -> String {
    let replaced = raw.replace("%%", size);
    if replaced.starts_with("http://") || replaced.starts_with("https://") {
        replaced
    } else {
        format!("https://{}", replaced.trim_start_matches('/'))
    }
}

pub fn fetch_artist_tracks(
    token: &str,
    artist_id: &str,
    liked_set: &[String],
) -> Result<Vec<TrackItem>, String> {
    const PAGE_SIZE: usize = 100;
    const MAX_PAGES: usize = 50; // до 5 000 треков артиста (останавливается сразу на последней странице)

    let client = shared_ym_client();
    let url = format!("{}/artists/{}/tracks", ym_api_base(), artist_id);
    let auth = format!("OAuth {}", token);
    let liked_hs: std::collections::HashSet<&str> = liked_set.iter().map(|s| s.as_str()).collect();
    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(128);
    let mut out = Vec::new();
    let page_size_s = PAGE_SIZE.to_string();

    for page in 0..MAX_PAGES {
        let page_s = page.to_string();
        let resp = match client
            .get(&url)
            .header("Authorization", &auth)
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .query(&[("page", page_s.as_str()), ("page-size", page_size_s.as_str())])
            .send()
        {
            Ok(r) => r,
            Err(e) => {
                if page == 0 {
                    return Err(e.to_string());
                }
                break;
            }
        };
        let v: Value = match resp.json() {
            Ok(j) => j,
            Err(e) => {
                if page == 0 {
                    return Err(e.to_string());
                }
                break;
            }
        };
        let Some(arr) = v["result"]["tracks"].as_array() else {
            break;
        };
        if arr.is_empty() {
            break;
        }
        let mut added = 0usize;
        for item in arr {
            if let Some(tr) = parse_track_value_hs(item, &liked_hs) {
                if seen_ids.insert(tr.id.clone()) {
                    out.push(tr);
                    added += 1;
                }
            }
        }
        let total_opt = v["result"]["pager"]["total"].as_u64().map(|n| n as usize);
        let reached_total = total_opt
            .map(|tot| (page + 1) * PAGE_SIZE >= tot)
            .unwrap_or(false);
        if added == 0 || arr.len() < PAGE_SIZE || reached_total {
            break;
        }
    }
    Ok(out)
}

pub fn fetch_ym_artist_profile(
    token: &str,
    artist_id: Option<&str>,
    fallback_name: &str,
    liked_set: &[String],
) -> Result<ArtistProfile, String> {
    let client = shared_ym_client();
    let base = ym_api_base();
    let auth = format!("OAuth {}", token);

    let resolved_id = if let Some(aid) = artist_id.filter(|s| !s.trim().is_empty()) {
        aid.trim().to_string()
    } else {
        let search_v: Value = client
            .get(format!("{}/search", base))
            .header("Authorization", &auth)
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .query(&[
                ("text", fallback_name),
                ("type", "artist"),
                ("page", "0"),
                ("nocorrect", "false"),
            ])
            .send()
            .map_err(|e| e.to_string())?
            .json()
            .map_err(|e| e.to_string())?;
        let first_id = search_v["result"]["artists"]["results"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|a| match &a["id"] {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            });
        first_id.ok_or_else(|| format!("Исполнитель «{}» не найден", fallback_name))?
    };

    let url = format!("{}/artists/{}/brief-info", base, resolved_id);
    let v: Value = client
        .get(&url)
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;

    let res = &v["result"];
    let art = &res["artist"];

    let name = art["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_name)
        .to_string();

    let avatar_url = art["cover"]["uri"]
        .as_str()
        .or_else(|| art["ogImage"].as_str())
        .or_else(|| {
            res["covers"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|c| c["uri"].as_str())
        })
        .map(|u| format_ym_image_uri(u, "400x400"));

    let monthly_listeners = res["stats"]["lastMonthListeners"]
        .as_u64()
        .or_else(|| art["stats"]["lastMonthListeners"].as_u64())
        .or_else(|| res["lastMonthListeners"].as_u64())
        .filter(|&n| n > 0);

    let likes_or_followers = art["likesCount"]
        .as_u64()
        .or_else(|| res["likesCount"].as_u64())
        .or_else(|| art["counts"]["likes"].as_u64())
        .filter(|&n| n > 0);

    // Параллельно загружаем ВСЕ релизы (direct-albums) и ВСЕ треки (/artists/{id}/tracks) без искусственного лимита 50/180
    let (direct_albums, all_artist_tracks) = std::thread::scope(|s| {
        let base_ref = base;
        let auth_ref = auth.as_str();
        let rid_ref = resolved_id.as_str();
        let h_albums = s.spawn(move || -> Vec<AlbumItem> {
            const ALB_PAGE_SIZE: usize = 100;
            const ALB_MAX_PAGES: usize = 50;
            let cl = shared_ym_client();
            let da_url = format!("{}/artists/{}/direct-albums", base_ref, rid_ref);
            let ps_str = ALB_PAGE_SIZE.to_string();
            let mut list = Vec::new();
            let mut seen = std::collections::HashSet::with_capacity(64);
            for page in 0..ALB_MAX_PAGES {
                let page_s = page.to_string();
                let Ok(resp) = cl
                    .get(&da_url)
                    .header("Authorization", auth_ref)
                    .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                    .query(&[
                        ("page", page_s.as_str()),
                        ("page-size", ps_str.as_str()),
                        ("sort-by", "year"),
                    ])
                    .send()
                else {
                    break;
                };
                let Ok(da_v) = resp.json::<Value>() else { break };
                let Some(arr) = da_v["result"]["albums"].as_array() else { break };
                if arr.is_empty() {
                    break;
                }
                let mut added = 0usize;
                for al_v in arr {
                    if let Some(al) = parse_album_value(al_v) {
                        if seen.insert(al.id.clone()) {
                            list.push(al);
                            added += 1;
                        }
                    }
                }
                let total_opt = da_v["result"]["pager"]["total"].as_u64().map(|n| n as usize);
                let reached_total = total_opt
                    .map(|tot| (page + 1) * ALB_PAGE_SIZE >= tot)
                    .unwrap_or(false);
                if added == 0 || arr.len() < ALB_PAGE_SIZE || reached_total {
                    break;
                }
            }
            list
        });

        let h_tracks = s.spawn(move || fetch_artist_tracks(token, rid_ref, liked_set).unwrap_or_default());

        (
            h_albums.join().unwrap_or_default(),
            h_tracks.join().unwrap_or_default(),
        )
    });

    let mut albums = Vec::with_capacity(direct_albums.len() + 24);
    let mut seen_album_ids: std::collections::HashSet<String> =
        std::collections::HashSet::with_capacity(direct_albums.len() + 32);
    for field in ["albums", "alsoAlbums"] {
        if let Some(arr) = res[field].as_array() {
            for al_v in arr {
                if let Some(al) = parse_album_value(al_v) {
                    if seen_album_ids.insert(al.id.clone()) {
                        albums.push(al);
                    }
                }
            }
        }
    }
    for al in direct_albums {
        if seen_album_ids.insert(al.id.clone()) {
            albums.push(al);
        }
    }

    let liked_hs: std::collections::HashSet<&str> = liked_set.iter().map(|s| s.as_str()).collect();
    let mut popular_tracks = Vec::with_capacity(all_artist_tracks.len().max(50));
    let mut seen_track_ids: std::collections::HashSet<String> =
        std::collections::HashSet::with_capacity(all_artist_tracks.len().max(64));
    // Сначала хиты из brief-info (в порядке популярности), затем вся остальная дискография
    if let Some(arr) = res["popularTracks"].as_array() {
        for item in arr {
            if let Some(tr) = parse_track_value_hs(item, &liked_hs) {
                if seen_track_ids.insert(tr.id.clone()) {
                    popular_tracks.push(tr);
                }
            }
        }
    }
    for tr in all_artist_tracks {
        if seen_track_ids.insert(tr.id.clone()) {
            popular_tracks.push(tr);
        }
    }

    Ok(ArtistProfile {
        id: resolved_id,
        provider: TrackProvider::Yandex,
        name,
        avatar_url,
        monthly_listeners,
        total_plays: None,
        likes_or_followers,
        albums,
        popular_tracks,
    })
}
pub fn fetch_ym_init(
    token: &str,
) -> Result<(u64, Vec<PlaylistEntry>, Vec<AlbumItem>, Vec<LikedArtistItem>, Vec<String>, Vec<TrackItem>), String> {
    let client = shared_ym_client();
    let base = ym_api_base();
    let auth = format!("OAuth {}", token);

    let st_resp: Value = client
        .get(format!("{}/account/status", base))
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;

    let uid = st_resp["result"]["account"]["uid"]
        .as_u64()
        .ok_or_else(|| "Неверный токен или не найден UID аккаунта".to_string())?;

    let mut playlists = Vec::new();
    let mut seen_pl_keys: Vec<(u64, u64)> = Vec::new();

    let mut push_ym_pl = |item: &Value, default_owner_uid: u64| {
        let pl_obj = if item.get("playlist").is_some() {
            &item["playlist"]
        } else {
            item
        };
        let (Some(kind), Some(title)) = (pl_obj["kind"].as_u64(), pl_obj["title"].as_str()) else {
            return;
        };
        let owner_uid = pl_obj["owner"]["uid"].as_u64().or_else(|| pl_obj["owner"]["uid"].as_str().and_then(|s| s.parse::<u64>().ok())).unwrap_or(default_owner_uid);
        if seen_pl_keys.contains(&(owner_uid, kind)) {
            return;
        }
        seen_pl_keys.push((owner_uid, kind));

        let track_cnt = pl_obj["trackCount"].as_u64().unwrap_or(0);
        let owner = pl_obj["owner"]["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Яндекс Музыка");
        let subtitle = if track_cnt > 0 {
            format!("{} · {} тр.", owner, track_cnt)
        } else {
            owner.to_string()
        };

        let raw_cov = pl_obj["ogImage"]
            .as_str()
            .or_else(|| pl_obj["cover"]["uri"].as_str())
            .or_else(|| {
                pl_obj["cover"]["itemsUri"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
            });
        let cover_url = raw_cov.map(|u| format_ym_image_uri(u, "400x400"));

        playlists.push(PlaylistEntry {
            title: title.to_string(),
            subtitle,
            cover_url,
            source: PlaylistSource::UserPlaylist {
                kind,
                title: title.to_string(),
                owner_uid: Some(owner_uid),
            },
        });
    };

    if let Ok(pl_r) = client
        .get(format!("{}/users/{}/playlists/list", base, uid))
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
    {
        if let Ok(pl_v) = pl_r.json::<Value>() {
            if let Some(arr) = pl_v["result"].as_array() {
                for item in arr {
                    push_ym_pl(item, uid);
                }
            }
        }
    }

    if let Ok(lp_r) = client
        .get(format!("{}/users/{}/likes/playlists", base, uid))
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
    {
        if let Ok(lp_v) = lp_r.json::<Value>() {
            if let Some(arr) = lp_v["result"].as_array() {
                for item in arr {
                    push_ym_pl(item, uid);
                }
            }
        }
    }

    let mut liked_albums = Vec::new();
    let mut seen_liked_al: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(al_r) = client
        .get(format!("{}/users/{}/likes/albums", base, uid))
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .query(&[("rich", "true")])
        .send()
    {
        if let Ok(al_v) = al_r.json::<Value>() {
            if let Some(arr) = al_v["result"].as_array() {
                let mut missing_ids = Vec::new();
                for item in arr {
                    if let Some(al) = parse_album_value(item) {
                        if seen_liked_al.insert(al.id.clone()) {
                            liked_albums.push(al);
                        }
                    } else if let Some(id_num) = item["id"].as_u64() {
                        missing_ids.push(id_num.to_string());
                    } else if let Some(id_s) = item["id"].as_str() {
                        missing_ids.push(id_s.to_string());
                    }
                }
                if !missing_ids.is_empty() {
                    for chunk in missing_ids.chunks(50) {
                        let joined = chunk.join(",");
                        if let Ok(full_r) = client
                            .post(format!("{}/albums", base))
                            .header("Authorization", &auth)
                            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                            .form(&[("album-ids", joined.as_str())])
                            .send()
                        {
                            if let Ok(full_v) = full_r.json::<Value>() {
                                if let Some(f_arr) = full_v["result"].as_array() {
                                    for fa in f_arr {
                                        if let Some(al) = parse_album_value(fa) {
                                            if seen_liked_al.insert(al.id.clone()) {
                                                liked_albums.push(al);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut liked_artists: Vec<LikedArtistItem> = Vec::new();
    let mut seen_liked_ar: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(ar_r) = client
        .get(format!("{}/users/{}/likes/artists", base, uid))
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
    {
        if let Ok(ar_v) = ar_r.json::<Value>() {
            if let Some(arr) = ar_v["result"].as_array() {
                for item in arr {
                    let a = item.get("artist").unwrap_or(item);
                    let id = match &a["id"] {
                        Value::String(s) if !s.is_empty() => s.clone(),
                        Value::Number(n) => n.to_string(),
                        _ => continue,
                    };
                    let Some(name) = a["name"].as_str().filter(|s| !s.trim().is_empty()) else {
                        continue;
                    };
                    let raw_cov = a["cover"]["uri"]
                        .as_str()
                        .or_else(|| a["ogImage"].as_str());
                    let avatar_url = raw_cov.map(|u| format_ym_image_uri(u, "400x400"));
                    if seen_liked_ar.insert(id.clone()) {
                        liked_artists.push(LikedArtistItem {
                            id,
                            provider: TrackProvider::Yandex,
                            name: name.to_string(),
                            avatar_url,
                        });
                    }
                }
            }
        }
    }

    let likes_v: Value = client
        .get(format!("{}/users/{}/likes/tracks", base, uid))
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;

    let mut liked_ids = Vec::new();
    if let Some(arr) = likes_v["result"]["library"]["tracks"].as_array() {
        for item in arr {
            let tid = match &item["id"] {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            };
            if let Some(id_str) = tid {
                liked_ids.push(id_str);
            }
        }
    }

    let first_slice_len = liked_ids.len().min(150);
    let initial_tracks = fetch_tracks_chunk(
        &client,
        &base,
        &auth,
        &liked_ids[..first_slice_len],
        &liked_ids,
    )?;

    Ok((uid, playlists, liked_albums, liked_artists, liked_ids, initial_tracks))
}

pub fn fetch_tracks_chunk(
    client: &reqwest::blocking::Client,
    base: &str,
    auth: &str,
    chunk_ids: &[String],
    liked_set: &[String],
) -> Result<Vec<TrackItem>, String> {
    if chunk_ids.is_empty() {
        return Ok(Vec::new());
    }
    let joined = chunk_ids.join(",");

    let v: Value = client
        .post(format!("{}/tracks", base))
        .header("Authorization", auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .form(&[("track-ids", joined.as_str())])
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;

    let liked_lookup: std::collections::HashSet<&str> =
        liked_set.iter().map(|s| s.as_str()).collect();
    let mut out = Vec::new();
    if let Some(arr) = v["result"].as_array() {
        for item in arr {
            if let Some(mut tr) = parse_track_value(item, &[]) {
                tr.liked = liked_lookup.contains(tr.id.as_str());
                out.push(tr);
            }
        }
    }
    Ok(out)
}
pub fn fetch_all_tracks_by_ids(
    token: &str,
    all_ids: &[String],
    liked_set: &[String],
) -> Result<Vec<TrackItem>, String> {
    let client = shared_ym_client();
    let base = ym_api_base();
    let auth = format!("OAuth {}", token);
    let mut full = Vec::with_capacity(all_ids.len());

    for chunk in all_ids.chunks(150) {
        let mut part = fetch_tracks_chunk(&client, &base, &auth, chunk, liked_set)?;
        full.append(&mut part);
    }
    Ok(full)
}

pub fn apply_wave_settings(token: &str, station: &str, settings: &WaveSettings) {
    let st = if station.trim().is_empty() { "user:onyourwave" } else { station.trim() };
    let client = shared_ym_client();
    let url = format!("{}/rotor/station/{}/settings2", ym_api_base(), st);
    let lang = if settings.language.trim().is_empty() { "any" } else { settings.language.trim() };
    let body = serde_json::json!({
        "moodEnergy": settings.mood_energy,
        "diversity": settings.diversity,
        "language": lang
    });
    let _ = client
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .json(&body)
        .send();
}

fn now_iso8601() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000);
    let days = (secs / 86400) as i64 + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let doe = (days - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let rem = secs % 86400;
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z",
        year,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

#[inline]
pub fn is_valid_ym_track_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit() || b == b':')
}

pub fn send_wave_feedback(
    token: &str,
    station: &str,
    fb_type: &str,
    track_id: &str,
    played_seconds: Option<f32>,
    batch_id: Option<&str>,
) {
    if token.is_empty() || !is_valid_ym_track_id(track_id) {
        return;
    }
    let st = if station.trim().is_empty() { "user:onyourwave" } else { station.trim() };
    let client = shared_ym_client();
    let mut url = format!("{}/rotor/station/{}/feedback", ym_api_base(), st);
    if let Some(bid) = batch_id.filter(|s| !s.is_empty()) {
        url = format!("{}?batch-id={}", url, bid);
    }
    let body = if let Some(sec) = played_seconds {
        serde_json::json!({
            "type": fb_type,
            "timestamp": now_iso8601(),
            "trackId": track_id,
            "totalPlayedSeconds": sec.max(1.0)
        })
    } else {
        serde_json::json!({
            "type": fb_type,
            "timestamp": now_iso8601(),
            "trackId": track_id
        })
    };
    let _ = client
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .json(&body)
        .send();
}

pub fn send_wave_track_started(token: &str, station: &str, track_id: &str, batch_id: Option<&str>) {
    send_wave_feedback(token, station, "trackStarted", track_id, None, batch_id);
}

pub fn fetch_wave_batch(
    token: &str,
    station: &str,
    liked_set: &[String],
    finished_track_id: Option<&str>,
    played_seconds: f32,
    queue_tail_ids: &[String],
    batch_id: Option<&str>,
    wave_settings: Option<&WaveSettings>,
) -> Result<(Vec<TrackItem>, Option<String>), String> {
    let st = if station.trim().is_empty() { "user:onyourwave" } else { station.trim() };
    if let Some(ws) = wave_settings {
        apply_wave_settings(token, st, ws);
    }

    let client = shared_ym_client();
    let base = ym_api_base();
    let auth = format!("OAuth {}", token);

    let mut fb_url = format!("{}/rotor/station/{}/feedback", base, st);
    if let Some(bid) = batch_id.filter(|s| !s.is_empty()) {
        fb_url = format!("{}?batch-id={}", fb_url, bid);
    }
    let ts_iso = now_iso8601();

    let valid_prev_id = finished_track_id.filter(|s| is_valid_ym_track_id(s));
    if let Some(prev_id) = valid_prev_id {
        let fb_type = if played_seconds < 15.0 { "skip" } else { "trackFinished" };
        let fb_body = serde_json::json!({
            "type": fb_type,
            "timestamp": ts_iso,
            "trackId": prev_id,
            "totalPlayedSeconds": played_seconds.max(1.0)
        });
        let _ = client
            .post(&fb_url)
            .header("Authorization", &auth)
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .json(&fb_body)
            .send();
    } else {
        let start_body = serde_json::json!({
            "type": "radioStarted",
            "timestamp": ts_iso,
            "from": "mobile-home-rup_main-user-onyourwave-default"
        });
        let _ = client
            .post(&fb_url)
            .header("Authorization", &auth)
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .json(&start_body)
            .send();
    }

    let valid_tail: Vec<&str> = queue_tail_ids
        .iter()
        .map(|s| s.as_str())
        .filter(|s| is_valid_ym_track_id(s))
        .collect();
    let queue_param = valid_tail.join(",");
    let url = if !queue_param.is_empty() {
        format!("{}/rotor/station/{}/tracks?settings2=true&queue={}", base, st, queue_param)
    } else if let Some(q) = valid_prev_id {
        format!("{}/rotor/station/{}/tracks?settings2=true&queue={}", base, st, q)
    } else {
        format!("{}/rotor/station/{}/tracks?settings2=true", base, st)
    };

    let v: Value = client
        .get(&url)
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;

    let new_batch_id = v["result"]["batchId"].as_str().map(|s| s.to_string());
    let liked_hs: std::collections::HashSet<&str> = liked_set.iter().map(|s| s.as_str()).collect();
    let mut out = Vec::new();
    if let Some(seq) = v["result"]["sequence"].as_array() {
        for item in seq {
            if let Some(tr) = parse_track_value_hs(&item["track"], &liked_hs) {
                out.push(tr);
            }
        }
    }
    Ok((out, new_batch_id))
}

pub fn fetch_playlist_tracks(
    token: &str,
    uid: u64,
    src: &PlaylistSource,
    liked_set: &[String],
) -> Result<Vec<TrackItem>, String> {
    let client = shared_ym_client();
    let base = ym_api_base();
    let auth = format!("OAuth {}", token);

    match src {
        PlaylistSource::Likes => fetch_all_tracks_by_ids(token, liked_set, liked_set),
        PlaylistSource::UserPlaylist { kind, owner_uid, .. } => {
            let target_uid = owner_uid.unwrap_or(uid);
            let v: Value = client
                .get(format!("{}/users/{}/playlists/{}", base, target_uid, kind))
                .header("Authorization", &auth)
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .send()
                .map_err(|e| e.to_string())?
                .json()
                .map_err(|e| e.to_string())?;
            let liked_hs: std::collections::HashSet<&str> = liked_set.iter().map(|s| s.as_str()).collect();
            let mut out = Vec::new();
            if let Some(arr) = v["result"]["tracks"].as_array() {
                for item in arr {
                    if let Some(tr) = parse_track_value_hs(item, &liked_hs) {
                        out.push(tr);
                    }
                }
            }
            Ok(out)
        }
        _ => Ok(Vec::new()),
    }
}


pub fn set_track_like_remote(token: &str, uid: u64, track_id: &str, liked: bool) {
    let client = shared_ym_client();
    let action = if liked { "add-multiple" } else { "remove" };
    let url = format!("{}/users/{}/likes/tracks/{}", ym_api_base(), uid, action);
    let _ = client
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .form(&[("track-ids", track_id)])
        .send();
}

pub fn create_ym_playlist(token: &str, uid: u64, title: &str) -> Result<PlaylistEntry, String> {
    let client = shared_ym_client();
    let url = format!("{}/users/{}/playlists/create", ym_api_base(), uid);
    let v: Value = client
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .form(&[("title", title), ("visibility", "private")])
        .send()
        .map_err(|e| format!("YM create: {}", e))?
        .error_for_status()
        .map_err(|e| format!("YM create HTTP: {}", e))?
        .json()
        .map_err(|e| format!("YM create JSON: {}", e))?;

    let kind = v["result"]["kind"]
        .as_u64()
        .ok_or_else(|| "YM: не вернулся kind нового плейлиста".to_string())?;
    let res_title = v["result"]["title"].as_str().unwrap_or(title).to_string();
    Ok(PlaylistEntry {
        title: res_title.clone(),
        subtitle: "Яндекс Музыка · 0 тр.".to_string(),
        cover_url: None,
        source: PlaylistSource::UserPlaylist {
            kind,
            title: res_title,
            owner_uid: Some(uid),
        },
    })
}

pub fn rename_ym_playlist(token: &str, uid: u64, kind: u64, new_title: &str) -> Result<(), String> {
    let client = shared_ym_client();
    let url = format!("{}/users/{}/playlists/{}/name", ym_api_base(), uid, kind);
    client
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .form(&[("value", new_title)])
        .send()
        .map_err(|e| format!("YM rename: {}", e))?
        .error_for_status()
        .map_err(|e| format!("YM rename HTTP: {}", e))?;
    Ok(())
}

pub fn delete_ym_playlist(token: &str, uid: u64, kind: u64) -> Result<(), String> {
    let client = shared_ym_client();
    let url = format!("{}/users/{}/playlists/{}/delete", ym_api_base(), uid, kind);
    client
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
        .map_err(|e| format!("YM delete: {}", e))?
        .error_for_status()
        .map_err(|e| format!("YM delete HTTP: {}", e))?;
    Ok(())
}

pub fn unlike_ym_playlist(token: &str, uid: u64, owner_uid: u64, kind: u64) -> Result<(), String> {
    let client = shared_ym_client();
    let url = format!("{}/users/{}/likes/playlists/remove", ym_api_base(), uid);
    let pid = format!("{}:{}", owner_uid, kind);
    client
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .form(&[("playlist-ids", pid.as_str())])
        .send()
        .map_err(|e| format!("YM unlike playlist: {}", e))?
        .error_for_status()
        .map_err(|e| format!("YM unlike playlist HTTP: {}", e))?;
    Ok(())
}

pub fn upload_ym_playlist_cover(
    token: &str,
    uid: u64,
    kind: u64,
    jpeg_bytes: &[u8],
) -> Result<(), String> {
    let client = shared_ym_client();
    let url = format!("{}/users/{}/playlists/{}/cover/upload", ym_api_base(), uid, kind);
    let boundary = "----OstinatoCoverBoundary9f8a7b6c";
    let mut body = Vec::with_capacity(jpeg_bytes.len() + 256);
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"cover.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n",
            boundary
        )
        .as_bytes(),
    );
    body.extend_from_slice(jpeg_bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

    client
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .header("Content-Type", format!("multipart/form-data; boundary={}", boundary))
        .body(body)
        .send()
        .map_err(|e| format!("YM cover upload: {}", e))?
        .error_for_status()
        .map_err(|e| format!("YM cover upload HTTP: {}", e))?;
    Ok(())
}

fn fetch_ym_playlist_meta(token: &str, uid: u64, kind: u64) -> Result<Value, String> {
    let client = shared_ym_client();
    let url = format!("{}/users/{}/playlists/{}", ym_api_base(), uid, kind);
    client
        .get(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
        .map_err(|e| format!("YM meta: {}", e))?
        .error_for_status()
        .map_err(|e| format!("YM meta HTTP: {}", e))?
        .json::<Value>()
        .map_err(|e| format!("YM meta JSON: {}", e))
}

pub fn add_track_to_ym_playlist(
    token: &str,
    uid: u64,
    kind: u64,
    track_id: &str,
    album_id: Option<&str>,
) -> Result<(), String> {
    let clean_id = track_id.split(':').next().unwrap_or(track_id);
    let meta = fetch_ym_playlist_meta(token, uid, kind)?;
    let rev = meta["result"]["revision"].as_u64().unwrap_or(1).to_string();

    let mut resolved_album = album_id.map(|s| s.to_string()).filter(|s| !s.is_empty());
    if resolved_album.is_none() {
        let client = shared_ym_client();
        if let Ok(resp) = client
            .post(format!("{}/tracks", ym_api_base()))
            .header("Authorization", format!("OAuth {}", token))
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .form(&[("track-ids", clean_id)])
            .send()
        {
            if let Ok(tv) = resp.json::<Value>() {
                resolved_album = tv["result"][0]["albums"][0]["id"]
                    .as_u64()
                    .map(|n| n.to_string())
                    .or_else(|| {
                        tv["result"][0]["albums"][0]["id"]
                            .as_str()
                            .map(|s| s.to_string())
                    });
            }
        }
    }

    let tr_obj = match resolved_album {
        Some(aid) => serde_json::json!({ "id": clean_id, "albumId": aid }),
        None => serde_json::json!({ "id": clean_id }),
    };
    let diff = serde_json::json!([{ "op": "insert", "at": 0, "tracks": [tr_obj] }]).to_string();
    let url = format!(
        "{}/users/{}/playlists/{}/change-relative",
        ym_api_base(),
        uid,
        kind
    );
    shared_ym_client()
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .form(&[("diff", diff.as_str()), ("revision", rev.as_str())])
        .send()
        .map_err(|e| format!("YM add track: {}", e))?
        .error_for_status()
        .map_err(|e| format!("YM add track HTTP: {}", e))?;
    Ok(())
}

pub fn remove_track_from_ym_playlist(
    token: &str,
    uid: u64,
    kind: u64,
    track_id: &str,
) -> Result<(), String> {
    let clean_id = track_id.split(':').next().unwrap_or(track_id);
    let meta = fetch_ym_playlist_meta(token, uid, kind)?;
    let rev = meta["result"]["revision"].as_u64().unwrap_or(1).to_string();
    let arr = meta["result"]["tracks"]
        .as_array()
        .ok_or_else(|| "YM: плейлист пуст".to_string())?;

    let pos = arr
        .iter()
        .position(|item| {
            let t = item.get("track").unwrap_or(item);
            match &t["id"] {
                Value::String(s) => s.split(':').next().unwrap_or(s) == clean_id,
                Value::Number(n) => n.to_string() == clean_id,
                _ => false,
            }
        })
        .ok_or_else(|| "Трек не найден в плейлисте Яндекса".to_string())?;

    let diff = serde_json::json!([{ "op": "delete", "from": pos, "to": pos + 1 }]).to_string();
    let url = format!(
        "{}/users/{}/playlists/{}/change-relative",
        ym_api_base(),
        uid,
        kind
    );
    shared_ym_client()
        .post(&url)
        .header("Authorization", format!("OAuth {}", token))
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .form(&[("diff", diff.as_str()), ("revision", rev.as_str())])
        .send()
        .map_err(|e| format!("YM remove track: {}", e))?
        .error_for_status()
        .map_err(|e| format!("YM remove track HTTP: {}", e))?;
    Ok(())
}

fn resolve_ym_direct_url(token: &str, track_id: &str) -> Result<String, String> {
    let client = shared_ym_client();
    let base = ym_api_base();
    let auth = format!("OAuth {}", token);

    let info_v: Value = client
        .get(format!("{}/tracks/{}/download-info", base, track_id))
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;

    let arr = info_v["result"]
        .as_array()
        .ok_or_else(|| "Нет доступных потоков для трека".to_string())?;

    let best = arr
        .iter()
        .filter(|x| x["codec"].as_str() == Some("mp3"))
        .max_by_key(|x| x["bitrateInKbps"].as_u64().unwrap_or(0))
        .or_else(|| arr.first())
        .ok_or_else(|| "Пустой список аудиопотоков".to_string())?;

    let dl_url = best["downloadInfoUrl"]
        .as_str()
        .ok_or_else(|| "Отсутствует ссылка downloadInfoUrl".to_string())?;

    let sep = if dl_url.contains('?') { "&" } else { "?" };
    let xml_info = client
        .get(format!("{}{}format=json", dl_url, sep))
        .header("Authorization", &auth)
        .send()
        .map_err(|e| e.to_string())?
        .json::<Value>()
        .map_err(|e| e.to_string())?;

    let host = xml_info["host"].as_str().ok_or("Пустой host потока")?;
    let path = xml_info["path"].as_str().ok_or("Пустой path потока")?;
    let ts = xml_info["ts"].as_str().ok_or("Пустой ts потока")?;
    let s = xml_info["s"].as_str().ok_or("Пустой s потока")?;

    let salt = format!("{}{}", SIGN_SALT_A, SIGN_SALT_B);
    let path_sub = path.strip_prefix('/').unwrap_or(path);
    let mut hasher = Md5::new();
    hasher.update(format!("{}{}{}", salt, path_sub, s).as_bytes());
    let sign = format!("{:x}", hasher.finalize());

    Ok(format!("https://{}/get-mp3/{}/{}{}", host, sign, ts, path))
}

pub fn download_track_mp3(token: &str, track_id: &str) -> Result<Vec<u8>, String> {
    if let Some(cached) = read_cached_mp3(track_id) {
        return Ok(cached);
    }
    let direct_url = resolve_ym_direct_url(token, track_id)?;
    let bytes = shared_ym_client()
        .get(&direct_url)
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .bytes()
        .map_err(|e| e.to_string())?
        .to_vec();

    save_cached_mp3(track_id, &bytes);
    Ok(bytes)
}

pub fn stream_ym_track_mp3<F: FnOnce(Option<String>)>(
    token: &str,
    track_id: &str,
    buf: &Arc<StreamBuffer>,
    on_ready: F,
) -> Result<(), String> {
    let direct_url = resolve_ym_direct_url(token, track_id)?;
    if buf.is_cancelled() {
        return Ok(());
    }
    let mut resp = shared_ym_client()
        .get(&direct_url)
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;

    buf.set_total_len(resp.content_length());
    let mut ready_cb = Some(on_ready);
    let mut chunk = [0u8; 32 * 1024];

    loop {
        if buf.is_cancelled() {
            return Ok(());
        }
        match resp.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.push(&chunk[..n]);
                if ready_cb.is_some() && buf.buffered_len() >= 160 * 1024 {
                    if let Some(cb) = ready_cb.take() {
                        cb(Some("mp3".to_string()));
                    }
                }
            }
            Err(e) => {
                buf.fail(e.to_string());
                return Err(e.to_string());
            }
        }
    }

    buf.finish();
    if let Some(cb) = ready_cb.take() {
        if buf.buffered_len() > 8192 {
            cb(Some("mp3".to_string()));
        } else {
            return Err("Пустой аудиопоток Яндекса".into());
        }
    }
    buf.save_to_cache_if_finished(track_id, 60 * 1024 * 1024);
    Ok(())
}
fn shared_lrc_client() -> reqwest::blocking::Client {
    static LRC_CLIENT: OnceLock<crate::net_proxy::HotClient> = OnceLock::new();
    LRC_CLIENT
        .get_or_init(|| {
            crate::net_proxy::HotClient::new(|b| {
                b.user_agent("Ostinato (https://github.com/mawsad/Ostinato)")
                    .timeout(Duration::from_secs(8))
                    .pool_max_idle_per_host(2)
            })
        })
        .get()
}

pub fn fetch_track_lyrics(
    token: &str,
    track_id: &str,
    title: &str,
    artist: &str,
    duration_sec: f32,
) -> Result<(bool, Vec<LyricLine>), String> {
    let client = shared_ym_client();
    let mut fallback_plain: Option<Vec<LyricLine>> = None;

    // 1. Яндекс Музыка
    if !token.is_empty()
        && !track_id.starts_with("local::")
        && !track_id.starts_with("sc_")
        && !track_id.starts_with("ytm_")
    {
        let clean_id = track_id.split(':').next().unwrap_or(track_id);
        let base = ym_api_base();
        let auth = format!("OAuth {}", token);

        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
            .to_string();

        let secret = format!("{}{}", LYRICS_SALT_A, LYRICS_SALT_B);
        if let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes()) {
            mac.update(format!("{}{}", clean_id, ts).as_bytes());
            let sign = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());

            let url = format!("{}/tracks/{}/lyrics", base, clean_id);
            if let Ok(resp) = client
                .get(&url)
                .header("Authorization", &auth)
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24024321")
                .query(&[
                    ("timeStamp", ts.as_str()),
                    ("sign", sign.as_str()),
                    ("format", "LRC"),
                ])
                .send()
            {
                if let Ok(v) = resp.json::<Value>() {
                    if let Some(dl_url) = v["result"]["downloadUrl"].as_str() {
                        if let Ok(txt_r) = client.get(dl_url).send() {
                            if let Ok(raw_lrc) = txt_r.text() {
                                let parsed = parse_lrc_lines(&raw_lrc);
                                if !parsed.is_empty() {
                                    return Ok((true, parsed));
                                }
                            }
                        }
                    }
                }
            }
        }

        // Обычный текст из /supplement
        let sup_url = format!("{}/tracks/{}/supplement", base, clean_id);
        if let Ok(resp) = client
            .get(&sup_url)
            .header("Authorization", &auth)
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24024321")
            .send()
        {
            if let Ok(v) = resp.json::<Value>() {
                if let Some(full) = v["result"]["lyrics"]["fullLyrics"].as_str() {
                    let try_lrc = parse_lrc_lines(full);
                    if !try_lrc.is_empty() {
                        return Ok((true, try_lrc));
                    }
                    let lines: Vec<LyricLine> = full
                        .lines()
                        .map(|l| LyricLine {
                            time_sec: 0.0,
                            text: l.trim().to_string(),
                        })
                        .filter(|l| !l.text.is_empty())
                        .collect();
                    if !lines.is_empty() {
                        fallback_plain = Some(lines);
                    }
                }
            }
        }
    }

    // 2. LRCLIB (/api/search)
    let lrc_client = shared_lrc_client();
    let main_artist = artist.split(',').next().unwrap_or(artist).trim();
    let search_q = format!("{} {}", main_artist, title);

    if let Ok(resp) = lrc_client
        .get("https://lrclib.net/api/search")
        .query(&[("q", search_q.as_str())])
        .send()
    {
        if let Ok(arr_v) = resp.json::<Value>() {
            if let Some(items) = arr_v.as_array() {
                let mut best_synced: Option<(f32, Vec<LyricLine>)> = None;

                for item in items {
                    let item_dur = item["duration"].as_f64().unwrap_or(duration_sec as f64) as f32;
                    let diff = (item_dur - duration_sec).abs();
                    if diff > 15.0 {
                        continue;
                    }

                    if let Some(synced_lrc) = item["syncedLyrics"].as_str() {
                        let parsed = parse_lrc_lines(synced_lrc);
                        if !parsed.is_empty()
                            && best_synced.as_ref().map(|(d, _)| diff < *d).unwrap_or(true)
                        {
                            best_synced = Some((diff, parsed));
                        }
                    }

                    if fallback_plain.is_none() {
                        if let Some(plain) = item["plainLyrics"].as_str() {
                            let lines: Vec<LyricLine> = plain
                                .lines()
                                .map(|l| LyricLine {
                                    time_sec: 0.0,
                                    text: l.trim().to_string(),
                                })
                                .filter(|l| !l.text.is_empty())
                                .collect();
                            if !lines.is_empty() {
                                fallback_plain = Some(lines);
                            }
                        }
                    }
                }

                if let Some((_, lines)) = best_synced {
                    return Ok((true, lines));
                }
            }
        }
    }

    if let Some(plain) = fallback_plain {
        return Ok((false, plain));
    }

    Err("Текст для этого трека отсутствует".into())
}

fn parse_lrc_lines(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut timestamps = Vec::new();

        while rest.starts_with('[') {
            let Some(close_idx) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close_idx];
            if let Some((mm_str, ss_str)) = tag.split_once(':') {
                if let (Ok(mins), Ok(secs)) = (
                    mm_str.trim().parse::<f32>(),
                    ss_str.trim().replace(',', ".").parse::<f32>(),
                ) {
                    timestamps.push(mins * 60.0 + secs);
                    rest = rest[close_idx + 1..].trim();
                    continue;
                }
            }
            break;
        }

        let clean_text = rest.trim();
        if !timestamps.is_empty() && !clean_text.is_empty() {
            for ts in timestamps {
                out.push(LyricLine {
                    time_sec: ts,
                    text: clean_text.to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.time_sec.partial_cmp(&b.time_sec).unwrap_or(std::cmp::Ordering::Equal));
    out
}


pub fn spawn_device_auth(tx: Sender<AuthMsg>, ctx: eframe::egui::Context) {
    thread::spawn(move || {
        let cid = format!("{}{}", CLIENT_ID_A, CLIENT_ID_B);
        let csec = format!("{}{}", SECRET_A, SECRET_B);

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(987654321);
        let dev_id = format!("os{:08x}", (nanos & 0xFFFF_FFFF) as u32);

        let client = shared_ym_client();
        let host_part = format!("{}.{}", "yandex", "ru");
        let code_ep = format!("https://oauth.{}/device/code", host_part);
               let scoped_params = [
            ("client_id", cid.as_str()),
            ("device_id", dev_id.as_str()),
            ("device_name", "Ostinato"),
            ("scope", "music:content music:read music:write"),
        ];

        let mut raw_text = match client
            .post(&code_ep)
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .header("Accept", "application/json")
            .form(&scoped_params)
            .send()
            .and_then(|r| r.text())
        {
            Ok(t) => t,
            Err(e) => {
                let _ = tx.send(AuthMsg::Error(format!("Ошибка сети: {}", e)));
                ctx.request_repaint();
                return;
            }
        };

        if raw_text.contains("invalid_scope") {
            let fallback_params = [
                ("client_id", cid.as_str()),
                ("device_id", dev_id.as_str()),
                ("device_name", "Ostinato"),
            ];
            if let Ok(r) = client
                .post(&code_ep)
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .header("Accept", "application/json")
                .form(&fallback_params)
                .send()
            {
                if let Ok(t) = r.text() {
                    raw_text = t;
                }
            }
        }

        let parsed: DeviceCodeResp = match serde_json::from_str(&raw_text) {

            Ok(d) => d,
            Err(_) => {
                let _ = tx.send(AuthMsg::Error("Сбой ответа сервера кода".into()));
                ctx.request_repaint();
                return;
            }
        };

        if let Some(err) = parsed.error {
            let desc = parsed.error_description.unwrap_or_default();
            let _ = tx.send(AuthMsg::Error(format!("Отказ: {} ({})", err, desc)));
            ctx.request_repaint();
            return;
        }

        let dev_code = parsed.device_code.unwrap_or_default();
        let usr_code = parsed.user_code.unwrap_or_default();
        let ver_url = parsed
            .verification_url
            .unwrap_or_else(|| format!("https://{}.{}/device", "ya", "ru"));

        let _ = open::that(&ver_url);
        let _ = tx.send(AuthMsg::CodeReady {
            code: usr_code,
            url: ver_url,
        });
        ctx.request_repaint();

        let tok_ep = format!("https://oauth.{}/token", host_part);
        let wait = Duration::from_secs(parsed.interval.unwrap_or(5).max(3));
        for _ in 1..=60 {
            thread::sleep(wait);
            let poll = [
                ("grant_type", "device_code"),
                ("code", dev_code.as_str()),
                ("client_id", cid.as_str()),
                ("client_secret", csec.as_str()),
            ];

            if let Ok(r) = client
                .post(&tok_ep)
                .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
                .header("Accept", "application/json")
                .form(&poll)
                .send()
            {
                let body = r.text().unwrap_or_default();
                if body.contains("authorization_pending") {
                    continue;
                }
                if body.contains("slow_down") {
                    thread::sleep(Duration::from_secs(3));
                    continue;
                }
                if !body.trim_start().starts_with('{') {
                    continue;
                }

                if let Ok(tok) = serde_json::from_str::<TokenPollResp>(&body) {
                    if let Some(access) = tok.access_token {
                        let _ = tx.send(AuthMsg::Success(access));
                        ctx.request_repaint();
                        return;
                    }
                    if let Some(err) = tok.error {
                        let _ = tx.send(AuthMsg::Error(format!("Отказ OAuth: {}", err)));
                        ctx.request_repaint();
                        return;
                    }
                }
            }
        }
        let _ = tx.send(AuthMsg::Error("Время ожидания истекло.".into()));
        ctx.request_repaint();
    });
}

pub fn extract_token(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(pos) = trimmed.find("access_token=") {
        let after = &trimmed[pos + "access_token=".len()..];
        let end = after.find('&').unwrap_or(after.len());
        return after[..end].to_string();
    }
    trimmed.to_string()
}
pub fn set_album_like_remote(token: &str, uid: u64, album_id: &str, like: bool) -> bool {
    let client = shared_ym_client();
    let act = if like { "add-multiple" } else { "remove" };
    let url = format!("{}/users/{}/likes/albums/{}", ym_api_base(), uid, act);
    let auth = format!("OAuth {}", token);
    client
        .post(&url)
        .header("Authorization", &auth)
        .form(&[("album-ids", album_id)])
        .send()
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

pub fn set_artist_like_remote(token: &str, uid: u64, artist_id: &str, like: bool) -> bool {
    let clean = artist_id.trim();
    if clean.is_empty() {
        return false;
    }
    let client = shared_ym_client();
    let act = if like { "add-multiple" } else { "remove" };
    let url = format!("{}/users/{}/likes/artists/{}", ym_api_base(), uid, act);
    let auth = format!("OAuth {}", token);
    client
        .post(&url)
        .header("Authorization", &auth)
        .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
        .form(&[("artist-ids", clean)])
        .send()
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

pub const GITHUB_REPO_SLUG: &str = "mawsad/Ostinato";

fn parse_semver_tuple(raw: &str) -> (u32, u32, u32) {
    let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
    let core = trimmed.split('-').next().unwrap_or(trimmed);
    let mut nums = [0u32; 3];
    for (i, part) in core.split('.').take(3).enumerate() {
        nums[i] = part.trim().parse::<u32>().unwrap_or(0);
    }
    (nums[0], nums[1], nums[2])
}

pub fn is_newer_version(remote_tag: &str, local_ver: &str) -> bool {
    parse_semver_tuple(remote_tag) > parse_semver_tuple(local_ver)
}

pub fn check_github_latest_release() -> Result<Option<GithubReleaseInfo>, String> {
    let client = crate::net_proxy::apply_global_proxy(
        reqwest::blocking::Client::builder()
            .user_agent("Ostinato-Updater")
            .timeout(Duration::from_secs(10)),
    )
    .build()
        .map_err(|e| format!("HTTP: {}", e))?;

    let url = format!("https://api.github.com/repos/{}/releases/latest", GITHUB_REPO_SLUG);
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("GitHub: {}", e))?;

    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub HTTP {}", resp.status().as_u16()));
    }

    let v: Value = resp.json().map_err(|e| format!("GitHub JSON: {}", e))?;
    let tag = v["tag_name"].as_str().unwrap_or("").trim().to_string();
    if tag.is_empty() {
        return Ok(None);
    }

    let local_ver = env!("CARGO_PKG_VERSION");
    if !is_newer_version(&tag, local_ver) {
        return Ok(None);
    }

    let html_url = v["html_url"]
        .as_str()
        .filter(|s| is_trusted_github_url(s))
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("https://github.com/{}/releases/latest", GITHUB_REPO_SLUG));
    let notes = v["body"].as_str().unwrap_or("").trim().to_string();

    let mut exe_download_url: Option<String> = None;
    if let Some(assets) = v["assets"].as_array() {
        for a in assets {
            let name = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
            let dl = a["browser_download_url"].as_str().unwrap_or("");
            if is_trusted_github_url(dl) && name.ends_with(".exe") {
                exe_download_url = Some(dl.to_string());
                break;
            }
        }
    }

    Ok(Some(GithubReleaseInfo {
        version: tag,
        html_url,
        exe_download_url,
        notes,
    }))
}

fn is_trusted_github_url(url: &str) -> bool {
    let u = url.trim();
    let Some(rest) = u.strip_prefix("https://") else {
        return false;
    };
    if rest.contains(char::is_whitespace) {
        return false;
    }
    let host = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        host.as_str(),
        "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    )
}

pub fn cleanup_old_updater_files() {
    if let Ok(exe) = std::env::current_exe() {
        let old_p = exe.with_extension("exe.old");
        let tmp_p = exe.with_extension("exe.new");
        let _ = std::fs::remove_file(old_p);
        let _ = std::fs::remove_file(tmp_p);
    }
}

pub fn download_and_swap_release_exe(dl_url: &str) -> Result<std::path::PathBuf, String> {
    const MAX_UPDATER_EXE_BYTES: u64 = 150 * 1024 * 1024;
    if !is_trusted_github_url(dl_url) {
        return Err("Недоверенный URL обновления".into());
    }

    let cur_exe = std::env::current_exe().map_err(|e| format!("current_exe: {}", e))?;
    let tmp_exe = cur_exe.with_extension("exe.new");
    let old_exe = cur_exe.with_extension("exe.old");

    let client = crate::net_proxy::apply_global_proxy(
        reqwest::blocking::Client::builder()
            .user_agent("Ostinato-Updater")
            .timeout(Duration::from_secs(120)),
    )
    .build()
        .map_err(|e| format!("HTTP: {}", e))?;

    let resp = client
        .get(dl_url)
        .send()
        .map_err(|e| format!("Скачивание релиза: {}", e))?
        .error_for_status()
        .map_err(|e| format!("Ошибка загрузки релиза: {}", e))?;

    let _ = std::fs::remove_file(&tmp_exe);
    let mut f = std::fs::File::create(&tmp_exe).map_err(|e| format!("Файл обновления: {}", e))?;
    let mut limited = std::io::Read::take(resp, MAX_UPDATER_EXE_BYTES + 1);
    let written = std::io::copy(&mut limited, &mut f).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_exe);
        format!("Запись релиза: {}", e)
    })?;
    drop(f);

    if written < 1_000_000 || written > MAX_UPDATER_EXE_BYTES {
        let _ = std::fs::remove_file(&tmp_exe);
        return Err("Скачанный .exe повреждён или имеет недопустимый размер".into());
    }

    // Проверяем заголовок Windows PE ("MZ") перед заменой исполняемого файла
    let mut magic = [0u8; 2];
    let pe_ok = std::fs::File::open(&tmp_exe)
        .and_then(|mut check_f| std::io::Read::read_exact(&mut check_f, &mut magic))
        .is_ok()
        && magic == *b"MZ";
    if !pe_ok {
        let _ = std::fs::remove_file(&tmp_exe);
        return Err("Скачанный файл не является корректным Windows .exe".into());
    }

    let _ = std::fs::remove_file(&old_exe);
    std::fs::rename(&cur_exe, &old_exe)
        .map_err(|e| format!("Не удалось переименовать текущий .exe (нет прав на папку?): {}", e))?;

    if let Err(e) = std::fs::rename(&tmp_exe, &cur_exe) {
        let _ = std::fs::rename(&old_exe, &cur_exe);
        let _ = std::fs::remove_file(&tmp_exe);
        return Err(format!("Не удалось заменить .exe: {}", e));
    }

    Ok(cur_exe)
}
use crate::audio::{cached_audio_path, has_valid_audio_magic, read_cached_mp3, save_cached_mp3, verify_decodable_bytes, StreamBuffer};
use crate::models::{app_data_dir, AlbumItem, ApiMsg, ArtistItem, ArtistProfile, LikedArtistItem, PlaylistEntry, PlaylistSource, TrackItem, TrackProvider};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use crate::win_sys::bind_child_to_kill_job;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const YTM_ORIGIN: &str = "https://music.youtube.com";
const YTM_WEB_VER: &str = "1.20260708.01.00";
const CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

fn shared_ytm_client() -> reqwest::blocking::Client {
    static CLIENT: OnceLock<crate::net_proxy::HotClient> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::net_proxy::HotClient::new(|b| {
                b.user_agent(CHROME_UA)
                    .connect_timeout(Duration::from_secs(8))
                    .timeout(Duration::from_secs(24))
                    .pool_max_idle_per_host(4)
            })
        })
        .get()
}

pub(crate) fn local_cdp_http_client() -> &'static reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap_or_default()
    })
}

fn sha1_hex(data: &[u8]) -> String {
    let mut msg = data.to_vec();
    let orig_bit_len = (msg.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&orig_bit_len.to_be_bytes());

    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    format!("{:08x}{:08x}{:08x}{:08x}{:08x}", h0, h1, h2, h3, h4)
}

pub fn clean_cookie_header(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("Cookie:")
        .or_else(|| trimmed.strip_prefix("cookie:"))
        .unwrap_or(trimmed)
        .trim();
    stripped
        .replace('\r', "")
        .replace('\n', "; ")
        .trim_matches('"')
        .to_string()
}

pub fn extract_sapisid(cookie: &str) -> Option<String> {
    let clean = clean_cookie_header(cookie);
    let mut fallback: Option<String> = None;
    for part in clean.split(';') {
        let Some((k, v)) = part.trim().split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if val.is_empty() {
            continue;
        }
        if key == "SAPISID" || key == "__Secure-3PAPISID" {
            return Some(val.to_string());
        }
        if key == "__Secure-1PAPISID" && fallback.is_none() {
            fallback = Some(val.to_string());
        }
    }
    fallback
}

fn make_sapisidhash(sapisid: &str, origin: &str) -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000);
    let digest = sha1_hex(format!("{} {} {}", ts, sapisid, origin).as_bytes());
    format!("SAPISIDHASH {}_{}", ts, digest)
}

pub fn ytm_login_profile_dir() -> PathBuf {
    app_data_dir().join("ytm_login_profile")
}

pub fn clear_ytm_login_profile() {
    let _ = std::fs::remove_dir_all(ytm_login_profile_dir());
    let _ = std::fs::remove_file(ytm_tools_dir().join("ytm_cookies.txt"));
    if let Ok(mut c) = stream_url_cache().lock() {
        c.clear();
    }
}

pub(crate) fn find_chromium_browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            candidates.push(PathBuf::from(&pf86).join("Microsoft\\Edge\\Application\\msedge.exe"));
            candidates.push(PathBuf::from(&pf86).join("Google\\Chrome\\Application\\chrome.exe"));
            candidates.push(PathBuf::from(&pf86).join("BraveSoftware\\Brave-Browser\\Application\\brave.exe"));
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            candidates.push(PathBuf::from(&pf).join("Microsoft\\Edge\\Application\\msedge.exe"));
            candidates.push(PathBuf::from(&pf).join("Google\\Chrome\\Application\\chrome.exe"));
            candidates.push(PathBuf::from(&pf).join("BraveSoftware\\Brave-Browser\\Application\\brave.exe"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(&local).join("Google\\Chrome\\Application\\chrome.exe"));
            candidates.push(PathBuf::from(&local).join("Microsoft\\Edge\\Application\\msedge.exe"));
            candidates.push(PathBuf::from(&local).join("BraveSoftware\\Brave-Browser\\Application\\brave.exe"));
            candidates.push(PathBuf::from(&local).join("Vivaldi\\Application\\vivaldi.exe"));
            candidates.push(PathBuf::from(&local).join("Yandex\\YandexBrowser\\Application\\browser.exe"));
        }
    }
    #[cfg(not(windows))]
    {
        for p in [
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ] {
            candidates.push(PathBuf::from(p));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn write_ws_client_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut hdr = Vec::with_capacity(14 + payload.len());
    hdr.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len < 126 {
        hdr.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        hdr.push(0x80 | 126);
        hdr.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        hdr.push(0x80 | 127);
        hdr.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mask = [0x37u8, 0xFA, 0x21, 0x3D];
    hdr.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        hdr.push(b ^ mask[i & 3]);
    }
    stream.write_all(&hdr)?;
    stream.flush()
}

pub(crate) fn cdp_ws_call(ws_url: &str, json_req: &str, expected_id: u64) -> Result<Value, String> {
    let rest = ws_url
        .strip_prefix("ws://")
        .ok_or_else(|| "Неверный формат WS URL".to_string())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };

    let mut stream = TcpStream::connect(host_port).map_err(|e| format!("CDP connect: {}", e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));

    let handshake = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        path, host_port
    );
    stream
        .write_all(handshake.as_bytes())
        .map_err(|e| format!("CDP handshake write: {}", e))?;

    let mut resp_hdr = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while resp_hdr.len() < 8192 {
        stream
            .read_exact(&mut byte)
            .map_err(|e| format!("CDP handshake read: {}", e))?;
        resp_hdr.push(byte[0]);
        if resp_hdr.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let hdr_str = String::from_utf8_lossy(&resp_hdr);
    if !hdr_str.contains("101") {
        return Err("CDP WebSocket не принял апгрейд".into());
    }

    write_ws_client_frame(&mut stream, 0x1, json_req.as_bytes())
        .map_err(|e| format!("CDP send: {}", e))?;

    let mut msg_buf = Vec::new();
    for _ in 0..48 {
        let mut h2 = [0u8; 2];
        stream
            .read_exact(&mut h2)
            .map_err(|e| format!("CDP frame hdr: {}", e))?;
        let fin = (h2[0] & 0x80) != 0;
        let opcode = h2[0] & 0x0F;
        let masked = (h2[1] & 0x80) != 0;
        let len_code = h2[1] & 0x7F;

        let payload_len: usize = match len_code {
            0..=125 => len_code as usize,
            126 => {
                let mut b2 = [0u8; 2];
                stream.read_exact(&mut b2).map_err(|e| e.to_string())?;
                u16::from_be_bytes(b2) as usize
            }
            _ => {
                let mut b8 = [0u8; 8];
                stream.read_exact(&mut b8).map_err(|e| e.to_string())?;
                u64::from_be_bytes(b8) as usize
            }
        };
        if payload_len > 16 * 1024 * 1024 {
            return Err("CDP ответ слишком велик".into());
        }
        let mask_key = if masked {
            let mut mk = [0u8; 4];
            stream.read_exact(&mut mk).map_err(|e| e.to_string())?;
            Some(mk)
        } else {
            None
        };

        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            stream
                .read_exact(&mut payload)
                .map_err(|e| format!("CDP payload: {}", e))?;
        }
        if let Some(mk) = mask_key {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mk[i & 3];
            }
        }

        match opcode {
            0x8 => return Err("CDP закрыл соединение".into()),
            0x9 => {
                let _ = write_ws_client_frame(&mut stream, 0xA, &payload);
            }
            0xA => {}
            0x1 | 0x2 | 0x0 => {
                msg_buf.extend_from_slice(&payload);
                if fin {
                    if let Ok(v) = serde_json::from_slice::<Value>(&msg_buf) {
                        if v["id"].as_u64() == Some(expected_id) {
                            return Ok(v);
                        }
                    }
                    msg_buf.clear();
                }
            }
            _ => {}
        }
    }
    Err("CDP не вернул ответ".into())
}

fn cdp_poll_ytm_cookies(port: u16) -> Option<(bool, String, String)> {
    let cl = local_cdp_http_client();
    let targets: Value = cl
        .get(format!("http://127.0.0.1:{}/json", port))
        .send()
        .ok()?
        .json()
        .ok()?;
    let arr = targets.as_array()?;

    let mut chosen_ws: Option<String> = None;
    let mut on_ytm = false;
    for t in arr {
        if t["type"].as_str() != Some("page") {
            continue;
        }
        let url = t["url"].as_str().unwrap_or("");
        let ws = t["webSocketDebuggerUrl"].as_str().unwrap_or("");
        if ws.is_empty() {
            continue;
        }
        if url.starts_with("https://music.youtube.com") {
            chosen_ws = Some(ws.to_string());
            on_ytm = true;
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
    let mut map: HashMap<String, (u8, String)> = HashMap::new();

    for c in cookies {
        let domain = c["domain"].as_str().unwrap_or("").trim_start_matches('.');
        if !(domain == "youtube.com" || domain.ends_with(".youtube.com")) {
            continue;
        }
        let name = c["name"].as_str().unwrap_or("");
        let val = c["value"].as_str().unwrap_or("");
        if name.is_empty() || val.is_empty() {
            continue;
        }
        let prio: u8 = if domain == "music.youtube.com" { 2 } else { 1 };
        let replace = map
            .get(name)
            .map(|(old_p, _)| prio >= *old_p)
            .unwrap_or(true);
        if replace {
            map.insert(name.to_string(), (prio, val.to_string()));
        }
    }

    let has_sapisid = map.contains_key("SAPISID")
        || map.contains_key("__Secure-3PAPISID")
        || map.contains_key("__Secure-1PAPISID");
    let has_sid = map.contains_key("SID")
        || map.contains_key("__Secure-3PSID")
        || map.contains_key("HSID");

    if !(has_sapisid && has_sid) {
        return None;
    }

    let mut pairs: Vec<String> = map
        .into_iter()
        .map(|(k, (_, v))| format!("{}={}", k, v))
        .collect();
    pairs.sort();
    Some((on_ytm, pairs.join("; "), ws_url))
}

pub fn spawn_ytm_browser_login(
    tx: Sender<ApiMsg>,
    ctx: eframe::egui::Context,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let Some(browser) = find_chromium_browser() else {
            let _ = tx.send(ApiMsg::YtmBrowserLoginDone(Err(
                "Не найден Edge или Chrome. Используйте ручной ввод Cookie.".into(),
            )));
            ctx.request_repaint();
            return;
        };

        let port = match TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()) {
            Ok(addr) => addr.port(),
            Err(e) => {
                let _ = tx.send(ApiMsg::YtmBrowserLoginDone(Err(format!(
                    "Не удалось выделить порт: {}",
                    e
                ))));
                ctx.request_repaint();
                return;
            }
        };

        let profile_dir = ytm_login_profile_dir();
        let _ = std::fs::create_dir_all(&profile_dir);

        let mut chrome_cmd = Command::new(&browser);
        chrome_cmd
            .arg("--app=https://music.youtube.com")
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
                let _ = tx.send(ApiMsg::YtmBrowserLoginDone(Err(format!(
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
                let _ = tx.send(ApiMsg::YtmBrowserLoginDone(Err(
                    "Время ожидания входа истекло.".into(),
                )));
                ctx.request_repaint();
                return;
            }
            if let Ok(Some(_)) = child.try_wait() {
                let _ = tx.send(ApiMsg::YtmBrowserLoginDone(Err(
                    "Окно входа было закрыто до завершения авторизации.".into(),
                )));
                ctx.request_repaint();
                return;
            }

            if last_verify_at.elapsed() >= Duration::from_millis(1500) {
                if let Some((on_ytm, cookie_str, ws_url)) = cdp_poll_ytm_cookies(port) {
                    if on_ytm {
                        last_verify_at = Instant::now();
                        if let Ok(acc_name) = verify_ytm_cookie(&cookie_str) {
                            let _ = cdp_ws_call(&ws_url, r#"{"id":2,"method":"Browser.close"}"#, 2);
                            thread::sleep(Duration::from_millis(180));
                            let _ = child.kill();
                            let _ = child.wait();
                            // Не удаляем ytm_login_profile после входа — профиль чистится только по кнопке «Выйти»
                            let _ = tx.send(ApiMsg::YtmBrowserLoginDone(Ok((acc_name, cookie_str))));
                            ctx.request_repaint();
                            return;
                        }
                    }
                }
            }

            thread::sleep(Duration::from_millis(500));
        }
    });
}

fn ytm_web_context() -> Value {
    json!({
        "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": YTM_WEB_VER,
            "hl": "ru",
            "gl": "RU",
            "userAgent": CHROME_UA
        }
    })
}

fn ytm_post(endpoint: &str, cookie: &str, mut body: Value) -> Result<Value, String> {
    if let Some(obj) = body.as_object_mut() {
        obj.insert("context".into(), ytm_web_context());
    }
    let url = format!("{}/youtubei/v1/{}?prettyPrint=false", YTM_ORIGIN, endpoint);
    let cl = shared_ytm_client();
    let mut req = cl
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Origin", YTM_ORIGIN)
        .header("Referer", format!("{}/", YTM_ORIGIN))
        .header("X-Origin", YTM_ORIGIN)
        .header("X-Goog-AuthUser", "0")
        .header("X-YouTube-Client-Name", "67")
        .header("X-YouTube-Client-Version", YTM_WEB_VER)
        .header("Accept-Language", "ru-RU,ru;q=0.9,en-US;q=0.8,en;q=0.7");

    let clean = clean_cookie_header(cookie);
    if !clean.is_empty() {
        req = req.header("Cookie", &clean);
        if let Some(sapisid) = extract_sapisid(&clean) {
            req = req.header("Authorization", make_sapisidhash(&sapisid, YTM_ORIGIN));
        }
    }

    let resp = req
        .json(&body)
        .send()
        .map_err(|e| format!("YTM сеть ({}): {}", endpoint, e))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("YTM HTTP {} ({})", status.as_u16(), endpoint));
    }
    resp.json::<Value>()
        .map_err(|e| format!("YTM JSON ({}): {}", endpoint, e))
}

fn collect_by_key<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(map) => {
            if let Some(found) = map.get(key) {
                out.push(found);
            }
            for (_, val) in map {
                collect_by_key(val, key, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_by_key(item, key, out);
            }
        }
        _ => {}
    }
}

fn extract_runs_text(v: &Value) -> String {
    if let Some(s) = v["simpleText"].as_str() {
        return s.trim().to_string();
    }
    if let Some(runs) = v["runs"].as_array() {
        let mut out = String::new();
        for r in runs {
            if let Some(t) = r["text"].as_str() {
                out.push_str(t);
            }
        }
        return out.trim().to_string();
    }
    String::new()
}

fn parse_duration_str(s: &str) -> Option<f32> {
    let trimmed = s.trim();
    if !trimmed.contains(':') {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() == 2 {
        let m = parts[0].trim().parse::<u32>().ok()?;
        let sec = parts[1].trim().parse::<u32>().ok()?;
        return Some((m * 60 + sec) as f32);
    }
    if parts.len() == 3 {
        let h = parts[0].trim().parse::<u32>().ok()?;
        let m = parts[1].trim().parse::<u32>().ok()?;
        let sec = parts[2].trim().parse::<u32>().ok()?;
        return Some((h * 3600 + m * 60 + sec) as f32);
    }
    None
}

fn upscale_yt_thumb(raw: &str) -> String {
    if let Some(idx) = raw.find("=w") {
        let tail = &raw[idx..];
        if tail.contains("-h") {
            let prefix = &raw[..idx];
            return format!("{}=w544-h544-l90-rj", prefix);
        }
    }
    if let Some(idx) = raw.find("=s") {
        let tail = &raw[idx + 2..];
        if tail.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            let prefix = &raw[..idx];
            return format!("{}=s544-c-k-c0x00ffffff-no-rj", prefix);
        }
    }
    raw.to_string()
}

fn pick_best_thumb(v: &Value) -> Option<String> {
    let thumbs = v["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
        .as_array()
        .or_else(|| {
            v["thumbnailRenderer"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"].as_array()
        })
        .or_else(|| {
            v["foregroundThumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"].as_array()
        })
        .or_else(|| v["thumbnail"]["thumbnails"].as_array())?;
    thumbs
        .iter()
        .filter_map(|t| t["url"].as_str())
        .last()
        .map(upscale_yt_thumb)
}

fn extract_video_id(item: &Value) -> Option<String> {
    if let Some(id) = item["playlistItemData"]["videoId"].as_str() {
        if !id.is_empty() {
            return Some(id.to_string());
        }
    }
    if let Some(id) = item["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]
        ["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchEndpoint"]["videoId"]
        .as_str()
    {
        if !id.is_empty() {
            return Some(id.to_string());
        }
    }
    if let Some(cols) = item["flexColumns"].as_array() {
        for c in cols {
            if let Some(runs) =
                c["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array()
            {
                for r in runs {
                    if let Some(id) = r["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str() {
                        if !id.is_empty() {
                            return Some(id.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

fn parse_responsive_track(item: &Value, default_liked: bool) -> Option<TrackItem> {
    parse_responsive_track_ex(item, default_liked, None, None, None)
}

fn parse_responsive_track_ex(
    item: &Value,
    default_liked: bool,
    fallback_artist: Option<&str>,
    fallback_artist_id: Option<&str>,
    fallback_cover: Option<&str>,
) -> Option<TrackItem> {
    let vid = extract_video_id(item)?;
    let cols = item["flexColumns"].as_array()?;
    let title = cols
        .first()
        .map(|c| extract_runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]))
        .filter(|s| !s.is_empty())?;

    let mut artist_parts: Vec<String> = Vec::new();
    let mut artists_items: Vec<ArtistItem> = Vec::new();
    let mut artist_id: Option<String> = None;
    let mut album_id: Option<String> = None;
    let mut album_title: Option<String> = None;
    let mut dur_sec: Option<f32> = None;

    for col_idx in 1..cols.len().min(3) {
        let Some(runs) =
            cols[col_idx]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array()
        else {
            continue;
        };
        for r in runs {
            let txt = r["text"].as_str().unwrap_or("").trim();
            if txt.is_empty() || txt == "•" || txt == "·" || txt == "," || txt == "&" {
                continue;
            }
            if let Some(d) = parse_duration_str(txt) {
                dur_sec = Some(d);
                continue;
            }
            let lower = txt.to_lowercase();
            if matches!(
                lower.as_str(),
                "песня" | "song" | "видео" | "video" | "сингл" | "single" | "трек"
            ) || lower.contains("прослушив")
                || lower.contains("просмотр")
                || lower.contains("views")
                || lower.contains("plays")
            {
                continue;
            }
            let bid = r["navigationEndpoint"]["browseEndpoint"]["browseId"]
                .as_str()
                .unwrap_or("");
            let page_type = r["navigationEndpoint"]["browseEndpoint"]
                ["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]
                ["pageType"]
                .as_str()
                .unwrap_or("");
            let is_album_link = page_type == "MUSIC_PAGE_TYPE_ALBUM" || bid.starts_with("MPREb_");
            if is_album_link {
                if album_id.is_none() && !bid.is_empty() {
                    album_id = Some(format!("ytm_al_{}", bid));
                    album_title = Some(txt.to_string());
                }
                continue;
            }
            let is_artist_link =
                page_type == "MUSIC_PAGE_TYPE_ARTIST" || bid.starts_with("UC");
            if is_artist_link {
                let full_aid = if !bid.is_empty() {
                    format!("ytm_a_{}", bid)
                } else {
                    String::new()
                };
                if artist_id.is_none() && !full_aid.is_empty() {
                    artist_id = Some(full_aid.clone());
                }
                if !artist_parts.iter().any(|x| x == txt) {
                    artist_parts.push(txt.to_string());
                    artists_items.push(ArtistItem {
                        id: full_aid,
                        name: txt.to_string(),
                    });
                }
            } else if col_idx == 1 && artist_parts.is_empty() {
                artist_parts.push(txt.to_string());
                artists_items.push(ArtistItem {
                    id: String::new(),
                    name: txt.to_string(),
                });
            }
        }
    }

    if dur_sec.is_none() {
        if let Some(fcols) = item["fixedColumns"].as_array() {
            for fc in fcols {
                let t =
                    extract_runs_text(&fc["musicResponsiveListItemFixedColumnRenderer"]["text"]);
                if let Some(d) = parse_duration_str(&t) {
                    dur_sec = Some(d);
                    break;
                }
            }
        }
    }

    let artist = if !artist_parts.is_empty() {
        artist_parts.join(", ")
    } else if let Some(fa) = fallback_artist.filter(|s| !s.trim().is_empty()) {
        if artists_items.is_empty() {
            artists_items.push(ArtistItem {
                id: fallback_artist_id.unwrap_or("").to_string(),
                name: fa.to_string(),
            });
        }
        fa.to_string()
    } else {
        "YouTube Music".to_string()
    };

    if artist_id.is_none() {
        artist_id = fallback_artist_id.map(|s| s.to_string());
    }

    let cover_url = pick_best_thumb(item).or_else(|| fallback_cover.map(|s| s.to_string()));
    let playlist_item_id = item["playlistItemData"]["playlistSetVideoId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    Some(TrackItem {
        id: format!("ytm_{}", vid),
        provider: TrackProvider::YouTubeMusic,
        title,
        artist,
        artist_id,
        artists: artists_items,
        duration_sec: dur_sec.unwrap_or(180.0).max(1.0),
        liked: default_liked,
        cover_url,
        stream_hint: Some(vid),
        local_path: None,
        album_id,
        album_title,
        playlist_item_id,
    })
}

fn parse_two_row_playlist(item: &Value) -> Option<PlaylistEntry> {
    let browse_id = item["navigationEndpoint"]["browseEndpoint"]["browseId"]
        .as_str()?
        .to_string();
    if browse_id.is_empty() || browse_id == "VLLM" || browse_id == "FEmusic_liked_videos" {
        return None;
    }
    if !(browse_id.starts_with("VL") || browse_id.starts_with("MPREb_")) {
        return None;
    }
    let title = extract_runs_text(&item["title"]);
    if title.is_empty() {
        return None;
    }
    let sub = extract_runs_text(&item["subtitle"]);
    let subtitle = if sub.is_empty() {
        "YouTube Music".to_string()
    } else {
        sub
    };
    Some(PlaylistEntry {
        title: title.clone(),
        subtitle,
        cover_url: pick_best_thumb(item),
        source: PlaylistSource::YtmPlaylist { browse_id, title },
    })
}

pub fn verify_ytm_cookie(cookie: &str) -> Result<String, String> {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() {
        return Err("Вставьте Cookie с music.youtube.com".into());
    }
    if extract_sapisid(&clean).is_none() {
        return Err("В Cookie нет SAPISID / __Secure-3PAPISID (вы вошли в аккаунт?)".into());
    }
    let v = ytm_post("account/account_menu", &clean, json!({}))?;
    let mut headers = Vec::new();
    collect_by_key(&v, "activeAccountHeaderRenderer", &mut headers);
    if let Some(hdr) = headers.first() {
        let name = extract_runs_text(&hdr["accountName"]);
        if !name.is_empty() {
            return Ok(name);
        }
    }
    Err("Не удалось подтвердить сессию Google (Cookie устарели или неполные)".into())
}

fn extract_ytm_continuation(v: &Value) -> Option<String> {
    let mut ncds = Vec::new();
    collect_by_key(v, "nextContinuationData", &mut ncds);
    for c in ncds {
        if let Some(tok) = c["continuation"].as_str().filter(|s| !s.is_empty()) {
            return Some(tok.to_string());
        }
    }
    let mut cmds = Vec::new();
    collect_by_key(v, "continuationCommand", &mut cmds);
    for c in cmds {
        if let Some(tok) = c["token"].as_str().filter(|s| !s.is_empty()) {
            return Some(tok.to_string());
        }
    }
    None
}

fn infer_ytm_album_kind(sub: &str, shelf_hint: Option<&str>) -> Option<String> {
    let low = sub.to_lowercase();
    let sh = shelf_hint.unwrap_or("").to_lowercase();
    if low.contains("сингл") || low.contains("single") || low.contains("мини-альбом") || low.contains("ep")
        || sh.contains("сингл") || sh.contains("single")
    {
        Some("single".to_string())
    } else {
        Some("album".to_string())
    }
}

fn parse_ytm_liked_artist(item: &Value) -> Option<LikedArtistItem> {
    let nav = &item["navigationEndpoint"]["browseEndpoint"];
    let raw_bid = nav["browseId"].as_str()?;
    let page_type = nav["browseEndpointContextSupportedConfigs"]
        ["browseEndpointContextMusicConfig"]["pageType"]
        .as_str()
        .unwrap_or("");
    let uc = raw_bid.strip_prefix("MPLA").unwrap_or(raw_bid);
    if !uc.starts_with("UC")
        && page_type != "MUSIC_PAGE_TYPE_ARTIST"
        && page_type != "MUSIC_PAGE_TYPE_LIBRARY_ARTIST"
    {
        return None;
    }
    let cols = item["flexColumns"].as_array()?;
    let name = cols
        .first()
        .map(|c| extract_runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]))
        .filter(|s| !s.is_empty())?;
    Some(LikedArtistItem {
        id: format!("ytm_a_{}", uc),
        provider: TrackProvider::YouTubeMusic,
        name,
        avatar_url: pick_best_thumb(item),
    })
}

pub fn fetch_ytm_init(
    cookie: &str,
) -> Result<(Option<String>, Vec<PlaylistEntry>, Vec<TrackItem>, Vec<LikedArtistItem>), String> {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() || extract_sapisid(&clean).is_none() {
        return Err("Недействительные Cookie YouTube Music".into());
    }

    let mut account_name: Option<String> = None;
    for attempt in 0..3 {
        match verify_ytm_cookie(&clean) {
            Ok(nm) => {
                crate::models::dev_log("YTM", format!("Аккаунт подтверждён: {}", nm));
                account_name = Some(nm);
                break;
            }
            Err(e) => {
                crate::models::dev_log("YTM", format!("verify_ytm_cookie попытка {} err: {}", attempt + 1, e));
                if attempt < 2 && e.contains("сеть") {
                    thread::sleep(Duration::from_millis(700 * (attempt as u64 + 1)));
                } else {
                    break;
                }
            }
        }
    }

    let (liked_tracks, playlists, liked_artists) = std::thread::scope(|s| {
        let c1 = clean.as_str();
        let c2 = clean.as_str();
        let c3 = clean.as_str();

        let h_likes = s.spawn(move || -> Vec<TrackItem> {
            let mut liked = Vec::new();
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(256);
            for bid in ["FEmusic_liked_videos", "VLLM"] {
                if let Ok(mut v) = ytm_post("browse", c1, json!({ "browseId": bid })) {
                    for page in 0..50 {
                        let mut items = Vec::new();
                        collect_by_key(&v, "musicResponsiveListItemRenderer", &mut items);
                        let mut added = 0usize;
                        for item in items {
                            if let Some(tr) = parse_responsive_track(item, true) {
                                if seen.insert(tr.id.clone()) {
                                    liked.push(tr);
                                    added += 1;
                                }
                            }
                        }
                        let Some(cont) = extract_ytm_continuation(&v) else { break };
                        if added == 0 && page > 0 { break; }
                        match ytm_post("browse", c1, json!({ "continuation": cont })) {
                            Ok(next_v) => v = next_v,
                            Err(_) => break,
                        }
                    }
                    if !liked.is_empty() {
                        break;
                    }
                }
            }
            liked
        });

        let h_pls = s.spawn(move || -> Vec<PlaylistEntry> {
            let mut pls: Vec<PlaylistEntry> = Vec::new();
            for pl_bid in ["FEmusic_liked_playlists", "FEmusic_library_landing"] {
                if let Ok(mut v) = ytm_post("browse", c2, json!({ "browseId": pl_bid })) {
                    let max_pages = if pl_bid == "FEmusic_liked_playlists" { 25 } else { 5 };
                    for page in 0..max_pages {
                        let mut cards = Vec::new();
                        collect_by_key(&v, "musicTwoRowItemRenderer", &mut cards);
                        let mut added = 0usize;
                        for card in cards {
                            if let Some(pl) = parse_two_row_playlist(card) {
                                if !pls.iter().any(|p| p.source == pl.source) {
                                    pls.push(pl);
                                    added += 1;
                                }
                            }
                        }
                        let Some(cont) = extract_ytm_continuation(&v) else { break };
                        if added == 0 && page > 0 { break; }
                        match ytm_post("browse", c2, json!({ "continuation": cont })) {
                            Ok(next_v) => v = next_v,
                            Err(_) => break,
                        }
                    }
                }
            }
            pls
        });

        let h_art = s.spawn(move || -> Vec<LikedArtistItem> {
            let mut artists: Vec<LikedArtistItem> = Vec::new();
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(64);
            for ar_bid in ["FEmusic_library_corpus_artists", "FEmusic_library_corpus_track_artists"] {
                if let Ok(mut v) = ytm_post("browse", c3, json!({ "browseId": ar_bid })) {
                    for page in 0..20 {
                        let mut items = Vec::new();
                        collect_by_key(&v, "musicResponsiveListItemRenderer", &mut items);
                        let mut added = 0usize;
                        for item in items {
                            if let Some(ar) = parse_ytm_liked_artist(item) {
                                if seen.insert(ar.id.clone()) {
                                    artists.push(ar);
                                    added += 1;
                                }
                            }
                        }
                        let Some(cont) = extract_ytm_continuation(&v) else { break };
                        if added == 0 && page > 0 { break; }
                        match ytm_post("browse", c3, json!({ "continuation": cont })) {
                            Ok(nv) => v = nv,
                            Err(_) => break,
                        }
                    }
                    if !artists.is_empty() {
                        break;
                    }
                }
            }
            artists
        });

        (
            h_likes.join().unwrap_or_default(),
            h_pls.join().unwrap_or_default(),
            h_art.join().unwrap_or_default(),
        )
    });

    spawn_ensure_ytm_tools_bg();
    if !liked_tracks.is_empty() {
        let first_ids: Vec<String> = liked_tracks.iter().take(2).map(|t| t.id.clone()).collect();
        prefetch_ytm_urls(first_ids, clean.clone());
    }
    Ok((account_name, playlists, liked_tracks, liked_artists))
}

fn extract_year_from_text(s: &str) -> Option<u32> {
    for tok in s.split(|c: char| !c.is_ascii_digit()) {
        if tok.len() == 4 {
            if let Ok(y) = tok.parse::<u32>() {
                if (1950..=2100).contains(&y) {
                    return Some(y);
                }
            }
        }
    }
    None
}

fn parse_ytm_compact_count(raw: &str) -> Option<u64> {
    let low = raw.to_lowercase();
    let mult: f64 = if low.contains("млрд") || low.contains("billion") || low.contains(" b ") || low.ends_with('b') {
        1_000_000_000.0
    } else if low.contains("млн") || low.contains("million") || low.contains(" m ") || low.ends_with('m') {
        1_000_000.0
    } else if low.contains("тыс") || low.contains("thousand") || low.contains(" k ") || low.ends_with('k') {
        1_000.0
    } else {
        1.0
    };

    let mut num_buf = String::new();
    let mut started = false;
    for ch in low.chars() {
        if ch.is_ascii_digit() {
            num_buf.push(ch);
            started = true;
        } else if started && (ch == '.' || ch == ',' || ch == ' ' || ch == '\u{00A0}') {
            num_buf.push(ch);
        } else if started {
            break;
        }
    }
    let trimmed = num_buf.trim().replace('\u{00A0}', " ");
    if trimmed.is_empty() {
        return None;
    }

    if mult > 1.0 {
        let norm = trimmed.replace(' ', "").replace(',', ".");
        let val = norm.parse::<f64>().ok()?;
        let res = (val * mult).round() as u64;
        if res > 0 { Some(res) } else { None }
    } else {
        let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
        digits.parse::<u64>().ok().filter(|&n| n > 0)
    }
}

fn parse_ytm_two_row_album(card: &Value, fallback_artist: &str) -> Option<AlbumItem> {
    let nav = &card["navigationEndpoint"]["browseEndpoint"];
    let bid = nav["browseId"].as_str()?;
    let page_type = nav["browseEndpointContextSupportedConfigs"]
        ["browseEndpointContextMusicConfig"]["pageType"]
        .as_str()
        .unwrap_or("");
    if !(bid.starts_with("MPREb_") || page_type == "MUSIC_PAGE_TYPE_ALBUM") {
        return None;
    }
    let title = extract_runs_text(&card["title"]);
    if title.is_empty() {
        return None;
    }
    let sub = extract_runs_text(&card["subtitle"]);
    let year = extract_year_from_text(&sub);
    let kind = infer_ytm_album_kind(&sub, None);
    Some(AlbumItem {
        id: format!("ytm_al_{}", bid),
        title,
        artist: fallback_artist.to_string(),
        year,
        cover_url: pick_best_thumb(card),
        kind,
    })
}

fn parse_ytm_responsive_artist(item: &Value) -> Option<ArtistItem> {
    let nav = &item["navigationEndpoint"]["browseEndpoint"];
    let bid = nav["browseId"].as_str()?;
    let page_type = nav["browseEndpointContextSupportedConfigs"]
        ["browseEndpointContextMusicConfig"]["pageType"]
        .as_str()
        .unwrap_or("");
    if !(bid.starts_with("UC") && (page_type.is_empty() || page_type == "MUSIC_PAGE_TYPE_ARTIST")) {
        return None;
    }
    let cols = item["flexColumns"].as_array()?;
    let name = cols
        .first()
        .map(|c| extract_runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]))
        .filter(|s| !s.is_empty())?;
    Some(ArtistItem {
        id: format!("ytm_a_{}", bid),
        name,
    })
}

fn parse_ytm_responsive_album(item: &Value) -> Option<AlbumItem> {
    let nav = &item["navigationEndpoint"]["browseEndpoint"];
    let bid = nav["browseId"].as_str()?;
    let page_type = nav["browseEndpointContextSupportedConfigs"]
        ["browseEndpointContextMusicConfig"]["pageType"]
        .as_str()
        .unwrap_or("");
    if !(bid.starts_with("MPREb_") || page_type == "MUSIC_PAGE_TYPE_ALBUM") {
        return None;
    }
    let cols = item["flexColumns"].as_array()?;
    let title = cols
        .first()
        .map(|c| extract_runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]))
        .filter(|s| !s.is_empty())?;
    let sub = cols
        .get(1)
        .map(|c| extract_runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]))
        .unwrap_or_default();
    let year = extract_year_from_text(&sub);
    let mut artist = String::new();
    if let Some(runs) = cols
        .get(1)
        .and_then(|c| c["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array())
    {
        for r in runs {
            let txt = r["text"].as_str().unwrap_or("").trim();
            let low = txt.to_lowercase();
            if txt.is_empty()
                || txt == "•"
                || txt == "·"
                || extract_year_from_text(txt).is_some()
                || matches!(low.as_str(), "альбом" | "album" | "сингл" | "single" | "ep")
            {
                continue;
            }
            artist = txt.to_string();
            break;
        }
    }
    if artist.is_empty() {
        artist = "YouTube Music".to_string();
    }
    let kind = infer_ytm_album_kind(&sub, None);
    Some(AlbumItem {
        id: format!("ytm_al_{}", bid),
        title,
        artist,
        year,
        cover_url: pick_best_thumb(item),
        kind,
    })
}

pub fn fetch_ytm_playlist_tracks(cookie: &str, browse_id: &str) -> Result<Vec<TrackItem>, String> {
    let clean = clean_cookie_header(cookie);
    let raw_id = browse_id.strip_prefix("ytm_al_").unwrap_or(browse_id);
    let bid = if raw_id.starts_with("VL")
        || raw_id.starts_with("MPRE")
        || raw_id.starts_with("FE")
    {
        raw_id.to_string()
    } else {
        format!("VL{}", raw_id)
    };
    let v = ytm_post("browse", &clean, json!({ "browseId": bid }))?;

    let mut hdr_cover: Option<String> = None;
    let mut hdr_artist: Option<String> = None;
    let mut hdr_artist_id: Option<String> = None;

    for hdr_key in ["musicResponsiveHeaderRenderer", "musicDetailHeaderRenderer"] {
        let mut hdrs = Vec::new();
        collect_by_key(&v, hdr_key, &mut hdrs);
        if let Some(hdr) = hdrs.first() {
            if hdr_cover.is_none() {
                hdr_cover = pick_best_thumb(hdr);
            }
            for field in ["straplineTextOne", "subtitle"] {
                if let Some(runs) = hdr[field]["runs"].as_array() {
                    for r in runs {
                        let r_bid = r["navigationEndpoint"]["browseEndpoint"]["browseId"]
                            .as_str()
                            .unwrap_or("");
                        let txt = r["text"].as_str().unwrap_or("").trim();
                        if r_bid.starts_with("UC") && !txt.is_empty() {
                            hdr_artist = Some(txt.to_string());
                            hdr_artist_id = Some(format!("ytm_a_{}", r_bid));
                            break;
                        }
                    }
                }
                if hdr_artist.is_some() {
                    break;
                }
            }
        }
    }

    let mut out = Vec::new();
    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(128);
    let mut cur_v = v;
    for page in 0..50 {
        let mut items = Vec::new();
        collect_by_key(&cur_v, "musicResponsiveListItemRenderer", &mut items);
        let mut added = 0usize;
        for item in items {
            if let Some(tr) = parse_responsive_track_ex(
                item,
                false,
                hdr_artist.as_deref(),
                hdr_artist_id.as_deref(),
                hdr_cover.as_deref(),
            ) {
                if seen_ids.insert(tr.id.clone()) {
                    out.push(tr);
                    added += 1;
                }
            }
        }
        let Some(cont) = extract_ytm_continuation(&cur_v) else { break };
        if added == 0 && page > 0 { break; }
        match ytm_post("browse", &clean, json!({ "continuation": cont })) {
            Ok(nv) => cur_v = nv,
            Err(_) => break,
        }
    }
    Ok(out)
}

pub fn search_ytm_all(
    cookie: &str,
    query: &str,
) -> Result<(Vec<ArtistItem>, Vec<AlbumItem>, Vec<TrackItem>), String> {
    let clean = clean_cookie_header(cookie);

    let (all_res, songs_res) = std::thread::scope(|s| {
        let c1 = clean.as_str();
        let c2 = clean.as_str();
        let h_all = s.spawn(move || ytm_post("search", c1, json!({ "query": query })).ok());
        let h_songs = s.spawn(move || {
            ytm_post(
                "search",
                c2,
                json!({ "query": query, "params": "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D" }),
            )
        });
        (
            h_all.join().ok().flatten(),
            h_songs.join().map_err(|_| "YTM поиск: поток упал".to_string()).and_then(|r| r),
        )
    });

    let mut artists: Vec<ArtistItem> = Vec::new();
    let mut albums: Vec<AlbumItem> = Vec::new();
    let mut tracks: Vec<TrackItem> = Vec::new();

    if let Some(av) = &all_res {
        let mut cards = Vec::new();
        collect_by_key(av, "musicCardShelfRenderer", &mut cards);
        for card in cards {
            if let Some(runs) = card["title"]["runs"].as_array() {
                if let Some(r0) = runs.first() {
                    let bid = r0["navigationEndpoint"]["browseEndpoint"]["browseId"]
                        .as_str()
                        .unwrap_or("");
                    let name = r0["text"].as_str().unwrap_or("").trim();
                    if bid.starts_with("UC") && !name.is_empty() {
                        let aid = format!("ytm_a_{}", bid);
                        if !artists.iter().any(|a| a.id == aid) {
                            artists.push(ArtistItem {
                                id: aid,
                                name: name.to_string(),
                            });
                        }
                    }
                }
            }
        }

        let mut items = Vec::new();
        collect_by_key(av, "musicResponsiveListItemRenderer", &mut items);
        for item in items {
            if artists.len() < 6 {
                if let Some(a) = parse_ytm_responsive_artist(item) {
                    if !artists.iter().any(|x| x.id == a.id) {
                        artists.push(a);
                    }
                    continue;
                }
            }
            if albums.len() < 12 {
                if let Some(al) = parse_ytm_responsive_album(item) {
                    if !albums.iter().any(|x| x.id == al.id) {
                        albums.push(al);
                    }
                    continue;
                }
            }
            if let Some(tr) = parse_responsive_track(item, false) {
                if !tracks.iter().any(|x| x.id == tr.id) {
                    tracks.push(tr);
                }
            }
        }
    }

    if let Ok(sv) = songs_res {
        let mut items = Vec::new();
        collect_by_key(&sv, "musicResponsiveListItemRenderer", &mut items);
        let mut song_tracks = Vec::new();
        for item in items {
            if let Some(tr) = parse_responsive_track(item, false) {
                if !song_tracks.iter().any(|x: &TrackItem| x.id == tr.id) {
                    song_tracks.push(tr);
                }
            }
        }
        if !song_tracks.is_empty() {
            for tr in tracks {
                if !song_tracks.iter().any(|x| x.id == tr.id) {
                    song_tracks.push(tr);
                }
            }
            tracks = song_tracks;
        }
    } else if tracks.is_empty() && all_res.is_none() {
        return Err("YTM поиск не удался".into());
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

    Ok((artists, albums, tracks))
}

pub fn search_ytm(cookie: &str, query: &str) -> Result<Vec<TrackItem>, String> {
    search_ytm_all(cookie, query).map(|(_, _, tracks)| tracks)
}

pub fn fetch_ytm_artist_profile(
    cookie: &str,
    artist_id: Option<&str>,
    fallback_name: &str,
) -> Result<ArtistProfile, String> {
    let clean = clean_cookie_header(cookie);

    let channel_id = if let Some(raw) = artist_id {
        let stripped = raw.strip_prefix("ytm_a_").unwrap_or(raw).trim();
        if stripped.starts_with("UC") {
            stripped.to_string()
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let resolved_uc = if !channel_id.is_empty() {
        channel_id
    } else {
        let mut found_uc: Option<String> = None;
        let low_q = fallback_name.trim().to_lowercase();
        for body in [
            json!({ "query": fallback_name, "params": "EgWKAQIgAWoKEAkQBRAKEAMQBA%3D%3D" }),
            json!({ "query": fallback_name }),
        ] {
            if let Ok(sv) = ytm_post("search", &clean, body) {
                let mut candidates: Vec<(String, String)> = Vec::new();
                let mut cards = Vec::new();
                collect_by_key(&sv, "musicCardShelfRenderer", &mut cards);
                for card in cards {
                    if let Some(r0) = card["title"]["runs"].as_array().and_then(|a| a.first()) {
                        let bid = r0["navigationEndpoint"]["browseEndpoint"]["browseId"]
                            .as_str()
                            .unwrap_or("");
                        let nm = r0["text"].as_str().unwrap_or("").trim();
                        if bid.starts_with("UC") && !nm.is_empty() {
                            candidates.push((bid.to_string(), nm.to_string()));
                        }
                    }
                }
                let mut items = Vec::new();
                collect_by_key(&sv, "musicResponsiveListItemRenderer", &mut items);
                for item in items {
                    if let Some(a) = parse_ytm_responsive_artist(item) {
                        if let Some(uc) = a.id.strip_prefix("ytm_a_") {
                            candidates.push((uc.to_string(), a.name));
                        }
                    }
                }
                if let Some((uc, _)) = candidates
                    .iter()
                    .find(|(_, nm)| nm.trim().to_lowercase() == low_q)
                    .or_else(|| candidates.first())
                {
                    found_uc = Some(uc.clone());
                    break;
                }
            }
        }
        found_uc.ok_or_else(|| format!("YTM: исполнитель «{}» не найден", fallback_name))?
    };

    let v = ytm_post("browse", &clean, json!({ "browseId": resolved_uc }))?;

    let mut name = fallback_name.to_string();
    let mut avatar_url: Option<String> = None;
    let mut monthly_listeners: Option<u64> = None;
    let mut subscribers: Option<u64> = None;

    for hdr_key in ["musicImmersiveHeaderRenderer", "musicVisualHeaderRenderer"] {
        let mut hdrs = Vec::new();
        collect_by_key(&v, hdr_key, &mut hdrs);
        if let Some(hdr) = hdrs.first() {
            let t = extract_runs_text(&hdr["title"]);
            if !t.is_empty() {
                name = t;
            }
            if avatar_url.is_none() {
                avatar_url = pick_best_thumb(hdr);
            }
            let ml_txt = extract_runs_text(&hdr["monthlyListenerCount"]);
            if !ml_txt.is_empty() {
                monthly_listeners = parse_ytm_compact_count(&ml_txt);
            }
            let sub_btn = &hdr["subscriptionButton"]["subscribeButtonRenderer"];
            for f in [
                "subscriberCountText",
                "longSubscriberCountText",
                "shortSubscriberCountText",
            ] {
                let st = extract_runs_text(&sub_btn[f]);
                if !st.is_empty() {
                    if let Some(n) = parse_ytm_compact_count(&st) {
                        subscribers = Some(n);
                        break;
                    }
                }
            }
            break;
        }
    }

    let full_artist_id = format!("ytm_a_{}", resolved_uc);

    let mut popular_tracks: Vec<TrackItem> = Vec::new();
    let mut songs_browse_id: Option<String> = None;

    let mut shelves = Vec::new();
    collect_by_key(&v, "musicShelfRenderer", &mut shelves);
    for sh in shelves {
        let mut items = Vec::new();
        collect_by_key(sh, "musicResponsiveListItemRenderer", &mut items);
        let mut added_here = 0usize;
        for item in items {
            if let Some(tr) = parse_responsive_track_ex(
                item,
                false,
                Some(&name),
                Some(&full_artist_id),
                None,
            ) {
                if !popular_tracks.iter().any(|x| x.id == tr.id) {
                    popular_tracks.push(tr);
                    added_here += 1;
                }
            }
        }
        if added_here > 0 && songs_browse_id.is_none() {
            if let Some(bid) = sh["bottomEndpoint"]["browseEndpoint"]["browseId"].as_str() {
                if bid.starts_with("VL") || bid.starts_with("MPAD") {
                    songs_browse_id = Some(bid.to_string());
                }
            }
        }
    }

    let mut albums: Vec<AlbumItem> = Vec::new();
    let mut seen_album_ids: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(64);
    let mut more_release_endpoints: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    let mut carousels = Vec::new();
    collect_by_key(&v, "musicCarouselShelfRenderer", &mut carousels);
    for car in carousels {
        let shelf_title = extract_runs_text(&car["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"]);
        let shelf_low = shelf_title.to_lowercase();
        let is_single_shelf = shelf_low.contains("сингл") || shelf_low.contains("single") || shelf_low.contains("ep");
        let is_release_shelf = is_single_shelf
            || shelf_low.contains("альбом")
            || shelf_low.contains("album")
            || shelf_low.contains("релиз")
            || shelf_low.contains("release");

        let mut cards = Vec::new();
        collect_by_key(car, "musicTwoRowItemRenderer", &mut cards);
        let mut shelf_had_albums = false;
        for card in cards {
            if let Some(mut al) = parse_ytm_two_row_album(card, &name) {
                if is_single_shelf {
                    al.kind = Some("single".to_string());
                }
                shelf_had_albums = true;
                if seen_album_ids.insert(al.id.clone()) {
                    albums.push(al);
                }
            }
        }

        if shelf_had_albums || is_release_shelf {
            let hdr_r = &car["header"]["musicCarouselShelfBasicHeaderRenderer"];
            let more_ep = &hdr_r["moreContentButton"]["buttonRenderer"]["navigationEndpoint"]["browseEndpoint"];
            let title_ep = &hdr_r["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"];
            let ep = if more_ep["browseId"].as_str().is_some() { more_ep } else { title_ep };
            if let Some(mbid) = ep["browseId"].as_str().filter(|s| !s.is_empty()) {
                let mparams = ep["params"].as_str().map(|s| s.to_string());
                let kind_hint = if is_single_shelf { Some("single".to_string()) } else { None };
                if !more_release_endpoints.iter().any(|(b, p, _)| b == mbid && p == &mparams) {
                    more_release_endpoints.push((mbid.to_string(), mparams, kind_hint));
                }
            }
        }
    }

    // Параллельно догружаем ВСЕ треки артиста (songs_browse_id) и ВСЕ релизы без лимитов 40 / 160
    let (extra_tracks, extra_albums) = std::thread::scope(|s| {
        let clean_ref = clean.as_str();
        let name_ref = name.as_str();
        let h_tr = s.spawn(move || -> Vec<TrackItem> {
            if let Some(sbid) = songs_browse_id {
                fetch_ytm_playlist_tracks(clean_ref, &sbid).unwrap_or_default()
            } else {
                Vec::new()
            }
        });
        let h_al = s.spawn(move || -> Vec<AlbumItem> {
            let mut list = Vec::new();
            let mut seen = std::collections::HashSet::with_capacity(64);
            for (mbid, mparams, kind_hint) in more_release_endpoints.into_iter().take(6) {
                let req_body = match mparams {
                    Some(p) => json!({ "browseId": mbid, "params": p }),
                    None => json!({ "browseId": mbid }),
                };
                if let Ok(mut mv) = ytm_post("browse", clean_ref, req_body) {
                    for page in 0..30 {
                        let mut cards = Vec::new();
                        collect_by_key(&mv, "musicTwoRowItemRenderer", &mut cards);
                        let mut added = 0usize;
                        for card in cards {
                            if let Some(mut al) = parse_ytm_two_row_album(card, name_ref) {
                                if let Some(kh) = &kind_hint {
                                    al.kind = Some(kh.clone());
                                }
                                if seen.insert(al.id.clone()) {
                                    list.push(al);
                                    added += 1;
                                }
                            }
                        }
                        let Some(cont) = extract_ytm_continuation(&mv) else { break };
                        if added == 0 && page > 0 { break; }
                        match ytm_post("browse", clean_ref, json!({ "continuation": cont })) {
                            Ok(nv) => mv = nv,
                            Err(_) => break,
                        }
                    }
                }
            }
            list
        });
        (
            h_tr.join().unwrap_or_default(),
            h_al.join().unwrap_or_default(),
        )
    });

    let mut seen_track_ids: std::collections::HashSet<String> =
        popular_tracks.iter().map(|t| t.id.clone()).collect();
    for tr in extra_tracks {
        if seen_track_ids.insert(tr.id.clone()) {
            popular_tracks.push(tr);
        }
    }
    for al in extra_albums {
        if seen_album_ids.insert(al.id.clone()) {
            albums.push(al);
        }
    }

    Ok(ArtistProfile {
        id: full_artist_id,
        provider: TrackProvider::YouTubeMusic,
        name,
        avatar_url,
        monthly_listeners,
        total_plays: None,
        likes_or_followers: subscribers,
        albums,
        popular_tracks,
    })
}

pub fn set_ytm_like_remote(cookie: &str, track_id: &str, like: bool) {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() || extract_sapisid(&clean).is_none() {
        return;
    }
    let vid = track_id.strip_prefix("ytm_").unwrap_or(track_id);
    let ep = if like { "like/like" } else { "like/removelike" };
    match ytm_post(ep, &clean, json!({ "target": { "videoId": vid } })) {
        Ok(_) => crate::models::dev_log("YTM", format!("{} {} OK", ep, vid)),
        Err(e) => crate::models::dev_log("YTM", format!("{} {} ERR: {}", ep, vid, e)),
    }
}

pub fn set_ytm_artist_like_remote(cookie: &str, artist_id: &str, like: bool) -> bool {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() || extract_sapisid(&clean).is_none() {
        return false;
    }
    let ch_id = artist_id.strip_prefix("ytm_a_").unwrap_or(artist_id).trim();
    if ch_id.is_empty() {
        return false;
    }
    let ep = if like {
        "subscription/subscribe"
    } else {
        "subscription/unsubscribe"
    };
    ytm_post(ep, &clean, json!({ "channelIds": [ch_id] })).is_ok()
}

pub fn create_ytm_playlist(cookie: &str, title: &str) -> Result<PlaylistEntry, String> {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() || extract_sapisid(&clean).is_none() {
        return Err("Войдите в YouTube Music во вкладке Аккаунты".into());
    }
    let v = ytm_post(
        "playlist/create",
        &clean,
        json!({ "title": title, "description": "", "privacyStatus": "PRIVATE" }),
    )?;
    let pid = v["playlistId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "YTM: не удалось создать плейлист".to_string())?;
    let browse_id = format!("VL{}", pid);
    Ok(PlaylistEntry {
        title: title.to_string(),
        subtitle: "YouTube Music".to_string(),
        cover_url: None,
        source: PlaylistSource::YtmPlaylist {
            browse_id,
            title: title.to_string(),
        },
    })
}

pub fn delete_ytm_playlist(cookie: &str, browse_id: &str) -> Result<(), String> {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() || extract_sapisid(&clean).is_none() {
        return Err("Войдите в YouTube Music".into());
    }
    let pid = browse_id.strip_prefix("VL").unwrap_or(browse_id);
    ytm_post("playlist/delete", &clean, json!({ "playlistId": pid }))?;
    Ok(())
}

pub fn rename_ytm_playlist(cookie: &str, browse_id: &str, new_title: &str) -> Result<(), String> {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() || extract_sapisid(&clean).is_none() {
        return Err("Войдите в YouTube Music".into());
    }
    let pid = browse_id.strip_prefix("VL").unwrap_or(browse_id);
    let v = ytm_post(
        "browse/edit_playlist",
        &clean,
        json!({
            "playlistId": pid,
            "actions": [{
                "action": "ACTION_SET_PLAYLIST_NAME",
                "playlistName": new_title
            }]
        }),
    )?;
    if v["status"].as_str() == Some("STATUS_FAILED") {
        return Err("YTM отклонил переименование плейлиста".into());
    }
    Ok(())
}

pub fn add_track_to_ytm_playlist(cookie: &str, browse_id: &str, track_id: &str) -> Result<(), String> {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() || extract_sapisid(&clean).is_none() {
        return Err("Войдите в YouTube Music".into());
    }
    let pid = browse_id.strip_prefix("VL").unwrap_or(browse_id);
    let vid = track_id.strip_prefix("ytm_").unwrap_or(track_id);
    let v = ytm_post(
        "browse/edit_playlist",
        &clean,
        json!({
            "playlistId": pid,
            "actions": [{ "action": "ACTION_ADD_VIDEO", "addedVideoId": vid }]
        }),
    )?;
    if v["status"].as_str() == Some("STATUS_FAILED") {
        return Err("YTM отклонил добавление трека в этот плейлист".into());
    }
    Ok(())
}

pub fn remove_track_from_ytm_playlist(
    cookie: &str,
    browse_id: &str,
    track_id: &str,
    set_video_id: Option<&str>,
) -> Result<(), String> {
    let clean = clean_cookie_header(cookie);
    if clean.is_empty() || extract_sapisid(&clean).is_none() {
        return Err("Войдите в YouTube Music".into());
    }
    let pid = browse_id.strip_prefix("VL").unwrap_or(browse_id);
    let vid = track_id.strip_prefix("ytm_").unwrap_or(track_id);

    let mut svid = set_video_id.map(|s| s.to_string()).filter(|s| !s.is_empty());
    if svid.is_none() {
        if let Ok(tracks) = fetch_ytm_playlist_tracks(&clean, browse_id) {
            svid = tracks
                .into_iter()
                .find(|t| t.id == track_id || t.stream_hint.as_deref() == Some(vid))
                .and_then(|t| t.playlist_item_id);
        }
    }
    let svid = svid.ok_or_else(|| "YTM: не найден playlistSetVideoId трека".to_string())?;
    let v = ytm_post(
        "browse/edit_playlist",
        &clean,
        json!({
            "playlistId": pid,
            "actions": [{
                "action": "ACTION_REMOVE_VIDEO",
                "setVideoId": svid,
                "removedVideoId": vid
            }]
        }),
    )?;
    if v["status"].as_str() == Some("STATUS_FAILED") {
        return Err("YTM отклонил удаление трека".into());
    }
    Ok(())
}

fn demux_mpegts_audio(ts: &[u8]) -> Option<Vec<u8>> {
    let mut start = 0usize;
    while start + 376 < ts.len() {
        if ts[start] == 0x47 && ts[start + 188] == 0x47 && ts[start + 376] == 0x47 {
            break;
        }
        start += 1;
    }
    if start + 376 >= ts.len() {
        return None;
    }

    let mut audio_pid: Option<u16> = None;
    let mut out = Vec::with_capacity(ts.len() / 2);

    let mut pos = start;
    while pos + 188 <= ts.len() {
        let pkt = &ts[pos..pos + 188];
        pos += 188;
        if pkt[0] != 0x47 {
            continue;
        }
        let pusi = (pkt[1] & 0x40) != 0;
        let pid = (((pkt[1] & 0x1F) as u16) << 8) | (pkt[2] as u16);
        let afc = (pkt[3] >> 4) & 0x03;
        if afc == 0 || afc == 2 {
            continue;
        }
        let mut idx = 4usize;
        if afc == 3 {
            if idx >= 188 {
                continue;
            }
            let afl = pkt[idx] as usize;
            idx += 1 + afl;
        }
        if idx >= 188 {
            continue;
        }
        let payload = &pkt[idx..188];

        if pusi && payload.len() >= 9 && payload[0] == 0x00 && payload[1] == 0x00 && payload[2] == 0x01 {
            let stream_id = payload[3];
            // MPEG/AAC audio stream IDs: 0xC0..=0xDF
            if (0xC0..=0xDF).contains(&stream_id) {
                if audio_pid.is_none() {
                    audio_pid = Some(pid);
                }
                if audio_pid == Some(pid) {
                    let pes_hdr_len = payload[8] as usize;
                    let data_start = 9 + pes_hdr_len;
                    if data_start < payload.len() {
                        out.extend_from_slice(&payload[data_start..]);
                    }
                }
            }
        } else if audio_pid == Some(pid) {
            out.extend_from_slice(payload);
        }
    }

    if out.len() <= 8192 {
        return None;
    }

    // Выравниваем начало буфера на первый валидный ADTS syncword (0xFFFx)
    if let Some(sync_pos) = out.windows(2).position(|w| w[0] == 0xFF && (w[1] & 0xF6) == 0xF0) {
        if sync_pos > 0 && sync_pos < 4096 {
            out.drain(..sync_pos);
        }
    }

    Some(out)
}

fn ytm_tools_dir() -> PathBuf {
    let dir = app_data_dir().join("tools");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn tools_download_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn cached_tools_slot() -> &'static Mutex<Option<(PathBuf, Option<PathBuf>, bool)>> {
    // (ytdlp_path, qjs_path, is_onedir)
    static SLOT: OnceLock<Mutex<Option<(PathBuf, Option<PathBuf>, bool)>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn tools_http_client() -> reqwest::blocking::Client {
    static CL: OnceLock<crate::net_proxy::HotClient> = OnceLock::new();
    CL.get_or_init(|| {
        crate::net_proxy::HotClient::new(|b| {
            b.user_agent("Ostinato/4.4")
                .connect_timeout(Duration::from_secs(12))
                .timeout(Duration::from_secs(180))
        })
    })
    .get()
}

fn fmt_err_chain(e: &dyn std::error::Error) -> String {
    let mut parts = vec![e.to_string()];
    let mut cur = e.source();
    while let Some(s) = cur {
        let txt = s.to_string();
        if !parts.last().map(|p| p.contains(&txt)).unwrap_or(false) {
            parts.push(txt);
        }
        cur = s.source();
    }
    parts.join(" -> ")
}

fn stream_http_client() -> reqwest::blocking::Client {
    static CL: OnceLock<crate::net_proxy::HotClient> = OnceLock::new();
    CL.get_or_init(|| {
        crate::net_proxy::HotClient::new(|b| {
            b.user_agent(CHROME_UA)
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(12))
                .pool_max_idle_per_host(6)
        })
    })
    .get()
}

/// Находит системный curl.exe (встроен в Windows 10/11: нативный Schannel TLS + HTTP/2 + старт ~20 мс!)
fn find_system_curl() -> Option<PathBuf> {
    static CURL_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    CURL_PATH
        .get_or_init(|| {
            #[cfg(windows)]
            {
                let sys = PathBuf::from(r"C:\Windows\System32\curl.exe");
                if sys.is_file() {
                    return Some(sys);
                }
            }
            let probe = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" })
                .arg("--version")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if probe.map(|s| s.success()).unwrap_or(false) {
                Some(PathBuf::from(if cfg!(windows) { "curl.exe" } else { "curl" }))
            } else {
                None
            }
        })
        .clone()
}

fn vr_probe_client() -> reqwest::blocking::Client {
    static CL: OnceLock<crate::net_proxy::HotClient> = OnceLock::new();
    CL.get_or_init(|| {
        crate::net_proxy::HotClient::new(|b| {
            b.user_agent(CHROME_UA)
                .connect_timeout(Duration::from_secs(2))
                .timeout(Duration::from_secs(3))
                .pool_max_idle_per_host(6)
        })
    })
    .get()
}

fn download_file_atomic(url: &str, dest: &Path, min_bytes: u64) -> Result<(), String> {
    if std::fs::metadata(dest).map(|m| m.len() >= min_bytes).unwrap_or(false) {
        return Ok(());
    }
    let tmp = dest.with_extension("download.tmp");
    let _ = std::fs::remove_file(&tmp);

    let mut resp = tools_http_client()
        .get(url)
        .send()
        .map_err(|e| format!("Скачивание {}: {}", url, e))?
        .error_for_status()
        .map_err(|e| format!("HTTP при скачивании: {}", e))?;

    let mut file = std::fs::File::create(&tmp).map_err(|e| format!("Запись файла: {}", e))?;
    let written = std::io::copy(&mut resp, &mut file)
        .map_err(|e| format!("Ошибка загрузки файла: {}", e))?;
    drop(file);

    if written < min_bytes {
        let _ = std::fs::remove_file(&tmp);
        return Err("Скачанный компонент повреждён или неполный".into());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }

    let _ = std::fs::remove_file(dest);
    std::fs::rename(&tmp, dest).map_err(|e| format!("Переименование файла: {}", e))?;
    Ok(())
}

fn find_onedir_ytdlp(root: &Path) -> Option<PathBuf> {
    let direct = root.join("yt-dlp.exe");
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(root).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            let nested = p.join("yt-dlp.exe");
            if nested.is_file() {
                return Some(nested);
            }
        }
    }
    None
}

fn install_ytdlp_onedir_win() -> Result<PathBuf, String> {
    let tools_dir = ytm_tools_dir();
    let final_dir = tools_dir.join("ytdlp_onedir");
    if let Some(exe) = find_onedir_ytdlp(&final_dir) {
        return Ok(exe);
    }

    let zip_path = tools_dir.join("yt-dlp_win.zip");
    download_file_atomic(
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_win.zip",
        &zip_path,
        4_000_000,
    )?;

    let tmp_dir = tools_dir.join("ytdlp_onedir_tmp");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("mkdir tmp_dir: {}", e))?;

    const MAX_YTDLP_FILES: usize = 2_500;
    const MAX_YTDLP_BYTES: u64 = 250 * 1024 * 1024;

    let file = std::fs::File::open(&zip_path).map_err(|e| format!("open zip: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("zip: {}", e))?;
    let mut total_extracted: u64 = 0;
    for i in 0..archive.len().min(MAX_YTDLP_FILES) {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = tmp_dir.join(rel);
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(&out_path);
        } else {
            let rem = MAX_YTDLP_BYTES.saturating_sub(total_extracted);
            if rem == 0 {
                let _ = std::fs::remove_dir_all(&tmp_dir);
                return Err("Архив yt-dlp превышает лимит 250 МБ".into());
            }
            if let Some(parent) = out_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let mut out_f = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
            let mut limited = std::io::Read::take(entry, rem + 1);
            let n = std::io::copy(&mut limited, &mut out_f).map_err(|e| e.to_string())?;
            total_extracted = total_extracted.saturating_add(n);
            if total_extracted > MAX_YTDLP_BYTES {
                let _ = std::fs::remove_dir_all(&tmp_dir);
                return Err("Архив yt-dlp превышает лимит 250 МБ".into());
            }
        }
    }
    let _ = std::fs::remove_file(&zip_path);

    if find_onedir_ytdlp(&tmp_dir).is_none() {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        return Err("В архиве yt-dlp_win.zip не найден yt-dlp.exe".into());
    }

    let _ = std::fs::remove_dir_all(&final_dir);
    std::fs::rename(&tmp_dir, &final_dir).map_err(|e| format!("rename onedir: {}", e))?;
    find_onedir_ytdlp(&final_dir).ok_or_else(|| "yt-dlp.exe не найден после распаковки".into())
}

fn spawn_upgrade_to_onedir_bg() {
    #[cfg(windows)]
    {
        static UPGRADING: AtomicBool = AtomicBool::new(false);
        if UPGRADING.swap(true, Ordering::SeqCst) {
            return;
        }
        thread::spawn(|| {
            if let Ok(onedir_exe) = install_ytdlp_onedir_win() {
                if let Ok(mut slot) = cached_tools_slot().lock() {
                    if let Some((_, qjs, _)) = slot.clone() {
                        *slot = Some((onedir_exe, qjs, true));
                    }
                }
            }
        });
    }
}

fn find_existing_binary(names: &[&str]) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    dirs.push(ytm_tools_dir());
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd);
    }
    dirs.push(app_data_dir());

    for dir in dirs {
        for &name in names {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

static YTDLP_PREFETCH_CANCEL: AtomicBool = AtomicBool::new(false);

fn ytdlp_exec_gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

pub fn cancel_ytm_prefetch() {
    YTDLP_PREFETCH_CANCEL.store(true, Ordering::SeqCst);
}

fn run_cmd_with_timeout_ex(
    mut cmd: Command,
    timeout: Duration,
    cancel_fn: Option<&dyn Fn() -> bool>,
    low_priority: bool,
) -> Result<(bool, String, String), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let flags = if low_priority {
            0x0800_0000 | 0x0000_4000
        } else {
            0x0800_0000
        };
        cmd.creation_flags(flags);
    }

    let mut child = cmd.spawn().map_err(|e| format!("Запуск процесса: {}", e))?;
    let mut tree_guard = bind_child_to_kill_job(&child);
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_h = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let err_h = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let started = Instant::now();
    let mut cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if cancel_fn.map(|f| f()).unwrap_or(false) {
                    cancelled = true;
                    tree_guard.terminate_tree();
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                if started.elapsed() >= timeout {
                    tree_guard.terminate_tree();
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(35));
            }
            Err(_) => {
                tree_guard.terminate_tree();
                break None;
            }
        }
    };

    tree_guard.terminate_tree();
    let stdout_s = out_h.join().unwrap_or_default();
    let stderr_s = err_h.join().unwrap_or_default();

    match status {
        Some(st) => Ok((st.success(), stdout_s, stderr_s)),
        None => {
            if cancelled {
                Err("Отменено".into())
            } else {
                Err("Таймаут ожидания yt-dlp".into())
            }
        }
    }
}

fn run_cmd_with_timeout(cmd: Command, timeout: Duration) -> Result<(bool, String, String), String> {
    run_cmd_with_timeout_ex(cmd, timeout, None, false)
}

fn qjs_works(path: &Path) -> bool {
    let mut cmd = Command::new(path);
    cmd.arg("--version");
    matches!(run_cmd_with_timeout(cmd, Duration::from_secs(3)), Ok((true, _, _)))
}

fn ensure_ytm_tools() -> Result<(PathBuf, Option<PathBuf>), String> {
    if let Ok(slot) = cached_tools_slot().lock() {
        if let Some((ytdlp, qjs, is_onedir)) = slot.as_ref() {
            if ytdlp.is_file() {
                if !*is_onedir {
                    spawn_upgrade_to_onedir_bg();
                }
                return Ok((ytdlp.clone(), qjs.clone()));
            }
        }
    }

    let _guard = tools_download_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    // Повторная проверка после захвата мьютекса
    if let Ok(slot) = cached_tools_slot().lock() {
        if let Some((ytdlp, qjs, _)) = slot.as_ref() {
            if ytdlp.is_file() {
                return Ok((ytdlp.clone(), qjs.clone()));
            }
        }
    }

    let tools_dir = ytm_tools_dir();
    let onedir_dir = tools_dir.join("ytdlp_onedir");

    let (ytdlp_bin, is_onedir) = if cfg!(windows) {
        if let Some(exe) = find_onedir_ytdlp(&onedir_dir) {
            (exe, true)
        } else if let Some(existing_onefile) = find_existing_binary(&["yt-dlp.exe", "yt-dlp"]) {
            // Сразу используем уже скачанный yt-dlp.exe без ожидания, а быструю распакованную сборку докачиваем в фоне
            spawn_upgrade_to_onedir_bg();
            (existing_onefile, false)
        } else {
            match install_ytdlp_onedir_win() {
                Ok(exe) => (exe, true),
                Err(_) => {
                    let target = tools_dir.join("yt-dlp.exe");
                    download_file_atomic(
                        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
                        &target,
                        2_000_000,
                    )?;
                    (target, false)
                }
            }
        }
    } else if let Some(p) = find_existing_binary(&["yt-dlp"]) {
        (p, true)
    } else {
        let target = tools_dir.join("yt-dlp");
        download_file_atomic(
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp",
            &target,
            2_000_000,
        )?;
        (target, true)
    };

    let mut qjs_bin = find_existing_binary(&["qjs.exe", "qjs"]);
    if let Some(p) = &qjs_bin {
        if !qjs_works(p) {
            let _ = std::fs::remove_file(p);
            qjs_bin = None;
        }
    }
    if qjs_bin.is_none() && cfg!(windows) {
        let target = tools_dir.join("qjs.exe");
        for url in [
            "https://github.com/quickjs-ng/quickjs/releases/latest/download/qjs-windows-x86_64.exe",
            "https://github.com/quickjs-ng/quickjs/releases/latest/download/qjs-windows-x86.exe",
        ] {
            let _ = std::fs::remove_file(&target);
            if download_file_atomic(url, &target, 250_000).is_ok() && qjs_works(&target) {
                qjs_bin = Some(target);
                break;
            }
        }
    }

    if let Ok(mut slot) = cached_tools_slot().lock() {
        *slot = Some((ytdlp_bin.clone(), qjs_bin.clone(), is_onedir));
    }

    Ok((ytdlp_bin, qjs_bin))
}

pub fn spawn_ensure_ytm_tools_bg() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(|| {
        let _ = ensure_ytm_tools();
    });
}

struct TempCookieFile(PathBuf);

impl TempCookieFile {
    fn path(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for TempCookieFile {
    fn drop(&mut self) {
        if let Ok(meta) = std::fs::metadata(&self.0) {
            let zeros = vec![0u8; meta.len().min(65_536) as usize];
            let _ = std::fs::write(&self.0, &zeros);
        }
        let _ = std::fs::remove_file(&self.0);
    }
}

fn write_netscape_cookies_file(cookie_header: &str) -> Option<TempCookieFile> {
    let clean = clean_cookie_header(cookie_header);
    if clean.is_empty() {
        return None;
    }
    // Удаляем устаревший постоянный файл кук, если он остался от прошлых версий
    let _ = std::fs::remove_file(ytm_tools_dir().join("ytm_cookies.txt"));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let path = ytm_tools_dir().join(format!("c_{:x}.tmp", nanos & 0xFFFF_FFFF));
    let mut text = String::from("# Netscape HTTP Cookie File\n");
    let exp = "2147483647";

    for part in clean.split(';') {
        let Some((k, v)) = part.trim().split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.is_empty() || val.is_empty() {
            continue;
        }
        let secure = if key.starts_with("__Secure-") || key.starts_with("__Host-") || key.contains("PSID") {
            "TRUE"
        } else {
            "FALSE"
        };
        text.push_str(&format!(".youtube.com\tTRUE\t/\t{}\t{}\t{}\t{}\n", secure, exp, key, val));
    }

    if std::fs::write(&path, text).is_ok() {
        Some(TempCookieFile(path))
    } else {
        let _ = std::fs::remove_file(&path);
        None
    }
}

fn parse_total_from_content_range(header_val: &str) -> Option<u64> {
    let (_, total_str) = header_val.rsplit_once('/')?;
    total_str.trim().parse::<u64>().ok()
}

/// Проверяет, находится ли полный MP4-атом `moov` уже внутри буфера `data`.
/// Если `moov` лежит в конце файла (не faststart), запускать symphonia probe до полной загрузки нельзя.
fn mp4_has_complete_moov(data: &[u8]) -> bool {
    let mut pos = 0usize;
    let mut seen_ftyp = false;
    while pos + 8 <= data.len() {
        let sz32 = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as u64;
        let box_type = &data[pos + 4..pos + 8];
        let box_len: u64 = if sz32 == 1 {
            if pos + 16 > data.len() {
                return false;
            }
            u64::from_be_bytes([
                data[pos + 8], data[pos + 9], data[pos + 10], data[pos + 11],
                data[pos + 12], data[pos + 13], data[pos + 14], data[pos + 15],
            ])
        } else if sz32 == 0 {
            return false;
        } else {
            sz32
        };
        if box_len < 8 {
            return false;
        }
        if box_type == b"ftyp" {
            seen_ftyp = true;
        }
        if box_type == b"moov" {
            return (pos as u64).saturating_add(box_len) <= data.len() as u64;
        }
        let next = (pos as u64).saturating_add(box_len);
        if next > data.len() as u64 {
            return false;
        }
        pos = next as usize;
    }
    // Если это вообще не MP4 (например ADTS/WebM), считаем заголовок достаточным
    !seen_ftyp
}

fn append_range_query(url: &str, start: u64, end: u64) -> Option<String> {
    if url.contains("range=") {
        return None;
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    Some(format!("{}{}range={}-{}", url, sep, start, end))
}

/// Скачивает один диапазон байтов через потоковое чтение по 16 КБ с мгновенной отменой.
/// Если HTTP-заголовок `Range` отклонён YouTube CDN, делает одну быструю попытку через query `&range=a-b`.
fn fetch_range_streamed(
    cl: &reqwest::blocking::Client,
    url: &str,
    ua: &str,
    start: u64,
    end: u64,
    cancel_buf: Option<&Arc<StreamBuffer>>,
) -> Option<Vec<u8>> {
    let is_cancelled = || cancel_buf.map(|b| b.is_cancelled()).unwrap_or(false);
    let max_len = (end.saturating_sub(start) + 1) as usize;

    let read_resp = |mut resp: reqwest::blocking::Response| -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(max_len.min(512 * 1024));
        let mut tmp = [0u8; 16 * 1024];
        loop {
            if is_cancelled() {
                return None;
            }
            match resp.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    out.extend_from_slice(&tmp[..n]);
                    if out.len() > max_len + 4096 {
                        // Сервер проигнорировал Range и шлёт весь файл с 0 — обрываем
                        return None;
                    }
                }
                Err(_) => return None,
            }
        }
        if out.is_empty() { None } else { Some(out) }
    };

    if is_cancelled() {
        return None;
    }

    // Попытка 1: стандартный HTTP Range header
    if let Ok(resp) = cl
        .get(url)
        .header("User-Agent", ua)
        .header("Range", format!("bytes={}-{}", start, end))
        .send()
        .and_then(|r| r.error_for_status())
    {
        if resp.status().as_u16() == 206 || start == 0 {
            if let Some(bytes) = read_resp(resp) {
                return Some(bytes);
            }
        }
    }

    if is_cancelled() {
        return None;
    }

    // Попытка 2: нативный query-параметр YouTube `&range=start-end`
    if let Some(q_url) = append_range_query(url, start, end) {
        if let Ok(resp) = cl
            .get(&q_url)
            .header("User-Agent", ua)
            .send()
            .and_then(|r| r.error_for_status())
        {
            if let Some(bytes) = read_resp(resp) {
                return Some(bytes);
            }
        }
    }

    None
}

fn download_direct_url_cancellable(
    url: &str,
    ua: &str,
    known_size: Option<u64>,
    cancel_buf: Option<&Arc<StreamBuffer>>,
) -> Result<Vec<u8>, String> {
    if url.contains(".m3u8") {
        return Err("HLS URL — передаём в yt-dlp".into());
    }
    let is_cancelled = || cancel_buf.map(|b| b.is_cancelled()).unwrap_or(false);
    if is_cancelled() {
        return Err("Отменено".into());
    }
    let cl = stream_http_client();
    let first_chunk_end: u64 = 524_287; // 512 КБ

    let is_web_ua = ua.contains("Mozilla/");
    let mut req0 = cl
        .get(url)
        .header("User-Agent", ua)
        .header("Range", format!("bytes=0-{}", first_chunk_end));
    if is_web_ua {
        req0 = req0
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/");
    }
    let mut first_resp = req0
        .send()
        .map_err(|e| format!("HTTP range0: {}", e))?
        .error_for_status()
        .map_err(|e| format!("HTTP status0: {}", e))?;

    let status = first_resp.status().as_u16();
    let total_from_hdr = first_resp
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_total_from_content_range)
        .or(known_size);

    let mut first_bytes = Vec::with_capacity(512 * 1024);
    let mut tmp = [0u8; 16 * 1024];
    loop {
        if is_cancelled() {
            return Err("Отменено".into());
        }
        match first_resp.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => first_bytes.extend_from_slice(&tmp[..n]),
            Err(e) => return Err(format!("read range0: {}", e)),
        }
    }

    if status == 200 {
        if first_bytes.len() < 8192 {
            return Err("Пустой ответ потока".into());
        }
        return Ok(first_bytes);
    }

    let Some(total) = total_from_hdr else {
        return Err("Неизвестный Content-Range".into());
    };

    if (first_bytes.len() as u64) >= total {
        return Ok(first_bytes);
    }
    if total > 60 * 1024 * 1024 {
        return Err("Слишком большой аудиопоток".into());
    }

    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&first_bytes);

    let mut start = first_bytes.len() as u64;
    let chunk_sz: u64 = 512 * 1024;
    while start < total {
        if is_cancelled() {
            return Err("Отменено".into());
        }
        let end = (start + chunk_sz - 1).min(total - 1);
        let Some(chunk) = fetch_range_streamed(&cl, url, ua, start, end, cancel_buf) else {
            return Err("Сбой скачивания чанка потока".into());
        };
        start += chunk.len() as u64;
        out.extend_from_slice(&chunk);
    }

    if out.len() < 8192 {
        return Err("Поток оказался пустым".into());
    }
    Ok(out)
}

fn download_direct_url_parallel(
    url: &str,
    ua: &str,
    known_size: Option<u64>,
) -> Result<Vec<u8>, String> {
    download_direct_url_cancellable(url, ua, known_size, None)
}

fn extract_ytdlp_err_line(stderr: &str, stdout: &str) -> String {
    for src in [stderr, stdout] {
        if let Some(line) = src.lines().rev().find(|l| l.contains("ERROR:")) {
            let trimmed = line.trim().strip_prefix("ERROR:").unwrap_or(line.trim()).trim();
            return trimmed.chars().take(100).collect();
        }
    }
    for src in [stderr, stdout] {
        if let Some(line) = src.lines().rev().find(|l| !l.trim().is_empty()) {
            return line.trim().chars().take(100).collect();
        }
    }
    "ошибка загрузки".into()
}

fn find_downloaded_output(dir: &Path, exact: &Path, prefix: &str) -> Option<PathBuf> {
    if exact.is_file() {
        return Some(exact.to_path_buf());
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                if name.starts_with(prefix) && !name.ends_with(".part") {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn cleanup_prefix_files(dir: &Path, prefix: &str) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                if name.starts_with(prefix) {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }
}

fn apply_common_ytdlp_args(
    cmd: &mut Command,
    tools_dir: &Path,
    cache_dir: &Path,
    qjs_bin: Option<&PathBuf>,
    cookie_opt: Option<&PathBuf>,
) {
    cmd.current_dir(tools_dir);
    let has_local_ejs = cache_dir.join("ejs").exists()
        || std::fs::read_dir(cache_dir)
            .ok()
            .map(|mut rd| {
                rd.any(|e| {
                    e.ok()
                        .and_then(|x| x.file_name().into_string().ok())
                        .map(|n| n.contains("ejs") || n.contains("yt-dlp-ejs"))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);

    cmd.args([
        "-4",
        "-f",
        "140/139/141/bestaudio[ext=m4a][protocol^=http]/bestaudio[acodec^=mp4a][protocol^=http]/18/bestaudio/best",
        "--no-playlist",
        "--no-warnings",
        "--no-check-formats",
        "--socket-timeout",
        "7",
        "--extractor-args",
        "youtube:player_skip=configs,initial_data;skip=translated_subs",
        "--cache-dir",
    ])
    .arg(cache_dir);
    if let Some(proxy_url) = crate::net_proxy::active_proxy_url() {
        cmd.args(["--proxy", &proxy_url]);
    }

    if !has_local_ejs {
        cmd.args(["--remote-components", "ejs:github"]);
    }

    // V8 JIT (deno / node) решает JS-челлендж в 15x быстрее интерпретатора QuickJS (~0.3s vs 4-6s)!
    cmd.args(["--js-runtimes", "deno", "--js-runtimes", "node"]);
    if let Some(qjs) = qjs_bin {
        if qjs.parent() == Some(tools_dir) {
            cmd.args(["--js-runtimes", "quickjs"]);
        } else {
            cmd.arg("--js-runtimes")
                .arg(format!("quickjs:{}", qjs.display()));
        }
    }
    if let Some(cp) = cookie_opt {
        cmd.arg("--cookies").arg(cp);
    }
}

#[derive(Clone)]
struct CachedStreamUrl {
    url: String,
    known_size: Option<u64>,
    ua: String,
    from_direct_vr: bool,
    expires_at: Instant,
}

fn stream_url_cache() -> &'static Mutex<HashMap<String, CachedStreamUrl>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CachedStreamUrl>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn parse_url_ttl(url: &str) -> Duration {
    if let Some(pos) = url.find("expire=") {
        let rest = &url[pos + "expire=".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(exp_ts) = digits.parse::<u64>() {
            let now_ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if exp_ts > now_ts + 300 {
                let ttl = (exp_ts - now_ts - 180).min(4 * 3600);
                return Duration::from_secs(ttl);
            }
        }
    }
    Duration::from_secs(3 * 3600)
}

fn get_cached_stream_url(vid: &str) -> Option<CachedStreamUrl> {
    let mut map = stream_url_cache().lock().ok()?;
    let now = Instant::now();
    if let Some(entry) = map.get(vid) {
        if now < entry.expires_at {
            return Some(entry.clone());
        }
    }
    map.remove(vid);
    None
}

fn put_cached_stream_url_ex(vid: String, url: String, known_size: Option<u64>, ua: String, from_direct_vr: bool) {
    if vid.is_empty() || !url.starts_with("http") {
        return;
    }
    let ttl = parse_url_ttl(&url);
    if let Ok(mut map) = stream_url_cache().lock() {
        let now = Instant::now();
        if map.len() > 380 {
            map.retain(|_, v| now < v.expires_at);
        }
        map.insert(
            vid,
            CachedStreamUrl {
                url,
                known_size,
                ua,
                from_direct_vr,
                expires_at: now + ttl,
            },
        );
    }
}

fn put_cached_stream_url(vid: String, url: String, known_size: Option<u64>, ua: String) {
    put_cached_stream_url_ex(vid, url, known_size, ua, false);
}

fn evict_cached_stream_url(vid: &str) {
    if let Ok(mut map) = stream_url_cache().lock() {
        map.remove(vid);
    }
}

fn run_batch_prefetch_ytdlp(vids: &[String], cookie: &str) {
    if vids.is_empty() {
        return;
    }
    YTDLP_PREFETCH_CANCEL.store(false, Ordering::SeqCst);

    let mut need_ytdlp: Vec<String> = Vec::new();
    let to_probe: Vec<String> = vids
        .iter()
        .filter(|v| get_cached_stream_url(v).is_none())
        .cloned()
        .collect();
    if !to_probe.is_empty() {
        let ck_ref = cookie;
        let results: Vec<(String, Option<(String, String, Option<u64>)>)> = std::thread::scope(|s| {
            let handles: Vec<_> = to_probe
                .iter()
                .map(|vid| {
                    let v = vid.clone();
                    s.spawn(move || {
                        if YTDLP_PREFETCH_CANCEL.load(Ordering::Relaxed) {
                            return (v, None);
                        }
                        let r = resolve_direct_vr_url(&v, ck_ref);
                        (v, r)
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (vid, res) in results {
            if let Some((url, ua, clen)) = res {
                put_cached_stream_url_ex(vid, url, clen, ua, true);
            } else {
                need_ytdlp.push(vid);
            }
        }
    }

    if need_ytdlp.is_empty() || YTDLP_PREFETCH_CANCEL.load(Ordering::Relaxed) {
        return;
    }

    let Ok(_gate_guard) = ytdlp_exec_gate().try_lock() else {
        return;
    };
    if YTDLP_PREFETCH_CANCEL.load(Ordering::Relaxed) {
        return;
    }

    let Ok((ytdlp_bin, qjs_bin)) = ensure_ytm_tools() else {
        return;
    };
    let tools_dir = ytm_tools_dir();
    let cache_dir = tools_dir.join("ytdlp_cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    let cookies_path = write_netscape_cookies_file(cookie);

    let mut cmd = Command::new(&ytdlp_bin);
    apply_common_ytdlp_args(
        &mut cmd,
        &tools_dir,
        &cache_dir,
        qjs_bin.as_ref(),
        cookies_path.as_ref().map(|c| c.path()),
    );
    cmd.args([
        "--ignore-errors",
        "--skip-download",
        "--print",
        "%(id)s|||%(url)s|||%(filesize,filesize_approx)s|||%(http_headers.User-Agent)s",
    ]);
    for vid in &need_ytdlp {
        cmd.arg(format!("https://www.youtube.com/watch?v={}", vid));
    }

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_4000);
    }

    let Ok(mut child) = cmd.spawn() else {
        return;
    };
    let mut tree_guard = bind_child_to_kill_job(&child);
    let Some(stdout_pipe) = child.stdout.take() else {
        tree_guard.terminate_tree();
        let _ = child.kill();
        let _ = child.wait();
        return;
    };

    let reader_h = thread::spawn(move || {
        let reader = BufReader::new(stdout_pipe);
        for line_res in reader.lines() {
            let Ok(line) = line_res else {
                break;
            };
            let trimmed = line.trim();
            let mut parts = trimmed.split("|||");
            let Some(vid) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(url) = parts
                .next()
                .map(str::trim)
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            else {
                continue;
            };
            let known_sz = parts.next().and_then(|s| s.trim().parse::<u64>().ok());
            let ua = parts
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "NA" && *s != "None")
                .unwrap_or(CHROME_UA)
                .to_string();
            put_cached_stream_url(vid.to_string(), url.to_string(), known_sz, ua);
        }
    });

    let started = Instant::now();
    let deadline = Duration::from_secs(24);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if YTDLP_PREFETCH_CANCEL.load(Ordering::Relaxed) || started.elapsed() >= deadline {
                    tree_guard.terminate_tree();
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                tree_guard.terminate_tree();
                break;
            }
        }
    }
    tree_guard.terminate_tree();
    let _ = reader_h.join();
}

pub fn prefetch_ytm_urls(track_ids: Vec<String>, cookie: String) {
    if track_ids.is_empty() {
        return;
    }
    static PREFETCH_TX: OnceLock<Sender<(Vec<String>, String)>> = OnceLock::new();
    let tx = PREFETCH_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(Vec<String>, String)>();
        thread::spawn(move || {
            while let Ok((mut latest_ids, mut latest_cookie)) = rx.recv() {
                thread::sleep(Duration::from_millis(180));
                while let Ok((newer_ids, newer_cookie)) = rx.try_recv() {
                    latest_ids = newer_ids;
                    latest_cookie = newer_cookie;
                }

                let mut batch: Vec<String> = Vec::new();
                for raw_id in latest_ids {
                    if !raw_id.starts_with("ytm_") {
                        continue;
                    }
                    if cached_audio_path(&raw_id).is_some() {
                        continue;
                    }
                    let vid = raw_id.strip_prefix("ytm_").unwrap_or(&raw_id);
                    if vid.is_empty() || get_cached_stream_url(vid).is_some() {
                        continue;
                    }
                    if !batch.iter().any(|x| x == vid) {
                        batch.push(vid.to_string());
                    }
                    if batch.len() >= 6 {
                        break;
                    }
                }

                if !batch.is_empty() {
                    run_batch_prefetch_ytdlp(&batch, &latest_cookie);
                }
            }
        });
        tx
    });
    let _ = tx.send((track_ids, cookie));
}

fn is_onedir_active() -> bool {
    cached_tools_slot()
        .lock()
        .ok()
        .and_then(|s| s.as_ref().map(|(_, _, od)| *od))
        .unwrap_or(false)
}

fn mark_direct_vr_failed() {
    let fails = DIRECT_INNERTUBE_FAILS.fetch_add(1, Ordering::Relaxed) + 1;
    if fails >= 3 {
        DIRECT_INNERTUBE_FAILS.store(0, Ordering::Relaxed);
        if let Ok(mut g) = direct_vr_blocked_until().lock() {
            *g = Some(Instant::now() + Duration::from_secs(30));
        }
    }
}

/// Запускает yt-dlp --print (захватывает gate ТОЛЬКО на время работы дочернего процесса, не на HTTP!)
fn resolve_url_via_ytdlp(
    video_id: &str,
    cookie_opt: Option<&PathBuf>,
    cancel_buf: Option<&Arc<StreamBuffer>>,
    log_buf: &mut String,
) -> Result<(String, Option<u64>, String), String> {
    let is_cancelled = || cancel_buf.map(|b| b.is_cancelled()).unwrap_or(false);
    if is_cancelled() {
        return Err("Отменено".into());
    }
    let (ytdlp_bin, qjs_bin) = ensure_ytm_tools()?;
    let onedir = is_onedir_active();
    let tools_dir = ytm_tools_dir();
    let cache_dir = tools_dir.join("ytdlp_cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    let watch_url = format!("https://www.youtube.com/watch?v={}", video_id);

    let t0 = Instant::now();
    let mut cmd = Command::new(&ytdlp_bin);
    apply_common_ytdlp_args(&mut cmd, &tools_dir, &cache_dir, qjs_bin.as_ref(), cookie_opt);
    cmd.args([
        "--skip-download",
        "--print",
        "%(url)s|||%(filesize,filesize_approx)s|||%(http_headers.User-Agent)s",
    ])
    .arg(&watch_url);

    let mode_lbl = if cookie_opt.is_some() { "fast_url_cookies" } else { "fast_url_guest" };
    let res = {
        cancel_ytm_prefetch();
        let _gate = ytdlp_exec_gate().lock().unwrap_or_else(|e| e.into_inner());
        if is_cancelled() {
            return Err("Отменено".into());
        }
        run_cmd_with_timeout_ex(cmd, Duration::from_secs(16), Some(&is_cancelled), false)
    };
    let resolve_ms = t0.elapsed().as_millis();

    match res {
        Ok((ok, stdout_s, stderr_s)) => {
            crate::models::dev_log(
                "YTM",
                format!(
                    "{} yt-dlp --print ({}, onedir={}) {} in {}ms{}",
                    video_id,
                    mode_lbl,
                    onedir,
                    if ok { "OK" } else { "ERR" },
                    resolve_ms,
                    if !ok { format!(": {}", extract_ytdlp_err_line(&stderr_s, &stdout_s)) } else { String::new() }
                ),
            );
            log_buf.push_str(&format!(
                "=== {} (ok={}, onedir={}, resolve={}ms) ===
STDERR:
{}
",
                mode_lbl, ok, onedir, resolve_ms, stderr_s
            ));
            if !ok {
                return Err(format!("yt-dlp: {}", extract_ytdlp_err_line(&stderr_s, &stdout_s)));
            }
            let Some(line) = stdout_s
                .lines()
                .map(str::trim)
                .find(|l| l.starts_with("http://") || l.starts_with("https://"))
            else {
                return Err("yt-dlp не вернул ссылку".into());
            };
            let mut parts = line.split("|||");
            let url = parts.next().unwrap_or("").trim().to_string();
            let known_sz = parts.next().and_then(|s| s.trim().parse::<u64>().ok());
            let ua = parts
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "NA" && *s != "None")
                .unwrap_or(CHROME_UA)
                .to_string();
            Ok((url, known_sz, ua))
        }
        Err(e) => {
            crate::models::dev_log(
                "YTM",
                format!("{} yt-dlp --print ({}) FAIL in {}ms: {}", video_id, mode_lbl, resolve_ms, e),
            );
            Err(e)
        }
    }
}

/// Прямое скачивание аудио силами самого yt-dlp (резервный путь, если Rust HTTP был отклонён CDN)
fn download_file_via_ytdlp_direct(
    track_id: &str,
    video_id: &str,
    cookie_opt: Option<&PathBuf>,
    cancel_buf: Option<&Arc<StreamBuffer>>,
    log_buf: &mut String,
) -> Result<Vec<u8>, String> {
    let is_cancelled = || cancel_buf.map(|b| b.is_cancelled()).unwrap_or(false);
    if is_cancelled() {
        return Err("Отменено".into());
    }
    let (ytdlp_bin, qjs_bin) = ensure_ytm_tools()?;
    let tools_dir = ytm_tools_dir();
    let cache_dir = tools_dir.join("ytdlp_cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    let watch_url = format!("https://www.youtube.com/watch?v={}", video_id);

    let safe_id: String = track_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let prefix = format!("dl_{}_{}", safe_id, (nanos & 0xFFFF_FFFF));
    let out_file = tools_dir.join(format!("{}.m4a", prefix));
    cleanup_prefix_files(&tools_dir, &prefix);

    let mut cmd = Command::new(&ytdlp_bin);
    apply_common_ytdlp_args(&mut cmd, &tools_dir, &cache_dir, qjs_bin.as_ref(), cookie_opt);
    cmd.args([
        "--no-part",
        "--no-progress",
        "--force-overwrites",
        "-o",
    ])
    .arg(&out_file)
    .arg(&watch_url);

    let mode_lbl = if cookie_opt.is_some() { "fallback_cookies" } else { "fallback_guest" };
    let res = {
        cancel_ytm_prefetch();
        let _gate = ytdlp_exec_gate().lock().unwrap_or_else(|e| e.into_inner());
        if is_cancelled() {
            cleanup_prefix_files(&tools_dir, &prefix);
            return Err("Отменено".into());
        }
        run_cmd_with_timeout_ex(cmd, Duration::from_secs(24), Some(&is_cancelled), false)
    };

    match res {
        Ok((ok, stdout_s, stderr_s)) => {
            log_buf.push_str(&format!(
                "=== {} (ok={}) ===
STDOUT:
{}
STDERR:
{}
",
                mode_lbl, ok, stdout_s, stderr_s
            ));
            let _ = std::fs::write(tools_dir.join("last_ytdlp.log"), &log_buf);
            if !ok {
                cleanup_prefix_files(&tools_dir, &prefix);
                return Err(format!("yt-dlp: {}", extract_ytdlp_err_line(&stderr_s, &stdout_s)));
            }
            let Some(actual_file) = find_downloaded_output(&tools_dir, &out_file, &prefix) else {
                cleanup_prefix_files(&tools_dir, &prefix);
                return Err("yt-dlp завершил работу, но файл не найден".into());
            };
            let raw = match std::fs::read(&actual_file) {
                Ok(b) => b,
                Err(e) => {
                    cleanup_prefix_files(&tools_dir, &prefix);
                    return Err(format!("Чтение файла yt-dlp: {}", e));
                }
            };
            cleanup_prefix_files(&tools_dir, &prefix);
            if raw.len() < 8192 {
                return Err("yt-dlp вернул пустой файл".into());
            }
            let playable = if raw.len() > 376 && raw[0] == 0x47 && raw[188] == 0x47 {
                demux_mpegts_audio(&raw).ok_or_else(|| "yt-dlp MPEG-TS без аудио".to_string())?
            } else {
                raw
            };
            verify_decodable_bytes(playable)
        }
        Err(e) => {
            cleanup_prefix_files(&tools_dir, &prefix);
            log_buf.push_str(&format!("=== {} RUN_ERR: {} ===
", mode_lbl, e));
            let _ = std::fs::write(tools_dir.join("last_ytdlp.log"), &log_buf);
            Err(format!("yt-dlp: {}", e))
        }
    }
}

fn download_via_ytdlp(track_id: &str, video_id: &str, cookie: &str) -> Result<Vec<u8>, String> {
    download_via_ytdlp_cancellable(track_id, video_id, cookie, None)
}

fn download_via_ytdlp_cancellable(
    track_id: &str,
    video_id: &str,
    cookie: &str,
    cancel_buf: Option<&Arc<StreamBuffer>>,
) -> Result<Vec<u8>, String> {
    let is_cancelled = || cancel_buf.map(|b| b.is_cancelled()).unwrap_or(false);
    if is_cancelled() {
        return Err("Отменено".into());
    }
    let tools_dir = ytm_tools_dir();
    let cookies_path = write_netscape_cookies_file(cookie);
    let primary_cookie = cookies_path.as_ref().map(|c| c.path());
    let mut log_buf = String::new();
    let mut last_err = String::new();

    // 1. Быстрый резолв URL через yt-dlp (1 попытка) + скачивание без удержания mutex
    match resolve_url_via_ytdlp(video_id, primary_cookie, cancel_buf, &mut log_buf) {
        Ok((url, known_sz, ua)) => {
            put_cached_stream_url_ex(video_id.to_string(), url.clone(), known_sz, ua.clone(), false);
            match download_direct_url_cancellable(&url, &ua, known_sz, cancel_buf) {
                Ok(raw) => {
                    let playable = if raw.len() > 376 && raw[0] == 0x47 && raw[188] == 0x47 {
                        demux_mpegts_audio(&raw).unwrap_or(raw)
                    } else {
                        raw
                    };
                    match verify_decodable_bytes(playable) {
                        Ok(valid) => {
                            let _ = std::fs::write(tools_dir.join("last_ytdlp.log"), &log_buf);
                            return Ok(valid);
                        }
                        Err(e) => {
                            evict_cached_stream_url(video_id);
                            log_buf.push_str(&format!("[verify] {}
", e));
                        }
                    }
                }
                Err(e) => {
                    evict_cached_stream_url(video_id);
                    if is_cancelled() {
                        return Err("Отменено".into());
                    }
                    log_buf.push_str(&format!("[direct] {}
", e));
                }
            }
        }
        Err(e) => {
            if is_cancelled() {
                return Err("Отменено".into());
            }
            log_buf.push_str(&format!("[resolve] {}
", e));
        }
    }

    // 2. Прямое скачивание файлом через yt-dlp (его собственный HTTP-движок обходит 403/SABR)
    let mut fb_attempts: Vec<Option<&PathBuf>> = Vec::new();
    if primary_cookie.is_some() {
        fb_attempts.push(primary_cookie);
    }
    fb_attempts.push(None);

    for ck in fb_attempts {
        if is_cancelled() {
            return Err("Отменено".into());
        }
        match download_file_via_ytdlp_direct(track_id, video_id, ck, cancel_buf, &mut log_buf) {
            Ok(valid) => return Ok(valid),
            Err(e) => last_err = e,
        }
    }

    let _ = std::fs::write(tools_dir.join("last_ytdlp.log"), &log_buf);
    Err(if last_err.is_empty() { "yt-dlp: не удалось скачать".into() } else { last_err })
}

static DIRECT_INNERTUBE_FAILS: AtomicU32 = AtomicU32::new(0);

fn direct_vr_blocked_until() -> &'static Mutex<Option<Instant>> {
    static BLOCKED: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    BLOCKED.get_or_init(|| Mutex::new(None))
}

fn pick_best_direct_audio_from_player(v: &Value) -> Option<(String, Option<u64>)> {
    let mut best_audio: Option<(u64, String, Option<u64>)> = None;
    let mut muxed_18: Option<(String, Option<u64>)> = None;
    for key in ["adaptiveFormats", "formats"] {
        if let Some(arr) = v["streamingData"][key].as_array() {
            for f in arr {
                let Some(url) = f["url"].as_str() else { continue };
                if url.contains(".m3u8") {
                    continue;
                }
                let mime = f["mimeType"].as_str().unwrap_or("");
                let itag = f["itag"].as_u64().unwrap_or(0);
                let clen = f["contentLength"].as_str().and_then(|s| s.parse::<u64>().ok());
                if mime.starts_with("audio/mp4") || matches!(itag, 139 | 140 | 141) {
                    let bitrate = f["bitrate"].as_u64().unwrap_or(0);
                    let score = if itag == 140 { bitrate + 500_000 } else { bitrate };
                    if best_audio.as_ref().map(|(sc, _, _)| score > *sc).unwrap_or(true) {
                        best_audio = Some((score, url.to_string(), clen));
                    }
                } else if itag == 18 && muxed_18.is_none() {
                    // Progressive MP4 (H.264 + AAC) от VISIONOS / WEB_EMBEDDED — Symphonia пропустит видео и сыграет AAC!
                    muxed_18 = Some((url.to_string(), clen));
                }
            }
        }
    }
    if let Some((_, u, c)) = best_audio {
        return Some((u, c));
    }
    if let Some(hls) = v["streamingData"]["hlsManifestUrl"]
        .as_str()
        .map(str::trim)
        .filter(|s| s.starts_with("http"))
    {
        return Some((hls.to_string(), None));
    }
    muxed_18
}

fn try_direct_vr_audio(vid: &str, cookie: &str) -> Option<Vec<u8>> {
    let (url, ua, clen) = resolve_direct_vr_url(vid, cookie)?;
    if url.contains(".m3u8") {
        return None;
    }
    put_cached_stream_url_ex(vid.to_string(), url.clone(), clen, ua.clone(), true);
    match download_direct_url_parallel(&url, &ua, clen).and_then(verify_decodable_bytes) {
        Ok(b) => Some(b),
        Err(_) => {
            evict_cached_stream_url(vid);
            mark_direct_vr_failed();
            None
        }
    }
}

pub fn download_ytm_audio(track_id: &str, cookie: &str) -> Result<Vec<u8>, String> {
    if let Some(cached) = read_cached_mp3(track_id) {
        if let Ok(valid) = verify_decodable_bytes(cached) {
            return Ok(valid);
        }
    }

    let vid = track_id.strip_prefix("ytm_").unwrap_or(track_id);

    // 1. Мгновенный путь: прямая ссылка уже предзагружена фоновым батчем
    let mut skip_vr = false;
    if let Some(entry) = get_cached_stream_url(vid) {
        let t_dl = Instant::now();
        if let Ok(raw) = download_direct_url_parallel(&entry.url, &entry.ua, entry.known_size) {
            let dl_ms = t_dl.elapsed().as_millis();
            let playable = if raw.len() > 376 && raw[0] == 0x47 && raw[188] == 0x47 {
                demux_mpegts_audio(&raw).unwrap_or(raw)
            } else {
                raw
            };
            if let Ok(valid) = verify_decodable_bytes(playable) {
                let _ = std::fs::write(
                    ytm_tools_dir().join("last_ytdlp.log"),
                    format!("CACHE_URL_OK: resolve=0ms, dl={}ms, bytes={}
", dl_ms, valid.len()),
                );
                save_cached_mp3(track_id, &valid);
                return Ok(valid);
            }
        }
        evict_cached_stream_url(vid);
        if entry.from_direct_vr {
            mark_direct_vr_failed();
            skip_vr = true;
        }
    }

    // 2. Прямой Innertube без запуска yt-dlp (если не заблокирован)
    if !skip_vr {
        if let Some(bytes) = try_direct_vr_audio(vid, cookie) {
            save_cached_mp3(track_id, &bytes);
            return Ok(bytes);
        }
    }

    // 3. Резолв / загрузка через yt-dlp
    let clean = clean_cookie_header(cookie);
    match download_via_ytdlp(track_id, vid, &clean) {
        Ok(bytes) => {
            save_cached_mp3(track_id, &bytes);
            Ok(bytes)
        }
        Err(ytdlp_err) => Err(ytdlp_err),
    }
}

fn yt_visitor_data_cache() -> &'static Mutex<Option<(String, Instant)>> {
    static VD: OnceLock<Mutex<Option<(String, Instant)>>> = OnceLock::new();
    VD.get_or_init(|| Mutex::new(None))
}

fn get_yt_visitor_data() -> Option<String> {
    if let Ok(g) = yt_visitor_data_cache().lock() {
        if let Some((vd, exp)) = g.as_ref() {
            if Instant::now() < *exp {
                return Some(vd.clone());
            }
        }
    }
    let cl = vr_probe_client();
    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": YTM_WEB_VER,
                "hl": "ru",
                "gl": "US"
            }
        }
    });
    let resp = cl
        .post("https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false")
        .header("Content-Type", "application/json")
        .header("User-Agent", CHROME_UA)
        .json(&body)
        .send()
        .ok()?;
    let v: Value = resp.json().ok()?;
    let vd = v["responseContext"]["visitorData"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    if let Ok(mut g) = yt_visitor_data_cache().lock() {
        *g = Some((vd.clone(), Instant::now() + Duration::from_secs(3600)));
    }
    Some(vd)
}

/// Прогревает visitorData YouTube в фоне при старте приложения для мгновенных Pure-Rust Innertube запросов
pub fn spawn_warm_ytm_innertube_bg() {
    static WARMED: AtomicBool = AtomicBool::new(false);
    if WARMED.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(|| {
        let _ = get_yt_visitor_data();
    });
}

fn probe_innertube_client(
    vid: &str,
    visitor_data: Option<&str>,
    cookie_opt: Option<&str>,
    client_name: &str,
    client_ver: &str,
    client_num: &str,
    ua: &str,
    extra_client: Value,
) -> Result<(String, String, Option<u64>), String> {
    let cl = vr_probe_client();
    let mut client_obj = extra_client;
    if let Some(m) = client_obj.as_object_mut() {
        m.insert("clientName".into(), json!(client_name));
        m.insert("clientVersion".into(), json!(client_ver));
        m.insert("userAgent".into(), json!(ua));
        m.insert("hl".into(), json!("ru"));
        m.insert("gl".into(), json!("US"));
        if let Some(vd) = visitor_data {
            m.insert("visitorData".into(), json!(vd));
        }
    }
    let body = json!({
        "videoId": vid,
        "context": { "client": client_obj },
        "contentCheckOk": true,
        "racyCheckOk": true
    });
    let mut req = cl
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("Content-Type", "application/json")
        .header("User-Agent", ua)
        .header("X-YouTube-Client-Name", client_num)
        .header("X-YouTube-Client-Version", client_ver);
    if let Some(vd) = visitor_data {
        req = req.header("X-Goog-Visitor-Id", vd);
    }
    if let Some(ck) = cookie_opt.filter(|s| !s.is_empty()) {
        req = req
            .header("Cookie", ck)
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/");
        if let Some(sapisid) = extract_sapisid(ck) {
            req = req.header("Authorization", make_sapisidhash(&sapisid, "https://www.youtube.com"));
        }
    }
    let resp = req.json(&body).send().map_err(|e| format!("net:{}", e))?;
    let code = resp.status().as_u16();
    if !resp.status().is_success() {
        return Err(format!("http:{}", code));
    }
    let v: Value = resp.json().map_err(|e| format!("json:{}", e))?;
    if let Some((url, clen)) = pick_best_direct_audio_from_player(&v) {
        return Ok((url, ua.to_string(), clen));
    }
    let ps = v["playabilityStatus"]["status"].as_str().unwrap_or("NO_STREAM");
    let rs = v["playabilityStatus"]["reason"].as_str().unwrap_or("");
    Err(format!("{}:{}", ps, rs.chars().take(40).collect::<String>()))
}

/// Сводка состояния движка YouTube Music для Dev-консоли
pub fn ytm_diag_summary() -> String {
    let cached_urls = stream_url_cache().lock().map(|m| m.len()).unwrap_or(0);
    let cd_sec = direct_vr_blocked_until()
        .lock()
        .ok()
        .and_then(|g| *g)
        .and_then(|until| until.checked_duration_since(Instant::now()))
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let tools_info = cached_tools_slot()
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|(bin, qjs, od)| {
                let mode = if *od { "onedir" } else { "onefile" };
                let js = if qjs.is_some() { "qjs+sys" } else { "sys" };
                let name = bin.file_name().and_then(|s| s.to_str()).unwrap_or("yt-dlp");
                format!("{}({}, {})", name, mode, js)
            })
        })
        .unwrap_or_else(|| "не загружен".into());
    let cd_txt = if cd_sec > 0 {
        format!("кулдаун {}с", cd_sec)
    } else {
        "активен".into()
    };
    format!("Direct Rust: {} | URL-кэш: {} | yt-dlp: {}", cd_txt, cached_urls, tools_info)
}

/// Сбрасывает кулдаун прямого Innertube и кэш ссылок для мгновенного повторного теста в Dev-консоли
pub fn reset_ytm_direct_cache() {
    DIRECT_INNERTUBE_FAILS.store(0, Ordering::Relaxed);
    if let Ok(mut g) = direct_vr_blocked_until().lock() {
        *g = None;
    }
    if let Ok(mut m) = stream_url_cache().lock() {
        m.clear();
    }
    if let Ok(mut v) = yt_visitor_data_cache().lock() {
        *v = None;
    }
    crate::models::dev_log("YTM", "Сброшены кулдаун Direct Innertube, visitorData и кэш URL");
}

/// Принудительно скачивает свежий релиз yt-dlp (onedir) с GitHub в фоне
pub fn force_update_ytdlp_bg() {
    thread::spawn(|| {
        crate::models::dev_log("YTM", "Запущено обновление yt-dlp до свежего релиза...");
        cancel_ytm_prefetch();
        let _gate = ytdlp_exec_gate().lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(mut slot) = cached_tools_slot().lock() {
            *slot = None;
        }
        let tools_dir = ytm_tools_dir();
        let _ = std::fs::remove_dir_all(tools_dir.join("ytdlp_onedir"));
        let _ = std::fs::remove_file(tools_dir.join("yt-dlp.exe"));
        let _ = std::fs::remove_file(tools_dir.join("yt-dlp"));
        drop(_gate);
        match ensure_ytm_tools() {
            Ok((bin, _)) => {
                crate::models::dev_log("YTM", format!("yt-dlp обновлён: {}", bin.display()));
            }
            Err(e) => {
                crate::models::dev_log("YTM", format!("Ошибка обновления yt-dlp: {}", e));
            }
        }
    });
}

/// Настоящая гонка первого ответа (First-Win, 2026):
/// #1 VISIONOS (client 101, v1.02) — не требует PO Token и JS-плеера!
/// #2 IOS (client 5, v20.10.4) — прямой аудиопоток / HLS
/// #3 WEB_EMBEDDED_PLAYER (client 56) — быстрый фолбэк для format 18
/// #4 TVHTML5 (client 7, с куками) — авторизованный доступ
fn resolve_direct_vr_url(vid: &str, cookie: &str) -> Option<(String, String, Option<u64>)> {
    if let Ok(g) = direct_vr_blocked_until().lock() {
        if let Some(until) = *g {
            if let Some(rem) = until.checked_duration_since(Instant::now()) {
                crate::models::dev_log("YTM", format!("{} Direct Innertube на кулдауне ({}с осталось)", vid, rem.as_secs()));
                return None;
            }
        }
    }

    let t0 = Instant::now();
    let _ = cookie; // Не шлём пользовательские куки под чужими User-Agent (SmartTV/iOS), чтобы Google не отзывал сессию!
    let vd_opt = get_yt_visitor_data();
    let vd_ms = t0.elapsed().as_millis();
    let (tx, rx) = mpsc::channel::<(&'static str, u128, Result<(String, String, Option<u64>), String>)>();

    let total_probes = 3usize;
    // 1. VISIONOS (главный быстрый клиент 2026 года без PO Token и JS!)
    {
        let vid_s = vid.to_string();
        let vd_s = vd_opt.clone();
        let tx1 = tx.clone();
        thread::spawn(move || {
            let tp = Instant::now();
            let res = probe_innertube_client(
                &vid_s,
                vd_s.as_deref(),
                None,
                "VISIONOS",
                "1.02",
                "101",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
                json!({
                    "deviceMake": "Apple",
                    "deviceModel": "RealityDevice14,1",
                    "osName": "visionOS",
                    "osVersion": "26.5.23O471"
                }),
            );
            let _ = tx1.send(("VISIONOS", tp.elapsed().as_millis(), res));
        });
    }
    // 2. IOS (прямой m4a / HLS без n-челленджа)
    {
        let vid_s = vid.to_string();
        let vd_s = vd_opt.clone();
        let tx2 = tx.clone();
        thread::spawn(move || {
            let tp = Instant::now();
            let res = probe_innertube_client(
                &vid_s,
                vd_s.as_deref(),
                None,
                "IOS",
                "20.10.4",
                "5",
                "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
                json!({
                    "deviceMake": "Apple",
                    "deviceModel": "iPhone16,2",
                    "osName": "iPhone",
                    "osVersion": "18.3.2.22D82"
                }),
            );
            let _ = tx2.send(("IOS", tp.elapsed().as_millis(), res));
        });
    }
    // 3. WEB_EMBEDDED_PLAYER (резервный клиент без тяжёлой верификации)
    {
        let vid_s = vid.to_string();
        let vd_s = vd_opt.clone();
        let tx3 = tx.clone();
        thread::spawn(move || {
            let tp = Instant::now();
            let res = probe_innertube_client(
                &vid_s,
                vd_s.as_deref(),
                None,
                "WEB_EMBEDDED_PLAYER",
                "1.20260301.01.00",
                "56",
                CHROME_UA,
                json!({}),
            );
            let _ = tx3.send(("WEB_EMBED", tp.elapsed().as_millis(), res));
        });
    }
    drop(tx);

    let deadline = Instant::now() + Duration::from_millis(2600);
    let mut diag = Vec::new();
    let mut received = 0usize;
    while received < total_probes {
        let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
            diag.push("TIMEOUT(2600ms)".to_string());
            break;
        };
        match rx.recv_timeout(rem) {
            Ok((name, ms, Ok(hit))) => {
                DIRECT_INNERTUBE_FAILS.store(0, Ordering::Relaxed);
                let kind = if hit.0.contains(".m3u8") { "HLS" } else { "DIRECT" };
                let msg = format!(
                    "{} DIRECT_WIN: {} ({}) in {}ms (vd={}ms, size={:?})",
                    vid, name, kind, ms, vd_ms, hit.2
                );
                crate::models::dev_log("YTM", msg.clone());
                let _ = std::fs::write(ytm_tools_dir().join("last_ytdlp.log"), format!("{}\n", msg));
                return Some(hit);
            }
            Ok((name, ms, Err(e))) => {
                diag.push(format!("{}({}ms)={}", name, ms, e));
                received += 1;
            }
            Err(_) => {
                diag.push("TIMEOUT".to_string());
                break;
            }
        }
    }

    let fail_msg = format!(
        "{} DIRECT_FAIL ({}ms, vd={}ms): {}",
        vid,
        t0.elapsed().as_millis(),
        vd_ms,
        diag.join(" | ")
    );
    crate::models::dev_log("YTM", fail_msg.clone());
    let _ = std::fs::write(ytm_tools_dir().join("last_ytdlp.log"), format!("{}\n", fail_msg));
    let fails = DIRECT_INNERTUBE_FAILS.fetch_add(1, Ordering::Relaxed) + 1;
    if fails >= 3 {
        mark_direct_vr_failed();
    }
    None
}

/// Нативный Rust-стример HLS (.m3u8) для YouTube (IOS / web_safari) —
/// не требует расшифровки n-параметра и стартует звук уже с ~40 КБ!
fn stream_ytm_hls_to_buf<F: FnOnce(Option<String>)>(
    manifest_url: &str,
    ua: &str,
    buf: &Arc<StreamBuffer>,
    on_ready: &mut Option<F>,
) -> Result<(), String> {
    if buf.is_cancelled() {
        return Ok(());
    }
    let cl = stream_http_client();
    let fetch_text = |u: &str| -> Result<String, String> {
        cl.get(u)
            .header("User-Agent", ua)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.text())
            .map_err(|e| format!("YTM HLS fetch: {}", e))
    };

    let mut cur_url = manifest_url.to_string();
    let mut m3u_text = fetch_text(&cur_url)?;

    // Если это мастер-плейлист (#EXT-X-MEDIA / #EXT-X-STREAM-INF), выбираем лучшую аудиодорожку!
    if m3u_text.contains("#EXT-X-MEDIA:") || m3u_text.contains("#EXT-X-STREAM-INF:") {
        let base = cur_url.rsplit_once('/').map(|(b, _)| b).unwrap_or("");
        let resolve = |u: &str| -> String {
            if u.starts_with("http://") || u.starts_with("https://") {
                u.to_string()
            } else {
                format!("{}/{}", base, u.trim_start_matches('/'))
            }
        };

        let mut best_audio: Option<(u32, String)> = None;
        for line in m3u_text.lines().map(str::trim) {
            if line.starts_with("#EXT-X-MEDIA:") && line.contains("TYPE=AUDIO") {
                if let Some(pos) = line.find("URI=\"") {
                    let rest = &line[pos + 5..];
                    if let Some(end) = rest.find('"') {
                        let uri = &rest[..end];
                        if !uri.is_empty() {
                            let mut prio = 10u32;
                            if line.contains("DEFAULT=YES") { prio += 100; }
                            if line.contains("234") || line.contains("mp4a") { prio += 50; }
                            if best_audio.as_ref().map(|(p, _)| prio > *p).unwrap_or(true) {
                                best_audio = Some((prio, resolve(uri)));
                            }
                        }
                    }
                }
            }
        }
        if best_audio.is_none() {
            let mut next_is_uri = false;
            let mut cur_bw = u64::MAX;
            let mut best_var: Option<(u64, String)> = None;
            for line in m3u_text.lines().map(str::trim) {
                if line.starts_with("#EXT-X-STREAM-INF:") {
                    next_is_uri = true;
                    cur_bw = line
                        .split("BANDWIDTH=")
                        .nth(1)
                        .and_then(|s| s.split(',').next())
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(u64::MAX);
                } else if next_is_uri && !line.is_empty() && !line.starts_with('#') {
                    next_is_uri = false;
                    if best_var.as_ref().map(|(bw, _)| cur_bw < *bw).unwrap_or(true) {
                        best_var = Some((cur_bw, resolve(line)));
                    }
                }
            }
            if let Some((_, u)) = best_var {
                best_audio = Some((1, u));
            }
        }
        let Some((_, media_uri)) = best_audio else {
            return Err("YTM HLS: не найдена аудиодорожка".into());
        };
        cur_url = media_uri;
        m3u_text = fetch_text(&cur_url)?;
    }

    if m3u_text.contains("#EXT-X-KEY") && !m3u_text.contains("METHOD=NONE") {
        return Err("YTM HLS зашифрован".into());
    }

    let base_prefix = cur_url.rsplit_once('/').map(|(b, _)| b).unwrap_or("");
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
        return Err("YTM HLS: пустой список сегментов".into());
    }

    let has_init_map = m3u_text.contains("#EXT-X-MAP:");
    let first_batch_n = if has_init_map { 2.min(seg_urls.len()) } else { 1.min(seg_urls.len()) };
    let mut checked_magic = false;
    let mut is_mpegts = false;
    let mut ts_accum: Vec<u8> = Vec::new();
    let mut offset = 0usize;

    while offset < seg_urls.len() {
        if buf.is_cancelled() {
            return Ok(());
        }
        let step = if offset == 0 { first_batch_n } else { 6 };
        let end = (offset + step).min(seg_urls.len());
        let chunk = &seg_urls[offset..end];
        offset = end;

        let cl_ref = &cl;
        let parts: Vec<Option<Vec<u8>>> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|url| {
                    s.spawn(move || {
                        if buf.is_cancelled() {
                            return None;
                        }
                        cl_ref.get(url)
                            .header("User-Agent", ua)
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
                if seg_bytes.len() > 376 && seg_bytes[0] == 0x47 && seg_bytes[188] == 0x47 {
                    is_mpegts = true;
                } else if !has_valid_audio_magic(&seg_bytes) {
                    return Err("YTM HLS: неподдерживаемый формат сегмента".into());
                }
            }
            if is_mpegts {
                if let Some(adts) = demux_mpegts_audio(&seg_bytes) {
                    buf.push(&adts);
                } else {
                    ts_accum.extend_from_slice(&seg_bytes);
                }
            } else {
                buf.push(&seg_bytes);
            }
        }

        if on_ready.is_some() && buf.buffered_len() >= 40 * 1024 {
            if let Some(cb) = on_ready.take() {
                let ext = if is_mpegts { "aac" } else { "m4a" };
                cb(Some(ext.to_string()));
            }
        }
    }

    if is_mpegts && !ts_accum.is_empty() {
        if let Some(adts) = demux_mpegts_audio(&ts_accum) {
            buf.push(&adts);
        }
    }
    buf.finish();
    if let Some(cb) = on_ready.take() {
        if buf.buffered_len() > 8192 {
            let ext = if is_mpegts { "aac" } else { "m4a" };
            cb(Some(ext.to_string()));
        } else {
            return Err("YTM HLS поток пуст".into());
        }
    }
    Ok(())
}

/// Мгновенный потоковый транспорт через системный Windows curl.exe (Schannel TLS + HTTP/2, старт ~20 мс!).
/// Используется автоматически, если reqwest/rustls получил сетевую/TLS ошибку на прямой ссылке googlevideo.com.
fn stream_direct_url_via_curl<F: FnOnce(Option<String>)>(
    url: &str,
    ua: &str,
    known_size: Option<u64>,
    buf: &Arc<StreamBuffer>,
    on_ready: &mut Option<F>,
) -> Result<(), String> {
    if buf.is_cancelled() {
        return Ok(());
    }
    let Some(curl_bin) = find_system_curl() else {
        return Err("curl.exe не найден".into());
    };

    let t0 = Instant::now();
    let mut cmd = Command::new(&curl_bin);
    cmd.args([
        "-sS",
        "-L",
        "--fail",
        "--connect-timeout",
        "6",
        "--max-time",
        "90",
        "-A",
        ua,
    ]);
    if ua.contains("Mozilla/") {
        cmd.args([
            "-H",
            "Origin: https://www.youtube.com",
            "-H",
            "Referer: https://www.youtube.com/",
        ]);
    }
    if let Some(proxy_url) = crate::net_proxy::active_proxy_url() {
        cmd.args(["-x", &proxy_url]);
    }
    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let mut child = cmd.spawn().map_err(|e| format!("curl spawn: {}", e))?;
    let mut tree_guard = bind_child_to_kill_job(&child);
    let Some(mut stdout_pipe) = child.stdout.take() else {
        tree_guard.terminate_tree();
        let _ = child.kill();
        let _ = child.wait();
        return Err("curl stdout unavailable".into());
    };
    let stderr_pipe = child.stderr.take();
    let err_h = thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut s);
        }
        String::from_utf8_lossy(&s).trim().to_string()
    });

    if let Some(tot) = known_size.filter(|&s| s > 0 && s <= 260 * 1024 * 1024) {
        buf.set_total_len(Some(tot));
    }

    let mut prebuf = Vec::with_capacity(256 * 1024);
    let mut tmp = [0u8; 24 * 1024];
    let mut committed = false;
    let mut header_checked = false;
    let mut total_read = 0usize;
    let mut first_byte_ms: Option<u128> = None;

    loop {
        if buf.is_cancelled() {
            tree_guard.terminate_tree();
            let _ = child.kill();
            let _ = child.wait();
            let _ = err_h.join();
            return Ok(());
        }
        match stdout_pipe.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                if first_byte_ms.is_none() {
                    first_byte_ms = Some(t0.elapsed().as_millis());
                }
                total_read += n;
                if committed {
                    buf.push(&tmp[..n]);
                } else {
                    prebuf.extend_from_slice(&tmp[..n]);
                    if !header_checked && prebuf.len() >= 512 {
                        header_checked = true;
                        if prebuf.len() > 376 && prebuf[0] == 0x47 && prebuf[188] == 0x47 {
                            // MPEG-TS соберём целиком
                        } else if !has_valid_audio_magic(&prebuf) {
                            tree_guard.terminate_tree();
                            let _ = child.kill();
                            let _ = child.wait();
                            let _ = err_h.join();
                            return Err("curl: неизвестный заголовок аудио".into());
                        }
                    }
                    let is_ts = prebuf.len() > 376 && prebuf[0] == 0x47 && prebuf[188] == 0x47;
                    if !is_ts && prebuf.len() >= 96 * 1024 && mp4_has_complete_moov(&prebuf) {
                        crate::models::dev_log(
                            "YTM",
                            format!(
                                "curl.exe CDN READY: TTFB={}ms, first96KB+moov={}ms",
                                first_byte_ms.unwrap_or(0),
                                t0.elapsed().as_millis()
                            ),
                        );
                        buf.push(&prebuf);
                        prebuf.clear();
                        committed = true;
                        if let Some(cb) = on_ready.take() {
                            cb(Some("m4a".to_string()));
                        }
                    }
                }
            }
            Err(e) => {
                tree_guard.terminate_tree();
                let _ = child.kill();
                let _ = child.wait();
                let _ = err_h.join();
                if committed {
                    buf.fail(format!("curl read: {}", e));
                }
                return Err(format!("curl read: {}", e));
            }
        }
    }

    let exit_ok = child.wait().map(|s| s.success()).unwrap_or(false);
    tree_guard.terminate_tree();
    let err_txt = err_h.join().unwrap_or_default();

    if total_read < 8192 {
        let msg = if err_txt.is_empty() {
            format!("curl пустой ответ (ok={})", exit_ok)
        } else {
            format!("curl: {}", err_txt.chars().take(160).collect::<String>())
        };
        crate::models::dev_log("YTM", format!("curl.exe CDN ERR ({}ms): {}", t0.elapsed().as_millis(), msg));
        return Err(msg);
    }

    if !committed {
        let playable = if prebuf.len() > 376 && prebuf[0] == 0x47 && prebuf[188] == 0x47 {
            demux_mpegts_audio(&prebuf).ok_or_else(|| "curl MPEG-TS без аудио".to_string())?
        } else {
            prebuf
        };
        buf.set_total_len(Some(playable.len() as u64));
        buf.push(&playable);
        buf.finish();
        crate::models::dev_log(
            "YTM",
            format!("curl.exe CDN READY (full {}KB) in {}ms", playable.len() / 1024, t0.elapsed().as_millis()),
        );
        if let Some(cb) = on_ready.take() {
            cb(Some("m4a".to_string()));
        }
    } else {
        buf.finish();
    }
    Ok(())
}

fn stream_direct_url_to_buf<F: FnOnce(Option<String>)>(
    url: &str,
    ua: &str,
    known_size: Option<u64>,
    buf: &Arc<StreamBuffer>,
    on_ready: &mut Option<F>,
) -> Result<(), String> {
    if url.contains(".m3u8") {
        return stream_ytm_hls_to_buf(url, ua, buf, on_ready);
    }
    if buf.is_cancelled() {
        return Ok(());
    }
    let t_http = Instant::now();
    let cl = stream_http_client();
    let first_chunk_end: u64 = 327_679;

    let is_web_ua = ua.contains("Mozilla/");
    let mut req0 = cl
        .get(url)
        .header("User-Agent", ua)
        .header("Range", format!("bytes=0-{}", first_chunk_end));
    if is_web_ua {
        req0 = req0
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/");
    }
    let send_res = req0.send();
    let resp0 = match send_res {
        Ok(r) => r,
        Err(e) => {
            let chain = fmt_err_chain(&e);
            let host = url
                .split("://")
                .nth(1)
                .and_then(|s| s.split('/').next())
                .unwrap_or("cdn");
            crate::models::dev_log(
                "YTM",
                format!("CDN reqwest err ({}ms, host={}): {} -> пробую curl.exe...", t_http.elapsed().as_millis(), host, chain),
            );
            return stream_direct_url_via_curl(url, ua, known_size, buf, on_ready);
        }
    };
    let mut first_resp = match resp0.error_for_status() {
        Ok(r) => r,
        Err(e) => {
            let code = e.status().map(|s| s.as_u16()).unwrap_or(0);
            crate::models::dev_log(
                "YTM",
                format!("CDN range0 HTTP {} ({}ms)", code, t_http.elapsed().as_millis()),
            );
            return Err(format!("HTTP status0: {}", code));
        }
    };
    let ttfb_ms = t_http.elapsed().as_millis();

    let status = first_resp.status().as_u16();
    let total_from_hdr = first_resp
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_total_from_content_range)
        .or_else(|| if status == 200 { first_resp.content_length() } else { None })
        .or(known_size);

    let mut prebuf = Vec::with_capacity(320 * 1024);
    let mut tmp = [0u8; 16 * 1024];
    let mut header_checked = false;
    let mut committed = false;
    let mut total_read_first: u64 = 0;

    if let Some(tot) = total_from_hdr {
        if tot > 260 * 1024 * 1024 {
            return Err("Слишком большой аудиопоток".into());
        }
        buf.set_total_len(Some(tot));
    }

    loop {
        if buf.is_cancelled() {
            return Ok(());
        }
        match first_resp.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                total_read_first += n as u64;
                if committed {
                    buf.push(&tmp[..n]);
                } else {
                    prebuf.extend_from_slice(&tmp[..n]);
                    if !header_checked && prebuf.len() >= 512 {
                        header_checked = true;
                        if prebuf.len() > 376 && prebuf[0] == 0x47 && prebuf[188] == 0x47 {
                            return Err("MPEG-TS требует полного скачивания".into());
                        }
                        if !has_valid_audio_magic(&prebuf) {
                            return Err("Неизвестный заголовок аудио YTM".into());
                        }
                    }
                    // Мгновенный старт прямо внутри первого HTTP-ответа после 96 КБ + полный moov!
                    if prebuf.len() >= 96 * 1024 && mp4_has_complete_moov(&prebuf) {
                        crate::models::dev_log(
                            "YTM",
                            format!(
                                "CDN ready: TTFB={}ms, first96KB+moov={}ms (HTTP {})",
                                ttfb_ms,
                                t_http.elapsed().as_millis(),
                                status
                            ),
                        );
                        buf.push(&prebuf);
                        prebuf.clear();
                        committed = true;
                        if let Some(cb) = on_ready.take() {
                            cb(Some("m4a".to_string()));
                        }
                    }
                }
            }
            Err(e) => {
                if committed {
                    buf.fail(format!("read range0: {}", e));
                }
                return Err(format!("read range0: {}", e));
            }
        }
    }

    if total_read_first < 8192 {
        return Err("Пустой первый чанк YTM".into());
    }
    if !committed {
        if prebuf.len() > 376 && prebuf[0] == 0x47 && prebuf[188] == 0x47 {
            return Err("MPEG-TS требует полного скачивания".into());
        }
        if !has_valid_audio_magic(&prebuf) {
            return Err("Неизвестный заголовок аудио YTM".into());
        }
    }

    if status == 200 {
        if !committed {
            buf.set_total_len(Some(prebuf.len() as u64));
            buf.push(&prebuf);
            buf.finish();
            if let Some(cb) = on_ready.take() {
                cb(Some("m4a".to_string()));
            }
        } else {
            buf.finish();
        }
        return Ok(());
    }

    let Some(total) = total_from_hdr else {
        if !committed {
            return Err("Неизвестный Content-Range".into());
        }
        buf.finish();
        return Ok(());
    };
    if total > 260 * 1024 * 1024 {
        return Err("Слишком большой аудиопоток".into());
    }

    let mut start = total_read_first;
    if start >= total {
        if !committed {
            buf.set_total_len(Some(total));
            buf.push(&prebuf);
            buf.finish();
            if let Some(cb) = on_ready.take() {
                cb(Some("m4a".to_string()));
            }
        } else {
            buf.finish();
        }
        return Ok(());
    }

    // Параллельная докачка остатка по 2 чанка x 768 КБ — быстро даже через VPN
    let chunk_sz: u64 = 768 * 1024;
    while start < total {
        if buf.is_cancelled() {
            return Ok(());
        }
        let end1 = (start + chunk_sz - 1).min(total - 1);
        let start2 = end1 + 1;
        let has_second = start2 < total;
        let end2 = if has_second {
            (start2 + chunk_sz - 1).min(total - 1)
        } else {
            0
        };

        let (c1, c2) = if has_second {
            std::thread::scope(|s| {
                let h1 = s.spawn(|| fetch_range_streamed(&cl, url, ua, start, end1, Some(buf)));
                let h2 = s.spawn(|| fetch_range_streamed(&cl, url, ua, start2, end2, Some(buf)));
                (h1.join().ok().flatten(), h2.join().ok().flatten())
            })
        } else {
            (fetch_range_streamed(&cl, url, ua, start, end1, Some(buf)), None)
        };

        let Some(part1) = c1 else {
            if buf.is_cancelled() {
                return Ok(());
            }
            if committed {
                buf.fail("Сбой скачивания чанка потока".into());
            }
            return Err("Сбой скачивания чанка потока".into());
        };

        let mut push_part = |chunk: &[u8]| {
            if committed {
                buf.push(chunk);
            } else {
                prebuf.extend_from_slice(chunk);
                if mp4_has_complete_moov(&prebuf) && prebuf.len() >= 96 * 1024 {
                    buf.set_total_len(Some(total));
                    buf.push(&prebuf);
                    prebuf.clear();
                    committed = true;
                    if let Some(cb) = on_ready.take() {
                        cb(Some("m4a".to_string()));
                    }
                }
            }
        };

        let p1_len = part1.len() as u64;
        push_part(&part1);
        start += p1_len;

        if has_second {
            if let Some(part2) = c2 {
                if p1_len == (end1 - (start - p1_len) + 1) {
                    let p2_len = part2.len() as u64;
                    push_part(&part2);
                    start += p2_len;
                }
            }
        }
    }

    if !committed {
        buf.set_total_len(Some(prebuf.len() as u64));
        buf.push(&prebuf);
        buf.finish();
        if let Some(cb) = on_ready.take() {
            cb(Some("m4a".to_string()));
        }
    } else {
        buf.finish();
    }
    Ok(())
}

/// Потоковый резерв через `yt-dlp -o -`: начинает играть прямо во время загрузки (~96 КБ),
/// не дожидаясь скачивания всего файла целиком на диск!
fn stream_via_ytdlp_stdout<F: FnOnce(Option<String>)>(
    video_id: &str,
    cookie_opt: Option<&PathBuf>,
    buf: &Arc<StreamBuffer>,
    on_ready: &mut Option<F>,
) -> Result<(), String> {
    if buf.is_cancelled() {
        return Ok(());
    }
    let (ytdlp_bin, qjs_bin) = ensure_ytm_tools()?;
    let tools_dir = ytm_tools_dir();
    let cache_dir = tools_dir.join("ytdlp_cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    let watch_url = format!("https://www.youtube.com/watch?v={}", video_id);

    let mut cmd = Command::new(&ytdlp_bin);
    apply_common_ytdlp_args(&mut cmd, &tools_dir, &cache_dir, qjs_bin.as_ref(), cookie_opt);
    cmd.args(["--no-part", "--no-progress", "-q", "-o", "-"])
        .arg(&watch_url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    cancel_ytm_prefetch();
    let _gate = ytdlp_exec_gate().lock().unwrap_or_else(|e| e.into_inner());
    if buf.is_cancelled() {
        return Ok(());
    }
    let mut child = cmd.spawn().map_err(|e| format!("yt-dlp pipe: {}", e))?;
    let mut tree_guard = bind_child_to_kill_job(&child);
    let Some(mut stdout_pipe) = child.stdout.take() else {
        tree_guard.terminate_tree();
        let _ = child.kill();
        let _ = child.wait();
        return Err("yt-dlp pipe stdout unavailable".into());
    };

    let mut prebuf = Vec::with_capacity(256 * 1024);
    let mut tmp = [0u8; 24 * 1024];
    let mut committed = false;
    let mut header_checked = false;
    let mut total_read = 0usize;

    loop {
        if buf.is_cancelled() {
            tree_guard.terminate_tree();
            let _ = child.kill();
            let _ = child.wait();
            return Ok(());
        }
        match stdout_pipe.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                total_read += n;
                if committed {
                    buf.push(&tmp[..n]);
                } else {
                    prebuf.extend_from_slice(&tmp[..n]);
                    if !header_checked && prebuf.len() >= 512 {
                        header_checked = true;
                        if prebuf.len() > 376 && prebuf[0] == 0x47 && prebuf[188] == 0x47 {
                            // MPEG-TS: соберём целиком и демуксим
                        } else if !has_valid_audio_magic(&prebuf) {
                            tree_guard.terminate_tree();
                            let _ = child.kill();
                            let _ = child.wait();
                            return Err("yt-dlp pipe: неизвестный формат".into());
                        }
                    }
                    let is_ts = prebuf.len() > 376 && prebuf[0] == 0x47 && prebuf[188] == 0x47;
                    if !is_ts && prebuf.len() >= 96 * 1024 && mp4_has_complete_moov(&prebuf) {
                        buf.push(&prebuf);
                        prebuf.clear();
                        committed = true;
                        if let Some(cb) = on_ready.take() {
                            cb(Some("m4a".to_string()));
                        }
                    }
                }
            }
            Err(e) => {
                tree_guard.terminate_tree();
                let _ = child.kill();
                let _ = child.wait();
                if committed {
                    buf.fail(format!("yt-dlp pipe read: {}", e));
                }
                return Err(format!("yt-dlp pipe read: {}", e));
            }
        }
    }

    let _ = child.wait();
    tree_guard.terminate_tree();

    if total_read < 8192 {
        return Err("yt-dlp pipe вернул пустой поток".into());
    }

    if !committed {
        let playable = if prebuf.len() > 376 && prebuf[0] == 0x47 && prebuf[188] == 0x47 {
            demux_mpegts_audio(&prebuf).ok_or_else(|| "yt-dlp pipe MPEG-TS без аудио".to_string())?
        } else {
            prebuf
        };
        buf.set_total_len(Some(playable.len() as u64));
        buf.push(&playable);
        buf.finish();
        if let Some(cb) = on_ready.take() {
            cb(Some("m4a".to_string()));
        }
    } else {
        buf.finish();
    }
    Ok(())
}

pub fn stream_ytm_audio<F: FnOnce(Option<String>)>(
    track_id: &str,
    cookie: &str,
    buf: &Arc<StreamBuffer>,
    on_ready: F,
) -> Result<Option<Vec<u8>>, String> {
    if let Some(cached) = read_cached_mp3(track_id) {
        if let Ok(valid) = verify_decodable_bytes(cached) {
            return Ok(Some(valid));
        }
    }

    let vid = track_id.strip_prefix("ytm_").unwrap_or(track_id);
    let mut ready_cb = Some(on_ready);
    let mut skip_vr = false;

    // 1. Мгновенный стрим по предзагруженному прямому URL
    if let Some(entry) = get_cached_stream_url(vid) {
        crate::models::dev_log("YTM", format!("{} URL cache HIT (direct={})", vid, entry.from_direct_vr));
        if stream_direct_url_to_buf(&entry.url, &entry.ua, entry.known_size, buf, &mut ready_cb).is_ok() {
            buf.save_to_cache_if_finished(track_id, 45 * 1024 * 1024);
            return Ok(None);
        }
        if buf.is_cancelled() {
            return Ok(None);
        }
        if ready_cb.is_none() {
            return Err("Поток YTM прервался".into());
        }
        evict_cached_stream_url(vid);
        if entry.from_direct_vr {
            mark_direct_vr_failed();
            skip_vr = true;
        }
    }

    // 2. Прямой быстрый Innertube-поток (First-Win гонка 4 клиентов, ~200-350 мс)
    if !skip_vr && !buf.is_cancelled() {
        if let Some((url, ua, clen)) = resolve_direct_vr_url(vid, cookie) {
            put_cached_stream_url_ex(vid.to_string(), url.clone(), clen, ua.clone(), true);
            if stream_direct_url_to_buf(&url, &ua, clen, buf, &mut ready_cb).is_ok() {
                buf.save_to_cache_if_finished(track_id, 45 * 1024 * 1024);
                return Ok(None);
            }
            if buf.is_cancelled() {
                return Ok(None);
            }
            if ready_cb.is_none() {
                return Err("Поток YTM прервался".into());
            }
            evict_cached_stream_url(vid);
            mark_direct_vr_failed();
        }
    }

    if buf.is_cancelled() {
        return Ok(None);
    }

    // 3. Резолв URL через yt-dlp -> сразу потоковый старт (не ждём полной докачки файла!)
    let clean = clean_cookie_header(cookie);
    let cookies_path = write_netscape_cookies_file(&clean);
    let primary_cookie = cookies_path.as_ref().map(|c| c.path());
    let mut log_buf = String::new();
    let mut last_err = String::from("yt-dlp: не удалось загрузить трек");

    // Гостевой yt-dlp (без cookies) использует быстрые клиенты без QuickJS (~1.5с вместо 13с);
    // cookies нужны только для возрастных/приватных треков.
    let mut ytdlp_attempts: Vec<Option<&PathBuf>> = vec![None];
    if primary_cookie.is_some() {
        ytdlp_attempts.push(primary_cookie);
    }

    for ck in &ytdlp_attempts {
        if buf.is_cancelled() {
            return Ok(None);
        }
        match resolve_url_via_ytdlp(vid, *ck, Some(buf), &mut log_buf) {
            Ok((url, known_sz, ua)) => {
                put_cached_stream_url_ex(vid.to_string(), url.clone(), known_sz, ua.clone(), false);
                if stream_direct_url_to_buf(&url, &ua, known_sz, buf, &mut ready_cb).is_ok() {
                    buf.save_to_cache_if_finished(track_id, 45 * 1024 * 1024);
                    let _ = std::fs::write(ytm_tools_dir().join("last_ytdlp.log"), &log_buf);
                    return Ok(None);
                }
                if buf.is_cancelled() {
                    return Ok(None);
                }
                if ready_cb.is_none() {
                    return Err("Поток YTM прервался".into());
                }
                evict_cached_stream_url(vid);
                break;
            }
            Err(e) => {
                if buf.is_cancelled() {
                    return Ok(None);
                }
                last_err = e;
            }
        }
    }

    // 4. Потоковый резерв: `yt-dlp -o -` (сначала без cookies, затем с cookies)
    let fb_attempts = ytdlp_attempts;

    for ck in fb_attempts {
        if buf.is_cancelled() {
            return Ok(None);
        }
        crate::models::dev_log("YTM", format!("{} fallback -> yt-dlp pipe (cookies={})", vid, ck.is_some()));
        match stream_via_ytdlp_stdout(vid, ck, buf, &mut ready_cb) {
            Ok(()) => {
                buf.save_to_cache_if_finished(track_id, 45 * 1024 * 1024);
                return Ok(None);
            }
            Err(e) => {
                if buf.is_cancelled() {
                    return Ok(None);
                }
                if ready_cb.is_none() {
                    return Err("Поток YTM прервался".into());
                }
                last_err = e;
            }
        }
    }

    // 5. Крайний резерв: файловая загрузка yt-dlp
    if !buf.is_cancelled() {
        match download_file_via_ytdlp_direct(track_id, vid, primary_cookie, Some(buf), &mut log_buf) {
            Ok(bytes) => {
                if !buf.is_cancelled() && bytes.len() <= 45 * 1024 * 1024 {
                    save_cached_mp3(track_id, &bytes);
                }
                return Ok(Some(bytes));
            }
            Err(e) => last_err = e,
        }
    }

    Err(last_err)
}
// ============================================================================
// Импорт видео с YouTube по ссылке как полноценного трека + Бесконечное радио YTM
// ============================================================================

fn is_valid_yt_vid(s: &str) -> bool {
    s.len() == 11
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn extract_youtube_video_id(raw: &str) -> Option<String> {
    let s = raw.trim();
    if !(s.contains("youtu.be/") || s.contains("youtube.com/")) {
        return None;
    }
    if let Some(pos) = s.find("youtu.be/") {
        let rest = &s[pos + "youtu.be/".len()..];
        let cand: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if is_valid_yt_vid(&cand) {
            return Some(cand);
        }
    }
    for marker in ["?v=", "&v=", "/shorts/", "/live/", "/embed/"] {
        if let Some(pos) = s.find(marker) {
            let rest = &s[pos + marker.len()..];
            let cand: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if is_valid_yt_vid(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

fn extract_duration_from_player_json(v: &Value) -> Option<f32> {
    let vd = &v["videoDetails"];
    if let Some(ls) = vd["lengthSeconds"]
        .as_str()
        .and_then(|s| s.parse::<f32>().ok())
        .or_else(|| vd["lengthSeconds"].as_f64().map(|n| n as f32))
    {
        if ls >= 1.0 {
            return Some(ls);
        }
    }
    for key in ["adaptiveFormats", "formats"] {
        if let Some(arr) = v["streamingData"][key].as_array() {
            for f in arr {
                if let Some(ms) = f["approxDurationMs"]
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .or_else(|| f["approxDurationMs"].as_f64())
                {
                    let sec = (ms / 1000.0) as f32;
                    if sec >= 1.0 {
                        return Some(sec);
                    }
                }
            }
        }
    }
    None
}

fn scrape_yt_watch_duration(vid: &str) -> Option<f32> {
    let url = format!("https://www.youtube.com/watch?v={}", vid);
    let html = shared_ytm_client()
        .get(&url)
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .ok()?
        .text()
        .ok()?;
    for pat in ["\"lengthSeconds\":\"", "\"approxDurationMs\":\""] {
        if let Some(pos) = html.find(pat) {
            let rest = &html[pos + pat.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(val) = digits.parse::<f64>() {
                let sec = if pat.contains("Ms") { val / 1000.0 } else { val } as f32;
                if sec >= 1.0 {
                    return Some(sec);
                }
            }
        }
    }
    None
}

pub fn fetch_yt_video_as_track(cookie: &str, video_id: &str) -> Result<TrackItem, String> {
    let vid = video_id.trim();
    if !is_valid_yt_vid(vid) {
        return Err("Некорректный ID видео YouTube".into());
    }

    let mut title = String::new();
    let mut artist = String::new();
    let mut artist_id: Option<String> = None;
    let mut duration_sec: Option<f32> = None;
    let mut cover_url: Option<String> = None;

    let vd_opt = get_yt_visitor_data();
    let cl = vr_probe_client();

    let call_player = |client_name: &str, client_ver: &str, client_num: &str, ua: &str, extra: Value| -> Option<(Value, String)> {
        let mut cobj = extra;
        if let Some(m) = cobj.as_object_mut() {
            m.insert("clientName".into(), json!(client_name));
            m.insert("clientVersion".into(), json!(client_ver));
            m.insert("userAgent".into(), json!(ua));
            m.insert("hl".into(), json!("ru"));
            m.insert("gl".into(), json!("US"));
            if let Some(vd) = vd_opt.as_deref() {
                m.insert("visitorData".into(), json!(vd));
            }
        }
        let body = json!({
            "videoId": vid,
            "context": { "client": cobj },
            "contentCheckOk": true,
            "racyCheckOk": true
        });
        let mut req = cl
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("Content-Type", "application/json")
            .header("User-Agent", ua)
            .header("X-YouTube-Client-Name", client_num)
            .header("X-YouTube-Client-Version", client_ver);
        if let Some(vd) = vd_opt.as_deref() {
            req = req.header("X-Goog-Visitor-Id", vd);
        }
        let v = req.json(&body).send().ok()?.json::<Value>().ok()?;
        let has_title = v["videoDetails"]["title"].as_str().map(|s| !s.trim().is_empty()).unwrap_or(false);
        if has_title {
            Some((v, ua.to_string()))
        } else {
            None
        }
    };

    // Рабочие клиенты 2026 года (VISIONOS -> IOS -> WEB_EMBED -> YTM WEB_REMIX) с gl="US"
    let player_res = call_player(
        "VISIONOS",
        "1.02",
        "101",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
        json!({
            "deviceMake": "Apple",
            "deviceModel": "RealityDevice14,1",
            "osName": "visionOS",
            "osVersion": "26.5.23O471"
        }),
    )
    .or_else(|| {
        call_player(
            "IOS",
            "20.10.4",
            "5",
            "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
            json!({
                "deviceMake": "Apple",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.3.2.22D82"
            }),
        )
    })
    .or_else(|| {
        call_player(
            "WEB_EMBEDDED_PLAYER",
            "1.20260301.01.00",
            "56",
            CHROME_UA,
            json!({}),
        )
    })
    .or_else(|| ytm_post("player", cookie, json!({ "videoId": vid })).ok().map(|v| (v, CHROME_UA.to_string())));

    if let Some((v, used_ua)) = player_res {
        if let Some((stream_url, clen)) = pick_best_direct_audio_from_player(&v) {
            put_cached_stream_url_ex(vid.to_string(), stream_url, clen, used_ua, true);
        }
        let vd = &v["videoDetails"];
        if let Some(t) = vd["title"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            title = t.to_string();
        }
        if let Some(a) = vd["author"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            artist = a.strip_suffix(" - Topic").unwrap_or(a).trim().to_string();
        }
        if let Some(cid) = vd["channelId"].as_str().filter(|s| s.starts_with("UC")) {
            artist_id = Some(format!("ytm_a_{}", cid));
        }
        duration_sec = extract_duration_from_player_json(&v);
        if let Some(arr) = vd["thumbnail"]["thumbnails"].as_array() {
            cover_url = arr
                .iter()
                .filter_map(|t| t["url"].as_str())
                .last()
                .map(upscale_yt_thumb);
        }
    }

    if title.is_empty() {
        let oembed_url = format!(
            "https://www.youtube.com/oembed?url=https://www.youtube.com/watch?v={}&format=json",
            vid
        );
        if let Ok(ov) = shared_ytm_client()
            .get(&oembed_url)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json::<Value>())
        {
            if let Some(t) = ov["title"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                title = t.to_string();
            }
            if artist.is_empty() {
                if let Some(a) = ov["author_name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    artist = a.strip_suffix(" - Topic").unwrap_or(a).trim().to_string();
                }
            }
            if cover_url.is_none() {
                cover_url = ov["thumbnail_url"].as_str().map(|s| s.to_string());
            }
        }
    }

    if duration_sec.is_none() {
        duration_sec = scrape_yt_watch_duration(vid);
    }

    if title.is_empty() {
        return Err("Не удалось получить данные видео YouTube".into());
    }
    if artist.is_empty() {
        artist = "YouTube".to_string();
    }
    if cover_url.is_none() {
        cover_url = Some(format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", vid));
    }

    let final_dur = duration_sec.unwrap_or(180.0).max(1.0);
    crate::models::dev_log(
        "YTM",
        format!("Import {} -> «{}» ({}s)", vid, title, final_dur.round() as u64),
    );

    let artists = vec![ArtistItem {
        id: artist_id.clone().unwrap_or_default(),
        name: artist.clone(),
    }];

    Ok(TrackItem {
        id: format!("ytm_{}", vid),
        provider: TrackProvider::YouTubeMusic,
        title,
        artist,
        artist_id,
        artists,
        duration_sec: final_dur,
        liked: false,
        cover_url,
        stream_hint: Some(vid.to_string()),
        local_path: None,
        album_id: None,
        album_title: Some("YouTube".to_string()),
        playlist_item_id: None,
    })
}

fn parse_panel_video_track(item: &Value) -> Option<TrackItem> {
    let vid = item["videoId"].as_str().filter(|s| !s.is_empty())?;
    let title = extract_runs_text(&item["title"]);
    if title.is_empty() {
        return None;
    }

    let mut artist_parts: Vec<String> = Vec::new();
    let mut artists_items: Vec<ArtistItem> = Vec::new();
    let mut artist_id: Option<String> = None;

    if let Some(runs) = item["longBylineText"]["runs"]
        .as_array()
        .or_else(|| item["shortBylineText"]["runs"].as_array())
    {
        for r in runs {
            let txt = r["text"].as_str().unwrap_or("").trim();
            if txt.is_empty() || txt == "•" || txt == "·" || txt == "," || txt == "&" {
                continue;
            }
            if extract_year_from_text(txt).is_some() || parse_duration_str(txt).is_some() {
                continue;
            }
            let bid = r["navigationEndpoint"]["browseEndpoint"]["browseId"]
                .as_str()
                .unwrap_or("");
            let page_type = r["navigationEndpoint"]["browseEndpoint"]
                ["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]
                ["pageType"]
                .as_str()
                .unwrap_or("");
            if page_type == "MUSIC_PAGE_TYPE_ALBUM" || bid.starts_with("MPREb_") {
                continue;
            }
            let is_artist = page_type == "MUSIC_PAGE_TYPE_ARTIST" || bid.starts_with("UC");
            if is_artist {
                let full_aid = if !bid.is_empty() {
                    format!("ytm_a_{}", bid)
                } else {
                    String::new()
                };
                if artist_id.is_none() && !full_aid.is_empty() {
                    artist_id = Some(full_aid.clone());
                }
                if !artist_parts.iter().any(|x| x == txt) {
                    artist_parts.push(txt.to_string());
                    artists_items.push(ArtistItem {
                        id: full_aid,
                        name: txt.to_string(),
                    });
                }
            } else if artist_parts.is_empty() {
                artist_parts.push(txt.to_string());
                artists_items.push(ArtistItem {
                    id: String::new(),
                    name: txt.to_string(),
                });
            }
        }
    }

    let artist = if artist_parts.is_empty() {
        "YouTube Music".to_string()
    } else {
        artist_parts.join(", ")
    };
    let dur_txt = extract_runs_text(&item["lengthText"]);
    let duration_sec = parse_duration_str(&dur_txt).unwrap_or(180.0).max(1.0);
    let cover_url = pick_best_thumb(item)
        .or_else(|| Some(format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", vid)));

    Some(TrackItem {
        id: format!("ytm_{}", vid),
        provider: TrackProvider::YouTubeMusic,
        title,
        artist,
        artist_id,
        artists: artists_items,
        duration_sec,
        liked: false,
        cover_url,
        stream_hint: Some(vid.to_string()),
        local_path: None,
        album_id: None,
        album_title: None,
        playlist_item_id: None,
    })
}

fn fetch_ytm_watch_radio(cookie: &str, video_id: &str) -> Result<Vec<TrackItem>, String> {
    let vid = video_id.strip_prefix("ytm_").unwrap_or(video_id).trim();
    if vid.is_empty() {
        return Err("YTM радио: пустой ID трека".into());
    }
    let clean = clean_cookie_header(cookie);
    let pl_id = format!("RDAMVM{}", vid);
    let body = json!({
        "videoId": vid,
        "playlistId": pl_id,
        "isAudioOnly": true,
        "enablePersistentPlaylistPanel": true,
        "tunerSettingValue": "AUTOMIX_SETTING_NORMAL"
    });
    let v = ytm_post("next", &clean, body)?;
    let mut renderers = Vec::new();
    collect_by_key(&v, "playlistPanelVideoRenderer", &mut renderers);
    let mut out = Vec::new();
    for item in renderers {
        if let Some(tr) = parse_panel_video_track(item) {
            if !out.iter().any(|x: &TrackItem| x.id == tr.id) {
                out.push(tr);
            }
        }
    }
    Ok(out)
}

pub fn fetch_ytm_radio_batch(
    cookie: &str,
    station: &str,
    seed_tracks: &[TrackItem],
    seen_ids: &[String],
) -> Result<Vec<TrackItem>, String> {
    let clean = clean_cookie_header(cookie);
    fn push_unique(out: &mut Vec<TrackItem>, list: Vec<TrackItem>) {
        for tr in list {
            if !out.iter().any(|x| x.id == tr.id) {
                out.push(tr);
            }
        }
    }
    let mut out: Vec<TrackItem> = Vec::new();

    if let Some(vid) = station.strip_prefix("ytm:track:") {
        if let Ok(radio) = fetch_ytm_watch_radio(&clean, vid) {
            push_unique(&mut out, radio);
        }
    } else if let Some(rest) = station.strip_prefix("ytm:artist:") {
        let (aid_part, name_part) = rest.split_once('|').unwrap_or((rest, rest));
        let aid_opt = if aid_part.is_empty() { None } else { Some(aid_part) };
        if let Ok(prof) = fetch_ytm_artist_profile(&clean, aid_opt, name_part) {
            let first_seed = prof.popular_tracks.first().map(|t| t.id.clone());
            push_unique(&mut out, prof.popular_tracks);
            if let Some(sid) = first_seed {
                if let Ok(radio) = fetch_ytm_watch_radio(&clean, &sid) {
                    push_unique(&mut out, radio);
                }
            }
        }
    } else if let Some(mood) = station.strip_prefix("ytm:mood:") {
        let query = match mood {
            "focus" => "deep focus ambient study music",
            "energy" => "energetic electronic workout hits",
            "relax" => "chill relax lo-fi calm music",
            "workout" => "phonk bass gym workout music",
            "hiphop" => "hip hop rap hits",
            "electronic" => "electronic synthwave house",
            "rock" => "alternative indie rock",
            other => other,
        };
        if let Ok(found) = search_ytm(&clean, query) {
            if let Some(seed) = found.iter().find(|t| !seen_ids.contains(&t.id)).or_else(|| found.first()) {
                let sid = seed.id.clone();
                if let Ok(radio) = fetch_ytm_watch_radio(&clean, &sid) {
                    push_unique(&mut out, radio);
                }
            }
            push_unique(&mut out, found);
        }
    } else {
        let ytm_seeds: Vec<&TrackItem> = seed_tracks
            .iter()
            .filter(|t| t.provider == TrackProvider::YouTubeMusic)
            .collect();
        if !ytm_seeds.is_empty() {
            let step = if station == "ytm:discover" { 3 } else { 1 };
            let idx = (seen_ids.len() * step) % ytm_seeds.len();
            let seed = ytm_seeds[idx];
            if let Ok(radio) = fetch_ytm_watch_radio(&clean, &seed.id) {
                push_unique(&mut out, radio);
            }
            if out.len() < 8 && ytm_seeds.len() > 1 {
                let alt = ytm_seeds[(idx + 1) % ytm_seeds.len()];
                if let Ok(radio2) = fetch_ytm_watch_radio(&clean, &alt.id) {
                    push_unique(&mut out, radio2);
                }
            }
        } else {
            let fallback_queries = [
                "popular music mix",
                "chill electronic indie",
                "alternative hip hop",
            ];
            let q = fallback_queries[seen_ids.len() % fallback_queries.len()];
            if let Ok(found) = search_ytm(&clean, q) {
                if let Some(first) = found.first() {
                    if let Ok(radio) = fetch_ytm_watch_radio(&clean, &first.id) {
                        push_unique(&mut out, radio);
                    }
                }
                push_unique(&mut out, found);
            }
        }
    }

    if out.is_empty() {
        return Err("YouTube Music: не удалось собрать поток".into());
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

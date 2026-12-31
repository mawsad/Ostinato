use crate::models::{app_data_dir, dev_log, TrackItem, TrackProvider};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const PLAYER_DB_FILENAME: &str = "anticensor_db_player.json";
pub const COMMUNITY_DB_FILENAME: &str = "anticensor_db.json";
pub const COMMUNITY_DB_URL: &str =
    "https://raw.githubusercontent.com/mawsad/Ostinato/main/anticensor_db.json";
pub const COMMUNITY_LIST_V2_URL: &str =
    "https://raw.githubusercontent.com/mawsad/Ostinato/main/list_v2.json";
pub const COMMUNITY_LIST_V1_URL: &str =
    "https://raw.githubusercontent.com/mawsad/Ostinato/main/list.json";
pub const UPSTREAM_LIST_V2_URL: &str =
    "https://raw.githubusercontent.com/Hazzz895/FckCensorData/refs/heads/main/list_v2.json";
pub const UPSTREAM_LIST_V1_URL: &str =
    "https://raw.githubusercontent.com/Hazzz895/FckCensorData/refs/heads/main/list.json";
pub const SHARE_TG_HANDLE: &str = "@anymawsad";
pub const SHARE_TG_URL: &str = "https://t.me/anymawsad";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct CensoredTrackEntry {
    pub ym_id: String,
    pub artist: String,
    pub title: String,
    pub norm_key: String,
    pub replacement_provider: Option<String>,
    pub replacement_id: Option<String>,
    pub added_ts: u64,
}

impl Default for CensoredTrackEntry {
    fn default() -> Self {
        Self {
            ym_id: String::new(),
            artist: String::new(),
            title: String::new(),
            norm_key: String::new(),
            replacement_provider: None,
            replacement_id: None,
            added_ts: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AntiCensorDbFile {
    pub version: u32,
    pub tracks: Vec<CensoredTrackEntry>,
}

impl Default for AntiCensorDbFile {
    fn default() -> Self {
        Self {
            version: 1,
            tracks: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct AntiCensorHit {
    pub replacement_provider: Option<String>,
    pub replacement_id: Option<String>,
}

pub struct AntiCensorStore {
    pub community: AntiCensorDbFile,
    pub player: AntiCensorDbFile,
    community_ids: HashMap<String, usize>,
    community_keys: HashMap<String, usize>,
    player_ids: HashMap<String, usize>,
    player_keys: HashMap<String, usize>,
}

static RESOLVED_CACHE: OnceLock<Mutex<HashMap<String, TrackItem>>> = OnceLock::new();

pub fn player_db_path() -> PathBuf {
    app_data_dir().join(PLAYER_DB_FILENAME)
}

pub fn community_db_path() -> PathBuf {
    app_data_dir().join(COMMUNITY_DB_FILENAME)
}

pub fn clean_ym_id(raw: &str) -> String {
    raw.split(':').next().unwrap_or(raw).trim().to_string()
}

pub fn normalize_text_tokens(raw: &str) -> String {
    raw.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn normalize_track_key(artist: &str, title: &str) -> String {
    format!(
        "{}::{}",
        normalize_text_tokens(artist),
        normalize_text_tokens(title)
    )
}

fn cache_key_for_track(track: &TrackItem) -> String {
    let cid = clean_ym_id(&track.id);
    if !cid.is_empty() {
        cid
    } else {
        normalize_track_key(&track.artist, &track.title)
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_db_atomic(path: &PathBuf, db: &AntiCensorDbFile, pretty: bool) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let json = if pretty {
        serde_json::to_string_pretty(db)
    } else {
        serde_json::to_string(db)
    }
    .map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json.as_bytes()).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::copy(&tmp, path);
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

fn valid_norm_key(k: &str) -> bool {
    !k.is_empty() && !k.starts_with("::") && !k.ends_with("::")
}

fn value_id_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let id = clean_ym_id(s);
            if id.is_empty() { None } else { Some(id) }
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Object(map) => map.get("id").and_then(value_id_to_string),
        _ => None,
    }
}

fn merge_db_entries(target: &mut Vec<CensoredTrackEntry>, id_map: &mut HashMap<String, usize>, incoming: Vec<CensoredTrackEntry>) {
    for mut e in incoming {
        let id = clean_ym_id(&e.ym_id);
        e.ym_id = id.clone();
        if e.norm_key.is_empty() && !e.artist.is_empty() && !e.title.is_empty() {
            let nk = normalize_track_key(&e.artist, &e.title);
            if valid_norm_key(&nk) {
                e.norm_key = nk;
            }
        }
        if !id.is_empty() {
            if let Some(&idx) = id_map.get(&id) {
                if let Some(ex) = target.get_mut(idx) {
                    if ex.artist.is_empty() && !e.artist.is_empty() {
                        ex.artist = e.artist;
                    }
                    if ex.title.is_empty() && !e.title.is_empty() {
                        ex.title = e.title;
                    }
                    if ex.norm_key.is_empty() && valid_norm_key(&e.norm_key) {
                        ex.norm_key = e.norm_key;
                    }
                    if ex.replacement_id.is_none() && e.replacement_id.is_some() {
                        ex.replacement_provider = e.replacement_provider;
                        ex.replacement_id = e.replacement_id;
                    }
                }
                continue;
            }
            let idx = target.len();
            id_map.insert(id, idx);
            target.push(e);
        } else if valid_norm_key(&e.norm_key) {
            target.push(e);
        }
    }
}

/// Поддерживает 3 формата БД:
/// 1) Родной `anticensor_db.json` (`{"version": 1, "tracks": [...]}` или массив)
/// 2) `list_v2.json` (`sources[].tracks`, `sources[].tracksStorages[].trackIds` / `.tracks`)
/// 3) `list.json` (`{"tracks": {"88057589": "https://..."}}`)
fn parse_db_json(raw: &str) -> Result<AntiCensorDbFile, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("Anti-Censor JSON: {}", e))?;
    if v.is_array() {
        let tracks: Vec<CensoredTrackEntry> =
            serde_json::from_value(v).map_err(|e| format!("Anti-Censor array: {}", e))?;
        return Ok(AntiCensorDbFile { version: 1, tracks });
    }

    // Формат list_v2.json (FckCensorData / FkCensorData)
    if let Some(sources) = v.get("sources").and_then(|s| s.as_array()) {
        let mut tracks: Vec<CensoredTrackEntry> = Vec::with_capacity(2048);
        let mut id_map: HashMap<String, usize> = HashMap::with_capacity(2048);
        for src in sources {
            let mut batch: Vec<CensoredTrackEntry> = Vec::new();
            if let Some(meta_map) = src.get("tracks").and_then(|t| t.as_object()) {
                for (tid_raw, meta) in meta_map {
                    let ym_id = clean_ym_id(tid_raw);
                    if ym_id.is_empty() {
                        continue;
                    }
                    let title = meta
                        .get("title")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let artist = meta
                        .get("artists")
                        .and_then(|x| x.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                                .map(|s| s.trim())
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    let norm_key = if !artist.is_empty() && !title.is_empty() {
                        let nk = normalize_track_key(&artist, &title);
                        if valid_norm_key(&nk) { nk } else { String::new() }
                    } else {
                        String::new()
                    };
                    batch.push(CensoredTrackEntry {
                        ym_id,
                        artist,
                        title,
                        norm_key,
                        ..Default::default()
                    });
                }
            }
            if let Some(storages) = src.get("tracksStorages").and_then(|s| s.as_array()) {
                for st in storages {
                    if let Some(ids) = st.get("trackIds").and_then(|x| x.as_array()) {
                        for item in ids {
                            if let Some(ym_id) = value_id_to_string(item) {
                                batch.push(CensoredTrackEntry {
                                    ym_id,
                                    ..Default::default()
                                });
                            }
                        }
                    }
                    if let Some(aliases) = st.get("tracks").and_then(|x| x.as_object()) {
                        for (k, val) in aliases {
                            let k_id = clean_ym_id(k);
                            if !k_id.is_empty() {
                                batch.push(CensoredTrackEntry {
                                    ym_id: k_id,
                                    ..Default::default()
                                });
                            }
                            if let Some(v_id) = value_id_to_string(val) {
                                batch.push(CensoredTrackEntry {
                                    ym_id: v_id,
                                    ..Default::default()
                                });
                            }
                        }
                    }
                }
            }
            merge_db_entries(&mut tracks, &mut id_map, batch);
        }
        return Ok(AntiCensorDbFile { version: 1, tracks });
    }

    // Формат list.json (объект tracks: { "id": "url" })
    if let Some(track_map) = v.get("tracks").and_then(|t| t.as_object()) {
        let mut tracks: Vec<CensoredTrackEntry> = Vec::with_capacity(track_map.len());
        let mut id_map: HashMap<String, usize> = HashMap::with_capacity(track_map.len());
        let mut batch: Vec<CensoredTrackEntry> = Vec::with_capacity(track_map.len());
        for (tid_raw, _) in track_map {
            let ym_id = clean_ym_id(tid_raw);
            if !ym_id.is_empty() {
                batch.push(CensoredTrackEntry {
                    ym_id,
                    ..Default::default()
                });
            }
        }
        merge_db_entries(&mut tracks, &mut id_map, batch);
        return Ok(AntiCensorDbFile { version: 1, tracks });
    }

    serde_json::from_value::<AntiCensorDbFile>(v)
        .map_err(|e| format!("Anti-Censor schema: {}", e))
}

impl AntiCensorStore {
    /// Загружает общую и личную базы. Если `anticensor_db_player.json` ещё не существует —
    /// создаёт его сразу пустым (`{"version": 1, "tracks": []}`).
    pub fn load_or_init() -> Self {
        let p_path = player_db_path();
        let player = if p_path.exists() {
            fs::read_to_string(&p_path)
                .ok()
                .and_then(|s| parse_db_json(&s).ok())
                .unwrap_or_default()
        } else {
            let empty = AntiCensorDbFile::default();
            let _ = write_db_atomic(&p_path, &empty, true);
            empty
        };

        let c_path = community_db_path();
        let community = fs::read_to_string(&c_path)
            .ok()
            .and_then(|s| parse_db_json(&s).ok())
            .unwrap_or_default();

        let mut store = Self {
            community,
            player,
            community_ids: HashMap::new(),
            community_keys: HashMap::new(),
            player_ids: HashMap::new(),
            player_keys: HashMap::new(),
        };
        store.rebuild_indexes();
        store
    }

    fn rebuild_indexes(&mut self) {
        self.community_ids.clear();
        self.community_keys.clear();
        for (idx, e) in self.community.tracks.iter().enumerate() {
            let id = clean_ym_id(&e.ym_id);
            if !id.is_empty() {
                self.community_ids.entry(id).or_insert(idx);
            }
            let k = if !e.norm_key.is_empty() {
                e.norm_key.clone()
            } else if !e.artist.is_empty() && !e.title.is_empty() {
                normalize_track_key(&e.artist, &e.title)
            } else {
                String::new()
            };
            if valid_norm_key(&k) {
                self.community_keys.entry(k).or_insert(idx);
            }
        }

        self.player_ids.clear();
        self.player_keys.clear();
        for (idx, e) in self.player.tracks.iter().enumerate() {
            let id = clean_ym_id(&e.ym_id);
            if !id.is_empty() {
                self.player_ids.entry(id).or_insert(idx);
            }
            let k = if !e.norm_key.is_empty() {
                e.norm_key.clone()
            } else if !e.artist.is_empty() && !e.title.is_empty() {
                normalize_track_key(&e.artist, &e.title)
            } else {
                String::new()
            };
            if valid_norm_key(&k) {
                self.player_keys.entry(k).or_insert(idx);
            }
        }
    }

    pub fn is_marked_by_player(&self, track: &TrackItem) -> bool {
        if track.provider != TrackProvider::Yandex || self.player.tracks.is_empty() {
            return false;
        }
        let id = track.id.split(':').next().unwrap_or(&track.id).trim();
        if !id.is_empty() && self.player_ids.contains_key(id) {
            return true;
        }
        if self.player_keys.is_empty() {
            return false;
        }
        let key = normalize_track_key(&track.artist, &track.title);
        key != "::" && self.player_keys.contains_key(&key)
    }

    pub fn is_in_community_db(&self, track: &TrackItem) -> bool {
        if track.provider != TrackProvider::Yandex || self.community.tracks.is_empty() {
            return false;
        }
        let id = track.id.split(':').next().unwrap_or(&track.id).trim();
        if !id.is_empty() && self.community_ids.contains_key(id) {
            return true;
        }
        if self.community_keys.is_empty() {
            return false;
        }
        let key = normalize_track_key(&track.artist, &track.title);
        key != "::" && self.community_keys.contains_key(&key)
    }

    /// Комбинированный O(1) поиск: сначала личная `anticensor_db_player.json`, затем общая `anticensor_db.json`.
    pub fn lookup_hit(&self, track: &TrackItem) -> Option<AntiCensorHit> {
        if track.provider != TrackProvider::Yandex
            || (self.player.tracks.is_empty() && self.community.tracks.is_empty())
        {
            return None;
        }
        let id = track.id.split(':').next().unwrap_or(&track.id).trim();
        if !id.is_empty() {
            if let Some(&idx) = self.player_ids.get(id) {
                if let Some(e) = self.player.tracks.get(idx) {
                    return Some(AntiCensorHit {
                        replacement_provider: e.replacement_provider.clone(),
                        replacement_id: e.replacement_id.clone(),
                    });
                }
            }
        }
        let need_key = !self.player_keys.is_empty() || !self.community_keys.is_empty();
        let key_opt = if need_key {
            let k = normalize_track_key(&track.artist, &track.title);
            if k == "::" { None } else { Some(k) }
        } else {
            None
        };
        if let Some(ref key) = key_opt {
            if let Some(&idx) = self.player_keys.get(key) {
                if let Some(e) = self.player.tracks.get(idx) {
                    return Some(AntiCensorHit {
                        replacement_provider: e.replacement_provider.clone(),
                        replacement_id: e.replacement_id.clone(),
                    });
                }
            }
        }
        if !id.is_empty() {
            if let Some(&idx) = self.community_ids.get(id) {
                if let Some(e) = self.community.tracks.get(idx) {
                    return Some(AntiCensorHit {
                        replacement_provider: e.replacement_provider.clone(),
                        replacement_id: e.replacement_id.clone(),
                    });
                }
            }
        }
        if let Some(ref key) = key_opt {
            if let Some(&idx) = self.community_keys.get(key) {
                if let Some(e) = self.community.tracks.get(idx) {
                    return Some(AntiCensorHit {
                        replacement_provider: e.replacement_provider.clone(),
                        replacement_id: e.replacement_id.clone(),
                    });
                }
            }
        }
        None
    }

    /// Добавляет трек в личную базу `anticensor_db_player.json`. Возвращает `true`, если добавлена новая запись.
    pub fn mark_censored(&mut self, track: &TrackItem) -> bool {
        if track.provider != TrackProvider::Yandex || self.is_marked_by_player(track) {
            return false;
        }
        let id = clean_ym_id(&track.id);
        let key = normalize_track_key(&track.artist, &track.title);
        self.player.tracks.push(CensoredTrackEntry {
            ym_id: id,
            artist: track.artist.clone(),
            title: track.title.clone(),
            norm_key: key,
            replacement_provider: None,
            replacement_id: None,
            added_ts: now_unix(),
        });
        self.rebuild_indexes();
        let _ = write_db_atomic(&player_db_path(), &self.player, true);
        true
    }

    /// Убирает трек из личной базы `anticensor_db_player.json`.
    pub fn unmark_censored(&mut self, track: &TrackItem) -> bool {
        let id = clean_ym_id(&track.id);
        let key = normalize_track_key(&track.artist, &track.title);
        let before = self.player.tracks.len();
        self.player.tracks.retain(|e| {
            let same_id = !id.is_empty() && clean_ym_id(&e.ym_id) == id;
            let ek = if e.norm_key.is_empty() {
                normalize_track_key(&e.artist, &e.title)
            } else {
                e.norm_key.clone()
            };
            let same_key = valid_norm_key(&key) && ek == key;
            !(same_id || same_key)
        });
        if self.player.tracks.len() != before {
            self.rebuild_indexes();
            let _ = write_db_atomic(&player_db_path(), &self.player, true);
            true
        } else {
            false
        }
    }

    /// Если трек лежит в `anticensor_db_player.json`, сохраняет найденный рабочий ID замены
    /// (ускоряет следующие запуски и помогает при отправке базы в сообщество).
    pub fn save_resolved_replacement(
        &mut self,
        orig_id: &str,
        orig_artist: &str,
        orig_title: &str,
        rep_provider: &str,
        rep_id: &str,
    ) {
        if rep_provider.is_empty() || rep_id.is_empty() {
            return;
        }
        let id = clean_ym_id(orig_id);
        let key = normalize_track_key(orig_artist, orig_title);
        let mut changed = false;
        for e in &mut self.player.tracks {
            let same_id = !id.is_empty() && clean_ym_id(&e.ym_id) == id;
            let ek = if e.norm_key.is_empty() {
                normalize_track_key(&e.artist, &e.title)
            } else {
                e.norm_key.clone()
            };
            if same_id || (key != "::" && ek == key) {
                if e.replacement_id.as_deref() != Some(rep_id)
                    || e.replacement_provider.as_deref() != Some(rep_provider)
                {
                    e.replacement_provider = Some(rep_provider.to_string());
                    e.replacement_id = Some(rep_id.to_string());
                    changed = true;
                }
                break;
            }
        }
        if changed {
            let _ = write_db_atomic(&player_db_path(), &self.player, true);
        }
    }

    pub fn apply_community_db(&mut self, db: AntiCensorDbFile) {
        self.community = db;
        self.rebuild_indexes();
        let _ = write_db_atomic(&community_db_path(), &self.community, false);
    }

    pub fn player_count(&self) -> usize {
        self.player.tracks.len()
    }

    pub fn community_count(&self) -> usize {
        self.community.tracks.len()
    }
}

fn fetch_single_db_url(
    client: &reqwest::blocking::Client,
    url: &str,
) -> Result<Option<AntiCensorDbFile>, String> {
    let resp = client
        .get(url)
        .send()
        .map_err(|e| format!("Сеть: {}", e))?;

    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let raw = resp.text().map_err(|e| format!("Чтение БД: {}", e))?;
    let db = parse_db_json(&raw)?;
    Ok(Some(db))
}

/// Загружает и объединяет общую базу Anti-Censor с GitHub через глобальный прокси.
/// 1) Сначала читает из `mawsad/Ostinato` (`anticensor_db.json`, а также `list_v2.json` / `list.json`, если выложены).
/// 2) Если в репозитории Ostinato файлов ещё нет (404) — автоматически подтягивает `list_v2.json` + `list.json` из `Hazzz895/FckCensorData`.
pub fn fetch_community_db_from_github() -> Result<Option<AntiCensorDbFile>, String> {
    let client = crate::net_proxy::apply_global_proxy(
        reqwest::blocking::Client::builder()
            .user_agent("Ostinato-AntiCensor")
            .timeout(Duration::from_secs(12)),
    )
    .build()
    .map_err(|e| format!("HTTP: {}", e))?;

    let mut merged: Vec<CensoredTrackEntry> = Vec::new();
    let mut id_map: HashMap<String, usize> = HashMap::new();
    let mut any_ok = false;
    let mut last_err: Option<String> = None;

    for url in [COMMUNITY_DB_URL, COMMUNITY_LIST_V2_URL, COMMUNITY_LIST_V1_URL] {
        match fetch_single_db_url(&client, url) {
            Ok(Some(db)) => {
                any_ok = true;
                merge_db_entries(&mut merged, &mut id_map, db.tracks);
            }
            Ok(None) => {}
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    if !any_ok {
        for url in [UPSTREAM_LIST_V2_URL, UPSTREAM_LIST_V1_URL] {
            match fetch_single_db_url(&client, url) {
                Ok(Some(db)) => {
                    any_ok = true;
                    merge_db_entries(&mut merged, &mut id_map, db.tracks);
                }
                Ok(None) => {}
                Err(e) => {
                    last_err = Some(e);
                }
            }
        }
    }

    if any_ok {
        dev_log(
            "ANTICENSOR",
            format!("Общая база загружена с GitHub: {} уникальных треков", merged.len()),
        );
        return Ok(Some(AntiCensorDbFile {
            version: 1,
            tracks: merged,
        }));
    }

    if let Some(err) = last_err {
        return Err(err);
    }
    Ok(None)
}

pub fn evict_resolved_cache(track: &TrackItem) {
    let key = cache_key_for_track(track);
    if let Some(m) = RESOLVED_CACHE.get() {
        if let Ok(mut g) = m.lock() {
            g.remove(&key);
        }
    }
}

pub fn clear_resolved_cache() {
    if let Some(m) = RESOLVED_CACHE.get() {
        if let Ok(mut g) = m.lock() {
            g.clear();
        }
    }
}

fn strip_brackets_for_search(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth_round = 0u32;
    let mut depth_sq = 0u32;
    for ch in s.chars() {
        match ch {
            '(' => depth_round += 1,
            ')' => depth_round = depth_round.saturating_sub(1),
            '[' => depth_sq += 1,
            ']' => depth_sq = depth_sq.saturating_sub(1),
            _ if depth_round == 0 && depth_sq == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn score_candidate(orig: &TrackItem, cand: &TrackItem) -> f32 {
    let orig_t = normalize_text_tokens(&orig.title);
    let orig_a = normalize_text_tokens(&orig.artist);
    let cand_t = normalize_text_tokens(&cand.title);
    let cand_a = normalize_text_tokens(&cand.artist);
    let cand_full = format!("{} {}", cand_a, cand_t);
    let orig_full = format!("{} {}", orig_a, orig_t);

    let mut score = 0.0_f32;

    let orig_t_words: Vec<&str> = orig_t.split_whitespace().filter(|w| w.len() >= 2).collect();
    if !orig_t_words.is_empty() {
        let hits = orig_t_words
            .iter()
            .filter(|w| cand_full.contains(**w))
            .count();
        let ratio = hits as f32 / orig_t_words.len() as f32;
        score += ratio * 55.0;
        if ratio < 0.45 {
            score -= 40.0;
        }
    }

    let orig_a_words: Vec<&str> = orig_a.split_whitespace().filter(|w| w.len() >= 2).collect();
    if !orig_a_words.is_empty() {
        let hits = orig_a_words
            .iter()
            .filter(|w| cand_full.contains(**w))
            .count();
        let ratio = hits as f32 / orig_a_words.len() as f32;
        score += ratio * 35.0;
        if hits == 0 {
            score -= 22.0;
        }
    }

    if orig.duration_sec > 20.0 && cand.duration_sec > 15.0 {
        let diff = (cand.duration_sec - orig.duration_sec).abs();
        if diff <= 6.0 {
            score += 24.0;
        } else if diff <= 15.0 {
            score += 14.0;
        } else if diff <= 30.0 {
            score += 2.0;
        } else if diff > 60.0 {
            score -= 45.0;
        } else {
            score -= 18.0;
        }
    } else if cand.duration_sec > 0.0 && cand.duration_sec < 35.0 && orig.duration_sec > 60.0 {
        score -= 50.0;
    }

    const BAD_TAGS: &[&str] = &[
        "clean",
        "radio edit",
        "censored",
        "ценз",
        "instrumental",
        "минус",
        "karaoke",
        "караоке",
        "slowed",
        "reverb",
        "nightcore",
        "speed up",
        "sped up",
        "8d",
        "remix",
        "ремикс",
        "cover",
        "кавер",
        "live",
        "акустика",
        "acoustic",
        "snippet",
        "сниппет",
        "type beat",
        "mashup",
        "мэшап",
    ];
    for tag in BAD_TAGS {
        if cand_full.contains(tag) && !orig_full.contains(tag) {
            score -= 32.0;
        }
    }

    for good in ["explicit", "uncensored", "без цензуры", "original"] {
        if cand_full.contains(good) {
            score += 8.0;
        }
    }

    score
}

fn pick_best_candidate(orig: &TrackItem, list: Vec<TrackItem>) -> Option<TrackItem> {
    let mut best: Option<(f32, TrackItem)> = None;
    for cand in list {
        let sc = score_candidate(orig, &cand);
        if sc < 28.0 {
            continue;
        }
        if best.as_ref().map(|(b, _)| sc > *b).unwrap_or(true) {
            best = Some((sc, cand));
        }
    }
    best.map(|(_, tr)| tr)
}

/// Находит замену без цензуры для трека из базы Anti-Censor.
/// `source_order`: 0 = SoundCloud -> YouTube Music, 1 = YouTube Music -> SoundCloud.
pub fn resolve_uncensored_track(
    orig: &TrackItem,
    hit: &AntiCensorHit,
    source_order: u8,
    ytm_cookie: &str,
) -> Option<TrackItem> {
    let ckey = cache_key_for_track(orig);
    let cache = RESOLVED_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(g) = cache.lock() {
        if let Some(cached) = g.get(&ckey) {
            return Some(cached.clone());
        }
    }

    // 1. Если в базе уже прописан конкретный ID замены — используем напрямую (0мс на поиск)
    if let (Some(prov), Some(rep_id)) = (
        hit.replacement_provider.as_deref(),
        hit.replacement_id.as_deref(),
    ) {
        let prov_low = prov.trim().to_ascii_lowercase();
        let rid = rep_id.trim();
        if !rid.is_empty() {
            let direct = if matches!(prov_low.as_str(), "sc" | "soundcloud") && rid.starts_with("sc_") {
                Some(TrackItem {
                    id: rid.to_string(),
                    provider: TrackProvider::SoundCloud,
                    title: orig.title.clone(),
                    artist: orig.artist.clone(),
                    duration_sec: orig.duration_sec,
                    ..Default::default()
                })
            } else if matches!(prov_low.as_str(), "ytm" | "youtube" | "youtubemusic") && rid.starts_with("ytm_") {
                Some(TrackItem {
                    id: rid.to_string(),
                    provider: TrackProvider::YouTubeMusic,
                    title: orig.title.clone(),
                    artist: orig.artist.clone(),
                    duration_sec: orig.duration_sec,
                    ..Default::default()
                })
            } else {
                None
            };
            if let Some(tr) = direct {
                if let Ok(mut g) = cache.lock() {
                    g.insert(ckey, tr.clone());
                }
                return Some(tr);
            }
        }
    }

    // 2. Поиск по чистым источникам в выбранном приоритете
    let clean_title = strip_brackets_for_search(&orig.title);
    let first_artist = orig
        .artist
        .split(',')
        .next()
        .unwrap_or(&orig.artist)
        .trim();
    let query = format!(
        "{} {}",
        first_artist,
        if clean_title.is_empty() { &orig.title } else { &clean_title }
    )
    .trim()
    .to_string();
    if query.is_empty() {
        return None;
    }

    let providers = if source_order == 1 {
        [TrackProvider::YouTubeMusic, TrackProvider::SoundCloud]
    } else {
        [TrackProvider::SoundCloud, TrackProvider::YouTubeMusic]
    };

    for prov in providers {
        let search_res = match prov {
            TrackProvider::SoundCloud => crate::providers::search_soundcloud(&query),
            TrackProvider::YouTubeMusic => crate::ytmusic::search_ytm(ytm_cookie, &query),
            _ => continue,
        };
        if let Ok(list) = search_res {
            if let Some(winner) = pick_best_candidate(orig, list) {
                dev_log(
                    "ANTICENSOR",
                    format!(
                        "Подмена [{}] для «{} — {}» -> {} ({})",
                        prov.short_tag(),
                        orig.artist,
                        orig.title,
                        winner.title,
                        winner.id
                    ),
                );
                if let Ok(mut g) = cache.lock() {
                    if g.len() >= 256 {
                        g.clear();
                    }
                    g.insert(ckey, winner.clone());
                }
                return Some(winner);
            }
        }
    }

    None
}

/// Открывает Проводник Windows сразу с выделенным файлом `anticensor_db_player.json`.
pub fn reveal_player_db_in_explorer() {
    let p = player_db_path();
    if !p.exists() {
        let _ = write_db_atomic(&p, &AntiCensorDbFile::default(), true);
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", p.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        if let Some(dir) = p.parent() {
            let _ = open::that(dir);
        }
    }
}

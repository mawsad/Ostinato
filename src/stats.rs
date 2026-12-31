use crate::models::{config_file_path, TrackItem, TrackProvider};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone)]
pub struct PlayEvent {
    pub ts: i64,
    pub hour: u8,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub provider: TrackProvider,
    pub cover_url: Option<String>,
    pub duration_sec: f32,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct ListeningStats {
    pub events: Vec<PlayEvent>,
    #[serde(skip)]
    pub version: u64,
}

#[derive(Clone)]
pub struct TopTrackStat {
    pub track: TrackItem,
    pub plays: usize,
    pub total_secs: f64,
}

#[derive(Clone)]
pub struct TopArtistStat {
    pub name: String,
    pub provider: TrackProvider,
    pub plays: usize,
    pub total_secs: f64,
    pub cover_url: Option<String>,
}

#[derive(Clone, Copy, Default)]
pub struct HeatmapDay {
    pub day_index: i64,
    pub plays: usize,
    pub secs: f64,
}

#[derive(Clone, Default)]
pub struct StatsSummary {
    pub total_plays: usize,
    pub total_secs: f64,
    pub unique_artists: usize,
    pub unique_tracks: usize,
    pub active_days: usize,
    pub streak_days: usize,
    pub best_streak_days: usize,
    pub avg_track_secs: f32,
    pub discovery_pct: u8,
    pub delta_pct: Option<i32>,
    pub provider_counts: [usize; 4], // 0=YM, 1=YTM, 2=SC, 3=Local
    pub phase_counts: [usize; 4],    // 0=Утро(6..12), 1=День(12..18), 2=Вечер(18..24), 3=Ночь(0..6)
    pub hourly: [usize; 24],
    pub hourly_secs: [f64; 24],
    pub today_day_index: i64,
    pub heatmap_days: Vec<HeatmapDay>, // последние 20 недель, выровнено по Пн..Вс
    pub archetype_title: &'static str,
    pub archetype_sub: &'static str,
    pub top_tracks: Vec<TopTrackStat>,
    pub top_artists: Vec<TopArtistStat>,
}

/// Точное преобразование Unix-дня в григорианскую дату (алгоритм Howard Hinnant)
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

/// День недели: 0 = Пн, ..., 6 = Вс (1970-01-01 был четвергом = 3)
pub fn weekday_mon0(day_index: i64) -> usize {
    (day_index + 3).rem_euclid(7) as usize
}

pub fn month_short_ru(month: u32) -> &'static str {
    match month {
        1 => "янв",
        2 => "фев",
        3 => "мар",
        4 => "апр",
        5 => "май",
        6 => "июн",
        7 => "июл",
        8 => "авг",
        9 => "сен",
        10 => "окт",
        11 => "ноя",
        _ => "дек",
    }
}

fn stats_file_path() -> PathBuf {
    let cfg = config_file_path();
    cfg.parent()
        .map(|p| p.join("listening_stats.json"))
        .unwrap_or_else(|| PathBuf::from("listening_stats.json"))
}

impl ListeningStats {
    pub fn load() -> Self {
        let path = stats_file_path();
        let mut s: Self = fs::read_to_string(&path)
            .ok()
            .and_then(|d| serde_json::from_str(&d).ok())
            .unwrap_or_default();
        s.version = 1;
        s
    }

    pub fn save(&self) {
        let path = stats_file_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&self) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn clear(&mut self) {
        self.events.clear();
        self.version = self.version.wrapping_add(1);
        self.save();
    }

    pub fn record_play(&mut self, track: &TrackItem) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if let Some(last) = self.events.last() {
            if last.track_id == track.id && (now - last.ts).abs() < 40 {
                return;
            }
        }
        let hour = crate::win_sys::local_hour_of_day().min(23);
        self.events.push(PlayEvent {
            ts: now,
            hour,
            track_id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            provider: track.provider,
            cover_url: track.cover_url.clone(),
            duration_sec: track.duration_sec.max(15.0),
        });
        if self.events.len() > 15_000 {
            let drop_n = self.events.len() - 15_000;
            self.events.drain(0..drop_n);
        }
        self.version = self.version.wrapping_add(1);
        self.save();
    }

    /// Возвращает уникальные прослушанные треки выбранного артиста за период (от самых частых)
    pub fn artist_tracks(&self, period: u8, artist_name: &str) -> Vec<TrackItem> {
        let target = artist_name.trim().to_lowercase();
        if target.is_empty() {
            return Vec::new();
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let cutoff = match period {
            0 => now - 7 * 86_400,
            1 => now - 30 * 86_400,
            _ => 0,
        };
        let mut map: HashMap<String, (PlayEvent, usize, i64)> = HashMap::new();
        for ev in &self.events {
            if ev.ts < cutoff {
                continue;
            }
            let primary = ev
                .artist
                .split(&[',', '&', '×'][..])
                .next()
                .unwrap_or(&ev.artist)
                .trim()
                .to_lowercase();
            if primary != target {
                continue;
            }
            let key = format!("{}|{}", ev.artist.to_lowercase(), ev.title.to_lowercase());
            map.entry(key)
                .and_modify(|(prev, cnt, last_ts)| {
                    *cnt += 1;
                    if ev.ts > *last_ts {
                        *last_ts = ev.ts;
                    }
                    if prev.cover_url.is_none() && ev.cover_url.is_some() {
                        prev.cover_url = ev.cover_url.clone();
                    }
                })
                .or_insert_with(|| (ev.clone(), 1, ev.ts));
        }
        let mut list: Vec<(PlayEvent, usize, i64)> = map.into_values().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));
        list.into_iter()
            .map(|(ev, _, _)| TrackItem {
                id: ev.track_id,
                provider: ev.provider,
                title: ev.title,
                artist: ev.artist,
                cover_url: ev.cover_url,
                duration_sec: ev.duration_sec,
                ..Default::default()
            })
            .collect()
    }

    /// period: 0 = 7 дней, 1 = 30 дней, 2 = всё время
    pub fn summarize(&self, period: u8) -> StatsSummary {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let span_secs: i64 = match period {
            0 => 7 * 86_400,
            1 => 30 * 86_400,
            _ => 0,
        };
        let cutoff = if span_secs > 0 { now - span_secs } else { 0 };
        let prev_cutoff = if span_secs > 0 { now - span_secs * 2 } else { 0 };

        let mut summary = StatsSummary::default();
        let today = now / 86_400;
        summary.today_day_index = today;

        let mut prev_period_secs = 0.0_f64;
        let mut all_days: HashSet<i64> = HashSet::new();
        let mut day_totals: HashMap<i64, (usize, f64)> = HashMap::new();
        let mut period_days: HashSet<i64> = HashSet::new();
        let mut artist_set: HashSet<String> = HashSet::new();
        let mut track_set: HashSet<String> = HashSet::new();

        let mut track_counts: HashMap<String, (PlayEvent, usize, f64, i64)> = HashMap::new();
        let mut artist_counts: HashMap<String, (String, TrackProvider, usize, f64, i64, Option<String>)> =
            HashMap::new();

        for ev in &self.events {
            let dur = ev.duration_sec.max(0.0) as f64;
            if ev.ts > 0 {
                let d_idx = ev.ts / 86_400;
                all_days.insert(d_idx);
                day_totals
                    .entry(d_idx)
                    .and_modify(|(c, s)| {
                        *c += 1;
                        *s += dur;
                    })
                    .or_insert((1, dur));
            }
            if span_secs > 0 && ev.ts >= prev_cutoff && ev.ts < cutoff {
                prev_period_secs += dur;
            }
            if ev.ts < cutoff {
                continue;
            }
            if ev.ts > 0 {
                period_days.insert(ev.ts / 86_400);
            }

            summary.total_plays += 1;
            summary.total_secs += dur;

            let p_idx = match ev.provider {
                TrackProvider::Yandex => 0,
                TrackProvider::YouTubeMusic => 1,
                TrackProvider::SoundCloud => 2,
                TrackProvider::Local => 3,
            };
            summary.provider_counts[p_idx] += 1;

            let h = (ev.hour as usize).min(23);
            summary.hourly[h] += 1;
            summary.hourly_secs[h] += dur;
            let phase = match h {
                6..=11 => 0,
                12..=17 => 1,
                18..=23 => 2,
                _ => 3,
            };
            summary.phase_counts[phase] += 1;

            let tkey = format!("{}|{}", ev.artist.to_lowercase(), ev.title.to_lowercase());
            track_set.insert(tkey.clone());
            track_counts
                .entry(tkey)
                .and_modify(|(prev, cnt, secs, last_ts)| {
                    *cnt += 1;
                    *secs += dur;
                    if ev.ts > *last_ts {
                        *last_ts = ev.ts;
                    }
                    if prev.cover_url.is_none() && ev.cover_url.is_some() {
                        prev.cover_url = ev.cover_url.clone();
                    }
                })
                .or_insert_with(|| (ev.clone(), 1, dur, ev.ts));

            let primary_artist = ev
                .artist
                .split(&[',', '&', '×'][..])
                .next()
                .unwrap_or(&ev.artist)
                .trim()
                .to_string();
            if !primary_artist.is_empty() {
                let akey = primary_artist.to_lowercase();
                artist_set.insert(akey.clone());
                artist_counts
                    .entry(akey)
                    .and_modify(|(_, _, cnt, secs, last_ts, cov)| {
                        *cnt += 1;
                        *secs += dur;
                        if ev.ts > *last_ts {
                            *last_ts = ev.ts;
                        }
                        if cov.is_none() && ev.cover_url.is_some() {
                            *cov = ev.cover_url.clone();
                        }
                    })
                    .or_insert_with(|| (primary_artist, ev.provider, 1, dur, ev.ts, ev.cover_url.clone()));
            }
        }

        summary.unique_artists = artist_set.len();
        summary.unique_tracks = track_set.len();
        summary.active_days = period_days.len();

        // Текущая серия дней подряд
        let mut cursor = if all_days.contains(&today) {
            today
        } else if all_days.contains(&(today - 1)) {
            today - 1
        } else {
            -1
        };
        let mut streak = 0usize;
        while cursor >= 0 && all_days.contains(&cursor) {
            streak += 1;
            cursor -= 1;
        }
        summary.streak_days = streak;

        // Лучшая серия за всё время
        let mut sorted_days: Vec<i64> = all_days.iter().copied().collect();
        sorted_days.sort_unstable();
        let mut best_streak = 0usize;
        let mut cur_run = 0usize;
        let mut prev_d: Option<i64> = None;
        for d in sorted_days {
            if prev_d == Some(d - 1) {
                cur_run += 1;
            } else {
                cur_run = 1;
            }
            if cur_run > best_streak {
                best_streak = cur_run;
            }
            prev_d = Some(d);
        }
        summary.best_streak_days = best_streak.max(streak);

        // Тепловая карта за последние 20 недель (выравниваем начало на понедельник)
        let today_wd = weekday_mon0(today) as i64;
        let sunday_end = today + (6 - today_wd);
        let start_day = sunday_end - (20 * 7 - 1);
        let mut hm = Vec::with_capacity(20 * 7);
        for d in start_day..=sunday_end {
            let (plays, secs) = if d > today {
                (0, 0.0)
            } else {
                day_totals.get(&d).copied().unwrap_or((0, 0.0))
            };
            hm.push(HeatmapDay {
                day_index: d,
                plays,
                secs,
            });
        }
        summary.heatmap_days = hm;

        if summary.total_plays > 0 {
            summary.avg_track_secs = (summary.total_secs / summary.total_plays as f64) as f32;
            summary.discovery_pct = ((summary.unique_tracks as f32 / summary.total_plays as f32) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
        }
        if span_secs > 0 && prev_period_secs > 60.0 {
            let pct = (((summary.total_secs - prev_period_secs) / prev_period_secs) * 100.0)
                .round()
                .clamp(-99.0, 999.0) as i32;
            summary.delta_pct = Some(pct);
        }

        let fav_phase = summary
            .phase_counts
            .iter()
            .enumerate()
            .max_by_key(|(_, &v)| v)
            .map(|(i, _)| i)
            .unwrap_or(2);
        let (arch_t, arch_s) = if summary.total_plays >= 8 && summary.discovery_pct <= 45 {
            ("На репите", "Возвращаетесь к любимому")
        } else if summary.total_plays >= 8 && summary.discovery_pct >= 88 {
            ("Первооткрыватель", "Постоянный поиск нового")
        } else {
            match fav_phase {
                0 => ("Утренний драйв", "Пик энергии до полудня"),
                1 => ("Дневной фокус", "Музыка в рабочем ритме"),
                2 => ("Вечерний вайб", "Главный пик после заката"),
                _ => ("Ночной слушатель", "Глубокая музыка в тишине"),
            }
        };
        summary.archetype_title = arch_t;
        summary.archetype_sub = arch_s;

        let mut tracks_vec: Vec<(TopTrackStat, i64)> = track_counts
            .into_values()
            .map(|(ev, cnt, secs, last_ts)| {
                let tr = TrackItem {
                    id: ev.track_id,
                    provider: ev.provider,
                    title: ev.title,
                    artist: ev.artist,
                    cover_url: ev.cover_url,
                    duration_sec: ev.duration_sec,
                    ..Default::default()
                };
                (
                    TopTrackStat {
                        track: tr,
                        plays: cnt,
                        total_secs: secs,
                    },
                    last_ts,
                )
            })
            .collect();
        tracks_vec.sort_by(|a, b| {
            b.0.plays
                .cmp(&a.0.plays)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.0.track.title.to_lowercase().cmp(&b.0.track.title.to_lowercase()))
                .then_with(|| a.0.track.artist.to_lowercase().cmp(&b.0.track.artist.to_lowercase()))
        });
        tracks_vec.truncate(10);
        summary.top_tracks = tracks_vec.into_iter().map(|(s, _)| s).collect();

        let mut artists_vec: Vec<(TopArtistStat, i64)> = artist_counts
            .into_values()
            .map(|(name, provider, plays, total_secs, last_ts, cover_url)| {
                (
                    TopArtistStat {
                        name,
                        provider,
                        plays,
                        total_secs,
                        cover_url,
                    },
                    last_ts,
                )
            })
            .collect();
        artists_vec.sort_by(|a, b| {
            b.0.plays
                .cmp(&a.0.plays)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.0.name.to_lowercase().cmp(&b.0.name.to_lowercase()))
        });
        artists_vec.truncate(8);
        summary.top_artists = artists_vec.into_iter().map(|(s, _)| s).collect();

        summary
    }
}

use crate::models::{audio_cache_dir, local_covers_dir, EqSettings, TrackItem, TrackProvider, VibeSettings};
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{OutputStream, OutputStreamHandle, Sink, Source};
use std::f32::consts::PI;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder as SymphDecoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

const CROSSFADE_SEC: f32 = 2.4;
const MAX_CACHE_BYTES: u64 = 500 * 1024 * 1024;
pub const FFT_BANDS: usize = 24;
const EQ_FREQS: [f64; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

pub enum AudioCmd {
    LoadBytes {
        seq: u64,
        bytes: Arc<Vec<u8>>,
        duration: f32,
        vol: f32,
        crossfade: bool,
    },
    LoadFile {
        seq: u64,
        path: PathBuf,
        duration: f32,
        vol: f32,
        crossfade: bool,
    },
    LoadStream {
        seq: u64,
        buffer: Arc<StreamBuffer>,
        ext_hint: Option<String>,
        duration: f32,
        vol: f32,
        crossfade: bool,
    },
    Play,
    Pause,
    Stop,
    Seek(f32),
    SetVolume(f32),
    SetOutputDevice(Option<String>),
}

// ============================================================================
// Прогрессивный потоковый буфер для мгновенного старта треков
// ============================================================================

struct StreamBufInner {
    data: Vec<u8>,
    total_len: Option<u64>,
    finished: bool,
    failed: Option<String>,
}

pub struct StreamBuffer {
    inner: Mutex<StreamBufInner>,
    cv: Condvar,
    cancelled: AtomicBool,
}

impl StreamBuffer {
    pub fn new(total_len: Option<u64>) -> Arc<Self> {
        let cap = total_len
            .map(|n| (n as usize).min(12 * 1024 * 1024))
            .unwrap_or(256 * 1024);
        Arc::new(Self {
            inner: Mutex::new(StreamBufInner {
                data: Vec::with_capacity(cap),
                total_len,
                finished: false,
                failed: None,
            }),
            cv: Condvar::new(),
            cancelled: AtomicBool::new(false),
        })
    }

    pub fn set_total_len(&self, total: Option<u64>) {
        if let Ok(mut g) = self.inner.lock() {
            g.total_len = total;
            if let Some(n) = total {
                let target = (n as usize).min(16 * 1024 * 1024);
                let cur_len = g.data.len();
                if target > g.data.capacity() && target > cur_len {
                    g.data.reserve_exact(target - cur_len);
                }
            }
            self.cv.notify_all();
        }
    }

    pub fn push(&self, chunk: &[u8]) {
        if chunk.is_empty() || self.is_cancelled() {
            return;
        }
        if let Ok(mut g) = self.inner.lock() {
            if self.is_cancelled() {
                return;
            }
            g.data.extend_from_slice(chunk);
            self.cv.notify_all();
        }
    }

    pub fn finish(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.total_len = Some(g.data.len() as u64);
            g.finished = true;
            g.data.shrink_to_fit();
            self.cv.notify_all();
        }
    }

    pub fn fail(&self, err: String) {
        if let Ok(mut g) = self.inner.lock() {
            g.failed = Some(err);
            g.finished = true;
            self.cv.notify_all();
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut g) = self.inner.lock() {
            g.data.clear();
            g.data.shrink_to_fit();
        }
        self.cv.notify_all();
    }

    #[inline]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn buffered_len(&self) -> usize {
        self.inner.lock().map(|g| g.data.len()).unwrap_or(0)
    }

    pub fn peek_head(&self) -> Vec<u8> {
        self.inner
            .lock()
            .map(|g| g.data[..g.data.len().min(16)].to_vec())
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    /// Zero-copy запись завершённого стрима в дисковый кэш (без клонирования 5–15 МБ в RAM!)
    pub fn save_to_cache_if_finished(&self, track_id: &str, max_bytes: usize) {
        if track_id.starts_with("local::") || self.is_cancelled() {
            return;
        }
        let safe_id: String = track_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if safe_id.is_empty() {
            return;
        }
        let dir = audio_cache_dir();
        let tmp_p = dir.join(format!("{}.tmp", safe_id));
        let final_p = dir.join(format!("{}.audio", safe_id));

        let wrote_ok = {
            let Ok(g) = self.inner.lock() else { return };
            if !g.finished
                || g.failed.is_some()
                || self.is_cancelled()
                || g.data.len() < 16_384
                || g.data.len() > max_bytes
                || !has_valid_audio_magic(&g.data)
            {
                return;
            }
            fs::write(&tmp_p, &g.data).is_ok()
        };

        if wrote_ok {
            let _ = fs::rename(&tmp_p, &final_p);
            enforce_cache_limit(&dir);
        } else {
            let _ = fs::remove_file(&tmp_p);
        }
    }

    pub fn take_error(&self) -> Option<String> {
        self.inner.lock().ok().and_then(|g| g.failed.clone())
    }

    pub fn is_finished(&self) -> bool {
        self.inner.lock().map(|g| g.finished).unwrap_or(false)
    }

    pub fn total_len(&self) -> Option<u64> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.total_len.or_else(|| if g.finished { Some(g.data.len() as u64) } else { None }))
    }

    pub fn wait_until_finished(&self, max_wait: Duration) -> bool {
        let Ok(mut g) = self.inner.lock() else { return false };
        let start = Instant::now();
        while !g.finished && !self.is_cancelled() {
            if start.elapsed() >= max_wait {
                break;
            }
            let Ok((ng, _)) = self.cv.wait_timeout(g, Duration::from_millis(80)) else {
                return false;
            };
            g = ng;
        }
        g.finished && g.failed.is_none() && !self.is_cancelled()
    }
}

struct StreamingMediaSource {
    buf: Arc<StreamBuffer>,
    pos: usize,
    seekable: bool,
}

impl StreamingMediaSource {
    fn new(buf: Arc<StreamBuffer>, seekable: bool) -> Self {
        Self { buf, pos: 0, seekable }
    }
}

impl Read for StreamingMediaSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.buf.is_cancelled() {
            return Ok(0);
        }
        let mut g = self
            .buf
            .inner
            .lock()
            .map_err(|_| io::Error::new(io::ErrorKind::Other, "stream lock"))?;
        let wait_start = Instant::now();

        while self.pos >= g.data.len() {
            if self.buf.is_cancelled() {
                return Ok(0);
            }
            if let Some(err) = &g.failed {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, err.clone()));
            }
            if g.finished {
                return Ok(0);
            }
            if wait_start.elapsed() >= Duration::from_secs(20) {
                g.failed = Some("Таймаут загрузки аудиопотока".into());
                g.finished = true;
                return Err(io::Error::new(io::ErrorKind::TimedOut, "stream read timeout"));
            }
            let (ng, _) = self
                .buf
                .cv
                .wait_timeout(g, Duration::from_millis(80))
                .map_err(|_| io::Error::new(io::ErrorKind::Other, "stream cv"))?;
            g = ng;
        }

        let avail = g.data.len() - self.pos;
        let n = out.len().min(avail);
        out[..n].copy_from_slice(&g.data[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl Seek for StreamingMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let mut g = self
            .buf
            .inner
            .lock()
            .map_err(|_| io::Error::new(io::ErrorKind::Other, "seek lock"))?;

        let target: i64 = match pos {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(off) => (self.pos as i64).saturating_add(off),
            SeekFrom::End(off) => {
                let wait_start = Instant::now();
                while g.total_len.is_none() && !g.finished && !self.buf.is_cancelled() {
                    if wait_start.elapsed() >= Duration::from_secs(15) {
                        break;
                    }
                    let (ng, _) = self
                        .buf
                        .cv
                        .wait_timeout(g, Duration::from_millis(80))
                        .map_err(|_| io::Error::new(io::ErrorKind::Other, "seek cv"))?;
                    g = ng;
                }
                let known = g.total_len.unwrap_or(g.data.len() as u64) as i64;
                known.saturating_add(off)
            }
        };

        if target < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        let target_u = target as usize;
        let wait_start = Instant::now();
        while target_u > g.data.len() && !g.finished && !self.buf.is_cancelled() {
            if wait_start.elapsed() >= Duration::from_secs(15) {
                break;
            }
            let (ng, _) = self
                .buf
                .cv
                .wait_timeout(g, Duration::from_millis(80))
                .map_err(|_| io::Error::new(io::ErrorKind::Other, "seek wait"))?;
            g = ng;
        }

        self.pos = target_u.min(g.data.len());
        Ok(self.pos as u64)
    }
}

impl MediaSource for StreamingMediaSource {
    fn is_seekable(&self) -> bool {
        self.seekable
    }
    fn byte_len(&self) -> Option<u64> {
        if !self.seekable {
            return None;
        }
        self.buf
            .inner
            .lock()
            .ok()
            .and_then(|g| g.total_len.or_else(|| if g.finished { Some(g.data.len() as u64) } else { None }))
    }
}

struct MemMediaSource {
    data: Arc<Vec<u8>>,
    pos: usize,
}

impl MemMediaSource {
    fn new(data: Arc<Vec<u8>>) -> Self {
        Self { data, pos: 0 }
    }
}

impl Read for MemMediaSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let slice = self.data.as_slice();
        if self.pos >= slice.len() {
            return Ok(0);
        }
        let n = buf.len().min(slice.len() - self.pos);
        buf[..n].copy_from_slice(&slice[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl Seek for MemMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let len = self.data.len() as i64;
        let next: i64 = match pos {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(off) => len.saturating_add(off),
            SeekFrom::Current(off) => (self.pos as i64).saturating_add(off),
        };
        if next < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        self.pos = (next as usize).min(self.data.len());
        Ok(self.pos as u64)
    }
}

impl MediaSource for MemMediaSource {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.data.len() as u64)
    }
}

pub struct SymphoniaSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn SymphDecoder>,
    track_id: u32,
    channels: u16,
    sample_rate: u32,
    total_dur: Option<Duration>,
    buf: Vec<i16>,
    buf_pos: usize,
    sample_buf: Option<SampleBuffer<i16>>,
    sample_buf_meta: (u64, u32, usize),
    stream_origin: Option<(Arc<StreamBuffer>, Option<String>)>,
}

fn hint_from_magic(head: &[u8]) -> Hint {
    let mut hint = Hint::new();
    if head.len() >= 12 {
        if &head[4..8] == b"ftyp" {
            hint.with_extension("m4a");
        } else if head.starts_with(b"ID3") {
            hint.with_extension("mp3");
        } else if head.starts_with(b"fLaC") {
            hint.with_extension("flac");
        } else if head.starts_with(b"OggS") {
            hint.with_extension("ogg");
        } else if head.starts_with(b"RIFF") {
            hint.with_extension("wav");
        } else if head[0] == 0xFF && (head[1] & 0xF6) == 0xF0 {
            hint.with_extension("aac");
        } else if head[0] == 0xFF && (head[1] & 0xE0) == 0xE0 {
            hint.with_extension("mp3");
        }
    }
    hint
}

impl SymphoniaSource {
    fn from_media(source: Box<dyn MediaSource>, hint: Hint) -> Result<Self, String> {
        let mss = MediaSourceStream::new(source, Default::default());
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions {
                    enable_gapless: true,
                    ..Default::default()
                },
                &MetadataOptions::default(),
            )
            .map_err(|e| format!("probe: {}", e))?;

        let format = probed.format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| "Аудиодорожка не найдена".to_string())?;

        let track_id = track.id;
        let codec_params = track.codec_params.clone();
        let channels = codec_params.channels.map(|c| c.count() as u16).unwrap_or(2);
        let sample_rate = codec_params.sample_rate.unwrap_or(44_100);
        let total_dur = match (codec_params.n_frames, codec_params.sample_rate) {
            (Some(nf), Some(sr)) if sr > 0 => Some(Duration::from_secs_f64(nf as f64 / sr as f64)),
            _ => None,
        };

        let decoder = symphonia::default::get_codecs()
            .make(&codec_params, &DecoderOptions::default())
            .map_err(|e| format!("codec: {}", e))?;

        let mut s = Self {
            format,
            decoder,
            track_id,
            channels,
            sample_rate,
            total_dur,
            buf: Vec::new(),
            buf_pos: 0,
            sample_buf: None,
            sample_buf_meta: (0, 0, 0),
            stream_origin: None,
        };
        if !s.decode_next_packet() {
            return Err("Не удалось декодировать аудиофрейм".into());
        }
        Ok(s)
    }

    pub fn from_bytes(bytes: Arc<Vec<u8>>) -> Result<Self, String> {
        let hint = hint_from_magic(bytes.as_slice());
        Self::from_media(Box::new(MemMediaSource::new(bytes)), hint)
    }

    fn build_stream_hint(buffer: &Arc<StreamBuffer>, ext_hint: Option<&str>) -> Hint {
        let head = buffer.peek_head();
        let mut hint = hint_from_magic(&head);
        if let Some(ext) = ext_hint {
            let low = ext.to_ascii_lowercase();
            if matches!(low.as_str(), "mp3" | "m4a" | "aac" | "flac" | "ogg" | "wav" | "mp4") {
                hint.with_extension(&low);
            }
        }
        hint
    }

    pub fn from_stream(buffer: Arc<StreamBuffer>, ext_hint: Option<&str>) -> Result<Self, String> {
        let ext_owned = ext_hint.map(|s| s.to_string());
        let hint = Self::build_stream_hint(&buffer, ext_hint);

        // 1. Если буфер уже полностью загружен — сразу открываем в seekable-режиме (0 задержки + полная перемотка).
        //    Пока идёт живой стрим — открываем в честном non-seekable режиме, чтобы Symphonia не делала SeekFrom::End
        //    и не падала с "probe: seek error: stream is not seekable" и не ждала конца файла!
        let t_probe = Instant::now();
        let init_seekable = buffer.is_finished();
        match Self::from_media(Box::new(StreamingMediaSource::new(Arc::clone(&buffer), init_seekable)), hint) {
            Ok(mut src) => {
                crate::models::dev_log(
                    "AUDIO",
                    format!(
                        "probe OK in {}ms (seekable={}, ext={:?}, buf={}KB)",
                        t_probe.elapsed().as_millis(),
                        init_seekable,
                        ext_owned,
                        buffer.buffered_len() / 1024
                    ),
                );
                src.stream_origin = Some((buffer, ext_owned));
                return Ok(src);
            }
            Err(first_err) => {
                crate::models::dev_log(
                    "AUDIO",
                    format!(
                        "probe retry after {}ms (err={}, buf={}KB)",
                        t_probe.elapsed().as_millis(),
                        first_err,
                        buffer.buffered_len() / 1024
                    ),
                );
                if init_seekable || buffer.is_cancelled() {
                    return Err(first_err);
                }
                // 2. Редкий случай (не-faststart MP4 или контейнер, требующий seek при probe):
                //    если размер известен — пробуем seekable сразу, иначе ждём завершения буфера и открываем seekable.
                if buffer.total_len().is_some() {
                    let hint2 = Self::build_stream_hint(&buffer, ext_owned.as_deref());
                    if let Ok(mut src) = Self::from_media(Box::new(StreamingMediaSource::new(Arc::clone(&buffer), true)), hint2) {
                        src.stream_origin = Some((buffer, ext_owned));
                        return Ok(src);
                    }
                }
                if buffer.wait_until_finished(Duration::from_secs(20)) {
                    let hint3 = Self::build_stream_hint(&buffer, ext_owned.as_deref());
                    let mut src = Self::from_media(Box::new(StreamingMediaSource::new(Arc::clone(&buffer), true)), hint3)?;
                    src.stream_origin = Some((buffer, ext_owned));
                    return Ok(src);
                }
                Err(first_err)
            }
        }
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        let mut f = fs::File::open(path).map_err(|e| format!("open: {}", e))?;
        let mut head = [0u8; 16];
        let n = f.read(&mut head).unwrap_or(0);
        let _ = f.seek(SeekFrom::Start(0));
        let mut hint = hint_from_magic(&head[..n]);
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let low = ext.to_ascii_lowercase();
            if matches!(low.as_str(), "mp3" | "m4a" | "aac" | "flac" | "ogg" | "wav" | "mp4") {
                hint.with_extension(&low);
            }
        }
        Self::from_media(Box::new(f), hint)
    }

    fn decode_next_packet(&mut self) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymphError::IoError(e)) if e.kind() == io::ErrorKind::UnexpectedEof => {
                    return false;
                }
                Err(SymphError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(_) => return false,
            };

            if packet.track_id() != self.track_id {
                continue;
            }

            match self.decoder.decode(&packet) {
                Ok(audio_buf) => {
                    if audio_buf.frames() == 0 {
                        continue;
                    }
                    let spec = *audio_buf.spec();
                    let cap_frames = audio_buf.capacity() as u64;
                    let ch_cnt = spec.channels.count();
                    self.channels = (ch_cnt as u16).max(1);
                    self.sample_rate = spec.rate.max(8_000);
                    if self.sample_buf.is_none()
                        || self.sample_buf_meta.0 < cap_frames
                        || self.sample_buf_meta.1 != spec.rate
                        || self.sample_buf_meta.2 != ch_cnt
                    {
                        self.sample_buf = Some(SampleBuffer::<i16>::new(cap_frames, spec));
                        self.sample_buf_meta = (cap_frames, spec.rate, ch_cnt);
                    }
                    if let Some(sb) = self.sample_buf.as_mut() {
                        sb.copy_interleaved_ref(audio_buf);
                        self.buf.clear();
                        self.buf.extend_from_slice(sb.samples());
                    }
                    self.buf_pos = 0;
                    if !self.buf.is_empty() {
                        return true;
                    }
                }
                Err(SymphError::DecodeError(_)) => continue,
                Err(SymphError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(_) => return false,
            }
        }
    }
}

impl Iterator for SymphoniaSource {
    type Item = i16;

    #[inline]
    fn next(&mut self) -> Option<i16> {
        if self.buf_pos >= self.buf.len() {
            if !self.decode_next_packet() {
                return None;
            }
        }
        let sample = self.buf[self.buf_pos];
        self.buf_pos += 1;
        Some(sample)
    }
}

impl Source for SymphoniaSource {
    #[inline]
    fn current_frame_len(&self) -> Option<usize> {
        let rem = self.buf.len().saturating_sub(self.buf_pos);
        if rem > 0 { Some(rem) } else { None }
    }

    #[inline]
    fn channels(&self) -> u16 {
        self.channels
    }

    #[inline]
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.total_dur
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        let time = Time::new(pos.as_secs(), pos.subsec_nanos() as f64 / 1_000_000_000.0);
        if self
            .format
            .seek(
                SeekMode::Coarse,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .is_ok()
        {
            self.decoder.reset();
            self.buf.clear();
            self.buf_pos = 0;
            return Ok(());
        }

        // Если стрим стартовал в мгновенном non-seekable режиме, а теперь буфер готов (или известен total_len) —
        // незаметно апгрейдим формат-ридер до seekable и перематываем на нужную секунду!
        if let Some((buf, ext_opt)) = self.stream_origin.clone() {
            if buf.is_finished() || buf.total_len().is_some() {
                let hint = Self::build_stream_hint(&buf, ext_opt.as_deref());
                if let Ok(mut upgraded) =
                    Self::from_media(Box::new(StreamingMediaSource::new(Arc::clone(&buf), true)), hint)
                {
                    if upgraded
                        .format
                        .seek(
                            SeekMode::Coarse,
                            SeekTo::Time {
                                time,
                                track_id: Some(upgraded.track_id),
                            },
                        )
                        .is_ok()
                    {
                        upgraded.decoder.reset();
                        upgraded.buf.clear();
                        upgraded.buf_pos = 0;
                        self.format = upgraded.format;
                        self.decoder = upgraded.decoder;
                        self.track_id = upgraded.track_id;
                        self.channels = upgraded.channels;
                        self.sample_rate = upgraded.sample_rate;
                        self.total_dur = upgraded.total_dur;
                        self.buf.clear();
                        self.buf_pos = 0;
                        return Ok(());
                    }
                }
            }
        }

        Err(rodio::source::SeekError::NotSupported {
            underlying_source: "SymphoniaSource",
        })
    }
}

pub fn verify_decodable_bytes(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let head = if bytes.len() >= 12 {
        format!(
            "{:02x}{:02x}{:02x}{:02x}_{:02x}{:02x}{:02x}{:02x}",
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]
        )
    } else {
        "short".to_string()
    };
    let arc = Arc::new(bytes);
    let check = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        SymphoniaSource::from_bytes(Arc::clone(&arc))
    }));
    match check {
        Ok(Ok(_)) => Ok(Arc::try_unwrap(arc).unwrap_or_else(|a| (*a).clone())),
        Ok(Err(e)) => Err(format!("DEC({}:{})", head, e)),
        Err(_) => Err(format!("DEC({}:panic)", head)),
    }
}

// ============================================================================
// Общее состояние аудиодвижка (DSP-параметры, позиция, бит, 24-полосный FFT)
// ============================================================================

#[derive(Clone, Copy)]
pub struct DspParams {
    pub eq: EqSettings,
    pub normalize: bool,
    pub vibe: VibeSettings,
}

impl Default for DspParams {
    fn default() -> Self {
        Self {
            eq: EqSettings::default(),
            normalize: false,
            vibe: VibeSettings::default(),
        }
    }
}

fn audio_epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

pub struct SharedAudioState {
    pos_sec_bits: AtomicU32,
    pos_ts_us: AtomicU64,
    pub playing: AtomicBool,
    pub active_seq: AtomicU64,
    pub finished_seq: AtomicU64,
    pub detected_duration_bits: AtomicU32,
    pub beat_energy: AtomicU32,
    pub sub_bass_energy: AtomicU32,
    pub fft_bands: [AtomicU32; FFT_BANDS],
    pub fft_active: AtomicBool,
    pub beat_active: AtomicBool,
    pub speed_bits: AtomicU32,
    pub dsp_params: RwLock<DspParams>,
    pub dsp_version: AtomicU64,
    pub last_error: Mutex<Option<(u64, String)>>,
}

impl SharedAudioState {
    #[inline]
    pub fn read_detected_duration(&self) -> f32 {
        f32::from_bits(self.detected_duration_bits.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn read_beat(&self) -> f32 {
        f32::from_bits(self.beat_energy.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn read_sub_bass(&self) -> f32 {
        f32::from_bits(self.sub_bass_energy.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn read_fft(&self, out: &mut [f32; FFT_BANDS]) {
        for i in 0..FFT_BANDS {
            out[i] = f32::from_bits(self.fft_bands[i].load(Ordering::Relaxed));
        }
    }

    #[inline]
    pub fn clear_fft(&self) {
        let zero = 0.0_f32.to_bits();
        for b in &self.fft_bands {
            b.store(zero, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn set_fft_active(&self, active: bool) {
        self.fft_active.store(active, Ordering::Relaxed);
    }

    #[inline]
    pub fn set_beat_active(&self, active: bool) {
        self.beat_active.store(active, Ordering::Relaxed);
    }

    #[inline]
    pub fn current_speed(&self) -> f32 {
        f32::from_bits(self.speed_bits.load(Ordering::Relaxed)).clamp(0.5, 2.0)
    }

    pub fn update_dsp(&self, eq: EqSettings, normalize: bool, vibe: VibeSettings) {
        let spd = vibe.speed.clamp(0.65, 1.45);
        self.speed_bits.store(spd.to_bits(), Ordering::Relaxed);
        if let Ok(mut g) = self.dsp_params.write() {
            g.eq = eq;
            g.normalize = normalize;
            g.vibe = vibe;
        }
        self.dsp_version.fetch_add(1, Ordering::Release);
    }

    #[inline]
    pub fn set_pos(&self, sec: f32) {
        let us = audio_epoch().elapsed().as_micros() as u64;
        self.pos_sec_bits.store(sec.max(0.0).to_bits(), Ordering::Relaxed);
        self.pos_ts_us.store(us, Ordering::Release);
    }

    #[inline]
    pub fn interpolated_pos(&self) -> f32 {
        let ts_us = self.pos_ts_us.load(Ordering::Acquire);
        let base = f32::from_bits(self.pos_sec_bits.load(Ordering::Relaxed));
        if self.playing.load(Ordering::Relaxed) {
            let now_us = audio_epoch().elapsed().as_micros() as u64;
            let el = (now_us.saturating_sub(ts_us) as f32) * 1e-6;
            base + el.min(0.18) * self.current_speed()
        } else {
            base
        }
    }

    #[inline]
    pub fn set_error(&self, seq: u64, msg: String) {
        if let Ok(mut e) = self.last_error.lock() {
            *e = Some((seq, msg));
        }
    }

    #[inline]
    pub fn take_error(&self) -> Option<(u64, String)> {
        self.last_error.lock().ok().and_then(|mut e| e.take())
    }
}

// ============================================================================
// DSP-движок: Varispeed + 10-полосный EQ + Freeverb + Lo-Fi + 8D + LUFS + FFT
// ============================================================================

#[derive(Clone, Copy, Default)]
struct BiquadStereo {
    active: bool,
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1_l: f64,
    z2_l: f64,
    z1_r: f64,
    z2_r: f64,
}

impl BiquadStereo {
    fn set_peaking(&mut self, sr: f64, freq: f64, q: f64, gain_db: f64) {
        if gain_db.abs() < 0.05 || freq >= sr * 0.48 {
            self.active = false;
            return;
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * freq / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = (-2.0 * cos_w0) / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha / a) / a0;
        self.active = true;
    }

    fn set_lowpass(&mut self, sr: f64, cutoff_hz: f64, q: f64) {
        let fc = cutoff_hz.clamp(120.0, sr * 0.45);
        let w0 = 2.0 * std::f64::consts::PI * fc / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 - cos_w0) * 0.5) / a0;
        self.b1 = (1.0 - cos_w0) / a0;
        self.b2 = ((1.0 - cos_w0) * 0.5) / a0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
        self.active = true;
    }

    fn set_low_shelf(&mut self, sr: f64, freq: f64, slope: f64, gain_db: f64) {
        if gain_db.abs() < 0.05 || freq >= sr * 0.45 {
            self.active = false;
            return;
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * freq / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * (((a + 1.0 / a) * (1.0 / slope.max(0.2) - 1.0) + 2.0).max(0.001)).sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        self.b0 = (a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0;
        self.b1 = (2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0;
        self.b2 = (a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0;
        self.a1 = (-2.0 * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0;
        self.a2 = ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0;
        self.active = true;
    }

    fn reset(&mut self) {
        self.z1_l = 0.0;
        self.z2_l = 0.0;
        self.z1_r = 0.0;
        self.z2_r = 0.0;
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.active {
            return (l, r);
        }
        let xl = l as f64;
        let yl = self.b0 * xl + self.z1_l;
        self.z1_l = self.b1 * xl - self.a1 * yl + self.z2_l;
        self.z2_l = self.b2 * xl - self.a2 * yl;

        let xr = r as f64;
        let yr = self.b0 * xr + self.z1_r;
        self.z1_r = self.b1 * xr - self.a1 * yr + self.z2_r;
        self.z2_r = self.b2 * xr - self.a2 * yr;
        (yl as f32, yr as f32)
    }
}

struct CombFilter {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl CombFilter {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(16)],
            idx: 0,
            filter_store: 0.0,
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.filter_store = 0.0;
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        self.filter_store = out * (1.0 - damp) + self.filter_store * damp;
        self.buf[self.idx] = input + self.filter_store * feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

struct AllpassFilter {
    buf: Vec<f32>,
    idx: usize,
}

impl AllpassFilter {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(16)],
            idx: 0,
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let bufout = self.buf[self.idx];
        let out = -input + bufout;
        self.buf[self.idx] = input + bufout * 0.5;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

struct StereoReverb {
    combs_l: [CombFilter; 4],
    combs_r: [CombFilter; 4],
    allpass_l: [AllpassFilter; 2],
    allpass_r: [AllpassFilter; 2],
}

impl StereoReverb {
    fn new(sr: u32) -> Self {
        let scale = (sr as f32 / 44_100.0).clamp(0.5, 2.5);
        let sc = |n: usize| ((n as f32 * scale) as usize).max(32);
        Self {
            combs_l: [
                CombFilter::new(sc(1116)),
                CombFilter::new(sc(1277)),
                CombFilter::new(sc(1422)),
                CombFilter::new(sc(1617)),
            ],
            combs_r: [
                CombFilter::new(sc(1139)),
                CombFilter::new(sc(1300)),
                CombFilter::new(sc(1445)),
                CombFilter::new(sc(1640)),
            ],
            allpass_l: [AllpassFilter::new(sc(556)), AllpassFilter::new(sc(341))],
            allpass_r: [AllpassFilter::new(sc(579)), AllpassFilter::new(sc(364))],
        }
    }

    fn clear(&mut self) {
        for c in &mut self.combs_l { c.clear(); }
        for c in &mut self.combs_r { c.clear(); }
        for a in &mut self.allpass_l { a.clear(); }
        for a in &mut self.allpass_r { a.clear(); }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32, wet: f32, room: f32) -> (f32, f32) {
        let fb = (0.72 + room.clamp(0.0, 1.0) * 0.22).clamp(0.65, 0.94);
        let damp = 0.38;
        let mono_in = (l + r) * 0.16;

        let mut ol = 0.0_f32;
        let mut or = 0.0_f32;
        for i in 0..4 {
            ol += self.combs_l[i].process(mono_in, fb, damp);
            or += self.combs_r[i].process(mono_in, fb, damp);
        }
        for i in 0..2 {
            ol = self.allpass_l[i].process(ol);
            or = self.allpass_r[i].process(or);
        }
        let dry = 1.0 - wet * 0.35;
        let w = wet * 0.95;
        (l * dry + ol * w, r * dry + or * w)
    }
}

struct FftLut {
    hann: [f32; 512],
    bitrev: [u16; 512],
    stage_sc: [(f32, f32); 9],
    band_scale: [f32; FFT_BANDS],
}

fn fft_lut() -> &'static FftLut {
    static LUT: OnceLock<FftLut> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut hann = [0.0_f32; 512];
        let mut bitrev = [0u16; 512];
        for i in 0..512 {
            hann[i] = 0.5 * (1.0 - (2.0 * PI * i as f32 / 511.0).cos());
            bitrev[i] = ((i.reverse_bits()) >> (usize::BITS - 9)) as u16;
        }
        let mut stage_sc = [(0.0_f32, 1.0_f32); 9];
        for s in 0..9 {
            let len = 2usize << s;
            let ang = -2.0 * PI / len as f32;
            stage_sc[s] = ang.sin_cos();
        }
        let mut band_scale = [0.0_f32; FFT_BANDS];
        for b in 0..FFT_BANDS {
            let tilt = 1.0 + (b as f32 / FFT_BANDS as f32) * 2.1;
            band_scale[b] = (2.0 / 512.0) * 6.5 * tilt;
        }
        FftLut { hann, bitrev, stage_sc, band_scale }
    })
}

/// Быстрый 512-точечный radix-2 FFT на предвычисленных LUT (0 аллокаций, 24 sqrt вместо 249)
fn compute_fft_24_bands(samples: &[f32; 512], out: &mut [f32; FFT_BANDS]) {
    const N: usize = 512;
    let lut = fft_lut();
    let mut re = [0.0_f32; N];
    let mut im = [0.0_f32; N];

    for i in 0..N {
        re[lut.bitrev[i] as usize] = samples[i] * lut.hann[i];
    }

    for s in 0..9 {
        let len = 2usize << s;
        let half = len >> 1;
        let (w_sin, w_cos) = lut.stage_sc[s];
        let mut i = 0usize;
        while i < N {
            let mut wr = 1.0_f32;
            let mut wi = 0.0_f32;
            for j in 0..half {
                let u_r = re[i + j];
                let u_i = im[i + j];
                let v_r = re[i + j + half] * wr - im[i + j + half] * wi;
                let v_i = re[i + j + half] * wi + im[i + j + half] * wr;
                re[i + j] = u_r + v_r;
                im[i + j] = u_i + v_i;
                re[i + j + half] = u_r - v_r;
                im[i + j + half] = u_i - v_i;
                let next_wr = wr * w_cos - wi * w_sin;
                wi = wr * w_sin + wi * w_cos;
                wr = next_wr;
            }
            i += len;
        }
    }

    const EDGES: [usize; FFT_BANDS + 1] = [
        1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 19, 24, 30, 38, 47, 58, 71, 87, 106, 128, 152, 176, 200,
        224, 250,
    ];

    for b in 0..FFT_BANDS {
        let lo = EDGES[b];
        let hi = EDGES[b + 1].max(lo + 1);
        let mut peak_sq = 0.0_f32;
        for k in lo..hi {
            let mag_sq = re[k] * re[k] + im[k] * im[k];
            if mag_sq > peak_sq {
                peak_sq = mag_sq;
            }
        }
        let scaled = ((peak_sq.sqrt() * lut.band_scale[b]).ln_1p() * (1.0 / 2.25)).clamp(0.0, 1.0);
        out[b] = scaled;
    }
}

#[inline]
fn soft_clip(x: f32) -> f32 {
    if x.abs() <= 0.88 {
        x
    } else {
        let s = x.signum();
        let excess = x.abs() - 0.88;
        s * (0.88 + 0.115 * (excess / (0.115 + excess)))
    }
}

struct OstinatoDspSource<I> {
    inner: I,
    in_channels: u16,
    sample_rate: u32,
    seq: u64,
    state: Arc<SharedAudioState>,
    seen_dsp_ver: u64,
    params: DspParams,

    // Varispeed
    prev_l: f32,
    prev_r: f32,
    curr_l: f32,
    curr_r: f32,
    frac_pos: f64,
    cur_speed: f64,
    eof: bool,
    source_frames: u64,
    out_frames: u64,
    pending_r: Option<i16>,

    // 10-band EQ, Bass Boost Low-Shelf & Muffled/Lo-Fi filter
    eq_filters: [BiquadStereo; 10],
    eq_any_active: bool,
    bass_shelf: BiquadStereo,
    bass_trim: f32,
    tone_lp: BiquadStereo,
    lofi_drive: f32,
    lofi_inv_tanh: f32,
    reverb: Option<StereoReverb>,
    spatial_phase: f32,
    rng_state: u32,

    // Loudness Normalization (AGC)
    norm_hp_l: f32,
    norm_hp_r: f32,
    norm_prev_l: f32,
    norm_prev_r: f32,
    norm_rms_sq: f32,
    norm_gain: f32,
    norm_target_gain: f32,

    // Bass Beat + Live FFT
    is_primary_cached: bool,
    fft_active_cached: bool,
    beat_active_cached: bool,
    lp_bass: f32,
    env_fast: f32,
    env_slow: f32,
    lp_sub1: f32,
    lp_sub2: f32,
    sub_env: f32,
    fft_buf: [f32; 512],
    fft_idx: usize,
    fft_tick: u32,
}

impl<I: Source<Item = i16>> OstinatoDspSource<I> {
    fn new(mut inner: I, seq: u64, state: Arc<SharedAudioState>) -> Self {
        let in_channels = inner.channels().max(1);
        let sample_rate = inner.sample_rate().max(8_000);
        let (fl, fr) = Self::pull_stereo_from(&mut inner, in_channels).unwrap_or((0.0, 0.0));
        let (sl, sr) = Self::pull_stereo_from(&mut inner, in_channels).unwrap_or((fl, fr));

        let mut me = Self {
            inner,
            in_channels,
            sample_rate,
            seq,
            state,
            seen_dsp_ver: u64::MAX,
            params: DspParams::default(),
            prev_l: fl,
            prev_r: fr,
            curr_l: sl,
            curr_r: sr,
            frac_pos: 0.0,
            cur_speed: 1.0,
            eof: false,
            source_frames: 0,
            out_frames: 0,
            pending_r: None,
            eq_filters: [BiquadStereo::default(); 10],
            eq_any_active: false,
            bass_shelf: BiquadStereo::default(),
            bass_trim: 1.0,
            tone_lp: BiquadStereo::default(),
            lofi_drive: 1.0,
            lofi_inv_tanh: 1.0,
            reverb: None,
            spatial_phase: 0.0,
            rng_state: 0x1357_9BDF,
            norm_hp_l: 0.0,
            norm_hp_r: 0.0,
            norm_prev_l: 0.0,
            norm_prev_r: 0.0,
            norm_rms_sq: 0.036,
            norm_gain: 1.0,
            norm_target_gain: 1.0,
            is_primary_cached: true,
            fft_active_cached: false,
            beat_active_cached: true,
            lp_bass: 0.0,
            env_fast: 0.0,
            env_slow: 0.005,
            lp_sub1: 0.0,
            lp_sub2: 0.0,
            sub_env: 0.0,
            fft_buf: [0.0; 512],
            fft_idx: 0,
            fft_tick: 0,
        };
        me.sync_dsp_params();
        me.cur_speed = me.params.vibe.speed.clamp(0.65, 1.45) as f64;
        me
    }

    #[inline]
    fn pull_stereo_from(inner: &mut I, ch: u16) -> Option<(f32, f32)> {
        let s0 = inner.next()?;
        let l = (s0 as f32) * (1.0 / 32768.0);
        if ch == 1 {
            return Some((l, l));
        }
        let s1 = inner.next().unwrap_or(s0);
        let r = (s1 as f32) * (1.0 / 32768.0);
        for _ in 2..ch {
            let _ = inner.next();
        }
        Some((l, r))
    }

    fn sync_dsp_params(&mut self) {
        let ver = self.state.dsp_version.load(Ordering::Acquire);
        if ver == self.seen_dsp_ver {
            return;
        }
        self.seen_dsp_ver = ver;
        if let Ok(g) = self.state.dsp_params.read() {
            self.params = *g;
        }
        let sr = self.sample_rate as f64;
        let mut any_eq = false;
        for i in 0..10 {
            let gain = if self.params.eq.enabled {
                self.params.eq.bands[i].clamp(-12.0, 12.0) as f64
            } else {
                0.0
            };
            self.eq_filters[i].set_peaking(sr, EQ_FREQS[i], 1.41, gain);
            any_eq |= self.eq_filters[i].active;
        }
        self.eq_any_active = any_eq;
        let bb = self.params.vibe.bass_boost.clamp(0.0, 1.0);
        if bb > 0.01 {
            self.bass_shelf.set_low_shelf(sr, 68.0, 0.78, (bb as f64) * 9.5);
            self.bass_trim = (1.0 - bb * 0.24).clamp(0.70, 1.0);
        } else {
            self.bass_shelf.active = false;
            self.bass_trim = 1.0;
        }
        let muf = self.params.vibe.muffled.clamp(0.0, 1.0);
        let lofi = self.params.vibe.lofi.clamp(0.0, 1.0);
        if muf > 0.01 || lofi > 0.01 {
            let fc_muf = 16_000.0 * (460.0 / 16_000.0_f64).powf(muf as f64);
            let fc_lofi = 16_000.0 * (4_200.0 / 16_000.0_f64).powf(lofi as f64);
            let fc = fc_muf.min(fc_lofi);
            self.tone_lp.set_lowpass(sr, fc, 0.72);
        } else {
            self.tone_lp.active = false;
        }
        if lofi > 0.01 {
            self.lofi_drive = 1.0 + lofi * 1.15;
            self.lofi_inv_tanh = 1.0 / self.lofi_drive.tanh();
        } else {
            self.lofi_drive = 1.0;
            self.lofi_inv_tanh = 1.0;
        }
    }

    #[inline]
    fn fast_rand_signed(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        ((x as i32) as f32) * (1.0 / 2_147_483_648.0)
    }

    fn next_stereo_frame(&mut self) -> Option<(i16, i16)> {
        if self.eof {
            return None;
        }
        if (self.out_frames & 255) == 0 {
            self.sync_dsp_params();
            self.is_primary_cached = self.state.active_seq.load(Ordering::Relaxed) == self.seq;
            self.fft_active_cached = self.state.fft_active.load(Ordering::Relaxed);
            self.beat_active_cached = self.state.beat_active.load(Ordering::Relaxed);
        }
        self.out_frames = self.out_frames.wrapping_add(1);

        // 1. Varispeed (быстрая ветка при 1.0x без лишней интерполяции)
        let target_spd = self.params.vibe.speed.clamp(0.65, 1.45) as f64;
        let (mut l, mut r) = if (target_spd - 1.0).abs() < 1e-5
            && (self.cur_speed - 1.0).abs() < 1e-5
            && self.frac_pos < 1e-6
        {
            let out = (self.prev_l, self.prev_r);
            self.prev_l = self.curr_l;
            self.prev_r = self.curr_r;
            match Self::pull_stereo_from(&mut self.inner, self.in_channels) {
                Some((nl, nr)) => {
                    self.curr_l = nl;
                    self.curr_r = nr;
                    self.source_frames = self.source_frames.wrapping_add(1);
                }
                None => {
                    self.eof = true;
                }
            }
            out
        } else {
            self.cur_speed += (target_spd - self.cur_speed) * 0.004;
            let t = self.frac_pos as f32;
            let out = (
                self.prev_l + (self.curr_l - self.prev_l) * t,
                self.prev_r + (self.curr_r - self.prev_r) * t,
            );
            self.frac_pos += self.cur_speed;
            while self.frac_pos >= 1.0 {
                self.frac_pos -= 1.0;
                self.prev_l = self.curr_l;
                self.prev_r = self.curr_r;
                match Self::pull_stereo_from(&mut self.inner, self.in_channels) {
                    Some((nl, nr)) => {
                        self.curr_l = nl;
                        self.curr_r = nr;
                        self.source_frames = self.source_frames.wrapping_add(1);
                    }
                    None => {
                        self.eof = true;
                        break;
                    }
                }
            }
            out
        };

        // 2. 10-полосный эквалайзер (пропускаем цикл целиком, если все полосы в нуле)
        if self.eq_any_active {
            for f in &mut self.eq_filters {
                if f.active {
                    let (nl, nr) = f.process(l, r);
                    l = nl;
                    r = nr;
                }
            }
        }

        // 2.5. Чистый музыкальный Low-Shelf Bass Boost (68 Гц)
        if self.bass_shelf.active {
            let (bl, br) = self.bass_shelf.process(l * self.bass_trim, r * self.bass_trim);
            l = bl;
            r = br;
        }

        // 3. Vibe-эффекты: Muffled / Lo-Fi / 8D Spatial / Freeverb Reverb
        if self.tone_lp.active {
            let (nl, nr) = self.tone_lp.process(l, r);
            l = nl;
            r = nr;
        }
        let lofi = self.params.vibe.lofi.clamp(0.0, 1.0);
        if lofi > 0.01 {
            // Тёплая плёночная сатурация + деликатный виниловый треск (предвычисленный inv_tanh)
            let drive = self.lofi_drive;
            let inv_drive_tanh = self.lofi_inv_tanh;
            l = (l * drive).tanh() * inv_drive_tanh;
            r = (r * drive).tanh() * inv_drive_tanh;
            let noise = self.fast_rand_signed();
            let hiss = noise * 0.0022 * lofi;
            let pop = if noise.abs() > 0.9985 { noise * 0.055 * lofi } else { 0.0 };
            l += hiss + pop;
            r += hiss - pop * 0.6;
        }

        let sp8d = self.params.vibe.spatial_8d.clamp(0.0, 1.0);
        if sp8d > 0.01 {
            let dt_ang = 2.0 * PI * 0.135 / (self.sample_rate as f32);
            self.spatial_phase += dt_ang;
            if self.spatial_phase >= 2.0 * PI {
                self.spatial_phase -= 2.0 * PI;
            }
            let pan = self.spatial_phase.sin() * sp8d; // -1..+1
            let gl = 0.66 - 0.34 * pan;
            let gr = 0.66 + 0.34 * pan;
            l *= gl;
            r *= gr;
        }

        let rev = self.params.vibe.reverb.clamp(0.0, 1.0);
        if rev > 0.008 {
            let sr = self.sample_rate;
            let reverb = self.reverb.get_or_insert_with(|| StereoReverb::new(sr));
            let (rl, rr) = reverb.process(l, r, rev, self.params.vibe.reverb_room);
            l = rl;
            r = rr;
        }

        // 4. Автовыравнивание громкости (динамическая RMS/LUFS нормализация; sqrt прорежен в 16x)
        if self.params.normalize {
            self.norm_hp_l = 0.985 * (self.norm_hp_l + l - self.norm_prev_l);
            self.norm_hp_r = 0.985 * (self.norm_hp_r + r - self.norm_prev_r);
            self.norm_prev_l = l;
            self.norm_prev_r = r;
            let energy = 0.5 * (self.norm_hp_l * self.norm_hp_l + self.norm_hp_r * self.norm_hp_r);
            self.norm_rms_sq += 0.00035 * (energy - self.norm_rms_sq);
            if (self.out_frames & 15) == 0 {
                let rms = self.norm_rms_sq.sqrt();
                if rms > 0.0045 {
                    self.norm_target_gain = (0.19 / rms).clamp(0.36, 2.30);
                }
            }
            let slew = if self.norm_target_gain < self.norm_gain { 0.00045 } else { 0.00004 };
            self.norm_gain += (self.norm_target_gain - self.norm_gain) * slew;
            l *= self.norm_gain;
            r *= self.norm_gain;
        } else if (self.norm_gain - 1.0).abs() > 1e-4 {
            self.norm_gain += (1.0 - self.norm_gain) * 0.001;
            l *= self.norm_gain;
            r *= self.norm_gain;
        }

        // 5. Мягкий лимитер против клиппинга
        let out_l = soft_clip(l);
        let out_r = soft_clip(r);

        // 6. Пост-DSP анализ позиции, ударного баса, глубокого саб-баса и 24-полосного FFT
        if self.is_primary_cached {
            let mono = (out_l + out_r) * 0.5;
            if self.beat_active_cached {
                self.lp_bass += 0.018 * (mono - self.lp_bass);
                let sq = self.lp_bass * self.lp_bass;
                self.env_fast += 0.014 * (sq - self.env_fast);
                self.env_slow += 0.00045 * (sq - self.env_slow);

                self.lp_sub1 += 0.0095 * (mono - self.lp_sub1);
                self.lp_sub2 += 0.0095 * (self.lp_sub1 - self.lp_sub2);
                let sub_sq = self.lp_sub2 * self.lp_sub2;
                self.sub_env += 0.0022 * (sub_sq - self.sub_env);
            }

            if (self.out_frames & 511) == 0 {
                if self.beat_active_cached {
                    let transient = (self.env_fast / (self.env_slow + 0.00012) - 0.90).max(0.0);
                    let bass_rms = self.env_fast.sqrt();
                    let kick = (transient * 0.86 + bass_rms * 2.60).clamp(0.0, 1.75);
                    let sub_deep = (self.sub_env.sqrt() * 3.85).clamp(0.0, 1.65);
                    self.state.beat_energy.store(kick.to_bits(), Ordering::Relaxed);
                    self.state.sub_bass_energy.store(sub_deep.to_bits(), Ordering::Relaxed);
                }
                let pos_sec = self.source_frames as f32 / self.sample_rate as f32;
                self.state.set_pos(pos_sec);
            }

            if self.fft_active_cached {
                self.fft_buf[self.fft_idx] = mono;
                self.fft_idx = (self.fft_idx + 1) & 511;
                self.fft_tick = self.fft_tick.wrapping_add(1);
                if (self.fft_tick & 1023) == 0 {
                    let mut ordered = [0.0_f32; 512];
                    let split = 512 - self.fft_idx;
                    ordered[..split].copy_from_slice(&self.fft_buf[self.fft_idx..]);
                    ordered[split..].copy_from_slice(&self.fft_buf[..self.fft_idx]);
                    let mut bands = [0.0_f32; FFT_BANDS];
                    compute_fft_24_bands(&ordered, &mut bands);
                    for i in 0..FFT_BANDS {
                        self.state.fft_bands[i].store(bands[i].to_bits(), Ordering::Relaxed);
                    }
                }
            }
        }

        let il = (out_l * 32767.0).clamp(-32768.0, 32767.0) as i16;
        let ir = (out_r * 32767.0).clamp(-32768.0, 32767.0) as i16;
        Some((il, ir))
    }
}

impl<I: Source<Item = i16>> Iterator for OstinatoDspSource<I> {
    type Item = i16;

    #[inline]
    fn next(&mut self) -> Option<i16> {
        if let Some(r) = self.pending_r.take() {
            return Some(r);
        }
        let (l, r) = self.next_stereo_frame()?;
        self.pending_r = Some(r);
        Some(l)
    }
}

impl<I: Source<Item = i16>> Source for OstinatoDspSource<I> {
    #[inline]
    fn current_frame_len(&self) -> Option<usize> {
        None
    }

    #[inline]
    fn channels(&self) -> u16 {
        2
    }

    #[inline]
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        let res = self.inner.try_seek(pos);
        if res.is_ok() {
            self.eof = false;
            self.pending_r = None;
            self.frac_pos = 0.0;
            if let Some(ref mut rev) = self.reverb {
                rev.clear();
            }
            for f in &mut self.eq_filters {
                f.reset();
            }
            self.bass_shelf.reset();
            self.tone_lp.reset();
            self.source_frames = (pos.as_secs_f64() * self.sample_rate as f64) as u64;
            if let Some((fl, fr)) = Self::pull_stereo_from(&mut self.inner, self.in_channels) {
                self.prev_l = fl;
                self.prev_r = fr;
                let (sl, sr) = Self::pull_stereo_from(&mut self.inner, self.in_channels).unwrap_or((fl, fr));
                self.curr_l = sl;
                self.curr_r = sr;
            }
            if self.state.active_seq.load(Ordering::Relaxed) == self.seq {
                self.state.set_pos(pos.as_secs_f32());
            }
        }
        res
    }
}

// ============================================================================
// Устройства вывода звука и поток воспроизведения
// ============================================================================

pub fn list_audio_output_devices() -> Vec<String> {
    let host = rodio::cpal::default_host();
    let mut names = Vec::new();
    if let Ok(devs) = host.output_devices() {
        for d in devs {
            if let Ok(n) = d.name() {
                let clean = n.trim();
                if !clean.is_empty() && !names.iter().any(|x| x == clean) {
                    names.push(clean.to_string());
                }
            }
        }
    }
    names
}

fn open_output_stream(preferred: Option<&str>) -> Option<(OutputStream, OutputStreamHandle)> {
    if let Some(target) = preferred.filter(|s| !s.trim().is_empty()) {
        let host = rodio::cpal::default_host();
        if let Ok(devs) = host.output_devices() {
            for d in devs {
                if d.name().ok().as_deref() == Some(target) {
                    if let Ok(pair) = OutputStream::try_from_device(&d) {
                        return Some(pair);
                    }
                }
            }
        }
    }
    OutputStream::try_default().ok()
}

#[derive(Clone)]
enum ActiveMedia {
    File(PathBuf),
    Bytes(Arc<Vec<u8>>),
    Stream(Arc<StreamBuffer>, Option<String>),
}

impl ActiveMedia {
    fn open_source(&self) -> Result<SymphoniaSource, String> {
        match self {
            Self::File(p) => SymphoniaSource::from_file(p),
            Self::Bytes(b) => SymphoniaSource::from_bytes(Arc::clone(b)),
            Self::Stream(buf, ext) => SymphoniaSource::from_stream(Arc::clone(buf), ext.as_deref()),
        }
    }
}

struct FadingSink {
    sink: Sink,
    elapsed: f32,
    start_vol: f32,
}

pub fn spawn_audio_engine<F: Fn() + Send + Sync + 'static>(
    initial_device: Option<String>,
    on_wake: F,
) -> (Sender<AudioCmd>, Arc<SharedAudioState>) {
    let (tx, rx) = mpsc::channel::<AudioCmd>();
    let state = Arc::new(SharedAudioState {
        pos_sec_bits: AtomicU32::new(0.0_f32.to_bits()),
        pos_ts_us: AtomicU64::new(0),
        playing: AtomicBool::new(false),
        active_seq: AtomicU64::new(0),
        finished_seq: AtomicU64::new(0),
        detected_duration_bits: AtomicU32::new(0.0_f32.to_bits()),
        beat_energy: AtomicU32::new(0.0_f32.to_bits()),
        sub_bass_energy: AtomicU32::new(0.0_f32.to_bits()),
        fft_bands: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
        fft_active: AtomicBool::new(false),
        beat_active: AtomicBool::new(true),
        speed_bits: AtomicU32::new(1.0_f32.to_bits()),
        dsp_params: RwLock::new(DspParams::default()),
        dsp_version: AtomicU64::new(0),
        last_error: Mutex::new(None),
    });
    let st_clone = Arc::clone(&state);

    thread::spawn(move || {
        let mut preferred_dev = initial_device;
        let mut output: Option<(OutputStream, OutputStreamHandle)> =
            open_output_stream(preferred_dev.as_deref());
        let mut sink: Option<Sink> = None;
        let mut active_seq: u64 = 0;
        let mut active_media: Option<ActiveMedia> = None;
        let mut fading_old: Option<FadingSink> = None;
        let mut fade_in_elapsed: Option<f32> = None;
        let mut master_vol: f32 = 0.7;
        let mut last_tick = Instant::now();
        let mut pending: Vec<AudioCmd> = Vec::with_capacity(8);

        loop {
            pending.clear();
            let is_active = st_clone.playing.load(Ordering::Relaxed) || fading_old.is_some();
            if !is_active {
                st_clone.beat_energy.store(0.0_f32.to_bits(), Ordering::Relaxed);
                st_clone.sub_bass_energy.store(0.0_f32.to_bits(), Ordering::Relaxed);
                st_clone.clear_fft();
                match rx.recv() {
                    Ok(first_cmd) => {
                        last_tick = Instant::now();
                        pending.push(first_cmd);
                    }
                    Err(_) => break,
                }
            } else {
                let wait_ms = if fading_old.is_some() || fade_in_elapsed.is_some() { 16 } else { 180 };
                match rx.recv_timeout(Duration::from_millis(wait_ms)) {
                    Ok(cmd) => pending.push(cmd),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            while let Ok(cmd) = rx.try_recv() {
                pending.push(cmd);
            }
            if !pending.is_empty() {
                let last_load_or_stop = pending.iter().rposition(|c| {
                    matches!(
                        c,
                        AudioCmd::LoadBytes { .. }
                            | AudioCmd::LoadFile { .. }
                            | AudioCmd::LoadStream { .. }
                            | AudioCmd::Stop
                    )
                });
                for (i, cmd) in pending.drain(..).enumerate() {
                    if let Some(last_i) = last_load_or_stop {
                        if i < last_i
                            && matches!(
                                cmd,
                                AudioCmd::LoadBytes { .. }
                                    | AudioCmd::LoadFile { .. }
                                    | AudioCmd::LoadStream { .. }
                            )
                        {
                            continue;
                        }
                    }
                    process_audio_cmd(
                        cmd,
                        &mut preferred_dev,
                        &mut output,
                        &mut sink,
                        &mut active_seq,
                        &mut active_media,
                        &mut fading_old,
                        &mut fade_in_elapsed,
                        &mut master_vol,
                        &st_clone,
                    );
                }
            }
            let now = Instant::now();
            let dt = now.duration_since(last_tick).as_secs_f32().min(0.25);
            last_tick = now;

            if let Some(mut old) = fading_old.take() {
                old.elapsed += dt;
                if old.elapsed >= CROSSFADE_SEC || old.sink.empty() {
                    old.sink.stop();
                } else {
                    old.sink.set_volume(
                        old.start_vol * (1.0 - old.elapsed / CROSSFADE_SEC).clamp(0.0, 1.0),
                    );
                    fading_old = Some(old);
                }
            }
            if let Some(el) = fade_in_elapsed {
                let next_el = el + dt;
                if let Some(s) = &sink {
                    if next_el >= CROSSFADE_SEC {
                        s.set_volume(master_vol);
                        fade_in_elapsed = None;
                    } else {
                        s.set_volume(master_vol * (next_el / CROSSFADE_SEC).clamp(0.0, 1.0));
                        fade_in_elapsed = Some(next_el);
                    }
                } else {
                    fade_in_elapsed = None;
                }
            }
            if let Some(s) = &sink {
                if s.empty() && st_clone.playing.load(Ordering::Relaxed) {
                    st_clone.playing.store(false, Ordering::Relaxed);
                    st_clone.beat_energy.store(0.0_f32.to_bits(), Ordering::Relaxed);
                st_clone.sub_bass_energy.store(0.0_f32.to_bits(), Ordering::Relaxed);
                    st_clone.clear_fft();
                    let stream_err = match &active_media {
                        Some(ActiveMedia::Stream(sb, _)) if !sb.is_cancelled() => sb.take_error(),
                        _ => None,
                    };
                    if let Some(err_msg) = stream_err {
                        st_clone.set_error(active_seq, format!("Поток прерван: {}", err_msg));
                    } else {
                        st_clone.finished_seq.store(active_seq, Ordering::SeqCst);
                    }
                    on_wake();
                }
            }
            if st_clone.last_error.lock().map(|g| g.is_some()).unwrap_or(false) {
                on_wake();
            }
        }
    });
    (tx, state)
}

fn create_sink_with_reconnect(
    preferred_dev: Option<&str>,
    output: &mut Option<(OutputStream, OutputStreamHandle)>,
) -> Option<Sink> {
    if let Some((_, handle)) = output.as_ref() {
        if let Ok(s) = Sink::try_new(handle) {
            return Some(s);
        }
    }
    *output = open_output_stream(preferred_dev);
    output.as_ref().and_then(|(_, h)| Sink::try_new(h).ok())
}

fn start_media_on_sink(
    media: ActiveMedia,
    seq: u64,
    vol: f32,
    crossfade: bool,
    start_pos_sec: f32,
    start_paused: bool,
    preferred_dev: Option<&str>,
    output: &mut Option<(OutputStream, OutputStreamHandle)>,
    sink: &mut Option<Sink>,
    active_seq: &mut u64,
    active_media: &mut Option<ActiveMedia>,
    fading_old: &mut Option<FadingSink>,
    fade_in_elapsed: &mut Option<f32>,
    master_vol: &mut f32,
    st: &Arc<SharedAudioState>,
) {
    *master_vol = vol.clamp(0.0, 1.0);
    retire_previous_sink(sink, fading_old, crossfade, *master_vol);
    if let Some(new_sink) = create_sink_with_reconnect(preferred_dev, output) {
        let init_v = if crossfade && fading_old.is_some() {
            *fade_in_elapsed = Some(0.0);
            0.02 * *master_vol
        } else {
            *fade_in_elapsed = None;
            *master_vol
        };
        if let ActiveMedia::Stream(ref sb, _) = media {
            if sb.is_cancelled() {
                new_sink.stop();
                return;
            }
        }
        new_sink.set_volume(init_v);
        match media.open_source() {
            Ok(source) => {
                if let ActiveMedia::Stream(ref sb, _) = media {
                    if sb.is_cancelled() {
                        new_sink.stop();
                        return;
                    }
                }
                *active_seq = seq;
                st.active_seq.store(seq, Ordering::SeqCst);
                let det_dur = source
                    .total_duration()
                    .map(|d| d.as_secs_f32())
                    .filter(|&s| s.is_finite() && s > 1.0)
                    .unwrap_or(0.0);
                st.detected_duration_bits.store(det_dur.to_bits(), Ordering::Relaxed);
                let mut dsp = OstinatoDspSource::new(source, seq, Arc::clone(st));
                if start_pos_sec > 0.2 {
                    let _ = dsp.try_seek(Duration::from_secs_f32(start_pos_sec));
                }
                new_sink.append(dsp);
                if start_paused {
                    new_sink.pause();
                } else {
                    new_sink.play();
                }
                st.set_pos(start_pos_sec.max(0.0));
                st.finished_seq.store(0, Ordering::SeqCst);
                st.playing.store(!start_paused, Ordering::Relaxed);
                *active_media = Some(media);
                *sink = Some(new_sink);
            }
            Err(e) => {
                let cancelled = matches!(&media, ActiveMedia::Stream(sb, _) if sb.is_cancelled());
                if !cancelled {
                    st.playing.store(false, Ordering::Relaxed);
                    st.set_error(seq, format!("Декодер аудио: {}", e));
                }
            }
        }
    } else {
        st.playing.store(false, Ordering::Relaxed);
        st.set_error(seq, "Нет доступного аудиоустройства".into());
    }
}

fn process_audio_cmd(
    cmd: AudioCmd,
    preferred_dev: &mut Option<String>,
    output: &mut Option<(OutputStream, OutputStreamHandle)>,
    sink: &mut Option<Sink>,
    active_seq: &mut u64,
    active_media: &mut Option<ActiveMedia>,
    fading_old: &mut Option<FadingSink>,
    fade_in_elapsed: &mut Option<f32>,
    master_vol: &mut f32,
    st: &Arc<SharedAudioState>,
) {
    match cmd {
        AudioCmd::LoadBytes { seq, bytes, vol, crossfade, .. } => {
            start_media_on_sink(
                ActiveMedia::Bytes(bytes),
                seq,
                vol,
                crossfade,
                0.0,
                false,
                preferred_dev.as_deref(),
                output,
                sink,
                active_seq,
                active_media,
                fading_old,
                fade_in_elapsed,
                master_vol,
                st,
            );
        }
        AudioCmd::LoadFile { seq, path, vol, crossfade, .. } => {
            start_media_on_sink(
                ActiveMedia::File(path),
                seq,
                vol,
                crossfade,
                0.0,
                false,
                preferred_dev.as_deref(),
                output,
                sink,
                active_seq,
                active_media,
                fading_old,
                fade_in_elapsed,
                master_vol,
                st,
            );
        }
        AudioCmd::LoadStream { seq, buffer, ext_hint, vol, crossfade, .. } => {
            start_media_on_sink(
                ActiveMedia::Stream(buffer, ext_hint),
                seq,
                vol,
                crossfade,
                0.0,
                false,
                preferred_dev.as_deref(),
                output,
                sink,
                active_seq,
                active_media,
                fading_old,
                fade_in_elapsed,
                master_vol,
                st,
            );
        }
        AudioCmd::Play => {
            if let Some(s) = sink {
                s.play();
                st.playing.store(true, Ordering::Relaxed);
            }
        }
        AudioCmd::Pause => {
            if let Some(old) = fading_old.take() { old.sink.stop(); }
            if let Some(s) = sink {
                s.pause();
                st.playing.store(false, Ordering::Relaxed);
                st.beat_energy.store(0.0_f32.to_bits(), Ordering::Relaxed);
                st.sub_bass_energy.store(0.0_f32.to_bits(), Ordering::Relaxed);
                st.clear_fft();
            }
        }
        AudioCmd::Stop => {
            if let Some(old) = fading_old.take() { old.sink.stop(); }
            if let Some(s) = sink.take() { s.stop(); }
            *active_media = None;
            st.playing.store(false, Ordering::Relaxed);
            st.detected_duration_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
            st.set_pos(0.0);
            st.beat_energy.store(0.0_f32.to_bits(), Ordering::Relaxed);
                st.sub_bass_energy.store(0.0_f32.to_bits(), Ordering::Relaxed);
            st.clear_fft();
        }
        AudioCmd::Seek(sec) => {
            let target = sec.max(0.0);
            st.finished_seq.store(0, Ordering::SeqCst);
            st.set_pos(target);
            if let Some(s) = sink {
                let _ = s.try_seek(Duration::from_secs_f32(target));
            }
        }
        AudioCmd::SetVolume(v) => {
            *master_vol = v.clamp(0.0, 1.0);
            *fade_in_elapsed = None;
            if let Some(s) = sink { s.set_volume(*master_vol); }
        }
        AudioCmd::SetOutputDevice(dev_opt) => {
            *preferred_dev = dev_opt;
            let was_playing = st.playing.load(Ordering::Relaxed);
            let cur_pos = st.interpolated_pos();
            let saved_media = active_media.clone();
            let saved_seq = *active_seq;
            if let Some(old) = fading_old.take() { old.sink.stop(); }
            if let Some(s) = sink.take() { s.stop(); }
            *output = open_output_stream(preferred_dev.as_deref());
            if let Some(media) = saved_media {
                start_media_on_sink(
                    media,
                    saved_seq,
                    *master_vol,
                    false,
                    cur_pos,
                    !was_playing,
                    preferred_dev.as_deref(),
                    output,
                    sink,
                    active_seq,
                    active_media,
                    fading_old,
                    fade_in_elapsed,
                    master_vol,
                    st,
                );
            }
        }
    }
}

fn retire_previous_sink(
    sink: &mut Option<Sink>,
    fading_old: &mut Option<FadingSink>,
    crossfade: bool,
    cur_vol: f32,
) {
    if let Some(prev) = fading_old.take() { prev.sink.stop(); }
    if let Some(old) = sink.take() {
        if crossfade && !old.is_paused() && !old.empty() {
            *fading_old = Some(FadingSink { sink: old, elapsed: 0.0, start_vol: cur_vol });
        } else {
            old.stop();
        }
    }
}

pub fn has_valid_audio_magic(head: &[u8]) -> bool {
    if head.len() < 12 {
        return false;
    }
    if head.starts_with(b"ID3")
        || head.starts_with(b"fLaC")
        || head.starts_with(b"OggS")
        || head.starts_with(b"RIFF")
    {
        return true;
    }
    if &head[4..8] == b"ftyp" {
        return true;
    }
    if head[0] == 0xFF && (head[1] & 0xE0) == 0xE0 {
        return true;
    }
    false
}

fn file_has_valid_audio_header(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 16];
    match f.read(&mut buf) {
        Ok(n) if n >= 12 => has_valid_audio_magic(&buf[..n]),
        _ => false,
    }
}

pub fn cached_audio_path(track_id: &str) -> Option<PathBuf> {
    if track_id.starts_with("local::") {
        return None;
    }
    let safe_id: String = track_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if safe_id.is_empty() {
        return None;
    }
    for ext in ["audio", "mp3"] {
        let p = audio_cache_dir().join(format!("{}.{}", safe_id, ext));
        if fs::metadata(&p).map(|m| m.len() > 16_384).unwrap_or(false) {
            if file_has_valid_audio_header(&p) {
                return Some(p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }
    None
}

pub fn remove_cached_audio(track_id: &str) {
    if track_id.starts_with("local::") {
        return;
    }
    let safe_id: String = track_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if safe_id.is_empty() {
        return;
    }
    for ext in ["audio", "mp3"] {
        let p = audio_cache_dir().join(format!("{}.{}", safe_id, ext));
        if p.exists() {
            let _ = fs::remove_file(&p);
        }
    }
}

pub fn read_cached_mp3(track_id: &str) -> Option<Vec<u8>> {
    let path = cached_audio_path(track_id)?;
    fs::read(path).ok().filter(|b| b.len() > 16_384 && has_valid_audio_magic(b))
}

pub fn save_cached_mp3(track_id: &str, bytes: &[u8]) {
    if track_id.starts_with("local::") || bytes.len() < 16_384 || !has_valid_audio_magic(bytes) {
        return;
    }
    let safe_id: String = track_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if safe_id.is_empty() {
        return;
    }
    let dir = audio_cache_dir();
    let tmp_p = dir.join(format!("{}.tmp", safe_id));
    let final_p = dir.join(format!("{}.audio", safe_id));
    if fs::write(&tmp_p, bytes).is_ok() {
        let _ = fs::rename(&tmp_p, &final_p);
        enforce_cache_limit(&dir);
    } else {
        let _ = fs::remove_file(&tmp_p);
    }
}

pub fn audio_cache_stats() -> (usize, u64) {
    let dir = audio_cache_dir();
    let Ok(entries) = fs::read_dir(&dir) else { return (0, 0) };
    let mut count = 0usize;
    let mut total = 0u64;
    for e in entries.flatten() {
        if let Ok(m) = e.metadata() {
            if m.is_file() {
                count += 1;
                total += m.len();
            }
        }
    }
    (count, total)
}

pub fn clear_audio_cache() -> (usize, u64) {
    let dir = audio_cache_dir();
    let Ok(entries) = fs::read_dir(&dir) else { return (0, 0) };
    let mut removed = 0usize;
    let mut freed = 0u64;
    for e in entries.flatten() {
        if let Ok(m) = e.metadata() {
            if m.is_file() && fs::remove_file(e.path()).is_ok() {
                removed += 1;
                freed += m.len();
            }
        }
    }
    (removed, freed)
}

fn enforce_dir_limit(dir: &Path, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for e in entries.flatten() {
        if let Ok(m) = e.metadata() {
            if m.is_file() {
                total += m.len();
                files.push((e.path(), m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
    }
    if total <= max_bytes { return; }
    files.sort_by_key(|(_, _, t)| *t);
    for (p, len, _) in files {
        if total <= (max_bytes * 80 / 100) { break; }
        if fs::remove_file(&p).is_ok() { total = total.saturating_sub(len); }
    }
}

fn enforce_cache_limit(dir: &Path) {
    enforce_dir_limit(dir, MAX_CACHE_BYTES);
}

pub fn sanitize_filename(raw: &str) -> String {
    let cl: String = raw.chars().map(|c| match c { '<'|'>'|':'|'"'|'/'|'\\'|'|'|'?'|'*' => '_', c if c.is_control() => ' ', o => o }).collect();
    let tr = cl.trim().trim_matches('.');
    if tr.is_empty() { "Ostinato_Track".into() } else { tr.chars().take(110).collect() }
}

#[inline]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Сохраняет обложку локального трека как компактный JPEG (<=360px, ~15-25 КБ) с дедупликацией по хешу.
/// При повторном сканировании или одинаковой обложке в альбоме декодирование вообще пропускается!
fn ensure_local_cover_thumb(raw_img: &[u8], cache_file_name: &str) -> Option<String> {
    if raw_img.len() < 64 || raw_img.len() > 16 * 1024 * 1024 {
        return None;
    }
    let dir = local_covers_dir();
    let dest = dir.join(cache_file_name);
    if dest.is_file() && fs::metadata(&dest).map(|m| m.len() > 128).unwrap_or(false) {
        return Some(format!("file://{}", dest.to_string_lossy()));
    }

    let img = image::load_from_memory(raw_img).ok()?;
    let (w, h) = (img.width(), img.height());
    let scaled = if w > 360 || h > 360 {
        img.resize(360, 360, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgb = scaled.to_rgb8();
    let mut jpeg = Vec::with_capacity(24 * 1024);
    {
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 84);
        enc.encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .ok()?;
    }

    let tmp = dest.with_extension("jpg.tmp");
    if fs::write(&tmp, &jpeg).is_ok() {
        if fs::rename(&tmp, &dest).is_err() {
            let _ = fs::copy(&tmp, &dest);
            let _ = fs::remove_file(&tmp);
        }
        return Some(format!("file://{}", dest.to_string_lossy()));
    }
    None
}

fn find_folder_cover_uri(
    dir: &Path,
    cache: &mut std::collections::HashMap<PathBuf, Option<String>>,
) -> Option<String> {
    if let Some(hit) = cache.get(dir) {
        return hit.clone();
    }
    let mut found: Option<String> = None;
    for name in [
        "cover.jpg", "cover.jpeg", "cover.png", "cover.webp",
        "Cover.jpg", "Cover.png",
        "folder.jpg", "folder.jpeg", "folder.png",
        "Folder.jpg", "Folder.png",
        "front.jpg", "front.png", "album.jpg", "album.png",
    ] {
        let p = dir.join(name);
        if let Ok(meta) = fs::metadata(&p) {
            if meta.is_file() && meta.len() >= 128 && meta.len() <= 16 * 1024 * 1024 {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let key_str = format!("{}|{}|{}", p.to_string_lossy(), meta.len(), mtime);
                let cache_name = format!("lcf_{:016x}.jpg", fnv1a_64(key_str.as_bytes()));
                let dest = local_covers_dir().join(&cache_name);
                if dest.is_file() {
                    found = Some(format!("file://{}", dest.to_string_lossy()));
                    break;
                }
                if let Ok(raw) = fs::read(&p) {
                    if let Some(uri) = ensure_local_cover_thumb(&raw, &cache_name) {
                        found = Some(uri);
                        break;
                    }
                }
            }
        }
    }
    cache.insert(dir.to_path_buf(), found.clone());
    found
}

pub fn probe_local_audio_metadata(
    path: &Path,
    folder_covers: &mut std::collections::HashMap<PathBuf, Option<String>>,
) -> (String, String, f32, Option<String>) {
    use symphonia::core::meta::{StandardTagKey, StandardVisualKey};
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Track").to_string();
    let (mut artist, mut title) = stem
        .split_once(" - ")
        .or_else(|| stem.split_once(" — "))
        .map(|(a, t)| (a.trim().to_string(), t.trim().to_string()))
        .unwrap_or_else(|| ("Локальный трек".to_string(), stem.clone()));
    let mut dur = 0.0_f32;
    let mut cover_url: Option<String> = None;

    if let Ok(f) = fs::File::open(path) {
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) { hint.with_extension(ext); }
        if let Ok(mut pr) = symphonia::default::get_probe().format(&hint, MediaSourceStream::new(Box::new(f), Default::default()), &FormatOptions::default(), &MetadataOptions::default()) {
            if let Some(t) = pr.format.default_track() {
                if let (Some(nf), Some(sr)) = (t.codec_params.n_frames, t.codec_params.sample_rate) {
                    if sr > 0 { dur = (nf as f64 / sr as f64) as f32; }
                }
            }
            let mut apply = |rev: &symphonia::core::meta::MetadataRevision| {
                for tag in rev.tags() {
                    match tag.std_key {
                        Some(StandardTagKey::TrackTitle) if !tag.value.to_string().trim().is_empty() => title = tag.value.to_string().trim().to_string(),
                        Some(StandardTagKey::Artist) | Some(StandardTagKey::AlbumArtist) if !tag.value.to_string().trim().is_empty() => artist = tag.value.to_string().trim().to_string(),
                        _ => {}
                    }
                }
                if cover_url.is_none() && !rev.visuals().is_empty() {
                    let chosen = rev
                        .visuals()
                        .iter()
                        .find(|v| v.usage == Some(StandardVisualKey::FrontCover) && v.data.len() >= 64)
                        .or_else(|| rev.visuals().iter().find(|v| v.data.len() >= 64));
                    if let Some(vis) = chosen {
                        let cache_name = format!("lc_{:016x}.jpg", fnv1a_64(&vis.data));
                        cover_url = ensure_local_cover_thumb(&vis.data, &cache_name);
                    }
                }
            };
            if let Some(mg) = pr.metadata.get() { if let Some(r) = mg.current() { apply(r); } }
            if let Some(r) = pr.format.metadata().current() { apply(r); }
        }
    }
    if cover_url.is_none() {
        if let Some(parent) = path.parent() {
            cover_url = find_folder_cover_uri(parent, folder_covers);
        }
    }
    if dur < 1.0 { dur = fs::metadata(path).map(|m| (m.len() as f32 / 24_000.0).clamp(10.0, 3600.0)).unwrap_or(180.0); }
    (title, artist, dur, cover_url)
}

fn collect_audio_files_rec(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth > 4 || out.len() >= 5000 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            let skip = p
                .file_name()
                .and_then(|s| s.to_str())
                .map(|n| n.starts_with('.'))
                .unwrap_or(false);
            if !skip {
                collect_audio_files_rec(&p, depth + 1, out);
            }
        } else if p
            .extension()
            .and_then(|ex| ex.to_str())
            .map(|x| matches!(x.to_ascii_lowercase().as_str(), "mp3" | "flac" | "wav" | "ogg" | "m4a"))
            .unwrap_or(false)
        {
            out.push(p);
            if out.len() >= 5000 {
                return;
            }
        }
    }
}

pub fn scan_folder_tracks(folder: &Path) -> Vec<TrackItem> {
    let mut out = Vec::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut folder_covers: std::collections::HashMap<PathBuf, Option<String>> = std::collections::HashMap::new();
    collect_audio_files_rec(folder, 0, &mut paths);
    paths.sort();
    for path in paths {
        let (title, artist, duration_sec, cover_url) = probe_local_audio_metadata(&path, &mut folder_covers);
        out.push(TrackItem {
            id: format!("local::{}", path.to_string_lossy()),
            provider: TrackProvider::Local,
            title,
            artist,
            artist_id: None,
            artists: Vec::new(),
            duration_sec,
            liked: false,
            cover_url,
            stream_hint: None,
            local_path: Some(path),
            album_id: None,
            album_title: None,
            playlist_item_id: None,
        });
    }
    enforce_dir_limit(&local_covers_dir(), 80 * 1024 * 1024);
    out
}
/// Проигрывает пользовательский звук запуска в отдельном лёгком фоновом потоке,
/// не прерывая и не затрагивая основной плеер.
pub fn play_startup_sound(
    custom_path: PathBuf,
    preferred_device: Option<String>,
    volume: f32,
) {
    if !custom_path.is_file() {
        return;
    }
    thread::spawn(move || {
        let Some((_stream, handle)) = open_output_stream(preferred_device.as_deref()) else {
            return;
        };
        let Ok(sink) = Sink::try_new(&handle) else {
            return;
        };
        let Ok(src) = SymphoniaSource::from_file(&custom_path) else {
            return;
        };
        let vol = (volume.clamp(0.0, 1.0) * 0.85).clamp(0.20, 0.90);
        sink.set_volume(vol);
        sink.append(src);
        sink.sleep_until_end();
    });
}
/// Проигрывает MP3/WAV байты озвучки ИИ (TTS) на выбранном устройстве вывода с мгновенной отменой
/// и живой регулировкой громкости в реальном времени через `live_vol_bits`.
pub fn play_tts_bytes_blocking(
    bytes: Vec<u8>,
    preferred_device: Option<&str>,
    live_vol_bits: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if bytes.is_empty() || cancel.load(Ordering::SeqCst) {
        return Ok(());
    }
    let (_stream, handle) = open_output_stream(preferred_device)
        .ok_or_else(|| "Не удалось открыть устройство вывода для озвучки".to_string())?;
    let sink = Sink::try_new(&handle).map_err(|e| format!("Sink TTS: {}", e))?;
    let src = SymphoniaSource::from_bytes(Arc::new(bytes))?;
    let read_vol = || {
        let v = f32::from_bits(live_vol_bits.load(Ordering::Relaxed));
        if v.is_finite() { v.clamp(0.0, 1.50) } else { 0.85 }
    };
    let mut last_vol = read_vol();
    sink.set_volume(last_vol);
    sink.append(src);
    while !sink.empty() {
        if cancel.load(Ordering::SeqCst) {
            sink.stop();
            break;
        }
        let cur_vol = read_vol();
        if (cur_vol - last_vol).abs() > 0.005 {
            last_vol = cur_vol;
            sink.set_volume(cur_vol);
        }
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}
/// Короткий мягкий 2-нотный звуковой сигнал в наушники (удобно в полноэкранной игре:
/// `is_wake = true` — «Ости слушает», `is_wake = false` — «фраза принята, думаю»).
pub fn play_voice_chime(is_wake: bool, preferred_device: Option<String>, volume: f32) {
    thread::spawn(move || {
        let Some((_stream, handle)) = open_output_stream(preferred_device.as_deref()) else {
            return;
        };
        let Ok(sink) = Sink::try_new(&handle) else {
            return;
        };
        let sr = 24_000u32;
        let note_samples = (sr as usize * 72) / 1000; // 72 мс на ноту
        let gap_samples = (sr as usize * 18) / 1000;  // 18 мс пауза
        let (f1, f2) = if is_wake {
            (587.33_f32, 880.00_f32) // D5 -> A5 (мягкое восходящее «динь-донь»)
        } else {
            (659.25_f32, 523.25_f32) // E5 -> C5 (мягкое подтверждение)
        };
        let mut buf = Vec::with_capacity(note_samples * 2 + gap_samples);
        let push_note = |buf: &mut Vec<f32>, freq: f32, amp: f32| {
            let n = note_samples;
            for i in 0..n {
                let t = i as f32 / sr as f32;
                let u = i as f32 / n as f32;
                let env = (u * 10.0).min(1.0) * (1.0 - u).powf(1.35);
                let s = (2.0 * PI * freq * t).sin() * amp * env;
                buf.push(s);
            }
        };
        push_note(&mut buf, f1, 0.16);
        buf.resize(buf.len() + gap_samples, 0.0);
        push_note(&mut buf, f2, 0.18);

        let src = rodio::buffer::SamplesBuffer::new(1, sr, buf);
        let vol = (volume.clamp(0.0, 1.0) * 0.70).clamp(0.18, 0.65);
        sink.set_volume(vol);
        sink.append(src);
        sink.sleep_until_end();
    });
}

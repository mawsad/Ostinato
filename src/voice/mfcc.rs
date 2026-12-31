use crate::models::app_data_dir;
use crate::voice::mic_win::VOICE_SAMPLE_RATE;
use crate::voice::types::VoiceCommand;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

const FFT_N: usize = 512;
const FRAME_LEN: usize = 400; // 25 мс при 16 кГц
const HOP_LEN: usize = 240;   // 15 мс шаг (равномерный без скачков прореживания)
const NUM_MEL: usize = 26;
const NUM_CEP: usize = 12;    // c1..c12 (без c0-энергии)
pub const FEAT_DIM: usize = NUM_CEP * 2; // 12 статических + 12 дельта = 24
pub const MAX_TAKES_PER_CMD: usize = 5;

struct MfccTables {
    hamming: [f32; FRAME_LEN],
    mel_bins: [usize; NUM_MEL + 2],
    dct: [[f32; NUM_MEL]; NUM_CEP],
    twiddle_re: [f32; FFT_N / 2],
    twiddle_im: [f32; FFT_N / 2],
    bitrev: [usize; FFT_N],
}

fn hz_to_mel(hz: f32) -> f32 {
    2595.0 * (1.0 + hz / 700.0).log10()
}

fn mel_to_hz(mel: f32) -> f32 {
    700.0 * (10.0_f32.powf(mel / 2595.0) - 1.0)
}

fn mfcc_tables() -> &'static MfccTables {
    static TABLES: OnceLock<MfccTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut hamming = [0.0_f32; FRAME_LEN];
        for (i, w) in hamming.iter_mut().enumerate() {
            *w = 0.54 - 0.46 * (2.0 * PI * i as f32 / (FRAME_LEN - 1) as f32).cos();
        }

        let low_mel = hz_to_mel(110.0);
        let high_mel = hz_to_mel(7400.0);
        let mut mel_bins = [0usize; NUM_MEL + 2];
        for (i, b) in mel_bins.iter_mut().enumerate() {
            let m = low_mel + (high_mel - low_mel) * (i as f32 / (NUM_MEL + 1) as f32);
            let hz = mel_to_hz(m);
            let bin = ((FFT_N as f32 + 1.0) * hz / VOICE_SAMPLE_RATE as f32).floor() as usize;
            *b = bin.min(FFT_N / 2);
        }

        let mut dct = [[0.0_f32; NUM_MEL]; NUM_CEP];
        let scale = (2.0 / NUM_MEL as f32).sqrt();
        for c in 0..NUM_CEP {
            let k = (c + 1) as f32;
            for m in 0..NUM_MEL {
                dct[c][m] = scale * (PI * k * (m as f32 + 0.5) / NUM_MEL as f32).cos();
            }
        }

        let mut twiddle_re = [0.0_f32; FFT_N / 2];
        let mut twiddle_im = [0.0_f32; FFT_N / 2];
        for k in 0..(FFT_N / 2) {
            let ang = -2.0 * PI * k as f32 / FFT_N as f32;
            twiddle_re[k] = ang.cos();
            twiddle_im[k] = ang.sin();
        }

        let mut bitrev = [0usize; FFT_N];
        let bits = FFT_N.trailing_zeros();
        for (i, dst) in bitrev.iter_mut().enumerate() {
            *dst = (i.reverse_bits()) >> (usize::BITS - bits);
        }

        MfccTables {
            hamming,
            mel_bins,
            dct,
            twiddle_re,
            twiddle_im,
            bitrev,
        }
    })
}

fn fft_radix2_512(re: &mut [f32; FFT_N], im: &mut [f32; FFT_N], tbl: &MfccTables) {
    for i in 0..FFT_N {
        let j = tbl.bitrev[i];
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= FFT_N {
        let half = len / 2;
        let step = FFT_N / len;
        let mut start = 0usize;
        while start < FFT_N {
            for k in 0..half {
                let tw = k * step;
                let wr = tbl.twiddle_re[tw];
                let wi = tbl.twiddle_im[tw];
                let i0 = start + k;
                let i1 = i0 + half;
                let tr = re[i1] * wr - im[i1] * wi;
                let ti = re[i1] * wi + im[i1] * wr;
                re[i1] = re[i0] - tr;
                im[i1] = im[i0] - ti;
                re[i0] += tr;
                im[i0] += ti;
            }
            start += len;
        }
        len *= 2;
    }
}

/// Потоковый ВЧ-фильтр 1-го порядка (~100 Гц): вырезает DC-смещение, сетевой фон 50/60 Гц,
/// удары по столу и низкочастотный гул кулеров ещё ДО замера уровня микрофона и VAD.
pub struct HighPass100 {
    alpha: f32,
    prev_in: f32,
    prev_out: f32,
}

impl HighPass100 {
    pub fn new() -> Self {
        let rc = 1.0 / (2.0 * PI * 100.0);
        let dt = 1.0 / VOICE_SAMPLE_RATE as f32;
        Self {
            alpha: rc / (rc + dt),
            prev_in: 0.0,
            prev_out: 0.0,
        }
    }

    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let x = *s;
            let y = self.alpha * (self.prev_out + x - self.prev_in);
            self.prev_in = x;
            self.prev_out = y;
            *s = y;
        }
    }
}

/// Обрезает ведущую и хвостовую тишину по адаптивной энергии без аллокаций в куче (zero-alloc)
pub fn trim_speech_silence(samples: &[f32]) -> &[f32] {
    if samples.len() < FRAME_LEN * 2 {
        return &[];
    }
    let frame_count = (samples.len() - FRAME_LEN) / HOP_LEN + 1;
    let mut max_sq = 0.0_f32;
    let inv_fl = 1.0 / FRAME_LEN as f32;
    for fi in 0..frame_count {
        let pos = fi * HOP_LEN;
        let mut sum = 0.0_f32;
        for &s in &samples[pos..pos + FRAME_LEN] {
            sum += s * s;
        }
        let mean_sq = sum * inv_fl;
        if mean_sq > max_sq {
            max_sq = mean_sq;
        }
    }
    let max_rms = max_sq.sqrt();
    if max_rms < 0.0045 {
        return &[];
    }
    let thr = (max_rms * 0.14).max(0.0035);
    let thr_sq = thr * thr;

    let mut first_f = 0usize;
    for fi in 0..frame_count {
        let pos = fi * HOP_LEN;
        let mut sum = 0.0_f32;
        for &s in &samples[pos..pos + FRAME_LEN] {
            sum += s * s;
        }
        if sum * inv_fl >= thr_sq {
            first_f = fi;
            break;
        }
    }

    let mut last_f = frame_count - 1;
    for fi in (first_f..frame_count).rev() {
        let pos = fi * HOP_LEN;
        let mut sum = 0.0_f32;
        for &s in &samples[pos..pos + FRAME_LEN] {
            sum += s * s;
        }
        if sum * inv_fl >= thr_sq {
            last_f = fi;
            break;
        }
    }

    let pad_start = first_f.saturating_sub(2) * HOP_LEN;
    let pad_end = ((last_f + 3) * HOP_LEN + FRAME_LEN).min(samples.len());
    if pad_end <= pad_start + FRAME_LEN + HOP_LEN * 5 {
        return &[];
    }
    &samples[pad_start..pad_end]
}

/// Проверяет, похож ли отрезок на живую речь, а не на щелчок клавиатуры, гул вентилятора или шипение.
pub fn is_speech_like(raw_samples: &[f32], min_rms: f32) -> bool {
    let trimmed = trim_speech_silence(raw_samples);
    if trimmed.len() < FRAME_LEN + HOP_LEN * 9 {
        return false;
    }

    let tbl = mfcc_tables();
    let mut re = [0.0_f32; FFT_N];
    let mut im = [0.0_f32; FFT_N];

    let mut total_frames = 0usize;
    let mut voiced_frames = 0usize;
    let mut voice_band_sum = 0.0_f32;
    let mut all_band_sum = 0.0_f32;
    let mut zcr_sum = 0.0_f32;
    let mut peak_rms = 0.0_f32;

    let mut pos = 0usize;
    while pos + FRAME_LEN <= trimmed.len() && total_frames < 120 {
        let slice = &trimmed[pos..pos + FRAME_LEN];
        let mut sq = 0.0_f32;
        let mut zc = 0usize;
        for i in 0..FRAME_LEN {
            let s = slice[i];
            sq += s * s;
            if i > 0 && ((slice[i - 1] >= 0.0) != (s >= 0.0)) {
                zc += 1;
            }
            re[i] = s * tbl.hamming[i];
            im[i] = 0.0;
        }
        for i in FRAME_LEN..FFT_N {
            re[i] = 0.0;
            im[i] = 0.0;
        }
        let rms = (sq / FRAME_LEN as f32).sqrt();
        if rms > peak_rms {
            peak_rms = rms;
        }
        if rms >= min_rms * 0.85 {
            voiced_frames += 1;
            zcr_sum += zc as f32 / FRAME_LEN as f32;
            fft_radix2_512(&mut re, &mut im, tbl);
            // бины 7..115 = 218..3593 Гц (основной голосовой диапазон)
            for k in 1..=(FFT_N / 2) {
                let p = re[k] * re[k] + im[k] * im[k];
                all_band_sum += p;
                if (7..=115).contains(&k) {
                    voice_band_sum += p;
                }
            }
        }
        total_frames += 1;
        pos += HOP_LEN;
    }

    if voiced_frames < 6 || peak_rms < min_rms * 1.18 {
        return false;
    }
    let voice_ratio = voice_band_sum / (all_band_sum + 1e-9);
    if voice_ratio < 0.34 {
        return false;
    }
    let mean_zcr = zcr_sum / voiced_frames as f32;
    if !(0.018..=0.42).contains(&mean_zcr) {
        return false;
    }
    true
}

/// Извлекает последовательность MFCC + Delta с вычитанием среднего (CMN) и L2-нормировкой каждого кадра.
/// Полностью совместимо с базой voice_prints_v2.json!
pub fn extract_mfcc_sequence(raw_samples: &[f32]) -> Option<Vec<[f32; FEAT_DIM]>> {
    let trimmed = trim_speech_silence(raw_samples);
    if trimmed.len() < FRAME_LEN + HOP_LEN * 5 {
        return None;
    }
    let tbl = mfcc_tables();

    let est_frames = ((trimmed.len() - FRAME_LEN) / HOP_LEN + 1).min(150);
    let mut statics: Vec<[f32; NUM_CEP]> = Vec::with_capacity(est_frames);
    let mut re = [0.0_f32; FFT_N];
    let mut im = [0.0_f32; FFT_N];
    let mut mag_sq = [0.0_f32; FFT_N / 2 + 1];
    let mut mel_e = [0.0_f32; NUM_MEL];

    let mut pos = 0usize;
    while pos + FRAME_LEN <= trimmed.len() && statics.len() < 150 {
        // Преэмфаза на лету без промежуточного буфера Vec<f32>
        let mut prev_s = if pos > 0 { trimmed[pos - 1] } else { trimmed[0] };
        for i in 0..FRAME_LEN {
            let cur = trimmed[pos + i];
            let p_val = if pos == 0 && i == 0 { cur } else { cur - 0.97 * prev_s };
            prev_s = cur;
            re[i] = p_val * tbl.hamming[i];
            im[i] = 0.0;
        }
        for i in FRAME_LEN..FFT_N {
            re[i] = 0.0;
            im[i] = 0.0;
        }

        fft_radix2_512(&mut re, &mut im, tbl);
        for k in 0..=(FFT_N / 2) {
            mag_sq[k] = (re[k] * re[k] + im[k] * im[k]) / FFT_N as f32;
        }

        for m in 0..NUM_MEL {
            let b0 = tbl.mel_bins[m];
            let b1 = tbl.mel_bins[m + 1];
            let b2 = tbl.mel_bins[m + 2];
            let mut sum = 0.0_f32;
            if b1 > b0 {
                let den = (b1 - b0) as f32;
                for k in b0..b1 {
                    sum += mag_sq[k] * ((k - b0) as f32 / den);
                }
            }
            if b2 > b1 {
                let den = (b2 - b1) as f32;
                for k in b1..b2 {
                    sum += mag_sq[k] * ((b2 - k) as f32 / den);
                }
            }
            mel_e[m] = (sum + 1e-7).ln();
        }

        let mut cep = [0.0_f32; NUM_CEP];
        for c in 0..NUM_CEP {
            let mut acc = 0.0_f32;
            for m in 0..NUM_MEL {
                acc += tbl.dct[c][m] * mel_e[m];
            }
            cep[c] = acc;
        }
        statics.push(cep);
        pos += HOP_LEN;
    }

    let n = statics.len();
    if n < 6 {
        return None;
    }

    let inv_n = 1.0 / n as f32;
    for c in 0..NUM_CEP {
        let mut mean = 0.0_f32;
        for row in &statics {
            mean += row[c];
        }
        mean *= inv_n;
        for row in &mut statics {
            row[c] -= mean;
        }
    }

    let mut feats: Vec<[f32; FEAT_DIM]> = Vec::with_capacity(n);
    for t in 0..n {
        let tm2 = t.saturating_sub(2);
        let tm1 = t.saturating_sub(1);
        let tp1 = (t + 1).min(n - 1);
        let tp2 = (t + 2).min(n - 1);
        let mut row = [0.0_f32; FEAT_DIM];
        let mut norm_sq = 0.0_f32;
        for c in 0..NUM_CEP {
            let s_val = statics[t][c];
            let d_val = ((statics[tp1][c] - statics[tm1][c]) + 2.0 * (statics[tp2][c] - statics[tm2][c])) * 0.25;
            row[c] = s_val;
            row[NUM_CEP + c] = d_val;
            norm_sq += s_val * s_val + d_val * d_val;
        }
        let inv_norm = 1.0 / (norm_sq + 1e-6).sqrt();
        for v in &mut row {
            *v *= inv_norm;
        }
        feats.push(row);
    }

    Some(feats)
}

#[inline]
fn cosine_dist(a: &[f32; FEAT_DIM], b: &[f32; FEAT_DIM]) -> f32 {
    let mut dot = 0.0_f32;
    for i in 0..FEAT_DIM {
        dot += a[i] * b[i];
    }
    (1.0 - dot).clamp(0.0, 2.0)
}

thread_local! {
    static DTW_SCRATCH: RefCell<Vec<f32>> = RefCell::new(Vec::with_capacity(16_384));
}

/// Симметричный Sakoe-Chiba DTW на косинусном расстоянии с мягкими границами (±3 кадра = ±45 мс)
/// и переиспользуемым thread-local буфером (0 аллокаций при сравнении всех дублей).
pub fn dtw_distance(a: &[[f32; FEAT_DIM]], b: &[[f32; FEAT_DIM]]) -> f32 {
    let n = a.len();
    let m = b.len();
    if n < 5 || m < 5 {
        return f32::INFINITY;
    }
    let ratio = n as f32 / m as f32;
    if !(0.40..=2.50).contains(&ratio) {
        return f32::INFINITY;
    }

    let relax = 3usize.min(n.min(m) / 5);
    let band = (n.max(m) / 2).max(n.abs_diff(m) + 4 + relax);
    let stride = m + 1;
    let needed = (n + 1) * stride;

    DTW_SCRATCH.with(|cell| {
        let mut dp = cell.borrow_mut();
        if dp.len() < needed {
            dp.resize(needed, f32::INFINITY);
        }
        dp[..needed].fill(f32::INFINITY);

        dp[0] = 0.0;
        for j in 1..=relax {
            dp[j] = 0.04 * j as f32;
        }
        for i in 1..=relax {
            dp[i * stride] = 0.04 * i as f32;
        }

        for i in 1..=n {
            let j_min = i.saturating_sub(band).max(1);
            let j_max = (i + band).min(m);
            let row_cur = i * stride;
            let row_prev = (i - 1) * stride;
            let ai = &a[i - 1];
            for j in j_min..=j_max {
                let cost = cosine_dist(ai, &b[j - 1]);
                let diag = dp[row_prev + j - 1] + 2.0 * cost;
                let up = dp[row_prev + j] + cost;
                let left = dp[row_cur + j - 1] + cost;
                dp[row_cur + j] = diag.min(up).min(left);
            }
        }

        let mut best = f32::INFINITY;
        for i in (n - relax)..=n {
            let row = i * stride;
            for j in (m - relax)..=m {
                let v = dp[row + j];
                if v.is_finite() {
                    let pen = 0.04 * ((n - i) + (m - j)) as f32;
                    let norm = (v + pen) / (i + j).max(1) as f32;
                    if norm < best {
                        best = norm;
                    }
                }
            }
        }
        best
    })
}

/// Хранилище записанных голосовых отпечатков (voice_prints_v2.json, до 5 дублей на команду)
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct VoicePrintBank {
    pub takes: HashMap<String, Vec<Vec<[i16; FEAT_DIM]>>>,
}

impl VoicePrintBank {
    pub fn file_path() -> PathBuf {
        app_data_dir().join("voice_prints_v2.json")
    }

    pub fn load() -> Self {
        let p = Self::file_path();
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(bank) = serde_json::from_str::<Self>(&raw) {
                return bank;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let p = Self::file_path();
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(self) {
            let _ = fs::write(&p, json);
        }
    }

    pub fn add_take(&mut self, cmd: VoiceCommand, seq: &[[f32; FEAT_DIM]]) -> usize {
        let quantized: Vec<[i16; FEAT_DIM]> = seq
            .iter()
            .map(|row| {
                let mut q = [0i16; FEAT_DIM];
                for i in 0..FEAT_DIM {
                    q[i] = (row[i] * 16384.0).round().clamp(-30000.0, 30000.0) as i16;
                }
                q
            })
            .collect();
        let list = self.takes.entry(cmd.key().to_string()).or_default();
        if list.len() >= MAX_TAKES_PER_CMD {
            list.remove(0);
        }
        list.push(quantized);
        let len = list.len();
        self.save();
        len
    }

    pub fn clear_cmd(&mut self, cmd: VoiceCommand) {
        self.takes.remove(cmd.key());
        self.save();
    }

    pub fn clear_all(&mut self) {
        self.takes.clear();
        self.save();
    }

    pub fn take_count(&self, cmd: VoiceCommand) -> usize {
        self.takes.get(cmd.key()).map(|v| v.len()).unwrap_or(0)
    }

    pub fn counts_map(&self) -> HashMap<VoiceCommand, usize> {
        let mut m = HashMap::new();
        for &c in &VoiceCommand::ALL_TRAINABLE {
            m.insert(c, self.take_count(c));
        }
        m
    }

    pub fn has_wake_word(&self) -> bool {
        self.take_count(VoiceCommand::WakeWord) > 0
    }

    pub fn compile_templates(&self) -> HashMap<VoiceCommand, Vec<Vec<[f32; FEAT_DIM]>>> {
        let mut out = HashMap::new();
        for &cmd in &VoiceCommand::ALL_TRAINABLE {
            if let Some(raw_list) = self.takes.get(cmd.key()) {
                let decoded: Vec<Vec<[f32; FEAT_DIM]>> = raw_list
                    .iter()
                    .filter(|t| t.len() >= 5)
                    .map(|take| {
                        take.iter()
                            .map(|row| {
                                let mut f = [0.0_f32; FEAT_DIM];
                                for i in 0..FEAT_DIM {
                                    f[i] = row[i] as f32 / 16384.0;
                                }
                                f
                            })
                            .collect()
                    })
                    .collect();
                if !decoded.is_empty() {
                    out.insert(cmd, decoded);
                }
            }
        }
        out
    }
}

pub struct MatchReport {
    pub winner: Option<(VoiceCommand, f32)>,
    pub best_candidate: Option<VoiceCommand>,
    pub best_dist: f32,
    pub threshold: f32,
    pub rejected_by_margin: bool,
}

/// Оценивает близость фразы к дублям одной команды (0.70*лучший + 0.30*второй при >=2 дублях)
fn score_against_takes(seq: &[[f32; FEAT_DIM]], takes: &[Vec<[f32; FEAT_DIM]>]) -> f32 {
    let mut best1 = f32::INFINITY;
    let mut best2 = f32::INFINITY;
    for t in takes {
        let d = dtw_distance(seq, t);
        if d < best1 {
            best2 = best1;
            best1 = d;
        } else if d < best2 {
            best2 = d;
        }
    }
    if best2.is_finite() {
        best1 * 0.70 + best2 * 0.30
    } else {
        best1
    }
}

/// Проверяет согласованность нового записываемого дубля с уже сохранёнными (возвращает % схожести)
pub fn best_self_similarity_pct(
    seq: &[[f32; FEAT_DIM]],
    cmd: VoiceCommand,
    templates: &HashMap<VoiceCommand, Vec<Vec<[f32; FEAT_DIM]>>>,
) -> Option<u32> {
    let takes = templates.get(&cmd)?;
    if takes.is_empty() {
        return None;
    }
    let mut best = f32::INFINITY;
    for t in takes {
        let d = dtw_distance(seq, t);
        if d < best {
            best = d;
        }
    }
    if best.is_finite() {
        Some(((1.0 - best).clamp(0.0, 1.0) * 100.0).round() as u32)
    } else {
        None
    }
}

/// Сопоставление фразы со словом-активатором напрямую по ручному порогу `wake_min_sim` (0.45..=0.95).
/// Также проверяет хвостовой срез (на случай «... Ости» без долгой паузы перед активатором).
pub fn match_wake_word_diag(
    seq: &[[f32; FEAT_DIM]],
    templates: &HashMap<VoiceCommand, Vec<Vec<[f32; FEAT_DIM]>>>,
    wake_min_sim: f32,
) -> (Option<f32>, f32, f32) {
    let min_sim = wake_min_sim.clamp(0.45, 0.95);
    let max_dist = (1.0 - min_sim).clamp(0.05, 0.55);
    let Some(wake_takes) = templates.get(&VoiceCommand::WakeWord) else {
        return (None, f32::INFINITY, max_dist);
    };
    if wake_takes.is_empty() {
        return (None, f32::INFINITY, max_dist);
    }

    let mut score = score_against_takes(seq, wake_takes);
    // Если фраза длиннее обычного активатора — проверим ещё хвост (последние 55%..70% фразы)
    if seq.len() >= 32 {
        for start_pct in [30usize, 45] {
            let st = (seq.len() * start_pct) / 100;
            if seq.len() - st >= 12 {
                let tail_sc = score_against_takes(&seq[st..], wake_takes);
                // Для хвостового совпадения требуем небольшой запас +0.025, чтобы избежать случайностей
                if tail_sc + 0.025 < score {
                    score = tail_sc + 0.025;
                }
            }
        }
    }

    if score <= max_dist {
        let conf = (1.0 - score).clamp(0.35, 0.99);
        (Some(conf), score, max_dist)
    } else {
        (None, score, max_dist)
    }
}

/// Сопоставление фразы с записанными командами напрямую по ручному порогу `cmd_min_sim` (0.40..=0.92).
pub fn match_command_diag(
    seq: &[[f32; FEAT_DIM]],
    templates: &HashMap<VoiceCommand, Vec<Vec<[f32; FEAT_DIM]>>>,
    cmd_min_sim: f32,
    strict_continuous: bool,
) -> MatchReport {
    let eff_sim = if strict_continuous {
        (cmd_min_sim + 0.04).clamp(0.45, 0.95)
    } else {
        cmd_min_sim.clamp(0.40, 0.92)
    };
    let max_dist = (1.0 - eff_sim).clamp(0.05, 0.60);

    let mut best_cmd: Option<VoiceCommand> = None;
    let mut best_dist = f32::INFINITY;
    let mut second_dist = f32::INFINITY;
    let mut class_count = 0usize;

    for &cmd in &VoiceCommand::COMMANDS_ONLY {
        let Some(takes) = templates.get(&cmd) else { continue };
        if takes.is_empty() {
            continue;
        }
        class_count += 1;
        let cmd_score = score_against_takes(seq, takes);
        if cmd_score < best_dist {
            second_dist = best_dist;
            best_dist = cmd_score;
            best_cmd = Some(cmd);
        } else if cmd_score < second_dist {
            second_dist = cmd_score;
        }
    }

    let Some(cand) = best_cmd else {
        return MatchReport {
            winner: None,
            best_candidate: None,
            best_dist,
            threshold: max_dist,
            rejected_by_margin: false,
        };
    };

    if best_dist > max_dist {
        return MatchReport {
            winner: None,
            best_candidate: Some(cand),
            best_dist,
            threshold: max_dist,
            rejected_by_margin: false,
        };
    }

    // Margin Check: отсекает спорные совпадения (когда две разные команды почти одинаково близки)
    if class_count >= 2 && second_dist.is_finite() {
        let min_gap = if strict_continuous { 0.035 } else { 0.020 };
        if (second_dist - best_dist) < min_gap {
            return MatchReport {
                winner: None,
                best_candidate: Some(cand),
                best_dist,
                threshold: max_dist,
                rejected_by_margin: true,
            };
        }
    }

    let conf = (1.0 - best_dist).clamp(0.35, 0.99);
    MatchReport {
        winner: Some((cand, conf)),
        best_candidate: Some(cand),
        best_dist,
        threshold: max_dist,
        rejected_by_margin: false,
    }
}

/// Пробует распознать слитную фразу «Ости дальше» в одно дыхание по ручным порогам
pub fn match_one_breath_wake_cmd(
    seq: &[[f32; FEAT_DIM]],
    templates: &HashMap<VoiceCommand, Vec<Vec<[f32; FEAT_DIM]>>>,
    wake_min_sim: f32,
    cmd_min_sim: f32,
) -> Option<(VoiceCommand, f32)> {
    if seq.len() < 32 || !templates.contains_key(&VoiceCommand::WakeWord) {
        return None;
    }
    let mut best_pair: Option<(VoiceCommand, f32, f32)> = None;
    for pct in [36usize, 44, 52, 60] {
        let split = (seq.len() * pct) / 100;
        if split < 11 || seq.len() - split < 11 {
            continue;
        }
        let (wake_ok, wake_d, _) = match_wake_word_diag(&seq[..split], templates, wake_min_sim);
        if wake_ok.is_some() {
            let rep = match_command_diag(&seq[split..], templates, cmd_min_sim, true);
            if let Some((cmd, conf)) = rep.winner {
                let score = wake_d + rep.best_dist;
                if best_pair.map(|(_, bd, _)| score < bd).unwrap_or(true) {
                    best_pair = Some((cmd, score, conf));
                }
            }
        }
    }
    best_pair.map(|(cmd, _, conf)| (cmd, conf))
}

use crate::models::MascotConfig;
use eframe::egui::{Pos2, Vec2};
use std::time::{Duration, Instant};

pub const BUILTIN_PROTO_ID: &str = "osti_proto";
pub const DESKTOP_MASCOT_TITLE: &str = "Ostinato — Ости";

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MascotState {
    Idle,
    Walk,
    Run,
    Sit,
    SitEdge,
    Chill,
    Dance,
    Vibe,
    Headbang,
    Jump,
    ClimbWall,
    ClimbCeiling,
    Sleep,
    Stretch,
    Wave,
    Skip,
    Drag,
    Fall,
    Bounce,
    Happy,
    Surprised,
}

impl MascotState {
    pub const ALL: [MascotState; 21] = [
        Self::Idle,
        Self::Walk,
        Self::Run,
        Self::Sit,
        Self::SitEdge,
        Self::Chill,
        Self::Dance,
        Self::Vibe,
        Self::Headbang,
        Self::Jump,
        Self::ClimbWall,
        Self::ClimbCeiling,
        Self::Sleep,
        Self::Stretch,
        Self::Wave,
        Self::Skip,
        Self::Drag,
        Self::Fall,
        Self::Bounce,
        Self::Happy,
        Self::Surprised,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Walk => "walk",
            Self::Run => "run",
            Self::Sit => "sit",
            Self::SitEdge => "sit_edge",
            Self::Chill => "chill",
            Self::Dance => "dance",
            Self::Vibe => "vibe",
            Self::Headbang => "headbang",
            Self::Jump => "jump",
            Self::ClimbWall => "climb_wall",
            Self::ClimbCeiling => "climb_ceiling",
            Self::Sleep => "sleep",
            Self::Stretch => "stretch",
            Self::Wave => "wave",
            Self::Skip => "skip",
            Self::Drag => "drag",
            Self::Fall => "fall",
            Self::Bounce => "bounce",
            Self::Happy => "happy",
            Self::Surprised => "surprised",
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Idle => "Покой",
            Self::Walk => "Ходьба",
            Self::Run => "Бег",
            Self::Sit => "Сидит",
            Self::SitEdge => "На краю окна",
            Self::Chill => "Чилл",
            Self::Dance => "Танец",
            Self::Vibe => "Вайб",
            Self::Headbang => "Хэдбэнг",
            Self::Jump => "Прыжок",
            Self::ClimbWall => "По стене",
            Self::ClimbCeiling => "По потолку",
            Self::Sleep => "Сон",
            Self::Stretch => "Потягивание",
            Self::Wave => "Приветствие",
            Self::Skip => "Скип трека",
            Self::Drag => "В руке",
            Self::Fall => "Падение",
            Self::Bounce => "Отскок",
            Self::Happy => "Радость",
            Self::Surprised => "Удивление",
        }
    }

    pub fn desc_ru(self) -> &'static str {
        match self {
            Self::Idle => "Стоит на месте, когда музыка на паузе",
            Self::Walk => "Спокойно идёт вдоль панели задач или окна",
            Self::Run => "Бодрая пробежка по экрану или в ритм",
            Self::Sit => "Садится отдохнуть в паузе",
            Self::SitEdge => "Сидит на верхней рамке чужого окна, свесив ножки",
            Self::Chill => "Плавно качается под спокойный или тихий трек",
            Self::Dance => "Танцует в реальный темп (BPM) музыки",
            Self::Vibe => "Энергичная поза на сильном басу",
            Self::Headbang => "Мощный кач головой на дропах и саб-басе",
            Self::Jump => "Подпрыгивает или запрыгивает на окно",
            Self::ClimbWall => "Карабкается по левому или правому краю экрана",
            Self::ClimbCeiling => "Ползёт по верхнему краю экрана",
            Self::Sleep => "Засыпает после долгой паузы",
            Self::Stretch => "Потягивается после сна или долгого сидения",
            Self::Wave => "Машет рукой при запуске или смене трека",
            Self::Skip => "Реакция на ручной скип трека",
            Self::Drag => "Когда схватили и тащите мышкой",
            Self::Fall => "Летит вниз после броска или скрытия окна",
            Self::Bounce => "Отскакивает от стены экрана после сильного броска",
            Self::Happy => "Когда погладили кликом или поставили лайк",
            Self::Surprised => "Реакция на резкую встряску мышкой",
        }
    }

    /// 1 = База, 2 = Музыка, 3 = Физика, 4 = Эмоции
    pub fn category_idx(self) -> u8 {
        match self {
            Self::Idle
            | Self::Walk
            | Self::Run
            | Self::Sit
            | Self::SitEdge
            | Self::Sleep
            | Self::Stretch => 1,
            Self::Chill | Self::Dance | Self::Vibe | Self::Headbang => 2,
            Self::Jump
            | Self::ClimbWall
            | Self::ClimbCeiling
            | Self::Drag
            | Self::Fall
            | Self::Bounce => 3,
            Self::Wave | Self::Skip | Self::Happy | Self::Surprised => 4,
        }
    }

    pub fn is_musical(self) -> bool {
        matches!(self, Self::Chill | Self::Dance | Self::Vibe | Self::Headbang)
    }

    pub fn is_transient_reaction(self) -> bool {
        matches!(
            self,
            Self::Happy | Self::Surprised | Self::Wave | Self::Skip | Self::Stretch | Self::Bounce
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MascotPackKind {
    BuiltInProto,
    ShimejiJson,
    Shimeji,
    CustomManifest,
    SimpleFrames,
}

impl MascotPackKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::BuiltInProto => "Аудио-бот",
            Self::ShimejiJson => "Shimeji JSON",
            Self::Shimeji => "Shimeji",
            Self::CustomManifest => "Спрайт-пак",
            Self::SimpleFrames => "Кадры",
        }
    }
}

#[derive(Clone, Debug)]
pub struct MascotPackInfo {
    pub id: String,
    pub name: String,
    pub kind: MascotPackKind,
    pub frame_count: usize,
}

/// Прокачиваемые процедурные аксессуары встроенного Ости (открываются по локальному ListeningStats)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MascotAccessory {
    None,
    CatEars,      // 15+ прослушиваний
    PixelGlasses, // 60+ прослушиваний
    HoloEq,       // 150+ прослушиваний
    NeonCrown,    // 350+ прослушиваний
    AuraTrail,    // 700+ прослушиваний
}

impl MascotAccessory {
    pub fn resolve(cfg_code: u8, total_plays: usize) -> Self {
        match cfg_code {
            1 => Self::None,
            2 => Self::CatEars,
            3 => Self::PixelGlasses,
            4 => Self::HoloEq,
            5 => Self::NeonCrown,
            6 => Self::AuraTrail,
            _ => {
                if total_plays >= 700 {
                    Self::AuraTrail
                } else if total_plays >= 350 {
                    Self::NeonCrown
                } else if total_plays >= 150 {
                    Self::HoloEq
                } else if total_plays >= 60 {
                    Self::PixelGlasses
                } else if total_plays >= 15 {
                    Self::CatEars
                } else {
                    Self::None
                }
            }
        }
    }

    pub fn label_ru(code: u8) -> &'static str {
        match code {
            0 => "Авто",
            1 => "Нет",
            2 => "Ушки",
            3 => "Очки",
            4 => "Голо-EQ",
            5 => "Корона",
            6 => "Аура",
            _ => "Авто",
        }
    }

    pub fn unlock_plays(code: u8) -> usize {
        match code {
            2 => 15,
            3 => 60,
            4 => 150,
            5 => 350,
            6 => 700,
            _ => 0,
        }
    }

    pub fn rank_title(total_plays: usize) -> (&'static str, Option<usize>) {
        if total_plays >= 700 {
            ("Легенда звука", None)
        } else if total_plays >= 350 {
            ("Хедлайнер", Some(700))
        } else if total_plays >= 150 {
            ("Диджей", Some(350))
        } else if total_plays >= 60 {
            ("Меломан", Some(150))
        } else if total_plays >= 15 {
            ("Напарник", Some(60))
        } else {
            ("Новичок", Some(15))
        }
    }
}

/// Трекер реального темпа трека по интервалам пиков бита (синхронизирует скорость танца и спрайтов)
pub struct BeatTempoTracker {
    prev_beat: f32,
    last_peak: Instant,
    avg_interval: f32,
    last_frame_nr: u64,
    pub tempo_mult: f32,
}

impl BeatTempoTracker {
    pub fn new() -> Self {
        Self {
            prev_beat: 0.0,
            last_peak: Instant::now(),
            avg_interval: 0.5, // ~120 BPM
            last_frame_nr: u64::MAX,
            tempo_mult: 1.0,
        }
    }

    pub fn update(&mut self, frame_nr: u64, beat: f32, is_playing: bool, dt: f32) {
        if self.last_frame_nr == frame_nr {
            return;
        }
        self.last_frame_nr = frame_nr;
        if !is_playing {
            self.tempo_mult += (1.0 - self.tempo_mult) * (1.0 - (-dt * 4.0).exp());
            self.prev_beat = 0.0;
            return;
        }
        if beat > 0.44 && self.prev_beat <= 0.44 {
            let elapsed = self.last_peak.elapsed().as_secs_f32();
            if (0.22..=1.25).contains(&elapsed) {
                self.avg_interval = self.avg_interval * 0.78 + elapsed * 0.22;
                self.last_peak = Instant::now();
            } else if elapsed > 1.25 {
                self.last_peak = Instant::now();
            }
        }
        self.prev_beat = beat;
        let target_mult = (0.5 / self.avg_interval.clamp(0.25, 1.0)).clamp(0.68, 1.80);
        self.tempo_mult += (target_mult - self.tempo_mult) * (1.0 - (-dt * 5.0).exp());
    }
}

#[derive(Clone, Debug)]
pub enum MascotAiBanner {
    /// Живой индикатор записи речи (анимированный 4-полосный эквалайзер + подпись)
    Listening { label: String, started: Instant },
    /// Анимированный индикатор ожидания ответа («Думаю» + прыгающие точки)
    Thinking { started: Instant },
    /// Многострочное облачко с полным ответом ИИ, эффектом печати и полоской чтения
    Reply { text: String, started: Instant, duration_sec: f32 },
}

pub struct MascotParticle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub max_life: f32,
    /// 0 = ♥, 1 = ♪, 2 = z, 3 = !, 4 = ✦, 5 = ⏭
    pub kind: u8,
}

/// Независимый экземпляр поведения (отдельный для окна Ostinato и отдельный для рабочего стола)
pub struct MascotBehaviorInstance {
    pub facing_right: bool,
    pub state: MascotState,
    pub state_timer: f32,
    pub next_decision_in: f32,
    pub pause_elapsed: f32,
    pub anim_time: f32,
    pub music_phase: f64,
    pub sprite_time: f64,
    last_anim_state: MascotState,
    pub walk_phase: f32,
    // 2nd-order пружины (живая упругость без резких обрывов)
    pub squash_y: f32,
    pub squash_vel: f32,
    pub tilt_rad: f32,
    pub antenna_sway: f32,
    pub antenna_vel: f32,

    // Плавные бленд-каналы поз (убирают 1-кадровые скачки при смене состояний)
    pub sit_blend: f32,
    pub sleep_blend: f32,
    pub dance_blend: f32,
    pub bounce_flash: f32,
    pub air_bounce_t: f32,
    pub trail_vel: Vec2,

    pub shake_energy: f32,
    pub gaze_smooth: Vec2,
    pub hover_glow: f32,
    pub land_ring_t: f32,
    pub voice_listening: bool,
    pub speech: Option<(String, Instant, f32)>,
    pub ai_banner: Option<MascotAiBanner>,
    pub particles: Vec<MascotParticle>,
    pub phrase_idx: usize,
    pub rng: u32,
    pub last_sleep_z_at: Instant,
    pub last_note_at: Instant,
}

impl MascotBehaviorInstance {
    pub fn new(seed: u32) -> Self {
        Self {
            facing_right: false,
            state: MascotState::Wave,
            state_timer: 0.0,
            next_decision_in: 2.0,
            pause_elapsed: 0.0,
            anim_time: 0.0,
            music_phase: 0.0,
            sprite_time: 0.0,
            last_anim_state: MascotState::Wave,
            walk_phase: 0.0,
            squash_y: 1.0,
            squash_vel: 0.0,
            tilt_rad: 0.0,
            antenna_sway: 0.0,
            antenna_vel: 0.0,
            sit_blend: 0.0,
            sleep_blend: 0.0,
            dance_blend: 0.0,
            bounce_flash: 0.0,
            air_bounce_t: 0.0,
            trail_vel: Vec2::ZERO,
            shake_energy: 0.0,
            gaze_smooth: Vec2::ZERO,
            hover_glow: 0.0,
            land_ring_t: 0.0,
            voice_listening: false,
            speech: None,
            ai_banner: None,
            particles: Vec::with_capacity(20),
            phrase_idx: 0,
            rng: seed,
            last_sleep_z_at: Instant::now(),
            last_note_at: Instant::now(),
        }
    }

    pub fn next_rand_f32(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x & 0x00FF_FFFF) as f32 / 16_777_215.0
    }

    pub fn say(&mut self, text: impl Into<String>, secs: f32) {
        self.speech = Some((text.into(), Instant::now(), secs.clamp(1.2, 6.0)));
    }

    pub fn spawn_particle(&mut self, kind: u8, spread_x: f32) {
        if self.particles.len() >= 22 {
            self.particles.remove(0);
        }
        let r1 = (self.next_rand_f32() - 0.5) * 2.0;
        let r2 = self.next_rand_f32();
        self.particles.push(MascotParticle {
            x: r1 * spread_x,
            y: -14.0 - r2 * 14.0,
            vx: r1 * 22.0,
            vy: -(25.0 + r2 * 24.0),
            life: 0.0,
            max_life: 1.05 + r2 * 0.65,
            kind,
        });
    }

    /// Мягкий пружинный импульс сжатия/вытяжения
    pub fn impulse_squash(&mut self, target_sq: f32, vel_kick: f32) {
        self.squash_y = target_sq.clamp(0.64, 1.38);
        self.squash_vel = (self.squash_vel + vel_kick).clamp(-8.0, 8.0);
    }

    /// Боковой пинок пружине антенны (при резких разворотах, ударе о стенку, броске)
    pub fn impulse_antenna(&mut self, kick: f32) {
        self.antenna_vel = (self.antenna_vel + kick).clamp(-9.0, 9.0);
    }

    pub fn trigger_state(&mut self, st: MascotState, duration: f32) {
        self.state = st;
        self.state_timer = 0.0;
        self.next_decision_in = duration;
    }

    pub fn trigger_air_bounce(&mut self, wall_push_dir: f32) {
        self.air_bounce_t = 0.34;
        self.bounce_flash = 1.0;
        self.trigger_state(MascotState::Bounce, 0.42);
        self.impulse_squash(0.84, 1.4);
        self.impulse_antenna(wall_push_dir * 4.5);
        self.spawn_particle(3, 16.0);
    }

    pub fn on_pet_click(&mut self, cfg: &MascotConfig, is_playing: bool) {
        self.pause_elapsed = 0.0;
        self.trigger_state(MascotState::Happy, 2.4);
        self.impulse_squash(1.16, 1.4);
        self.impulse_antenna(if self.facing_right { 2.4 } else { -2.4 });
        for _ in 0..3 {
            self.spawn_particle(0, 22.0);
        }
        if cfg.speech_bubbles {
            const LINES_PLAY: &[&str] = &[
                "Качает! ♪",
                "Ости на связи~",
                "Хороший вкус ♥",
                "Ещё громче?",
                "Ловим ритм ♪",
            ];
            const LINES_IDLE: &[&str] = &[
                "Включим что-нибудь?",
                "Ости тут~",
                "Жду трек ♪",
                "Бип-боп~",
                "Погнали слушать!",
            ];
            let pool = if is_playing { LINES_PLAY } else { LINES_IDLE };
            let msg = pool[self.phrase_idx % pool.len()];
            self.phrase_idx = self.phrase_idx.wrapping_add(1);
            self.say(msg, 2.4);
        }
    }

    pub fn check_shake_surprise(&mut self, speech_enabled: bool) {
        if self.shake_energy > 0.72 && self.state != MascotState::Surprised {
            self.trigger_state(MascotState::Surprised, 1.7);
            self.impulse_squash(1.14, 1.2);
            self.impulse_antenna(5.0);
            self.spawn_particle(3, 20.0);
            if speech_enabled {
                self.say("Ой-ой, голова кружится!", 2.1);
            }
        }
    }

    pub fn update_gaze_towards(&mut self, dt: f32, head_pos: Pos2, ptr_opt: Option<Pos2>, is_hovered: bool) {
        let dir_x = if self.facing_right { 0.42 } else { -0.42 };
        let target = if let Some(ptr) = ptr_opt {
            let d = ptr - head_pos;
            let dist = d.length();
            if dist < 440.0 && dist > 1.0 {
                let weight = (1.0 - dist / 440.0).clamp(0.18, 1.0);
                Vec2::new(
                    (d.x / 120.0).clamp(-1.0, 1.0) * weight,
                    (d.y / 110.0).clamp(-0.75, 0.75) * weight,
                )
            } else {
                Vec2::new(dir_x, 0.0)
            }
        } else {
            Vec2::new(dir_x, 0.0)
        };
        let k = 1.0 - (-dt * 11.0).exp();
        self.gaze_smooth += (target - self.gaze_smooth) * k;

        let hg_target = if is_hovered { 1.0_f32 } else { 0.0_f32 };
        self.hover_glow += (hg_target - self.hover_glow) * (1.0 - (-dt * 12.0).exp());
    }

    pub fn step_common_timers(&mut self, dt: f32, tempo_mult: f32) {
        self.anim_time = (self.anim_time + dt) % 10_000.0;
        // Монотонные интеграторы фазы (исключают скачки/тряску при изменении tempo_mult!)
        let smooth_tempo = tempo_mult.clamp(0.75, 1.35);
        self.music_phase += (dt * smooth_tempo) as f64;
        if self.state != self.last_anim_state {
            self.last_anim_state = self.state;
            self.sprite_time = 0.0;
        }
        let sprite_rate = match self.state {
            MascotState::Dance | MascotState::Vibe | MascotState::Headbang => smooth_tempo,
            MascotState::Chill => 0.78,
            MascotState::Run => 1.35,
            MascotState::Sleep => 0.42,
            MascotState::Sit | MascotState::SitEdge => 0.55,
            _ => 1.0,
        };
        self.sprite_time += (dt * sprite_rate) as f64;
        self.state_timer += dt;

        if self.air_bounce_t > 0.0 {
            self.air_bounce_t = (self.air_bounce_t - dt).max(0.0);
        }
        if self.bounce_flash > 0.0 {
            self.bounce_flash = (self.bounce_flash - dt * 4.2).max(0.0);
        }

        // Критически демпфированная пружина squash-and-stretch (плавно без дрожания!)
        let sq_acc = (1.0 - self.squash_y) * 225.0 - self.squash_vel * 30.0;
        self.squash_vel = (self.squash_vel + sq_acc * dt).clamp(-6.0, 6.0);
        self.squash_y = (self.squash_y + self.squash_vel * dt).clamp(0.74, 1.24);

        // Критически демпфированная антенна (спокойное плавное покачивание без вибрации)
        let target_ant = ((self.music_phase * 2.2).sin() as f32 * 0.11).clamp(-0.35, 0.35);
        let ant_acc = (target_ant - self.antenna_sway) * 100.0 - self.antenna_vel * 20.0;
        self.antenna_vel = (self.antenna_vel + ant_acc * dt).clamp(-6.0, 6.0);
        self.antenna_sway = (self.antenna_sway + self.antenna_vel * dt).clamp(-0.60, 0.60);

        // Плавные бленд-каналы поз (убирают 1-кадровые рывки при смене состояния)
        let sit_target = if matches!(self.state, MascotState::Sit | MascotState::SitEdge | MascotState::Sleep) {
            1.0_f32
        } else {
            0.0_f32
        };
        let sleep_target = if self.state == MascotState::Sleep { 1.0_f32 } else { 0.0_f32 };
        let dance_target = if self.state.is_musical() { 1.0_f32 } else { 0.0_f32 };
        let blend_k = 1.0 - (-dt * 11.5).exp();
        self.sit_blend += (sit_target - self.sit_blend) * blend_k;
        self.sleep_blend += (sleep_target - self.sleep_blend) * (1.0 - (-dt * 6.5).exp());
        self.dance_blend += (dance_target - self.dance_blend) * blend_k;

        self.shake_energy *= (-dt * 3.6).exp();
        if self.land_ring_t > 0.0 {
            self.land_ring_t = (self.land_ring_t + dt * 2.4).min(1.0);
            if self.land_ring_t >= 1.0 {
                self.land_ring_t = 0.0;
            }
        }

        for p in &mut self.particles {
            p.life += dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vx *= 0.97;
        }
        self.particles.retain(|p| p.life < p.max_life);

        if let Some((_, at, dur)) = &self.speech {
            if at.elapsed().as_secs_f32() >= *dur {
                self.speech = None;
            }
        }
        if let Some(banner) = &self.ai_banner {
            let expired = match banner {
                MascotAiBanner::Listening { started, .. } => started.elapsed().as_secs_f32() >= 16.0,
                MascotAiBanner::Thinking { started } => started.elapsed().as_secs_f32() >= 52.0,
                MascotAiBanner::Reply { started, duration_sec, .. } => {
                    !self.voice_listening && started.elapsed().as_secs_f32() >= *duration_sec
                }
            };
            if expired {
                self.ai_banner = None;
            }
        }
    }

    /// Логика поведения на все 21 состояние (возвращает true, если ИИ решил совершить прыжок Jump)
    #[allow(clippy::too_many_arguments)]
    pub fn step_ai(
        &mut self,
        dt: f32,
        cfg: &MascotConfig,
        is_playing: bool,
        beat: f32,
        sub_bass: f32,
        tempo_mult: f32,
        is_hovered: bool,
        is_dragging: bool,
        on_window_edge: bool,
        allow_jump: bool,
    ) -> bool {
        self.step_common_timers(dt, tempo_mult);

        if is_dragging {
            self.pause_elapsed = 0.0;
            if self.shake_energy > 0.72 {
                if self.state != MascotState::Surprised {
                    self.state = MascotState::Surprised;
                    self.state_timer = 0.0;
                }
            } else if self.state == MascotState::Surprised {
                if self.shake_energy < 0.25 && self.state_timer > 0.85 {
                    self.state = MascotState::Drag;
                    self.state_timer = 0.0;
                }
            } else {
                self.state = MascotState::Drag;
            }
            return false;
        }

        if matches!(
            self.state,
            MascotState::Fall | MascotState::Jump | MascotState::ClimbWall | MascotState::ClimbCeiling
        ) || self.air_bounce_t > 0.0
        {
            if matches!(self.state, MascotState::ClimbWall | MascotState::ClimbCeiling) {
                self.walk_phase = (self.walk_phase + dt * 7.4) % std::f32::consts::TAU;
            }
            return false;
        }

        if is_playing {
            self.pause_elapsed = 0.0;
        } else {
            self.pause_elapsed += dt;
        }

        if is_hovered {
            if matches!(self.state, MascotState::Walk | MascotState::Run) {
                self.state = if is_playing {
                    MascotState::Dance
                } else if on_window_edge {
                    MascotState::SitEdge
                } else {
                    MascotState::Idle
                };
                self.state_timer = 0.0;
            }
            self.tilt_rad += (0.0 - self.tilt_rad) * (1.0 - (-dt * 10.0).exp());
            return false;
        }

        let mut want_jump = false;

        if self.state.is_transient_reaction() {
            if self.state_timer >= self.next_decision_in {
                self.state = if is_playing {
                    MascotState::Dance
                } else if on_window_edge {
                    MascotState::SitEdge
                } else {
                    MascotState::Idle
                };
                self.state_timer = 0.0;
                self.next_decision_in = 3.2 + self.next_rand_f32() * 4.5;
            }
        } else if is_playing {
            if self.state == MascotState::Sleep {
                self.trigger_state(MascotState::Stretch, 1.35);
                self.squash_y = 1.18;
            } else {
                let b = if cfg.beat_reactive { beat } else { 0.0 };
                let sub = if cfg.beat_reactive { sub_bass } else { 0.0 };

                if (sub > 0.68 || b > 0.76) && !matches!(self.state, MascotState::Walk | MascotState::Run) {
                    if self.state != MascotState::Headbang {
                        self.state = MascotState::Headbang;
                        self.state_timer = 0.0;
                    }
                } else if b > 0.48
                    && !matches!(
                        self.state,
                        MascotState::Walk | MascotState::Run | MascotState::Headbang
                    )
                {
                    if self.state != MascotState::Vibe {
                        self.state = MascotState::Vibe;
                        self.state_timer = 0.0;
                    }
                } else if self.state == MascotState::Headbang && b < 0.34 && sub < 0.45 && self.state_timer > 1.25 {
                    self.state = MascotState::Vibe;
                    self.state_timer = 0.0;
                } else if self.state == MascotState::Vibe && b < 0.22 && self.state_timer > 1.35 {
                    self.state = MascotState::Dance;
                    self.state_timer = 0.0;
                } else if matches!(self.state, MascotState::Idle | MascotState::Sit | MascotState::SitEdge) {
                    self.state = if b < 0.14 {
                        MascotState::Chill
                    } else {
                        MascotState::Dance
                    };
                    self.state_timer = 0.0;
                    self.next_decision_in = 4.0 + self.next_rand_f32() * 5.0;
                }

                if self.state_timer >= self.next_decision_in {
                    self.state_timer = 0.0;
                    let r = self.next_rand_f32();
                    if cfg.walking_enabled && r < 0.18 {
                        self.state = MascotState::Walk;
                        self.facing_right = self.next_rand_f32() > 0.5;
                        self.next_decision_in = 2.2 + self.next_rand_f32() * 3.0;
                    } else if cfg.walking_enabled && r < 0.27 && b > 0.28 {
                        self.state = MascotState::Run;
                        self.facing_right = self.next_rand_f32() > 0.5;
                        self.next_decision_in = 1.5 + self.next_rand_f32() * 1.9;
                    } else if allow_jump && cfg.walking_enabled && r < 0.34 {
                        want_jump = true;
                        self.next_decision_in = 1.0;
                    } else if b < 0.16 && r < 0.65 {
                        self.state = MascotState::Chill;
                        self.next_decision_in = 4.0 + self.next_rand_f32() * 4.5;
                    } else {
                        self.state = if b > 0.44 {
                            MascotState::Vibe
                        } else {
                            MascotState::Dance
                        };
                        self.next_decision_in = 4.2 + self.next_rand_f32() * 5.5;
                    }
                }

                if cfg.speech_bubbles && b > 0.40 && self.last_note_at.elapsed() >= Duration::from_millis(1350) {
                    self.last_note_at = Instant::now();
                    self.spawn_particle(1, 24.0);
                }
            }
        } else {
            if self.pause_elapsed > 25.0 {
                if self.state != MascotState::Sleep {
                    self.state = MascotState::Sleep;
                    self.state_timer = 0.0;
                }
                if cfg.speech_bubbles && self.last_sleep_z_at.elapsed() >= Duration::from_millis(1700) {
                    self.last_sleep_z_at = Instant::now();
                    self.spawn_particle(2, 12.0);
                }
            } else if self.state.is_musical() {
                self.state = if on_window_edge {
                    MascotState::SitEdge
                } else {
                    MascotState::Idle
                };
                self.state_timer = 0.0;
                self.next_decision_in = 2.4 + self.next_rand_f32() * 3.0;
            } else if self.state_timer >= self.next_decision_in {
                self.state_timer = 0.0;
                let r = self.next_rand_f32();
                if matches!(self.state, MascotState::Sit | MascotState::SitEdge) && r < 0.24 {
                    self.state = MascotState::Stretch;
                    self.next_decision_in = 1.65;
                } else if cfg.walking_enabled && r < 0.36 {
                    self.state = MascotState::Walk;
                    self.facing_right = self.next_rand_f32() > 0.5;
                    self.next_decision_in = 2.2 + self.next_rand_f32() * 3.2;
                } else if cfg.walking_enabled && r < 0.44 {
                    self.state = MascotState::Run;
                    self.facing_right = self.next_rand_f32() > 0.5;
                    self.next_decision_in = 1.3 + self.next_rand_f32() * 1.7;
                } else if allow_jump && cfg.walking_enabled && r < 0.49 {
                    want_jump = true;
                    self.next_decision_in = 1.0;
                } else if r < 0.76 {
                    self.state = if on_window_edge {
                        MascotState::SitEdge
                    } else {
                        MascotState::Sit
                    };
                    self.next_decision_in = 3.6 + self.next_rand_f32() * 4.6;
                } else {
                    self.state = MascotState::Idle;
                    self.next_decision_in = 2.4 + self.next_rand_f32() * 3.4;
                }
            }
        }

        if self.state == MascotState::Walk {
            self.walk_phase = (self.walk_phase + dt * 7.8) % std::f32::consts::TAU;
        } else if self.state == MascotState::Run {
            self.walk_phase = (self.walk_phase + dt * 13.5) % std::f32::consts::TAU;
        }

        // Не наклоняем и не крутим маскота на бит — корпус остаётся стабильным и ровным
        self.tilt_rad += (0.0 - self.tilt_rad) * (1.0 - (-dt * 14.0).exp());

        want_jump
    }
}

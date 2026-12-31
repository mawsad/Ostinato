mod command_palette;
mod library_ui;
mod panels_ui;
mod player_ui;
mod popups;
mod search_ui;
mod stats_ui;

use crate::ai::{AiAction, AiEngine, AiEvent, AiPlayerContext};
use crate::api::*;
use crate::anticensor::{self, AntiCensorStore};
use crate::audio::{cached_audio_path, list_audio_output_devices, remove_cached_audio, sanitize_filename, spawn_audio_engine, AudioCmd, SharedAudioState, StreamBuffer, FFT_BANDS};
use crate::black_hole::BlackHoleRenderer;
use crate::discord::{spawn_discord_rpc, DiscordCmd};
use crate::mascot::{MascotEngine, MascotFrameEditor, MascotTrackSnapshot};
use crate::rating_card::render_and_copy_stats_card;
use crate::smtc::{spawn_smtc, SmtcCmd, SmtcEvent};
use crate::stats::ListeningStats;
use crate::models::*;
use crate::providers::*;
use crate::theme::*;
use crate::ui_widgets::*;
use crate::voice::{VoiceCommand, VoiceEngine, VoiceEvent};
use crate::win_sys::*;
use crate::ytmusic::*;
use eframe::egui::{self, Color32, FontId, Rounding, Sense, Stroke, Vec2};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use rand::seq::SliceRandom;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tray_icon::{menu::MenuEvent, MouseButton, MouseButtonState, TrayIcon, TrayIconEvent};

#[derive(Clone)]
pub struct WaveCarouselCard {
    pub station: String,
    pub label: String,
    pub top_sub: Option<&'static str>,
    pub pill_label: String,
    pub is_artist: bool,
    pub avatar_url: Option<String>,
    pub ym_mood: Option<(&'static str, &'static str)>,
}

#[derive(Clone)]
pub enum CardMenuTarget {
    Playlist(PlaylistEntry),
    Album(AlbumItem),
}

#[derive(Clone, PartialEq)]
pub struct NavSnapshot {
    pub active_tab: LeftTab,
    pub library_section: u8,
    pub viewing_collection: bool,
    pub collection_key: String,
    pub viewing_artist_key: Option<(TrackProvider, String, String)>,
    pub viewing_artist_releases: bool,
    pub viewing_artist_tracks: bool,
    pub viewing_sublist: bool,
    pub queue_subtab_history: bool,
}

#[derive(Clone)]
pub struct NavCollectionCache {
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub mix_id: Option<String>,
    pub album_id: Option<String>,
    pub source: Option<PlaylistSource>,
    pub return_to_search: bool,
    pub tracks: Vec<TrackItem>,
}

#[derive(Clone)]
pub struct NavEntry {
    pub sig: NavSnapshot,
    pub collection: Option<NavCollectionCache>,
    pub artist_profile: Option<Arc<ArtistProfile>>,
    pub return_to_library_from_artist: bool,
}

pub enum FileDialogKind {
    OobeLocalFolder,
    LocalMusicFolder,
    ExportMp3Folder,
    CustomCover {
        cover_key: String,
        ym_upload_kind: Option<u64>,
    },
    ImportSkinZip,
    ExportSkinZip {
        skin_dir: PathBuf,
        pal: ThemePalette,
        has_bound_mascot: bool,
    },
    SkinBgImage,
    SkinStickerMain,
    SkinStickerIdle,
    MascotZip,
    MascotFolder,
    SkinFont,
    SkinIcon {
        key: &'static str,
    },
    StartupSound,
}

pub struct OstinatoApp {
    pub config: AppConfig,
    pub base_palette: ThemePalette,
    pub chameleon_target: Option<((u8, u8, u8), (u8, u8, u8), (u8, u8, u8))>,
    pub chameleon_cur: ([f32; 3], [f32; 3], [f32; 3]),
    pub chameleon_cover_id: Option<String>,
    pub chameleon_cache: HashMap<String, ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8))>,
    pub chameleon_animating: bool,
    pub skin_assets: LoadedSkinAssets,
    pub available_skins: Vec<String>,
    pub new_skin_name: String,
    pub smooth_beat: f32,
    pub smooth_sub_bass: f32,
    pub nebula_v2_phase: f32,
    pub smooth_fft: [f32; FFT_BANDS],
    pub active_stream_buf: Option<Arc<StreamBuffer>>,
    pub audio_devices: Vec<String>,
    pub show_vibe_advanced: bool,
    pub active_vibe: VibeSettings,

    pub screen: AppScreen,
    pub active_tab: LeftTab,
    pub playback_ctx: PlaybackContext,

    pub auth_rx: Option<Receiver<AuthMsg>>,
    pub device_code_text: Option<String>,
    pub device_verify_url: Option<String>,
    pub auth_status: String,
    pub manual_mode: bool,
    pub copied_feedback_until: Option<Instant>,

    pub api_tx: Sender<ApiMsg>,
    pub api_rx: Receiver<ApiMsg>,
    pub ym_uid: Option<u64>,
    pub liked_ids: Vec<String>,
    pub sync_status: String,

    pub audio_tx: Sender<AudioCmd>,
    pub audio_state: Arc<SharedAudioState>,
    pub play_seq: Arc<AtomicU64>,
    pub preloaded_audio: Option<(String, Arc<Vec<u8>>)>,
    pub preloading_track_id: Option<String>,
    pub preload_checked_id: Option<String>,
    pub crossfade_triggered_for: Option<String>,

    pub hotkey_mgr: Option<GlobalHotKeyManager>,
    pub registered_hotkeys: Vec<HotKey>,
    pub hotkey_map: HashMap<u32, BindAction>,
    pub bg_hotkey_map: Arc<Mutex<HashMap<u32, BindAction>>>,
    pub hk_rx: Receiver<(u32, bool)>,
    pub _tray_icon: Option<TrayIcon>,
    pub tray_wake_rx: Receiver<()>,

    pub token_input: String,
    pub show_token: bool,
    pub ytm_cookie_input: String,
    pub show_ytm_cookie: bool,
    pub ytm_manual_mode: bool,
    pub ytm_connected: bool,
    pub ytm_account_name: Option<String>,
    pub ytm_playlists: Vec<PlaylistEntry>,
    pub ytm_liked_tracks: Vec<TrackItem>,
    pub ytm_login_cancel: Option<Arc<AtomicBool>>,
    pub sc_token_input: String,
    pub show_sc_token: bool,
    pub sc_manual_mode: bool,
    pub sc_connected: bool,
    pub sc_uid: Option<u64>,
    pub sc_account_name: Option<String>,
    pub sc_playlists: Vec<PlaylistEntry>,
    pub sc_cloud_liked_tracks: Vec<TrackItem>,
    pub sc_liked_artists: Vec<LikedArtistItem>,
    pub sc_login_cancel: Option<Arc<AtomicBool>>,
    pub likes_filter: Option<TrackProvider>,
    pub library_provider_filter: Option<TrackProvider>,
    pub visible_likes: Vec<TrackItem>,
    pub oobe_stage: OobeStage,
    pub oobe_started_at: Instant,
    pub oobe_stage_at: Instant,
    pub oobe_status: String,
    pub oobe_busy: bool,
    pub eula_checkbox_checked: bool,
    pub oobe_force_show_eula: bool,
    pub rebinding_action: Option<String>,

    pub is_playing: bool,
    pub is_sleep_mode: bool,
    pub current_pos: f32,
    pub current_track: Option<TrackItem>,
    pub track_audio_loaded: bool,
    pub track_transition_start: Instant,
    pub prev_cover_url: Option<String>,
    pub track_slide_dir: f32,
    pub dev_console_open: bool,
    pub dev_console_filter: u8,
    pub track_load_started_at: Option<Instant>,
    pub last_ttfs_ms: Option<u64>,

    pub show_lyrics: bool,
    pub lyrics_track_id: Option<String>,
    pub lyrics_loading: bool,
    pub lyrics_synced: bool,
    pub lyrics_lines: Vec<LyricLine>,

    pub wave_buffer: VecDeque<TrackItem>,
    pub wave_loading: bool,
    pub wave_loading_since: Option<Instant>,
    pub wave_batch_id: Option<String>,
    pub wave_seen_ids: VecDeque<String>,
    pub ym_cloud_playlists: Vec<PlaylistEntry>,
    pub liked_albums: Vec<AlbumItem>,
    pub unliked_album_ids: Vec<String>,
    pub ym_liked_artists: Vec<LikedArtistItem>,
    pub ytm_liked_artists: Vec<LikedArtistItem>,
    pub liked_artists: Vec<LikedArtistItem>,
    pub liked_tracks: Vec<TrackItem>,
    pub playlists: Vec<PlaylistEntry>,
    pub custom_playlists: Vec<CustomMixPlaylist>,
    pub new_mix_name: String,
    pub pending_mix_track: Option<TrackItem>,
    pub selected_playlist: usize,
    pub playlist_tracks: Vec<TrackItem>,
    pub library_section: u8,
    pub viewing_collection: bool,
    pub collection_title: String,
    pub collection_subtitle: String,
    pub collection_cover: Option<String>,
    pub collection_mix_id: Option<String>,
    pub collection_source: Option<PlaylistSource>,
    pub new_pl_target: TrackProvider,
    pub pending_delete_playlist: Option<PlaylistEntry>,
    pub active_pool: Vec<TrackItem>,
    pub current_pool_idx: Option<usize>,
    pub shuffle_order: Vec<usize>,
    pub shuffle_ptr: usize,


    pub user_queue: VecDeque<TrackItem>,
    pub history: VecDeque<TrackItem>,
    pub queue_subtab_history: bool,

    pub search_provider: TrackProvider,
    pub search_query: String,
    pub search_artists: Vec<ArtistItem>,
    pub search_albums: Vec<AlbumItem>,
    pub search_tracks: Vec<TrackItem>,
    pub search_header: String,
    pub viewing_sublist: bool,
    pub last_search_tracks: Vec<TrackItem>,
    pub last_search_header: String,
    pub local_tracks: Vec<TrackItem>,
    pub discord_tx: Sender<DiscordCmd>,
    pub last_icon_accent: (u8, u8, u8),
    pub config_dirty_at: Option<Instant>,
    pub skin_dirty_at: Option<Instant>,
    pub seek_lock: Option<(f32, Instant)>,
    pub beat_ripples: Vec<f32>,
    pub prev_beat: f32,
    pub nebula_phase: f32,
    pub nebula_hue_offset: f32,
    pub nebula_hue_target: f32,
    pub nebula_hue_step: u32,
    pub nebula_last_hop_at: Instant,
    pub mascot_edit_mode: bool,
    pub theme_studio_tab: u8,
    pub show_skin_presets: bool,
    pub mascot_show_advanced: bool,
    pub show_skin_icons: bool,
    pub viewing_artist: Option<Arc<ArtistProfile>>,
    pub artist_loading: bool,
    pub return_to_search_from_collection: bool,
    pub return_to_library_from_artist: bool,
    pub last_mem_gc_at: Instant,
    pub last_ws_trim_at: Instant,
    pub pending_ws_trim: bool,
    pub avatar_lightbox_open: bool,
    pub avatar_lightbox_data: Option<(String, String, (u8, u8, u8))>,
    pub update_available: Option<GithubReleaseInfo>,
    pub update_checking: bool,
    pub update_installing: bool,
    pub update_status: String,

    pub viewing_artist_releases: bool,
    pub viewing_artist_tracks: bool,
    pub artist_tracks_query: String,
    pub artist_releases_filter: u8,
    pub keybinds_modal_open: bool,
    pub library_filter_query: String,
    pub library_compact_view: bool,
    pub player_more_open: bool,
    pub player_more_pinned: bool,
    pub player_more_anchor: egui::Pos2,
    pub player_more_sub: u8,
    pub player_more_last_sub: u8,
    pub player_more_leave_at: Option<Instant>,
    pub player_more_sub_leave_at: Option<Instant>,
    pub artist_picker_popup: Option<(TrackProvider, Vec<ArtistItem>, egui::Pos2)>,
    pub artist_picker_last: Option<(TrackProvider, Vec<ArtistItem>, egui::Pos2)>,
    pub card_menu_popup: Option<(CardMenuTarget, egui::Pos2)>,
    pub card_menu_last: Option<(CardMenuTarget, egui::Pos2)>,
    pub collection_album_id: Option<String>,
    pub custom_cover_uris: HashMap<String, String>,
    pub renaming_playlist: Option<(PlaylistSource, String)>,
    pub adding_track_to_playlist: Option<PlaylistEntry>,
    pub add_track_search: String,
    pub add_track_candidates: Vec<TrackItem>,
    pub likes_search_query: String,
    pub last_stage_tab: LeftTab,
    pub active_pool_is_ym_likes: bool,
    pub consecutive_track_errors: u8,
    pub sync_status_until: Option<Instant>,
    pub pre_mute_volume: f32,
    pub pending_restore_seek: Option<f32>,
    pub cache_stats_cache: (usize, u64, Instant),
    pub focus_search_next: bool,
    pub wave_provider: TrackProvider,
    pub wave_seq: u64,
    pub wave_station: String,
    pub wave_station_label: String,
    pub playback_source_label: String,
    pub gif_quality_reload_at: Option<Instant>,
    pub wave_show_filters: bool,
    pub wave_carousel_scroll: f32,
    pub wave_carousel_scroll_target: f32,
    pub wave_carousel_last_scroll: Instant,
    pub wave_pill_anim_w: f32,
    pub wave_cards_cache_key: (TrackProvider, String, usize, usize),
    pub wave_cards_cache: Vec<WaveCarouselCard>,
    pub display_volume: f32,
    pub sub_panel_enter_at: Instant,
    pub last_sub_panel_tab: LeftTab,
    pub sub_panel_open_t: f32,
    pub sub_panel_saved_w: f32,
    pub wave_compact_drawer_open: bool,
    pub config_saving_bg: Arc<AtomicBool>,
    pub wave_history: VecDeque<TrackItem>,
    pub yt_link_modal_open: bool,
    pub yt_link_input: String,
    pub yt_link_busy: bool,
    pub yt_link_error: String,
    pub yt_link_result: Option<TrackItem>,
    pub black_hole_gl: Arc<Mutex<BlackHoleRenderer>>,
    pub bh_fbo_tex: Option<egui::TextureHandle>,
    pub bh_fbo_size: [usize; 2],
    pub bh_noise_tex: Option<egui::TextureHandle>,
    pub bh_time: f32,
    pub bh_bass: f32,
    pub bh_mid: f32,
    pub bh_high: f32,
    pub bh_energy: f32,
    pub bh_shockwaves: [f32; 4],
    pub bh_shock_idx: usize,
    pub bh_last_shock_at: Instant,
    pub nav_history: Vec<NavEntry>,
    pub nav_index: usize,
    pub nav_applying: bool,
    pub view_enter_at: Instant,
    pub search_seq: u64,
    pub artist_seq: u64,
    pub collection_seq: u64,
    pub smtc_tx: Sender<SmtcCmd>,
    pub smtc_rx: Receiver<SmtcEvent>,
    pub stats_cache: Option<(u64, u8, crate::stats::StatsSummary)>,
    pub nav_overflow_open: bool,
    pub listening_stats: ListeningStats,
    pub stats_recorded_seq: u64,
    pub stats_period: u8,
    pub stats_period_changed_at: Instant,
    pub stats_reset_confirm_until: Option<Instant>,
    pub autostart_cached: bool,
    pub start_minimized_pending: bool,
    pub cmd_palette_open: bool,
    pub cmd_palette_query: String,
    pub cmd_palette_sel: usize,
    pub cmd_palette_focus: bool,
    pub mascot_engine: MascotEngine,
    pub mascot_editor: MascotFrameEditor,
    pub file_dialog_rx: Option<Receiver<(FileDialogKind, Option<PathBuf>)>>,
    pub voice_engine: VoiceEngine,
    pub voice_duck_cur: f32,
    pub voice_duck_last_sent: f32,
    pub voice_show_calibration: bool,
    pub voice_show_mics: bool,
    pub ai_engine: AiEngine,
    pub ai_chat_open: bool,
    pub ai_chat_input: String,
    pub ai_show_api_key: bool,
    pub ai_show_tts_key: bool,
    pub ai_show_prompt_settings: bool,
    pub ai_show_advanced_tts: bool,
    pub skin_mascot_binding_cache: Option<(String, Option<crate::mascot::SkinMascotBinding>)>,
    pub startup_sound_name_cache: Option<(Option<String>, Option<String>)>,
    pub proxy_test_rx: Option<Receiver<Result<String, String>>>,
    pub proxy_test_status: String,
    pub proxy_show_url: bool,
    pub proxy_sys_cached: Option<String>,
    pub pending_ai_shutdown: Option<Instant>,
    pub ai_show_fish_key: bool,
    pub ai_show_el_key: bool,
    /// Подвкладка в Настройках: 0 = Общие, 1 = ИИ, 2 = Голос, 3 = Сеть
    pub settings_tab: u8,
    pub settings_show_audio_dev: bool,
    pub settings_show_ai_api: bool,
    pub anticensor: AntiCensorStore,
    pub anticensor_share_modal_open: bool,
    pub anticensor_syncing: bool,
    pub anticensor_sync_status: String,
    pub anticensor_active_source: Option<(String, String)>,
    pub ny_greeting_open: bool,
    pub ny_greeting_year: i32,
}


impl OstinatoApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start_minimized: bool) -> Self {
        let config = AppConfig::load();
        crate::net_proxy::sync_global_proxy(&config.proxy);
        cc.egui_ctx
            .add_bytes_loader(Arc::new(crate::net_proxy::ProxyHttpBytesLoader::new()));
        egui_extras::install_image_loaders(&cc.egui_ctx);
        set_gif_quality(config.gif_quality);
        set_gif_speed(config.gif_speed);
        let (pal, skin_assets) = load_theme_and_assets(&cc.egui_ctx, &config.active_theme, Some(config.custom_palette));
        set_active_palette(pal);
        setup_ostinato_theme(&cc.egui_ctx);
        apply_skin_font(&cc.egui_ctx, skin_assets.font_path.as_deref());


        let has_any = config.onboarding_done
            || !config.token.trim().is_empty()
            || !config.ytm_cookie.trim().is_empty()
            || !config.sc_oauth_token.trim().is_empty();
        let screen = if has_any { AppScreen::MainPlayer } else { AppScreen::Onboarding };

        let init_eula_checked = config.eula_accepted;
        let token_input = config.token.clone();
        let ytm_cookie_input = config.ytm_cookie.clone();
        let sc_token_input = config.sc_oauth_token.clone();
        let init_ytm_account_name = if config.ytm_account_name.trim().is_empty() {
            None
        } else {
            Some(config.ytm_account_name.clone())
        };
        let init_sc_uid = if config.sc_uid > 0 { Some(config.sc_uid) } else { None };
        let init_sc_account_name = if config.sc_account_name.trim().is_empty() {
            None
        } else {
            Some(config.sc_account_name.clone())
        };
        let (api_tx, api_rx) = mpsc::channel();
        let ctx_aud_wake = cc.egui_ctx.clone();
        let (audio_tx, audio_state) = spawn_audio_engine(config.output_device.clone(), move || {
            ctx_aud_wake.request_repaint();
        });
        audio_state.update_dsp(config.eq, config.normalize_volume, config.vibe);
        let initial_vibe = config.vibe;
        let audio_devices = list_audio_output_devices();
        let discord_tx = spawn_discord_rpc();
        let (smtc_tx, smtc_rx) = spawn_smtc();
        let listening_stats = ListeningStats::load();
        let autostart_cached = is_autostart_enabled();
        let hotkey_mgr = GlobalHotKeyManager::new().ok();

        let (hk_tx, hk_rx) = mpsc::channel::<(u32, bool)>();
        let ctx_wakeup = cc.egui_ctx.clone();
        let bg_hotkey_map = Arc::new(Mutex::new(HashMap::<u32, BindAction>::new()));
        let bg_hk_ref = Arc::clone(&bg_hotkey_map);

        thread::spawn(move || {
            let receiver = GlobalHotKeyEvent::receiver();
            while let Ok(ev) = receiver.recv() {
                let pressed = ev.state == HotKeyState::Pressed;
                let act = bg_hk_ref.lock().ok().and_then(|m| m.get(&ev.id).copied());
                if pressed {
                    if act == Some(BindAction::Sleep) { force_wake_window_win32(); }
                    let _ = hk_tx.send((ev.id, true));
                    ctx_wakeup.request_repaint();
                } else if act == Some(BindAction::VoicePtt) {
                    let _ = hk_tx.send((ev.id, false));
                    ctx_wakeup.request_repaint();
                }
            }
        });

        let (tray_tx, tray_wake_rx) = mpsc::channel::<()>();
        let (_tray_icon, show_id, quit_id) = build_ostinato_tray();
        let tray_tx_m = tray_tx.clone();
        let ctx_m = cc.egui_ctx.clone();
        thread::spawn(move || {
            let rx = MenuEvent::receiver();
            while let Ok(ev) = rx.recv() {
                if ev.id == quit_id {
                    ctx_m.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                else if ev.id == show_id {
                    force_wake_window_win32();
                    let _ = tray_tx_m.send(());
                    ctx_m.request_repaint();
                }
            }
        });
        let ctx_tr = cc.egui_ctx.clone();
        thread::spawn(move || {
            let rx = TrayIconEvent::receiver();
            while let Ok(ev) = rx.recv() {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                    force_wake_window_win32();
                    let _ = tray_tx.send(());
                    ctx_tr.request_repaint();
                }
            }
        });

        // Отдельный polling-поток удалён: аудиодвижок будит UI напрямую по событию завершения/ошибки трека

        let custom_playlists = load_custom_playlists();
        let available_skins = list_available_skins();
        let restored_track = config.last_track.clone();
        let restored_pos = if restored_track.is_some() { config.last_pos_sec.max(0.0) } else { 0.0 };
        let restored_seek = if restored_pos > 2.0 { Some(restored_pos) } else { None };
        let restored_ctx = config.last_playback_ctx.unwrap_or(PlaybackContext::Playlist);
        let init_primary = match config.primary_provider {
            TrackProvider::Local => TrackProvider::SoundCloud,
            other => other,
        };
        let eff_init_primary = match init_primary {
            TrackProvider::Yandex if !config.token.trim().is_empty() => TrackProvider::Yandex,
            TrackProvider::YouTubeMusic => TrackProvider::YouTubeMusic,
            TrackProvider::SoundCloud => TrackProvider::SoundCloud,
            TrackProvider::Yandex => {
                if !config.ytm_cookie.trim().is_empty() {
                    TrackProvider::YouTubeMusic
                } else {
                    TrackProvider::SoundCloud
                }
            }
            TrackProvider::Local => TrackProvider::SoundCloud,
        };
        let init_new_pl_target = match eff_init_primary {
            TrackProvider::Yandex if !config.token.trim().is_empty() => TrackProvider::Yandex,
            TrackProvider::YouTubeMusic if !config.ytm_cookie.trim().is_empty() => TrackProvider::YouTubeMusic,
            _ => TrackProvider::Local,
        };
        let init_wave_provider = if config.last_wave_station.starts_with("ytm:") {
            TrackProvider::YouTubeMusic
        } else if config.last_wave_station.starts_with("sc:") {
            TrackProvider::SoundCloud
        } else if !config.token.trim().is_empty() && init_primary == TrackProvider::Yandex {
            TrackProvider::Yandex
        } else if init_primary == TrackProvider::Yandex && config.token.trim().is_empty() {
            if !config.ytm_cookie.trim().is_empty() {
                TrackProvider::YouTubeMusic
            } else {
                TrackProvider::SoundCloud
            }
        } else {
            init_primary
        };
        let (def_w_st, def_w_lbl) = init_wave_provider.default_wave_station();
        let restored_wave_station = if config.last_wave_station.trim().is_empty()
            || (init_wave_provider != TrackProvider::Yandex && config.last_wave_station == "user:onyourwave")
        {
            def_w_st.to_string()
        } else {
            config.last_wave_station.clone()
        };
        let restored_wave_label = if config.last_wave_station_label.trim().is_empty()
            || (init_wave_provider != TrackProvider::Yandex && config.last_wave_station == "user:onyourwave")
        {
            def_w_lbl.to_string()
        } else {
            config.last_wave_station_label.clone()
        };
        let restored_pool = config.last_pool.clone();
        let restored_pool_idx = config
            .last_pool_idx
            .filter(|&i| i < restored_pool.len())
            .or_else(|| {
                restored_track
                    .as_ref()
                    .and_then(|rt| restored_pool.iter().position(|t| t.id == rt.id))
            });
        let restored_is_ym_likes = config.last_pool_is_ym_likes;
        let restored_source_label = if !config.last_playback_source_label.trim().is_empty() {
            config.last_playback_source_label.clone()
        } else {
            match restored_ctx {
                PlaybackContext::Wave => restored_wave_label.clone(),
                PlaybackContext::Playlist => if restored_is_ym_likes { "Мне нравится".to_string() } else { "Библиотека".to_string() },
                PlaybackContext::Local => "Локальные файлы".to_string(),
                PlaybackContext::SearchOrArtist => "Поиск".to_string(),
            }
        };
        let restored_stage_tab = if restored_ctx == PlaybackContext::Wave {
            LeftTab::Wave
        } else {
            LeftTab::Likes
        };
        let init_pre_mute = if config.volume > 0.05 { config.volume } else { 0.7 };
        let init_display_vol = config.volume.clamp(0.0, 1.0);
        let voice_engine = VoiceEngine::new(&config.voice, cc.egui_ctx.clone());
        let init_ai_api_open = config.ai.api_key.trim().is_empty()
            && !config.ai.api_base_url.contains("127.0.0.1")
            && !config.ai.api_base_url.contains("localhost");
        let init_tts_vol = config.ai.tts_volume;

        let ny_greeting_opt = if !config.ny_greeting_seen {
            crate::theme::new_year_greeting_year_msk()
        } else {
            None
        };
        let ny_greeting_open = ny_greeting_opt.is_some();
        let ny_greeting_year = ny_greeting_opt.unwrap_or(2027);
        let init_cham_cur = (
            [pal.accent_neon.0 as f32, pal.accent_neon.1 as f32, pal.accent_neon.2 as f32],
            [pal.accent_bright.0 as f32, pal.accent_bright.1 as f32, pal.accent_bright.2 as f32],
            [pal.accent_deep.0 as f32, pal.accent_deep.1 as f32, pal.accent_deep.2 as f32],
        );
        let mut app = Self {
            config,
            base_palette: pal,
            chameleon_target: None,
            chameleon_cur: init_cham_cur,
            chameleon_cover_id: None,
            chameleon_cache: HashMap::new(),
            chameleon_animating: false,
            skin_assets, available_skins, new_skin_name: String::new(), smooth_beat: 0.0,
            smooth_sub_bass: 0.0, nebula_v2_phase: 0.0,
            smooth_fft: [0.0; FFT_BANDS], active_stream_buf: None, audio_devices, show_vibe_advanced: false, active_vibe: initial_vibe,
            screen, active_tab: restored_stage_tab, playback_ctx: restored_ctx,
            auth_rx: None, device_code_text: None, device_verify_url: None, auth_status: String::new(),
            manual_mode: false, copied_feedback_until: None,
            api_tx, api_rx, ym_uid: None, liked_ids: Vec::new(), sync_status: String::new(),
            audio_tx, audio_state, play_seq: Arc::new(AtomicU64::new(0)),
            preloaded_audio: None, preloading_track_id: None, preload_checked_id: None, crossfade_triggered_for: None,
            hotkey_mgr, registered_hotkeys: Vec::new(), hotkey_map: HashMap::new(), bg_hotkey_map, hk_rx, _tray_icon, tray_wake_rx,
            token_input, show_token: false,
            ytm_cookie_input, show_ytm_cookie: false, ytm_manual_mode: false,
            ytm_connected: false,
            ytm_account_name: init_ytm_account_name,
            ytm_playlists: Vec::new(), ytm_liked_tracks: Vec::new(),
            ytm_login_cancel: None,
            sc_token_input, show_sc_token: false, sc_manual_mode: false,
            sc_connected: false,
            sc_uid: init_sc_uid,
            sc_account_name: init_sc_account_name,
            sc_playlists: Vec::new(), sc_cloud_liked_tracks: Vec::new(),
            sc_liked_artists: Vec::new(), sc_login_cancel: None,
            likes_filter: Some(eff_init_primary),
            library_provider_filter: Some(eff_init_primary),
            visible_likes: Vec::new(),
            oobe_stage: OobeStage::Intro, oobe_started_at: Instant::now(), oobe_stage_at: Instant::now(),
            oobe_status: String::new(), oobe_busy: false,
            eula_checkbox_checked: init_eula_checked,
            oobe_force_show_eula: false,
            rebinding_action: None,
            is_playing: false, is_sleep_mode: false, current_pos: restored_pos, current_track: restored_track, track_audio_loaded: false,
            track_transition_start: Instant::now(),
            prev_cover_url: None,
            track_slide_dir: 0.0,
            dev_console_open: false,
            dev_console_filter: 0,
            track_load_started_at: None,
            last_ttfs_ms: None,
            show_lyrics: false, lyrics_track_id: None, lyrics_synced: false, lyrics_loading: false, lyrics_lines: Vec::new(),
            wave_buffer: VecDeque::new(), wave_loading: false, wave_loading_since: None, wave_batch_id: None, wave_seen_ids: VecDeque::new(),
            ym_cloud_playlists: Vec::new(),
            liked_albums: Vec::new(),
            ym_liked_artists: Vec::new(),
            ytm_liked_artists: Vec::new(),
            liked_artists: Vec::new(),
            liked_tracks: Vec::new(),
            playlists: Vec::new(), custom_playlists, new_mix_name: String::new(), pending_mix_track: None,
            selected_playlist: 0, playlist_tracks: Vec::new(),
            library_section: 0, viewing_collection: false,
            collection_title: String::new(), collection_subtitle: String::new(),
            collection_cover: None, collection_mix_id: None, collection_source: None, new_pl_target: init_new_pl_target, pending_delete_playlist: None,
            active_pool: restored_pool, current_pool_idx: restored_pool_idx,
            shuffle_order: Vec::new(), shuffle_ptr: 0,
            user_queue: VecDeque::new(), history: VecDeque::new(), queue_subtab_history: false,
            search_provider: eff_init_primary, search_query: String::new(), search_artists: Vec::new(),
            search_albums: Vec::new(), search_tracks: Vec::new(), search_header: String::new(),
            viewing_sublist: false, last_search_tracks: Vec::new(), last_search_header: String::new(),
            local_tracks: Vec::new(),
            discord_tx, unliked_album_ids: Vec::new(), last_icon_accent: (0, 0, 0),
            config_dirty_at: None, skin_dirty_at: None,
            seek_lock: None, beat_ripples: Vec::new(), prev_beat: 0.0, nebula_phase: 0.0, nebula_hue_offset: 0.0, nebula_hue_target: 0.0, nebula_hue_step: 1, nebula_last_hop_at: Instant::now(),
            mascot_edit_mode: false,
            theme_studio_tab: 0,
            show_skin_presets: false,
            mascot_show_advanced: false,
            show_skin_icons: false,
            viewing_artist: None, artist_loading: false, return_to_search_from_collection: false, return_to_library_from_artist: false,
            last_mem_gc_at: Instant::now(), last_ws_trim_at: Instant::now(), pending_ws_trim: false,
            avatar_lightbox_open: false, avatar_lightbox_data: None,
            update_available: None, update_checking: false, update_installing: false, update_status: String::new(),
            viewing_artist_releases: false,
            viewing_artist_tracks: false,
            artist_tracks_query: String::new(),
            artist_releases_filter: 0,
            keybinds_modal_open: false,
            library_filter_query: String::new(),
            library_compact_view: false,
            player_more_open: false,
            player_more_pinned: false,
            player_more_anchor: egui::pos2(0.0, 0.0),
            player_more_sub: 0,
            player_more_last_sub: 0,
            player_more_leave_at: None,
            player_more_sub_leave_at: None,
            artist_picker_popup: None,
            artist_picker_last: None,
            card_menu_popup: None,
            card_menu_last: None,
            collection_album_id: None,
            custom_cover_uris: HashMap::new(),
            renaming_playlist: None,
            adding_track_to_playlist: None,
            add_track_search: String::new(),
            add_track_candidates: Vec::new(),
            likes_search_query: String::new(),
            last_stage_tab: restored_stage_tab,
            active_pool_is_ym_likes: restored_is_ym_likes,
            consecutive_track_errors: 0,
            sync_status_until: None,
            pre_mute_volume: init_pre_mute,
            pending_restore_seek: restored_seek,
            cache_stats_cache: (0, 0, Instant::now() - Duration::from_secs(60)),
            focus_search_next: false,
            wave_provider: init_wave_provider,
            wave_seq: 0,
            wave_station: restored_wave_station,
            wave_station_label: restored_wave_label,
            playback_source_label: restored_source_label,
            gif_quality_reload_at: None,
            wave_show_filters: false,
            wave_carousel_scroll: 0.0,
            wave_carousel_scroll_target: 0.0,
            wave_carousel_last_scroll: Instant::now(),
            wave_pill_anim_w: 164.0,
            wave_cards_cache_key: (TrackProvider::Local, String::new(), usize::MAX, usize::MAX),
            wave_cards_cache: Vec::new(),
            display_volume: init_display_vol,
            sub_panel_enter_at: Instant::now(),
            last_sub_panel_tab: if restored_stage_tab == LeftTab::Wave { LeftTab::Likes } else { restored_stage_tab },
            sub_panel_open_t: if restored_stage_tab == LeftTab::Wave { 0.0 } else { 1.0 },
            sub_panel_saved_w: 296.0,
            wave_compact_drawer_open: false,
            config_saving_bg: Arc::new(AtomicBool::new(false)),
            wave_history: VecDeque::new(),
            yt_link_modal_open: false,
            yt_link_input: String::new(),
            yt_link_busy: false,
            yt_link_error: String::new(),
            yt_link_result: None,
            black_hole_gl: Arc::new(Mutex::new(BlackHoleRenderer::default())),
            bh_fbo_tex: None,
            bh_fbo_size: [0, 0],
            bh_noise_tex: None,
            bh_time: 0.0,
            bh_bass: 0.0,
            bh_mid: 0.0,
            bh_high: 0.0,
            bh_energy: 0.0,
            bh_shockwaves: [-1.0; 4],
            bh_shock_idx: 0,
            bh_last_shock_at: Instant::now(),
            nav_history: Vec::with_capacity(32),
            nav_index: 0,
            nav_applying: false,
            view_enter_at: Instant::now(),
            search_seq: 0,
            artist_seq: 0,
            collection_seq: 0,
            smtc_tx,
            smtc_rx,
            stats_cache: None,
            nav_overflow_open: false,
            listening_stats,
            stats_recorded_seq: 0,
            stats_period: 0,
            stats_period_changed_at: Instant::now(),
            stats_reset_confirm_until: None,
            autostart_cached,
            start_minimized_pending: start_minimized,
            cmd_palette_open: false,
            cmd_palette_query: String::new(),
            cmd_palette_sel: 0,
            cmd_palette_focus: false,
            mascot_engine: MascotEngine::new(),
            mascot_editor: MascotFrameEditor::default(),
            file_dialog_rx: None,
            voice_engine,
            voice_duck_cur: 1.0,
            voice_duck_last_sent: 1.0,
            voice_show_calibration: false,
            voice_show_mics: false,
            ai_engine: {
                let mut eng = AiEngine::new(cc.egui_ctx.clone());
                eng.set_tts_volume(init_tts_vol);
                eng
            },
            ai_chat_open: false,
            ai_chat_input: String::new(),
            ai_show_api_key: false,
            ai_show_tts_key: false,
            ai_show_prompt_settings: false,
            ai_show_advanced_tts: false,
            skin_mascot_binding_cache: None,
            startup_sound_name_cache: None,
            proxy_test_rx: None,
            proxy_test_status: String::new(),
            proxy_show_url: true,
            proxy_sys_cached: crate::net_proxy::detect_windows_system_proxy(),
            pending_ai_shutdown: None,
            ai_show_fish_key: false,
            ai_show_el_key: false,
            settings_tab: 0,
            settings_show_audio_dev: false,
            settings_show_ai_api: init_ai_api_open,
            anticensor: AntiCensorStore::load_or_init(),
            anticensor_share_modal_open: false,
            anticensor_syncing: false,
            anticensor_sync_status: String::new(),
            anticensor_active_source: None,
            ny_greeting_open,
            ny_greeting_year,
        };


        if !app.active_pool.is_empty() {
            app.rebuild_shuffle_order();
        }
        cleanup_old_updater_files();
        app.preload_custom_covers(&cc.egui_ctx);
        app.rebuild_combined_playlists();
        app.rebuild_liked_artists();
        app.refresh_local_folder(cc.egui_ctx.clone());
        app.reload_global_hotkeys();
        app.trigger_update_check(cc.egui_ctx.clone(), true);
        if app.config.anticensor_enabled {
            app.trigger_anticensor_community_sync(cc.egui_ctx.clone(), true);
        }
        if !app.config.token.trim().is_empty() {
            app.trigger_ym_init(cc.egui_ctx.clone());
        }
        if !app.config.ytm_cookie.trim().is_empty() {
            app.trigger_ytm_init(cc.egui_ctx.clone());
        }
        if !app.config.sc_oauth_token.trim().is_empty() {
            app.trigger_sc_init(cc.egui_ctx.clone());
        }
        spawn_warm_sc_client_id_bg();
        spawn_warm_ytm_innertube_bg();
        if app.config.primary_provider == TrackProvider::YouTubeMusic || !app.config.ytm_cookie.trim().is_empty() {
            spawn_ensure_ytm_tools_bg();
        }

        app.rebuild_visible_likes();
        let pref_sp = match app.config.primary_provider {
            TrackProvider::Yandex if !app.config.token.trim().is_empty() => TrackProvider::Yandex,
            TrackProvider::YouTubeMusic => TrackProvider::YouTubeMusic,
            TrackProvider::SoundCloud => TrackProvider::SoundCloud,
            _ => {
                if !app.config.token.trim().is_empty() {
                    TrackProvider::Yandex
                } else if !app.config.ytm_cookie.trim().is_empty() {
                    TrackProvider::YouTubeMusic
                } else {
                    TrackProvider::SoundCloud
                }
            }
        };
        app.search_provider = pref_sp;
        if app.current_track.is_none() && !app.visible_likes.is_empty() {
            app.current_track = app.visible_likes.first().cloned();
            app.active_pool = app.visible_likes.clone();
            app.current_pool_idx = Some(0);
            app.rebuild_shuffle_order();
        }

        if !start_minimized && app.config.startup_sound_enabled {
            app.play_startup_sound_now();
        }

        app
    }

    fn chameleon_cur_rgb(&self) -> ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
        let neon = (
            self.chameleon_cur.0[0].round().clamp(0.0, 255.0) as u8,
            self.chameleon_cur.0[1].round().clamp(0.0, 255.0) as u8,
            self.chameleon_cur.0[2].round().clamp(0.0, 255.0) as u8,
        );
        let bright = (
            self.chameleon_cur.1[0].round().clamp(0.0, 255.0) as u8,
            self.chameleon_cur.1[1].round().clamp(0.0, 255.0) as u8,
            self.chameleon_cur.1[2].round().clamp(0.0, 255.0) as u8,
        );
        let deep = (
            self.chameleon_cur.2[0].round().clamp(0.0, 255.0) as u8,
            self.chameleon_cur.2[1].round().clamp(0.0, 255.0) as u8,
            self.chameleon_cur.2[2].round().clamp(0.0, 255.0) as u8,
        );
        (neon, bright, deep)
    }

    pub fn compute_effective_palette(&self) -> ThemePalette {
        let mut eff = self.base_palette;
        if self.config.chameleon_scope == 0 && (self.config.chameleon_mode || self.chameleon_animating) {
            let (neon, bright, deep) = self.chameleon_cur_rgb();
            let (rn, gn, bn) = neon;
            eff.accent_neon = neon;
            eff.accent_bright = bright;
            eff.accent_deep = deep;
            eff.accent_subtle = (
                (rn as f32 * 0.22 + 10.0).clamp(0.0, 255.0) as u8,
                (gn as f32 * 0.22 + 10.0).clamp(0.0, 255.0) as u8,
                (bn as f32 * 0.22 + 10.0).clamp(0.0, 255.0) as u8,
            );
            eff.border_active = (
                (rn as f32 * 0.86 + 10.0).clamp(0.0, 255.0) as u8,
                (gn as f32 * 0.86 + 10.0).clamp(0.0, 255.0) as u8,
                (bn as f32 * 0.86 + 10.0).clamp(0.0, 255.0) as u8,
            );
        }
        eff
    }

    /// Палитра для света/туманности за обложкой: в режиме «Только туманность» (scope == 1)
    /// берёт живые цвета обложки, оставляя остальной интерфейс в цветах скина.
    pub fn stage_glow_palette(&self) -> ThemePalette {
        let mut pal = active_palette();
        if self.config.chameleon_scope == 1 && (self.config.chameleon_mode || self.chameleon_animating) {
            let (neon, bright, deep) = self.chameleon_cur_rgb();
            pal.accent_neon = neon;
            pal.accent_bright = bright;
            pal.accent_deep = deep;
        }
        pal
    }

    pub fn set_chameleon_scope(&mut self, scope: u8, ctx: &egui::Context) {
        let clean = if scope == 1 { 1 } else { 0 };
        if self.config.chameleon_scope == clean {
            return;
        }
        self.config.chameleon_scope = clean;
        self.mark_config_dirty();
        self.apply_effective_palette(ctx, true);
        ctx.request_repaint();
    }

    pub fn apply_effective_palette(&self, ctx: &egui::Context, update_visuals: bool) {
        let eff = self.compute_effective_palette();
        set_active_palette(eff);
        if update_visuals {
            setup_ostinato_theme(ctx);
        }
    }

    pub fn snap_chameleon_to_base(&mut self) {
        let b = self.base_palette;
        self.chameleon_cur = (
            [b.accent_neon.0 as f32, b.accent_neon.1 as f32, b.accent_neon.2 as f32],
            [b.accent_bright.0 as f32, b.accent_bright.1 as f32, b.accent_bright.2 as f32],
            [b.accent_deep.0 as f32, b.accent_deep.1 as f32, b.accent_deep.2 as f32],
        );
        self.chameleon_animating = false;
    }

    pub fn set_chameleon_mode(&mut self, enabled: bool, ctx: &egui::Context) {
        if self.config.chameleon_mode == enabled {
            return;
        }
        self.config.chameleon_mode = enabled;
        self.mark_config_dirty();
        if enabled {
            self.chameleon_cover_id = None;
            self.request_chameleon_for_current(ctx);
        } else {
            self.chameleon_target = None;
            self.chameleon_cover_id = None;
            self.chameleon_animating = true;
            ctx.request_repaint();
        }
    }

    pub fn request_chameleon_for_current(&mut self, ctx: &egui::Context) {
        if !self.config.chameleon_mode {
            return;
        }
        let Some(url) = self.current_track.as_ref().and_then(|t| t.cover_url.clone()) else {
            self.chameleon_cover_id = None;
            self.chameleon_target = None;
            return;
        };
        if self.chameleon_cover_id.as_deref() == Some(url.as_str()) {
            return;
        }
        self.chameleon_cover_id = Some(url.clone());

        if let Some(&cached) = self.chameleon_cache.get(&url) {
            self.chameleon_target = Some(cached);
            self.chameleon_animating = true;
            ctx.request_repaint();
            return;
        }

        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        let url_key = url.clone();
        let fetch_url = if url.starts_with("http://") || url.starts_with("https://") {
            cover_url_sized(&url, 128)
        } else {
            url
        };

        thread::spawn(move || {
            static CHAM_HTTP: std::sync::OnceLock<crate::net_proxy::HotClient> = std::sync::OnceLock::new();
            let raw_opt: Option<Vec<u8>> = if fetch_url.starts_with("http://") || fetch_url.starts_with("https://") {
                let cl = CHAM_HTTP
                    .get_or_init(|| {
                        crate::net_proxy::HotClient::new(|b| {
                            b.user_agent("Ostinato/4.4")
                                .timeout(Duration::from_secs(6))
                                .pool_max_idle_per_host(2)
                        })
                    })
                    .get();
                cl.get(&fetch_url)
                    .send()
                    .ok()
                    .and_then(|r| r.error_for_status().ok())
                    .and_then(|r| r.bytes().ok())
                    .map(|b| b.to_vec())
            } else if let Some(fp) = fetch_url.strip_prefix("file://") {
                std::fs::read(fp).ok()
            } else {
                None
            };

            if let Some(bytes) = raw_opt {
                if let Some((neon, bright, deep)) = extract_dominant_accent_from_bytes(&bytes) {
                    let _ = tx.send(ApiMsg::ChameleonColorsReady {
                        cover_key: url_key,
                        neon,
                        bright,
                        deep,
                    });
                    ctx_c.request_repaint();
                }
            }
        });
    }

    pub fn apply_selected_theme(&mut self, name: &str, ctx: &egui::Context) {
        self.config.active_theme = name.to_string();
        self.invalidate_skin_mascot_cache();
        let (pal, assets) = load_theme_and_assets(ctx, name, Some(self.config.custom_palette));
        if name != "Custom" { self.config.custom_palette = pal; }
        self.base_palette = pal;
        apply_skin_font(ctx, assets.font_path.as_deref());
        self.skin_assets = assets;

        // Если к новому скину привязан маскот — подхватываем его (и устанавливаем из mascot_pack/ при необходимости).
        // Если у нового скина привязанного маскота нет — текущий маскот пользователя остаётся на месте!
        if name.starts_with("Skin: ") {
            let skin_dir = active_skin_folder(name);
            if let Some(binding) = crate::mascot::ensure_skin_mascot_installed(&skin_dir) {
                self.mascot_engine.refresh_packs();
                if self.config.mascot.pack_id != binding.pack_id
                    || self.config.mascot.accessory != binding.accessory
                {
                    self.config.mascot.pack_id = binding.pack_id;
                    self.config.mascot.accessory = binding.accessory;
                    self.mascot_engine.force_reload_pack();
                }
            }
        }

        if !self.config.chameleon_mode {
            self.snap_chameleon_to_base();
        }
        self.apply_effective_palette(ctx, true);
        self.mark_config_dirty();
    }
    pub fn sync_dynamic_app_icon(&mut self, ctx: &egui::Context) {
        if self.chameleon_animating {
            return;
        }
        let pal = active_palette();
        if self.last_icon_accent == pal.accent_neon {
            return;
        }
        if ctx.input(|i| i.pointer.any_down()) && self.last_icon_accent != (0, 0, 0) {
            return;
        }
        let rgba64 = generate_neon_icon_rgba(64, pal.accent_neon, pal.bg_void);
        let icon_data = egui::IconData { rgba: rgba64, width: 64, height: 64 };
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon_data))));

        if apply_taskbar_icon_win32(pal.accent_neon, pal.bg_void) {
            self.last_icon_accent = pal.accent_neon;
            self.sync_discord_presence();
        }
        if let Some(tray) = &self._tray_icon {
            if let Some(ti) = make_tray_icon_colored(pal.accent_neon, pal.bg_void) {
                let _ = tray.set_icon(Some(ti));
            }
        }
    }




    pub fn copy_skin_files(src: &std::path::Path, dst: &std::path::Path) {
        if src == dst || !src.exists() {
            return;
        }
        let _ = std::fs::create_dir_all(dst);
        if let Ok(entries) = std::fs::read_dir(src) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file() {
                    if let Some(name) = p.file_name() {
                        let _ = std::fs::copy(&p, dst.join(name));
                    }
                } else if p.is_dir() && p.file_name().and_then(|n| n.to_str()) == Some(crate::mascot::SKIN_MASCOT_PACK_DIR) {
                    crate::mascot::copy_dir_recursive_safe(&p, &dst.join(crate::mascot::SKIN_MASCOT_PACK_DIR), 4);
                }
            }
        }
    }

    pub fn create_clean_skin(&mut self, preferred_name: &str, copy_current_assets: bool, ctx: &egui::Context) -> Option<PathBuf> {
        let base = if preferred_name.trim().is_empty() {
            let cur = self.config.active_theme.strip_prefix("Skin: ").unwrap_or(&self.config.active_theme);
            if cur == "Custom" || cur.trim().is_empty() {
                "MySkin".to_string()
            } else {
                format!("{} Skin", cur)
            }
        } else {
            preferred_name.trim().to_string()
        };
        let unique_name = unique_skin_folder_name(&base);
        let prev_dir = if copy_current_assets && self.config.active_theme.starts_with("Skin: ") {
            Some(active_skin_folder(&self.config.active_theme))
        } else {
            None
        };
        let pal = self.base_palette;
        let dir = save_skin_folder(&unique_name, &pal).ok()?;
        if let Some(src) = prev_dir {
            Self::copy_skin_files(&src, &dir);
            if let Ok(json) = serde_json::to_string_pretty(&pal) {
                let _ = std::fs::write(dir.join("skin.json"), json);
            }
        }
        self.config.active_theme = format!("Skin: {}", unique_name);
        self.available_skins = list_available_skins();
        self.new_skin_name.clear();
        self.config.save();
        self.reload_current_skin_assets(ctx);
        Some(dir)
    }

    pub fn ensure_editable_skin_dir(&mut self) -> PathBuf {
        if self.config.active_theme.starts_with("Skin: ") {
            return active_skin_folder(&self.config.active_theme);
        }
        // На встроенной теме (Neverlose Blue, Midnight Obsidian и т.д.) всегда создаём
        // чистую новую папку, чтобы НЕ подхватывать старые файлы из MyAnimeSkin / StudioSkin!
        let base = if !self.new_skin_name.trim().is_empty() {
            self.new_skin_name.trim().to_string()
        } else {
            let cur = self.config.active_theme.trim();
            if cur.is_empty() || cur == "Custom" {
                "MySkin".to_string()
            } else {
                format!("{} Skin", cur)
            }
        };
        let unique_name = unique_skin_folder_name(&base);
        let pal = self.base_palette;
        if let Ok(dir) = save_skin_folder(&unique_name, &pal) {
            self.config.active_theme = format!("Skin: {}", unique_name);
            self.available_skins = list_available_skins();
            self.new_skin_name.clear();
            self.config.save();
            return dir;
        }
        active_skin_folder(&self.config.active_theme)
    }


    pub fn reload_current_skin_assets(&mut self, ctx: &egui::Context) {
        let dir = active_skin_folder(&self.config.active_theme);
        if self.config.active_theme.starts_with("Skin: ") {
            if let Ok(json) = serde_json::to_string_pretty(&self.base_palette) {
                let _ = std::fs::write(dir.join("skin.json"), json);
            }
        }
        let assets = load_skin_assets_from_dir(ctx, &dir);
        apply_skin_font(ctx, assets.font_path.as_deref());
        self.skin_assets = assets;
        ctx.request_repaint();
    }



    pub fn playlist_cover_key(src: &PlaylistSource) -> String {
        match src {
            PlaylistSource::CustomMix(id) => format!("mix_{}", id),
            PlaylistSource::UserPlaylist { kind, owner_uid, .. } => {
                format!("ym_{}_{}", owner_uid.unwrap_or(0), kind)
            }
            PlaylistSource::YtmPlaylist { browse_id, .. } => format!("ytm_{}", browse_id),
            PlaylistSource::ScPlaylist { id, .. } => format!("sc_{}", id),
            PlaylistSource::Likes => "likes".to_string(),
        }
    }

    pub fn album_cover_key(album_id: &str) -> String {
        format!("al_{}", album_id)
    }

    pub fn preload_custom_covers(&mut self, ctx: &egui::Context) {
        let entries: Vec<(String, String)> = self
            .config
            .custom_covers
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (key, path_str) in entries {
            let path = PathBuf::from(&path_str);
            if let Ok(bytes) = std::fs::read(&path) {
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("cover.jpg");
                let uri = format!("bytes://cover/{}", fname);
                ctx.include_bytes(uri.clone(), bytes);
                self.custom_cover_uris.insert(key, uri);
            }
        }
    }

    pub fn resolve_playlist_cover(&self, src: &PlaylistSource, fallback: Option<&str>) -> Option<String> {
        let key = Self::playlist_cover_key(src);
        if let Some(u) = self.custom_cover_uris.get(&key) {
            return Some(u.clone());
        }
        fallback.map(|s| s.to_string())
    }

    pub fn resolve_album_cover(&self, album_id: &str, fallback: Option<&str>) -> Option<String> {
        let key = Self::album_cover_key(album_id);
        if let Some(u) = self.custom_cover_uris.get(&key) {
            return Some(u.clone());
        }
        fallback.map(|s| s.to_string())
    }

    pub fn set_status(&mut self, msg: impl Into<String>, ttl_secs: Option<u64>) {
        self.sync_status = msg.into();
        self.sync_status_until = ttl_secs.map(|s| Instant::now() + Duration::from_secs(s));
    }

    pub fn save_session_snapshot(&mut self) {
        self.config.last_track = self.current_track.clone();
        self.config.last_pos_sec = self.current_pos.max(0.0);
        self.config.last_playback_ctx = Some(self.playback_ctx);
        self.config.last_wave_station = self.wave_station.clone();
        self.config.last_wave_station_label = self.wave_station_label.clone();
        self.config.last_playback_source_label = self.playback_source_label.clone();
        self.config.last_pool_is_ym_likes = self.active_pool_is_ym_likes;

        if self.playback_ctx == PlaybackContext::Wave || self.active_pool.is_empty() {
            self.config.last_pool.clear();
            self.config.last_pool_idx = None;
        } else {
            const MAX_SAVED_POOL: usize = 160;
            let len = self.active_pool.len();
            if len <= MAX_SAVED_POOL {
                self.config.last_pool = self.active_pool.clone();
                self.config.last_pool_idx = self.current_pool_idx;
            } else {
                let cur = self.current_pool_idx.unwrap_or(0).min(len - 1);
                let start = cur.saturating_sub(MAX_SAVED_POOL / 3).min(len - MAX_SAVED_POOL);
                let end = (start + MAX_SAVED_POOL).min(len);
                self.config.last_pool = self.active_pool[start..end].to_vec();
                self.config.last_pool_idx = Some(cur - start);
            }
        }
    }

    /// Единый переход по клику на логотип Ostinato / обложку дока к сцене плеера:
    /// - Всегда закрывает оверлеи, караоке и режим редактирования маскота
    /// - С любой полноэкранной или служебной вкладки возвращает строго в музыкальную сцену (Wave или Likes)
    /// - Если уже на сцене плеера (Likes <-> Wave) — переключает между «Мне нравится» и «Моей волной»
    pub fn go_to_player_home(&mut self, toggle_if_already_home: bool) {
        self.show_lyrics = false;
        self.mascot_edit_mode = false;
        self.player_more_open = false;
        self.player_more_pinned = false;
        self.card_menu_popup = None;
        self.artist_picker_popup = None;

        let target_home = match self.last_stage_tab {
            LeftTab::Wave => LeftTab::Wave,
            _ => LeftTab::Likes,
        };
        if matches!(self.active_tab, LeftTab::Likes | LeftTab::Wave) {
            if toggle_if_already_home {
                let next = if self.active_tab == LeftTab::Likes { LeftTab::Wave } else { LeftTab::Likes };
                self.active_tab = next;
                self.last_stage_tab = next;
            }
        } else {
            self.active_tab = target_home;
            self.last_stage_tab = target_home;
        }
        self.last_mem_gc_at = Instant::now() - Duration::from_secs(10);
    }

    pub fn open_add_track_modal(&mut self, entry: PlaylistEntry) {
        let allowed_prov = match &entry.source {
            PlaylistSource::UserPlaylist { .. } => Some(TrackProvider::Yandex),
            PlaylistSource::YtmPlaylist { .. } => Some(TrackProvider::YouTubeMusic),
            _ => None,
        };
        let mut candidates: Vec<TrackItem> = Vec::new();
        let mut push_cand = |tr: &TrackItem| -> usize {
            if let Some(req) = allowed_prov {
                if tr.provider != req {
                    return candidates.len();
                }
            }
            if !candidates.iter().any(|x| x.id == tr.id) {
                candidates.push(tr.clone());
            }
            candidates.len()
        };
        if let Some(cur) = &self.current_track {
            push_cand(cur);
        }
        for tr in &self.visible_likes {
            if push_cand(tr) >= 180 { break; }
        }
        for tr in &self.history {
            if push_cand(tr) >= 220 { break; }
        }
        for tr in &self.local_tracks {
            if push_cand(tr) >= 260 { break; }
        }
        self.add_track_search.clear();
        self.add_track_candidates = candidates;
        self.adding_track_to_playlist = Some(entry);
    }

    pub fn pick_and_set_custom_cover(
        &mut self,
        cover_key: String,
        ym_upload_kind: Option<u64>,
        ctx: &egui::Context,
    ) {
        self.spawn_file_dialog(
            ctx,
            FileDialogKind::CustomCover {
                cover_key,
                ym_upload_kind,
            },
            "Выбрать обложку",
            Some("Изображение"),
            &["png", "jpg", "jpeg", "webp"],
            0,
            None,
        );
    }

    pub fn start_custom_cover_import(
        &mut self,
        cover_key: String,
        ym_upload_kind: Option<u64>,
        picked: PathBuf,
        ctx: &egui::Context,
    ) {
        let old_path = self.config.custom_covers.get(&cover_key).cloned();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.set_status("Обработка обложки...", None);

        thread::spawn(move || {
            let img = match image::open(&picked) {
                Ok(i) => i,
                Err(e) => {
                    let _ = tx.send(ApiMsg::Error(format!("Не удалось открыть картинку: {}", e)));
                    ctx_c.request_repaint();
                    return;
                }
            };
            let resized = img
                .resize_to_fill(512, 512, image::imageops::FilterType::Lanczos3)
                .to_rgb8();
            let mut jpeg_bytes: Vec<u8> = Vec::new();
            {
                let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_bytes, 90);
                if let Err(e) = enc.encode(
                    resized.as_raw(),
                    resized.width(),
                    resized.height(),
                    image::ExtendedColorType::Rgb8,
                ) {
                    let _ = tx.send(ApiMsg::Error(format!("Ошибка кодирования обложки: {}", e)));
                    ctx_c.request_repaint();
                    return;
                }
            }
            if let Some(op) = old_path {
                let _ = std::fs::remove_file(op);
            }
            let safe_key: String = cover_key
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .collect();
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(1);
            let fname = format!("{}_{}.jpg", safe_key, ts);
            let dest = custom_covers_dir().join(&fname);
            if let Err(e) = std::fs::write(&dest, &jpeg_bytes) {
                let _ = tx.send(ApiMsg::Error(format!("Ошибка сохранения обложки: {}", e)));
                ctx_c.request_repaint();
                return;
            }
            let uri = format!("bytes://cover/{}", fname);
            let _ = tx.send(ApiMsg::CoverProcessed {
                cover_key,
                path: dest.to_string_lossy().to_string(),
                uri,
                bytes: jpeg_bytes,
                ym_upload_kind,
            });
            ctx_c.request_repaint();
        });
    }

    pub fn reset_custom_cover(&mut self, cover_key: &str, ctx: &egui::Context) {
        if let Some(old_path) = self.config.custom_covers.remove(cover_key) {
            let _ = std::fs::remove_file(old_path);
        }
        if let Some(old_uri) = self.custom_cover_uris.remove(cover_key) {
            ctx.forget_image(&old_uri);
        }
        self.config.save();
        self.rebuild_combined_playlists();
        if self.viewing_collection {
            if let Some(src) = &self.collection_source {
                if Self::playlist_cover_key(src) == cover_key {
                    self.collection_cover = self
                        .playlists
                        .iter()
                        .find(|p| &p.source == src)
                        .and_then(|p| p.cover_url.clone());
                }
            } else if let Some(aid) = &self.collection_album_id {
                if Self::album_cover_key(aid) == cover_key {
                    self.collection_cover = self
                        .liked_albums
                        .iter()
                        .find(|a| &a.id == aid)
                        .and_then(|a| a.cover_url.clone());
                }
            }
        }
        self.set_status("Обложка сброшена", Some(3));
    }

    pub fn unlike_saved_ym_playlist(
        &mut self,
        src: PlaylistSource,
        owner_uid: u64,
        kind: u64,
        title: String,
        ctx: &egui::Context,
    ) {
        let Some(uid) = self.ym_uid else { return };
        let tok = self.config.token.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.sync_status = format!("Удаление «{}» из коллекции...", title);
        thread::spawn(move || {
            match unlike_ym_playlist(&tok, uid, owner_uid, kind) {
                Ok(()) => {
                    let _ = tx.send(ApiMsg::PlaylistDeleted { source: src });
                }
                Err(e) => {
                    let _ = tx.send(ApiMsg::Error(e));
                }
            }
            ctx_c.request_repaint();
        });
    }

    pub fn rebuild_combined_playlists(&mut self) {
        let mut list = Vec::new();
        for mx in &self.custom_playlists {
            let src = PlaylistSource::CustomMix(mx.id.clone());
            let fallback = mx.tracks.iter().find_map(|t| t.cover_url.clone());
            let cov = self.resolve_playlist_cover(&src, fallback.as_deref());
            list.push(PlaylistEntry {
                title: mx.title.clone(),
                subtitle: format!("Локальный микс · {} тр.", mx.tracks.len()),
                cover_url: cov,
                source: src,
            });
        }
        let mut push_group = |src_list: &[PlaylistEntry]| {
            for pl in src_list {
                let mut item = pl.clone();
                item.cover_url = self.resolve_playlist_cover(&item.source, item.cover_url.as_deref());
                list.push(item);
            }
        };
        match self.effective_primary_provider() {
            TrackProvider::YouTubeMusic => {
                push_group(&self.ytm_playlists);
                push_group(&self.ym_cloud_playlists);
                push_group(&self.sc_playlists);
            }
            TrackProvider::SoundCloud => {
                push_group(&self.sc_playlists);
                push_group(&self.ytm_playlists);
                push_group(&self.ym_cloud_playlists);
            }
            _ => {
                push_group(&self.ym_cloud_playlists);
                push_group(&self.ytm_playlists);
                push_group(&self.sc_playlists);
            }
        }
        self.playlists = list;
        if self.selected_playlist >= self.playlists.len() {
            self.selected_playlist = 0;
        }
    }

    pub fn has_any_sc_likes(&self) -> bool {
        !self.sc_cloud_liked_tracks.is_empty() || !self.config.sc_liked_tracks.is_empty()
    }

    pub fn rebuild_visible_likes(&mut self) {
        let q_low = self.likes_search_query.trim().to_lowercase();
        let mut out: Vec<TrackItem> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut push_src = |src: &[TrackItem]| {
            for t in src {
                if !seen.insert(t.id.clone()) {
                    continue;
                }
                if q_low.is_empty()
                    || contains_ignore_case(&t.title, &q_low)
                    || contains_ignore_case(&t.artist, &q_low)
                {
                    out.push(t.clone());
                }
            }
        };
        match self.likes_filter {
            None => {
                match self.config.primary_provider {
                    TrackProvider::YouTubeMusic => {
                        push_src(&self.ytm_liked_tracks);
                        push_src(&self.liked_tracks);
                        push_src(&self.sc_cloud_liked_tracks);
                        push_src(&self.config.sc_liked_tracks);
                    }
                    TrackProvider::SoundCloud => {
                        push_src(&self.sc_cloud_liked_tracks);
                        push_src(&self.config.sc_liked_tracks);
                        push_src(&self.liked_tracks);
                        push_src(&self.ytm_liked_tracks);
                    }
                    _ => {
                        push_src(&self.liked_tracks);
                        push_src(&self.ytm_liked_tracks);
                        push_src(&self.sc_cloud_liked_tracks);
                        push_src(&self.config.sc_liked_tracks);
                    }
                }
            }
            Some(TrackProvider::Yandex) => push_src(&self.liked_tracks),
            Some(TrackProvider::YouTubeMusic) => push_src(&self.ytm_liked_tracks),
            Some(TrackProvider::SoundCloud) => {
                push_src(&self.sc_cloud_liked_tracks);
                push_src(&self.config.sc_liked_tracks);
            }
            _ => {}
        }
        self.visible_likes = out;
    }

    pub fn cancel_ytm_browser_login(&mut self) {
        if let Some(flag) = self.ytm_login_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.oobe_busy = false;
    }

    pub fn start_ytm_browser_login(&mut self, ctx: egui::Context) {
        self.cancel_ytm_browser_login();
        let cancel = Arc::new(AtomicBool::new(false));
        self.ytm_login_cancel = Some(Arc::clone(&cancel));
        self.oobe_busy = true;
        self.oobe_status = "Войдите в Google в открывшемся окне".into();
        self.set_status("Ожидание входа YouTube Music...", None);
        spawn_ytm_browser_login(self.api_tx.clone(), ctx, cancel);
    }

    pub fn cancel_sc_browser_login(&mut self) {
        if let Some(flag) = self.sc_login_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.oobe_busy = false;
    }

    pub fn start_sc_browser_login(&mut self, ctx: egui::Context) {
        self.cancel_sc_browser_login();
        let cancel = Arc::new(AtomicBool::new(false));
        self.sc_login_cancel = Some(Arc::clone(&cancel));
        self.oobe_busy = true;
        self.oobe_status = "Войдите в SoundCloud в открывшемся окне".into();
        self.set_status("Ожидание входа SoundCloud...", None);
        spawn_sc_browser_login(self.api_tx.clone(), ctx, cancel);
    }

    pub fn trigger_sc_verify(&mut self, raw_token: String, ctx: egui::Context) {
        let clean = clean_sc_oauth_token(&raw_token);
        self.oobe_busy = true;
        self.oobe_status = "Проверка токена SoundCloud...".into();
        self.set_status("Проверка SoundCloud...", None);
        let tx = self.api_tx.clone();
        thread::spawn(move || {
            let res = verify_sc_oauth_token(&clean).map(|(uid, name)| (uid, name, clean));
            let _ = tx.send(ApiMsg::ScVerifyResult(res));
            ctx.request_repaint();
        });
    }

    pub fn trigger_sc_init(&mut self, ctx: egui::Context) {
        let tok = self.config.sc_oauth_token.trim().to_string();
        if tok.is_empty() { return; }
        self.set_status("Синхронизация SoundCloud...", None);
        let tx = self.api_tx.clone();
        thread::spawn(move || {
            match fetch_sc_init(&tok) {
                Ok((uid, username, playlists, liked_tracks, liked_artists)) => {
                    let _ = tx.send(ApiMsg::ScInitDone {
                        uid,
                        username,
                        playlists,
                        liked_tracks,
                        liked_artists,
                    });
                }
                Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
            }
            ctx.request_repaint();
        });
    }

    pub fn disconnect_yandex(&mut self) {
        self.auth_rx = None;
        self.device_code_text = None;
        self.config.token.clear();
        self.token_input.clear();
        self.ym_uid = None;
        self.ym_cloud_playlists.clear();
        self.liked_albums.clear();
        self.ym_liked_artists.clear();
        self.liked_ids.clear();
        self.liked_tracks.clear();
        self.rebuild_liked_artists();
        self.rebuild_combined_playlists();
        self.rebuild_visible_likes();
        self.mark_config_dirty();
        self.set_status("Яндекс Музыка отключена", Some(3));
    }

    pub fn disconnect_soundcloud(&mut self) {
        self.cancel_sc_browser_login();
        clear_sc_login_profile();
        self.config.sc_oauth_token.clear();
        self.config.sc_uid = 0;
        self.config.sc_account_name.clear();
        self.sc_token_input.clear();
        self.sc_connected = false;
        self.sc_uid = None;
        self.sc_account_name = None;
        self.sc_playlists.clear();
        self.sc_cloud_liked_tracks.clear();
        self.sc_liked_artists.clear();
        self.rebuild_liked_artists();
        self.rebuild_combined_playlists();
        self.rebuild_visible_likes();
        self.mark_config_dirty();
        self.set_status("SoundCloud отключён", Some(3));
    }

    pub fn play_startup_sound_now(&self) {
        let Some(custom_p) = self
            .config
            .startup_sound_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
        else {
            return;
        };
        crate::audio::play_startup_sound(
            custom_p,
            self.config.output_device.clone(),
            self.config.volume,
        );
    }

    pub fn open_oobe(&mut self, stage: OobeStage) {
        self.cancel_ytm_browser_login();
        self.cancel_sc_browser_login();
        self.screen = AppScreen::Onboarding;
        self.oobe_stage = stage;
        self.oobe_started_at = Instant::now();
        self.oobe_stage_at = Instant::now();
        self.oobe_status.clear();
        self.oobe_busy = false;
        self.eula_checkbox_checked = self.config.eula_accepted;
        self.oobe_force_show_eula = stage == OobeStage::Intro;
        if stage == OobeStage::Intro && self.config.startup_sound_enabled {
            self.play_startup_sound_now();
        }
        self.device_code_text = None;
        self.manual_mode = false;
        self.ytm_manual_mode = false;
        self.sc_manual_mode = false;
    }

    pub fn set_oobe_stage(&mut self, stage: OobeStage) {
        self.cancel_ytm_browser_login();
        self.cancel_sc_browser_login();
        self.oobe_stage = stage;
        self.oobe_stage_at = Instant::now();
        self.oobe_status.clear();
        self.oobe_busy = false;
        self.ytm_manual_mode = false;
        self.sc_manual_mode = false;
    }

    pub fn finish_oobe_to_player(&mut self, ctx: &egui::Context) {
        self.cancel_ytm_browser_login();
        self.cancel_sc_browser_login();
        self.config.onboarding_done = true;
        self.config.eula_accepted = true;
        self.oobe_force_show_eula = false;
        self.config.save();
        if !self.config.token.trim().is_empty() && self.ym_uid.is_none() {
            self.trigger_ym_init(ctx.clone());
        }
        if !self.config.ytm_cookie.trim().is_empty() && !self.ytm_connected {
            self.trigger_ytm_init(ctx.clone());
        }
        if !self.config.sc_oauth_token.trim().is_empty() && !self.sc_connected {
            self.trigger_sc_init(ctx.clone());
        }
        let prim = match self.config.primary_provider {
            TrackProvider::Yandex if !self.config.token.trim().is_empty() => TrackProvider::Yandex,
            TrackProvider::YouTubeMusic => TrackProvider::YouTubeMusic,
            TrackProvider::SoundCloud => TrackProvider::SoundCloud,
            _ => {
                if !self.config.token.trim().is_empty() {
                    TrackProvider::Yandex
                } else if !self.config.ytm_cookie.trim().is_empty() {
                    TrackProvider::YouTubeMusic
                } else {
                    TrackProvider::SoundCloud
                }
            }
        };
        self.config.primary_provider = prim;
        self.search_provider = prim;
        self.wave_provider = prim;
        self.likes_filter = Some(prim);
        self.library_provider_filter = Some(prim);
        self.new_pl_target = match prim {
            TrackProvider::Yandex if !self.config.token.trim().is_empty() => TrackProvider::Yandex,
            TrackProvider::YouTubeMusic if !self.config.ytm_cookie.trim().is_empty() => TrackProvider::YouTubeMusic,
            _ => TrackProvider::Local,
        };
        let (def_st, def_lbl) = prim.default_wave_station();
        self.wave_station = def_st.to_string();
        self.wave_station_label = def_lbl.to_string();
        self.active_tab = LeftTab::Wave;
        self.last_stage_tab = LeftTab::Wave;
        self.config.save();
        self.screen = AppScreen::ReadyTransition(Instant::now());
    }

    pub fn effective_primary_provider(&self) -> TrackProvider {
        match self.config.primary_provider {
            TrackProvider::Yandex if !self.config.token.trim().is_empty() => TrackProvider::Yandex,
            TrackProvider::YouTubeMusic => TrackProvider::YouTubeMusic,
            TrackProvider::SoundCloud => TrackProvider::SoundCloud,
            TrackProvider::Yandex => {
                if !self.config.ytm_cookie.trim().is_empty() {
                    TrackProvider::YouTubeMusic
                } else {
                    TrackProvider::SoundCloud
                }
            }
            TrackProvider::Local => TrackProvider::SoundCloud,
        }
    }

    pub fn set_primary_provider(&mut self, prov: TrackProvider, ctx: &egui::Context) {
        let clean = match prov {
            TrackProvider::Local => TrackProvider::SoundCloud,
            other => other,
        };
        self.config.primary_provider = clean;
        self.search_provider = clean;
        self.wave_provider = clean;
        self.wave_seq = self.wave_seq.wrapping_add(1);
        self.wave_loading = false;
        self.wave_loading_since = None;
        self.wave_buffer.clear();
        self.wave_seen_ids.clear();
        self.wave_batch_id = None;
        self.wave_carousel_scroll = 0.0;
        self.wave_carousel_scroll_target = 0.0;
        self.wave_cards_cache_key = (TrackProvider::Local, String::new(), usize::MAX, usize::MAX);
        let (st, lbl) = clean.default_wave_station();
        self.wave_station = st.to_string();
        self.wave_station_label = lbl.to_string();
        self.config.wave_settings = WaveSettings::default();
        self.likes_filter = Some(clean);
        self.library_provider_filter = Some(clean);
        self.new_pl_target = match clean {
            TrackProvider::Yandex if self.ym_uid.is_some() || !self.config.token.trim().is_empty() => TrackProvider::Yandex,
            TrackProvider::YouTubeMusic if self.ytm_connected || !self.config.ytm_cookie.trim().is_empty() => TrackProvider::YouTubeMusic,
            _ => TrackProvider::Local,
        };
        self.rebuild_combined_playlists();
        self.rebuild_liked_artists();
        self.rebuild_visible_likes();
        self.mark_config_dirty();
        if self.playback_ctx == PlaybackContext::Wave {
            if clean == TrackProvider::Yandex && self.config.token.trim().is_empty() {
                self.set_status("Подключите Яндекс Музыку в Аккаунтах", Some(4));
            } else {
                self.launch_or_shake_wave(ctx);
            }
        } else {
            self.set_status(format!("Основной сервис: {}", clean.display_name()), Some(3));
        }
        ctx.request_repaint();
    }

    pub fn set_playback_source(&mut self, label: impl Into<String>) {
        self.playback_source_label = label.into();
    }

    pub fn display_playback_source(&self) -> &str {
        if self.playback_ctx == PlaybackContext::Wave {
            return self.wave_station_label.as_str();
        }
        let s = self.playback_source_label.trim();
        if !s.is_empty() {
            return s;
        }
        match self.playback_ctx {
            PlaybackContext::Wave => self.wave_station_label.as_str(),
            PlaybackContext::Playlist => "Мне нравится",
            PlaybackContext::Local => "Локальные файлы",
            PlaybackContext::SearchOrArtist => "Поиск",
        }
    }

    pub fn active_wave_provider(&self) -> TrackProvider {
        if self.wave_station.starts_with("ytm:") {
            TrackProvider::YouTubeMusic
        } else if self.wave_station.starts_with("sc:") {
            TrackProvider::SoundCloud
        } else {
            self.wave_provider
        }
    }

    pub fn is_default_wave_station(&self) -> bool {
        let prim = self.effective_primary_provider();
        let (def_st, _) = prim.default_wave_station();
        self.wave_station == def_st
            && (def_st != "user:onyourwave"
                || (self.config.wave_settings.mood_energy == "all"
                    && self.config.wave_settings.diversity == "default"))
    }

    pub fn reset_wave_to_default(&mut self, ctx: &egui::Context) {
        let prov = self.effective_primary_provider();
        self.wave_provider = prov;
        self.config.wave_settings = WaveSettings::default();
        self.wave_carousel_scroll_target = 0.0;
        let (st, lbl) = prov.default_wave_station();
        self.launch_wave_for_station(st.to_string(), lbl.to_string(), ctx);
    }

    #[allow(dead_code)]
    pub fn trigger_yt_link_import(&mut self, raw_url: String, autoplay: bool, ctx: &egui::Context) {
        let Some(vid) = extract_youtube_video_id(&raw_url) else {
            let msg = "Вставьте корректную ссылку YouTube (youtube.com/watch?v=... или youtu.be/...)".to_string();
            self.yt_link_error = msg.clone();
            self.set_status(msg, Some(4));
            return;
        };
        self.yt_link_busy = true;
        self.yt_link_error.clear();
        self.set_status("Загрузка видео YouTube как трека...", None);
        let ck = self.config.ytm_cookie.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        thread::spawn(move || {
            let res = fetch_yt_video_as_track(&ck, &vid);
            let _ = tx.send(ApiMsg::YtLinkResolved { result: res, autoplay });
            ctx_c.request_repaint();
        });
    }

    pub fn can_like_current(&self) -> bool {
        let Some(t) = &self.current_track else { return false };
        if t.local_path.is_some() { return false; }
        match t.provider {
            TrackProvider::Yandex => self.ym_uid.is_some() || !self.config.token.trim().is_empty(),
            TrackProvider::YouTubeMusic => !self.config.ytm_cookie.trim().is_empty(),
            TrackProvider::SoundCloud => true,
            _ => false,
        }
    }

    pub fn reload_global_hotkeys(&mut self) {
        let Some(mgr) = &self.hotkey_mgr else { return };
        for hk in self.registered_hotkeys.drain(..) { let _ = mgr.unregister(hk); }
        self.hotkey_map.clear();
        for (combo, act) in [
            (&self.config.keybinds.play_pause, BindAction::PlayPause),
            (&self.config.keybinds.next_track, BindAction::Next),
            (&self.config.keybinds.prev_track, BindAction::Prev),
            (&self.config.keybinds.like_track, BindAction::Like),
            (&self.config.keybinds.shake_wave, BindAction::ShakeWave),
            (&self.config.keybinds.sleep_mode, BindAction::Sleep),
            (&self.config.keybinds.toggle_shuffle, BindAction::ToggleShuffle),
            (&self.config.keybinds.cycle_repeat, BindAction::CycleRepeat),
            (&self.config.keybinds.vol_up, BindAction::VolUp),
            (&self.config.keybinds.vol_down, BindAction::VolDown),
            (&self.config.keybinds.voice_ptt, BindAction::VoicePtt),
        ] {
            if let Some(hk) = parse_hotkey_str(combo) {
                if mgr.register(hk).is_ok() {
                    self.hotkey_map.insert(hk.id(), act);
                    self.registered_hotkeys.push(hk);
                }
            }
        }
        if let Ok(mut bg) = self.bg_hotkey_map.lock() { *bg = self.hotkey_map.clone(); }
    }

    /// Итоговая громкость аудиодвижка с учётом плавного Audio Ducking (голос / озвучка ИИ)
    #[inline]
    pub fn effective_audio_volume(&self) -> f32 {
        (self.config.volume * self.voice_duck_cur).clamp(0.0, 1.0)
    }

    pub fn invalidate_skin_mascot_cache(&mut self) {
        self.skin_mascot_binding_cache = None;
    }

    /// Кэшированное чтение skin_mascot.json (0 обращений к диску на кадр в Студии скинов!)
    pub fn cached_skin_mascot_binding(&mut self) -> Option<crate::mascot::SkinMascotBinding> {
        if !self.config.active_theme.starts_with("Skin: ") {
            return None;
        }
        if let Some((cached_theme, cached_val)) = &self.skin_mascot_binding_cache {
            if cached_theme == &self.config.active_theme {
                return cached_val.clone();
            }
        }
        let dir = active_skin_folder(&self.config.active_theme);
        let val = crate::mascot::read_skin_mascot_binding(&dir);
        self.skin_mascot_binding_cache = Some((self.config.active_theme.clone(), val.clone()));
        val
    }

    /// Кэшированная проверка имени файла звука запуска (без fs::metadata на каждый кадр Настроек)
    pub fn cached_startup_sound_name(&mut self) -> Option<String> {
        if let Some((cached_path, cached_name)) = &self.startup_sound_name_cache {
            if cached_path == &self.config.startup_sound_path {
                return cached_name.clone();
            }
        }
        let name = self
            .config
            .startup_sound_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .filter(|s| std::path::Path::new(s).is_file())
            .and_then(|s| std::path::Path::new(s).file_name().and_then(|n| n.to_str()))
            .map(|s| s.to_string());
        self.startup_sound_name_cache = Some((self.config.startup_sound_path.clone(), name.clone()));
        name
    }

    pub fn adjust_volume_step(&mut self, delta: f32) {
        self.config.volume = (self.config.volume + delta).clamp(0.0, 1.0);
        let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
        self.mark_config_dirty();
    }

    pub fn mark_config_dirty(&mut self) {
        self.config_dirty_at = Some(Instant::now());
    }

    pub fn flush_pending_saves(&mut self, force: bool) {
        let delay = Duration::from_millis(400);
        if let Some(t) = self.config_dirty_at {
            if force {
                self.config.save();
                self.config_dirty_at = None;
            } else if t.elapsed() >= delay && !self.config_saving_bg.swap(true, Ordering::SeqCst) {
                let cfg_clone = self.config.clone();
                let save_seq = AppConfig::next_save_seq();
                let flag = Arc::clone(&self.config_saving_bg);
                self.config_dirty_at = None;
                thread::spawn(move || {
                    cfg_clone.save_with_seq(save_seq);
                    flag.store(false, Ordering::SeqCst);
                });
            }
        }
        if let Some(t) = self.skin_dirty_at {
            if force {
                if self.config.active_theme.starts_with("Skin: ") {
                    let dir = active_skin_folder(&self.config.active_theme);
                    if let Ok(json) = serde_json::to_string_pretty(&self.base_palette) {
                        let _ = std::fs::write(dir.join("skin.json"), json);
                    }
                }
                self.skin_dirty_at = None;
            } else if t.elapsed() >= delay {
                if self.config.active_theme.starts_with("Skin: ") {
                    let dir = active_skin_folder(&self.config.active_theme);
                    let pal_copy = self.base_palette;
                    thread::spawn(move || {
                        if let Ok(json) = serde_json::to_string_pretty(&pal_copy) {
                            let _ = std::fs::write(dir.join("skin.json"), json);
                        }
                    });
                }
                self.skin_dirty_at = None;
            }
        }
    }

    pub fn trigger_update_check(&mut self, ctx: egui::Context, silent: bool) {
        if self.update_checking || self.update_installing {
            return;
        }
        self.update_checking = true;
        if !silent {
            self.update_status = "Проверка обновлений на GitHub...".into();
        }
        let tx = self.api_tx.clone();
        thread::spawn(move || {
            match check_github_latest_release() {
                Ok(Some(info)) => {
                    let _ = tx.send(ApiMsg::UpdateAvailable(info));
                }
                Ok(None) => {
                    if !silent {
                        let _ = tx.send(ApiMsg::UpdateUpToDate);
                    }
                }
                Err(e) => {
                    if !silent {
                        let _ = tx.send(ApiMsg::UpdateFailed(e));
                    }
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn install_available_update(&mut self, ctx: egui::Context) {
        let Some(info) = self.update_available.clone() else { return };
        let Some(dl_url) = info.exe_download_url else {
            let _ = open::that(&info.html_url);
            return;
        };
        if self.update_installing {
            return;
        }
        self.update_installing = true;
        self.update_status = format!("Скачивание {}...", info.version);
        self.sync_status = format!("Обновление {}...", info.version);
        let ver_tag = info.version.clone();
        let tx = self.api_tx.clone();
        thread::spawn(move || {
            match download_and_swap_release_exe(&dl_url) {
                Ok(_) => {
                    let _ = tx.send(ApiMsg::UpdateReadyToRestart(ver_tag));
                }
                Err(e) => {
                    let _ = tx.send(ApiMsg::UpdateFailed(e));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn sync_audio_dsp(&self) {
        self.audio_state
            .update_dsp(self.config.eq, self.config.normalize_volume, self.active_vibe);
    }

    pub fn resolve_vibe_for_track(&mut self, track_id: &str) {
        if let Some(pinned) = self.config.track_vibes.get(track_id).copied() {
            self.active_vibe = pinned;
        } else {
            self.active_vibe = self.config.vibe;
        }
        self.sync_audio_dsp();
    }

    pub fn maybe_show_sleep_toast(&self, track: &TrackItem, force_preview: bool) {
        if !force_preview && !(self.is_sleep_mode && self.config.sleep_toast) {
            return;
        }
        let pal = active_palette();
        show_sleep_track_toast(SleepToastInfo {
            title: track.title.clone(),
            artist: track.artist.clone(),
            cover_url: track.cover_url.clone(),
            provider_rgb: track.provider.badge_rgb(),
            accent_rgb: pal.accent_neon,
            bg_rgb: pal.bg_bar,
            border_rgb: pal.border_dark,
        });
    }

    pub fn graceful_shutdown(&mut self, ctx: &egui::Context) {
        dismiss_sleep_toast();
        if let Some(sb) = self.active_stream_buf.take() {
            sb.cancel();
        }
        cancel_ytm_prefetch();
        self.cancel_ytm_browser_login();
        self.cancel_sc_browser_login();
        self.save_session_snapshot();
        self.config.save();
        self.flush_pending_saves(true);
        let _ = self.discord_tx.send(DiscordCmd::Clear);
        let _ = self.smtc_tx.send(SmtcCmd::Clear);
        self.voice_engine.shutdown();
        self.ai_engine.shutdown();
        let _ = self.audio_tx.send(AudioCmd::Stop);
        self._tray_icon.take();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    pub fn export_stats_card_to_clipboard(
        &mut self,
        summary: &crate::stats::StatsSummary,
        ctx: &egui::Context,
    ) {
        let period_label = match self.stats_period {
            0 => "7 ДНЕЙ",
            1 => "30 ДНЕЙ",
            _ => "ВСЁ ВРЕМЯ",
        }
        .to_string();
        let total_hours = summary.total_secs / 3600.0;
        let (hero_val, hero_unit) = if total_hours >= 10.0 {
            (format!("{:.0}", total_hours), "ЧАСОВ В МУЗЫКЕ".to_string())
        } else if total_hours >= 1.0 {
            (format!("{:.1}", total_hours), "ЧАСА В МУЗЫКЕ".to_string())
        } else {
            (
                format!("{}", (summary.total_secs / 60.0).round().max(1.0) as usize),
                "МИНУТ В МУЗЫКЕ".to_string(),
            )
        };
        let archetype = summary.archetype_title.to_string();
        let total_plays = summary.total_plays;
        let unique_artists = summary.unique_artists;
        let streak_days = summary.streak_days;
        let (top_t, top_a, top_cov) = summary
            .top_tracks
            .first()
            .map(|t| {
                (
                    t.track.title.clone(),
                    t.track.artist.clone(),
                    t.track.cover_url.clone().unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        let top_tracks: Vec<(String, String, usize)> = summary
            .top_tracks
            .iter()
            .take(3)
            .map(|t| (t.track.title.clone(), t.track.artist.clone(), t.plays))
            .collect();
        let top_artists: Vec<(String, usize)> = summary
            .top_artists
            .iter()
            .take(3)
            .map(|a| (a.name.clone(), a.plays))
            .collect();
        let hourly = summary.hourly;
        let accent_rgb = active_palette().accent_neon;
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.set_status("Создание карточки итогов...", Some(4));
        thread::spawn(move || {
            let res = render_and_copy_stats_card(
                &period_label,
                &hero_val,
                &hero_unit,
                &archetype,
                total_plays,
                unique_artists,
                streak_days,
                &top_t,
                &top_a,
                &top_cov,
                &top_tracks,
                &top_artists,
                &hourly,
                accent_rgb,
            );
            let _ = tx.send(ApiMsg::StatsCardCopied(res));
            ctx_c.request_repaint();
        });
    }

    pub fn sync_discord_presence(&self) {
        let accent_rgb = active_palette().accent_neon;
        if let Some(tr) = &self.current_track {
            let spd = self.active_vibe.speed.clamp(0.65, 1.45);
            let dur_adj = (tr.duration_sec / spd).max(1.0);
            let pos_adj = (self.current_pos / spd).clamp(0.0, dur_adj);
            if self.is_playing {
                let _ = self.discord_tx.send(DiscordCmd::Playing {
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    album: tr.album_title.clone(),
                    provider: tr.provider.short_tag(),
                    duration_sec: dur_adj,
                    pos_sec: pos_adj,
                    cover_url: tr.cover_url.clone(),
                    accent_rgb,
                });

            } else {
                let _ = self.discord_tx.send(DiscordCmd::Paused {
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    album: tr.album_title.clone(),
                    provider: tr.provider.short_tag(),
                    cover_url: tr.cover_url.clone(),
                    accent_rgb,
                });

            }
            let _ = self.smtc_tx.send(SmtcCmd::UpdateTrack {
                title: tr.title.clone(),
                artist: tr.artist.clone(),
                album: tr.album_title.clone(),
                cover_url: tr.cover_url.clone(),
                duration_sec: dur_adj,
                playing: self.is_playing,
                pos_sec: pos_adj,
            });
        } else {
            let _ = self.discord_tx.send(DiscordCmd::Clear);
            let _ = self.smtc_tx.send(SmtcCmd::Clear);
        }
    }


    pub fn refresh_local_folder(&mut self, ctx: egui::Context) {
        let Some(folder) = self.config.local_folder.clone() else {
            self.local_tracks.clear();
            return;
        };
        let tx = self.api_tx.clone();
        self.set_status("Сканирование локальной папки...", None);
        thread::spawn(move || {
            let tracks = crate::audio::scan_folder_tracks(&folder);
            let _ = tx.send(ApiMsg::LocalTracksScanned(tracks));
            ctx.request_repaint();
        });
    }

    pub fn create_mix_playlist(&mut self, title: &str) {
        let t = title.trim();
        if t.is_empty() { return; }
        let id = format!("mix_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(1));
        self.custom_playlists.push(CustomMixPlaylist { id, title: t.to_string(), tracks: Vec::new() });
        save_custom_playlists(&self.custom_playlists);
        self.rebuild_combined_playlists();
    }

    pub fn add_track_to_mix(&mut self, mix_id: &str, track: TrackItem) {
        if let Some(mx) = self.custom_playlists.iter_mut().find(|m| m.id == mix_id) {
            if !mx.tracks.iter().any(|x| x.id == track.id) {
                mx.tracks.push(track);
                let mx_title = mx.title.clone();
                let updated = mx.tracks.clone();
                save_custom_playlists(&self.custom_playlists);
                self.set_status(format!("Добавлено в «{}»", mx_title), Some(3));
                if self.viewing_collection && self.collection_mix_id.as_deref() == Some(mix_id) {
                    self.playlist_tracks = updated;
                }
                self.rebuild_combined_playlists();
            }
        }
    }

    pub fn can_edit_playlist_for_uid(src: &PlaylistSource, my_ym_uid: Option<u64>) -> bool {
        match src {
            PlaylistSource::CustomMix(_) => true,
            PlaylistSource::UserPlaylist { kind, owner_uid, .. } => {
                *kind != 3
                    && match (owner_uid, my_ym_uid) {
                        (Some(o), Some(me)) => *o == me,
                        _ => true,
                    }
            }
            PlaylistSource::YtmPlaylist { browse_id, .. } => {
                !browse_id.starts_with("MPREb_") && !browse_id.starts_with("VLRD")
            }
            PlaylistSource::ScPlaylist { .. } => false,
            PlaylistSource::Likes => false,
        }
    }

    pub fn is_playlist_editable(&self, src: &PlaylistSource) -> bool {
        Self::can_edit_playlist_for_uid(src, self.ym_uid)
    }

    pub fn rename_platform_playlist(&mut self, src: PlaylistSource, new_title: String, ctx: &egui::Context) {
        let clean = new_title.trim().to_string();
        if clean.is_empty() {
            return;
        }
        match src.clone() {
            PlaylistSource::CustomMix(mid) => {
                if let Some(mx) = self.custom_playlists.iter_mut().find(|m| m.id == mid) {
                    mx.title = clean.clone();
                    save_custom_playlists(&self.custom_playlists);
                    self.rebuild_combined_playlists();
                    if self.collection_source.as_ref() == Some(&src) {
                        self.collection_title = clean;
                    }
                    self.set_status("Микс переименован", Some(3));
                }
            }
            PlaylistSource::UserPlaylist { kind, .. } => {
                let Some(uid) = self.ym_uid else { return };
                let tok = self.config.token.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                let title_c = clean.clone();
                self.sync_status = format!("Переименование в «{}»...", clean);
                thread::spawn(move || {
                    match rename_ym_playlist(&tok, uid, kind, &title_c) {
                        Ok(()) => { let _ = tx.send(ApiMsg::PlaylistRenamed { source: src, new_title: title_c }); }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            PlaylistSource::YtmPlaylist { browse_id, .. } => {
                let ck = self.config.ytm_cookie.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                let title_c = clean.clone();
                self.sync_status = format!("Переименование в «{}»...", clean);
                thread::spawn(move || {
                    match rename_ytm_playlist(&ck, &browse_id, &title_c) {
                        Ok(()) => { let _ = tx.send(ApiMsg::PlaylistRenamed { source: src, new_title: title_c }); }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            PlaylistSource::ScPlaylist { .. } | PlaylistSource::Likes => {}
        }
    }

    pub fn open_track_artist_or_picker(&mut self, track: &TrackItem, ctx: &egui::Context) {
        if track.provider == TrackProvider::Local {
            return;
        }
        let artists = track.resolved_artists();
        if artists.len() > 1 {
            let pos = ctx
                .input(|i| i.pointer.latest_pos())
                .unwrap_or_else(|| ctx.screen_rect().center());
            self.artist_picker_popup = Some((track.provider, artists, pos));
        } else if let Some(first) = artists.into_iter().next() {
            let aid = if first.id.is_empty() { track.artist_id.clone() } else { Some(first.id) };
            self.navigate_to_artist(track.provider, aid, first.name, ctx);
        } else {
            self.navigate_to_artist(track.provider, track.artist_id.clone(), track.artist.clone(), ctx);
        }
    }

    pub fn open_track_album(&mut self, track: &TrackItem, ctx: &egui::Context) {
        let Some(aid) = track.album_id.clone().filter(|s| !s.is_empty()) else { return };
        let al = AlbumItem {
            id: aid,
            title: track.album_title.clone().unwrap_or_else(|| track.title.clone()),
            artist: track.artist.clone(),
            year: None,
            cover_url: track.cover_url.clone(),
            kind: None,
        };
        self.show_lyrics = false;
        self.open_any_album(al, false, ctx);
    }

    pub fn create_platform_playlist(
        &mut self,
        target: TrackProvider,
        title: &str,
        pending_track: Option<TrackItem>,
        ctx: &egui::Context,
    ) {
        let clean = title.trim().to_string();
        if clean.is_empty() { return; }
        match target {
            TrackProvider::Local => {
                self.create_mix_playlist(&clean);
                if let (Some(tr), Some(last_id)) = (
                    pending_track,
                    self.custom_playlists.last().map(|m| m.id.clone()),
                ) {
                    self.add_track_to_mix(&last_id, tr);
                }
            }
            TrackProvider::Yandex => {
                let Some(uid) = self.ym_uid else {
                    self.set_status("Сначала подключите Яндекс Музыку", Some(4));
                    return;
                };
                let tok = self.config.token.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                self.sync_status = format!("Создание плейлиста «{}»...", clean);
                thread::spawn(move || {
                    match create_ym_playlist(&tok, uid, &clean) {
                        Ok(entry) => { let _ = tx.send(ApiMsg::PlaylistCreated { entry, pending_track }); }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            TrackProvider::YouTubeMusic => {
                let ck = self.config.ytm_cookie.clone();
                if ck.trim().is_empty() {
                    self.set_status("Сначала войдите в YouTube Music", Some(4));
                    return;
                }
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                self.sync_status = format!("Создание плейлиста «{}»...", clean);
                thread::spawn(move || {
                    match create_ytm_playlist(&ck, &clean) {
                        Ok(entry) => { let _ = tx.send(ApiMsg::PlaylistCreated { entry, pending_track }); }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            _ => {}
        }
    }

    pub fn delete_platform_playlist(&mut self, src: PlaylistSource, ctx: &egui::Context) {
        match src.clone() {
            PlaylistSource::CustomMix(mid) => {
                let ckey = Self::playlist_cover_key(&src);
                self.reset_custom_cover(&ckey, ctx);
                self.custom_playlists.retain(|m| m.id != mid);
                save_custom_playlists(&self.custom_playlists);
                self.rebuild_combined_playlists();
                if self.collection_source.as_ref() == Some(&src) {
                    self.viewing_collection = false;
                    self.collection_source = None;
                    self.collection_mix_id = None;
                }
                self.set_status("Микс удалён", Some(3));
            }
            PlaylistSource::UserPlaylist { kind, title, .. } => {
                let Some(uid) = self.ym_uid else { return };
                let tok = self.config.token.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                self.sync_status = format!("Удаление «{}»...", title);
                thread::spawn(move || {
                    match delete_ym_playlist(&tok, uid, kind) {
                        Ok(()) => { let _ = tx.send(ApiMsg::PlaylistDeleted { source: src }); }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            PlaylistSource::YtmPlaylist { browse_id, title } => {
                let ck = self.config.ytm_cookie.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                self.sync_status = format!("Удаление «{}»...", title);
                thread::spawn(move || {
                    match delete_ytm_playlist(&ck, &browse_id) {
                        Ok(()) => { let _ = tx.send(ApiMsg::PlaylistDeleted { source: src }); }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            PlaylistSource::ScPlaylist { .. } | PlaylistSource::Likes => {}
        }
    }

    pub fn add_track_to_platform_playlist(
        &mut self,
        src: PlaylistSource,
        track: TrackItem,
        ctx: &egui::Context,
    ) {
        match src.clone() {
            PlaylistSource::CustomMix(mid) => self.add_track_to_mix(&mid, track),
            PlaylistSource::UserPlaylist { kind, title, .. } => {
                let Some(uid) = self.ym_uid else { return };
                let tok = self.config.token.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                let reload = if self.viewing_collection && self.collection_source.as_ref() == Some(&src) {
                    Some(src)
                } else {
                    None
                };
                self.sync_status = format!("Добавление в «{}»...", title);
                thread::spawn(move || {
                    match add_track_to_ym_playlist(&tok, uid, kind, &track.id, track.album_id.as_deref()) {
                        Ok(()) => {
                            let _ = tx.send(ApiMsg::PlaylistTrackOpDone {
                                status: format!("Добавлено в «{}»", title),
                                reload_source: reload,
                            });
                        }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            PlaylistSource::YtmPlaylist { browse_id, title } => {
                let ck = self.config.ytm_cookie.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                let reload = if self.viewing_collection && self.collection_source.as_ref() == Some(&src) {
                    Some(src)
                } else {
                    None
                };
                self.sync_status = format!("Добавление в «{}»...", title);
                thread::spawn(move || {
                    match add_track_to_ytm_playlist(&ck, &browse_id, &track.id) {
                        Ok(()) => {
                            let _ = tx.send(ApiMsg::PlaylistTrackOpDone {
                                status: format!("Добавлено в «{}»", title),
                                reload_source: reload,
                            });
                        }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            PlaylistSource::ScPlaylist { .. } | PlaylistSource::Likes => {}
        }
    }

    pub fn remove_track_from_current_playlist(&mut self, track: TrackItem, ctx: &egui::Context) {
        let Some(src) = self.collection_source.clone() else { return };
        self.playlist_tracks.retain(|t| t.id != track.id);
        match src {
            PlaylistSource::CustomMix(mid) => {
                if let Some(mx) = self.custom_playlists.iter_mut().find(|m| m.id == mid) {
                    mx.tracks.retain(|t| t.id != track.id);
                    save_custom_playlists(&self.custom_playlists);
                    self.rebuild_combined_playlists();
                    self.set_status("Трек удалён из микса", Some(3));
                }
            }
            PlaylistSource::UserPlaylist { kind, .. } => {
                let Some(uid) = self.ym_uid else { return };
                let tok = self.config.token.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                self.sync_status = "Удаление трека из Яндекса...".into();
                thread::spawn(move || {
                    match remove_track_from_ym_playlist(&tok, uid, kind, &track.id) {
                        Ok(()) => {
                            let _ = tx.send(ApiMsg::PlaylistTrackOpDone {
                                status: "Трек удалён из плейлиста".into(),
                                reload_source: None,
                            });
                        }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            PlaylistSource::YtmPlaylist { browse_id, .. } => {
                let ck = self.config.ytm_cookie.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                self.sync_status = "Удаление трека из YouTube Music...".into();
                thread::spawn(move || {
                    match remove_track_from_ytm_playlist(
                        &ck,
                        &browse_id,
                        &track.id,
                        track.playlist_item_id.as_deref(),
                    ) {
                        Ok(()) => {
                            let _ = tx.send(ApiMsg::PlaylistTrackOpDone {
                                status: "Трек удалён из плейлиста".into(),
                                reload_source: None,
                            });
                        }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
            }
            PlaylistSource::ScPlaylist { .. } | PlaylistSource::Likes => {}
        }
    }



    pub fn trigger_ym_init(&mut self, ctx: egui::Context) {
        let tok = self.config.token.trim().to_string();
        if tok.is_empty() { return; }
        self.sync_status = "Синхронизация Яндекса...".into();
        let tx = self.api_tx.clone();
        thread::spawn(move || {
            match fetch_ym_init(&tok) {
                Ok((uid, playlists, liked_albums, liked_artists, liked_ids, initial_tracks)) => {
                    let total = liked_ids.len();
                    let liked_c = liked_ids.clone();
                    let _ = tx.send(ApiMsg::InitDone {
                        uid,
                        playlists,
                        liked_albums,
                        liked_artists,
                        liked_ids,
                        initial_tracks,
                    });
                    ctx.request_repaint();
                    if total > 150 {
                        let cl = shared_ym_client();
                        let base = ym_api_base();
                        let auth = format!("OAuth {}", tok);
                        for ch in liked_c[150..].chunks(150) {
                            if let Ok(more) = fetch_tracks_chunk(&cl, &base, &auth, ch, &liked_c) {
                                if !more.is_empty() {
                                    let _ = tx.send(ApiMsg::LikesChunkAppended { tracks: more });
                                    ctx.request_repaint();
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(ApiMsg::Error(e));
                    ctx.request_repaint();
                }
            }

        });
    }

    pub fn trigger_ytm_init(&mut self, ctx: egui::Context) {
        let ck = self.config.ytm_cookie.trim().to_string();
        if ck.is_empty() { return; }
        self.sync_status = "Синхронизация YouTube Music...".into();
        let tx = self.api_tx.clone();
        thread::spawn(move || {
            match fetch_ytm_init(&ck) {
                Ok((account_name, playlists, liked_tracks, liked_artists)) => {
                    let _ = tx.send(ApiMsg::YtmInitDone { account_name, playlists, liked_tracks, liked_artists });
                }
                Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
            }
            ctx.request_repaint();
        });
    }

    pub fn trigger_ytm_verify(&mut self, raw_cookie: String, ctx: egui::Context) {
        let clean = clean_cookie_header(&raw_cookie);
        self.oobe_busy = true;
        self.oobe_status = "Проверка сессии YouTube Music...".into();
        self.sync_status = "Проверка YouTube Music...".into();
        let tx = self.api_tx.clone();
        thread::spawn(move || {
            let res = verify_ytm_cookie(&clean);
            let _ = tx.send(ApiMsg::YtmVerifyResult(res));
            ctx.request_repaint();
        });
    }

    pub fn select_playlist(&mut self, idx: usize, ctx: &egui::Context) {
        if idx >= self.playlists.len() { return; }
        self.selected_playlist = idx;
        let entry = self.playlists[idx].clone();

        self.viewing_collection = true;
        self.return_to_search_from_collection = false;
        self.collection_title = entry.title.clone();
        self.collection_subtitle = entry.subtitle.clone();
        self.collection_cover = entry.cover_url.clone();
        self.collection_mix_id = None;
        self.collection_album_id = None;
        self.collection_source = Some(entry.source.clone());
        self.playlist_tracks.clear();

        match entry.source.clone() {
            PlaylistSource::CustomMix(mix_id) => {
                self.collection_mix_id = Some(mix_id.clone());
                if let Some(mx) = self.custom_playlists.iter().find(|m| m.id == mix_id) {
                    self.playlist_tracks = mx.tracks.clone();
                }
                return;
            }
            PlaylistSource::YtmPlaylist { browse_id, .. } => {
                let ck = self.config.ytm_cookie.clone();
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                self.collection_seq = self.collection_seq.wrapping_add(1);
                let cseq = self.collection_seq;
                self.set_status("Загрузка плейлиста YTM...", None);
                thread::spawn(move || {
                    match fetch_ytm_playlist_tracks(&ck, &browse_id) {
                        Ok(tracks) => { let _ = tx.send(ApiMsg::PlaylistLoaded { seq: cseq, tracks }); }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
                return;
            }
            PlaylistSource::ScPlaylist { id, .. } => {
                let tx = self.api_tx.clone();
                let ctx_c = ctx.clone();
                self.collection_seq = self.collection_seq.wrapping_add(1);
                let cseq = self.collection_seq;
                self.set_status("Загрузка плейлиста SoundCloud...", None);
                thread::spawn(move || {
                    match fetch_sc_album_tracks(&id) {
                        Ok(tracks) => { let _ = tx.send(ApiMsg::PlaylistLoaded { seq: cseq, tracks }); }
                        Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                    }
                    ctx_c.request_repaint();
                });
                return;
            }
            _ => {}
        }

        let Some(uid) = self.ym_uid else { return };
        let tok = self.config.token.clone();
        let liked = self.liked_ids.clone();
        let src = entry.source.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.collection_seq = self.collection_seq.wrapping_add(1);
        let cseq = self.collection_seq;
        self.sync_status = "Загрузка плейлиста...".into();

        thread::spawn(move || {
            match fetch_playlist_tracks(&tok, uid, &src, &liked) {
                Ok(tracks) => { let _ = tx.send(ApiMsg::PlaylistLoaded { seq: cseq, tracks }); }
                Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
            }
            ctx_c.request_repaint();
        });
    }

    pub fn open_library_album(&mut self, album: AlbumItem, ctx: &egui::Context) {
        self.open_any_album(album, false, ctx);
    }

    pub fn open_any_album(&mut self, album: AlbumItem, from_search: bool, ctx: &egui::Context) {
        let is_sc = album.id.starts_with("sc_pl_");
        let is_ytm = album.id.starts_with("ytm_al_");
        let tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        if !is_sc && !is_ytm && tok.is_empty() {
            return;
        }
        self.active_tab = LeftTab::Playlists;
        self.viewing_collection = true;
        self.return_to_search_from_collection = from_search;
        self.collection_mix_id = None;
        self.collection_source = None;
        self.collection_album_id = Some(album.id.clone());
        self.collection_title = album.title.clone();
        self.collection_subtitle = match album.year {
            Some(y) => format!("{} · {}", album.artist, y),
            None => album.artist.clone(),
        };
        self.collection_cover = self.resolve_album_cover(&album.id, album.cover_url.as_deref());
        self.playlist_tracks.clear();
        self.sync_status = format!("Загрузка альбома «{}»...", album.title);

        let liked = self.liked_ids.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.collection_seq = self.collection_seq.wrapping_add(1);
        let cseq = self.collection_seq;
        let aid = album.id.clone();
        thread::spawn(move || {
            let res = if is_sc {
                fetch_sc_album_tracks(&aid)
            } else if is_ytm {
                fetch_ytm_playlist_tracks(&ytm_ck, &aid)
            } else {
                fetch_album_tracks(&tok, &aid, &liked)
            };
            match res {
                Ok(tracks) => { let _ = tx.send(ApiMsg::PlaylistLoaded { seq: cseq, tracks }); }
                Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
            }
            ctx_c.request_repaint();
        });
    }
    pub fn toggle_library_album_like(&mut self, album_id: &str) {
        let now_liked = if let Some(pos) = self.unliked_album_ids.iter().position(|x| x == album_id) {
            self.unliked_album_ids.remove(pos);
            true
        } else {
            self.unliked_album_ids.push(album_id.to_string());
            false
        };
        if let Some(uid) = self.ym_uid {
            let tok = self.config.token.clone();
            let aid = album_id.to_string();
            thread::spawn(move || { set_album_like_remote(&tok, uid, &aid, now_liked); });
        }
    }

    pub fn rebuild_liked_artists(&mut self) {
        let mut out: Vec<LikedArtistItem> = Vec::new();
        let mut push_uniq = |src: &[LikedArtistItem]| {
            for a in src {
                if !out.iter().any(|x| x.provider == a.provider && x.id == a.id) {
                    out.push(a.clone());
                }
            }
        };
        match self.effective_primary_provider() {
            TrackProvider::YouTubeMusic => {
                push_uniq(&self.ytm_liked_artists);
                push_uniq(&self.ym_liked_artists);
                push_uniq(&self.sc_liked_artists);
            }
            TrackProvider::SoundCloud => {
                push_uniq(&self.sc_liked_artists);
                push_uniq(&self.ytm_liked_artists);
                push_uniq(&self.ym_liked_artists);
            }
            _ => {
                push_uniq(&self.ym_liked_artists);
                push_uniq(&self.ytm_liked_artists);
                push_uniq(&self.sc_liked_artists);
            }
        }
        push_uniq(&self.config.liked_artists_local);
        self.liked_artists = out;
    }

    pub fn is_artist_liked(&self, provider: TrackProvider, artist_id: &str) -> bool {
        if artist_id.is_empty() {
            return false;
        }
        self.liked_artists
            .iter()
            .any(|a| a.provider == provider && a.id == artist_id)
    }

    pub fn toggle_artist_like(&mut self, artist: LikedArtistItem) {
        if artist.id.is_empty() {
            return;
        }
        let currently_liked = self.is_artist_liked(artist.provider, &artist.id);
        let new_state = !currently_liked;

        match artist.provider {
            TrackProvider::Yandex => {
                if new_state {
                    if !self.ym_liked_artists.iter().any(|a| a.id == artist.id) {
                        self.ym_liked_artists.insert(0, artist.clone());
                    }
                } else {
                    self.ym_liked_artists.retain(|a| a.id != artist.id);
                }
                if let Some(uid) = self.ym_uid {
                    let tok = self.config.token.clone();
                    let aid = artist.id.clone();
                    thread::spawn(move || {
                        set_artist_like_remote(&tok, uid, &aid, new_state);
                    });
                } else {
                    // Гостевой/оффлайн-фолбэк
                    if new_state {
                        if !self.config.liked_artists_local.iter().any(|a| a.provider == artist.provider && a.id == artist.id) {
                            self.config.liked_artists_local.insert(0, artist.clone());
                        }
                    } else {
                        self.config.liked_artists_local.retain(|a| !(a.provider == artist.provider && a.id == artist.id));
                    }
                    self.mark_config_dirty();
                }
            }
            TrackProvider::YouTubeMusic => {
                if !self.config.ytm_cookie.trim().is_empty() {
                    if new_state {
                        if !self.ytm_liked_artists.iter().any(|a| a.id == artist.id) {
                            self.ytm_liked_artists.insert(0, artist.clone());
                        }
                    } else {
                        self.ytm_liked_artists.retain(|a| a.id != artist.id);
                    }
                    let ck = self.config.ytm_cookie.clone();
                    let aid = artist.id.clone();
                    thread::spawn(move || {
                        set_ytm_artist_like_remote(&ck, &aid, new_state);
                    });
                } else {
                    if new_state {
                        if !self.config.liked_artists_local.iter().any(|a| a.provider == artist.provider && a.id == artist.id) {
                            self.config.liked_artists_local.insert(0, artist.clone());
                        }
                    } else {
                        self.config.liked_artists_local.retain(|a| !(a.provider == artist.provider && a.id == artist.id));
                    }
                    self.mark_config_dirty();
                }
            }
            TrackProvider::SoundCloud => {
                if !self.config.sc_oauth_token.trim().is_empty() {
                    if new_state {
                        if !self.sc_liked_artists.iter().any(|a| a.id == artist.id) {
                            self.sc_liked_artists.insert(0, artist.clone());
                        }
                    } else {
                        self.sc_liked_artists.retain(|a| a.id != artist.id);
                    }
                    let tok = self.config.sc_oauth_token.clone();
                    let aid = artist.id.clone();
                    thread::spawn(move || {
                        set_sc_artist_follow_remote(&tok, &aid, new_state);
                    });
                } else {
                    if new_state {
                        if !self.config.liked_artists_local.iter().any(|a| a.provider == artist.provider && a.id == artist.id) {
                            self.config.liked_artists_local.insert(0, artist.clone());
                        }
                    } else {
                        self.config.liked_artists_local.retain(|a| !(a.provider == artist.provider && a.id == artist.id));
                    }
                    self.mark_config_dirty();
                }
            }
            _ => {
                if new_state {
                    if !self.config.liked_artists_local.iter().any(|a| a.provider == artist.provider && a.id == artist.id) {
                        self.config.liked_artists_local.insert(0, artist.clone());
                    }
                } else {
                    self.config.liked_artists_local.retain(|a| !(a.provider == artist.provider && a.id == artist.id));
                }
                self.mark_config_dirty();
            }
        }

        // Обновляем счётчик лайков/подписчиков прямо на открытой карточке профиля
        if let Some(cur_arc) = self.viewing_artist.as_ref() {
            if cur_arc.provider == artist.provider && cur_arc.id == artist.id {
                let mut cloned = (**cur_arc).clone();
                if let Some(cnt) = cloned.likes_or_followers.as_mut() {
                    if new_state {
                        *cnt = cnt.saturating_add(1);
                    } else {
                        *cnt = cnt.saturating_sub(1);
                    }
                }
                self.viewing_artist = Some(Arc::new(cloned));
            }
        }

        self.rebuild_liked_artists();
        if new_state {
            self.set_status(format!("«{}» добавлен в любимых исполнителей", artist.name), Some(3));
        } else {
            self.set_status(format!("«{}» убран из любимых исполнителей", artist.name), Some(3));
        }
    }

    pub fn trigger_search(&mut self, ctx: &egui::Context) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() { return; }
        if extract_youtube_video_id(&q).is_some() {
            self.active_tab = LeftTab::Search;
            self.search_provider = TrackProvider::YouTubeMusic;
            self.viewing_sublist = false;
            self.viewing_artist = None;
            self.artist_loading = false;
            self.trigger_yt_link_import(q, false, ctx);
            return;
        }
        let prov = self.search_provider;
        self.active_tab = LeftTab::Search;
        self.viewing_sublist = false;
        self.viewing_artist = None;
        self.artist_loading = false;
        self.search_header = format!("Поиск: «{}»", q);
        let prov_ru = match prov {
            TrackProvider::Yandex => "Яндекс Музыке",
            TrackProvider::YouTubeMusic => "YouTube Music",
            TrackProvider::SoundCloud => "SoundCloud",
            TrackProvider::Local => "локальной папке",
        };
        self.sync_status = format!("Поиск в {}...", prov_ru);

        let ym_tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        let liked = self.liked_ids.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.search_seq = self.search_seq.wrapping_add(1);
        let sseq = self.search_seq;

        thread::spawn(move || {
            let res = match prov {
                TrackProvider::Yandex => {
                    if ym_tok.trim().is_empty() {
                        Err("Подключите Яндекс во вкладке Аккаунты".into())
                    } else {
                        search_ym_all(&ym_tok, &q, &liked)
                    }
                }
                TrackProvider::YouTubeMusic => {
                    search_ytm_all(&ytm_ck, &q)
                }
                TrackProvider::SoundCloud => {
                    search_soundcloud_all(&q).map(|(ar, tr)| (ar, Vec::new(), tr))
                }
                TrackProvider::Local => {
                    Err("Не поддерживается".into())
                }
            };
            match res {
                Ok((artists, albums, tracks)) => {
                    let _ = tx.send(ApiMsg::SearchDone { seq: sseq, artists, albums, tracks });
                }
                Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
            }
            ctx_c.request_repaint();
        });
    }

    pub fn navigate_to_artist(
        &mut self,
        provider: TrackProvider,
        artist_id: Option<String>,
        artist_name: String,
        ctx: &egui::Context,
    ) {
        let clean_name = artist_name.trim().to_string();
        if clean_name.is_empty() || clean_name == "Ostinato" {
            return;
        }
        self.show_lyrics = false;
        match provider {
            TrackProvider::Yandex => {
                if !self.config.token.trim().is_empty() {
                    self.open_artist_profile(TrackProvider::Yandex, artist_id, clean_name, ctx);
                    return;
                }
            }
            TrackProvider::SoundCloud => {
                self.open_artist_profile(TrackProvider::SoundCloud, artist_id, clean_name, ctx);
                return;
            }
            TrackProvider::YouTubeMusic => {
                self.open_artist_profile(TrackProvider::YouTubeMusic, artist_id, clean_name, ctx);
                return;
            }
            _ => {}
        }
        if provider != TrackProvider::Local {
            self.search_provider = provider;
        }
        self.search_query = clean_name;
        self.trigger_search(ctx);
    }

    pub fn open_artist_profile(
        &mut self,
        provider: TrackProvider,
        artist_id: Option<String>,
        artist_name: String,
        ctx: &egui::Context,
    ) {
        if provider == TrackProvider::Yandex && self.config.token.trim().is_empty() {
            self.set_status("Подключите Яндекс во вкладке Аккаунты", Some(4));
            return;
        }
        self.mascot_edit_mode = false;
        self.player_more_open = false;
        self.player_more_pinned = false;
        self.search_provider = provider;
        self.active_tab = LeftTab::Search;
        self.viewing_sublist = true;
        self.viewing_artist = None;
        self.viewing_artist_releases = false;
        self.viewing_artist_tracks = false;
        self.artist_tracks_query.clear();
        self.return_to_library_from_artist = false;
        self.artist_releases_filter = 0;
        self.artist_loading = true;
        self.search_header = format!("Исполнитель: {}", artist_name);
        self.sync_status = format!("Загрузка {}...", artist_name);

        let tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        let liked = self.liked_ids.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.artist_seq = self.artist_seq.wrapping_add(1);
        let aseq = self.artist_seq;

        thread::spawn(move || {
            let res = match provider {
                TrackProvider::Yandex => {
                    fetch_ym_artist_profile(&tok, artist_id.as_deref(), &artist_name, &liked)
                }
                TrackProvider::SoundCloud => {
                    fetch_sc_artist_profile(artist_id.as_deref(), &artist_name)
                }
                TrackProvider::YouTubeMusic => {
                    fetch_ytm_artist_profile(&ytm_ck, artist_id.as_deref(), &artist_name)
                }
                _ => Err("Профиль исполнителя не поддерживается для этого сервиса".into()),
            };
            match res {
                Ok(profile) => {
                    let _ = tx.send(ApiMsg::ArtistLoaded { seq: aseq, profile });
                }
                Err(e) => {
                    let _ = tx.send(ApiMsg::Error(e));
                }
            }
            ctx_c.request_repaint();
        });
    }

    pub fn request_lyrics_for_current(&mut self, ctx: &egui::Context) {
        let Some(cur) = &self.current_track else { return };
        if self.lyrics_track_id.as_deref() == Some(cur.id.as_str()) { return; }
        let tid = cur.id.clone();
        let title = cur.title.clone();
        let artist = cur.artist.clone();
        let dur = cur.duration_sec;

        self.lyrics_track_id = Some(tid.clone());
        self.lyrics_lines.clear();
        self.lyrics_synced = false;

        let tok = self.config.token.clone();
        self.lyrics_loading = true;
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        thread::spawn(move || {
            match fetch_track_lyrics(&tok, &tid, &title, &artist, dur) {
                Ok((synced, lines)) => { let _ = tx.send(ApiMsg::LyricsReady { track_id: tid, synced, lines }); }
                Err(_) => { let _ = tx.send(ApiMsg::LyricsReady { track_id: tid, synced: false, lines: Vec::new() }); }
            }
            ctx_c.request_repaint();
        });
    }


    pub fn export_current_mp3(&mut self, ctx: &egui::Context) {
        let Some(tr) = self.current_track.clone() else { return };
        if tr.local_path.is_some() {
            self.set_status("Трек уже сохранён в локальной папке", Some(3));
            return;
        }
        let target_dir: PathBuf = if let Some(dir) = &self.config.local_folder {
            dir.clone()
        } else {
            self.spawn_file_dialog(
                ctx,
                FileDialogKind::ExportMp3Folder,
                "Выбрать папку для сохранения аудио",
                None,
                &[],
                1,
                None,
            );
            return;
        };

        let ext = if tr.provider == TrackProvider::YouTubeMusic { "m4a" } else { "mp3" };
        let file_name = format!("{}.{}", sanitize_filename(&format!("{} - {}", tr.artist, tr.title)), ext);
        let full_path = target_dir.join(&file_name);
        let ym_tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.sync_status = "Сохранение аудио...".into();

        thread::spawn(move || {
            match download_any_track_bytes(&tr, &ym_tok, &ytm_ck) {
                Ok(bytes) => {
                    if std::fs::write(&full_path, &bytes).is_ok() {
                        let _ = tx.send(ApiMsg::ExportDone(format!("Сохранено: {}", file_name)));
                    } else {
                        let _ = tx.send(ApiMsg::Error("Ошибка записи файла".into()));
                    }
                }
                Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
            }
            ctx_c.request_repaint();
        });
    }
    pub fn push_to_history(&mut self, track: TrackItem) {
        if self.history.front().map(|t| t.id == track.id).unwrap_or(false) { return; }
        self.history.push_front(track);
        while self.history.len() > 80 { self.history.pop_back(); }
    }

    pub fn enqueue_next(&mut self, track: TrackItem) {
        self.user_queue.push_front(track);
        self.preloaded_audio = None;
        self.preloading_track_id = None;
        self.preload_checked_id = None;
    }

    pub fn enqueue_last(&mut self, track: TrackItem) {
        self.user_queue.push_back(track);
    }

    pub fn rebuild_shuffle_order(&mut self) {
        let len = self.active_pool.len();
        self.shuffle_order = (0..len).collect();
        if self.config.shuffle && len > 1 {
            let mut rng = rand::thread_rng();
            self.shuffle_order.shuffle(&mut rng);
            if let Some(cur) = self.current_pool_idx {
                if let Some(pos) = self.shuffle_order.iter().position(|&x| x == cur) {
                    self.shuffle_order.swap(0, pos);
                }
            }
        }
        self.shuffle_ptr = 0;
    }

    pub fn toggle_shuffle(&mut self) {
        if self.playback_ctx == PlaybackContext::Wave { return; }
        self.config.shuffle = !self.config.shuffle;
        self.mark_config_dirty();
        self.rebuild_shuffle_order();
        self.preloaded_audio = None;
        self.preloading_track_id = None;
        self.preload_checked_id = None;
    }

    pub fn cycle_repeat(&mut self) {
        if self.playback_ctx == PlaybackContext::Wave { return; }
        self.config.repeat = match self.config.repeat {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
        self.preloaded_audio = None;
        self.preloading_track_id = None;
        self.preload_checked_id = None;
        self.mark_config_dirty();
    }

    pub fn start_track_from_pool(&mut self, pool: Vec<TrackItem>, idx: usize, ctx_kind: PlaybackContext, ctx: &egui::Context) {
        if idx >= pool.len() { return; }
        let tr = pool[idx].clone();
        self.playback_ctx = ctx_kind;
        self.active_pool_is_ym_likes = false;
        self.active_pool = pool;
        self.current_pool_idx = Some(idx);
        self.rebuild_shuffle_order();
        if !self.config.shuffle { self.shuffle_ptr = idx; }
        self.track_slide_dir = 0.0;
        self.play_track_direct(tr, true, false, ctx);
        self.prefetch_ytm_upcoming();
    }

    pub fn is_anticensor_active_for(&self, track: &TrackItem) -> bool {
        self.config.anticensor_enabled && self.anticensor.lookup_hit(track).is_some()
    }

    pub fn trigger_anticensor_community_sync(&mut self, ctx: egui::Context, silent: bool) {
        if self.anticensor_syncing {
            return;
        }
        self.anticensor_syncing = true;
        if !silent {
            self.anticensor_sync_status = "Обновление общей базы...".into();
        }
        let tx = self.api_tx.clone();
        thread::spawn(move || {
            let result = anticensor::fetch_community_db_from_github();
            let _ = tx.send(ApiMsg::AntiCensorCommunitySynced { result, silent });
            ctx.request_repaint();
        });
    }

    pub fn dismiss_ny_greeting(&mut self, apply_theme: bool, ctx: &egui::Context) {
        self.ny_greeting_open = false;
        self.config.ny_greeting_seen = true;
        if apply_theme {
            self.apply_selected_theme(crate::theme::NEW_YEAR_THEME_NAME, ctx);
            self.set_status("С Новым годом! Включена новогодняя тема", Some(4));
        }
        self.config_dirty_at = None;
        self.config.save();
    }

    pub fn dismiss_anticensor_share_modal(&mut self, never_again: bool) {
        self.anticensor_share_modal_open = false;
        if never_again {
            self.config.anticensor_share_prompt_never = true;
            self.set_status("Напоминания о базе Anti-Censor отключены навсегда", Some(4));
        } else {
            let count = self.anticensor.player_count() as u32;
            let mut next = self.config.anticensor_share_next_threshold.max(5);
            while next <= count {
                next = next.saturating_add(10);
            }
            self.config.anticensor_share_next_threshold = next;
        }
        self.config_dirty_at = None;
        self.config.save();
    }

    pub fn toggle_current_track_censored(&mut self, ctx: &egui::Context) {
        let Some(cur) = self.current_track.clone() else { return };
        if cur.provider != TrackProvider::Yandex {
            self.set_status("Anti-Censor работает для треков Яндекс Музыки", Some(3));
            return;
        }

        if self.anticensor.is_marked_by_player(&cur) {
            self.anticensor.unmark_censored(&cur);
            anticensor::evict_resolved_cache(&cur);
            if self.anticensor_active_source.as_ref().map(|(id, _)| id == &cur.id).unwrap_or(false) {
                self.anticensor_active_source = None;
            }
            let in_comm = self.anticensor.is_in_community_db(&cur);
            self.set_status(
                if in_comm {
                    "Убрано из вашей БД (остаётся в общей базе)"
                } else {
                    "Пометка цензуры снята (anticensor_db_player.json)"
                },
                Some(4),
            );
            self.preload_checked_id = None;
            if !in_comm {
                if self.is_playing {
                    let resume = self.current_pos;
                    if resume > 1.5 {
                        self.pending_restore_seek = Some(resume);
                    }
                    self.play_track_direct(cur, false, false, ctx);
                } else {
                    self.track_audio_loaded = false;
                    let _ = self.audio_tx.send(AudioCmd::Stop);
                }
            }
            return;
        }

        if self.anticensor.mark_censored(&cur) {
            remove_cached_audio(&cur.id);
            self.preload_checked_id = None;
            if self.preloaded_audio.as_ref().map(|(id, _)| id == &cur.id).unwrap_or(false) {
                self.preloaded_audio = None;
            }
            let count = self.anticensor.player_count() as u32;
            self.set_status(
                format!("Помечено как цензура (в вашей БД: {})", count),
                Some(4),
            );

            // На 5 помеченных треках и затем каждые +10 (15, 25, 35...) предлагаем скинуть БД в @anymawsad
            let threshold = self.config.anticensor_share_next_threshold.max(5);
            if !self.config.anticensor_share_prompt_never && count >= threshold {
                self.anticensor_share_modal_open = true;
            }

            if self.config.anticensor_enabled {
                let resume = self.current_pos;
                if resume > 1.5 {
                    self.pending_restore_seek = Some(resume);
                }
                self.play_track_direct(cur, false, false, ctx);
            }
        }
    }

    pub fn play_track_direct(&mut self, track: TrackItem, record_prev: bool, use_crossfade: bool, ctx: &egui::Context) {
        let same_as_cur = self.current_track.as_ref().map(|c| c.id == track.id).unwrap_or(false);
        if !same_as_cur {
            let old_cov = self.current_track.as_ref().and_then(|c| c.cover_url.clone());
            if old_cov != track.cover_url {
                self.prev_cover_url = old_cov;
            }
        }
        if record_prev {
            if let Some(prev) = self.current_track.take() {
                if prev.id != track.id {
                    self.push_to_history(prev);
                }
            }
        }
        if let Some(old_sb) = self.active_stream_buf.take() {
            old_sb.cancel();
        }
        let seq = self.play_seq.fetch_add(1, Ordering::SeqCst) + 1;
        if !same_as_cur {
            self.pending_restore_seek = None;
        }
        let restore_pos = self.pending_restore_seek.unwrap_or(0.0);
        self.current_pos = restore_pos;
        self.seek_lock = None;
        self.crossfade_triggered_for = None;
        self.track_transition_start = Instant::now();
        self.resolve_vibe_for_track(&track.id);
        self.current_track = Some(track.clone());
        if !same_as_cur {
            self.mascot_engine.on_track_changed(&self.config.mascot, &track);
        }
        self.save_session_snapshot();
        self.mark_config_dirty();
        self.track_audio_loaded = true;
        self.preloading_track_id = None;
        self.preload_checked_id = None;
        if self.show_lyrics { self.request_lyrics_for_current(ctx); }

        let cf = use_crossfade && self.config.crossfade;
        self.audio_state.finished_seq.store(0, Ordering::SeqCst);

        if self.playback_ctx == PlaybackContext::Wave {
            if !self.wave_seen_ids.contains(&track.id) {
                self.wave_seen_ids.push_back(track.id.clone());
                while self.wave_seen_ids.len() > 250 { self.wave_seen_ids.pop_front(); }
            }
            if self.wave_history.front().map(|t| t.id != track.id).unwrap_or(true) {
                self.wave_history.push_front(track.clone());
                while self.wave_history.len() > 30 { self.wave_history.pop_back(); }
            }
            if track.provider == TrackProvider::Yandex && !self.config.token.trim().is_empty() {
                let tok_fb = self.config.token.clone();
                let st_fb = self.wave_station.clone();
                let tid_fb = track.id.clone();
                let bid_fb = self.wave_batch_id.clone();
                thread::spawn(move || { send_wave_track_started(&tok_fb, &st_fb, &tid_fb, bid_fb.as_deref()); });
            }
            if self.wave_buffer.len() <= 2 {
                self.refill_wave_if_low(false, ctx);
            }
        }

        if let Some(path) = track.local_path.clone() {
            self.sync_status.clear();
            self.is_playing = true;
            self.sync_discord_presence();
            self.maybe_show_sleep_toast(&track, false);
            let _ = self.audio_tx.send(AudioCmd::LoadFile { seq, path, duration: track.duration_sec, vol: self.effective_audio_volume(), crossfade: cf });
            self.consecutive_track_errors = 0;
            if let Some(rs) = self.pending_restore_seek.take() { self.commit_seek(rs); }
            return;
        }
        let ac_hit = if self.config.anticensor_enabled {
            self.anticensor.lookup_hit(&track)
        } else {
            None
        };
        if !same_as_cur || ac_hit.is_none() {
            self.anticensor_active_source = None;
        }

        if ac_hit.is_none() {
            if let Some((cid, bytes)) = self.preloaded_audio.take() {
                if cid == track.id {
                    self.sync_status.clear();
                    self.is_playing = true;
                    self.sync_discord_presence();
                    self.maybe_show_sleep_toast(&track, false);
                    let _ = self.audio_tx.send(AudioCmd::LoadBytes { seq, bytes, duration: track.duration_sec, vol: self.effective_audio_volume(), crossfade: cf });
                    self.consecutive_track_errors = 0;
                    if let Some(rs) = self.pending_restore_seek.take() { self.commit_seek(rs); }
                    return;
                }
            }
            if let Some(cached_path) = cached_audio_path(&track.id) {
                self.sync_status.clear();
                self.is_playing = true;
                self.sync_discord_presence();
                self.maybe_show_sleep_toast(&track, false);
                let _ = self.audio_tx.send(AudioCmd::LoadFile {
                    seq,
                    path: cached_path,
                    duration: track.duration_sec,
                    vol: self.effective_audio_volume(),
                    crossfade: cf,
                });
                self.consecutive_track_errors = 0;
                if let Some(rs) = self.pending_restore_seek.take() { self.commit_seek(rs); }
                return;
            }
        }

        self.track_audio_loaded = false;
        self.track_load_started_at = Some(Instant::now());
        dev_log(
            "PLAY",
            format!(
                "START [{}] {} — {} (id={}, anticensor={})",
                track.provider.short_tag(),
                track.artist,
                track.title,
                track.id,
                ac_hit.is_some()
            ),
        );
        if !cf {
            self.is_playing = false;
            self.audio_state.set_pos(0.0);
            let _ = self.audio_tx.send(AudioCmd::Stop);
            self.sync_discord_presence();
        }
        self.set_status(
            if ac_hit.is_some() { "Anti-Censor: поиск оригинала..." } else { "Загрузка..." },
            None,
        );
        let stream_buf = StreamBuffer::new(None);
        self.active_stream_buf = Some(Arc::clone(&stream_buf));

        let ym_tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        let ac_order = self.config.anticensor_source_order;
        let tx = self.api_tx.clone();
        let seq_ref = Arc::clone(&self.play_seq);
        let ctx_c = ctx.clone();

        thread::spawn(move || {
            let tx_ready = tx.clone();
            let seq_ready = Arc::clone(&seq_ref);
            let ctx_ready = ctx_c.clone();
            let tr_ready = track.clone();
            let buf_ready = Arc::clone(&stream_buf);

            let res = if let Some(hit) = ac_hit {
                if let Some(rep) = anticensor::resolve_uncensored_track(&track, &hit, ac_order, &ytm_ck) {
                    let (rep_prov_str, rep_lbl) = match rep.provider {
                        TrackProvider::SoundCloud => ("sc".to_string(), "SoundCloud".to_string()),
                        TrackProvider::YouTubeMusic => ("ytm".to_string(), "YouTube Music".to_string()),
                        _ => (String::new(), rep.provider.display_name().to_string()),
                    };
                    let rep_id_s = rep.id.clone();
                    let tx_ac = tx.clone();
                    let seq_ac = Arc::clone(&seq_ref);
                    let ctx_ac = ctx_c.clone();
                    let buf_ac = Arc::clone(&stream_buf);
                    let tr_id_ac = track.id.clone();
                    let tr_art_ac = track.artist.clone();
                    let tr_tit_ac = track.title.clone();
                    let ac_notified = Arc::new(AtomicBool::new(false));
                    let ac_notified_cb = Arc::clone(&ac_notified);
                    let rep_prov_cb = rep_prov_str.clone();
                    let rep_id_cb = rep_id_s.clone();
                    let rep_lbl_cb = rep_lbl.clone();

                    let ready_cb = Arc::new(Mutex::new(Some(move |ext_hint: Option<String>| {
                        if seq_ready.load(Ordering::SeqCst) == seq && !buf_ready.is_cancelled() {
                            if !ac_notified_cb.swap(true, Ordering::SeqCst) {
                                let _ = tx_ac.send(ApiMsg::AntiCensorResolved {
                                    orig_id: tr_id_ac,
                                    orig_artist: tr_art_ac,
                                    orig_title: tr_tit_ac,
                                    rep_provider: rep_prov_cb,
                                    rep_id: rep_id_cb,
                                    label: rep_lbl_cb,
                                });
                            }
                            let _ = tx_ready.send(ApiMsg::StreamReady {
                                seq,
                                track: tr_ready,
                                buffer: buf_ready,
                                ext_hint,
                                crossfade: cf,
                            });
                            ctx_ready.request_repaint();
                        }
                    })));
                    let cb_clone = Arc::clone(&ready_cb);
                    match stream_any_track(&rep, &ym_tok, &ytm_ck, &stream_buf, move |ext_hint| {
                        if let Ok(mut g) = cb_clone.lock() {
                            if let Some(f) = g.take() {
                                f(ext_hint);
                            }
                        }
                    }) {
                        Ok(v) => {
                            if v.is_some()
                                && seq_ac.load(Ordering::SeqCst) == seq
                                && !buf_ac.is_cancelled()
                                && !ac_notified.swap(true, Ordering::SeqCst)
                            {
                                let _ = tx.send(ApiMsg::AntiCensorResolved {
                                    orig_id: track.id.clone(),
                                    orig_artist: track.artist.clone(),
                                    orig_title: track.title.clone(),
                                    rep_provider: rep_prov_str,
                                    rep_id: rep_id_s,
                                    label: rep_lbl,
                                });
                                ctx_ac.request_repaint();
                            }
                            Ok(v)
                        }
                        Err(e) => {
                            let not_started = ready_cb.lock().map(|g| g.is_some()).unwrap_or(false);
                            if not_started && !stream_buf.is_cancelled() {
                                dev_log("ANTICENSOR", format!("Замена не запустилась ({}), откат на Яндекс", e));
                                anticensor::evict_resolved_cache(&track);
                                download_any_track_bytes(&track, &ym_tok, &ytm_ck).map(Some)
                            } else {
                                Err(e)
                            }
                        }
                    }
                } else {
                    dev_log("ANTICENSOR", format!("Чистая версия не найдена для {} — {}, играем оригинал", track.artist, track.title));
                    stream_any_track(&track, &ym_tok, &ytm_ck, &stream_buf, move |ext_hint| {
                        if seq_ready.load(Ordering::SeqCst) == seq && !buf_ready.is_cancelled() {
                            let _ = tx_ready.send(ApiMsg::StreamReady {
                                seq,
                                track: tr_ready,
                                buffer: buf_ready,
                                ext_hint,
                                crossfade: cf,
                            });
                            ctx_ready.request_repaint();
                        }
                    })
                }
            } else {
                stream_any_track(&track, &ym_tok, &ytm_ck, &stream_buf, move |ext_hint| {
                    if seq_ready.load(Ordering::SeqCst) == seq && !buf_ready.is_cancelled() {
                        let _ = tx_ready.send(ApiMsg::StreamReady {
                            seq,
                            track: tr_ready,
                            buffer: buf_ready,
                            ext_hint,
                            crossfade: cf,
                        });
                        ctx_ready.request_repaint();
                    }
                })
            };

            match res {
                Ok(Some(bytes)) => {
                    if seq_ref.load(Ordering::SeqCst) == seq && !stream_buf.is_cancelled() {
                        let _ = tx.send(ApiMsg::AudioReady { seq, track, bytes: Arc::new(bytes), crossfade: cf });
                        ctx_c.request_repaint();
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    if seq_ref.load(Ordering::SeqCst) == seq && !stream_buf.is_cancelled() {
                        let _ = tx.send(ApiMsg::AudioLoadError { seq, msg: e });
                        ctx_c.request_repaint();
                    }
                }
            }
        });
    }
    /// Возвращает true ТОЛЬКО пока трек реально буферизуется из сети (НЕ при восстановленном на паузе треке после перезапуска!)
    #[inline]
    pub fn is_track_buffering(&self) -> bool {
        self.active_stream_buf.is_some() && !self.track_audio_loaded
    }

    pub fn peek_upcoming_track_ref(&self) -> Option<&TrackItem> {
        if let Some(qf) = self.user_queue.front() {
            return Some(qf);
        }
        if self.playback_ctx != PlaybackContext::Wave && self.config.repeat == RepeatMode::One {
            return self.current_track.as_ref();
        }
        if self.playback_ctx == PlaybackContext::Wave {
            return self.wave_buffer.front();
        }
        let len = self.active_pool.len();
        if len == 0 {
            return None;
        }
        if self.config.shuffle && self.shuffle_order.len() == len {
            let np = self.shuffle_ptr + 1;
            if np < len {
                return self.shuffle_order.get(np).and_then(|&i| self.active_pool.get(i));
            }
            if self.config.repeat == RepeatMode::All {
                return self.shuffle_order.first().and_then(|&i| self.active_pool.get(i));
            }
            return None;
        }
        let cur = self.current_pool_idx.unwrap_or(0);
        if cur + 1 < len {
            self.active_pool.get(cur + 1)
        } else if self.config.repeat == RepeatMode::All {
            self.active_pool.first()
        } else {
            None
        }
    }


    pub fn prefetch_ytm_slice(&self, tracks: &[TrackItem]) {
        let ytm_ids: Vec<String> = tracks
            .iter()
            .filter(|t| t.provider == TrackProvider::YouTubeMusic)
            .map(|t| t.id.clone())
            .take(6)
            .collect();
        if !ytm_ids.is_empty() {
            prefetch_ytm_urls(ytm_ids, self.config.ytm_cookie.clone());
        }
        let sc_pairs: Vec<(String, String)> = tracks
            .iter()
            .filter(|t| t.provider == TrackProvider::SoundCloud)
            .filter_map(|t| t.stream_hint.as_ref().map(|h| (t.id.clone(), h.clone())))
            .take(3)
            .collect();
        if !sc_pairs.is_empty() {
            prefetch_sc_urls(sc_pairs);
        }
    }

    pub fn prefetch_ytm_upcoming(&self) {
        let mut ytm_ids: Vec<String> = Vec::new();
        let mut sc_pairs: Vec<(String, String)> = Vec::new();
        let mut collect_tr = |tr: &TrackItem| {
            if tr.provider == TrackProvider::YouTubeMusic && ytm_ids.len() < 6 && !ytm_ids.contains(&tr.id) {
                ytm_ids.push(tr.id.clone());
            } else if tr.provider == TrackProvider::SoundCloud && sc_pairs.len() < 3 {
                if let Some(h) = &tr.stream_hint {
                    if !h.is_empty() && !sc_pairs.iter().any(|(id, _)| id == &tr.id) {
                        sc_pairs.push((tr.id.clone(), h.clone()));
                    }
                }
            }
        };
        for tr in &self.user_queue {
            collect_tr(tr);
        }
        if self.playback_ctx == PlaybackContext::Wave {
            for tr in self.wave_buffer.iter().take(6) {
                collect_tr(tr);
            }
        }
        let len = self.active_pool.len();
        if len > 0 {
            if self.config.shuffle && self.shuffle_order.len() == len {
                for step in 1..=6 {
                    let pos = (self.shuffle_ptr + step) % len;
                    if let Some(&idx) = self.shuffle_order.get(pos) {
                        if let Some(tr) = self.active_pool.get(idx) {
                            collect_tr(tr);
                        }
                    }
                }
            } else {
                let cur = self.current_pool_idx.unwrap_or(0);
                for step in 1..=4 {
                    let idx = (cur + step) % len;
                    if let Some(tr) = self.active_pool.get(idx) {
                        collect_tr(tr);
                    }
                }
            }
        }
        if !ytm_ids.is_empty() {
            prefetch_ytm_urls(ytm_ids, self.config.ytm_cookie.clone());
        }
        if !sc_pairs.is_empty() {
            prefetch_sc_urls(sc_pairs);
        }
    }

    pub fn maybe_preload_next(&mut self, ctx: &egui::Context) {
        if !self.track_audio_loaded { return; }
        let Some(cur) = &self.current_track else { return };
        let rem = cur.duration_sec - self.current_pos;
        if rem < 0.4 { return; }
        if self.current_pos < 2.5 && rem > 15.0 { return; }
        let Some(next_ref) = self.peek_upcoming_track_ref() else { return };
        if self.preload_checked_id.as_deref() == Some(next_ref.id.as_str()) {
            return;
        }
        let next_tr = next_ref.clone();
        let tid = next_tr.id.clone();
        self.preload_checked_id = Some(tid.clone());
        if next_tr.local_path.is_some() { return; }
        if self.is_anticensor_active_for(&next_tr) { return; }
        if cached_audio_path(&tid).is_some() { return; }
        if self.preloaded_audio.as_ref().map(|(id, _)| id == &tid).unwrap_or(false) { return; }
        if self.preloading_track_id.as_deref() == Some(tid.as_str()) { return; }

        self.preloading_track_id = Some(tid.clone());
        let ym_tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();

        thread::spawn(move || {
            if let Ok(bytes) = download_any_track_bytes(&next_tr, &ym_tok, &ytm_ck) {
                // Файл уже лежит в дисковом кэше — не держим 8–12 МБ копию в оперативке
                let keep_in_ram = if cached_audio_path(&tid).is_some() {
                    Vec::new()
                } else {
                    bytes
                };
                let _ = tx.send(ApiMsg::PreloadReady { track_id: tid, bytes: Arc::new(keep_in_ram) });
                ctx_c.request_repaint();
            }
        });
    }

    pub fn record_wave_track_id(&mut self, tid: &str) {
        if tid.is_empty() || tid.starts_with("local::") { return; }
        self.config.wave_recent_ids.retain(|x| x != tid);
        self.config.wave_recent_ids.insert(0, tid.to_string());
        if self.config.wave_recent_ids.len() > 40 { self.config.wave_recent_ids.truncate(40); }
        self.mark_config_dirty();
    }

    pub fn collect_wave_seeds(&self, prov: TrackProvider) -> Vec<TrackItem> {
        fn push_s(seeds: &mut Vec<TrackItem>, prov: TrackProvider, tr: &TrackItem) {
            if tr.provider == prov && !seeds.iter().any(|x: &TrackItem| x.id == tr.id) {
                seeds.push(tr.clone());
            }
        }
        let mut seeds = Vec::new();
        if let Some(cur) = &self.current_track {
            push_s(&mut seeds, prov, cur);
        }
        match prov {
            TrackProvider::YouTubeMusic => {
                for t in &self.ytm_liked_tracks {
                    push_s(&mut seeds, prov, t);
                    if seeds.len() >= 20 { break; }
                }
            }
            TrackProvider::SoundCloud => {
                for t in &self.sc_cloud_liked_tracks {
                    push_s(&mut seeds, prov, t);
                    if seeds.len() >= 18 { break; }
                }
                for t in &self.config.sc_liked_tracks {
                    push_s(&mut seeds, prov, t);
                    if seeds.len() >= 24 { break; }
                }
            }
            _ => {}
        }
        for t in &self.history {
            push_s(&mut seeds, prov, t);
            if seeds.len() >= 28 { break; }
        }
        for t in &self.wave_history {
            push_s(&mut seeds, prov, t);
            if seeds.len() >= 32 { break; }
        }
        seeds
    }

    pub fn launch_wave_for_station(&mut self, station: String, label: String, ctx: &egui::Context) {
        if station.starts_with("ytm:") {
            self.wave_provider = TrackProvider::YouTubeMusic;
        } else if station.starts_with("sc:") {
            self.wave_provider = TrackProvider::SoundCloud;
        } else {
            self.wave_provider = TrackProvider::Yandex;
        }
        self.wave_station = station;
        self.wave_station_label = label;
        self.wave_batch_id = None;
        self.launch_or_shake_wave(ctx);
    }

    pub fn launch_or_shake_wave(&mut self, ctx: &egui::Context) {
        let mut st = self.wave_station.clone();
        if !st.starts_with("ytm:") && !st.starts_with("sc:") && self.config.token.trim().is_empty() {
            let fallback = if !self.config.ytm_cookie.trim().is_empty() {
                TrackProvider::YouTubeMusic
            } else {
                TrackProvider::SoundCloud
            };
            self.wave_provider = fallback;
            let (def_st, def_lbl) = fallback.default_wave_station();
            self.wave_station = def_st.to_string();
            self.wave_station_label = def_lbl.to_string();
            st = self.wave_station.clone();
        }

        self.playback_ctx = PlaybackContext::Wave;
        self.wave_seq = self.wave_seq.wrapping_add(1);
        let wseq = self.wave_seq;
        self.wave_loading = true;
        self.wave_loading_since = Some(Instant::now());
        self.set_status(format!("Настройка: {}...", self.wave_station_label), None);

        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        let seen: Vec<String> = self.wave_seen_ids.iter().cloned().collect();

        if st.starts_with("ytm:") {
            let ck = self.config.ytm_cookie.clone();
            let seeds = self.collect_wave_seeds(TrackProvider::YouTubeMusic);
            thread::spawn(move || {
                match fetch_ytm_radio_batch(&ck, &st, &seeds, &seen) {
                    Ok(tracks) => {
                        let _ = tx.send(ApiMsg::WaveBatchReady {
                            seq: wseq,
                            tracks,
                            batch_id: None,
                            replace_and_play: true,
                            step_next_immediately: false,
                        });
                    }
                    Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                }
                ctx_c.request_repaint();
            });
            return;
        }

        if st.starts_with("sc:") {
            let seeds = self.collect_wave_seeds(TrackProvider::SoundCloud);
            thread::spawn(move || {
                match fetch_sc_wave_batch(&st, &seeds, &seen) {
                    Ok(tracks) => {
                        let _ = tx.send(ApiMsg::WaveBatchReady {
                            seq: wseq,
                            tracks,
                            batch_id: None,
                            replace_and_play: true,
                            step_next_immediately: false,
                        });
                    }
                    Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                }
                ctx_c.request_repaint();
            });
            return;
        }

        let tok = self.config.token.clone();
        let prev_id = self
            .current_track
            .as_ref()
            .filter(|t| t.provider == TrackProvider::Yandex && is_valid_ym_track_id(&t.id))
            .map(|t| t.id.clone());
        let played = self.current_pos;
        let liked = self.liked_ids.clone();
        let bid = self.wave_batch_id.clone();
        let ws = self.config.wave_settings.clone();
        thread::spawn(move || {
            let apply_ws = if st == "user:onyourwave" { Some(&ws) } else { None };
            match fetch_wave_batch(&tok, &st, &liked, prev_id.as_deref(), played, &[], bid.as_deref(), apply_ws) {
                Ok((tracks, batch_id)) => {
                    let _ = tx.send(ApiMsg::WaveBatchReady { seq: wseq, tracks, batch_id, replace_and_play: true, step_next_immediately: false });
                }
                Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
            }
            ctx_c.request_repaint();
        });
    }

    pub fn dislike_current_wave_track(&mut self, ctx: &egui::Context) {
        let Some(cur) = self.current_track.clone() else { return };
        if cur.provider == TrackProvider::Yandex && !self.config.token.is_empty() {
            let tok = self.config.token.clone();
            let st = self.wave_station.clone();
            let tid = cur.id.clone();
            let played = self.current_pos;
            let bid = self.wave_batch_id.clone();
            thread::spawn(move || {
                send_wave_feedback(&tok, &st, "dislike", &tid, Some(played), bid.as_deref());
            });
            self.set_status("Учтено: будем реже предлагать похожее", Some(3));
        } else {
            self.set_status("Трек пропущен", Some(2));
        }
        self.step_next(false, false, ctx);
    }

    pub fn refill_wave_if_low(&mut self, step_immediately: bool, ctx: &egui::Context) {
        if self.wave_loading {
            let timed_out = self
                .wave_loading_since
                .map(|t| t.elapsed() > Duration::from_secs(15))
                .unwrap_or(true);
            if !timed_out {
                return;
            }
        }
        let st = self.wave_station.clone();
        let wseq = self.wave_seq;
        self.wave_loading = true;
        self.wave_loading_since = Some(Instant::now());
        if step_immediately { self.set_status("Подгрузка потока...", None); }

        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        let seen: Vec<String> = self.wave_seen_ids.iter().cloned().collect();

        if st.starts_with("ytm:") {
            let ck = self.config.ytm_cookie.clone();
            let seeds = self.collect_wave_seeds(TrackProvider::YouTubeMusic);
            thread::spawn(move || {
                match fetch_ytm_radio_batch(&ck, &st, &seeds, &seen) {
                    Ok(tracks) => {
                        let _ = tx.send(ApiMsg::WaveBatchReady {
                            seq: wseq,
                            tracks,
                            batch_id: None,
                            replace_and_play: false,
                            step_next_immediately: step_immediately,
                        });
                    }
                    Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                }
                ctx_c.request_repaint();
            });
            return;
        }

        if st.starts_with("sc:") {
            let seeds = self.collect_wave_seeds(TrackProvider::SoundCloud);
            thread::spawn(move || {
                match fetch_sc_wave_batch(&st, &seeds, &seen) {
                    Ok(tracks) => {
                        let _ = tx.send(ApiMsg::WaveBatchReady {
                            seq: wseq,
                            tracks,
                            batch_id: None,
                            replace_and_play: false,
                            step_next_immediately: step_immediately,
                        });
                    }
                    Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
                }
                ctx_c.request_repaint();
            });
            return;
        }

        let tok = self.config.token.clone();
        if tok.is_empty() {
            self.wave_loading = false;
            self.wave_loading_since = None;
            return;
        }
        let prev_id = self
            .current_track
            .as_ref()
            .filter(|t| t.provider == TrackProvider::Yandex && is_valid_ym_track_id(&t.id))
            .map(|t| t.id.clone());
        let played = self.current_pos;
        let mut tail_ids = Vec::new();
        if let Some(cur) = &self.current_track {
            if cur.provider == TrackProvider::Yandex && is_valid_ym_track_id(&cur.id) {
                tail_ids.push(cur.id.clone());
            }
        }
        for item in &self.wave_buffer {
            if item.provider == TrackProvider::Yandex && is_valid_ym_track_id(&item.id) {
                tail_ids.push(item.id.clone());
            }
        }
        let liked = self.liked_ids.clone();
        let bid = self.wave_batch_id.clone();
        thread::spawn(move || {
            match fetch_wave_batch(&tok, &st, &liked, prev_id.as_deref(), played, &tail_ids, bid.as_deref(), None) {
                Ok((tracks, batch_id)) => {
                    let _ = tx.send(ApiMsg::WaveBatchReady { seq: wseq, tracks, batch_id, replace_and_play: false, step_next_immediately: step_immediately });
                }
                Err(e) => { let _ = tx.send(ApiMsg::Error(e)); }
            }
            ctx_c.request_repaint();
        });
    }
    pub fn toggle_play_pause(&mut self, ctx: &egui::Context) {
        if let Some(cur) = self.current_track.clone() {
            if !self.track_audio_loaded {
                if let Some(sb) = self.active_stream_buf.take() {
                    sb.cancel();
                    self.play_seq.fetch_add(1, Ordering::SeqCst);
                    self.is_playing = false;
                    self.set_status("Загрузка отменена", Some(2));
                    self.sync_discord_presence();
                    return;
                }
                self.play_track_direct(cur, false, false, ctx);
                return;
            }
        } else {
            if self.active_tab == LeftTab::Wave {
                self.launch_or_shake_wave(ctx);
            } else if self.active_tab == LeftTab::LocalFiles && !self.local_tracks.is_empty() {
                let pool = self.local_tracks.clone();
                self.set_playback_source("Локальные файлы");
                self.start_track_from_pool(pool, 0, PlaybackContext::Local, ctx);
            } else if !self.visible_likes.is_empty() {
                let pool = self.visible_likes.clone();
                self.set_playback_source("Мне нравится");
                self.start_track_from_pool(pool, 0, PlaybackContext::Playlist, ctx);
            } else if !self.playlist_tracks.is_empty() {
                let pool = self.playlist_tracks.clone();
                let lbl = if self.collection_title.trim().is_empty() {
                    "Библиотека".to_string()
                } else {
                    format!("Плейлист · {}", truncate_ellipsis(&self.collection_title, 24))
                };
                self.set_playback_source(lbl);
                self.start_track_from_pool(pool, 0, PlaybackContext::Playlist, ctx);
            }

            return;
        }
        self.is_playing = !self.is_playing;
        let cmd = if self.is_playing { AudioCmd::Play } else { AudioCmd::Pause };
        let _ = self.audio_tx.send(cmd);
        self.sync_discord_presence();
    }

    pub fn step_next(&mut self, auto_finished: bool, use_crossfade: bool, ctx: &egui::Context) {
        self.track_slide_dir = 1.0;
        if !auto_finished && self.is_playing && self.current_pos > 1.0 {
            self.mascot_engine.on_track_skipped(&self.config.mascot);
        }
        if let Some(queued) = self.user_queue.pop_front() {
            self.play_track_direct(queued, true, use_crossfade, ctx);
            return;
        }
        if auto_finished && self.playback_ctx != PlaybackContext::Wave && self.config.repeat == RepeatMode::One {
            if let Some(cur) = self.current_track.clone() {
                self.play_track_direct(cur, false, use_crossfade, ctx);
                return;
            }
        }
        if self.playback_ctx == PlaybackContext::Wave {
            if let Some(next_wave) = self.wave_buffer.pop_front() {
                self.record_wave_track_id(&next_wave.id);
                self.play_track_direct(next_wave, true, use_crossfade, ctx);
                if self.wave_buffer.len() <= 2 { self.refill_wave_if_low(false, ctx); }
            } else {
                self.refill_wave_if_low(true, ctx);
            }
            return;
        }

        // Если пул пуст (например, после перезапуска с сохранённым треком или клика из истории) —
        // автоматически восстанавливаем контекст воспроизведения из любимых / локальных / Моей волны!
        if self.active_pool.is_empty() {
            if !self.visible_likes.is_empty() {
                let pool = self.visible_likes.clone();
                let cur_idx = self
                    .current_track
                    .as_ref()
                    .and_then(|c| pool.iter().position(|t| t.id == c.id));
                self.active_pool = pool;
                self.current_pool_idx = cur_idx;
                self.active_pool_is_ym_likes = self.likes_search_query.trim().is_empty()
                    && self.likes_filter != Some(TrackProvider::YouTubeMusic);
                self.rebuild_shuffle_order();
            } else if !self.local_tracks.is_empty() {
                let pool = self.local_tracks.clone();
                let cur_idx = self
                    .current_track
                    .as_ref()
                    .and_then(|c| pool.iter().position(|t| t.id == c.id));
                self.active_pool = pool;
                self.current_pool_idx = cur_idx;
                self.playback_ctx = PlaybackContext::Local;
                self.rebuild_shuffle_order();
            } else {
                self.playback_ctx = PlaybackContext::Wave;
                self.launch_or_shake_wave(ctx);
                return;
            }
        }

        let len = self.active_pool.len();
        if len == 0 { return; }

        if self.config.shuffle {
            if self.shuffle_order.len() != len { self.rebuild_shuffle_order(); }
            if self.shuffle_ptr + 1 < len {
                self.shuffle_ptr += 1;
            } else if !auto_finished || self.config.repeat == RepeatMode::All {
                self.rebuild_shuffle_order();
                self.shuffle_ptr = 0;
            } else {
                self.is_playing = false;
                self.sync_discord_presence();
                return;
            }
            if let Some(&next_idx) = self.shuffle_order.get(self.shuffle_ptr) {
                if let Some(tr) = self.active_pool.get(next_idx).cloned() {
                    self.current_pool_idx = Some(next_idx);
                    self.play_track_direct(tr, true, use_crossfade, ctx);
                }
            }
        } else {
            let cur = self.current_pool_idx.unwrap_or(0);
            if cur + 1 < len {
                let next_idx = cur + 1;
                if let Some(tr) = self.active_pool.get(next_idx).cloned() {
                    self.current_pool_idx = Some(next_idx);
                    self.play_track_direct(tr, true, use_crossfade, ctx);
                }
            } else if !auto_finished || self.config.repeat == RepeatMode::All {
                if let Some(tr) = self.active_pool.first().cloned() {
                    self.current_pool_idx = Some(0);
                    self.play_track_direct(tr, true, use_crossfade, ctx);
                }
            } else {
                self.is_playing = false;
                self.sync_discord_presence();
            }
        }
    }
    pub fn commit_seek(&mut self, target_sec: f32) {
        let dur = self.current_track.as_ref().map(|t| t.duration_sec.max(1.0)).unwrap_or(180.0);
        let max_seek = (dur - 0.8).max(0.0);
        let target = target_sec.clamp(0.0, max_seek);
        self.current_pos = target;
        self.seek_lock = Some((target, Instant::now()));
        if dur - target > 4.0 {
            self.crossfade_triggered_for = None;
        }
        self.audio_state.set_pos(target);
        self.audio_state.finished_seq.store(0, Ordering::SeqCst);
        let _ = self.audio_tx.send(AudioCmd::Seek(target));
        self.sync_discord_presence();
    }

    pub fn step_prev_or_restart(&mut self, ctx: &egui::Context) {
        self.track_slide_dir = -1.0;
        if self.current_pos > 3.5 {
            self.commit_seek(0.0);
            return;
        }
        if self.playback_ctx == PlaybackContext::Wave {
            if let Some(prev_hist) = self.history.pop_front() {
                if let Some(cur) = self.current_track.take() { self.wave_buffer.push_front(cur); }
                self.play_track_direct(prev_hist, false, false, ctx);
            } else {
                self.commit_seek(0.0);
            }
            return;
        }
        if self.active_pool.is_empty() && !self.visible_likes.is_empty() {
            let pool = self.visible_likes.clone();
            let cur_idx = self
                .current_track
                .as_ref()
                .and_then(|c| pool.iter().position(|t| t.id == c.id));
            self.active_pool = pool;
            self.current_pool_idx = cur_idx;
            self.rebuild_shuffle_order();
        }
        let len = self.active_pool.len();
        if len <= 1 {
            if let Some(prev_hist) = self.history.pop_front() {
                self.play_track_direct(prev_hist, false, false, ctx);
            } else {
                self.commit_seek(0.0);
            }
            return;
        }
        if self.config.shuffle && self.shuffle_order.len() == len {
            self.shuffle_ptr = if self.shuffle_ptr > 0 { self.shuffle_ptr - 1 } else { len - 1 };
            if let Some(&idx) = self.shuffle_order.get(self.shuffle_ptr) {
                if let Some(tr) = self.active_pool.get(idx).cloned() {
                    self.current_pool_idx = Some(idx);
                    self.play_track_direct(tr, false, false, ctx);
                }
            }
        } else {
            let cur = self.current_pool_idx.unwrap_or(0);
            let prev_idx = if cur == 0 { len - 1 } else { cur - 1 };
            if let Some(tr) = self.active_pool.get(prev_idx).cloned() {
                self.current_pool_idx = Some(prev_idx);
                self.play_track_direct(tr, false, false, ctx);
            }
        }
    }

    pub fn toggle_current_like(&mut self) {
        let Some(tr) = self.current_track.clone() else { return };
        let new_state = !tr.liked;
        self.set_track_liked_state(tr, new_state);
    }

    pub fn unlike_track(&mut self, tr: TrackItem) {
        self.set_track_liked_state(tr, false);
    }

    pub fn set_track_liked_state(&mut self, tr: TrackItem, new_state: bool) {
        if tr.local_path.is_some() { return; }
        let tid = tr.id.clone();

        match tr.provider {
            TrackProvider::Yandex => {
                if new_state {
                    if !self.liked_ids.contains(&tid) { self.liked_ids.insert(0, tid.clone()); }
                    if !self.liked_tracks.iter().any(|x| x.id == tid) {
                        let mut added = tr.clone();
                        added.liked = true;
                        self.liked_tracks.insert(0, added);
                    }
                    self.set_status("Добавлено в «Мне нравится»", Some(2));
                } else {
                    self.liked_ids.retain(|x| x != &tid);
                    self.liked_tracks.retain(|x| x.id != tid);
                    self.set_status("Убрано из «Мне нравится»", Some(2));
                }
                if let Some(uid) = self.ym_uid {
                    let tok = self.config.token.clone();
                    let tid_c = tid.clone();
                    thread::spawn(move || { set_track_like_remote(&tok, uid, &tid_c, new_state); });
                }
            }
            TrackProvider::YouTubeMusic => {
                if new_state && self.config.ytm_cookie.trim().is_empty() {
                    self.set_status("Войдите в YouTube Music во вкладке Аккаунты", Some(4));
                    return;
                }
                if new_state {
                    if !self.ytm_liked_tracks.iter().any(|x| x.id == tid) {
                        let mut added = tr.clone();
                        added.liked = true;
                        self.ytm_liked_tracks.insert(0, added);
                    }
                    self.set_status("Добавлено в «Мне нравится» (YouTube Music)", Some(2));
                } else {
                    self.ytm_liked_tracks.retain(|x| x.id != tid);
                    self.set_status("Убрано из «Мне нравится» (YouTube Music)", Some(2));
                }
                if !self.config.ytm_cookie.trim().is_empty() {
                    let ck = self.config.ytm_cookie.clone();
                    let tid_c = tid.clone();
                    thread::spawn(move || { set_ytm_like_remote(&ck, &tid_c, new_state); });
                }
            }
            TrackProvider::SoundCloud => {
                if new_state {
                    if !self.config.sc_liked_tracks.iter().any(|x| x.id == tid) {
                        let mut added = tr.clone();
                        added.liked = true;
                        self.config.sc_liked_tracks.insert(0, added);
                    }
                    if self.sc_connected && !self.sc_cloud_liked_tracks.iter().any(|x| x.id == tid) {
                        let mut added = tr.clone();
                        added.liked = true;
                        self.sc_cloud_liked_tracks.insert(0, added);
                    }
                    self.set_status("Добавлено в «Мне нравится» (SoundCloud)", Some(2));
                } else {
                    self.config.sc_liked_tracks.retain(|x| x.id != tid);
                    self.sc_cloud_liked_tracks.retain(|x| x.id != tid);
                    self.set_status("Убрано из «Мне нравится» (SoundCloud)", Some(2));
                }
                if let Some(suid) = self.sc_uid {
                    let tok = self.config.sc_oauth_token.clone();
                    let tid_c = tid.clone();
                    thread::spawn(move || { set_sc_like_remote(&tok, suid, &tid_c, new_state); });
                }
                self.mark_config_dirty();
            }
            _ => return,
        }

        if let Some(cur_mut) = &mut self.current_track {
            if cur_mut.id == tid {
                cur_mut.liked = new_state;
                if new_state {
                    self.mascot_engine.on_track_liked(&self.config.mascot);
                }
            }
        }
        for list in [
            &mut self.liked_tracks,
            &mut self.ytm_liked_tracks,
            &mut self.sc_cloud_liked_tracks,
            &mut self.playlist_tracks,
            &mut self.active_pool,
            &mut self.search_tracks,
            &mut self.last_search_tracks,
        ] {
            for item in list.iter_mut() { if item.id == tid { item.liked = new_state; } }
        }
        for q in [&mut self.user_queue, &mut self.wave_buffer, &mut self.history, &mut self.wave_history] {
            for item in q.iter_mut() { if item.id == tid { item.liked = new_state; } }
        }
        for mx in &mut self.custom_playlists {
            for item in &mut mx.tracks {
                if item.id == tid { item.liked = new_state; }
            }
        }
        if let Some(cur_arc) = self.viewing_artist.as_ref() {
            if cur_arc.popular_tracks.iter().any(|t| t.id == tid) {
                let mut cloned = (**cur_arc).clone();
                for item in &mut cloned.popular_tracks {
                    if item.id == tid { item.liked = new_state; }
                }
                self.viewing_artist = Some(Arc::new(cloned));
            }
        }
        self.rebuild_visible_likes();
    }


    pub fn wake_from_sleep(&mut self, ctx: &egui::Context) {
        dismiss_sleep_toast();
        self.is_sleep_mode = false;
        set_process_eco_qos(false);
        if !self.config.custom_covers.is_empty() {
            self.preload_custom_covers(ctx);
        }
        let (wx, wy) = force_wake_window_win32();
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(wx as f32, wy as f32)));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    pub fn toggle_sleep_mode(&mut self, ctx: &egui::Context) {
        capture_own_hwnd();
        if self.is_sleep_mode {
            self.wake_from_sleep(ctx);
        } else {
            self.is_sleep_mode = true;
            self.avatar_lightbox_open = false;
            self.save_session_snapshot();
            self.flush_pending_saves(true);
            // Максимальная очистка RAM и VRAM при уходе в режим сна
            self.bh_fbo_tex = None;
            self.bh_fbo_size = [0, 0];
            self.bh_noise_tex = None;
            self.preloaded_audio = None;
            self.chameleon_cache.clear();
            self.chameleon_cache.shrink_to_fit();
            ctx.forget_all_images();
            clear_image_lru();
            clear_trunc_cache();
            force_hide_window_win32();
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            set_process_eco_qos(true);
            thread::spawn(|| {
                thread::sleep(Duration::from_millis(180));
                force_hide_window_win32();
                deep_trim_memory();
                thread::sleep(Duration::from_millis(500));
                deep_trim_memory();
            });
        }
    }



    pub fn start_device_auth(&mut self, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.auth_rx = Some(rx);
        self.auth_status = "Запрос кода авторизации...".into();
        self.device_code_text = None;
        spawn_device_auth(tx, ctx);
    }
    pub fn handle_local_shortcuts(&mut self, ctx: &egui::Context) {
        // Глобальная Dev-консоль диагностики: Ctrl+Shift+D или F12 (работает на любом экране!)
        if !self.is_sleep_mode && self.rebinding_action.is_none() {
            let toggle_dev = ctx.input(|i| {
                i.key_pressed(egui::Key::F12)
                    || (i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::D))
            });
            if toggle_dev {
                self.dev_console_open = !self.dev_console_open;
                ctx.request_repaint();
                return;
            }
            if self.dev_console_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.dev_console_open = false;
                ctx.request_repaint();
                return;
            }
        }
        if self.screen != AppScreen::MainPlayer
            || self.is_sleep_mode
            || self.dev_console_open
            || self.mascot_editor.open
            || self.rebinding_action.is_some()
            || self.pending_mix_track.is_some()
            || self.pending_delete_playlist.is_some()
            || self.renaming_playlist.is_some()
            || self.adding_track_to_playlist.is_some()
            || self.avatar_lightbox_open
            || self.keybinds_modal_open
            || self.yt_link_modal_open
            || self.anticensor_share_modal_open
            || self.ny_greeting_open
            || self.ai_chat_open
        {
            return;
        }
        let ctrl_k = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::K));
        if ctrl_k {
            if self.cmd_palette_open {
                self.cmd_palette_open = false;
            } else {
                self.open_command_palette();
            }
            return;
        }
        if self.cmd_palette_open {
            return;
        }
        let ctrl_f = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::F));
        if ctrl_f {
            self.show_lyrics = false;
            if self.active_tab != LeftTab::Likes && self.active_tab != LeftTab::Playlists {
                self.active_tab = LeftTab::Search;
            }
            self.focus_search_next = true;
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let (space, left, right, up, down, mute, lyrics) = ctx.input(|i| {
            let plain = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.shift;
            (
                plain && i.key_pressed(egui::Key::Space),
                plain && i.key_pressed(egui::Key::ArrowLeft),
                plain && i.key_pressed(egui::Key::ArrowRight),
                plain && i.key_pressed(egui::Key::ArrowUp),
                plain && i.key_pressed(egui::Key::ArrowDown),
                plain && i.key_pressed(egui::Key::M),
                plain && i.key_pressed(egui::Key::L),
            )
        });
        if space {
            self.toggle_play_pause(ctx);
        } else if left && self.current_track.is_some() {
            self.commit_seek((self.current_pos - 5.0).max(0.0));
        } else if right && self.current_track.is_some() {
            self.commit_seek(self.current_pos + 5.0);
        } else if up {
            self.adjust_volume_step(0.05);
        } else if down {
            self.adjust_volume_step(-0.05);
        } else if mute {
            if self.config.volume > 0.01 {
                self.pre_mute_volume = self.config.volume;
                self.config.volume = 0.0;
            } else {
                self.config.volume = self.pre_mute_volume.clamp(0.1, 1.0);
            }
            let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
            self.mark_config_dirty();
        } else if lyrics && self.current_track.is_some() {
            self.show_lyrics = !self.show_lyrics;
            if self.show_lyrics {
                self.request_lyrics_for_current(ctx);
            }
        }
    }

    pub fn handle_window_resize(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) { return; }
        let rect = ctx.screen_rect();
        let border = 6.0;
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let (l, r, t, b) = (pos.x <= rect.left() + border, pos.x >= rect.right() - border, pos.y <= rect.top() + border, pos.y >= rect.bottom() - border);
        use egui::{CursorIcon, ResizeDirection};
        let dir = match (l, r, t, b) {
            (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
            (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
            (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
            (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
            (true, _, _, _) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
            (_, true, _, _) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
            (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
            (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
            _ => None,
        };
        if let Some((resize_dir, cursor)) = dir {
            ctx.set_cursor_icon(cursor);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(resize_dir));
            }
        }
    }

    pub fn current_nav_snapshot(&self) -> NavSnapshot {
        let collection_key = if self.viewing_collection {
            if let Some(aid) = &self.collection_album_id {
                format!("al:{}", aid)
            } else if let Some(mid) = &self.collection_mix_id {
                format!("mx:{}", mid)
            } else if let Some(src) = &self.collection_source {
                format!("pl:{}", Self::playlist_cover_key(src))
            } else {
                format!("col:{}", self.collection_title)
            }
        } else {
            String::new()
        };
        let viewing_artist_key = self
            .viewing_artist
            .as_ref()
            .map(|p| (p.provider, p.id.clone(), p.name.clone()));
        NavSnapshot {
            active_tab: self.active_tab,
            library_section: self.library_section,
            viewing_collection: self.viewing_collection,
            collection_key,
            viewing_artist_key,
            viewing_artist_releases: self.viewing_artist_releases,
            viewing_artist_tracks: self.viewing_artist_tracks,
            viewing_sublist: self.viewing_sublist,
            queue_subtab_history: self.queue_subtab_history,
        }
    }

    fn build_nav_entry(&self, sig: NavSnapshot) -> NavEntry {
        let collection = if sig.viewing_collection {
            Some(NavCollectionCache {
                title: self.collection_title.clone(),
                subtitle: self.collection_subtitle.clone(),
                cover: self.collection_cover.clone(),
                mix_id: self.collection_mix_id.clone(),
                album_id: self.collection_album_id.clone(),
                source: self.collection_source.clone(),
                return_to_search: self.return_to_search_from_collection,
                tracks: self.playlist_tracks.clone(),
            })
        } else {
            None
        };
        NavEntry {
            sig,
            collection,
            artist_profile: self.viewing_artist.clone(),
            return_to_library_from_artist: self.return_to_library_from_artist,
        }
    }

    fn nav_matches_current(&self, sig: &NavSnapshot) -> bool {
        if sig.active_tab != self.active_tab
            || sig.library_section != self.library_section
            || sig.viewing_collection != self.viewing_collection
            || sig.viewing_artist_releases != self.viewing_artist_releases
            || sig.viewing_artist_tracks != self.viewing_artist_tracks
            || sig.viewing_sublist != self.viewing_sublist
            || sig.queue_subtab_history != self.queue_subtab_history
        {
            return false;
        }
        let art_ok = match (&sig.viewing_artist_key, &self.viewing_artist) {
            (None, None) => true,
            (Some((p, id, nm)), Some(cur_a)) => {
                *p == cur_a.provider && id.as_str() == cur_a.id.as_str() && nm.as_str() == cur_a.name.as_str()
            }
            _ => false,
        };
        if !art_ok {
            return false;
        }
        if !self.viewing_collection {
            return sig.collection_key.is_empty();
        }
        if let Some(aid) = &self.collection_album_id {
            sig.collection_key.strip_prefix("al:") == Some(aid.as_str())
        } else if let Some(mid) = &self.collection_mix_id {
            sig.collection_key.strip_prefix("mx:") == Some(mid.as_str())
        } else if let Some(src) = &self.collection_source {
            sig.collection_key == format!("pl:{}", Self::playlist_cover_key(src))
        } else {
            sig.collection_key.strip_prefix("col:") == Some(self.collection_title.as_str())
        }
    }

    pub fn sync_nav_history(&mut self) {
        if self.screen != AppScreen::MainPlayer {
            return;
        }
        if self.nav_applying {
            self.nav_applying = false;
            return;
        }
        // Zero-alloc быстрая проверка на каждом кадре: если экран не сменился, не аллоцируем ни одной строки!
        if self.nav_history.get(self.nav_index).map(|cur| self.nav_matches_current(&cur.sig)).unwrap_or(false) {
            if let Some(cur) = self.nav_history.get_mut(self.nav_index) {
                if self.viewing_collection {
                    if let Some(cc) = &mut cur.collection {
                        if cc.tracks.len() != self.playlist_tracks.len() && !self.playlist_tracks.is_empty() {
                            cc.tracks = self.playlist_tracks.clone();
                        }
                        if cc.cover != self.collection_cover {
                            cc.cover = self.collection_cover.clone();
                        }
                    }
                }
                if cur.artist_profile.is_none() && self.viewing_artist.is_some() {
                    cur.artist_profile = self.viewing_artist.clone();
                }
            }
            return;
        }
        let sig = self.current_nav_snapshot();
        if self.nav_history.is_empty() {
            self.nav_history.push(self.build_nav_entry(sig));
            self.nav_index = 0;
            return;
        }
        self.nav_history.truncate(self.nav_index + 1);
        self.nav_history.push(self.build_nav_entry(sig));
        if self.nav_history.len() > 18 {
            let drop_n = self.nav_history.len() - 18;
            self.nav_history.drain(0..drop_n);
        }
        // Освобождаем тяжелые списки треков в старых элементах истории навигации для экономии RAM
        let keep_from = self.nav_history.len().saturating_sub(6);
        for old_e in self.nav_history.iter_mut().take(keep_from) {
            if let Some(cc) = &mut old_e.collection {
                if !cc.tracks.is_empty() {
                    cc.tracks.clear();
                    cc.tracks.shrink_to_fit();
                }
            }
        }
        self.nav_index = self.nav_history.len() - 1;
        self.view_enter_at = Instant::now();
    }

    pub fn can_navigate_back(&self) -> bool {
        self.nav_index > 0
            || self.dev_console_open
            || self.mascot_editor.open
            || self.cmd_palette_open
            || self.wave_compact_drawer_open
            || self.yt_link_modal_open
            || self.anticensor_share_modal_open
            || self.ny_greeting_open
            || self.ai_chat_open
            || self.keybinds_modal_open
            || self.avatar_lightbox_open
            || self.show_lyrics
            || self.player_more_open
            || self.pending_mix_track.is_some()
            || self.pending_delete_playlist.is_some()
            || self.renaming_playlist.is_some()
            || self.adding_track_to_playlist.is_some()
    }

    pub fn can_navigate_forward(&self) -> bool {
        self.nav_index + 1 < self.nav_history.len()
    }

    fn apply_nav_entry(&mut self, idx: usize, ctx: &egui::Context) {
        let Some(entry) = self.nav_history.get(idx).cloned() else { return };
        self.nav_applying = true;
        self.mascot_edit_mode = false;
        self.player_more_open = false;
        self.player_more_pinned = false;
        self.card_menu_popup = None;
        self.artist_picker_popup = None;
        self.active_tab = entry.sig.active_tab;
        if matches!(self.active_tab, LeftTab::Likes | LeftTab::Wave) {
            self.last_stage_tab = self.active_tab;
        }
        self.library_section = entry.sig.library_section;
        self.viewing_collection = entry.sig.viewing_collection;
        self.viewing_artist_releases = entry.sig.viewing_artist_releases;
        self.viewing_artist_tracks = entry.sig.viewing_artist_tracks;
        self.viewing_sublist = entry.sig.viewing_sublist;
        self.queue_subtab_history = entry.sig.queue_subtab_history;
        self.return_to_library_from_artist = entry.return_to_library_from_artist;
        self.artist_loading = false;

        if let Some(cc) = entry.collection {
            self.collection_title = cc.title;
            self.collection_subtitle = cc.subtitle;
            self.collection_cover = cc.cover;
            self.collection_mix_id = cc.mix_id;
            self.collection_album_id = cc.album_id;
            self.collection_source = cc.source;
            self.return_to_search_from_collection = cc.return_to_search;
            self.playlist_tracks = cc.tracks;
        } else if !self.viewing_collection {
            self.collection_album_id = None;
            self.collection_source = None;
            self.collection_mix_id = None;
        }

        if let Some(prof) = entry.artist_profile {
            self.search_header = format!("Популярные треки: {}", prof.name);
            self.search_tracks = prof.popular_tracks.clone();
            self.viewing_artist = Some(prof);
        } else {
            self.viewing_artist = None;
            if self.active_tab == LeftTab::Search && !self.viewing_sublist && !self.last_search_tracks.is_empty() {
                self.search_tracks = self.last_search_tracks.clone();
                self.search_header = self.last_search_header.clone();
            }
        }

        self.view_enter_at = Instant::now();
        self.last_mem_gc_at = Instant::now() - Duration::from_secs(10);
        ctx.request_repaint();
    }

    pub fn navigate_back(&mut self, ctx: &egui::Context) {
        if self.screen != AppScreen::MainPlayer {
            return;
        }
        if self.dev_console_open {
            self.dev_console_open = false;
            ctx.request_repaint();
            return;
        }
        if self.mascot_editor.open {
            self.mascot_editor.close();
            ctx.request_repaint();
            return;
        }
        if self.cmd_palette_open {
            self.cmd_palette_open = false;
            ctx.request_repaint();
            return;
        }
        if self.wave_compact_drawer_open {
            self.wave_compact_drawer_open = false;
            ctx.request_repaint();
            return;
        }
        if self.ny_greeting_open {
            self.dismiss_ny_greeting(false, ctx);
            ctx.request_repaint();
            return;
        }
        if self.anticensor_share_modal_open {
            self.dismiss_anticensor_share_modal(false);
            ctx.request_repaint();
            return;
        }
        if self.yt_link_modal_open {
            self.yt_link_modal_open = false;
            ctx.request_repaint();
            return;
        }
        if self.ai_chat_open {
            self.ai_chat_open = false;
            ctx.request_repaint();
            return;
        }
        if self.keybinds_modal_open {
            self.keybinds_modal_open = false;
            self.rebinding_action = None;
            ctx.request_repaint();
            return;
        }
        if self.avatar_lightbox_open {
            self.avatar_lightbox_open = false;
            ctx.request_repaint();
            return;
        }
        if self.player_more_open {
            self.player_more_open = false;
            self.player_more_pinned = false;
            ctx.request_repaint();
            return;
        }
        if self.pending_mix_track.is_some() {
            self.pending_mix_track = None;
            ctx.request_repaint();
            return;
        }
        if self.pending_delete_playlist.is_some() {
            self.pending_delete_playlist = None;
            ctx.request_repaint();
            return;
        }
        if self.renaming_playlist.is_some() {
            self.renaming_playlist = None;
            ctx.request_repaint();
            return;
        }
        if self.adding_track_to_playlist.is_some() {
            self.adding_track_to_playlist = None;
            ctx.request_repaint();
            return;
        }
        if self.show_lyrics {
            self.show_lyrics = false;
            ctx.request_repaint();
            return;
        }
        if self.nav_index > 0 {
            self.nav_index -= 1;
            self.apply_nav_entry(self.nav_index, ctx);
        }
    }

    pub fn navigate_forward(&mut self, ctx: &egui::Context) {
        if self.screen != AppScreen::MainPlayer {
            return;
        }
        if self.nav_index + 1 < self.nav_history.len() {
            self.nav_index += 1;
            self.apply_nav_entry(self.nav_index, ctx);
        }
    }

    pub fn render_custom_titlebar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("ostinato_titlebar")
            .exact_height(32.0)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(c_bg_bar()).inner_margin(egui::Margin::symmetric(12.0, 4.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let mut do_nav_back = false;
                    let mut do_nav_fwd = false;
                    let can_back = self.can_navigate_back();
                    let can_fwd = self.can_navigate_forward();

                    if self.screen == AppScreen::MainPlayer {
                        let draw_nav_arrow = |ui: &mut egui::Ui, is_back: bool, enabled: bool, tip: &str| -> bool {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
                            if enabled && resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            show_nl_tooltip(&resp, tip);
                            let (h, pr, _) = animate_btn_feel(ctx, &resp, enabled);
                            let dr = r.shrink(pr * 0.8);
                            if h > 0.02 {
                                ui.painter().rect_filled(dr, Rounding::same(6.0), Color32::from_white_alpha((h * 18.0) as u8));
                            }
                            let col = if enabled {
                                lerp_color(c_text_muted(), Color32::WHITE, h)
                            } else {
                                c_text_dark().gamma_multiply(0.55)
                            };
                            let c = dr.center();
                            let dx = if is_back { -h * 1.0 } else { h * 1.0 };
                            let st = Stroke::new(1.4_f32, col);
                            if is_back {
                                ui.painter().line_segment([egui::pos2(c.x + 2.2 + dx, c.y - 4.0), egui::pos2(c.x - 2.2 + dx, c.y)], st);
                                ui.painter().line_segment([egui::pos2(c.x - 2.2 + dx, c.y), egui::pos2(c.x + 2.2 + dx, c.y + 4.0)], st);
                            } else {
                                ui.painter().line_segment([egui::pos2(c.x - 2.2 + dx, c.y - 4.0), egui::pos2(c.x + 2.2 + dx, c.y)], st);
                                ui.painter().line_segment([egui::pos2(c.x + 2.2 + dx, c.y), egui::pos2(c.x - 2.2 + dx, c.y + 4.0)], st);
                            }
                            enabled && resp.clicked()
                        };
                        ui.spacing_mut().item_spacing.x = 2.0;
                        do_nav_back = draw_nav_arrow(ui, true, can_back, "Назад · Alt+←");
                        do_nav_fwd = draw_nav_arrow(ui, false, can_fwd, "Вперёд · Alt+→");
                        ui.add_space(6.0);
                    }

                    let drag_w = (ui.available_width() - 115.0).max(50.0);
                    let (drag_rect, drag_resp) = ui.allocate_exact_size(Vec2::new(drag_w, 24.0), Sense::click_and_drag());
                    if drag_resp.double_clicked() {
                        let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
                    } else if drag_resp.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    let mode_tag = self.display_playback_source();
                    let suffix = if self.sync_status.is_empty() {
                        mode_tag.to_string()
                    } else {
                        truncate_ellipsis(&self.sync_status, 64)
                    };
                    let brand_pos = egui::pos2(drag_rect.left() + 2.0, drag_rect.center().y);
                    ui.painter().text(brand_pos, egui::Align2::LEFT_CENTER, "Ostinato", font_bold(12.2), c_text_pri());
                    let dot_c = egui::pos2(drag_rect.left() + 63.0, drag_rect.center().y + 0.5);
                    let pal_tb = active_palette();
                    let dot_col = if !self.sync_status.is_empty() {
                        c_neon()
                    } else if self.is_playing {
                        let pulse = ((ctx.input(|i| i.time) as f32 * 2.4).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                        ui.painter().circle_filled(dot_c, 4.5 + pulse * 1.5, ThemePalette::ca(pal_tb.accent_neon, (22.0 + pulse * 36.0) as u8));
                        ThemePalette::ca(pal_tb.accent_neon, (185.0 + pulse * 65.0) as u8)
                    } else {
                        c_text_dark()
                    };
                    ui.painter().circle_filled(dot_c, 2.5, dot_col);
                    ui.painter().text(
                        egui::pos2(dot_c.x + 9.0, drag_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        suffix,
                        FontId::proportional(11.2),
                        c_text_gray(),
                    );
                    if do_nav_back {
                        self.navigate_back(ctx);
                    } else if do_nav_fwd {
                        self.navigate_forward(ctx);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if win_bar_btn(ui, 2).clicked() {
                            self.graceful_shutdown(ctx);
                        }
                        if win_bar_btn(ui, 1).clicked() {
                            let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
                        }
                        if win_bar_btn(ui, 0).clicked() {
                            capture_own_hwnd();
                            minimize_window_win32();
                        }
                        ui.add_space(6.0);
                        let (kr, kresp) = ui.allocate_exact_size(Vec2::new(56.0, 20.0), Sense::click());
                        if kresp.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        show_nl_tooltip(&kresp, "Быстрые команды · Ctrl+K");
                        let (kh, kp, _) = animate_btn_feel(ctx, &kresp, true);
                        let kdr = kr.shrink(kp * 0.9);
                        ui.painter().rect_filled(
                            kdr,
                            Rounding::same(6.0),
                            lerp_color(c_bg_panel(), c_bg_hover(), 0.35 + kh * 0.65),
                        );
                        ui.painter().text(
                            kdr.center(),
                            egui::Align2::CENTER_CENTER,
                            "Ctrl+K",
                            FontId::proportional(10.0),
                            lerp_color(c_text_gray(), Color32::WHITE, kh),
                        );
                        if kresp.clicked() {
                            self.open_command_palette();
                        }
                        if let Some(upd) = self.update_available.clone() {
                            ui.add_space(6.0);
                            let lbl = if self.update_installing {
                                "Обновление...".to_string()
                            } else {
                                format!("Обновить до {}", upd.version)
                            };
                            let w = (lbl.chars().count() as f32 * 6.5 + 18.0).max(96.0);
                            let (ur, uresp) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::click());
                            if uresp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let (uh, up, _) = animate_btn_feel(ctx, &uresp, !self.update_installing);
                            let dr = ur.shrink(up * 1.0);
                            let bg = lerp_color(
                                ThemePalette::ca(active_palette().accent_neon, 48),
                                ThemePalette::ca(active_palette().accent_neon, 85),
                                uh,
                            );
                            ui.painter().rect(
                                dr,
                                Rounding::same(10.0),
                                bg,
                                Stroke::new(1.0_f32, ThemePalette::ca(active_palette().accent_neon, 155)),
                            );
                            ui.painter().text(
                                dr.center(),
                                egui::Align2::CENTER_CENTER,
                                lbl,
                                FontId::proportional(10.6),
                                Color32::WHITE,
                            );
                            if !upd.notes.is_empty() {
                                show_nl_tooltip(&uresp, &truncate_ellipsis(&upd.notes, 90));
                            }
                            if uresp.clicked() && !self.update_installing {
                                self.install_available_update(ctx.clone());
                            }
                        }
                    });
                });
            });
    }
    /// Открывает нативный диалог выбора файла/папки в ОТДЕЛЬНОМ чистом потоке ОС,
    /// чтобы не блокировать цикл событий winit/eframe и OpenGL-окна (убирает белый экран,
    /// двоящиеся колонки и зависание «Выполняется...» в Проводнике Windows 11).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_file_dialog(
        &mut self,
        ctx: &egui::Context,
        kind: FileDialogKind,
        title: &'static str,
        filter_name: Option<&'static str>,
        filter_exts: &'static [&'static str],
        mode: u8, // 0 = pick_file, 1 = pick_folder, 2 = save_file
        default_file_name: Option<String>,
    ) {
        if self.file_dialog_rx.is_some() {
            self.set_status("Окно выбора файла уже открыто", Some(2));
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.file_dialog_rx = Some(rx);
        let ctx_c = ctx.clone();
        thread::spawn(move || {
            let mut dlg = rfd::FileDialog::new().set_title(title);
            if let Some(fname) = filter_name {
                if !filter_exts.is_empty() {
                    dlg = dlg.add_filter(fname, filter_exts);
                }
            }
            if let Some(def_n) = default_file_name {
                if !def_n.is_empty() {
                    dlg = dlg.set_file_name(&def_n);
                }
            }
            let picked = match mode {
                1 => dlg.pick_folder(),
                2 => dlg.save_file(),
                _ => dlg.pick_file(),
            };
            let _ = tx.send((kind, picked));
            ctx_c.request_repaint();
        });
    }

    /// Мгновенно применяет настройки глобального прокси ко всему приложению без перезапуска
    pub fn apply_proxy_settings(&mut self, ctx: &egui::Context) {
        if self.config.proxy.mode == 1 {
            self.proxy_sys_cached = crate::net_proxy::detect_windows_system_proxy();
        } else if self.config.proxy.enabled && !crate::net_proxy::is_valid_proxy_url(&self.config.proxy.url) {
            self.mark_config_dirty();
            return;
        }
        let changed = crate::net_proxy::sync_global_proxy(&self.config.proxy);
        self.mark_config_dirty();
        if changed {
            ctx.forget_all_images();
            ctx.request_repaint();
        }
    }

    pub fn trigger_proxy_test(&mut self, ctx: &egui::Context) {
        if self.proxy_test_rx.is_some() {
            return;
        }
        self.apply_proxy_settings(ctx);
        let cfg_clone = self.config.proxy.clone();
        let (tx, rx) = mpsc::channel();
        self.proxy_test_rx = Some(rx);
        self.proxy_test_status = "Проверка подключения...".into();
        let ctx_c = ctx.clone();
        thread::spawn(move || {
            let res = crate::net_proxy::test_proxy_connection(&cfg_clone);
            let _ = tx.send(res);
            ctx_c.request_repaint();
        });
    }

    pub fn poll_proxy_test(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.proxy_test_rx {
            match rx.try_recv() {
                Ok(Ok(msg)) => {
                    self.proxy_test_rx = None;
                    self.proxy_test_status = msg.clone();
                    self.set_status(msg, Some(4));
                }
                Ok(Err(e)) => {
                    self.proxy_test_rx = None;
                    self.proxy_test_status = format!("✕ {}", e);
                    self.set_status(e, Some(5));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.proxy_test_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80));
                }
            }
        }
    }

    pub fn poll_file_dialog_result(&mut self, ctx: &egui::Context) {
        let res = match &self.file_dialog_rx {
            Some(rx) => match rx.try_recv() {
                Ok(v) => {
                    self.file_dialog_rx = None;
                    Some(v)
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.file_dialog_rx = None;
                    None
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80));
                    None
                }
            },
            None => None,
        };

        let Some((kind, picked_opt)) = res else {
            return;
        };
        let Some(path) = picked_opt else {
            return;
        };

        match kind {
            FileDialogKind::OobeLocalFolder => {
                self.config.local_folder = Some(path);
                self.config.save();
                self.refresh_local_folder(ctx.clone());
                self.active_tab = LeftTab::LocalFiles;
                self.finish_oobe_to_player(ctx);
            }
            FileDialogKind::LocalMusicFolder => {
                self.config.local_folder = Some(path);
                self.config.save();
                self.refresh_local_folder(ctx.clone());
            }
            FileDialogKind::ExportMp3Folder => {
                self.config.local_folder = Some(path);
                self.config.save();
                self.export_current_mp3(ctx);
            }
            FileDialogKind::CustomCover {
                cover_key,
                ym_upload_kind,
            } => {
                self.start_custom_cover_import(cover_key, ym_upload_kind, path, ctx);
            }
            FileDialogKind::ImportSkinZip => match import_skin_zip(&path) {
                Ok(sk_name) => {
                    self.available_skins = list_available_skins();
                    self.mascot_engine.refresh_packs();
                    self.apply_selected_theme(&sk_name, ctx);
                    let sk_dir = active_skin_folder(&sk_name);
                    if let Some(b) = crate::mascot::read_skin_mascot_binding(&sk_dir) {
                        self.set_status(
                            format!("Установлен {} · маскот «{}»", sk_name, b.pack_name),
                            Some(4),
                        );
                    } else {
                        self.set_status(format!("Установлен {}", sk_name), Some(4));
                    }
                }
                Err(e) => self.set_status(e, Some(5)),
            },
            FileDialogKind::ExportSkinZip {
                skin_dir,
                pal,
                has_bound_mascot,
            } => match export_skin_zip(&skin_dir, &pal, &path) {
                Ok(_) => {
                    if has_bound_mascot {
                        self.set_status("Скин экспортирован вместе с маскотом", Some(4));
                    } else {
                        self.set_status("Скин экспортирован", Some(4));
                    }
                }
                Err(e) => self.set_status(format!("Ошибка экспорта: {}", e), Some(5)),
            },
            FileDialogKind::SkinBgImage => {
                let dir = self.ensure_editable_skin_dir();
                for old in [
                    "bg.gif",
                    "bg.png",
                    "bg.jpg",
                    "bg.jpeg",
                    "bg.webp",
                    "background.gif",
                    "background.png",
                    "background.jpg",
                ] {
                    let _ = std::fs::remove_file(dir.join(old));
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("png")
                    .to_ascii_lowercase();
                let _ = std::fs::copy(&path, dir.join(format!("bg.{}", ext)));
                self.reload_current_skin_assets(ctx);
            }
            FileDialogKind::SkinStickerMain => {
                let dir = self.ensure_editable_skin_dir();
                for old in [
                    "mascot.gif",
                    "mascot.png",
                    "mascot.webp",
                    "mascot.jpg",
                    "character.gif",
                    "character.png",
                    "anime.gif",
                    "anime.png",
                ] {
                    let _ = std::fs::remove_file(dir.join(old));
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("png")
                    .to_ascii_lowercase();
                let _ = std::fs::copy(&path, dir.join(format!("mascot.{}", ext)));
                self.reload_current_skin_assets(ctx);
            }
            FileDialogKind::SkinStickerIdle => {
                let dir = self.ensure_editable_skin_dir();
                for old in [
                    "mascot_idle.gif",
                    "mascot_idle.png",
                    "mascot_idle.webp",
                    "mascot_idle.jpg",
                ] {
                    let _ = std::fs::remove_file(dir.join(old));
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("png")
                    .to_ascii_lowercase();
                let _ = std::fs::copy(&path, dir.join(format!("mascot_idle.{}", ext)));
                self.reload_current_skin_assets(ctx);
            }
            FileDialogKind::MascotZip => match crate::mascot::import_mascot_zip(&path) {
                Ok(new_id) => {
                    self.mascot_engine.refresh_packs();
                    self.mascot_engine.force_reload_pack();
                    self.config.mascot.pack_id = new_id.clone();
                    self.mark_config_dirty();
                    let kind_opt = self
                        .mascot_engine
                        .available_packs
                        .iter()
                        .find(|p| p.id == new_id)
                        .map(|p| p.kind);
                    if kind_opt == Some(crate::mascot::MascotPackKind::SimpleFrames) {
                        let _ = self.mascot_editor.open_pack(ctx, &new_id);
                        self.set_status(format!("Пак «{}» импортирован — назначьте кадры", new_id), Some(4));
                    } else if kind_opt == Some(crate::mascot::MascotPackKind::ShimejiJson) {
                        self.set_status(
                            format!("Маскот «{}» установлен · animation.json", new_id),
                            Some(4),
                        );
                    } else {
                        self.set_status(format!("Маскот «{}» установлен", new_id), Some(4));
                    }
                }
                Err(e) => self.set_status(e, Some(5)),
            },
            FileDialogKind::MascotFolder => match crate::mascot::import_mascot_folder(&path) {
                Ok(new_id) => {
                    self.mascot_engine.refresh_packs();
                    self.mascot_engine.force_reload_pack();
                    self.config.mascot.pack_id = new_id.clone();
                    self.mark_config_dirty();
                    let kind_opt = self
                        .mascot_engine
                        .available_packs
                        .iter()
                        .find(|p| p.id == new_id)
                        .map(|p| p.kind);
                    if kind_opt == Some(crate::mascot::MascotPackKind::SimpleFrames) {
                        let _ = self.mascot_editor.open_pack(ctx, &new_id);
                        self.set_status(format!("Пак «{}» подключён — назначьте кадры", new_id), Some(4));
                    } else if kind_opt == Some(crate::mascot::MascotPackKind::ShimejiJson) {
                        self.set_status(
                            format!("Маскот «{}» подключён · animation.json", new_id),
                            Some(4),
                        );
                    } else {
                        self.set_status(format!("Маскот «{}» подключён", new_id), Some(4));
                    }
                }
                Err(e) => self.set_status(e, Some(5)),
            },
            FileDialogKind::SkinFont => {
                let dir = self.ensure_editable_skin_dir();
                let _ = std::fs::remove_file(dir.join("font.ttf"));
                let _ = std::fs::remove_file(dir.join("font.otf"));
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("ttf")
                    .to_ascii_lowercase();
                let _ = std::fs::copy(&path, dir.join(format!("font.{}", ext)));
                self.reload_current_skin_assets(ctx);
            }
            FileDialogKind::SkinIcon { key } => {
                let dir = self.ensure_editable_skin_dir();
                let _ = std::fs::remove_file(dir.join(format!("{}.png", key)));
                let _ = std::fs::remove_file(dir.join(format!("{}.gif", key)));
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("png")
                    .to_ascii_lowercase();
                let _ = std::fs::copy(&path, dir.join(format!("{}.{}", key, ext)));
                self.reload_current_skin_assets(ctx);
            }
            FileDialogKind::StartupSound => {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("mp3")
                    .to_ascii_lowercase();
                let dest_dir = app_data_dir();
                let _ = std::fs::create_dir_all(&dest_dir);
                for old_ext in ["wav", "mp3", "ogg", "flac", "m4a"] {
                    let _ = std::fs::remove_file(dest_dir.join(format!("startup_sound.{}", old_ext)));
                }
                let dest = dest_dir.join(format!("startup_sound.{}", ext));
                if std::fs::copy(&path, &dest).is_ok() {
                    self.config.startup_sound_path = Some(dest.to_string_lossy().into_owned());
                    self.startup_sound_name_cache = None;
                    self.config.startup_sound_enabled = true;
                    self.mark_config_dirty();
                    self.play_startup_sound_now();
                    self.set_status("Звук запуска установлен", Some(3));
                } else {
                    self.set_status("Не удалось скопировать файл звука", Some(4));
                }
            }
        }
    }

    pub fn build_ai_player_context(&self) -> AiPlayerContext {
        let (title, artist, liked, dur_sec) = match &self.current_track {
            Some(t) => (
                Some(t.title.clone()),
                Some(t.artist.clone()),
                t.liked,
                t.duration_sec.max(0.0) as u32,
            ),
            None => (None, None, false, 0),
        };
        AiPlayerContext {
            track_title: title,
            track_artist: artist,
            is_playing: self.is_playing,
            liked,
            pos_sec: self.current_pos.max(0.0) as u32,
            dur_sec,
            volume_pct: (self.config.volume.clamp(0.0, 1.0) * 100.0).round() as u8,
            active_theme: self.config.active_theme.clone(),
            available_themes: self.available_skins.clone(),
            active_vibe: self.active_vibe.preset.label().to_string(),
            eq_enabled: self.config.eq.enabled,
            chameleon_on: self.config.chameleon_mode,
            mascot_pack_name: self.mascot_engine.active_pack_display_name().to_string(),
            available_mascot_packs: self
                .mascot_engine
                .available_packs
                .iter()
                .map(|p| p.name.clone())
                .collect(),
            mascot_desktop: self.config.mascot.desktop_mode,
        }
    }

    pub fn send_ai_chat_message(&mut self, raw_text: String, ctx: &egui::Context) {
        let trimmed = raw_text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if let Some(new_role) = trimmed
            .strip_prefix("/роль ")
            .or_else(|| trimmed.strip_prefix("/role "))
        {
            let r = new_role.trim();
            if !r.is_empty() {
                self.config.ai.character_role = r.chars().take(180).collect();
                self.mark_config_dirty();
                self.ai_engine.clear_history();
                self.set_status(format!("Персонаж ИИ обновлён: {}", truncate_ellipsis(r, 28)), Some(4));
                return;
            }
        }
        let pctx = self.build_ai_player_context();
        self.ai_engine.send_user_message(trimmed, &self.config.ai, pctx);
        if self.ai_engine.is_thinking {
            self.mascot_engine.on_ai_thinking(&self.config.mascot, self.config.ai.mascot_subtitles);
        }
        ctx.request_repaint();
    }

    /// Запускает полноценный голосовой диалог с ИИ (работает прямо поверх игр без открытия чата!)
    pub fn start_voice_ai_turn(&mut self, ctx: &egui::Context) {
        if !self.config.ai.enabled {
            return;
        }
        if self.ai_engine.is_thinking {
            return;
        }
        if !self.ai_engine.is_dictating {
            self.voice_engine.set_suspended(true, true);
            if self.config.ai.voice_chime {
                crate::audio::play_voice_chime(
                    true,
                    self.config.output_device.clone(),
                    self.config.volume.max(0.50),
                );
            }
            self.mascot_engine.set_voice_listening(
                &self.config.mascot,
                true,
                "Слушаю",
                self.config.ai.mascot_subtitles,
            );
        } else {
            self.mascot_engine.clear_ai_banner();
        }
        let pctx = self.build_ai_player_context();
        self.ai_engine.start_voice_turn(
            &self.config.ai,
            pctx,
            &self.config.voice.sapi_lang,
            self.config.voice.input_device_id,
            self.config.voice.noise_gate,
            self.config.output_device.clone(),
            self.config.volume.max(0.50),
        );
        ctx.request_repaint();
    }

    /// Определяет предпочтительный музыкальный провайдер для ИИ-поиска (сначала текущий/основной, затем подключённые)
    fn preferred_ai_music_provider(&self) -> TrackProvider {
        if let Some(cur) = &self.current_track {
            if cur.provider != TrackProvider::Local {
                return cur.provider;
            }
        }
        match self.config.primary_provider {
            TrackProvider::Yandex if !self.config.token.trim().is_empty() => TrackProvider::Yandex,
            TrackProvider::YouTubeMusic => TrackProvider::YouTubeMusic,
            TrackProvider::SoundCloud => TrackProvider::SoundCloud,
            _ => {
                if !self.config.token.trim().is_empty() {
                    TrackProvider::Yandex
                } else if !self.config.ytm_cookie.trim().is_empty() {
                    TrackProvider::YouTubeMusic
                } else {
                    TrackProvider::SoundCloud
                }
            }
        }
    }

    /// Транслитерация кириллицы в латиницу (помогает находить артистов вроде «онда андар» -> `onda andar` / `ondaandar`)
    fn ru_to_latin_phonetic(input: &str) -> String {
        let mut out = String::with_capacity(input.len() + 8);
        for ch in input.chars() {
            match ch.to_lowercase().next().unwrap_or(ch) {
                'а' => out.push('a'),
                'б' => out.push('b'),
                'в' => out.push('v'),
                'г' => out.push('g'),
                'д' => out.push('d'),
                'е' | 'ё' => out.push('e'),
                'ж' => out.push_str("zh"),
                'з' => out.push('z'),
                'и' | 'й' => out.push('i'),
                'к' => out.push('k'),
                'л' => out.push('l'),
                'м' => out.push('m'),
                'н' => out.push('n'),
                'о' => out.push('o'),
                'п' => out.push('p'),
                'р' => out.push('r'),
                'с' => out.push('s'),
                'т' => out.push('t'),
                'у' => out.push('u'),
                'ф' => out.push('f'),
                'х' => out.push('h'),
                'ц' => out.push_str("ts"),
                'ч' => out.push_str("ch"),
                'ш' => out.push_str("sh"),
                'щ' => out.push_str("shch"),
                'ы' => out.push('y'),
                'э' => out.push('e'),
                'ю' => out.push_str("yu"),
                'я' => out.push_str("ya"),
                'ъ' | 'ь' => {}
                other => out.push(other),
            }
        }
        out
    }

    /// Очищает запрос от лишних слов-паразитов («новый альбом», «трек») и строит умные варианты написания:
    /// оригинал, слитное написание, латинская транслитерация и слитная транслитерация.
    fn build_artist_query_variants(raw: &str) -> Vec<String> {
        let mut cleaned = raw
            .trim()
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '«' | '»' | '`' | '.' | ',' | '!' | '?'))
            .to_string();
        let low = cleaned.to_lowercase();
        for prefix in [
            "самый новый альбом ",
            "новый альбом ",
            "последний альбом ",
            "свежий альбом ",
            "альбом ",
            "исполнитель ",
            "артист ",
            "latest album of ",
            "latest album ",
            "new album of ",
            "new album ",
            "album ",
        ] {
            if low.starts_with(prefix) {
                let drop_chars = prefix.chars().count();
                cleaned = cleaned.chars().skip(drop_chars).collect::<String>().trim().to_string();
                break;
            }
        }
        if cleaned.is_empty() {
            return Vec::new();
        }

        let mut variants: Vec<String> = Vec::with_capacity(4);
        let push_uniq = |list: &mut Vec<String>, s: String| {
            let t = s.trim().to_string();
            if !t.is_empty() && !list.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                list.push(t);
            }
        };

        push_uniq(&mut variants, cleaned.clone());
        let has_spaces = cleaned.contains(' ');
        if has_spaces {
            let joined: String = cleaned.split_whitespace().collect();
            if joined.chars().count() >= 4 {
                push_uniq(&mut variants, joined);
            }
        }
        let has_cyrillic = cleaned.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
        if has_cyrillic {
            let lat = Self::ru_to_latin_phonetic(&cleaned);
            push_uniq(&mut variants, lat.clone());
            if lat.contains(' ') {
                let lat_joined: String = lat.split_whitespace().collect();
                if lat_joined.len() >= 4 {
                    push_uniq(&mut variants, lat_joined);
                }
            }
        }
        variants.truncate(4);
        variants
    }

    /// Фоновый поиск и мгновенный запуск трека по запросу ИИ (`[ACTION:PLAY_QUERY:...]`)
    fn ai_play_query_bg(&mut self, query: String, ctx: &egui::Context) {
        let variants = Self::build_artist_query_variants(&query);
        let Some(q_display) = variants.first().cloned() else {
            return;
        };
        let pref = self.preferred_ai_music_provider();
        let ym_tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        let liked = self.liked_ids.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.set_status(format!("ИИ ищет «{}»...", truncate_ellipsis(&q_display, 28)), Some(5));

        thread::spawn(move || {
            let mut order = vec![pref];
            for p in [TrackProvider::Yandex, TrackProvider::YouTubeMusic, TrackProvider::SoundCloud] {
                if !order.contains(&p) {
                    order.push(p);
                }
            }
            let mut found: Vec<TrackItem> = Vec::new();
            'outer: for qv in &variants {
                for &prov in &order {
                    let tracks = match prov {
                        TrackProvider::Yandex if !ym_tok.trim().is_empty() => search_ym_all(&ym_tok, qv, &liked)
                            .map(|(_, _, tr)| tr)
                            .unwrap_or_default(),
                        TrackProvider::YouTubeMusic => search_ytm_all(&ytm_ck, qv)
                            .map(|(_, _, tr)| tr)
                            .unwrap_or_default(),
                        TrackProvider::SoundCloud => search_soundcloud_all(qv)
                            .map(|(_, tr)| tr)
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    if !tracks.is_empty() {
                        found = tracks;
                        break 'outer;
                    }
                }
            }
            if !found.is_empty() {
                found.truncate(60);
                let first_lbl = format!("{} — {}", found[0].artist, found[0].title);
                let _ = tx.send(ApiMsg::AiQueueReady {
                    source_label: format!("ИИ · {}", truncate_ellipsis(&q_display, 20)),
                    tracks: found,
                    status_msg: format!("Включаю: {}", truncate_ellipsis(&first_lbl, 34)),
                    open_search_header: None,
                });
            } else {
                let _ = tx.send(ApiMsg::Error(format!("По запросу «{}» ничего не нашлось", q_display)));
            }
            ctx_c.request_repaint();
        });
    }

    /// Фоновый поиск и мгновенный запуск САМОГО НОВОГО АЛЬБОМА текущего или указанного исполнителя!
    /// Устойчив к русско-латинскому написанию («онда андар» -> Ondaandar / Onda Andar),
    /// проверяет все подключённые сервисы и делает фолбэк на общий поиск альбомов/треков.
    fn ai_play_latest_album_bg(&mut self, artist_arg: String, ctx: &egui::Context) {
        let arg_clean = artist_arg.trim();
        let is_current = arg_clean.is_empty()
            || arg_clean.eq_ignore_ascii_case("CURRENT")
            || arg_clean.eq_ignore_ascii_case("текущий")
            || arg_clean.eq_ignore_ascii_case("этого");

        let (variants, artist_id_opt, pref_prov) = if is_current {
            match &self.current_track {
                Some(t) => (
                    Self::build_artist_query_variants(&t.artist),
                    t.artist_id.clone(),
                    if t.provider != TrackProvider::Local {
                        t.provider
                    } else {
                        self.preferred_ai_music_provider()
                    },
                ),
                None => {
                    self.set_status("Сейчас ничего не играет — назовите имя исполнителя", Some(4));
                    return;
                }
            }
        } else {
            (
                Self::build_artist_query_variants(arg_clean),
                None,
                self.preferred_ai_music_provider(),
            )
        };

        let Some(display_name) = variants.first().cloned() else {
            return;
        };

        let ym_tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        let liked = self.liked_ids.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        dev_log("AI_MUSIC", format!("PLAY_LATEST_ALBUM variants={:?} pref={:?}", variants, pref_prov));
        self.set_status(
            format!("Ищу новый альбом {}...", truncate_ellipsis(&display_name, 26)),
            Some(6),
        );

        thread::spawn(move || {
            let mut order = vec![pref_prov];
            for p in [TrackProvider::Yandex, TrackProvider::YouTubeMusic, TrackProvider::SoundCloud] {
                if !order.contains(&p) {
                    order.push(p);
                }
            }

            let fetch_profile_for = |prov: TrackProvider, aid: Option<&str>, q: &str| -> Option<ArtistProfile> {
                let res = match prov {
                    TrackProvider::Yandex if !ym_tok.trim().is_empty() => {
                        fetch_ym_artist_profile(&ym_tok, aid, q, &liked).ok()
                    }
                    TrackProvider::YouTubeMusic => {
                        fetch_ytm_artist_profile(&ytm_ck, aid, q).ok()
                    }
                    TrackProvider::SoundCloud => fetch_sc_artist_profile(aid, q).ok(),
                    _ => None,
                };
                // Отбрасываем пустые профили, чтобы продолжить поиск по другим вариантам/сервисам!
                res.filter(|p| !p.albums.is_empty() || !p.popular_tracks.is_empty())
            };

            let mut best_profile_with_albums: Option<ArtistProfile> = None;
            let mut fallback_profile_tracks_only: Option<ArtistProfile> = None;

            'search_prof: for (vi, qv) in variants.iter().enumerate() {
                for &prov in &order {
                    let use_aid = if vi == 0 && prov == pref_prov {
                        artist_id_opt.as_deref()
                    } else {
                        None
                    };
                    if let Some(prof) = fetch_profile_for(prov, use_aid, qv) {
                        if !prof.albums.is_empty() {
                            best_profile_with_albums = Some(prof);
                            break 'search_prof;
                        } else if fallback_profile_tracks_only.is_none() {
                            fallback_profile_tracks_only = Some(prof);
                        }
                    }
                }
            }

            if let Some(profile) = best_profile_with_albums {
                let prof_low = profile.name.to_lowercase();
                let mut albums = profile.albums.clone();
                albums.sort_by(|a, b| {
                    let ya = a.year.unwrap_or(0);
                    let yb = b.year.unwrap_or(0);
                    let is_single = |k: &Option<String>| {
                        k.as_deref()
                            .map(|s| s.to_ascii_lowercase().contains("single") || s.to_ascii_lowercase().contains("сингл"))
                            .unwrap_or(false)
                    };
                    let is_own = |art: &str| {
                        let al = art.to_lowercase();
                        al.contains(&prof_low) || prof_low.contains(&al)
                    };
                    // Сначала свои альбомы самого свежего года, полноформатные выше синглов
                    yb.cmp(&ya)
                        .then_with(|| is_own(&b.artist).cmp(&is_own(&a.artist)))
                        .then_with(|| is_single(&a.kind).cmp(&is_single(&b.kind)))
                });

                for alb in albums.iter().take(4) {
                    let tracks_res = match profile.provider {
                        TrackProvider::Yandex => fetch_album_tracks(&ym_tok, &alb.id, &liked),
                        TrackProvider::YouTubeMusic => fetch_ytm_playlist_tracks(&ytm_ck, &alb.id),
                        TrackProvider::SoundCloud => fetch_sc_album_tracks(&alb.id),
                        TrackProvider::Local => Err(String::new()),
                    };
                    if let Ok(tracks) = tracks_res {
                        if !tracks.is_empty() {
                            let yr = alb.year.map(|y| format!(" · {}", y)).unwrap_or_default();
                            let hdr = format!("Альбом: {}{}", alb.title, yr);
                            dev_log("AI_MUSIC", format!("Loaded latest album '{}' ({} tracks)", alb.title, tracks.len()));
                            let _ = tx.send(ApiMsg::AiQueueReady {
                                source_label: format!("{} · {}", profile.name, alb.title),
                                tracks,
                                status_msg: format!("Альбом {}: «{}»{}", profile.name, alb.title, yr),
                                open_search_header: Some(hdr),
                            });
                            ctx_c.request_repaint();
                            return;
                        }
                    }
                }
                if !profile.popular_tracks.is_empty() {
                    let _ = tx.send(ApiMsg::AiQueueReady {
                        source_label: format!("Исполнитель: {}", profile.name),
                        tracks: profile.popular_tracks,
                        status_msg: format!("Включаю треки {}", profile.name),
                        open_search_header: Some(format!("Треки: {}", profile.name)),
                    });
                    ctx_c.request_repaint();
                    return;
                }
            }

            // Фолбэк 2: если профиль без альбомов, но с треками
            if let Some(profile) = fallback_profile_tracks_only {
                let _ = tx.send(ApiMsg::AiQueueReady {
                    source_label: format!("Исполнитель: {}", profile.name),
                    tracks: profile.popular_tracks,
                    status_msg: format!("Включаю треки {}", profile.name),
                    open_search_header: Some(format!("Треки: {}", profile.name)),
                });
                ctx_c.request_repaint();
                return;
            }

            // Фолбэк 3: прямой общий поиск альбомов и треков по всем вариантам написания!
            for qv in &variants {
                if !ym_tok.trim().is_empty() {
                    if let Ok((_, mut albums, tracks)) = search_ym_all(&ym_tok, qv, &liked) {
                        albums.sort_by(|a, b| b.year.unwrap_or(0).cmp(&a.year.unwrap_or(0)));
                        for alb in albums.into_iter().take(2) {
                            if let Ok(tr) = fetch_album_tracks(&ym_tok, &alb.id, &liked) {
                                if !tr.is_empty() {
                                    let _ = tx.send(ApiMsg::AiQueueReady {
                                        source_label: format!("Альбом: {}", alb.title),
                                        tracks: tr,
                                        status_msg: format!("Включаю альбом «{}»", alb.title),
                                        open_search_header: Some(format!("Альбом: {}", alb.title)),
                                    });
                                    ctx_c.request_repaint();
                                    return;
                                }
                            }
                        }
                        if !tracks.is_empty() {
                            let _ = tx.send(ApiMsg::AiQueueReady {
                                source_label: format!("ИИ · {}", qv),
                                tracks: tracks.into_iter().take(60).collect(),
                                status_msg: format!("Включаю треки «{}»", qv),
                                open_search_header: Some(format!("Поиск: {}", qv)),
                            });
                            ctx_c.request_repaint();
                            return;
                        }
                    }
                }
                if let Ok((_, mut albums, tracks)) = search_ytm_all(&ytm_ck, qv) {
                    albums.sort_by(|a, b| b.year.unwrap_or(0).cmp(&a.year.unwrap_or(0)));
                    for alb in albums.into_iter().take(2) {
                        if let Ok(tr) = fetch_ytm_playlist_tracks(&ytm_ck, &alb.id) {
                            if !tr.is_empty() {
                                let _ = tx.send(ApiMsg::AiQueueReady {
                                    source_label: format!("Альбом: {}", alb.title),
                                    tracks: tr,
                                    status_msg: format!("Включаю альбом «{}»", alb.title),
                                    open_search_header: Some(format!("Альбом: {}", alb.title)),
                                });
                                ctx_c.request_repaint();
                                return;
                            }
                        }
                    }
                    if !tracks.is_empty() {
                        let _ = tx.send(ApiMsg::AiQueueReady {
                            source_label: format!("ИИ · {}", qv),
                            tracks: tracks.into_iter().take(60).collect(),
                            status_msg: format!("Включаю треки «{}»", qv),
                            open_search_header: Some(format!("Поиск: {}", qv)),
                        });
                        ctx_c.request_repaint();
                        return;
                    }
                }
                if let Ok((_, tracks)) = search_soundcloud_all(qv) {
                    if !tracks.is_empty() {
                        let _ = tx.send(ApiMsg::AiQueueReady {
                            source_label: format!("ИИ · {}", qv),
                            tracks: tracks.into_iter().take(60).collect(),
                            status_msg: format!("Включаю треки «{}»", qv),
                            open_search_header: Some(format!("Поиск: {}", qv)),
                        });
                        ctx_c.request_repaint();
                        return;
                    }
                }
            }

            let _ = tx.send(ApiMsg::Error(format!(
                "Альбом или треки «{}» не найдены",
                display_name
            )));
            ctx_c.request_repaint();
        });
    }

    /// Фоновый поиск конкретного альбома по названию и его мгновенный запуск (`[ACTION:PLAY_ALBUM:...]`).
    /// Если модель передала «новый альбом ...» — автоматически маршрутизирует в `ai_play_latest_album_bg`!
    fn ai_play_album_query_bg(&mut self, query: String, ctx: &egui::Context) {
        let low = query.to_lowercase();
        if low.contains("новый")
            || low.contains("последн")
            || low.contains("свеж")
            || low.contains("latest")
            || low.contains("new album")
        {
            self.ai_play_latest_album_bg(query, ctx);
            return;
        }
        let variants = Self::build_artist_query_variants(&query);
        let Some(q_display) = variants.first().cloned() else {
            return;
        };
        let pref = self.preferred_ai_music_provider();
        let ym_tok = self.config.token.clone();
        let ytm_ck = self.config.ytm_cookie.clone();
        let liked = self.liked_ids.clone();
        let tx = self.api_tx.clone();
        let ctx_c = ctx.clone();
        self.set_status(format!("Ищу альбом «{}»...", truncate_ellipsis(&q_display, 26)), Some(5));

        thread::spawn(move || {
            let try_ym = |qv: &str| -> Option<(AlbumItem, Vec<TrackItem>)> {
                if ym_tok.trim().is_empty() {
                    return None;
                }
                let (_, albums, _) = search_ym_all(&ym_tok, qv, &liked).ok()?;
                for alb in albums.into_iter().take(2) {
                    if let Ok(tr) = fetch_album_tracks(&ym_tok, &alb.id, &liked) {
                        if !tr.is_empty() {
                            return Some((alb, tr));
                        }
                    }
                }
                None
            };
            let try_ytm = |qv: &str| -> Option<(AlbumItem, Vec<TrackItem>)> {
                let (_, albums, _) = search_ytm_all(&ytm_ck, qv).ok()?;
                for alb in albums.into_iter().take(2) {
                    if let Ok(tr) = fetch_ytm_playlist_tracks(&ytm_ck, &alb.id) {
                        if !tr.is_empty() {
                            return Some((alb, tr));
                        }
                    }
                }
                None
            };

            let mut res: Option<(AlbumItem, Vec<TrackItem>)> = None;
            for qv in &variants {
                res = if pref == TrackProvider::YouTubeMusic {
                    try_ytm(qv).or_else(|| try_ym(qv))
                } else {
                    try_ym(qv).or_else(|| try_ytm(qv))
                };
                if res.is_some() {
                    break;
                }
            }

            if let Some((alb, tracks)) = res {
                let _ = tx.send(ApiMsg::AiQueueReady {
                    source_label: format!("Альбом: {}", alb.title),
                    tracks,
                    status_msg: format!("Включаю альбом «{}»", alb.title),
                    open_search_header: Some(format!("Альбом: {}", alb.title)),
                });
                ctx_c.request_repaint();
                return;
            }

            // Если прямого альбома нет — ищем треки по запросу, чтобы музыка всё равно запустилась!
            for qv in &variants {
                if !ym_tok.trim().is_empty() {
                    if let Ok((_, _, tr)) = search_ym_all(&ym_tok, qv, &liked) {
                        if !tr.is_empty() {
                            let _ = tx.send(ApiMsg::AiQueueReady {
                                source_label: format!("ИИ · {}", q_display),
                                tracks: tr.into_iter().take(60).collect(),
                                status_msg: format!("Включаю «{}»", q_display),
                                open_search_header: Some(format!("Поиск: {}", q_display)),
                            });
                            ctx_c.request_repaint();
                            return;
                        }
                    }
                }
                if let Ok((_, _, tr)) = search_ytm_all(&ytm_ck, qv) {
                    if !tr.is_empty() {
                        let _ = tx.send(ApiMsg::AiQueueReady {
                            source_label: format!("ИИ · {}", q_display),
                            tracks: tr.into_iter().take(60).collect(),
                            status_msg: format!("Включаю «{}»", q_display),
                            open_search_header: Some(format!("Поиск: {}", q_display)),
                        });
                        ctx_c.request_repaint();
                        return;
                    }
                }
            }

            let _ = tx.send(ApiMsg::Error(format!("Альбом «{}» не найден", q_display)));
            ctx_c.request_repaint();
        });
    }

    /// Выполняет список команд от ИИ (полное управление плеером, поиском, темами, звуком, маскотом и окном)
    pub fn execute_ai_actions(&mut self, actions: Vec<AiAction>, ctx: &egui::Context) {
        for act in actions {
            match act {
                AiAction::NextTrack => self.step_next(false, false, ctx),
                AiAction::PrevTrack => self.step_prev_or_restart(ctx),
                AiAction::Play => {
                    if !self.is_playing {
                        self.toggle_play_pause(ctx);
                    }
                }
                AiAction::Pause => {
                    if self.is_playing {
                        self.toggle_play_pause(ctx);
                    }
                }
                AiAction::PlayPause => self.toggle_play_pause(ctx),
                AiAction::RestartTrack => self.commit_seek(0.0),
                AiAction::SeekRelative(delta) if delta.is_finite() => self.commit_seek(self.current_pos + delta),
                AiAction::SeekAbsolute(sec) if sec.is_finite() => self.commit_seek(sec),
                AiAction::SeekRelative(_) | AiAction::SeekAbsolute(_) => {},
                AiAction::LikeTrack => self.toggle_current_like(),
                AiAction::ToggleShuffle(want) => {
                    let next = want.unwrap_or(!self.config.shuffle);
                    if next != self.config.shuffle {
                        self.toggle_shuffle();
                    }
                }
                AiAction::SetRepeat(mode_opt) => {
                    if let Some(m) = mode_opt {
                        self.config.repeat = m;
                        self.preloaded_audio = None;
                        self.preloading_track_id = None;
                        self.mark_config_dirty();
                    } else {
                        self.cycle_repeat();
                    }
                }
                AiAction::Wave => self.launch_or_shake_wave(ctx),
                AiAction::WaveMood(mood) => {
                    let low = mood.trim().to_ascii_lowercase();
                    let norm = if low.contains("act") || low.contains("энерг") || low.contains("бодр") {
                        "active"
                    } else if low.contains("fun") || low.contains("весел") || low.contains("радост") {
                        "fun"
                    } else if low.contains("calm") || low.contains("спок") || low.contains("чил") {
                        "calm"
                    } else if low.contains("sad") || low.contains("груст") {
                        "sad"
                    } else {
                        "all"
                    };
                    self.config.wave_settings.mood_energy = norm.to_string();
                    self.mark_config_dirty();
                    self.launch_or_shake_wave(ctx);
                }
                AiAction::VolUp => self.adjust_volume_step(0.10),
                AiAction::VolDown => self.adjust_volume_step(-0.10),
                AiAction::SetVolume(pct) => {
                    self.config.volume = (pct.min(100) as f32 / 100.0).clamp(0.0, 1.0);
                    self.display_volume = self.config.volume;
                    let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
                    self.mark_config_dirty();
                }
                AiAction::AiVolUp => {
                    self.config.ai.tts_volume = (self.config.ai.tts_volume + 0.15).clamp(0.05, 1.50);
                    self.ai_engine.set_tts_volume(self.config.ai.tts_volume);
                    self.mark_config_dirty();
                }
                AiAction::AiVolDown => {
                    self.config.ai.tts_volume = (self.config.ai.tts_volume - 0.15).clamp(0.05, 1.50);
                    self.ai_engine.set_tts_volume(self.config.ai.tts_volume);
                    self.mark_config_dirty();
                }
                AiAction::SetAiVolume(pct) => {
                    self.config.ai.tts_volume = (pct.clamp(5, 150) as f32 / 100.0).clamp(0.05, 1.50);
                    self.ai_engine.set_tts_volume(self.config.ai.tts_volume);
                    self.mark_config_dirty();
                }
                AiAction::Mute => {
                    if self.config.volume > 0.01 {
                        self.pre_mute_volume = self.config.volume;
                        self.config.volume = 0.0;
                    } else {
                        self.config.volume = self.pre_mute_volume.clamp(0.1, 1.0);
                    }
                    let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
                    self.mark_config_dirty();
                }
                AiAction::SetVibe(preset) => {
                    self.active_vibe = VibeSettings::from_preset(preset);
                    self.config.vibe = self.active_vibe.clone();
                    if let Some(cur) = &self.current_track {
                        self.config.track_vibes.remove(&cur.id);
                    }
                    self.sync_audio_dsp();
                    self.sync_discord_presence();
                    self.mark_config_dirty();
                    self.set_status(format!("Звук: {}", preset.label()), Some(3));
                }
                AiAction::SetEq(raw_eq) => {
                    let low = raw_eq.trim().to_ascii_lowercase();
                    let chosen = if low.contains("бас") || low.contains("bass") {
                        "Бас"
                    } else if low.contains("вок") || low.contains("voc") {
                        "Вокал"
                    } else if low.contains("клуб") || low.contains("club") {
                        "Клуб"
                    } else if low.contains("рок") || low.contains("rock") {
                        "Рок"
                    } else if low.contains("мяг") || low.contains("soft") {
                        "Мягкий"
                    } else {
                        "Обычный"
                    };
                    self.config.eq.bands = EqSettings::preset_bands(chosen);
                    self.config.eq.enabled = chosen != "Обычный";
                    self.sync_audio_dsp();
                    self.mark_config_dirty();
                    self.set_status(format!("EQ: {}", chosen), Some(3));
                }
                AiAction::SetCrossfade(want) => {
                    self.config.crossfade = want.unwrap_or(!self.config.crossfade);
                    self.mark_config_dirty();
                }
                AiAction::PlayQuery(q) => self.ai_play_query_bg(q, ctx),
                AiAction::SearchQuery(q) => {
                    self.search_provider = self.preferred_ai_music_provider();
                    self.search_query = q;
                    self.trigger_search(ctx);
                }
                AiAction::PlayLatestAlbum(artist_arg) => self.ai_play_latest_album_bg(artist_arg, ctx),
                AiAction::PlayAlbum(q) => self.ai_play_album_query_bg(q, ctx),
                AiAction::OpenArtist(artist_arg) => {
                    let clean = artist_arg.trim();
                    let is_cur = clean.is_empty()
                        || clean.eq_ignore_ascii_case("CURRENT")
                        || clean.eq_ignore_ascii_case("текущий");
                    if is_cur {
                        if let Some(cur) = self.current_track.clone() {
                            let prov = if cur.provider != TrackProvider::Local {
                                cur.provider
                            } else {
                                self.preferred_ai_music_provider()
                            };
                            self.open_artist_profile(prov, cur.artist_id, cur.artist, ctx);
                        }
                    } else {
                        let prov = self.preferred_ai_music_provider();
                        self.open_artist_profile(prov, None, clean.to_string(), ctx);
                    }
                }
                AiAction::SetTheme(raw_theme) => {
                    self.available_skins = list_available_skins();
                    let q = raw_theme.trim().to_ascii_lowercase();
                    // Умный поиск по всем встроенным и пользовательским скинам (+ русские синонимы)
                    let alias = if q.contains("сакур") || q.contains("красн") || q.contains("розов") {
                        "crimson sakura"
                    } else if q.contains("син") || q.contains("голуб") || q.contains("невер") {
                        "neverlose blue"
                    } else if q.contains("обсид") || q.contains("чёрн") || q.contains("черн") || q.contains("тёмн") {
                        "midnight obsidian"
                    } else if q.contains("фиол") || q.contains("кибер") {
                        "cyber violet"
                    } else if q.contains("зелен") || q.contains("зелён") || q.contains("матр") || q.contains("изумр") {
                        "emerald matrix"
                    } else {
                        q.as_str()
                    };
                    let matched = self
                        .available_skins
                        .iter()
                        .find(|s| s.to_ascii_lowercase() == q || s.to_ascii_lowercase() == alias)
                        .or_else(|| {
                            self.available_skins.iter().find(|s| {
                                let sl = s.to_ascii_lowercase();
                                sl.contains(&q) || sl.contains(alias)
                            })
                        })
                        .cloned();
                    if let Some(sk) = matched {
                        self.apply_selected_theme(&sk, ctx);
                        self.set_status(format!("Тема: {}", sk), Some(3));
                    } else {
                        self.set_status(format!("Тема «{}» не найдена", raw_theme), Some(4));
                    }
                }
                AiAction::SetChameleon(want) => {
                    let next = want.unwrap_or(!self.config.chameleon_mode);
                    self.set_chameleon_mode(next, ctx);
                }
                AiAction::SetLyrics(want) => {
                    let next = want.unwrap_or(!self.show_lyrics);
                    self.show_lyrics = next;
                    if next {
                        self.request_lyrics_for_current(ctx);
                    }
                }
                AiAction::SwitchTab(tab_s) => {
                    let low = tab_s.trim().to_ascii_lowercase();
                    let tab = match low.as_str() {
                        "wave" | "волна" => Some(LeftTab::Wave),
                        "likes" | "лайки" => Some(LeftTab::Likes),
                        "playlists" | "плейлисты" => Some(LeftTab::Playlists),
                        "search" | "поиск" => Some(LeftTab::Search),
                        "local" | "локальные" => Some(LeftTab::LocalFiles),
                        "stats" | "статистика" => Some(LeftTab::Stats),
                        "themes" | "skins" | "темы" | "скины" => Some(LeftTab::Themes),
                        "settings" | "настройки" => {
                            self.settings_tab = 0;
                            Some(LeftTab::Settings)
                        }
                        "ai" | "ии" | "нейросеть" => {
                            self.settings_tab = 1;
                            Some(LeftTab::Settings)
                        }
                        "voice" | "голос" => {
                            self.settings_tab = 2;
                            Some(LeftTab::Settings)
                        }
                        "proxy" | "сеть" | "прокси" => {
                            self.settings_tab = 3;
                            Some(LeftTab::Settings)
                        }
                        _ => None,
                    };
                    if let Some(t) = tab {
                        self.show_lyrics = false;
                        self.mascot_edit_mode = false;
                        self.active_tab = t;
                        if t == LeftTab::Stats {
                            self.stats_period_changed_at = Instant::now();
                        }
                    }
                }
                AiAction::MascotDesktop(want) => {
                    let next = want.unwrap_or(!self.config.mascot.desktop_mode);
                    if next {
                        self.config.mascot.enabled = true;
                    }
                    self.config.mascot.desktop_mode = next;
                    self.mark_config_dirty();
                }
                AiAction::MascotShow(want) => {
                    self.config.mascot.enabled = want.unwrap_or(!self.config.mascot.enabled);
                    self.mark_config_dirty();
                }
                AiAction::MascotPack(pack_q) => {
                    self.mascot_engine.refresh_packs();
                    let q = pack_q.trim().to_ascii_lowercase();
                    let found = self
                        .mascot_engine
                        .available_packs
                        .iter()
                        .find(|p| p.name.to_ascii_lowercase() == q || p.id.to_ascii_lowercase() == q)
                        .or_else(|| {
                            self.mascot_engine.available_packs.iter().find(|p| {
                                p.name.to_ascii_lowercase().contains(&q)
                                    || p.id.to_ascii_lowercase().contains(&q)
                            })
                        })
                        .map(|p| (p.id.clone(), p.name.clone()));
                    if let Some((pid, pname)) = found {
                        self.config.mascot.enabled = true;
                        self.config.mascot.pack_id = pid;
                        self.mascot_engine.force_reload_pack();
                        self.mark_config_dirty();
                        self.set_status(format!("Маскот: {}", pname), Some(3));
                    }
                }
                AiAction::SleepApp => {
                    if !self.is_sleep_mode {
                        self.toggle_sleep_mode(ctx);
                    }
                }
                AiAction::WakeApp => {
                    if self.is_sleep_mode {
                        self.wake_from_sleep(ctx);
                    } else {
                        force_wake_window_win32();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
                AiAction::CloseChat => {
                    self.ai_chat_open = false;
                }
                AiAction::CloseApp => {
                    // Даём ИИ договорить прощальную реплику через TTS, затем чисто закрываем Ostinato!
                    self.pending_ai_shutdown = Some(Instant::now());
                    self.set_status("Завершение работы Ostinato...", Some(5));
                }
            }
        }
    }

    pub fn poll_ai_engine(&mut self, ctx: &egui::Context) {
        let events = self.ai_engine.poll_events();
        for ev in events {
            match ev {
                AiEvent::AudioRecorded => {
                    self.mascot_engine.on_ai_thinking(&self.config.mascot, self.config.ai.mascot_subtitles);
                }
                AiEvent::Reply {
                    heard_user: _,
                    text,
                    actions,
                    mascot_anim,
                    new_role,
                } => {
                    if let Some(role_str) = new_role {
                        self.config.ai.character_role = role_str.clone();
                        self.mark_config_dirty();
                        self.set_status(
                            format!("Роль ИИ: {}", truncate_ellipsis(&role_str, 30)),
                            Some(4),
                        );
                    }
                    let will_speak = self.config.ai.tts_mode != 0 && self.config.ai.tts_auto_speak;
                    self.mascot_engine.on_ai_reply(
                        &self.config.mascot,
                        &text,
                        will_speak,
                        mascot_anim,
                        self.config.ai.mascot_subtitles,
                    );
                    if will_speak {
                        self.ai_engine.speak_text(
                            &text,
                            &self.config.ai,
                            self.config.output_device.clone(),
                            self.config.ai.tts_volume,
                        );
                    }
                    if !actions.is_empty() {
                        self.execute_ai_actions(actions, ctx);
                    }
                }
                AiEvent::Error(e) => {
                    self.mascot_engine.clear_ai_banner();
                    self.set_status(e, Some(5));
                }
                AiEvent::DictatedText(text) => {
                    self.send_ai_chat_message(text, ctx);
                }
                AiEvent::DictationError(e) => {
                    self.mascot_engine.clear_ai_banner();
                    self.set_status(e, Some(4));
                }
                AiEvent::SpeakingChanged(speaking) => {
                    self.mascot_engine.set_ai_speaking(speaking);
                }
                AiEvent::TtsError(e) => {
                    self.mascot_engine.set_ai_speaking(false);
                    self.set_status(e, Some(5));
                }
            }
        }

        // Отложенное мягкое закрытие приложения после команды «закрой приложение» (ждём конца озвучки прощания!)
        if let Some(requested_at) = self.pending_ai_shutdown {
            let elapsed = requested_at.elapsed();
            let min_wait = if self.config.ai.tts_mode == 0 && self.config.ai.mascot_subtitles { Duration::from_millis(2200) } else { Duration::from_millis(650) };
            let finished_speaking = !self.ai_engine.is_speaking && elapsed >= min_wait;
            if finished_speaking || elapsed >= Duration::from_secs(6) {
                self.pending_ai_shutdown = None;
                self.graceful_shutdown(ctx);
                return;
            }
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        if !self.is_sleep_mode
            && (self.ai_engine.is_thinking || self.ai_engine.is_speaking || self.ai_engine.is_dictating || self.mascot_engine.has_active_ai_banner())
        {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    pub fn execute_voice_command(&mut self, cmd: VoiceCommand, source: &str, ctx: &egui::Context) {
        match cmd {
            VoiceCommand::WakeWord => {}
            VoiceCommand::NextTrack => {
                self.step_next(false, false, ctx);
            }
            VoiceCommand::PrevTrack => {
                self.step_prev_or_restart(ctx);
                self.mascot_engine.on_voice_command(&self.config.mascot, "Назад");
            }
            VoiceCommand::PlayPause => {
                self.toggle_play_pause(ctx);
                self.mascot_engine.on_voice_command(
                    &self.config.mascot,
                    if self.is_playing { "Играй!" } else { "Пауза" },
                );
            }
            VoiceCommand::LikeTrack => {
                self.toggle_current_like();
            }
            VoiceCommand::VolUp => {
                self.adjust_volume_step(0.10);
                self.mascot_engine.on_voice_command(&self.config.mascot, "Громче");
            }
            VoiceCommand::VolDown => {
                self.adjust_volume_step(-0.10);
                self.mascot_engine.on_voice_command(&self.config.mascot, "Тише");
            }
            VoiceCommand::Mute => {
                if self.config.volume > 0.01 {
                    self.pre_mute_volume = self.config.volume;
                    self.config.volume = 0.0;
                } else {
                    self.config.volume = self.pre_mute_volume.clamp(0.1, 1.0);
                }
                let _ = self.audio_tx.send(AudioCmd::SetVolume(self.effective_audio_volume()));
                self.mark_config_dirty();
                self.mascot_engine.on_voice_command(
                    &self.config.mascot,
                    if self.config.volume <= 0.01 { "Без звука" } else { "Звук вкл" },
                );
            }
            VoiceCommand::Wave => {
                self.launch_or_shake_wave(ctx);
                self.mascot_engine.on_voice_command(&self.config.mascot, "Моя волна!");
            }
            VoiceCommand::Shuffle => {
                self.toggle_shuffle();
                self.mascot_engine.on_voice_command(&self.config.mascot, "Перемешать");
            }
        }
        self.set_status(format!("{} · {}", source, cmd.short_feedback_ru()), Some(3));
    }

    pub fn poll_voice_engine(&mut self, ctx: &egui::Context) {
        // Приостанавливаем фоновое распознавание во время озвучки ИИ (чтобы не ловил эхо)
        // и освобождаем WinMM-микрофон на время диктовки в чат с ИИ!
        let ai_takeover = self.config.ai.enabled && self.config.ai.voice_takeover;
        let ai_dictating = self.ai_engine.is_dictating;
        let ai_busy = ai_dictating || self.ai_engine.is_thinking || self.ai_engine.is_speaking;
        self.voice_engine.set_ai_takeover(ai_takeover);
        self.voice_engine.set_suspended(ai_busy, ai_dictating);
        self.voice_engine.sync_config(&self.config.voice);
        let events = self.voice_engine.poll_events();
        let mut trigger_ai_voice = false;
        for ev in events {
            match ev {
                VoiceEvent::WakeForAi { .. } => {
                    if ai_takeover && !ai_busy {
                        trigger_ai_voice = true;
                    }
                }
                VoiceEvent::ListeningChanged { listening, label, .. } => {
                    if listening && ai_takeover && !ai_busy && self.voice_engine.recording_cmd.is_none() {
                        // Если слово «Ости» поймал Windows Speech API — тоже отдаём управление ИИ!
                        trigger_ai_voice = true;
                    } else {
                        let show_b = self.config.ai.mascot_subtitles || self.config.mascot.speech_bubbles;
                        self.mascot_engine
                            .set_voice_listening(&self.config.mascot, listening, &label, show_b);
                    }
                }
                VoiceEvent::RecordingDone { msg, .. } => {
                    self.mascot_engine.set_voice_listening(&self.config.mascot, false, "", false);
                    self.set_status(msg, Some(4));
                }
                VoiceEvent::Command { cmd, source, .. } => {
                    self.execute_voice_command(cmd, source, ctx);
                }
                _ => {}
            }
        }
        if trigger_ai_voice {
            self.start_voice_ai_turn(ctx);
        }

        // Плавный Audio Ducking (приглушаем музыку до 20% при слушании, не трогая сохранённую config.volume)
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        let want_duck = (self.config.voice.ducking_enabled
            && (self.voice_engine.want_ducking || self.voice_engine.recording_cmd.is_some()))
            || (self.config.ai.tts_duck_music
                && (self.ai_engine.is_speaking || self.ai_engine.is_dictating));
        let duck_target = if want_duck { 0.20_f32 } else { 1.0_f32 };
        let duck_spd = if want_duck { 18.0_f32 } else { 6.5_f32 };
        self.voice_duck_cur += (duck_target - self.voice_duck_cur) * (1.0 - (-dt * duck_spd).exp());
        if (self.voice_duck_cur - duck_target).abs() < 0.004 {
            self.voice_duck_cur = duck_target;
        }
        if (self.voice_duck_cur - self.voice_duck_last_sent).abs() > 0.006 {
            self.voice_duck_last_sent = self.voice_duck_cur;
            let _ = self
                .audio_tx
                .send(AudioCmd::SetVolume(self.effective_audio_volume()));
            ctx.request_repaint();
        }
        // Фоновый поток будит UI сам через ui_ctx.request_repaint() при событиях —
        // частый опрос нужен только пока активно слушаем/записываем или открыта шкала микрофона в Настройках!
        let mic_meter_visible = !self.is_sleep_mode
            && self.active_tab == LeftTab::Settings
            && self.settings_tab == 2
            && self.config.voice.enabled;
        if self.voice_engine.is_listening || self.voice_engine.recording_cmd.is_some() {
            ctx.request_repaint_after(Duration::from_millis(32));
        } else if mic_meter_visible && self.voice_engine.mic_level > 0.005 {
            ctx.request_repaint_after(Duration::from_millis(65));
        }
    }

    pub fn mascot_eq_bands(&self) -> [f32; 3] {
        if !self.is_playing {
            return [0.0, 0.0, 0.0];
        }
        let fft_sum: f32 = self.smooth_fft.iter().copied().sum();
        if fft_sum > 0.05 {
            let low = ((self.smooth_fft[0] + self.smooth_fft[1] + self.smooth_fft[2] + self.smooth_fft[3]) * 0.25).clamp(0.0, 1.0);
            let mut mid = 0.0_f32;
            for i in 4..13 {
                mid += self.smooth_fft[i];
            }
            mid = (mid / 9.0).clamp(0.0, 1.0);
            let mut high = 0.0_f32;
            for i in 13..FFT_BANDS {
                high += self.smooth_fft[i];
            }
            high = (high / (FFT_BANDS - 13) as f32).clamp(0.0, 1.0);
            [low, mid, high]
        } else {
            let b = self.smooth_beat.clamp(0.0, 1.0);
            let sub = self.smooth_sub_bass.clamp(0.0, 1.0);
            [sub.max(b), (b * 0.82).clamp(0.0, 1.0), (b * 0.62).clamp(0.0, 1.0)]
        }
    }

    pub fn render_desktop_mascot_viewport(&mut self, ctx: &egui::Context) {
        if !self.config.mascot.enabled || !self.config.mascot.desktop_mode {
            self.mascot_engine.reset_desktop_viewport();
            return;
        }
        let can_like = self.can_like_current();
        let cur_pos = self.current_pos;
        let snap = self.current_track.as_ref().map(|t| MascotTrackSnapshot {
            title: t.title.clone(),
            artist: t.artist.clone(),
            liked: t.liked,
            can_like,
            provider_rgb: t.provider.badge_rgb(),
            progress: (cur_pos / t.duration_sec.max(1.0)).clamp(0.0, 1.0),
        });
        let beat = if self.config.mascot.beat_reactive { self.smooth_beat } else { 0.0 };
        let sub_bass = if self.config.mascot.beat_reactive { self.smooth_sub_bass } else { 0.0 };
        let eq3 = self.mascot_eq_bands();
        let total_plays = self.listening_stats.events.len();
        let prev_frac = self.config.mascot.desktop_x_frac;
        let acts = self.mascot_engine.render_desktop_viewport(
            ctx,
            &mut self.config.mascot,
            self.is_playing,
            beat,
            sub_bass,
            eq3,
            snap,
            total_plays,
        );
        if acts.config_changed || (self.config.mascot.desktop_x_frac - prev_frac).abs() > 0.02 {
            self.mark_config_dirty();
        }
        if acts.toggle_play {
            self.toggle_play_pause(ctx);
        }
        if acts.next_track {
            self.step_next(false, false, ctx);
        }
        if acts.prev_track {
            self.step_prev_or_restart(ctx);
        }
        if acts.toggle_like {
            self.toggle_current_like();
        }
        if acts.wake_app {
            if self.is_sleep_mode {
                self.wake_from_sleep(ctx);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        if acts.open_editor {
            let pid = self.config.mascot.pack_id.clone();
            if let Err(e) = self.mascot_editor.open_pack(ctx, &pid) {
                self.set_status(e, Some(4));
            }
        }
        if acts.open_ai_chat {
            self.ai_chat_open = true;
        }
        if acts.disable_desktop_mode {
            self.config.mascot.desktop_mode = false;
            self.mark_config_dirty();
            self.set_status("Ости убрана с рабочего стола", Some(3));
        }
    }
}

impl eframe::App for OstinatoApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl_ctx) = gl {
            if let Ok(mut bh) = self.black_hole_gl.lock() {
                bh.destroy(gl_ctx);
            }
        }
        self.bh_fbo_tex = None;
        self.bh_noise_tex = None;
        dismiss_sleep_toast();
        if let Some(sb) = self.active_stream_buf.take() {
            sb.cancel();
        }
        cancel_ytm_prefetch();
        self.cancel_ytm_browser_login();
        self.cancel_sc_browser_login();
        self.save_session_snapshot();
        self.config.save();
        self.flush_pending_saves(true);
        let _ = self.discord_tx.send(DiscordCmd::Clear);
        self.voice_engine.shutdown();
        self.ai_engine.shutdown();
        let _ = self.audio_tx.send(AudioCmd::Stop);
        self._tray_icon.take();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        set_ui_playing_state(self.is_playing);
        if get_main_hwnd() == 0 {
            capture_own_hwnd();
        }
        if self.start_minimized_pending {
            self.start_minimized_pending = false;
            self.is_sleep_mode = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            force_hide_window_win32();
        }
        while let Ok(smtc_ev) = self.smtc_rx.try_recv() {
            match smtc_ev {
                SmtcEvent::Play => {
                    if !self.is_playing {
                        self.toggle_play_pause(ctx);
                    }
                }
                SmtcEvent::Pause => {
                    if self.is_playing {
                        self.toggle_play_pause(ctx);
                    }
                }
                SmtcEvent::Toggle => self.toggle_play_pause(ctx),
                SmtcEvent::Next => self.step_next(false, false, ctx),
                SmtcEvent::Prev => self.step_prev_or_restart(ctx),
                SmtcEvent::Stop => {
                    if self.is_playing {
                        self.toggle_play_pause(ctx);
                    }
                    self.commit_seek(0.0);
                }
                SmtcEvent::Seek(sec) => self.commit_seek(sec),
            }
        }
        let theme_init_id = egui::Id::new("os_theme_applied_v1");
        if !ctx.data(|d| d.get_temp::<bool>(theme_init_id).unwrap_or(false)) {
            setup_ostinato_theme(ctx);
            ctx.data_mut(|d| d.insert_temp(theme_init_id, true));
        }
        image_lru_begin_frame();
        let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let screen_sz = ctx.screen_rect().size();

        while self.tray_wake_rx.try_recv().is_ok() { self.wake_from_sleep(ctx); }
        while let Ok((hk_id, pressed)) = self.hk_rx.try_recv() {
            if let Some(&act) = self.hotkey_map.get(&hk_id) {
                if act == BindAction::VoicePtt {
                    if pressed {
                        if self.config.ai.enabled && self.config.ai.voice_takeover {
                            self.start_voice_ai_turn(ctx);
                        } else if self.config.voice.enabled {
                            self.voice_engine.trigger_tap_listen();
                        }
                    }
                } else if pressed {
                    match act {
                        BindAction::PlayPause => self.toggle_play_pause(ctx),
                        BindAction::Next => self.step_next(false, false, ctx),
                        BindAction::Prev => self.step_prev_or_restart(ctx),
                        BindAction::Like => self.toggle_current_like(),
                        BindAction::ShakeWave => self.launch_or_shake_wave(ctx),
                        BindAction::Sleep => self.toggle_sleep_mode(ctx),
                        BindAction::ToggleShuffle => self.toggle_shuffle(),
                        BindAction::CycleRepeat => self.cycle_repeat(),
                        BindAction::VolUp => self.adjust_volume_step(0.05),
                        BindAction::VolDown => self.adjust_volume_step(-0.05),
                        BindAction::VoicePtt => {}
                    }
                }
            }
        }

        while let Ok(msg) = self.api_rx.try_recv() {
            match msg {
                ApiMsg::InitDone { uid, playlists, liked_albums, liked_artists, liked_ids, initial_tracks } => {
                    self.unliked_album_ids.clear();
                    self.ym_uid = Some(uid);
                    self.ym_cloud_playlists = playlists;
                    self.liked_albums = liked_albums;
                    self.ym_liked_artists = liked_artists;
                    self.rebuild_liked_artists();
                    self.rebuild_combined_playlists();
                    self.liked_ids = liked_ids;
                    self.liked_tracks = initial_tracks.clone();
                    self.rebuild_visible_likes();
                    self.sync_status.clear();
                    if self.current_track.is_none() && !initial_tracks.is_empty() {
                        self.current_track = initial_tracks.first().cloned();
                        self.active_pool = initial_tracks;
                        self.active_pool_is_ym_likes = true;
                        self.current_pool_idx = Some(0);
                        self.rebuild_shuffle_order();
                    } else if self.playback_ctx == PlaybackContext::Wave && self.wave_buffer.is_empty() {
                        self.refill_wave_if_low(false, ctx);
                    } else if self.active_pool.is_empty() && !self.visible_likes.is_empty() {
                        let cur_idx = self
                            .current_track
                            .as_ref()
                            .and_then(|c| self.visible_likes.iter().position(|t| t.id == c.id));
                        self.active_pool = self.visible_likes.clone();
                        self.active_pool_is_ym_likes = true;
                        self.current_pool_idx = cur_idx;
                        self.rebuild_shuffle_order();
                    }
                }
                ApiMsg::LikesChunkAppended { tracks } => {
                    for t in &tracks {
                        if !self.liked_tracks.iter().any(|x| x.id == t.id) {
                            self.liked_tracks.push(t.clone());
                        }
                    }
                    self.rebuild_visible_likes();
                    if self.active_pool_is_ym_likes && self.playback_ctx == PlaybackContext::Playlist {
                        let old_len = self.active_pool.len();
                        for t in tracks {
                            if !self.active_pool.iter().any(|x| x.id == t.id) {
                                self.active_pool.push(t);
                            }
                        }
                        let new_len = self.active_pool.len();
                        if new_len > old_len {
                            if self.shuffle_order.len() == old_len {
                                self.shuffle_order.extend(old_len..new_len);
                                if self.config.shuffle {
                                    let tail_start = (self.shuffle_ptr + 1).min(self.shuffle_order.len());
                                    let mut rng = rand::thread_rng();
                                    self.shuffle_order[tail_start..].shuffle(&mut rng);
                                }
                            } else {
                                self.rebuild_shuffle_order();
                            }
                        }
                    }
                }
                ApiMsg::YtmInitDone { account_name, playlists, liked_tracks, liked_artists } => {
                    self.ytm_connected = true;
                    if let Some(nm) = account_name {
                        if self.config.ytm_account_name != nm {
                            self.config.ytm_account_name = nm.clone();
                            self.mark_config_dirty();
                        }
                        self.ytm_account_name = Some(nm);
                    }
                    self.ytm_playlists = playlists;
                    self.ytm_liked_tracks = liked_tracks.clone();
                    self.ytm_liked_artists = liked_artists;
                    self.rebuild_liked_artists();
                    self.rebuild_combined_playlists();
                    self.rebuild_visible_likes();
                    self.sync_status.clear();
                    self.prefetch_ytm_slice(&self.ytm_liked_tracks);
                    if self.current_track.is_none() && !liked_tracks.is_empty() {
                        self.current_track = liked_tracks.first().cloned();
                        self.active_pool = liked_tracks;
                        self.current_pool_idx = Some(0);
                        self.rebuild_shuffle_order();
                    } else if self.playback_ctx != PlaybackContext::Wave && self.active_pool.is_empty() && !self.visible_likes.is_empty() {
                        let cur_idx = self
                            .current_track
                            .as_ref()
                            .and_then(|c| self.visible_likes.iter().position(|t| t.id == c.id));
                        self.active_pool = self.visible_likes.clone();
                        self.current_pool_idx = cur_idx;
                        self.rebuild_shuffle_order();
                    }
                }
                ApiMsg::YtmVerifyResult(res) => {
                    self.oobe_busy = false;
                    match res {
                        Ok(name) => {
                            let clean = clean_cookie_header(&self.ytm_cookie_input);
                            self.config.ytm_cookie = clean.clone();
                            self.config.ytm_account_name = name.clone();
                            self.ytm_cookie_input = clean;
                            self.config_dirty_at = None;
                            self.config.save();
                            self.ytm_connected = true;
                            self.ytm_account_name = Some(name.clone());
                            self.oobe_status = format!("Подключено: {}", name);
                            self.set_status(format!("YouTube Music: {}", name), Some(4));
                            self.trigger_ytm_init(ctx.clone());
                        }
                        Err(e) => {
                            self.oobe_status = e.clone();
                            self.set_status(format!("YTM: {}", e), Some(6));
                        }
                    }
                }
                ApiMsg::YtmBrowserLoginDone(res) => {
                    self.ytm_login_cancel = None;
                    self.oobe_busy = false;
                    match res {
                        Ok((name, cookie)) => {
                            self.config.ytm_cookie = cookie.clone();
                            self.config.ytm_account_name = name.clone();
                            self.ytm_cookie_input = cookie;
                            self.config_dirty_at = None;
                            self.config.save();
                            self.ytm_connected = true;
                            self.ytm_account_name = Some(name.clone());
                            self.oobe_status = format!("Подключено: {}", name);
                            self.set_status(format!("YouTube Music: {}", name), Some(4));
                            self.trigger_ytm_init(ctx.clone());
                            if self.screen == AppScreen::Onboarding && self.oobe_stage == OobeStage::SetupYouTubeMusic {
                                self.oobe_stage = OobeStage::SelectProvider;
                                self.oobe_stage_at = Instant::now();
                            }
                        }
                        Err(e) => {
                            self.oobe_status = e.clone();
                            self.set_status(format!("YTM: {}", e), Some(6));
                        }
                    }
                }
                ApiMsg::ScInitDone { uid, username, playlists, liked_tracks, liked_artists } => {
                    self.sc_connected = true;
                    self.sc_uid = Some(uid);
                    if self.config.sc_uid != uid || self.config.sc_account_name != username {
                        self.config.sc_uid = uid;
                        self.config.sc_account_name = username.clone();
                        self.mark_config_dirty();
                    }
                    self.sc_account_name = Some(username);
                    self.sc_playlists = playlists;
                    self.sc_cloud_liked_tracks = liked_tracks.clone();
                    self.sc_liked_artists = liked_artists;
                    self.rebuild_liked_artists();
                    self.rebuild_combined_playlists();
                    self.rebuild_visible_likes();
                    self.sync_status.clear();
                    self.prefetch_ytm_slice(&self.sc_cloud_liked_tracks);
                    if self.current_track.is_none() && !liked_tracks.is_empty() {
                        self.current_track = liked_tracks.first().cloned();
                        self.active_pool = liked_tracks;
                        self.current_pool_idx = Some(0);
                        self.rebuild_shuffle_order();
                    }
                }
                ApiMsg::ScVerifyResult(res) => {
                    self.oobe_busy = false;
                    match res {
                        Ok((uid, name, clean_tok)) => {
                            self.config.sc_oauth_token = clean_tok.clone();
                            self.config.sc_uid = uid;
                            self.config.sc_account_name = name.clone();
                            self.sc_token_input = clean_tok;
                            self.config_dirty_at = None;
                            self.config.save();
                            self.sc_connected = true;
                            self.sc_uid = Some(uid);
                            self.sc_account_name = Some(name.clone());
                            self.oobe_status = format!("Подключено: {}", name);
                            self.set_status(format!("SoundCloud: {}", name), Some(4));
                            self.trigger_sc_init(ctx.clone());
                            if self.screen == AppScreen::Onboarding && self.oobe_stage == OobeStage::SetupSoundCloud {
                                self.oobe_stage = OobeStage::SelectProvider;
                                self.oobe_stage_at = Instant::now();
                            }
                        }
                        Err(e) => {
                            self.oobe_status = e.clone();
                            self.set_status(format!("SC: {}", e), Some(6));
                        }
                    }
                }
                ApiMsg::ScBrowserLoginDone(res) => {
                    self.sc_login_cancel = None;
                    self.oobe_busy = false;
                    match res {
                        Ok((uid, name, token)) => {
                            self.config.sc_oauth_token = token.clone();
                            self.config.sc_uid = uid;
                            self.config.sc_account_name = name.clone();
                            self.sc_token_input = token;
                            self.config_dirty_at = None;
                            self.config.save();
                            self.sc_connected = true;
                            self.sc_uid = Some(uid);
                            self.sc_account_name = Some(name.clone());
                            self.oobe_status = format!("Подключено: {}", name);
                            self.set_status(format!("SoundCloud: {}", name), Some(4));
                            self.trigger_sc_init(ctx.clone());
                            if self.screen == AppScreen::Onboarding && self.oobe_stage == OobeStage::SetupSoundCloud {
                                self.oobe_stage = OobeStage::SelectProvider;
                                self.oobe_stage_at = Instant::now();
                            }
                        }
                        Err(e) => {
                            self.oobe_status = e.clone();
                            self.set_status(format!("SC: {}", e), Some(6));
                        }
                    }
                }

                ApiMsg::PlaylistLoaded { seq, tracks } => {
                    if seq == self.collection_seq {
                        self.prefetch_ytm_slice(&tracks);
                        self.playlist_tracks = tracks;
                        self.sync_status.clear();
                    }
                }
                ApiMsg::SearchDone { seq, artists, albums, tracks } => {
                    if seq == self.search_seq {
                        self.prefetch_ytm_slice(&tracks);
                        self.search_artists = artists; self.search_albums = albums;
                        self.last_search_tracks = tracks.clone(); self.last_search_header = self.search_header.clone();
                        self.search_tracks = tracks; self.sync_status.clear();
                    }
                }
                ApiMsg::ArtistLoaded { seq, profile } => {
                    if seq == self.artist_seq {
                        self.prefetch_ytm_slice(&profile.popular_tracks);
                        self.artist_loading = false;
                        self.viewing_sublist = true;
                        self.search_header = format!("Популярные треки: {}", profile.name);
                        self.search_tracks = profile.popular_tracks.clone();
                        self.viewing_artist = Some(Arc::new(profile));
                        self.sync_status.clear();
                    }
                }
                ApiMsg::WaveBatchReady { seq, tracks, batch_id, replace_and_play, step_next_immediately } => {
                    if seq != self.wave_seq {
                        continue;
                    }
                    self.wave_loading = false; self.wave_loading_since = None; self.sync_status.clear();
                    if let Some(bid) = batch_id { self.wave_batch_id = Some(bid); }
                    if replace_and_play { self.wave_buffer.clear(); }
                    let mut fresh = 0;
                    for t in &tracks {
                        let is_cur = self.current_track.as_ref().map(|c| c.id == t.id).unwrap_or(false);
                        if !is_cur && !self.wave_seen_ids.contains(&t.id) && !self.wave_buffer.iter().any(|x| x.id == t.id) {
                            self.wave_buffer.push_back(t.clone()); fresh += 1;
                        }
                    }
                    if fresh == 0 {
                        for t in tracks {
                            if !self.current_track.as_ref().map(|c| c.id == t.id).unwrap_or(false) && !self.wave_buffer.iter().any(|x| x.id == t.id) {
                                self.wave_buffer.push_back(t);
                            }
                        }
                    }
                    if replace_and_play || step_next_immediately {
                        if let Some(first) = self.wave_buffer.pop_front() {
                            self.playback_ctx = PlaybackContext::Wave;
                            self.play_track_direct(first, true, false, ctx);
                            self.prefetch_ytm_upcoming();
                        } else {
                            self.set_status("Поток не вернул новых треков — попробуйте ещё раз", Some(4));
                        }
                    } else {
                        self.prefetch_ytm_upcoming();
                    }
                }
                ApiMsg::AudioReady { seq, track, bytes, crossfade } => {
                    if seq == self.play_seq.load(Ordering::SeqCst) {
                        if let Some(t0) = self.track_load_started_at.take() {
                            let ms = t0.elapsed().as_millis() as u64;
                            self.last_ttfs_ms = Some(ms);
                            dev_log("PLAY", format!("READY (full buffer) in {}ms [{}] {}", ms, track.provider.short_tag(), track.title));
                        }
                        self.active_stream_buf = None;
                        let dur = track.duration_sec;
                        let cached_p = if self.is_anticensor_active_for(&track) { None } else { cached_audio_path(&track.id) };
                        self.sync_status.clear();
                        self.maybe_show_sleep_toast(&track, false);
                        self.current_track = Some(track);
                        self.consecutive_track_errors = 0;
                        self.track_audio_loaded = true; self.is_playing = true;
                        self.sync_discord_presence();
                        if let Some(path) = cached_p {
                            drop(bytes);
                            let _ = self.audio_tx.send(AudioCmd::LoadFile { seq, path, duration: dur, vol: self.effective_audio_volume(), crossfade });
                        } else {
                            let _ = self.audio_tx.send(AudioCmd::LoadBytes { seq, bytes, duration: dur, vol: self.effective_audio_volume(), crossfade });
                        }
                        if let Some(rs) = self.pending_restore_seek.take() {
                            self.commit_seek(rs);
                        }
                        self.pending_ws_trim = true;
                        self.prefetch_ytm_upcoming();
                        if self.is_sleep_mode { deep_trim_memory(); }
                    }
                }
                ApiMsg::StreamReady { seq, track, buffer, ext_hint, crossfade } => {
                    if seq == self.play_seq.load(Ordering::SeqCst) {
                        if let Some(t0) = self.track_load_started_at.take() {
                            let ms = t0.elapsed().as_millis() as u64;
                            self.last_ttfs_ms = Some(ms);
                            dev_log("PLAY", format!("STREAM READY in {}ms [{}] {} (ext={:?})", ms, track.provider.short_tag(), track.title, ext_hint));
                        }
                        let dur = track.duration_sec;
                        self.sync_status.clear();
                        self.maybe_show_sleep_toast(&track, false);
                        self.current_track = Some(track);
                        self.consecutive_track_errors = 0;
                        self.track_audio_loaded = true; self.is_playing = true;
                        self.sync_discord_presence();
                        let _ = self.audio_tx.send(AudioCmd::LoadStream {
                            seq,
                            buffer,
                            ext_hint,
                            duration: dur,
                            vol: self.effective_audio_volume(),
                            crossfade,
                        });
                        if let Some(rs) = self.pending_restore_seek.take() {
                            self.commit_seek(rs);
                        }
                        self.pending_ws_trim = true;
                        self.prefetch_ytm_upcoming();
                        if self.is_sleep_mode { deep_trim_memory(); }
                    }
                }

                ApiMsg::PreloadReady { track_id, bytes } => {
                    if !bytes.is_empty() {
                        self.preloaded_audio = Some((track_id, bytes));
                    }
                    self.preloading_track_id = None;
                    self.pending_ws_trim = true;
                }
                ApiMsg::LyricsReady { track_id, synced, lines } => {
                    if self.lyrics_track_id.as_deref() == Some(track_id.as_str()) {
                        self.lyrics_loading = false; self.lyrics_synced = synced; self.lyrics_lines = lines;
                    }
                }
                ApiMsg::ExportDone(msg) => { self.set_status(msg, Some(4)); self.refresh_local_folder(ctx.clone()); }
                ApiMsg::PlaylistCreated { entry, pending_track } => {
                    let src = entry.source.clone();
                    match &src {
                        PlaylistSource::UserPlaylist { .. } => self.ym_cloud_playlists.insert(0, entry),
                        PlaylistSource::YtmPlaylist { .. } => self.ytm_playlists.insert(0, entry),
                        _ => {}
                    }
                    self.rebuild_combined_playlists();
                    self.set_status("Плейлист создан", Some(3));
                    if let Some(tr) = pending_track {
                        self.add_track_to_platform_playlist(src, tr, ctx);
                    }
                }
                ApiMsg::PlaylistDeleted { source } => {
                    let ckey = Self::playlist_cover_key(&source);
                    if self.config.custom_covers.contains_key(&ckey) {
                        self.reset_custom_cover(&ckey, ctx);
                    }
                    self.ym_cloud_playlists.retain(|p| p.source != source);
                    self.ytm_playlists.retain(|p| p.source != source);
                    self.rebuild_combined_playlists();
                    if self.collection_source.as_ref() == Some(&source) {
                        self.viewing_collection = false;
                        self.collection_source = None;
                        self.collection_mix_id = None;
                    }
                    self.set_status("Плейлист удалён", Some(3));
                }
                ApiMsg::PlaylistRenamed { source, new_title } => {
                    for list in [&mut self.ym_cloud_playlists, &mut self.ytm_playlists] {
                        for p in list.iter_mut() {
                            if p.source == source {
                                p.title = new_title.clone();
                                match &mut p.source {
                                    PlaylistSource::UserPlaylist { title, .. } => *title = new_title.clone(),
                                    PlaylistSource::YtmPlaylist { title, .. } => *title = new_title.clone(),
                                    _ => {}
                                }
                            }
                        }
                    }
                    if self.collection_source.as_ref() == Some(&source) {
                        self.collection_title = new_title.clone();
                        if let Some(cs) = &mut self.collection_source {
                            match cs {
                                PlaylistSource::UserPlaylist { title, .. } => *title = new_title.clone(),
                                PlaylistSource::YtmPlaylist { title, .. } => *title = new_title.clone(),
                                _ => {}
                            }
                        }
                    }
                    self.rebuild_combined_playlists();
                    self.set_status(format!("Переименовано: «{}»", new_title), Some(4));
                }
                ApiMsg::PlaylistCoverUploaded { status } => {
                    self.set_status(status, Some(4));
                }
                ApiMsg::CoverProcessed { cover_key, path, uri, bytes, ym_upload_kind } => {
                    ctx.include_bytes(uri.clone(), bytes.clone());
                    self.custom_cover_uris.insert(cover_key.clone(), uri.clone());
                    self.config.custom_covers.insert(cover_key.clone(), path);
                    self.config.save();
                    self.rebuild_combined_playlists();
                    if self.viewing_collection {
                        let cur_key = self
                            .collection_source
                            .as_ref()
                            .map(Self::playlist_cover_key)
                            .or_else(|| self.collection_album_id.as_deref().map(Self::album_cover_key));
                        if cur_key.as_deref() == Some(cover_key.as_str()) {
                            self.collection_cover = Some(uri);
                        }
                    }
                    self.set_status("Обложка обновлена", Some(4));
                    if let (Some(kind), Some(uid)) = (ym_upload_kind, self.ym_uid) {
                        let tok = self.config.token.clone();
                        if !tok.trim().is_empty() {
                            let tx = self.api_tx.clone();
                            let ctx_c = ctx.clone();
                            thread::spawn(move || {
                                match upload_ym_playlist_cover(&tok, uid, kind, &bytes) {
                                    Ok(()) => {
                                        let _ = tx.send(ApiMsg::PlaylistCoverUploaded {
                                            status: "Обложка обновлена в Яндекс Музыке".into(),
                                        });
                                    }
                                    Err(e) => {
                                        let _ = tx.send(ApiMsg::PlaylistCoverUploaded {
                                            status: format!("Обложка сохранена локально ({})", e),
                                        });
                                    }
                                }
                                ctx_c.request_repaint();
                            });
                        }
                    }
                }
                ApiMsg::LocalTracksScanned(tracks) => {
                    self.local_tracks = tracks;
                    if self.sync_status.starts_with("Сканирование") {
                        self.sync_status.clear();
                    }
                }
                ApiMsg::ChameleonColorsReady { cover_key, neon, bright, deep } => {
                    if self.chameleon_cache.len() >= 64 {
                        if let Some(old_k) = self.chameleon_cache.keys().next().cloned() {
                            self.chameleon_cache.remove(&old_k);
                        }
                    }
                    self.chameleon_cache.insert(cover_key.clone(), (neon, bright, deep));
                    if self.config.chameleon_mode && self.chameleon_cover_id.as_deref() == Some(cover_key.as_str()) {
                        self.chameleon_target = Some((neon, bright, deep));
                        self.chameleon_animating = true;
                    }
                }
                ApiMsg::PlaylistTrackOpDone { status, reload_source } => {
                    self.set_status(status, Some(4));
                    if let Some(src) = reload_source {
                        if let Some(idx) = self.playlists.iter().position(|p| p.source == src) {
                            self.select_playlist(idx, ctx);
                        }
                    }
                }
                ApiMsg::UpdateAvailable(info) => {
                    self.update_checking = false;
                    self.update_status = format!("Доступна версия {}", info.version);
                    self.update_available = Some(info);
                }
                ApiMsg::UpdateUpToDate => {
                    self.update_checking = false;
                    self.update_status = format!("Установлена актуальная версия v{}", env!("CARGO_PKG_VERSION"));
                }
                ApiMsg::UpdateReadyToRestart(ver) => {
                    self.update_installing = false;
                    self.update_status = format!("Обновлено до {}, перезапуск...", ver);
                    self.sync_status = format!("Перезапуск {}...", ver);
                    if let Ok(exe) = std::env::current_exe() {
                        self.flush_pending_saves(true);
                        let _ = self.discord_tx.send(DiscordCmd::Clear);
                        let _ = self.audio_tx.send(AudioCmd::Stop);
                        self._tray_icon.take();
                        let _ = std::process::Command::new(exe).spawn();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                ApiMsg::UpdateFailed(e) => {
                    self.update_checking = false;
                    self.update_installing = false;
                    self.update_status = e.clone();
                    self.set_status(format!("Обновление: {}", e), Some(6));
                }
                ApiMsg::AudioLoadError { seq, msg } => {
                    if seq == self.play_seq.load(Ordering::SeqCst) {
                        let ms = self.track_load_started_at.take().map(|t| t.elapsed().as_millis()).unwrap_or(0);
                        dev_log("PLAY", format!("LOAD ERROR after {}ms: {}", ms, msg));
                        self.active_stream_buf = None;
                        self.is_playing = false;
                        self.track_audio_loaded = false;
                        self.consecutive_track_errors = self.consecutive_track_errors.saturating_add(1);
                        self.sync_discord_presence();
                        self.set_status(format!("Аудио: {}", msg), Some(6));
                        if (self.playback_ctx == PlaybackContext::Wave || self.is_sleep_mode)
                            && self.consecutive_track_errors < 3
                        {
                            self.set_status("Трек недоступен — пропуск...", Some(3));
                            self.step_next(false, false, ctx);
                        }
                    }
                }
                ApiMsg::AiQueueReady {
                    source_label,
                    tracks,
                    status_msg,
                    open_search_header,
                } => {
                    if !tracks.is_empty() {
                        if let Some(hdr) = open_search_header {
                            self.viewing_sublist = true;
                            self.viewing_artist = None;
                            self.artist_loading = false;
                            self.search_header = hdr;
                            self.search_tracks = tracks.clone();
                        }
                        self.set_playback_source(source_label);
                        self.start_track_from_pool(tracks, 0, PlaybackContext::SearchOrArtist, ctx);
                        self.set_status(status_msg, Some(4));
                    }
                }
                ApiMsg::StatsCardCopied(res) => match res {
                    Ok(msg) => self.set_status(msg, Some(4)),
                    Err(e) => self.set_status(e, Some(5)),
                },
                ApiMsg::AntiCensorCommunitySynced { result, silent } => {
                    self.anticensor_syncing = false;
                    match result {
                        Ok(Some(db)) => {
                            let n = db.tracks.len();
                            self.anticensor.apply_community_db(db);
                            self.preload_checked_id = None;
                            self.anticensor_sync_status = format!("Общая база обновлена: {} тр.", n);
                            if !silent {
                                self.set_status(format!("Anti-Censor: загружено {} треков", n), Some(4));
                            }
                        }
                        Ok(None) => {
                            if !silent {
                                self.anticensor_sync_status = "Общая база пока не опубликована".into();
                                self.set_status("Общая база Anti-Censor ещё не залита на GitHub", Some(4));
                            }
                        }
                        Err(e) => {
                            if !silent {
                                self.anticensor_sync_status = format!("Ошибка: {}", e);
                                self.set_status(format!("Anti-Censor БД: {}", e), Some(5));
                            }
                        }
                    }
                }
                ApiMsg::AntiCensorResolved {
                    orig_id,
                    orig_artist,
                    orig_title,
                    rep_provider,
                    rep_id,
                    label,
                } => {
                    self.anticensor.save_resolved_replacement(
                        &orig_id,
                        &orig_artist,
                        &orig_title,
                        &rep_provider,
                        &rep_id,
                    );
                    if self.current_track.as_ref().map(|t| t.id == orig_id).unwrap_or(false) {
                        self.anticensor_active_source = Some((orig_id, label.clone()));
                        self.set_status(format!("Anti-Censor · {}", label), Some(4));
                    }
                }
                ApiMsg::YtLinkResolved { result, autoplay } => {
                    self.yt_link_busy = false;
                    match result {
                        Ok(tr) => {
                            self.yt_link_error.clear();
                            self.yt_link_result = Some(tr.clone());
                            self.prefetch_ytm_slice(std::slice::from_ref(&tr));
                            if autoplay {
                                self.yt_link_modal_open = false;
                                self.yt_link_input.clear();
                                self.set_playback_source("YouTube · Видео");
                                self.set_status(format!("YouTube: {}", truncate_ellipsis(&tr.title, 30)), Some(4));
                                self.start_track_from_pool(vec![tr], 0, PlaybackContext::SearchOrArtist, ctx);
                            } else {
                                self.search_provider = TrackProvider::YouTubeMusic;
                                self.search_artists.clear();
                                self.search_albums.clear();
                                self.search_header = format!("Видео с YouTube: {}", tr.title);
                                self.search_tracks = vec![tr.clone()];
                                self.last_search_tracks = vec![tr];
                                self.last_search_header = self.search_header.clone();
                                self.set_status("Видео с YouTube добавлено как трек", Some(4));
                            }
                        }
                        Err(e) => {
                            self.yt_link_error = e.clone();
                            self.set_status(format!("YouTube: {}", e), Some(6));
                        }
                    }
                },
                ApiMsg::Error(e) => {
                    self.wave_loading = false;
                    self.wave_loading_since = None;
                    self.lyrics_loading = false;
                    self.artist_loading = false;
                    self.set_status(format!("API: {}", e), Some(7));
                }
                #[allow(unreachable_patterns)]
                _ => {}

            }

        }
        let is_dragging_seek = ctx.data(|d| {
            d.get_temp::<bool>(egui::Id::new("seek_dragging")).unwrap_or(false)
                || d.get_temp::<bool>(egui::Id::new("dock_seek_dragging")).unwrap_or(false)
        });
        let seek_busy = is_dragging_seek;

        if let Some((err_seq, aerr)) = self.audio_state.take_error() {
            if err_seq == 0 || err_seq == self.play_seq.load(Ordering::SeqCst) {
                dev_log("AUDIO", format!("ENGINE ERROR: {}", aerr));
                self.active_stream_buf = None;
                self.is_playing = false;
                self.track_audio_loaded = false;
                self.sync_discord_presence();
                self.set_status(format!("Аудио: {}", aerr), Some(6));
            }
        }

        let fin_seq = self.audio_state.finished_seq.swap(0, Ordering::SeqCst);
        if fin_seq != 0 && fin_seq == self.play_seq.load(Ordering::SeqCst) && !seek_busy {
            self.step_next(true, false, ctx);
        }

        if let Some(until) = self.sync_status_until {
            if Instant::now() >= until {
                self.sync_status.clear();
                self.sync_status_until = None;
            }
        }

        if self.is_playing {
            let det_dur = self.audio_state.read_detected_duration();
            if det_dur > 5.0 {
                let mut updated_id: Option<String> = None;
                if let Some(cur) = self.current_track.as_mut() {
                    if (cur.duration_sec - det_dur).abs() > 2.5 {
                        cur.duration_sec = det_dur;
                        updated_id = Some(cur.id.clone());
                    }
                }
                if let Some(uid_tr) = updated_id {
                    for list in [&mut self.active_pool, &mut self.playlist_tracks, &mut self.visible_likes] {
                        for item in list.iter_mut() {
                            if item.id == uid_tr { item.duration_sec = det_dur; }
                        }
                    }
                    for item in self.history.iter_mut() {
                        if item.id == uid_tr { item.duration_sec = det_dur; }
                    }
                    self.sync_discord_presence();
                }
            }
            let spd = self.active_vibe.speed.clamp(0.65, 1.45);
            if !seek_busy {
                let audio_pos = self.audio_state.interpolated_pos();
                if let Some((target, at)) = self.seek_lock {
                    let expected = target + at.elapsed().as_secs_f32() * spd;
                    let max_dur = self.current_track.as_ref().map(|t| t.duration_sec).unwrap_or(expected + 1.0);
                    if (audio_pos - expected).abs() < 1.25 || at.elapsed() >= Duration::from_millis(520) {
                        self.seek_lock = None;
                        self.current_pos = audio_pos;
                    } else {
                        self.current_pos = expected.min(max_dur);
                    }
                } else {
                    self.current_pos = audio_pos;
                }
            }
            self.maybe_preload_next(ctx);
            let cur_seq = self.play_seq.load(Ordering::SeqCst);
            if cur_seq != 0 && self.stats_recorded_seq != cur_seq {
                if let Some(cur) = self.current_track.as_ref() {
                    let dur = cur.duration_sec.max(1.0);
                    let stat_threshold = (dur * 0.45).min(25.0).max(8.0);
                    if self.current_pos >= stat_threshold {
                        self.stats_recorded_seq = cur_seq;
                        self.listening_stats.record_play(cur);
                    }
                }
            }
            if self.config.crossfade && !is_dragging_seek && self.seek_lock.is_none() {
                let cf_trigger_id = self.current_track.as_ref().and_then(|cur| {
                    let rem = cur.duration_sec - self.current_pos;
                    let cf_window = 2.4 * spd;
                    if cur.duration_sec > 15.0
                        && rem <= cf_window
                        && rem > 0.35
                        && self.crossfade_triggered_for.as_deref() != Some(cur.id.as_str())
                        && self.peek_upcoming_track_ref().is_some()
                    {
                        Some(cur.id.clone())
                    } else {
                        None
                    }
                });
                if let Some(cf_id) = cf_trigger_id {
                    self.crossfade_triggered_for = Some(cf_id);
                    self.step_next(true, true, ctx);
                }
            }
        }

        if self.screen == AppScreen::MainPlayer && self.rebinding_action.is_none() {
            let (mouse_back, mouse_fwd) = ctx.input(|i| {
                let b = i.pointer.button_pressed(egui::PointerButton::Extra1)
                    || (i.modifiers.alt && !i.modifiers.ctrl && i.key_pressed(egui::Key::ArrowLeft));
                let f = i.pointer.button_pressed(egui::PointerButton::Extra2)
                    || (i.modifiers.alt && !i.modifiers.ctrl && i.key_pressed(egui::Key::ArrowRight));
                (b, f)
            });
            if mouse_back {
                self.navigate_back(ctx);
            } else if mouse_fwd {
                self.navigate_forward(ctx);
            }
        }

        self.handle_local_shortcuts(ctx);
        if let Some(at) = self.gif_quality_reload_at {
            if at.elapsed() >= Duration::from_millis(260) {
                self.gif_quality_reload_at = None;
                set_gif_quality(self.config.gif_quality);
                self.reload_current_skin_assets(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(45));
            }
        }
        self.poll_file_dialog_result(ctx);
        self.poll_proxy_test(ctx);
        self.poll_voice_engine(ctx);
        self.poll_ai_engine(ctx);
        self.flush_pending_saves(false);

        let desktop_mascot_on = self.config.mascot.enabled && self.config.mascot.desktop_mode;
        if self.is_sleep_mode {
            self.audio_state.set_fft_active(false);
            for v in &mut self.smooth_fft {
                *v *= 0.80;
            }
            let want_desk_beat = desktop_mascot_on && self.is_playing && self.config.mascot.beat_reactive;
            self.audio_state.set_beat_active(want_desk_beat);
            if want_desk_beat {
                let raw_b = self.audio_state.read_beat().clamp(0.0, 1.8);
                let k = if raw_b > self.smooth_beat { 0.44 } else { 0.14 };
                self.smooth_beat += (raw_b - self.smooth_beat) * k;
                let raw_sub = self.audio_state.read_sub_bass().clamp(0.0, 1.8);
                let sk = if raw_sub > self.smooth_sub_bass { 0.35 } else { 0.14 };
                self.smooth_sub_bass += (raw_sub - self.smooth_sub_bass) * sk;
            } else {
                self.smooth_beat *= 0.84;
                self.smooth_sub_bass *= 0.84;
            }
            if desktop_mascot_on {
                self.render_desktop_mascot_viewport(ctx);
                ctx.request_repaint_after(Duration::from_millis(33));
            } else {
                ctx.request_repaint_after(Duration::from_secs(2));
            }
            return;
        }

        if is_minimized || screen_sz.x <= 10.0 || screen_sz.y <= 10.0 {
            self.audio_state.set_fft_active(false);
            for v in &mut self.smooth_fft {
                *v *= 0.80;
            }
            let want_desk_beat = desktop_mascot_on && self.is_playing && self.config.mascot.beat_reactive;
            self.audio_state.set_beat_active(want_desk_beat);
            if want_desk_beat {
                let raw_b = self.audio_state.read_beat().clamp(0.0, 1.8);
                let k = if raw_b > self.smooth_beat { 0.44 } else { 0.14 };
                self.smooth_beat += (raw_b - self.smooth_beat) * k;
                let raw_sub = self.audio_state.read_sub_bass().clamp(0.0, 1.8);
                let sk = if raw_sub > self.smooth_sub_bass { 0.35 } else { 0.14 };
                self.smooth_sub_bass += (raw_sub - self.smooth_sub_bass) * sk;
            } else {
                self.smooth_beat *= 0.84;
                self.smooth_sub_bass *= 0.84;
            }
            egui::CentralPanel::default().frame(egui::Frame::none().fill(c_bg_void())).show(ctx, |_| {});
            if desktop_mascot_on {
                self.render_desktop_mascot_viewport(ctx);
                ctx.request_repaint_after(Duration::from_millis(33));
            }
            return;
        }

        let win_focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let pal_anim = active_palette();
        let stage_visible = self.screen == AppScreen::MainPlayer
            && (self.show_lyrics || !matches!(self.active_tab, LeftTab::Search | LeftTab::Playlists | LeftTab::Stats));
        let bh_visible = pal_anim.stage_glow_enabled && pal_anim.stage_glow_style == 6 && stage_visible;
        let fft_want = win_focused
            && self.is_playing
            && (pal_anim.fft_enabled || bh_visible)
            && self.screen == AppScreen::MainPlayer
            && (bh_visible || (!self.show_lyrics && stage_visible));
        let beat_want = self.is_playing && ((win_focused && stage_visible && self.config.beat_reactive) || (desktop_mascot_on && self.config.mascot.beat_reactive));
        self.audio_state.set_fft_active(fft_want);
        self.audio_state.set_beat_active(beat_want);

        if fft_want {
            let mut raw_fft = [0.0_f32; FFT_BANDS];
            self.audio_state.read_fft(&mut raw_fft);
            let gain = pal_anim.fft_strength.clamp(0.25, 2.2);
            for i in 0..FFT_BANDS {
                let target = (raw_fft[i] * gain).clamp(0.0, 1.0);
                let k = if target > self.smooth_fft[i] { 0.44 } else { 0.14 };
                self.smooth_fft[i] += (target - self.smooth_fft[i]) * k;
            }
        } else {
            for v in &mut self.smooth_fft {
                *v *= 0.80;
                if *v < 0.004 { *v = 0.0; }
            }
        }

        let frame_dt = ctx.input(|i| i.stable_dt).min(0.05);

        // Плавная интерполяция отображаемой громкости (Mute / хоткеи / колёсико)
        let vol_diff = (self.config.volume - self.display_volume).abs();
        if vol_diff > 0.002 {
            let vk = 1.0 - (-frame_dt * 18.0).exp();
            self.display_volume += (self.config.volume - self.display_volume) * vk;
            ctx.request_repaint();
        } else {
            self.display_volume = self.config.volume;
        }

        // Отслеживание смены левой боковой панели + плавное раскрытие/сворачивание при переходе в «Мою волну»
        let sub_panel_want_open = !matches!(
            self.active_tab,
            LeftTab::Wave | LeftTab::Search | LeftTab::Playlists | LeftTab::Stats
        );
        if sub_panel_want_open && self.last_sub_panel_tab != self.active_tab {
            self.last_sub_panel_tab = self.active_tab;
            self.sub_panel_enter_at = Instant::now();
        }
        if matches!(self.active_tab, LeftTab::Search | LeftTab::Playlists | LeftTab::Stats) {
            self.wave_compact_drawer_open = false;
        } else {
            let target_t = if sub_panel_want_open { 1.0_f32 } else { 0.0_f32 };
            let diff = target_t - self.sub_panel_open_t;
            if diff.abs() > 0.003 {
                let k = 1.0 - (-frame_dt * 14.0).exp();
                self.sub_panel_open_t += diff * k;
                ctx.request_repaint();
            } else {
                self.sub_panel_open_t = target_t;
            }
        }

        // Режим «Хамелеон»: плавный (~0.6 с) перелив акцентов и света сцены под обложку текущего трека
        if self.config.chameleon_mode {
            self.request_chameleon_for_current(ctx);
        }
        {
            let target = if self.config.chameleon_mode {
                self.chameleon_target.unwrap_or((
                    self.base_palette.accent_neon,
                    self.base_palette.accent_bright,
                    self.base_palette.accent_deep,
                ))
            } else {
                (
                    self.base_palette.accent_neon,
                    self.base_palette.accent_bright,
                    self.base_palette.accent_deep,
                )
            };
            let t_arr = (
                [target.0.0 as f32, target.0.1 as f32, target.0.2 as f32],
                [target.1.0 as f32, target.1.1 as f32, target.1.2 as f32],
                [target.2.0 as f32, target.2.1 as f32, target.2.2 as f32],
            );
            let mut max_d = 0.0_f32;
            for i in 0..3 {
                max_d = max_d
                    .max((t_arr.0[i] - self.chameleon_cur.0[i]).abs())
                    .max((t_arr.1[i] - self.chameleon_cur.1[i]).abs())
                    .max((t_arr.2[i] - self.chameleon_cur.2[i]).abs());
            }
            if max_d > 0.45 {
                let prev_rgb = active_palette().accent_neon;
                let k = 1.0 - (-frame_dt * 5.2).exp();
                for i in 0..3 {
                    self.chameleon_cur.0[i] += (t_arr.0[i] - self.chameleon_cur.0[i]) * k;
                    self.chameleon_cur.1[i] += (t_arr.1[i] - self.chameleon_cur.1[i]) * k;
                    self.chameleon_cur.2[i] += (t_arr.2[i] - self.chameleon_cur.2[i]) * k;
                }
                self.chameleon_animating = true;
                if self.config.chameleon_scope == 0 {
                    let cur_rgb = self.chameleon_cur_rgb().0;
                    let rgb_delta = prev_rgb.0.abs_diff(cur_rgb.0)
                        .max(prev_rgb.1.abs_diff(cur_rgb.1))
                        .max(prev_rgb.2.abs_diff(cur_rgb.2));
                    self.apply_effective_palette(ctx, rgb_delta >= 2);
                }
                ctx.request_repaint_after(Duration::from_millis(20));
            } else if self.chameleon_animating {
                self.chameleon_cur = t_arr;
                self.chameleon_animating = false;
                if self.config.chameleon_scope == 0 {
                    self.apply_effective_palette(ctx, true);
                }
            }
        }

        let nebula_visible = pal_anim.stage_glow_enabled
            && matches!(pal_anim.stage_glow_style, 1 | 3 | 4 | 5 | 6 | 7)
            && stage_visible;

        if self.is_playing && (stage_visible || desktop_mascot_on) && (beat_want || fft_want) {
            if beat_want {
                let raw_b = (self.audio_state.read_beat() * pal_anim.beat_reactivity).clamp(0.0, 2.0);
                let k = if raw_b > self.smooth_beat { 0.46 } else { 0.14 };
                self.smooth_beat += (raw_b - self.smooth_beat) * k;

                let raw_sub = (self.audio_state.read_sub_bass() * pal_anim.beat_reactivity).clamp(0.0, 1.8);
                let sub_k = if raw_sub > self.smooth_sub_bass {
                    1.0 - (-frame_dt * 3.8).exp()
                } else {
                    1.0 - (-frame_dt * 1.35).exp()
                };
                self.smooth_sub_bass += (raw_sub - self.smooth_sub_bass) * sub_k;
                let is_kick = raw_b > 0.44 && (raw_b - self.prev_beat) > 0.09;
                if pal_anim.beat_mode == 1 && is_kick && self.beat_ripples.len() < 4 {
                    if self.beat_ripples.last().map(|&r| r > 0.22).unwrap_or(true) {
                        self.beat_ripples.push(0.0);
                    }
                }
                if nebula_visible
                    && is_kick
                    && self.nebula_last_hop_at.elapsed() >= Duration::from_millis(260)
                {
                    self.nebula_last_hop_at = Instant::now();
                    self.nebula_hue_step = self.nebula_hue_step.wrapping_add(1);
                    let frac = ((self.nebula_hue_step as f32) * 0.618_034).fract();
                    let mut cand = (frac * 2.0 - 1.0) * 22.0;
                    if (cand - self.nebula_hue_target).abs() < 7.0 {
                        cand = -cand * 0.9;
                    }
                    self.nebula_hue_target = cand.clamp(-22.0, 22.0);
                }
                self.prev_beat = raw_b;
            } else {
                self.smooth_beat *= 0.84;
                self.smooth_sub_bass *= 0.92;
                self.prev_beat = 0.0;
            }
            for r in &mut self.beat_ripples {
                *r += frame_dt * 1.12;
            }
            self.beat_ripples.retain(|&r| r < 1.0);
            let beat_ms = if !win_focused {
                if desktop_mascot_on { 33 } else { 110 }
            } else if bh_visible {
                22
            } else {
                16
            };
            ctx.request_repaint_after(Duration::from_millis(beat_ms));
        } else {
            self.smooth_beat *= 0.84;
            self.smooth_sub_bass *= 0.94;
            self.prev_beat = 0.0;
            for r in &mut self.beat_ripples {
                *r += frame_dt * 1.4;
            }
            self.beat_ripples.retain(|&r| r < 1.0);
            if self.is_playing {
                // Адаптивный темп: на не-сценовых вкладках (Поиск/Коллекция/Итоги) и в фоне экономим до 15x CPU/GPU!
                let idle_play_ms = if !win_focused {
                    if stage_visible { 110 } else { 500 }
                } else if stage_visible {
                    95
                } else {
                    200
                };
                ctx.request_repaint_after(Duration::from_millis(idle_play_ms));
            }
        }

        if nebula_visible {
            let phase_spd = if self.is_playing {
                0.52 + self.smooth_beat * 1.55
            } else {
                0.22
            };
            self.nebula_phase = (self.nebula_phase + frame_dt * phase_spd) % (std::f32::consts::TAU * 120.0);
            let v2_spd = if self.is_playing {
                0.20 + self.smooth_sub_bass * 0.46
            } else {
                0.11
            };
            self.nebula_v2_phase = (self.nebula_v2_phase + frame_dt * v2_spd) % (std::f32::consts::TAU * 180.0);
            if !self.is_playing {
                self.nebula_hue_target = (self.nebula_phase * 0.45).sin() * 11.0;
                // В фокусе на паузе — мягкий ~13 FPS дрейф; в фоне на паузе — 0 FPS (0% CPU/GPU)!
                if win_focused {
                    ctx.request_repaint_after(Duration::from_millis(75));
                }
            }
            let hue_k = if pal_anim.stage_glow_style == 7 {
                1.0 - (-frame_dt * 1.8).exp()
            } else {
                1.0 - (-frame_dt * 6.5).exp()
            };
            self.nebula_hue_offset += (self.nebula_hue_target - self.nebula_hue_offset) * hue_k;
        }

        if bh_visible {
            let (raw_bass, raw_mid, raw_high) = if self.is_playing {
                let b = (self.smooth_fft[0] + self.smooth_fft[1] + self.smooth_fft[2] + self.smooth_fft[3]) * 0.25;
                let mut m = 0.0_f32;
                for i in 4..13 {
                    m += self.smooth_fft[i];
                }
                m /= 9.0;
                let mut h = 0.0_f32;
                for i in 13..FFT_BANDS {
                    h += self.smooth_fft[i];
                }
                h /= (FFT_BANDS - 13) as f32;
                (
                    (b * 0.72 + self.smooth_beat * 0.45).clamp(0.0, 1.8),
                    m.clamp(0.0, 1.5),
                    h.clamp(0.0, 1.5),
                )
            } else {
                (0.0, 0.0, 0.0)
            };
            let up_k = 1.0 - (-frame_dt * 16.0).exp();
            let dn_k = 1.0 - (-frame_dt * 5.2).exp();
            self.bh_bass += (raw_bass - self.bh_bass) * if raw_bass > self.bh_bass { up_k } else { dn_k };
            self.bh_mid += (raw_mid - self.bh_mid) * if raw_mid > self.bh_mid { up_k } else { dn_k };
            self.bh_high += (raw_high - self.bh_high) * if raw_high > self.bh_high { up_k } else { dn_k };
            let raw_e = (self.bh_bass * 0.45 + self.bh_mid * 0.35 + self.bh_high * 0.20).clamp(0.0, 1.5);
            self.bh_energy += (raw_e - self.bh_energy) * (1.0 - (-frame_dt * 4.5).exp());

            let bh_spd = if self.is_playing {
                0.42 + self.bh_bass * 0.95 + self.bh_energy * 0.85
            } else {
                0.20
            };
            self.bh_time = (self.bh_time + frame_dt * bh_spd) % 10_000.0;

            let kick_now = self.is_playing && (self.smooth_beat > 0.46 || self.bh_bass > 0.58);
            if kick_now && self.bh_last_shock_at.elapsed() >= Duration::from_millis(240) {
                self.bh_last_shock_at = Instant::now();
                self.bh_shockwaves[self.bh_shock_idx] = 0.0;
                self.bh_shock_idx = (self.bh_shock_idx + 1) & 3;
            }
            for w in &mut self.bh_shockwaves {
                if *w >= 0.0 {
                    *w += frame_dt * (1.25 + self.bh_energy * 0.45);
                    if *w > 2.85 {
                        *w = -1.0;
                    }
                }
            }
            if win_focused {
                let bh_ms = if self.is_playing { 22 } else { 75 };
                ctx.request_repaint_after(Duration::from_millis(bh_ms));
            } else if self.is_playing {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        } else if self.bh_fbo_tex.is_some() {
            self.bh_fbo_tex = None;
            self.bh_fbo_size = [0, 0];
        }

        let mut clear_auth = false;
        let mut trigger_ym = false;
        if let Some(rx) = self.auth_rx.take() {
            ctx.request_repaint_after(Duration::from_millis(400));
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    AuthMsg::CodeReady { code, url } => {
                        self.device_code_text = Some(code);
                        self.device_verify_url = Some(url);
                        self.auth_status = "Введи код в браузере и подтверди вход...".into();
                    }
                    AuthMsg::Success(token) => {
                        self.config.token = token.clone();
                        self.token_input = token;
                        self.config.save();
                        trigger_ym = true;
                        self.oobe_status = "Яндекс Музыка подключена".into();
                        self.auth_status = "Яндекс Музыка подключена".into();
                        if self.screen == AppScreen::Onboarding {
                            self.oobe_stage = OobeStage::SelectProvider;
                            self.oobe_stage_at = Instant::now();
                        }
                        self.device_code_text = None;
                        clear_auth = true;
                    }
                    AuthMsg::Error(err) => {
                        self.auth_status = err;
                        clear_auth = true;
                    }
                }
            }
            if !clear_auth {
                self.auth_rx = Some(rx);
            }
        }
        if trigger_ym { self.trigger_ym_init(ctx.clone()); }

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect()
        });
        for path in dropped {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "oskin" || ext == "zip" {
                match import_skin_zip(&path) {
                    Ok(sk_name) => {
                        self.available_skins = list_available_skins();
                        self.apply_selected_theme(&sk_name, ctx);
                        self.set_status(format!("Установлен {}", sk_name), Some(4));
                    }
                    Err(e) => self.set_status(e, Some(5)),
                }
            }
        }



        // Главное окно всегда непрозрачно (прозрачный буфер нужен только для окна десктоп-маскота Ости)
        ctx.layer_painter(egui::LayerId::background())
            .rect_filled(ctx.screen_rect(), Rounding::ZERO, c_bg_void());
        self.handle_window_resize(ctx);
        self.sync_dynamic_app_icon(ctx);
        self.render_custom_titlebar(ctx);

        match self.screen {
            AppScreen::Onboarding => self.render_onboarding(ctx),
            AppScreen::ReadyTransition(t) => self.render_ready_transition(ctx, t),
            AppScreen::MainPlayer => self.render_main_player(ctx),
        }

        self.render_mix_modal(ctx);
        self.render_delete_playlist_modal(ctx);
        self.render_rename_playlist_modal(ctx);
        self.render_add_track_to_playlist_modal(ctx);
        self.render_card_context_menu(ctx);
        self.render_artist_picker_popup(ctx);
        self.render_player_more_menu(ctx);
        self.render_avatar_lightbox(ctx);
        self.render_keybinds_modal(ctx);
        self.render_yt_link_modal(ctx);
        self.render_anticensor_share_modal(ctx);
        if self.ny_greeting_open && crate::theme::new_year_greeting_year_msk().is_none() {
            self.ny_greeting_open = false;
        }
        self.render_ny_greeting_modal(ctx);
        self.render_ai_chat_modal(ctx);
        self.render_command_palette(ctx);
        self.render_dev_console_modal(ctx);
        if let Some(saved_id) = self.mascot_editor.render_modal(ctx) {
            self.mascot_engine.refresh_packs();
            self.mascot_engine.force_reload_pack();
            self.set_status(format!("Кадры маскота «{}» сохранены", saved_id), Some(4));
        }
        self.render_desktop_mascot_viewport(ctx);
        self.sync_nav_history();

        // Автоматическая выгрузка невидимых обложек (держит RAM в пределах ~60–100 МБ)
        let pointer_busy = ctx.input(|i| i.pointer.any_down());
        if !pointer_busy && self.last_mem_gc_at.elapsed() >= Duration::from_secs(2) {
            self.last_mem_gc_at = Instant::now();
            let mut protected: Vec<String> = Vec::with_capacity(6);
            if let Some(url) = self.current_track.as_ref().and_then(|t| t.cover_url.as_deref()) {
                protected.push(url.to_string());
                protected.push(cover_url_sized(url, 96));
            }
            if let Some(av) = self.viewing_artist.as_ref().and_then(|p| p.avatar_url.as_deref()) {
                protected.push(cover_url_sized(av, 200));
            }
            if self.avatar_lightbox_open {
                if let Some((hd_u, _, _)) = &self.avatar_lightbox_data {
                    protected.push(hd_u.clone());
                }
            }
            if let Some(cc) = self.collection_cover.as_deref() {
                if self.viewing_collection {
                    protected.push(cover_url_sized(cc, 200));
                }
            }
            let evicted = evict_stale_images(ctx, 28, 30, &protected);
            if evicted > 0 {
                self.pending_ws_trim = true;
            }
        }
        if !pointer_busy && self.pending_ws_trim && self.last_ws_trim_at.elapsed() >= Duration::from_secs(12) {
            self.pending_ws_trim = false;
            self.last_ws_trim_at = Instant::now();
            deep_trim_memory();
        }
    }
}

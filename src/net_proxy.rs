use crate::models::ProxyConfig;
use eframe::egui;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

#[derive(Default, Clone, PartialEq)]
struct ActiveProxyState {
    enabled: bool,
    resolved_url: Option<String>,
}

static PROXY_GEN: AtomicU64 = AtomicU64::new(1);
static PROXY_STATE: OnceLock<RwLock<ActiveProxyState>> = OnceLock::new();

fn state_lock() -> &'static RwLock<ActiveProxyState> {
    PROXY_STATE.get_or_init(|| RwLock::new(ActiveProxyState::default()))
}

pub fn current_proxy_gen() -> u64 {
    PROXY_GEN.load(Ordering::Acquire)
}

/// Нормализует адрес прокси:
/// - `127.0.0.1:7890` -> `http://127.0.0.1:7890`
/// - `socks://127.0.0.1:1080` -> `socks5h://127.0.0.1:1080`
/// - `socks5://...`, `socks5h://...`, `http://...`, `https://...` оставляет как есть.
pub fn normalize_proxy_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("http://")
        || low.starts_with("https://")
        || low.starts_with("socks5://")
        || low.starts_with("socks5h://")
    {
        Some(trimmed.to_string())
    } else if let Some(rest) = trimmed
        .strip_prefix("socks://")
        .or_else(|| trimmed.strip_prefix("SOCKS://"))
    {
        let r = rest.trim();
        if r.is_empty() {
            None
        } else {
            Some(format!("socks5h://{}", r))
        }
    } else if trimmed.contains("://") {
        Some(trimmed.to_string())
    } else {
        Some(format!("http://{}", trimmed))
    }
}

/// Проверяет, валиден ли адрес прокси для reqwest::Proxy::all (защищает от недописанного URL при вводе)
pub fn is_valid_proxy_url(raw: &str) -> bool {
    let Some(norm) = normalize_proxy_url(raw) else {
        return false;
    };
    let Some((_, rest)) = norm.split_once("://") else {
        return false;
    };
    let host_port = rest.rsplit_once('@').map(|(_, h)| h).unwrap_or(rest);
    if host_port.is_empty() || host_port.contains(char::is_whitespace) {
        return false;
    }
    reqwest::Proxy::all(&norm).is_ok()
}

/// Читает системный прокси Windows из реестра:
/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings` (`ProxyEnable` + `ProxyServer`).
#[cfg(target_os = "windows")]
pub fn detect_windows_system_proxy() -> Option<String> {
    const HKEY_CURRENT_USER: isize = -2147483647; // 0x80000001
    const KEY_READ: u32 = 0x20019;
    const REG_DWORD: u32 = 4;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut isize,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: isize,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe {
        let sub = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
        let mut hkey: isize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) != 0 || hkey == 0 {
            return None;
        }

        let en_name = to_wide("ProxyEnable");
        let mut val_type: u32 = 0;
        let mut enabled_dw: u32 = 0;
        let mut cb: u32 = 4;
        let ok_en = RegQueryValueExW(
            hkey,
            en_name.as_ptr(),
            std::ptr::null_mut(),
            &mut val_type,
            &mut enabled_dw as *mut u32 as *mut u8,
            &mut cb,
        );
        if ok_en != 0 || val_type != REG_DWORD || enabled_dw == 0 {
            let _ = RegCloseKey(hkey);
            return None;
        }

        let srv_name = to_wide("ProxyServer");
        let mut srv_type: u32 = 0;
        let mut srv_cb: u32 = 0;
        let q1 = RegQueryValueExW(
            hkey,
            srv_name.as_ptr(),
            std::ptr::null_mut(),
            &mut srv_type,
            std::ptr::null_mut(),
            &mut srv_cb,
        );
        if q1 != 0 || srv_cb < 2 || srv_cb > 4096 || (srv_type != REG_SZ && srv_type != REG_EXPAND_SZ) {
            let _ = RegCloseKey(hkey);
            return None;
        }

        let mut buf = vec![0u8; srv_cb as usize];
        let q2 = RegQueryValueExW(
            hkey,
            srv_name.as_ptr(),
            std::ptr::null_mut(),
            &mut srv_type,
            buf.as_mut_ptr(),
            &mut srv_cb,
        );
        let _ = RegCloseKey(hkey);
        if q2 != 0 {
            return None;
        }

        let u16s: Vec<u16> = buf
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&w| w != 0)
            .collect();
        let raw = String::from_utf16_lossy(&u16s).trim().to_string();
        parse_windows_proxy_server(&raw)
    }
}

#[cfg(not(target_os = "windows"))]
pub fn detect_windows_system_proxy() -> Option<String> {
    for var in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"] {
        if let Ok(v) = std::env::var(var) {
            if let Some(norm) = normalize_proxy_url(&v) {
                return Some(norm);
            }
        }
    }
    None
}

/// Разбирает строку Windows ProxyServer:
/// - `127.0.0.1:7890` -> `http://127.0.0.1:7890`
/// - `http=127.0.0.1:10809;https=127.0.0.1:10809` -> `http://127.0.0.1:10809`
/// - `socks=127.0.0.1:10808` -> `socks5h://127.0.0.1:10808`
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if !s.contains('=') {
        return normalize_proxy_url(s);
    }
    let mut https_v: Option<&str> = None;
    let mut http_v: Option<&str> = None;
    let mut socks_v: Option<&str> = None;
    for part in s.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            let kl = k.trim().to_ascii_lowercase();
            let vt = v.trim();
            if vt.is_empty() {
                continue;
            }
            match kl.as_str() {
                "https" => https_v = Some(vt),
                "http" => http_v = Some(vt),
                "socks" | "socks5" => socks_v = Some(vt),
                _ => {}
            }
        }
    }
    if let Some(v) = https_v.or(http_v) {
        normalize_proxy_url(v)
    } else if let Some(v) = socks_v {
        if v.contains("://") {
            normalize_proxy_url(v)
        } else {
            Some(format!("socks5h://{}", v))
        }
    } else {
        None
    }
}

/// Вычисляет итоговый URL прокси для данного ProxyConfig (None = прямое соединение)
pub fn resolve_proxy_url(cfg: &ProxyConfig) -> Option<String> {
    if !cfg.enabled {
        return None;
    }
    if cfg.mode == 1 {
        detect_windows_system_proxy()
    } else {
        normalize_proxy_url(&cfg.url)
    }
}

/// Синхронизирует глобальный прокси приложения в реальном времени (без перезапуска!).
/// Возвращает `true`, если эффективный прокси изменился (все HotClient пересоберутся автоматически).
pub fn sync_global_proxy(cfg: &ProxyConfig) -> bool {
    let next = ActiveProxyState {
        enabled: cfg.enabled,
        resolved_url: resolve_proxy_url(cfg),
    };
    if let Ok(mut guard) = state_lock().write() {
        if *guard != next {
            *guard = next;
            PROXY_GEN.fetch_add(1, Ordering::AcqRel);
            return true;
        }
    }
    false
}

/// Возвращает активный URL прокси (если включён и валиден)
pub fn active_proxy_url() -> Option<String> {
    state_lock()
        .read()
        .ok()
        .and_then(|g| if g.enabled { g.resolved_url.clone() } else { None })
}

/// Возвращает URL прокси без логина/пароля (безопасно для аргумента `--proxy-server=` в Chromium)
pub fn active_proxy_url_for_browser() -> Option<String> {
    let raw = active_proxy_url()?;
    let (scheme, rest) = raw.split_once("://")?;
    let host_part = rest.rsplit_once('@').map(|(_, h)| h).unwrap_or(rest);
    let clean_scheme = if scheme.eq_ignore_ascii_case("socks5h") {
        "socks5"
    } else {
        scheme
    };
    Some(format!("{}://{}", clean_scheme, host_part))
}

/// Применяет глобальный прокси ко всем `reqwest::blocking::ClientBuilder` в приложении.
/// Локальные адреса (`localhost`, `127.0.0.1`, `::1` — например Ollama и Chrome DevTools)
/// всегда идут напрямую, чтобы не ломать локальные сервисы при включённом прокси!
pub fn apply_global_proxy(
    builder: reqwest::blocking::ClientBuilder,
) -> reqwest::blocking::ClientBuilder {
    if let Some(url) = active_proxy_url() {
        if let Ok(mut p) = reqwest::Proxy::all(&url) {
            p = p.no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1,::1"));
            return builder.proxy(p);
        }
    }
    builder.no_proxy()
}

/// Переиспользуемый HTTP-клиент с мгновенным горячим переключением прокси (0 перезапусков!).
pub struct HotClient {
    cache: RwLock<Option<(u64, reqwest::blocking::Client)>>,
    configure: fn(reqwest::blocking::ClientBuilder) -> reqwest::blocking::ClientBuilder,
}

impl HotClient {
    pub fn new(
        configure: fn(reqwest::blocking::ClientBuilder) -> reqwest::blocking::ClientBuilder,
    ) -> Self {
        Self {
            cache: RwLock::new(None),
            configure,
        }
    }

    pub fn get(&self) -> reqwest::blocking::Client {
        let gen = current_proxy_gen();
        if let Ok(r) = self.cache.read() {
            if let Some((cached_gen, cl)) = r.as_ref() {
                if *cached_gen == gen {
                    return cl.clone();
                }
            }
        }
        let builder = apply_global_proxy((self.configure)(reqwest::blocking::Client::builder()));
        let built = builder
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new());
        if let Ok(mut w) = self.cache.write() {
            *w = Some((gen, built.clone()));
        }
        built
    }
}

/// Проверяет подключение через указанный `ProxyConfig` (измеряет пинг и внешний IP)
pub fn test_proxy_connection(cfg: &ProxyConfig) -> Result<String, String> {
    let resolved = resolve_proxy_url(cfg);
    if cfg.enabled && resolved.is_none() {
        return Err(if cfg.mode == 1 {
            "В Windows сейчас не включён системный прокси".into()
        } else {
            "Укажите адрес прокси, например 127.0.0.1:2080 или socks5://127.0.0.1:1080".into()
        });
    }

    let mut b = reqwest::blocking::Client::builder()
        .user_agent("Ostinato-ProxyCheck/6.8")
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(9));

    if let Some(ref url) = resolved {
        let p = reqwest::Proxy::all(url).map_err(|e| format!("Некорректный адрес прокси: {}", e))?;
        b = b.proxy(p);
    } else {
        b = b.no_proxy();
    }

    let client = b.build().map_err(|e| format!("HTTP клиент: {}", e))?;
    let t0 = Instant::now();
    match client.get("https://api.ipify.org?format=json").send() {
        Ok(resp) if resp.status().is_success() => {
            let ms = t0.elapsed().as_millis();
            let ip = resp
                .json::<serde_json::Value>()
                .ok()
                .and_then(|v| v["ip"].as_str().map(str::to_owned))
                .unwrap_or_else(|| "OK".into());
            let prefix = if resolved.is_some() {
                "✓ Прокси работает"
            } else {
                "✓ Прямое подключение"
            };
            Ok(format!("{} · {} мс · IP {}", prefix, ms, ip))
        }
        Ok(resp) => Err(format!("Прокси ответил кодом HTTP {}", resp.status().as_u16())),
        Err(e) => {
            let t1 = Instant::now();
            match client.get("https://www.google.com/generate_204").send() {
                Ok(r) if r.status().is_success() || r.status().as_u16() == 204 => {
                    let ms = t1.elapsed().as_millis();
                    Ok(format!("✓ Прокси работает · {} мс", ms))
                }
                _ => Err(format!("Нет ответа через прокси: {}", e)),
            }
        }
    }
}

// ============================================================================
// Кастомный BytesLoader для egui::Image (маршрутизирует ВСЕ обложки в UI через глобальный прокси!)
// ============================================================================

const MAX_CACHED_IMAGES: usize = 220;
const MAX_SINGLE_IMAGE_BYTES: usize = 12 * 1024 * 1024;
const ERROR_RETRY_TTL: Duration = Duration::from_secs(15);

enum CachedImageEntry {
    Pending(Instant),
    Ready {
        bytes: Arc<[u8]>,
        mime: Option<String>,
        touched: Instant,
    },
    Error {
        msg: String,
        at: Instant,
    },
}

struct InFlightGuard {
    counter: Arc<AtomicUsize>,
    ctx: egui::Context,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut cur = self.counter.load(Ordering::Acquire);
        while cur > 0 {
            match self.counter.compare_exchange_weak(
                cur,
                cur - 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(next) => cur = next,
            }
        }
        self.ctx.request_repaint();
    }
}

pub struct ProxyHttpBytesLoader {
    cache: Arc<Mutex<HashMap<String, CachedImageEntry>>>,
    in_flight: Arc<AtomicUsize>,
    client: Arc<HotClient>,
}

impl ProxyHttpBytesLoader {
    pub fn new() -> Self {
        let client = HotClient::new(|b| {
            b.user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36")
                .connect_timeout(Duration::from_secs(7))
                .timeout(Duration::from_secs(14))
                .pool_max_idle_per_host(6)
        });
        Self {
            cache: Arc::new(Mutex::new(HashMap::with_capacity(128))),
            in_flight: Arc::new(AtomicUsize::new(0)),
            client: Arc::new(client),
        }
    }

    fn trim_cache_if_needed(map: &mut HashMap<String, CachedImageEntry>) {
        if map.len() < MAX_CACHED_IMAGES {
            return;
        }
        // Сначала вычищаем все ошибки и зависшие Pending > 25 сек
        let now = Instant::now();
        map.retain(|_, v| match v {
            CachedImageEntry::Error { .. } => false,
            CachedImageEntry::Pending(at) => now.saturating_duration_since(*at) < Duration::from_secs(25),
            CachedImageEntry::Ready { .. } => true,
        });
        if map.len() < MAX_CACHED_IMAGES {
            return;
        }
        // Удаляем самые старые Ready-записи, оставляя 75% ёмкости
        let mut ready_ages: Vec<(String, Instant)> = map
            .iter()
            .filter_map(|(k, v)| match v {
                CachedImageEntry::Ready { touched, .. } => Some((k.clone(), *touched)),
                _ => None,
            })
            .collect();
        ready_ages.sort_by_key(|(_, ts)| *ts);
        let drop_n = map.len().saturating_sub((MAX_CACHED_IMAGES * 3) / 4);
        for (k, _) in ready_ages.into_iter().take(drop_n) {
            map.remove(&k);
        }
    }
}

impl egui::load::BytesLoader for ProxyHttpBytesLoader {
    fn id(&self) -> &str {
        "ostinato::net_proxy::ProxyHttpBytesLoader"
    }

    fn load(&self, ctx: &egui::Context, uri: &str) -> egui::load::BytesLoadResult {
        if !uri.starts_with("http://") && !uri.starts_with("https://") {
            return Err(egui::load::LoadError::NotSupported);
        }

        let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut should_retry = false;
        if let Some(entry) = guard.get_mut(uri) {
            match entry {
                CachedImageEntry::Pending(started) => {
                    if started.elapsed() < Duration::from_secs(25) {
                        return Ok(egui::load::BytesPoll::Pending { size: None });
                    }
                    should_retry = true;
                }
                CachedImageEntry::Ready { bytes, mime, touched } => {
                    *touched = Instant::now();
                    return Ok(egui::load::BytesPoll::Ready {
                        size: None,
                        bytes: egui::load::Bytes::Shared(Arc::clone(bytes)),
                        mime: mime.clone(),
                    });
                }
                CachedImageEntry::Error { msg, at } => {
                    if at.elapsed() < ERROR_RETRY_TTL {
                        return Err(egui::load::LoadError::Loading(msg.clone()));
                    }
                    should_retry = true;
                }
            }
        }
        if should_retry {
            guard.remove(uri);
        }

        if self.in_flight.load(Ordering::Acquire) >= 8 {
            ctx.request_repaint_after(Duration::from_millis(50));
            return Ok(egui::load::BytesPoll::Pending { size: None });
        }

        Self::trim_cache_if_needed(&mut guard);
        guard.insert(uri.to_string(), CachedImageEntry::Pending(Instant::now()));
        drop(guard);

        self.in_flight.fetch_add(1, Ordering::AcqRel);
        let req_gen = current_proxy_gen();
        let uri_owned = uri.to_string();
        let cache = Arc::clone(&self.cache);
        let in_flight = Arc::clone(&self.in_flight);
        let client_holder = Arc::clone(&self.client);
        let ctx_c = ctx.clone();

        std::thread::spawn(move || {
            let _guard = InFlightGuard {
                counter: in_flight,
                ctx: ctx_c,
            };
            let cl = client_holder.get();
            let result = match cl.get(&uri_owned).send() {
                Ok(resp) => {
                    if resp.status().is_success() {
                        let content_len = resp.content_length().unwrap_or(0) as usize;
                        if content_len > MAX_SINGLE_IMAGE_BYTES {
                            CachedImageEntry::Error {
                                msg: "Изображение превышает лимит 12 МБ".into(),
                                at: Instant::now(),
                            }
                        } else {
                            let mime = resp
                                .headers()
                                .get(reqwest::header::CONTENT_TYPE)
                                .and_then(|v| v.to_str().ok())
                                .map(|s| s.split(';').next().unwrap_or(s).trim().to_string());
                            match resp.bytes() {
                                Ok(b) if !b.is_empty() && b.len() <= MAX_SINGLE_IMAGE_BYTES => {
                                    CachedImageEntry::Ready {
                                        bytes: Arc::from(b.as_ref()),
                                        mime,
                                        touched: Instant::now(),
                                    }
                                }
                                Ok(b) if b.len() > MAX_SINGLE_IMAGE_BYTES => CachedImageEntry::Error {
                                    msg: "Изображение превышает лимит 12 МБ".into(),
                                    at: Instant::now(),
                                },
                                Ok(_) => CachedImageEntry::Error {
                                    msg: "Пустой ответ изображения".into(),
                                    at: Instant::now(),
                                },
                                Err(e) => CachedImageEntry::Error {
                                    msg: e.to_string(),
                                    at: Instant::now(),
                                },
                            }
                        }
                    } else {
                        CachedImageEntry::Error {
                            msg: format!("HTTP {}", resp.status().as_u16()),
                            at: Instant::now(),
                        }
                    }
                }
                Err(e) => CachedImageEntry::Error {
                    msg: e.to_string(),
                    at: Instant::now(),
                },
            };

            let mut g = cache.lock().unwrap_or_else(|e| e.into_inner());
            if current_proxy_gen() == req_gen {
                g.insert(uri_owned, result);
            } else {
                // Прокси переключили, пока обложка грузилась — не кэшируем устаревший результат/ошибку!
                g.remove(&uri_owned);
            }
        });

        Ok(egui::load::BytesPoll::Pending { size: None })
    }

    fn forget(&self, uri: &str) {
        let mut g = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        g.remove(uri);
    }

    fn forget_all(&self) {
        let mut g = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        g.clear();
    }

    fn byte_size(&self) -> usize {
        let g = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        g.values()
            .map(|e| match e {
                CachedImageEntry::Ready { bytes, .. } => bytes.len(),
                _ => 0,
            })
            .sum()
    }
}

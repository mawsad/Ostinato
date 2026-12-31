use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::Mutex;
use tray_icon::{
    menu::{Menu, MenuId, MenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};

pub fn build_ostinato_tray() -> (Option<TrayIcon>, MenuId, MenuId) {
    let menu = Menu::new();
    let item_show = MenuItem::new("Развернуть Ostinato", true, None);
    let item_quit = MenuItem::new("Выйти полностью", true, None);
    let show_id = item_show.id().clone();
    let quit_id = item_quit.id().clone();
    let _ = menu.append(&item_show);
    let _ = menu.append(&item_quit);

    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let idx = (y * 32 + x) * 4;
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= 14.5 {
                if (dist - 10.0).abs() <= 2.3 || dist <= 3.2 {
                    rgba[idx] = 0;
                    rgba[idx + 1] = 135;
                    rgba[idx + 2] = 250;
                    rgba[idx + 3] = 255;
                } else {
                    rgba[idx] = 4;
                    rgba[idx + 1] = 7;
                    rgba[idx + 2] = 14;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }

    let icon = Icon::from_rgba(rgba, 32, 32).ok();
    let mut builder = TrayIconBuilder::new()
        .with_tooltip("Ostinato — ЛКМ: Развернуть | ПКМ: Меню")
        .with_menu(Box::new(menu));
    if let Some(ic) = icon {
        builder = builder.with_icon(ic);
    }

    (builder.build().ok(), show_id, quit_id)
}

static MAIN_HWND: AtomicU64 = AtomicU64::new(0);
static SAVED_WIN_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);
static PREV_TASKBAR_HICON: AtomicIsize = AtomicIsize::new(0);

#[cfg(windows)]
unsafe extern "system" fn enum_win_proc(
    hwnd: *mut std::ffi::c_void,
    lparam: isize,
) -> i32 {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    };

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == lparam as u32 && IsWindowVisible(hwnd) != 0 {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) != 0 {
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            if width > 600 && height > 400 {
                MAIN_HWND.store(hwnd as usize as u64, Ordering::Relaxed);
                return 0;
            }
        }
    }
    1
}

pub fn capture_own_hwnd() {
    if MAIN_HWND.load(Ordering::Relaxed) != 0 {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetForegroundWindow, GetWindowThreadProcessId,
        };
        unsafe {
            let hwnd = GetForegroundWindow();
            if !hwnd.is_null() {
                let mut pid: u32 = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid == std::process::id() {
                    MAIN_HWND.store(hwnd as usize as u64, Ordering::SeqCst);
                    return;
                }
            }
            if MAIN_HWND.load(Ordering::Relaxed) == 0 {
                EnumWindows(Some(enum_win_proc), std::process::id() as isize);
            }
        }
    }
}

pub fn force_hide_window_win32() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongW, GetWindowRect, IsIconic, SetWindowLongW, SetWindowPos, ShowWindow,
            GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_NOZORDER, SW_HIDE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        };
        if MAIN_HWND.load(Ordering::Relaxed) == 0 {
            capture_own_hwnd();
        }
        let raw = MAIN_HWND.load(Ordering::Relaxed);
        if raw != 0 {
            let hwnd = raw as usize as *mut std::ffi::c_void;
            if IsIconic(hwnd) == 0 {
                let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetWindowRect(hwnd, &mut rect) != 0 && rect.left > -5_000 && rect.top > -5_000 {
                    if let Ok(mut saved) = SAVED_WIN_POS.lock() {
                        *saved = Some((rect.left, rect.top));
                    }
                }
            }
            ShowWindow(hwnd, SW_HIDE);
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let new_ex = (ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW;
            SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex as i32);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW,
            );
        }
    }
}

pub fn force_wake_window_win32() -> (i32, i32) {
    let (mut wx, mut wy) = SAVED_WIN_POS
        .lock()
        .ok()
        .and_then(|g| *g)
        .unwrap_or((180, 140));
    if wx < -5_000 || wy < -5_000 {
        wx = 180;
        wy = 140;
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongW, SetForegroundWindow, SetWindowLongW, SetWindowPos, ShowWindow,
            GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE,
            SW_SHOWNORMAL, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        };
        let raw = MAIN_HWND.load(Ordering::Relaxed);
        if raw != 0 {
            let hwnd = raw as usize as *mut std::ffi::c_void;
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let new_ex = (ex & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW;
            SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex as i32);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                wx,
                wy,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
            ShowWindow(hwnd, SW_SHOWNORMAL);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
    (wx, wy)
}

pub fn set_process_eco_qos(enable: bool) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
            BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
            PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            PROCESS_POWER_THROTTLING_STATE,
        };

        let handle = GetCurrentProcess();
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enable {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };

        let _ = SetProcessInformation(
            handle,
            ProcessPowerThrottling,
            &state as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );

        let prio = if enable {
            BELOW_NORMAL_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        SetPriorityClass(handle, prio);
    }
}

pub fn deep_trim_memory() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
        use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        let handle = GetCurrentProcess();
        let _ = SetProcessWorkingSetSizeEx(handle, usize::MAX, usize::MAX, 0);
        K32EmptyWorkingSet(handle);
    }
}
pub enum KeyCapture {
    None,
    Cancelled,
    Cleared,
    Combo(String),
}

pub fn capture_key_combo(ctx: &eframe::egui::Context) -> KeyCapture {
    use eframe::egui;
    ctx.input(|i| {
        for event in &i.events {
            if let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                ..
            } = event
            {
                if *key == egui::Key::Escape {
                    return KeyCapture::Cancelled;
                }
                if !modifiers.ctrl
                    && !modifiers.alt
                    && !modifiers.shift
                    && matches!(*key, egui::Key::Delete | egui::Key::Backspace)
                {
                    return KeyCapture::Cleared;
                }

                let mut parts = Vec::new();
                if modifiers.ctrl {
                    parts.push("Ctrl".to_string());
                }
                if modifiers.alt {
                    parts.push("Alt".to_string());
                }
                if modifiers.shift {
                    parts.push("Shift".to_string());
                }

                let is_numpad = physical_key.is_none()
                    || matches!(
                        (*key, physical_key),
                        (egui::Key::Insert, Some(egui::Key::Num0))
                            | (egui::Key::End, Some(egui::Key::Num1))
                            | (egui::Key::ArrowDown, Some(egui::Key::Num2))
                            | (egui::Key::PageDown, Some(egui::Key::Num3))
                            | (egui::Key::ArrowLeft, Some(egui::Key::Num4))
                            | (egui::Key::ArrowRight, Some(egui::Key::Num6))
                            | (egui::Key::Home, Some(egui::Key::Num7))
                            | (egui::Key::ArrowUp, Some(egui::Key::Num8))
                            | (egui::Key::PageUp, Some(egui::Key::Num9))
                    );

                let chosen = physical_key.unwrap_or(*key);
                let name = match chosen {
                    egui::Key::Num0 => if is_numpad { "Numpad0" } else { "Digit0" }.to_string(),
                    egui::Key::Num1 => if is_numpad { "Numpad1" } else { "Digit1" }.to_string(),
                    egui::Key::Num2 => if is_numpad { "Numpad2" } else { "Digit2" }.to_string(),
                    egui::Key::Num3 => if is_numpad { "Numpad3" } else { "Digit3" }.to_string(),
                    egui::Key::Num4 => if is_numpad { "Numpad4" } else { "Digit4" }.to_string(),
                    egui::Key::Num5 => if is_numpad { "Numpad5" } else { "Digit5" }.to_string(),
                    egui::Key::Num6 => if is_numpad { "Numpad6" } else { "Digit6" }.to_string(),
                    egui::Key::Num7 => if is_numpad { "Numpad7" } else { "Digit7" }.to_string(),
                    egui::Key::Num8 => if is_numpad { "Numpad8" } else { "Digit8" }.to_string(),
                    egui::Key::Num9 => if is_numpad { "Numpad9" } else { "Digit9" }.to_string(),
                    other => format!("{:?}", other),
                };

                parts.push(name);
                return KeyCapture::Combo(parts.join("+"));
            }
        }
        KeyCapture::None
    })
}

pub fn parse_hotkey_str(combo: &str) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    let mut key_code: Option<Code> = None;

    for raw in combo.split('+') {
        let p = raw.trim();
        if p.is_empty() {
            continue;
        }
        match p {
            "Ctrl" => mods |= Modifiers::CONTROL,
            "Alt" => mods |= Modifiers::ALT,
            "Shift" => mods |= Modifiers::SHIFT,
            "Space" => key_code = Some(Code::Space),
            "ArrowRight" | "Right" => key_code = Some(Code::ArrowRight),
            "ArrowLeft" | "Left" => key_code = Some(Code::ArrowLeft),
            "ArrowUp" | "Up" => key_code = Some(Code::ArrowUp),
            "ArrowDown" | "Down" => key_code = Some(Code::ArrowDown),
            "Enter" => key_code = Some(Code::Enter),
            "Tab" => key_code = Some(Code::Tab),
            "Backspace" => key_code = Some(Code::Backspace),
            "Insert" => key_code = Some(Code::Insert),
            "Delete" => key_code = Some(Code::Delete),
            "Home" => key_code = Some(Code::Home),
            "End" => key_code = Some(Code::End),
            "PageUp" => key_code = Some(Code::PageUp),
            "PageDown" => key_code = Some(Code::PageDown),
            "Minus" => key_code = Some(Code::Minus),
            "Equals" | "Plus" => key_code = Some(Code::Equal),
            "Digit0" | "0" => key_code = Some(Code::Digit0),
            "Digit1" | "1" => key_code = Some(Code::Digit1),
            "Digit2" | "2" => key_code = Some(Code::Digit2),
            "Digit3" | "3" => key_code = Some(Code::Digit3),
            "Digit4" | "4" => key_code = Some(Code::Digit4),
            "Digit5" | "5" => key_code = Some(Code::Digit5),
            "Digit6" | "6" => key_code = Some(Code::Digit6),
            "Digit7" | "7" => key_code = Some(Code::Digit7),
            "Digit8" | "8" => key_code = Some(Code::Digit8),
            "Digit9" | "9" => key_code = Some(Code::Digit9),
            "Numpad0" | "Num0" => key_code = Some(Code::Numpad0),
            "Numpad1" | "Num1" => key_code = Some(Code::Numpad1),
            "Numpad2" | "Num2" => key_code = Some(Code::Numpad2),
            "Numpad3" | "Num3" => key_code = Some(Code::Numpad3),
            "Numpad4" | "Num4" => key_code = Some(Code::Numpad4),
            "Numpad5" | "Num5" => key_code = Some(Code::Numpad5),
            "Numpad6" | "Num6" => key_code = Some(Code::Numpad6),
            "Numpad7" | "Num7" => key_code = Some(Code::Numpad7),
            "Numpad8" | "Num8" => key_code = Some(Code::Numpad8),
            "Numpad9" | "Num9" => key_code = Some(Code::Numpad9),
            "F1" => key_code = Some(Code::F1),
            "F2" => key_code = Some(Code::F2),
            "F3" => key_code = Some(Code::F3),
            "F4" => key_code = Some(Code::F4),
            "F5" => key_code = Some(Code::F5),
            "F6" => key_code = Some(Code::F6),
            "F7" => key_code = Some(Code::F7),
            "F8" => key_code = Some(Code::F8),
            "F9" => key_code = Some(Code::F9),
            "F10" => key_code = Some(Code::F10),
            "F11" => key_code = Some(Code::F11),
            "F12" => key_code = Some(Code::F12),
            "A" | "KeyA" => key_code = Some(Code::KeyA),
            "B" | "KeyB" => key_code = Some(Code::KeyB),
            "C" | "KeyC" => key_code = Some(Code::KeyC),
            "D" | "KeyD" => key_code = Some(Code::KeyD),
            "E" | "KeyE" => key_code = Some(Code::KeyE),
            "F" | "KeyF" => key_code = Some(Code::KeyF),
            "G" | "KeyG" => key_code = Some(Code::KeyG),
            "H" | "KeyH" => key_code = Some(Code::KeyH),
            "I" | "KeyI" => key_code = Some(Code::KeyI),
            "J" | "KeyJ" => key_code = Some(Code::KeyJ),
            "K" | "KeyK" => key_code = Some(Code::KeyK),
            "L" | "KeyL" => key_code = Some(Code::KeyL),
            "M" | "KeyM" => key_code = Some(Code::KeyM),
            "N" | "KeyN" => key_code = Some(Code::KeyN),
            "O" | "KeyO" => key_code = Some(Code::KeyO),
            "P" | "KeyP" => key_code = Some(Code::KeyP),
            "Q" | "KeyQ" => key_code = Some(Code::KeyQ),
            "R" | "KeyR" => key_code = Some(Code::KeyR),
            "S" | "KeyS" => key_code = Some(Code::KeyS),
            "T" | "KeyT" => key_code = Some(Code::KeyT),
            "U" | "KeyU" => key_code = Some(Code::KeyU),
            "V" | "KeyV" => key_code = Some(Code::KeyV),
            "W" | "KeyW" => key_code = Some(Code::KeyW),
            "X" | "KeyX" => key_code = Some(Code::KeyX),
            "Y" | "KeyY" => key_code = Some(Code::KeyY),
            "Z" | "KeyZ" => key_code = Some(Code::KeyZ),
            _ => {}
        }
    }

    let code = key_code?;
    let m_opt = if mods.is_empty() { None } else { Some(mods) };
    Some(HotKey::new(m_opt, code))
}

pub fn minimize_window_win32() {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_MINIMIZE};
        let saved = MAIN_HWND.load(Ordering::SeqCst);
        if saved != 0 {
            unsafe {
                ShowWindow(saved as usize as *mut std::ffi::c_void, SW_MINIMIZE);
            }
        }
    }
}
pub fn generate_neon_icon_rgba(size: u32, accent: (u8, u8, u8), bg: (u8, u8, u8)) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let c = (size as f32 - 1.0) * 0.5;
    let r_outer = c - 1.0;
    let r_ring = c * 0.72;
    let r_hole = c * 0.24;

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let d = (dx * dx + dy * dy).sqrt();
            if d > r_outer + 0.8 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let edge_aa = ((r_outer + 0.8 - d).clamp(0.0, 1.0) * 255.0) as u8;
                let ring_k = (1.0 - ((d - r_ring).abs() / (size as f32 * 0.085)).clamp(0.0, 1.0)).powf(1.4);
                let center_glow = (1.0 - (d / (r_hole * 1.9)).clamp(0.0, 1.0)) * 0.85;
                let k = ring_k.max(center_glow);
                let r = (bg.0 as f32 * (1.0 - k) + accent.0 as f32 * k) as u8;
                let g = (bg.1 as f32 * (1.0 - k) + accent.1 as f32 * k) as u8;
                let b = (bg.2 as f32 * (1.0 - k) + accent.2 as f32 * k) as u8;
                rgba.extend_from_slice(&[r, g, b, edge_aa]);
            }
        }
    }
    rgba
}

pub fn make_tray_icon_colored(accent: (u8, u8, u8), bg: (u8, u8, u8)) -> Option<tray_icon::Icon> {
    let rgba = generate_neon_icon_rgba(32, accent, bg);
    tray_icon::Icon::from_rgba(rgba, 32, 32).ok()
}
pub fn apply_taskbar_icon_win32(accent: (u8, u8, u8), bg: (u8, u8, u8)) -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        #[repr(C)]
        struct IconInfo { f_icon: i32, x_hot: u32, y_hot: u32, hbm_mask: isize, hbm_color: isize }
        #[link(name = "user32")]
        extern "system" {
            fn GetActiveWindow() -> isize;
            fn GetForegroundWindow() -> isize;
            fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
            fn CreateIconIndirect(piconinfo: *const IconInfo) -> isize;
            fn SendMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
            fn SetClassLongPtrW(hwnd: isize, index: i32, new_long: isize) -> usize;
            fn DestroyIcon(hicon: isize) -> i32;
        }
        #[link(name = "gdi32")]
        extern "system" {
            fn CreateBitmap(w: i32, h: i32, planes: u32, bpp: u32, bits: *const u8) -> isize;
            fn DeleteObject(ho: isize) -> i32;
        }

        let mut hwnd = MAIN_HWND.load(Ordering::Relaxed) as isize;
        if hwnd == 0 {
            hwnd = GetActiveWindow();
        }
        if hwnd == 0 {
            let fg = GetForegroundWindow();
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            if pid == std::process::id() { hwnd = fg; }
        }
        if hwnd == 0 { return false; }

        let size: i32 = 64;
        let mut bgra = generate_neon_icon_rgba(size as u32, accent, bg);
        for px in bgra.chunks_exact_mut(4) { px.swap(0, 2); }
        let mask_bits = vec![0u8; ((size * size) / 8) as usize];

        let hbm_color = CreateBitmap(size, size, 1, 32, bgra.as_ptr());
        let hbm_mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr());
        let info = IconInfo { f_icon: 1, x_hot: 0, y_hot: 0, hbm_mask, hbm_color };
        let hicon = CreateIconIndirect(&info);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);

        if hicon != 0 {
            SendMessageW(hwnd, 0x0080, 1, hicon);
            SendMessageW(hwnd, 0x0080, 0, hicon);
            SetClassLongPtrW(hwnd, -14, hicon);
            SetClassLongPtrW(hwnd, -34, hicon);
            let old = PREV_TASKBAR_HICON.swap(hicon, Ordering::SeqCst);
            if old != 0 && old != hicon {
                DestroyIcon(old);
            }
            return true;
        }
    }
    false
}

const DPAPI_PREFIX: &str = "dpapi:v1:";
const DPAPI_ENTROPY: &[u8] = b"Ostinato::Vault::v4::9f8a7b6c";

pub fn protect_secret(plain: &str) -> String {
    if plain.is_empty() || plain.starts_with(DPAPI_PREFIX) {
        return plain.to_string();
    }
    #[cfg(windows)]
    unsafe {
        use base64::Engine;
        #[repr(C)]
        struct DataBlob {
            cb_data: u32,
            pb_data: *mut u8,
        }
        #[link(name = "crypt32")]
        extern "system" {
            fn CryptProtectData(
                p_data_in: *const DataBlob,
                sz_data_descr: *const u16,
                p_optional_entropy: *const DataBlob,
                pv_reserved: *mut std::ffi::c_void,
                p_prompt_struct: *const std::ffi::c_void,
                dw_flags: u32,
                p_data_out: *mut DataBlob,
            ) -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn LocalFree(hmem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        }

        let mut raw = plain.as_bytes().to_vec();
        let mut ent = DPAPI_ENTROPY.to_vec();
        let in_blob = DataBlob { cb_data: raw.len() as u32, pb_data: raw.as_mut_ptr() };
        let ent_blob = DataBlob { cb_data: ent.len() as u32, pb_data: ent.as_mut_ptr() };
        let mut out_blob = DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };

        // CRYPTPROTECT_UI_FORBIDDEN = 0x01
        let ok = CryptProtectData(
            &in_blob,
            std::ptr::null(),
            &ent_blob,
            std::ptr::null_mut(),
            std::ptr::null(),
            0x01,
            &mut out_blob,
        );
        // Затираем временную копию открытого секрета в памяти
        for b in &mut raw {
            std::ptr::write_volatile(b, 0);
        }
        if ok != 0 && !out_blob.pb_data.is_null() && out_blob.cb_data > 0 {
            let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
            let b64 = base64::engine::general_purpose::STANDARD.encode(slice);
            LocalFree(out_blob.pb_data as *mut std::ffi::c_void);
            return format!("{}{}", DPAPI_PREFIX, b64);
        }
    }
    plain.to_string()
}

pub fn unprotect_secret(stored: &str) -> (String, bool) {
    let Some(b64) = stored.strip_prefix(DPAPI_PREFIX) else {
        return (stored.to_string(), !stored.is_empty());
    };
    #[cfg(windows)]
    unsafe {
        use base64::Engine;
        #[repr(C)]
        struct DataBlob {
            cb_data: u32,
            pb_data: *mut u8,
        }
        #[link(name = "crypt32")]
        extern "system" {
            fn CryptUnprotectData(
                p_data_in: *const DataBlob,
                ppsz_data_descr: *mut *mut u16,
                p_optional_entropy: *const DataBlob,
                pv_reserved: *mut std::ffi::c_void,
                p_prompt_struct: *const std::ffi::c_void,
                dw_flags: u32,
                p_data_out: *mut DataBlob,
            ) -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn LocalFree(hmem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        }

        if let Ok(mut enc) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
            let mut ent = DPAPI_ENTROPY.to_vec();
            let in_blob = DataBlob { cb_data: enc.len() as u32, pb_data: enc.as_mut_ptr() };
            let ent_blob = DataBlob { cb_data: ent.len() as u32, pb_data: ent.as_mut_ptr() };
            let mut out_blob = DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };

            let ok = CryptUnprotectData(
                &in_blob,
                std::ptr::null_mut(),
                &ent_blob,
                std::ptr::null_mut(),
                std::ptr::null(),
                0x01,
                &mut out_blob,
            );
            if ok != 0 && !out_blob.pb_data.is_null() {
                let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
                let plain = String::from_utf8_lossy(slice).into_owned();
                std::ptr::write_bytes(out_blob.pb_data, 0, out_blob.cb_data as usize);
                LocalFree(out_blob.pb_data as *mut std::ffi::c_void);
                return (plain, false);
            }
        }
    }
    (String::new(), false)
}

// ============================================================================
// Нативное всплывающее мини-окно (OSD) при переключении трека в режиме сна
// Работает поверх всех окон без перехвата фокуса и без пробуждения GPU/egui
// ============================================================================

static SLEEP_TOAST_GEN: AtomicU64 = AtomicU64::new(0);

// Per-window HBITMAP хранится в GWLP_USERDATA (-21), без глобальной гонки

pub struct SleepToastInfo {
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub provider_rgb: (u8, u8, u8),
    pub accent_rgb: (u8, u8, u8),
    pub bg_rgb: (u8, u8, u8),
    pub border_rgb: (u8, u8, u8),
}

pub fn dismiss_sleep_toast() {
    SLEEP_TOAST_GEN.fetch_add(1, Ordering::SeqCst);
}

pub fn show_sleep_track_toast(info: SleepToastInfo) {
    let gen = SLEEP_TOAST_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    #[cfg(windows)]
    {
        std::thread::spawn(move || {
            run_win32_sleep_toast(info, gen);
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (info, gen);
    }
}

#[cfg(windows)]
fn run_win32_sleep_toast(info: SleepToastInfo, gen: u64) {
    use std::ffi::c_void;
    use std::sync::Once;
    use std::time::{Duration, Instant};

    const TOAST_W: i32 = 318;
    const TOAST_H: i32 = 74;
    const WM_PAINT: u32 = 0x000F;
    const WM_ERASEBKGND: u32 = 0x0014;
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const SW_SHOWNOACTIVATE: i32 = 4;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const LWA_ALPHA: u32 = 0x0000_0002;
    const SPI_GETWORKAREA: u32 = 0x0030;
    const PM_REMOVE: u32 = 0x0001;
    const SRCCOPY: u32 = 0x00CC_0020;
    const DT_LEFT: u32 = 0x0000_0000;
    const DT_VCENTER: u32 = 0x0000_0004;
    const DT_SINGLELINE: u32 = 0x0000_0020;
    const DT_NOPREFIX: u32 = 0x0000_0800;
    const DT_END_ELLIPSIS: u32 = 0x0000_8000;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RectW { left: i32, top: i32, right: i32, bottom: i32 }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PointW { x: i32, y: i32 }

    #[repr(C)]
    struct MsgW {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: PointW,
    }

    #[repr(C)]
    struct PaintStructW {
        hdc: isize,
        f_erase: i32,
        rc_paint: RectW,
        f_restore: i32,
        f_inc_update: i32,
        rgb_reserved: [u8; 32],
    }

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(isize, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: isize,
        h_icon: isize,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: isize,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [u32; 1],
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassExW(wc: *const WndClassExW) -> u16;
        fn CreateWindowExW(
            ex_style: u32, class_name: *const u16, window_name: *const u16, style: u32,
            x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, inst: isize, param: *mut c_void,
        ) -> isize;
        fn DestroyWindow(hwnd: isize) -> i32;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn SetLayeredWindowAttributes(hwnd: isize, cr_key: u32, b_alpha: u8, dw_flags: u32) -> i32;
        fn SetWindowRgn(hwnd: isize, hrgn: isize, b_redraw: i32) -> i32;
        fn SystemParametersInfoW(ui_action: u32, ui_param: u32, pv_param: *mut c_void, f_win_ini: u32) -> i32;
        fn PeekMessageW(lp_msg: *mut MsgW, hwnd: isize, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(lp_msg: *const MsgW) -> i32;
        fn DispatchMessageW(lp_msg: *const MsgW) -> isize;
        fn DefWindowProcW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn BeginPaint(hwnd: isize, lp_paint: *mut PaintStructW) -> isize;
        fn EndPaint(hwnd: isize, lp_paint: *const PaintStructW) -> i32;
        fn InvalidateRect(hwnd: isize, lp_rect: *const RectW, b_erase: i32) -> i32;
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
        fn DrawTextW(hdc: isize, text: *const u16, count: i32, rect: *mut RectW, format: u32) -> i32;
        fn SetWindowLongPtrW(hwnd: isize, index: i32, new_long: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: isize) -> isize;
        fn DeleteDC(hdc: isize) -> i32;
        fn CreateDIBSection(
            hdc: isize, pbmi: *const BitmapInfo, usage: u32,
            ppv_bits: *mut *mut u8, h_section: isize, offset: u32,
        ) -> isize;
        fn SelectObject(hdc: isize, hgdiobj: isize) -> isize;
        fn DeleteObject(ho: isize) -> i32;
        fn BitBlt(
            hdc_dest: isize, x: i32, y: i32, cx: i32, cy: i32,
            hdc_src: isize, x1: i32, y1: i32, rop: u32,
        ) -> i32;
        fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> isize;
        fn CreateFontW(
            height: i32, width: i32, escapement: i32, orientation: i32, weight: i32,
            italic: u32, underline: u32, strikeout: u32, charset: u32,
            out_prec: u32, clip_prec: u32, quality: u32, pitch_and_family: u32,
            face_name: *const u16,
        ) -> isize;
        fn SetBkMode(hdc: isize, mode: i32) -> i32;
        fn SetTextColor(hdc: isize, color: u32) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
    }

    unsafe extern "system" fn toast_wnd_proc(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PaintStructW = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let hbmp = GetWindowLongPtrW(hwnd, -21);
                if hdc != 0 && hbmp != 0 {
                    let mem_dc = CreateCompatibleDC(hdc);
                    if mem_dc != 0 {
                        let old = SelectObject(mem_dc, hbmp);
                        BitBlt(hdc, 0, 0, TOAST_W, TOAST_H, mem_dc, 0, 0, SRCCOPY);
                        SelectObject(mem_dc, old);
                        DeleteDC(mem_dc);
                    }
                }
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[inline]
    fn colorref(rgb: (u8, u8, u8)) -> u32 {
        ((rgb.2 as u32) << 16) | ((rgb.1 as u32) << 8) | (rgb.0 as u32)
    }

    // 1. Грузим мини-обложку 96px (быстрый таймаут 1.5с, чтобы тост не тормозил)
    let cover_rgba: Option<image::RgbaImage> = info.cover_url.as_deref().and_then(|raw_u| {
        if SLEEP_TOAST_GEN.load(Ordering::Relaxed) != gen {
            return None;
        }
        let small_url = if raw_u.contains("400x400") {
            raw_u.replace("400x400", "100x100")
        } else if raw_u.contains("-t500x500") {
            raw_u.replace("-t500x500", "-large")
        } else if raw_u.contains("=w544-h544") {
            raw_u.replace("=w544-h544", "=w96-h96")
        } else {
            raw_u.to_string()
        };
        let bytes: Vec<u8> = if let Some(fp) = small_url.strip_prefix("file://") {
            std::fs::read(fp).ok()?
        } else {
            let cl = crate::net_proxy::apply_global_proxy(
                reqwest::blocking::Client::builder()
                    .timeout(Duration::from_millis(1500)),
            )
            .build()
            .ok()?;
            cl.get(&small_url).send().ok()?.bytes().ok()?.to_vec()
        };
        let img = image::load_from_memory(&bytes).ok()?;
        Some(img.resize_to_fill(52, 52, image::imageops::FilterType::Triangle).to_rgba8())
    });

    if SLEEP_TOAST_GEN.load(Ordering::Relaxed) != gen {
        return;
    }

    // 2. Рендерим карточку в программный 32-bit BGRA буфер (фон, мягкое свечение, обложка, точка сервиса)
    let w = TOAST_W as usize;
    let h = TOAST_H as usize;
    let mut bgra = vec![0u8; w * h * 4];
    let bg = info.bg_rgb;
    let acc = info.accent_rgb;
    let brd = (
        ((info.border_rgb.0 as u16 * 2 + acc.0 as u16) / 3) as u8,
        ((info.border_rgb.1 as u16 * 2 + acc.1 as u16) / 3) as u8,
        ((info.border_rgb.2 as u16 * 2 + acc.2 as u16) / 3) as u8,
    );

    let blend_px = |buf: &mut [u8], x: usize, y: usize, r: u8, g: u8, b: u8, a: f32| {
        if x >= w || y >= h || a <= 0.001 {
            return;
        }
        let k = a.clamp(0.0, 1.0);
        let inv = 1.0 - k;
        let idx = (y * w + x) * 4;
        buf[idx] = (buf[idx] as f32 * inv + b as f32 * k) as u8;
        buf[idx + 1] = (buf[idx + 1] as f32 * inv + g as f32 * k) as u8;
        buf[idx + 2] = (buf[idx + 2] as f32 * inv + r as f32 * k) as u8;
        buf[idx + 3] = 255;
    };

    // Фон + мягкое свечение акцента слева (за обложкой) + рамка по периметру
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - 36.0;
            let dy = y as f32 - (h as f32 * 0.5);
            let dist = (dx * dx + dy * dy).sqrt();
            let glow = (1.0 - (dist / 135.0).clamp(0.0, 1.0)).powf(2.2) * 0.22;
            let r = (bg.0 as f32 * (1.0 - glow) + acc.0 as f32 * glow).min(255.0) as u8;
            let g = (bg.1 as f32 * (1.0 - glow) + acc.1 as f32 * glow).min(255.0) as u8;
            let b = (bg.2 as f32 * (1.0 - glow) + acc.2 as f32 * glow).min(255.0) as u8;
            let idx = (y * w + x) * 4;
            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = 255;

            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                blend_px(&mut bgra, x, y, brd.0, brd.1, brd.2, 0.72);
            }
        }
    }

    // Тонкая неоновая вертикальная полоска слева
    for y in 16..(h - 16) {
        for x in 2..5 {
            blend_px(&mut bgra, x, y, acc.0, acc.1, acc.2, 0.92);
        }
    }

    // Обложка 52x52 со скруглением r=8px в (11, 11)
    let (cx0, cy0, csz, crad) = (11usize, 11usize, 52usize, 8.0_f32);
    let fallback_icon = if cover_rgba.is_none() {
        Some(generate_neon_icon_rgba(52, acc, bg))
    } else {
        None
    };

    for ly in 0..csz {
        for lx in 0..csz {
            let fx = lx as f32 + 0.5;
            let fy = ly as f32 + 0.5;
            let s = csz as f32;
            let qx = (fx - s * 0.5).abs() - (s * 0.5 - crad);
            let qy = (fy - s * 0.5).abs() - (s * 0.5 - crad);
            let sdf = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - crad;
            let mask = (0.5 - sdf).clamp(0.0, 1.0);
            if mask <= 0.01 {
                continue;
            }
            if let Some(ref cov) = cover_rgba {
                let px = cov.get_pixel(lx as u32, ly as u32).0;
                blend_px(&mut bgra, cx0 + lx, cy0 + ly, px[0], px[1], px[2], mask * (px[3] as f32 / 255.0));
            } else if let Some(ref ic) = fallback_icon {
                let i = (ly * csz + lx) * 4;
                blend_px(&mut bgra, cx0 + lx, cy0 + ly, ic[i], ic[i + 1], ic[i + 2], mask * (ic[i + 3] as f32 / 255.0));
            }
        }
    }

    // Цветной кружок источника (YM жёлтый / YTM красный / SC оранжевый / Local стальной) рядом со строкой артиста
    let (dot_cx, dot_cy, dot_r) = (78.5_f32, 49.5_f32, 3.6_f32);
    let (pr, pg, pb) = info.provider_rgb;
    for y in 42..57 {
        for x in 71..86 {
            let d = (x as f32 + 0.5 - dot_cx).hypot(y as f32 + 0.5 - dot_cy);
            let a_glow = (1.0 - (d / (dot_r + 3.5)).clamp(0.0, 1.0)).powf(2.0) * 0.35;
            if a_glow > 0.01 {
                blend_px(&mut bgra, x, y, pr, pg, pb, a_glow);
            }
            let a_core = (dot_r + 0.6 - d).clamp(0.0, 1.0);
            if a_core > 0.01 {
                blend_px(&mut bgra, x, y, pr, pg, pb, a_core);
            }
        }
    }

    // 3. Создаём GDI DIB-секцию и врисовываем чёткий шрифт Segoe UI (название + артист)
    unsafe {
        static REG_ONCE: Once = Once::new();
        let class_name = to_wide("OstinatoSleepToastWnd");
        let h_inst = GetModuleHandleW(std::ptr::null());

        REG_ONCE.call_once(|| {
            let wc = WndClassExW {
                cb_size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                lpfn_wnd_proc: toast_wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: h_inst,
                h_icon: 0,
                h_cursor: 0,
                hbr_background: 0,
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
                h_icon_sm: 0,
            };
            RegisterClassExW(&wc);
        });

        let screen_dc = GetDC(0);
        if screen_dc == 0 {
            return;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BitmapInfo {
            bmi_header: BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: TOAST_W,
                bi_height: -TOAST_H, // top-down
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: 0, // BI_RGB
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [0],
        };
        let mut bits_ptr: *mut u8 = std::ptr::null_mut();
        let hbmp = CreateDIBSection(mem_dc, &bmi, 0, &mut bits_ptr, 0, 0);
        if hbmp == 0 || bits_ptr.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(0, screen_dc);
            return;
        }

        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits_ptr, bgra.len());
        let old_bmp = SelectObject(mem_dc, hbmp);
        SetBkMode(mem_dc, 1); // TRANSPARENT

        let face = to_wide("Segoe UI");
        let font_title = CreateFontW(-16, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        let font_artist = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());

        let old_f = SelectObject(mem_dc, font_title);
        SetTextColor(mem_dc, colorref((246, 249, 255)));
        let title_w = to_wide(&info.title);
        let mut r_title = RectW { left: 74, top: 14, right: TOAST_W - 14, bottom: 37 };
        DrawTextW(
            mem_dc,
            title_w.as_ptr(),
            (title_w.len().saturating_sub(1)) as i32,
            &mut r_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        SelectObject(mem_dc, font_artist);
        SetTextColor(mem_dc, colorref((166, 178, 198)));
        let artist_w = to_wide(&info.artist);
        let mut r_artist = RectW { left: 89, top: 38, right: TOAST_W - 14, bottom: 60 };
        DrawTextW(
            mem_dc,
            artist_w.as_ptr(),
            (artist_w.len().saturating_sub(1)) as i32,
            &mut r_artist,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        SelectObject(mem_dc, old_f);
        SelectObject(mem_dc, old_bmp);
        DeleteObject(font_title);
        DeleteObject(font_artist);
        DeleteDC(mem_dc);
        ReleaseDC(0, screen_dc);

        if SLEEP_TOAST_GEN.load(Ordering::Relaxed) != gen {
            DeleteObject(hbmp);
            return;
        }

        // Определяем правый верхний угол рабочей области монитора
        let mut work = RectW { left: 0, top: 0, right: 1920, bottom: 1080 };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as *mut c_void, 0);
        let target_x = work.right - TOAST_W - 18;
        let target_y = work.top + 18;

        let ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            target_x + 18,
            target_y,
            TOAST_W,
            TOAST_H,
            0,
            0,
            h_inst,
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            DeleteObject(hbmp);
            return;
        }
        SetWindowLongPtrW(hwnd, -21, hbmp);

        let rgn = CreateRoundRectRgn(0, 0, TOAST_W + 1, TOAST_H + 1, 22, 22);
        if rgn != 0 {
            SetWindowRgn(hwnd, rgn, 1);
        }
        SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        InvalidateRect(hwnd, std::ptr::null(), 0);

        let pump = |hw: isize| {
            let mut m: MsgW = std::mem::zeroed();
            while PeekMessageW(&mut m, hw, 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        };

        // Плавный выезд и появление (~200 мс)
        let t_in = Instant::now();
        while t_in.elapsed() < Duration::from_millis(200) {
            if SLEEP_TOAST_GEN.load(Ordering::Relaxed) != gen {
                break;
            }
            let p = (t_in.elapsed().as_secs_f32() / 0.20).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - p).powi(3);
            let cur_x = target_x + ((1.0 - ease) * 18.0) as i32;
            let alpha = (ease * 242.0) as u8;
            SetWindowPos(hwnd, 0, cur_x, target_y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
            pump(hwnd);
            std::thread::sleep(Duration::from_millis(14));
        }

        if SLEEP_TOAST_GEN.load(Ordering::Relaxed) == gen {
            SetWindowPos(hwnd, 0, target_x, target_y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            SetLayeredWindowAttributes(hwnd, 0, 242, LWA_ALPHA);
            pump(hwnd);
        }

        // Удержание ~3.8 сек
        let t_hold = Instant::now();
        while t_hold.elapsed() < Duration::from_millis(3800) {
            if SLEEP_TOAST_GEN.load(Ordering::Relaxed) != gen {
                break;
            }
            pump(hwnd);
            std::thread::sleep(Duration::from_millis(35));
        }

        // Плавное исчезновение (~240 мс)
        let t_out = Instant::now();
        while t_out.elapsed() < Duration::from_millis(240) {
            let p = (t_out.elapsed().as_secs_f32() / 0.24).clamp(0.0, 1.0);
            let alpha = ((1.0 - p * p) * 242.0) as u8;
            SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
            pump(hwnd);
            std::thread::sleep(Duration::from_millis(15));
        }

        SetWindowLongPtrW(hwnd, -21, 0);
        DestroyWindow(hwnd);
        DeleteObject(hbmp);
    }
}

// ============================================================================
// Windows Job Object: гарантированное уничтожение дерева процессов (yt-dlp + qjs.exe)
// ============================================================================

pub struct ProcessTreeGuard {
    #[cfg(windows)]
    job: isize,
    pid: u32,
}

impl ProcessTreeGuard {
    pub fn terminate_tree(&mut self) {
        #[cfg(windows)]
        unsafe {
            #[link(name = "kernel32")]
            extern "system" {
                fn TerminateJobObject(hjob: isize, exit_code: u32) -> i32;
                fn CloseHandle(hobject: isize) -> i32;
            }
            if self.job != 0 {
                TerminateJobObject(self.job, 1);
                CloseHandle(self.job);
                self.job = 0;
                return;
            }
        }
        kill_process_tree_fallback(self.pid);
    }
}

impl Drop for ProcessTreeGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            #[link(name = "kernel32")]
            extern "system" {
                fn TerminateJobObject(hjob: isize, exit_code: u32) -> i32;
                fn CloseHandle(hobject: isize) -> i32;
            }
            if self.job != 0 {
                TerminateJobObject(self.job, 1);
                CloseHandle(self.job);
                self.job = 0;
            }
        }
    }
}

pub fn kill_process_tree_fallback(pid: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000);
        let _ = cmd.status();
    }
}

pub fn bind_child_to_kill_job(child: &std::process::Child) -> ProcessTreeGuard {
    let pid = child.id();
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::AsRawHandle;

        #[repr(C)]
        struct JobBasicLimitInfo {
            per_process_user_time_limit: i64,
            per_job_user_time_limit: i64,
            limit_flags: u32,
            min_working_set: usize,
            max_working_set: usize,
            active_process_limit: u32,
            affinity: usize,
            priority_class: u32,
            scheduling_class: u32,
        }

        #[repr(C)]
        struct JobExtendedLimitInfo {
            basic: JobBasicLimitInfo,
            io_info: [u64; 6],
            process_memory_limit: usize,
            job_memory_limit: usize,
            peak_process_memory_used: usize,
            peak_job_memory_used: usize,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn CreateJobObjectW(attrs: *const std::ffi::c_void, name: *const u16) -> isize;
            fn SetInformationJobObject(
                hjob: isize,
                info_class: u32,
                info: *const std::ffi::c_void,
                info_len: u32,
            ) -> i32;
            fn AssignProcessToJobObject(hjob: isize, hprocess: isize) -> i32;
            fn CloseHandle(hobject: isize) -> i32;
        }

        const JOB_OBJECT_EXTENDED_LIMIT_INFO: u32 = 9;
        const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;

        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job != 0 {
            let mut info: JobExtendedLimitInfo = std::mem::zeroed();
            info.basic.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok_info = SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFO,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JobExtendedLimitInfo>() as u32,
            );
            let proc_handle = child.as_raw_handle() as isize;
            if ok_info != 0 && AssignProcessToJobObject(job, proc_handle) != 0 {
                return ProcessTreeGuard { job, pid };
            }
            CloseHandle(job);
        }
        return ProcessTreeGuard { job: 0, pid };
    }
    #[cfg(not(windows))]
    {
        ProcessTreeGuard { pid }
    }
}

#[cfg(target_os = "windows")]
pub fn ensure_windows_integration() {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_SHELL_LINK: Guid = Guid {
        data1: 0x00021401,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ISHELL_LINK_W: Guid = Guid {
        data1: 0x000214F9,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IPERSIST_FILE: Guid = Guid {
        data1: 0x0000010B,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    #[repr(C)]
    struct IShellLinkWVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_path: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32,
        get_id_list: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
        set_id_list: unsafe extern "system" fn(*mut c_void, *const c_void) -> i32,
        get_description: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> i32,
        set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
        get_working_directory: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> i32,
        set_working_directory: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
        get_arguments: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> i32,
        set_arguments: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
        get_hotkey: unsafe extern "system" fn(*mut c_void, *mut u16) -> i32,
        set_hotkey: unsafe extern "system" fn(*mut c_void, u16) -> i32,
        get_show_cmd: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32,
        set_show_cmd: unsafe extern "system" fn(*mut c_void, i32) -> i32,
        get_icon_location: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut i32) -> i32,
        set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
        set_relative_path: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32,
        resolve: unsafe extern "system" fn(*mut c_void, isize, u32) -> i32,
        set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    }

    #[repr(C)]
    struct IPersistFileVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_class_id: unsafe extern "system" fn(*mut c_void, *mut Guid) -> i32,
        is_dirty: unsafe extern "system" fn(*mut c_void) -> i32,
        load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32,
        save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
        save_completed: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
        get_cur_file: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32,
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
        fn CoUninitialize();
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            hkey: isize,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const c_void,
            phk_result: *mut isize,
            lpdw_disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hkey: isize,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
        fn SHChangeNotify(w_event_id: i32, u_flags: u32, dw_item1: *const c_void, dw_item2: *const c_void);
    }

    fn to_wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    let Ok(exe_path) = std::env::current_exe() else { return };
    let exe_str = exe_path.to_string_lossy().to_string();
    let work_dir_path = exe_path.parent().map(|p| p.to_path_buf()).unwrap_or_default();

    // 1. Снимаем NTFS-метку «скачано из интернета» (:Zone.Identifier), чтобы SmartScreen не блокировал повторные запуски
    let _ = std::fs::remove_file(format!("{}:Zone.Identifier", exe_str));

    unsafe {
        // 2. Явный AppUserModelID для корректной привязки иконки на панели задач Windows
        let app_id = to_wide(std::ffi::OsStr::new("Ostinato.MusicPlayer.5"));
        let _ = SetCurrentProcessExplicitAppUserModelID(app_id.as_ptr());

        // 3. Регистрируем App Paths в HKCU (без дочерних процессов — 100% нативный Win32 Registry API)
        const HKEY_CURRENT_USER: isize = -2147483647i32 as isize;
        const KEY_WRITE: u32 = 0x20006;
        const REG_SZ: u32 = 1;
        let subkey = to_wide(std::ffi::OsStr::new(
            r"Software\Microsoft\Windows\CurrentVersion\App Paths\ostinato.exe",
        ));
        let mut hkey: isize = 0;
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        ) == 0
        {
            let exe_w = to_wide(exe_path.as_os_str());
            let dir_w = to_wide(work_dir_path.as_os_str());
            let path_name = to_wide(std::ffi::OsStr::new("Path"));
            let _ = RegSetValueExW(
                hkey,
                std::ptr::null(),
                0,
                REG_SZ,
                exe_w.as_ptr() as *const u8,
                (exe_w.len() * 2) as u32,
            );
            let _ = RegSetValueExW(
                hkey,
                path_name.as_ptr(),
                0,
                REG_SZ,
                dir_w.as_ptr() as *const u8,
                (dir_w.len() * 2) as u32,
            );
            let _ = RegCloseKey(hkey);
        }

        // 4. Создаём/обновляем ярлык в меню «Пуск» через нативный COM IShellLinkW (без PowerShell)
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let mut lnk_path = std::path::PathBuf::from(appdata);
            lnk_path.push(r"Microsoft\Windows\Start Menu\Programs");
            let _ = std::fs::create_dir_all(&lnk_path);
            lnk_path.push("Ostinato.lnk");

            let hr_init = CoInitializeEx(std::ptr::null_mut(), 0x2); // COINIT_APARTMENTTHREADED
            let mut shell_link: *mut c_void = std::ptr::null_mut();
            let hr_create = CoCreateInstance(
                &CLSID_SHELL_LINK,
                std::ptr::null_mut(),
                1, // CLSCTX_INPROC_SERVER
                &IID_ISHELL_LINK_W,
                &mut shell_link,
            );
            if hr_create >= 0 && !shell_link.is_null() {
                let vtbl = *(shell_link as *const *const IShellLinkWVtbl);
                let exe_w = to_wide(exe_path.as_os_str());
                let dir_w = to_wide(work_dir_path.as_os_str());
                let desc_w = to_wide(std::ffi::OsStr::new("Ostinato Music Player"));
                let _ = ((*vtbl).set_path)(shell_link, exe_w.as_ptr());
                let _ = ((*vtbl).set_working_directory)(shell_link, dir_w.as_ptr());
                let _ = ((*vtbl).set_description)(shell_link, desc_w.as_ptr());
                let _ = ((*vtbl).set_icon_location)(shell_link, exe_w.as_ptr(), 0);

                let mut persist_file: *mut c_void = std::ptr::null_mut();
                let hr_qi = ((*vtbl).query_interface)(shell_link, &IID_IPERSIST_FILE, &mut persist_file);
                if hr_qi >= 0 && !persist_file.is_null() {
                    let pf_vtbl = *(persist_file as *const *const IPersistFileVtbl);
                    let lnk_w = to_wide(lnk_path.as_os_str());
                    let _ = ((*pf_vtbl).save)(persist_file, lnk_w.as_ptr(), 1);
                    let _ = ((*pf_vtbl).release)(persist_file);
                }
                let _ = ((*vtbl).release)(shell_link);
            }
            if hr_init >= 0 {
                CoUninitialize();
            }

            // Уведомляем оболочку Windows обновить индекс меню Пуск и кэш иконок
            let lnk_w = to_wide(lnk_path.as_os_str());
            SHChangeNotify(0x00000002, 0x0005, lnk_w.as_ptr() as *const c_void, std::ptr::null()); // SHCNE_CREATE | SHCNF_PATHW
            SHChangeNotify(0x08000000, 0x0000, std::ptr::null(), std::ptr::null()); // SHCNE_ASSOCCHANGED
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn ensure_windows_integration() {}


pub fn get_main_hwnd() -> u64 {
    MAIN_HWND.load(Ordering::Relaxed)
}

#[cfg(target_os = "windows")]
pub fn local_hour_of_day() -> u8 {
    #[repr(C)]
    struct SystemTimeWin {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
    }
    let mut st = SystemTimeWin {
        w_year: 0,
        w_month: 0,
        w_day_of_week: 0,
        w_day: 0,
        w_hour: 12,
        w_minute: 0,
        w_second: 0,
        w_milliseconds: 0,
    };
    unsafe { GetLocalTime(&mut st) };
    (st.w_hour as u8).min(23)
}

#[cfg(not(target_os = "windows"))]
pub fn local_hour_of_day() -> u8 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ((secs / 3600) % 24) as u8
}

// =========================================================================
// Автозапуск с Windows (HKCU\Software\Microsoft\Windows\CurrentVersion\Run)
// =========================================================================

#[cfg(target_os = "windows")]
pub fn is_autostart_enabled() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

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

    let to_w = |s: &str| -> Vec<u16> { OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect() };
    const HKEY_CURRENT_USER: isize = -2147483647i32 as isize;
    const KEY_READ: u32 = 0x20019;
    let subkey = to_w(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let val_name = to_w("Ostinato");
    unsafe {
        let mut hkey: isize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let mut sz: u32 = 0;
        let ok = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sz,
        ) == 0
            && sz > 2;
        RegCloseKey(hkey);
        ok
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_autostart_enabled() -> bool {
    false
}

#[cfg(target_os = "windows")]
pub fn set_autostart_enabled(enable: bool) -> bool {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            hkey: isize,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const c_void,
            phk_result: *mut isize,
            lpdw_disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hkey: isize,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegDeleteValueW(hkey: isize, lp_value_name: *const u16) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    let to_w = |s: &str| -> Vec<u16> { OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect() };
    const HKEY_CURRENT_USER: isize = -2147483647i32 as isize;
    const KEY_WRITE: u32 = 0x20006;
    const REG_SZ: u32 = 1;

    let subkey = to_w(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let val_name = to_w("Ostinato");
    unsafe {
        let mut hkey: isize = 0;
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        ) != 0
        {
            return false;
        }
        let ok = if enable {
            if let Ok(exe) = std::env::current_exe() {
                let cmd_line = format!("\"{}\" --minimized", exe.to_string_lossy());
                let data_w = to_w(&cmd_line);
                RegSetValueExW(
                    hkey,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    data_w.as_ptr() as *const u8,
                    (data_w.len() * 2) as u32,
                ) == 0
            } else {
                false
            }
        } else {
            let rc = RegDeleteValueW(hkey, val_name.as_ptr());
            rc == 0 || rc == 2 // ERROR_FILE_NOT_FOUND
        };
        RegCloseKey(hkey);
        ok
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_autostart_enabled(_enable: bool) -> bool {
    false
}

// =========================================================================
// Копирование RGBA-картинки (PNG-карточки оценки) прямо в буфер обмена Windows (CF_DIB)
// =========================================================================

#[cfg(target_os = "windows")]
pub fn copy_rgba_to_clipboard_win32(rgba: &[u8], width: u32, height: u32) -> bool {
    use std::ffi::c_void;

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd_new_owner: isize) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
        fn CloseClipboard() -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    let px_bytes = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rgba.len() < px_bytes || width == 0 || height == 0 {
        return false;
    }
    let hdr_size = std::mem::size_of::<BitmapInfoHeader>();
    let total_size = hdr_size + px_bytes;

    const GMEM_MOVEABLE: u32 = 0x0002;
    const CF_DIB: u32 = 8;

    unsafe {
        let h_mem = GlobalAlloc(GMEM_MOVEABLE, total_size);
        if h_mem.is_null() {
            return false;
        }
        let ptr = GlobalLock(h_mem) as *mut u8;
        if ptr.is_null() {
            GlobalFree(h_mem);
            return false;
        }
        let hdr = BitmapInfoHeader {
            bi_size: hdr_size as u32,
            bi_width: width as i32,
            bi_height: height as i32, // bottom-up DIB — максимально совместим с Telegram и Discord
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0, // BI_RGB
            bi_size_image: px_bytes as u32,
            bi_x_pels_per_meter: 3780,
            bi_y_pels_per_meter: 3780,
            bi_clr_used: 0,
            bi_clr_important: 0,
        };
        std::ptr::copy_nonoverlapping(&hdr as *const BitmapInfoHeader as *const u8, ptr, hdr_size);
        let dst = std::slice::from_raw_parts_mut(ptr.add(hdr_size), px_bytes);
        let stride = (width as usize) * 4;
        for y in 0..(height as usize) {
            let src_row = &rgba[(height as usize - 1 - y) * stride..(height as usize - y) * stride];
            let dst_row = &mut dst[y * stride..(y + 1) * stride];
            for x in 0..(width as usize) {
                let i = x * 4;
                dst_row[i] = src_row[i + 2];     // B
                dst_row[i + 1] = src_row[i + 1]; // G
                dst_row[i + 2] = src_row[i];     // R
                dst_row[i + 3] = src_row[i + 3]; // A
            }
        }
        GlobalUnlock(h_mem);

        if OpenClipboard(0) == 0 {
            GlobalFree(h_mem);
            return false;
        }
        EmptyClipboard();
        let res = SetClipboardData(CF_DIB, h_mem);
        CloseClipboard();
        if res.is_null() {
            GlobalFree(h_mem);
            return false;
        }
        true
    }
}

#[cfg(not(target_os = "windows"))]
pub fn copy_rgba_to_clipboard_win32(_rgba: &[u8], _width: u32, _height: u32) -> bool {
    false
}


// =========================================================================
// Рабочая область монитора и глобальная позиция курсора (для десктоп-маскота Ости)
// =========================================================================

#[cfg(target_os = "windows")]
pub fn get_primary_work_area() -> (i32, i32, i32, i32) {
    use std::ffi::c_void;
    const SPI_GETWORKAREA: u32 = 0x0030;
    #[repr(C)]
    struct RectW {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(ui_action: u32, ui_param: u32, pv_param: *mut c_void, f_win_ini: u32) -> i32;
    }
    let mut work = RectW { left: 0, top: 0, right: 1920, bottom: 1040 };
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as *mut c_void, 0);
    }
    (work.left, work.top, work.right, work.bottom)
}

#[cfg(not(target_os = "windows"))]
pub fn get_primary_work_area() -> (i32, i32, i32, i32) {
    (0, 0, 1920, 1040)
}

#[cfg(target_os = "windows")]
pub fn get_cursor_pos_screen() -> Option<(i32, i32)> {
    #[repr(C)]
    struct PointW {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(lp_point: *mut PointW) -> i32;
    }
    let mut pt = PointW { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut pt) != 0 {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn get_cursor_pos_screen() -> Option<(i32, i32)> {
    None
}


#[cfg(target_os = "windows")]
pub fn is_primary_mouse_down() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(v_key: i32) -> i16;
        fn GetSystemMetrics(n_index: i32) -> i32;
    }
    const SM_SWAPBUTTON: i32 = 23;
    const VK_LBUTTON: i32 = 0x01;
    const VK_RBUTTON: i32 = 0x02;
    unsafe {
        let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        (GetAsyncKeyState(vk) as u16 & 0x8000) != 0
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_primary_mouse_down() -> bool {
    true
}

/// Находит Win32 HWND окна текущего процесса по заголовку (0 если окно ещё не создано или закрыто)
#[cfg(target_os = "windows")]
pub fn find_own_window_by_title(window_title: &str) -> isize {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
    }
    let wide: Vec<u16> = window_title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        if hwnd == 0 {
            return 0;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == std::process::id() { hwnd } else { 0 }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn find_own_window_by_title(_window_title: &str) -> isize {
    0
}

/// Включает настоящую попиксельную DWM-прозрачность для дочернего OpenGL-окна десктоп-маскота на Windows 10/11
/// (обходит баг eframe 0.29 / emilk/egui#3632, где у дочерних viewport не вызывается DwmEnableBlurBehindWindow).
/// Возвращает Some(hwnd) при успешном применении к окну текущего процесса.
#[cfg(target_os = "windows")]
pub fn configure_transparent_overlay_window(window_title: &str) -> Option<isize> {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    #[repr(C)]
    struct DwmBlurBehind {
        dw_flags: u32,
        f_enable: i32,
        h_rgn_blur: isize,
        f_transition_on_maximized: i32,
    }

    #[repr(C)]
    struct DwmMargins {
        cx_left_width: i32,
        cx_right_width: i32,
        cy_top_height: i32,
        cy_bottom_height: i32,
    }

    type DwmSetWindowAttrFn = unsafe extern "system" fn(isize, u32, *const c_void, u32) -> i32;
    type DwmBlurBehindFn = unsafe extern "system" fn(isize, *const DwmBlurBehind) -> i32;
    type DwmExtendFrameFn = unsafe extern "system" fn(isize, *const DwmMargins) -> i32;

    struct DwmProcs {
        set_attr: Option<DwmSetWindowAttrFn>,
        blur_behind: Option<DwmBlurBehindFn>,
        extend_frame: Option<DwmExtendFrameFn>,
    }

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> isize;
        fn DeleteObject(ho: isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> isize;
        fn GetProcAddress(h_module: isize, lp_proc_name: *const u8) -> *const c_void;
    }

    static DWM: OnceLock<DwmProcs> = OnceLock::new();
    let dwm = DWM.get_or_init(|| unsafe {
        let h_dwm = LoadLibraryA(b"dwmapi.dll\0".as_ptr());
        if h_dwm == 0 {
            return DwmProcs { set_attr: None, blur_behind: None, extend_frame: None };
        }
        let p_set = GetProcAddress(h_dwm, b"DwmSetWindowAttribute\0".as_ptr());
        let p_blur = GetProcAddress(h_dwm, b"DwmEnableBlurBehindWindow\0".as_ptr());
        let p_ext = GetProcAddress(h_dwm, b"DwmExtendFrameIntoClientArea\0".as_ptr());
        DwmProcs {
            set_attr: if p_set.is_null() { None } else { Some(std::mem::transmute(p_set)) },
            blur_behind: if p_blur.is_null() { None } else { Some(std::mem::transmute(p_blur)) },
            extend_frame: if p_ext.is_null() { None } else { Some(std::mem::transmute(p_ext)) },
        }
    });

    let wide: Vec<u16> = window_title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        if hwnd == 0 {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != std::process::id() {
            return None;
        }

        // 1. Обнуляем неклиентские отступы (убирает 1px тень/полоску сверху, которую winit добавляет окнам без рамки)
        if let Some(extend_frame) = dwm.extend_frame {
            let zero_margins = DwmMargins {
                cx_left_width: 0,
                cx_right_width: 0,
                cy_top_height: 0,
                cy_bottom_height: 0,
            };
            let _ = extend_frame(hwnd, &zero_margins);
        }

        // 2. Убираем скругление и системную рамку Windows 11 (НЕ трогаем DWMWA_NCRENDERING_POLICY — его отключение ломает DWM-прозрачность!)
        if let Some(dwm_set) = dwm.set_attr {
            // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_DONOTROUND = 1
            let corner: u32 = 1;
            let _ = dwm_set(hwnd, 33, &corner as *const u32 as *const c_void, 4);
            // DWMWA_BORDER_COLOR = 34, DWMWA_COLOR_NONE = 0xFFFFFFFE
            let no_border: u32 = 0xFFFF_FFFE;
            let _ = dwm_set(hwnd, 34, &no_border as *const u32 as *const c_void, 4);
        }

        // 3. Главный шаг: DwmEnableBlurBehindWindow с пустым регионом (0, 0, -1, -1)
        // — включает аппаратную попиксельную прозрачность OpenGL-окна без размытия фона
        let mut ok = false;
        if let Some(blur_behind) = dwm.blur_behind {
            const DWM_BB_ENABLE: u32 = 0x0000_0001;
            const DWM_BB_BLURREGION: u32 = 0x0000_0002;
            let rgn = CreateRectRgn(0, 0, -1, -1);
            let bb = DwmBlurBehind {
                dw_flags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                f_enable: 1,
                h_rgn_blur: rgn,
                f_transition_on_maximized: 0,
            };
            let hr = blur_behind(hwnd, &bb);
            if rgn != 0 {
                DeleteObject(rgn);
            }
            ok = hr >= 0;
        }

        // Пересчитываем рамку окна без активации и сдвига
        const SWP_NOSIZE: u32 = 0x0001;
        const SWP_NOMOVE: u32 = 0x0002;
        const SWP_NOZORDER: u32 = 0x0004;
        const SWP_NOACTIVATE: u32 = 0x0010;
        const SWP_FRAMECHANGED: u32 = 0x0020;
        SetWindowPos(hwnd, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);

        if ok { Some(hwnd) } else { None }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn configure_transparent_overlay_window(_window_title: &str) -> Option<isize> {
    Some(1)
}
// =========================================================================
// Мультимониторная рабочая область и геометрия видимых окон (физика Shimeji)
// =========================================================================

#[derive(Clone, Copy, Debug)]
pub struct DesktopWindowRect {
    pub hwnd: isize,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Рабочая область монитора, на котором находится точка (x, y) в физических пикселях
#[cfg(target_os = "windows")]
pub fn get_work_area_for_point(x: i32, y: i32) -> (i32, i32, i32, i32) {
    #[repr(C)]
    struct PointW {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RectW {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfoW {
        cb_size: u32,
        rc_monitor: RectW,
        rc_work: RectW,
        dw_flags: u32,
    }
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    #[link(name = "user32")]
    extern "system" {
        fn MonitorFromPoint(pt: PointW, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfoW) -> i32;
    }
    unsafe {
        let hmon = MonitorFromPoint(PointW { x, y }, MONITOR_DEFAULTTONEAREST);
        if hmon != 0 {
            let mut mi = MonitorInfoW {
                cb_size: std::mem::size_of::<MonitorInfoW>() as u32,
                rc_monitor: RectW { left: 0, top: 0, right: 0, bottom: 0 },
                rc_work: RectW { left: 0, top: 0, right: 0, bottom: 0 },
                dw_flags: 0,
            };
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                return (mi.rc_work.left, mi.rc_work.top, mi.rc_work.right, mi.rc_work.bottom);
            }
        }
    }
    get_primary_work_area()
}

#[cfg(not(target_os = "windows"))]
pub fn get_work_area_for_point(_x: i32, _y: i32) -> (i32, i32, i32, i32) {
    get_primary_work_area()
}

/// Объединённый виртуальный рабочий стол всех мониторов (left, top, right, bottom)
#[cfg(target_os = "windows")]
pub fn get_virtual_screen_bounds() -> (i32, i32, i32, i32) {
    const SM_XVIRTUALSCREEN: i32 = 76;
    const SM_YVIRTUALSCREEN: i32 = 77;
    const SM_CXVIRTUALSCREEN: i32 = 78;
    const SM_CYVIRTUALSCREEN: i32 = 79;
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(n_index: i32) -> i32;
    }
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if w > 100 && h > 100 {
            (x, y, x + w, y + h)
        } else {
            get_primary_work_area()
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn get_virtual_screen_bounds() -> (i32, i32, i32, i32) {
    get_primary_work_area()
}

/// Проверяет конкретное окно (HWND) за 1 вызов Win32: если окно закрыто, свёрнуто,
/// скрыто или cloaked — возвращает None мгновенно (без ожидания кэша EnumWindows).
#[cfg(target_os = "windows")]
pub fn get_window_rect_if_visible(hwnd: isize) -> Option<DesktopWindowRect> {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    if hwnd == 0 {
        return None;
    }

    #[repr(C)]
    struct RectW {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    type DwmGetAttrFn = unsafe extern "system" fn(isize, u32, *mut c_void, u32) -> i32;
    static DWM_GET_ATTR_SINGLE: OnceLock<Option<DwmGetAttrFn>> = OnceLock::new();

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> isize;
        fn GetProcAddress(h_module: isize, lp_proc_name: *const u8) -> *const c_void;
    }
    #[link(name = "user32")]
    extern "system" {
        fn IsWindow(hwnd: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut RectW) -> i32;
    }

    let dwm_get = *DWM_GET_ATTR_SINGLE.get_or_init(|| unsafe {
        let h = LoadLibraryA(b"dwmapi.dll\0".as_ptr());
        if h == 0 {
            return None;
        }
        let p = GetProcAddress(h, b"DwmGetWindowAttribute\0".as_ptr());
        if p.is_null() {
            None
        } else {
            Some(std::mem::transmute(p))
        }
    });

    unsafe {
        if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut rect = RectW { left: 0, top: 0, right: 0, bottom: 0 };
        if let Some(f) = dwm_get {
            const DWMWA_CLOAKED: u32 = 14;
            const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
            let mut cloaked: u32 = 0;
            if f(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4) == 0 && cloaked != 0 {
                return None;
            }
            if f(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rect as *mut RectW as *mut c_void,
                std::mem::size_of::<RectW>() as u32,
            ) != 0
            {
                if GetWindowRect(hwnd, &mut rect) == 0 {
                    return None;
                }
            }
        } else if GetWindowRect(hwnd, &mut rect) == 0 {
            return None;
        }

        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w < 180 || h < 100 {
            return None;
        }
        Some(DesktopWindowRect {
            hwnd,
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        })
    }
}

#[cfg(not(target_os = "windows"))]
pub fn get_window_rect_if_visible(_hwnd: isize) -> Option<DesktopWindowRect> {
    None
}

/// Список видимых не-свёрнутых окон верхнего уровня в порядке Z-order (кроме окна самого маскота,
/// системных окон рабочего стола и cloaked UWP-окон)
#[cfg(target_os = "windows")]
pub fn enumerate_visible_window_rects(exclude_hwnd: isize) -> Vec<DesktopWindowRect> {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    #[repr(C)]
    struct RectW {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    type DwmGetAttrFn = unsafe extern "system" fn(isize, u32, *mut c_void, u32) -> i32;
    static DWM_GET_ATTR: OnceLock<Option<DwmGetAttrFn>> = OnceLock::new();

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> isize;
        fn GetProcAddress(h_module: isize, lp_proc_name: *const u8) -> *const c_void;
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32,
            l_param: isize,
        ) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut RectW) -> i32;
        fn GetWindowLongPtrW(hwnd: isize, n_index: i32) -> isize;
        fn GetWindowTextLengthW(hwnd: isize) -> i32;
        fn GetClassNameW(hwnd: isize, lp_class_name: *mut u16, n_max_count: i32) -> i32;
    }

    let dwm_get = *DWM_GET_ATTR.get_or_init(|| unsafe {
        let h = LoadLibraryA(b"dwmapi.dll\0".as_ptr());
        if h == 0 {
            return None;
        }
        let p = GetProcAddress(h, b"DwmGetWindowAttribute\0".as_ptr());
        if p.is_null() {
            None
        } else {
            Some(std::mem::transmute(p))
        }
    });

    struct EnumCtx {
        out: Vec<DesktopWindowRect>,
        exclude_hwnd: isize,
        dwm_get: Option<DwmGetAttrFn>,
    }

    unsafe extern "system" fn enum_proc(hwnd: isize, lparam: isize) -> i32 {
        let ctx = &mut *(lparam as *mut EnumCtx);
        if ctx.out.len() >= 48 {
            return 0;
        }
        if hwnd == 0 || hwnd == ctx.exclude_hwnd {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        if GetWindowTextLengthW(hwnd) <= 0 {
            return 1;
        }

        const GWL_EXSTYLE: i32 = -20;
        const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
        const WS_EX_TRANSPARENT: isize = 0x0000_0020;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (ex_style & WS_EX_TOOLWINDOW) != 0 || (ex_style & WS_EX_TRANSPARENT) != 0 {
            return 1;
        }

        // Отсекаем системные фоновые окна рабочего стола и панели задач
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if cls_len > 0 {
            let cls_name = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
            if matches!(
                cls_name.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
                    | "ForegroundStaging"
                    | "ApplicationManager_DesktopShellWindow"
            ) {
                return 1;
            }
        }

        let mut rect = RectW { left: 0, top: 0, right: 0, bottom: 0 };
        if let Some(f) = ctx.dwm_get {
            const DWMWA_CLOAKED: u32 = 14;
            const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
            let mut cloaked: u32 = 0;
            if f(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4) == 0 && cloaked != 0 {
                return 1;
            }
            if f(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rect as *mut RectW as *mut c_void,
                std::mem::size_of::<RectW>() as u32,
            ) != 0
            {
                if GetWindowRect(hwnd, &mut rect) == 0 {
                    return 1;
                }
            }
        } else if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }

        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w >= 200 && h >= 120 {
            ctx.out.push(DesktopWindowRect {
                hwnd,
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            });
        }
        1
    }

    let mut ctx = EnumCtx {
        out: Vec::with_capacity(24),
        exclude_hwnd,
        dwm_get,
    };
    unsafe {
        EnumWindows(enum_proc, &mut ctx as *mut EnumCtx as isize);
    }
    ctx.out
}

#[cfg(not(target_os = "windows"))]
pub fn enumerate_visible_window_rects(_exclude_hwnd: isize) -> Vec<DesktopWindowRect> {
    Vec::new()
}

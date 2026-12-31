#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod anticensor;
mod api;
mod app;
mod audio;
mod black_hole;
mod discord;
mod mascot;
mod models;
mod net_proxy;
mod providers;
mod rating_card;
mod smtc;
mod stats;
mod theme;
mod ui_widgets;
mod voice;
mod win_sys;
mod ytmusic;

use app::OstinatoApp;
use eframe::egui;
use image as _;
use std::sync::Arc;

fn build_window_icon() -> egui::IconData {
    let rgba = win_sys::generate_neon_icon_rgba(64, (51, 150, 255), (8, 10, 15));
    egui::IconData { rgba, width: 64, height: 64 }
}

fn install_crash_logger() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let log_path = models::app_data_dir().join("crash_log.txt");
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".into()
        };
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let entry = format!(
            "[ts={}] PANIC in thread '{}' at {}: {}\n",
            ts, thread_name, loc, msg
        );
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            use std::io::Write;
            let _ = f.write_all(entry.as_bytes());
        }
        default_hook(info);
    }));
}

fn main() -> eframe::Result<()> {
    install_crash_logger();
    win_sys::ensure_windows_integration();
    let start_minimized = std::env::args().any(|a| a == "--minimized" || a == "-m");

    let mut vb = egui::ViewportBuilder::default()
        .with_title("Ostinato")
        .with_icon(Arc::new(build_window_icon()))
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_inner_size([1020.0, 650.0])
        .with_min_inner_size([800.0, 500.0]);
    if start_minimized {
        vb = vb.with_visible(false);
    }

    let options = eframe::NativeOptions {
        viewport: vb,
        ..Default::default()
    };

    eframe::run_native(
        "Ostinato",
        options,
        Box::new(move |cc| Ok(Box::new(OstinatoApp::new(cc, start_minimized)))),
    )
}
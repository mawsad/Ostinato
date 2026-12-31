#[allow(dead_code)]
#[path = "../win_sys.rs"]
mod win_sys;

use std::fs;
use std::path::Path;

fn main() {
    let out_dir = Path::new("rpc_icons_out");
    fs::create_dir_all(out_dir).expect("mkdir rpc_icons_out");

    const STEPS: [u8; 6] = [0, 51, 102, 153, 204, 255];
    let mut count = 0usize;

    for r in STEPS {
        for g in STEPS {
            for b in STEPS {
                let rgba = win_sys::generate_neon_icon_rgba(128, (r, g, b), (9, 11, 16));
                let img = image::RgbaImage::from_raw(128, 128, rgba)
                    .expect("valid 128x128 rgba buffer");
                let path = out_dir.join(format!("ic_{}_{}_{}.png", r, g, b));
                img.save(&path).expect("save png");
                count += 1;
            }
        }
    }
    println!("Готово: сохранено {} иконок в rpc_icons_out/", count);
}

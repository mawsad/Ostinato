use crate::audio::FFT_BANDS;
use eframe::egui;
use eframe::glow::{self, HasContext};
use std::sync::{Arc, Mutex};

const VERT_SRC: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    float x = (gl_VertexID == 1) ? 3.0 : -1.0;
    float y = (gl_VertexID == 2) ? 3.0 : -1.0;
    gl_Position = vec4(x, y, 0.0, 1.0);
    v_uv = vec2(x, y) * 0.5 + 0.5;
}
"#;

// PASS 1 (0.52x FBO): Рейтрейсинг геодезических Керра + 3D-плазма + фотонное кольцо
// Аппаратная выборка бесшовной 256x256 GPU-текстуры шума (1 такт вместо ~80 инструкций хэша)
const FRAG_BH_SRC: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;

uniform vec2  u_center;
uniform float u_aspect;
uniform float u_cover_radius;
uniform float u_scale;
uniform float u_brightness;
uniform float u_time;
uniform float u_real_time;

uniform float u_beat;
uniform float u_bass;
uniform float u_mid;
uniform float u_high;
uniform float u_energy;
uniform vec4  u_shockwaves;
uniform float u_fft[24];

uniform vec3  u_accent_neon;
uniform vec3  u_accent_bright;
uniform vec3  u_accent_deep;
uniform float u_physics_color;
uniform float u_lensing;
uniform float u_opaque_bg;
uniform sampler2D u_noise_tex;

float hash31(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float sample_fft(float u) {
    float x = clamp(u, 0.0, 1.0) * 23.0;
    int i0 = int(floor(x));
    int i1 = min(i0 + 1, 23);
    return mix(u_fft[i0], u_fft[i1], fract(x));
}

vec3 blackbody_fast(float t_norm) {
    float t = clamp(t_norm, 0.0, 1.0);
    vec3 cold = vec3(0.68, 0.09, 0.02);
    vec3 warm = vec3(1.00, 0.44, 0.11);
    vec3 hot  = vec3(1.00, 0.88, 0.72);
    vec3 blue = vec3(0.76, 0.90, 1.18);

    vec3 c = mix(cold, warm, smoothstep(0.0, 0.36, t));
    c = mix(c, hot, smoothstep(0.30, 0.72, t));
    c = mix(c, blue, smoothstep(0.68, 1.0, t));
    return c;
}

vec3 theme_harmonized_plasma(vec3 bb_lin, float temp_norm, float doppler_g) {
    vec3 deep_c   = max(u_accent_deep, vec3(0.02));
    vec3 neon_c   = max(u_accent_neon, vec3(0.05));
    vec3 bright_c = max(u_accent_bright, vec3(0.25));

    float hot = clamp((temp_norm - 0.12) * 1.15, 0.0, 1.0);
    vec3 themed = mix(deep_c * 1.38, neon_c * 1.48, smoothstep(0.0, 0.54, hot));
    themed = mix(themed, bright_c * 1.65, smoothstep(0.46, 1.0, hot));
    vec3 shift_tint = mix(vec3(1.18, 0.62, 0.52), vec3(0.78, 0.96, 1.32), clamp((doppler_g - 0.65) * 1.2, 0.0, 1.0));
    themed *= shift_tint;

    float phys_w = mix(0.32, 1.0, clamp(u_physics_color, 0.0, 1.0));
    return mix(themed, bb_lin, phys_w);
}

vec3 geodesic_accel(vec3 pos, vec3 vel, float rs, float kerr_j) {
    float r2 = max(dot(pos, pos), 1e-4);
    float inv_r2 = 1.0 / r2;
    float inv_r = inversesqrt(r2);
    float inv_r3 = inv_r2 * inv_r;
    float inv_r5 = inv_r3 * inv_r2;

    vec3 h = cross(pos, vel);
    float h2 = dot(h, h);

    vec3 a_schw = (-1.5 * rs * h2 * inv_r5) * pos;
    vec3 vxJ = vec3(-vel.z * kerr_j, 0.0, vel.x * kerr_j);
    float p_dot_J = pos.y * kerr_j;
    vec3 a_kerr = (2.0 * inv_r3) * (vxJ - (3.0 * p_dot_J * inv_r2) * cross(vel, pos));
    return a_schw + a_kerr;
}

vec3 deep_space_stars(vec3 dir, float high_energy) {
    vec3 p = normalize(dir);
    vec3 g1 = floor(p * 88.0);
    vec3 f1 = fract(p * 88.0) - 0.5;
    float h1 = hash31(g1);
    if (h1 > 0.964) {
        float d = length(f1);
        float star = smoothstep(0.25, 0.02, d) * smoothstep(0.964, 1.0, h1);
        float tw = 0.74 + 0.26 * sin(u_real_time * (2.5 + h1 * 7.0) + h1 * 40.0);
        vec3 scol = mix(blackbody_fast(0.25 + h1 * 0.72), u_accent_bright, 0.30);
        return scol * star * (0.48 + high_energy * 0.78) * tw;
    }
    return vec3(0.0);
}

vec3 aces_filmic(vec3 x) {
    const float a = 2.51;
    const float b = 0.03;
    const float c = 2.43;
    const float d = 0.59;
    const float e = 0.14;
    return clamp((x * (a * x + b)) / max(x * (c * x + d) + e, vec3(1e-4)), 0.0, 1.0);
}

void main() {
    float scale_safe = max(u_scale, 0.45);
    float cov_r = max(u_cover_radius, 0.08);
    vec2 cov_xy = (v_uv - u_center) * vec2(u_aspect, 1.0) / cov_r;

    if (abs(cov_xy.x) < 0.84 && abs(cov_xy.y) < 0.84) {
        frag_color = vec4(0.0, 0.0, 0.0, 0.0);
        return;
    }

    vec2 p_raw = cov_xy / scale_safe;
    float roll = -0.26 + 0.045 * sin(u_real_time * 0.37) + u_beat * 0.018 * sin(u_real_time * 1.1);
    float cr = cos(roll);
    float sr = sin(roll);
    vec2 p = vec2(p_raw.x * cr - p_raw.y * sr, p_raw.x * sr + p_raw.y * cr);

    float rs = 1.0 + u_bass * 0.13 + u_beat * 0.06;
    float kerr_spin = clamp(0.56 + u_bass * 0.28 + u_energy * 0.16, 0.45, 0.96);
    float kerr_j = kerr_spin * rs * rs * 0.55;
    float r_horizon = rs * (0.5 + 0.5 * sqrt(max(1.0 - kerr_spin * kerr_spin * 0.55, 0.18))) * 1.04;
    float r_ph = rs * mix(1.52, 1.32, kerr_spin * 0.65);
    float r_isco = rs * mix(2.35, 1.48, kerr_spin);
    float r_outer = rs * (8.6 + u_energy * 1.5 + u_mid * 0.9);
    float inv_disk_span = 1.0 / max(r_outer - r_isco, 0.1);
    float cam_dist = 14.5 - u_bass * 0.65;

    float elev = 0.245 + 0.045 * sin(u_real_time * 0.29) + u_mid * 0.032;
    float azim = u_real_time * 0.055;
    vec3 cam_pos = vec3(
        cam_dist * cos(elev) * sin(azim),
        cam_dist * sin(elev),
        cam_dist * cos(elev) * cos(azim)
    );
    vec3 cam_fwd = normalize(-cam_pos);
    vec3 cam_right = normalize(cross(cam_fwd, vec3(0.0, 1.0, 0.0)));
    vec3 cam_up = cross(cam_right, cam_fwd);

    float fov_k = 1.82 / cam_dist;
    vec3 ray_dir_init = normalize(cam_fwd + (cam_right * p.x + cam_up * p.y) * fov_k);

    float dither = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));

    vec3 pos = cam_pos + ray_dir_init * (dither * 0.18);
    vec3 vel = ray_dir_init;
    vec3 acc = geodesic_accel(pos, vel, rs, kerr_j);

    vec3 accum_light = vec3(0.0);
    float transmittance = 1.0;
    float photon_ring_acc = 0.0;
    float jet_acc = 0.0;
    float coord_dist = 0.0;
    bool hit_horizon = false;

    float jet_power = clamp(u_high * 0.72 + u_beat * 0.36 + u_energy * 0.22 - 0.24, 0.0, 1.0);
    float disk_thick_mul = 1.0 + u_bass * 0.28 + u_mid * 0.16;

    const int MAX_STEPS = 58;
    for (int i = 0; i < MAX_STEPS; i++) {
        float r2 = dot(pos, pos);
        float r = sqrt(r2);

        if (r <= r_horizon) {
            hit_horizon = true;
            transmittance = 0.0;
            break;
        }
        if (r > 21.5 && dot(pos, vel) > 0.0) {
            break;
        }

        float ds = clamp(r * 0.155, 0.09, 1.75);
        if (r < rs * 2.4) {
            ds = min(ds, 0.09);
        } else if (r < r_outer * 1.04) {
            float disk_h_est = (0.16 + 0.055 * max(r - r_isco, 0.0)) * disk_thick_mul;
            if (abs(pos.y) < disk_h_est * 2.1) {
                ds = min(ds, 0.26);
            }
        }

        vec3 vel_half = vel + (0.5 * ds) * acc;
        vec3 next_pos = pos + ds * vel_half;
        vec3 next_acc = geodesic_accel(next_pos, vel_half, rs, kerr_j);
        vec3 next_vel = normalize(vel_half + (0.5 * ds) * next_acc);
        vec3 mid_pos = 0.5 * (pos + next_pos);
        coord_dist += ds;

        if (r < rs * 2.35) {
            float ph_dist = r - r_ph;
            photon_ring_acc += exp(-ph_dist * ph_dist * 32.0) * ds * transmittance;
        }

        float rho = length(mid_pos.xz);
        float disk_h = (0.15 + 0.054 * max(rho - r_isco, 0.0)) * disk_thick_mul;
        if (rho > r_isco * 0.84 && rho < r_outer && abs(mid_pos.y) < disk_h * 2.2) {
            float rad_u = clamp((rho - r_isco) * inv_disk_span, 0.0, 1.0);
            float fft_val = sample_fft(rad_u);

            float v_prof = exp(-(mid_pos.y * mid_pos.y) / max(disk_h * disk_h * 0.72, 0.006));
            float in_fade = smoothstep(r_isco * 0.85, r_isco * 1.18, rho);
            float out_fade = (1.0 - rad_u) * sqrt(max(1.0 - rad_u, 0.0));

            float r_ratio = max(rho / rs, 0.65);
            float omega = 1.65 / (r_ratio * sqrt(r_ratio));
            float twist_ang = -(u_time * omega + 2.35 * log(r_ratio));
            float ct = cos(twist_ang);
            float st = sin(twist_ang);
            vec2 dir_xz = mid_pos.xz / max(rho, 1e-4);
            vec2 rot_xz = vec2(dir_xz.x * ct - dir_xz.y * st, dir_xz.x * st + dir_xz.y * ct);

            vec2 sp2 = rot_xz * (0.24 + rad_u * 0.34) + vec2(mid_pos.y * 0.09, -mid_pos.y * 0.08);
            vec4 n_a = texture(u_noise_tex, sp2 + vec2(u_time * 0.022, -u_time * 0.018));
            float warp_a = n_a.a;
            vec4 n_b = texture(u_noise_tex, sp2 * 1.85 + vec2(warp_a * 0.32, -warp_a * 0.24) + vec2(0.0, u_time * 0.030));
            float filaments = smoothstep(0.16, 0.86, n_b.a);

            float ring_harm = 0.56 + 0.44 * sin(rad_u * 28.0 - u_time * 2.4 + warp_a * 3.1);
            float fft_boost = 1.0 + fft_val * (1.55 + u_mid * 0.75);

            float light_delay = max(coord_dist - (cam_dist - r_outer), 0.0) * 0.068;
            float shock_glow = 0.0;
            for (int w = 0; w < 4; w++) {
                float age = u_shockwaves[w];
                if (age >= 0.0 && age < 2.8) {
                    float local_age = age - light_delay;
                    if (local_age > 0.0) {
                        float wave_r = r_isco + local_age * (r_outer - r_isco) * 0.68;
                        float d_wave = (rho - wave_r) / (0.48 + local_age * 0.35);
                        shock_glow += exp(-d_wave * d_wave) * exp(-local_age * 1.05);
                    }
                }
            }

            float sparks = smoothstep(0.75, 0.94, n_b.b) * (u_high * 2.0 + u_beat * 0.50);

            float density = v_prof * in_fade * out_fade * (0.30 + 0.90 * filaments) * (0.68 + 0.32 * ring_harm);
            density *= (0.78 + fft_val * 0.85 + shock_glow * 0.95);

            vec3 tangent = vec3(-dir_xz.y, 0.0, dir_xz.x);
            float beta_mag = clamp(sqrt(0.5 * rs / max(rho, rs * 1.06)), 0.05, 0.52);
            float gamma_inv = sqrt(max(1.0 - beta_mag * beta_mag, 0.1));
            float grav_red = sqrt(max(1.0 - rs / max(rho, rs * 1.04), 0.08));
            float g_factor = clamp((gamma_inv * grav_red) / max(1.0 - beta_mag * dot(tangent, vel), 0.25), 0.38, 1.95);

            float nt_prof = pow(max(r_isco / max(rho, r_isco * 0.95), 0.05), 0.72);
            float t_emit = (0.14 + 0.58 * nt_prof) * (0.82 + 0.45 * filaments + 0.55 * fft_val + 0.85 * shock_glow + 0.65 * sparks);
            float temp_norm = clamp(t_emit * g_factor, 0.0, 1.0);

            vec3 bb_col = blackbody_fast(temp_norm);
            vec3 plasma_col = theme_harmonized_plasma(bb_col, temp_norm, g_factor);

            float g2 = g_factor * g_factor;
            float beaming = g2 * g_factor * sqrt(g_factor);
            float emit_strength = density * beaming * fft_boost * (0.58 + u_energy * 0.55 + shock_glow * 1.75 + sparks * 1.4);

            float sigma_abs = density * (0.72 + 0.35 * (1.0 - rad_u));
            float step_trans = exp(-sigma_abs * ds);
            accum_light += transmittance * plasma_col * emit_strength * ds * 1.38;
            transmittance *= step_trans;
            if (transmittance < 0.015) {
                transmittance = 0.0;
                break;
            }
        }

        if (jet_power > 0.01 && abs(mid_pos.y) > rs * 1.8 && abs(mid_pos.y) < 10.0) {
            float ay = abs(mid_pos.y);
            float cone_r = 0.85 * rs + ay * 0.26;
            if (rho < cone_r * 2.0) {
                float radial_j = exp(-(rho * rho) / (cone_r * cone_r));
                float y_fade = smoothstep(rs * 1.8, rs * 3.8, ay) * exp(-ay * 0.30);
                float flow = 0.72 + 0.28 * texture(u_noise_tex, vec2((mid_pos.x + mid_pos.z) * 0.06, ay * 0.08 - u_time * 0.16)).r;
                jet_acc += radial_j * y_fade * flow * jet_power * ds * transmittance;
            }
        }

        pos = next_pos;
        vel = next_vel;
        acc = next_acc;
    }

    vec3 ring_col = mix(
        mix(u_accent_neon, u_accent_bright, 0.72),
        blackbody_fast(0.76 + u_high * 0.24),
        mix(0.38, 1.0, u_physics_color)
    );
    float ring_boost = clamp(photon_ring_acc, 0.0, 6.0);
    accum_light += ring_col * pow(ring_boost, 1.35) * (0.42 + u_beat * 0.85 + u_high * 0.45);

    vec3 jet_col = mix(
        mix(u_accent_neon, u_accent_bright, 0.55),
        vec3(0.42, 0.72, 1.35),
        mix(0.35, 0.90, u_physics_color)
    );
    accum_light += jet_col * jet_acc * 0.28;

    float streak_y = exp(-abs(p.y) * (5.2 - u_high * 1.4));
    float streak_x = exp(-abs(p.x + 0.55) * 0.65);
    float streak_mask = smoothstep(0.85, 1.55, length(p));
    vec3 streak_col = mix(u_accent_bright, vec3(0.75, 0.88, 1.15), u_physics_color * 0.7);
    accum_light += streak_col * streak_y * streak_x * streak_mask * (0.04 + u_high * 0.24 + u_beat * 0.16);

    float hdr_gain = max(u_brightness, 0.0) * 1.15;
    vec3 bh_hdr = accum_light * hdr_gain;

    if (u_opaque_bg > 0.5 && !hit_horizon) {
        float lens_halo = exp(-length(p) * 0.42);
        vec3 stars_lin = deep_space_stars(vel, u_high) * lens_halo * (0.65 + u_lensing * 0.45);
        bh_hdr += stars_lin * transmittance * hdr_gain;
    }

    vec2 text_zone = (v_uv - vec2(u_center.x, u_center.y - cov_r * 1.42)) * vec2(u_aspect, 1.0);
    vec2 tz_norm = text_zone / vec2(cov_r * 2.1, cov_r * 0.62);
    float text_protect = exp(-dot(tz_norm, tz_norm));
    bh_hdr *= (1.0 - text_protect * 0.42);

    vec3 bh_srgb = pow(aces_filmic(bh_hdr), vec3(1.0 / 2.2));
    float out_trans = hit_horizon ? 0.0 : clamp(transmittance, 0.0, 1.0);
    frag_color = vec4(bh_srgb, out_trans);
}
"#;

// PASS 2 (100% нативное разрешение, 0 циклов):
// Чёткое гравитационное линзирование обоев (Эйнштейн + вихрь Керра) + мягкий апскейл плазмы из FBO
const FRAG_COMP_SRC: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;

uniform vec2  u_center;
uniform float u_aspect;
uniform float u_cover_radius;
uniform float u_scale;
uniform float u_alpha;
uniform float u_beat;
uniform float u_bass;
uniform float u_energy;
uniform float u_lensing;
uniform vec3  u_bg_main;
uniform float u_has_bg;
uniform float u_bg_alpha;
uniform float u_opaque_bg;
uniform sampler2D u_bh_tex;
uniform sampler2D u_bg_tex;

vec2 mirror_uv(vec2 uv) {
    vec2 t = mod(uv, 2.0);
    return mix(t, 2.0 - t, step(1.0, t));
}

void main() {
    vec4 bh = texture(u_bh_tex, v_uv);

    if (u_opaque_bg > 0.5) {
        vec3 escaped_bg_srgb = u_bg_main;
        if (u_has_bg > 0.5 && bh.a > 0.004) {
            float scale_safe = max(u_scale, 0.45);
            float cov_r = max(u_cover_radius, 0.08);
            vec2 p_raw = (v_uv - u_center) * vec2(u_aspect, 1.0) / (cov_r * scale_safe);
            float rp = length(p_raw);

            float rs = 1.0 + u_bass * 0.13 + u_beat * 0.06;
            float kerr_spin = clamp(0.56 + u_bass * 0.28 + u_energy * 0.16, 0.45, 0.96);
            float b = max(rp * 1.82, rs * 1.38);
            float inv_b = 1.0 / b;
            float inv_b2 = inv_b * inv_b;

            float defl_mag = clamp((2.0 * rs * inv_b + 2.945 * rs * rs * inv_b2) * 0.76, 0.0, 1.75);
            float swirl_mag = kerr_spin * rs * rs * inv_b2 * 0.34;
            vec2 inward = -p_raw / max(rp, 1e-4);
            vec2 tang = vec2(-inward.y, inward.x);
            vec2 defl_scr = inward * defl_mag + tang * swirl_mag;

            vec2 uv_shift = vec2(defl_scr.x, -defl_scr.y) * (0.28 * u_lensing * scale_safe) / vec2(max(u_aspect, 0.2), 1.0);
            vec2 base_bg_uv = vec2(v_uv.x, 1.0 - v_uv.y);
            float disp = (0.045 + u_bass * 0.075) * clamp(defl_mag * 1.25, 0.0, 1.0);

            vec2 uv_r = mirror_uv(base_bg_uv + uv_shift * (1.0 + disp));
            vec2 uv_g = mirror_uv(base_bg_uv + uv_shift);
            vec2 uv_b = mirror_uv(base_bg_uv + uv_shift * (1.0 - disp));
            vec3 tex_srgb = vec3(
                texture(u_bg_tex, uv_r).r,
                texture(u_bg_tex, uv_g).g,
                texture(u_bg_tex, uv_b).b
            );
            escaped_bg_srgb = mix(u_bg_main, tex_srgb, clamp(u_bg_alpha, 0.0, 1.0));
        }

        vec3 base_dim = escaped_bg_srgb * bh.a + u_bg_main * (0.08 * (1.0 - bh.a));
        vec3 final_srgb = base_dim + bh.rgb * (1.0 - base_dim * 0.22);
        frag_color = vec4(clamp(final_srgb, 0.0, 1.0), 1.0);
    } else {
        float shadow_a = 1.0 - bh.a;
        float lum_a = clamp(max(bh.r, max(bh.g, bh.b)) * 0.88, 0.0, 0.95);
        float out_alpha = clamp(max(shadow_a, lum_a) * u_alpha, 0.0, 1.0);
        frag_color = vec4(bh.rgb * u_alpha, out_alpha);
    }
}
"#;

pub fn create_black_hole_noise_texture(ctx: &egui::Context) -> egui::TextureHandle {
    const N: usize = 256;
    fn hash_tile(ix: i32, iy: i32, period: i32, seed: u32) -> f32 {
        let x = ix.rem_euclid(period) as u32;
        let y = iy.rem_euclid(period) as u32;
        let mut h = x.wrapping_mul(374_761_393)
            ^ y.wrapping_mul(668_265_263)
            ^ seed.wrapping_mul(2_246_822_519);
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        h ^= h >> 16;
        (h & 0x00FF_FFFF) as f32 / 16_777_215.0
    }
    fn tile_value_noise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
        let x = u * period as f32;
        let y = v * period as f32;
        let ix = x.floor() as i32;
        let iy = y.floor() as i32;
        let fx = x - ix as f32;
        let fy = y - iy as f32;
        let sx = fx * fx * (3.0 - 2.0 * fx);
        let sy = fy * fy * (3.0 - 2.0 * fy);
        let a = hash_tile(ix, iy, period, seed);
        let b = hash_tile(ix + 1, iy, period, seed);
        let c = hash_tile(ix, iy + 1, period, seed);
        let d = hash_tile(ix + 1, iy + 1, period, seed);
        let top = a + (b - a) * sx;
        let bot = c + (d - c) * sx;
        top + (bot - top) * sy
    }

    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        let v = y as f32 / N as f32;
        for x in 0..N {
            let u = x as f32 / N as f32;
            let o1 = tile_value_noise(u, v, 8, 17);
            let o2 = tile_value_noise(u, v, 16, 73);
            let o3 = tile_value_noise(u, v, 32, 191);
            let fbm = (0.64 * o1 + 0.36 * o2).clamp(0.0, 1.0);
            let idx = (y * N + x) * 4;
            rgba[idx] = (o1 * 255.0) as u8;
            rgba[idx + 1] = (o2 * 255.0) as u8;
            rgba[idx + 2] = (o3 * 255.0) as u8;
            rgba[idx + 3] = (fbm * 255.0) as u8;
        }
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([N, N], &rgba);
    ctx.load_texture("os_bh_noise_256", img, egui::TextureOptions::LINEAR)
}

#[derive(Clone, Copy)]
pub struct BlackHoleUniforms {
    pub center_uv: [f32; 2],
    pub aspect: f32,
    pub cover_radius: f32,
    pub scale: f32,
    pub brightness: f32,
    pub time: f32,
    pub real_time: f32,
    pub alpha: f32,
    pub beat: f32,
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    pub energy: f32,
    pub shockwaves: [f32; 4],
    pub fft: [f32; FFT_BANDS],
    pub accent_neon: [f32; 3],
    pub accent_bright: [f32; 3],
    pub accent_deep: [f32; 3],
    pub bg_main: [f32; 3],
    pub physics_color: f32,
    pub lensing: f32,
    pub bg_tex_id: Option<egui::TextureId>,
    pub bg_alpha: f32,
    pub opaque_bg: f32,
    pub noise_tex_id: egui::TextureId,
    pub fbo_tex_id: egui::TextureId,
    pub fbo_size: [i32; 2],
}

struct BhProgramLocs {
    program: glow::Program,
    u_center: Option<glow::UniformLocation>,
    u_aspect: Option<glow::UniformLocation>,
    u_cover_radius: Option<glow::UniformLocation>,
    u_scale: Option<glow::UniformLocation>,
    u_brightness: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_real_time: Option<glow::UniformLocation>,
    u_beat: Option<glow::UniformLocation>,
    u_bass: Option<glow::UniformLocation>,
    u_mid: Option<glow::UniformLocation>,
    u_high: Option<glow::UniformLocation>,
    u_energy: Option<glow::UniformLocation>,
    u_shockwaves: Option<glow::UniformLocation>,
    u_fft: Option<glow::UniformLocation>,
    u_accent_neon: Option<glow::UniformLocation>,
    u_accent_bright: Option<glow::UniformLocation>,
    u_accent_deep: Option<glow::UniformLocation>,
    u_physics_color: Option<glow::UniformLocation>,
    u_lensing: Option<glow::UniformLocation>,
    u_opaque_bg: Option<glow::UniformLocation>,
    u_noise_tex: Option<glow::UniformLocation>,
}

struct CompProgramLocs {
    program: glow::Program,
    u_center: Option<glow::UniformLocation>,
    u_aspect: Option<glow::UniformLocation>,
    u_cover_radius: Option<glow::UniformLocation>,
    u_scale: Option<glow::UniformLocation>,
    u_alpha: Option<glow::UniformLocation>,
    u_beat: Option<glow::UniformLocation>,
    u_bass: Option<glow::UniformLocation>,
    u_energy: Option<glow::UniformLocation>,
    u_lensing: Option<glow::UniformLocation>,
    u_bg_main: Option<glow::UniformLocation>,
    u_has_bg: Option<glow::UniformLocation>,
    u_bg_alpha: Option<glow::UniformLocation>,
    u_opaque_bg: Option<glow::UniformLocation>,
    u_bh_tex: Option<glow::UniformLocation>,
    u_bg_tex: Option<glow::UniformLocation>,
}

struct GlHandles {
    bh: BhProgramLocs,
    comp: CompProgramLocs,
    vao: glow::VertexArray,
    fbo: glow::Framebuffer,
}

pub struct BlackHoleRenderer {
    handles: Option<GlHandles>,
    failed: bool,
}

impl Default for BlackHoleRenderer {
    fn default() -> Self {
        Self {
            handles: None,
            failed: false,
        }
    }
}

unsafe fn compile_link_program(gl: &glow::Context, vs_src: &str, fs_src: &str) -> Option<glow::Program> {
    let prog = gl.create_program().ok()?;
    let vs = gl.create_shader(glow::VERTEX_SHADER).ok()?;
    let fs = match gl.create_shader(glow::FRAGMENT_SHADER) {
        Ok(s) => s,
        Err(_) => {
            gl.delete_shader(vs);
            gl.delete_program(prog);
            return None;
        }
    };

    gl.shader_source(vs, vs_src);
    gl.compile_shader(vs);
    if !gl.get_shader_compile_status(vs) {
        eprintln!("Ostinato BlackHole VS error: {}", gl.get_shader_info_log(vs));
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        gl.delete_program(prog);
        return None;
    }

    gl.shader_source(fs, fs_src);
    gl.compile_shader(fs);
    if !gl.get_shader_compile_status(fs) {
        eprintln!("Ostinato BlackHole FS error: {}", gl.get_shader_info_log(fs));
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        gl.delete_program(prog);
        return None;
    }

    gl.attach_shader(prog, vs);
    gl.attach_shader(prog, fs);
    gl.link_program(prog);
    gl.detach_shader(prog, vs);
    gl.detach_shader(prog, fs);
    gl.delete_shader(vs);
    gl.delete_shader(fs);

    if !gl.get_program_link_status(prog) {
        eprintln!("Ostinato BlackHole link error: {}", gl.get_program_info_log(prog));
        gl.delete_program(prog);
        return None;
    }
    Some(prog)
}

impl BlackHoleRenderer {
    pub fn is_failed(&self) -> bool {
        self.failed
    }

    fn ensure_init(&mut self, gl: &glow::Context) {
        if self.handles.is_some() || self.failed {
            return;
        }
        unsafe {
            let Some(prog_bh) = compile_link_program(gl, VERT_SRC, FRAG_BH_SRC) else {
                self.failed = true;
                return;
            };
            let Some(prog_comp) = compile_link_program(gl, VERT_SRC, FRAG_COMP_SRC) else {
                gl.delete_program(prog_bh);
                self.failed = true;
                return;
            };
            let Ok(vao) = gl.create_vertex_array() else {
                gl.delete_program(prog_bh);
                gl.delete_program(prog_comp);
                self.failed = true;
                return;
            };
            let Ok(fbo) = gl.create_framebuffer() else {
                gl.delete_vertex_array(vao);
                gl.delete_program(prog_bh);
                gl.delete_program(prog_comp);
                self.failed = true;
                return;
            };

            let u_fft = gl
                .get_uniform_location(prog_bh, "u_fft")
                .or_else(|| gl.get_uniform_location(prog_bh, "u_fft[0]"));

            let bh = BhProgramLocs {
                program: prog_bh,
                u_center: gl.get_uniform_location(prog_bh, "u_center"),
                u_aspect: gl.get_uniform_location(prog_bh, "u_aspect"),
                u_cover_radius: gl.get_uniform_location(prog_bh, "u_cover_radius"),
                u_scale: gl.get_uniform_location(prog_bh, "u_scale"),
                u_brightness: gl.get_uniform_location(prog_bh, "u_brightness"),
                u_time: gl.get_uniform_location(prog_bh, "u_time"),
                u_real_time: gl.get_uniform_location(prog_bh, "u_real_time"),
                u_beat: gl.get_uniform_location(prog_bh, "u_beat"),
                u_bass: gl.get_uniform_location(prog_bh, "u_bass"),
                u_mid: gl.get_uniform_location(prog_bh, "u_mid"),
                u_high: gl.get_uniform_location(prog_bh, "u_high"),
                u_energy: gl.get_uniform_location(prog_bh, "u_energy"),
                u_shockwaves: gl.get_uniform_location(prog_bh, "u_shockwaves"),
                u_fft,
                u_accent_neon: gl.get_uniform_location(prog_bh, "u_accent_neon"),
                u_accent_bright: gl.get_uniform_location(prog_bh, "u_accent_bright"),
                u_accent_deep: gl.get_uniform_location(prog_bh, "u_accent_deep"),
                u_physics_color: gl.get_uniform_location(prog_bh, "u_physics_color"),
                u_lensing: gl.get_uniform_location(prog_bh, "u_lensing"),
                u_opaque_bg: gl.get_uniform_location(prog_bh, "u_opaque_bg"),
                u_noise_tex: gl.get_uniform_location(prog_bh, "u_noise_tex"),
            };

            let comp = CompProgramLocs {
                program: prog_comp,
                u_center: gl.get_uniform_location(prog_comp, "u_center"),
                u_aspect: gl.get_uniform_location(prog_comp, "u_aspect"),
                u_cover_radius: gl.get_uniform_location(prog_comp, "u_cover_radius"),
                u_scale: gl.get_uniform_location(prog_comp, "u_scale"),
                u_alpha: gl.get_uniform_location(prog_comp, "u_alpha"),
                u_beat: gl.get_uniform_location(prog_comp, "u_beat"),
                u_bass: gl.get_uniform_location(prog_comp, "u_bass"),
                u_energy: gl.get_uniform_location(prog_comp, "u_energy"),
                u_lensing: gl.get_uniform_location(prog_comp, "u_lensing"),
                u_bg_main: gl.get_uniform_location(prog_comp, "u_bg_main"),
                u_has_bg: gl.get_uniform_location(prog_comp, "u_has_bg"),
                u_bg_alpha: gl.get_uniform_location(prog_comp, "u_bg_alpha"),
                u_opaque_bg: gl.get_uniform_location(prog_comp, "u_opaque_bg"),
                u_bh_tex: gl.get_uniform_location(prog_comp, "u_bh_tex"),
                u_bg_tex: gl.get_uniform_location(prog_comp, "u_bg_tex"),
            };

            self.handles = Some(GlHandles { bh, comp, vao, fbo });
        }
    }

    pub fn paint(
        &mut self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        u: &BlackHoleUniforms,
        noise_gl_tex: Option<glow::Texture>,
        fbo_gl_tex: Option<glow::Texture>,
        bg_gl_tex: Option<glow::Texture>,
    ) {
        self.ensure_init(gl);
        let Some(h) = &self.handles else {
            return;
        };
        let (Some(noise_tex), Some(fbo_tex)) = (noise_gl_tex, fbo_gl_tex) else {
            return;
        };

        unsafe {
            let prev_fbo = gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING);
            if prev_fbo != 0 {
                return;
            }
            let prev_scissor_on = gl.is_enabled(glow::SCISSOR_TEST);

            let vp = info.viewport_in_pixels();
            let clip = info.clip_rect_in_pixels();
            let fbo_w = u.fbo_size[0].max(32);
            let fbo_h = u.fbo_size[1].max(32);

            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.bind_vertex_array(Some(h.vao));

            // PASS 1: Реймарчинг чёрной дыры в FBO половинного разрешения (0.52x)
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(h.fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(fbo_tex),
                0,
            );

            if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                gl.viewport(0, 0, fbo_w, fbo_h);

                gl.use_program(Some(h.bh.program));
                gl.uniform_2_f32(h.bh.u_center.as_ref(), u.center_uv[0], u.center_uv[1]);
                gl.uniform_1_f32(h.bh.u_aspect.as_ref(), u.aspect);
                gl.uniform_1_f32(h.bh.u_cover_radius.as_ref(), u.cover_radius);
                gl.uniform_1_f32(h.bh.u_scale.as_ref(), u.scale);
                gl.uniform_1_f32(h.bh.u_brightness.as_ref(), u.brightness);
                gl.uniform_1_f32(h.bh.u_time.as_ref(), u.time);
                gl.uniform_1_f32(h.bh.u_real_time.as_ref(), u.real_time);
                gl.uniform_1_f32(h.bh.u_beat.as_ref(), u.beat);
                gl.uniform_1_f32(h.bh.u_bass.as_ref(), u.bass);
                gl.uniform_1_f32(h.bh.u_mid.as_ref(), u.mid);
                gl.uniform_1_f32(h.bh.u_high.as_ref(), u.high);
                gl.uniform_1_f32(h.bh.u_energy.as_ref(), u.energy);
                gl.uniform_4_f32(
                    h.bh.u_shockwaves.as_ref(),
                    u.shockwaves[0],
                    u.shockwaves[1],
                    u.shockwaves[2],
                    u.shockwaves[3],
                );
                gl.uniform_1_f32_slice(h.bh.u_fft.as_ref(), &u.fft);
                gl.uniform_3_f32(h.bh.u_accent_neon.as_ref(), u.accent_neon[0], u.accent_neon[1], u.accent_neon[2]);
                gl.uniform_3_f32(h.bh.u_accent_bright.as_ref(), u.accent_bright[0], u.accent_bright[1], u.accent_bright[2]);
                gl.uniform_3_f32(h.bh.u_accent_deep.as_ref(), u.accent_deep[0], u.accent_deep[1], u.accent_deep[2]);
                gl.uniform_1_f32(h.bh.u_physics_color.as_ref(), u.physics_color);
                gl.uniform_1_f32(h.bh.u_lensing.as_ref(), u.lensing);
                gl.uniform_1_f32(h.bh.u_opaque_bg.as_ref(), u.opaque_bg);

                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(noise_tex));
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::REPEAT as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
                gl.uniform_1_i32(h.bh.u_noise_tex.as_ref(), 0);

                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }

            // PASS 2: Полное разрешение — чёткое линзирование обоев + мягкий апскейл плазмы
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
            if prev_scissor_on {
                gl.enable(glow::SCISSOR_TEST);
                gl.scissor(clip.left_px, clip.from_bottom_px, clip.width_px, clip.height_px);
            } else {
                gl.disable(glow::SCISSOR_TEST);
            }

            gl.enable(glow::BLEND);
            gl.blend_equation_separate(glow::FUNC_ADD, glow::FUNC_ADD);
            gl.blend_func_separate(
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE_MINUS_DST_ALPHA,
                glow::ONE,
            );

            gl.use_program(Some(h.comp.program));
            gl.uniform_2_f32(h.comp.u_center.as_ref(), u.center_uv[0], u.center_uv[1]);
            gl.uniform_1_f32(h.comp.u_aspect.as_ref(), u.aspect);
            gl.uniform_1_f32(h.comp.u_cover_radius.as_ref(), u.cover_radius);
            gl.uniform_1_f32(h.comp.u_scale.as_ref(), u.scale);
            gl.uniform_1_f32(h.comp.u_alpha.as_ref(), u.alpha);
            gl.uniform_1_f32(h.comp.u_beat.as_ref(), u.beat);
            gl.uniform_1_f32(h.comp.u_bass.as_ref(), u.bass);
            gl.uniform_1_f32(h.comp.u_energy.as_ref(), u.energy);
            gl.uniform_1_f32(h.comp.u_lensing.as_ref(), u.lensing);
            gl.uniform_3_f32(h.comp.u_bg_main.as_ref(), u.bg_main[0], u.bg_main[1], u.bg_main[2]);
            gl.uniform_1_f32(h.comp.u_bg_alpha.as_ref(), u.bg_alpha);
            gl.uniform_1_f32(h.comp.u_opaque_bg.as_ref(), u.opaque_bg);

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(fbo_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.uniform_1_i32(h.comp.u_bh_tex.as_ref(), 0);

            gl.active_texture(glow::TEXTURE1);
            if let Some(bg_tex) = bg_gl_tex {
                gl.bind_texture(glow::TEXTURE_2D, Some(bg_tex));
                gl.uniform_1_f32(h.comp.u_has_bg.as_ref(), 1.0);
            } else {
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.uniform_1_f32(h.comp.u_has_bg.as_ref(), 0.0);
            }
            gl.uniform_1_i32(h.comp.u_bg_tex.as_ref(), 1);

            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        if let Some(h) = self.handles.take() {
            unsafe {
                gl.delete_framebuffer(h.fbo);
                gl.delete_vertex_array(h.vao);
                gl.delete_program(h.bh.program);
                gl.delete_program(h.comp.program);
            }
        }
    }
}

#[inline]
pub fn srgb_u8_to_linear(rgb: (u8, u8, u8)) -> [f32; 3] {
    [
        (rgb.0 as f32 / 255.0).powf(2.2),
        (rgb.1 as f32 / 255.0).powf(2.2),
        (rgb.2 as f32 / 255.0).powf(2.2),
    ]
}

#[inline]
pub fn srgb_u8_norm(rgb: (u8, u8, u8)) -> [f32; 3] {
    [
        rgb.0 as f32 / 255.0,
        rgb.1 as f32 / 255.0,
        rgb.2 as f32 / 255.0,
    ]
}

pub fn build_black_hole_shape(
    rect: egui::Rect,
    renderer: Arc<Mutex<BlackHoleRenderer>>,
    uniforms: BlackHoleUniforms,
) -> egui::Shape {
    egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            let noise_gl_tex = painter.texture(uniforms.noise_tex_id);
            let fbo_gl_tex = painter.texture(uniforms.fbo_tex_id);
            let bg_gl_tex = uniforms.bg_tex_id.and_then(|id| painter.texture(id));
            if let Ok(mut r) = renderer.lock() {
                r.paint(gl, &info, &uniforms, noise_gl_tex, fbo_gl_tex, bg_gl_tex);
            }
        })),
    })
}

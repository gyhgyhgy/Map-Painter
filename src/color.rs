use ahash::AHashSet;

pub const ZOOM_STEPS: [f32; 13] = [
    0.1, 0.15, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0,
];

pub const MAP_PALETTE: [&str; 36] = [
    "#B22222", "#C8102E", "#DC2626", "#E11D48", "#BE123C", "#881337",
    "#EA580C", "#F97316", "#D97706", "#D4AF37", "#F59E0B", "#EAB308",
    "#15803D", "#16A34A", "#047857", "#059669", "#0D9488", "#65A30D",
    "#1D4ED8", "#2563EB", "#0284C7", "#0055A5", "#1E3A8A", "#0369A1",
    "#7C3AED", "#6D28D9", "#581C87", "#9333EA", "#D946EF", "#DB2777",
    "#78350F", "#9A3412", "#854D0E", "#475569", "#334155", "#F8FAFC",
];

pub const SWATCH_ROWS: [[&str; 8]; 2] = [
    ["#000000", "#7F7F7F", "#880015", "#ED1C24", "#FF7F27", "#FFF200", "#22B14C", "#00A2E8"],
    ["#FFFFFF", "#C3C3C3", "#B97A57", "#FFAEC9", "#FFC90E", "#EFE4B0", "#B5E61D", "#7092BE"],
];

#[inline]
pub fn hex_to_rgb(hex_str: &str) -> [u8; 3] {
    let s = hex_str.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(0);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(0);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(0);
        [r, g, b]
    } else {
        [0, 0, 0]
    }
}

#[inline]
pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

#[inline]
pub fn rgb_to_u32(rgb: [u8; 3]) -> u32 {
    ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32)
}

#[inline]
pub fn u32_to_rgb(val: u32) -> [u8; 3] {
    [((val >> 16) & 0xFF) as u8, ((val >> 8) & 0xFF) as u8, (val & 0xFF) as u8]
}

pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let d = max_c - min_c;
    let v = max_c;
    let s = if max_c == 0.0 { 0.0 } else { d / max_c };
    let h = if d == 0.0 {
        0.0
    } else if (max_c - r).abs() < 1e-6 {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if (max_c - g).abs() < 1e-6 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, s, v)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    if s == 0.0 {
        let c = (v * 255.0).clamp(0.0, 255.0) as u8;
        return [c, c, c];
    }
    let i = (h * 6.0).floor();
    let f = (h * 6.0) - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match (i as i32) % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [
        (r * 255.0).clamp(0.0, 255.0) as u8,
        (g * 255.0).clamp(0.0, 255.0) as u8,
        (b * 255.0).clamp(0.0, 255.0) as u8,
    ]
}

/// Computes a smooth brightness variation for a vassal matching `map_painter.py::get_vassal_shade`.
pub fn get_vassal_shade(suzerain_rgb: [u8; 3], shade_idx: u32) -> [u8; 3] {
    let (h, s, v) = rgb_to_hsv(suzerain_rgb);
    let mut h_int = ((h * 360.0) as i32).rem_euclid(360);
    let mut s_int = (s * 100.0) as i32;
    let v_int = (v * 100.0).round() as i32;

    let step = (shade_idx as i32 + 1) * 2;
    let new_v_int;
    if v_int + step <= 100 {
        new_v_int = v_int + step;
    } else {
        let down_step = ((v_int + step - 100 + 1) / 2) * 2;
        let raw_v = v_int - down_step;
        if raw_v >= 4 {
            new_v_int = raw_v;
        } else {
            let cycle = (down_step - v_int + 4) / 2;
            h_int = (h_int + cycle * 7).rem_euclid(360);
            s_int = (s_int + ((cycle.rem_euclid(5)) - 2) * 4).clamp(10, 100);
            new_v_int = 4 + (cycle.rem_euclid(15)) * 3;
        }
    }

    let mut res = hsv_to_rgb(h_int as f32 / 360.0, s_int as f32 / 100.0, new_v_int as f32 / 100.0);
    if res == suzerain_rgb {
        let delta = if v_int < 90 { 5 * (shade_idx as i32 + 1) } else { -5 * (shade_idx as i32 + 1) };
        res = [
            (suzerain_rgb[0] as i32 + delta).clamp(0, 255) as u8,
            (suzerain_rgb[1] as i32 + delta).clamp(0, 255) as u8,
            (suzerain_rgb[2] as i32 + delta).clamp(0, 255) as u8,
        ];
    }
    res
}

/// Automatic Russian country/region name from HSL hue/saturation/lightness.
pub fn get_color_name(hex_code: &str) -> String {
    let s = hex_code.trim().trim_start_matches('#');
    if s.len() < 6 {
        return "Неизвестная страна".to_string();
    }
    let Ok(r_u) = u8::from_str_radix(&s[0..2], 16) else { return "Неизвестная страна".to_string(); };
    let Ok(g_u) = u8::from_str_radix(&s[2..4], 16) else { return "Неизвестная страна".to_string(); };
    let Ok(b_u) = u8::from_str_radix(&s[4..6], 16) else { return "Неизвестная страна".to_string(); };
    let r = r_u as f32 / 255.0;
    let g = g_u as f32 / 255.0;
    let b = b_u as f32 / 255.0;

    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let l = (max_c + min_c) / 2.0;
    if (max_c - min_c).abs() < 1e-6 {
        return if l > 0.2 { "Серая страна" } else { "Чёрная страна" }.to_string();
    }
    let d = max_c - min_c;
    let sat = if l > 0.5 { d / (2.0 - max_c - min_c) } else { d / (max_c + min_c) };
    let mut h = if (r - max_c).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (g - max_c).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    let h_deg = (h * 60.0).round() as i32;
    let _ = &mut h;

    if l < 0.15 { return "Чёрная страна".to_string(); }
    if l > 0.85 && sat < 0.2 { return "Белая страна".to_string(); }
    if sat < 0.15 { return "Серая страна".to_string(); }
    if h_deg >= 345 || h_deg < 12 { return "Красная страна".to_string(); }
    if (12..45).contains(&h_deg) { return "Оранжевая страна".to_string(); }
    if (45..68).contains(&h_deg) { return "Жёлтая страна".to_string(); }
    if (68..160).contains(&h_deg) { return "Зелёная страна".to_string(); }
    if (160..190).contains(&h_deg) { return "Бирюзовая страна".to_string(); }
    if (190..260).contains(&h_deg) { return "Синяя страна".to_string(); }
    if (260..315).contains(&h_deg) { return "Фиолетовая страна".to_string(); }
    "Розовая страна".to_string()
}

pub fn get_next_available_color(used_colors: &AHashSet<String>, seed: usize) -> String {
    for &c in &MAP_PALETTE {
        if !used_colors.contains(&c.to_uppercase()) {
            return c.to_string();
        }
    }
    // Deterministic vivid HSV generator if palette exhausted
    let mut idx = seed;
    for _ in 0..500 {
        let h = ((idx * 137) % 360) as f32 / 360.0;
        let s = 0.55 + ((idx % 4) as f32) * 0.1;
        let v = 0.72 + (((idx / 4) % 3) as f32) * 0.08;
        let hex = rgb_to_hex(hsv_to_rgb(h, s, v));
        if !used_colors.contains(&hex) {
            return hex;
        }
        idx += 1;
    }
    "#9C27B0".to_string()
}

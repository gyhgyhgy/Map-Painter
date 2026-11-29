use image::{imageops::FilterType, GenericImageView, RgbaImage};
use rayon::prelude::*;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::map_styles::{load_dynamic_image_any, MapStyleEngine};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Game3dProfile {
    None = 0,
    Vic2 = 1,
    Hoi4 = 2,
}

impl Game3dProfile {
    pub fn from_mode_str(s: &str) -> Self {
        match s {
            "vic2" => Self::Vic2,
            "hoi4" => Self::Hoi4,
            _ => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "3D Стандарт",
            Self::Vic2 => "Victoria 2 (3D)",
            Self::Hoi4 => "Hearts of Iron IV (3D)",
        }
    }
}

pub struct Assets3dGpuData {
    pub profile: Game3dProfile,
    pub cache_key: (String, Option<String>, Option<String>, usize, usize, bool, bool),

    // Heightfield for mesh generation & CPU 3D raycast picking
    pub mesh_w: u32,
    pub mesh_h: u32,
    pub height_grid: Vec<f32>, // mesh_w * mesh_h in [0.0, 1.0]
    pub water_level: f32,      // height_grid value corresponding to sea level y=0

    // Main map-aligned GPU textures (tex_w x tex_h)
    pub tex_w: u32,
    pub tex_h: u32,
    pub land_colormap_rgba: Vec<u8>,  // RGBA8: RGB = land diffuse, A = HOI4 city/detail mask
    pub water_colormap_rgba: Vec<u8>, // RGBA8: RGB = bathymetry/ocean color, A = water spec/depth
    pub normal_river_rgba: Vec<u8>,   // RGBA8: R = nx, G = ny, B = river mask (0..255), A = coast/detail

    // Tiled wave normal & environment/paper textures
    pub wave_w: u32,
    pub wave_h: u32,
    pub wave_normal_rgba: Vec<u8>,
    pub extra_w: u32,
    pub extra_h: u32,
    pub extra_rgba: Vec<u8>, // HOI4: reflection.dds sky/env | Vic2: map_overlay_tile.dds parchment

    pub vic2_sheet_w: u32,
    pub vic2_sheet_h: u32,
    pub vic2_sheet_rgba: Vec<u8>, // Vic2 texturesheet.tga (8x8 tile sheet)

    // Native-resolution crisp river mask (R8Unorm, 1 byte per pixel at map_w x map_h)
    pub river_w: u32,
    pub river_h: u32,
    pub river_r8: Vec<u8>,

    pub status_summary: String,
}

impl Assets3dGpuData {
    /// Samples height in [0.0, 1.0] using the EXACT triangle barycentric split of `build_height_mesh`
    /// (`[i00, i01, i10]`, `[i10, i01, i11]`) so border ribbons sit directly on the terrain triangles.
    pub fn sample_height_uv(&self, u: f32, v: f32) -> f32 {
        if self.mesh_w < 2 || self.mesh_h < 2 || self.height_grid.is_empty() {
            return self.water_level;
        }
        let uc = u.clamp(0.0, 1.0) * (self.mesh_w - 1) as f32;
        let vc = v.clamp(0.0, 1.0) * (self.mesh_h - 1) as f32;
        let x0 = (uc.floor() as u32).min(self.mesh_w - 2) as usize;
        let y0 = (vc.floor() as u32).min(self.mesh_h - 2) as usize;
        let tx = (uc - x0 as f32).clamp(0.0, 1.0);
        let ty = (vc - y0 as f32).clamp(0.0, 1.0);
        let w = self.mesh_w as usize;
        let h00 = self.height_grid[y0 * w + x0];
        let h10 = self.height_grid[y0 * w + x0 + 1];
        let h01 = self.height_grid[(y0 + 1) * w + x0];
        let h11 = self.height_grid[(y0 + 1) * w + x0 + 1];
        if tx + ty <= 1.0 {
            h00 + (h10 - h00) * tx + (h01 - h00) * ty
        } else {
            h11 + (h01 - h11) * (1.0 - tx) + (h10 - h11) * (1.0 - ty)
        }
    }
}

fn load_resized_rgba(path: &Path, w: u32, h: u32, flip_y: bool) -> Result<Vec<u8>, String> {
    let mut img = load_dynamic_image_any(path)?;
    if flip_y {
        img = img.flipv();
    }
    let rgba = img.to_rgba8();
    let resized = if rgba.dimensions() != (w, h) {
        image::imageops::resize(&rgba, w, h, FilterType::Triangle)
    } else {
        rgba
    };
    Ok(resized.into_raw())
}

fn load_native_rgba(path: &Path, max_dim: u32, flip_y: bool) -> Result<(u32, u32, Vec<u8>), String> {
    let mut img = load_dynamic_image_any(path)?;
    if flip_y {
        img = img.flipv();
    }
    let (ow, oh) = img.dimensions();
    let rgba: RgbaImage = if ow > max_dim || oh > max_dim {
        let scale = (max_dim as f32 / ow as f32).min(max_dim as f32 / oh as f32);
        let nw = ((ow as f32 * scale).round() as u32).max(1);
        let nh = ((oh as f32 * scale).round() as u32).max(1);
        image::imageops::resize(&img.to_rgba8(), nw, nh, FilterType::Triangle)
    } else {
        img.to_rgba8()
    };
    let (w, h) = rgba.dimensions();
    Ok((w, h, rgba.into_raw()))
}

fn paper_luma_stats(rgba: &[u8]) -> (f32, f32) {
    let n = rgba.len() / 4;
    if n == 0 {
        return (128.0, 0.0);
    }
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    for px in rgba.chunks_exact(4) {
        let l = 0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64;
        sum += l;
        sum_sq += l * l;
    }
    let mean = sum / n as f64;
    let var = (sum_sq / n as f64 - mean * mean).max(0.0);
    (mean as f32, var.sqrt() as f32)
}

fn normalize_paper_rgba(rgba: &mut [u8]) {
    let (mean, std_dev) = paper_luma_stats(rgba);
    let gain = if std_dev >= 0.5 && std_dev < 17.5 {
        (17.5 / std_dev).min(4.5)
    } else {
        1.0
    };
    for px in rgba.chunks_exact_mut(4) {
        let lum = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
        let centered = 128.0 + (lum - mean) * gain;
        px[0] = (centered + 3.0).round().clamp(0.0, 255.0) as u8;
        px[1] = (centered + 1.0).round().clamp(0.0, 255.0) as u8;
        px[2] = (centered - 3.0).round().clamp(0.0, 255.0) as u8;
        px[3] = 255;
    }
}

fn synthesize_parchment_tile(size: u32) -> (u32, u32, Vec<u8>) {
    let s = size as usize;
    let mut out = vec![255u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let fx = x as f32 / s as f32 * std::f32::consts::TAU;
            let fy = y as f32 / s as f32 * std::f32::consts::TAU;
            // Periodic woven paper grain + fine random fiber noise
            let wave = (fx * 3.0 + (fy * 2.0).sin()).sin() * 7.0
                + (fy * 5.0 - (fx * 3.0).cos()).cos() * 6.0
                + (fx * 11.0 + fy * 7.0).sin() * 4.0;
            let h1 = (((x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263))
                .wrapping_mul(1274126177))
                >> 16) as f32
                / 65535.0;
            let h2 = ((((x / 2).wrapping_mul(1103515245) ^ (y / 2).wrapping_mul(12345))
                .wrapping_mul(2654435761))
                >> 16) as f32
                / 65535.0;
            let val = 128.0 + wave + (h1 - 0.5) * 32.0 + (h2 - 0.5) * 24.0;
            let o = (y * s + x) * 4;
            out[o] = (val + 4.0).round().clamp(0.0, 255.0) as u8;
            out[o + 1] = (val + 1.0).round().clamp(0.0, 255.0) as u8;
            out[o + 2] = (val - 5.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    (size, size, out)
}

fn find_first_dir_ci(dir: &Path, candidates: &[&str]) -> Option<std::path::PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let entries: Vec<(String, std::path::PathBuf)> = rd
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(|s| (s.to_lowercase(), e.path())))
        .collect();
    for cand in candidates {
        let low = cand.to_lowercase();
        if let Some((_, p)) = entries.iter().find(|(n, _)| *n == low) {
            return Some(p.clone());
        }
    }
    None
}

fn load_vic2_paper_tile(style_engine: &MapStyleEngine, loaded_parts: &mut Vec<String>) -> (u32, u32, Vec<u8>) {
    let paper_cands = ["map_overlay_tile.dds", "map_overlay_tile.tga", "overlay_tile.dds", "overlay_tile.png"];

    // 1. Try active mod/game selection first, rejecting flat blank mod stubs (std_dev < 1.5, e.g. GFM dummy).
    if let Some((p_fp, src)) = style_engine
        .find_mod_first_with_source("vic2", &paper_cands, false)
        .or_else(|| style_engine.find_mod_first_with_source("vic2", &paper_cands, true))
    {
        if let Ok((w, h, mut rgba)) = load_native_rgba(&p_fp, 1024, false) {
            let (_, std_dev) = paper_luma_stats(&rgba);
            if std_dev >= 1.5 {
                normalize_paper_rgba(&mut rgba);
                loaded_parts.push(format!("paper({})", src));
                return (w, h, rgba);
            }
        }
    }

    // 2. Fall back to vanilla Victoria 2 root (and ../../ parent if game_path points to a mod subfolder).
    if let Some(g_str) = style_engine.get_game_path("vic2") {
        let gp = Path::new(g_str);
        let mut search_roots = vec![gp.to_path_buf()];
        if let Some(parent_game) = gp.parent().and_then(|p| p.parent()) {
            search_roots.push(parent_game.to_path_buf());
        }
        for root in search_roots {
            for dir in [root.join("map").join("terrain"), root.join("map"), root.clone()] {
                if let Some(fp) = find_first_dir_ci(&dir, &paper_cands) {
                    if let Ok((w, h, mut rgba)) = load_native_rgba(&fp, 1024, false) {
                        let (_, std_dev) = paper_luma_stats(&rgba);
                        if std_dev >= 1.5 {
                            normalize_paper_rgba(&mut rgba);
                            loaded_parts.push("paper(vanilla)".to_string());
                            return (w, h, rgba);
                        }
                    }
                }
            }
        }
    }

    loaded_parts.push("paper(proc)".to_string());
    synthesize_parchment_tile(512)
}

fn vic2_river_index_weight(idx: u8) -> u8 {
    // Paradox rivers.bmp palette: 0/1 = source/confluence dots, 2..=15 = thin -> wide stream, 254/255 = sea/land
    match idx {
        2 => 145,
        3 | 4 => 185,
        5..=7 => 220,
        8..=15 => 255,
        _ => 0,
    }
}

fn extract_river_mask(path: &Path, w: u32, h: u32, flip_y: bool) -> Vec<u8> {
    // Read raw 8-bit indexed rivers.bmp cleanly at target resolution WITHOUT 3x3 box dilation
    // so 1px tributaries stay razor-thin instead of turning into thick worms.
    if let Ok(all) = std::fs::read(path) {
        if all.len() >= 54 && &all[0..2] == b"BM" {
            let data_offset = u32::from_le_bytes(all[10..14].try_into().unwrap_or([0; 4])) as usize;
            let dib_w = i32::from_le_bytes(all[18..22].try_into().unwrap_or([0; 4]));
            let dib_h = i32::from_le_bytes(all[22..26].try_into().unwrap_or([0; 4]));
            let bpp = u16::from_le_bytes(all[28..30].try_into().unwrap_or([0; 2]));
            let comp = u32::from_le_bytes(all[30..34].try_into().unwrap_or([0; 4]));
            if bpp == 8 && comp == 0 && dib_w > 0 && dib_h != 0 {
                let sw = dib_w as usize;
                let top_down = dib_h < 0;
                let sh = dib_h.unsigned_abs() as usize;
                let stride = (sw + 3) & !3;
                if all.len() >= data_offset + stride * sh && w > 0 && h > 0 {
                    let tw = w as usize;
                    let th = h as usize;
                    let mut out = vec![0u8; tw * th];
                    out.par_chunks_mut(tw).enumerate().for_each(|(ty, row)| {
                        let vy = ((ty * sh) / th).min(sh - 1);
                        let bmp_row = if top_down ^ flip_y { vy } else { sh - 1 - vy };
                        let rs = data_offset + bmp_row * stride;
                        for tx in 0..tw {
                            let vx = ((tx * sw) / tw).min(sw - 1);
                            let idx = all[rs + vx];
                            row[tx] = vic2_river_index_weight(idx);
                        }
                    });
                    // 1-pass separable [1,2,1]/4 tent filter: turns 1px 90-degree river staircases into
                    // smooth continuous anti-aliased streams while keeping width crisp (~1.3px).
                    let mut tmp = vec![0u8; tw * th];
                    tmp.par_chunks_mut(tw).enumerate().for_each(|(y, dst)| {
                        let src = &out[y * tw..(y + 1) * tw];
                        for x in 0..tw {
                            let l = src[x.saturating_sub(1)] as u16;
                            let c = src[x] as u16;
                            let r = src[(x + 1).min(tw - 1)] as u16;
                            let blurred = ((l + 2 * c + r + 2) >> 2) as u16;
                            dst[x] = blurred.max(c).min(255) as u8;
                        }
                    });
                    out.par_chunks_mut(tw).enumerate().for_each(|(y, dst)| {
                        let y0 = y.saturating_sub(1) * tw;
                        let y1 = y * tw;
                        let y2 = (y + 1).min(th - 1) * tw;
                        for x in 0..tw {
                            let u = tmp[y0 + x] as u16;
                            let c = tmp[y1 + x] as u16;
                            let d = tmp[y2 + x] as u16;
                            let blurred = ((u + 2 * c + d + 2) >> 2) as u16;
                            dst[x] = blurred.max(c).min(255) as u8;
                        }
                    });
                    return out;
                }
            }
        }
    }

    if let Ok(mut img) = load_dynamic_image_any(path) {
        if flip_y {
            img = img.flipv();
        }
        let rgb = img.to_rgb8();
        let resized = if rgb.dimensions() != (w, h) {
            image::imageops::resize(&rgb, w, h, FilterType::Nearest)
        } else {
            rgb
        };
        resized
            .into_raw()
            .par_chunks_exact(3)
            .map(|c| {
                let is_white = c[0] > 238 && c[1] > 238 && c[2] > 238;
                let is_magenta = c[0] > 225 && c[1] < 35 && c[2] > 225;
                let is_green_src = c[0] < 30 && c[1] > 220 && c[2] < 30;
                let is_red_src = c[0] > 220 && c[1] < 30 && c[2] < 30;
                let is_black_sea = c[0] < 10 && c[1] < 10 && c[2] < 10;
                if !is_white && !is_magenta && !is_green_src && !is_red_src && !is_black_sea {
                    210
                } else {
                    0
                }
            })
            .collect()
    } else {
        vec![0u8; (w * h) as usize]
    }
}

fn native_river_dims(map_w: usize, map_h: usize) -> (u32, u32) {
    let rw = (map_w as u32).clamp(64, 8192);
    let rh = (map_h as u32).clamp(64, 8192);
    (rw, rh)
}

/// Reads an uncompressed 8-bit indexed BMP directly into raw palette indices resized cleanly with Nearest.
fn try_read_bmp_indices_resized(path: &Path, target_w: u32, target_h: u32, flip_y: bool) -> Option<Vec<u8>> {
    let mut f = File::open(path).ok()?;
    let mut hdr = [0u8; 54];
    if f.read_exact(&mut hdr).is_err() {
        return None;
    }
    if &hdr[0..2] != b"BM" {
        return None;
    }
    let data_offset = u32::from_le_bytes(hdr[10..14].try_into().ok()?) as usize;
    let dib_w = i32::from_le_bytes(hdr[18..22].try_into().ok()?);
    let dib_h = i32::from_le_bytes(hdr[22..26].try_into().ok()?);
    let bpp = u16::from_le_bytes(hdr[28..30].try_into().ok()?);
    let comp = u32::from_le_bytes(hdr[30..34].try_into().ok()?);
    if bpp != 8 || comp != 0 || dib_w <= 0 || dib_h == 0 {
        return None;
    }
    let src_w = dib_w as usize;
    let top_down = dib_h < 0;
    let src_h = dib_h.unsigned_abs() as usize;
    let row_stride = (src_w + 3) & !3;

    let mut all = Vec::new();
    f = File::open(path).ok()?;
    f.read_to_end(&mut all).ok()?;
    if all.len() < data_offset + row_stride * src_h {
        return None;
    }

    let tw = target_w as usize;
    let th = target_h as usize;
    let mut out = vec![0u8; tw * th];
    for ty in 0..th {
        let vy = (ty * src_h / th).min(src_h - 1);
        let bmp_row = if top_down ^ flip_y { vy } else { src_h - 1 - vy };
        let row_start = data_offset + bmp_row * row_stride;
        for tx in 0..tw {
            let vx = (tx * src_w / tw).min(src_w - 1);
            out[ty * tw + tx] = all[row_start + vx];
        }
    }
    Some(out)
}

fn sample_sea_at_grid(sea_mask: Option<&[bool]>, map_w: usize, map_h: usize, gw: usize, gh: usize) -> Vec<bool> {
    let Some(sm) = sea_mask else {
        return vec![false; gw * gh];
    };
    if sm.len() != map_w * map_h || map_w == 0 || map_h == 0 {
        return vec![false; gw * gh];
    }
    let mut out = vec![false; gw * gh];
    out.par_chunks_mut(gw).enumerate().for_each(|(y, row)| {
        let my = ((y * (map_h - 1)) / (gh - 1).max(1)).min(map_h - 1);
        for x in 0..gw {
            let mx = ((x * (map_w - 1)) / (gw - 1).max(1)).min(map_w - 1);
            row[x] = sm[my * map_w + mx];
        }
    });
    out
}

fn compute_coast_distance(sea_grid: &[bool], w: usize, h: usize, max_steps: usize) -> Vec<f32> {
    let n = w * h;
    let mut dist = vec![max_steps as f32; n];
    // Land coast = distance into sea (or into land)
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let s = sea_grid[idx];
            let adj = (x > 0 && sea_grid[idx - 1] != s)
                || (x + 1 < w && sea_grid[idx + 1] != s)
                || (y > 0 && sea_grid[idx - w] != s)
                || (y + 1 < h && sea_grid[idx + w] != s);
            if adj {
                dist[idx] = 0.0;
            }
        }
    }
    // Fast 2-pass chamfer distance
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let mut d = dist[idx];
            if x > 0 {
                d = d.min(dist[idx - 1] + 1.0);
            }
            if y > 0 {
                d = d.min(dist[idx - w] + 1.0);
            }
            if x > 0 && y > 0 {
                d = d.min(dist[idx - w - 1] + 1.414);
            }
            dist[idx] = d;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let idx = y * w + x;
            let mut d = dist[idx];
            if x + 1 < w {
                d = d.min(dist[idx + 1] + 1.0);
            }
            if y + 1 < h {
                d = d.min(dist[idx + w] + 1.0);
            }
            if x + 1 < w && y + 1 < h {
                d = d.min(dist[idx + w + 1] + 1.414);
            }
            dist[idx] = d.min(max_steps as f32);
        }
    }
    dist
}

fn smooth_grid(src: &mut [f32], w: usize, h: usize, passes: usize) {
    let mut tmp = vec![0.0f32; w * h];
    for _ in 0..passes {
        tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                let x0 = x.saturating_sub(1);
                let x1 = (x + 1).min(w - 1);
                row[x] = (src[y * w + x0] + 2.0 * src[y * w + x] + src[y * w + x1]) * 0.25;
            }
        });
        src.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let y0 = y.saturating_sub(1);
            let y1 = (y + 1).min(h - 1);
            for x in 0..w {
                row[x] = (tmp[y0 * w + x] + 2.0 * tmp[y * w + x] + tmp[y1 * w + x]) * 0.25;
            }
        });
    }
}

fn build_normals_from_height(height: &[f32], w: usize, h: usize, strength: f32) -> Vec<[u8; 2]> {
    let mut normals = vec![[128u8, 128u8]; w * h];
    normals.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);
            let gx = (height[y * w + x1] - height[y * w + x0]) * strength;
            let gy = (height[y1 * w + x] - height[y0 * w + x]) * strength;
            let len = (gx * gx + gy * gy + 1.0).sqrt();
            let nx = (-gx / len * 127.0 + 128.0).clamp(0.0, 255.0) as u8;
            let ny = (-gy / len * 127.0 + 128.0).clamp(0.0, 255.0) as u8;
            row[x] = [nx, ny];
        }
    });
    normals
}

fn synthesize_ocean_wave_normal(size: u32) -> Vec<u8> {
    let s = size as usize;
    let mut hmap = vec![0.0f32; s * s];
    let tau = std::f32::consts::TAU;
    for y in 0..s {
        let fy = y as f32 / s as f32;
        for x in 0..s {
            let fx = x as f32 / s as f32;
            let w1 = (tau * (fx * 3.0 + fy * 2.0)).sin() * 0.38;
            let w2 = (tau * (fx * 5.0 - fy * 4.0) + 1.1).sin() * 0.25;
            let w3 = (tau * (fx * 11.0 + fy * 7.0) + 2.3).cos() * 0.14;
            let w4 = (tau * (fx * 17.0 - fy * 13.0) + 0.7).sin() * 0.08;
            hmap[y * s + x] = w1 + w2 + w3 + w4;
        }
    }
    let mut rgba = vec![0u8; s * s * 4];
    for y in 0..s {
        let y0 = (y + s - 1) % s;
        let y1 = (y + 1) % s;
        for x in 0..s {
            let x0 = (x + s - 1) % s;
            let x1 = (x + 1) % s;
            let gx = (hmap[y * s + x1] - hmap[y * s + x0]) * 1.4;
            let gy = (hmap[y1 * s + x] - hmap[y0 * s + x]) * 1.4;
            let inv = 1.0 / (gx * gx + gy * gy + 1.0).sqrt();
            let o = (y * s + x) * 4;
            rgba[o] = (((-gx * inv) * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
            rgba[o + 1] = (((-gy * inv) * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
            rgba[o + 2] = ((inv * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
            rgba[o + 3] = 255;
        }
    }
    rgba
}

fn default_grid_dims(map_w: usize, map_h: usize) -> ((u32, u32), (u32, u32)) {
    let mw = ((map_w / 16).clamp(220, 384)) as u32;
    let mh = ((map_h / 16).clamp(96, 192)) as u32;
    let tw = (map_w as u32).min(2048).max(512);
    let th = if map_w > 0 {
        (((tw as f64) * (map_h as f64) / (map_w as f64)).round() as u32).clamp(256, 1024)
    } else {
        768
    };
    ((mw, mh), (tw, th))
}

/// Separate 3D loader for **Hearts of Iron IV** (`heightmap.bmp`, `world_normal.bmp`, `colormap_rgb_cityemissivemask_a.dds`, `colormap_water_0.dds`, `reflection.dds`, `rivers.bmp`).
pub fn load_hoi4_3d_assets(
    style_engine: &MapStyleEngine,
    sea_mask: Option<&[bool]>,
    map_w: usize,
    map_h: usize,
) -> Assets3dGpuData {
    let ((mesh_w, mesh_h), (tex_w, tex_h)) = default_grid_dims(map_w, map_h);
    let water_level = 95.7 / 255.0; // HOI4 pdxwater.shader WATER_HEIGHT
    let flip = style_engine.flip_y;
    let mut loaded_parts = Vec::new();

    // 1. Heightmap
    let height_cands = ["heightmap.bmp", "heightmap.png"];
    let mut height_tex = vec![water_level + 0.08; (tex_w * tex_h) as usize];
    if let Some((h_fp, src)) = style_engine.find_mod_first_with_source("hoi4", &height_cands, true) {
        if let Ok(mut img) = load_dynamic_image_any(&h_fp) {
            if flip {
                img = img.flipv();
            }
            let luma = img.to_luma8();
            let resized = if luma.dimensions() != (tex_w, tex_h) {
                image::imageops::resize(&luma, tex_w, tex_h, FilterType::Triangle)
            } else {
                luma
            };
            height_tex = resized.into_raw().into_iter().map(|v| v as f32 / 255.0).collect();
            loaded_parts.push(format!("heightmap({})", src));
        }
    }

    // 2. Align height_tex subtly with active MapPainter sea_mask so painted land doesn't drown
    let sea_tex = sample_sea_at_grid(sea_mask, map_w, map_h, tex_w as usize, tex_h as usize);
    let coast_dist = compute_coast_distance(&sea_tex, tex_w as usize, tex_h as usize, 28);
    if sea_mask.is_some() {
        height_tex.par_iter_mut().enumerate().for_each(|(i, h)| {
            if sea_tex[i] {
                let d = (coast_dist[i] / 18.0).min(1.0);
                let target_sea = water_level - 0.015 - d * 0.14;
                *h = (*h).min(target_sea).clamp(0.02, water_level - 0.012);
            } else {
                // Taper gently right at coastlines/lakes so land meets water_level cleanly with zero parallax gaps
                let shore_t = (coast_dist[i] / 2.2).clamp(0.0, 1.0);
                let min_h = water_level + 0.002 + shore_t * 0.014;
                *h = (*h).max(min_h);
                if shore_t < 1.0 {
                    *h = water_level + (*h - water_level) * (0.15 + 0.85 * shore_t);
                }
            }
        });
    }

    // Downsample to mesh height grid
    let mut height_grid = vec![water_level; (mesh_w * mesh_h) as usize];
    for my in 0..mesh_h as usize {
        let ty = ((my * (tex_h as usize - 1)) / (mesh_h as usize - 1).max(1)).min(tex_h as usize - 1);
        for mx in 0..mesh_w as usize {
            let tx = ((mx * (tex_w as usize - 1)) / (mesh_w as usize - 1).max(1)).min(tex_w as usize - 1);
            height_grid[my * mesh_w as usize + mx] = height_tex[ty * tex_w as usize + tx];
        }
    }
    smooth_grid(&mut height_grid, mesh_w as usize, mesh_h as usize, 1);

    // 3. World Normal + Rivers + Coast Foam
    let norm_cands = ["world_normal.bmp", "world_normal_0.bmp", "world_normal.png"];
    let mut nx_ny: Vec<[u8; 2]> = if let Some((n_fp, src)) = style_engine.find_mod_first_with_source("hoi4", &norm_cands, true) {
        if let Ok(rgba) = load_resized_rgba(&n_fp, tex_w, tex_h, flip) {
            loaded_parts.push(format!("normal({})", src));
            rgba.chunks_exact(4).map(|c| [c[0], c[1]]).collect()
        } else {
            build_normals_from_height(&height_tex, tex_w as usize, tex_h as usize, 22.0)
        }
    } else {
        build_normals_from_height(&height_tex, tex_w as usize, tex_h as usize, 22.0)
    };
    if nx_ny.len() != (tex_w * tex_h) as usize {
        nx_ny = build_normals_from_height(&height_tex, tex_w as usize, tex_h as usize, 22.0);
    }

    let river_cands = ["rivers.bmp", "rivers.png"];
    let (river_w, river_h) = native_river_dims(map_w, map_h);
    let river_r8 = if let Some((r_fp, src)) = style_engine.find_mod_first_with_source("hoi4", &river_cands, true) {
        loaded_parts.push(format!("rivers({})", src));
        extract_river_mask(&r_fp, river_w, river_h, flip)
    } else {
        vec![0u8; (river_w * river_h) as usize]
    };

    let mut normal_river_rgba = vec![0u8; (tex_w * tex_h * 4) as usize];
    normal_river_rgba
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, out)| {
            let x = (i % tex_w as usize) * river_w as usize / tex_w as usize;
            let y = (i / tex_w as usize) * river_h as usize / tex_h as usize;
            out[0] = nx_ny[i][0];
            out[1] = nx_ny[i][1];
            out[2] = if sea_tex[i] { 0 } else { river_r8[y * river_w as usize + x] };
            let foam = if sea_tex[i] {
                ((1.0 - (coast_dist[i] / 6.0).min(1.0)) * 255.0) as u8
            } else {
                0
            };
            out[3] = foam;
        });

    // 4. Land Colormap (with city emissive in Alpha)
    let land_cands = [
        "colormap_rgb_cityemissivemask_a.dds",
        "colormap_rgb_cityemissivemask_a.png",
        "colormap.dds",
    ];
    let land_colormap_rgba = if let Some((l_fp, src)) = style_engine.find_mod_first_with_source("hoi4", &land_cands, false) {
        if let Ok(rgba) = load_resized_rgba(&l_fp, tex_w, tex_h, flip) {
            loaded_parts.push(format!("land({})", src));
            rgba
        } else {
            vec![150u8; (tex_w * tex_h * 4) as usize]
        }
    } else {
        vec![150u8; (tex_w * tex_h * 4) as usize]
    };

    // 5. Water Colormap
    let water_cands = ["colormap_water_0.dds", "colormap_water_0.png", "colormap_water.dds"];
    let water_colormap_rgba = if let Some((w_fp, src)) = style_engine.find_mod_first_with_source("hoi4", &water_cands, false) {
        if let Ok(rgba) = load_resized_rgba(&w_fp, tex_w, tex_h, flip) {
            loaded_parts.push(format!("water({})", src));
            rgba
        } else {
            vec![26, 56, 86, 255].repeat((tex_w * tex_h) as usize)
        }
    } else {
        vec![26, 56, 86, 255].repeat((tex_w * tex_h) as usize)
    };

    // 6. Wave Normal (multi-octave water normals)
    let wave_w = 512u32;
    let wave_h = 512u32;
    let wave_normal_rgba = synthesize_ocean_wave_normal(512);

    // 7. Sky/Environment Reflection (HOI4 reflection.dds — never flip_y an env/sky texture)
    let refl_cands = ["reflection.dds", "fow_rgb_waterspec_a.dds"];
    let (extra_w, extra_h, extra_rgba) = if let Some((rf_fp, src)) = style_engine.find_mod_first_with_source("hoi4", &refl_cands, false) {
        if let Ok(res) = load_native_rgba(&rf_fp, 1024, false) {
            loaded_parts.push(format!("refl({})", src));
            res
        } else {
            (64, 64, vec![120, 165, 210, 255].repeat(64 * 64))
        }
    } else {
        (64, 64, vec![120, 165, 210, 255].repeat(64 * 64))
    };

    Assets3dGpuData {
        profile: Game3dProfile::Hoi4,
        cache_key: (
            "hoi4".to_string(),
            style_engine.get_game_path("hoi4").map(String::from),
            if style_engine.use_mod_overlay { style_engine.get_mod_path("hoi4").map(String::from) } else { None },
            map_w,
            map_h,
            flip,
            sea_mask.is_some(),
        ),
        mesh_w,
        mesh_h,
        height_grid,
        water_level,
        tex_w,
        tex_h,
        land_colormap_rgba,
        water_colormap_rgba,
        normal_river_rgba,
        wave_w,
        wave_h,
        wave_normal_rgba,
        extra_w,
        extra_h,
        extra_rgba,
        vic2_sheet_w: 1,
        vic2_sheet_h: 1,
        vic2_sheet_rgba: vec![180, 180, 180, 255],
        river_w,
        river_h,
        river_r8,
        status_summary: format!("HOI4 3D: {}", loaded_parts.join(", ")),
    }
}

/// Separate 3D loader for **Victoria 2** (`terrain.bmp` index heightfield + `colormap.dds` + `colormap_water.dds` + `sea_normal.dds` + `map_overlay_tile.dds` + `rivers.bmp`).
pub fn load_vic2_3d_assets(
    style_engine: &MapStyleEngine,
    sea_mask: Option<&[bool]>,
    map_w: usize,
    map_h: usize,
) -> Assets3dGpuData {
    let ((mesh_w, mesh_h), (tex_w, tex_h)) = default_grid_dims(map_w, map_h);
    let water_level = 0.25f32;
    let flip = style_engine.flip_y;
    let mut loaded_parts = Vec::new();

    let sea_tex = sample_sea_at_grid(sea_mask, map_w, map_h, tex_w as usize, tex_h as usize);
    let coast_dist = compute_coast_distance(&sea_tex, tex_w as usize, tex_h as usize, 28);

    // Pre-read terrain.bmp indices so we know EXACTLY which pixels were vanilla Vic2 sea (254) vs land (< 64)
    let terrain_indices_res = style_engine
        .find_mod_first_with_source("vic2", &["terrain.bmp"], true)
        .and_then(|(t_fp, src)| {
            try_read_bmp_indices_resized(&t_fp, tex_w, tex_h, flip).map(|idx| (idx, src))
        });

    // 1. Land Colormap (Vic2 colormap.dds)
    let land_cands = ["colormap.dds", "colormap_political.dds", "colormap_no_shadow.dds", "colormap.png"];
    let mut land_colormap_rgba = if let Some((l_fp, src)) = style_engine.find_mod_first_with_source("vic2", &land_cands, false) {
        if let Ok(rgba) = load_resized_rgba(&l_fp, tex_w, tex_h, flip) {
            loaded_parts.push(format!("colormap({})", src));
            rgba
        } else {
            vec![198, 184, 152, 5].repeat((tex_w * tex_h) as usize)
        }
    } else {
        vec![198, 184, 152, 5].repeat((tex_w * tex_h) as usize)
    };
    if sea_mask.is_some() {
        let mut lsum = [0u64; 3];
        let mut lcnt = 0u64;
        for (i, px) in land_colormap_rgba.chunks_exact(4).enumerate() {
            let v_is_land = terrain_indices_res
                .as_ref()
                .map(|(ind, _)| ind[i] < 64)
                .unwrap_or(px[0] >= px[2]);
            if !sea_tex[i] && v_is_land && (px[0] as u16 + px[1] as u16 + px[2] as u16) > 120 {
                lsum[0] += px[0] as u64;
                lsum[1] += px[1] as u64;
                lsum[2] += px[2] as u64;
                lcnt += 1;
            }
        }
        let fallback_land = if lcnt > 0 {
            [(lsum[0] / lcnt) as u8, (lsum[1] / lcnt) as u8, (lsum[2] / lcnt) as u8]
        } else {
            [148, 146, 112]
        };
        land_colormap_rgba.par_chunks_exact_mut(4).enumerate().for_each(|(i, px)| {
            let v_is_sea = terrain_indices_res
                .as_ref()
                .map(|(ind, _)| ind[i] == 254)
                .unwrap_or(px[2] > px[0].saturating_add(10) && px[0] < 95 && px[1] < 115);
            // If user map has LAND here, never paint vanilla Vic2 ocean from colormap.dds
            if !sea_tex[i] && v_is_sea {
                px[0] = fallback_land[0];
                px[1] = fallback_land[1];
                px[2] = fallback_land[2];
            }
            px[3] = 5;
        });
    } else {
        for px in land_colormap_rgba.chunks_exact_mut(4) {
            px[3] = 5; // default plains index
        }
    }

    // 2. Water Colormap + tiled Vic2 water.dds surface texture
    let water_cands = ["colormap_water.dds", "colormap_water.png"];
    let mut water_colormap_rgba = if let Some((w_fp, src)) = style_engine.find_mod_first_with_source("vic2", &water_cands, false) {
        if let Ok(rgba) = load_resized_rgba(&w_fp, tex_w, tex_h, flip) {
            loaded_parts.push(format!("water({})", src));
            rgba
        } else {
            vec![44, 108, 134, 255].repeat((tex_w * tex_h) as usize)
        }
    } else {
        vec![44, 108, 134, 255].repeat((tex_w * tex_h) as usize)
    };
    if sea_mask.is_some() {
        let mut wsum = [0u64; 3];
        let mut wcnt = 0u64;
        for (i, px) in water_colormap_rgba.chunks_exact(4).enumerate() {
            let lum = (px[0] as u16 * 77 + px[1] as u16 * 150 + px[2] as u16 * 29) >> 8;
            let v_is_sea = terrain_indices_res
                .as_ref()
                .map(|(ind, _)| ind[i] == 254)
                .unwrap_or(true);
            if v_is_sea && px[2] > px[0].saturating_add(15) && px[0] < 90 && lum >= 24 && lum <= 130 {
                wsum[0] += px[0] as u64;
                wsum[1] += px[1] as u64;
                wsum[2] += px[2] as u64;
                wcnt += 1;
            }
        }
        let fallback_sea = if wcnt > 0 {
            [(wsum[0] / wcnt) as u8, (wsum[1] / wcnt) as u8, (wsum[2] / wcnt) as u8]
        } else {
            [53, 92, 117]
        };
        water_colormap_rgba.par_chunks_exact_mut(4).enumerate().for_each(|(i, px)| {
            if sea_tex[i] {
                let lum = (px[0] as u16 * 77 + px[1] as u16 * 150 + px[2] as u16 * 29) >> 8;
                let v_is_land = terrain_indices_res
                    .as_ref()
                    .map(|(ind, _)| ind[i] != 254)
                    .unwrap_or(false);
                // If user map has SEA here, replace any vanilla Vic2 land/shallow-shelf pixels in colormap_water.dds
                if v_is_land || px[0] > 90 || px[0].saturating_add(12) >= px[2] || lum < 24 || lum > 135 {
                    px[0] = fallback_sea[0];
                    px[1] = fallback_sea[1];
                    px[2] = fallback_sea[2];
                }
            }
        });
    }
    if let Some((wt_fp, _)) = style_engine.find_mod_first_with_source("vic2", &["water.dds", "water.png"], false) {
        if let Ok((ww, wh, wt_rgba)) = load_native_rgba(&wt_fp, 1024, false) {
            let ww_u = ww as usize;
            let wh_u = wh as usize;
            let tw_u = tex_w as usize;
            if ww_u > 0 && wh_u > 0 {
                water_colormap_rgba
                    .par_chunks_exact_mut(4)
                    .enumerate()
                    .for_each(|(i, px)| {
                        let x = (i % tw_u) % ww_u;
                        let y = (i / tw_u) % wh_u;
                        let wo = (y * ww_u + x) * 4;
                        let wr = wt_rgba[wo] as f32 / 255.0;
                        let wg = wt_rgba[wo + 1] as f32 / 255.0;
                        let wb = wt_rgba[wo + 2] as f32 / 255.0;
                        px[0] = ((px[0] as f32 * (0.58 + wr * 0.84)).clamp(0.0, 255.0)) as u8;
                        px[1] = ((px[1] as f32 * (0.58 + wg * 0.84)).clamp(0.0, 255.0)) as u8;
                        px[2] = ((px[2] as f32 * (0.58 + wb * 0.84)).clamp(0.0, 255.0)) as u8;
                    });
                loaded_parts.push("water_tex".to_string());
            }
        }
    }

    // 3. Elevation: use heightmap if a Vic2 mod provides one, else build true terrain-type 3D relief from terrain.bmp indices!

    let mut height_tex = vec![0.32f32; (tex_w * tex_h) as usize];
    if let Some((h_fp, src)) = style_engine.find_mod_first_with_source("vic2", &["heightmap.bmp", "heightmap.png"], true) {
        if let Ok(mut img) = load_dynamic_image_any(&h_fp) {
            if flip {
                img = img.flipv();
            }
            let luma = img.to_luma8();
            let resized = if luma.dimensions() != (tex_w, tex_h) {
                image::imageops::resize(&luma, tex_w, tex_h, FilterType::Triangle)
            } else {
                luma
            };
            height_tex = resized.into_raw().into_iter().map(|v| v as f32 / 255.0).collect();
            loaded_parts.push(format!("heightmap({})", src));
        }
    } else if let Some((indices, src)) = terrain_indices_res.as_ref() {
            loaded_parts.push(format!("terrain_relief({})", src));
            // Encode valid terrain sheet indices (0..=63); replace PTI (64..=253|255) with plains (5)
            // and mark ocean (254) as 255 sentinel, then dilate adjacent land indices into coastal ocean pixels
            // so the 4-corner bilinear sample on coastlines never blends gray/purple tile 63.
            let tw_u = tex_w as usize;
            let th_u = tex_h as usize;
            let mut clean_idx: Vec<u8> = indices
                .iter()
                .map(|&idx| {
                    if idx < 64 {
                        idx
                    } else if idx == 254 {
                        255
                    } else {
                        5
                    }
                })
                .collect();
            for _ in 0..3 {
                let prev = clean_idx.clone();
                let mut changed = false;
                for y in 0..th_u {
                    for x in 0..tw_u {
                        let p = y * tw_u + x;
                        if prev[p] != 255 {
                            continue;
                        }
                        let mut found = 255u8;
                        for (nx, ny) in [
                            (x.saturating_sub(1), y),
                            ((x + 1).min(tw_u - 1), y),
                            (x, y.saturating_sub(1)),
                            (x, (y + 1).min(th_u - 1)),
                        ] {
                            let cand = prev[ny * tw_u + nx];
                            if cand < 64 {
                                found = cand;
                                break;
                            }
                        }
                        if found < 64 {
                            clean_idx[p] = found;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            for (i, &cidx) in clean_idx.iter().enumerate() {
                land_colormap_rgba[i * 4 + 3] = if cidx < 64 { cidx } else { 5 };
            }
            height_tex.par_iter_mut().enumerate().for_each(|(i, h)| {
                let idx = indices[i];
                // Victoria 2 terrain.txt category index mapping
                let base_h = match idx {
                    24..=31 | 56..=63 => 0.84,            // mountains (Himalayas, Alps, Andes, Rockies)
                    16..=19 => 0.56,                      // hills
                    12..=15 | 20..=23 | 40..=43 => 0.39,  // forest / woods / jungle
                    44..=47 => 0.28,                      // marsh
                    64..=255 => if sea_mask.is_some() && !sea_tex[i] { 0.34 } else { 0.14 }, // reclaimed land vs ocean
                    _ => 0.34,                            // plains / farmlands / steppe / desert / arctic
                };
                // Modulate subtly with Vic2 colormap detail so ridges/valleys have organic variation
                let cr = land_colormap_rgba[i * 4] as f32 / 255.0;
                *h = base_h + (cr - 0.5) * 0.08;
            });
            smooth_grid(&mut height_tex, tex_w as usize, tex_h as usize, 3);
    }

    // Clamp cleanly against sea_mask and taper smoothly right at shores/lakes so land meets water_level seamlessly
    height_tex.par_iter_mut().enumerate().for_each(|(i, h)| {
        if sea_tex[i] {
            let d = (coast_dist[i] / 18.0).min(1.0);
            *h = (water_level - 0.014 - d * 0.14).clamp(0.02, water_level - 0.012);
        } else {
            let inland = (coast_dist[i] / 24.0).min(1.0) * 0.06;
            let raw_h = (*h + inland).max(water_level + 0.016).min(0.99);
            let shore_t = (coast_dist[i] / 2.2).clamp(0.0, 1.0);
            *h = water_level + (raw_h - water_level) * (0.15 + 0.85 * shore_t);
        }
    });

    let mut height_grid = vec![water_level; (mesh_w * mesh_h) as usize];
    for my in 0..mesh_h as usize {
        let ty = ((my * (tex_h as usize - 1)) / (mesh_h as usize - 1).max(1)).min(tex_h as usize - 1);
        for mx in 0..mesh_w as usize {
            let tx = ((mx * (tex_w as usize - 1)) / (mesh_w as usize - 1).max(1)).min(tex_w as usize - 1);
            height_grid[my * mesh_w as usize + mx] = height_tex[ty * tex_w as usize + tx];
        }
    }
    smooth_grid(&mut height_grid, mesh_w as usize, mesh_h as usize, 1);

    // 4. Computed Slope Normals + Native Vic2 Rivers + Coast Surf
    let normals = build_normals_from_height(&height_tex, tex_w as usize, tex_h as usize, 24.0);
    let (river_w, river_h) = native_river_dims(map_w, map_h);
    let river_r8 = if let Some((r_fp, src)) = style_engine.find_mod_first_with_source("vic2", &["rivers.bmp", "rivers.png"], true) {
        loaded_parts.push(format!("rivers({})", src));
        extract_river_mask(&r_fp, river_w, river_h, flip)
    } else {
        vec![0u8; (river_w * river_h) as usize]
    };

    let mut normal_river_rgba = vec![0u8; (tex_w * tex_h * 4) as usize];
    normal_river_rgba
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, out)| {
            let x = (i % tex_w as usize) * river_w as usize / tex_w as usize;
            let y = (i / tex_w as usize) * river_h as usize / tex_h as usize;
            out[0] = normals[i][0];
            out[1] = normals[i][1];
            out[2] = if sea_tex[i] { 0 } else { river_r8[y * river_w as usize + x] };
            let foam = if sea_tex[i] {
                ((1.0 - (coast_dist[i] / 7.0).min(1.0)) * 255.0) as u8
            } else {
                0
            };
            out[3] = foam;
        });

    // 5. Real Vic2 Sea Normal (`sea_normal.dds`) + Shore surf (`shore.tga` / `shore_alpha.tga`)
    // Tiling normal/surf textures MUST NEVER be vertically flipped by world `flip_y`.
    let (wave_w, wave_h, mut wave_normal_rgba) = if let Some((sn_fp, src)) = style_engine.find_mod_first_with_source("vic2", &["sea_normal.dds", "water_normal.dds"], false) {
        if let Ok(res) = load_native_rgba(&sn_fp, 1024, false) {
            loaded_parts.push(format!("sea_normal({})", src));
            res
        } else {
            (512, 512, synthesize_ocean_wave_normal(512))
        }
    } else {
        (512, 512, synthesize_ocean_wave_normal(512))
    };
    if let Some((sh_fp, src)) = style_engine.find_mod_first_with_source("vic2", &["shore.tga", "shore.dds"], false) {
        if let Ok((sw, sh, sh_rgba)) = load_native_rgba(&sh_fp, 256, false) {
            let sw_u = sw as usize;
            let sh_u = sh as usize;
            let ww_u = wave_w as usize;
            if sw_u > 0 && sh_u > 0 {
                wave_normal_rgba
                    .par_chunks_exact_mut(4)
                    .enumerate()
                    .for_each(|(i, dst)| {
                        let sx = (i % ww_u) % sw_u;
                        let sy = (i / ww_u) % sh_u;
                        let so = (sy * sw_u + sx) * 4;
                        let lum = (sh_rgba[so] as u32 * 77 + sh_rgba[so + 1] as u32 * 150 + sh_rgba[so + 2] as u32 * 29) >> 8;
                        dst[3] = lum.min(255) as u8;
                    });
                loaded_parts.push(format!("shore({})", src));
            }
        }
    }

    // 6. Vic2 Cartographic Paper Tile (`map_overlay_tile.dds`) — repeating tile, never flip_y
    let (extra_w, extra_h, extra_rgba) = load_vic2_paper_tile(style_engine, &mut loaded_parts);

    // 7. Vic2 8x8 Terrain Texture Sheet (`texturesheet.tga` / `texturesheet.dds`)
    // CRITICAL: `texturesheet` is an 8x8 row-major lookup atlas (`idx 0..63`, row 0 = arctic, row 6 = desert)
    // and MUST NEVER be flipped by world `flip_y`!
    let sheet_cands = ["texturesheet.tga", "texturesheet.dds", "texturesheet2.tga"];
    let (vic2_sheet_w, vic2_sheet_h, vic2_sheet_rgba) = if let Some((ts_fp, src)) = style_engine.find_mod_first_with_source("vic2", &sheet_cands, false) {
        if let Ok(res) = load_native_rgba(&ts_fp, 2048, false) {
            loaded_parts.push(format!("sheet({})", src));
            res
        } else {
            (1, 1, vec![180, 180, 180, 255])
        }
    } else {
        (1, 1, vec![180, 180, 180, 255])
    };

    Assets3dGpuData {
        profile: Game3dProfile::Vic2,
        cache_key: (
            "vic2".to_string(),
            style_engine.get_game_path("vic2").map(String::from),
            if style_engine.use_mod_overlay { style_engine.get_mod_path("vic2").map(String::from) } else { None },
            map_w,
            map_h,
            flip,
            sea_mask.is_some(),
        ),
        mesh_w,
        mesh_h,
        height_grid,
        water_level,
        tex_w,
        tex_h,
        land_colormap_rgba,
        water_colormap_rgba,
        normal_river_rgba,
        wave_w,
        wave_h,
        wave_normal_rgba,
        extra_w,
        extra_h,
        extra_rgba,
        vic2_sheet_w,
        vic2_sheet_h,
        vic2_sheet_rgba,
        river_w,
        river_h,
        river_r8,
        status_summary: format!("Vic2 3D: {}", loaded_parts.join(", ")),
    }
}

/// Standalone clean 3D fallback when `style_mode == "none"`.
pub fn load_clean_3d_assets(
    sea_mask: Option<&[bool]>,
    builtin_water_rgb: Option<&[u8]>,
    map_w: usize,
    map_h: usize,
) -> Assets3dGpuData {
    let ((mesh_w, mesh_h), (tex_w, tex_h)) = default_grid_dims(map_w, map_h);
    let water_level = 0.25f32;
    let sea_tex = sample_sea_at_grid(sea_mask, map_w, map_h, tex_w as usize, tex_h as usize);
    let coast_dist = compute_coast_distance(&sea_tex, tex_w as usize, tex_h as usize, 28);

    let mut height_tex = vec![water_level + 0.05; (tex_w * tex_h) as usize];
    height_tex.par_iter_mut().enumerate().for_each(|(i, h)| {
        let fx = (i % tex_w as usize) as f32 * 0.015;
        let fy = (i / tex_w as usize) as f32 * 0.015;
        let micro = ((fx * 1.7 + fy * 0.9).sin() * (fx * 0.6 - fy * 1.4).cos()) * 0.06;
        if sea_tex[i] {
            let d = (coast_dist[i] / 18.0).min(1.0);
            *h = (water_level - 0.015 - d * 0.12).clamp(0.02, water_level - 0.012);
        } else {
            let d = (coast_dist[i] / 24.0).min(1.0);
            *h = (water_level + 0.02 + d * 0.22 + micro).clamp(water_level + 0.015, 0.95);
        }
    });
    smooth_grid(&mut height_tex, tex_w as usize, tex_h as usize, 2);

    let mut height_grid = vec![water_level; (mesh_w * mesh_h) as usize];
    for my in 0..mesh_h as usize {
        let ty = ((my * (tex_h as usize - 1)) / (mesh_h as usize - 1).max(1)).min(tex_h as usize - 1);
        for mx in 0..mesh_w as usize {
            let tx = ((mx * (tex_w as usize - 1)) / (mesh_w as usize - 1).max(1)).min(tex_w as usize - 1);
            height_grid[my * mesh_w as usize + mx] = height_tex[ty * tex_w as usize + tx];
        }
    }

    let normals = build_normals_from_height(&height_tex, tex_w as usize, tex_h as usize, 22.0);
    let mut normal_river_rgba = vec![0u8; (tex_w * tex_h * 4) as usize];
    normal_river_rgba
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, out)| {
            out[0] = normals[i][0];
            out[1] = normals[i][1];
            out[2] = 0;
            out[3] = if sea_tex[i] { ((1.0 - (coast_dist[i] / 6.0).min(1.0)) * 255.0) as u8 } else { 0 };
        });

    let water_colormap_rgba = if let Some(bw) = builtin_water_rgb {
        if bw.len() == map_w * map_h * 3 && map_w > 0 && map_h > 0 {
            let mut out = vec![255u8; (tex_w * tex_h * 4) as usize];
            let tw_u = tex_w as usize;
            let th_u = tex_h as usize;
            out.par_chunks_exact_mut(4).enumerate().for_each(|(i, dst)| {
                let x = i % tw_u;
                let y = i / tw_u;
                let mx = (x * (map_w - 1)) / (tw_u - 1).max(1);
                let my = (y * (map_h - 1)) / (th_u - 1).max(1);
                let o = (my * map_w + mx) * 3;
                dst[0] = bw[o];
                dst[1] = bw[o + 1];
                dst[2] = bw[o + 2];
                dst[3] = 255;
            });
            out
        } else {
            vec![34, 82, 118, 255].repeat((tex_w * tex_h) as usize)
        }
    } else {
        vec![34, 82, 118, 255].repeat((tex_w * tex_h) as usize)
    };

    Assets3dGpuData {
        profile: Game3dProfile::None,
        cache_key: ("none".to_string(), None, None, map_w, map_h, false, sea_mask.is_some()),
        mesh_w,
        mesh_h,
        height_grid,
        water_level,
        tex_w,
        tex_h,
        land_colormap_rgba: vec![210, 210, 210, 0].repeat((tex_w * tex_h) as usize),
        water_colormap_rgba,
        normal_river_rgba,
        wave_w: 512,
        wave_h: 512,
        wave_normal_rgba: synthesize_ocean_wave_normal(512),
        extra_w: 64,
        extra_h: 64,
        extra_rgba: vec![120, 165, 210, 255].repeat(64 * 64),
        vic2_sheet_w: 1,
        vic2_sheet_h: 1,
        vic2_sheet_rgba: vec![180, 180, 180, 255],
        river_w: 1,
        river_h: 1,
        river_r8: vec![0],
        status_summary: "Стандартный 3D рельеф".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_real_hoi4_and_vic2_3d_loaders() {
        let mut engine = MapStyleEngine::new(PathBuf::from("."));
        engine.game_paths.hoi4 = Some(r"E:\Steam\steamapps\common\Hearts of Iron IV".to_string());
        engine.game_paths.vic2 = Some(r"E:\Steam\steamapps\common\Victoria 2".to_string());

        let h4 = load_hoi4_3d_assets(&engine, None, 5632, 2048);
        println!("HOI4 summary: {}", h4.status_summary);
        assert!(h4.status_summary.contains("heightmap("), "HOI4 heightmap missing: {}", h4.status_summary);
        assert!(h4.status_summary.contains("land("), "HOI4 land missing: {}", h4.status_summary);
        assert!(h4.status_summary.contains("water("), "HOI4 water missing: {}", h4.status_summary);

        let v2 = load_vic2_3d_assets(&engine, None, 5632, 2048);
        println!("Vic2 summary: {}", v2.status_summary);
        assert!(v2.status_summary.contains("terrain_relief("), "Vic2 terrain.bmp relief missing: {}", v2.status_summary);
        assert!(v2.status_summary.contains("colormap("), "Vic2 colormap missing: {}", v2.status_summary);
        assert!(v2.status_summary.contains("water("), "Vic2 water missing: {}", v2.status_summary);
    }
}


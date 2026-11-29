use ahash::{AHashMap, AHashSet};
use image::{imageops::FilterType, RgbImage};
use npyz::WriterBuilder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use crate::color::{get_color_name, get_vassal_shade, hex_to_rgb, rgb_to_hex, rgb_to_u32};
use crate::map_data::{
    Country, FlagTransform, LazyProvPixelIndices, MapData, MapLayer, NukeCrater, Province, Region,
};
use crate::map_styles::MapStyleEngine;
use crate::render::{
    refresh_all_occupation_stripes, render_bbox_slice, BorderCaches, BuiltinTextures, RenderOptions,
};

#[derive(Clone)]
pub struct HistorySnapshot {
    pub label: String,
    pub ownership: AHashMap<String, String>,
    pub border_entity: AHashMap<String, String>,
    pub occupations: AHashMap<String, String>,
    pub original_ownership: AHashMap<String, String>,
    pub arr_political: Vec<u8>,
    pub arr_political_base: Vec<u8>,
    pub countries: AHashMap<String, Country>,
    pub active_country_id: Option<String>,
    pub country_flags: AHashMap<String, RgbImage>,
    pub baked_arr_provincial: Vec<u8>,
    pub baked_arr_regional: Vec<u8>,
    pub arr_owner_idx: Vec<i32>,
    pub flag_transforms: AHashMap<String, AHashMap<String, FlagTransform>>,
}

pub fn max_history_depth(w: usize, h: usize) -> usize {
    let px = w * h;
    if px > 25_000_000 {
        6
    } else if px > 10_000_000 {
        12
    } else {
        25
    }
}

#[derive(Serialize, Deserialize)]
pub struct ProjectCountryJson {
    pub id: String,
    pub name: String,
    pub color_hex: String,
    #[serde(default)]
    pub vassal_of: Option<String>,
    #[serde(default)]
    pub vassal_mode: Option<String>,
    #[serde(default)]
    pub orig_vassal_color_hex: Option<String>,
    #[serde(default)]
    pub vassal_shade_idx: Option<u32>,
    #[serde(default)]
    pub is_tribe: bool,
    #[serde(default)]
    pub tribe_border_hex: Option<String>,
    #[serde(default)]
    pub orig_tribe_color_hex: Option<String>,
    #[serde(default)]
    pub flag_file: Option<String>,
    #[serde(default)]
    pub transforms: Option<BTreeMap<String, FlagTransform>>,
    #[serde(default)]
    pub transform: Option<FlagTransform>,
}

#[derive(Serialize, Deserialize)]
pub struct ProjectLayerJson {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub file: String,
}

fn default_true() -> bool {
    true
}
fn default_political() -> String {
    "political".to_string()
}
fn default_border_col() -> String {
    "#000000".to_string()
}
fn default_none() -> String {
    "none".to_string()
}
fn default_waste_hex() -> String {
    "#C8C8C8".to_string()
}
fn default_vic3_bw() -> i32 {
    2
}
fn default_rad_r() -> i32 {
    120
}
fn default_waste_r() -> i32 {
    80
}

#[derive(Serialize, Deserialize)]
pub struct ProjectJson {
    pub version: String,
    pub name: String,
    #[serde(default = "default_political")]
    pub map_mode: String,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub active_country_id: Option<String>,
    #[serde(default = "default_border_col")]
    pub border_color: String,
    #[serde(default)]
    pub show_paper_texture: bool,
    #[serde(default)]
    pub show_water_texture: bool,
    #[serde(default)]
    pub show_vic2_style: bool,
    #[serde(default)]
    pub show_shadows: bool,
    #[serde(default)]
    pub shadow_sync_border_color: bool,
    #[serde(default)]
    pub shadow_no_coast: bool,
    #[serde(default = "default_none")]
    pub game_style_mode: String,
    #[serde(default = "default_true")]
    pub game_style_hoi4_glow: bool,
    #[serde(default)]
    pub game_style_hoi4_sync_border: bool,
    #[serde(default)]
    pub game_style_no_coast: bool,
    #[serde(default = "default_true")]
    pub game_style_show_water: bool,
    #[serde(default)]
    pub game_style_water_tint: bool,
    #[serde(default = "default_true")]
    pub game_style_vic2_paper: bool,
    #[serde(default)]
    pub game_style_flip_y: bool,
    #[serde(default = "default_true")]
    pub game_style_use_mod: bool,
    #[serde(default)]
    pub show_borders: bool,
    #[serde(default)]
    pub show_region_borders: bool,
    #[serde(default)]
    pub show_province_borders: bool,
    #[serde(default)]
    pub show_internal_borders: bool,
    #[serde(default)]
    pub show_flags: bool,
    #[serde(default)]
    pub sea_color_hex: Option<String>,
    #[serde(default = "default_waste_hex")]
    pub vic3_wasteland_hex: String,
    #[serde(default = "default_vic3_bw")]
    pub vic3_border_width: i32,
    #[serde(default)]
    pub countries: BTreeMap<String, ProjectCountryJson>,
    #[serde(default)]
    pub ownership: BTreeMap<String, String>,
    #[serde(default)]
    pub occupations: BTreeMap<String, String>,
    #[serde(default)]
    pub original_ownership: BTreeMap<String, String>,
    #[serde(default)]
    pub border_entity: BTreeMap<String, String>,
    #[serde(default)]
    pub custom_div_counter: usize,
    #[serde(default)]
    pub sea_provinces: Vec<String>,
    #[serde(default)]
    pub cid_to_int: BTreeMap<String, i32>,
    #[serde(default)]
    pub nuke_craters: Vec<NukeCrater>,
    #[serde(default = "default_true")]
    pub nuke_anim_radiation: bool,
    #[serde(default = "default_rad_r")]
    pub nuke_radiation_radius: i32,
    #[serde(default = "default_waste_r")]
    pub nuke_wasteland_radius: i32,
    #[serde(default)]
    pub nuke_wasteland_whole_region: bool,
    #[serde(default)]
    pub nuke_wasteland_max_provinces: i32,
    #[serde(default)]
    pub nuke_use_waypoints: bool,
    #[serde(default)]
    pub province_layers: Vec<ProjectLayerJson>,
    #[serde(default)]
    pub region_layers: Vec<ProjectLayerJson>,
}

pub struct SaveEntryInfo {
    pub name: String,
    pub path: PathBuf,
    pub timestamp: String,
    pub preview_path: Option<PathBuf>,
}

pub fn list_saves(saves_root: &Path) -> Vec<SaveEntryInfo> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(saves_root) else { return out; };
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let jfile = p.join("project.json");
        if !jfile.is_file() {
            continue;
        }
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
        let mut ts = String::new();
        if let Ok(text) = std::fs::read_to_string(&jfile) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                ts = val.get("timestamp").and_then(|v| v.as_str()).unwrap_or("").to_string();
            }
        }
        let prev = p.join("preview.png");
        out.push(SaveEntryInfo {
            name,
            path: p,
            timestamp: ts,
            preview_path: if prev.is_file() { Some(prev) } else { None },
        });
    }
    out.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| a.name.cmp(&b.name)));
    out
}

pub fn prepare_layer_from_file(
    path: &Path,
    layer_type: &str,
    w: usize,
    h: usize,
    base_arr_prov: &[u8],
    base_arr_reg: &[u8],
    sea_color_rgb: Option<[u8; 3]>,
    custom_id: Option<String>,
    custom_name: Option<String>,
    enabled: bool,
    counter: &mut usize,
) -> Result<MapLayer, String> {
    let img = image::open(path)
        .map_err(|e| format!("Ошибка открытия слоя {:?}: {}", path, e))?
        .into_rgba8();
    let resized_rgba = if img.dimensions() != (w as u32, h as u32) {
        image::imageops::resize(&img, w as u32, h as u32, FilterType::Nearest)
    } else {
        img
    };
    let n_px = w * h;
    let has_alpha = resized_rgba.pixels().any(|p| p[3] < 250);
    let mut raw_arr = Vec::with_capacity(n_px * 3);
    for p in resized_rgba.pixels() {
        raw_arr.extend_from_slice(&[p[0], p[1], p[2]]);
    }
    let resized = image::RgbImage::from_raw(w as u32, h as u32, raw_arr.clone())
        .unwrap_or_else(|| image::RgbImage::new(w as u32, h as u32));
    let _ = (base_arr_prov, base_arr_reg, sea_color_rgb);

    let c0 = [raw_arr[0], raw_arr[1], raw_arr[2]];
    let tr = (w - 1) * 3;
    let bl = ((h - 1) * w) * 3;
    let br = (h * w - 1) * 3;
    let other_corners = [
        [raw_arr[tr], raw_arr[tr + 1], raw_arr[tr + 2]],
        [raw_arr[bl], raw_arr[bl + 1], raw_arr[bl + 2]],
        [raw_arr[br], raw_arr[br + 1], raw_arr[br + 2]],
    ];

    let layer_mask = if has_alpha {
        resized_rgba.pixels().map(|p| p[3] >= 128).collect()
    } else {
        let mut bg_cnt = 0usize;
        let mut same_as_bg = vec![false; n_px];
        for i in 0..n_px {
            let o = i * 3;
            if raw_arr[o] == c0[0] && raw_arr[o + 1] == c0[1] && raw_arr[o + 2] == c0[2] {
                same_as_bg[i] = true;
                bg_cnt += 1;
            }
        }
        let bg_frac = bg_cnt as f64 / n_px.max(1) as f64;
        // Only treat corner color as transparent cutout for sparse patches (>88% solid background);
        // full maps (which have white/black/blue oceans) stay opaque so the underlying map never bleeds through.
        if bg_frac > 0.88 && other_corners.contains(&c0) {
            same_as_bg.into_iter().map(|b| !b).collect()
        } else {
            vec![true; n_px]
        }
    };

    let thumb_img = image::imageops::resize(&resized, 36, 24, FilterType::Nearest);
    let mut thumb_rgba = Vec::with_capacity(36 * 24 * 4);
    for px in thumb_img.pixels() {
        thumb_rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }

    *counter += 1;
    let prefix = if layer_type == "provinces" { "prov_layer" } else { "reg_layer" };
    let lid = custom_id.unwrap_or_else(|| format!("{}_{}", prefix, *counter));
    let lname = custom_name.unwrap_or_else(|| {
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("layer.png")
            .to_string()
    });

    Ok(MapLayer {
        id: lid,
        name: lname,
        file_path: path.to_string_lossy().to_string(),
        raw_arr,
        layer_mask,
        enabled,
        thumb_rgba,
        thumb_w: 36,
        thumb_h: 24,
    })
}

pub fn rebuild_province_layer_data(
    map_data: &mut MapData,
    province_layers: &[MapLayer],
    region_layers: &[MapLayer],
    sea_pids: &mut AHashSet<String>,
    sea_color_rgb: Option<[u8; 3]>,
) {
    let w = map_data.width;
    let h = map_data.height;
    let n_px = w * h;
    if n_px == 0 || map_data.base_arr_provincial.len() != n_px * 3 {
        return;
    }

    if map_data.arr_owner_idx.len() != n_px {
        map_data.sync_owner_idx_from_ownership();
    }
    if map_data.arr_owner_idx.len() != n_px {
        map_data.arr_owner_idx = vec![0i32; n_px];
    }

    let old_prov_map_2d = map_data.prov_map_2d.clone();
    let old_num_to_pid = map_data.num_to_pid.clone();
    let old_ownership = map_data.ownership.clone();
    let old_border_entity = map_data.border_entity.clone();
    let old_original_ownership = map_data.original_ownership.clone();
    let old_occupations = map_data.occupations.clone();
    let old_sea_pids = sea_pids.clone();

    let mut composite_p = map_data.base_arr_provincial.clone();
    let mut prov_layer_covered = vec![false; n_px];
    for l in province_layers {
        if l.enabled && l.raw_arr.len() == n_px * 3 && l.layer_mask.len() == n_px {
            for i in 0..n_px {
                if l.layer_mask[i] {
                    let o = i * 3;
                    composite_p[o] = l.raw_arr[o];
                    composite_p[o + 1] = l.raw_arr[o + 1];
                    composite_p[o + 2] = l.raw_arr[o + 2];
                    prov_layer_covered[i] = true;
                }
            }
        }
    }
    map_data.arr_provincial = composite_p.clone();
    map_data.baked_arr_provincial = composite_p;

    let mut composite_r = if map_data.base_arr_regional.len() == n_px * 3 {
        map_data.base_arr_regional.clone()
    } else {
        vec![0u8; n_px * 3]
    };
    for l in region_layers {
        if l.enabled && l.raw_arr.len() == n_px * 3 && l.layer_mask.len() == n_px {
            for i in 0..n_px {
                if l.layer_mask[i] {
                    let o = i * 3;
                    composite_r[o] = l.raw_arr[o];
                    composite_r[o + 1] = l.raw_arr[o + 1];
                    composite_r[o + 2] = l.raw_arr[o + 2];
                }
            }
        }
    }
    map_data.arr_regional = composite_r.clone();
    map_data.baked_arr_regional = composite_r;

    // RLE split across (composite_p, composite_r, arr_owner_idx)
    let mut run_starts: Vec<u32> = Vec::with_capacity(n_px / 8);
    let mut run_lengths: Vec<u32> = Vec::with_capacity(n_px / 8);
    let mut key_to_uid: AHashMap<u64, usize> = AHashMap::new();
    let mut u_first_px: Vec<usize> = Vec::new();
    let mut u_counts: Vec<usize> = Vec::new();
    let mut run_inv: Vec<usize> = Vec::with_capacity(n_px / 8);

    let flat_p = &map_data.arr_provincial;
    let flat_r = &map_data.arr_regional;
    let flat_o = &map_data.arr_owner_idx;

    let mut i = 0usize;
    while i < n_px {
        let b = i * 3;
        let p0 = flat_p[b];
        let p1 = flat_p[b + 1];
        let p2 = flat_p[b + 2];
        let r0 = flat_r[b];
        let r1 = flat_r[b + 1];
        let r2 = flat_r[b + 2];
        let ov = flat_o[i];

        let start = i;
        i += 1;
        while i < n_px {
            let bi = i * 3;
            if flat_p[bi] != p0
                || flat_p[bi + 1] != p1
                || flat_p[bi + 2] != p2
                || flat_r[bi] != r0
                || flat_r[bi + 1] != r1
                || flat_r[bi + 2] != r2
                || flat_o[i] != ov
            {
                break;
            }
            i += 1;
        }
        let len = (i - start) as u32;
        run_starts.push(start as u32);
        run_lengths.push(len);

        let p64 = ((p0 as u64) << 16) | ((p1 as u64) << 8) | (p2 as u64);
        let r64 = ((r0 as u64) << 16) | ((r1 as u64) << 8) | (r2 as u64);
        let key = (p64 << 40) | (r64 << 16) | ((ov as u64) & 0xFFFF);

        let uid = match key_to_uid.get(&key) {
            Some(&u) => u,
            None => {
                let u = u_first_px.len();
                key_to_uid.insert(key, u);
                u_first_px.push(start);
                u_counts.push(0);
                u
            }
        };
        u_counts[uid] += len as usize;
        run_inv.push(uid);
    }

    map_data.num_provinces = u_first_px.len();
    map_data.prov_map_2d = vec![0i32; n_px];
    for (r_idx, &inv) in run_inv.iter().enumerate() {
        let s = run_starts[r_idx] as usize;
        let l = run_lengths[r_idx] as usize;
        map_data.prov_map_2d[s..(s + l)].fill(inv as i32);
    }

    map_data.compute_all_edges_and_adjacency();
    map_data.prov_pixel_indices = LazyProvPixelIndices::from_runs(
        map_data.num_provinces,
        &run_starts,
        &run_lengths,
        &run_inv,
    );
    map_data.prov_bboxes = vec![None; map_data.num_provinces];
    let centers = map_data.prov_pixel_indices.get_centers(w as u32);

    // Deterministic naming of split provinces
    let mut base_groups: AHashMap<String, Vec<(usize, usize, usize)>> = AHashMap::new();
    let has_base = map_data.base_prov_map_2d.len() == n_px && !map_data.base_num_to_pid.is_empty();
    for num_idx in 0..map_data.num_provinces {
        let f_idx = u_first_px[num_idx];
        let b_pid = if has_base {
            let b_num = map_data.base_prov_map_2d[f_idx] as usize;
            map_data
                .base_num_to_pid
                .get(b_num)
                .cloned()
                .unwrap_or_else(|| format!("P{}", num_idx + 1))
        } else {
            format!("P{}", num_idx + 1)
        };
        base_groups
            .entry(b_pid)
            .or_default()
            .push((u_counts[num_idx], f_idx, num_idx));
    }

    let mut assigned_pids = vec![String::new(); map_data.num_provinces];
    let mut assigned_parents = vec![String::new(); map_data.num_provinces];
    for (b_pid, mut items) in base_groups {
        if items.len() == 1 {
            let n_idx = items[0].2;
            assigned_pids[n_idx] = b_pid.clone();
            assigned_parents[n_idx] = b_pid;
        } else {
            items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            for (sub_i, (_, _, n_idx)) in items.into_iter().enumerate() {
                let pid_name = if sub_i == 0 {
                    b_pid.clone()
                } else {
                    format!("{}_s{}", b_pid, sub_i)
                };
                assigned_pids[n_idx] = pid_name;
                assigned_parents[n_idx] = b_pid.clone();
            }
        }
    }

    map_data.provinces.clear();
    map_data.regions.clear();
    map_data.region_provinces.clear();
    map_data.num_to_pid.clear();
    map_data.pid_to_num.clear();
    map_data.province_parent.clear();
    map_data.rgb_to_pids.clear();
    map_data.ownership.clear();
    map_data.border_entity.clear();
    map_data.original_ownership.clear();
    map_data.occupations.clear();
    let mut new_sea_pids = AHashSet::new();

    let has_old_pm = old_prov_map_2d.len() == n_px;
    for num_idx in 0..map_data.num_provinces {
        let pid = assigned_pids[num_idx].clone();
        let parent_pid = assigned_parents[num_idx].clone();
        map_data.num_to_pid.push(pid.clone());
        map_data.pid_to_num.insert(pid.clone(), num_idx);
        map_data.province_parent.insert(pid.clone(), parent_pid.clone());

        let (cx, cy) = centers[num_idx];
        let f_px = u_first_px[num_idx];
        let p_rgb = [
            map_data.arr_provincial[f_px * 3],
            map_data.arr_provincial[f_px * 3 + 1],
            map_data.arr_provincial[f_px * 3 + 2],
        ];
        let r_rgb = [
            map_data.arr_regional[f_px * 3],
            map_data.arr_regional[f_px * 3 + 1],
            map_data.arr_regional[f_px * 3 + 2],
        ];
        let r_hex = rgb_to_hex(r_rgb);
        map_data.regions.entry(r_hex.clone()).or_insert_with(|| Region {
            color_hex: r_hex.clone(),
            name: get_color_name(&r_hex),
        });
        map_data.region_provinces.entry(r_hex.clone()).or_default().push(pid.clone());
        map_data.provinces.insert(
            pid.clone(),
            Province {
                id: pid.clone(),
                num_id: num_idx,
                color_rgb: p_rgb,
                region_color: r_hex,
                center: (cx, cy),
            },
        );
        map_data.rgb_to_pids.entry(p_rgb).or_default().push(pid.clone());

        let o_int = map_data.arr_owner_idx[f_px];
        let mut cid = map_data.int_to_cid.get(&o_int).cloned().filter(|s| !s.is_empty());
        let bent_from_int = map_data.int_to_bent.get(&o_int).cloned().filter(|s| !s.is_empty());

        let old_pid = if has_old_pm {
            let old_num = old_prov_map_2d[f_px] as usize;
            old_num_to_pid.get(old_num).cloned()
        } else {
            None
        };

        let covered_by_layer = prov_layer_covered.get(f_px).copied().unwrap_or(false);
        let is_sea = if covered_by_layer {
            sea_color_rgb.map(|srgb| p_rgb == srgb).unwrap_or(false)
        } else {
            let from_old = old_pid.as_ref().map(|p| old_sea_pids.contains(p)).unwrap_or(false)
                || old_sea_pids.contains(&parent_pid)
                || old_sea_pids.contains(&pid);
            if from_old {
                true
            } else if let Some(srgb) = sea_color_rgb {
                if map_data.arr_countries_initial.len() == n_px * 3 && (cx as usize) < w && (cy as usize) < h {
                    let co = (cy as usize * w + cx as usize) * 3;
                    let init_rgb = [
                        map_data.arr_countries_initial[co],
                        map_data.arr_countries_initial[co + 1],
                        map_data.arr_countries_initial[co + 2],
                    ];
                    init_rgb == srgb
                } else {
                    false
                }
            } else {
                false
            }
        };
        if is_sea {
            new_sea_pids.insert(pid.clone());
        }

        if cid.as_ref().map(|c| !map_data.countries.contains_key(c)).unwrap_or(true) {
            if let Some(ref op) = old_pid {
                if let Some(oc) = old_ownership.get(op) {
                    if map_data.countries.contains_key(oc) {
                        cid = Some(oc.clone());
                    }
                }
            }
        }

        if let Some(c) = cid {
            if map_data.countries.contains_key(&c) {
                map_data.ownership.insert(pid.clone(), c.clone());
                if let Some(bf) = bent_from_int.filter(|b| b != &c) {
                    map_data.border_entity.insert(pid.clone(), bf.clone());
                    let orig = old_pid
                        .as_ref()
                        .and_then(|op| old_original_ownership.get(op))
                        .cloned()
                        .unwrap_or(bf);
                    map_data.original_ownership.insert(pid.clone(), orig);
                    if let Some(ref op) = old_pid {
                        if let Some(occ) = old_occupations.get(op) {
                            if map_data.countries.contains_key(occ) {
                                map_data.occupations.insert(pid.clone(), occ.clone());
                            }
                        }
                    }
                } else if old_pid.as_ref().and_then(|op| old_ownership.get(op)) == Some(&c) {
                    let op = old_pid.as_ref().unwrap();
                    map_data.border_entity.insert(pid.clone(), old_border_entity.get(op).cloned().unwrap_or_else(|| c.clone()));
                    map_data.original_ownership.insert(pid.clone(), old_original_ownership.get(op).cloned().unwrap_or_else(|| c.clone()));
                    if let Some(occ) = old_occupations.get(op) {
                        if map_data.countries.contains_key(occ) {
                            map_data.occupations.insert(pid.clone(), occ.clone());
                        }
                    }
                } else {
                    map_data.border_entity.insert(pid.clone(), c.clone());
                    map_data.original_ownership.insert(pid.clone(), c);
                }
            }
        }
    }

    *sea_pids = new_sea_pids;
    map_data.build_adjacency_from_edges();

    if map_data.base_prov_map_2d.is_empty() {
        map_data.base_prov_map_2d = map_data.prov_map_2d.clone();
        map_data.base_num_to_pid = map_data.num_to_pid.clone();
    }
    map_data.cached_reg_lut = None;
    map_data.cached_prgb_lut = None;
}

pub fn save_project(
    saves_root: &Path,
    save_name: &str,
    map_data: &mut MapData,
    opts: &RenderOptions,
    style_engine: &mut MapStyleEngine,
    builtin_tex: &mut BuiltinTextures,
    caches: &mut BorderCaches,
    sea_pids: &AHashSet<String>,
    active_country_id: Option<&str>,
    custom_div_counter: usize,
    province_layers: &[MapLayer],
    region_layers: &[MapLayer],
    nuke_craters: &[NukeCrater],
    nuke_anim_radiation: bool,
    nuke_radiation_radius: i32,
    nuke_wasteland_radius: i32,
    nuke_wasteland_whole_region: bool,
    nuke_wasteland_max_provinces: i32,
    nuke_use_waypoints: bool,
) -> Result<(), String> {
    let target_dir = saves_root.join(save_name);
    let flags_dir = target_dir.join("flags");
    let layers_dir = target_dir.join("layers");
    std::fs::create_dir_all(&flags_dir).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&layers_dir).map_err(|e| e.to_string())?;

    // Remove stale layer PNGs
    if let Ok(rd) = std::fs::read_dir(&layers_dir) {
        for e in rd.flatten() {
            if e.path().extension().and_then(|s| s.to_str()) == Some("png") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    let mut saved_flags: AHashMap<String, String> = AHashMap::new();
    for (cid, flag_img) in &map_data.country_flags {
        let fname = format!("{}.png", cid);
        let dest = flags_dir.join(&fname);
        if flag_img.save(&dest).is_ok() {
            saved_flags.insert(cid.clone(), format!("flags/{}", fname));
        }
    }

    let w = map_data.width as u32;
    let h = map_data.height as u32;
    if w > 0 && h > 0 {
        if map_data.base_arr_provincial.len() == (w * h * 3) as usize {
            if let Some(img) = RgbImage::from_raw(w, h, map_data.base_arr_provincial.clone()) {
                let _ = img.save(target_dir.join("base_provinces.png"));
            }
        }
        if map_data.base_arr_regional.len() == (w * h * 3) as usize {
            if let Some(img) = RgbImage::from_raw(w, h, map_data.base_arr_regional.clone()) {
                let _ = img.save(target_dir.join("base_regions.png"));
            }
        }
        if map_data.baked_arr_provincial.len() == (w * h * 3) as usize {
            if let Some(img) = RgbImage::from_raw(w, h, map_data.baked_arr_provincial.clone()) {
                let _ = img.save(target_dir.join("baked_provinces.png"));
            }
        }
        if map_data.baked_arr_regional.len() == (w * h * 3) as usize {
            if let Some(img) = RgbImage::from_raw(w, h, map_data.baked_arr_regional.clone()) {
                let _ = img.save(target_dir.join("baked_regions.png"));
            }
        }
        if map_data.arr_owner_idx.len() == (w * h) as usize {
            if let Ok(file) = File::create(target_dir.join("owner_idx.npy")) {
                if let Ok(mut writer) = npyz::WriteOptions::<i32>::new()
                    .default_dtype()
                    .shape(&[h as u64, w as u64])
                    .writer(BufWriter::new(file))
                    .begin_nd()
                {
                    let _ = writer.extend(map_data.arr_owner_idx.iter().copied());
                    let _ = writer.finish();
                }
            }
        }
    }

    let mut saved_prov_layers = Vec::new();
    for (i, l) in province_layers.iter().enumerate() {
        let fname = format!("prov_layer_{}.png", i + 1);
        if let Some(img) = RgbImage::from_raw(w, h, l.raw_arr.clone()) {
            if img.save(layers_dir.join(&fname)).is_ok() {
                saved_prov_layers.push(ProjectLayerJson {
                    id: l.id.clone(),
                    name: l.name.clone(),
                    enabled: l.enabled,
                    file: format!("layers/{}", fname),
                });
            }
        }
    }

    let mut saved_reg_layers = Vec::new();
    for (i, l) in region_layers.iter().enumerate() {
        let fname = format!("reg_layer_{}.png", i + 1);
        if let Some(img) = RgbImage::from_raw(w, h, l.raw_arr.clone()) {
            if img.save(layers_dir.join(&fname)).is_ok() {
                saved_reg_layers.push(ProjectLayerJson {
                    id: l.id.clone(),
                    name: l.name.clone(),
                    enabled: l.enabled,
                    file: format!("layers/{}", fname),
                });
            }
        }
    }

    let mut countries_json = BTreeMap::new();
    for (cid, c) in &map_data.countries {
        let tmap: Option<BTreeMap<String, FlagTransform>> = map_data
            .flag_transforms
            .get(cid)
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
        let single_t = tmap.as_ref().and_then(|m| m.get("global").cloned());
        countries_json.insert(
            cid.clone(),
            ProjectCountryJson {
                id: cid.clone(),
                name: c.name.clone(),
                color_hex: c.color_hex.clone(),
                vassal_of: c.vassal_of.clone(),
                vassal_mode: c.vassal_mode.clone(),
                orig_vassal_color_hex: c.orig_vassal_color_hex.clone(),
                vassal_shade_idx: c.vassal_shade_idx,
                is_tribe: c.is_tribe,
                tribe_border_hex: c.tribe_border_hex.clone(),
                orig_tribe_color_hex: c.orig_tribe_color_hex.clone(),
                flag_file: saved_flags.get(cid).cloned(),
                transforms: tmap,
                transform: single_t,
            },
        );
    }

    let proj = ProjectJson {
        version: "2.0".to_string(),
        name: save_name.to_string(),
        map_mode: opts.map_mode.clone(),
        timestamp: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        active_country_id: active_country_id.map(String::from),
        border_color: rgb_to_hex(opts.border_color_rgb),
        show_paper_texture: opts.show_paper_texture,
        show_water_texture: opts.show_water_texture,
        show_vic2_style: opts.show_paper_texture || opts.show_water_texture,
        show_shadows: opts.show_shadows,
        shadow_sync_border_color: opts.shadow_sync_border_color,
        shadow_no_coast: opts.shadow_no_coast,
        game_style_mode: style_engine.style_mode.clone(),
        game_style_hoi4_glow: style_engine.hoi4_border_glow,
        game_style_hoi4_sync_border: style_engine.hoi4_glow_sync_border,
        game_style_no_coast: style_engine.border_fx_no_coast,
        game_style_show_water: style_engine.show_water,
        game_style_water_tint: style_engine.water_tint,
        game_style_vic2_paper: style_engine.vic2_paper,
        game_style_flip_y: style_engine.flip_y,
        game_style_use_mod: style_engine.use_mod_overlay,
        show_borders: opts.show_borders,
        show_region_borders: opts.show_region_borders,
        show_province_borders: opts.show_province_borders,
        show_internal_borders: opts.show_internal_borders,
        show_flags: opts.show_flags,
        sea_color_hex: opts.sea_color_rgb.map(rgb_to_hex),
        vic3_wasteland_hex: "#C8C8C8".to_string(),
        vic3_border_width: opts.vic3_border_width,
        countries: countries_json,
        ownership: map_data.ownership.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        occupations: map_data.occupations.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        original_ownership: map_data.original_ownership.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        border_entity: map_data.border_entity.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        custom_div_counter,
        sea_provinces: sea_pids.iter().cloned().collect(),
        cid_to_int: map_data.cid_to_int.iter().map(|(k, &v)| (k.clone(), v)).collect(),
        nuke_craters: nuke_craters.to_vec(),
        nuke_anim_radiation,
        nuke_radiation_radius,
        nuke_wasteland_radius,
        nuke_wasteland_whole_region,
        nuke_wasteland_max_provinces,
        nuke_use_waypoints,
        province_layers: saved_prov_layers,
        region_layers: saved_reg_layers,
    };

    let json = serde_json::to_string_pretty(&proj).map_err(|e| e.to_string())?;
    std::fs::write(target_dir.join("project.json"), json).map_err(|e| e.to_string())?;

    // Preview thumbnail <= 320x180
    if w > 0 && h > 0 {
        let rgb = render_bbox_slice(map_data, None, opts, style_engine, builtin_tex, caches, None, true);
        if let Some(img) = RgbImage::from_raw(w, h, rgb) {
            let thumb = image::DynamicImage::ImageRgb8(img).thumbnail(320, 180);
            let _ = thumb.save(target_dir.join("preview.png"));
        }
    }

    Ok(())
}

pub struct LoadedProjectMeta {
    pub project: ProjectJson,
    pub province_layers: Vec<MapLayer>,
    pub region_layers: Vec<MapLayer>,
}

pub fn load_project(
    save_path: &Path,
    app_dir: &Path,
    current_prov_path: Option<&Path>,
    current_reg_path: Option<&Path>,
    map_data: &mut MapData,
    sea_pids: &mut AHashSet<String>,
    layer_counter: &mut usize,
) -> Result<LoadedProjectMeta, String> {
    let jfile = save_path.join("project.json");
    let text = std::fs::read_to_string(&jfile).map_err(|e| format!("Ошибка чтения {:?}: {}", jfile, e))?;
    let proj: ProjectJson = serde_json::from_str(&text).map_err(|e| format!("Ошибка JSON {:?}: {}", jfile, e))?;

    map_data.clear_for_load();
    map_data.base_prov_map_2d.clear();
    map_data.base_num_to_pid.clear();
    map_data.arr_countries_initial.clear();
    map_data.base_arr_provincial.clear();
    map_data.base_arr_regional.clear();
    map_data.baked_arr_provincial.clear();
    map_data.baked_arr_regional.clear();
    map_data.arr_owner_idx.clear();
    map_data.prov_map_2d.clear();
    map_data.arr_political.clear();
    map_data.arr_political_base.clear();
    sea_pids.clear();

    // Restore countries
    for (cid, cinfo) in &proj.countries {
        let mut c = Country::new(cid.clone(), cinfo.name.clone(), cinfo.color_hex.clone());
        c.vassal_of = cinfo.vassal_of.clone();
        c.vassal_mode = cinfo.vassal_mode.clone();
        c.orig_vassal_color_hex = cinfo.orig_vassal_color_hex.clone();
        c.vassal_shade_idx = cinfo.vassal_shade_idx;
        c.is_tribe = cinfo.is_tribe;
        c.tribe_border_hex = cinfo.tribe_border_hex.clone();
        c.orig_tribe_color_hex = cinfo.orig_tribe_color_hex.clone();
        map_data.countries.insert(cid.clone(), c);

        if let Some(ref tmap) = cinfo.transforms {
            let m: AHashMap<String, FlagTransform> = tmap.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            map_data.flag_transforms.insert(cid.clone(), m);
        } else if let Some(ref t) = cinfo.transform {
            let mut m = AHashMap::new();
            m.insert("global".to_string(), t.clone());
            map_data.flag_transforms.insert(cid.clone(), m);
        }

        if let Some(ref ff) = cinfo.flag_file {
            let flag_fp = save_path.join(ff);
            if flag_fp.is_file() {
                if let Ok(fimg) = image::open(&flag_fp) {
                    map_data.country_flags.insert(cid.clone(), fimg.into_rgb8());
                    map_data.country_flag_paths.insert(cid.clone(), flag_fp.to_string_lossy().to_string());
                }
            }
        }
    }

    // Validate/restore vassal_shade_idx
    let suzerains: Vec<String> = map_data
        .countries
        .iter()
        .filter(|(_, c)| c.vassal_of.is_some() && c.vassal_mode.as_deref().unwrap_or("shade") == "shade")
        .filter_map(|(_, c)| c.vassal_of.clone())
        .collect();
    for s_cid in suzerains {
        let Some(s_hex) = map_data.countries.get(&s_cid).map(|c| c.color_hex.clone()) else { continue; };
        let s_rgb = hex_to_rgb(&s_hex);
        let v_cids: Vec<String> = map_data
            .countries
            .iter()
            .filter(|(_, c)| c.vassal_of.as_deref() == Some(&s_cid) && c.vassal_mode.as_deref().unwrap_or("shade") == "shade")
            .map(|(k, _)| k.clone())
            .collect();
        let mut used_shades = AHashSet::new();
        for vc in &v_cids {
            let idx = map_data.countries[vc].vassal_shade_idx;
            if let Some(si) = idx {
                if !used_shades.contains(&si) {
                    used_shades.insert(si);
                } else {
                    map_data.countries.get_mut(vc).unwrap().vassal_shade_idx = None;
                }
            }
        }
        for vc in &v_cids {
            if map_data.countries[vc].vassal_shade_idx.is_none() {
                let v_hex = map_data.countries[vc].color_hex.to_uppercase();
                for test_idx in 0..100u32 {
                    if !used_shades.contains(&test_idx) && rgb_to_hex(get_vassal_shade(s_rgb, test_idx)) == v_hex {
                        map_data.countries.get_mut(vc).unwrap().vassal_shade_idx = Some(test_idx);
                        used_shades.insert(test_idx);
                        break;
                    }
                }
            }
        }
        for vc in &v_cids {
            if map_data.countries[vc].vassal_shade_idx.is_none() {
                let mut free_idx = 0u32;
                while used_shades.contains(&free_idx) {
                    free_idx += 1;
                }
                map_data.countries.get_mut(vc).unwrap().vassal_shade_idx = Some(free_idx);
                used_shades.insert(free_idx);
            }
        }
    }

    for (k, v) in &proj.ownership {
        map_data.ownership.insert(k.clone(), v.clone());
    }
    for (k, v) in &proj.occupations {
        map_data.occupations.insert(k.clone(), v.clone());
    }
    for (k, v) in &proj.border_entity {
        map_data.border_entity.insert(k.clone(), v.clone());
    }
    for (k, v) in &proj.original_ownership {
        map_data.original_ownership.insert(k.clone(), v.clone());
    }
    for sp in &proj.sea_provinces {
        sea_pids.insert(sp.clone());
    }

    for (cid_k, &iv) in &proj.cid_to_int {
        map_data.cid_to_int.insert(cid_k.clone(), iv);
        if let Some((c_part, b_part)) = cid_k.split_once('|') {
            map_data.int_to_cid.insert(iv, c_part.to_string());
            map_data.int_to_bent.insert(iv, b_part.to_string());
        } else {
            map_data.int_to_cid.insert(iv, cid_k.clone());
            map_data.int_to_bent.insert(iv, cid_k.clone());
        }
        if iv >= map_data.next_cid_int {
            map_data.next_cid_int = iv + 1;
        }
    }
    let all_cids: Vec<String> = map_data.countries.keys().cloned().collect();
    for cid_k in all_cids {
        map_data.get_or_create_cid_int(&cid_k, None);
    }

    let base_p_fp = save_path.join("base_provinces.png");
    let base_r_fp = save_path.join("base_regions.png");
    let baked_p_fp = save_path.join("baked_provinces.png");
    let baked_r_fp = save_path.join("baked_regions.png");
    let owner_npy_fp = save_path.join("owner_idx.npy");

    let orig_p_cand = current_prov_path
        .filter(|p| p.is_file())
        .map(PathBuf::from)
        .or_else(|| {
            let p = app_dir.join("provinces.png");
            p.is_file().then_some(p)
        });
    let orig_r_cand = current_reg_path
        .filter(|p| p.is_file())
        .map(PathBuf::from)
        .or_else(|| {
            let p = app_dir.join("regions.png");
            p.is_file().then_some(p)
        });

    let active_p_fp = orig_p_cand
        .clone()
        .or_else(|| base_p_fp.is_file().then(|| base_p_fp.clone()))
        .or_else(|| baked_p_fp.is_file().then(|| baked_p_fp.clone()));
    let active_r_fp = orig_r_cand
        .clone()
        .or_else(|| base_r_fp.is_file().then(|| base_r_fp.clone()))
        .or_else(|| baked_r_fp.is_file().then(|| baked_r_fp.clone()));

    let is_using_original_maps = orig_p_cand.is_some();

    let mut w = map_data.width;
    let mut h = map_data.height;
    if let Some(ref ap) = active_p_fp {
        let img = image::open(ap).map_err(|e| e.to_string())?.into_rgb8();
        w = img.width() as usize;
        h = img.height() as usize;
        map_data.width = w;
        map_data.height = h;
        let raw = img.into_raw();
        for c in raw.chunks_exact(3) {
            map_data.used_prov_ints.insert(rgb_to_u32([c[0], c[1], c[2]]));
        }
        map_data.base_arr_provincial = raw;
    }
    if let Some(ref ar) = active_r_fp {
        if let Ok(img) = image::open(ar) {
            let rgb = img.into_rgb8();
            if rgb.dimensions() == (w as u32, h as u32) {
                map_data.base_arr_regional = rgb.into_raw();
            }
        }
    }

    if is_using_original_maps {
        map_data.baked_arr_provincial = map_data.base_arr_provincial.clone();
        map_data.baked_arr_regional = map_data.base_arr_regional.clone();
    } else {
        if baked_p_fp.is_file() {
            if let Ok(img) = image::open(&baked_p_fp) {
                let rgb = img.into_rgb8();
                if rgb.dimensions() == (w as u32, h as u32) {
                    map_data.baked_arr_provincial = rgb.into_raw();
                }
            }
        }
        if baked_r_fp.is_file() {
            if let Ok(img) = image::open(&baked_r_fp) {
                let rgb = img.into_rgb8();
                if rgb.dimensions() == (w as u32, h as u32) {
                    map_data.baked_arr_regional = rgb.into_raw();
                }
            }
        }
    }

    let mut has_loaded_owner_idx = false;
    if owner_npy_fp.is_file() && w > 0 && h > 0 {
        if let Ok(file) = File::open(&owner_npy_fp) {
            if let Ok(npy) = npyz::NpyFile::new(BufReader::new(file)) {
                if npy.shape() == &[h as u64, w as u64] {
                    if let Ok(vec_i32) = npy.into_vec::<i32>() {
                        if vec_i32.len() == w * h {
                            map_data.arr_owner_idx = vec_i32;
                            has_loaded_owner_idx = true;
                        }
                    }
                }
            }
        }
    }

    if w > 0 && h > 0 {
        map_data.arr_political = vec![0u8; w * h * 3];
        map_data.arr_political_base = vec![0u8; w * h * 3];
        map_data.ensure_stripe_grid();
    }

    let sea_rgb = proj.sea_color_hex.as_deref().map(hex_to_rgb);

    let mut prov_layers = Vec::new();
    for l_info in &proj.province_layers {
        let lfp = save_path.join(&l_info.file);
        if lfp.is_file() {
            if let Ok(ld) = prepare_layer_from_file(
                &lfp,
                "provinces",
                w,
                h,
                &map_data.base_arr_provincial,
                &map_data.base_arr_regional,
                sea_rgb,
                Some(l_info.id.clone()),
                Some(l_info.name.clone()),
                l_info.enabled,
                layer_counter,
            ) {
                prov_layers.push(ld);
            }
        }
    }

    let mut reg_layers = Vec::new();
    for l_info in &proj.region_layers {
        let lfp = save_path.join(&l_info.file);
        if lfp.is_file() {
            if let Ok(ld) = prepare_layer_from_file(
                &lfp,
                "regions",
                w,
                h,
                &map_data.base_arr_provincial,
                &map_data.base_arr_regional,
                sea_rgb,
                Some(l_info.id.clone()),
                Some(l_info.name.clone()),
                l_info.enabled,
                layer_counter,
            ) {
                reg_layers.push(ld);
            }
        }
    }

    if !map_data.base_arr_provincial.is_empty() {
        rebuild_province_layer_data(map_data, &prov_layers, &reg_layers, sea_pids, sea_rgb);

        let all_pids: Vec<String> = map_data.provinces.keys().cloned().collect();
        for p_k in &all_pids {
            let parent = map_data.province_parent.get(p_k).cloned();
            if !has_loaded_owner_idx || !map_data.ownership.contains_key(p_k) {
                let c_v = proj.ownership.get(p_k).or_else(|| parent.as_ref().and_then(|pr| proj.ownership.get(pr)));
                if let Some(cv) = c_v {
                    if map_data.countries.contains_key(cv) {
                        map_data.ownership.insert(p_k.clone(), cv.clone());
                    }
                }
            }
            if !map_data.occupations.contains_key(p_k) {
                let occ_v = proj.occupations.get(p_k).or_else(|| parent.as_ref().and_then(|pr| proj.occupations.get(pr)));
                if let Some(ov) = occ_v {
                    if map_data.countries.contains_key(ov) {
                        map_data.occupations.insert(p_k.clone(), ov.clone());
                    }
                }
            }
            if !has_loaded_owner_idx || !map_data.border_entity.contains_key(p_k) {
                let bent_v = proj.border_entity.get(p_k).or_else(|| parent.as_ref().and_then(|pr| proj.border_entity.get(pr)));
                if let Some(bv) = bent_v {
                    map_data.border_entity.insert(p_k.clone(), bv.clone());
                }
            }
            if !has_loaded_owner_idx || !map_data.original_ownership.contains_key(p_k) {
                let orig_v = proj.original_ownership.get(p_k).or_else(|| parent.as_ref().and_then(|pr| proj.original_ownership.get(pr)));
                if let Some(ov) = orig_v {
                    map_data.original_ownership.insert(p_k.clone(), ov.clone());
                }
            }
        }
        map_data.sync_owner_idx_from_ownership();
    }

    // Repaint arr_political_base & arr_political from ownership + countries
    if w > 0 && h > 0 && map_data.arr_political_base.len() == w * h * 3 {
        let mut color_lut = vec![[0u8, 0u8, 0u8]; map_data.num_provinces];
        for (i, pid) in map_data.num_to_pid.iter().enumerate() {
            if let Some(cid) = map_data.ownership.get(pid) {
                if let Some(c) = map_data.countries.get(cid) {
                    color_lut[i] = hex_to_rgb(&c.color_hex);
                }
            }
        }
        for i in 0..(w * h) {
            let p_idx = map_data.prov_map_2d[i] as usize;
            if p_idx < color_lut.len() {
                let c = color_lut[p_idx];
                map_data.arr_political_base[i * 3] = c[0];
                map_data.arr_political_base[i * 3 + 1] = c[1];
                map_data.arr_political_base[i * 3 + 2] = c[2];
            }
        }
        refresh_all_occupation_stripes(map_data);
    }

    if has_loaded_owner_idx {
        if let Some(ref sh) = proj.sea_color_hex {
            let sh_u = sh.to_uppercase();
            let detected: AHashSet<String> = map_data
                .ownership
                .iter()
                .filter(|(_, cid)| {
                    map_data
                        .countries
                        .get(*cid)
                        .map(|c| c.color_hex.to_uppercase() == sh_u)
                        .unwrap_or(false)
                })
                .map(|(p, _)| p.clone())
                .collect();
            if !detected.is_empty() {
                *sea_pids = detected;
            }
        }
    }

    Ok(LoadedProjectMeta {
        project: proj,
        province_layers: prov_layers,
        region_layers: reg_layers,
    })
}

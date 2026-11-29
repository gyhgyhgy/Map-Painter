use ahash::{AHashMap, AHashSet};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::Path;

use crate::color::{get_color_name, rgb_to_hex, rgb_to_u32};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlagTransform {
    #[serde(default)]
    pub ox: i32,
    #[serde(default)]
    pub oy: i32,
    #[serde(default = "default_scale")]
    pub scale: f32,
}

fn default_scale() -> f32 {
    1.0
}

impl Default for FlagTransform {
    fn default() -> Self {
        Self { ox: 0, oy: 0, scale: 1.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Country {
    pub id: String,
    pub name: String,
    pub color_hex: String,
    pub vassal_of: Option<String>,
    pub vassal_mode: Option<String>,
    pub orig_vassal_color_hex: Option<String>,
    pub orig_vassal_flag: Option<RgbImage>,
    pub vassal_shade_idx: Option<u32>,
    pub is_tribe: bool,
    pub tribe_border_hex: Option<String>,
    pub orig_tribe_color_hex: Option<String>,
}

impl Country {
    pub fn new(id: String, name: String, color_hex: String) -> Self {
        Self {
            id,
            name,
            color_hex,
            vassal_of: None,
            vassal_mode: None,
            orig_vassal_color_hex: None,
            orig_vassal_flag: None,
            vassal_shade_idx: None,
            is_tribe: false,
            tribe_border_hex: None,
            orig_tribe_color_hex: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Region {
    pub color_hex: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Province {
    pub id: String,
    pub num_id: usize,
    pub color_rgb: [u8; 3],
    pub region_color: String,
    pub center: (u32, u32),
}

#[derive(Clone)]
pub struct MapLayer {
    pub id: String,
    pub name: String,
    pub file_path: String,
    pub raw_arr: Vec<u8>,      // W * H * 3
    pub layer_mask: Vec<bool>, // W * H
    pub enabled: bool,
    pub thumb_rgba: Vec<u8>,   // thumb_w * thumb_h * 4
    pub thumb_w: usize,
    pub thumb_h: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NukeCrater {
    pub x: i32,
    pub y: i32,
    pub r: i32,
    #[serde(default = "default_rad_r")]
    pub rad_r: i32,
    #[serde(default = "default_true")]
    pub show_icon: bool,
    #[serde(default = "default_true")]
    pub show_radius: bool,
}

fn default_rad_r() -> i32 {
    120
}
fn default_true() -> bool {
    true
}

#[derive(Clone, Default)]
pub struct LazyProvPixelIndices {
    pub num_provinces: usize,
    pub roffsets: Vec<usize>,
    pub sorted_starts: Vec<u32>,
    pub sorted_lens: Vec<u32>,
}

impl LazyProvPixelIndices {
    pub fn from_runs(
        num_provinces: usize,
        run_starts: &[u32],
        run_lengths: &[u32],
        run_inv: &[usize],
    ) -> Self {
        if num_provinces == 0 || run_inv.is_empty() {
            return Self {
                num_provinces,
                roffsets: vec![0; num_provinces + 1],
                sorted_starts: Vec::new(),
                sorted_lens: Vec::new(),
            };
        }
        let mut counts = vec![0usize; num_provinces];
        for &inv in run_inv {
            counts[inv] += 1;
        }
        let mut roffsets = vec![0usize; num_provinces + 1];
        for i in 0..num_provinces {
            roffsets[i + 1] = roffsets[i] + counts[i];
        }
        let total_runs = run_inv.len();
        let mut sorted_starts = vec![0u32; total_runs];
        let mut sorted_lens = vec![0u32; total_runs];
        let mut cursor = roffsets.clone();
        for r in 0..total_runs {
            let inv = run_inv[r];
            let pos = cursor[inv];
            cursor[inv] += 1;
            sorted_starts[pos] = run_starts[r];
            sorted_lens[pos] = run_lengths[r];
        }
        Self {
            num_provinces,
            roffsets,
            sorted_starts,
            sorted_lens,
        }
    }

    pub fn get_centers(&self, width: u32) -> Vec<(u32, u32)> {
        let mut centers = Vec::with_capacity(self.num_provinces);
        if width == 0 || self.sorted_starts.is_empty() {
            centers.resize(self.num_provinces, (0, 0));
            return centers;
        }
        let max_r = self.sorted_starts.len() - 1;
        for i in 0..self.num_provinces {
            let r0 = self.roffsets[i];
            let r1 = self.roffsets[i + 1];
            let mid_r = ((r0 + r1) >> 1).min(max_r);
            let mid_px = self.sorted_starts[mid_r] + (self.sorted_lens[mid_r] >> 1);
            centers.push((mid_px % width, mid_px / width));
        }
        centers
    }

    #[inline]
    pub fn for_each_pixel(&self, num_idx: usize, mut f: impl FnMut(usize)) {
        if num_idx >= self.num_provinces {
            return;
        }
        let r0 = self.roffsets[num_idx];
        let r1 = self.roffsets[num_idx + 1];
        for r in r0..r1 {
            let s = self.sorted_starts[r] as usize;
            let l = self.sorted_lens[r] as usize;
            for px in s..(s + l) {
                f(px);
            }
        }
    }

    pub fn pixel_count(&self, num_idx: usize) -> usize {
        if num_idx >= self.num_provinces {
            return 0;
        }
        let r0 = self.roffsets[num_idx];
        let r1 = self.roffsets[num_idx + 1];
        let mut total = 0usize;
        for r in r0..r1 {
            total += self.sorted_lens[r] as usize;
        }
        total
    }
}

pub struct MapData {
    pub width: usize,
    pub height: usize,
    pub num_provinces: usize,
    pub provinces: AHashMap<String, Province>,
    pub regions: AHashMap<String, Region>,
    pub countries: AHashMap<String, Country>,
    pub ownership: AHashMap<String, String>,
    pub border_entity: AHashMap<String, String>,
    pub original_ownership: AHashMap<String, String>,
    pub occupations: AHashMap<String, String>,
    pub adjacency: AHashMap<String, AHashSet<String>>,
    pub prov_map_2d: Vec<i32>,
    pub num_to_pid: Vec<String>,
    pub pid_to_num: AHashMap<String, usize>,
    pub region_provinces: AHashMap<String, Vec<String>>,
    pub prov_pixel_indices: LazyProvPixelIndices,
    pub flat_stripe_grid: Vec<bool>,

    pub all_edge_p1: Vec<i32>,
    pub all_edge_p2: Vec<i32>,
    pub all_edge_flat_p1: Vec<i32>,
    pub all_edge_flat_p2: Vec<i32>,

    pub active_edge_p1: Vec<i32>,
    pub active_edge_p2: Vec<i32>,
    pub active_edge_flat_p1: Vec<i32>,
    pub active_edge_flat_p2: Vec<i32>,

    pub country_flags: AHashMap<String, RgbImage>,
    pub country_flag_paths: AHashMap<String, String>,
    pub flag_transforms: AHashMap<String, AHashMap<String, FlagTransform>>,
    pub prov_bboxes: Vec<Option<[usize; 4]>>, // [min_y, min_x, max_y, max_x]

    pub base_arr_provincial: Vec<u8>,
    pub base_arr_regional: Vec<u8>,
    pub baked_arr_provincial: Vec<u8>,
    pub baked_arr_regional: Vec<u8>,
    pub base_prov_map_2d: Vec<i32>,
    pub base_num_to_pid: Vec<String>,
    pub province_parent: AHashMap<String, String>,
    pub rgb_to_pids: AHashMap<[u8; 3], Vec<String>>,
    pub layer_piece_ownership: AHashMap<String, String>,

    pub arr_owner_idx: Vec<i32>,
    pub cid_to_int: AHashMap<String, i32>,
    pub int_to_cid: AHashMap<i32, String>,
    pub int_to_bent: AHashMap<i32, String>,
    pub next_cid_int: i32,
    pub used_prov_ints: AHashSet<u32>,

    pub arr_provincial: Vec<u8>,
    pub arr_regional: Vec<u8>,
    pub arr_political: Vec<u8>,
    pub arr_political_base: Vec<u8>,
    pub arr_countries_initial: Vec<u8>,

    pub cached_reg_lut: Option<Vec<i32>>,
    pub cached_prgb_lut: Option<Vec<u32>>,
}

impl Default for MapData {
    fn default() -> Self {
        Self::new()
    }
}

impl MapData {
    pub fn new() -> Self {
        let mut int_to_cid = AHashMap::new();
        let mut int_to_bent = AHashMap::new();
        int_to_cid.insert(0, String::new());
        int_to_bent.insert(0, String::new());
        Self {
            width: 0,
            height: 0,
            num_provinces: 0,
            provinces: AHashMap::new(),
            regions: AHashMap::new(),
            countries: AHashMap::new(),
            ownership: AHashMap::new(),
            border_entity: AHashMap::new(),
            original_ownership: AHashMap::new(),
            occupations: AHashMap::new(),
            adjacency: AHashMap::new(),
            prov_map_2d: Vec::new(),
            num_to_pid: Vec::new(),
            pid_to_num: AHashMap::new(),
            region_provinces: AHashMap::new(),
            prov_pixel_indices: LazyProvPixelIndices::default(),
            flat_stripe_grid: Vec::new(),
            all_edge_p1: Vec::new(),
            all_edge_p2: Vec::new(),
            all_edge_flat_p1: Vec::new(),
            all_edge_flat_p2: Vec::new(),
            active_edge_p1: Vec::new(),
            active_edge_p2: Vec::new(),
            active_edge_flat_p1: Vec::new(),
            active_edge_flat_p2: Vec::new(),
            country_flags: AHashMap::new(),
            country_flag_paths: AHashMap::new(),
            flag_transforms: AHashMap::new(),
            prov_bboxes: Vec::new(),
            base_arr_provincial: Vec::new(),
            base_arr_regional: Vec::new(),
            baked_arr_provincial: Vec::new(),
            baked_arr_regional: Vec::new(),
            base_prov_map_2d: Vec::new(),
            base_num_to_pid: Vec::new(),
            province_parent: AHashMap::new(),
            rgb_to_pids: AHashMap::new(),
            layer_piece_ownership: AHashMap::new(),
            arr_owner_idx: Vec::new(),
            cid_to_int: AHashMap::new(),
            int_to_cid,
            int_to_bent,
            next_cid_int: 1,
            used_prov_ints: AHashSet::new(),
            arr_provincial: Vec::new(),
            arr_regional: Vec::new(),
            arr_political: Vec::new(),
            arr_political_base: Vec::new(),
            arr_countries_initial: Vec::new(),
            cached_reg_lut: None,
            cached_prgb_lut: None,
        }
    }

    pub fn ensure_stripe_grid(&mut self) {
        let total = self.width * self.height;
        if self.flat_stripe_grid.len() != total && total > 0 {
            let mut grid = vec![false; total];
            let w = self.width;
            for y in 0..self.height {
                let row_off = y * w;
                for x in 0..w {
                    if ((x + y) % 16) < 5 {
                        grid[row_off + x] = true;
                    }
                }
            }
            self.flat_stripe_grid = grid;
        }
    }

    pub fn get_or_create_cid_int(&mut self, cid: &str, bent: Option<&str>) -> i32 {
        if cid.is_empty() {
            return 0;
        }
        let bent_val = match bent {
            Some(b) if !b.is_empty() => b,
            _ => cid,
        };
        let key = if bent_val == cid {
            cid.to_string()
        } else {
            format!("{}|{}", cid, bent_val)
        };
        if let Some(&idx) = self.cid_to_int.get(&key) {
            return idx;
        }
        let idx = self.next_cid_int;
        self.next_cid_int += 1;
        self.cid_to_int.insert(key, idx);
        self.int_to_cid.insert(idx, cid.to_string());
        self.int_to_bent.insert(idx, bent_val.to_string());
        idx
    }

    pub fn ensure_prov_bbox(&mut self, num_idx: usize) -> [usize; 4] {
        if num_idx >= self.num_provinces {
            return [0, 0, 0, 0];
        }
        if self.prov_bboxes.len() < self.num_provinces {
            self.prov_bboxes.resize(self.num_provinces, None);
        }
        if let Some(bb) = self.prov_bboxes[num_idx] {
            return bb;
        }
        let w = self.width;
        let mut min_y = usize::MAX;
        let mut min_x = usize::MAX;
        let mut max_y = 0usize;
        let mut max_x = 0usize;
        let mut any = false;
        self.prov_pixel_indices.for_each_pixel(num_idx, |px| {
            let y = px / w;
            let x = px % w;
            if y < min_y { min_y = y; }
            if y > max_y { max_y = y; }
            if x < min_x { min_x = x; }
            if x > max_x { max_x = x; }
            any = true;
        });
        let bb = if any { [min_y, min_x, max_y, max_x] } else { [0, 0, 0, 0] };
        self.prov_bboxes[num_idx] = Some(bb);
        bb
    }

    pub fn clear_for_load(&mut self) {
        self.provinces.clear();
        self.regions.clear();
        self.countries.clear();
        self.ownership.clear();
        self.border_entity.clear();
        self.original_ownership.clear();
        self.occupations.clear();
        self.adjacency.clear();
        self.num_to_pid.clear();
        self.pid_to_num.clear();
        self.region_provinces.clear();
        self.prov_bboxes.clear();
        self.country_flags.clear();
        self.country_flag_paths.clear();
        self.flag_transforms.clear();
        self.cid_to_int.clear();
        self.int_to_cid.clear();
        self.int_to_bent.clear();
        self.int_to_cid.insert(0, String::new());
        self.int_to_bent.insert(0, String::new());
        self.next_cid_int = 1;
        self.used_prov_ints.clear();
        self.province_parent.clear();
        self.rgb_to_pids.clear();
        self.layer_piece_ownership.clear();
        self.cached_reg_lut = None;
        self.cached_prgb_lut = None;
    }

    pub fn load_from_images(&mut self, prov_path: &Path, reg_path: &Path, cntr_path: &Path) -> Result<(), String> {
        let img_p = image::open(prov_path)
            .map_err(|e| format!("Ошибка открытия {:?}: {}", prov_path, e))?
            .into_rgb8();
        let img_r = image::open(reg_path)
            .map_err(|e| format!("Ошибка открытия {:?}: {}", reg_path, e))?
            .into_rgb8();
        let img_c = image::open(cntr_path)
            .map_err(|e| format!("Ошибка открытия {:?}: {}", cntr_path, e))?
            .into_rgb8();

        if img_p.dimensions() != img_r.dimensions() || img_p.dimensions() != img_c.dimensions() {
            return Err(format!(
                "Размеры изображений не совпадают!\nПровинции: {:?}\nРегионы: {:?}\nСтраны: {:?}",
                img_p.dimensions(),
                img_r.dimensions(),
                img_c.dimensions()
            ));
        }

        let (w_u32, h_u32) = img_p.dimensions();
        let w = w_u32 as usize;
        let h = h_u32 as usize;
        let n_px = w * h;
        self.width = w;
        self.height = h;
        self.clear_for_load();

        self.arr_provincial = img_p.into_raw();
        self.arr_regional = img_r.into_raw();
        let raw_c = img_c.into_raw();
        self.arr_political = raw_c.clone();
        self.arr_political_base = raw_c.clone();
        self.arr_countries_initial = raw_c;
        self.base_arr_provincial = self.arr_provincial.clone();
        self.base_arr_regional = self.arr_regional.clone();
        self.baked_arr_provincial = self.arr_provincial.clone();
        self.baked_arr_regional = self.arr_regional.clone();

        self.ensure_stripe_grid();

        // Fast RLE split across (prov, reg, cntr)
        let mut run_starts: Vec<u32> = Vec::with_capacity(n_px / 8);
        let mut run_lengths: Vec<u32> = Vec::with_capacity(n_px / 8);
        let mut c_color_to_idx: AHashMap<u32, u16> = AHashMap::new();
        let mut key_to_uid: AHashMap<u64, usize> = AHashMap::new();
        let mut u_first_px: Vec<usize> = Vec::new();
        let mut run_inv: Vec<usize> = Vec::with_capacity(n_px / 8);

        {
            let flat_p = &self.arr_provincial;
            let flat_r = &self.arr_regional;
            let flat_c = &self.arr_political;

            let mut i = 0usize;
            while i < n_px {
                let b = i * 3;
                let p0 = flat_p[b];
                let p1 = flat_p[b + 1];
                let p2 = flat_p[b + 2];
                let r0 = flat_r[b];
                let r1 = flat_r[b + 1];
                let r2 = flat_r[b + 2];
                let c0 = flat_c[b];
                let c1 = flat_c[b + 1];
                let c2 = flat_c[b + 2];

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
                        || flat_c[bi] != c0
                        || flat_c[bi + 1] != c1
                        || flat_c[bi + 2] != c2
                    {
                        break;
                    }
                    i += 1;
                }
                let len = (i - start) as u32;
                run_starts.push(start as u32);
                run_lengths.push(len);

                let c32 = ((c0 as u32) << 16) | ((c1 as u32) << 8) | (c2 as u32);
                let next_c = c_color_to_idx.len() as u16;
                let c_id = *c_color_to_idx.entry(c32).or_insert(next_c);

                let p64 = ((p0 as u64) << 16) | ((p1 as u64) << 8) | (p2 as u64);
                let r64 = ((r0 as u64) << 16) | ((r1 as u64) << 8) | (r2 as u64);
                let key = (p64 << 40) | (r64 << 16) | (c_id as u64);

                let uid = match key_to_uid.get(&key) {
                    Some(&u) => u,
                    None => {
                        let u = u_first_px.len();
                        key_to_uid.insert(key, u);
                        u_first_px.push(start);
                        u
                    }
                };
                run_inv.push(uid);
            }
        }

        self.num_provinces = u_first_px.len();
        self.prov_map_2d = vec![0i32; n_px];
        for (r_idx, &inv) in run_inv.iter().enumerate() {
            let s = run_starts[r_idx] as usize;
            let l = run_lengths[r_idx] as usize;
            let val = inv as i32;
            self.prov_map_2d[s..(s + l)].fill(val);
        }

        // Precompute edges (row-major sorted by flat_p1)
        self.compute_all_edges_and_adjacency();

        self.prov_pixel_indices = LazyProvPixelIndices::from_runs(
            self.num_provinces,
            &run_starts,
            &run_lengths,
            &run_inv,
        );
        self.prov_bboxes = vec![None; self.num_provinces];
        let centers = self.prov_pixel_indices.get_centers(w as u32);

        let mut cntr_map: AHashMap<String, String> = AHashMap::new();
        let mut c_counter = 1usize;
        let mut owner_lut = vec![0i32; self.num_provinces];

        for num_idx in 0..self.num_provinces {
            let pid = format!("P{}", num_idx + 1);
            self.num_to_pid.push(pid.clone());
            self.pid_to_num.insert(pid.clone(), num_idx);
            self.province_parent.insert(pid.clone(), pid.clone());

            let fpx = u_first_px[num_idx] * 3;
            let p_rgb = [self.arr_provincial[fpx], self.arr_provincial[fpx + 1], self.arr_provincial[fpx + 2]];
            let r_rgb = [self.arr_regional[fpx], self.arr_regional[fpx + 1], self.arr_regional[fpx + 2]];
            let c_rgb = [self.arr_political[fpx], self.arr_political[fpx + 1], self.arr_political[fpx + 2]];

            self.used_prov_ints.insert(rgb_to_u32(p_rgb));

            let c_hex = rgb_to_hex(c_rgb);
            let r_hex = rgb_to_hex(r_rgb);

            self.regions.entry(r_hex.clone()).or_insert_with(|| Region {
                color_hex: r_hex.clone(),
                name: get_color_name(&r_hex),
            });
            self.region_provinces.entry(r_hex.clone()).or_default().push(pid.clone());

            let cid = if let Some(existing) = cntr_map.get(&c_hex) {
                existing.clone()
            } else {
                let cid = format!("C{}", c_counter);
                c_counter += 1;
                cntr_map.insert(c_hex.clone(), cid.clone());
                self.countries.insert(
                    cid.clone(),
                    Country::new(cid.clone(), get_color_name(&c_hex), c_hex.clone()),
                );
                cid
            };

            self.provinces.insert(
                pid.clone(),
                Province {
                    id: pid.clone(),
                    num_id: num_idx,
                    color_rgb: p_rgb,
                    region_color: r_hex,
                    center: centers[num_idx],
                },
            );
            self.rgb_to_pids.entry(p_rgb).or_default().push(pid.clone());
            self.ownership.insert(pid.clone(), cid.clone());
            self.border_entity.insert(pid.clone(), cid.clone());
            self.original_ownership.insert(pid.clone(), cid.clone());
            owner_lut[num_idx] = self.get_or_create_cid_int(&cid, None);
        }

        self.arr_owner_idx = self.prov_map_2d.iter().map(|&p| owner_lut[p as usize]).collect();

        self.build_adjacency_from_edges();

        self.base_prov_map_2d = self.prov_map_2d.clone();
        self.base_num_to_pid = self.num_to_pid.clone();

        Ok(())
    }

    pub fn compute_all_edges_and_adjacency(&mut self) {
        let w = self.width;
        let h = self.height;
        self.all_edge_p1.clear();
        self.all_edge_p2.clear();
        self.all_edge_flat_p1.clear();
        self.all_edge_flat_p2.clear();
        if w == 0 || h == 0 {
            return;
        }
        // Scanning row-by-row produces edges already sorted by flat_p1 (or almost, with at most 2 edges at same flat_p1)
        let pm = &self.prov_map_2d;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                let p = pm[idx];
                if x + 1 < w {
                    let p_r = pm[idx + 1];
                    if p != p_r {
                        self.all_edge_p1.push(p);
                        self.all_edge_p2.push(p_r);
                        self.all_edge_flat_p1.push(idx as i32);
                        self.all_edge_flat_p2.push((idx + 1) as i32);
                    }
                }
                if y + 1 < h {
                    let p_d = pm[idx + w];
                    if p != p_d {
                        self.all_edge_p1.push(p);
                        self.all_edge_p2.push(p_d);
                        self.all_edge_flat_p1.push(idx as i32);
                        self.all_edge_flat_p2.push((idx + w) as i32);
                    }
                }
            }
        }
    }

    pub fn build_adjacency_from_edges(&mut self) {
        self.adjacency.clear();
        let mut pairs: Vec<u64> = Vec::with_capacity(self.all_edge_p1.len());
        for i in 0..self.all_edge_p1.len() {
            let a = self.all_edge_p1[i] as u32;
            let b = self.all_edge_p2[i] as u32;
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            pairs.push(((lo as u64) << 32) | (hi as u64));
        }
        pairs.sort_unstable();
        pairs.dedup();
        for pair in pairs {
            let a_idx = (pair >> 32) as usize;
            let b_idx = (pair & 0xFFFF_FFFF) as usize;
            if a_idx < self.num_provinces && b_idx < self.num_provinces {
                let pa = &self.num_to_pid[a_idx];
                let pb = &self.num_to_pid[b_idx];
                self.adjacency.entry(pa.clone()).or_default().insert(pb.clone());
                self.adjacency.entry(pb.clone()).or_default().insert(pa.clone());
            }
        }
    }

    pub fn get_provinces_in_radius(&self, start_pid: &str, radius: usize) -> AHashSet<String> {
        let mut visited = AHashSet::new();
        visited.insert(start_pid.to_string());
        let mut queue = VecDeque::new();
        queue.push_back((start_pid.to_string(), 1usize));
        while let Some((curr_pid, dist)) = queue.pop_front() {
            let curr_rgb = self.provinces.get(&curr_pid).map(|p| p.color_rgb);
            if let Some(neighbors) = self.adjacency.get(&curr_pid) {
                for nb in neighbors {
                    if !visited.contains(nb) {
                        let nb_rgb = self.provinces.get(nb).map(|p| p.color_rgb);
                        if curr_rgb.is_some() && nb_rgb == curr_rgb {
                            visited.insert(nb.clone());
                            queue.push_front((nb.clone(), dist));
                        } else if dist < radius {
                            visited.insert(nb.clone());
                            queue.push_back((nb.clone(), dist + 1));
                        }
                    }
                }
            }
        }
        visited
    }

    pub fn get_same_province_pieces(&self, start_pids: &[String], sea_pids: &AHashSet<String>) -> Vec<String> {
        let mut seen = AHashSet::new();
        let mut out = Vec::new();
        for pid in start_pids {
            if sea_pids.contains(pid) {
                continue;
            }
            if let Some(prov) = self.provinces.get(pid) {
                if let Some(pieces) = self.rgb_to_pids.get(&prov.color_rgb) {
                    for piece in pieces {
                        if !sea_pids.contains(piece) && seen.insert(piece.clone()) {
                            out.push(piece.clone());
                        }
                    }
                    continue;
                }
            }
            if seen.insert(pid.clone()) {
                out.push(pid.clone());
            }
        }
        out
    }

    pub fn get_connected_flood_fill(
        &self,
        start_pid: &str,
        target_owner_id: &str,
        active_cid: &str,
        bounded_by_active: bool,
        bounded_by_memory: bool,
        bounded_by_entity: bool,
    ) -> AHashSet<String> {
        let orig_target_owner = self.original_ownership.get(start_pid).map(|s| s.as_str());
        let start_entity = self
            .border_entity
            .get(start_pid)
            .map(|s| s.as_str())
            .unwrap_or(target_owner_id);

        if !bounded_by_active {
            if self.ownership.get(start_pid).map(|s| s.as_str()) != Some(target_owner_id) {
                return AHashSet::new();
            }
            let mut visited = AHashSet::new();
            visited.insert(start_pid.to_string());
            let mut queue = VecDeque::new();
            queue.push_back(start_pid.to_string());
            while let Some(curr) = queue.pop_front() {
                if let Some(neighbors) = self.adjacency.get(&curr) {
                    for nb in neighbors {
                        if !visited.contains(nb)
                            && self.ownership.get(nb).map(|s| s.as_str()) == Some(target_owner_id)
                        {
                            if bounded_by_memory
                                && self.original_ownership.get(nb).map(|s| s.as_str()) != orig_target_owner
                            {
                                continue;
                            }
                            if bounded_by_entity {
                                let nb_ent = self
                                    .border_entity
                                    .get(nb)
                                    .map(|s| s.as_str())
                                    .unwrap_or(target_owner_id);
                                if nb_ent != start_entity {
                                    continue;
                                }
                            }
                            visited.insert(nb.clone());
                            queue.push_back(nb.clone());
                        }
                    }
                }
            }
            visited
        } else {
            if self.ownership.get(start_pid).map(|s| s.as_str()) == Some(active_cid) {
                return AHashSet::new();
            }
            let mut visited = AHashSet::new();
            visited.insert(start_pid.to_string());
            let mut queue = VecDeque::new();
            queue.push_back(start_pid.to_string());
            while let Some(curr) = queue.pop_front() {
                if let Some(neighbors) = self.adjacency.get(&curr) {
                    for nb in neighbors {
                        if !visited.contains(nb)
                            && self.ownership.get(nb).map(|s| s.as_str()) != Some(active_cid)
                        {
                            if bounded_by_memory
                                && self.original_ownership.get(nb).map(|s| s.as_str()) != orig_target_owner
                            {
                                continue;
                            }
                            visited.insert(nb.clone());
                            queue.push_back(nb.clone());
                        }
                    }
                }
            }
            visited
        }
    }

    pub fn sync_owner_idx_from_ownership(&mut self) {
        let total = self.width * self.height;
        if total == 0 || self.prov_map_2d.len() != total || self.num_provinces == 0 {
            return;
        }
        let mut lut = vec![0i32; self.num_provinces];
        for i in 0..self.num_provinces {
            let pid = &self.num_to_pid[i];
            if let Some(cid) = self.ownership.get(pid).cloned() {
                let bent = self.border_entity.get(pid).cloned();
                lut[i] = self.get_or_create_cid_int(&cid, bent.as_deref());
            }
        }
        self.arr_owner_idx = self.prov_map_2d.iter().map(|&p| lut[p as usize]).collect();
    }
}

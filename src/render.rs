use ahash::{AHashMap, AHashSet};
use image::{imageops::FilterType, RgbImage, RgbaImage};
use rayon::prelude::*;
use std::collections::VecDeque;

use crate::color::hex_to_rgb;
use crate::map_data::{FlagTransform, MapData, NukeCrater};
use crate::map_styles::{build_overlay_lut, MapStyleEngine};

#[derive(Default)]
pub struct BorderCaches {
    pub borders_need_update: bool,
    pub ext_border_indices: Vec<i32>,
    pub int_border_indices: Vec<i32>,
    pub reg_border_indices: Vec<i32>,
    pub prov_border_indices: Vec<i32>,
    pub tribe_border_indices: Vec<i32>,
    pub tribe_border_colors: Vec<[u8; 3]>,

    pub border_curr_lut: Vec<i32>,
    pub border_bent_lut: Vec<i32>,
    pub border_cid_to_int: AHashMap<String, i32>,
    pub border_bent_to_int: AHashMap<String, i32>,

    pub coast_shadow_2d: Option<Vec<u8>>,
    pub coast_shadow_dims: (usize, usize),
    pub border_shadow_cache: Option<(Vec<i32>, Vec<u8>)>,
}

impl BorderCaches {
    pub fn invalidate_shadows(&mut self) {
        self.border_shadow_cache = None;
    }

    pub fn invalidate_coast_shadows(&mut self) {
        self.coast_shadow_2d = None;
    }

    pub fn clear_luts(&mut self) {
        self.border_curr_lut.clear();
        self.border_bent_lut.clear();
        self.border_cid_to_int.clear();
        self.border_bent_to_int.clear();
    }
}

#[derive(Clone, Debug)]
pub struct RenderOptions {
    pub map_mode: String, // "political", "regional", "provincial", "outline"
    pub border_color_rgb: [u8; 3],
    pub show_borders: bool,
    pub show_internal_borders: bool,
    pub show_region_borders: bool,
    pub show_province_borders: bool,
    pub show_flags: bool,
    pub show_paper_texture: bool,
    pub show_water_texture: bool,
    pub show_shadows: bool,
    pub shadow_sync_border_color: bool,
    pub shadow_no_coast: bool,
    pub vic3_border_width: i32,
    pub sea_color_rgb: Option<[u8; 3]>,
}

pub struct BuiltinTextures {
    pub paper_full: Option<Vec<u8>>, // W * H gray
    pub water_full: Option<Vec<u8>>, // W * H * 3 RGB
    pub dims: (usize, usize),
    pub vic2_overlay_lut: Vec<u8>,
    pub custom_paper_raw: Option<image::GrayImage>,
    pub custom_water_raw: Option<RgbImage>,
}

impl Default for BuiltinTextures {
    fn default() -> Self {
        Self {
            paper_full: None,
            water_full: None,
            dims: (0, 0),
            vic2_overlay_lut: build_overlay_lut(0.65),
            custom_paper_raw: None,
            custom_water_raw: None,
        }
    }
}

impl BuiltinTextures {
    pub fn adapt_to_size(&mut self, w: usize, h: usize) {
        if w == 0 || h == 0 {
            return;
        }
        if self.dims == (w, h) && self.paper_full.is_some() && self.water_full.is_some() {
            return;
        }
        if let Some(ref p) = self.custom_paper_raw {
            let resized = if p.dimensions() != (w as u32, h as u32) {
                image::imageops::resize(p, w as u32, h as u32, FilterType::Triangle)
            } else {
                p.clone()
            };
            self.paper_full = Some(resized.into_raw());
        }
        if let Some(ref wt) = self.custom_water_raw {
            let resized = if wt.dimensions() != (w as u32, h as u32) {
                image::imageops::resize(wt, w as u32, h as u32, FilterType::Triangle)
            } else {
                wt.clone()
            };
            self.water_full = Some(resized.into_raw());
        }
        self.dims = (w, h);
    }
}

pub struct FlagRenderCache {
    pub components_cache: AHashMap<String, Vec<FlagComponent>>,
    pub resize_cache: AHashMap<(String, usize, usize, bool), Vec<u8>>,
}

impl Default for FlagRenderCache {
    fn default() -> Self {
        Self {
            components_cache: AHashMap::new(),
            resize_cache: AHashMap::new(),
        }
    }
}

#[derive(Clone)]
pub struct FlagComponent {
    pub comp_pids: AHashSet<String>,
    pub comp_key: String,
    pub pixel_indices: Vec<usize>,
    pub rel_ys: Vec<usize>,
    pub rel_xs: Vec<usize>,
    pub box_w: usize,
    pub box_h: usize,
}

pub fn get_root_flag_holder(map_data: &MapData, cid: &str) -> Option<String> {
    let c = map_data.countries.get(cid)?;
    if map_data.country_flags.contains_key(cid) {
        return Some(cid.to_string());
    }
    if let Some(ref s_cid) = c.vassal_of {
        if c.vassal_mode.as_deref() == Some("color") && map_data.country_flags.contains_key(s_cid) {
            return Some(s_cid.clone());
        }
    }
    None
}

pub fn get_related_flag_countries(map_data: &MapData, cid: &str) -> AHashSet<String> {
    let mut res = AHashSet::new();
    let Some(c) = map_data.countries.get(cid) else { return res; };
    if map_data.country_flags.contains_key(cid) {
        res.insert(cid.to_string());
    }
    if let Some(ref s_cid) = c.vassal_of {
        if map_data.country_flags.contains_key(s_cid) {
            res.insert(s_cid.clone());
        }
    }
    for (vcid, vdata) in &map_data.countries {
        if vdata.vassal_of.as_deref() == Some(cid) && map_data.country_flags.contains_key(vcid) {
            res.insert(vcid.clone());
        }
    }
    res
}

pub fn get_comp_flag_transform(map_data: &MapData, cid: &str, comp_key: Option<&str>) -> FlagTransform {
    if let Some(tmap) = map_data.flag_transforms.get(cid) {
        if let Some(ck) = comp_key {
            if let Some(t) = tmap.get(ck) {
                return t.clone();
            }
        }
        if let Some(t) = tmap.get("global") {
            return t.clone();
        }
    }
    FlagTransform::default()
}

pub fn set_comp_flag_transform(map_data: &mut MapData, cid: &str, comp_key: Option<&str>, ox: i32, oy: i32, scale: f32) {
    let entry = map_data.flag_transforms.entry(cid.to_string()).or_default();
    let key = comp_key.unwrap_or("global").to_string();
    entry.insert(key, FlagTransform { ox, oy, scale });
}

pub fn get_country_component_for_pid(
    map_data: &mut MapData,
    sea_pids: &AHashSet<String>,
    flag_cache: &mut FlagRenderCache,
    cid: &str,
    pid: &str,
) -> Option<String> {
    let root_cid = get_root_flag_holder(map_data, cid)?;
    if !flag_cache.components_cache.contains_key(&root_cid) {
        build_country_components(map_data, sea_pids, flag_cache, &root_cid);
    }
    let comps = flag_cache.components_cache.get(&root_cid)?;
    for comp in comps {
        if comp.comp_pids.contains(pid) {
            return Some(comp.comp_key.clone());
        }
    }
    None
}

fn build_country_components(
    map_data: &mut MapData,
    sea_pids: &AHashSet<String>,
    flag_cache: &mut FlagRenderCache,
    cid: &str,
) {
    let color_vassal_cids: AHashSet<String> = map_data
        .countries
        .iter()
        .filter(|(_, v)| v.vassal_of.as_deref() == Some(cid) && v.vassal_mode.as_deref() == Some("color"))
        .map(|(k, _)| k.clone())
        .collect();

    let mut all_owned_cids = color_vassal_cids.clone();
    all_owned_cids.insert(cid.to_string());

    let c_pids: Vec<String> = map_data
        .ownership
        .iter()
        .filter(|(p, c)| !sea_pids.contains(*p) && all_owned_cids.contains(*c))
        .map(|(p, _)| p.clone())
        .collect();

    let mut unvisited: AHashSet<String> = c_pids.iter().cloned().collect();
    let mut components: Vec<Vec<String>> = Vec::new();
    while let Some(start) = unvisited.iter().next().cloned() {
        unvisited.remove(&start);
        let mut comp = vec![start.clone()];
        let mut queue = VecDeque::new();
        queue.push_back(start);
        while let Some(curr) = queue.pop_front() {
            if let Some(nbs) = map_data.adjacency.get(&curr) {
                for nb in nbs {
                    if unvisited.contains(nb)
                        && !sea_pids.contains(nb)
                        && map_data.ownership.get(nb).map(|o| all_owned_cids.contains(o)).unwrap_or(false)
                    {
                        unvisited.remove(nb);
                        comp.push(nb.clone());
                        queue.push_back(nb.clone());
                    }
                }
            }
        }
        comp.sort();
        components.push(comp);
    }

    let w = map_data.width;
    let mut components_data = Vec::with_capacity(components.len());
    for comp in components {
        let comp_nums: Vec<usize> = comp
            .iter()
            .filter_map(|p| map_data.pid_to_num.get(p).copied())
            .collect();
        if comp_nums.is_empty() {
            continue;
        }
        let mut min_y = usize::MAX;
        let mut min_x = usize::MAX;
        let mut max_y = 0usize;
        let mut max_x = 0usize;
        for &ni in &comp_nums {
            let bb = map_data.ensure_prov_bbox(ni);
            min_y = min_y.min(bb[0]);
            min_x = min_x.min(bb[1]);
            max_y = max_y.max(bb[2]);
            max_x = max_x.max(bb[3]);
        }
        let box_w = (max_x.saturating_sub(min_x) + 1).max(1);
        let box_h = (max_y.saturating_sub(min_y) + 1).max(1);

        let mut pixel_indices = Vec::new();
        let mut rel_ys = Vec::new();
        let mut rel_xs = Vec::new();
        for &ni in &comp_nums {
            map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                pixel_indices.push(px);
                rel_ys.push((px / w) - min_y);
                rel_xs.push((px % w) - min_x);
            });
        }
        let comp_key = comp[0].clone();
        let comp_pids: AHashSet<String> = comp.into_iter().collect();
        components_data.push(FlagComponent {
            comp_pids,
            comp_key,
            pixel_indices,
            rel_ys,
            rel_xs,
            box_w,
            box_h,
        });
    }

    flag_cache.components_cache.insert(cid.to_string(), components_data);
}

pub fn render_country_flag(
    map_data: &mut MapData,
    sea_pids: &AHashSet<String>,
    flag_cache: &mut FlagRenderCache,
    show_flags: bool,
    cid: &str,
    fast_mode: bool,
    only_comp_key: Option<&str>,
) {
    if map_data.arr_political.is_empty() {
        return;
    }
    if let Some(c) = map_data.countries.get(cid) {
        if c.vassal_of.is_some() && c.vassal_mode.as_deref() == Some("color") {
            return;
        }
    } else {
        return;
    }

    let color_vassal_cids: AHashSet<String> = map_data
        .countries
        .iter()
        .filter(|(_, v)| v.vassal_of.as_deref() == Some(cid) && v.vassal_mode.as_deref() == Some("color"))
        .map(|(k, _)| k.clone())
        .collect();

    let mut all_owned_cids = color_vassal_cids;
    all_owned_cids.insert(cid.to_string());

    let c_pids: Vec<String> = map_data
        .ownership
        .iter()
        .filter(|(p, c)| !sea_pids.contains(*p) && all_owned_cids.contains(*c))
        .map(|(p, _)| p.clone())
        .collect();

    if c_pids.is_empty() {
        return;
    }

    if !show_flags || !map_data.country_flags.contains_key(cid) {
        let c_rgb = hex_to_rgb(&map_data.countries[cid].color_hex);
        for p in &c_pids {
            if let Some(&ni) = map_data.pid_to_num.get(p) {
                map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                    let o = px * 3;
                    map_data.arr_political_base[o] = c_rgb[0];
                    map_data.arr_political_base[o + 1] = c_rgb[1];
                    map_data.arr_political_base[o + 2] = c_rgb[2];
                    map_data.arr_political[o] = c_rgb[0];
                    map_data.arr_political[o + 1] = c_rgb[1];
                    map_data.arr_political[o + 2] = c_rgb[2];
                });
            }
        }
    } else {
        if !flag_cache.components_cache.contains_key(cid) {
            build_country_components(map_data, sea_pids, flag_cache, cid);
        }
        let orig_flag = map_data.country_flags.get(cid).unwrap().clone();
        let comps = flag_cache.components_cache.get(cid).unwrap().clone();
        let filter = if fast_mode { FilterType::Nearest } else { FilterType::Triangle };

        for comp in &comps {
            if let Some(ok) = only_comp_key {
                if comp.comp_key != ok {
                    continue;
                }
            }
            let ckey = (cid.to_string(), comp.box_w, comp.box_h, fast_mode);
            let flag_raw = if let Some(cached) = flag_cache.resize_cache.get(&ckey) {
                cached.clone()
            } else {
                let resized = image::imageops::resize(&orig_flag, comp.box_w as u32, comp.box_h as u32, filter);
                let raw = resized.into_raw();
                if flag_cache.resize_cache.len() > 200 {
                    flag_cache.resize_cache.clear();
                }
                flag_cache.resize_cache.insert(ckey, raw.clone());
                raw
            };

            let trans = get_comp_flag_transform(map_data, cid, Some(&comp.comp_key));
            let bw = comp.box_w as i32;
            let bh = comp.box_h as i32;
            for i in 0..comp.pixel_indices.len() {
                let px = comp.pixel_indices[i];
                let lx = (comp.rel_xs[i] as i32 - trans.ox).rem_euclid(bw) as usize;
                let ly = (comp.rel_ys[i] as i32 - trans.oy).rem_euclid(bh) as usize;
                let fo = (ly * comp.box_w + lx) * 3;
                let o = px * 3;
                let r = flag_raw[fo];
                let g = flag_raw[fo + 1];
                let b = flag_raw[fo + 2];
                map_data.arr_political[o] = r;
                map_data.arr_political[o + 1] = g;
                map_data.arr_political[o + 2] = b;
                if !fast_mode {
                    map_data.arr_political_base[o] = r;
                    map_data.arr_political_base[o + 1] = g;
                    map_data.arr_political_base[o + 2] = b;
                }
            }
        }
    }

    // Re-apply occupation stripes over flag
    if !map_data.occupations.is_empty() {
        map_data.ensure_stripe_grid();
        for pid in &c_pids {
            if let Some(occ_cid) = map_data.occupations.get(pid) {
                if let Some(occ_c) = map_data.countries.get(occ_cid) {
                    let occ_rgb = hex_to_rgb(&occ_c.color_hex);
                    if let Some(&ni) = map_data.pid_to_num.get(pid) {
                        map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                            if map_data.flat_stripe_grid[px] {
                                let o = px * 3;
                                map_data.arr_political[o] = occ_rgb[0];
                                map_data.arr_political[o + 1] = occ_rgb[1];
                                map_data.arr_political[o + 2] = occ_rgb[2];
                            }
                        });
                    }
                }
            }
        }
    }
}

pub fn render_all_country_flags(
    map_data: &mut MapData,
    sea_pids: &AHashSet<String>,
    flag_cache: &mut FlagRenderCache,
    show_flags: bool,
    fast_mode: bool,
) {
    let target_cids: Vec<String> = map_data
        .country_flags
        .keys()
        .filter(|cid| map_data.countries.contains_key(*cid))
        .cloned()
        .collect();
    for cid in target_cids {
        render_country_flag(map_data, sea_pids, flag_cache, show_flags, &cid, fast_mode, None);
    }
}

pub fn refresh_all_occupation_stripes(map_data: &mut MapData) {
    if map_data.arr_political.is_empty() || map_data.arr_political_base.is_empty() {
        return;
    }
    map_data.arr_political.copy_from_slice(&map_data.arr_political_base);
    if map_data.occupations.is_empty() {
        return;
    }
    map_data.ensure_stripe_grid();
    let occs: Vec<(String, [u8; 3])> = map_data
        .occupations
        .iter()
        .filter_map(|(pid, occ_cid)| {
            map_data.countries.get(occ_cid).map(|c| (pid.clone(), hex_to_rgb(&c.color_hex)))
        })
        .collect();
    for (pid, occ_rgb) in occs {
        if let Some(&ni) = map_data.pid_to_num.get(&pid) {
            map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                if map_data.flat_stripe_grid[px] {
                    let o = px * 3;
                    map_data.arr_political[o] = occ_rgb[0];
                    map_data.arr_political[o + 1] = occ_rgb[1];
                    map_data.arr_political[o + 2] = occ_rgb[2];
                }
            });
        }
    }
}

pub fn update_borders_mask(
    map_data: &mut MapData,
    sea_pids: &AHashSet<String>,
    sea_mask: Option<&[bool]>,
    opts: &RenderOptions,
    caches: &mut BorderCaches,
    use_occupations: bool,
    fast_mode: bool,
) {
    caches.borders_need_update = false;
    let w = map_data.width;
    let h = map_data.height;
    let num_provinces = map_data.num_provinces;
    if w == 0 || h == 0 || num_provinces == 0 || map_data.active_edge_flat_p1.is_empty() {
        caches.ext_border_indices.clear();
        caches.int_border_indices.clear();
        caches.reg_border_indices.clear();
        caches.prov_border_indices.clear();
        caches.tribe_border_indices.clear();
        caches.tribe_border_colors.clear();
        caches.invalidate_shadows();
        return;
    }

    // Build/reuse region and prov_rgb LUTs
    if map_data.cached_reg_lut.as_ref().map(|v| v.len()) != Some(num_provinces) {
        let mut reg_to_int: AHashMap<String, i32> = AHashMap::new();
        for (i, rhex) in map_data.regions.keys().enumerate() {
            reg_to_int.insert(rhex.clone(), (i + 1) as i32);
        }
        let mut reg_lut = vec![0i32; num_provinces];
        let mut prgb_lut = vec![0u32; num_provinces];
        for n_i in 0..num_provinces {
            let pid = &map_data.num_to_pid[n_i];
            if let Some(pdata) = map_data.provinces.get(pid) {
                let rhex = &pdata.region_color;
                let next_r = (reg_to_int.len() + 1) as i32;
                let rv = *reg_to_int.entry(rhex.clone()).or_insert(next_r);
                reg_lut[n_i] = rv;
                prgb_lut[n_i] = crate::color::rgb_to_u32(pdata.color_rgb);
            }
        }
        map_data.cached_reg_lut = Some(reg_lut);
        map_data.cached_prgb_lut = Some(prgb_lut);
    }

    let use_cached_luts = fast_mode
        && !use_occupations
        && caches.border_curr_lut.len() == num_provinces
        && caches.border_bent_lut.len() == num_provinces;

    if !use_cached_luts {
        let mut cid_to_int: AHashMap<String, i32> = AHashMap::new();
        for (i, cid) in map_data.countries.keys().enumerate() {
            cid_to_int.insert(cid.clone(), (i + 1) as i32);
        }
        let mut bent_to_int: AHashMap<String, i32> = AHashMap::new();
        let mut curr_lut = vec![0i32; num_provinces];
        let mut bent_lut = vec![0i32; num_provinces];

        for (pid, cid) in &map_data.ownership {
            if sea_pids.contains(pid) {
                continue;
            }
            if let Some(&n_i) = map_data.pid_to_num.get(pid) {
                if n_i < num_provinces && map_data.countries.contains_key(cid) {
                    let next_c = (cid_to_int.len() + 1) as i32;
                    let c_val = *cid_to_int.entry(cid.clone()).or_insert(next_c);
                    curr_lut[n_i] = c_val;
                    bent_lut[n_i] = c_val;
                }
            }
        }

        if use_occupations && !map_data.occupations.is_empty() {
            for (pid, occ_cid) in &map_data.occupations {
                if !sea_pids.contains(pid) && map_data.countries.contains_key(occ_cid) {
                    if let Some(&n_i) = map_data.pid_to_num.get(pid) {
                        if n_i < num_provinces {
                            let next_c = (cid_to_int.len() + 1) as i32;
                            let c_val = *cid_to_int.entry(occ_cid.clone()).or_insert(next_c);
                            curr_lut[n_i] = c_val;
                            bent_lut[n_i] = c_val;
                        }
                    }
                }
            }
        }

        for (pid, bent) in &map_data.border_entity {
            if !sea_pids.contains(pid) {
                if let Some(&n_i) = map_data.pid_to_num.get(pid) {
                    if n_i < num_provinces {
                        let next_b = (bent_to_int.len() + 1_000_000) as i32;
                        let b_val = *bent_to_int.entry(bent.clone()).or_insert(next_b);
                        bent_lut[n_i] = b_val;
                    }
                }
            }
        }

        if !use_occupations {
            caches.border_cid_to_int = cid_to_int;
            caches.border_bent_to_int = bent_to_int;
            caches.border_curr_lut = curr_lut;
            caches.border_bent_lut = bent_lut;
        } else {
            caches.border_curr_lut = curr_lut;
            caches.border_bent_lut = bent_lut;
            caches.border_bent_to_int = bent_to_int;
        }
    }

    let curr_lut = &caches.border_curr_lut;
    let bent_lut = &caches.border_bent_lut;
    let reg_lut = map_data.cached_reg_lut.as_ref().unwrap();
    let prgb_lut = map_data.cached_prgb_lut.as_ref().unwrap();

    let need_reg = !fast_mode && (opts.show_region_borders || opts.map_mode == "outline" || opts.map_mode == "regional");
    let need_prov = !fast_mode && (opts.show_province_borders || opts.map_mode == "outline");
    let need_int = !fast_mode && opts.show_internal_borders;

    // Tribes (Vic3)
    let tribe_cids: Vec<String> = map_data
        .countries
        .iter()
        .filter(|(_, c)| c.is_tribe)
        .map(|(k, _)| k.clone())
        .collect();

    let mut tribe_id_lut = vec![0i32; num_provinces];
    let mut tribe_rgb_table: Vec<[u8; 3]> = vec![[0, 0, 0]];
    if !tribe_cids.is_empty() {
        let mut tcid_to_idx: AHashMap<String, i32> = AHashMap::new();
        for (i, tcid) in tribe_cids.iter().enumerate() {
            tcid_to_idx.insert(tcid.clone(), (i + 1) as i32);
            let bhex = map_data.countries[tcid]
                .tribe_border_hex
                .as_deref()
                .unwrap_or("#FF0000");
            tribe_rgb_table.push(hex_to_rgb(bhex));
        }
        for (pid, cid) in &map_data.ownership {
            if !sea_pids.contains(pid) {
                if let Some(&tidx) = tcid_to_idx.get(cid) {
                    if let Some(&ni) = map_data.pid_to_num.get(pid) {
                        if ni < num_provinces {
                            tribe_id_lut[ni] = tidx;
                        }
                    }
                }
            }
        }
    }
    let has_tribes = !tribe_cids.is_empty();

    let war_bent_set: AHashSet<i32> = caches
        .border_bent_to_int
        .iter()
        .filter(|(k, _)| k.starts_with("WAR_"))
        .map(|(_, &v)| v)
        .collect();

    let p1 = &map_data.active_edge_p1;
    let p2 = &map_data.active_edge_p2;
    let flat_idx = &map_data.active_edge_flat_p1;

    caches.ext_border_indices.clear();
    caches.int_border_indices.clear();
    caches.reg_border_indices.clear();
    caches.prov_border_indices.clear();

    for i in 0..p1.len() {
        let u1 = p1[i] as usize;
        let u2 = p2[i] as usize;
        let f = flat_idx[i];
        let c1 = curr_lut[u1];
        let c2 = curr_lut[u2];
        let b1 = bent_lut[u1];
        let b2 = bent_lut[u2];

        let t1 = if has_tribes { tribe_id_lut[u1] > 0 } else { false };
        let t2 = if has_tribes { tribe_id_lut[u2] > 0 } else { false };
        let same_c = (c1 == c2) && (c1 > 0) && !t1;

        let is_war_edge = same_c && (b1 != b2) && (war_bent_set.contains(&b1) || war_bent_set.contains(&b2));
        if ((c1 != c2) && !(t1 || t2)) || is_war_edge {
            caches.ext_border_indices.push(f);
        }

        let is_int = same_c && (b1 != b2) && !is_war_edge;
        if need_int && is_int {
            caches.int_border_indices.push(f);
        }

        let is_reg = if need_reg {
            let r_diff = reg_lut[u1] != reg_lut[u2];
            let rm = same_c && r_diff && !(opts.show_internal_borders && is_int);
            if rm {
                caches.reg_border_indices.push(f);
            }
            rm
        } else {
            false
        };

        if need_prov {
            let diff_p = prgb_lut[u1] != prgb_lut[u2];
            if opts.map_mode == "outline" {
                if diff_p {
                    caches.prov_border_indices.push(f);
                }
            } else if same_c && diff_p && !(opts.show_region_borders && is_reg) && !(opts.show_internal_borders && is_int) {
                caches.prov_border_indices.push(f);
            }
        }
    }

    if !fast_mode {
        let mut w_buf = vec![false; w * h];
        if (opts.show_borders || opts.map_mode == "outline") && !caches.ext_border_indices.is_empty() {
            fill_4conn_diagonals(&mut caches.ext_border_indices, &mut w_buf, w, h, sea_mask);
        } else if let Some(sm) = sea_mask {
            caches.ext_border_indices.retain(|&idx| !sm[idx as usize]);
        }
        if (opts.show_region_borders || opts.map_mode == "outline" || opts.map_mode == "regional")
            && !caches.reg_border_indices.is_empty()
        {
            fill_4conn_diagonals(&mut caches.reg_border_indices, &mut w_buf, w, h, sea_mask);
        }
        if (opts.show_province_borders || opts.map_mode == "outline") && !caches.prov_border_indices.is_empty() {
            fill_4conn_diagonals(&mut caches.prov_border_indices, &mut w_buf, w, h, sea_mask);
        }
        if opts.show_internal_borders && !caches.int_border_indices.is_empty() {
            fill_4conn_diagonals(&mut caches.int_border_indices, &mut w_buf, w, h, sea_mask);
        }
    }

    caches.ext_border_indices.sort_unstable();
    caches.ext_border_indices.dedup();
    caches.int_border_indices.sort_unstable();
    caches.int_border_indices.dedup();
    caches.reg_border_indices.sort_unstable();
    caches.reg_border_indices.dedup();
    caches.prov_border_indices.sort_unstable();
    caches.prov_border_indices.dedup();

    // 5. Vic3 tribe borders
    caches.tribe_border_indices.clear();
    caches.tribe_border_colors.clear();
    if has_tribes {
        let mut pairs: Vec<(i32, i32)> = Vec::new();
        for i in 0..map_data.all_edge_p1.len() {
            let u1 = map_data.all_edge_p1[i] as usize;
            let u2 = map_data.all_edge_p2[i] as usize;
            let c1 = curr_lut[u1];
            let c2 = curr_lut[u2];
            if c1 != c2 {
                let t1 = tribe_id_lut[u1];
                let t2 = tribe_id_lut[u2];
                if t1 > 0 {
                    pairs.push((map_data.all_edge_flat_p1[i], t1));
                }
                if t2 > 0 {
                    pairs.push((map_data.all_edge_flat_p2[i], t2));
                }
            }
        }
        if !fast_mode && opts.vic3_border_width >= 2 && map_data.prov_map_2d.len() == w * h {
            let bw = opts.vic3_border_width;
            let shifts: &[isize] = if bw == 2 {
                &[-1, 1, -(w as isize), w as isize]
            } else {
                &[-1, 1, -(w as isize), w as isize, -(w as isize) - 1, -(w as isize) + 1, w as isize - 1, w as isize + 1]
            };
            let base_len = pairs.len();
            let tot = (w * h) as isize;
            for k in 0..base_len {
                let (idx, tid) = pairs[k];
                let ix = idx as isize % w as isize;
                for &sh in shifts {
                    let nb = idx as isize + sh;
                    if nb < 0 || nb >= tot {
                        continue;
                    }
                    let dx = (nb % w as isize) - ix;
                    if dx.abs() > 1 {
                        continue;
                    }
                    let nb_p = map_data.prov_map_2d[nb as usize] as usize;
                    if tribe_id_lut[nb_p] == tid {
                        pairs.push((nb as i32, tid));
                    }
                }
            }
        }
        pairs.sort_unstable_by_key(|&(idx, _)| idx);
        for (idx, tid) in pairs {
            caches.tribe_border_indices.push(idx);
            caches.tribe_border_colors.push(tribe_rgb_table[tid as usize]);
        }
    }

    caches.invalidate_shadows();
}

fn fill_4conn_diagonals(indices: &mut Vec<i32>, w_buf: &mut [bool], w: usize, h: usize, sea_mask: Option<&[bool]>) {
    w_buf.fill(false);
    for &idx in indices.iter() {
        w_buf[idx as usize] = true;
    }
    if w >= 2 && h >= 2 {
        for y in 0..(h - 1) {
            let r0 = y * w;
            let r1 = (y + 1) * w;
            for x in 0..(w - 1) {
                let a = w_buf[r0 + x];
                let b = w_buf[r0 + x + 1];
                let c = w_buf[r1 + x];
                let d = w_buf[r1 + x + 1];
                if a && d && !b && !c {
                    w_buf[r0 + x + 1] = true;
                }
                if b && c && !a && !d {
                    w_buf[r0 + x] = true;
                }
            }
        }
    }
    if let Some(sm) = sea_mask {
        for i in 0..w_buf.len() {
            if sm[i] {
                w_buf[i] = false;
            }
        }
    }
    indices.clear();
    for (i, &v) in w_buf.iter().enumerate() {
        if v {
            indices.push(i as i32);
        }
    }
}

pub fn compute_sparse_ring_shadow(seed_idx: &[i32], w: usize, h: usize, return_2d: bool) -> (Vec<i32>, Vec<u8>) {
    let n = w * h;
    if seed_idx.is_empty() || n == 0 {
        return if return_2d { (Vec::new(), vec![255u8; n]) } else { (Vec::new(), Vec::new()) };
    }
    let mut seed = vec![0u8; n];
    for &idx in seed_idx {
        if idx >= 0 && (idx as usize) < n {
            seed[idx as usize] = 255;
        }
    }
    let mut b = seed.clone();
    if w >= 3 && h >= 3 {
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                let s = seed[idx];
                if s > 0 {
                    let g34 = (s >> 1) + (s >> 2);
                    if y + 1 < h { b[idx + w] = b[idx + w].max(g34); }
                    if y > 0 { b[idx - w] = b[idx - w].max(g34); }
                    if x + 1 < w { b[idx + 1] = b[idx + 1].max(g34); }
                    if x > 0 { b[idx - 1] = b[idx - 1].max(g34); }
                }
            }
        }
        let mut h_buf = b.clone();
        h_buf.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
            let src = &b[y * w..(y + 1) * w];
            for x in 1..(w - 1) {
                out_row[x] = (src[x - 1] >> 2) + (src[x] >> 1) + (src[x + 1] >> 2);
            }
        });
        b.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
            if y >= 1 && y + 1 < h {
                let r_prev = &h_buf[(y - 1) * w..y * w];
                let r_curr = &h_buf[y * w..(y + 1) * w];
                let r_next = &h_buf[(y + 1) * w..(y + 2) * w];
                for x in 0..w {
                    out_row[x] = (r_prev[x] >> 2) + (r_curr[x] >> 1) + (r_next[x] >> 2);
                }
            }
        });
    }

    if return_2d {
        let out_2d: Vec<u8> = b
            .par_iter()
            .map(|&val| {
                if val > 6 {
                    let f = 255i32 - (((val as i32) * 190) >> 8);
                    f.clamp(140, 255) as u8
                } else {
                    255
                }
            })
            .collect();
        (Vec::new(), out_2d)
    } else {
        let mut nz = Vec::new();
        let mut factors = Vec::new();
        for (i, &val) in b.iter().enumerate() {
            if val > 6 {
                let f = (255i32 - (((val as i32) * 190) >> 8)).clamp(140, 255) as u8;
                nz.push(i as i32);
                factors.push(f);
            }
        }
        (nz, factors)
    }
}

pub fn ensure_coast_shadow_cache<'a>(
    map_data: &MapData,
    sea_mask: Option<&[bool]>,
    caches: &'a mut BorderCaches,
) -> Option<&'a [u8]> {
    let w = map_data.width;
    let h = map_data.height;
    if w == 0 || h == 0 || map_data.all_edge_flat_p1.is_empty() {
        return None;
    }
    if caches.coast_shadow_2d.is_some() && caches.coast_shadow_dims == (w, h) {
        return caches.coast_shadow_2d.as_deref();
    }
    let Some(sm) = sea_mask else {
        caches.coast_shadow_2d = Some(vec![255u8; w * h]);
        caches.coast_shadow_dims = (w, h);
        return caches.coast_shadow_2d.as_deref();
    };
    let mut seeds = Vec::new();
    for i in 0..map_data.all_edge_flat_p1.len() {
        let f1 = map_data.all_edge_flat_p1[i] as usize;
        let f2 = map_data.all_edge_flat_p2[i] as usize;
        let s1 = sm[f1];
        let s2 = sm[f2];
        if s1 != s2 {
            seeds.push(if !s1 { f1 as i32 } else { f2 as i32 });
        }
    }
    seeds.sort_unstable();
    seeds.dedup();
    let (_, c2d) = compute_sparse_ring_shadow(&seeds, w, h, true);
    caches.coast_shadow_2d = Some(c2d);
    caches.coast_shadow_dims = (w, h);
    caches.coast_shadow_2d.as_deref()
}

fn apply_shadows_to_buffer(
    buf_rgb: &mut [u8],
    map_data: &MapData,
    sea_mask: Option<&[bool]>,
    opts: &RenderOptions,
    style_engine: &MapStyleEngine,
    caches: &mut BorderCaches,
    bbox: Option<[usize; 4]>,
) {
    let w = map_data.width;
    let h = map_data.height;
    if w == 0 || h == 0 {
        return;
    }
    let no_coast = opts.shadow_no_coast || style_engine.border_fx_no_coast;
    let sync = opts.shadow_sync_border_color;
    let bcol = opts.border_color_rgb;

    if !no_coast {
        ensure_coast_shadow_cache(map_data, sea_mask, caches);
    }

    let tint_pixel = |px: &mut [u8], f: u8| {
        let fc = f as u32;
        if sync {
            let inv = 256 - fc;
            px[0] = ((px[0] as u32 * fc + bcol[0] as u32 * inv) >> 8) as u8;
            px[1] = ((px[1] as u32 * fc + bcol[1] as u32 * inv) >> 8) as u8;
            px[2] = ((px[2] as u32 * fc + bcol[2] as u32 * inv) >> 8) as u8;
        } else {
            px[0] = ((px[0] as u32 * fc) >> 8) as u8;
            px[1] = ((px[1] as u32 * fc) >> 8) as u8;
            px[2] = ((px[2] as u32 * fc) >> 8) as u8;
        }
    };

    if let Some([mx0, my0, mx1, my1]) = bbox {
        let sub_w = mx1 - mx0;
        let sub_h = my1 - my0;
        if sub_w == 0 || sub_h == 0 {
            return;
        }
        let min_flat = (my0 * w) as i32;
        let max_flat = (my1 * w) as i32;
        let mut sub_seeds = Vec::new();
        for global_idx in [&caches.ext_border_indices, &caches.tribe_border_indices] {
            if !global_idx.is_empty() {
                let s = global_idx.partition_point(|&v| v < min_flat);
                let e = global_idx.partition_point(|&v| v < max_flat);
                for &c_idx in &global_idx[s..e] {
                    let cx = (c_idx as usize) % w;
                    let cy = (c_idx as usize) / w;
                    if cx >= mx0 && cx < mx1 && cy >= my0 && cy < my1 {
                        sub_seeds.push(((cy - my0) * sub_w + (cx - mx0)) as i32);
                    }
                }
            }
        }
        sub_seeds.sort_unstable();
        sub_seeds.dedup();
        let (b_sub_nz, b_sub_f) = if !sub_seeds.is_empty() {
            compute_sparse_ring_shadow(&sub_seeds, sub_w, sub_h, false)
        } else {
            (Vec::new(), Vec::new())
        };

        let mut comb = if !no_coast {
            if let Some(c2d) = caches.coast_shadow_2d.as_ref() {
                let mut v = vec![255u8; sub_w * sub_h];
                for sy in 0..sub_h {
                    let fy = my0 + sy;
                    v[sy * sub_w..(sy + 1) * sub_w].copy_from_slice(&c2d[fy * w + mx0..fy * w + mx1]);
                }
                v
            } else {
                vec![255u8; sub_w * sub_h]
            }
        } else {
            vec![255u8; sub_w * sub_h]
        };

        for (i, &idx) in b_sub_nz.iter().enumerate() {
            let u = idx as usize;
            comb[u] = comb[u].min(b_sub_f[i]);
        }
        for (i, &f) in comb.iter().enumerate() {
            if f < 255 {
                tint_pixel(&mut buf_rgb[i * 3..i * 3 + 3], f);
            }
        }
    } else {
        if caches.border_shadow_cache.is_none() {
            let mut seeds = Vec::with_capacity(caches.ext_border_indices.len() + caches.tribe_border_indices.len());
            seeds.extend_from_slice(&caches.ext_border_indices);
            seeds.extend_from_slice(&caches.tribe_border_indices);
            seeds.sort_unstable();
            seeds.dedup();
            caches.border_shadow_cache = Some(compute_sparse_ring_shadow(&seeds, w, h, false));
        }
        let (ref b_nz, ref b_f) = *caches.border_shadow_cache.as_ref().unwrap();
        let coast_opt = if !no_coast { caches.coast_shadow_2d.as_ref() } else { None };
        if let Some(c2d) = coast_opt {
            let mut comb = c2d.clone();
            for (i, &idx) in b_nz.iter().enumerate() {
                let u = idx as usize;
                comb[u] = comb[u].min(b_f[i]);
            }
            buf_rgb.par_chunks_exact_mut(3).enumerate().for_each(|(i, px)| {
                let f = comb[i];
                if f < 255 {
                    let fc = f as u32;
                    if sync {
                        let inv = 256 - fc;
                        px[0] = ((px[0] as u32 * fc + bcol[0] as u32 * inv) >> 8) as u8;
                        px[1] = ((px[1] as u32 * fc + bcol[1] as u32 * inv) >> 8) as u8;
                        px[2] = ((px[2] as u32 * fc + bcol[2] as u32 * inv) >> 8) as u8;
                    } else {
                        px[0] = ((px[0] as u32 * fc) >> 8) as u8;
                        px[1] = ((px[1] as u32 * fc) >> 8) as u8;
                        px[2] = ((px[2] as u32 * fc) >> 8) as u8;
                    }
                }
            });
        } else {
            for (i, &idx) in b_nz.iter().enumerate() {
                let o = idx as usize * 3;
                tint_pixel(&mut buf_rgb[o..o + 3], b_f[i]);
            }
        }
    }
}

pub fn render_bbox_slice(
    map_data: &MapData,
    sea_mask: Option<&[bool]>,
    opts: &RenderOptions,
    style_engine: &mut MapStyleEngine,
    builtin_tex: &mut BuiltinTextures,
    caches: &mut BorderCaches,
    bbox: Option<[usize; 4]>,
    fast_mode: bool,
) -> Vec<u8> {
    render_bbox_slice_ex(
        map_data,
        sea_mask,
        opts,
        style_engine,
        builtin_tex,
        caches,
        bbox,
        fast_mode,
        true,
        true,
    )
}

pub fn render_bbox_slice_ex(
    map_data: &MapData,
    sea_mask: Option<&[bool]>,
    opts: &RenderOptions,
    style_engine: &mut MapStyleEngine,
    builtin_tex: &mut BuiltinTextures,
    caches: &mut BorderCaches,
    bbox: Option<[usize; 4]>,
    fast_mode: bool,
    apply_2d_style: bool,
    apply_raster_borders: bool,
) -> Vec<u8> {
    let w = map_data.width;
    let h = map_data.height;
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let [mx0, my0, mx1, my1] = bbox.unwrap_or([0, 0, w, h]);
    let sub_w = mx1 - mx0;
    let sub_h = my1 - my0;
    if sub_w == 0 || sub_h == 0 {
        return Vec::new();
    }

    let is_outline = opts.map_mode == "outline";
    let is_political = opts.map_mode == "political";
    let is_regional = opts.map_mode == "regional";

    // 1. Base colors
    let mut buf = if is_outline {
        vec![255u8; sub_w * sub_h * 3]
    } else {
        let active: &[u8] = match opts.map_mode.as_str() {
            "regional" => &map_data.arr_regional,
            "provincial" => &map_data.arr_provincial,
            _ => &map_data.arr_political,
        };
        if active.len() != w * h * 3 {
            vec![30u8; sub_w * sub_h * 3]
        } else if bbox.is_none() {
            active.to_vec()
        } else {
            let mut sub = vec![0u8; sub_w * sub_h * 3];
            for sy in 0..sub_h {
                let fy = my0 + sy;
                let src = &active[(fy * w + mx0) * 3..(fy * w + mx1) * 3];
                sub[sy * sub_w * 3..(sy + 1) * sub_w * 3].copy_from_slice(src);
            }
            sub
        }
    };

    let has_game_style = apply_2d_style && is_political && style_engine.style_mode != "none" && style_engine.ensure_baked(w, h);

    // 2. Builtin Vic2 water (if no game style)
    if apply_2d_style && is_political && opts.show_water_texture && !has_game_style {
        builtin_tex.adapt_to_size(w, h);
        if let (Some(sm), Some(water)) = (sea_mask, builtin_tex.water_full.as_ref()) {
            buf.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, row)| {
                let fy = my0 + sy;
                let sm_row = &sm[fy * w + mx0..fy * w + mx1];
                let w_row = &water[(fy * w + mx0) * 3..(fy * w + mx1) * 3];
                for sx in 0..sub_w {
                    if sm_row[sx] {
                        let o = sx * 3;
                        row[o] = w_row[o];
                        row[o + 1] = w_row[o + 1];
                        row[o + 2] = w_row[o + 2];
                    }
                }
            });
        }
    }

    // 3. Game Style or Builtin Paper
    if has_game_style {
        style_engine.apply_style_to_buffer(
            &mut buf,
            &map_data.arr_political,
            sea_mask,
            &caches.ext_border_indices,
            w,
            h,
            bbox,
            fast_mode,
            opts.border_color_rgb,
            opts.sea_color_rgb,
        );
        if style_engine.vic2_paper
            && style_engine.style_mode == "vic2"
            && style_engine.baked_paper.is_none()
        {
            builtin_tex.adapt_to_size(w, h);
            if let Some(paper) = builtin_tex.paper_full.as_ref() {
                let lut = &builtin_tex.vic2_overlay_lut;
                buf.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, row)| {
                    let fy = my0 + sy;
                    let p_row = &paper[fy * w + mx0..fy * w + mx1];
                    for sx in 0..sub_w {
                        let pv = p_row[sx] as usize;
                        let o = sx * 3;
                        row[o] = lut[row[o] as usize * 256 + pv];
                        row[o + 1] = lut[row[o + 1] as usize * 256 + pv];
                        row[o + 2] = lut[row[o + 2] as usize * 256 + pv];
                    }
                });
            }
        }
    } else if apply_2d_style && is_political && opts.show_paper_texture {
        builtin_tex.adapt_to_size(w, h);
        if let Some(paper) = builtin_tex.paper_full.as_ref() {
            let lut = &builtin_tex.vic2_overlay_lut;
            buf.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, row)| {
                let fy = my0 + sy;
                let p_row = &paper[fy * w + mx0..fy * w + mx1];
                for sx in 0..sub_w {
                    let pv = p_row[sx] as usize;
                    let o = sx * 3;
                    row[o] = lut[row[o] as usize * 256 + pv];
                    row[o + 1] = lut[row[o + 1] as usize * 256 + pv];
                    row[o + 2] = lut[row[o + 2] as usize * 256 + pv];
                }
            });
        }
    }

    let min_flat = (my0 * w) as i32;
    let max_flat = (my1 * w) as i32;

    fn for_each_in_bbox(
        indices: &[i32],
        min_flat: i32,
        max_flat: i32,
        w: usize,
        mx0: usize,
        my0: usize,
        mx1: usize,
        my1: usize,
        sub_w: usize,
        mut f: impl FnMut(usize),
    ) {
        if indices.is_empty() {
            return;
        }
        let s = indices.partition_point(|&v| v < min_flat);
        let e = indices.partition_point(|&v| v < max_flat);
        for &idx in &indices[s..e] {
            let u = idx as usize;
            let fx = u % w;
            let fy = u / w;
            if fx >= mx0 && fx < mx1 && fy >= my0 && fy < my1 {
                f((fy - my0) * sub_w + (fx - mx0));
            }
        }
    }

    // 4. Province grid
    if apply_raster_borders && !fast_mode && (opts.show_province_borders || is_outline) && !caches.prov_border_indices.is_empty() {
        for_each_in_bbox(&caches.prov_border_indices, min_flat, max_flat, w, mx0, my0, mx1, my1, sub_w, |so| {
            let o = so * 3;
            if is_outline {
                buf[o] = 30;
                buf[o + 1] = 30;
                buf[o + 2] = 30;
            } else {
                let m = buf[o].max(buf[o + 1]).max(buf[o + 2]);
                if m < 28 {
                    buf[o] = buf[o].saturating_add(25);
                    buf[o + 1] = buf[o + 1].saturating_add(25);
                    buf[o + 2] = buf[o + 2].saturating_add(25);
                } else {
                    buf[o] = ((buf[o] as u32 * 205) >> 8) as u8;
                    buf[o + 1] = ((buf[o + 1] as u32 * 205) >> 8) as u8;
                    buf[o + 2] = ((buf[o + 2] as u32 * 205) >> 8) as u8;
                }
            }
        });
    }

    // 5. Region borders
    if apply_raster_borders && !fast_mode && (opts.show_region_borders || is_outline || is_regional) && !caches.reg_border_indices.is_empty() {
        let factor: u32 = if is_regional { 115 } else { 128 };
        for_each_in_bbox(&caches.reg_border_indices, min_flat, max_flat, w, mx0, my0, mx1, my1, sub_w, |so| {
            let o = so * 3;
            if is_outline {
                buf[o] = 45;
                buf[o + 1] = 45;
                buf[o + 2] = 45;
            } else {
                let m = buf[o].max(buf[o + 1]).max(buf[o + 2]);
                if m < 28 {
                    buf[o] = buf[o].saturating_add(40);
                    buf[o + 1] = buf[o + 1].saturating_add(40);
                    buf[o + 2] = buf[o + 2].saturating_add(40);
                } else {
                    buf[o] = ((buf[o] as u32 * factor) >> 8) as u8;
                    buf[o + 1] = ((buf[o + 1] as u32 * factor) >> 8) as u8;
                    buf[o + 2] = ((buf[o + 2] as u32 * factor) >> 8) as u8;
                }
            }
        });
    }

    // 6. Internal borders
    if apply_raster_borders && !fast_mode && opts.show_internal_borders && !caches.int_border_indices.is_empty() {
        for_each_in_bbox(&caches.int_border_indices, min_flat, max_flat, w, mx0, my0, mx1, my1, sub_w, |so| {
            let o = so * 3;
            if is_outline {
                buf[o] = 25;
                buf[o + 1] = 25;
                buf[o + 2] = 25;
            } else {
                let m = buf[o].max(buf[o + 1]).max(buf[o + 2]);
                if m < 28 {
                    buf[o] = buf[o].saturating_add(65);
                    buf[o + 1] = buf[o + 1].saturating_add(65);
                    buf[o + 2] = buf[o + 2].saturating_add(65);
                } else {
                    buf[o] = ((buf[o] as u32 * 75) >> 8) as u8;
                    buf[o + 1] = ((buf[o + 1] as u32 * 75) >> 8) as u8;
                    buf[o + 2] = ((buf[o + 2] as u32 * 75) >> 8) as u8;
                }
            }
        });
    }

    // 7. Shadows
    if apply_2d_style && opts.show_shadows && (is_political || is_outline) {
        apply_shadows_to_buffer(&mut buf, map_data, sea_mask, opts, style_engine, caches, bbox);
    }

    // 8. External 1px borders
    if apply_raster_borders && (opts.show_borders || is_outline) && !caches.ext_border_indices.is_empty() {
        let bc = opts.border_color_rgb;
        for_each_in_bbox(&caches.ext_border_indices, min_flat, max_flat, w, mx0, my0, mx1, my1, sub_w, |so| {
            let o = so * 3;
            buf[o] = bc[0];
            buf[o + 1] = bc[1];
            buf[o + 2] = bc[2];
        });
    }

    // 9. Vic3 tribe borders
    if !caches.tribe_border_indices.is_empty() {
        let s = caches.tribe_border_indices.partition_point(|&v| v < min_flat);
        let e = caches.tribe_border_indices.partition_point(|&v| v < max_flat);
        for i in s..e {
            let u = caches.tribe_border_indices[i] as usize;
            let fx = u % w;
            let fy = u / w;
            if fx >= mx0 && fx < mx1 && fy >= my0 && fy < my1 {
                let so = ((fy - my0) * sub_w + (fx - mx0)) * 3;
                let tc = caches.tribe_border_colors[i];
                buf[so] = tc[0];
                buf[so + 1] = tc[1];
                buf[so + 2] = tc[2];
            }
        }
    }

    buf
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub only_overlays: bool,
    pub flags: bool,
    pub borders: bool,
    pub water: bool,
    pub paper: bool,
    pub shadows: bool,
    pub radiation: bool,
    pub blast_radius: bool,
    pub icons: bool,
    pub trajectories: bool,
    pub labels: bool,
    pub war_arrows: bool,
    pub icon_size: i32,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            only_overlays: false,
            flags: true,
            borders: true,
            water: true,
            paper: true,
            shadows: false,
            radiation: true,
            blast_radius: true,
            icons: true,
            trajectories: true,
            labels: true,
            war_arrows: true,
            icon_size: 14,
        }
    }
}

pub fn render_export_image(
    map_data: &mut MapData,
    sea_pids: &AHashSet<String>,
    sea_mask: Option<&[bool]>,
    base_opts: &RenderOptions,
    style_engine: &mut MapStyleEngine,
    builtin_tex: &mut BuiltinTextures,
    caches: &mut BorderCaches,
    flag_cache: &mut FlagRenderCache,
    nuke_craters: &[NukeCrater],
    nuke_waypoints: &[(i32, i32)],
    nuke_blast_radius: i32,
    nuke_radiation_radius: i32,
    war_waypoints: &[(i32, i32)],
    exp_opts: &ExportOptions,
) -> Option<RgbaImage> {
    let w = map_data.width;
    let h = map_data.height;
    if w == 0 || h == 0 {
        return None;
    }

    let mut rgba_img = if exp_opts.only_overlays {
        RgbaImage::from_pixel(w as u32, h as u32, image::Rgba([0, 0, 0, 0]))
    } else {
        let mut exp_render_opts = base_opts.clone();
        exp_render_opts.show_flags = exp_opts.flags;
        exp_render_opts.show_borders = exp_opts.borders;
        exp_render_opts.show_water_texture = exp_opts.water;
        exp_render_opts.show_paper_texture = exp_opts.paper;
        exp_render_opts.show_shadows = exp_opts.shadows;
        let prev_style_water = style_engine.show_water;
        let prev_style_paper = style_engine.vic2_paper;
        style_engine.show_water = exp_opts.water;
        style_engine.vic2_paper = exp_opts.paper;

        if exp_opts.flags != base_opts.show_flags {
            render_all_country_flags(map_data, sea_pids, flag_cache, exp_opts.flags, false);
        }
        let rgb = render_bbox_slice(
            map_data,
            sea_mask,
            &exp_render_opts,
            style_engine,
            builtin_tex,
            caches,
            None,
            false,
        );
        if exp_opts.flags != base_opts.show_flags {
            render_all_country_flags(map_data, sea_pids, flag_cache, base_opts.show_flags, false);
        }
        style_engine.show_water = prev_style_water;
        style_engine.vic2_paper = prev_style_paper;

        let mut img = RgbaImage::new(w as u32, h as u32);
        img.as_mut()
            .par_chunks_exact_mut(4)
            .zip(rgb.par_chunks_exact(3))
            .for_each(|(dst, src)| {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
                dst[3] = 255;
            });
        img
    };

    let mut active_craters: Vec<NukeCrater> = nuke_craters.to_vec();
    if active_craters.is_empty() && nuke_waypoints.len() >= 2 {
        for &(tx, ty) in &nuke_waypoints[1..] {
            active_craters.push(NukeCrater {
                x: tx,
                y: ty,
                r: nuke_blast_radius,
                rad_r: nuke_radiation_radius,
                show_icon: true,
                show_radius: true,
            });
        }
    }

    let font_opt = load_system_ttf();
    let icon_sz = exp_opts.icon_size.max(6) as f32;

    // 1. Radiation zones
    if exp_opts.radiation && !active_craters.is_empty() {
        for c in &active_craters {
            let ox = c.x as f32;
            let oy = c.y as f32;
            let rad_r = c.rad_r.max(10) as f32;
            draw_ellipse_rgba(&mut rgba_img, ox, oy, rad_r, rad_r * 0.48, [118, 255, 3, 28], [118, 255, 3, 200], 2.0);
            let r2 = rad_r * 0.72;
            draw_ellipse_rgba(&mut rgba_img, ox, oy, r2, r2 * 0.48, [57, 255, 20, 42], [57, 255, 20, 220], 2.0);
            let r1 = rad_r * 0.45;
            draw_ellipse_rgba(&mut rgba_img, ox, oy, r1, r1 * 0.48, [255, 23, 68, 65], [255, 23, 68, 240], 2.0);

            let r_perim = (icon_sz * 0.65).max(7.0);
            for (sx, sy) in [
                (ox + rad_r, oy),
                (ox - rad_r, oy),
                (ox, oy - rad_r * 0.48),
                (ox, oy + rad_r * 0.48),
            ] {
                draw_trefoil_rgba(&mut rgba_img, sx, sy, r_perim, true, [0, 0, 0, 255], [118, 255, 3, 255]);
            }

            if let Some(ref font) = font_opt {
                draw_text_centered(&mut rgba_img, font, 12.0, ox + 1.0, oy - rad_r * 0.48 - 11.0, "ЗОНА ВЫПАДЕНИЯ (50 Р/ч)", [0, 0, 0, 230]);
                draw_text_centered(&mut rgba_img, font, 12.0, ox, oy - rad_r * 0.48 - 12.0, "ЗОНА ВЫПАДЕНИЯ (50 Р/ч)", [118, 255, 3, 255]);
                draw_text_centered(&mut rgba_img, font, 12.0, ox + 1.0, oy - r2 * 0.48 - 11.0, "ОПАСНАЯ ЗОНА (450 Р/ч)", [0, 0, 0, 230]);
                draw_text_centered(&mut rgba_img, font, 12.0, ox, oy - r2 * 0.48 - 12.0, "ОПАСНАЯ ЗОНА (450 Р/ч)", [57, 255, 20, 255]);
                draw_text_centered(&mut rgba_img, font, 12.0, ox + 1.0, oy - r1 * 0.48 - 11.0, "ЛЕТАЛЬНАЯ ЗОНА (>1200 Р/ч)", [0, 0, 0, 230]);
                draw_text_centered(&mut rgba_img, font, 12.0, ox, oy - r1 * 0.48 - 12.0, "ЛЕТАЛЬНАЯ ЗОНА (>1200 Р/ч)", [255, 23, 68, 255]);
            }

            for k in 0..16 {
                let ang = k as f32 * (2.0 * std::f32::consts::PI / 16.0);
                let mod_base = (rad_r * 0.6).max(10.0) as i32;
                let dr = (rad_r * 0.38) + ((k * 29) % mod_base) as f32;
                let px = ox + dr * ang.cos();
                let py = oy + dr * 0.48 * ang.sin();
                draw_circle_rgba(&mut rgba_img, px, py, 2.0, [204, 255, 144, 220]);
            }
        }
    }

    // 2. Blast craters & epicenter icons
    for c in &active_craters {
        let ox = c.x as f32;
        let oy = c.y as f32;
        let r = c.r.max(10) as f32;
        if exp_opts.blast_radius {
            draw_ellipse_rgba(&mut rgba_img, ox, oy, r, r * 0.48, [255, 109, 0, 40], [255, 152, 0, 230], 3.0);
            let r_in = r * 0.75;
            draw_ellipse_rgba(&mut rgba_img, ox, oy, r_in, r_in * 0.48, [0, 0, 0, 0], [255, 214, 0, 190], 2.0);
            let r_core = (r * 0.35).max(12.0);
            draw_ellipse_rgba(&mut rgba_img, ox, oy, r_core, r_core * 0.5, [35, 20, 20, 180], [213, 0, 0, 240], 2.0);
        }
        if exp_opts.icons {
            draw_trefoil_rgba(&mut rgba_img, ox, oy, icon_sz, true, [0, 0, 0, 255], [255, 214, 0, 255]);
            if exp_opts.icon_size >= 22 {
                if let Some(ref font) = font_opt {
                    draw_text_centered(&mut rgba_img, font, 16.0, ox + 1.0, oy + icon_sz + 14.0, "ЭПИЦЕНТР", [0, 0, 0, 255]);
                    draw_text_centered(&mut rgba_img, font, 16.0, ox, oy + icon_sz + 13.0, "ЭПИЦЕНТР", [255, 214, 0, 255]);
                }
            }
        }
    }

    // 3. Ballistic trajectories
    if exp_opts.trajectories && nuke_waypoints.len() >= 2 {
        let (bx, by) = (nuke_waypoints[0].0 as f32, nuke_waypoints[0].1 as f32);
        let cols: [[u8; 3]; 6] = [
            [255, 61, 0], [255, 145, 0], [255, 214, 0], [0, 230, 118], [0, 176, 255], [213, 0, 249],
        ];
        for (i, &(tx_i, ty_i)) in nuke_waypoints[1..].iter().enumerate() {
            let tx = tx_i as f32;
            let ty = ty_i as f32;
            let dist = (tx - bx).hypot(ty - by);
            let h_arc = (dist * 0.22).max(32.0).min(170.0);
            let steps = ((dist / 12.0) as usize).max(20);
            let col = cols[i % cols.len()];
            let mut pts = Vec::with_capacity(steps + 1);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let ax = (1.0 - t) * bx + t * tx;
                let ay = (1.0 - t) * by + t * ty - 4.0 * h_arc * t * (1.0 - t);
                pts.push((ax, ay));
            }
            for seg in pts.windows(2) {
                draw_thick_line(&mut rgba_img, seg[0].0, seg[0].1, seg[1].0, seg[1].1, 6.0, [0, 0, 0, 220]);
            }
            for seg in pts.windows(2) {
                draw_thick_line(&mut rgba_img, seg[0].0, seg[0].1, seg[1].0, seg[1].1, 3.0, [col[0], col[1], col[2], 255]);
            }
            let r_t = (icon_sz * 0.9).max(11.0);
            draw_circle_rgba(&mut rgba_img, tx, ty, r_t + 2.0, [0, 0, 0, 255]);
            draw_circle_rgba(&mut rgba_img, tx, ty, r_t, [213, 0, 0, 255]);
            draw_trefoil_rgba(&mut rgba_img, tx, ty, r_t * 0.72, false, [255, 255, 255, 255], [213, 0, 0, 255]);
            if let Some(ref font) = font_opt {
                let lbl = format!("ЦЕЛЬ #{}", i + 1);
                draw_text_centered(&mut rgba_img, font, 16.0, tx + 1.0, ty - r_t - 9.0, &lbl, [0, 0, 0, 240]);
                draw_text_centered(&mut rgba_img, font, 16.0, tx, ty - r_t - 10.0, &lbl, [255, 138, 128, 255]);
            }
        }
        let r_b = (icon_sz * 1.05).max(13.0);
        draw_circle_rgba(&mut rgba_img, bx, by, r_b + 2.0, [0, 0, 0, 255]);
        draw_circle_rgba(&mut rgba_img, bx, by, r_b, [0, 200, 83, 255]);
        if let Some(ref font) = font_opt {
            draw_text_centered(&mut rgba_img, font, 16.0, bx + 1.0, by - r_b - 9.0, "ШАХТА ПУСКА", [0, 0, 0, 240]);
            draw_text_centered(&mut rgba_img, font, 16.0, bx, by - r_b - 10.0, "ШАХТА ПУСКА", [105, 240, 174, 255]);
        }
    }

    // 4. Country name labels
    if exp_opts.labels {
        if let Some(ref font) = font_opt {
            for (cid, cdata) in &map_data.countries {
                if cdata.name.is_empty() {
                    continue;
                }
                let mut sx = 0i64;
                let mut sy = 0i64;
                let mut cnt = 0i64;
                for (pid, owner) in &map_data.ownership {
                    if owner == cid && !sea_pids.contains(pid) {
                        if let Some(p) = map_data.provinces.get(pid) {
                            sx += p.center.0 as i64;
                            sy += p.center.1 as i64;
                            cnt += 1;
                        }
                    }
                }
                if cnt > 0 {
                    let ax = (sx / cnt) as f32;
                    let ay = (sy / cnt) as f32;
                    for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
                        draw_text_centered(&mut rgba_img, font, 24.0, ax + dx, ay + dy, &cdata.name, [0, 0, 0, 255]);
                    }
                    draw_text_centered(&mut rgba_img, font, 24.0, ax, ay, &cdata.name, [255, 255, 255, 255]);
                }
            }
        }
    }

    // 5. War arrows
    if exp_opts.war_arrows && war_waypoints.len() >= 2 {
        for seg in war_waypoints.windows(2) {
            draw_thick_line(&mut rgba_img, seg[0].0 as f32, seg[0].1 as f32, seg[1].0 as f32, seg[1].1 as f32, 8.0, [0, 0, 0, 220]);
        }
        for seg in war_waypoints.windows(2) {
            draw_thick_line(&mut rgba_img, seg[0].0 as f32, seg[0].1 as f32, seg[1].0 as f32, seg[1].1 as f32, 5.0, [213, 0, 0, 255]);
        }
        let p1 = war_waypoints[war_waypoints.len() - 2];
        let p2 = war_waypoints[war_waypoints.len() - 1];
        let ang = (p2.1 as f32 - p1.1 as f32).atan2(p2.0 as f32 - p1.0 as f32);
        let a_len = 20.0f32;
        let a_w = 8.0f32;
        let p_end = (p2.0 as f32, p2.1 as f32);
        let ap1 = (p_end.0 - a_len * ang.cos() + a_w * ang.sin(), p_end.1 - a_len * ang.sin() - a_w * ang.cos());
        let ap2 = (p_end.0 - a_len * ang.cos() - a_w * ang.sin(), p_end.1 - a_len * ang.sin() + a_w * ang.cos());
        draw_triangle_rgba(&mut rgba_img, p_end, ap1, ap2, [213, 0, 0, 255]);
    }

    Some(rgba_img)
}

#[inline]
fn blend_pixel(img: &mut RgbaImage, x: i32, y: i32, col: [u8; 4]) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 || col[3] == 0 {
        return;
    }
    let p = img.get_pixel_mut(x as u32, y as u32);
    let a = col[3] as u32;
    if a == 255 {
        p.0 = col;
    } else {
        let inv = 255 - a;
        p.0[0] = ((p.0[0] as u32 * inv + col[0] as u32 * a) / 255) as u8;
        p.0[1] = ((p.0[1] as u32 * inv + col[1] as u32 * a) / 255) as u8;
        p.0[2] = ((p.0[2] as u32 * inv + col[2] as u32 * a) / 255) as u8;
        p.0[3] = (p.0[3] as u32 + ((255 - p.0[3] as u32) * a) / 255).min(255) as u8;
    }
}

fn draw_circle_rgba(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, col: [u8; 4]) {
    let x0 = (cx - r - 1.0).floor() as i32;
    let x1 = (cx + r + 1.0).ceil() as i32;
    let y0 = (cy - r - 1.0).floor() as i32;
    let y1 = (cy + r + 1.0).ceil() as i32;
    let r2 = r * r;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx * dx + dy * dy <= r2 {
                blend_pixel(img, x, y, col);
            }
        }
    }
}

fn draw_ellipse_rgba(
    img: &mut RgbaImage,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    fill: [u8; 4],
    outline: [u8; 4],
    width: f32,
) {
    if rx <= 0.5 || ry <= 0.5 {
        return;
    }
    let x0 = (cx - rx - width).floor() as i32;
    let x1 = (cx + rx + width).ceil() as i32;
    let y0 = (cy - ry - width).floor() as i32;
    let y1 = (cy + ry + width).ceil() as i32;
    let rx_in = (rx - width).max(0.0);
    let ry_in = (ry - width).max(0.0);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d_out = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
            if d_out <= 1.0 {
                let d_in = if rx_in > 0.0 && ry_in > 0.0 {
                    (dx * dx) / (rx_in * rx_in) + (dy * dy) / (ry_in * ry_in)
                } else {
                    2.0
                };
                if d_in >= 1.0 && outline[3] > 0 {
                    blend_pixel(img, x, y, outline);
                } else if fill[3] > 0 {
                    blend_pixel(img, x, y, fill);
                }
            }
        }
    }
}

fn draw_trefoil_rgba(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, bg_circle: bool, fg: [u8; 4], bg: [u8; 4]) {
    if r <= 0.5 {
        return;
    }
    if bg_circle {
        draw_circle_rgba(img, cx, cy, r + 3.0, [0, 0, 0, 255]);
        draw_circle_rgba(img, cx, cy, r, bg);
    }
    let blade_r = r * 0.82;
    let hole_r = (r * 0.35).max(2.0);
    let dot_r = (r * 0.22).max(1.0);
    let x0 = (cx - blade_r - 1.0).floor() as i32;
    let x1 = (cx + blade_r + 1.0).ceil() as i32;
    let y0 = (cy - blade_r - 1.0).floor() as i32;
    let y1 = (cy + blade_r + 1.0).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= dot_r {
                blend_pixel(img, x, y, fg);
            } else if dist <= hole_r {
                blend_pixel(img, x, y, bg);
            } else if dist <= blade_r {
                let mut deg = dy.atan2(dx).to_degrees();
                if deg < 0.0 {
                    deg += 360.0;
                }
                if (60.0..120.0).contains(&deg) || (180.0..240.0).contains(&deg) || (300.0..360.0).contains(&deg) {
                    blend_pixel(img, x, y, fg);
                }
            }
        }
    }
}

fn draw_thick_line(img: &mut RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: [u8; 4]) {
    let dist = (x1 - x0).hypot(y1 - y0);
    let steps = (dist * 1.5).ceil().max(1.0) as usize;
    let rad = (width * 0.5).max(0.5);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        draw_circle_rgba(img, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, rad, col);
    }
}

fn draw_triangle_rgba(img: &mut RgbaImage, a: (f32, f32), b: (f32, f32), c: (f32, f32), col: [u8; 4]) {
    let min_x = a.0.min(b.0).min(c.0).floor() as i32;
    let max_x = a.0.max(b.0).max(c.0).ceil() as i32;
    let min_y = a.1.min(b.1).min(c.1).floor() as i32;
    let max_y = a.1.max(b.1).max(c.1).ceil() as i32;
    let edge = |p0: (f32, f32), p1: (f32, f32), px: f32, py: f32| -> f32 {
        (px - p0.0) * (p1.1 - p0.1) - (py - p0.1) * (p1.0 - p0.0)
    };
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let e0 = edge(a, b, px, py);
            let e1 = edge(b, c, px, py);
            let e2 = edge(c, a, px, py);
            if (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0) {
                blend_pixel(img, x, y, col);
            }
        }
    }
}

pub fn load_system_ttf() -> Option<ab_glyph::FontVec> {
    let win_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let cands = [
        format!(r"{}\Fonts\segoeuib.ttf", win_dir),
        format!(r"{}\Fonts\segoeui.ttf", win_dir),
        format!(r"{}\Fonts\arial.ttf", win_dir),
    ];
    for c in cands {
        if let Ok(bytes) = std::fs::read(&c) {
            if let Ok(f) = ab_glyph::FontVec::try_from_vec(bytes) {
                return Some(f);
            }
        }
    }
    None
}

fn draw_text_centered(
    img: &mut RgbaImage,
    font: &ab_glyph::FontVec,
    px_scale: f32,
    cx: f32,
    cy: f32,
    text: &str,
    col: [u8; 4],
) {
    use ab_glyph::{Font, ScaleFont};
    let scaled = font.as_scaled(px_scale);
    let mut width = 0.0f32;
    let mut prev: Option<ab_glyph::GlyphId> = None;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(p) = prev {
            width += scaled.kern(p, gid);
        }
        width += scaled.h_advance(gid);
        prev = Some(gid);
    }
    let mut x = cx - width * 0.5;
    let baseline_y = cy + scaled.ascent() * 0.35;
    let mut prev_g: Option<ab_glyph::GlyphId> = None;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(p) = prev_g {
            x += scaled.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(px_scale, ab_glyph::point(x, baseline_y));
        if let Some(q) = font.outline_glyph(glyph) {
            let bb = q.px_bounds();
            q.draw(|gx, gy, cov| {
                let a = (cov * col[3] as f32).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    blend_pixel(img, bb.min.x as i32 + gx as i32, bb.min.y as i32 + gy as i32, [col[0], col[1], col[2], a]);
                }
            });
        }
        x += scaled.h_advance(gid);
        prev_g = Some(gid);
    }
}

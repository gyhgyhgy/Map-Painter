use ahash::{AHashMap, AHashSet};
use std::time::Instant;

use crate::color::rgb_to_u32;
use crate::map_data::{MapData, NukeCrater};

pub struct WarCouncilState {
    pub open: bool,
    pub target_cid: String, // "AUTO" or cid
    pub style: String,      // "annex" or "stripes"
    pub restrict_to_target: bool,
    pub provinces_per_step: usize,
    pub max_provinces: usize,
    pub corridor_width: f32,
    pub speed_ms: u64,
    pub placing_points: bool,
    pub waypoints: Vec<(i32, i32)>,

    pub anim_active: bool,
    pub anim_paused: bool,
    pub anim_frames: Vec<Vec<String>>,
    pub anim_cur_frame: usize,
    pub touched_pids: AHashSet<String>,
    pub last_step_time: Instant,
    pub battle_icon_pos: Option<(i32, i32)>,
    pub status_text: String,

    pub initial_ownership: Option<AHashMap<String, String>>,
    pub initial_border_entity: Option<AHashMap<String, String>>,
    pub initial_original_ownership: Option<AHashMap<String, String>>,
    pub initial_occupations: Option<AHashMap<String, String>>,
}

impl Default for WarCouncilState {
    fn default() -> Self {
        Self {
            open: false,
            target_cid: "AUTO".to_string(),
            style: "stripes".to_string(),
            restrict_to_target: true,
            provinces_per_step: 2,
            max_provinces: 0,
            corridor_width: 65.0,
            speed_ms: 45,
            placing_points: false,
            waypoints: Vec::new(),
            anim_active: false,
            anim_paused: false,
            anim_frames: Vec::new(),
            anim_cur_frame: 0,
            touched_pids: AHashSet::new(),
            last_step_time: Instant::now(),
            battle_icon_pos: None,
            status_text: "Поставьте точки на карте и нажмите СТАРТ.".to_string(),
            initial_ownership: None,
            initial_border_entity: None,
            initial_original_ownership: None,
            initial_occupations: None,
        }
    }
}

pub fn build_war_animation_frames(
    map_data: &MapData,
    sea_pids: &AHashSet<String>,
    active_cid: &str,
    waypoints: &[(i32, i32)],
    corridor_width: f32,
    target_cid_in: &str,
    restrict_to_target: bool,
    provinces_per_step: usize,
    max_provinces: usize,
) -> (Vec<Vec<String>>, String) {
    let mut target_cid = target_cid_in.to_string();
    if target_cid.is_empty() || target_cid == "AUTO" {
        for &(wx, wy) in waypoints {
            if wx >= 0 && wy >= 0 && (wx as usize) < map_data.width && (wy as usize) < map_data.height {
                let num_idx = map_data.prov_map_2d[wy as usize * map_data.width + wx as usize] as usize;
                if let Some(pid) = map_data.num_to_pid.get(num_idx) {
                    if sea_pids.contains(pid) {
                        continue;
                    }
                    if let Some(owner) = map_data.ownership.get(pid) {
                        if owner != active_cid && map_data.countries.contains_key(owner) {
                            target_cid = owner.clone();
                            break;
                        }
                    }
                }
            }
        }
    }

    let mut scored: Vec<(f32, String)> = Vec::new();
    if waypoints.len() == 1 {
        let (wx, wy) = (waypoints[0].0 as f32, waypoints[0].1 as f32);
        for (pid, pdata) in &map_data.provinces {
            if sea_pids.contains(pid) {
                continue;
            }
            let owner = map_data.ownership.get(pid).map(|s| s.as_str()).unwrap_or("");
            if owner == active_cid {
                continue;
            }
            if restrict_to_target && !target_cid.is_empty() && target_cid != "AUTO" && owner != target_cid {
                continue;
            }
            let dist = (pdata.center.0 as f32 - wx).hypot(pdata.center.1 as f32 - wy);
            if dist <= corridor_width * 1.5 {
                scored.push((dist, pid.clone()));
            }
        }
    } else if waypoints.len() >= 2 {
        let mut segs = Vec::with_capacity(waypoints.len() - 1);
        let mut cum = 0.0f32;
        for w in waypoints.windows(2) {
            let ax = w[0].0 as f32;
            let ay = w[0].1 as f32;
            let vx = w[1].0 as f32 - ax;
            let vy = w[1].1 as f32 - ay;
            let l = vx.hypot(vy).max(1e-6);
            segs.push((ax, ay, vx, vy, l, cum));
            cum += l;
        }
        for (pid, pdata) in &map_data.provinces {
            if sea_pids.contains(pid) {
                continue;
            }
            let owner = map_data.ownership.get(pid).map(|s| s.as_str()).unwrap_or("");
            if owner == active_cid {
                continue;
            }
            if restrict_to_target && !target_cid.is_empty() && target_cid != "AUTO" && owner != target_cid {
                continue;
            }
            let px = pdata.center.0 as f32;
            let py = pdata.center.1 as f32;
            let mut min_lat = f32::MAX;
            let mut best_prog = 0.0f32;
            for &(ax, ay, vx, vy, l, cum_l) in &segs {
                let proj = (((px - ax) * vx + (py - ay) * vy) / (l * l)).clamp(0.0, 1.0);
                let cx = ax + proj * vx;
                let cy = ay + proj * vy;
                let lat = (px - cx).hypot(py - cy);
                if lat < min_lat {
                    min_lat = lat;
                    best_prog = cum_l + proj * l;
                }
            }
            if min_lat <= corridor_width {
                scored.push((best_prog + min_lat * 0.35, pid.clone()));
            }
        }
    }

    scored.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if max_provinces > 0 && scored.len() > max_provinces {
        scored.truncate(max_provinces);
    }

    let step = provinces_per_step.max(1);
    let frames = scored
        .chunks(step)
        .map(|chunk| chunk.iter().map(|(_, p)| p.clone()).collect())
        .collect();
    (frames, target_cid)
}

#[derive(Clone, Debug)]
pub struct ActiveNukeAnim {
    pub phase: NukeAnimPhase,
    pub start_time: Instant,
    pub base_pos: (f32, f32),
    pub targets: Vec<(i32, i32)>,
    pub blast_radius: i32,
    pub radiation_radius: i32,
    pub wasteland_applied: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NukeAnimPhase {
    MissileFlight,
    Detonation,
}

pub struct NuclearStrikeState {
    pub open: bool,
    pub targeting_active: bool,
    pub use_waypoints: bool,
    pub anim_radiation: bool,
    pub blast_radius: i32,
    pub radiation_radius: i32,
    pub create_wasteland: bool,
    pub wasteland_radius: i32,
    pub wasteland_whole_region: bool,
    pub wasteland_max_provinces: i32,
    pub wasteland_name: String,
    pub wasteland_color: String,
    pub craters: Vec<NukeCrater>,
    pub waypoints: Vec<(i32, i32)>,
    pub active_anim: Option<ActiveNukeAnim>,
}

impl Default for NuclearStrikeState {
    fn default() -> Self {
        Self {
            open: false,
            targeting_active: false,
            use_waypoints: false,
            anim_radiation: true,
            blast_radius: 80,
            radiation_radius: 120,
            create_wasteland: true,
            wasteland_radius: 80,
            wasteland_whole_region: false,
            wasteland_max_provinces: 0,
            wasteland_name: "Пустошь".to_string(),
            wasteland_color: "#2A2D2B".to_string(),
            craters: Vec::new(),
            waypoints: Vec::new(),
            active_anim: None,
        }
    }
}

pub fn collect_nuke_wasteland_pids(
    map_data: &MapData,
    sea_pids: &AHashSet<String>,
    ox: i32,
    oy: i32,
    w_radius: i32,
    whole_region: bool,
    max_provinces: i32,
) -> Vec<String> {
    if map_data.provinces.is_empty() || map_data.prov_map_2d.is_empty() {
        return Vec::new();
    }
    let w = map_data.width as i32;
    let h = map_data.height as i32;
    let mut target_pids = AHashSet::new();

    if whole_region {
        if ox >= 0 && ox < w && oy >= 0 && oy < h {
            let num_idx = map_data.prov_map_2d[(oy * w + ox) as usize] as usize;
            if let Some(pid) = map_data.num_to_pid.get(num_idx) {
                if let Some(r_hex) = map_data.provinces.get(pid).map(|p| &p.region_color) {
                    if let Some(rpids) = map_data.region_provinces.get(r_hex) {
                        for p in rpids {
                            if !sea_pids.contains(p) {
                                target_pids.insert(p.clone());
                            }
                        }
                    }
                }
            }
        }
        if w_radius > 0 {
            let x0 = (ox - w_radius).max(0);
            let x1 = (ox + w_radius + 1).min(w);
            let y0 = (oy - w_radius).max(0);
            let y1 = (oy + w_radius + 1).min(h);
            let r2 = (w_radius as i64) * (w_radius as i64);
            let mut hit_nums = AHashSet::new();
            for y in y0..y1 {
                for x in x0..x1 {
                    let dx = (x - ox) as i64;
                    let dy = (y - oy) as i64;
                    if dx * dx + dy * dy <= r2 {
                        hit_nums.insert(map_data.prov_map_2d[(y * w + x) as usize] as usize);
                    }
                }
            }
            for ni in hit_nums {
                if let Some(pid) = map_data.num_to_pid.get(ni) {
                    if !sea_pids.contains(pid) {
                        if let Some(r_hex) = map_data.provinces.get(pid).map(|p| &p.region_color) {
                            if let Some(rpids) = map_data.region_provinces.get(r_hex) {
                                for p in rpids {
                                    if !sea_pids.contains(p) {
                                        target_pids.insert(p.clone());
                                    }
                                }
                            }
                        } else {
                            target_pids.insert(pid.clone());
                        }
                    }
                }
            }
        }
    } else {
        let x0 = (ox - w_radius).max(0);
        let x1 = (ox + w_radius + 1).min(w);
        let y0 = (oy - w_radius).max(0);
        let y1 = (oy + w_radius + 1).min(h);
        let r2 = (w_radius as i64) * (w_radius as i64);
        let mut hit_nums = AHashSet::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let dx = (x - ox) as i64;
                let dy = (y - oy) as i64;
                if dx * dx + dy * dy <= r2 {
                    hit_nums.insert(map_data.prov_map_2d[(y * w + x) as usize] as usize);
                }
            }
        }
        let mut found: Vec<(i64, String)> = Vec::new();
        for ni in hit_nums {
            if let Some(pid) = map_data.num_to_pid.get(ni) {
                if !sea_pids.contains(pid) {
                    let pc = map_data.provinces.get(pid).map(|p| p.center).unwrap_or((ox as u32, oy as u32));
                    let d2 = (pc.0 as i64 - ox as i64).pow(2) + (pc.1 as i64 - oy as i64).pow(2);
                    found.push((d2, pid.clone()));
                }
            }
        }
        found.sort_by_key(|&(d2, _)| d2);
        if max_provinces > 0 && found.len() > max_provinces as usize {
            found.truncate(max_provinces as usize);
        }
        for (_, pid) in found {
            target_pids.insert(pid);
        }
    }

    let raw: Vec<String> = target_pids.into_iter().collect();
    map_data.get_same_province_pieces(&raw, sea_pids)
}

pub struct CountryTemplatesState {
    pub open: bool,
    pub loaded_name: Option<String>,
    pub groups: AHashMap<u32, Vec<String>>, // template rgb u32 -> non-sea pids
    pub pid_to_tpl_rgb: AHashMap<String, u32>,
    pub mode: String, // "full" or "partial"
    pub release_all: bool,
    pub place_active: bool,
    pub template_counter: usize,
}

impl Default for CountryTemplatesState {
    fn default() -> Self {
        Self {
            open: false,
            loaded_name: None,
            groups: AHashMap::new(),
            pid_to_tpl_rgb: AHashMap::new(),
            mode: "full".to_string(),
            release_all: false,
            place_active: false,
            template_counter: 0,
        }
    }
}

impl CountryTemplatesState {
    pub fn load_template(
        &mut self,
        path: &std::path::Path,
        map_data: &MapData,
        sea_pids: &AHashSet<String>,
    ) -> Result<usize, String> {
        let w = map_data.width as u32;
        let h = map_data.height as u32;
        if w == 0 || h == 0 {
            return Err("Сначала загрузите карту!".to_string());
        }
        let img = image::open(path).map_err(|e| e.to_string())?.into_rgb8();
        let resized = if img.dimensions() != (w, h) {
            image::imageops::resize(&img, w, h, image::imageops::FilterType::Nearest)
        } else {
            img
        };

        self.groups.clear();
        self.pid_to_tpl_rgb.clear();
        for (pid, pdata) in &map_data.provinces {
            if sea_pids.contains(pid) {
                continue;
            }
            let (cx, cy) = pdata.center;
            if cx < w && cy < h {
                let px = resized.get_pixel(cx, cy);
                let col = rgb_to_u32([px[0], px[1], px[2]]);
                self.groups.entry(col).or_default().push(pid.clone());
                self.pid_to_tpl_rgb.insert(pid.clone(), col);
            }
        }
        self.loaded_name = path.file_name().and_then(|s| s.to_str()).map(String::from);
        Ok(self.groups.len())
    }
}

pub struct Vic3TribesState {
    pub open: bool,
    pub wasteland_hex: String,
    pub border_width: i32, // 1, 2, 3
    pub assign_mode: Option<bool>, // Some(true) = assign tribe, Some(false) = unassign tribe
}

impl Default for Vic3TribesState {
    fn default() -> Self {
        Self {
            open: false,
            wasteland_hex: "#C8C8C8".to_string(),
            border_width: 2,
            assign_mode: None,
        }
    }
}

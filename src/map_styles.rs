use ahash::AHashMap;
use image::{imageops::FilterType, DynamicImage, RgbImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

pub const CONFIG_FILENAME: &str = "styles_config.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GamePaths {
    pub vic2: Option<String>,
    pub hoi4: Option<String>,
}

impl Default for GamePaths {
    fn default() -> Self {
        Self { vic2: None, hoi4: None }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StylesConfigJson {
    #[serde(default)]
    pub game_paths: GamePaths,
    #[serde(default)]
    pub mod_paths: GamePaths,
    #[serde(default = "default_true")]
    pub use_mod_overlay: bool,
    #[serde(default)]
    pub last_steam_root: String,
    #[serde(default = "default_terrain_opacity")]
    pub terrain_opacity: f32,
    #[serde(default = "default_true")]
    pub hoi4_border_glow: bool,
    #[serde(default)]
    pub hoi4_glow_sync_border: bool,
    #[serde(default)]
    pub border_fx_no_coast: bool,
    #[serde(default = "default_true")]
    pub vic2_paper: bool,
    #[serde(default = "default_true")]
    pub show_water: bool,
    #[serde(default)]
    pub water_tint: bool,
    #[serde(default)]
    pub flip_y: bool,
}

fn default_true() -> bool {
    true
}
fn default_terrain_opacity() -> f32 {
    0.38
}

impl Default for StylesConfigJson {
    fn default() -> Self {
        Self {
            game_paths: GamePaths::default(),
            mod_paths: GamePaths::default(),
            use_mod_overlay: true,
            last_steam_root: String::new(),
            terrain_opacity: 0.38,
            hoi4_border_glow: true,
            hoi4_glow_sync_border: false,
            border_fx_no_coast: false,
            vic2_paper: true,
            show_water: true,
            water_tint: false,
            flip_y: false,
        }
    }
}

pub fn get_default_search_roots() -> Vec<PathBuf> {
    let candidates = [
        r"C:\Program Files (x86)\Steam\steamapps\common",
        r"C:\Program Files\Steam\steamapps\common",
        r"D:\SteamLibrary\steamapps\common",
        r"E:\SteamLibrary\steamapps\common",
        r"F:\SteamLibrary\steamapps\common",
        r"D:\Steam\steamapps\common",
        r"E:\Steam\steamapps\common",
    ];
    candidates
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect()
}

fn classify_game_dir(folder: &Path) -> Option<&'static str> {
    let mut base_folder = folder.to_path_buf();
    let mut terrain_dir = folder.join("map").join("terrain");
    if !terrain_dir.is_dir() {
        if folder.file_name().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("terrain")).unwrap_or(false)
            && folder.is_dir()
        {
            terrain_dir = folder.to_path_buf();
            if let Some(p2) = folder.parent().and_then(|p| p.parent()) {
                base_folder = p2.to_path_buf();
            }
        } else {
            return None;
        }
    }

    let entries = std::fs::read_dir(&terrain_dir).ok()?;
    let mut files_lower = Vec::new();
    for e in entries.flatten() {
        if let Some(name) = e.file_name().to_str() {
            files_lower.push(name.to_lowercase());
        }
    }

    let has_hoi4_normal = files_lower.iter().any(|f| f == "world_normal.bmp" || f == "world_normal_0.bmp");
    let has_hoi4_cmap = files_lower.iter().any(|f| f.contains("colormap_rgb_cityemissivemask") || f.contains("colormap_water_0"));
    let has_hoi4_exe = base_folder.join("hoi4.exe").is_file();

    if has_hoi4_normal || has_hoi4_cmap || has_hoi4_exe {
        return Some("hoi4");
    }

    let has_vic2_overlay = files_lower.iter().any(|f| f.contains("overlay_tile"));
    let has_vic2_water = files_lower.iter().any(|f| f.contains("colormap_water"));
    let has_vic2_cmap = files_lower.iter().any(|f| f.contains("colormap"));
    let has_vic2_exe = base_folder.join("v2game.exe").is_file() || base_folder.join("victoria2.exe").is_file();

    if has_vic2_exe || (has_vic2_overlay && (has_vic2_water || has_vic2_cmap)) {
        return Some("vic2");
    }
    None
}

pub fn scan_steam_for_games(root_path: Option<&Path>, max_depth: usize) -> GamePaths {
    let mut found = GamePaths::default();
    let roots: Vec<PathBuf> = match root_path {
        Some(p) if p.is_dir() => vec![p.to_path_buf()],
        _ => get_default_search_roots(),
    };
    if roots.is_empty() {
        return found;
    }

    let skip_dirs = [
        "shadercache", "workshop", "downloading", "temp",
        "depotcache", "music", "sound", "gfx", "localisation",
        "history", "events", "decisions", "common", ".git",
    ];

    let mut visited: HashSet<PathBuf> = HashSet::new();
    for base_root in roots {
        if let Some(g) = classify_game_dir(&base_root) {
            if g == "vic2" && found.vic2.is_none() {
                found.vic2 = Some(base_root.to_string_lossy().to_string());
            } else if g == "hoi4" && found.hoi4.is_none() {
                found.hoi4 = Some(base_root.to_string_lossy().to_string());
            }
            if found.vic2.is_some() && found.hoi4.is_some() {
                return found;
            }
        }

        let steam_common = base_root.join("steamapps").join("common");
        let start_dir = if steam_common.is_dir() { steam_common } else { base_root };

        let mut stack: Vec<(PathBuf, usize)> = vec![(start_dir, 0)];
        while let Some((cur, depth)) = stack.pop() {
            if !visited.insert(cur.clone()) || depth > max_depth {
                continue;
            }
            if let Some(g) = classify_game_dir(&cur) {
                if g == "vic2" && found.vic2.is_none() {
                    found.vic2 = Some(cur.to_string_lossy().to_string());
                } else if g == "hoi4" && found.hoi4.is_none() {
                    found.hoi4 = Some(cur.to_string_lossy().to_string());
                }
                if found.vic2.is_some() && found.hoi4.is_some() {
                    return found;
                }
                continue;
            }
            if let Ok(rd) = std::fs::read_dir(&cur) {
                for entry in rd.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                            let low = name.to_lowercase();
                            if skip_dirs.iter().any(|&s| s == low) {
                                continue;
                            }
                            stack.push((path, depth + 1));
                        }
                    }
                }
            }
        }
    }
    found
}

fn find_file_case_insensitive(directory: &Path, candidates: &[&str]) -> Option<PathBuf> {
    if !directory.is_dir() {
        return None;
    }
    let rd = std::fs::read_dir(directory).ok()?;
    let mut lower_map: AHashMap<String, PathBuf> = AHashMap::new();
    for entry in rd.flatten() {
        if let Some(name) = entry.file_name().to_str() {
            lower_map.insert(name.to_lowercase(), entry.path());
        }
    }
    for cand in candidates {
        if let Some(p) = lower_map.get(&cand.to_lowercase()) {
            return Some(p.clone());
        }
    }
    None
}

pub fn load_dynamic_image_any(path: &Path) -> Result<DynamicImage, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    if ext == "dds" {
        let f = File::open(path).map_err(|e| format!("DDS open error: {}", e))?;
        let mut reader = BufReader::new(f);
        let dds = ddsfile::Dds::read(&mut reader).map_err(|e| format!("DDS parse error: {}", e))?;
        let rgba = image_dds::image_from_dds(&dds, 0).map_err(|e| format!("DDS decode error: {}", e))?;
        Ok(DynamicImage::ImageRgba8(rgba))
    } else {
        image::open(path).map_err(|e| format!("Image open error {:?}: {}", path, e))
    }
}

pub fn build_overlay_lut(strength: f32) -> Vec<u8> {
    let mut lut = vec![0u8; 256 * 256];
    for a in 0..256usize {
        for b in 0..256usize {
            let over = if a < 128 {
                (2 * a * b) / 255
            } else {
                255 - (2 * (255 - a) * (255 - b)) / 255
            };
            let val = ((1.0 - strength) * a as f32 + strength * over as f32).round().clamp(0.0, 255.0) as u8;
            lut[a * 256 + b] = val;
        }
    }
    lut
}

#[derive(Clone, Debug, Default)]
pub struct StyleAssetInfo {
    pub water: Option<(String, &'static str)>,
    pub land: Option<(String, &'static str)>,
    pub relief: Option<(String, &'static str)>,
    pub rivers: Option<(String, &'static str)>,
    pub paper: Option<(String, &'static str)>,
}

pub struct MapStyleEngine {
    pub config_dir: PathBuf,
    pub style_mode: String, // "none", "vic2", "hoi4"
    pub game_paths: GamePaths,
    pub mod_paths: GamePaths,
    pub use_mod_overlay: bool,
    pub last_steam_root: String,

    pub terrain_opacity: f32,
    pub hoi4_border_glow: bool,
    pub hoi4_glow_sync_border: bool,
    pub border_fx_no_coast: bool,
    pub vic2_paper: bool,
    pub show_water: bool,
    pub water_tint: bool,
    pub flip_y: bool,

    pub baked_key: Option<(String, Option<String>, Option<String>, usize, usize, bool)>,
    pub baked_water: Option<Vec<u8>>,        // H * W * 3
    pub baked_water_luma: Option<Vec<u16>>,  // H * W
    pub baked_land: Option<Vec<u8>>,         // H * W * 3
    pub baked_relief: Option<Vec<u16>>,      // H * W
    pub baked_paper: Option<Vec<u8>>,        // H * W
    pub baked_rivers: Option<Vec<bool>>,     // H * W

    pub baked_land_scaled: Option<Vec<u8>>,
    pub baked_land_alpha: i32,
    pub cached_coast_mask: Option<Vec<bool>>,
    pub cached_coast_dims: (usize, usize),
    pub cached_tinted_water: Option<Vec<u8>>,
    pub cached_tinted_water_col: Option<[u8; 3]>,
    pub overlay_lut: Vec<u8>,
}

impl MapStyleEngine {
    pub fn new(config_dir: PathBuf) -> Self {
        let mut engine = Self {
            config_dir,
            style_mode: "none".to_string(),
            game_paths: GamePaths::default(),
            mod_paths: GamePaths::default(),
            use_mod_overlay: true,
            last_steam_root: String::new(),
            terrain_opacity: 0.38,
            hoi4_border_glow: true,
            hoi4_glow_sync_border: false,
            border_fx_no_coast: false,
            vic2_paper: true,
            show_water: true,
            water_tint: false,
            flip_y: false,
            baked_key: None,
            baked_water: None,
            baked_water_luma: None,
            baked_land: None,
            baked_relief: None,
            baked_paper: None,
            baked_rivers: None,
            baked_land_scaled: None,
            baked_land_alpha: -1,
            cached_coast_mask: None,
            cached_coast_dims: (0, 0),
            cached_tinted_water: None,
            cached_tinted_water_col: None,
            overlay_lut: build_overlay_lut(0.68),
        };
        engine.load_config();
        engine
    }

    pub fn config_path(&self) -> PathBuf {
        self.config_dir.join(CONFIG_FILENAME)
    }

    pub fn load_config(&mut self) {
        let p = self.config_path();
        if let Ok(text) = std::fs::read_to_string(&p) {
            if let Ok(cfg) = serde_json::from_str::<StylesConfigJson>(&text) {
                if let Some(v) = cfg.game_paths.vic2 {
                    if Path::new(&v).is_dir() {
                        self.game_paths.vic2 = Some(v);
                    }
                }
                if let Some(h) = cfg.game_paths.hoi4 {
                    if Path::new(&h).is_dir() {
                        self.game_paths.hoi4 = Some(h);
                    }
                }
                if let Some(v) = cfg.mod_paths.vic2 {
                    if Path::new(&v).is_dir() {
                        self.mod_paths.vic2 = Some(v);
                    }
                }
                if let Some(h) = cfg.mod_paths.hoi4 {
                    if Path::new(&h).is_dir() {
                        self.mod_paths.hoi4 = Some(h);
                    }
                }
                self.use_mod_overlay = cfg.use_mod_overlay;
                self.last_steam_root = cfg.last_steam_root;
                self.terrain_opacity = cfg.terrain_opacity.clamp(0.0, 0.85);
                self.hoi4_border_glow = cfg.hoi4_border_glow;
                self.hoi4_glow_sync_border = cfg.hoi4_glow_sync_border;
                self.border_fx_no_coast = cfg.border_fx_no_coast;
                self.vic2_paper = cfg.vic2_paper;
                self.show_water = cfg.show_water;
                self.water_tint = cfg.water_tint;
                self.flip_y = cfg.flip_y;
            }
        }
    }

    pub fn save_config(&self) {
        let cfg = StylesConfigJson {
            game_paths: self.game_paths.clone(),
            mod_paths: self.mod_paths.clone(),
            use_mod_overlay: self.use_mod_overlay,
            last_steam_root: self.last_steam_root.clone(),
            terrain_opacity: self.terrain_opacity,
            hoi4_border_glow: self.hoi4_border_glow,
            hoi4_glow_sync_border: self.hoi4_glow_sync_border,
            border_fx_no_coast: self.border_fx_no_coast,
            vic2_paper: self.vic2_paper,
            show_water: self.show_water,
            water_tint: self.water_tint,
            flip_y: self.flip_y,
        };
        if let Ok(json) = serde_json::to_string_pretty(&cfg) {
            let _ = std::fs::write(self.config_path(), json);
        }
    }

    pub fn get_game_path(&self, mode: &str) -> Option<&str> {
        match mode {
            "vic2" => self.game_paths.vic2.as_deref(),
            "hoi4" => self.game_paths.hoi4.as_deref(),
            _ => None,
        }
    }

    pub fn get_mod_path(&self, mode: &str) -> Option<&str> {
        match mode {
            "vic2" => self.mod_paths.vic2.as_deref(),
            "hoi4" => self.mod_paths.hoi4.as_deref(),
            _ => None,
        }
    }

    fn resolve_dirs(root: Option<&str>) -> (Option<PathBuf>, Option<PathBuf>) {
        let Some(r) = root else { return (None, None); };
        let rp = Path::new(r);
        if !rp.is_dir() {
            return (None, None);
        }
        let m_d = rp.join("map");
        let mut t_d = m_d.join("terrain");
        if !t_d.is_dir() {
            t_d = rp.to_path_buf();
        }
        (Some(m_d), Some(t_d))
    }

    pub fn find_mod_first_with_source(&self, mode: &str, candidates: &[&str], in_map_root: bool) -> Option<(PathBuf, &'static str)> {
        let game_dir = self.get_game_path(mode).filter(|p| Path::new(p).is_dir());
        let mod_dir = if self.use_mod_overlay {
            self.get_mod_path(mode).filter(|p| Path::new(p).is_dir())
        } else {
            None
        };
        let (map_dir, terrain_dir) = Self::resolve_dirs(game_dir);
        let (mod_map_dir, mod_terrain_dir) = Self::resolve_dirs(mod_dir);

        if let Some(m_root) = mod_dir {
            let mut dirs = Vec::new();
            if in_map_root {
                if let Some(d) = &mod_map_dir { dirs.push(d.clone()); }
                dirs.push(PathBuf::from(m_root));
            } else if let Some(d) = &mod_terrain_dir {
                dirs.push(d.clone());
            }
            for d in dirs {
                if let Some(fp) = find_file_case_insensitive(&d, candidates) {
                    return Some((fp, "mod"));
                }
            }
        }
        if let Some(g_root) = game_dir {
            let mut dirs = Vec::new();
            if in_map_root {
                if let Some(d) = &map_dir { dirs.push(d.clone()); }
                dirs.push(PathBuf::from(g_root));
            } else if let Some(d) = &terrain_dir {
                dirs.push(d.clone());
            }
            for d in dirs {
                if let Some(fp) = find_file_case_insensitive(&d, candidates) {
                    return Some((fp, "game"));
                }
            }
        }
        None
    }

    pub fn inspect_style_assets(&self, mode: &str) -> StyleAssetInfo {
        if mode != "vic2" && mode != "hoi4" {
            return StyleAssetInfo::default();
        }
        let water_cands = [
            "colormap_water_0.dds", "colormap_water_0.png", "colormap_water.dds", "colormap_water.png",
            "colormap_water.bmp", "water.dds", "water.png",
        ];
        let land_cands = [
            "colormap_rgb_cityemissivemask_a.dds", "colormap_rgb_cityemissivemask_a.png", "colormap.dds",
            "colormap_0.dds", "colormap.png", "colormap.bmp",
        ];
        let normal_cands = ["world_normal.bmp", "world_normal_0.bmp", "world_normal.png"];
        let height_cands = ["heightmap.bmp", "heightmap.png"];
        let rivers_cands = ["rivers.bmp", "rivers.png"];
        let paper_cands = [
            "map_overlay_tile.dds", "map_overlay_tile.tga", "map_overlay_tile.png",
            "overlay_tile.dds", "overlay_tile.tga", "overlay_tile.png", "overlay_tile.bmp",
            "paper.dds", "paper.png",
        ];

        let water = self.find_mod_first_with_source(mode, &water_cands, false)
            .map(|(p, s)| (p.to_string_lossy().to_string(), s));
        let land = self.find_mod_first_with_source(mode, &land_cands, false)
            .map(|(p, s)| (p.to_string_lossy().to_string(), s));
        let relief = self.find_mod_first_with_source(mode, &normal_cands, false)
            .or_else(|| self.find_mod_first_with_source(mode, &height_cands, true))
            .map(|(p, s)| (p.to_string_lossy().to_string(), s));
        let rivers = self.find_mod_first_with_source(mode, &rivers_cands, true)
            .map(|(p, s)| (p.to_string_lossy().to_string(), s));
        let paper = self.find_mod_first_with_source(mode, &paper_cands, false)
            .or_else(|| self.find_mod_first_with_source(mode, &paper_cands, true))
            .map(|(p, s)| (p.to_string_lossy().to_string(), s));

        StyleAssetInfo { water, land, relief, rivers, paper }
    }

    pub fn invalidate_bake(&mut self) {
        self.baked_key = None;
        self.baked_water = None;
        self.baked_water_luma = None;
        self.baked_land = None;
        self.baked_relief = None;
        self.baked_paper = None;
        self.baked_rivers = None;
        self.baked_land_scaled = None;
        self.baked_land_alpha = -1;
        self.cached_coast_mask = None;
        self.cached_tinted_water = None;
        self.cached_tinted_water_col = None;
    }

    fn load_image_stretched_rgb(&self, path: &Path, w: usize, h: usize) -> Result<Vec<u8>, String> {
        let mut dyn_img = load_dynamic_image_any(path)?;
        if self.flip_y {
            dyn_img = dyn_img.flipv();
        }
        let rgb = dyn_img.to_rgb8();
        let resized = if rgb.dimensions() != (w as u32, h as u32) {
            image::imageops::resize(&rgb, w as u32, h as u32, FilterType::Triangle)
        } else {
            rgb
        };
        Ok(resized.into_raw())
    }

    fn load_image_stretched_luma(&self, path: &Path, w: usize, h: usize) -> Result<Vec<u8>, String> {
        let mut dyn_img = load_dynamic_image_any(path)?;
        if self.flip_y {
            dyn_img = dyn_img.flipv();
        }
        let luma = dyn_img.to_luma8();
        let resized = if luma.dimensions() != (w as u32, h as u32) {
            image::imageops::resize(&luma, w as u32, h as u32, FilterType::Triangle)
        } else {
            luma
        };
        Ok(resized.into_raw())
    }

    fn load_image_tiled_luma(&self, path: &Path, w: usize, h: usize) -> Result<Vec<u8>, String> {
        let mut dyn_img = load_dynamic_image_any(path)?;
        if self.flip_y {
            dyn_img = dyn_img.flipv();
        }
        let luma = dyn_img.to_luma8();
        let tw = luma.width() as usize;
        let th = luma.height() as usize;
        if tw == 0 || th == 0 {
            return Err("Empty paper tile".to_string());
        }
        let mut tile = luma.into_raw();
        let n = tile.len() as f64;
        let mean = tile.iter().map(|&v| v as f64).sum::<f64>() / n;
        let var = tile.iter().map(|&v| { let d = v as f64 - mean; d * d }).sum::<f64>() / n;
        if var.sqrt() < 18.0 {
            for px in &mut tile {
                let v = ((*px as f64 - mean) * 2.0 + 128.0).round().clamp(0.0, 255.0) as u8;
                *px = v;
            }
        }
        let mut out = vec![0u8; w * h];
        out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let ty = y % th;
            let trow = &tile[ty * tw..(ty + 1) * tw];
            for x in 0..w {
                row[x] = trow[x % tw];
            }
        });
        Ok(out)
    }

    pub fn ensure_baked(&mut self, w: usize, h: usize) -> bool {
        if self.style_mode == "none" || w == 0 || h == 0 {
            return false;
        }
        let game_dir = self.get_game_path(&self.style_mode).filter(|p| Path::new(p).is_dir()).map(String::from);
        let mod_dir = if self.use_mod_overlay {
            self.get_mod_path(&self.style_mode).filter(|p| Path::new(p).is_dir()).map(String::from)
        } else {
            None
        };
        if game_dir.is_none() && mod_dir.is_none() {
            return false;
        }

        let key = (self.style_mode.clone(), game_dir.clone(), mod_dir.clone(), w, h, self.flip_y);
        if self.baked_key.as_ref() == Some(&key) && self.baked_land.is_some() {
            return true;
        }

        self.baked_land_scaled = None;
        self.baked_land_alpha = -1;
        self.cached_coast_mask = None;
        self.cached_tinted_water = None;
        self.cached_tinted_water_col = None;

        let mode = self.style_mode.clone();

        // 1. Water
        let water_cands = [
            "colormap_water_0.dds", "colormap_water_0.png", "colormap_water.dds", "colormap_water.png",
            "colormap_water.bmp", "water.dds", "water.png",
        ];
        if let Some((w_fp, _)) = self.find_mod_first_with_source(&mode, &water_cands, false) {
            if let Ok(bw) = self.load_image_stretched_rgb(&w_fp, w, h) {
                let n = w * h;
                let mut luma = Vec::with_capacity(n);
                let mut sum_luma = 0u64;
                for c in bw.chunks_exact(3) {
                    let l = ((c[0] as u32 * 77 + c[1] as u32 * 150 + c[2] as u32 * 29) >> 8) as u16;
                    sum_luma += l as u64;
                    luma.push(l);
                }
                let mean_luma = (sum_luma as f32 / n.max(1) as f32).max(24.0);
                let scale_luma = 256.0 / mean_luma;
                let norm_luma: Vec<u16> = luma
                    .into_iter()
                    .map(|l| ((l as f32 * scale_luma).clamp(95.0, 380.0)) as u16)
                    .collect();
                self.baked_water = Some(bw);
                self.baked_water_luma = Some(norm_luma);
            } else {
                self.baked_water = None;
                self.baked_water_luma = None;
            }
        } else {
            self.baked_water = None;
            self.baked_water_luma = None;
        }

        // 2. Land
        let land_cands = [
            "colormap_rgb_cityemissivemask_a.dds", "colormap_rgb_cityemissivemask_a.png", "colormap.dds",
            "colormap_0.dds", "colormap.png", "colormap.bmp",
        ];
        let land = self
            .find_mod_first_with_source(&mode, &land_cands, false)
            .and_then(|(fp, _)| self.load_image_stretched_rgb(&fp, w, h).ok())
            .unwrap_or_else(|| vec![160u8; w * h * 3]);
        self.baked_land = Some(land);

        // 3. Relief (world_normal or heightmap)
        let normal_cands = ["world_normal.bmp", "world_normal_0.bmp", "world_normal.png"];
        let height_cands = ["heightmap.bmp", "heightmap.png"];
        let mut relief_opt: Option<Vec<u16>> = None;
        if let Some((n_fp, _)) = self.find_mod_first_with_source(&mode, &normal_cands, false) {
            if let Ok(n_u8) = self.load_image_stretched_rgb(&n_fp, w, h) {
                let rel: Vec<u16> = n_u8
                    .par_chunks_exact(3)
                    .map(|c| {
                        let nx = (c[0] as f32 - 128.0) / 128.0;
                        let ny = (c[1] as f32 - 128.0) / 128.0;
                        let nz = (c[2] as f32 - 128.0) / 128.0;
                        let dot = (nx * (-0.65) + ny * (-0.55) + nz * 0.72).clamp(0.0, 1.35);
                        (148.0 + dot * 108.0).clamp(130.0, 255.0) as u16
                    })
                    .collect();
                relief_opt = Some(rel);
            }
        } else if let Some((h_fp, _)) = self.find_mod_first_with_source(&mode, &height_cands, true) {
            if let Ok(h_u8) = self.load_image_stretched_luma(&h_fp, w, h) {
                let mut rel = vec![245u16; w * h];
                rel.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
                    let y0 = y.saturating_sub(1);
                    let y1 = (y + 1).min(h - 1);
                    let dy = if y == 0 || y + 1 >= h { 1.0 } else { 2.0 };
                    for x in 0..w {
                        let x0 = x.saturating_sub(1);
                        let x1 = (x + 1).min(w - 1);
                        let dx = if x == 0 || x + 1 >= w { 1.0 } else { 2.0 };
                        let gx = (h_u8[y * w + x1] as f32 - h_u8[y * w + x0] as f32) / dx;
                        let gy = (h_u8[y1 * w + x] as f32 - h_u8[y0 * w + x] as f32) / dy;
                        let nx = -gx * 0.18;
                        let ny = -gy * 0.18;
                        let nz = 1.0f32;
                        let norm = (nx * nx + ny * ny + nz * nz).sqrt();
                        let dot = ((nx * (-0.65) + ny * (-0.55) + nz * 0.72) / norm).clamp(0.0, 1.35);
                        row[x] = (155.0 + dot * 100.0).clamp(135.0, 255.0) as u16;
                    }
                });
                relief_opt = Some(rel);
            }
        }
        self.baked_relief = Some(relief_opt.unwrap_or_else(|| vec![245u16; w * h]));

        // 4. Rivers
        let rivers_cands = ["rivers.bmp", "rivers.png"];
        if let Some((r_fp, _)) = self.find_mod_first_with_source(&mode, &rivers_cands, true) {
            if let Ok(mut dyn_r) = load_dynamic_image_any(&r_fp) {
                if self.flip_y {
                    dyn_r = dyn_r.flipv();
                }
                let r_rgb = dyn_r.to_rgb8();
                let resized = if r_rgb.dimensions() != (w as u32, h as u32) {
                    image::imageops::resize(&r_rgb, w as u32, h as u32, FilterType::Nearest)
                } else {
                    r_rgb
                };
                let raw = resized.into_raw();
                let rivers: Vec<bool> = raw
                    .par_chunks_exact(3)
                    .map(|c| {
                        let is_white = c[0] > 240 && c[1] > 240 && c[2] > 240;
                        let is_magenta = c[0] > 230 && c[1] < 25 && c[2] > 230;
                        !is_white && !is_magenta
                    })
                    .collect();
                self.baked_rivers = Some(rivers);
            } else {
                self.baked_rivers = None;
            }
        } else {
            self.baked_rivers = None;
        }

        // 5. Paper
        let paper_cands = [
            "map_overlay_tile.dds", "map_overlay_tile.tga", "map_overlay_tile.png",
            "overlay_tile.dds", "overlay_tile.tga", "overlay_tile.png", "overlay_tile.bmp",
            "paper.dds", "paper.png",
        ];
        if let Some((p_fp, _)) = self
            .find_mod_first_with_source(&mode, &paper_cands, false)
            .or_else(|| self.find_mod_first_with_source(&mode, &paper_cands, true))
        {
            self.baked_paper = self.load_image_tiled_luma(&p_fp, w, h).ok();
        } else {
            self.baked_paper = None;
        }

        self.baked_key = Some(key);
        true
    }

    pub fn apply_style_to_buffer(
        &mut self,
        buf_rgb: &mut [u8],
        active_arr: &[u8],
        sea_mask_full: Option<&[bool]>,
        ext_border_indices: &[i32],
        w_full: usize,
        h_full: usize,
        bbox: Option<[usize; 4]>, // [mx0, my0, mx1, my1]
        fast_mode: bool,
        border_color_rgb: [u8; 3],
        sea_color_rgb: Option<[u8; 3]>,
    ) {
        if self.style_mode == "none" || self.baked_land.is_none() {
            return;
        }
        let t_alpha = ((self.terrain_opacity.clamp(0.0, 0.85) * 256.0).round() as u32).min(256);
        let p_alpha = 256 - t_alpha;

        let baked_land = self.baked_land.as_ref().unwrap();
        if self.baked_land_scaled.is_none() || self.baked_land_alpha != t_alpha as i32 || self.baked_land_scaled.as_ref().map(|v| v.len()) != Some(baked_land.len()) {
            let scaled: Vec<u8> = baked_land
                .par_iter()
                .map(|&v| ((v as u32 * t_alpha) >> 8) as u8)
                .collect();
            self.baked_land_scaled = Some(scaled);
            self.baked_land_alpha = t_alpha as i32;
        }

        let [mx0, my0, mx1, my1] = bbox.unwrap_or([0, 0, w_full, h_full]);
        let sub_w = mx1 - mx0;
        let sub_h = my1 - my0;
        if sub_w == 0 || sub_h == 0 {
            return;
        }

        // Precompute full coast mask if needed
        if !self.border_fx_no_coast {
            if let Some(sm) = sea_mask_full {
                if self.cached_coast_mask.is_none() || self.cached_coast_dims != (w_full, h_full) {
                    let mut coast = vec![false; w_full * h_full];
                    coast.par_chunks_mut(w_full).enumerate().for_each(|(y, row)| {
                        for x in 0..w_full {
                            let idx = y * w_full + x;
                            if sm[idx] { continue; }
                            let touches_sea = (x > 0 && sm[idx - 1])
                                || (x + 1 < w_full && sm[idx + 1])
                                || (y > 0 && sm[idx - w_full])
                                || (y + 1 < h_full && sm[idx + w_full]);
                            row[x] = touches_sea;
                        }
                    });
                    self.cached_coast_mask = Some(coast);
                    self.cached_coast_dims = (w_full, h_full);
                }
            }
        }

        // Precompute tinted water if needed
        if self.show_water && self.water_tint {
            if let (Some(scol), Some(wluma)) = (sea_color_rgb, self.baked_water_luma.as_ref()) {
                if self.cached_tinted_water.is_none() || self.cached_tinted_water_col != Some(scol) {
                    let mut tw = vec![0u8; w_full * h_full * 3];
                    tw.par_chunks_exact_mut(3).enumerate().for_each(|(i, out)| {
                        let l = wluma[i] as u32;
                        out[0] = ((scol[0] as u32 * l) >> 8).min(255) as u8;
                        out[1] = ((scol[1] as u32 * l) >> 8).min(255) as u8;
                        out[2] = ((scol[2] as u32 * l) >> 8).min(255) as u8;
                    });
                    self.cached_tinted_water = Some(tw);
                    self.cached_tinted_water_col = Some(scol);
                }
            }
        }

        // Save original sea pixels if show_water == false
        let orig_sea_px: Option<Vec<[u8; 3]>> = if !self.show_water {
            sea_mask_full.map(|sm| {
                let mut saved = Vec::new();
                for sy in 0..sub_h {
                    let fy = my0 + sy;
                    for sx in 0..sub_w {
                        let fx = mx0 + sx;
                        if sm[fy * w_full + fx] {
                            let b = (sy * sub_w + sx) * 3;
                            saved.push([buf_rgb[b], buf_rgb[b + 1], buf_rgb[b + 2]]);
                        }
                    }
                }
                saved
            })
        } else {
            None
        };

        let land_scaled = self.baked_land_scaled.as_ref().unwrap();
        let relief = self.baked_relief.as_ref().unwrap();

        // 1. Blend land + political colors into u16 work buffer
        let mut blended = vec![0u16; sub_w * sub_h * 3];
        blended.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, row)| {
            let fy = my0 + sy;
            let src_row = &buf_rgb[sy * sub_w * 3..(sy + 1) * sub_w * 3];
            let l_row = &land_scaled[(fy * w_full + mx0) * 3..(fy * w_full + mx1) * 3];
            for i in 0..(sub_w * 3) {
                row[i] = ((src_row[i] as u32 * p_alpha) >> 8) as u16 + l_row[i] as u16;
            }
        });

        // 2. HOI4 inner border glow
        if self.style_mode == "hoi4" && self.hoi4_border_glow && sub_w >= 3 && sub_h >= 3 {
            let mut glow_seed = vec![0u8; sub_w * sub_h];
            let mut has_seeds = false;

            if !ext_border_indices.is_empty() {
                let min_flat = (my0 * w_full) as i32;
                let max_flat = (my1 * w_full) as i32;
                let start = ext_border_indices.partition_point(|&v| v < min_flat);
                let end = ext_border_indices.partition_point(|&v| v < max_flat);
                for &idx_i32 in &ext_border_indices[start..end] {
                    let idx = idx_i32 as usize;
                    let fx = idx % w_full;
                    let fy = idx / w_full;
                    if fx >= mx0 && fx < mx1 && fy >= my0 && fy < my1 {
                        glow_seed[(fy - my0) * sub_w + (fx - mx0)] = 255;
                        has_seeds = true;
                    }
                }
            }

            if !self.border_fx_no_coast {
                if let Some(coast_full) = self.cached_coast_mask.as_ref() {
                    for sy in 0..sub_h {
                        let fy = my0 + sy;
                        let crow = &coast_full[fy * w_full + mx0..fy * w_full + mx1];
                        let grow = &mut glow_seed[sy * sub_w..(sy + 1) * sub_w];
                        for sx in 0..sub_w {
                            if crow[sx] {
                                grow[sx] = 220;
                                has_seeds = true;
                            }
                        }
                    }
                }
            }

            if has_seeds {
                // 4-neighbor diagonal fill
                let mut b_u8 = glow_seed.clone();
                for sy in 0..sub_h {
                    for sx in 0..sub_w {
                        let idx = sy * sub_w + sx;
                        let g34 = (glow_seed[idx] >> 1) + (glow_seed[idx] >> 2);
                        if g34 > 0 {
                            if sy + 1 < sub_h { b_u8[idx + sub_w] = b_u8[idx + sub_w].max(g34); }
                            if sy > 0 { b_u8[idx - sub_w] = b_u8[idx - sub_w].max(g34); }
                            if sx + 1 < sub_w { b_u8[idx + 1] = b_u8[idx + 1].max(g34); }
                            if sx > 0 { b_u8[idx - 1] = b_u8[idx - 1].max(g34); }
                        }
                    }
                }
                let rad = if fast_mode { 1usize } else { 2usize };
                let blurred = separable_box_blur_u8(&b_u8, sub_w, sub_h, rad);
                let sync = self.hoi4_glow_sync_border;
                blended.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, row)| {
                    let fy = my0 + sy;
                    let brow = &blurred[sy * sub_w..(sy + 1) * sub_w];
                    let pol_row = &active_arr[(fy * w_full + mx0) * 3..(fy * w_full + mx1) * 3];
                    for sx in 0..sub_w {
                        let ga = ((brow[sx] as u32 * 290) >> 8).min(235);
                        if ga > 0 {
                            let inv = 256 - ga;
                            let o = sx * 3;
                            let (c0, c1, c2) = if sync {
                                (border_color_rgb[0] as u32, border_color_rgb[1] as u32, border_color_rgb[2] as u32)
                            } else {
                                (pol_row[o] as u32, pol_row[o + 1] as u32, pol_row[o + 2] as u32)
                            };
                            row[o] = ((row[o] as u32 * inv + c0 * ga) >> 8) as u16;
                            row[o + 1] = ((row[o + 1] as u32 * inv + c1 * ga) >> 8) as u16;
                            row[o + 2] = ((row[o + 2] as u32 * inv + c2 * ga) >> 8) as u16;
                        }
                    }
                });
            }
        }

        // 3. 3D relief lighting -> out u8
        buf_rgb.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, out_row)| {
            let fy = my0 + sy;
            let b_row = &blended[sy * sub_w * 3..(sy + 1) * sub_w * 3];
            let r_row = &relief[fy * w_full + mx0..fy * w_full + mx1];
            for sx in 0..sub_w {
                let rel = r_row[sx] as u32;
                let o = sx * 3;
                out_row[o] = ((b_row[o] as u32 * rel) >> 8).min(255) as u8;
                out_row[o + 1] = ((b_row[o + 1] as u32 * rel) >> 8).min(255) as u8;
                out_row[o + 2] = ((b_row[o + 2] as u32 * rel) >> 8).min(255) as u8;
            }
        });

        // 4. Rivers
        if let Some(rivers) = self.baked_rivers.as_ref() {
            buf_rgb.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, out_row)| {
                let fy = my0 + sy;
                let riv_row = &rivers[fy * w_full + mx0..fy * w_full + mx1];
                for sx in 0..sub_w {
                    if riv_row[sx] {
                        let o = sx * 3;
                        out_row[o] = ((out_row[o] as u32 * 140 + 28 * 116) >> 8) as u8;
                        out_row[o + 1] = ((out_row[o + 1] as u32 * 140 + 74 * 116) >> 8) as u8;
                        out_row[o + 2] = ((out_row[o + 2] as u32 * 140 + 118 * 116) >> 8) as u8;
                    }
                }
            });
        }

        // 5. Water
        if self.show_water {
            if let Some(sm) = sea_mask_full {
                let water_src = if self.water_tint {
                    self.cached_tinted_water.as_ref().or(self.baked_water.as_ref())
                } else {
                    self.baked_water.as_ref()
                };
                if let Some(ws) = water_src {
                    buf_rgb.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, out_row)| {
                        let fy = my0 + sy;
                        let sm_row = &sm[fy * w_full + mx0..fy * w_full + mx1];
                        let w_row = &ws[(fy * w_full + mx0) * 3..(fy * w_full + mx1) * 3];
                        for sx in 0..sub_w {
                            if sm_row[sx] {
                                let o = sx * 3;
                                out_row[o] = w_row[o];
                                out_row[o + 1] = w_row[o + 1];
                                out_row[o + 2] = w_row[o + 2];
                            }
                        }
                    });
                }
            }
        } else if let (Some(sm), Some(saved)) = (sea_mask_full, orig_sea_px) {
            let mut k = 0usize;
            for sy in 0..sub_h {
                let fy = my0 + sy;
                for sx in 0..sub_w {
                    if sm[fy * w_full + mx0 + sx] {
                        let o = (sy * sub_w + sx) * 3;
                        let px = saved[k];
                        buf_rgb[o] = px[0];
                        buf_rgb[o + 1] = px[1];
                        buf_rgb[o + 2] = px[2];
                        k += 1;
                    }
                }
            }
        }

        // 6. Paper overlay
        if self.vic2_paper && (self.style_mode == "vic2" || self.use_mod_overlay) {
            if let Some(paper) = self.baked_paper.as_ref() {
                let lut = &self.overlay_lut;
                buf_rgb.par_chunks_mut(sub_w * 3).enumerate().for_each(|(sy, out_row)| {
                    let fy = my0 + sy;
                    let p_row = &paper[fy * w_full + mx0..fy * w_full + mx1];
                    for sx in 0..sub_w {
                        let pv = p_row[sx] as usize;
                        let o = sx * 3;
                        out_row[o] = lut[out_row[o] as usize * 256 + pv];
                        out_row[o + 1] = lut[out_row[o + 1] as usize * 256 + pv];
                        out_row[o + 2] = lut[out_row[o + 2] as usize * 256 + pv];
                    }
                });
            }
        }
    }
}

fn separable_box_blur_u8(src: &[u8], w: usize, h: usize, rad: usize) -> Vec<u8> {
    if rad == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let diam = (rad * 2 + 1) as u32;
    let mut tmp = vec![0u8; w * h];
    let r = rad as isize;
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        let row = &src[y * w..(y + 1) * w];
        for x in 0..w {
            let mut acc = 0u32;
            for dx in -r..=r {
                let cx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                acc += row[cx] as u32;
            }
            out_row[x] = (acc / diam) as u8;
        }
    });
    let mut out = vec![0u8; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        for x in 0..w {
            let mut acc = 0u32;
            for dy in -r..=r {
                let cy = (y as isize + dy).clamp(0, h as isize - 1) as usize;
                acc += tmp[cy * w + x] as u32;
            }
            out_row[x] = (acc / diam) as u8;
        }
    });
    out
}

/// Generates builtin procedural 512x512 Victoria 2 paper & water textures in `textures/`.
pub fn generate_builtin_vic2_textures(textures_dir: &Path) {
    let _ = std::fs::create_dir_all(textures_dir);
    let overlay_path = textures_dir.join("overlay_tile.png");
    let water_path = textures_dir.join("water_tile.png");
    let size = 512usize;

    if !overlay_path.exists() {
        // Deterministic noise + sinusoidal wave + 3x3 blur -> [90, 165]
        let mut raw = vec![0f32; size * size];
        let mut state: u64 = 0x5EED_1234_ABCD_9876;
        for y in 0..size {
            for x in 0..size {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let n = ((state >> 32) as u32 % 48) as f32 - 24.0;
                let wave = ((x as f32 * 0.08).sin() + (y as f32 * 0.08).cos()) * 8.0;
                raw[y * size + x] = (128.0 + n + wave).clamp(90.0, 165.0);
            }
        }
        let mut img = image::GrayImage::new(size as u32, size as u32);
        for y in 0..size {
            for x in 0..size {
                let mut sum = 0.0f32;
                let mut cnt = 0.0f32;
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        let nx = (x as isize + dx).rem_euclid(size as isize) as usize;
                        let ny = (y as isize + dy).rem_euclid(size as isize) as usize;
                        sum += raw[ny * size + nx];
                        cnt += 1.0;
                    }
                }
                let v = (sum / cnt).round().clamp(90.0, 165.0) as u8;
                img.put_pixel(x as u32, y as u32, image::Luma([v]));
            }
        }
        let _ = img.save(&overlay_path);
    }

    if !water_path.exists() {
        let mut img = RgbImage::new(size as u32, size as u32);
        for y in 0..size {
            for x in 0..size {
                let s = ((x as f32 * 0.05).sin() * (y as f32 * 0.04).cos()) * 6.0;
                let r = (32.0 + s).clamp(0.0, 255.0) as u8;
                let g = (65.0 + s * 1.2).clamp(0.0, 255.0) as u8;
                let b = (95.0 + s * 1.5).clamp(0.0, 255.0) as u8;
                img.put_pixel(x as u32, y as u32, image::Rgb([r, g, b]));
            }
        }
        let _ = img.save(&water_path);
    }
}

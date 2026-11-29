use ahash::{AHashMap, AHashSet};
use egui::{Color32, ColorImage, TextureFilter, TextureHandle, TextureOptions};
use rayon::prelude::*;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::assets_3d::{load_clean_3d_assets, load_hoi4_3d_assets, load_vic2_3d_assets};
use crate::color::{get_color_name, get_next_available_color, get_vassal_shade, hex_to_rgb, rgb_to_hex};
use crate::map_data::{Country, MapData, MapLayer, NukeCrater};
use crate::map_styles::{generate_builtin_vic2_textures, load_dynamic_image_any, MapStyleEngine};
use crate::project_io::{
    load_project, max_history_depth, prepare_layer_from_file, rebuild_province_layer_data, save_project,
    HistorySnapshot,
};
use crate::render::{
    get_comp_flag_transform, get_country_component_for_pid, get_related_flag_countries, get_root_flag_holder,
    refresh_all_occupation_stripes, render_all_country_flags, render_bbox_slice_ex, render_country_flag,
    set_comp_flag_transform, update_borders_mask, BorderCaches, BuiltinTextures, ExportOptions,
    FlagRenderCache, RenderOptions,
};
use crate::renderer_3d::Render3dState;
use crate::war_nuke::{
    collect_nuke_wasteland_pids, ActiveNukeAnim, CountryTemplatesState,
    NukeAnimPhase, NuclearStrikeState, Vic3TribesState, WarCouncilState,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolId {
    AddCountry,
    RenameCountry,
    BrushProvince,
    ClaimCountryProvince,
    ClaimEntireRegion,
    ClaimCountryRegion,
    WarBrush,
    FloodFill,
    FillCountry,
    Eyedropper,
    PickSea,
    Vassal,
    Unvassal,
    MoveFlag,
    DrawBorder,
    EraseBorder,
    EraseFill,
    Capitulate,
    UnvassalAll,
}

impl ToolId {
    pub fn display_name(self) -> &'static str {
        match self {
            ToolId::AddCountry => "➕ Нов. страна",
            ToolId::RenameCountry => "✏️ Название",
            ToolId::BrushProvince => "🖌️ Кисть",
            ToolId::ClaimCountryProvince => "🧩 Кусок пров.",
            ToolId::ClaimEntireRegion => "🌐 Весь регион",
            ToolId::ClaimCountryRegion => "✂️ Кусок рег.",
            ToolId::WarBrush => "⚔️ Война",
            ToolId::FloodFill => "🪣 Заливка",
            ToolId::FillCountry => "🌍 Вся страна",
            ToolId::Eyedropper => "💉 Пипетка",
            ToolId::PickSea => "🌊 Море",
            ToolId::Vassal => "👑 Вассал",
            ToolId::Unvassal => "🕊️ Освободить",
            ToolId::MoveFlag => "🖐️ Флаг",
            ToolId::DrawBorder => "✏️ Граница",
            ToolId::EraseBorder => "🧹 Ластик гр.",
            ToolId::EraseFill => "🪣🧹 Ластик-зал.",
            ToolId::Capitulate => "🏳️ Капитуляция",
            ToolId::UnvassalAll => "🔓 Осв. вассалов",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FilterMode {
    Auto,
    Nearest,
    Smooth,
}

impl FilterMode {
    pub fn next(self) -> Self {
        match self {
            FilterMode::Auto => FilterMode::Nearest,
            FilterMode::Nearest => FilterMode::Smooth,
            FilterMode::Smooth => FilterMode::Auto,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            FilterMode::Auto => "⚡ Качество: Авто",
            FilterMode::Nearest => "⚡ Качество: Чётко",
            FilterMode::Smooth => "⚡ Качество: Сглаж.",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerTab {
    Provinces,
    Regions,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RightTab {
    Countries,
    Journal,
    Saves,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorTarget {
    ActiveCountry,
    NewCountry,
    BorderColor,
    CountryById,
    NukeWasteland,
    Vic3Wasteland,
    TribeBorder,
}

pub struct ColorPickerModal {
    pub open: bool,
    pub target: ColorTarget,
    pub target_cid: Option<String>,
    pub title: String,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub hex_input: String,
    pub spectrum_tex: Option<TextureHandle>,
}

impl Default for ColorPickerModal {
    fn default() -> Self {
        Self {
            open: false,
            target: ColorTarget::NewCountry,
            target_cid: None,
            title: "Выбор цвета".to_string(),
            h: 0.8,
            s: 0.75,
            v: 0.7,
            hex_input: "#9C27B0".to_string(),
            spectrum_tex: None,
        }
    }
}

pub struct RenameModal {
    pub open: bool,
    pub cid: String,
    pub input: String,
}

impl Default for RenameModal {
    fn default() -> Self {
        Self {
            open: false,
            cid: String::new(),
            input: String::new(),
        }
    }
}

pub struct SaveManagerModal {
    pub open: bool,
    pub name_input: String,
    pub selected_name: Option<String>,
    pub saves_cache: Vec<crate::project_io::SaveEntryInfo>,
    pub preview_tex: Option<TextureHandle>,
    pub preview_for: Option<String>,
}

impl Default for SaveManagerModal {
    fn default() -> Self {
        Self {
            open: false,
            name_input: String::new(),
            selected_name: None,
            saves_cache: Vec::new(),
            preview_tex: None,
            preview_for: None,
        }
    }
}

pub struct FlagSelectModal {
    pub open: bool,
    pub cid: String,
    pub presets: Vec<(String, PathBuf)>,
    pub preset_thumbs: AHashMap<PathBuf, TextureHandle>,
}

impl Default for FlagSelectModal {
    fn default() -> Self {
        Self {
            open: false,
            cid: String::new(),
            presets: Vec::new(),
            preset_thumbs: AHashMap::new(),
        }
    }
}

pub struct ExportModal {
    pub open: bool,
    pub options: ExportOptions,
    pub export_3d_res: u8, // 0=viewport, 1=1920x1080, 2=2560x1440, 3=3840x2160
    pub restore_2d_after_3d_export: bool,
}

impl Default for ExportModal {
    fn default() -> Self {
        Self {
            open: false,
            options: ExportOptions::default(),
            export_3d_res: 2,
            restore_2d_after_3d_export: false,
        }
    }
}

pub struct GameStyleModal {
    pub open: bool,
    pub steam_root_input: String,
    pub status_msg: String,
}

impl Default for GameStyleModal {
    fn default() -> Self {
        Self {
            open: false,
            steam_root_input: String::new(),
            status_msg: String::new(),
        }
    }
}

pub struct MapPainterApp {
    pub app_dir: PathBuf,
    pub current_prov_path: Option<PathBuf>,
    pub current_reg_path: Option<PathBuf>,
    pub current_cntr_path: Option<PathBuf>,

    pub map_data: MapData,
    pub sea_pids: AHashSet<String>,
    pub sea_mask: Option<Vec<bool>>,
    pub sea_color_rgb: Option<[u8; 3]>,
    pub sea_color_hex: Option<String>,

    pub render_opts: RenderOptions,
    pub style_engine: MapStyleEngine,
    pub builtin_tex: BuiltinTextures,
    pub border_caches: BorderCaches,
    pub flag_cache: FlagRenderCache,

    pub active_tool: ToolId,
    pub brush_size: usize,
    pub vassal_mode: String,     // "shade", "color", "flag"
    pub war_brush_style: String, // "stripes", "annex_border", "annex_clean"
    pub active_country_id: Option<String>,
    pub new_country_color: String,
    pub new_country_counter: usize,
    pub current_created_country_id: Option<String>,
    pub custom_div_counter: usize,
    pub show_province_labels: bool,
    pub filter_mode: FilterMode,

    // Vassal 2-step state
    pub vassal_step: u8,
    pub vassal_suzerain_cid: Option<String>,

    // Drag / Stroke state
    pub is_painting_drag: bool,
    pub drag_target_owner_id: Option<String>,
    pub drag_target_sub_id: Option<String>,
    pub drag_war_occupy_mode: Option<bool>,
    pub drag_war_annex_liberate: Option<bool>,
    pub drag_div_id: Option<String>,
    pub drag_visited_pids: AHashSet<String>,
    pub drag_affected_flag_cids: AHashSet<String>,
    pub drag_last_pid: Option<String>,
    pub drag_last_coord: Option<(i32, i32)>,
    pub drag_move_flag_cid: Option<String>,
    pub drag_move_flag_comp_key: Option<String>,
    pub drag_move_flag_start_map: (i32, i32),
    pub drag_move_flag_orig_ox: i32,
    pub drag_move_flag_orig_oy: i32,
    pub drag_move_flag_all: bool,

    // Layers
    pub province_layers: Vec<MapLayer>,
    pub region_layers: Vec<MapLayer>,
    pub active_layer_tab: LayerTab,
    pub layer_id_counter: usize,
    pub layer_thumbs: AHashMap<String, TextureHandle>,

    // History & Saves
    pub history: Vec<HistorySnapshot>,
    pub current_save_name: Option<String>,

    // Stats & UI state
    pub country_stats: AHashMap<String, (usize, usize)>, // cid -> (owned, occ_by)
    pub sorted_countries: Vec<String>,
    pub country_search: String,
    pub right_tab: RightTab,
    pub inspector_selected_cid: Option<String>,
    pub active_flag_preview_tex: Option<(String, TextureHandle)>,

    // Viewport & GPU canvas cache
    pub zoom: f32,
    pub pan_x: f32, // map coord at top-left or center offset
    pub pan_y: f32,
    pub viewport_initialized: bool,
    pub is_panning: bool,
    pub hover_info: String,
    pub hover_coords: String,
    pub status_text: String,

    pub full_rendered_rgba: Vec<Color32>,
    pub full_cache_dirty: bool,
    pub dirty_bbox: Option<[usize; 4]>,
    pub map_texture: Option<TextureHandle>,
    pub map_texture_lod: Option<TextureHandle>,
    pub map_lod_dirty: bool,
    pub last_tex_filter: Option<TextureFilter>,
    pub last_fast_render_time: Instant,

    // Special modes & windows
    pub war_council: WarCouncilState,
    pub nuke: NuclearStrikeState,
    pub templates: CountryTemplatesState,
    pub tribes: Vic3TribesState,

    pub color_modal: ColorPickerModal,
    pub rename_modal: RenameModal,
    pub save_modal: SaveManagerModal,
    pub flag_modal: FlagSelectModal,
    pub export_modal: ExportModal,
    pub game_style_modal: GameStyleModal,
    pub render_3d: Render3dState,
}

impl MapPainterApp {
    pub fn new(app_dir: PathBuf) -> Self {
        let textures_dir = app_dir.join("textures");
        generate_builtin_vic2_textures(&textures_dir);

        let mut style_engine = MapStyleEngine::new(app_dir.clone());
        if style_engine.game_paths.vic2.is_none() || style_engine.game_paths.hoi4.is_none() {
            let scanned = crate::map_styles::scan_steam_for_games(None, 4);
            if style_engine.game_paths.vic2.is_none() {
                style_engine.game_paths.vic2 = scanned.vic2;
            }
            if style_engine.game_paths.hoi4.is_none() {
                style_engine.game_paths.hoi4 = scanned.hoi4;
            }
        }

        let mut builtin_tex = BuiltinTextures::default();
        let ov_p = textures_dir.join("overlay_tile.png");
        if ov_p.is_file() {
            if let Ok(img) = load_dynamic_image_any(&ov_p) {
                builtin_tex.custom_paper_raw = Some(img.to_luma8());
            }
        }
        let wt_p = textures_dir.join("water_tile.png");
        if wt_p.is_file() {
            if let Ok(img) = load_dynamic_image_any(&wt_p) {
                builtin_tex.custom_water_raw = Some(img.to_rgb8());
            }
        }

        let mut app = Self {
            app_dir,
            current_prov_path: None,
            current_reg_path: None,
            current_cntr_path: None,
            map_data: MapData::new(),
            sea_pids: AHashSet::new(),
            sea_mask: None,
            sea_color_rgb: None,
            sea_color_hex: None,
            render_opts: RenderOptions {
                map_mode: "political".to_string(),
                border_color_rgb: [0, 0, 0],
                show_borders: false,
                show_internal_borders: false,
                show_region_borders: false,
                show_province_borders: false,
                show_flags: false,
                show_paper_texture: false,
                show_water_texture: false,
                show_shadows: false,
                shadow_sync_border_color: false,
                shadow_no_coast: false,
                vic3_border_width: 2,
                sea_color_rgb: None,
            },
            style_engine,
            builtin_tex,
            border_caches: BorderCaches::default(),
            flag_cache: FlagRenderCache::default(),
            active_tool: ToolId::BrushProvince,
            brush_size: 1,
            vassal_mode: "shade".to_string(),
            war_brush_style: "stripes".to_string(),
            active_country_id: None,
            new_country_color: "#9C27B0".to_string(),
            new_country_counter: 1,
            current_created_country_id: None,
            custom_div_counter: 0,
            show_province_labels: false,
            filter_mode: FilterMode::Auto,
            vassal_step: 1,
            vassal_suzerain_cid: None,
            is_painting_drag: false,
            drag_target_owner_id: None,
            drag_target_sub_id: None,
            drag_war_occupy_mode: None,
            drag_war_annex_liberate: None,
            drag_div_id: None,
            drag_visited_pids: AHashSet::new(),
            drag_affected_flag_cids: AHashSet::new(),
            drag_last_pid: None,
            drag_last_coord: None,
            drag_move_flag_cid: None,
            drag_move_flag_comp_key: None,
            drag_move_flag_start_map: (0, 0),
            drag_move_flag_orig_ox: 0,
            drag_move_flag_orig_oy: 0,
            drag_move_flag_all: false,
            province_layers: Vec::new(),
            region_layers: Vec::new(),
            active_layer_tab: LayerTab::Provinces,
            layer_id_counter: 0,
            layer_thumbs: AHashMap::new(),
            history: Vec::new(),
            current_save_name: None,
            country_stats: AHashMap::new(),
            sorted_countries: Vec::new(),
            country_search: String::new(),
            right_tab: RightTab::Countries,
            inspector_selected_cid: None,
            active_flag_preview_tex: None,
            zoom: 0.25,
            pan_x: 0.0,
            pan_y: 0.0,
            viewport_initialized: false,
            is_panning: false,
            hover_info: "Наведите на карту...".to_string(),
            hover_coords: "—".to_string(),
            status_text: "Готов к работе.".to_string(),
            full_rendered_rgba: Vec::new(),
            full_cache_dirty: true,
            dirty_bbox: None,
            map_texture: None,
            map_texture_lod: None,
            map_lod_dirty: true,
            last_tex_filter: None,
            last_fast_render_time: Instant::now(),
            war_council: WarCouncilState::default(),
            nuke: NuclearStrikeState::default(),
            templates: CountryTemplatesState::default(),
            tribes: Vic3TribesState::default(),
            color_modal: ColorPickerModal::default(),
            rename_modal: RenameModal::default(),
            save_modal: SaveManagerModal::default(),
            flag_modal: FlagSelectModal::default(),
            export_modal: ExportModal::default(),
            game_style_modal: GameStyleModal::default(),
            render_3d: Render3dState::default(),
        };

        let p_def = app.app_dir.join("provinces.png");
        let r_def = app.app_dir.join("regions.png");
        let c_def = app.app_dir.join("countries.png");
        if p_def.is_file() && r_def.is_file() && c_def.is_file() {
            if let Err(e) = app.load_maps_from_files(&p_def, &r_def, &c_def) {
                app.status_text = format!("Ошибка автозагрузки карт: {}", e);
            }
        } else {
            app.status_text = "Файлы provinces.png / regions.png / countries.png не найдены. Нажмите Ctrl+O.".to_string();
        }
        app
    }

    pub fn load_maps_from_files(&mut self, prov: &Path, reg: &Path, cntr: &Path) -> Result<(), String> {
        self.map_data.load_from_images(prov, reg, cntr)?;
        self.current_prov_path = Some(prov.to_path_buf());
        self.current_reg_path = Some(reg.to_path_buf());
        self.current_cntr_path = Some(cntr.to_path_buf());
        self.sea_pids.clear();
        self.sea_mask = None;
        self.sea_color_rgb = None;
        self.sea_color_hex = None;
        self.render_opts.sea_color_rgb = None;
        self.province_layers.clear();
        self.region_layers.clear();
        self.layer_thumbs.clear();
        self.history.clear();
        self.current_save_name = None;
        self.flag_cache = FlagRenderCache::default();
        self.border_caches = BorderCaches::default();
        self.nuke.craters.clear();
        self.nuke.waypoints.clear();
        self.war_council.waypoints.clear();

        self.auto_detect_sea();
        self.pick_initial_active_country();
        self.generate_next_available_color();
        self.recompute_country_stats();
        self.update_borders(false);
        self.invalidate_render_cache();
        self.viewport_initialized = false;
        self.status_text = format!(
            "Карта загружена: {}x{}, провинций: {}, стран: {}",
            self.map_data.width,
            self.map_data.height,
            self.map_data.num_provinces,
            self.map_data.countries.len()
        );
        Ok(())
    }

    fn pick_initial_active_country(&mut self) {
        let mut counts: AHashMap<String, usize> = AHashMap::new();
        for (pid, cid) in &self.map_data.ownership {
            if !self.sea_pids.contains(pid) {
                *counts.entry(cid.clone()).or_insert(0) += 1;
            }
        }
        self.active_country_id = counts
            .into_iter()
            .max_by_key(|(_, cnt)| *cnt)
            .map(|(cid, _)| cid)
            .or_else(|| self.map_data.countries.keys().next().cloned());
    }

    pub fn generate_next_available_color(&mut self) {
        let used: AHashSet<String> = self
            .map_data
            .countries
            .values()
            .map(|c| c.color_hex.to_uppercase())
            .collect();
        self.new_country_color = get_next_available_color(&used, self.new_country_counter);
    }

    pub fn recompute_country_stats(&mut self) {
        self.country_stats.clear();
        for cid in self.map_data.countries.keys() {
            self.country_stats.insert(cid.clone(), (0, 0));
        }
        for (pid, cid) in &self.map_data.ownership {
            if self.sea_pids.contains(pid) {
                continue;
            }
            if let Some(entry) = self.country_stats.get_mut(cid) {
                entry.0 += 1;
            }
        }
        for (pid, occ_cid) in &self.map_data.occupations {
            if self.sea_pids.contains(pid) {
                continue;
            }
            if let Some(entry) = self.country_stats.get_mut(occ_cid) {
                entry.1 += 1;
            }
        }
        let mut list: Vec<String> = self.map_data.countries.keys().cloned().collect();
        list.sort_by(|a, b| {
            let sa = self.country_stats.get(a).map(|x| x.0).unwrap_or(0);
            let sb = self.country_stats.get(b).map(|x| x.0).unwrap_or(0);
            sb.cmp(&sa).then_with(|| a.cmp(b))
        });
        self.sorted_countries = list;
    }

    fn effective_map_rgb_at(&self, px_idx: usize) -> Option<[u8; 3]> {
        let o = px_idx.checked_mul(3)?;
        for l in self.province_layers.iter().rev() {
            if l.enabled && l.layer_mask.get(px_idx) == Some(&true) && o + 2 < l.raw_arr.len() {
                return Some([l.raw_arr[o], l.raw_arr[o + 1], l.raw_arr[o + 2]]);
            }
        }
        if o + 2 < self.map_data.arr_countries_initial.len() {
            Some([
                self.map_data.arr_countries_initial[o],
                self.map_data.arr_countries_initial[o + 1],
                self.map_data.arr_countries_initial[o + 2],
            ])
        } else {
            None
        }
    }

    fn current_province_rgb(&self, pid: &str, px_idx: Option<usize>) -> Option<[u8; 3]> {
        if let Some(cid) = self.map_data.ownership.get(pid) {
            if let Some(c) = self.map_data.countries.get(cid) {
                return Some(hex_to_rgb(&c.color_hex));
            }
        }
        px_idx.and_then(|i| self.effective_map_rgb_at(i))
    }

    fn current_map_rgb_at(&self, px_idx: usize) -> Option<[u8; 3]> {
        if let Some(&ni_i32) = self.map_data.prov_map_2d.get(px_idx) {
            if ni_i32 >= 0 {
                if let Some(pid) = self.map_data.num_to_pid.get(ni_i32 as usize) {
                    if let Some(cid) = self.map_data.ownership.get(pid) {
                        if let Some(c) = self.map_data.countries.get(cid) {
                            return Some(hex_to_rgb(&c.color_hex));
                        }
                    }
                }
            }
        }
        self.effective_map_rgb_at(px_idx)
    }

    pub fn is_sea_province(&self, pid: &str, coords: Option<(usize, usize)>) -> bool {
        let Some(srgb) = self.sea_color_rgb else {
            return false;
        };
        if let Some(cid) = self.map_data.ownership.get(pid) {
            if let Some(c) = self.map_data.countries.get(cid) {
                if hex_to_rgb(&c.color_hex) != srgb {
                    return false;
                }
            }
        }
        if self.sea_pids.contains(pid) {
            return true;
        }
        if let Some((x, y)) = coords {
            let w = self.map_data.width;
            let h = self.map_data.height;
            if x < w && y < h {
                if let Some(rgb) = self.current_map_rgb_at(y * w + x) {
                    if rgb == srgb {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn auto_detect_sea(&mut self) {
        if self.sea_color_rgb.is_some() || self.map_data.width == 0 {
            return;
        }
        let w = self.map_data.width;
        let h = self.map_data.height;
        let arr = &self.map_data.arr_countries_initial;
        if arr.len() != w * h * 3 {
            return;
        }
        let px_at = |x: usize, y: usize| -> [u8; 3] {
            self.effective_map_rgb_at(y * w + x).unwrap_or([0, 0, 0])
        };
        let corners = [px_at(0, 0), px_at(w - 1, 0), px_at(0, h - 1), px_at(w - 1, h - 1)];
        let mut c_counts: AHashMap<[u8; 3], usize> = AHashMap::new();
        for c in corners {
            *c_counts.entry(c).or_insert(0) += 1;
        }
        let mut best_corner = corners[0];
        let mut best_cnt = 0usize;
        for (c, cnt) in c_counts {
            if cnt > best_cnt {
                best_cnt = cnt;
                best_corner = c;
            }
        }
        let detected = if best_cnt >= 2 || corners[0] == corners[1] || corners[0] == corners[2] {
            Some(best_corner)
        } else {
            let mut freq: AHashMap<[u8; 3], usize> = AHashMap::new();
            for c in arr.chunks_exact(3).step_by(4) {
                *freq.entry([c[0], c[1], c[2]]).or_insert(0) += 1;
            }
            let total_sampled = (w * h / 4).max(1);
            let mut pairs: Vec<([u8; 3], usize)> = freq.into_iter().collect();
            pairs.sort_by(|a, b| b.1.cmp(&a.1));
            if let Some(&(top_c, top_n)) = pairs.first() {
                if (top_n as f64 / total_sampled as f64) > 0.15 {
                    Some(top_c)
                } else {
                    pairs
                        .iter()
                        .take(10)
                        .find(|&&(c, n)| c[2] > c[0] && c[2] > c[1] && (n as f64 / total_sampled as f64) > 0.05)
                        .map(|&(c, _)| c)
                        .or(Some(top_c))
                }
            } else {
                None
            }
        };

        if let Some(rgb) = detected {
            self.sea_color_rgb = Some(rgb);
            self.sea_color_hex = Some(rgb_to_hex(rgb));
            self.render_opts.sea_color_rgb = Some(rgb);
            self.sea_pids.clear();
            let mut matched = Vec::new();
            for (pid, pdata) in &self.map_data.provinces {
                let cx = pdata.center.0 as usize;
                let cy = pdata.center.1 as usize;
                let px = (cx < w && cy < h).then_some(cy * w + cx);
                if self.current_province_rgb(pid, px) == Some(rgb) {
                    matched.push(pid.clone());
                }
            }
            for pid in matched {
                self.sea_pids.insert(pid);
            }
            self.update_sea_mask();
            self.update_sea_edges();
        }
    }

    pub fn finish_pick_sea(&mut self, ox: usize, oy: usize) {
        let w = self.map_data.width;
        let h = self.map_data.height;
        if ox >= w || oy >= h {
            self.active_tool = ToolId::BrushProvince;
            return;
        }
        let Some(rgb) = self.current_map_rgb_at(oy * w + ox) else {
            self.active_tool = ToolId::BrushProvince;
            return;
        };
        self.sea_color_rgb = Some(rgb);
        self.sea_color_hex = Some(rgb_to_hex(rgb));
        self.render_opts.sea_color_rgb = Some(rgb);
        self.sea_pids.clear();
        for (pid, pdata) in &self.map_data.provinces {
            let cx = pdata.center.0 as usize;
            let cy = pdata.center.1 as usize;
            let px = (cx < w && cy < h).then_some(cy * w + cx);
            if self.current_province_rgb(pid, px) == Some(rgb) {
                self.sea_pids.insert(pid.clone());
            }
        }
        self.update_sea_mask();
        self.update_sea_edges();
        self.recompute_country_stats();
        if self.has_active_borders() {
            self.update_borders(false);
        }
        self.invalidate_render_cache();
        self.active_tool = ToolId::BrushProvince;
        self.status_text = format!(
            "🌊 Море зафиксировано: {} ({} пров.).",
            self.sea_color_hex.as_deref().unwrap_or(""),
            self.sea_pids.len()
        );
    }

    pub fn clear_sea(&mut self) {
        self.sea_color_rgb = None;
        self.sea_color_hex = None;
        self.render_opts.sea_color_rgb = None;
        self.sea_pids.clear();
        self.update_sea_mask();
        self.update_sea_edges();
        self.recompute_country_stats();
        if self.has_active_borders() {
            self.update_borders(false);
        }
        self.invalidate_render_cache();
        self.status_text = "🌊 Море отключено. Все территории разблокированы.".to_string();
    }

    pub fn update_sea_mask(&mut self) {
        let w = self.map_data.width;
        let h = self.map_data.height;
        let n = w * h;
        if n == 0 {
            self.sea_mask = None;
            return;
        }
        let Some(srgb) = self.sea_color_rgb else {
            self.sea_mask = Some(vec![false; n]);
            self.border_caches.invalidate_coast_shadows();
            self.style_engine.cached_coast_mask = None;
            self.render_3d.loaded_assets_key = None;
            self.render_3d.gpu_map_uploaded = false;
            return;
        };
        let mut mask = vec![false; n];
        let mut layer_covered = vec![false; n];
        for l in &self.province_layers {
            if l.enabled && l.raw_arr.len() == n * 3 && l.layer_mask.len() == n {
                for i in 0..n {
                    if l.layer_mask[i] {
                        layer_covered[i] = true;
                    }
                }
            }
        }
        let has_init = self.map_data.arr_countries_initial.len() == n * 3;
        let has_prov = self.map_data.arr_provincial.len() == n * 3;
        for i in 0..n {
            let o = i * 3;
            let rgb = if layer_covered[i] && has_prov {
                [self.map_data.arr_provincial[o], self.map_data.arr_provincial[o + 1], self.map_data.arr_provincial[o + 2]]
            } else if has_init {
                [self.map_data.arr_countries_initial[o], self.map_data.arr_countries_initial[o + 1], self.map_data.arr_countries_initial[o + 2]]
            } else {
                continue;
            };
            if rgb == srgb {
                mask[i] = true;
            }
        }
        // Drop stale sea_pids entries that are now owned by a non-sea-colored country (painted land)
        let ownership = &self.map_data.ownership;
        let countries = &self.map_data.countries;
        self.sea_pids.retain(|pid| {
            if let Some(cid) = ownership.get(pid) {
                if let Some(c) = countries.get(cid) {
                    return hex_to_rgb(&c.color_hex) == srgb;
                }
            }
            true
        });
        for pid in &self.sea_pids {
            if let Some(&ni) = self.map_data.pid_to_num.get(pid) {
                self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| mask[px] = true);
            }
        }
        // Guarantee land countries & flagged countries are never treated as sea
        for (pid, cid) in &self.map_data.ownership {
            if let Some(c) = self.map_data.countries.get(cid) {
                if hex_to_rgb(&c.color_hex) != srgb || !self.sea_pids.contains(pid) {
                    if let Some(&ni) = self.map_data.pid_to_num.get(pid) {
                        self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| mask[px] = false);
                    }
                }
            }
        }
        for cid in self.map_data.country_flags.keys() {
            if self.map_data.countries.contains_key(cid) {
                for (pid, owner) in &self.map_data.ownership {
                    if owner == cid {
                        if let Some(&ni) = self.map_data.pid_to_num.get(pid) {
                            self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| mask[px] = false);
                        }
                    }
                }
            }
        }
        self.sea_mask = Some(mask);
        self.border_caches.invalidate_coast_shadows();
        self.style_engine.cached_coast_mask = None;
        self.render_3d.loaded_assets_key = None;
        self.render_3d.gpu_map_uploaded = false;
    }

    pub fn update_sea_edges(&mut self) {
        let num_provinces = self.map_data.num_provinces;
        if num_provinces == 0 {
            return;
        }
        if self.sea_mask.is_none() {
            self.update_sea_mask();
        }
        let mut prov_is_sea = vec![false; num_provinces];
        for (i, pid) in self.map_data.num_to_pid.iter().enumerate() {
            if self.sea_pids.contains(pid) {
                prov_is_sea[i] = true;
            }
        }
        let sm = self.sea_mask.as_deref();
        self.map_data.active_edge_p1.clear();
        self.map_data.active_edge_p2.clear();
        self.map_data.active_edge_flat_p1.clear();
        self.map_data.active_edge_flat_p2.clear();

        for i in 0..self.map_data.all_edge_p1.len() {
            let p1 = self.map_data.all_edge_p1[i];
            let p2 = self.map_data.all_edge_p2[i];
            if prov_is_sea[p1 as usize] || prov_is_sea[p2 as usize] {
                continue;
            }
            let f1 = self.map_data.all_edge_flat_p1[i];
            let f2 = self.map_data.all_edge_flat_p2[i];
            if let Some(m) = sm {
                if m[f1 as usize] || m[f2 as usize] {
                    continue;
                }
            }
            self.map_data.active_edge_p1.push(p1);
            self.map_data.active_edge_p2.push(p2);
            self.map_data.active_edge_flat_p1.push(f1);
            self.map_data.active_edge_flat_p2.push(f2);
        }
    }

    pub fn has_active_borders(&self) -> bool {
        let has_tribes = self.map_data.countries.values().any(|c| c.is_tribe)
            || !self.border_caches.tribe_border_indices.is_empty();
        has_tribes
            || self.render_opts.map_mode == "outline"
            || self.render_opts.show_borders
            || self.render_opts.show_internal_borders
            || self.render_opts.show_region_borders
            || self.render_opts.show_province_borders
            || self.render_opts.show_shadows
            || (self.style_engine.style_mode == "hoi4" && self.style_engine.hoi4_border_glow)
    }

    pub fn update_borders(&mut self, fast_mode: bool) {
        update_borders_mask(
            &mut self.map_data,
            &self.sea_pids,
            self.sea_mask.as_deref(),
            &self.render_opts,
            &mut self.border_caches,
            false,
            fast_mode,
        );
        if self.render_3d.enabled && !fast_mode {
            self.refresh_3d_borders();
        }
    }

    pub fn invalidate_render_cache(&mut self) {
        self.full_cache_dirty = true;
        self.dirty_bbox = None;
    }

    pub fn mark_dirty_bbox(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        if self.full_cache_dirty {
            return;
        }
        let w = self.map_data.width;
        let h = self.map_data.height;
        let bx0 = x0.min(w);
        let by0 = y0.min(h);
        let bx1 = x1.min(w);
        let by1 = y1.min(h);
        if let Some(prev) = self.dirty_bbox {
            let nx0 = prev[0].min(bx0);
            let ny0 = prev[1].min(by0);
            let nx1 = prev[2].max(bx1);
            let ny1 = prev[3].max(by1);
            if (nx1 - nx0) * (ny1 - ny0) >= (w * h * 45) / 100 {
                self.invalidate_render_cache();
            } else {
                self.dirty_bbox = Some([nx0, ny0, nx1, ny1]);
            }
        } else {
            self.dirty_bbox = Some([bx0, by0, bx1, by1]);
        }
    }

    pub fn record_history(&mut self, label: &str) {
        let limit = max_history_depth(self.map_data.width, self.map_data.height);
        let snap = HistorySnapshot {
            label: label.to_string(),
            ownership: self.map_data.ownership.clone(),
            border_entity: self.map_data.border_entity.clone(),
            occupations: self.map_data.occupations.clone(),
            original_ownership: self.map_data.original_ownership.clone(),
            arr_political: self.map_data.arr_political.clone(),
            arr_political_base: self.map_data.arr_political_base.clone(),
            countries: self.map_data.countries.clone(),
            active_country_id: self.active_country_id.clone(),
            country_flags: self.map_data.country_flags.clone(),
            baked_arr_provincial: self.map_data.baked_arr_provincial.clone(),
            baked_arr_regional: self.map_data.baked_arr_regional.clone(),
            arr_owner_idx: self.map_data.arr_owner_idx.clone(),
            flag_transforms: self.map_data.flag_transforms.clone(),
        };
        self.history.push(snap);
        while self.history.len() > limit {
            self.history.remove(0);
        }
    }

    pub fn undo(&mut self) {
        let Some(snap) = self.history.pop() else {
            self.status_text = "Нечего отменять.".to_string();
            return;
        };
        self.map_data.ownership = snap.ownership;
        self.map_data.border_entity = snap.border_entity;
        self.map_data.occupations = snap.occupations;
        self.map_data.original_ownership = snap.original_ownership;
        self.map_data.arr_political = snap.arr_political;
        self.map_data.arr_political_base = snap.arr_political_base;
        self.map_data.countries = snap.countries;
        self.active_country_id = snap.active_country_id;
        self.map_data.country_flags = snap.country_flags;
        self.map_data.baked_arr_provincial = snap.baked_arr_provincial;
        self.map_data.baked_arr_regional = snap.baked_arr_regional;
        self.map_data.arr_owner_idx = snap.arr_owner_idx;
        self.map_data.flag_transforms = snap.flag_transforms;

        self.flag_cache.components_cache.clear();
        self.flag_cache.resize_cache.clear();
        self.border_caches.clear_luts();
        self.recompute_country_stats();
        if self.has_active_borders() {
            self.update_borders(false);
        }
        self.invalidate_render_cache();
        self.status_text = format!("↩️ Отменено: {}", snap.label);
    }

    pub fn recolor_provinces_inplace(
        &mut self,
        target_pids: &[String],
        new_country_id: &str,
        preserve_war_border: bool,
        clean_merge: bool,
        defer_refresh: bool,
    ) -> Vec<usize> {
        let Some(c_hex) = self.map_data.countries.get(new_country_id).map(|c| c.color_hex.clone()) else {
            return Vec::new();
        };
        let target_pids: Vec<String> = target_pids
            .iter()
            .filter(|p| !self.is_sea_province(p, None))
            .cloned()
            .collect();
        if target_pids.is_empty() {
            return Vec::new();
        }
        let c_rgb = hex_to_rgb(&c_hex);
        let is_new_country_creation = self.current_created_country_id.as_deref() == Some(new_country_id)
            || self.active_tool == ToolId::AddCountry;

        let mut rgb_groups: AHashMap<Option<[u8; 3]>, Vec<String>> = AHashMap::new();
        for pid in &target_pids {
            let p_rgb = self.map_data.provinces.get(pid).map(|p| p.color_rgb);
            rgb_groups.entry(p_rgb).or_default().push(pid.clone());
        }

        let target_set: AHashSet<String> = target_pids.iter().cloned().collect();
        let mut old_cids: AHashSet<String> = AHashSet::new();
        let mut all_indices: Vec<usize> = Vec::new();
        let has_owner_idx = self.map_data.arr_owner_idx.len() == self.map_data.width * self.map_data.height;

        for (_k, g_pids) in rgb_groups {
            let (grp_bent, grp_orig): (Option<String>, Option<String>) = if is_new_country_creation || clean_merge {
                (Some(new_country_id.to_string()), Some(new_country_id.to_string()))
            } else if preserve_war_border {
                let foreign: Vec<&String> = g_pids
                    .iter()
                    .filter(|p| self.map_data.ownership.get(*p).map(|s| s.as_str()) != Some(new_country_id))
                    .collect();
                if let Some(&fp0) = foreign.first() {
                    let f_old_cid = self
                        .map_data
                        .ownership
                        .get(fp0)
                        .cloned()
                        .unwrap_or_else(|| "NEUTRAL".to_string());
                    let f_old_orig = self
                        .map_data
                        .original_ownership
                        .get(fp0)
                        .cloned()
                        .unwrap_or_else(|| f_old_cid.clone());
                    if f_old_orig == new_country_id {
                        (Some(new_country_id.to_string()), Some(new_country_id.to_string()))
                    } else {
                        (Some(format!("WAR_{}", f_old_cid)), Some(f_old_orig))
                    }
                } else {
                    (None, None)
                }
            } else {
                let owned_by_new: Vec<&String> = g_pids
                    .iter()
                    .filter(|p| self.map_data.ownership.get(*p).map(|s| s.as_str()) == Some(new_country_id))
                    .collect();
                let foreign: Vec<&String> = g_pids
                    .iter()
                    .filter(|p| self.map_data.ownership.get(*p).map(|s| s.as_str()) != Some(new_country_id))
                    .collect();
                if !owned_by_new.is_empty() && !foreign.is_empty() {
                    let b = self
                        .map_data
                        .border_entity
                        .get(owned_by_new[0])
                        .cloned()
                        .unwrap_or_else(|| new_country_id.to_string());
                    (Some(b), Some(new_country_id.to_string()))
                } else if foreign.is_empty() {
                    let has_war = g_pids.iter().any(|p| {
                        self.map_data
                            .border_entity
                            .get(p)
                            .map(|b| b.starts_with("WAR_"))
                            .unwrap_or(false)
                    });
                    if has_war {
                        (Some(new_country_id.to_string()), Some(new_country_id.to_string()))
                    } else {
                        (None, None)
                    }
                } else {
                    let fp0 = foreign[0];
                    let f_old_cid = self.map_data.ownership.get(fp0).cloned();
                    let f_old_orig = self
                        .map_data
                        .original_ownership
                        .get(fp0)
                        .cloned()
                        .or_else(|| f_old_cid.clone());
                    let f_old_bent = self
                        .map_data
                        .border_entity
                        .get(fp0)
                        .cloned()
                        .or_else(|| f_old_cid.clone());
                    if f_old_orig.as_deref() == Some(new_country_id)
                        || f_old_bent.as_deref() == Some(new_country_id)
                    {
                        (Some(new_country_id.to_string()), Some(new_country_id.to_string()))
                    } else {
                        let b = f_old_bent.unwrap_or_else(|| new_country_id.to_string());
                        (Some(b), Some(new_country_id.to_string()))
                    }
                }
            };

            for pid in g_pids {
                if let Some(oc) = self.map_data.ownership.get(&pid) {
                    if oc != new_country_id {
                        old_cids.insert(oc.clone());
                    }
                }
                let bent_to_set = grp_bent
                    .clone()
                    .unwrap_or_else(|| self.map_data.border_entity.get(&pid).cloned().unwrap_or_else(|| new_country_id.to_string()));
                let orig_to_set = grp_orig
                    .clone()
                    .unwrap_or_else(|| self.map_data.original_ownership.get(&pid).cloned().unwrap_or_else(|| new_country_id.to_string()));
                self.map_data.border_entity.insert(pid.clone(), bent_to_set.clone());
                self.map_data.original_ownership.insert(pid.clone(), orig_to_set);
                self.map_data.ownership.insert(pid.clone(), new_country_id.to_string());
                self.map_data.layer_piece_ownership.insert(pid.clone(), new_country_id.to_string());
                self.map_data.occupations.remove(&pid);
                if Some(c_rgb) != self.sea_color_rgb {
                    self.sea_pids.remove(&pid);
                }

                if let Some(&ni) = self.map_data.pid_to_num.get(&pid) {
                    let s_int = if has_owner_idx {
                        self.map_data.get_or_create_cid_int(new_country_id, Some(&bent_to_set))
                    } else {
                        0
                    };
                    self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                        all_indices.push(px);
                        let o = px * 3;
                        self.map_data.arr_political_base[o] = c_rgb[0];
                        self.map_data.arr_political_base[o + 1] = c_rgb[1];
                        self.map_data.arr_political_base[o + 2] = c_rgb[2];
                        self.map_data.arr_political[o] = c_rgb[0];
                        self.map_data.arr_political[o + 1] = c_rgb[1];
                        self.map_data.arr_political[o + 2] = c_rgb[2];
                        if has_owner_idx {
                            self.map_data.arr_owner_idx[px] = s_int;
                        }
                    });
                }
            }
        }

        // Incremental border LUT update
        if self.border_caches.border_curr_lut.len() == self.map_data.num_provinces {
            let next_c = (self.border_caches.border_cid_to_int.len() + 1) as i32;
            let c_val = *self
                .border_caches
                .border_cid_to_int
                .entry(new_country_id.to_string())
                .or_insert(next_c);
            for pid in &target_pids {
                if let Some(&ni) = self.map_data.pid_to_num.get(pid) {
                    if ni < self.map_data.num_provinces {
                        self.border_caches.border_curr_lut[ni] = c_val;
                        let bent = self.map_data.border_entity.get(pid).map(|s| s.as_str()).unwrap_or(new_country_id);
                        if bent == new_country_id {
                            self.border_caches.border_bent_lut[ni] = c_val;
                        } else {
                            let next_b = (self.border_caches.border_bent_to_int.len() + 1_000_000) as i32;
                            let b_val = *self
                                .border_caches
                                .border_bent_to_int
                                .entry(bent.to_string())
                                .or_insert(next_b);
                            self.border_caches.border_bent_lut[ni] = b_val;
                        }
                    }
                }
            }
        }

        let mut affected_flag_cids = AHashSet::new();
        if self.render_opts.show_flags {
            affected_flag_cids.extend(get_related_flag_countries(&self.map_data, new_country_id));
            for oc in &old_cids {
                affected_flag_cids.extend(get_related_flag_countries(&self.map_data, oc));
            }
        }

        self.flag_cache.components_cache.remove(new_country_id);
        for oc in &old_cids {
            self.flag_cache.components_cache.remove(oc);
        }
        for fc in &affected_flag_cids {
            self.flag_cache.components_cache.remove(fc);
        }

        if defer_refresh {
            return all_indices;
        }

        if self.render_opts.show_flags && !affected_flag_cids.is_empty() {
            if self.is_painting_drag {
                self.drag_affected_flag_cids.extend(affected_flag_cids.iter().cloned());
            } else {
                for fc in &affected_flag_cids {
                    render_country_flag(
                        &mut self.map_data,
                        &self.sea_pids,
                        &mut self.flag_cache,
                        self.render_opts.show_flags,
                        fc,
                        false,
                        None,
                    );
                }
            }
        }

        // Clean up extinct country occupations
        let mut had_extinct_restore = false;
        if !self.map_data.occupations.is_empty() {
            let owned_countries: AHashSet<String> = self.map_data.ownership.values().cloned().collect();
            let extinct: AHashSet<String> = old_cids
                .iter()
                .filter(|c| !owned_countries.contains(*c))
                .cloned()
                .collect();
            let to_remove: Vec<String> = self
                .map_data
                .occupations
                .iter()
                .filter(|(p_occ, occ_c)| {
                    extinct.contains(*occ_c)
                        || !owned_countries.contains(*occ_c)
                        || self.map_data.ownership.get(*p_occ).map(|s| s.as_str()) == Some(occ_c.as_str())
                })
                .map(|(p, _)| p.clone())
                .collect();
            for p_occ in to_remove {
                self.map_data.occupations.remove(&p_occ);
                if !target_set.contains(&p_occ) {
                    if let Some(&ni) = self.map_data.pid_to_num.get(&p_occ) {
                        self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                            let o = px * 3;
                            self.map_data.arr_political[o] = self.map_data.arr_political_base[o];
                            self.map_data.arr_political[o + 1] = self.map_data.arr_political_base[o + 1];
                            self.map_data.arr_political[o + 2] = self.map_data.arr_political_base[o + 2];
                        });
                        had_extinct_restore = true;
                    }
                }
            }
        }

        if self.has_active_borders() {
            self.update_borders(self.is_painting_drag);
        }

        if self.render_opts.map_mode == "political"
            && !all_indices.is_empty()
            && !self.full_cache_dirty
            && !had_extinct_restore
            && !(self.render_opts.show_flags && !affected_flag_cids.is_empty())
        {
            let w = self.map_data.width;
            let h = self.map_data.height;
            let mut min_x = w;
            let mut min_y = h;
            let mut max_x = 0usize;
            let mut max_y = 0usize;
            for &px in &all_indices {
                let x = px % w;
                let y = px / w;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            let pad = 16usize;
            self.mark_dirty_bbox(
                min_x.saturating_sub(pad),
                min_y.saturating_sub(pad),
                (max_x + 1 + pad).min(w),
                (max_y + 1 + pad).min(h),
            );
        } else {
            self.invalidate_render_cache();
        }

        all_indices
    }

    pub fn occupy_province(&mut self, pid: &str, occupier_cid: &str) {
        if self.is_sea_province(pid, None) {
            return;
        }
        let Some(c_hex) = self.map_data.countries.get(occupier_cid).map(|c| c.color_hex.clone()) else {
            return;
        };
        let owner = self.map_data.ownership.get(pid).map(|s| s.as_str());
        if owner == Some(occupier_cid) {
            self.deoccupy_province(pid);
            return;
        }
        self.map_data.occupations.insert(pid.to_string(), occupier_cid.to_string());
        self.map_data.ensure_stripe_grid();
        let occ_rgb = hex_to_rgb(&c_hex);
        let w = self.map_data.width;
        let h = self.map_data.height;
        let mut min_x = w;
        let mut min_y = h;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut any = false;
        if let Some(&ni) = self.map_data.pid_to_num.get(pid) {
            self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                let o = px * 3;
                if self.map_data.flat_stripe_grid[px] {
                    self.map_data.arr_political[o] = occ_rgb[0];
                    self.map_data.arr_political[o + 1] = occ_rgb[1];
                    self.map_data.arr_political[o + 2] = occ_rgb[2];
                } else {
                    self.map_data.arr_political[o] = self.map_data.arr_political_base[o];
                    self.map_data.arr_political[o + 1] = self.map_data.arr_political_base[o + 1];
                    self.map_data.arr_political[o + 2] = self.map_data.arr_political_base[o + 2];
                }
                let x = px % w;
                let y = px / w;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                any = true;
            });
        }
        if any && self.render_opts.map_mode == "political" && !self.full_cache_dirty {
            self.mark_dirty_bbox(
                min_x.saturating_sub(8),
                min_y.saturating_sub(8),
                (max_x + 9).min(w),
                (max_y + 9).min(h),
            );
        } else if any {
            self.invalidate_render_cache();
        }
    }

    pub fn deoccupy_province(&mut self, pid: &str) {
        if self.map_data.occupations.remove(pid).is_none() {
            return;
        }
        let w = self.map_data.width;
        let h = self.map_data.height;
        let mut min_x = w;
        let mut min_y = h;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut any = false;
        if let Some(&ni) = self.map_data.pid_to_num.get(pid) {
            self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                let o = px * 3;
                self.map_data.arr_political[o] = self.map_data.arr_political_base[o];
                self.map_data.arr_political[o + 1] = self.map_data.arr_political_base[o + 1];
                self.map_data.arr_political[o + 2] = self.map_data.arr_political_base[o + 2];
                let x = px % w;
                let y = px / w;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                any = true;
            });
        }
        if any && self.render_opts.map_mode == "political" && !self.full_cache_dirty {
            self.mark_dirty_bbox(
                min_x.saturating_sub(8),
                min_y.saturating_sub(8),
                (max_x + 9).min(w),
                (max_y + 9).min(h),
            );
        } else if any {
            self.invalidate_render_cache();
        }
    }

    pub fn set_country_color(&mut self, cid: &str, hex_col: &str) {
        let Some(c) = self.map_data.countries.get_mut(cid) else { return; };
        c.color_hex = hex_col.to_uppercase();
        let new_rgb = hex_to_rgb(&c.color_hex);

        let pids: Vec<String> = self
            .map_data
            .ownership
            .iter()
            .filter(|(p, o)| o.as_str() == cid && !self.is_sea_province(p, None))
            .map(|(p, _)| p.clone())
            .collect();
        for p in pids {
            if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                    let o = px * 3;
                    self.map_data.arr_political_base[o] = new_rgb[0];
                    self.map_data.arr_political_base[o + 1] = new_rgb[1];
                    self.map_data.arr_political_base[o + 2] = new_rgb[2];
                    self.map_data.arr_political[o] = new_rgb[0];
                    self.map_data.arr_political[o + 1] = new_rgb[1];
                    self.map_data.arr_political[o + 2] = new_rgb[2];
                });
            }
        }

        // Update vassals that inherit suzerain's color/shade
        let vassals: Vec<(String, String, Option<u32>)> = self
            .map_data
            .countries
            .iter()
            .filter(|(_, vc)| vc.vassal_of.as_deref() == Some(cid))
            .map(|(vid, vc)| (vid.clone(), vc.vassal_mode.clone().unwrap_or_else(|| "shade".to_string()), vc.vassal_shade_idx))
            .collect();
        for (vid, vmode, v_sidx) in vassals {
            let vrgb = if vmode == "shade" {
                get_vassal_shade(new_rgb, v_sidx.unwrap_or(0))
            } else {
                new_rgb
            };
            let vhex = rgb_to_hex(vrgb);
            if let Some(vc) = self.map_data.countries.get_mut(&vid) {
                vc.color_hex = vhex;
            }
            let vpids: Vec<String> = self
                .map_data
                .ownership
                .iter()
                .filter(|(p, o)| o.as_str() == vid && !self.is_sea_province(p, None))
                .map(|(p, _)| p.clone())
                .collect();
            for p in vpids {
                if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                    self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                        let o = px * 3;
                        self.map_data.arr_political_base[o] = vrgb[0];
                        self.map_data.arr_political_base[o + 1] = vrgb[1];
                        self.map_data.arr_political_base[o + 2] = vrgb[2];
                        self.map_data.arr_political[o] = vrgb[0];
                        self.map_data.arr_political[o + 1] = vrgb[1];
                        self.map_data.arr_political[o + 2] = vrgb[2];
                    });
                }
            }
        }

        if self.render_opts.show_flags {
            render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
        }
        refresh_all_occupation_stripes(&mut self.map_data);
        self.invalidate_render_cache();
    }

    pub fn apply_vassalization(&mut self, suzerain_cid: &str, target_cid: &str) {
        if !self.map_data.countries.contains_key(suzerain_cid)
            || !self.map_data.countries.contains_key(target_cid)
        {
            return;
        }
        let s_name = self.map_data.countries[suzerain_cid].name.clone();
        let t_name = self.map_data.countries[target_cid].name.clone();
        self.record_history(&format!("Вассалитет: {} -> {}", t_name, s_name));

        let suzerain_hex = self.map_data.countries[suzerain_cid].color_hex.clone();
        let suzerain_rgb = hex_to_rgb(&suzerain_hex);
        let mode_val = self.vassal_mode.clone();

        let used_shades: AHashSet<u32> = self
            .map_data
            .countries
            .iter()
            .filter(|(vcid, vc)| vc.vassal_of.as_deref() == Some(suzerain_cid) && vcid.as_str() != target_cid)
            .filter_map(|(_, vc)| vc.vassal_shade_idx)
            .collect();

        let mut shade_idx = 0u32;
        if mode_val == "shade" {
            while used_shades.contains(&shade_idx) {
                shade_idx += 1;
            }
        }
        let new_vassal_rgb = if mode_val == "shade" {
            get_vassal_shade(suzerain_rgb, shade_idx)
        } else {
            suzerain_rgb
        };
        let new_vassal_hex = rgb_to_hex(new_vassal_rgb);

        let orig_flag_saved = self.map_data.country_flags.get(target_cid).cloned();
        if let Some(t_data) = self.map_data.countries.get_mut(target_cid) {
            if t_data.orig_vassal_color_hex.is_none() {
                t_data.orig_vassal_color_hex = Some(t_data.color_hex.clone());
            }
            if t_data.orig_vassal_flag.is_none() {
                t_data.orig_vassal_flag = orig_flag_saved;
            }
            t_data.vassal_of = Some(suzerain_cid.to_string());
            t_data.vassal_mode = Some(mode_val.clone());
            if mode_val == "shade" {
                t_data.vassal_shade_idx = Some(shade_idx);
            }
            t_data.color_hex = new_vassal_hex;
        }

        let v_pids: Vec<String> = self
            .map_data
            .ownership
            .iter()
            .filter(|(p, c)| c.as_str() == target_cid && !self.is_sea_province(p, None))
            .map(|(p, _)| p.clone())
            .collect();
        for p in v_pids {
            if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                    let o = px * 3;
                    self.map_data.arr_political_base[o] = new_vassal_rgb[0];
                    self.map_data.arr_political_base[o + 1] = new_vassal_rgb[1];
                    self.map_data.arr_political_base[o + 2] = new_vassal_rgb[2];
                    self.map_data.arr_political[o] = new_vassal_rgb[0];
                    self.map_data.arr_political[o + 1] = new_vassal_rgb[1];
                    self.map_data.arr_political[o + 2] = new_vassal_rgb[2];
                });
            }
        }

        self.flag_cache.components_cache.clear();
        self.flag_cache.resize_cache.clear();

        let suz_flag = self.map_data.country_flags.get(suzerain_cid).cloned();
        if mode_val == "color" {
            self.map_data.country_flags.remove(target_cid);
            if self.render_opts.show_flags && suz_flag.is_some() {
                render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, suzerain_cid, false, None);
            }
        } else if mode_val == "shade" {
            self.map_data.country_flags.remove(target_cid);
            if self.render_opts.show_flags {
                render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, target_cid, false, None);
                if suz_flag.is_some() {
                    render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, suzerain_cid, false, None);
                }
            }
        } else if mode_val == "flag" {
            if let Some(sf) = suz_flag {
                self.map_data.country_flags.insert(target_cid.to_string(), sf);
                if self.render_opts.show_flags {
                    render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, target_cid, false, None);
                }
            } else {
                self.map_data.country_flags.remove(target_cid);
            }
        }

        refresh_all_occupation_stripes(&mut self.map_data);
        self.update_borders(false);
        self.invalidate_render_cache();
        self.recompute_country_stats();
        self.status_text = format!("👑 «{}» теперь вассал «{}»!", t_name, s_name);
    }

    pub fn unvassalize_country(&mut self, cid: &str) {
        let Some(c_name) = self.map_data.countries.get(cid).filter(|c| c.vassal_of.is_some()).map(|c| c.name.clone()) else {
            return;
        };
        self.record_history(&format!("Освобождение вассала {}", c_name));
        self.generate_next_available_color();
        let fallback_hex = self.new_country_color.clone();

        let (orig_hex, orig_flag) = {
            let c = self.map_data.countries.get_mut(cid).unwrap();
            c.vassal_of = None;
            c.vassal_mode = None;
            c.vassal_shade_idx = None;
            let oh = c.orig_vassal_color_hex.take().unwrap_or(fallback_hex);
            c.color_hex = oh.clone();
            let of = c.orig_vassal_flag.take();
            (oh, of)
        };
        let new_rgb = hex_to_rgb(&orig_hex);
        let v_pids: Vec<String> = self
            .map_data
            .ownership
            .iter()
            .filter(|(p, o)| o.as_str() == cid && !self.is_sea_province(p, None))
            .map(|(p, _)| p.clone())
            .collect();
        for p in v_pids {
            if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                    let o = px * 3;
                    self.map_data.arr_political_base[o] = new_rgb[0];
                    self.map_data.arr_political_base[o + 1] = new_rgb[1];
                    self.map_data.arr_political_base[o + 2] = new_rgb[2];
                    self.map_data.arr_political[o] = new_rgb[0];
                    self.map_data.arr_political[o + 1] = new_rgb[1];
                    self.map_data.arr_political[o + 2] = new_rgb[2];
                });
            }
        }
        self.flag_cache.components_cache.clear();
        self.flag_cache.resize_cache.clear();
        if let Some(f) = orig_flag {
            self.map_data.country_flags.insert(cid.to_string(), f);
        } else {
            self.map_data.country_flags.remove(cid);
        }
        if self.render_opts.show_flags {
            render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
        }
        refresh_all_occupation_stripes(&mut self.map_data);
        self.update_borders(false);
        self.invalidate_render_cache();
        self.recompute_country_stats();
        self.status_text = format!("🕊️ Государство «{}» освобождено от вассалитета!", c_name);
    }

    pub fn unvassalize_all_of_country(&mut self, suzerain_cid: &str) {
        let vassal_cids: Vec<String> = self
            .map_data
            .countries
            .iter()
            .filter(|(_, vc)| vc.vassal_of.as_deref() == Some(suzerain_cid))
            .map(|(k, _)| k.clone())
            .collect();
        if vassal_cids.is_empty() {
            self.status_text = "ℹ️ У выбранной страны нет вассалов.".to_string();
            return;
        }
        let s_name = self.map_data.countries[suzerain_cid].name.clone();
        self.record_history(&format!("🔓 Освободить всех вассалов: {}", s_name));
        for vcid in &vassal_cids {
            self.generate_next_available_color();
            let fallback = self.new_country_color.clone();
            let (orig_hex, orig_flag) = {
                let c = self.map_data.countries.get_mut(vcid).unwrap();
                c.vassal_of = None;
                c.vassal_mode = None;
                c.vassal_shade_idx = None;
                let oh = c.orig_vassal_color_hex.take().unwrap_or(fallback);
                c.color_hex = oh.clone();
                (oh, c.orig_vassal_flag.take())
            };
            let new_rgb = hex_to_rgb(&orig_hex);
            let vpids: Vec<String> = self
                .map_data
                .ownership
                .iter()
                .filter(|(p, o)| o.as_str() == vcid.as_str() && !self.is_sea_province(p, None))
                .map(|(p, _)| p.clone())
                .collect();
            for p in vpids {
                if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                    self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                        let o = px * 3;
                        self.map_data.arr_political_base[o] = new_rgb[0];
                        self.map_data.arr_political_base[o + 1] = new_rgb[1];
                        self.map_data.arr_political_base[o + 2] = new_rgb[2];
                        self.map_data.arr_political[o] = new_rgb[0];
                        self.map_data.arr_political[o + 1] = new_rgb[1];
                        self.map_data.arr_political[o + 2] = new_rgb[2];
                    });
                }
            }
            if let Some(f) = orig_flag {
                self.map_data.country_flags.insert(vcid.clone(), f);
            } else {
                self.map_data.country_flags.remove(vcid);
            }
        }
        self.flag_cache.components_cache.clear();
        self.flag_cache.resize_cache.clear();
        if self.render_opts.show_flags {
            render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
        }
        refresh_all_occupation_stripes(&mut self.map_data);
        self.update_borders(false);
        self.invalidate_render_cache();
        self.recompute_country_stats();
        self.status_text = format!("🔓 Освобождено вассалов: {} ({}).", s_name, vassal_cids.len());
    }

    pub fn capitulate_country(&mut self, target_cid: &str) {
        let Some(active_cid) = self.active_country_id.clone() else {
            self.status_text = "⚠️ Сначала выберите активную страну-победителя!".to_string();
            return;
        };
        if target_cid == active_cid || !self.map_data.countries.contains_key(target_cid) {
            return;
        }
        let mut children: AHashMap<String, Vec<String>> = AHashMap::new();
        for (cid, cdata) in &self.map_data.countries {
            if let Some(ref vof) = cdata.vassal_of {
                children.entry(vof.clone()).or_default().push(cid.clone());
            }
        }
        let mut to_cap = AHashSet::new();
        to_cap.insert(target_cid.to_string());
        let mut q = VecDeque::new();
        q.push_back(target_cid.to_string());
        while let Some(cur) = q.pop_front() {
            if let Some(chs) = children.get(&cur) {
                for ch in chs {
                    if to_cap.insert(ch.clone()) {
                        q.push_back(ch.clone());
                    }
                }
            }
        }

        let target_pids: Vec<String> = self
            .map_data
            .ownership
            .iter()
            .filter(|(p, cid)| to_cap.contains(*cid) && !self.sea_pids.contains(*p))
            .map(|(p, _)| p.clone())
            .collect();
        if target_pids.is_empty() {
            return;
        }
        let t_name = self.map_data.countries[target_cid].name.clone();
        self.record_history(&format!("🏳️ Капитуляция: {}", t_name));

        if self.war_brush_style == "annex_border" {
            self.recolor_provinces_inplace(&target_pids, &active_cid, true, false, false);
        } else {
            for pid in &target_pids {
                self.occupy_province(pid, &active_cid);
            }
        }
        self.recompute_country_stats();
        self.status_text = format!("🏳️ «{}» капитулировали ({} пров.)!", t_name, target_pids.len());
    }

    pub fn peace_all_territories(&mut self) {
        let has_stripes = !self.map_data.occupations.is_empty();
        let mut war_groups: AHashMap<String, Vec<String>> = AHashMap::new();
        for (p, bent) in &self.map_data.border_entity {
            if let Some(orig_c_raw) = bent.strip_prefix("WAR_") {
                let cur_own = self.map_data.ownership.get(p).map(|s| s.as_str()).unwrap_or("");
                let mut orig_c = orig_c_raw.to_string();
                if orig_c.is_empty() || !self.map_data.countries.contains_key(&orig_c) || orig_c == cur_own {
                    if let Some(cand) = self.map_data.original_ownership.get(p) {
                        if self.map_data.countries.contains_key(cand) && cand != cur_own {
                            orig_c = cand.clone();
                        }
                    }
                }
                if self.map_data.countries.contains_key(&orig_c) {
                    war_groups.entry(orig_c).or_default().push(p.clone());
                }
            }
        }
        if !has_stripes && war_groups.is_empty() {
            self.status_text = "🕊️ На карте нет оккупированных территорий.".to_string();
            return;
        }
        self.record_history("🕊️ Мир (возврат территорий)");
        if has_stripes {
            let occ_pids: Vec<String> = self.map_data.occupations.keys().cloned().collect();
            self.map_data.occupations.clear();
            for p in occ_pids {
                if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                    self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                        let o = px * 3;
                        self.map_data.arr_political[o] = self.map_data.arr_political_base[o];
                        self.map_data.arr_political[o + 1] = self.map_data.arr_political_base[o + 1];
                        self.map_data.arr_political[o + 2] = self.map_data.arr_political_base[o + 2];
                    });
                }
            }
        }
        if !war_groups.is_empty() {
            for (orig_c, r_pids) in war_groups {
                self.recolor_provinces_inplace(&r_pids, &orig_c, false, true, true);
            }
            if self.render_opts.show_flags {
                render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
            }
            if self.has_active_borders() {
                self.update_borders(false);
            }
        }
        self.invalidate_render_cache();
        self.recompute_country_stats();
        self.status_text = "🕊️ Мир заключён! Все оккупированные территории возвращены владельцам.".to_string();
    }

    pub fn delete_country_by_id(&mut self, cid: &str) {
        if !self.map_data.countries.contains_key(cid) {
            return;
        }
        let cname = self.map_data.countries[cid].name.clone();
        self.record_history(&format!("Удаление страны {}", cname));
        let neutral_cid = self
            .map_data
            .countries
            .keys()
            .find(|k| k.as_str() != cid)
            .cloned();
        if let Some(nc) = neutral_cid {
            let owned_pids: Vec<String> = self
                .map_data
                .ownership
                .iter()
                .filter(|(_, o)| o.as_str() == cid)
                .map(|(p, _)| p.clone())
                .collect();
            if !owned_pids.is_empty() {
                self.recolor_provinces_inplace(&owned_pids, &nc, false, true, false);
            }
        }
        self.map_data.countries.remove(cid);
        self.map_data.country_flags.remove(cid);
        self.map_data.country_flag_paths.remove(cid);
        self.map_data.flag_transforms.remove(cid);
        if self.active_country_id.as_deref() == Some(cid) {
            self.pick_initial_active_country();
        }
        self.recompute_country_stats();
        self.invalidate_render_cache();
        self.status_text = format!("🗑️ Страна «{}» удалена.", cname);
    }

    pub fn purge_empty_countries(&mut self) -> usize {
        let empty_cids: Vec<String> = self
            .map_data
            .countries
            .keys()
            .filter(|cid| {
                let (owned, occ) = self.country_stats.get(*cid).copied().unwrap_or((0, 0));
                owned == 0 && occ == 0
            })
            .cloned()
            .collect();
        if empty_cids.is_empty() {
            self.status_text = "ℹ️ Пустых стран (0 пров.) не найдено.".to_string();
            return 0;
        }
        self.record_history(&format!("Удаление пустых стран ({})", empty_cids.len()));
        let cnt = empty_cids.len();
        for cid in &empty_cids {
            self.map_data.countries.remove(cid);
            self.map_data.country_flags.remove(cid);
            self.map_data.country_flag_paths.remove(cid);
            self.map_data.flag_transforms.remove(cid);
            if self.inspector_selected_cid.as_deref() == Some(cid.as_str()) {
                self.inspector_selected_cid = None;
            }
        }
        let valid_cids: AHashSet<String> = self.map_data.countries.keys().cloned().collect();
        for c in self.map_data.countries.values_mut() {
            if let Some(ref vz) = c.vassal_of {
                if !valid_cids.contains(vz) {
                    c.vassal_of = None;
                }
            }
        }
        if let Some(ref aid) = self.active_country_id {
            if !self.map_data.countries.contains_key(aid) {
                self.pick_initial_active_country();
            }
        }
        self.recompute_country_stats();
        self.invalidate_render_cache();
        self.status_text = format!("🧹 Удалено пустых стран (нет на карте): {}", cnt);
        cnt
    }

    // --- Pointer interaction on map ---
    pub fn pid_at_map_coord(&self, mx: i32, my: i32) -> Option<String> {
        let w = self.map_data.width as i32;
        let h = self.map_data.height as i32;
        if mx < 0 || my < 0 || mx >= w || my >= h {
            return None;
        }
        let idx = (my * w + mx) as usize;
        let num = *self.map_data.prov_map_2d.get(idx)? as usize;
        self.map_data.num_to_pid.get(num).cloned()
    }

    pub fn update_hover(&mut self, mx: i32, my: i32) {
        let w = self.map_data.width as i32;
        let h = self.map_data.height as i32;
        if mx < 0 || my < 0 || mx >= w || my >= h {
            self.hover_coords = "—".to_string();
            return;
        }
        self.hover_coords = format!("X: {}, Y: {}", mx, my);
        let Some(pid) = self.pid_at_map_coord(mx, my) else { return; };
        if self.is_sea_province(&pid, Some((mx as usize, my as usize))) {
            self.hover_info = format!("🌊 Море ({})", pid);
            return;
        }
        let owner_cid = self.map_data.ownership.get(&pid).map(|s| s.as_str()).unwrap_or("—");
        let owner_name = self
            .map_data
            .countries
            .get(owner_cid)
            .map(|c| c.name.as_str())
            .unwrap_or("Нет");
        let r_hex = self
            .map_data
            .provinces
            .get(&pid)
            .map(|p| p.region_color.as_str())
            .unwrap_or("");
        let r_name = self.map_data.regions.get(r_hex).map(|r| r.name.as_str()).unwrap_or("");
        let occ_txt = self
            .map_data
            .occupations
            .get(&pid)
            .and_then(|oc| self.map_data.countries.get(oc))
            .map(|c| format!(" | ⚔️ Окк: {}", c.name))
            .unwrap_or_default();
        self.hover_info = format!("{} | 🏛️ {} | 🌐 {}{}", pid, owner_name, r_name, occ_txt);
    }

    pub fn on_map_left_press(&mut self, mx: i32, my: i32, shift: bool) {
        let w = self.map_data.width as i32;
        let h = self.map_data.height as i32;
        if mx < 0 || my < 0 || mx >= w || my >= h {
            return;
        }

        // Special modes intercept LMB first
        if self.war_council.placing_points {
            self.war_council.waypoints.push((mx, my));
            self.war_council.status_text = format!("Точек наступления: {}", self.war_council.waypoints.len());
            return;
        }
        if self.nuke.targeting_active {
            if self.nuke.use_waypoints {
                self.nuke.waypoints.push((mx, my));
                self.status_text = if self.nuke.waypoints.len() == 1 {
                    "🚀 Шахта пуска выбрана! Кликните ЛКМ для добавления целей 🎯.".to_string()
                } else {
                    format!("🎯 Добавлена цель #{}. Нажмите «ПУСК РАКЕТ» в окне Ядерного удара.", self.nuke.waypoints.len() - 1)
                };
            } else {
                self.launch_nuclear_salvo(vec![(mx, my)], None);
            }
            return;
        }
        if self.active_tool == ToolId::PickSea {
            self.finish_pick_sea(mx as usize, my as usize);
            return;
        }

        let Some(pid) = self.pid_at_map_coord(mx, my) else { return; };

        if self.templates.place_active {
            self.execute_template_click(&pid, shift);
            return;
        }
        if let Some(assign) = self.tribes.assign_mode {
            self.execute_tribe_click(&pid, assign);
            return;
        }

        if self.is_sea_province(&pid, Some((mx as usize, my as usize))) {
            self.status_text = "🌊 Это море — рисование на морских провинциях заблокировано.".to_string();
            return;
        }

        let current_owner = self.map_data.ownership.get(&pid).cloned();

        // Special single-click tools
        match self.active_tool {
            ToolId::Eyedropper => {
                if let Some(cid) = current_owner {
                    if let Some(c) = self.map_data.countries.get(&cid) {
                        self.active_country_id = Some(cid.clone());
                        self.active_tool = ToolId::BrushProvince;
                        self.status_text = format!("💉 Выбрана страна: {}", c.name);
                    } else {
                        self.status_text = format!("⚠️ Страна «{}» отсутствует в списке стран.", cid);
                    }
                }
                return;
            }
            ToolId::RenameCountry => {
                if let Some(cid) = current_owner {
                    let name = self.map_data.countries.get(&cid).map(|c| c.name.clone()).unwrap_or_default();
                    self.rename_modal = RenameModal { open: true, cid, input: name };
                    self.active_tool = ToolId::BrushProvince;
                }
                return;
            }
            ToolId::Vassal => {
                if let Some(cid) = current_owner {
                    if self.vassal_step == 1 || self.vassal_suzerain_cid.is_none() {
                        self.vassal_suzerain_cid = Some(cid.clone());
                        self.vassal_step = 2;
                        let s_name = self.map_data.countries.get(&cid).map(|c| c.name.as_str()).unwrap_or("");
                        self.status_text = format!("👑 Сюзерен: «{}». Кликните по стране-ВАССАЛУ (ПКМ — отмена).", s_name);
                    } else if let Some(s_cid) = self.vassal_suzerain_cid.clone() {
                        if s_cid == cid {
                            self.status_text = "⚠️ Страна не может быть вассалом самой себя!".to_string();
                        } else {
                            self.apply_vassalization(&s_cid, &cid);
                        }
                    }
                }
                return;
            }
            ToolId::Unvassal => {
                if let Some(cid) = current_owner {
                    self.unvassalize_country(&cid);
                    self.active_tool = ToolId::BrushProvince;
                }
                return;
            }
            ToolId::UnvassalAll => {
                if let Some(cid) = current_owner {
                    self.unvassalize_all_of_country(&cid);
                }
                return;
            }
            ToolId::Capitulate => {
                if let Some(cid) = current_owner {
                    self.capitulate_country(&cid);
                }
                return;
            }
            ToolId::MoveFlag => {
                if !self.render_opts.show_flags {
                    self.render_opts.show_flags = true;
                    render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
                    self.invalidate_render_cache();
                }
                if let Some(cid) = current_owner {
                    if let Some(root_cid) = get_root_flag_holder(&self.map_data, &cid) {
                        let comp_key = get_country_component_for_pid(
                            &mut self.map_data,
                            &self.sea_pids,
                            &mut self.flag_cache,
                            &root_cid,
                            &pid,
                        );
                        let trans = get_comp_flag_transform(&self.map_data, &root_cid, comp_key.as_deref());
                        self.record_history("Сдвиг флага");
                        self.is_painting_drag = true;
                        self.drag_move_flag_cid = Some(root_cid);
                        self.drag_move_flag_comp_key = comp_key;
                        self.drag_move_flag_start_map = (mx, my);
                        self.drag_move_flag_orig_ox = trans.ox;
                        self.drag_move_flag_orig_oy = trans.oy;
                        self.drag_move_flag_all = shift;
                    }
                }
                return;
            }
            _ => {}
        }

        // Painting / editing tools
        self.is_painting_drag = true;
        self.drag_visited_pids.clear();
        self.drag_affected_flag_cids.clear();
        self.drag_last_pid = Some(pid.clone());
        self.drag_last_coord = Some((mx, my));
        self.drag_target_owner_id = current_owner.clone();
        self.drag_target_sub_id = self.map_data.border_entity.get(&pid).cloned();
        self.drag_war_occupy_mode = Some(!self.map_data.occupations.contains_key(&pid));
        let is_war_liberate = self.active_country_id.as_deref() == current_owner.as_deref()
            && self.map_data.border_entity.get(&pid).map(|b| b.starts_with("WAR_")).unwrap_or(false);
        self.drag_war_annex_liberate = Some(is_war_liberate);

        if self.active_tool == ToolId::AddCountry {
            self.record_history("Новая страна");
            let new_cid = format!("C_{}", self.new_country_counter);
            self.new_country_counter += 1;
            let hex = self.new_country_color.clone();
            let name = get_color_name(&hex);
            self.map_data.countries.insert(new_cid.clone(), Country::new(new_cid.clone(), name, hex));
            self.active_country_id = Some(new_cid.clone());
            self.current_created_country_id = Some(new_cid);
        } else {
            self.record_history(self.active_tool.display_name());
        }

        if self.active_tool == ToolId::DrawBorder {
            self.custom_div_counter += 1;
            self.drag_div_id = Some(format!("DIV_{}", self.custom_div_counter));
            if !self.render_opts.show_internal_borders {
                self.render_opts.show_internal_borders = true;
            }
        }

        self.execute_tool_at_pid(&pid, shift);
    }

    pub fn on_map_left_drag(&mut self, mx: i32, my: i32, shift: bool) {
        if !self.is_painting_drag {
            return;
        }
        if self.active_tool == ToolId::MoveFlag {
            if let Some(ref root_cid) = self.drag_move_flag_cid.clone() {
                let dx = mx - self.drag_move_flag_start_map.0;
                let dy = my - self.drag_move_flag_start_map.1;
                let new_ox = self.drag_move_flag_orig_ox + dx;
                let new_oy = self.drag_move_flag_orig_oy + dy;
                if self.drag_move_flag_all {
                    let keys: Vec<String> = self
                        .flag_cache
                        .components_cache
                        .get(root_cid)
                        .map(|v| v.iter().map(|c| c.comp_key.clone()).collect())
                        .unwrap_or_default();
                    for ck in keys {
                        set_comp_flag_transform(&mut self.map_data, root_cid, Some(&ck), new_ox, new_oy, 1.0);
                    }
                    set_comp_flag_transform(&mut self.map_data, root_cid, None, new_ox, new_oy, 1.0);
                    render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, root_cid, true, None);
                } else {
                    let ck = self.drag_move_flag_comp_key.as_deref();
                    set_comp_flag_transform(&mut self.map_data, root_cid, ck, new_ox, new_oy, 1.0);
                    render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, root_cid, true, ck);
                }
                self.invalidate_render_cache();
            }
            return;
        }

        let prev = self.drag_last_coord.replace((mx, my));
        if let Some((px, py)) = prev {
            let dx = mx - px;
            let dy = my - py;
            let dist = dx.abs().max(dy.abs());
            if dist > 1 {
                let steps = dist.min(30);
                for s in 1..=steps {
                    let ix = px + (dx * s) / steps;
                    let iy = py + (dy * s) / steps;
                    if let Some(p_id) = self.pid_at_map_coord(ix, iy) {
                        if !self.is_sea_province(&p_id, Some((ix as usize, iy as usize)))
                            && self.drag_last_pid.as_deref() != Some(p_id.as_str())
                        {
                            self.drag_last_pid = Some(p_id.clone());
                            self.execute_tool_at_pid(&p_id, shift);
                        }
                    }
                }
                return;
            }
        }

        let Some(pid) = self.pid_at_map_coord(mx, my) else { return; };
        if self.is_sea_province(&pid, Some((mx as usize, my as usize))) {
            return;
        }
        if self.drag_last_pid.as_deref() == Some(pid.as_str()) {
            return;
        }
        self.drag_last_pid = Some(pid.clone());
        self.execute_tool_at_pid(&pid, shift);
    }

    pub fn on_map_left_release(&mut self) {
        if !self.is_painting_drag {
            return;
        }
        self.is_painting_drag = false;
        if self.active_tool == ToolId::MoveFlag {
            if let Some(ref root_cid) = self.drag_move_flag_cid.take() {
                render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, root_cid, false, None);
                self.invalidate_render_cache();
            }
        }
        if !self.drag_affected_flag_cids.is_empty() && self.render_opts.show_flags {
            let cids: Vec<String> = self.drag_affected_flag_cids.drain().collect();
            for fc in cids {
                render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, &fc, false, None);
            }
            self.invalidate_render_cache();
        }
        if self.active_tool == ToolId::AddCountry {
            self.current_created_country_id = None;
            self.active_tool = ToolId::BrushProvince;
            self.generate_next_available_color();
        }
        if self.has_active_borders() {
            self.update_borders(false);
        }
        self.invalidate_render_cache();
        self.recompute_country_stats();
    }

    pub fn on_map_double_click(&mut self, mx: i32, my: i32) {
        if self.active_tool == ToolId::MoveFlag {
            if let Some(pid) = self.pid_at_map_coord(mx, my) {
                if let Some(cid) = self.map_data.ownership.get(&pid).cloned() {
                    if let Some(root_cid) = get_root_flag_holder(&self.map_data, &cid) {
                        let ck = get_country_component_for_pid(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, &root_cid, &pid);
                        set_comp_flag_transform(&mut self.map_data, &root_cid, ck.as_deref(), 0, 0, 1.0);
                        render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, &root_cid, false, ck.as_deref());
                        self.invalidate_render_cache();
                        self.status_text = "🖐️ Сдвиг флага сброшен в (0, 0).".to_string();
                    }
                }
            }
        }
    }

    fn execute_tool_at_pid(&mut self, pid: &str, shift: bool) {
        let Some(active_cid) = self.active_country_id.clone() else { return; };
        if !self.map_data.countries.contains_key(&active_cid) {
            return;
        }
        let rad = self.brush_size.clamp(1, 10);

        match self.active_tool {
            ToolId::AddCountry | ToolId::BrushProvince => {
                let raw: Vec<String> = self.map_data.get_provinces_in_radius(pid, rad).into_iter().collect();
                let pieces = self.map_data.get_same_province_pieces(&raw, &self.sea_pids);
                let fresh: Vec<String> = pieces
                    .into_iter()
                    .filter(|p| self.drag_visited_pids.insert(p.clone()))
                    .collect();
                if !fresh.is_empty() {
                    self.recolor_provinces_inplace(&fresh, &active_cid, false, false, false);
                }
            }
            ToolId::ClaimCountryProvince => {
                let Some(ref target_owner) = self.drag_target_owner_id.clone() else { return; };
                let target_sub = self.drag_target_sub_id.clone();
                let raw = self.map_data.get_provinces_in_radius(pid, rad);
                let filtered: Vec<String> = raw
                    .into_iter()
                    .filter(|p| !self.sea_pids.contains(p))
                    .filter(|p| self.map_data.ownership.get(p) == Some(target_owner))
                    .filter(|p| shift || target_sub.as_ref() == self.map_data.border_entity.get(p))
                    .collect();
                let pieces = self.map_data.get_same_province_pieces(&filtered, &self.sea_pids);
                let fresh: Vec<String> = pieces
                    .into_iter()
                    .filter(|p| !self.sea_pids.contains(p))
                    .filter(|p| self.map_data.ownership.get(p) == Some(target_owner))
                    .filter(|p| shift || target_sub.as_ref() == self.map_data.border_entity.get(p))
                    .filter(|p| self.drag_visited_pids.insert(p.clone()))
                    .collect();
                if !fresh.is_empty() {
                    self.recolor_provinces_inplace(&fresh, &active_cid, false, false, false);
                }
            }
            ToolId::ClaimEntireRegion => {
                if let Some(r_hex) = self.map_data.provinces.get(pid).map(|p| p.region_color.clone()) {
                    let rpids: Vec<String> = self
                        .map_data
                        .region_provinces
                        .get(&r_hex)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|p| !self.sea_pids.contains(p))
                        .collect();
                    if !rpids.is_empty() {
                        self.recolor_provinces_inplace(&rpids, &active_cid, false, false, false);
                    }
                }
            }
            ToolId::ClaimCountryRegion => {
                let cur_owner = self.map_data.ownership.get(pid).cloned();
                let cur_sub = self.map_data.border_entity.get(pid).cloned();
                if let (Some(r_hex), Some(co)) = (
                    self.map_data.provinces.get(pid).map(|p| p.region_color.clone()),
                    cur_owner,
                ) {
                    let rpids: Vec<String> = self
                        .map_data
                        .region_provinces
                        .get(&r_hex)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|p| !self.sea_pids.contains(p))
                        .filter(|p| self.map_data.ownership.get(p).map(|s| s.as_str()) == Some(co.as_str()))
                        .filter(|p| shift || cur_sub.as_ref() == self.map_data.border_entity.get(p))
                        .collect();
                    if !rpids.is_empty() {
                        self.recolor_provinces_inplace(&rpids, &active_cid, false, false, false);
                    }
                }
            }
            ToolId::WarBrush => {
                let w_style = self.war_brush_style.clone();
                if w_style == "stripes" {
                    let occupy = self.drag_war_occupy_mode.unwrap_or(true);
                    let targets: Vec<String> = if shift {
                        if let Some(co) = self.map_data.ownership.get(pid).cloned() {
                            self.map_data
                                .get_connected_flood_fill(pid, &co, &active_cid, false, false, false)
                                .into_iter()
                                .collect()
                        } else {
                            Vec::new()
                        }
                    } else {
                        let raw: Vec<String> = self.map_data.get_provinces_in_radius(pid, rad).into_iter().collect();
                        self.map_data.get_same_province_pieces(&raw, &self.sea_pids)
                    };
                    for tp in targets {
                        if !self.drag_visited_pids.insert(tp.clone()) {
                            continue;
                        }
                        if occupy {
                            self.occupy_province(&tp, &active_cid);
                        } else {
                            self.deoccupy_province(&tp);
                        }
                    }
                } else if w_style == "annex_border" {
                    let liberate = self.drag_war_annex_liberate.unwrap_or(false);
                    let raw: Vec<String> = self.map_data.get_provinces_in_radius(pid, rad).into_iter().collect();
                    let pieces = self.map_data.get_same_province_pieces(&raw, &self.sea_pids);
                    let mut to_annex = Vec::new();
                    let mut to_return: AHashMap<String, Vec<String>> = AHashMap::new();
                    for p in pieces {
                        if !self.drag_visited_pids.insert(p.clone()) {
                            continue;
                        }
                        if liberate {
                            if self.map_data.ownership.get(&p).map(|s| s.as_str()) == Some(active_cid.as_str()) {
                                if let Some(bent) = self.map_data.border_entity.get(&p) {
                                    if let Some(prev_c) = bent.strip_prefix("WAR_") {
                                        if self.map_data.countries.contains_key(prev_c) {
                                            to_return.entry(prev_c.to_string()).or_default().push(p);
                                        }
                                    }
                                }
                            }
                        } else if self.map_data.ownership.get(&p).map(|s| s.as_str()) != Some(active_cid.as_str()) {
                            to_annex.push(p);
                        }
                    }
                    if !to_annex.is_empty() {
                        self.recolor_provinces_inplace(&to_annex, &active_cid, true, false, false);
                    }
                    for (prev_c, rpids) in to_return {
                        self.recolor_provinces_inplace(&rpids, &prev_c, false, true, false);
                    }
                } else {
                    // annex_clean
                    let raw: Vec<String> = self.map_data.get_provinces_in_radius(pid, rad).into_iter().collect();
                    let pieces = self.map_data.get_same_province_pieces(&raw, &self.sea_pids);
                    let fresh: Vec<String> = pieces
                        .into_iter()
                        .filter(|p| self.drag_visited_pids.insert(p.clone()))
                        .collect();
                    if !fresh.is_empty() {
                        self.recolor_provinces_inplace(&fresh, &active_cid, false, true, false);
                    }
                }
            }
            ToolId::FloodFill => {
                if let Some(co) = self.map_data.ownership.get(pid).cloned() {
                    let area: Vec<String> = self
                        .map_data
                        .get_connected_flood_fill(pid, &co, &active_cid, false, false, !shift)
                        .into_iter()
                        .collect();
                    if !area.is_empty() {
                        self.recolor_provinces_inplace(&area, &active_cid, false, false, false);
                    }
                }
            }
            ToolId::FillCountry => {
                if let Some(co) = self.map_data.ownership.get(pid).cloned() {
                    let c_pids: Vec<String> = self
                        .map_data
                        .ownership
                        .iter()
                        .filter(|(p, o)| o.as_str() == co.as_str() && !self.sea_pids.contains(*p))
                        .map(|(p, _)| p.clone())
                        .collect();
                    if !c_pids.is_empty() {
                        self.recolor_provinces_inplace(&c_pids, &active_cid, false, false, false);
                    }
                }
            }
            ToolId::DrawBorder => {
                let Some(div_id) = self.drag_div_id.clone() else { return; };
                let Some(target_owner) = self.drag_target_owner_id.clone() else { return; };
                let raw = self.map_data.get_provinces_in_radius(pid, rad);
                let mut changed = false;
                for p in raw {
                    if !self.sea_pids.contains(&p)
                        && self.map_data.ownership.get(&p).map(|s| s.as_str()) == Some(target_owner.as_str())
                    {
                        self.map_data.border_entity.insert(p.clone(), div_id.clone());
                        if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                            let s_int = self.map_data.get_or_create_cid_int(&target_owner, Some(&div_id));
                            self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                                self.map_data.arr_owner_idx[px] = s_int;
                            });
                        }
                        changed = true;
                    }
                }
                if changed {
                    self.border_caches.clear_luts();
                    self.update_borders(true);
                    self.invalidate_render_cache();
                }
            }
            ToolId::EraseBorder => {
                let Some(cur_owner) = self.map_data.ownership.get(pid).cloned() else { return; };
                let cur_ent = self.map_data.border_entity.get(pid).cloned().unwrap_or_else(|| cur_owner.clone());
                let targets: Vec<String> = if shift {
                    self.map_data
                        .ownership
                        .iter()
                        .filter(|(p, o)| {
                            o.as_str() == cur_owner.as_str()
                                && self.map_data.border_entity.get(*p).map(|s| s.as_str()) == Some(cur_ent.as_str())
                        })
                        .map(|(p, _)| p.clone())
                        .collect()
                } else {
                    self.map_data
                        .get_provinces_in_radius(pid, rad)
                        .into_iter()
                        .filter(|p| self.map_data.ownership.get(p).map(|s| s.as_str()) == Some(cur_owner.as_str()))
                        .collect()
                };
                // Pick neighbor entity in same country if different, else cur_owner
                let mut replacement = cur_owner.clone();
                if !shift {
                    if let Some(nbs) = self.map_data.adjacency.get(pid) {
                        for nb in nbs {
                            if self.map_data.ownership.get(nb).map(|s| s.as_str()) == Some(cur_owner.as_str()) {
                                let nb_ent = self.map_data.border_entity.get(nb).cloned().unwrap_or_else(|| cur_owner.clone());
                                if nb_ent != cur_ent {
                                    replacement = nb_ent;
                                    break;
                                }
                            }
                        }
                    }
                }
                for p in targets {
                    self.map_data.border_entity.insert(p.clone(), replacement.clone());
                    if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                        let s_int = self.map_data.get_or_create_cid_int(&cur_owner, Some(&replacement));
                        self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                            self.map_data.arr_owner_idx[px] = s_int;
                        });
                    }
                }
                self.border_caches.clear_luts();
                self.update_borders(true);
                self.invalidate_render_cache();
            }
            ToolId::EraseFill => {
                let Some(cur_owner) = self.map_data.ownership.get(pid).cloned() else { return; };
                let targets: Vec<String> = if shift {
                    self.map_data
                        .ownership
                        .iter()
                        .filter(|(p, o)| o.as_str() == cur_owner.as_str() && !self.sea_pids.contains(*p))
                        .map(|(p, _)| p.clone())
                        .collect()
                } else {
                    self.map_data
                        .get_connected_flood_fill(pid, &cur_owner, &cur_owner, false, false, true)
                        .into_iter()
                        .collect()
                };
                for p in targets {
                    self.map_data.border_entity.insert(p.clone(), cur_owner.clone());
                    if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                        let s_int = self.map_data.get_or_create_cid_int(&cur_owner, None);
                        self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                            self.map_data.arr_owner_idx[px] = s_int;
                        });
                    }
                }
                self.border_caches.clear_luts();
                self.update_borders(false);
                self.invalidate_render_cache();
            }
            _ => {}
        }
    }

    pub fn execute_template_click(&mut self, pid: &str, shift: bool) {
        if self.templates.groups.is_empty() {
            self.status_text = "⚠️ Сначала загрузите файл шаблона стран!".to_string();
            return;
        }
        let Some(&tpl_col) = self.templates.pid_to_tpl_rgb.get(pid) else { return; };
        let cur_owner = self.map_data.ownership.get(pid).cloned();
        let cur_bent = self.map_data.border_entity.get(pid).cloned();

        self.record_history("🗺️ Шаблон стран");
        if self.templates.release_all {
            let mut released = 0usize;
            let groups: Vec<(u32, Vec<String>)> = self.templates.groups.iter().map(|(&k, v)| (k, v.clone())).collect();
            for (col_u32, gpids) in groups {
                let filt: Vec<String> = if self.templates.mode == "partial" {
                    gpids
                        .into_iter()
                        .filter(|p| self.map_data.ownership.get(p) == cur_owner.as_ref())
                        .filter(|p| shift || self.map_data.border_entity.get(p) == cur_bent.as_ref())
                        .collect()
                } else {
                    gpids
                };
                if filt.is_empty() {
                    continue;
                }
                self.templates.template_counter += 1;
                let tcid = format!("T_{}", self.templates.template_counter);
                let hex = rgb_to_hex(crate::color::u32_to_rgb(col_u32));
                self.map_data.countries.insert(tcid.clone(), Country::new(tcid.clone(), get_color_name(&hex), hex));
                self.recolor_provinces_inplace(&filt, &tcid, false, false, true);
                released += 1;
            }
            if self.render_opts.show_flags {
                render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
            }
            self.update_borders(false);
            self.invalidate_render_cache();
            self.recompute_country_stats();
            self.status_text = format!("🗺️ Освобождено стран из шаблона: {}", released);
        } else {
            let gpids = self.templates.groups.get(&tpl_col).cloned().unwrap_or_default();
            let filt: Vec<String> = if self.templates.mode == "partial" {
                gpids
                    .into_iter()
                    .filter(|p| self.map_data.ownership.get(p) == cur_owner.as_ref())
                    .filter(|p| shift || self.map_data.border_entity.get(p) == cur_bent.as_ref())
                    .collect()
            } else {
                gpids
            };
            if filt.is_empty() {
                return;
            }
            self.templates.template_counter += 1;
            let tcid = format!("T_{}", self.templates.template_counter);
            let hex = rgb_to_hex(crate::color::u32_to_rgb(tpl_col));
            self.map_data.countries.insert(tcid.clone(), Country::new(tcid.clone(), get_color_name(&hex), hex));
            self.active_country_id = Some(tcid.clone());
            self.recolor_provinces_inplace(&filt, &tcid, false, false, false);
            self.recompute_country_stats();
            self.status_text = format!("🗺️ Создана страна {} по шаблону ({} пров.).", tcid, filt.len());
        }
    }

    pub fn execute_tribe_click(&mut self, pid: &str, assign: bool) {
        let Some(cid) = self.map_data.ownership.get(pid).cloned() else { return; };
        if assign {
            self.set_country_as_tribe(&cid);
        } else {
            self.restore_tribe_country(&cid);
        }
    }

    pub fn set_country_as_tribe(&mut self, cid: &str) {
        let Some(c) = self.map_data.countries.get(cid) else { return; };
        if c.is_tribe {
            return;
        }
        let cname = c.name.clone();
        self.record_history(&format!("🏕️ Племя: {}", cname));
        let waste_hex = self.tribes.wasteland_hex.clone();
        if let Some(c_mut) = self.map_data.countries.get_mut(cid) {
            c_mut.orig_tribe_color_hex = Some(c_mut.color_hex.clone());
            c_mut.tribe_border_hex = Some(c_mut.color_hex.clone());
            c_mut.color_hex = waste_hex.clone();
            c_mut.is_tribe = true;
        }
        self.repaint_country_pixels(cid, hex_to_rgb(&waste_hex));
        self.update_borders(false);
        self.invalidate_render_cache();
        self.status_text = format!("🏕️ «{}» отмечена как племя (Vic3).", cname);
    }

    pub fn restore_tribe_country(&mut self, cid: &str) {
        let Some(c) = self.map_data.countries.get(cid) else { return; };
        if !c.is_tribe {
            return;
        }
        let cname = c.name.clone();
        let orig = c.orig_tribe_color_hex.clone().unwrap_or_else(|| "#888888".to_string());
        self.record_history(&format!("🏕️ Убрать племя: {}", cname));
        if let Some(c_mut) = self.map_data.countries.get_mut(cid) {
            c_mut.is_tribe = false;
            c_mut.color_hex = orig.clone();
            c_mut.tribe_border_hex = None;
            c_mut.orig_tribe_color_hex = None;
        }
        self.repaint_country_pixels(cid, hex_to_rgb(&orig));
        self.update_borders(false);
        self.invalidate_render_cache();
        self.status_text = format!("🏛️ «{}» восстановлена как обычное государство.", cname);
    }

    fn repaint_country_pixels(&mut self, cid: &str, rgb: [u8; 3]) {
        let pids: Vec<String> = self
            .map_data
            .ownership
            .iter()
            .filter(|(p, o)| o.as_str() == cid && !self.is_sea_province(p, None))
            .map(|(p, _)| p.clone())
            .collect();
        for p in pids {
            if let Some(&ni) = self.map_data.pid_to_num.get(&p) {
                self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                    let o = px * 3;
                    self.map_data.arr_political_base[o] = rgb[0];
                    self.map_data.arr_political_base[o + 1] = rgb[1];
                    self.map_data.arr_political_base[o + 2] = rgb[2];
                    self.map_data.arr_political[o] = rgb[0];
                    self.map_data.arr_political[o + 1] = rgb[1];
                    self.map_data.arr_political[o + 2] = rgb[2];
                });
            }
        }
        if self.render_opts.show_flags && self.map_data.country_flags.contains_key(cid) {
            render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, cid, false, None);
        }
        refresh_all_occupation_stripes(&mut self.map_data);
    }

    pub fn launch_nuclear_salvo(&mut self, targets: Vec<(i32, i32)>, base_pos: Option<(f32, f32)>) {
        if targets.is_empty() {
            return;
        }
        let phase = if base_pos.is_some() {
            NukeAnimPhase::MissileFlight
        } else {
            NukeAnimPhase::Detonation
        };
        let bp = base_pos.unwrap_or((targets[0].0 as f32, targets[0].1 as f32));
        self.nuke.active_anim = Some(ActiveNukeAnim {
            phase,
            start_time: Instant::now(),
            base_pos: bp,
            targets,
            blast_radius: self.nuke.blast_radius,
            radiation_radius: self.nuke.radiation_radius,
            wasteland_applied: false,
        });
    }

    pub fn tick_animations(&mut self, ctx: &egui::Context) {
        // War council animation
        if self.war_council.anim_active && !self.war_council.anim_paused {
            let elapsed = self.war_council.last_step_time.elapsed().as_millis() as u64;
            if elapsed >= self.war_council.speed_ms {
                self.war_council.last_step_time = Instant::now();
                if self.war_council.anim_cur_frame >= self.war_council.anim_frames.len() {
                    self.war_council.anim_active = false;
                    self.war_council.battle_icon_pos = None;
                    if self.has_active_borders() {
                        self.update_borders(false);
                    }
                    self.invalidate_render_cache();
                    self.recompute_country_stats();
                    self.war_council.status_text = format!(
                        "🏆 ПОБЕДА! Захвачено {} пров.",
                        self.war_council.touched_pids.len()
                    );
                } else if let Some(active_cid) = self.active_country_id.clone() {
                    let frame_pids = self.war_council.anim_frames[self.war_council.anim_cur_frame].clone();
                    for pid in &frame_pids {
                        self.war_council.touched_pids.insert(pid.clone());
                        if self.war_council.style == "stripes" {
                            self.occupy_province(pid, &active_cid);
                        } else {
                            let all_p = self.map_data.get_same_province_pieces(&[pid.clone()], &self.sea_pids);
                            for ap in &all_p {
                                self.war_council.touched_pids.insert(ap.clone());
                            }
                            self.recolor_provinces_inplace(&all_p, &active_cid, false, false, false);
                        }
                    }
                    if let Some(last_p) = frame_pids.last().and_then(|p| self.map_data.provinces.get(p)) {
                        self.war_council.battle_icon_pos = Some((last_p.center.0 as i32, last_p.center.1 as i32));
                    }
                    self.war_council.anim_cur_frame += 1;
                    self.war_council.status_text = format!(
                        "Идёт наступление... шаг {}/{} (взято {} пров.)",
                        self.war_council.anim_cur_frame,
                        self.war_council.anim_frames.len(),
                        self.war_council.touched_pids.len()
                    );
                    self.recompute_country_stats();
                }
            }
            ctx.request_repaint();
        }

        // Nuclear strike animation
        let mut finish_nuke = false;
        let mut apply_wasteland_targets: Option<(Vec<(i32, i32)>, i32)> = None;
        if let Some(ref mut anim) = self.nuke.active_anim {
            let secs = anim.start_time.elapsed().as_secs_f32();
            match anim.phase {
                NukeAnimPhase::MissileFlight => {
                    if secs >= 1.1 {
                        anim.phase = NukeAnimPhase::Detonation;
                        anim.start_time = Instant::now();
                    }
                }
                NukeAnimPhase::Detonation => {
                    if secs >= 0.45 && !anim.wasteland_applied {
                        anim.wasteland_applied = true;
                        if self.nuke.create_wasteland {
                            apply_wasteland_targets = Some((anim.targets.clone(), anim.blast_radius));
                        }
                    }
                    if secs >= 1.4 {
                        finish_nuke = true;
                    }
                }
            }
            ctx.request_repaint();
        }

        if let Some((targets, r_blast)) = apply_wasteland_targets {
            self.apply_nuke_wasteland_batch(&targets, r_blast);
        }

        if finish_nuke {
            if let Some(anim) = self.nuke.active_anim.take() {
                for (tx, ty) in anim.targets {
                    self.nuke.craters.push(NukeCrater {
                        x: tx,
                        y: ty,
                        r: anim.blast_radius,
                        rad_r: anim.radiation_radius,
                        show_icon: true,
                        show_radius: true,
                    });
                }
                self.status_text = format!("☢️ Ядерный удар нанесён! Кратеров: {}", self.nuke.craters.len());
            }
        }
        let export_msg = self.render_3d.pending.lock().last_export_status.take();
        if let Some(msg) = export_msg {
            self.status_text = msg;
            if self.export_modal.restore_2d_after_3d_export {
                self.export_modal.restore_2d_after_3d_export = false;
                self.set_3d_mode(false, None);
            }
        }
        if self.render_3d.enabled && self.render_3d.animated_water {
            ctx.request_repaint_after(std::time::Duration::from_millis(25));
        }
    }

    pub fn apply_nuke_wasteland_batch(&mut self, targets: &[(i32, i32)], r_blast: i32) {
        let mut all_pids = AHashSet::new();
        for &(ox, oy) in targets {
            let pids = collect_nuke_wasteland_pids(
                &self.map_data,
                &self.sea_pids,
                ox,
                oy,
                if self.nuke.wasteland_radius > 0 { self.nuke.wasteland_radius } else { r_blast },
                self.nuke.wasteland_whole_region,
                self.nuke.wasteland_max_provinces,
            );
            for p in pids {
                all_pids.insert(p);
            }
        }
        if all_pids.is_empty() {
            return;
        }
        let cid = "WASTELAND".to_string();
        let w_name = if self.nuke.wasteland_name.trim().is_empty() {
            "Пустошь".to_string()
        } else {
            self.nuke.wasteland_name.trim().to_string()
        };
        let w_color = if self.nuke.wasteland_color.trim().is_empty() {
            "#2A2D2B".to_string()
        } else {
            self.nuke.wasteland_color.trim().to_string()
        };
        self.map_data
            .countries
            .entry(cid.clone())
            .and_modify(|c| {
                c.name = w_name.clone();
                c.color_hex = w_color.clone();
            })
            .or_insert_with(|| Country::new(cid.clone(), w_name, w_color));

        self.record_history("☢️ Ядерный удар");
        let list: Vec<String> = all_pids.into_iter().collect();
        self.recolor_provinces_inplace(&list, &cid, false, false, false);
        self.recompute_country_stats();
    }

    pub fn add_layer_from_file(&mut self, path: &Path, tab: LayerTab) -> Result<(), String> {
        let ltype = if tab == LayerTab::Provinces { "provinces" } else { "regions" };
        let layer = prepare_layer_from_file(
            path,
            ltype,
            self.map_data.width,
            self.map_data.height,
            &self.map_data.base_arr_provincial,
            &self.map_data.base_arr_regional,
            self.sea_color_rgb,
            None,
            None,
            true,
            &mut self.layer_id_counter,
        )?;
        let lname = layer.name.clone();
        if tab == LayerTab::Provinces {
            self.province_layers.push(layer);
        } else {
            self.region_layers.push(layer);
        }
        self.active_layer_tab = tab;
        self.rebuild_layers();
        self.status_text = format!("📑 Добавлен слой «{}» ({} пров.).", lname, self.map_data.num_provinces);
        Ok(())
    }

    pub fn rebuild_layers(&mut self) {
        rebuild_province_layer_data(
            &mut self.map_data,
            &self.province_layers,
            &self.region_layers,
            &mut self.sea_pids,
            self.sea_color_rgb,
        );
        self.flag_cache.components_cache.clear();
        self.border_caches.clear_luts();
        if !self.map_data.occupations.is_empty() {
            refresh_all_occupation_stripes(&mut self.map_data);
        }
        self.update_sea_mask();
        self.update_sea_edges();
        if self.has_active_borders() {
            self.update_borders(false);
        }
        self.invalidate_render_cache();
        self.recompute_country_stats();
    }

    pub fn merge_layer(&mut self, lid: &str, tab: LayerTab) {
        let n_px = self.map_data.width * self.map_data.height;
        if tab == LayerTab::Provinces {
            if let Some(pos) = self.province_layers.iter().position(|l| l.id == lid) {
                let l = self.province_layers.remove(pos);
                let has_init = self.map_data.arr_countries_initial.len() == n_px * 3;
                for i in 0..n_px {
                    if l.layer_mask[i] {
                        let o = i * 3;
                        self.map_data.base_arr_provincial[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                        self.map_data.baked_arr_provincial[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                        if has_init {
                            self.map_data.arr_countries_initial[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                        }
                    }
                }
                self.rebuild_layers();
                self.map_data.base_prov_map_2d = self.map_data.prov_map_2d.clone();
                self.map_data.base_num_to_pid = self.map_data.num_to_pid.clone();
                self.status_text = format!("⬇️ Слой «{}» слит с базовой картой.", l.name);
            }
        } else if let Some(pos) = self.region_layers.iter().position(|l| l.id == lid) {
            let l = self.region_layers.remove(pos);
            for i in 0..n_px {
                if l.layer_mask[i] {
                    let o = i * 3;
                    self.map_data.base_arr_regional[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                    self.map_data.baked_arr_regional[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                }
            }
            self.rebuild_layers();
            self.status_text = format!("⬇️ Слой регионов «{}» слит с базовой картой.", l.name);
        }
    }

    pub fn merge_all_active_layers(&mut self) {
        let n_px = self.map_data.width * self.map_data.height;
        let mut cnt = 0usize;
        let mut kept_p = Vec::new();
        for l in self.province_layers.drain(..) {
            if l.enabled {
                let has_init = self.map_data.arr_countries_initial.len() == n_px * 3;
                for i in 0..n_px {
                    if l.layer_mask[i] {
                        let o = i * 3;
                        self.map_data.base_arr_provincial[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                        self.map_data.baked_arr_provincial[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                        if has_init {
                            self.map_data.arr_countries_initial[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                        }
                    }
                }
                cnt += 1;
            } else {
                kept_p.push(l);
            }
        }
        self.province_layers = kept_p;

        let mut kept_r = Vec::new();
        for l in self.region_layers.drain(..) {
            if l.enabled {
                for i in 0..n_px {
                    if l.layer_mask[i] {
                        let o = i * 3;
                        self.map_data.base_arr_regional[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                        self.map_data.baked_arr_regional[o..o + 3].copy_from_slice(&l.raw_arr[o..o + 3]);
                    }
                }
                cnt += 1;
            } else {
                kept_r.push(l);
            }
        }
        self.region_layers = kept_r;

        if cnt > 0 {
            self.rebuild_layers();
            self.map_data.base_prov_map_2d = self.map_data.prov_map_2d.clone();
            self.map_data.base_num_to_pid = self.map_data.num_to_pid.clone();
            self.status_text = format!("⬇️ Слито активных слоёв: {}", cnt);
        } else {
            self.status_text = "ℹ️ Нет активных слоёв для слияния.".to_string();
        }
    }

    pub fn ensure_3d_assets(&mut self) {
        let w = self.map_data.width;
        let h = self.map_data.height;
        if !self.render_3d.enabled || w == 0 || h == 0 {
            return;
        }
        let mode = self.style_engine.style_mode.clone();
        let game_dir = self.style_engine.get_game_path(&mode).map(String::from);
        let mod_dir = if self.style_engine.use_mod_overlay {
            self.style_engine.get_mod_path(&mode).map(String::from)
        } else {
            None
        };
        let desired_key = (
            mode.clone(),
            game_dir,
            mod_dir,
            w,
            h,
            self.style_engine.flip_y,
            self.sea_mask.is_some(),
        );
        if self.render_3d.loaded_assets_key.as_ref() == Some(&desired_key) {
            return;
        }
        let assets = match mode.as_str() {
            "hoi4" => load_hoi4_3d_assets(&self.style_engine, self.sea_mask.as_deref(), w, h),
            "vic2" => load_vic2_3d_assets(&self.style_engine, self.sea_mask.as_deref(), w, h),
            _ => {
                if self.render_opts.show_water_texture {
                    self.builtin_tex.adapt_to_size(w, h);
                }
                let bw = if self.render_opts.show_water_texture {
                    self.builtin_tex.water_full.as_deref()
                } else {
                    None
                };
                load_clean_3d_assets(self.sea_mask.as_deref(), bw, w, h)
            }
        };
        let arc = std::sync::Arc::new(assets);
        self.status_text = arc.status_summary.clone();
        self.render_3d.pending.lock().assets = Some(std::sync::Arc::clone(&arc));
        self.render_3d.current_assets = Some(arc);
        self.render_3d.loaded_assets_key = Some(desired_key);
        self.render_3d.gpu_map_uploaded = false;
        self.refresh_3d_borders();
    }

    pub fn start_3d_export_dialog(&mut self, ctx: &egui::Context) {
        self.start_3d_export_dialog_ex(ctx, false);
    }

    pub fn start_3d_export_dialog_ex(&mut self, ctx: &egui::Context, flat_full_map: bool) {
        let default_name = if flat_full_map { "map_3d_full.png" } else { "map_3d_screenshot.png" };
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .add_filter("WEBP", &["webp"])
            .set_file_name(default_name)
            .save_file()
        else {
            return;
        };

        if !self.render_3d.enabled {
            self.export_modal.restore_2d_after_3d_export = true;
            self.set_3d_mode(true, None);
        }

        let (ew, eh) = if flat_full_map {
            let mw = self.map_data.width.max(64) as u32;
            let mh = self.map_data.height.max(64) as u32;
            let cap = 8192u32;
            if mw > cap || mh > cap {
                let s = (cap as f32 / mw as f32).min(cap as f32 / mh as f32);
                (((mw as f32 * s).round() as u32).max(64), ((mh as f32 * s).round() as u32).max(64))
            } else {
                (mw, mh)
            }
        } else {
            match self.export_modal.export_3d_res {
                0 => {
                    let r = self.render_3d.last_viewport_rect;
                    let ppp = ctx.pixels_per_point();
                    if r.width() > 64.0 && r.height() > 64.0 {
                        ((r.width() * ppp).round() as u32, (r.height() * ppp).round() as u32)
                    } else {
                        (1920, 1080)
                    }
                }
                1 => (1920, 1080),
                3 => (3840, 2160),
                _ => (2560, 1440),
            }
        };

        self.render_3d.pending.lock().export_request = Some(crate::renderer_3d::Export3dRequest {
            path,
            width: ew,
            height: eh,
            camera: self.render_3d.camera.clone(),
            flat_full_map,
        });
        self.status_text = if flat_full_map {
            format!("⏳ Экспортируем полную карту в 3D-стиле ({}×{})...", ew, eh)
        } else {
            format!("⏳ Рендерим 3D-скриншот ({}×{})...", ew, eh)
        };
        ctx.request_repaint();
    }

    pub fn sync_with_game_map(&mut self, mode: &str) {
        let Some((prov_path, src)) = self
            .style_engine
            .find_mod_first_with_source(mode, &["provinces.bmp", "provinces.png"], true)
        else {
            self.status_text = format!("❌ Не найден provinces.bmp для {}", mode);
            return;
        };
        let reg_path = self
            .current_reg_path
            .clone()
            .unwrap_or_else(|| prov_path.clone());
        let cntr_path = self
            .current_cntr_path
            .clone()
            .unwrap_or_else(|| prov_path.clone());

        if let Err(e) = self.load_maps_from_files(&prov_path, &reg_path, &cntr_path) {
            self.status_text = format!("❌ Ошибка синхронизации карты: {}", e);
            return;
        }

        // Mark sea provinces from definition.csv if present
        if let Some((def_path, _)) = self
            .style_engine
            .find_mod_first_with_source(mode, &["definition.csv"], true)
        {
            if let Ok(text) = std::fs::read_to_string(&def_path) {
                self.sea_pids.clear();
                for line in text.lines() {
                    let parts: Vec<&str> = line.split(';').collect();
                    if parts.len() >= 5 {
                        let kind = parts[4].trim().to_ascii_lowercase();
                        if kind == "sea" || kind == "lake" {
                            if let (Ok(r), Ok(g), Ok(b)) = (
                                parts[1].trim().parse::<u8>(),
                                parts[2].trim().parse::<u8>(),
                                parts[3].trim().parse::<u8>(),
                            ) {
                                let pid = format!("{:02X}{:02X}{:02X}", r, g, b);
                                if self.map_data.provinces.contains_key(&pid) {
                                    self.sea_pids.insert(pid);
                                }
                            }
                        }
                    }
                }
                self.update_sea_mask();
                self.update_sea_edges();
            }
        }

        self.render_opts.show_borders = true;
        self.set_3d_mode(true, Some(mode));
        self.update_borders(false);
        self.status_text = format!("🔄 Синхронизировано с {} ({})", mode.to_uppercase(), src);
    }

    pub fn refresh_3d_borders(&mut self) {
        if !self.render_3d.enabled || self.map_data.width == 0 || self.map_data.height == 0 {
            return;
        }
        if self.border_caches.border_curr_lut.len() != self.map_data.num_provinces
            || self.map_data.cached_reg_lut.is_none()
        {
            update_borders_mask(
                &mut self.map_data,
                &self.sea_pids,
                self.sea_mask.as_deref(),
                &self.render_opts,
                &mut self.border_caches,
                false,
                false,
            );
        }
        let b_up = crate::renderer_3d::build_border_ribbon_upload(
            &self.map_data,
            &self.border_caches,
            self.sea_mask.as_deref(),
            &self.render_opts,
            self.render_3d.current_assets.as_deref(),
            2,
            self.render_3d.vic2.show_coast_borders,
            self.render_3d.vic2.show_sea_borders,
        );
        self.render_3d.pending.lock().border_upload = Some(b_up);
    }

    pub fn set_3d_mode(&mut self, enable: bool, profile_mode: Option<&str>) {
        if let Some(m) = profile_mode {
            self.style_engine.style_mode = m.to_string();
            self.style_engine.invalidate_bake();
        }
        if enable {
            self.update_sea_mask();
            self.update_sea_edges();
        }
        self.render_3d.enabled = enable;
        self.render_3d.loaded_assets_key = None;
        self.render_3d.gpu_map_uploaded = false;
        self.invalidate_render_cache();
    }

    pub fn sync_gpu_texture(&mut self, ctx: &egui::Context) {
        let w = self.map_data.width;
        let h = self.map_data.height;
        if w == 0 || h == 0 {
            return;
        }
        let apply_2d_style = !self.render_3d.enabled;
        let apply_raster_borders = !self.render_3d.enabled;
        let tex_filter = match self.filter_mode {
            FilterMode::Nearest => TextureFilter::Nearest,
            FilterMode::Smooth => TextureFilter::Linear,
            FilterMode::Auto => {
                if self.zoom >= 1.25 {
                    TextureFilter::Nearest
                } else {
                    TextureFilter::Linear
                }
            }
        };
        let tex_opts = TextureOptions {
            magnification: tex_filter,
            minification: TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::ClampToEdge,
            mipmap_mode: None,
        };
        let filter_changed = self.last_tex_filter != Some(tex_filter);

        let want_ext_borders = self.render_opts.show_borders || self.render_opts.map_mode == "outline";

        if self.full_cache_dirty || self.full_rendered_rgba.len() != w * h || (!self.render_3d.enabled && self.map_texture.is_none()) {
            let fast = self.is_painting_drag && self.last_fast_render_time.elapsed().as_millis() < 40;
            let rgb = render_bbox_slice_ex(
                &self.map_data,
                self.sea_mask.as_deref(),
                &self.render_opts,
                &mut self.style_engine,
                &mut self.builtin_tex,
                &mut self.border_caches,
                None,
                fast,
                apply_2d_style,
                apply_raster_borders,
            );
            if self.full_rendered_rgba.len() != w * h {
                self.full_rendered_rgba.resize(w * h, Color32::BLACK);
            }
            self.full_rendered_rgba
                .par_iter_mut()
                .zip(rgb.par_chunks_exact(3))
                .for_each(|(dst, src)| {
                    *dst = Color32::from_rgb(src[0], src[1], src[2]);
                });
            if !self.render_3d.enabled {
                let img = ColorImage {
                    size: [w, h],
                    pixels: self.full_rendered_rgba.clone(),
                };
                if let Some(ref mut tex) = self.map_texture {
                    tex.set(img, tex_opts);
                } else {
                    self.map_texture = Some(ctx.load_texture("map_canvas", img, tex_opts));
                }
                self.map_lod_dirty = true;
            } else {
                let ext_borders = if want_ext_borders {
                    Some(self.border_caches.ext_border_indices.as_slice())
                } else {
                    None
                };
                self.render_3d.queue_full_map(
                    w,
                    h,
                    &self.full_rendered_rgba,
                    self.sea_mask.as_deref(),
                    ext_borders,
                );
                self.refresh_3d_borders();
            }
            self.last_tex_filter = Some(tex_filter);
            self.full_cache_dirty = false;
            self.dirty_bbox = None;
            self.last_fast_render_time = Instant::now();
        } else if let Some([bx0, by0, bx1, by1]) = self.dirty_bbox.take() {
            let bw = bx1.saturating_sub(bx0);
            let bh = by1.saturating_sub(by0);
            if bw > 0 && bh > 0 {
                let rgb = render_bbox_slice_ex(
                    &self.map_data,
                    self.sea_mask.as_deref(),
                    &self.render_opts,
                    &mut self.style_engine,
                    &mut self.builtin_tex,
                    &mut self.border_caches,
                    Some([bx0, by0, bx1, by1]),
                    self.is_painting_drag,
                    apply_2d_style,
                    apply_raster_borders,
                );
                let mut patch_pixels = Vec::with_capacity(bw * bh);
                for sy in 0..bh {
                    let fy = by0 + sy;
                    for sx in 0..bw {
                        let o = (sy * bw + sx) * 3;
                        let col = Color32::from_rgb(rgb[o], rgb[o + 1], rgb[o + 2]);
                        self.full_rendered_rgba[fy * w + (bx0 + sx)] = col;
                        patch_pixels.push(col);
                    }
                }
                if !self.render_3d.enabled {
                    if let Some(ref mut tex) = self.map_texture {
                        let patch = ColorImage {
                            size: [bw, bh],
                            pixels: patch_pixels,
                        };
                        tex.set_partial([bx0, by0], patch, tex_opts);
                    }
                    self.map_lod_dirty = true;
                } else {
                    let ext_borders = if want_ext_borders {
                        Some(self.border_caches.ext_border_indices.as_slice())
                    } else {
                        None
                    };
                    self.render_3d.queue_patch_map(
                        bx0,
                        by0,
                        bw,
                        bh,
                        w,
                        &self.full_rendered_rgba,
                        self.sea_mask.as_deref(),
                        ext_borders,
                    );
                    if !self.is_painting_drag {
                        self.refresh_3d_borders();
                    }
                }
                self.last_tex_filter = Some(tex_filter);
            }
        } else if self.render_3d.enabled && !self.render_3d.gpu_map_uploaded && self.full_rendered_rgba.len() == w * h {
            let ext_borders = if want_ext_borders {
                Some(self.border_caches.ext_border_indices.as_slice())
            } else {
                None
            };
            self.render_3d.queue_full_map(
                w,
                h,
                &self.full_rendered_rgba,
                self.sea_mask.as_deref(),
                ext_borders,
            );
        } else if filter_changed && !self.render_3d.enabled {
            if let Some(ref mut tex) = self.map_texture {
                let img = ColorImage {
                    size: [w, h],
                    pixels: self.full_rendered_rgba.clone(),
                };
                tex.set(img, tex_opts);
                self.last_tex_filter = Some(tex_filter);
            }
        }

        // Fast 2D zoomed-out half-res texture so panning/zooming 5632x2048 under wgpu runs at 120 FPS
        if !self.render_3d.enabled
            && !self.is_painting_drag
            && self.zoom < 0.65
            && (self.map_lod_dirty || self.map_texture_lod.is_none())
            && self.full_rendered_rgba.len() == w * h
        {
            let lw = (w / 2).max(1);
            let lh = (h / 2).max(1);
            let src = &self.full_rendered_rgba;
            let mut lod_px = vec![Color32::BLACK; lw * lh];
            lod_px.par_chunks_mut(lw).enumerate().for_each(|(y, row)| {
                let sy0 = (y * 2).min(h - 1);
                let sy1 = (sy0 + 1).min(h - 1);
                for x in 0..lw {
                    let sx0 = (x * 2).min(w - 1);
                    let sx1 = (sx0 + 1).min(w - 1);
                    let c0 = src[sy0 * w + sx0];
                    let c1 = src[sy0 * w + sx1];
                    let c2 = src[sy1 * w + sx0];
                    let c3 = src[sy1 * w + sx1];
                    let r = ((c0.r() as u16 + c1.r() as u16 + c2.r() as u16 + c3.r() as u16) >> 2) as u8;
                    let g = ((c0.g() as u16 + c1.g() as u16 + c2.g() as u16 + c3.g() as u16) >> 2) as u8;
                    let b = ((c0.b() as u16 + c1.b() as u16 + c2.b() as u16 + c3.b() as u16) >> 2) as u8;
                    row[x] = Color32::from_rgb(r, g, b);
                }
            });
            let lod_img = ColorImage { size: [lw, lh], pixels: lod_px };
            let lod_opts = TextureOptions {
                magnification: TextureFilter::Linear,
                minification: TextureFilter::Linear,
                wrap_mode: egui::TextureWrapMode::ClampToEdge,
                mipmap_mode: None,
            };
            if let Some(ref mut tex) = self.map_texture_lod {
                tex.set(lod_img, lod_opts);
            } else {
                self.map_texture_lod = Some(ctx.load_texture("map_canvas_lod", lod_img, lod_opts));
            }
            self.map_lod_dirty = false;
        }
    }

    pub fn do_save_project(&mut self, name: &str) {
        let saves_root = self.app_dir.join("saves");
        match save_project(
            &saves_root,
            name,
            &mut self.map_data,
            &self.render_opts,
            &mut self.style_engine,
            &mut self.builtin_tex,
            &mut self.border_caches,
            &self.sea_pids,
            self.active_country_id.as_deref(),
            self.custom_div_counter,
            &self.province_layers,
            &self.region_layers,
            &self.nuke.craters,
            self.nuke.anim_radiation,
            self.nuke.radiation_radius,
            self.nuke.wasteland_radius,
            self.nuke.wasteland_whole_region,
            self.nuke.wasteland_max_provinces,
            self.nuke.use_waypoints,
        ) {
            Ok(()) => {
                self.current_save_name = Some(name.to_string());
                self.status_text = format!("💾 Проект «{}» сохранён в saves/{}!", name, name);
            }
            Err(e) => {
                self.status_text = format!("❌ Ошибка сохранения: {}", e);
            }
        }
    }

    pub fn do_load_project(&mut self, save_path: &Path) {
        let app_dir = self.app_dir.clone();
        let cp = self.current_prov_path.clone();
        let cr = self.current_reg_path.clone();
        match load_project(
            save_path,
            &app_dir,
            cp.as_deref(),
            cr.as_deref(),
            &mut self.map_data,
            &mut self.sea_pids,
            &mut self.layer_id_counter,
        ) {
            Ok(loaded) => {
                let p = loaded.project;
                self.province_layers = loaded.province_layers;
                self.region_layers = loaded.region_layers;
                // Do not drop TextureHandles mid-frame after draw_left_dock rendered them; unused entries are harmless.
                self.current_save_name = Some(p.name.clone());
                self.render_opts.map_mode = p.map_mode;
                self.active_country_id = p.active_country_id;
                self.render_opts.border_color_rgb = hex_to_rgb(&p.border_color);
                self.render_opts.show_borders = p.show_borders;
                self.render_opts.show_region_borders = p.show_region_borders;
                self.render_opts.show_province_borders = p.show_province_borders;
                self.render_opts.show_internal_borders = p.show_internal_borders;
                self.render_opts.show_flags = p.show_flags;
                self.render_opts.show_paper_texture = p.show_paper_texture || p.show_vic2_style;
                self.render_opts.show_water_texture = p.show_water_texture || p.show_vic2_style;
                self.render_opts.show_shadows = p.show_shadows;
                self.render_opts.shadow_sync_border_color = p.shadow_sync_border_color;
                self.render_opts.shadow_no_coast = p.shadow_no_coast;
                self.render_opts.vic3_border_width = p.vic3_border_width;
                self.tribes.wasteland_hex = p.vic3_wasteland_hex;
                self.tribes.border_width = p.vic3_border_width;
                self.custom_div_counter = p.custom_div_counter;
                self.sea_color_hex = p.sea_color_hex.clone();
                self.sea_color_rgb = p.sea_color_hex.as_deref().map(hex_to_rgb);
                self.render_opts.sea_color_rgb = self.sea_color_rgb;

                self.nuke.craters = p.nuke_craters;
                self.nuke.anim_radiation = p.nuke_anim_radiation;
                self.nuke.radiation_radius = p.nuke_radiation_radius;
                self.nuke.wasteland_radius = p.nuke_wasteland_radius;
                self.nuke.wasteland_whole_region = p.nuke_wasteland_whole_region;
                self.nuke.wasteland_max_provinces = p.nuke_wasteland_max_provinces;
                self.nuke.use_waypoints = p.nuke_use_waypoints;

                self.style_engine.style_mode = if p.game_style_mode == "vic2" || p.game_style_mode == "hoi4" {
                    if self.style_engine.get_game_path(&p.game_style_mode).is_some()
                        || self.style_engine.get_mod_path(&p.game_style_mode).is_some()
                    {
                        p.game_style_mode
                    } else {
                        "none".to_string()
                    }
                } else {
                    "none".to_string()
                };
                self.style_engine.hoi4_border_glow = p.game_style_hoi4_glow;
                self.style_engine.hoi4_glow_sync_border = p.game_style_hoi4_sync_border;
                self.style_engine.border_fx_no_coast = p.game_style_no_coast;
                self.style_engine.show_water = p.game_style_show_water;
                self.style_engine.water_tint = p.game_style_water_tint;
                self.style_engine.vic2_paper = p.game_style_vic2_paper;
                self.style_engine.flip_y = p.game_style_flip_y;
                self.style_engine.use_mod_overlay = p.game_style_use_mod;
                self.style_engine.invalidate_bake();

                self.flag_cache = FlagRenderCache::default();
                self.border_caches = BorderCaches::default();
                self.history.clear();

                if self.sea_color_rgb.is_none() {
                    self.auto_detect_sea();
                } else {
                    self.update_sea_mask();
                    self.update_sea_edges();
                }
                if self.render_opts.show_flags {
                    render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
                }
                self.update_borders(false);
                self.invalidate_render_cache();
                self.recompute_country_stats();
                self.viewport_initialized = false;
                self.status_text = format!("📂 Проект «{}» загружен!", p.name);
            }
            Err(e) => {
                self.status_text = format!("❌ Ошибка загрузки: {}", e);
            }
        }
    }

    pub fn open_color_picker(&mut self, target: ColorTarget, cid: Option<String>, initial_hex: &str, title: &str) {
        let rgb = hex_to_rgb(initial_hex);
        let (h, s, v) = crate::color::rgb_to_hsv(rgb);
        self.color_modal.open = true;
        self.color_modal.target = target;
        self.color_modal.target_cid = cid;
        self.color_modal.title = title.to_string();
        self.color_modal.h = h;
        self.color_modal.s = s;
        self.color_modal.v = v;
        self.color_modal.hex_input = initial_hex.to_uppercase();
    }

    pub fn open_flag_selector(&mut self, cid: &str) {
        let flags_dir = self.app_dir.join("flags");
        let mut presets = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&flags_dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file() {
                    if let Some(ext) = p.extension().and_then(|s| s.to_str()).map(|s| s.to_lowercase()) {
                        if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tga") {
                            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                            presets.push((name, p));
                        }
                    }
                }
            }
        }
        presets.sort_by(|a, b| a.0.cmp(&b.0));
        self.flag_modal.open = true;
        self.flag_modal.cid = cid.to_string();
        self.flag_modal.presets = presets;
    }

    pub fn assign_flag_to_country(&mut self, cid: &str, path: &Path) {
        if let Ok(img) = image::open(path) {
            self.record_history("Назначение флага");
            self.map_data.country_flags.insert(cid.to_string(), img.into_rgb8());
            self.map_data.country_flag_paths.insert(cid.to_string(), path.to_string_lossy().to_string());
            self.flag_cache.components_cache.remove(cid);
            self.flag_cache.resize_cache.clear();
            self.render_opts.show_flags = true;
            render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, cid, false, None);
            self.update_sea_mask();
            self.invalidate_render_cache();
            if let Some((ref mut k, _)) = self.active_flag_preview_tex {
                k.clear(); // force clean in-place reload at start of next frame without mid-frame drop
            }
            self.status_text = format!("🚩 Флаг назначен стране {}", cid);
        }
    }

    pub fn remove_flag_from_country(&mut self, cid: &str) {
        if self.map_data.country_flags.contains_key(cid) {
            self.record_history("Удаление флага");
            render_country_flag(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, false, cid, false, None);
            self.map_data.country_flags.remove(cid);
            self.map_data.country_flag_paths.remove(cid);
            self.flag_cache.components_cache.remove(cid);
            if let Some((ref mut k, _)) = self.active_flag_preview_tex {
                k.clear();
            }
            self.invalidate_render_cache();
        }
    }

    pub fn open_save_manager(&mut self) {
        let saves_root = self.app_dir.join("saves");
        let _ = std::fs::create_dir_all(&saves_root);
        self.save_modal.saves_cache = crate::project_io::list_saves(&saves_root);
        self.save_modal.name_input = self
            .current_save_name
            .clone()
            .unwrap_or_else(|| format!("save_{}", chrono::Local::now().format("%Y%m%d_%H%M")));
        self.save_modal.open = true;
    }
}

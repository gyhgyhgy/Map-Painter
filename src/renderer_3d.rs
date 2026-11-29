use bytemuck::{Pod, Zeroable};
use egui::{mutex::Mutex, Color32, Pos2, Rect};
use glam::{Mat4, Vec2, Vec3, Vec4};
use rayon::prelude::*;
use std::sync::Arc;
use std::time::Instant;
use wgpu::util::DeviceExt;

use crate::assets_3d::{Assets3dGpuData, Game3dProfile};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TerrainVertex {
    pub pos: [f32; 3], // x, y(computed from height_val in shader), z
    pub uv: [f32; 2],
    pub normal: [f32; 3],
    pub height_val: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Uniforms {
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],       // xyz, time_secs
    pub sun_dir: [f32; 4],          // xyz, relief_scale
    pub map_params: [f32; 4],       // half_w, show_coast_borders, water_level, terrain_opacity
    pub profile_flags: [f32; 4],    // profile_id (0/1/2), show_water, water_tint_enabled, vic2_paper
    pub water_tint_color: [f32; 4], // r, g, b, animated_water
    pub fx_flags: [f32; 4],         // hoi4_border_glow, fog_strength, show_rivers, has_sea_mask
    pub border_color: [f32; 4],     // r, g, b, show_ext_borders
    pub vic2_a: [f32; 4],           // sheet_strength, colormap_strength, paper_strength, sun_contrast
    pub vic2_b: [f32; 4],           // political_opacity, shore_surf_en, wave_speed, wave_strength
    pub vic2_c: [f32; 4],           // use_water_tex, anim_rivers_en, border_thickness, relief_light_en
}

#[derive(Clone, Debug)]
pub struct Vic2Settings {
    pub settings_open: bool,
    pub use_terrain_sheet: bool,
    pub sheet_strength: f32,
    pub use_colormap: bool,
    pub colormap_strength: f32,
    pub use_paper: bool,
    pub paper_strength: f32,
    pub use_relief_lighting: bool,
    pub sun_contrast: f32,
    pub use_political_tint: bool,
    pub political_opacity: f32,
    pub use_shore_surf: bool,
    pub use_water_texture: bool,
    pub wave_speed: f32,
    pub wave_strength: f32,
    pub use_animated_rivers: bool,
    pub border_thickness: f32,
    pub show_coast_borders: bool,
    pub show_sea_borders: bool,
}

impl Default for Vic2Settings {
    fn default() -> Self {
        Self {
            settings_open: false,
            use_terrain_sheet: true,
            sheet_strength: 0.60,
            use_colormap: true,
            colormap_strength: 0.72,
            use_paper: true,
            paper_strength: 0.65,
            use_relief_lighting: true,
            sun_contrast: 1.0,
            use_political_tint: true,
            political_opacity: 0.74,
            use_shore_surf: true,
            use_water_texture: true,
            wave_speed: 1.0,
            wave_strength: 1.0,
            use_animated_rivers: true,
            border_thickness: 1.0,
            show_coast_borders: true,
            show_sea_borders: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Camera3D {
    pub target: Vec2,
    pub distance: f32,
    pub pitch_deg: f32,
    pub yaw_deg: f32,
    pub fov_y_deg: f32,
    pub aspect: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            target: Vec2::ZERO,
            distance: 1.55,
            pitch_deg: 54.0,
            yaw_deg: 0.0,
            fov_y_deg: 38.0,
            aspect: 16.0 / 9.0,
        }
    }
}

impl Camera3D {
    pub fn reset_view(&mut self, pitch_deg: f32, yaw_deg: f32, distance: f32) {
        self.target = Vec2::ZERO;
        self.pitch_deg = pitch_deg.clamp(14.0, 89.0);
        self.yaw_deg = yaw_deg;
        self.distance = distance.clamp(0.05, 4.5);
    }

    pub fn eye_pos(&self) -> Vec3 {
        let pitch = self.pitch_deg.to_radians();
        let yaw = self.yaw_deg.to_radians();
        let horiz = self.distance * pitch.cos();
        let ey = self.distance * pitch.sin();
        let ex = self.target.x + horiz * yaw.sin();
        let ez = self.target.y + horiz * yaw.cos();
        Vec3::new(ex, ey, ez)
    }

    pub fn view_proj_mat(&self) -> Mat4 {
        let eye = self.eye_pos();
        let center = Vec3::new(self.target.x, 0.0, self.target.y);
        let view = Mat4::look_at_rh(eye, center, Vec3::Y);
        let proj = Mat4::perspective_rh(
            self.fov_y_deg.to_radians(),
            self.aspect.max(0.1),
            0.015,
            30.0,
        );
        proj * view
    }

    pub fn pan_screen_delta(&mut self, dx_norm: f32, dy_norm: f32, half_w: f32) {
        let yaw = self.yaw_deg.to_radians();
        let right = Vec2::new(yaw.cos(), -yaw.sin());
        let forward = Vec2::new(-yaw.sin(), -yaw.cos());
        let speed = self.distance * 1.1;
        self.target -= right * (dx_norm * speed * self.aspect);
        self.target += forward * (dy_norm * speed);
        self.target.x = self.target.x.clamp(-half_w * 1.05, half_w * 1.05);
        self.target.y = self.target.y.clamp(-1.05, 1.05);
    }

    pub fn screen_to_map_raycast(
        &self,
        screen_pos: Pos2,
        viewport: Rect,
        half_w: f32,
        relief_scale: f32,
        assets: Option<&Assets3dGpuData>,
        map_w: usize,
        map_h: usize,
    ) -> Option<(i32, i32)> {
        if viewport.width() <= 1.0 || viewport.height() <= 1.0 || map_w == 0 || map_h == 0 {
            return None;
        }
        let ndc_x = ((screen_pos.x - viewport.min.x) / viewport.width()) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((screen_pos.y - viewport.min.y) / viewport.height()) * 2.0;

        let vp = self.view_proj_mat();
        let inv_vp = vp.inverse();

        let p_near_h = inv_vp * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
        let p_far_h = inv_vp * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        if p_near_h.w.abs() < 1e-6 || p_far_h.w.abs() < 1e-6 {
            return None;
        }
        let p_near = p_near_h.truncate() / p_near_h.w;
        let p_far = p_far_h.truncate() / p_far_h.w;
        let ray_dir = (p_far - p_near).normalize();
        if ray_dir.y.abs() < 1e-4 {
            return None;
        }

        let y_top = relief_scale.max(0.05);
        let y_bot = -relief_scale.max(0.05) * 0.4;
        let t_a = ((y_top - p_near.y) / ray_dir.y).max(0.0);
        let t_b = ((y_bot - p_near.y) / ray_dir.y).max(0.0);
        let mut t0 = t_a.min(t_b);
        let mut t1 = t_a.max(t_b);

        if let Some(ass) = assets {
            let steps = 40;
            let dt = (t1 - t0) / steps as f32;
            let mut hit_t = None;
            let mut prev_t = t0;
            let mut prev_diff = 1.0f32;

            for i in 0..=steps {
                let t = t0 + dt * i as f32;
                let p = p_near + ray_dir * t;
                let u = (p.x / half_w + 1.0) * 0.5;
                let v = (p.z + 1.0) * 0.5;
                let h_val = ass.sample_height_uv(u, v);
                let ground_y = ((h_val - ass.water_level) * relief_scale).max(0.0);
                let diff = p.y - ground_y;
                if i > 0 && diff <= 0.0 && prev_diff > 0.0 {
                    let mut lo = prev_t;
                    let mut hi = t;
                    for _ in 0..6 {
                        let mid = 0.5 * (lo + hi);
                        let pm = p_near + ray_dir * mid;
                        let um = (pm.x / half_w + 1.0) * 0.5;
                        let vm = (pm.z + 1.0) * 0.5;
                        let hm = ass.sample_height_uv(um, vm);
                        let gym = ((hm - ass.water_level) * relief_scale).max(0.0);
                        if pm.y - gym > 0.0 {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    hit_t = Some(0.5 * (lo + hi));
                    break;
                }
                prev_t = t;
                prev_diff = diff;
            }
            if let Some(t) = hit_t {
                t0 = t;
                t1 = t;
            } else {
                t0 = (-p_near.y / ray_dir.y).max(0.0);
                t1 = t0;
            }
        } else {
            t0 = (-p_near.y / ray_dir.y).max(0.0);
            t1 = t0;
        }

        let hit = p_near + ray_dir * (0.5 * (t0 + t1));
        let u = (hit.x / half_w + 1.0) * 0.5;
        let v = (hit.z + 1.0) * 0.5;
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        let mx = ((u * map_w as f32).floor() as i32).clamp(0, map_w as i32 - 1);
        let my = ((v * map_h as f32).floor() as i32).clamp(0, map_h as i32 - 1);
        Some((mx, my))
    }

    pub fn project_map_to_screen(
        &self,
        mx: f32,
        my: f32,
        map_w: usize,
        map_h: usize,
        half_w: f32,
        viewport: Rect,
        world_y: f32,
    ) -> Option<Pos2> {
        if map_w == 0 || map_h == 0 || viewport.width() <= 1.0 || viewport.height() <= 1.0 {
            return None;
        }
        let u = mx / map_w as f32;
        let v = my / map_h as f32;
        let wx = (u * 2.0 - 1.0) * half_w;
        let wz = v * 2.0 - 1.0;
        let clip = self.view_proj_mat() * Vec4::new(wx, world_y, wz, 1.0);
        if clip.w <= 0.001 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let sx = viewport.min.x + (ndc.x * 0.5 + 0.5) * viewport.width();
        let sy = viewport.min.y + (0.5 - ndc.y * 0.5) * viewport.height();
        Some(Pos2::new(sx, sy))
    }
}

pub enum MapTextureUpload {
    Full {
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    },
    Patch {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    },
}

pub struct Export3dRequest {
    pub path: std::path::PathBuf,
    pub width: u32,
    pub height: u32,
    pub camera: Camera3D,
    pub flat_full_map: bool,
}

pub struct BorderRibbonUpload {
    pub verts: Vec<TerrainVertex>,
    pub indices: Vec<u32>,
}

pub struct Pending3dUploads {
    pub assets: Option<Arc<Assets3dGpuData>>,
    pub map_uploads: Vec<MapTextureUpload>,
    pub border_upload: Option<BorderRibbonUpload>,
    pub export_request: Option<Export3dRequest>,
    pub last_export_status: Option<String>,
}

pub struct Render3dState {
    pub enabled: bool,
    pub camera: Camera3D,
    pub relief_scale: f32,
    pub animated_water: bool,
    pub fog_strength: f32,
    pub show_rivers: bool,
    pub start_time: Instant,
    pub target_format: Option<wgpu::TextureFormat>,

    pub current_assets: Option<Arc<Assets3dGpuData>>,
    pub loaded_assets_key: Option<(String, Option<String>, Option<String>, usize, usize, bool, bool)>,
    pub gpu_map_uploaded: bool,
    pub pending: Arc<Mutex<Pending3dUploads>>,
    pub last_viewport_rect: Rect,
    pub is_orbiting: bool,
    pub vic2: Vic2Settings,
}

impl Default for Render3dState {
    fn default() -> Self {
        Self {
            enabled: false,
            camera: Camera3D::default(),
            relief_scale: 0.12,
            animated_water: true,
            fog_strength: 0.40,
            show_rivers: true,
            start_time: Instant::now(),
            target_format: None,
            current_assets: None,
            loaded_assets_key: None,
            gpu_map_uploaded: false,
            pending: Arc::new(Mutex::new(Pending3dUploads {
                assets: None,
                map_uploads: Vec::new(),
                border_upload: None,
                export_request: None,
                last_export_status: None,
            })),
            last_viewport_rect: Rect::NOTHING,
            is_orbiting: false,
            vic2: Vic2Settings::default(),
        }
    }
}

impl Render3dState {
    /// Packs `full_rendered_rgba` + `sea_mask` into GPU RGBA8:
    /// Alpha: 0 = sea, 255 = land. Coastal sea pixels inherit adjacent land RGB so bilinear/curve sampling never bleeds dark sea!
    pub fn queue_full_map(
        &mut self,
        w: usize,
        h: usize,
        pixels: &[Color32],
        sea_mask: Option<&[bool]>,
        _ext_borders: Option<&[i32]>,
    ) {
        if w == 0 || h == 0 || pixels.len() != w * h {
            return;
        }
        let mut rgba = vec![0u8; w * h * 4];
        rgba.par_chunks_exact_mut(4).enumerate().for_each(|(i, dst)| {
            let c = pixels[i];
            let is_sea = sea_mask.and_then(|sm| sm.get(i).copied()).unwrap_or(false);
            dst[0] = c.r();
            dst[1] = c.g();
            dst[2] = c.b();
            dst[3] = if is_sea { 0 } else { 255 };
        });
        if let Some(sm) = sea_mask {
            if sm.len() == w * h {
                let src_rgba = rgba.clone();
                rgba.par_chunks_exact_mut(4).enumerate().for_each(|(i, dst)| {
                    if sm[i] {
                        let x = i % w;
                        let y = i / w;
                        for &(nx, ny) in &[
                            (x.saturating_sub(1), y),
                            ((x + 1).min(w - 1), y),
                            (x, y.saturating_sub(1)),
                            (x, (y + 1).min(h - 1)),
                        ] {
                            let ni = ny * w + nx;
                            if !sm[ni] {
                                let o = ni * 4;
                                dst[0] = src_rgba[o];
                                dst[1] = src_rgba[o + 1];
                                dst[2] = src_rgba[o + 2];
                                break;
                            }
                        }
                    }
                });
            }
        }
        let mut p = self.pending.lock();
        p.map_uploads.clear();
        p.map_uploads.push(MapTextureUpload::Full {
            w: w as u32,
            h: h as u32,
            rgba,
        });
        self.gpu_map_uploaded = true;
    }

    pub fn queue_patch_map(
        &mut self,
        bx0: usize,
        by0: usize,
        bw: usize,
        bh: usize,
        full_w: usize,
        pixels: &[Color32],
        sea_mask: Option<&[bool]>,
        _ext_borders: Option<&[i32]>,
    ) {
        if bw == 0 || bh == 0 || full_w == 0 {
            return;
        }
        let mut rgba = vec![0u8; bw * bh * 4];
        for sy in 0..bh {
            let fy = by0 + sy;
            for sx in 0..bw {
                let fx = bx0 + sx;
                let idx = fy * full_w + fx;
                let c = pixels[idx];
                let is_sea = sea_mask.and_then(|sm| sm.get(idx).copied()).unwrap_or(false);
                let o = (sy * bw + sx) * 4;
                rgba[o] = c.r();
                rgba[o + 1] = c.g();
                rgba[o + 2] = c.b();
                rgba[o + 3] = if is_sea { 0 } else { 255 };
            }
        }
        let mut p = self.pending.lock();
        p.map_uploads.push(MapTextureUpload::Patch {
            x: bx0 as u32,
            y: by0 as u32,
            w: bw as u32,
            h: bh as u32,
            rgba,
        });
    }
}

pub struct Map3dCallback {
    pub uniforms: Uniforms,
    pub viewport_pts: [f32; 2],
    pub target_format: wgpu::TextureFormat,
    pub pending: Arc<Mutex<Pending3dUploads>>,
}

struct Gpu3dResources {
    terrain_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    border_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,

    scene_bgl: wgpu::BindGroupLayout,
    blit_bgl: wgpu::BindGroupLayout,
    linear_clamp_sampler: wgpu::Sampler,
    linear_repeat_sampler: wgpu::Sampler,
    nearest_clamp_sampler: wgpu::Sampler,

    uniform_buf: wgpu::Buffer,
    terrain_vb: wgpu::Buffer,
    terrain_ib: wgpu::Buffer,
    terrain_index_count: u32,
    water_vb: wgpu::Buffer,
    water_ib: wgpu::Buffer,
    water_index_count: u32,
    border_vb: wgpu::Buffer,
    border_ib: wgpu::Buffer,
    border_index_count: u32,

    map_color_tex: wgpu::Texture,
    map_color_view: wgpu::TextureView,
    map_tex_size: [u32; 2],
    map_mip_levels: u32,
    cpu_map_rgba: Vec<u8>,

    land_tex: wgpu::Texture,
    land_view: wgpu::TextureView,
    water_tex: wgpu::Texture,
    water_view: wgpu::TextureView,
    normal_river_tex: wgpu::Texture,
    normal_river_view: wgpu::TextureView,
    wave_normal_tex: wgpu::Texture,
    wave_normal_view: wgpu::TextureView,
    extra_tex: wgpu::Texture,
    extra_view: wgpu::TextureView,
    vic2_sheet_tex: wgpu::Texture,
    vic2_sheet_view: wgpu::TextureView,
    river_tex: wgpu::Texture,
    river_view: wgpu::TextureView,

    scene_bg: wgpu::BindGroup,

    offscreen_size: [u32; 2],
    target_format: wgpu::TextureFormat,
    offscreen_color_tex: wgpu::Texture,
    offscreen_color_view: wgpu::TextureView,
    offscreen_depth_tex: wgpu::Texture,
    offscreen_depth_view: wgpu::TextureView,
    blit_bg: wgpu::BindGroup,

    half_w: f32,
}

fn calc_mip_count(w: u32, h: u32, max_mips: u32) -> u32 {
    let m = w.max(h).max(1);
    let log2 = 31 - m.leading_zeros();
    (log2 + 1).min(max_mips).max(1)
}

fn downsample_rgba_2x(src: &[u8], sw: usize, sh: usize, preserve_borders: bool) -> (usize, usize, Vec<u8>) {
    let dw = (sw / 2).max(1);
    let dh = (sh / 2).max(1);
    let mut dst = vec![0u8; dw * dh * 4];
    dst.par_chunks_exact_mut(dw * 4).enumerate().for_each(|(dy, row)| {
        let sy0 = (dy * 2).min(sh - 1);
        let sy1 = (sy0 + 1).min(sh - 1);
        for dx in 0..dw {
            let sx0 = (dx * 2).min(sw - 1);
            let sx1 = (sx0 + 1).min(sw - 1);
            let idx = [
                (sy0 * sw + sx0) * 4,
                (sy0 * sw + sx1) * 4,
                (sy1 * sw + sx0) * 4,
                (sy1 * sw + sx1) * 4,
            ];
            let out_o = dx * 4;
            if preserve_borders {
                let mut b_r = 0u32;
                let mut b_g = 0u32;
                let mut b_b = 0u32;
                let mut b_cnt = 0u32;
                let mut sea_cnt = 0u32;
                for &i in &idx {
                    let a = src[i + 3];
                    if a == 0 {
                        sea_cnt += 1;
                    } else if a >= 120 && a <= 210 {
                        b_r += src[i] as u32;
                        b_g += src[i + 1] as u32;
                        b_b += src[i + 2] as u32;
                        b_cnt += 1;
                    }
                }
                if b_cnt > 0 {
                    row[out_o] = (b_r / b_cnt) as u8;
                    row[out_o + 1] = (b_g / b_cnt) as u8;
                    row[out_o + 2] = (b_b / b_cnt) as u8;
                    row[out_o + 3] = 170;
                    continue;
                }
                let avg_r = (src[idx[0]] as u32 + src[idx[1]] as u32 + src[idx[2]] as u32 + src[idx[3]] as u32) >> 2;
                let avg_g = (src[idx[0] + 1] as u32 + src[idx[1] + 1] as u32 + src[idx[2] + 1] as u32 + src[idx[3] + 1] as u32) >> 2;
                let avg_b = (src[idx[0] + 2] as u32 + src[idx[1] + 2] as u32 + src[idx[2] + 2] as u32 + src[idx[3] + 2] as u32) >> 2;
                row[out_o] = avg_r as u8;
                row[out_o + 1] = avg_g as u8;
                row[out_o + 2] = avg_b as u8;
                row[out_o + 3] = if sea_cnt >= 3 { 0 } else { 255 };
            } else {
                for c in 0..4 {
                    let sum = src[idx[0] + c] as u32
                        + src[idx[1] + c] as u32
                        + src[idx[2] + c] as u32
                        + src[idx[3] + c] as u32;
                    row[out_o + c] = (sum >> 2) as u8;
                }
            }
        }
    });
    (dw, dh, dst)
}

fn create_rgba_texture_mipmapped(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    w: u32,
    h: u32,
    data: &[u8],
    max_mips: u32,
    preserve_borders: bool,
) -> (wgpu::Texture, wgpu::TextureView, u32) {
    let w = w.max(1);
    let h = h.max(1);
    let mips = calc_mip_count(w, h, max_mips);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    if data.len() >= (w * h * 4) as usize {
        let mut cur_w = w as usize;
        let mut cur_h = h as usize;
        let mut owned_cur: Option<Vec<u8>> = None;

        for level in 0..mips {
            let slice_ref: &[u8] = if level == 0 {
                &data[..(cur_w * cur_h * 4)]
            } else {
                let prev = owned_cur.as_deref().unwrap_or(data);
                let (nw, nh, next_buf) = downsample_rgba_2x(prev, cur_w, cur_h, preserve_borders);
                cur_w = nw;
                cur_h = nh;
                owned_cur = Some(next_buf);
                owned_cur.as_deref().unwrap()
            };
            queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &tex,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                slice_ref,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * cur_w as u32),
                    rows_per_image: Some(cur_h as u32),
                },
                wgpu::Extent3d {
                    width: cur_w as u32,
                    height: cur_h as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view, mips)
}

fn create_r8_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    w: u32,
    h: u32,
    data: &[u8],
) -> (wgpu::Texture, wgpu::TextureView) {
    let w = w.max(1);
    let h = h.max(1);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    if data.len() >= (w * h) as usize {
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data[..(w * h) as usize],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn create_offscreen_targets(
    device: &wgpu::Device,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Texture, wgpu::TextureView) {
    let w = w.max(1);
    let h = h.max(1);
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("3d_offscreen_color"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("3d_offscreen_depth"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
    (color_tex, color_view, depth_tex, depth_view)
}

fn build_height_mesh(
    gw: u32,
    gh: u32,
    half_w: f32,
    heights: Option<&[f32]>,
    water_level: f32,
) -> (Vec<TerrainVertex>, Vec<u32>) {
    let cols = gw.max(2) as usize;
    let rows = gh.max(2) as usize;
    let mut verts = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        let v = r as f32 / (rows - 1) as f32;
        let z = v * 2.0 - 1.0;
        for c in 0..cols {
            let u = c as f32 / (cols - 1) as f32;
            let x = (u * 2.0 - 1.0) * half_w;
            let h_val = heights
                .and_then(|hs| hs.get(r * cols + c).copied())
                .unwrap_or(water_level + 0.05);

            let hl = heights.and_then(|hs| hs.get(r * cols + c.saturating_sub(1)).copied()).unwrap_or(h_val);
            let hr = heights.and_then(|hs| hs.get(r * cols + (c + 1).min(cols - 1)).copied()).unwrap_or(h_val);
            let hu = heights.and_then(|hs| hs.get(r.saturating_sub(1) * cols + c).copied()).unwrap_or(h_val);
            let hd = heights.and_then(|hs| hs.get((r + 1).min(rows - 1) * cols + c).copied()).unwrap_or(h_val);

            let dx = (hr - hl) * (cols as f32 / (2.0 * half_w)) * 0.5;
            let dz = (hd - hu) * (rows as f32 / 2.0) * 0.5;

            verts.push(TerrainVertex {
                pos: [x, 0.0, z],
                uv: [u, v],
                normal: [-dx, 1.0, -dz],
                height_val: h_val,
            });
        }
    }
    let mut indices = Vec::with_capacity((cols - 1) * (rows - 1) * 6);
    for r in 0..(rows - 1) {
        for c in 0..(cols - 1) {
            let i00 = (r * cols + c) as u32;
            let i10 = (r * cols + c + 1) as u32;
            let i01 = ((r + 1) * cols + c) as u32;
            let i11 = ((r + 1) * cols + c + 1) as u32;
            indices.extend_from_slice(&[i00, i01, i10, i10, i01, i11]);
        }
    }
    (verts, indices)
}

impl Gpu3dResources {
    fn rebuild_scene_bind_group(&mut self, device: &wgpu::Device) {
        self.scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3d_scene_bg"),
            layout: &self.scene_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.linear_clamp_sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.linear_repeat_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.nearest_clamp_sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&self.map_color_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&self.land_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&self.water_view) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&self.normal_river_view) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&self.wave_normal_view) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&self.extra_view) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&self.vic2_sheet_view) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(&self.river_view) },
            ],
        });
    }

    fn rebuild_blit_bind_group(&mut self, device: &wgpu::Device) {
        self.blit_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3d_blit_bg"),
            layout: &self.blit_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(&self.linear_clamp_sampler) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.offscreen_color_view) },
            ],
        });
    }

    fn encode_scene_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        sky_col: wgpu::Color,
        show_water: bool,
    ) {
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("3d_terrain_water_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(sky_col),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        rpass.set_pipeline(&self.terrain_pipeline);
        rpass.set_bind_group(0, &self.scene_bg, &[]);
        rpass.set_vertex_buffer(0, self.terrain_vb.slice(..));
        rpass.set_index_buffer(self.terrain_ib.slice(..), wgpu::IndexFormat::Uint32);
        rpass.draw_indexed(0..self.terrain_index_count, 0, 0..1);

        if show_water {
            rpass.set_pipeline(&self.water_pipeline);
            rpass.set_bind_group(0, &self.scene_bg, &[]);
            rpass.set_vertex_buffer(0, self.water_vb.slice(..));
            rpass.set_index_buffer(self.water_ib.slice(..), wgpu::IndexFormat::Uint32);
            rpass.draw_indexed(0..self.water_index_count, 0, 0..1);
        }

        if self.border_index_count > 0 {
            rpass.set_pipeline(&self.border_pipeline);
            rpass.set_bind_group(0, &self.scene_bg, &[]);
            rpass.set_vertex_buffer(0, self.border_vb.slice(..));
            rpass.set_index_buffer(self.border_ib.slice(..), wgpu::IndexFormat::Uint32);
            rpass.draw_indexed(0..self.border_index_count, 0, 0..1);
        }
    }

    fn export_scene_to_image(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        base_uniforms: Uniforms,
        sky_col: wgpu::Color,
        req: Export3dRequest,
    ) -> Result<String, String> {
        let max_dim = device.limits().max_texture_dimension_2d.max(2048);
        let ew = req.width.clamp(64, max_dim);
        let eh = req.height.clamp(64, max_dim);

        let mut exp_u = base_uniforms;
        if req.flat_full_map {
            let half_w = exp_u.map_params[0].max(0.5);
            let eye = Vec3::new(0.0, 2.5, 0.0);
            let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::NEG_Z);
            let proj = Mat4::orthographic_rh(-half_w, half_w, -1.0, 1.0, 0.05, 10.0);
            let vp = proj * view;
            let inv_vp = vp.inverse();
            exp_u.view_proj = vp.to_cols_array_2d();
            exp_u.inv_view_proj = inv_vp.to_cols_array_2d();
            exp_u.camera_pos[0] = eye.x;
            exp_u.camera_pos[1] = eye.y;
            exp_u.camera_pos[2] = eye.z;
            exp_u.fx_flags[1] = 0.0; // No horizon fog on flat full-map 3D export
        } else {
            let mut exp_cam = req.camera;
            exp_cam.aspect = (ew as f32 / eh as f32).max(0.1);
            let vp = exp_cam.view_proj_mat();
            let inv_vp = vp.inverse();
            let eye = exp_cam.eye_pos();
            exp_u.view_proj = vp.to_cols_array_2d();
            exp_u.inv_view_proj = inv_vp.to_cols_array_2d();
            exp_u.camera_pos[0] = eye.x;
            exp_u.camera_pos[1] = eye.y;
            exp_u.camera_pos[2] = eye.z;
        }

        let exp_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("3d_export_color"),
            size: wgpu::Extent3d { width: ew, height: eh, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let exp_color_view = exp_color.create_view(&wgpu::TextureViewDescriptor::default());

        let exp_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("3d_export_depth"),
            size: wgpu::Extent3d { width: ew, height: eh, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let exp_depth_view = exp_depth.create_view(&wgpu::TextureViewDescriptor::default());

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded_bpr = ew * 4;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let buf_size = (padded_bpr * eh) as u64;

        let read_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("3d_export_readback"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&exp_u));
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("3d_export_encoder"),
        });
        self.encode_scene_pass(&mut enc, &exp_color_view, &exp_depth_view, sky_col, exp_u.profile_flags[1] > 0.5);
        enc.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &exp_color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &read_buf,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(eh),
                },
            },
            wgpu::Extent3d { width: ew, height: eh, depth_or_array_layers: 1 },
        );
        queue.submit(Some(enc.finish()));

        let slice = read_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| format!("GPU readback recv error: {}", e))?
            .map_err(|e| format!("GPU map_async error: {:?}", e))?;

        let mapped = slice.get_mapped_range();
        let is_bgra = matches!(
            self.target_format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let mut rgba = Vec::with_capacity((ew * eh * 4) as usize);
        for row in 0..eh as usize {
            let start = row * padded_bpr as usize;
            let end = start + unpadded_bpr as usize;
            rgba.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        read_buf.unmap();

        for px in rgba.chunks_exact_mut(4) {
            if is_bgra {
                px.swap(0, 2);
            }
            px[3] = 255;
        }

        // Restore live viewport uniforms immediately
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&base_uniforms));

        let img = image::RgbaImage::from_raw(ew, eh, rgba)
            .ok_or_else(|| "Не удалось собрать RGBA-буфер для 3D-экспорта".to_string())?;
        let ext = req
            .path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        if ext == "jpg" || ext == "jpeg" {
            image::DynamicImage::ImageRgba8(img)
                .into_rgb8()
                .save(&req.path)
                .map_err(|e| format!("Ошибка сохранения: {}", e))?;
        } else {
            img.save(&req.path)
                .map_err(|e| format!("Ошибка сохранения: {}", e))?;
        }
        let fname = req.path.file_name().and_then(|s| s.to_str()).unwrap_or("3d_export.png");
        Ok(format!("📸 3D-скриншот сохранён: {} ({}×{})", fname, ew, eh))
    }

    fn refresh_mips_after_patch(&self, queue: &wgpu::Queue) {
        let mips = self.map_mip_levels;
        if mips <= 1 || self.cpu_map_rgba.is_empty() {
            return;
        }
        let mut cur_w = self.map_tex_size[0] as usize;
        let mut cur_h = self.map_tex_size[1] as usize;
        let mut owned_cur: Option<Vec<u8>> = None;
        for level in 1..mips {
            let prev = owned_cur.as_deref().unwrap_or(&self.cpu_map_rgba);
            let (nw, nh, next_buf) = downsample_rgba_2x(prev, cur_w, cur_h, true);
            cur_w = nw;
            cur_h = nh;
            owned_cur = Some(next_buf);
            queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &self.map_color_tex,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                owned_cur.as_deref().unwrap(),
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * cur_w as u32),
                    rows_per_image: Some(cur_h as u32),
                },
                wgpu::Extent3d {
                    width: cur_w as u32,
                    height: cur_h as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
}

impl egui_wgpu::CallbackTrait for Map3dCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let vp_w = ((self.viewport_pts[0] * screen_descriptor.pixels_per_point).round() as u32).max(16);
        let vp_h = ((self.viewport_pts[1] * screen_descriptor.pixels_per_point).round() as u32).max(16);

        if callback_resources.get::<Gpu3dResources>().is_none() {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("map_3d_wgsl"),
                source: wgpu::ShaderSource::Wgsl(SHADER_3D_WGSL.into()),
            });

            let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("3d_scene_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 7,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 8,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 9,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 10,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 11,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });

            let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("3d_blit_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });

            let scene_pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("3d_scene_pl_layout"),
                bind_group_layouts: &[&scene_bgl],
                push_constant_ranges: &[],
            });
            let blit_pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("3d_blit_pl_layout"),
                bind_group_layouts: &[&blit_bgl],
                push_constant_ranges: &[],
            });

            let vertex_layout = wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<TerrainVertex>() as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                    wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x2 },
                    wgpu::VertexAttribute { offset: 20, shader_location: 2, format: wgpu::VertexFormat::Float32x3 },
                    wgpu::VertexAttribute { offset: 32, shader_location: 3, format: wgpu::VertexFormat::Float32 },
                ],
            };

            let offscreen_format = self.target_format;

            let terrain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("3d_terrain_pipeline"),
                layout: Some(&scene_pl_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_terrain",
                    buffers: &[vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_terrain",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: offscreen_format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });

            let water_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("3d_water_pipeline"),
                layout: Some(&scene_pl_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_water",
                    buffers: &[vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_water",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: offscreen_format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });

            let border_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("3d_border_pipeline"),
                layout: Some(&scene_pl_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_border",
                    buffers: &[vertex_layout],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_border",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: offscreen_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState {
                        constant: -6,
                        slope_scale: -2.0,
                        clamp: 0.0,
                    },
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });

            let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("3d_blit_pipeline"),
                layout: Some(&blit_pl_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_blit",
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_blit",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: offscreen_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });

            let linear_clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("linear_clamp"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let linear_repeat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("linear_repeat"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let nearest_clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("nearest_clamp"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Nearest,
                min_filter: wgpu::FilterMode::Nearest,
                mipmap_filter: wgpu::FilterMode::Nearest,
                ..Default::default()
            });

            let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_uniforms"),
                contents: bytemuck::bytes_of(&self.uniforms),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });

            let half_w = self.uniforms.map_params[0].max(0.5);
            let (t_verts, t_inds) = build_height_mesh(64, 32, half_w, None, 0.25);
            let terrain_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_terrain_vb"),
                contents: bytemuck::cast_slice(&t_verts),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let terrain_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_terrain_ib"),
                contents: bytemuck::cast_slice(&t_inds),
                usage: wgpu::BufferUsages::INDEX,
            });

            let (w_verts, w_inds) = build_height_mesh(64, 32, half_w, None, 0.0);
            let water_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_water_vb"),
                contents: bytemuck::cast_slice(&w_verts),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let water_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_water_ib"),
                contents: bytemuck::cast_slice(&w_inds),
                usage: wgpu::BufferUsages::INDEX,
            });

            let border_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_border_vb_init"),
                contents: bytemuck::bytes_of(&TerrainVertex {
                    pos: [0.0, 0.0, 0.0],
                    uv: [0.0, 0.0],
                    normal: [0.0, 1.0, 0.0],
                    height_val: 0.25,
                }),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let border_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_border_ib_init"),
                contents: bytemuck::cast_slice(&[0u32, 0, 0]),
                usage: wgpu::BufferUsages::INDEX,
            });

            let dummy = [180u8, 180, 180, 255];
            let (map_color_tex, map_color_view, map_mip_levels) =
                create_rgba_texture_mipmapped(device, queue, "map_color", 1, 1, &dummy, 1, true);
            let (land_tex, land_view, _) =
                create_rgba_texture_mipmapped(device, queue, "land_tex", 1, 1, &dummy, 1, false);
            let (water_tex, water_view, _) =
                create_rgba_texture_mipmapped(device, queue, "water_tex", 1, 1, &[34, 82, 118, 255], 1, false);
            let (normal_river_tex, normal_river_view, _) =
                create_rgba_texture_mipmapped(device, queue, "normal_river", 1, 1, &[128, 128, 0, 0], 1, false);
            let (wave_normal_tex, wave_normal_view, _) =
                create_rgba_texture_mipmapped(device, queue, "wave_normal", 1, 1, &[128, 128, 255, 255], 1, false);
            let (extra_tex, extra_view, _) =
                create_rgba_texture_mipmapped(device, queue, "extra_tex", 1, 1, &[128, 160, 200, 255], 1, false);
            let (vic2_sheet_tex, vic2_sheet_view, _) =
                create_rgba_texture_mipmapped(device, queue, "vic2_sheet_tex", 1, 1, &[180, 180, 180, 255], 1, false);
            let (river_tex, river_view) =
                create_r8_texture(device, queue, "river_tex", 1, 1, &[0]);

            let (offscreen_color_tex, offscreen_color_view, offscreen_depth_tex, offscreen_depth_view) =
                create_offscreen_targets(device, vp_w, vp_h, offscreen_format);

            let scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("3d_scene_bg"),
                layout: &scene_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&linear_clamp_sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&linear_repeat_sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&nearest_clamp_sampler) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&map_color_view) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&land_view) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&water_view) },
                    wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&normal_river_view) },
                    wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&wave_normal_view) },
                    wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&extra_view) },
                    wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&vic2_sheet_view) },
                    wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(&river_view) },
                ],
            });
            let blit_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("3d_blit_bg"),
                layout: &blit_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(&linear_clamp_sampler) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&offscreen_color_view) },
                ],
            });

            let res = Gpu3dResources {
                terrain_pipeline,
                water_pipeline,
                border_pipeline,
                blit_pipeline,
                scene_bgl,
                blit_bgl,
                linear_clamp_sampler,
                linear_repeat_sampler,
                nearest_clamp_sampler,
                uniform_buf,
                terrain_vb,
                terrain_ib,
                terrain_index_count: t_inds.len() as u32,
                water_vb,
                water_ib,
                water_index_count: w_inds.len() as u32,
                border_vb,
                border_ib,
                border_index_count: 0,
                map_color_tex,
                map_color_view,
                map_tex_size: [1, 1],
                map_mip_levels,
                cpu_map_rgba: Vec::new(),
                land_tex,
                land_view,
                water_tex,
                water_view,
                normal_river_tex,
                normal_river_view,
                wave_normal_tex,
                wave_normal_view,
                extra_tex,
                extra_view,
                vic2_sheet_tex,
                vic2_sheet_view,
                river_tex,
                river_view,
                scene_bg,
                offscreen_size: [vp_w, vp_h],
                target_format: offscreen_format,
                offscreen_color_tex,
                offscreen_color_view,
                offscreen_depth_tex,
                offscreen_depth_view,
                blit_bg,
                half_w,
            };
            callback_resources.insert(res);
        }

        let res = callback_resources.get_mut::<Gpu3dResources>().unwrap();

        queue.write_buffer(&res.uniform_buf, 0, bytemuck::bytes_of(&self.uniforms));
        res.half_w = self.uniforms.map_params[0].max(0.5);

        if res.offscreen_size != [vp_w, vp_h] {
            let (ct, cv, dt, dv) = create_offscreen_targets(device, vp_w, vp_h, res.target_format);
            res.offscreen_color_tex = ct;
            res.offscreen_color_view = cv;
            res.offscreen_depth_tex = dt;
            res.offscreen_depth_view = dv;
            res.offscreen_size = [vp_w, vp_h];
            res.rebuild_blit_bind_group(device);
        }

        let (pending_assets, pending_maps, pending_borders, pending_export) = {
            let mut lock = self.pending.lock();
            (
                lock.assets.take(),
                std::mem::take(&mut lock.map_uploads),
                lock.border_upload.take(),
                lock.export_request.take(),
            )
        };

        let mut need_rebind_scene = false;
        if let Some(ass) = pending_assets {
            let (t_verts, t_inds) = build_height_mesh(
                ass.mesh_w,
                ass.mesh_h,
                res.half_w,
                Some(&ass.height_grid),
                ass.water_level,
            );
            res.terrain_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_terrain_vb"),
                contents: bytemuck::cast_slice(&t_verts),
                usage: wgpu::BufferUsages::VERTEX,
            });
            res.terrain_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_terrain_ib"),
                contents: bytemuck::cast_slice(&t_inds),
                usage: wgpu::BufferUsages::INDEX,
            });
            res.terrain_index_count = t_inds.len() as u32;

            let (w_verts, w_inds) = build_height_mesh(64, 32, res.half_w, None, 0.0);
            res.water_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_water_vb"),
                contents: bytemuck::cast_slice(&w_verts),
                usage: wgpu::BufferUsages::VERTEX,
            });
            res.water_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("3d_water_ib"),
                contents: bytemuck::cast_slice(&w_inds),
                usage: wgpu::BufferUsages::INDEX,
            });
            res.water_index_count = w_inds.len() as u32;

            let (lt, lv, _) = create_rgba_texture_mipmapped(device, queue, "land_tex", ass.tex_w, ass.tex_h, &ass.land_colormap_rgba, 5, false);
            let (wt, wv, _) = create_rgba_texture_mipmapped(device, queue, "water_tex", ass.tex_w, ass.tex_h, &ass.water_colormap_rgba, 5, false);
            let (nt, nv, _) = create_rgba_texture_mipmapped(device, queue, "normal_river", ass.tex_w, ass.tex_h, &ass.normal_river_rgba, 5, false);
            let (wvt, wvv, _) = create_rgba_texture_mipmapped(device, queue, "wave_normal", ass.wave_w, ass.wave_h, &ass.wave_normal_rgba, 4, false);
            let (et, ev, _) = create_rgba_texture_mipmapped(device, queue, "extra_tex", ass.extra_w, ass.extra_h, &ass.extra_rgba, 4, false);
            let (st, sv, _) = create_rgba_texture_mipmapped(device, queue, "vic2_sheet_tex", ass.vic2_sheet_w, ass.vic2_sheet_h, &ass.vic2_sheet_rgba, 4, false);
            let max_dim = device.limits().max_texture_dimension_2d.max(2048);
            let (rt, rv) = if ass.river_w <= max_dim && ass.river_h <= max_dim {
                create_r8_texture(device, queue, "river_tex", ass.river_w, ass.river_h, &ass.river_r8)
            } else {
                create_r8_texture(device, queue, "river_tex", 1, 1, &[0])
            };
            res.land_tex = lt;
            res.land_view = lv;
            res.water_tex = wt;
            res.water_view = wv;
            res.normal_river_tex = nt;
            res.normal_river_view = nv;
            res.wave_normal_tex = wvt;
            res.wave_normal_view = wvv;
            res.extra_tex = et;
            res.extra_view = ev;
            res.vic2_sheet_tex = st;
            res.vic2_sheet_view = sv;
            res.river_tex = rt;
            res.river_view = rv;
            need_rebind_scene = true;
        }

        let mut patched_any = false;
        for up in pending_maps {
            match up {
                MapTextureUpload::Full { w, h, rgba } => {
                    res.cpu_map_rgba = rgba;
                    let (mt, mv, mips) = create_rgba_texture_mipmapped(
                        device,
                        queue,
                        "map_color",
                        w,
                        h,
                        &res.cpu_map_rgba,
                        5,
                        true,
                    );
                    res.map_color_tex = mt;
                    res.map_color_view = mv;
                    res.map_tex_size = [w, h];
                    res.map_mip_levels = mips;
                    need_rebind_scene = true;
                    patched_any = false;
                }
                MapTextureUpload::Patch { x, y, w, h, rgba } => {
                    if x + w <= res.map_tex_size[0]
                        && y + h <= res.map_tex_size[1]
                        && rgba.len() == (w * h * 4) as usize
                    {
                        let fw = res.map_tex_size[0] as usize;
                        if res.cpu_map_rgba.len() == fw * res.map_tex_size[1] as usize * 4 {
                            for sy in 0..h as usize {
                                let dst_row = ((y as usize + sy) * fw + x as usize) * 4;
                                let src_row = sy * w as usize * 4;
                                res.cpu_map_rgba[dst_row..dst_row + w as usize * 4]
                                    .copy_from_slice(&rgba[src_row..src_row + w as usize * 4]);
                            }
                            patched_any = true;
                        }
                        queue.write_texture(
                            wgpu::ImageCopyTexture {
                                texture: &res.map_color_tex,
                                mip_level: 0,
                                origin: wgpu::Origin3d { x, y, z: 0 },
                                aspect: wgpu::TextureAspect::All,
                            },
                            &rgba,
                            wgpu::ImageDataLayout {
                                offset: 0,
                                bytes_per_row: Some(4 * w),
                                rows_per_image: Some(h),
                            },
                            wgpu::Extent3d {
                                width: w,
                                height: h,
                                depth_or_array_layers: 1,
                            },
                        );
                    }
                }
            }
        }
        if patched_any {
            res.refresh_mips_after_patch(queue);
        }

        if let Some(b_up) = pending_borders {
            if !b_up.indices.is_empty() && !b_up.verts.is_empty() {
                let max_buf = device.limits().max_buffer_size as usize;
                let max_verts_fit = (max_buf / std::mem::size_of::<TerrainVertex>()).max(4);
                let max_inds_fit = ((max_buf / std::mem::size_of::<u32>()) / 3) * 3;
                let verts_slice: &[TerrainVertex] = if b_up.verts.len() > max_verts_fit {
                    &b_up.verts[..max_verts_fit]
                } else {
                    &b_up.verts
                };
                let max_v_u32 = verts_slice.len() as u32;
                let safe_ind_len = if b_up.verts.len() <= max_verts_fit && b_up.indices.len() <= max_inds_fit {
                    b_up.indices.len()
                } else {
                    let mut n = 0usize;
                    for tri in b_up.indices.chunks_exact(3) {
                        if n + 3 > max_inds_fit || tri[0] >= max_v_u32 || tri[1] >= max_v_u32 || tri[2] >= max_v_u32 {
                            break;
                        }
                        n += 3;
                    }
                    n
                };
                if safe_ind_len >= 3 {
                    res.border_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("3d_border_vb"),
                        contents: bytemuck::cast_slice(verts_slice),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    res.border_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("3d_border_ib"),
                        contents: bytemuck::cast_slice(&b_up.indices[..safe_ind_len]),
                        usage: wgpu::BufferUsages::INDEX,
                    });
                    res.border_index_count = safe_ind_len as u32;
                } else {
                    res.border_index_count = 0;
                }
            } else {
                res.border_index_count = 0;
            }
        }

        if need_rebind_scene {
            res.rebuild_scene_bind_group(device);
        }

        let sky_col = if self.uniforms.profile_flags[0] > 1.5 {
            wgpu::Color { r: 0.055, g: 0.085, b: 0.125, a: 1.0 }
        } else if self.uniforms.profile_flags[0] > 0.5 {
            wgpu::Color { r: 0.11, g: 0.105, b: 0.095, a: 1.0 }
        } else {
            wgpu::Color { r: 0.06, g: 0.075, b: 0.10, a: 1.0 }
        };

        if let Some(req) = pending_export {
            let status = match res.export_scene_to_image(device, queue, self.uniforms, sky_col, req) {
                Ok(ok_msg) => ok_msg,
                Err(err_msg) => format!("❌ Ошибка 3D-экспорта: {}", err_msg),
            };
            self.pending.lock().last_export_status = Some(status);
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("3d_scene_encoder"),
        });

        res.encode_scene_pass(
            &mut encoder,
            &res.offscreen_color_view,
            &res.offscreen_depth_view,
            sky_col,
            self.uniforms.profile_flags[1] > 0.5,
        );

        vec![encoder.finish()]
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(res) = callback_resources.get::<Gpu3dResources>() {
            render_pass.set_pipeline(&res.blit_pipeline);
            render_pass.set_bind_group(0, &res.blit_bg, &[]);
            render_pass.draw(0..3, 0..1);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_uniforms(
    cam: &Camera3D,
    half_w: f32,
    relief_scale: f32,
    water_level: f32,
    terrain_opacity: f32,
    profile: Game3dProfile,
    show_water: bool,
    water_tint_rgb: Option<[u8; 3]>,
    vic2_paper: bool,
    animated_water: bool,
    hoi4_border_glow: bool,
    fog_strength: f32,
    show_rivers: bool,
    has_sea_mask: bool,
    border_color_rgb: [u8; 3],
    show_ext_borders: bool,
    vic2: &Vic2Settings,
    time_secs: f32,
) -> Uniforms {
    let vp = cam.view_proj_mat();
    let inv_vp = vp.inverse();
    let eye = cam.eye_pos();
    let sun = Vec3::new(-0.55, 0.78, -0.35).normalize();
    let (wt_en, wt_rgb) = match water_tint_rgb {
        Some(rgb) => (1.0, [rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0]),
        None => (0.0, [0.1, 0.25, 0.4]),
    };

    Uniforms {
        view_proj: vp.to_cols_array_2d(),
        inv_view_proj: inv_vp.to_cols_array_2d(),
        camera_pos: [eye.x, eye.y, eye.z, time_secs],
        sun_dir: [sun.x, sun.y, sun.z, relief_scale],
        map_params: [half_w, if vic2.show_coast_borders { 1.0 } else { 0.0 }, water_level, terrain_opacity],
        profile_flags: [
            profile as u32 as f32,
            if show_water { 1.0 } else { 0.0 },
            wt_en,
            if vic2_paper { 1.0 } else { 0.0 },
        ],
        water_tint_color: [wt_rgb[0], wt_rgb[1], wt_rgb[2], if animated_water { 1.0 } else { 0.0 }],
        fx_flags: [
            if hoi4_border_glow { 1.0 } else { 0.0 },
            fog_strength,
            if show_rivers { 1.0 } else { 0.0 },
            if has_sea_mask { 1.0 } else { 0.0 },
        ],
        border_color: [
            border_color_rgb[0] as f32 / 255.0,
            border_color_rgb[1] as f32 / 255.0,
            border_color_rgb[2] as f32 / 255.0,
            if show_ext_borders { 1.0 } else { 0.0 },
        ],
        vic2_a: [
            if vic2.use_terrain_sheet { vic2.sheet_strength } else { 0.0 },
            if vic2.use_colormap { vic2.colormap_strength } else { 0.0 },
            if vic2.use_paper { vic2.paper_strength } else { 0.0 },
            vic2.sun_contrast,
        ],
        vic2_b: [
            if vic2.use_political_tint { vic2.political_opacity } else { 0.0 },
            if vic2.use_shore_surf { 1.0 } else { 0.0 },
            vic2.wave_speed,
            vic2.wave_strength,
        ],
        vic2_c: [
            if vic2.use_water_texture { 1.0 } else { 0.0 },
            if vic2.use_animated_rivers { 1.0 } else { 0.0 },
            vic2.border_thickness.clamp(0.3, 2.5),
            if vic2.use_relief_lighting { 1.0 } else { 0.0 },
        ],
    }
}

fn simplify_collinear(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    for k in 1..(pts.len() - 1) {
        let a = *out.last().unwrap();
        let b = pts[k];
        let c = pts[k + 1];
        let dx1 = b[0] - a[0];
        let dy1 = b[1] - a[1];
        let dx2 = c[0] - b[0];
        let dy2 = c[1] - b[1];
        let cross = (dx1 * dy2 - dy1 * dx2).abs();
        let dot = dx1 * dx2 + dy1 * dy2;
        if cross < 1e-4 && dot > 0.0 {
            continue;
        }
        out.push(b);
    }
    out.push(*pts.last().unwrap());
    out
}

fn collapse_short_segments(pts: &[[f32; 2]], min_len_px: f32) -> Vec<[f32; 2]> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    for k in 1..(pts.len() - 1) {
        let last = *out.last().unwrap();
        let cur = pts[k];
        if (cur[0] - last[0]).hypot(cur[1] - last[1]) >= min_len_px {
            out.push(cur);
        }
    }
    out.push(*pts.last().unwrap());
    out
}

/// Subdivides long straight simplified segments so border ribbons follow 3D mountain relief closely
/// instead of tunneling underground between two distant valley endpoints.
fn subdivide_long_segments(pts: &[[f32; 2]], max_len_px: f32) -> Vec<[f32; 2]> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    for k in 0..(pts.len() - 1) {
        let a = pts[k];
        let b = pts[k + 1];
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        if d > max_len_px {
            let steps = (d / max_len_px).ceil() as usize;
            for s in 1..steps {
                let t = s as f32 / steps as f32;
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        out.push(b);
    }
    out
}

/// Builds smooth vector-ribbon border meshes (collinear-simplified + Chaikin smoothed polylines
/// emitted as non-twisting per-segment quads + outer-only corner bevels so sharp bends have zero bowtie spikes!).
/// Tiers: 0=Country Ext, 1=Internal/Vassal, 2=Region(dashed), 3=Province, 5=Sea-zone dashed.
/// (Coastlines are rendered pixel-accurately by the terrain/water shaders directly from the curved land coverage!)
pub fn build_border_ribbon_upload(
    map_data: &crate::map_data::MapData,
    caches: &crate::render::BorderCaches,
    sea_mask: Option<&[bool]>,
    opts: &crate::render::RenderOptions,
    assets: Option<&Assets3dGpuData>,
    smooth_passes: u32,
    _show_coast: bool,
    show_sea: bool,
) -> BorderRibbonUpload {
    let w = map_data.width;
    let h = map_data.height;
    if w == 0 || h == 0 || map_data.all_edge_flat_p1.is_empty() {
        return BorderRibbonUpload { verts: Vec::new(), indices: Vec::new() };
    }
    let show_ext = opts.show_borders || opts.map_mode == "outline";
    let show_int = opts.show_internal_borders;
    let show_reg = opts.show_region_borders || opts.map_mode == "outline" || opts.map_mode == "regional";
    let show_prov = opts.show_province_borders || opts.map_mode == "outline";
    if !show_ext && !show_int && !show_reg && !show_prov && !show_sea {
        return BorderRibbonUpload { verts: Vec::new(), indices: Vec::new() };
    }

    let num_provinces = map_data.num_provinces;
    let curr_lut = &caches.border_curr_lut;
    let bent_lut = &caches.border_bent_lut;
    let reg_lut = map_data.cached_reg_lut.as_deref();
    let prgb_lut = map_data.cached_prgb_lut.as_deref();
    let has_curr = curr_lut.len() == num_provinces;
    let has_bent = bent_lut.len() == num_provinces;
    let war_bent_set: ahash::AHashSet<i32> = caches
        .border_bent_to_int
        .iter()
        .filter(|(k, _)| k.starts_with("WAR_"))
        .map(|(_, &v)| v)
        .collect();

    let mut tier_edges: [Vec<(u32, u32)>; 6] = [
        Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(),
    ];
    let stride = (w + 1) as u32;

    for i in 0..map_data.all_edge_p1.len() {
        let f1 = map_data.all_edge_flat_p1[i] as usize;
        let f2 = map_data.all_edge_flat_p2[i] as usize;
        let u1 = map_data.all_edge_p1[i] as usize;
        let u2 = map_data.all_edge_p2[i] as usize;
        if u1 >= num_provinces || u2 >= num_provinces {
            continue;
        }
        let s1 = sea_mask.and_then(|m| m.get(f1).copied()).unwrap_or(false);
        let s2 = sea_mask.and_then(|m| m.get(f2).copied()).unwrap_or(false);

        let tier_idx = if s1 != s2 {
            // Coastlines are drawn smoothly in the terrain/water shader aligned with curved islands
            None
        } else if s1 && s2 {
            if show_sea && u1 != u2 { Some(5usize) } else { None }
        } else {
            let c1 = if has_curr { curr_lut[u1] } else { 0 };
            let c2 = if has_curr { curr_lut[u2] } else { 0 };
            let b1 = if has_bent { bent_lut[u1] } else { c1 };
            let b2 = if has_bent { bent_lut[u2] } else { c2 };
            let r1 = reg_lut.map(|rl| rl[u1]).unwrap_or(0);
            let r2 = reg_lut.map(|rl| rl[u2]).unwrap_or(0);

            let diff_p = prgb_lut.map(|pl| pl[u1] != pl[u2]).unwrap_or(true);
            let is_war_edge = c1 == c2 && c1 > 0 && b1 != b2 && (war_bent_set.contains(&b1) || war_bent_set.contains(&b2));
            if show_ext && (c1 != c2 || is_war_edge) {
                Some(0usize)
            } else if show_int && c1 == c2 && c1 > 0 && b1 != b2 {
                Some(1usize)
            } else if show_reg && ((c1 == c2 && r1 != r2) || (opts.map_mode == "outline" && r1 != r2)) {
                Some(2usize)
            } else if show_prov && diff_p {
                Some(3usize)
            } else {
                None
            }
        };

        if let Some(ti) = tier_idx {
            let x = (f1 % w) as u32;
            let y = (f1 / w) as u32;
            if f2 == f1 + 1 {
                let a = y * stride + (x + 1);
                let b = (y + 1) * stride + (x + 1);
                tier_edges[ti].push((a, b));
            } else if f2 == f1 + w {
                let a = (y + 1) * stride + x;
                let b = (y + 1) * stride + (x + 1);
                tier_edges[ti].push((a, b));
            }
        }
    }

    let half_w = (w as f32 / h.max(1) as f32).max(0.5);
    let mut all_verts: Vec<TerrainVertex> = Vec::new();
    let mut all_indices: Vec<u32> = Vec::new();
    const MAX_BORDER_VERTS: usize = 5_200_000;
    let widths = [0.00095f32, 0.00064, 0.00056, 0.00036, 0.00052, 0.00036];

    for ti in [0usize, 1, 2, 5, 3] {
        let edges = &tier_edges[ti];
        if edges.is_empty() || all_verts.len() + 64 >= MAX_BORDER_VERTS {
            continue;
        }
        let mut adj: ahash::AHashMap<u32, Vec<(u32, usize)>> = ahash::AHashMap::with_capacity(edges.len());
        for (ei, &(a, b)) in edges.iter().enumerate() {
            adj.entry(a).or_default().push((b, ei));
            adj.entry(b).or_default().push((a, ei));
        }
        let mut used = vec![false; edges.len()];

        // Pass 1: start strictly at junctions/endpoints (deg != 2) across ALL incident unused edges
        // so NO polyline ever splits mid-edge and leaves gaps!
        let mut polylines: Vec<(Vec<[f32; 2]>, bool)> = Vec::new();
        for (&start_v, inc) in &adj {
            if inc.len() == 2 {
                continue;
            }
            for &(first_nxt, ei) in inc {
                if used[ei] {
                    continue;
                }
                used[ei] = true;
                let mut cur_v = first_nxt;
                let mut pts = Vec::with_capacity(16);
                pts.push([(start_v % stride) as f32, (start_v / stride) as f32]);
                pts.push([(cur_v % stride) as f32, (cur_v / stride) as f32]);

                while let Some(neighbors) = adj.get(&cur_v) {
                    if neighbors.len() != 2 {
                        break;
                    }
                    let mut moved = false;
                    for &(nxt, nei) in neighbors {
                        if !used[nei] {
                            used[nei] = true;
                            cur_v = nxt;
                            pts.push([(cur_v % stride) as f32, (cur_v / stride) as f32]);
                            moved = true;
                            break;
                        }
                    }
                    if !moved {
                        break;
                    }
                }
                polylines.push((pts, false));
            }
        }
        // Pass 2: remaining unused edges belong exclusively to closed deg==2 loops
        for (ei, &(ea, eb)) in edges.iter().enumerate() {
            if used[ei] {
                continue;
            }
            used[ei] = true;
            let start_v = ea;
            let mut cur_v = eb;
            let mut pts = Vec::with_capacity(16);
            pts.push([(start_v % stride) as f32, (start_v / stride) as f32]);
            pts.push([(cur_v % stride) as f32, (cur_v / stride) as f32]);
            while let Some(neighbors) = adj.get(&cur_v) {
                if neighbors.len() != 2 {
                    break;
                }
                let mut moved = false;
                for &(nxt, nei) in neighbors {
                    if !used[nei] {
                        used[nei] = true;
                        cur_v = nxt;
                        pts.push([(cur_v % stride) as f32, (cur_v / stride) as f32]);
                        moved = true;
                        break;
                    }
                }
                if !moved {
                    break;
                }
            }
            let closed = cur_v == start_v && pts.len() >= 4;
            polylines.push((pts, closed));
        }

        let ribbon_hw = widths[ti];
        let kind_f = ti as f32;
        let passes = if ti == 0 { smooth_passes.min(2) } else { smooth_passes.min(1) };

        for (mut pts, closed) in polylines {
            if pts.len() < 2 {
                continue;
            }
            // CRITICAL: Run Chaikin BEFORE simplify_collinear!
            // On the raw 1px grid, Chaikin rounds staircases gently within <= 0.37px of real corners
            // instead of slicing 15-pixel diagonal chords across long straight country/region borders;
            // THEN simplify_collinear collapses all straight runs so vertex memory stays tiny!
            for _ in 0..passes {
                if pts.len() < 3 {
                    break;
                }
                let mut sm = Vec::with_capacity(pts.len() * 2);
                if closed {
                    let n = pts.len() - 1;
                    for k in 0..n {
                        let a = pts[k];
                        let b = pts[(k + 1) % n];
                        sm.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
                        sm.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
                    }
                    if let Some(&first) = sm.first() {
                        sm.push(first);
                    }
                } else {
                    sm.push(pts[0]);
                    for k in 0..(pts.len() - 1) {
                        let a = pts[k];
                        let b = pts[k + 1];
                        if k > 0 {
                            sm.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
                        }
                        if k + 1 < pts.len() - 1 {
                            sm.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
                        }
                    }
                    sm.push(*pts.last().unwrap());
                }
                pts = sm;
            }
            pts = simplify_collinear(&pts);
            pts = collapse_short_segments(&pts, 0.25);
            pts = subdivide_long_segments(&pts, 3.0);
            let m = pts.len();
            if m < 2 || all_verts.len() + m * 5 > MAX_BORDER_VERTS {
                if all_verts.len() + 64 >= MAX_BORDER_VERTS {
                    break;
                }
                continue;
            }

            let world_pts: Vec<[f32; 2]> = pts
                .iter()
                .map(|p| {
                    let u = p[0] / w as f32;
                    let v = p[1] / h as f32;
                    [(u * 2.0 - 1.0) * half_w, v * 2.0 - 1.0]
                })
                .collect();

            let pt_heights: Vec<f32> = world_pts
                .iter()
                .map(|p| {
                    let u = (p[0] / half_w + 1.0) * 0.5;
                    let v = (p[1] + 1.0) * 0.5;
                    assets.map(|a| a.sample_height_uv(u, v)).unwrap_or(0.25)
                })
                .collect();

            let mut arc_len = 0.0f32;
            let mut prev_dir: Option<[f32; 2]> = None;
            let mut prev_end_l: Option<u32> = None;
            let mut prev_end_r: Option<u32> = None;
            let mut first_dir: Option<[f32; 2]> = None;
            let mut first_start_l: Option<u32> = None;
            let mut first_start_r: Option<u32> = None;

            for k in 0..(m - 1) {
                let pa = world_pts[k];
                let pb = world_pts[k + 1];
                let dx = pb[0] - pa[0];
                let dz = pb[1] - pa[1];
                let seg_len = dx.hypot(dz);
                if seg_len < 1e-6 {
                    continue;
                }
                let ux = dx / seg_len;
                let uz = dz / seg_len;
                let nx = -uz * ribbon_hw;
                let nz = ux * ribbon_hw;
                let ha = pt_heights[k];
                let hb = pt_heights[k + 1];
                let arc_b = arc_len + seg_len;

                let base = all_verts.len() as u32;
                all_verts.push(TerrainVertex { pos: [pa[0], 0.0, pa[1]], uv: [arc_len, 0.0], normal: [-nx, kind_f, -nz], height_val: ha });
                all_verts.push(TerrainVertex { pos: [pa[0], 0.0, pa[1]], uv: [arc_len, 1.0], normal: [nx, kind_f, nz], height_val: ha });
                all_verts.push(TerrainVertex { pos: [pb[0], 0.0, pb[1]], uv: [arc_b, 0.0], normal: [-nx, kind_f, -nz], height_val: hb });
                all_verts.push(TerrainVertex { pos: [pb[0], 0.0, pb[1]], uv: [arc_b, 1.0], normal: [nx, kind_f, nz], height_val: hb });
                all_indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);

                if first_dir.is_none() {
                    first_dir = Some([ux, uz]);
                    first_start_l = Some(base);
                    first_start_r = Some(base + 1);
                }

                // Fill ONLY the outer bevel gap at bends (never inner side -> 0 bowtie spikes!)
                if let (Some(pd), Some(pl), Some(pr)) = (prev_dir, prev_end_l, prev_end_r) {
                    let cross = pd[0] * uz - pd[1] * ux;
                    if cross > 0.02 {
                        let cv = all_verts.len() as u32;
                        all_verts.push(TerrainVertex { pos: [pa[0], 0.0, pa[1]], uv: [arc_len, 0.5], normal: [0.0, kind_f, 0.0], height_val: ha });
                        all_indices.extend_from_slice(&[cv, pl, base]);
                    } else if cross < -0.02 {
                        let cv = all_verts.len() as u32;
                        all_verts.push(TerrainVertex { pos: [pa[0], 0.0, pa[1]], uv: [arc_len, 0.5], normal: [0.0, kind_f, 0.0], height_val: ha });
                        all_indices.extend_from_slice(&[cv, base + 1, pr]);
                    }
                }
                prev_dir = Some([ux, uz]);
                prev_end_l = Some(base + 2);
                prev_end_r = Some(base + 3);
                arc_len = arc_b;
            }
            // Close loop outer corner cleanly
            if closed {
                if let (Some(pd), Some(pl), Some(pr), Some(fd), Some(fl), Some(fr)) =
                    (prev_dir, prev_end_l, prev_end_r, first_dir, first_start_l, first_start_r)
                {
                    let cross = pd[0] * fd[1] - pd[1] * fd[0];
                    let pa = world_pts[0];
                    let ha = pt_heights[0];
                    if cross > 0.02 {
                        let cv = all_verts.len() as u32;
                        all_verts.push(TerrainVertex { pos: [pa[0], 0.0, pa[1]], uv: [0.0, 0.5], normal: [0.0, kind_f, 0.0], height_val: ha });
                        all_indices.extend_from_slice(&[cv, pl, fl]);
                    } else if cross < -0.02 {
                        let cv = all_verts.len() as u32;
                        all_verts.push(TerrainVertex { pos: [pa[0], 0.0, pa[1]], uv: [0.0, 0.5], normal: [0.0, kind_f, 0.0], height_val: ha });
                        all_indices.extend_from_slice(&[cv, fr, pr]);
                    }
                }
            }
        }
    }

    BorderRibbonUpload {
        verts: all_verts,
        indices: all_indices,
    }
}

const SHADER_3D_WGSL: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,       // xyz, time
    sun_dir: vec4<f32>,          // xyz, relief_scale
    map_params: vec4<f32>,       // half_w, half_h, water_level, terrain_opacity
    profile_flags: vec4<f32>,    // profile (0=None,1=Vic2,2=HOI4), show_water, water_tint_en, vic2_paper
    water_tint_color: vec4<f32>, // rgb, animated_water
    fx_flags: vec4<f32>,         // hoi4_border_glow, fog_strength, show_rivers, has_sea_mask
    border_color: vec4<f32>,     // rgb, show_ext_borders
    vic2_a: vec4<f32>,           // sheet_strength, colormap_strength, paper_strength, sun_contrast
    vic2_b: vec4<f32>,           // political_opacity, shore_surf_en, wave_speed, wave_strength
    vic2_c: vec4<f32>,           // use_water_tex, anim_rivers_en, border_thickness, relief_light_en
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var samp_lin_clamp: sampler;
@group(0) @binding(2) var samp_lin_repeat: sampler;
@group(0) @binding(3) var samp_near_clamp: sampler;
@group(0) @binding(4) var tex_map_color: texture_2d<f32>;
@group(0) @binding(5) var tex_land: texture_2d<f32>;
@group(0) @binding(6) var tex_water: texture_2d<f32>;
@group(0) @binding(7) var tex_normal_river: texture_2d<f32>;
@group(0) @binding(8) var tex_wave_normal: texture_2d<f32>;
@group(0) @binding(9) var tex_extra: texture_2d<f32>;
@group(0) @binding(10) var tex_vic2_sheet: texture_2d<f32>;
@group(0) @binding(11) var tex_river: texture_2d<f32>;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) height_val: f32,
};

struct VOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world_pos: vec3<f32>,
    @location(2) geom_normal: vec3<f32>,
    @location(3) height_val: f32,
};

@vertex
fn vs_terrain(in: VIn) -> VOut {
    var out: VOut;
    let relief = u.sun_dir.w;
    let y = (in.height_val - u.map_params.z) * relief;
    let wp = vec3<f32>(in.pos.x, y, in.pos.z);
    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    out.uv = in.uv;
    out.world_pos = wp;
    out.geom_normal = normalize(vec3<f32>(in.normal.x * relief * 1.4, in.normal.y, in.normal.z * relief * 1.4));
    out.height_val = in.height_val;
    return out;
}

fn mirror_uv01(p: vec2<f32>) -> vec2<f32> {
    let t = abs(fract(p * 0.5) * 2.0 - 1.0);
    return clamp(t, vec2<f32>(0.008), vec2<f32>(0.992));
}

fn hash21(p: vec2<f32>) -> vec2<f32> {
    let h1 = fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
    let h2 = fract(sin(dot(p, vec2<f32>(269.5, 183.3))) * 43758.5453);
    return vec2<f32>(h1, h2);
}

fn value_noise2(p: vec2<f32>) -> vec2<f32> {
    let i = floor(p);
    let f = fract(p);
    let u2 = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u2.x), mix(c, d, u2.x), u2.y);
}

fn sample_vic2_tile(idx_f: f32, tile_local: vec2<f32>, ddx_s: vec2<f32>, ddy_s: vec2<f32>) -> vec3<f32> {
    let tid = clamp(floor(idx_f * 255.0 + 0.5), 0.0, 63.0);
    let tx = tid % 8.0;
    let ty = floor(tid / 8.0);
    let suv = vec2<f32>(
        (tx + 0.008 + tile_local.x * 0.984) / 8.0,
        (ty + 0.008 + tile_local.y * 0.984) / 8.0,
    );
    return textureSampleGrad(tex_vic2_sheet, samp_lin_clamp, suv, ddx_s, ddy_s).rgb;
}

fn rgb_close(a: vec3<f32>, b: vec3<f32>) -> bool {
    let d = abs(a - b);
    return (d.r + d.g + d.b) < 0.035;
}

struct SmoothSample {
    col: vec3<f32>,
    lcov: f32,
    grad_texel: f32,
}

// Dual-cell smooth curve solver using continuous bilinear weights (non-zero gradient everywhere!)
// Rounds 90-degree corners cleanly into arcs matching Chaikin 1px curves without zero-derivative blobs.
fn sample_smooth_map(uv: vec2<f32>) -> SmoothSample {
    let dims = vec2<f32>(textureDimensions(tex_map_color, 0));
    let tc = uv * dims - vec2<f32>(0.5);
    let f = fract(tc);
    let u2 = f.x;
    let v2 = f.y;
    let ij = vec2<i32>(floor(tc));
    let max_ij = vec2<i32>(dims) - vec2<i32>(1);
    let i0 = clamp(ij.x, 0, max_ij.x);
    let j0 = clamp(ij.y, 0, max_ij.y);
    let i1 = clamp(ij.x + 1, 0, max_ij.x);
    let j1 = clamp(ij.y + 1, 0, max_ij.y);

    let p00 = textureLoad(tex_map_color, vec2<i32>(i0, j0), 0);
    let p10 = textureLoad(tex_map_color, vec2<i32>(i1, j0), 0);
    let p01 = textureLoad(tex_map_color, vec2<i32>(i0, j1), 0);
    let p11 = textureLoad(tex_map_color, vec2<i32>(i1, j1), 0);

    let w00 = (1.0 - u2) * (1.0 - v2);
    let w10 = u2 * (1.0 - v2);
    let w01 = (1.0 - u2) * v2;
    let w11 = u2 * v2;

    let m00 = step(0.5, p00.a);
    let m10 = step(0.5, p10.a);
    let m01 = step(0.5, p01.a);
    let m11 = step(0.5, p11.a);
    let lcov = m00 * w00 + m10 * w10 + m01 * w01 + m11 * w11;

    // Analytic texel-space gradient of bilinear lcov (smooth, never hits 0 on curved coastlines!)
    let dl_dx = mix(m10 - m00, m11 - m01, v2);
    let dl_dy = mix(m01 - m00, m11 - m10, u2);
    let grad_texel = max(length(vec2<f32>(dl_dx, dl_dy)), 0.55);

    var res: SmoothSample;
    res.lcov = lcov;
    res.grad_texel = grad_texel;

    // Land-only corner weights for smooth country color transitions
    let lw00 = w00 * m00;
    let lw10 = w10 * m10;
    let lw01 = w01 * m01;
    let lw11 = w11 * m11;
    let lsum = lw00 + lw10 + lw01 + lw11;
    if lsum < 0.001 {
        res.col = p00.rgb;
        return res;
    }

    let nw00 = lw00 / lsum;
    let nw10 = lw10 / lsum;
    let nw01 = lw01 / lsum;
    let nw11 = lw11 / lsum;

    var s0 = nw00;
    if rgb_close(p10.rgb, p00.rgb) { s0 += nw10; }
    if rgb_close(p01.rgb, p00.rgb) { s0 += nw01; }
    if rgb_close(p11.rgb, p00.rgb) { s0 += nw11; }

    var s1 = nw10;
    if rgb_close(p00.rgb, p10.rgb) { s1 += nw00; }
    if rgb_close(p01.rgb, p10.rgb) { s1 += nw01; }
    if rgb_close(p11.rgb, p10.rgb) { s1 += nw11; }

    var s2 = nw01;
    if rgb_close(p00.rgb, p01.rgb) { s2 += nw00; }
    if rgb_close(p10.rgb, p01.rgb) { s2 += nw10; }
    if rgb_close(p11.rgb, p01.rgb) { s2 += nw11; }

    var s3 = nw11;
    if rgb_close(p00.rgb, p11.rgb) { s3 += nw00; }
    if rgb_close(p10.rgb, p11.rgb) { s3 += nw10; }
    if rgb_close(p01.rgb, p11.rgb) { s3 += nw01; }

    var best_c = p00.rgb;
    var best_s = s0;
    if s1 > best_s { best_s = s1; best_c = p10.rgb; }
    if s2 > best_s { best_s = s2; best_c = p01.rgb; }
    if s3 > best_s { best_s = s3; best_c = p11.rgb; }

    var next_c = best_c;
    var next_s = 0.0;
    if !rgb_close(p00.rgb, best_c) && s0 > next_s { next_s = s0; next_c = p00.rgb; }
    if !rgb_close(p10.rgb, best_c) && s1 > next_s { next_s = s1; next_c = p10.rgb; }
    if !rgb_close(p01.rgb, best_c) && s2 > next_s { next_s = s2; next_c = p01.rgb; }
    if !rgb_close(p11.rgb, best_c) && s3 > next_s { next_s = s3; next_c = p11.rgb; }

    let diff = clamp((best_s - next_s) / 0.08, 0.0, 1.0);
    res.col = mix(next_c, best_c, 0.5 + 0.5 * diff);
    return res;
}

@fragment
fn fs_terrain(in: VOut) -> @location(0) vec4<f32> {
    // Compute analytic derivatives and all uniform-flow texture samples BEFORE any discard/branch!
    let sheet_uv_a = in.uv * vec2<f32>(140.0, 56.0);
    let ddx_sa = dpdx(sheet_uv_a) / 8.0;
    let ddy_sa = dpdy(sheet_uv_a) / 8.0;
    let sheet_uv_b = in.uv * vec2<f32>(83.0, 34.0) + vec2<f32>(0.37, 0.71);
    let ddx_sb = dpdx(sheet_uv_b) / 8.0;
    let ddy_sb = dpdy(sheet_uv_b) / 8.0;

    let map_near = textureSample(tex_map_color, samp_near_clamp, in.uv);
    let map_mip = textureSample(tex_map_color, samp_lin_clamp, in.uv);
    let smooth_map = sample_smooth_map(in.uv);
    let land_px = textureSample(tex_land, samp_lin_clamp, in.uv);
    let nr_px = textureSample(tex_normal_river, samp_lin_clamp, in.uv);
    let riv_hi = textureSample(tex_river, samp_lin_clamp, in.uv).r;
    let paper_px = textureSample(tex_extra, samp_lin_repeat, in.uv * vec2<f32>(20.0, 8.5)).rgb;

    let map_dims_f = vec2<f32>(textureDimensions(tex_map_color, 0));
    let tc_px = in.uv * map_dims_f;
    let texels_per_px = max(fwidth(tc_px.x), fwidth(tc_px.y));
    let mip_t = clamp((texels_per_px - 1.2) / 1.2, 0.0, 1.0);

    let dist = length(u.camera_pos.xyz - in.world_pos);
    let lcov = mix(smooth_map.lcov, map_mip.a, mip_t);
    let dist_texels_in = max(lcov - 0.50, 0.0) / smooth_map.grad_texel;
    let screen_px_per_texel = clamp(1.0 / max(texels_per_px, 0.05), 0.35, 6.0);
    let map_px_rgb = mix(smooth_map.col, map_mip.rgb, mip_t);

    let is_sea = (u.fx_flags.w > 0.5) && (lcov < 0.495);
    // Discard sea pixels smoothly along the curved shoreline when animated water plane is enabled
    if is_sea && u.profile_flags.y > 0.5 {
        discard;
    }

    let profile = u.profile_flags.x;
    let view_dir = normalize(u.camera_pos.xyz - in.world_pos);

    let tex_nx = (nr_px.r - 0.5) * 2.0;
    let tex_nz = (nr_px.g - 0.5) * 2.0;
    let tex_ny = sqrt(max(0.05, 1.0 - tex_nx * tex_nx - tex_nz * tex_nz));
    let world_n = normalize(mix(vec3<f32>(tex_nx, tex_ny, tex_nz), in.geom_normal, 0.42));

    let sun = normalize(u.sun_dir.xyz);
    let ndotl = max(dot(world_n, sun), 0.0);

    var base_col = map_px_rgb;
    let t_op = clamp(u.map_params.w, 0.0, 0.88);
    let riv_mask = max(nr_px.b * 0.25, riv_hi);

    if is_sea {
        // Water plane toggle is OFF: flat calm sea color without noisy coastal slope bump
        base_col = map_near.rgb * (0.88 + 0.12 * max(sun.y, 0.0));
        if profile > 0.5 && profile < 1.5 && u.vic2_a.z > 0.01 {
            let paper_zoom = smoothstep(0.40, 1.15, dist);
            let paper_amt = clamp(u.vic2_a.z, 0.0, 1.0) * paper_zoom;
            if paper_amt > 0.005 {
                let paper_l = dot(paper_px, vec3<f32>(0.299, 0.587, 0.114));
                let sea_parchment = vec3<f32>(0.62, 0.64, 0.62) * clamp(0.86 + (paper_l - 0.5) * 0.58, 0.66, 1.14);
                base_col = mix(base_col, sea_parchment, paper_amt * 0.78);
            }
        }
    } else if profile > 1.5 {
        // HOI4 3D shading
        let over_r = select(1.0 - 2.0 * (1.0 - base_col.r) * (1.0 - land_px.r), 2.0 * base_col.r * land_px.r, base_col.r < 0.5);
        let over_g = select(1.0 - 2.0 * (1.0 - base_col.g) * (1.0 - land_px.g), 2.0 * base_col.g * land_px.g, base_col.g < 0.5);
        let over_b = select(1.0 - 2.0 * (1.0 - base_col.b) * (1.0 - land_px.b), 2.0 * base_col.b * land_px.b, base_col.b < 0.5);
        let blended = mix(base_col, vec3<f32>(over_r, over_g, over_b), t_op * 1.15);

        let shade = 0.58 + 0.55 * ndotl;
        let half_vec = normalize(sun + view_dir);
        let rock_spec = pow(max(dot(world_n, half_vec), 0.0), 22.0) * 0.14 * clamp((in.height_val - u.map_params.z) * 3.0, 0.0, 1.0);
        base_col = blended * shade + vec3<f32>(0.9, 0.92, 0.96) * rock_spec;

        let city_glow = land_px.a * (1.0 - ndotl * 0.55) * 0.32;
        base_col += vec3<f32>(1.0, 0.78, 0.42) * city_glow;

        let riv_h = smoothstep(0.38, 0.78, riv_mask);
        if u.fx_flags.z > 0.5 && riv_h > 0.01 {
            let rcol = vec3<f32>(0.14, 0.34, 0.52);
            base_col = mix(base_col, rcol, riv_h * 0.85);
        }
    } else if profile > 0.5 {
        // Victoria 2 / Project-Alice 3D shading (continuous mirrored tile UVs + organic noise boundary blend)
        let land_dims = vec2<f32>(textureDimensions(tex_land, 0));
        let bio_jit = (value_noise2(in.uv * vec2<f32>(640.0, 250.0)) - vec2<f32>(0.5)) * 0.55;
        let tc = in.uv * land_dims - vec2<f32>(0.5) + bio_jit;
        let fxy = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), fract(tc));
        let base_ij = vec2<i32>(floor(tc));
        let max_ij = vec2<i32>(land_dims) - vec2<i32>(1);
        let i0 = clamp(base_ij.x, 0, max_ij.x);
        let j0 = clamp(base_ij.y, 0, max_ij.y);
        let i1 = clamp(base_ij.x + 1, 0, max_ij.x);
        let j1 = clamp(base_ij.y + 1, 0, max_ij.y);

        let idx00 = textureLoad(tex_land, vec2<i32>(i0, j0), 0).a;
        let idx10 = textureLoad(tex_land, vec2<i32>(i1, j0), 0).a;
        let idx01 = textureLoad(tex_land, vec2<i32>(i0, j1), 0).a;
        let idx11 = textureLoad(tex_land, vec2<i32>(i1, j1), 0).a;

        // Triangle-mirrored periodic UVs guarantee zero non-seamless edge jumps across texturesheet cells!
        let tile_local_a = mirror_uv01(sheet_uv_a);
        let tile_local_b = mirror_uv01(sheet_uv_b);
        let c00_a = sample_vic2_tile(idx00, tile_local_a, ddx_sa, ddy_sa);
        let c10_a = sample_vic2_tile(idx10, tile_local_a, ddx_sa, ddy_sa);
        let c01_a = sample_vic2_tile(idx01, tile_local_a, ddx_sa, ddy_sa);
        let c11_a = sample_vic2_tile(idx11, tile_local_a, ddx_sa, ddy_sa);
        let s_a = mix(mix(c00_a, c10_a, fxy.x), mix(c01_a, c11_a, fxy.x), fxy.y);

        let c00_b = sample_vic2_tile(idx00, tile_local_b, ddx_sb, ddy_sb);
        let c10_b = sample_vic2_tile(idx10, tile_local_b, ddx_sb, ddy_sb);
        let c01_b = sample_vic2_tile(idx01, tile_local_b, ddx_sb, ddy_sb);
        let c11_b = sample_vic2_tile(idx11, tile_local_b, ddx_sb, ddy_sb);
        let s_b = mix(mix(c00_b, c10_b, fxy.x), mix(c01_b, c11_b, fxy.x), fxy.y);

        let sheet_col = mix(s_a, s_b, 0.42);

        // 2. Balanced colormap + tile detail so political colors stay crisp without white blowout
        let cmap = mix(vec3<f32>(0.78, 0.75, 0.68), land_px.rgb, u.vic2_a.y);
        let cmap_luma = clamp(dot(cmap, vec3<f32>(0.299, 0.587, 0.114)) * 1.65, 0.78, 1.15);
        let sheet_luma = clamp(dot(sheet_col, vec3<f32>(0.299, 0.587, 0.114)) * 1.85, 0.80, 1.16);
        let detail_luma = clamp(mix(1.0, cmap_luma, u.vic2_a.y) * mix(1.0, sheet_luma, u.vic2_a.x), 0.76, 1.18);

        let ter_base = mix(cmap * 1.15, cmap * (sheet_col * 2.05), u.vic2_a.x);
        let pol_col = map_px_rgb * detail_luma;
        var col_v = mix(ter_base, pol_col, u.vic2_b.x);

        // 3. 3D Relief sunlight contrast
        if u.vic2_c.w > 0.5 {
            let light = clamp(0.80 + 0.32 * ndotl * u.vic2_a.w, 0.70, 1.22);
            col_v *= light;
        }

        // 4. Cartographic Paper Overlay (`map_overlay_tile.dds`) — Project-Alice/Vic2 zoom fade:
        // vanishes smoothly when zoomed in close (dist <= 0.40), fades in at macro zoom (dist >= 1.15).
        let paper_zoom = smoothstep(0.40, 1.15, dist);
        let paper_amt = clamp(u.vic2_a.z, 0.0, 1.0) * paper_zoom;
        if paper_amt > 0.005 {
            let paper_l = dot(paper_px, vec3<f32>(0.299, 0.587, 0.114));
            let grain = clamp(1.0 + (paper_l - 0.5) * 0.58 * paper_amt, 0.75, 1.25);
            let parchment = vec3<f32>(0.83, 0.79, 0.70) * clamp(0.80 + (paper_l - 0.5) * 0.58, 0.62, 1.14);
            col_v = mix(col_v * grain, mix(col_v, parchment, 0.25), paper_amt);
        }

        // 5. Crisp native-resolution Victoria 2 Rivers (`rivers.bmp`, delicate anti-aliased 1.3px streams)
        let riv = smoothstep(0.28, 0.68, riv_mask);
        if u.fx_flags.z > 0.5 && riv > 0.01 {
            let r_flow = select(0.0, sin(in.uv.x * 360.0 + in.uv.y * 200.0 - u.camera_pos.w * 4.0) * 0.06, u.vic2_c.y > 0.5);
            let rcol = vec3<f32>(0.15 + r_flow, 0.41 + r_flow, 0.60 + r_flow * 0.8);
            base_col = mix(col_v, rcol, riv * 0.84);
        } else {
            base_col = col_v;
        }
    } else {
        base_col = base_col * (0.65 + 0.45 * ndotl);
    }

    // 6. Delicate curve-aligned dark coastline ink contour (masked to coastal band lcov < 0.995 so far zoom NEVER darkens interior land!)
    if !is_sea && u.fx_flags.w > 0.5 && u.map_params.y > 0.5 && lcov < 0.995 {
        let px_in = dist_texels_in * clamp(screen_px_per_texel, 1.0, 2.0);
        let thick = clamp(u.vic2_c.z, 0.5, 2.0);
        let band_fade = clamp((0.995 - lcov) / 0.14, 0.0, 1.0);
        let ink = (1.0 - smoothstep(0.22 * thick, 0.82 * thick, px_in)) * band_fade;
        let inner_sh = (1.0 - smoothstep(0.0, 2.0 * thick, px_in)) * 0.14 * band_fade;
        base_col = mix(base_col, vec3<f32>(0.04, 0.05, 0.07), max(ink * 0.64, inner_sh));
    }

    // Horizon atmospheric fog
    let fog_t = clamp((dist - 1.7) / (5.2 - 1.7), 0.0, 1.0) * u.fx_flags.y;
    let sky_col = select(vec3<f32>(0.06, 0.08, 0.12), vec3<f32>(0.12, 0.11, 0.10), profile > 0.5 && profile < 1.5);
    base_col = mix(base_col, sky_col, fog_t);

    return vec4<f32>(clamp(base_col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

@vertex
fn vs_water(in: VIn) -> VOut {
    var out: VOut;
    let wp = vec3<f32>(in.pos.x, 0.0, in.pos.z);
    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    out.uv = in.uv;
    out.world_pos = wp;
    out.geom_normal = vec3<f32>(0.0, 1.0, 0.0);
    out.height_val = 0.0;
    return out;
}

@fragment
fn fs_water(in: VOut) -> @location(0) vec4<f32> {
    let dist = length(u.camera_pos.xyz - in.world_pos);
    let map_mip = textureSample(tex_map_color, samp_lin_clamp, in.uv);
    let smooth_map = sample_smooth_map(in.uv);
    let paper_px = textureSample(tex_extra, samp_lin_repeat, in.uv * vec2<f32>(20.0, 8.5)).rgb;

    let map_dims_f = vec2<f32>(textureDimensions(tex_map_color, 0));
    let tc_px = in.uv * map_dims_f;
    let texels_per_px = max(fwidth(tc_px.x), fwidth(tc_px.y));
    let mip_t = clamp((texels_per_px - 1.2) / 1.2, 0.0, 1.0);
    let lcov = mix(smooth_map.lcov, map_mip.a, mip_t);
    let dist_texels_out = max(0.50 - lcov, 0.0) / smooth_map.grad_texel;
    let screen_px_per_texel = clamp(1.0 / max(texels_per_px, 0.05), 0.35, 6.0);

    // Discard land pixels smoothly aligned with curved terrain pass
    if (u.fx_flags.w > 0.5) && (lcov >= 0.505) {
        discard;
    }

    let profile = u.profile_flags.x;
    // Dual-scrolling animated wave normals
    let spd = select(1.0, u.vic2_b.z, profile > 0.5 && profile < 1.5);
    let wstr = select(0.30, 0.32 * u.vic2_b.w, profile > 0.5 && profile < 1.5);
    let t = u.camera_pos.w * u.water_tint_color.w * spd;
    let sun = normalize(u.sun_dir.xyz);
    let view_dir = normalize(u.camera_pos.xyz - in.world_pos);

    let wave_tile = vec2<f32>(34.0, 14.0);
    let uv1 = in.uv * wave_tile + vec2<f32>(t * 0.014, t * 0.009);
    let uv2 = in.uv * (wave_tile * 1.65) + vec2<f32>(-t * 0.010, t * 0.016);
    let s1 = textureSample(tex_wave_normal, samp_lin_repeat, uv1);
    let s2 = textureSample(tex_wave_normal, samp_lin_repeat, uv2);
    let n1 = s1.xyz * 2.0 - 1.0;
    let n2 = s2.xyz * 2.0 - 1.0;
    let wn = normalize(vec3<f32>((n1.x + n2.x) * wstr, 1.0, (n1.y + n2.y) * wstr));

    // Advect/ripple the actual water texture UVs with the animated wave normals!
    let ripple_uv = clamp(in.uv + wn.xz * 0.005, vec2<f32>(0.0), vec2<f32>(1.0));
    var wcol = select(vec3<f32>(0.14, 0.34, 0.46), textureSample(tex_water, samp_lin_clamp, ripple_uv).rgb, (profile < 0.5 || profile > 1.5) || u.vic2_c.x > 0.5);

    if u.profile_flags.z > 0.5 {
        let wluma = dot(wcol, vec3<f32>(0.299, 0.587, 0.114));
        let tinted = u.water_tint_color.rgb * clamp(wluma * 1.65, 0.45, 1.45);
        wcol = mix(wcol, tinted, 0.72);
    }

    let nr_px = textureSample(tex_normal_river, samp_lin_clamp, in.uv);
    let shore_foam = nr_px.a;

    let fresnel = pow(1.0 - max(dot(wn, view_dir), 0.0), 4.0);
    let half_v = normalize(sun + view_dir);
    let spec = pow(max(dot(wn, half_v), 0.0), 56.0);

    var final_w = wcol;
    if profile > 1.5 {
        // HOI4 3D Water
        let refl_uv = clamp(vec2<f32>(in.uv.x + wn.x * 0.06, in.uv.y + wn.z * 0.06), vec2<f32>(0.0), vec2<f32>(1.0));
        let sky_refl = textureSample(tex_extra, samp_lin_clamp, refl_uv).rgb;
        let ndotl = 0.74 + 0.28 * max(dot(wn, sun), 0.0);
        final_w = wcol * ndotl;
        final_w = mix(final_w, sky_refl * 0.85, fresnel * 0.48);
        final_w += vec3<f32>(0.95, 0.94, 0.88) * spec * 0.58;
        let pulse = 0.8 + 0.2 * sin(t * 2.4 + shore_foam * 12.0);
        final_w = mix(final_w, vec3<f32>(0.72, 0.85, 0.92), shore_foam * 0.26 * pulse);
    } else if profile > 0.5 {
        // Victoria 2 / Project-Alice 3D Water: sea_normal.dds + shore.tga surf + warm sunlight
        let ndotl = 0.78 + 0.32 * max(dot(wn, sun), 0.0);
        final_w = wcol * ndotl;
        final_w = mix(final_w, vec3<f32>(0.55, 0.74, 0.80), fresnel * 0.42);
        final_w += vec3<f32>(1.0, 0.94, 0.78) * spec * 0.62;
        if u.vic2_b.y > 0.5 {
            let shore_tex = s1.a;
            let surf = smoothstep(0.28, 0.95, shore_foam) * (0.55 + 0.45 * shore_tex) * (0.75 + 0.25 * sin(t * 2.2 + shore_foam * 14.0));
            final_w = mix(final_w, vec3<f32>(0.88, 0.93, 0.94), surf * 0.52);
        }
        let paper_zoom = smoothstep(0.40, 1.15, dist);
        let paper_amt = clamp(u.vic2_a.z, 0.0, 1.0) * paper_zoom;
        if paper_amt > 0.005 {
            let paper_l = dot(paper_px, vec3<f32>(0.299, 0.587, 0.114));
            let sea_parchment = vec3<f32>(0.62, 0.64, 0.62) * clamp(0.86 + (paper_l - 0.5) * 0.58, 0.66, 1.14);
            final_w = mix(final_w, sea_parchment, paper_amt * 0.78);
        }
    } else {
        // Clean / Custom Water Texture 3D
        let ndotl = 0.76 + 0.26 * max(dot(wn, sun), 0.0);
        final_w = wcol * ndotl + vec3<f32>(0.88, 0.94, 1.0) * spec * 0.48;
        final_w = mix(final_w, vec3<f32>(0.45, 0.68, 0.85), fresnel * 0.35);
        final_w = mix(final_w, vec3<f32>(0.84, 0.92, 0.96), shore_foam * 0.28);
    }

    // Outer coastline ink shadow hugging the curved shoreline (masked to coastal band lcov > 0.005 so far zoom NEVER darkens oceans!)
    if u.fx_flags.w > 0.5 && u.map_params.y > 0.5 && lcov > 0.005 {
        let px_out = dist_texels_out * clamp(screen_px_per_texel, 1.0, 2.0);
        let thick = clamp(u.vic2_c.z, 0.5, 2.0);
        let band_fade = clamp((lcov - 0.005) / 0.14, 0.0, 1.0);
        let outer_ink = (1.0 - smoothstep(0.20 * thick, 0.78 * thick, px_out)) * band_fade;
        let coast_shadow = (1.0 - smoothstep(0.0, 2.6 * thick, px_out)) * 0.24 * band_fade;
        final_w = mix(final_w, vec3<f32>(0.03, 0.05, 0.08), max(outer_ink * 0.64, coast_shadow));
    }

    let fog_t = clamp((dist - 1.7) / (5.2 - 1.7), 0.0, 1.0) * u.fx_flags.y;
    let sky_col = select(vec3<f32>(0.06, 0.08, 0.12), vec3<f32>(0.12, 0.11, 0.10), profile > 0.5 && profile < 1.5);
    final_w = mix(final_w, sky_col, fog_t);

    return vec4<f32>(clamp(final_w, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

struct BorderOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) kind: f32,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs_border(in: VIn) -> BorderOut {
    var out: BorderOut;
    let relief = u.sun_dir.w;
    let t_scale = u.vic2_c.z;
    // Minimal world Y lift (0.00015 -> <0.15px parallax) + view-space Z bias pull
    // keeps borders 100% glued in XY AND immune to terrain triangle occlusion at any zoom!
    let land_y = (in.height_val - u.map_params.z) * relief + 0.00015;
    // Tier 5 (sea-zone border, kind >= 4.5) sits right on top of the water plane y=0.0 instead of underwater!
    let y = select(land_y, 0.00015, in.normal.y >= 4.5);
    let wp = vec3<f32>(in.pos.x + in.normal.x * t_scale, y, in.pos.z + in.normal.z * t_scale);
    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    // Constant view-space depth pull (~0.0023 view units) without touching screen X/Y at all:
    out.clip_pos.z = max(0.0, out.clip_pos.z - 0.000035 / max(out.clip_pos.w, 0.04));
    out.uv = in.uv;
    out.kind = in.normal.y;
    out.world_pos = wp;
    return out;
}

@fragment
fn fs_border(in: BorderOut) -> @location(0) vec4<f32> {
    let d = abs(in.uv.y - 0.5) * 2.0;
    let profile = u.profile_flags.x;
    let dist = length(u.camera_pos.xyz - in.world_pos);
    let fog_t = clamp((dist - 1.7) / (5.2 - 1.7), 0.0, 1.0) * u.fx_flags.y;
    let sky_col = select(vec3<f32>(0.06, 0.08, 0.12), vec3<f32>(0.12, 0.11, 0.10), profile > 0.5 && profile < 1.5);

    var col = u.border_color.rgb;
    var alpha = 0.0;
    if in.kind < 0.5 {
        // Tier 0: Crisp Victoria 2 Country External Border (clean dark ink core + subtle warm edge)
        let core = 1.0 - smoothstep(0.30, 0.72, d);
        let outer = (1.0 - smoothstep(0.55, 0.98, d)) * 0.28;
        if profile > 0.5 && profile < 1.5 {
            let ink = mix(vec3<f32>(0.16, 0.05, 0.05), u.border_color.rgb, 0.65);
            col = mix(vec3<f32>(0.34, 0.10, 0.10), ink, core);
        }
        alpha = max(core * 0.90, outer);
    } else if in.kind < 1.5 {
        // Tier 1: Internal / Vassal border
        alpha = (1.0 - smoothstep(0.25, 0.85, d)) * 0.62;
    } else if in.kind < 2.5 {
        // Tier 2: State / Region border (Victoria 2 dashed style)
        let dash = fract(in.uv.x * 320.0);
        let dash_m = smoothstep(0.05, 0.15, dash) * (1.0 - smoothstep(0.52, 0.62, dash));
        alpha = (1.0 - smoothstep(0.20, 0.85, d)) * 0.58 * dash_m;
    } else if in.kind < 3.5 {
        // Tier 3: Province border (subtle thin line)
        alpha = (1.0 - smoothstep(0.15, 0.85, d)) * 0.28;
    } else if in.kind < 4.5 {
        // Tier 4: Coastline ink contour hugging shorelines and islands
        let core = 1.0 - smoothstep(0.22, 0.78, d);
        let glow = (1.0 - smoothstep(0.50, 0.98, d)) * 0.25;
        col = vec3<f32>(0.06, 0.07, 0.09);
        alpha = max(core * 0.76, glow);
    } else {
        // Tier 5: Sea-zone dotted border in oceans
        let dash = fract(in.uv.x * 480.0);
        let dot_m = smoothstep(0.05, 0.15, dash) * (1.0 - smoothstep(0.45, 0.58, dash));
        col = vec3<f32>(0.06, 0.08, 0.11);
        alpha = (1.0 - smoothstep(0.18, 0.82, d)) * 0.44 * dot_m;
    }

    if alpha < 0.02 {
        discard;
    }
    col = mix(col, sky_col, fog_t);
    return vec4<f32>(col, alpha);
}

struct BlitOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) vid: u32) -> BlitOut {
    var out: BlitOut;
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, 1.0 - (y + 1.0) * 0.5);
    return out;
}

@group(0) @binding(0) var blit_samp: sampler;
@group(0) @binding(1) var blit_tex: texture_2d<f32>;

@fragment
fn fs_blit(in: BlitOut) -> @location(0) vec4<f32> {
    return textureSample(blit_tex, blit_samp, in.uv);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

    fn block_on_simple<F: Future>(mut fut: F) -> F::Output {
        fn raw_clone(p: *const ()) -> RawWaker { RawWaker::new(p, &VTABLE) }
        fn raw_noop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(raw_clone, raw_noop, raw_noop, raw_noop);
        let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
        let mut cx = Context::from_waker(&waker);
        let mut pinned = unsafe { Pin::new_unchecked(&mut fut) };
        loop {
            match pinned.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn test_wgsl_shader_compiles_on_gpu() {
        let instance = wgpu::Instance::default();
        let adapter = block_on_simple(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("No GPU adapter available");
        let (device, _queue) = block_on_simple(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
            .expect("Failed to create GPU device");
        device.on_uncaptured_error(Box::new(|err| {
            panic!("wgpu shader validation error: {:?}", err);
        }));
        let _shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map_3d_wgsl_test"),
            source: wgpu::ShaderSource::Wgsl(SHADER_3D_WGSL.into()),
        });
        let _ = device.poll(wgpu::Maintain::Wait);
    }
}

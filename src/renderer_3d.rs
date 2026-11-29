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
    pub map_params: [f32; 4],       // half_w, half_h (1.0), water_level, terrain_opacity
    pub profile_flags: [f32; 4],    // profile_id (0/1/2), show_water, water_tint_enabled, vic2_paper
    pub water_tint_color: [f32; 4], // r, g, b, animated_water
    pub fx_flags: [f32; 4],         // hoi4_border_glow, fog_strength, show_rivers, has_sea_mask
    pub border_color: [f32; 4],     // r, g, b, show_ext_borders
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

pub struct Pending3dUploads {
    pub assets: Option<Arc<Assets3dGpuData>>,
    pub map_uploads: Vec<MapTextureUpload>,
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
            })),
            last_viewport_rect: Rect::NOTHING,
            is_orbiting: false,
        }
    }
}

impl Render3dState {
    /// Packs `full_rendered_rgba` + `sea_mask` + `ext_border_indices` into GPU RGBA8:
    /// Alpha: 0 = sea, 170 = external border, 255 = normal land.
    pub fn queue_full_map(
        &mut self,
        w: usize,
        h: usize,
        pixels: &[Color32],
        sea_mask: Option<&[bool]>,
        ext_borders: Option<&[i32]>,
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
        if let Some(borders) = ext_borders {
            for &idx in borders {
                let u = idx as usize;
                if u < w * h {
                    let is_sea = sea_mask.and_then(|sm| sm.get(u).copied()).unwrap_or(false);
                    if !is_sea {
                        rgba[u * 4 + 3] = 170;
                    }
                }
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
        ext_borders: Option<&[i32]>,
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
        if let Some(borders) = ext_borders {
            let min_flat = (by0 * full_w) as i32;
            let max_flat = ((by0 + bh) * full_w) as i32;
            let s = borders.partition_point(|&v| v < min_flat);
            let e = borders.partition_point(|&v| v < max_flat);
            for &idx in &borders[s..e] {
                let u = idx as usize;
                let fx = u % full_w;
                let fy = u / full_w;
                if fx >= bx0 && fx < bx0 + bw && fy >= by0 && fy < by0 + bh {
                    let is_sea = sea_mask.and_then(|sm| sm.get(u).copied()).unwrap_or(false);
                    if !is_sea {
                        let o = ((fy - by0) * bw + (fx - bx0)) * 4;
                        rgba[o + 3] = 170;
                    }
                }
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
                    buffers: &[vertex_layout],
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

        let (pending_assets, pending_maps) = {
            let mut lock = self.pending.lock();
            (lock.assets.take(), std::mem::take(&mut lock.map_uploads))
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

        if need_rebind_scene {
            res.rebuild_scene_bind_group(device);
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("3d_scene_encoder"),
        });

        let sky_col = if self.uniforms.profile_flags[0] > 1.5 {
            wgpu::Color { r: 0.055, g: 0.085, b: 0.125, a: 1.0 }
        } else if self.uniforms.profile_flags[0] > 0.5 {
            wgpu::Color { r: 0.11, g: 0.105, b: 0.095, a: 1.0 }
        } else {
            wgpu::Color { r: 0.06, g: 0.075, b: 0.10, a: 1.0 }
        };

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("3d_terrain_water_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &res.offscreen_color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(sky_col),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &res.offscreen_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            rpass.set_pipeline(&res.terrain_pipeline);
            rpass.set_bind_group(0, &res.scene_bg, &[]);
            rpass.set_vertex_buffer(0, res.terrain_vb.slice(..));
            rpass.set_index_buffer(res.terrain_ib.slice(..), wgpu::IndexFormat::Uint32);
            rpass.draw_indexed(0..res.terrain_index_count, 0, 0..1);

            if self.uniforms.profile_flags[1] > 0.5 {
                rpass.set_pipeline(&res.water_pipeline);
                rpass.set_bind_group(0, &res.scene_bg, &[]);
                rpass.set_vertex_buffer(0, res.water_vb.slice(..));
                rpass.set_index_buffer(res.water_ib.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..res.water_index_count, 0, 0..1);
            }
        }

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
        map_params: [half_w, 1.0, water_level, terrain_opacity],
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

@fragment
fn fs_terrain(in: VOut) -> @location(0) vec4<f32> {
    // Mipmapped sample for speed + sharp borders; exact near sample for pixel-exact coast discard
    let map_near = textureSample(tex_map_color, samp_near_clamp, in.uv);
    let map_px = textureSample(tex_map_color, samp_lin_clamp, in.uv);

    let is_sea = (u.fx_flags.w > 0.5) && (map_near.a < 0.25);
    // Discard sea pixels cleanly in terrain pass when animated water plane is enabled -> zero jagged triangle clipping!
    if is_sea && u.profile_flags.y > 0.5 {
        discard;
    }

    let land_px = textureSample(tex_land, samp_lin_clamp, in.uv);
    let nr_px = textureSample(tex_normal_river, samp_lin_clamp, in.uv);

    let profile = u.profile_flags.x;
    let dist = length(u.camera_pos.xyz - in.world_pos);
    let view_dir = normalize(u.camera_pos.xyz - in.world_pos);

    let tex_nx = (nr_px.r - 0.5) * 2.0;
    let tex_nz = (nr_px.g - 0.5) * 2.0;
    let tex_ny = sqrt(max(0.05, 1.0 - tex_nx * tex_nx - tex_nz * tex_nz));
    let world_n = normalize(mix(vec3<f32>(tex_nx, tex_ny, tex_nz), in.geom_normal, 0.42));

    let sun = normalize(u.sun_dir.xyz);
    let ndotl = max(dot(world_n, sun), 0.0);

    var base_col = map_px.rgb;
    let t_op = clamp(u.map_params.w, 0.0, 0.88);

    if is_sea {
        // Water texture toggle is OFF: show flat sea color tinted nicely
        base_col = map_near.rgb * (0.65 + 0.35 * ndotl);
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

        if u.fx_flags.z > 0.5 && nr_px.b > 0.25 {
            let rcol = vec3<f32>(0.14, 0.34, 0.52);
            base_col = mix(base_col, rcol, nr_px.b * 0.85);
        }
    } else if profile > 0.5 {
        // Victoria 2 3D shading
        let mixed = mix(base_col, base_col * land_px.rgb * 1.38, t_op);
        var col_v = mixed * (0.65 + 0.46 * ndotl);

        if u.profile_flags.w > 0.5 {
            let paper_uv = in.uv * vec2<f32>(18.0, 7.0);
            let paper = textureSample(tex_extra, samp_lin_repeat, paper_uv).rgb;
            let paper_l = dot(paper, vec3<f32>(0.299, 0.587, 0.114));
            col_v *= mix(0.86, 1.14, paper_l);
        }

        if u.fx_flags.z > 0.5 && nr_px.b > 0.25 {
            let rcol = vec3<f32>(0.18, 0.46, 0.62);
            base_col = mix(col_v, rcol, nr_px.b * 0.88);
        } else {
            base_col = col_v;
        }
    } else {
        base_col = base_col * (0.65 + 0.45 * ndotl);
    }

    // Crisp external border overlay preserved across mip levels
    if u.border_color.w > 0.5 && !is_sea {
        let is_b_near = (map_near.a >= 0.30 && map_near.a <= 0.85);
        let b_mip = clamp((0.92 - map_px.a) * 2.8, 0.0, 1.0);
        let b_strength = select(b_mip, 1.0, is_b_near);
        base_col = mix(base_col, u.border_color.rgb, b_strength);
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
    let map_near = textureSample(tex_map_color, samp_near_clamp, in.uv);
    // Render animated water ONLY on exact sea pixels
    if (u.fx_flags.w > 0.5) && (map_near.a >= 0.25) {
        discard;
    }

    let profile = u.profile_flags.x;
    let t = u.camera_pos.w * u.water_tint_color.w;
    let sun = normalize(u.sun_dir.xyz);
    let view_dir = normalize(u.camera_pos.xyz - in.world_pos);
    let dist = length(u.camera_pos.xyz - in.world_pos);

    // Dual-scrolling animated wave normals
    let wave_tile = vec2<f32>(34.0, 14.0);
    let uv1 = in.uv * wave_tile + vec2<f32>(t * 0.014, t * 0.009);
    let uv2 = in.uv * (wave_tile * 1.65) + vec2<f32>(-t * 0.010, t * 0.016);
    let n1 = textureSample(tex_wave_normal, samp_lin_repeat, uv1).xyz * 2.0 - 1.0;
    let n2 = textureSample(tex_wave_normal, samp_lin_repeat, uv2).xyz * 2.0 - 1.0;
    let wn = normalize(vec3<f32>((n1.x + n2.x) * 0.30, 1.0, (n1.y + n2.y) * 0.30));

    // Advect/ripple the actual water texture UVs with the animated wave normals!
    let ripple_uv = clamp(in.uv + wn.xz * 0.0045, vec2<f32>(0.0), vec2<f32>(1.0));
    var wcol = textureSample(tex_water, samp_lin_clamp, ripple_uv).rgb;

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
        // Victoria 2 3D Water
        let ndotl = 0.78 + 0.26 * max(dot(wn, sun), 0.0);
        final_w = wcol * ndotl;
        final_w = mix(final_w, vec3<f32>(0.55, 0.72, 0.78), fresnel * 0.36);
        final_w += vec3<f32>(1.0, 0.92, 0.76) * spec * 0.48;
        let surf = smoothstep(0.35, 0.95, shore_foam) * (0.75 + 0.25 * sin(t * 2.0 + shore_foam * 14.0));
        final_w = mix(final_w, vec3<f32>(0.88, 0.93, 0.94), surf * 0.42);
    } else {
        // Clean / Custom Water Texture 3D
        let ndotl = 0.76 + 0.26 * max(dot(wn, sun), 0.0);
        final_w = wcol * ndotl + vec3<f32>(0.88, 0.94, 1.0) * spec * 0.48;
        final_w = mix(final_w, vec3<f32>(0.45, 0.68, 0.85), fresnel * 0.35);
        final_w = mix(final_w, vec3<f32>(0.84, 0.92, 0.96), shore_foam * 0.28);
    }

    let fog_t = clamp((dist - 1.7) / (5.2 - 1.7), 0.0, 1.0) * u.fx_flags.y;
    let sky_col = select(vec3<f32>(0.06, 0.08, 0.12), vec3<f32>(0.12, 0.11, 0.10), profile > 0.5 && profile < 1.5);
    final_w = mix(final_w, sky_col, fog_t);

    return vec4<f32>(clamp(final_w, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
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

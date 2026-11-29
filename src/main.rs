#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets_3d;
mod color;
mod map_data;
mod map_styles;
mod project_io;
mod render;
mod renderer_3d;
mod ui;
mod war_nuke;

use app::MapPainterApp;
use std::path::PathBuf;

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let win_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let ui_font_paths = [
        format!(r"{}\Fonts\segoeui.ttf", win_dir),
        format!(r"{}\Fonts\arial.ttf", win_dir),
    ];
    for p in ui_font_paths {
        if let Ok(bytes) = std::fs::read(&p) {
            fonts.font_data.insert("win_ui".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "win_ui".to_owned());
            break;
        }
    }
    let sym_path = format!(r"{}\Fonts\seguisym.ttf", win_dir);
    if let Ok(bytes) = std::fs::read(&sym_path) {
        fonts.font_data.insert("win_sym".to_owned(), egui::FontData::from_owned(bytes));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push("win_sym".to_owned());
    }
    ctx.set_fonts(fonts);
}

fn resolve_app_dir() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if cwd.join("provinces.png").is_file() || cwd.join("styles_config.json").is_file() {
        return cwd;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            if parent.join("provinces.png").is_file() || parent.join("styles_config.json").is_file() {
                return parent.to_path_buf();
            }
            if let Some(gp) = parent.parent().and_then(|p| p.parent()) {
                if gp.join("provinces.png").is_file() || gp.join("styles_config.json").is_file() {
                    return gp.to_path_buf();
                }
            }
        }
    }
    cwd
}

fn main() -> eframe::Result<()> {
    let app_dir = resolve_app_dir();
    let logs_dir = app_dir.join("logs");
    let _ = std::fs::create_dir_all(&logs_dir);

    std::panic::set_hook(Box::new(move |info| {
        let log_path = logs_dir.join("map_painter_rust_errors.log");
        let msg = format!("[{}] PANIC: {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), info);
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, msg.as_bytes()));
    }));

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            supported_backends: eframe::wgpu::Backends::DX12
                | eframe::wgpu::Backends::VULKAN
                | eframe::wgpu::Backends::GL,
            power_preference: eframe::wgpu::PowerPreference::HighPerformance,
            present_mode: eframe::wgpu::PresentMode::AutoNoVsync,
            desired_maximum_frame_latency: Some(1),
            ..Default::default()
        },
        viewport: egui::ViewportBuilder::default()
            .with_title("Map Painter — Rust Edition")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1024.0, 680.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Map Painter — Rust Edition",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            setup_fonts(&cc.egui_ctx);
            let target_format = cc.wgpu_render_state.as_ref().map(|rs| rs.target_format);
            let mut app = MapPainterApp::new(app_dir);
            app.render_3d.target_format = target_format;
            Ok(Box::new(app))
        }),
    )
}

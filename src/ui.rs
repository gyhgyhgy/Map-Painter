use egui::{
    Align2, Color32, ColorImage, FontId, Key, Pos2, Rect, Sense, Stroke, TextureOptions, Vec2,
};
use std::path::PathBuf;
use std::time::Instant;

use crate::app::{ColorTarget, LayerTab, MapPainterApp, RightTab, ToolId};
use crate::assets_3d::Game3dProfile;
use crate::color::{get_color_name, hex_to_rgb, hsv_to_rgb, rgb_to_hex, MAP_PALETTE, SWATCH_ROWS, ZOOM_STEPS};
use crate::map_styles::{load_dynamic_image_any, scan_steam_for_games};
use crate::render::{
    render_all_country_flags, render_export_image,
};
use crate::renderer_3d::{build_uniforms, Map3dCallback};
use crate::war_nuke::{build_war_animation_frames, NukeAnimPhase};

impl eframe::App for MapPainterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick_animations(ctx);
        self.handle_hotkeys(ctx);
        self.sync_gpu_texture(ctx);

        // 1. Top Menu Bar & Ribbon
        egui::TopBottomPanel::top("top_panel")
            .frame(egui::Frame::none().fill(Color32::from_rgb(30, 30, 30)).inner_margin(egui::Margin::symmetric(6.0, 3.0)))
            .show(ctx, |ui| {
                self.draw_menu_bar(ui);
                ui.separator();
                self.draw_ribbon(ui);
            });

        // 2. Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(egui::Frame::none().fill(Color32::from_rgb(30, 30, 30)).inner_margin(egui::Margin::symmetric(8.0, 3.0)))
            .show(ctx, |ui| {
                self.draw_status_bar(ui);
            });

        // 3. Left Dock (255px)
        egui::SidePanel::left("left_dock")
            .exact_width(258.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(Color32::from_rgb(30, 30, 30)).inner_margin(4.0))
            .show(ctx, |ui| {
                self.draw_left_dock(ui, ctx);
            });

        // 4. Right Dock (310px)
        egui::SidePanel::right("right_dock")
            .exact_width(310.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(Color32::from_rgb(30, 30, 30)).inner_margin(4.0))
            .show(ctx, |ui| {
                self.draw_right_dock(ui);
            });

        // 5. Center Map Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::from_rgb(20, 20, 24)))
            .show(ctx, |ui| {
                self.draw_canvas(ui, ctx);
            });

        // 6. Floating Windows & Modals
        self.draw_modals(ctx);
    }
}

impl MapPainterApp {
    fn handle_hotkeys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let mods = ctx.input(|i| i.modifiers);
        if mods.ctrl && ctx.input(|i| i.key_pressed(Key::Z)) {
            self.undo();
        }
        if mods.ctrl && ctx.input(|i| i.key_pressed(Key::O)) {
            self.prompt_load_maps();
        }
        if mods.ctrl && mods.shift && ctx.input(|i| i.key_pressed(Key::S)) {
            if let Some(name) = self.current_save_name.clone() {
                self.do_save_project(&name);
            } else {
                self.open_save_manager();
            }
        } else if mods.ctrl && ctx.input(|i| i.key_pressed(Key::S)) {
            self.open_save_manager();
        }
        if mods.ctrl && ctx.input(|i| i.key_pressed(Key::E)) {
            self.export_modal.open = true;
        }
        if ctx.input(|i| i.key_pressed(Key::F2)) {
            if let Some(ref cid) = self.active_country_id.clone() {
                let name = self.map_data.countries.get(cid).map(|c| c.name.clone()).unwrap_or_default();
                self.rename_modal.open = true;
                self.rename_modal.cid = cid.clone();
                self.rename_modal.input = name;
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Delete)) {
            if let Some(ref cid) = self.inspector_selected_cid.clone() {
                self.delete_country_by_id(cid);
                self.inspector_selected_cid = None;
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.nuke.targeting_active = false;
            self.templates.place_active = false;
            self.tribes.assign_mode = None;
            self.war_council.placing_points = false;
            if self.active_tool == ToolId::PickSea {
                self.active_tool = ToolId::BrushProvince;
            }
            if self.active_tool == ToolId::Vassal && self.vassal_step == 2 {
                self.vassal_step = 1;
                self.vassal_suzerain_cid = None;
            }
            self.status_text = "Спецрежим отменён (Esc).".to_string();
        }
    }

    fn draw_menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::menu::bar(ui, |ui| {
            ui.menu_button("Файл", |ui| {
                if ui.button("📂 Загрузить карты (Ctrl+O)").clicked() {
                    ui.close_menu();
                    self.prompt_load_maps();
                }
                if ui.button("💾 Менеджер сохранений (Ctrl+S)").clicked() {
                    ui.close_menu();
                    self.open_save_manager();
                }
                if ui.button("⚡ Быстрое сохранение (Ctrl+Shift+S)").clicked() {
                    ui.close_menu();
                    if let Some(name) = self.current_save_name.clone() {
                        self.do_save_project(&name);
                    } else {
                        self.open_save_manager();
                    }
                }
                ui.separator();
                if ui.button("🖼️ Экспорт карты... (Ctrl+E)").clicked() {
                    ui.close_menu();
                    self.export_modal.open = true;
                }
            });
            ui.menu_button("Правка", |ui| {
                if ui.button("↩️ Отмена (Ctrl+Z)").clicked() {
                    ui.close_menu();
                    self.undo();
                }
                if ui.button("✏️ Переименовать активную страну (F2)").clicked() {
                    ui.close_menu();
                    if let Some(cid) = self.active_country_id.clone() {
                        let name = self.map_data.countries.get(&cid).map(|c| c.name.clone()).unwrap_or_default();
                        self.rename_modal.open = true;
                        self.rename_modal.cid = cid;
                        self.rename_modal.input = name;
                    }
                }
            });
            ui.menu_button("Вид", |ui| {
                if ui.checkbox(&mut self.render_opts.show_borders, "🏁 Внешние границы").changed() {
                    if self.has_active_borders() { self.update_borders(false); }
                    self.invalidate_render_cache();
                }
                if ui.checkbox(&mut self.render_opts.show_internal_borders, "🏛️ Внутренние границы").changed() {
                    if self.has_active_borders() { self.update_borders(false); }
                    self.invalidate_render_cache();
                }
                if ui.checkbox(&mut self.render_opts.show_region_borders, "🌐 Границы регионов").changed() {
                    if self.has_active_borders() { self.update_borders(false); }
                    self.invalidate_render_cache();
                }
                if ui.checkbox(&mut self.render_opts.show_province_borders, "🗺️ Сетка провинций").changed() {
                    if self.has_active_borders() { self.update_borders(false); }
                    self.invalidate_render_cache();
                }
                ui.separator();
                if ui.checkbox(&mut self.render_opts.show_flags, "🚩 Флаги").changed() {
                    render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, self.render_opts.show_flags, false);
                    self.invalidate_render_cache();
                }
                if ui.checkbox(&mut self.render_opts.show_shadows, "🌑 Тени границ и берегов").changed() {
                    if self.has_active_borders() { self.update_borders(false); }
                    self.invalidate_render_cache();
                }
                ui.checkbox(&mut self.show_province_labels, "🏷️ Подписи стран");
            });
            ui.menu_button("Слои", |ui| {
                if ui.button("➕ Добавить слой провинций...").clicked() {
                    ui.close_menu();
                    self.prompt_add_layer(LayerTab::Provinces);
                }
                if ui.button("➕ Добавить слой регионов...").clicked() {
                    ui.close_menu();
                    self.prompt_add_layer(LayerTab::Regions);
                }
                if ui.button("⬇️ Слить все активные слои").clicked() {
                    ui.close_menu();
                    self.merge_all_active_layers();
                }
            });
            ui.menu_button("Война", |ui| {
                if ui.button("⚔️ Совет Войны...").clicked() {
                    ui.close_menu();
                    self.war_council.open = true;
                }
                if ui.button("☢️ Ядерный удар...").clicked() {
                    ui.close_menu();
                    self.nuke.open = true;
                }
                if ui.button("🕊️ Мир (вернуть все земли)").clicked() {
                    ui.close_menu();
                    self.peace_all_territories();
                }
            });
        });
    }

    fn draw_ribbon(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
            ui.spacing_mut().button_padding = Vec2::new(5.0, 2.0);
            ui.label(egui::RichText::new(self.active_tool.display_name()).strong().color(Color32::from_rgb(0, 188, 255)));
            ui.separator();

            ui.label("Кисть:");
            let mut bs = self.brush_size as i32;
            ui.spacing_mut().slider_width = 72.0;
            if ui.add(egui::Slider::new(&mut bs, 1..=10).show_value(true)).changed() {
                self.brush_size = bs as usize;
            }
            ui.separator();

            for (id, lbl) in [
                ("political", "Полит."),
                ("regional", "Регионы"),
                ("provincial", "Пров."),
                ("outline", "Контур"),
            ] {
                let sel = self.render_opts.map_mode == id;
                if ui.selectable_label(sel, lbl).clicked() {
                    self.render_opts.map_mode = id.to_string();
                    if self.has_active_borders() { self.update_borders(false); }
                    self.invalidate_render_cache();
                }
            }
            ui.separator();

            if ui.toggle_value(&mut self.render_opts.show_borders, "🏁 Внеш.").changed() {
                if self.has_active_borders() { self.update_borders(false); }
                self.invalidate_render_cache();
            }
            let bc = self.render_opts.border_color_rgb;
            if ui.add(egui::Button::new("🎨").fill(Color32::from_rgb(bc[0], bc[1], bc[2]))).on_hover_text("Цвет внешних границ").clicked() {
                let hex = rgb_to_hex(bc);
                self.open_color_picker(ColorTarget::BorderColor, None, &hex, "Цвет внешних границ");
            }
            if ui.toggle_value(&mut self.render_opts.show_internal_borders, "🏛️ Внутр.").changed() {
                if self.has_active_borders() { self.update_borders(false); }
                self.invalidate_render_cache();
            }
            if ui.toggle_value(&mut self.render_opts.show_region_borders, "🌐 Регионы").changed() {
                if self.has_active_borders() { self.update_borders(false); }
                self.invalidate_render_cache();
            }
            if ui.toggle_value(&mut self.render_opts.show_province_borders, "🗺️ Пров.").changed() {
                if self.has_active_borders() { self.update_borders(false); }
                self.invalidate_render_cache();
            }
            if ui.toggle_value(&mut self.render_opts.show_flags, "🚩 Флаги").changed() {
                render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, self.render_opts.show_flags, false);
                self.invalidate_render_cache();
            }
            ui.separator();

            if ui.button("🌊 Море").clicked() {
                self.active_tool = ToolId::PickSea;
            }
            let sea_col = self.sea_color_rgb.map(|c| Color32::from_rgb(c[0], c[1], c[2])).unwrap_or(Color32::from_rgb(24, 24, 34));
            let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, sea_col);
            if self.sea_color_rgb.is_some() && ui.button("❌").on_hover_text("Очистить море").clicked() {
                self.clear_sea();
            }
            ui.separator();

            if ui.toggle_value(&mut self.render_opts.show_paper_texture, "📜 Бумага").changed() {
                self.style_engine.vic2_paper = self.render_opts.show_paper_texture;
                self.render_3d.vic2.use_paper = self.render_opts.show_paper_texture;
                self.invalidate_render_cache();
            }
            if ui.toggle_value(&mut self.render_opts.show_water_texture, "🌊 Вода").changed() {
                if self.render_opts.show_water_texture && self.sea_color_rgb.is_none() {
                    self.auto_detect_sea();
                }
                self.render_3d.loaded_assets_key = None;
                self.invalidate_render_cache();
            }
            if ui.toggle_value(&mut self.render_opts.show_shadows, "🌑 Тени").changed() {
                if self.has_active_borders() { self.update_borders(false); }
                self.invalidate_render_cache();
            }
            if ui.button("📥 Текстуры...").clicked() {
                self.prompt_custom_textures();
                self.render_3d.loaded_assets_key = None;
            }
            ui.separator();

            if ui.button(self.filter_mode.label()).clicked() {
                self.filter_mode = self.filter_mode.next();
            }
            ui.toggle_value(&mut self.show_province_labels, "🏷️ Подписи");

            let style_lbl = match self.style_engine.style_mode.as_str() {
                "vic2" => "🏛️ Стиль: Vic2",
                "hoi4" => "🎖️ Стиль: HOI4",
                _ => "🎮 Стили игр",
            };
            if ui.button(style_lbl).clicked() {
                self.game_style_modal.steam_root_input = self.style_engine.last_steam_root.clone();
                self.game_style_modal.open = true;
            }
            let is_3d = self.render_3d.enabled;
            let btn_3d = egui::Button::new(if is_3d { "🧊 3D: ВКЛ" } else { "🧊 3D: ВЫКЛ" })
                .fill(if is_3d { Color32::from_rgb(0, 122, 204) } else { Color32::from_rgb(48, 48, 56) });
            if ui.add(btn_3d).on_hover_text("Настоящий аппаратный 3D-режим (wgpu)").clicked() {
                self.set_3d_mode(!is_3d, None);
            }
            let v2_active = is_3d && self.style_engine.style_mode == "vic2";
            if ui.selectable_label(v2_active, "🏛️ Vic2 3D").on_hover_text("Запустить 3D-режим Victoria 2").clicked() {
                self.set_3d_mode(true, Some("vic2"));
            }
            let h4_active = is_3d && self.style_engine.style_mode == "hoi4";
            if ui.selectable_label(h4_active, "🎖️ HOI4 3D").on_hover_text("Запустить 3D-режим Hearts of Iron IV").clicked() {
                self.set_3d_mode(true, Some("hoi4"));
            }
            if ui.button("🔄 Синхр. с игрой").on_hover_text("Загрузить оригинальные провинции, города и границы из игры/мода").clicked() {
                let target_mode = if self.style_engine.style_mode == "vic2" { "vic2" } else { "hoi4" };
                self.sync_with_game_map(target_mode);
            }
            if ui.button("🗺️ Шаблоны").clicked() {
                self.templates.open = true;
            }
            if ui.button("🏕️ Vic3").clicked() {
                self.tribes.open = true;
            }
            if ui.button("☢️ Ядерный").clicked() {
                self.nuke.open = true;
            }
            if ui.button("⚔️ Совет Войны").clicked() {
                self.war_council.open = true;
            }
        });
    }

    fn draw_status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&self.hover_info).size(12.0).color(Color32::from_gray(205)));
            ui.separator();
            ui.label(egui::RichText::new(&self.status_text).size(11.5).color(Color32::from_rgb(132, 220, 198)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Fit").clicked() {
                    if self.render_3d.enabled {
                        self.render_3d.camera.reset_view(54.0, 0.0, 1.55);
                    } else {
                        self.viewport_initialized = false;
                    }
                }
                if ui.button("1:1").clicked() {
                    self.zoom = 1.0;
                }
                if ui.button("+").clicked() {
                    self.zoom_step(1);
                }
                ui.label(
                    egui::RichText::new(format!("{}%", (self.zoom * 100.0).round() as i32))
                        .strong()
                        .color(Color32::from_rgb(0, 188, 255)),
                );
                if ui.button("−").clicked() {
                    self.zoom_step(-1);
                }
                ui.separator();
                ui.label(egui::RichText::new(&self.hover_coords).size(12.0));
                ui.separator();
                let sz_txt = if self.map_data.width > 0 {
                    format!("{}×{}", self.map_data.width, self.map_data.height)
                } else {
                    "—".to_string()
                };
                ui.label(egui::RichText::new(sz_txt).size(12.0).color(Color32::from_gray(160)));
            });
        });
    }

    fn draw_left_dock(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::ScrollArea::vertical().id_salt("left_dock_scroll").show(ui, |ui| {
            // Tools 2-column grid
            ui.group(|ui| {
                ui.label(egui::RichText::new("🛠️ Инструменты").strong());
                let tools = [
                    ToolId::AddCountry,
                    ToolId::RenameCountry,
                    ToolId::BrushProvince,
                    ToolId::ClaimCountryProvince,
                    ToolId::ClaimEntireRegion,
                    ToolId::ClaimCountryRegion,
                    ToolId::WarBrush,
                    ToolId::FloodFill,
                    ToolId::FillCountry,
                    ToolId::Eyedropper,
                    ToolId::PickSea,
                    ToolId::Vassal,
                    ToolId::Unvassal,
                    ToolId::MoveFlag,
                    ToolId::DrawBorder,
                    ToolId::EraseBorder,
                    ToolId::EraseFill,
                ];
                egui::Grid::new("tools_grid").num_columns(2).spacing([3.0, 3.0]).show(ui, |ui| {
                    for (i, &t) in tools.iter().enumerate() {
                        let active = self.active_tool == t;
                        let btn = egui::Button::new(egui::RichText::new(t.display_name()).size(11.5))
                            .min_size(Vec2::new(114.0, 22.0))
                            .fill(if active { Color32::from_rgb(9, 71, 113) } else { Color32::from_rgb(45, 45, 48) });
                        if ui.add(btn).clicked() {
                            self.active_tool = t;
                            if t == ToolId::Vassal {
                                self.vassal_step = 1;
                                self.vassal_suzerain_cid = None;
                            }
                            if t == ToolId::MoveFlag && !self.render_opts.show_flags {
                                self.render_opts.show_flags = true;
                                render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
                                self.invalidate_render_cache();
                            }
                        }
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });

                // Vassal mini-panel
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("👑 Вассал:").size(11.0).color(Color32::from_rgb(255, 183, 3)));
                    for (m, lbl) in [("shade", "Оттен."), ("color", "Цвет"), ("flag", "Флаг")] {
                        if ui.selectable_label(self.vassal_mode == m, egui::RichText::new(lbl).size(10.5)).clicked() {
                            self.vassal_mode = m.to_string();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(egui::RichText::new("🕊️ Освободить").size(10.5)).clicked() {
                        if let Some(cid) = self.inspector_selected_cid.clone().or_else(|| self.active_country_id.clone()) {
                            if self.map_data.countries.get(&cid).and_then(|c| c.vassal_of.as_ref()).is_some() {
                                self.unvassalize_country(&cid);
                            } else {
                                self.active_tool = ToolId::Unvassal;
                            }
                        } else {
                            self.active_tool = ToolId::Unvassal;
                        }
                    }
                    if ui.button(egui::RichText::new("🔓 Осв. всех").size(10.5)).clicked() {
                        self.active_tool = ToolId::UnvassalAll;
                    }
                });

                // War mini-panel
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("⚔️ Война:").size(11.0).color(Color32::from_rgb(255, 107, 107)));
                    for (m, lbl) in [("stripes", "Полосы"), ("annex_border", "Цвет+гр."), ("annex_clean", "Перекр.")] {
                        if ui.selectable_label(self.war_brush_style == m, egui::RichText::new(lbl).size(10.5)).clicked() {
                            self.war_brush_style = m.to_string();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(egui::RichText::new("🏳️ Капитуляция").size(10.5)).clicked() {
                        self.active_tool = ToolId::Capitulate;
                    }
                    if ui.button(egui::RichText::new("🕊️ Мир").size(10.5)).clicked() {
                        self.peace_all_territories();
                    }
                });
            });

            // Palette panel
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("🎨 Палитра").strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.link("Больше >>").clicked() {
                            let hex = self.new_country_color.clone();
                            self.open_color_picker(ColorTarget::NewCountry, None, &hex, "Цвет новой страны");
                        }
                    });
                });

                let active_c = self.active_country_id.as_ref().and_then(|cid| self.map_data.countries.get(cid));
                let active_hex = active_c.map(|c| c.color_hex.clone()).unwrap_or_else(|| "#E53935".to_string());
                let active_name = active_c.map(|c| c.name.clone()).unwrap_or_else(|| "Не выбрана".to_string());
                let active_rgb = hex_to_rgb(&active_hex);
                let new_rgb = hex_to_rgb(&self.new_country_color);

                ui.horizontal(|ui| {
                    let act_btn = egui::Button::new(" ")
                        .min_size(Vec2::new(28.0, 24.0))
                        .fill(Color32::from_rgb(active_rgb[0], active_rgb[1], active_rgb[2]));
                    if ui.add(act_btn).on_hover_text("Цвет активной страны").clicked() {
                        if let Some(cid) = self.active_country_id.clone() {
                            self.open_color_picker(ColorTarget::ActiveCountry, Some(cid), &active_hex, "Цвет активной страны");
                        }
                    }
                    let new_btn = egui::Button::new(" ")
                        .min_size(Vec2::new(28.0, 24.0))
                        .fill(Color32::from_rgb(new_rgb[0], new_rgb[1], new_rgb[2]));
                    if ui.add(new_btn).on_hover_text("Цвет новой страны").clicked() {
                        let nh = self.new_country_color.clone();
                        self.open_color_picker(ColorTarget::NewCountry, None, &nh, "Цвет новой страны");
                    }
                    if ui.button("⇄").on_hover_text("Поменять цвета").clicked() {
                        let old_new = self.new_country_color.clone();
                        self.new_country_color = active_hex.clone();
                        if let Some(cid) = self.active_country_id.clone() {
                            self.record_history("Смена цвета");
                            self.set_country_color(&cid, &old_new);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(active_name).size(11.5).strong());
                        ui.label(egui::RichText::new(format!("Нов.: {}", get_color_name(&self.new_country_color))).size(10.0).color(Color32::from_gray(155)));
                    });
                });

                // Active country card
                let owned_cnt = self
                    .active_country_id
                    .as_ref()
                    .and_then(|c| self.country_stats.get(c))
                    .map(|s| s.0)
                    .unwrap_or(0);

                // Refresh active flag preview texture IN PLACE without dropping TextureHandle mid-frame
                if let Some(ref cid) = self.active_country_id {
                    if let Some(fimg) = self.map_data.country_flags.get(cid) {
                        let need = self.active_flag_preview_tex.as_ref().map(|(k, _)| k != cid).unwrap_or(true);
                        if need {
                            let thumb = image::imageops::resize(fimg, 36, 24, image::imageops::FilterType::Triangle);
                            let pixels: Vec<Color32> = thumb.pixels().map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect();
                            let cimg = ColorImage { size: [36, 24], pixels };
                            if let Some((ref mut prev_cid, ref mut tex)) = self.active_flag_preview_tex {
                                tex.set(cimg, TextureOptions::LINEAR);
                                *prev_cid = cid.clone();
                            } else {
                                let tex = ctx.load_texture("active_flag_prev", cimg, TextureOptions::LINEAR);
                                self.active_flag_preview_tex = Some((cid.clone(), tex));
                            }
                        }
                    } else if let Some((ref mut prev_cid, _)) = self.active_flag_preview_tex {
                        prev_cid.clear();
                    }
                } else if let Some((ref mut prev_cid, _)) = self.active_flag_preview_tex {
                    prev_cid.clear();
                }

                ui.horizontal(|ui| {
                    let has_flag = self.active_country_id.as_ref().map(|c| self.map_data.country_flags.contains_key(c)).unwrap_or(false);
                    if has_flag {
                        if let Some((_, ref tex)) = self.active_flag_preview_tex {
                            ui.image((tex.id(), Vec2::new(36.0, 24.0)));
                        }
                    }
                    ui.label(egui::RichText::new(format!("Провинций: {}", owned_cnt)).size(11.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("🚩 Флаг").clicked() {
                            if let Some(cid) = self.active_country_id.clone() {
                                self.open_flag_selector(&cid);
                            }
                        }
                    });
                });

                // 16 Swatches
                for row in &SWATCH_ROWS {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for &hex_c in row {
                            let rgb = hex_to_rgb(hex_c);
                            let btn = egui::Button::new("")
                                .min_size(Vec2::new(26.0, 15.0))
                                .fill(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                            if ui.add(btn).clicked() {
                                if self.active_tool == ToolId::AddCountry {
                                    self.new_country_color = hex_c.to_string();
                                } else if let Some(cid) = self.active_country_id.clone() {
                                    self.record_history("Смена цвета");
                                    self.set_country_color(&cid, hex_c);
                                }
                            }
                        }
                    });
                }
            });

            // Layers panel
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("📑 Слои").strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("➕ Загрузить").clicked() {
                            self.prompt_add_layer(self.active_layer_tab);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if ui.selectable_label(self.active_layer_tab == LayerTab::Provinces, "🏛️ Провинции").clicked() {
                        self.active_layer_tab = LayerTab::Provinces;
                    }
                    if ui.selectable_label(self.active_layer_tab == LayerTab::Regions, "🌐 Регионы").clicked() {
                        self.active_layer_tab = LayerTab::Regions;
                    }
                });
                let base_title = if self.active_layer_tab == LayerTab::Provinces {
                    "🔒 Основная карта провинций"
                } else {
                    "🔒 Основная карта регионов"
                };
                ui.label(egui::RichText::new(base_title).size(11.0).color(Color32::from_rgb(128, 255, 144)));

                let tab = self.active_layer_tab;
                let mut toggle_lid: Option<String> = None;
                let mut toggle_mask_lid: Option<String> = None;
                let mut merge_lid: Option<String> = None;
                let mut remove_lid: Option<String> = None;

                let layers_snapshot: Vec<(String, String, bool, bool, Vec<u8>, usize, usize)> = {
                    let list = if tab == LayerTab::Provinces { &self.province_layers } else { &self.region_layers };
                    list.iter()
                        .rev()
                        .map(|l| {
                            let has_holes = l.layer_mask.iter().any(|&m| !m);
                            (l.id.clone(), l.name.clone(), l.enabled, has_holes, l.thumb_rgba.clone(), l.thumb_w, l.thumb_h)
                        })
                        .collect()
                };

                for (lid, lname, enabled, has_holes, thumb_rgba, tw, th) in layers_snapshot {
                    if !self.layer_thumbs.contains_key(&lid) && !thumb_rgba.is_empty() {
                        let img = ColorImage::from_rgba_unmultiplied([tw, th], &thumb_rgba);
                        let tex = ctx.load_texture(format!("layer_thumb_{}", lid), img, TextureOptions::NEAREST);
                        self.layer_thumbs.insert(lid.clone(), tex);
                    }
                    ui.horizontal(|ui| {
                        let mut chk = enabled;
                        if ui.checkbox(&mut chk, "").changed() {
                            toggle_lid = Some(lid.clone());
                        }
                        if let Some(tex) = self.layer_thumbs.get(&lid) {
                            ui.image((tex.id(), Vec2::new(28.0, 18.0)));
                        }
                        ui.label(egui::RichText::new(&lname).size(11.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("✕").on_hover_text("Удалить слой").clicked() {
                                remove_lid = Some(lid.clone());
                            }
                            if ui.button("⬇").on_hover_text("Слить с основной картой").clicked() {
                                merge_lid = Some(lid.clone());
                            }
                            let mask_icon = if has_holes { "🪟" } else { "⬛" };
                            let mask_tip = if has_holes {
                                "Прозрачный фон (клик: перекрыть карту полностью)"
                            } else {
                                "Полное перекрытие (клик: сделать цвет угла прозрачным)"
                            };
                            if ui.button(mask_icon).on_hover_text(mask_tip).clicked() {
                                toggle_mask_lid = Some(lid.clone());
                            }
                        });
                    });
                }

                if let Some(lid) = toggle_lid {
                    let list = if tab == LayerTab::Provinces { &mut self.province_layers } else { &mut self.region_layers };
                    if let Some(l) = list.iter_mut().find(|x| x.id == lid) {
                        l.enabled = !l.enabled;
                    }
                    self.rebuild_layers();
                }
                if let Some(lid) = toggle_mask_lid {
                    let list = if tab == LayerTab::Provinces { &mut self.province_layers } else { &mut self.region_layers };
                    if let Some(l) = list.iter_mut().find(|x| x.id == lid) {
                        let has_holes = l.layer_mask.iter().any(|&m| !m);
                        if has_holes {
                            l.layer_mask.fill(true);
                        } else if l.raw_arr.len() >= 3 {
                            let c0 = [l.raw_arr[0], l.raw_arr[1], l.raw_arr[2]];
                            for (i, px) in l.raw_arr.chunks_exact(3).enumerate() {
                                if i < l.layer_mask.len() {
                                    l.layer_mask[i] = px != c0;
                                }
                            }
                        }
                    }
                    self.rebuild_layers();
                }
                if let Some(lid) = merge_lid {
                    self.merge_layer(&lid, tab);
                }
                if let Some(lid) = remove_lid {
                    if tab == LayerTab::Provinces {
                        self.province_layers.retain(|x| x.id != lid);
                    } else {
                        self.region_layers.retain(|x| x.id != lid);
                    }
                    self.rebuild_layers();
                }
            });
        });
    }

    fn draw_right_dock(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.selectable_label(self.right_tab == RightTab::Countries, "🏛️ Страны").clicked() {
                self.right_tab = RightTab::Countries;
            }
            if ui.selectable_label(self.right_tab == RightTab::Journal, "🕒 Журнал").clicked() {
                self.right_tab = RightTab::Journal;
            }
            if ui.selectable_label(self.right_tab == RightTab::Saves, "💾 Сохранения").clicked() {
                self.right_tab = RightTab::Saves;
                let saves_root = self.app_dir.join("saves");
                self.save_modal.saves_cache = crate::project_io::list_saves(&saves_root);
            }
        });
        ui.separator();

        match self.right_tab {
            RightTab::Countries => {
                ui.horizontal(|ui| {
                    ui.label("🔍");
                    ui.text_edit_singleline(&mut self.country_search);
                });
                let empty_cnt = self
                    .sorted_countries
                    .iter()
                    .filter(|cid| {
                        let (owned, occ) = self.country_stats.get(*cid).copied().unwrap_or((0, 0));
                        owned == 0 && occ == 0
                    })
                    .count();
                let mut do_purge_empty = false;
                let mut delete_cid: Option<String> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                    let purge_lbl = format!("🧹 Удалить пустые ({})", empty_cnt);
                    if ui
                        .add_enabled(empty_cnt > 0, egui::Button::new(purge_lbl))
                        .on_hover_text("Удалить из списка все страны, которых уже нет на карте (0 провинций)")
                        .clicked()
                    {
                        do_purge_empty = true;
                    }
                    let sel_cid = self.inspector_selected_cid.clone().or_else(|| self.active_country_id.clone());
                    if ui
                        .add_enabled(sel_cid.is_some(), egui::Button::new("🗑️ Удалить"))
                        .on_hover_text("Удалить выбранную страну")
                        .clicked()
                    {
                        delete_cid = sel_cid;
                    }
                });
                let filter_q = self.country_search.to_lowercase();
                let mut select_cid: Option<String> = None;
                let mut rename_cid: Option<String> = None;
                let mut color_cid: Option<String> = None;
                let mut flag_cid: Option<String> = None;
                let mut remove_flag_cid: Option<String> = None;
                let mut unvassal_cid: Option<String> = None;

                egui::ScrollArea::vertical().id_salt("countries_scroll").show(ui, |ui| {
                    for cid in &self.sorted_countries {
                        let Some(c) = self.map_data.countries.get(cid) else { continue; };
                        if !filter_q.is_empty() && !c.name.to_lowercase().contains(&filter_q) && !cid.to_lowercase().contains(&filter_q) {
                            continue;
                        }
                        let (owned, occ) = self.country_stats.get(cid).copied().unwrap_or((0, 0));
                        let rgb = hex_to_rgb(&c.color_hex);
                        let is_active = self.active_country_id.as_deref() == Some(cid.as_str());
                        let is_sel = self.inspector_selected_cid.as_deref() == Some(cid.as_str());
                        let has_flag = self.map_data.country_flags.contains_key(cid);

                        let vassal_tag = if c.vassal_of.is_some() { " 👑" } else if c.is_tribe { " 🏕️" } else { "" };
                        let occ_tag = if occ > 0 { format!(" (+{})", occ) } else { String::new() };
                        let flag_tag = if has_flag { " 🚩" } else { "" };
                        let lbl = format!("{}{} — {}{}{}", c.name, vassal_tag, owned, occ_tag, flag_tag);

                        let row_resp = ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                            ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                            let lbl_resp = ui.selectable_label(is_active || is_sel, egui::RichText::new(lbl).size(11.5));
                            if owned == 0 && occ == 0 {
                                if ui.small_button("🗑️").on_hover_text("Удалить страну (нет на карте)").clicked() {
                                    delete_cid = Some(cid.clone());
                                }
                            }
                            lbl_resp
                        });
                        let resp = row_resp.inner;
                        if resp.clicked() {
                            select_cid = Some(cid.clone());
                        }
                        if resp.double_clicked() {
                            rename_cid = Some(cid.clone());
                        }
                        resp.context_menu(|ui| {
                            if ui.button("✏️ Переименовать").clicked() {
                                rename_cid = Some(cid.clone());
                                ui.close_menu();
                            }
                            if ui.button("🎨 Сменить цвет").clicked() {
                                color_cid = Some(cid.clone());
                                ui.close_menu();
                            }
                            if ui.button("🚩 Назначить флаг...").clicked() {
                                flag_cid = Some(cid.clone());
                                ui.close_menu();
                            }
                            if has_flag && ui.button("❌ Убрать флаг").clicked() {
                                remove_flag_cid = Some(cid.clone());
                                ui.close_menu();
                            }
                            if c.vassal_of.is_some() && ui.button("🕊️ Освободить вассала").clicked() {
                                unvassal_cid = Some(cid.clone());
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("🗑️ Удалить страну").clicked() {
                                delete_cid = Some(cid.clone());
                                ui.close_menu();
                            }
                        });
                    }
                });

                if let Some(cid) = select_cid {
                    self.active_country_id = Some(cid.clone());
                    self.inspector_selected_cid = Some(cid);
                }
                if let Some(cid) = rename_cid {
                    let name = self.map_data.countries.get(&cid).map(|c| c.name.clone()).unwrap_or_default();
                    self.rename_modal = crate::app::RenameModal { open: true, cid, input: name };
                }
                if let Some(cid) = color_cid {
                    let hex = self.map_data.countries.get(&cid).map(|c| c.color_hex.clone()).unwrap_or_else(|| "#FFFFFF".to_string());
                    self.open_color_picker(ColorTarget::CountryById, Some(cid), &hex, "Цвет страны");
                }
                if let Some(cid) = flag_cid {
                    self.open_flag_selector(&cid);
                }
                if let Some(cid) = remove_flag_cid {
                    self.remove_flag_from_country(&cid);
                }
                if let Some(cid) = unvassal_cid {
                    self.unvassalize_country(&cid);
                }
                if let Some(cid) = delete_cid {
                    self.delete_country_by_id(&cid);
                }
                if do_purge_empty {
                    self.purge_empty_countries();
                }
            }
            RightTab::Journal => {
                ui.horizontal(|ui| {
                    if ui.button("↩️ Отмена (Ctrl+Z)").clicked() {
                        self.undo();
                    }
                    if ui.button("💾 Сохранить").clicked() {
                        self.open_save_manager();
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().id_salt("journal_scroll").show(ui, |ui| {
                    for (idx, snap) in self.history.iter().enumerate().rev() {
                        ui.label(egui::RichText::new(format!("#{}: {}", idx + 1, snap.label)).size(11.5));
                    }
                    if self.history.is_empty() {
                        ui.label(egui::RichText::new("История действий пуста.").color(Color32::from_gray(140)));
                    }
                });
            }
            RightTab::Saves => {
                if ui.button("💾 Открыть менеджер сохранений...").clicked() {
                    self.open_save_manager();
                }
                ui.separator();
                let mut load_path: Option<PathBuf> = None;
                egui::ScrollArea::vertical().id_salt("saves_quick_scroll").show(ui, |ui| {
                    for entry in &self.save_modal.saves_cache {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&entry.name).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("📂 Загрузить").clicked() {
                                    load_path = Some(entry.path.clone());
                                }
                            });
                        });
                        if !entry.timestamp.is_empty() {
                            ui.label(egui::RichText::new(&entry.timestamp).size(10.0).color(Color32::from_gray(140)));
                        }
                        ui.separator();
                    }
                });
                if let Some(p) = load_path {
                    self.do_load_project(&p);
                }
            }
        }
    }

    fn draw_canvas(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let avail = ui.available_rect_before_wrap();
        let (resp, painter) = ui.allocate_painter(avail.size(), Sense::click_and_drag());

        let mw = self.map_data.width as f32;
        let mh = self.map_data.height as f32;
        if mw <= 0.0 || mh <= 0.0 {
            painter.text(
                avail.center(),
                Align2::CENTER_CENTER,
                "Карта не загружена. Нажмите Файл -> Загрузить карты (Ctrl+O)",
                FontId::proportional(16.0),
                Color32::from_gray(170),
            );
            return;
        }

        if !self.viewport_initialized {
            let zx = (avail.width() * 0.96) / mw;
            let zy = (avail.height() * 0.96) / mh;
            self.zoom = zx.min(zy).clamp(0.05, 5.0);
            self.pan_x = (avail.width() - mw * self.zoom) * 0.5;
            self.pan_y = (avail.height() - mh * self.zoom) * 0.5;
            self.viewport_initialized = true;
        }

        if self.render_3d.enabled {
            self.draw_canvas_3d(ui, ctx, avail, resp, painter);
            return;
        }

        // Scroll wheel zoom anchored under cursor
        let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
        if resp.hovered() && scroll_y.abs() > 0.01 {
            let pointer = resp.hover_pos().unwrap_or(avail.center());
            let local_x = pointer.x - avail.min.x;
            let local_y = pointer.y - avail.min.y;
            let world_x = (local_x - self.pan_x) / self.zoom;
            let world_y = (local_y - self.pan_y) / self.zoom;

            let factor = if scroll_y > 0.0 { 1.15 } else { 1.0 / 1.15 };
            self.zoom = (self.zoom * factor).clamp(0.05, 8.0);
            self.pan_x = local_x - world_x * self.zoom;
            self.pan_y = local_y - world_y * self.zoom;
        }

        // Panning with RMB or MMB drag
        let rmb_drag = resp.dragged_by(egui::PointerButton::Secondary);
        let mmb_drag = resp.dragged_by(egui::PointerButton::Middle);
        if rmb_drag || mmb_drag {
            self.is_panning = true;
            let delta = resp.drag_delta();
            self.pan_x += delta.x;
            self.pan_y += delta.y;
        } else if self.is_panning && !ctx.input(|i| i.pointer.secondary_down() || i.pointer.middle_down()) {
            self.is_panning = false;
        }

        let map_origin = Pos2::new(avail.min.x + self.pan_x, avail.min.y + self.pan_y);
        let map_rect = Rect::from_min_size(map_origin, Vec2::new(mw * self.zoom, mh * self.zoom));

        let active_tex = if self.zoom < 0.65 && !self.is_painting_drag {
            self.map_texture_lod.as_ref().or(self.map_texture.as_ref())
        } else {
            self.map_texture.as_ref()
        };
        if let Some(tex) = active_tex {
            painter.image(
                tex.id(),
                map_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        // Map coordinate conversion helpers
        let zoom = self.zoom;
        let to_screen = move |mx: f32, my: f32| -> Pos2 {
            Pos2::new(map_origin.x + mx * zoom, map_origin.y + my * zoom)
        };
        let to_map = move |sp: Pos2| -> (i32, i32) {
            (
                ((sp.x - map_origin.x) / zoom).floor() as i32,
                ((sp.y - map_origin.y) / zoom).floor() as i32,
            )
        };

        // Hover & Mouse Actions
        let shift = ctx.input(|i| i.modifiers.shift);
        if let Some(hp) = resp.hover_pos() {
            let (mx, my) = to_map(hp);
            self.update_hover(mx, my);
        }

        let pointer_pos = ctx.input(|i| i.pointer.interact_pos()).or_else(|| resp.hover_pos());
        let primary_pressed = ctx.input(|i| i.pointer.primary_pressed());
        let primary_down = ctx.input(|i| i.pointer.primary_down());
        let primary_released = ctx.input(|i| i.pointer.primary_released());

        if self.active_tool == ToolId::MoveFlag && resp.double_clicked_by(egui::PointerButton::Primary) {
            if let Some(p) = pointer_pos {
                let (mx, my) = to_map(p);
                self.on_map_double_click(mx, my);
            }
        } else if primary_pressed && resp.hovered() {
            if let Some(p) = pointer_pos {
                let (mx, my) = to_map(p);
                self.on_map_left_press(mx, my, shift);
            }
        } else if self.is_painting_drag && primary_down {
            if let Some(p) = pointer_pos {
                let (mx, my) = to_map(p);
                self.on_map_left_drag(mx, my, shift);
            }
        }
        if self.is_painting_drag && (primary_released || !primary_down) {
            self.on_map_left_release();
        }

        // Right click (non-drag) actions
        if resp.clicked_by(egui::PointerButton::Secondary) {
            if self.war_council.placing_points && !self.war_council.waypoints.is_empty() {
                self.war_council.waypoints.pop();
            } else if self.nuke.targeting_active && self.nuke.use_waypoints && !self.nuke.waypoints.is_empty() {
                self.nuke.waypoints.pop();
            } else if self.nuke.targeting_active {
                self.nuke.targeting_active = false;
            } else if self.templates.place_active {
                self.templates.place_active = false;
            } else if self.tribes.assign_mode.is_some() {
                self.tribes.assign_mode = None;
            } else if self.active_tool == ToolId::PickSea {
                self.active_tool = ToolId::BrushProvince;
            } else if self.active_tool == ToolId::Vassal && self.vassal_step == 2 {
                self.vassal_step = 1;
                self.vassal_suzerain_cid = None;
                self.status_text = "👑 Выбор сюзерена сброшен.".to_string();
            } else if let Some(p) = resp.interact_pointer_pos() {
                let (mx, my) = to_map(p);
                if let Some(pid) = self.pid_at_map_coord(mx, my) {
                    if self.map_data.occupations.contains_key(&pid) {
                        self.record_history("Снятие оккупации");
                        self.deoccupy_province(&pid);
                        self.recompute_country_stats();
                    }
                }
            }
        }

        // --- Overlays on canvas ---
        // 1. Country name labels
        if self.show_province_labels {
            for (cid, cdata) in &self.map_data.countries {
                if cdata.name.is_empty() { continue; }
                let mut sx = 0i64;
                let mut sy = 0i64;
                let mut cnt = 0i64;
                for (pid, owner) in &self.map_data.ownership {
                    if owner == cid && !self.sea_pids.contains(pid) {
                        if let Some(p) = self.map_data.provinces.get(pid) {
                            sx += p.center.0 as i64;
                            sy += p.center.1 as i64;
                            cnt += 1;
                        }
                    }
                }
                if cnt > 0 {
                    let pos = to_screen((sx / cnt) as f32, (sy / cnt) as f32);
                    if avail.contains(pos) {
                        let fsz = (12.0 * self.zoom.sqrt()).clamp(9.0, 20.0);
                        painter.text(pos + Vec2::new(1.0, 1.0), Align2::CENTER_CENTER, &cdata.name, FontId::proportional(fsz), Color32::BLACK);
                        painter.text(pos, Align2::CENTER_CENTER, &cdata.name, FontId::proportional(fsz), Color32::WHITE);
                    }
                }
            }
        }

        // 2. War Council waypoints & battle icon
        if self.war_council.waypoints.len() >= 2 {
            let pts: Vec<Pos2> = self.war_council.waypoints.iter().map(|&(x, y)| to_screen(x as f32, y as f32)).collect();
            for seg in pts.windows(2) {
                painter.line_segment([seg[0], seg[1]], Stroke::new(6.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 200)));
                painter.line_segment([seg[0], seg[1]], Stroke::new(3.0_f32, Color32::from_rgb(213, 0, 0)));
            }
            let p1 = pts[pts.len() - 2];
            let p2 = pts[pts.len() - 1];
            let ang = (p2.y - p1.y).atan2(p2.x - p1.x);
            let a_len = 16.0;
            let a_w = 7.0;
            let ap1 = Pos2::new(p2.x - a_len * ang.cos() + a_w * ang.sin(), p2.y - a_len * ang.sin() - a_w * ang.cos());
            let ap2 = Pos2::new(p2.x - a_len * ang.cos() - a_w * ang.sin(), p2.y - a_len * ang.sin() + a_w * ang.cos());
            painter.add(egui::Shape::convex_polygon(vec![p2, ap1, ap2], Color32::from_rgb(213, 0, 0), Stroke::NONE));
        }
        for (i, &(wx, wy)) in self.war_council.waypoints.iter().enumerate() {
            let sp = to_screen(wx as f32, wy as f32);
            painter.circle_filled(sp, 5.0, Color32::from_rgb(255, 183, 3));
            painter.text(sp + Vec2::new(0.0, -10.0), Align2::CENTER_BOTTOM, format!("#{}", i + 1), FontId::proportional(11.0), Color32::WHITE);
        }
        if let Some((bx, by)) = self.war_council.battle_icon_pos {
            painter.text(to_screen(bx as f32, by as f32), Align2::CENTER_CENTER, "💥", FontId::proportional(22.0), Color32::WHITE);
        }

        // 3. Nuclear craters & radiation zones
        for c in &self.nuke.craters {
            let sp = to_screen(c.x as f32, c.y as f32);
            if self.nuke.anim_radiation {
                let rr = c.rad_r as f32 * self.zoom;
                painter.circle_stroke(sp, rr * 0.72, Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(118, 255, 3, 180)));
                painter.circle_stroke(sp, rr * 0.52, Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(57, 255, 20, 200)));
                painter.circle_stroke(sp, rr * 0.34, Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 23, 68, 220)));
            }
            let r_s = c.r as f32 * self.zoom;
            painter.circle_filled(sp, r_s * 0.3, Color32::from_rgba_unmultiplied(35, 20, 20, 170));
            painter.circle_stroke(sp, r_s * 0.75, Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(255, 152, 0, 220)));
            painter.circle_filled(sp, 10.0, Color32::from_rgb(255, 214, 0));
            painter.text(sp, Align2::CENTER_CENTER, "☢", FontId::proportional(15.0), Color32::BLACK);
        }

        // Nuke waypoints & trajectories
        if self.nuke.waypoints.len() >= 2 {
            let (bx, by) = (self.nuke.waypoints[0].0 as f32, self.nuke.waypoints[0].1 as f32);
            for (i, &(tx_i, ty_i)) in self.nuke.waypoints[1..].iter().enumerate() {
                let tx = tx_i as f32;
                let ty = ty_i as f32;
                let dist = (tx - bx).hypot(ty - by);
                let h_arc = (dist * 0.22).max(32.0).min(170.0);
                let mut arc_pts = Vec::with_capacity(25);
                for s in 0..=24 {
                    let t = s as f32 / 24.0;
                    let ax = (1.0 - t) * bx + t * tx;
                    let ay = (1.0 - t) * by + t * ty - 4.0 * h_arc * t * (1.0 - t);
                    arc_pts.push(to_screen(ax, ay));
                }
                for seg in arc_pts.windows(2) {
                    painter.line_segment([seg[0], seg[1]], Stroke::new(2.5_f32, Color32::from_rgb(255, 145, 0)));
                }
                let tsp = to_screen(tx, ty);
                painter.circle_filled(tsp, 9.0, Color32::from_rgb(213, 0, 0));
                painter.text(tsp + Vec2::new(0.0, -12.0), Align2::CENTER_BOTTOM, format!("🎯 #{}", i + 1), FontId::proportional(11.0), Color32::from_rgb(255, 138, 128));
            }
        }
        if let Some(&(bx, by)) = self.nuke.waypoints.first() {
            let bsp = to_screen(bx as f32, by as f32);
            painter.circle_filled(bsp, 10.0, Color32::from_rgb(0, 200, 83));
            painter.text(bsp, Align2::CENTER_CENTER, "🚀", FontId::proportional(13.0), Color32::WHITE);
        }

        // Active nuke animation
        if let Some(ref anim) = self.nuke.active_anim {
            let secs = anim.start_time.elapsed().as_secs_f32();
            match anim.phase {
                NukeAnimPhase::MissileFlight => {
                    let t = (secs / 1.1).clamp(0.0, 1.0);
                    let (bx, by) = anim.base_pos;
                    for &(tx_i, ty_i) in &anim.targets {
                        let tx = tx_i as f32;
                        let ty = ty_i as f32;
                        let dist = (tx - bx).hypot(ty - by);
                        let h_arc = (dist * 0.22).max(32.0).min(170.0);
                        let mx = (1.0 - t) * bx + t * tx;
                        let my = (1.0 - t) * by + t * ty - 4.0 * h_arc * t * (1.0 - t);
                        let mp = to_screen(mx, my);
                        painter.circle_filled(mp, 6.0, Color32::from_rgb(255, 214, 0));
                        painter.text(mp, Align2::CENTER_CENTER, "🚀", FontId::proportional(16.0), Color32::WHITE);
                    }
                }
                NukeAnimPhase::Detonation => {
                    let p = (secs / 1.4).clamp(0.0, 1.0);
                    for &(tx_i, ty_i) in &anim.targets {
                        let sp = to_screen(tx_i as f32, ty_i as f32);
                        let r_wave = anim.blast_radius as f32 * self.zoom * p;
                        let alpha = ((1.0 - p) * 230.0) as u8;
                        painter.circle_filled(sp, r_wave * 0.6, Color32::from_rgba_unmultiplied(255, 160, 0, alpha / 2));
                        painter.circle_stroke(sp, r_wave, Stroke::new(3.5_f32, Color32::from_rgba_unmultiplied(255, 240, 180, alpha)));
                    }
                }
            }
        }
    }

    fn draw_canvas_3d(
        &mut self,
        _ui: &mut egui::Ui,
        ctx: &egui::Context,
        avail: Rect,
        resp: egui::Response,
        painter: egui::Painter,
    ) {
        let mw_u = self.map_data.width;
        let mh_u = self.map_data.height;
        let mw = mw_u as f32;
        let mh = mh_u as f32;
        let half_w = (mw / mh.max(1.0)).max(0.5);

        self.ensure_3d_assets();
        self.render_3d.camera.aspect = (avail.width() / avail.height().max(1.0)).max(0.1);
        self.render_3d.last_viewport_rect = avail;

        // 1. Scroll wheel zoom (towards cursor target slightly)
        let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
        if resp.hovered() && scroll_y.abs() > 0.01 {
            let factor = if scroll_y > 0.0 { 0.88 } else { 1.13 };
            self.render_3d.camera.distance = (self.render_3d.camera.distance * factor).clamp(0.06, 4.2);
        }

        // 2. Camera controls: MMB drag = Pan, RMB drag = Orbit/Tilt
        if resp.dragged_by(egui::PointerButton::Middle) {
            let d = resp.drag_delta();
            self.render_3d.camera.pan_screen_delta(
                d.x / avail.width().max(1.0),
                d.y / avail.height().max(1.0),
                half_w,
            );
        }
        if resp.dragged_by(egui::PointerButton::Secondary) {
            let d = resp.drag_delta();
            self.render_3d.is_orbiting = true;
            self.render_3d.camera.yaw_deg = (self.render_3d.camera.yaw_deg - d.x * 0.25).rem_euclid(360.0);
            self.render_3d.camera.pitch_deg = (self.render_3d.camera.pitch_deg + d.y * 0.24).clamp(14.0, 89.0);
        } else if self.render_3d.is_orbiting && !ctx.input(|i| i.pointer.secondary_down()) {
            self.render_3d.is_orbiting = false;
        }

        // Keyboard WASD / QE / RF navigation
        if !ctx.wants_keyboard_input() && avail.width() > 1.0 {
            let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
            let pan_sp = dt * 1.4;
            let mut dx = 0.0f32;
            let mut dy = 0.0f32;
            ctx.input(|i| {
                if i.key_down(Key::A) || i.key_down(Key::ArrowLeft) { dx += pan_sp; }
                if i.key_down(Key::D) || i.key_down(Key::ArrowRight) { dx -= pan_sp; }
                if i.key_down(Key::W) || i.key_down(Key::ArrowUp) { dy += pan_sp; }
                if i.key_down(Key::S) || i.key_down(Key::ArrowDown) { dy -= pan_sp; }
                if i.key_down(Key::Q) { self.render_3d.camera.yaw_deg = (self.render_3d.camera.yaw_deg - 65.0 * dt).rem_euclid(360.0); }
                if i.key_down(Key::E) { self.render_3d.camera.yaw_deg = (self.render_3d.camera.yaw_deg + 65.0 * dt).rem_euclid(360.0); }
                if i.key_down(Key::R) { self.render_3d.camera.pitch_deg = (self.render_3d.camera.pitch_deg + 45.0 * dt).clamp(14.0, 89.0); }
                if i.key_down(Key::F) { self.render_3d.camera.pitch_deg = (self.render_3d.camera.pitch_deg - 45.0 * dt).clamp(14.0, 89.0); }
            });
            if dx != 0.0 || dy != 0.0 {
                self.render_3d.camera.pan_screen_delta(dx * 0.35, dy * 0.35, half_w);
            }
        }

        // 3. Submit true wgpu 3D render callback
        let profile = Game3dProfile::from_mode_str(&self.style_engine.style_mode);
        let water_level = self
            .render_3d
            .current_assets
            .as_ref()
            .map(|a| a.water_level)
            .unwrap_or(0.25);
        let water_tint_rgb = if self.style_engine.water_tint {
            self.sea_color_rgb
        } else {
            None
        };
        let show_water = if profile == Game3dProfile::None {
            self.render_opts.show_water_texture || self.style_engine.show_water
        } else {
            self.style_engine.show_water
        };
        let show_ext_borders = self.render_opts.show_borders || self.render_opts.map_mode == "outline";
        let uniforms = build_uniforms(
            &self.render_3d.camera,
            half_w,
            self.render_3d.relief_scale,
            water_level,
            self.style_engine.terrain_opacity,
            profile,
            show_water,
            water_tint_rgb,
            self.render_3d.vic2.use_paper || self.style_engine.vic2_paper,
            self.render_3d.animated_water,
            self.style_engine.hoi4_border_glow,
            self.render_3d.fog_strength,
            self.render_3d.show_rivers,
            self.sea_mask.is_some(),
            self.render_opts.border_color_rgb,
            show_ext_borders,
            &self.render_3d.vic2,
            self.render_3d.start_time.elapsed().as_secs_f32(),
        );
        let target_format = self
            .render_3d
            .target_format
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        painter.add(egui_wgpu::Callback::new_paint_callback(
            avail,
            Map3dCallback {
                uniforms,
                viewport_pts: [avail.width(), avail.height()],
                target_format,
                pending: std::sync::Arc::clone(&self.render_3d.pending),
            },
        ));

        // 4. 3D Raycast Hover & Brush Painting (LMB directly paints on the 3D terrain!)
        let shift = ctx.input(|i| i.modifiers.shift);
        let relief_scale = self.render_3d.relief_scale;
        let cam_snap = self.render_3d.camera.clone();
        let assets_snap = self.render_3d.current_assets.clone();
        let raycast_pos = |sp: Pos2| -> Option<(i32, i32)> {
            cam_snap.screen_to_map_raycast(
                sp,
                avail,
                half_w,
                relief_scale,
                assets_snap.as_deref(),
                mw_u,
                mh_u,
            )
        };

        if let Some(hp) = resp.hover_pos() {
            if let Some((mx, my)) = raycast_pos(hp) {
                self.update_hover(mx, my);
            }
        }

        let pointer_pos = ctx.input(|i| i.pointer.interact_pos()).or_else(|| resp.hover_pos());
        let primary_pressed = ctx.input(|i| i.pointer.primary_pressed());
        let primary_down = ctx.input(|i| i.pointer.primary_down());
        let primary_released = ctx.input(|i| i.pointer.primary_released());

        if self.active_tool == ToolId::MoveFlag && resp.double_clicked_by(egui::PointerButton::Primary) {
            if let Some(p) = pointer_pos {
                if let Some((mx, my)) = raycast_pos(p) {
                    self.on_map_double_click(mx, my);
                }
            }
        } else if primary_pressed && resp.hovered() {
            if let Some(p) = pointer_pos {
                if let Some((mx, my)) = raycast_pos(p) {
                    self.on_map_left_press(mx, my, shift);
                }
            }
        } else if self.is_painting_drag && primary_down {
            if let Some(p) = pointer_pos {
                if let Some((mx, my)) = raycast_pos(p) {
                    self.on_map_left_drag(mx, my, shift);
                }
            }
        }
        if self.is_painting_drag && (primary_released || !primary_down) {
            self.on_map_left_release();
        }

        if resp.clicked_by(egui::PointerButton::Secondary) {
            if self.war_council.placing_points && !self.war_council.waypoints.is_empty() {
                self.war_council.waypoints.pop();
            } else if self.nuke.targeting_active && self.nuke.use_waypoints && !self.nuke.waypoints.is_empty() {
                self.nuke.waypoints.pop();
            } else if self.nuke.targeting_active {
                self.nuke.targeting_active = false;
            } else if self.templates.place_active {
                self.templates.place_active = false;
            } else if self.tribes.assign_mode.is_some() {
                self.tribes.assign_mode = None;
            } else if self.active_tool == ToolId::PickSea {
                self.active_tool = ToolId::BrushProvince;
            } else if self.active_tool == ToolId::Vassal && self.vassal_step == 2 {
                self.vassal_step = 1;
                self.vassal_suzerain_cid = None;
                self.status_text = "👑 Выбор сюзерена сброшен.".to_string();
            }
        }

        // 5. Project 3D Labels, Battle Arrows & Nuke Craters onto 3D surface
        let project_3d = |mx: f32, my: f32| -> Option<Pos2> {
            let y_surf = if let Some(ref ass) = self.render_3d.current_assets {
                let hval = ass.sample_height_uv(mx / mw, my / mh);
                (hval - ass.water_level) * relief_scale + 0.004
            } else {
                0.004
            };
            self.render_3d
                .camera
                .project_map_to_screen(mx, my, mw_u, mh_u, half_w, avail, y_surf)
        };

        if self.show_province_labels {
            for (cid, cdata) in &self.map_data.countries {
                if cdata.name.is_empty() { continue; }
                let mut sx = 0i64;
                let mut sy = 0i64;
                let mut cnt = 0i64;
                for (pid, owner) in &self.map_data.ownership {
                    if owner == cid && !self.sea_pids.contains(pid) {
                        if let Some(p) = self.map_data.provinces.get(pid) {
                            sx += p.center.0 as i64;
                            sy += p.center.1 as i64;
                            cnt += 1;
                        }
                    }
                }
                if cnt > 0 {
                    if let Some(pos) = project_3d((sx / cnt) as f32, (sy / cnt) as f32) {
                        if avail.contains(pos) {
                            let fsz = (14.0 / self.render_3d.camera.distance.max(0.35)).clamp(9.0, 20.0);
                            painter.text(pos + Vec2::new(1.0, 1.0), Align2::CENTER_CENTER, &cdata.name, FontId::proportional(fsz), Color32::BLACK);
                            painter.text(pos, Align2::CENTER_CENTER, &cdata.name, FontId::proportional(fsz), Color32::WHITE);
                        }
                    }
                }
            }
        }

        if self.war_council.waypoints.len() >= 2 {
            let pts: Vec<Pos2> = self.war_council.waypoints.iter().filter_map(|&(x, y)| project_3d(x as f32, y as f32)).collect();
            for seg in pts.windows(2) {
                painter.line_segment([seg[0], seg[1]], Stroke::new(5.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 200)));
                painter.line_segment([seg[0], seg[1]], Stroke::new(2.5_f32, Color32::from_rgb(213, 0, 0)));
            }
        }
        for (i, &(wx, wy)) in self.war_council.waypoints.iter().enumerate() {
            if let Some(sp) = project_3d(wx as f32, wy as f32) {
                if avail.contains(sp) {
                    painter.circle_filled(sp, 5.0, Color32::from_rgb(255, 183, 3));
                    painter.text(sp + Vec2::new(0.0, -10.0), Align2::CENTER_BOTTOM, format!("#{}", i + 1), FontId::proportional(11.0), Color32::WHITE);
                }
            }
        }
        for c in &self.nuke.craters {
            if let Some(sp) = project_3d(c.x as f32, c.y as f32) {
                if avail.contains(sp) {
                    painter.circle_filled(sp, 9.0, Color32::from_rgb(255, 214, 0));
                    painter.text(sp, Align2::CENTER_CENTER, "☢", FontId::proportional(14.0), Color32::BLACK);
                }
            }
        }

        // 6. Compact Floating 3D Control HUD
        let hud_pos = avail.min + Vec2::new(10.0, 10.0);
        let mut trigger_3d_export = false;
        let mut trigger_3d_flat_export = false;
        egui::Area::new(egui::Id::new("hud_3d_overlay"))
            .fixed_pos(hud_pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Color32::from_rgba_unmultiplied(20, 22, 28, 215))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 75, 95)))
                    .rounding(6.0)
                    .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(profile.label()).strong().color(Color32::from_rgb(0, 200, 255)));
                            ui.separator();
                            if ui.button("🎯 Сброс").clicked() {
                                self.render_3d.camera.reset_view(54.0, 0.0, 1.55);
                            }
                            if ui.button("⬆ Сверху").clicked() {
                                self.render_3d.camera.pitch_deg = 85.0;
                                self.render_3d.camera.yaw_deg = 0.0;
                            }
                            if ui.button("🎮 Paradox").clicked() {
                                self.render_3d.camera.pitch_deg = 52.0;
                                self.render_3d.camera.yaw_deg = 0.0;
                            }
                            if ui.button("🏔️ Горизонт").clicked() {
                                self.render_3d.camera.pitch_deg = 24.0;
                            }
                            ui.separator();
                            let res_lbl = match self.export_modal.export_3d_res {
                                0 => "Окно",
                                1 => "FHD",
                                3 => "4K",
                                _ => "2K",
                            };
                            if ui.button(res_lbl).on_hover_text("Разрешение 3D PNG (клик — сменить)").clicked() {
                                self.export_modal.export_3d_res = (self.export_modal.export_3d_res + 1) % 4;
                            }
                            if ui.button("📸 3D PNG").on_hover_text("Экспортировать текущий 3D-вид в PNG (как скриншот из игры)").clicked() {
                                trigger_3d_export = true;
                            }
                            if ui.button("🗺️ Карта 3D").on_hover_text("Экспортировать ВСЮ плоскую карту целиком в 3D-стиле (PNG)").clicked() {
                                trigger_3d_flat_export = true;
                            }
                            if profile == Game3dProfile::Vic2 {
                                if ui.toggle_value(&mut self.render_3d.vic2.settings_open, "⚙️ Настройки Vic2").clicked() {}
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().slider_width = 78.0;
                            ui.add(egui::Slider::new(&mut self.render_3d.relief_scale, 0.02..=0.35).text("Рельеф"));
                            ui.checkbox(&mut self.render_3d.animated_water, "🌊 Аним.");
                            ui.checkbox(&mut self.render_3d.show_rivers, "💧 Реки");
                            ui.add(egui::Slider::new(&mut self.render_3d.fog_strength, 0.0..=0.9).text("Туман"));
                        });
                        ui.label(
                            egui::RichText::new("ЛКМ: рисовать в 3D • ПКМ: наклон/поворот • СКМ / WASD: сдвиг • Колесо: зум")
                                .size(10.5)
                                .color(Color32::from_gray(175)),
                        );
                    });
            });
        if trigger_3d_export {
            self.start_3d_export_dialog(ctx);
        } else if trigger_3d_flat_export {
            self.start_3d_export_dialog_ex(ctx, true);
        }
    }

    fn zoom_step(&mut self, dir: i32) {
        if dir > 0 {
            if let Some(&next) = ZOOM_STEPS.iter().find(|&&z| z > self.zoom + 0.01) {
                self.zoom = next;
            } else {
                self.zoom = (self.zoom * 1.25).min(8.0);
            }
        } else if let Some(&prev) = ZOOM_STEPS.iter().rev().find(|&&z| z < self.zoom - 0.01) {
            self.zoom = prev;
        } else {
            self.zoom = (self.zoom / 1.25).max(0.05);
        }
    }

    fn draw_modals(&mut self, ctx: &egui::Context) {
        self.draw_vic2_settings_window(ctx);
        self.draw_game_style_modal(ctx);
        self.draw_war_council_modal(ctx);
        self.draw_nuke_modal(ctx);
        self.draw_templates_modal(ctx);
        self.draw_tribes_modal(ctx);
        self.draw_export_modal(ctx);
        self.draw_save_manager_modal(ctx);
        self.draw_flag_modal(ctx);
        self.draw_color_modal(ctx);
        self.draw_rename_modal(ctx);
    }

    fn draw_vic2_settings_window(&mut self, ctx: &egui::Context) {
        if !self.render_3d.vic2.settings_open {
            return;
        }
        let mut open = self.render_3d.vic2.settings_open;
        let mut need_cache_refresh = false;
        egui::Window::new("⚙️ Настройки Victoria 2 (Project-Alice 3D)")
            .open(&mut open)
            .resizable(false)
            .default_width(340.0)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Ландшафт и карта").strong().color(Color32::from_rgb(0, 200, 255)));
                ui.checkbox(&mut self.render_3d.vic2.use_terrain_sheet, "Тайловый атлас местности (texturesheet.tga + terrain.bmp)");
                if self.render_3d.vic2.use_terrain_sheet {
                    ui.add(egui::Slider::new(&mut self.render_3d.vic2.sheet_strength, 0.0..=1.0).text("Детальность атласа"));
                }
                ui.checkbox(&mut self.render_3d.vic2.use_colormap, "Игровая цветовая карта (colormap.dds)");
                if self.render_3d.vic2.use_colormap {
                    ui.add(egui::Slider::new(&mut self.render_3d.vic2.colormap_strength, 0.0..=1.0).text("Сила colormap"));
                }
                if ui.checkbox(&mut self.render_3d.vic2.use_paper, "Бумажная текстура (map_overlay_tile.dds)").changed() {
                    self.style_engine.vic2_paper = self.render_3d.vic2.use_paper;
                    self.render_opts.show_paper_texture = self.render_3d.vic2.use_paper;
                }
                if self.render_3d.vic2.use_paper {
                    ui.add(egui::Slider::new(&mut self.render_3d.vic2.paper_strength, 0.0..=1.0).text("Интенсивность бумаги"));
                }
                ui.checkbox(&mut self.render_3d.vic2.use_relief_lighting, "3D-освещение и объём рельефа");
                if self.render_3d.vic2.use_relief_lighting {
                    ui.add(egui::Slider::new(&mut self.render_3d.vic2.sun_contrast, 0.3..=1.6).text("Контраст солнца"));
                    ui.add(egui::Slider::new(&mut self.render_3d.relief_scale, 0.02..=0.35).text("Высота гор"));
                }
                ui.separator();

                ui.label(egui::RichText::new("Политика и границы (сглаженные 3D-линии)").strong().color(Color32::from_rgb(0, 200, 255)));
                ui.checkbox(&mut self.render_3d.vic2.use_political_tint, "Политическая окраска стран");
                if self.render_3d.vic2.use_political_tint {
                    ui.add(egui::Slider::new(&mut self.render_3d.vic2.political_opacity, 0.0..=1.0).text("Насыщенность стран"));
                }
                if ui.checkbox(&mut self.render_opts.show_borders, "Границы стран (внешние)").changed() {
                    need_cache_refresh = true;
                }
                if ui.checkbox(&mut self.render_opts.show_internal_borders, "Внутренние границы (вассалы/фронт)").changed() {
                    need_cache_refresh = true;
                }
                if ui.checkbox(&mut self.render_opts.show_region_borders, "Границы регионов (пунктирные)").changed() {
                    need_cache_refresh = true;
                }
                if ui.checkbox(&mut self.render_opts.show_province_borders, "Границы провинций").changed() {
                    need_cache_refresh = true;
                }
                if ui.checkbox(&mut self.render_3d.vic2.show_coast_borders, "Береговые границы (контур суши)").changed() {
                    need_cache_refresh = true;
                }
                if ui.checkbox(&mut self.render_3d.vic2.show_sea_borders, "Морские границы (пунктир провинций)").changed() {
                    need_cache_refresh = true;
                }
                ui.add(egui::Slider::new(&mut self.render_3d.vic2.border_thickness, 0.3..=2.5).text("Толщина границ"));
                ui.separator();

                ui.label(egui::RichText::new("Вода, прибой и реки").strong().color(Color32::from_rgb(0, 200, 255)));
                ui.checkbox(&mut self.style_engine.show_water, "Показывать воду");
                ui.checkbox(&mut self.render_3d.vic2.use_water_texture, "Текстура океана (colormap_water + water.dds)");
                ui.checkbox(&mut self.render_3d.animated_water, "Анимация волн (sea_normal.dds)");
                if self.render_3d.animated_water {
                    ui.add(egui::Slider::new(&mut self.render_3d.vic2.wave_speed, 0.2..=2.5).text("Скорость волн"));
                    ui.add(egui::Slider::new(&mut self.render_3d.vic2.wave_strength, 0.2..=2.0).text("Высота волн"));
                }
                ui.checkbox(&mut self.render_3d.vic2.use_shore_surf, "Прибой у берегов (shore.tga)");
                ui.checkbox(&mut self.render_3d.show_rivers, "Реки (rivers.bmp)");
                if self.render_3d.show_rivers {
                    ui.checkbox(&mut self.render_3d.vic2.use_animated_rivers, "Анимация течения рек");
                }
                ui.add(egui::Slider::new(&mut self.render_3d.fog_strength, 0.0..=0.9).text("Горизонтный туман"));
                ui.separator();
                if ui.button("🔄 Сбросить настройки Victoria 2").clicked() {
                    let was_open = self.render_3d.vic2.settings_open;
                    self.render_3d.vic2 = crate::renderer_3d::Vic2Settings::default();
                    self.render_3d.vic2.settings_open = was_open;
                }
            });
        self.render_3d.vic2.settings_open = open;
        if need_cache_refresh {
            if self.has_active_borders() {
                self.update_borders(false);
            }
            self.invalidate_render_cache();
        }
    }

    fn draw_game_style_modal(&mut self, ctx: &egui::Context) {
        if !self.game_style_modal.open { return; }
        let mut open = self.game_style_modal.open;
        let mut apply_rebake = false;
        let mut apply_fast = false;
        egui::Window::new("🎮 Стили игр (Victoria 2 & HOI4)").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Режим стиля:");
                for (m, lbl) in [("none", "Обычный"), ("vic2", "Victoria 2"), ("hoi4", "Hearts of Iron IV")] {
                    if ui.selectable_label(self.style_engine.style_mode == m, lbl).clicked() {
                        self.style_engine.style_mode = m.to_string();
                        apply_rebake = true;
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Steam / корень:");
                ui.text_edit_singleline(&mut self.game_style_modal.steam_root_input);
                if ui.button("🔍 Найти игры").clicked() {
                    let root = if self.game_style_modal.steam_root_input.trim().is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(self.game_style_modal.steam_root_input.trim()))
                    };
                    let found = scan_steam_for_games(root.as_deref(), 4);
                    if found.vic2.is_some() { self.style_engine.game_paths.vic2 = found.vic2; }
                    if found.hoi4.is_some() { self.style_engine.game_paths.hoi4 = found.hoi4; }
                    self.game_style_modal.status_msg = "Сканирование завершено.".to_string();
                    apply_rebake = true;
                }
            });

            for (key, title) in [("vic2", "Victoria 2"), ("hoi4", "Hearts of Iron IV")] {
                let gpath = self.style_engine.get_game_path(key).unwrap_or("не задана").to_string();
                let mpath = self.style_engine.get_mod_path(key).unwrap_or("нет мода").to_string();
                ui.horizontal(|ui| {
                    ui.label(format!("{}: {}", title, gpath));
                    if ui.button("📁 Игра...").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            let s = dir.to_string_lossy().to_string();
                            if key == "vic2" { self.style_engine.game_paths.vic2 = Some(s); } else { self.style_engine.game_paths.hoi4 = Some(s); }
                            apply_rebake = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(format!("   Мод: {}", mpath));
                    if ui.button("📁 Мод...").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            let s = dir.to_string_lossy().to_string();
                            if key == "vic2" { self.style_engine.mod_paths.vic2 = Some(s); } else { self.style_engine.mod_paths.hoi4 = Some(s); }
                            apply_rebake = true;
                        }
                    }
                    if ui.button("✕").clicked() {
                        if key == "vic2" { self.style_engine.mod_paths.vic2 = None; } else { self.style_engine.mod_paths.hoi4 = None; }
                        apply_rebake = true;
                    }
                });
            }

            ui.separator();
            if ui.checkbox(&mut self.style_engine.use_mod_overlay, "Накладывать текстуры мода поверх игры").changed() { apply_rebake = true; }
            if ui.add(egui::Slider::new(&mut self.style_engine.terrain_opacity, 0.0..=0.85).text("Прозрачность ландшафта")).changed() { apply_fast = true; }
            if ui.checkbox(&mut self.style_engine.hoi4_border_glow, "HOI4 цветная внутренняя кайма границ").changed() { apply_fast = true; }
            if ui.checkbox(&mut self.style_engine.hoi4_glow_sync_border, "Синхронизировать кайму HOI4 с цветом границ").changed() { apply_fast = true; }
            if ui.checkbox(&mut self.style_engine.border_fx_no_coast, "Не трогать побережья (кайма и тени)").changed() { apply_fast = true; }
            if ui.checkbox(&mut self.style_engine.vic2_paper, "Текстура бумаги (Vic2 / мод)").changed() {
                self.render_3d.vic2.use_paper = self.style_engine.vic2_paper;
                self.render_opts.show_paper_texture = self.style_engine.vic2_paper;
                apply_fast = true;
            }
            if ui.checkbox(&mut self.style_engine.show_water, "Текстура воды игры").changed() { apply_fast = true; }
            if ui.checkbox(&mut self.style_engine.water_tint, "Тонировать воду в выбранный цвет моря").changed() { apply_fast = true; }
            if ui.checkbox(&mut self.style_engine.flip_y, "Перевернуть текстуры по вертикали (flip_y)").changed() { apply_rebake = true; }

            if self.style_engine.style_mode != "none" {
                let info = self.style_engine.inspect_style_assets(&self.style_engine.style_mode);
                ui.separator();
                ui.label(format!(
                    "Ассеты: Вода={}, Ландшафт={}, Рельеф={}, Реки={}, Бумага={}",
                    info.water.as_ref().map(|x| x.1).unwrap_or("—"),
                    info.land.as_ref().map(|x| x.1).unwrap_or("—"),
                    info.relief.as_ref().map(|x| x.1).unwrap_or("—"),
                    info.rivers.as_ref().map(|x| x.1).unwrap_or("—"),
                    info.paper.as_ref().map(|x| x.1).unwrap_or("—"),
                ));
            }
            if !self.game_style_modal.status_msg.is_empty() {
                ui.label(&self.game_style_modal.status_msg);
            }
            ui.horizontal(|ui| {
                if ui.button("💾 Сохранить конфиг и применить").clicked() {
                    self.style_engine.save_config();
                    apply_rebake = true;
                }
            });
        });
        self.game_style_modal.open = open;
        if apply_rebake {
            self.style_engine.invalidate_bake();
            self.render_3d.loaded_assets_key = None;
            if self.has_active_borders() { self.update_borders(false); }
            self.invalidate_render_cache();
        } else if apply_fast {
            if self.has_active_borders() { self.update_borders(false); }
            self.invalidate_render_cache();
        }
    }

    fn draw_war_council_modal(&mut self, ctx: &egui::Context) {
        if !self.war_council.open { return; }
        let mut open = self.war_council.open;
        let mut start_clicked = false;
        let mut reset_clicked = false;
        let mut post_borders_clicked = false;

        egui::Window::new("⚔️ Совет Войны").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Цель:");
                let cur_lbl = if self.war_council.target_cid == "AUTO" {
                    "AUTO (по первой точке)".to_string()
                } else {
                    self.map_data.countries.get(&self.war_council.target_cid).map(|c| c.name.clone()).unwrap_or_else(|| self.war_council.target_cid.clone())
                };
                egui::ComboBox::from_id_salt("wc_target").selected_text(cur_lbl).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.war_council.target_cid, "AUTO".to_string(), "AUTO (по первой точке)");
                    for cid in &self.sorted_countries {
                        if let Some(c) = self.map_data.countries.get(cid) {
                            ui.selectable_value(&mut self.war_council.target_cid, cid.clone(), &c.name);
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Режим:");
                ui.radio_value(&mut self.war_council.style, "stripes".to_string(), "Полосы Vic2");
                ui.radio_value(&mut self.war_council.style, "annex".to_string(), "Сплошной захват");
            });
            ui.checkbox(&mut self.war_council.restrict_to_target, "Не выходить за границы цели");
            let mut pps = self.war_council.provinces_per_step as i32;
            if ui.add(egui::Slider::new(&mut pps, 1..=15).text("Пров. за шаг")).changed() {
                self.war_council.provinces_per_step = pps as usize;
            }
            let mut max_p = self.war_council.max_provinces as i32;
            if ui.add(egui::Slider::new(&mut max_p, 0..=100).text("Макс. пров. (0=все)")).changed() {
                self.war_council.max_provinces = max_p as usize;
            }
            ui.add(egui::Slider::new(&mut self.war_council.corridor_width, 15.0..=250.0).text("Ширина фронта (px)"));
            let mut sp = self.war_council.speed_ms as i32;
            if ui.add(egui::Slider::new(&mut sp, 20..=150).text("Задержка (мс)")).changed() {
                self.war_council.speed_ms = sp as u64;
            }

            ui.separator();
            ui.horizontal(|ui| {
                let place_lbl = if self.war_council.placing_points { "📍 Стоп точки" } else { "📍 Ставить точки на карте" };
                if ui.toggle_value(&mut self.war_council.placing_points, place_lbl).changed() {
                    if self.war_council.placing_points {
                        self.nuke.targeting_active = false;
                    }
                }
                if ui.button("🧹 Очистить точки").clicked() {
                    self.war_council.waypoints.clear();
                }
            });
            ui.label(format!("Точек: {}", self.war_council.waypoints.len()));

            let total = self.war_council.anim_frames.len().max(1);
            let pct = if self.war_council.anim_frames.is_empty() { 0.0 } else { self.war_council.anim_cur_frame as f32 / total as f32 };
            ui.add(egui::ProgressBar::new(pct).text(format!("War Score: {}%", (pct * 100.0).round() as i32)));
            ui.label(&self.war_council.status_text);

            ui.horizontal(|ui| {
                if ui.button("▶️ СТАРТ").clicked() {
                    start_clicked = true;
                }
                let p_lbl = if self.war_council.anim_paused { "▶️ Возобн." } else { "⏸️ Пауза" };
                if ui.button(p_lbl).clicked() && self.war_council.anim_active {
                    self.war_council.anim_paused = !self.war_council.anim_paused;
                }
                if ui.button("🔄 Сброс").clicked() {
                    reset_clicked = true;
                }
            });
            if ui.button("🏁 Добавить границы после войны").clicked() {
                post_borders_clicked = true;
            }
        });
        self.war_council.open = open;

        if start_clicked {
            if self.war_council.waypoints.is_empty() {
                self.war_council.status_text = "⚠️ Сначала поставьте точки на карте!".to_string();
            } else if let Some(active_cid) = self.active_country_id.clone() {
                self.war_council.initial_ownership = Some(self.map_data.ownership.clone());
                self.war_council.initial_border_entity = Some(self.map_data.border_entity.clone());
                self.war_council.initial_original_ownership = Some(self.map_data.original_ownership.clone());
                self.war_council.initial_occupations = Some(self.map_data.occupations.clone());
                self.record_history("⚔️ Совет Войны");
                let (frames, resolved_t) = build_war_animation_frames(
                    &self.map_data,
                    &self.sea_pids,
                    &active_cid,
                    &self.war_council.waypoints,
                    self.war_council.corridor_width,
                    &self.war_council.target_cid,
                    self.war_council.restrict_to_target,
                    self.war_council.provinces_per_step,
                    self.war_council.max_provinces,
                );
                if frames.is_empty() {
                    self.war_council.status_text = "⚠️ В коридоре не найдено провинций цели!".to_string();
                } else {
                    self.war_council.target_cid = resolved_t;
                    self.war_council.anim_frames = frames;
                    self.war_council.anim_cur_frame = 0;
                    self.war_council.touched_pids.clear();
                    self.war_council.anim_active = true;
                    self.war_council.anim_paused = false;
                    self.war_council.placing_points = false;
                    self.war_council.last_step_time = Instant::now();
                }
            }
        }
        if reset_clicked {
            self.war_council.anim_active = false;
            self.war_council.battle_icon_pos = None;
            if let Some(own) = self.war_council.initial_ownership.take() {
                self.map_data.ownership = own;
            }
            if let Some(be) = self.war_council.initial_border_entity.take() {
                self.map_data.border_entity = be;
            }
            if let Some(oo) = self.war_council.initial_original_ownership.take() {
                self.map_data.original_ownership = oo;
            }
            if let Some(occ) = self.war_council.initial_occupations.take() {
                self.map_data.occupations = occ;
            }
            self.map_data.sync_owner_idx_from_ownership();
            for (cid, _) in &self.map_data.countries.clone() {
                let _ = cid;
            }
            let pids: Vec<String> = self.map_data.ownership.keys().cloned().collect();
            for p in pids {
                if !self.sea_pids.contains(&p) {
                    if let (Some(cid), Some(&ni)) = (self.map_data.ownership.get(&p), self.map_data.pid_to_num.get(&p)) {
                        if let Some(c) = self.map_data.countries.get(cid) {
                            let rgb = hex_to_rgb(&c.color_hex);
                            self.map_data.prov_pixel_indices.for_each_pixel(ni, |px| {
                                let o = px * 3;
                                self.map_data.arr_political_base[o..o + 3].copy_from_slice(&rgb);
                            });
                        }
                    }
                }
            }
            if self.render_opts.show_flags {
                render_all_country_flags(&mut self.map_data, &self.sea_pids, &mut self.flag_cache, true, false);
            }
            crate::render::refresh_all_occupation_stripes(&mut self.map_data);
            self.update_borders(false);
            self.invalidate_render_cache();
            self.recompute_country_stats();
            self.war_council.status_text = "🔄 Наступление сброшено к исходному состоянию.".to_string();
        }
        if post_borders_clicked {
            if let Some(active_cid) = self.active_country_id.clone() {
                let touched: Vec<String> = self.war_council.touched_pids.iter().cloned().collect();
                if !touched.is_empty() {
                    self.record_history("🏁 Границы после войны");
                    self.recolor_provinces_inplace(&touched, &active_cid, false, false, false);
                    self.render_opts.show_borders = true;
                    self.update_borders(false);
                    self.invalidate_render_cache();
                    self.recompute_country_stats();
                }
            }
        }
    }

    fn draw_nuke_modal(&mut self, ctx: &egui::Context) {
        if !self.nuke.open { return; }
        let mut open = self.nuke.open;
        let mut launch_salvo = false;
        let mut pick_waste_col = false;
        egui::Window::new("☢️ Ядерный удар").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.checkbox(&mut self.nuke.use_waypoints, "Баллистический залп по точкам (база -> цели)");
            let t_lbl = if self.nuke.targeting_active { "🎯 Прицеливание АКТИВНО (Esc — выход)" } else { "🎯 Включить прицеливание на карте" };
            if ui.toggle_value(&mut self.nuke.targeting_active, t_lbl).changed() && self.nuke.targeting_active {
                self.war_council.placing_points = false;
            }
            if self.nuke.use_waypoints {
                ui.label(format!("Точек залпа: {} (1-я = база, остальные = цели)", self.nuke.waypoints.len()));
                ui.horizontal(|ui| {
                    if ui.button("🚀 ПУСК РАКЕТ").clicked() && self.nuke.waypoints.len() >= 2 {
                        launch_salvo = true;
                    }
                    if ui.button("🧹 Очистить точки").clicked() {
                        self.nuke.waypoints.clear();
                    }
                });
            }
            ui.separator();
            ui.add(egui::Slider::new(&mut self.nuke.blast_radius, 20..=300).text("Радиус взрыва (px)"));
            ui.add(egui::Slider::new(&mut self.nuke.radiation_radius, 30..=450).text("Радиус радиации (px)"));
            ui.checkbox(&mut self.nuke.anim_radiation, "Показывать зоны радиации");
            ui.separator();
            ui.checkbox(&mut self.nuke.create_wasteland, "Превращать поражённую зону в пустошь");
            ui.add(egui::Slider::new(&mut self.nuke.wasteland_radius, 20..=500).text("Радиус пустоши (px)"));
            ui.checkbox(&mut self.nuke.wasteland_whole_region, "Захватить регион(ы) целиком");
            ui.add(egui::Slider::new(&mut self.nuke.wasteland_max_provinces, 0..=200).text("Лимит пров. (0=без лимита)"));
            ui.horizontal(|ui| {
                ui.label("Название пустоши:");
                ui.text_edit_singleline(&mut self.nuke.wasteland_name);
            });
            ui.horizontal(|ui| {
                ui.label("Цвет пустоши:");
                let rgb = hex_to_rgb(&self.nuke.wasteland_color);
                if ui.add(egui::Button::new(&self.nuke.wasteland_color).fill(Color32::from_rgb(rgb[0], rgb[1], rgb[2]))).clicked() {
                    pick_waste_col = true;
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(format!("Активных кратеров: {}", self.nuke.craters.len()));
                if ui.button("🧹 Очистить все метки").clicked() {
                    self.nuke.craters.clear();
                }
            });
        });
        self.nuke.open = open;
        if launch_salvo && self.nuke.waypoints.len() >= 2 {
            let base = (self.nuke.waypoints[0].0 as f32, self.nuke.waypoints[0].1 as f32);
            let targets = self.nuke.waypoints[1..].to_vec();
            self.launch_nuclear_salvo(targets, Some(base));
        }
        if pick_waste_col {
            let wh = self.nuke.wasteland_color.clone();
            self.open_color_picker(ColorTarget::NukeWasteland, None, &wh, "Цвет ядерной пустоши");
        }
    }

    fn draw_templates_modal(&mut self, ctx: &egui::Context) {
        if !self.templates.open { return; }
        let mut open = self.templates.open;
        let mut load_tpl = false;
        egui::Window::new("🗺️ Шаблоны государств").open(&mut open).resizable(false).show(ctx, |ui| {
            if ui.button("📂 Загрузить карту-шаблон (PNG/BMP)...").clicked() {
                load_tpl = true;
            }
            if let Some(ref name) = self.templates.loaded_name {
                ui.label(format!("Загружен: {} (стран: {})", name, self.templates.groups.len()));
            } else {
                ui.label("Шаблон не загружен.");
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Режим:");
                ui.radio_value(&mut self.templates.mode, "full".to_string(), "Вся страна");
                ui.radio_value(&mut self.templates.mode, "partial".to_string(), "Внутри страны клика");
            });
            ui.checkbox(&mut self.templates.release_all, "🔓 Освободить всё одним кликом");
            let lbl = if self.templates.place_active { "📍 Размещение АКТИВНО (клик на карту)" } else { "📍 Размещать кликом по карте" };
            ui.toggle_value(&mut self.templates.place_active, lbl);
        });
        self.templates.open = open;
        if load_tpl {
            if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["png", "bmp", "jpg", "tga"]).pick_file() {
                match self.templates.load_template(&p, &self.map_data, &self.sea_pids) {
                    Ok(cnt) => self.status_text = format!("🗺️ Шаблон загружен ({} групп).", cnt),
                    Err(e) => self.status_text = format!("❌ Ошибка шаблона: {}", e),
                }
            }
        }
    }

    fn draw_tribes_modal(&mut self, ctx: &egui::Context) {
        if !self.tribes.open { return; }
        let mut open = self.tribes.open;
        let mut pick_waste = false;
        let mut bw_changed = false;
        let mut change_tribe_col: Option<String> = None;
        let mut restore_tribe: Option<String> = None;

        egui::Window::new("🏕️ Племенные территории (Victoria 3)").open(&mut open).resizable(true).default_size([360.0, 400.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Цвет пустоши племён:");
                let rgb = hex_to_rgb(&self.tribes.wasteland_hex);
                if ui.add(egui::Button::new(&self.tribes.wasteland_hex).fill(Color32::from_rgb(rgb[0], rgb[1], rgb[2]))).clicked() {
                    pick_waste = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Толщина рамки:");
                for bw in [1, 2, 3] {
                    if ui.selectable_label(self.tribes.border_width == bw, format!("{}px", bw)).clicked() {
                        self.tribes.border_width = bw;
                        self.render_opts.vic3_border_width = bw;
                        bw_changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                let a_on = self.tribes.assign_mode == Some(true);
                if ui.selectable_label(a_on, "🏕️ Назначить племя (клик)").clicked() {
                    self.tribes.assign_mode = if a_on { None } else { Some(true) };
                }
                let u_on = self.tribes.assign_mode == Some(false);
                if ui.selectable_label(u_on, "🏛️ Снять племя (клик)").clicked() {
                    self.tribes.assign_mode = if u_on { None } else { Some(false) };
                }
            });
            ui.separator();
            ui.label(egui::RichText::new("Список племён:").strong());
            egui::ScrollArea::vertical().show(ui, |ui| {
                let tribes_list: Vec<(String, String, String)> = self
                    .map_data
                    .countries
                    .iter()
                    .filter(|(_, c)| c.is_tribe)
                    .map(|(cid, c)| (cid.clone(), c.name.clone(), c.tribe_border_hex.clone().unwrap_or_else(|| "#FF0000".to_string())))
                    .collect();
                for (cid, name, bhex) in tribes_list {
                    let rgb = hex_to_rgb(&bhex);
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                        ui.label(&name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("🏛️").on_hover_text("Восстановить государство").clicked() {
                                restore_tribe = Some(cid.clone());
                            }
                            if ui.button("🎨").on_hover_text("Сменить цвет рамки").clicked() {
                                change_tribe_col = Some(cid.clone());
                            }
                        });
                    });
                }
            });
        });
        self.tribes.open = open;
        if pick_waste {
            let wh = self.tribes.wasteland_hex.clone();
            self.open_color_picker(ColorTarget::Vic3Wasteland, None, &wh, "Цвет пустоши племён");
        }
        if bw_changed {
            self.update_borders(false);
            self.invalidate_render_cache();
        }
        if let Some(cid) = restore_tribe {
            self.restore_tribe_country(&cid);
        }
        if let Some(cid) = change_tribe_col {
            let hex = self.map_data.countries.get(&cid).and_then(|c| c.tribe_border_hex.clone()).unwrap_or_else(|| "#FF0000".to_string());
            self.open_color_picker(ColorTarget::TribeBorder, Some(cid), &hex, "Цвет рамки племени");
        }
    }

    fn draw_export_modal(&mut self, ctx: &egui::Context) {
        if !self.export_modal.open { return; }
        let mut open = self.export_modal.open;
        let mut do_exp = false;
        let mut do_exp_3d = false;
        let mut do_exp_3d_flat = false;
        egui::Window::new("🖼️ Экспорт карты").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.label(egui::RichText::new("2D Экспорт (плоская карта)").strong());
            ui.checkbox(&mut self.export_modal.options.only_overlays, "Только оверлеи (прозрачный фон RGBA)");
            if !self.export_modal.options.only_overlays {
                ui.checkbox(&mut self.export_modal.options.flags, "🚩 Флаги государств");
                ui.checkbox(&mut self.export_modal.options.borders, "🏁 Внешние границы");
                ui.checkbox(&mut self.export_modal.options.water, "🌊 Текстура воды");
                ui.checkbox(&mut self.export_modal.options.paper, "📜 Текстура бумаги");
                ui.checkbox(&mut self.export_modal.options.shadows, "🌑 Тени границ и берегов");
            }
            ui.separator();
            ui.checkbox(&mut self.export_modal.options.radiation, "☣️ Зоны радиации");
            ui.checkbox(&mut self.export_modal.options.blast_radius, "💥 Радиусы взрыва и кратеры");
            ui.checkbox(&mut self.export_modal.options.icons, "☢️ Значки эпицентров");
            ui.checkbox(&mut self.export_modal.options.trajectories, "🚀 Траектории ракет");
            ui.checkbox(&mut self.export_modal.options.labels, "🏷️ Названия стран");
            ui.checkbox(&mut self.export_modal.options.war_arrows, "⚔️ Стрелы войны");
            ui.add(egui::Slider::new(&mut self.export_modal.options.icon_size, 8..=40).text("Размер значков"));
            ui.separator();
            if ui.button("💾 Экспортировать 2D в PNG / JPEG / WEBP...").clicked() {
                do_exp = true;
            }
            ui.separator();
            ui.label(egui::RichText::new("3D Экспорт (скриншот текущей 3D-карты)").strong().color(Color32::from_rgb(0, 200, 255)));
            ui.horizontal(|ui| {
                ui.label("Разрешение:");
                for (id, lbl) in [(0u8, "Окно"), (1, "1920×1080"), (2, "2560×1440"), (3, "4K 3840×2160")] {
                    ui.selectable_value(&mut self.export_modal.export_3d_res, id, lbl);
                }
            });
            if ui.button("📸 Экспортировать 3D-скриншот в PNG / JPEG / WEBP...").clicked() {
                do_exp_3d = true;
            }
            if ui.button("🗺️ Экспортировать всю карту в 3D-стиле (PNG / JPEG / WEBP)...").on_hover_text("Полная плоская карта от края до края (ортографически) со всем 3D-рельефом, водой, реками и границами").clicked() {
                do_exp_3d_flat = true;
            }
        });
        self.export_modal.open = open;
        if do_exp_3d {
            self.export_modal.open = false;
            self.start_3d_export_dialog(ctx);
        }
        if do_exp_3d_flat {
            self.export_modal.open = false;
            self.start_3d_export_dialog_ex(ctx, true);
        }
        if do_exp {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .add_filter("JPEG", &["jpg", "jpeg"])
                .add_filter("WEBP", &["webp"])
                .set_file_name("map_export.png")
                .save_file()
            {
                if let Some(rgba) = render_export_image(
                    &mut self.map_data,
                    &self.sea_pids,
                    self.sea_mask.as_deref(),
                    &self.render_opts,
                    &mut self.style_engine,
                    &mut self.builtin_tex,
                    &mut self.border_caches,
                    &mut self.flag_cache,
                    &self.nuke.craters,
                    &self.nuke.waypoints,
                    self.nuke.blast_radius,
                    self.nuke.radiation_radius,
                    &self.war_council.waypoints,
                    &self.export_modal.options,
                ) {
                    let ext = path.extension().and_then(|s| s.to_str()).map(|s| s.to_lowercase()).unwrap_or_default();
                    let res = if ext == "jpg" || ext == "jpeg" {
                        image::DynamicImage::ImageRgba8(rgba).into_rgb8().save(&path)
                    } else {
                        rgba.save(&path)
                    };
                    match res {
                        Ok(()) => {
                            self.status_text = format!("🖼️ Карта экспортирована: {:?}", path.file_name().unwrap_or_default());
                            self.export_modal.open = false;
                        }
                        Err(e) => self.status_text = format!("❌ Ошибка экспорта: {}", e),
                    }
                }
            }
        }
    }

    fn draw_save_manager_modal(&mut self, ctx: &egui::Context) {
        if !self.save_modal.open { return; }
        let mut open = self.save_modal.open;
        let mut do_save_name: Option<String> = None;
        let mut do_load_path: Option<PathBuf> = None;
        let mut do_delete_path: Option<PathBuf> = None;

        egui::Window::new("💾 Менеджер сохранений").open(&mut open).default_size([540.0, 420.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Имя сохранения:");
                ui.text_edit_singleline(&mut self.save_modal.name_input);
                if ui.button("💾 Сохранить как").clicked() {
                    let nm = self.save_modal.name_input.trim().to_string();
                    if !nm.is_empty() {
                        do_save_name = Some(nm);
                    }
                }
            });
            ui.separator();
            ui.columns(2, |cols| {
                egui::ScrollArea::vertical().id_salt("sm_list").show(&mut cols[0], |ui| {
                    for entry in &self.save_modal.saves_cache {
                        let sel = self.save_modal.selected_name.as_deref() == Some(entry.name.as_str());
                        if ui.selectable_label(sel, format!("📁 {} ({})", entry.name, entry.timestamp)).clicked() {
                            self.save_modal.selected_name = Some(entry.name.clone());
                            self.save_modal.name_input = entry.name.clone();
                        }
                    }
                });
                let sel_entry = self.save_modal.selected_name.as_ref().and_then(|nm| {
                    self.save_modal.saves_cache.iter().find(|e| &e.name == nm)
                });
                if let Some(e) = sel_entry {
                    if self.save_modal.preview_for.as_deref() != Some(e.name.as_str()) {
                        self.save_modal.preview_tex = e.preview_path.as_ref().and_then(|pp| {
                            image::open(pp).ok().map(|img| {
                                let rgba = img.into_rgba8();
                                let sz = [rgba.width() as usize, rgba.height() as usize];
                                let pixels: Vec<Color32> = rgba.pixels().map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3])).collect();
                                ctx.load_texture(format!("save_prev_{}", e.name), ColorImage { size: sz, pixels }, TextureOptions::LINEAR)
                            })
                        });
                        self.save_modal.preview_for = Some(e.name.clone());
                    }
                    if let Some(ref tex) = self.save_modal.preview_tex {
                        cols[1].image((tex.id(), Vec2::new(240.0, 135.0)));
                    }
                    cols[1].label(format!("Проект: {}", e.name));
                    cols[1].label(format!("Дата: {}", e.timestamp));
                    cols[1].horizontal(|ui| {
                        if ui.button("📂 Загрузить").clicked() {
                            do_load_path = Some(e.path.clone());
                        }
                        if ui.button("💾 Перезаписать").clicked() {
                            do_save_name = Some(e.name.clone());
                        }
                        if ui.button("🗑️ Удалить").clicked() {
                            do_delete_path = Some(e.path.clone());
                        }
                    });
                } else {
                    cols[1].label("Выберите сохранение слева.");
                }
            });
        });
        self.save_modal.open = open;

        if let Some(nm) = do_save_name {
            self.do_save_project(&nm);
            let saves_root = self.app_dir.join("saves");
            self.save_modal.saves_cache = crate::project_io::list_saves(&saves_root);
            self.save_modal.selected_name = Some(nm);
            self.save_modal.preview_for = None;
        }
        if let Some(p) = do_load_path {
            self.do_load_project(&p);
            self.save_modal.open = false;
        }
        if let Some(p) = do_delete_path {
            let _ = std::fs::remove_dir_all(&p);
            let saves_root = self.app_dir.join("saves");
            self.save_modal.saves_cache = crate::project_io::list_saves(&saves_root);
            self.save_modal.selected_name = None;
            self.save_modal.preview_for = None;
        }
    }

    fn draw_flag_modal(&mut self, ctx: &egui::Context) {
        if !self.flag_modal.open { return; }
        let mut open = self.flag_modal.open;
        let mut picked_path: Option<PathBuf> = None;
        let mut remove_flag = false;
        let cid = self.flag_modal.cid.clone();

        egui::Window::new(format!("🚩 Выбор флага ({})", cid)).open(&mut open).default_size([480.0, 380.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("📂 Выбрать файл...").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp", "tga"]).pick_file() {
                        picked_path = Some(p);
                    }
                }
                if ui.button("❌ Удалить флаг").clicked() {
                    remove_flag = true;
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (name, path) in &self.flag_modal.presets {
                        if !self.flag_modal.preset_thumbs.contains_key(path) {
                            if let Ok(img) = image::open(path) {
                                let thumb = image::imageops::resize(&img.into_rgb8(), 60, 40, image::imageops::FilterType::Triangle);
                                let pixels: Vec<Color32> = thumb.pixels().map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect();
                                let tex = ctx.load_texture(format!("flag_preset_{}", name), ColorImage { size: [60, 40], pixels }, TextureOptions::LINEAR);
                                self.flag_modal.preset_thumbs.insert(path.clone(), tex);
                            }
                        }
                        if let Some(tex) = self.flag_modal.preset_thumbs.get(path) {
                            if ui.add(egui::ImageButton::new((tex.id(), Vec2::new(60.0, 40.0)))).on_hover_text(name).clicked() {
                                picked_path = Some(path.clone());
                            }
                        }
                    }
                });
            });
        });
        self.flag_modal.open = open;
        if let Some(p) = picked_path {
            self.assign_flag_to_country(&cid, &p);
            self.flag_modal.open = false;
        }
        if remove_flag {
            self.remove_flag_from_country(&cid);
            self.flag_modal.open = false;
        }
    }

    fn draw_color_modal(&mut self, ctx: &egui::Context) {
        if !self.color_modal.open { return; }
        let mut open = self.color_modal.open;
        let mut apply_hex: Option<String> = None;

        if self.color_modal.spectrum_tex.is_none() {
            let sw = 220usize;
            let sh = 140usize;
            let mut pixels = Vec::with_capacity(sw * sh);
            for y in 0..sh {
                let s = 1.0 - (y as f32 / (sh - 1) as f32);
                for x in 0..sw {
                    let h = x as f32 / (sw - 1) as f32;
                    let rgb = hsv_to_rgb(h, s, 1.0);
                    pixels.push(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                }
            }
            self.color_modal.spectrum_tex = Some(ctx.load_texture("hsv_spec", ColorImage { size: [sw, sh], pixels }, TextureOptions::LINEAR));
        }

        egui::Window::new(self.color_modal.title.clone()).open(&mut open).resizable(false).show(ctx, |ui| {
            if let Some(ref tex) = self.color_modal.spectrum_tex {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(220.0, 140.0), Sense::click_and_drag());
                ui.painter().image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                if (resp.clicked() || resp.dragged()) && resp.interact_pointer_pos().is_some() {
                    let p = resp.interact_pointer_pos().unwrap();
                    self.color_modal.h = ((p.x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
                    self.color_modal.s = (1.0 - (p.y - rect.min.y) / rect.height()).clamp(0.0, 1.0);
                    self.color_modal.hex_input = rgb_to_hex(hsv_to_rgb(self.color_modal.h, self.color_modal.s, self.color_modal.v));
                }
                let cx = rect.min.x + self.color_modal.h * rect.width();
                let cy = rect.min.y + (1.0 - self.color_modal.s) * rect.height();
                ui.painter().circle_stroke(Pos2::new(cx, cy), 5.0, Stroke::new(1.5_f32, Color32::WHITE));
            }
            if ui.add(egui::Slider::new(&mut self.color_modal.v, 0.0..=1.0).text("Яркость")).changed() {
                self.color_modal.hex_input = rgb_to_hex(hsv_to_rgb(self.color_modal.h, self.color_modal.s, self.color_modal.v));
            }
            ui.horizontal(|ui| {
                ui.label("HEX:");
                if ui.text_edit_singleline(&mut self.color_modal.hex_input).changed() && self.color_modal.hex_input.len() >= 7 {
                    let (h, s, v) = crate::color::rgb_to_hsv(hex_to_rgb(&self.color_modal.hex_input));
                    self.color_modal.h = h;
                    self.color_modal.s = s;
                    self.color_modal.v = v;
                }
                let cur_rgb = hsv_to_rgb(self.color_modal.h, self.color_modal.s, self.color_modal.v);
                let (r, _) = ui.allocate_exact_size(Vec2::new(24.0, 20.0), Sense::hover());
                ui.painter().rect_filled(r, 2.0, Color32::from_rgb(cur_rgb[0], cur_rgb[1], cur_rgb[2]));
            });

            // Quick MAP_PALETTE grid
            egui::Grid::new("map_palette_grid").num_columns(12).spacing([2.0, 2.0]).show(ui, |ui| {
                for (i, &hc) in MAP_PALETTE.iter().enumerate() {
                    let rgb = hex_to_rgb(hc);
                    if ui.add(egui::Button::new("").min_size(Vec2::new(16.0, 14.0)).fill(Color32::from_rgb(rgb[0], rgb[1], rgb[2]))).clicked() {
                        self.color_modal.hex_input = hc.to_string();
                        let (h, s, v) = crate::color::rgb_to_hsv(rgb);
                        self.color_modal.h = h;
                        self.color_modal.s = s;
                        self.color_modal.v = v;
                    }
                    if i % 12 == 11 { ui.end_row(); }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("✅ Применить").clicked() {
                    apply_hex = Some(rgb_to_hex(hsv_to_rgb(self.color_modal.h, self.color_modal.s, self.color_modal.v)));
                }
                if ui.button("Отмена").clicked() {
                    self.color_modal.open = false;
                }
            });
        });
        self.color_modal.open = open;
        if let Some(hex) = apply_hex {
            let tgt = self.color_modal.target;
            let tcid = self.color_modal.target_cid.clone();
            match tgt {
                ColorTarget::NewCountry => self.new_country_color = hex,
                ColorTarget::ActiveCountry | ColorTarget::CountryById => {
                    if let Some(cid) = tcid {
                        self.record_history("Смена цвета");
                        self.set_country_color(&cid, &hex);
                    }
                }
                ColorTarget::BorderColor => {
                    self.render_opts.border_color_rgb = hex_to_rgb(&hex);
                    self.invalidate_render_cache();
                }
                ColorTarget::NukeWasteland => {
                    self.nuke.wasteland_color = hex;
                }
                ColorTarget::Vic3Wasteland => {
                    self.tribes.wasteland_hex = hex.clone();
                    let rgb = hex_to_rgb(&hex);
                    let tribes: Vec<String> = self.map_data.countries.iter().filter(|(_, c)| c.is_tribe).map(|(k, _)| k.clone()).collect();
                    for tid in tribes {
                        self.set_country_color(&tid, &hex);
                    }
                    let _ = rgb;
                }
                ColorTarget::TribeBorder => {
                    if let Some(cid) = tcid {
                        if let Some(c) = self.map_data.countries.get_mut(&cid) {
                            c.tribe_border_hex = Some(hex);
                        }
                        self.update_borders(false);
                        self.invalidate_render_cache();
                    }
                }
            }
            self.color_modal.open = false;
        }
    }

    fn draw_rename_modal(&mut self, ctx: &egui::Context) {
        if !self.rename_modal.open { return; }
        let mut open = self.rename_modal.open;
        let mut save_clicked = false;
        egui::Window::new("✏️ Переименовать государство").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.text_edit_singleline(&mut self.rename_modal.input);
            ui.horizontal(|ui| {
                if ui.button("💾 Сохранить").clicked() {
                    save_clicked = true;
                }
                if ui.button("Отмена").clicked() {
                    self.rename_modal.open = false;
                }
            });
        });
        self.rename_modal.open = open;
        if save_clicked {
            let new_name = self.rename_modal.input.trim().to_string();
            if !new_name.is_empty() {
                if let Some(c) = self.map_data.countries.get_mut(&self.rename_modal.cid) {
                    c.name = new_name;
                }
                self.rename_modal.open = false;
            }
        }
    }

    fn prompt_load_maps(&mut self) {
        let p = rfd::FileDialog::new().set_title("Выберите provinces.png").add_filter("Images", &["png", "bmp"]).pick_file();
        let Some(fp) = p else { return; };
        let r = rfd::FileDialog::new().set_title("Выберите regions.png").add_filter("Images", &["png", "bmp"]).pick_file();
        let Some(fr) = r else { return; };
        let c = rfd::FileDialog::new().set_title("Выберите countries.png").add_filter("Images", &["png", "bmp"]).pick_file();
        let Some(fc) = c else { return; };
        if let Err(e) = self.load_maps_from_files(&fp, &fr, &fc) {
            self.status_text = format!("❌ {}", e);
        }
    }

    fn prompt_add_layer(&mut self, tab: LayerTab) {
        let title = if tab == LayerTab::Provinces { "Добавить слой провинций" } else { "Добавить слой регионов" };
        if let Some(p) = rfd::FileDialog::new().set_title(title).add_filter("Images", &["png", "bmp"]).pick_file() {
            if let Err(e) = self.add_layer_from_file(&p, tab) {
                self.status_text = format!("❌ {}", e);
            }
        }
    }

    fn prompt_custom_textures(&mut self) {
        if let Some(p) = rfd::FileDialog::new().set_title("Выберите текстуру бумаги (или Отмена)").add_filter("Images", &["png", "dds", "bmp", "tga"]).pick_file() {
            if let Ok(img) = load_dynamic_image_any(&p) {
                self.builtin_tex.custom_paper_raw = Some(img.to_luma8());
                self.builtin_tex.dims = (0, 0);
                self.render_opts.show_paper_texture = true;
                self.invalidate_render_cache();
            }
        }
        if let Some(p) = rfd::FileDialog::new().set_title("Выберите текстуру воды (или Отмена)").add_filter("Images", &["png", "dds", "bmp", "tga"]).pick_file() {
            if let Ok(img) = load_dynamic_image_any(&p) {
                self.builtin_tex.custom_water_raw = Some(img.to_rgb8());
                self.builtin_tex.dims = (0, 0);
                self.render_opts.show_water_texture = true;
                self.invalidate_render_cache();
            }
        }
    }
}

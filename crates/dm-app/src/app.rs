use dm_core::{ElementTag, SceneElementType};
use dm_storage::UiTheme;
use egui::{self, Align, Layout, RichText, Stroke};

use crate::app_icon;
use crate::canvas::{show_canvas, show_fullscreen_preview, GpuViewportBridge};
use crate::dashboard::show_dashboard;
use crate::effects_ui::show_effect_browser_modal;
use crate::export_ui::show_export_dialog;
use crate::icons::{self, code};
use crate::inspector::{show_graph_editor_window, show_inspector};
use crate::layer_menu::{
    apply_layer_menu_action, show_layer_context_menu, show_layer_info_modal, LayerMenuAction,
};
use crate::plugins_ui::show_plugins_window;
use crate::settings_ui::{show_about_dialog, show_settings_dialog};
use crate::stock_media_ui::show_stock_media_window;
use crate::state::{
    resolve_drop_index, EditorController, InspectorTab, LayerDragSource, LayerDragState, Screen,
};
use crate::text_ui::show_font_browser;
use crate::theme::{apply_theme, Palette};
use crate::timeline::{delete_selected_keyframe, show_add_layer_popover, show_timeline};

/// Root desktop application shell hosting the Dashboard and Multi-Pane Editor.
pub struct MotionApp {
    ctrl: EditorController,
    gpu_bridge: Option<GpuViewportBridge>,
    app_icon_tex: Option<egui::TextureHandle>,
    last_theme: UiTheme,
}

impl MotionApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut ctrl = EditorController::load_or_default();
        if let Some(arg_path) = std::env::args_os().nth(1) {
            let p = std::path::PathBuf::from(arg_path);
            let is_dmproj = p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("dmproj"));
            if is_dmproj {
                if p.is_file() {
                    ctrl.open_bundle_path(&p);
                } else {
                    ctrl.status_message = format!("Project file not found: {}", p.display());
                }
            }
        }
        let gpu_bridge = cc
            .wgpu_render_state
            .as_ref()
            .map(|rs| GpuViewportBridge::new(rs, &ctrl.effect_registry));
        let last_theme = ctrl.config.theme;
        icons::install_lucide_font(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx, last_theme);
        let app_icon_tex = app_icon::load_ui_texture(&cc.egui_ctx);

        Self {
            ctrl,
            gpu_bridge,
            app_icon_tex,
            last_theme,
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Always let Escape close any open modal dialog first (R-26 / R-32).
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.ctrl.delete_confirm.take().is_some() {
                return;
            }
            if self.ctrl.new_project_form.open {
                self.ctrl.new_project_form.open = false;
                return;
            }
            if self.ctrl.font_browser_open {
                self.ctrl.font_browser_open = false;
                return;
            }
            if self.ctrl.effect_browser_open {
                self.ctrl.effect_browser_open = false;
                return;
            }
            if self.ctrl.add_layer_open {
                self.ctrl.add_layer_open = false;
                return;
            }
            if self.ctrl.graph_editor_open {
                self.ctrl.graph_editor_open = false;
                return;
            }
            if self.ctrl.export_open {
                self.ctrl.export_open = false;
                return;
            }
            if self.ctrl.stock_media_open {
                self.ctrl.stock_media_open = false;
                return;
            }
            if self.ctrl.plugins.open {
                self.ctrl.plugins.open = false;
                return;
            }
            if self.ctrl.settings_open {
                self.ctrl.settings_open = false;
                return;
            }
            if self.ctrl.about_open {
                self.ctrl.about_open = false;
                return;
            }
            if self.ctrl.layer_info_target.is_some() {
                self.ctrl.layer_info_target = None;
                return;
            }
            if self.ctrl.eyedropper_active.take().is_some() {
                self.ctrl.eyedropper_hover_color = None;
                self.ctrl.status_message = "Eyedropper cancelled".to_string();
                return;
            }
            if self.ctrl.fullscreen_preview {
                self.ctrl.set_fullscreen_preview(ctx, false);
                return;
            }
            if self.ctrl.screen == Screen::Editor && !ctx.egui_wants_keyboard_input() {
                self.ctrl.deselect_layer();
                return;
            }
        }
        // Ctrl+O opens a .dmproj file from either Dashboard or Editor when not typing in an input.
        if !ctx.egui_wants_keyboard_input()
            && !self.ctrl.effect_browser_open
            && !self.ctrl.font_browser_open
            && !self.ctrl.stock_media_open
            && !self.ctrl.plugins.open
            && ctx.input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::O))
        {
            self.ctrl.open_project_dialog();
            return;
        }
        if self.ctrl.screen != Screen::Editor
            || self.ctrl.effect_browser_open
            || self.ctrl.font_browser_open
            || self.ctrl.stock_media_open
            || self.ctrl.plugins.open
            || ctx.egui_wants_keyboard_input()
        {
            return;
        }
        ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            if cmd && i.key_pressed(egui::Key::S) {
                self.ctrl.save_current_project();
            } else if cmd && i.modifiers.shift && i.key_pressed(egui::Key::E) {
                crate::export_ui::prompt_and_export_current_frame_png(&mut self.ctrl);
            } else if cmd && i.modifiers.shift && i.key_pressed(egui::Key::Z) {
                self.ctrl.perform_redo();
            } else if cmd && i.key_pressed(egui::Key::Y) {
                self.ctrl.perform_redo();
            } else if cmd && i.key_pressed(egui::Key::Z) {
                self.ctrl.perform_undo();
            } else if cmd && i.modifiers.shift && i.key_pressed(egui::Key::G) {
                self.ctrl.ungroup_selected();
            } else if cmd && i.key_pressed(egui::Key::G) {
                self.ctrl.group_selected(dm_core::GroupMode::Normal);
            } else if cmd && i.key_pressed(egui::Key::C) {
                self.ctrl.copy_selected_keyframe();
            } else if cmd && i.key_pressed(egui::Key::V) {
                self.ctrl.paste_keyframe_at_playhead();
            } else if cmd && i.key_pressed(egui::Key::D) {
                self.ctrl.duplicate_selected_layer();
            } else if i.key_pressed(egui::Key::Space) {
                self.ctrl.is_playing = !self.ctrl.is_playing;
                self.ctrl.playback_rate = 1.0;
                self.ctrl.audio_clock.set_playing(self.ctrl.is_playing);
                if self.ctrl.is_playing {
                    self.ctrl.audio_clock.seek_ms(self.ctrl.playhead_ms);
                }
            } else if i.key_pressed(egui::Key::J) {
                self.ctrl.is_playing = true;
                self.ctrl.playback_rate = -1.0;
                self.ctrl.audio_clock.set_playing(false);
            } else if i.key_pressed(egui::Key::K) {
                self.ctrl.is_playing = false;
                self.ctrl.playback_rate = 0.0;
                self.ctrl.audio_clock.set_playing(false);
            } else if i.key_pressed(egui::Key::L) {
                self.ctrl.is_playing = true;
                self.ctrl.playback_rate = 1.0;
                self.ctrl.audio_clock.seek_ms(self.ctrl.playhead_ms);
                self.ctrl.audio_clock.set_playing(true);
            } else if i.key_pressed(egui::Key::Delete) {
                if let Some(sk) = self
                    .ctrl
                    .selected_keyframe
                    .filter(|sk| self.ctrl.is_keyframe_context_active(sk.element_id, sk.prop))
                {
                    delete_selected_keyframe(&mut self.ctrl, sk);
                } else {
                    self.ctrl.remove_selected_layer();
                }
            } else if i.key_pressed(egui::Key::F11) {
                let next = !self.ctrl.fullscreen_preview;
                self.ctrl.set_fullscreen_preview(ctx, next);
            } else if i.key_pressed(egui::Key::ArrowLeft) {
                self.ctrl.step_frame(-1);
            } else if i.key_pressed(egui::Key::ArrowRight) {
                self.ctrl.step_frame(1);
            } else if i.key_pressed(egui::Key::ArrowUp) {
                self.ctrl.jump_to_layer_end();
            } else if i.key_pressed(egui::Key::ArrowDown) {
                self.ctrl.jump_to_layer_start();
            }
        });
    }

    fn advance_playback(&mut self, ctx: &egui::Context) {
        if !self.ctrl.is_playing || self.ctrl.screen != Screen::Editor {
            return;
        }
        let total = f64::from(self.ctrl.scene.total_time_ms.max(1));
        if self.ctrl.audio_clock.has_device() && self.ctrl.playback_rate > 0.0 {
            if !self.ctrl.audio_clock.is_playing() {
                self.ctrl.audio_clock.seek_ms(self.ctrl.playhead_ms);
                self.ctrl.audio_clock.set_playing(true);
            }
            self.ctrl.playhead_ms = self.ctrl.audio_clock.current_time_ms() % total;
        } else {
            let dt_ms = f64::from(ctx.input(|i| i.unstable_dt)).clamp(0.0, 0.1) * 1000.0;
            self.ctrl.playhead_ms =
                (self.ctrl.playhead_ms + dt_ms * self.ctrl.playback_rate).rem_euclid(total);
        }
        ctx.request_repaint();
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            let p = file.path();
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            if ext.as_deref() == Some("dmproj") {
                self.ctrl.open_bundle_path(p);
                continue;
            }
            if self.ctrl.screen != Screen::Editor {
                continue;
            }
            if matches!(ext.as_deref(), Some("ttf" | "otf")) {
                match self.ctrl.font_manager.import_font(p) {
                    Ok(entry) => {
                        self.ctrl.status_message = format!("Imported font '{}'", entry.display_label());
                        self.ctrl.font_browser_open = true;
                    }
                    Err(e) => {
                        self.ctrl.status_message = format!("Font import rejected: {e}");
                    }
                }
            } else {
                self.ctrl.import_media_path(p);
            }
        }
    }

    fn show_editor(&mut self, ui: &mut egui::Ui) {
        if self.ctrl.fullscreen_preview {
            show_fullscreen_preview(&mut self.ctrl, self.gpu_bridge.as_mut(), ui);
            return;
        }
        let pal = Palette::for_theme(self.ctrl.config.theme);

        // 1. Compact Top Toolbar (Back · Clickable Project Name · Undo/Redo · Draft · Export · Settings)
        egui::Panel::top("editor_topbar")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.bg_panel)
                    .inner_margin(egui::Margin::symmetric(12, 7))
                    .stroke(Stroke::new(0.75, pal.border)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if icons::icon_button(ui, code::ARROW_LEFT, 14.5, "Back to Dashboard").clicked()
                    {
                        self.ctrl.set_fullscreen_preview(ui.ctx(), false);
                        self.ctrl.is_playing = false;
                        self.ctrl.audio_clock.set_playing(false);
                        self.ctrl.header_renaming = false;
                        self.ctrl.refresh_projects_from_disk(false);
                        self.ctrl.screen = Screen::Dashboard;
                    }
                    if let Some(tex) = &self.app_icon_tex {
                        ui.add(
                            egui::Image::new((tex.id(), egui::vec2(22.0, 22.0)))
                                .corner_radius(5.0),
                        );
                    }
                    ui.separator();

                    // Click-to-rename project title
                    if self.ctrl.header_renaming {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.ctrl.header_rename_draft)
                                .desired_width(190.0),
                        );
                        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if esc_pressed {
                            self.ctrl.header_renaming = false;
                        } else if enter_pressed
                            || icons::icon_button(ui, code::CHECK, 13.0, "Save title").clicked()
                            || (resp.lost_focus() && !esc_pressed)
                        {
                            let new_title = self.ctrl.header_rename_draft.trim().to_string();
                            if !new_title.is_empty() && new_title != self.ctrl.scene.title {
                                let pid = self.ctrl.scene.id;
                                self.ctrl.rename_project(pid, new_title);
                            }
                            self.ctrl.header_renaming = false;
                        }
                    } else {
                        let dirty_dot = if self.ctrl.undo.is_dirty() { " •" } else { "" };
                        let title_btn = egui::Button::new(
                            RichText::new(format!("{}{dirty_dot}", self.ctrl.scene.title))
                                .strong()
                                .size(13.5)
                                .color(pal.text_primary),
                        )
                        .frame(false);
                        if ui
                            .add(title_btn)
                            .on_hover_text("Click to rename project")
                            .clicked()
                        {
                            self.ctrl.header_rename_draft = self.ctrl.scene.title.clone();
                            self.ctrl.header_renaming = true;
                        }
                    }

                    egui::Frame::new()
                        .fill(pal.bg_deep)
                        .stroke(Stroke::new(0.75, pal.border))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}×{} · {:.0} fps",
                                    self.ctrl.scene.width,
                                    self.ctrl.scene.height,
                                    self.ctrl.scene.fps()
                                ))
                                .monospace()
                                .size(11.0)
                                .color(pal.text_secondary),
                            );
                        });

                    ui.separator();
                    ui.add_enabled_ui(self.ctrl.undo.can_undo(), |ui| {
                        if icons::icon_button(ui, code::UNDO, 14.0, "Undo (Ctrl+Z)").clicked() {
                            self.ctrl.perform_undo();
                        }
                    });
                    ui.add_enabled_ui(self.ctrl.undo.can_redo(), |ui| {
                        if icons::icon_button(
                            ui,
                            code::REDO,
                            14.0,
                            "Redo (Ctrl+Y / Ctrl+Shift+Z)",
                        )
                        .clicked()
                        {
                            self.ctrl.perform_redo();
                        }
                    });
                    if icons::icon_button(ui, code::FOLDER_OPEN, 14.0, "Open Project... (Ctrl+O)")
                        .clicked()
                    {
                        self.ctrl.open_project_dialog();
                    }
                    if icons::icon_button(ui, code::SAVE, 14.0, "Save Project (Ctrl+S)").clicked() {
                        self.ctrl.save_current_project();
                    }
                    if icons::icon_button(ui, code::UPLOAD, 14.0, "Import XML Template (.xml)")
                        .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Mosyn XML Template", &["xml"])
                            .pick_file()
                        {
                            self.ctrl.import_xml_template_path(&p);
                        }
                    }
                    if icons::icon_button(
                        ui,
                        code::FOLDER_INPUT,
                        14.0,
                        "Export XML Template (.xml)",
                    )
                    .clicked()
                    {
                        let slug = self.ctrl.scene.title.replace(' ', "_").to_lowercase();
                        if let Some(p) = rfd::FileDialog::new()
                            .set_file_name(format!("{slug}.xml"))
                            .add_filter("Mosyn XML Template", &["xml"])
                            .save_file()
                        {
                            self.ctrl.export_xml_template_path(&p);
                        }
                    }
                    if icons::icon_button(
                        ui,
                        code::BOX,
                        14.0,
                        "Collect Assets into Project (copy media/fonts to assets/ and use relative paths)",
                    )
                    .clicked()
                    {
                        self.ctrl.collect_assets_into_project();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if icons::icon_button(ui, code::SETTINGS, 14.5, "Settings").clicked() {
                            self.ctrl.settings_open = true;
                        }
                        if icons::icon_button(ui, code::BOX, 14.0, "Plugin Store & Manager").clicked() {
                            self.ctrl.plugins.open = true;
                        }
                        if icons::primary_icon_button(
                            ui,
                            code::DOWNLOAD,
                            "Export",
                            pal.accent_fill,
                            "Export Video / GIF / PNG / Audio",
                        )
                        .clicked()
                        {
                            self.ctrl.export_width = self.ctrl.scene.export_width;
                            self.ctrl.export_height = self.ctrl.scene.export_height;
                            self.ctrl.export_fps = self.ctrl.scene.fps();
                            self.ctrl.export_open = true;
                        }
                        if icons::icon_button(ui, code::INFO, 14.0, "About & Shortcuts").clicked() {
                            self.ctrl.about_open = true;
                        }

                        // Compact Preview Resolution Scale selector (Full 100% / Half 50% / Quarter 25%)
                        // Applies ONLY to interactive GPU preview; exports always render Full 100%.
                        let mut selected_scale = self.ctrl.config.preview_scale;
                        egui::ComboBox::from_id_salt("topbar_preview_scale")
                            .width(90.0)
                            .selected_text(format!("{}%", (selected_scale.factor() * 100.0).round() as u32))
                            .show_ui(ui, |ui| {
                                for sc in dm_storage::PreviewScale::ALL {
                                    ui.selectable_value(&mut selected_scale, sc, sc.label());
                                }
                            });
                        if selected_scale != self.ctrl.config.preview_scale {
                            self.ctrl.config.preview_scale = selected_scale;
                            self.ctrl.config.low_quality_preview =
                                selected_scale != dm_storage::PreviewScale::Full;
                            self.ctrl.save_config();
                        }

                        // Collapsible Timeline / Inspector toggles (tablet & small-screen friendly)
                        if icons::icon_toggle(
                            ui,
                            code::SLIDERS,
                            13.0,
                            !self.ctrl.inspector_collapsed,
                            pal.accent_fill,
                            if self.ctrl.inspector_collapsed {
                                "Show Inspector panel"
                            } else {
                                "Collapse Inspector panel"
                            },
                        )
                        .clicked()
                        {
                            self.ctrl.inspector_collapsed = !self.ctrl.inspector_collapsed;
                        }
                        if icons::icon_toggle(
                            ui,
                            code::LAYERS,
                            13.0,
                            !self.ctrl.timeline_collapsed,
                            pal.accent_fill,
                            if self.ctrl.timeline_collapsed {
                                "Show Timeline panel"
                            } else {
                                "Collapse Timeline panel"
                            },
                        )
                        .clicked()
                        {
                            self.ctrl.timeline_collapsed = !self.ctrl.timeline_collapsed;
                        }

                        // Compact Live Sync toggle pill (auto-reloads external .dmproj updates)
                        let live_on = self.ctrl.live_sync_enabled;
                        let flashing = live_on && self.ctrl.is_live_sync_flashing();
                        let sync_icon = if flashing { code::REFRESH_CW } else { code::RADIO };
                        let mut sync_job = egui::text::LayoutJob::default();
                        let sync_fg = if flashing {
                            egui::Color32::WHITE
                        } else if live_on {
                            pal.text_primary
                        } else {
                            pal.text_muted
                        };
                        sync_job.append(
                            &sync_icon.to_string(),
                            0.0,
                            egui::TextFormat {
                                font_id: egui::FontId::new(12.5, icons::lucide_family()),
                                color: if flashing {
                                    pal.success
                                } else if live_on {
                                    pal.accent
                                } else {
                                    pal.text_muted
                                },
                                ..Default::default()
                            },
                        );
                        sync_job.append(
                            if live_on { " Live Sync" } else { " Sync Off" },
                            0.0,
                            egui::TextFormat {
                                font_id: egui::FontId::proportional(11.5),
                                color: sync_fg,
                                ..Default::default()
                            },
                        );
                        let mut sync_btn = egui::Button::new(sync_job)
                            .min_size(egui::vec2(78.0, 24.0))
                            .corner_radius(5.0);
                        if flashing {
                            sync_btn = sync_btn
                                .fill(pal.success.gamma_multiply(0.28))
                                .stroke(Stroke::new(1.2, pal.success));
                        } else if live_on {
                            sync_btn = sync_btn
                                .fill(pal.accent_soft)
                                .stroke(Stroke::new(1.0, pal.accent));
                        }
                        if ui
                            .add(sync_btn)
                            .on_hover_text("Live Sync: auto-reload open .dmproj when updated externally (e.g. by MosynMCP)")
                            .clicked()
                        {
                            self.ctrl.live_sync_enabled = !live_on;
                            if self.ctrl.live_sync_enabled {
                                if let Some(p) = self.ctrl.active_bundle_path.clone() {
                                    self.ctrl.record_bundle_stamp(&p);
                                }
                                self.ctrl.status_message = "Live Sync enabled".to_string();
                            } else {
                                self.ctrl.live_sync_pending_since = None;
                                self.ctrl.status_message = "Live Sync paused".to_string();
                            }
                        }
                    });
                });
            });

        // 2. Status Bar
        egui::Panel::bottom("editor_statusbar")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.bg_deep)
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .stroke(Stroke::new(0.75, pal.border)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&self.ctrl.status_message)
                            .small()
                            .color(pal.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("Zero-Copy wgpu · Linear Premul · Ping-Pong 29 Blends")
                                .small()
                                .color(pal.text_muted),
                        );
                    });
                });
            });

        let win_w = ui.ctx().content_rect().width().max(800.0);
        let left_max = (win_w * 0.28).clamp(180.0, 300.0);
        let right_max = (win_w * 0.44).clamp(310.0, 440.0);

        // 3. Bottom Multi-Track Timeline (collapsible for tablet / small screens)
        if !self.ctrl.timeline_collapsed {
            egui::Panel::bottom("editor_timeline")
                .resizable(true)
                .default_size(240.0)
                .size_range(160.0..=420.0)
                .frame(
                    egui::Frame::new()
                        .fill(pal.bg_panel)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .stroke(Stroke::new(0.75, pal.border)),
                )
                .show(ui, |ui| {
                    show_timeline(&mut self.ctrl, ui);
                });
        }

        // 4. Left Layers Panel (clamped 180..=300 px)
        egui::Panel::left("editor_layers")
            .resizable(true)
            .default_size(220.0)
            .size_range(180.0..=left_max)
            .frame(
                egui::Frame::new()
                    .fill(pal.bg_panel)
                    .inner_margin(egui::Margin::same(10))
                    .stroke(Stroke::new(0.75, pal.border)),
            )
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                show_layers_panel(&mut self.ctrl, pal, ui);
            });

        // 5. Right Inspector Panel (collapsible, clamped strictly 310..=440 px)
        if !self.ctrl.inspector_collapsed {
            egui::Panel::right("editor_inspector")
                .resizable(true)
                .default_size(360.0)
                .size_range(310.0..=right_max)
                .frame(
                    egui::Frame::new()
                        .fill(pal.bg_panel)
                        .inner_margin(egui::Margin::same(10))
                        .stroke(Stroke::new(0.75, pal.border)),
                )
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    show_inspector(&mut self.ctrl, ui);
                });
        }

        // 6. Center GPU Preview Canvas (+ lightweight Missing Media / Recovery banner)
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(pal.bg_deep))
            .show(ui, |ui| {
                if let Some(meta) = self.ctrl.pending_recovery.clone() {
                    egui::Frame::new()
                        .fill(pal.accent_soft)
                        .stroke(Stroke::new(1.0, pal.accent))
                        .inner_margin(egui::Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Recovery available: '{}'", meta.scene_title))
                                        .small()
                                        .strong(),
                                );
                                if ui.small_button("Recover").clicked() {
                                    self.ctrl.recover_autosave();
                                }
                                if ui.small_button("Discard").clicked() {
                                    self.ctrl.discard_autosave();
                                }
                            });
                        });
                }
                if let Some(first_missing) = self.ctrl.missing_media.first().cloned() {
                    let count = self.ctrl.missing_media.len();
                    egui::Frame::new()
                        .fill(pal.danger_fill.gamma_multiply(0.22))
                        .stroke(Stroke::new(1.0, pal.danger))
                        .inner_margin(egui::Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.colored_label(
                                    pal.danger,
                                    format!(
                                        "Missing Media ({count}): '{}' not found",
                                        first_missing.element_label
                                    ),
                                );
                                if ui.small_button("Relink").clicked() {
                                    let dialog = crate::platform::DesktopFileDialogProvider;
                                    let exts: &[&str] = if first_missing.is_audio {
                                        &["mp3", "wav", "m4a", "ogg", "flac", "aac"]
                                    } else {
                                        &["mp4", "webm", "mov", "png", "jpg", "jpeg", "webp"]
                                    };
                                    if let Some(new_path) =
                                        dm_storage::FileDialogProvider::pick_open_file(
                                            &dialog,
                                            "Relink Media",
                                            exts,
                                        )
                                    {
                                        self.ctrl.relink_missing_media(
                                            &first_missing.raw_path,
                                            &new_path,
                                        );
                                    }
                                }
                            });
                        });
                }
                show_canvas(&mut self.ctrl, self.gpu_bridge.as_mut(), ui);
            });
    }
}

impl eframe::App for MotionApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.ctrl.config.theme != self.last_theme {
            self.last_theme = self.ctrl.config.theme;
            apply_theme(&ctx, self.last_theme);
        }

        self.handle_shortcuts(&ctx);
        self.handle_dropped_files(&ctx);
        self.advance_playback(&ctx);
        let _ = self.ctrl.poll_autosave();
        let target_interact_h = if self.ctrl.config.touch_friendly_targets {
            40.0
        } else {
            22.0
        };
        if (ctx.global_style().spacing.interact_size.y - target_interact_h).abs() > 0.5 {
            ctx.global_style_mut(|s| {
                s.spacing.interact_size.y = target_interact_h;
            });
        }
        if self.ctrl.screen == Screen::Editor
            && self.ctrl.live_sync_enabled
            && self.ctrl.active_bundle_path.is_some()
        {
            if self.ctrl.poll_live_sync() {
                ctx.request_repaint();
            } else if self.ctrl.live_sync_pending_since.is_some()
                || self.ctrl.is_live_sync_flashing()
            {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }

        match self.ctrl.screen {
            Screen::Dashboard => show_dashboard(&mut self.ctrl, self.app_icon_tex.as_ref(), ui),
            Screen::Editor => {
                self.show_editor(ui);
                show_add_layer_popover(&mut self.ctrl, &ctx);
                show_effect_browser_modal(&mut self.ctrl, &ctx);
                show_layer_info_modal(&mut self.ctrl, &ctx);
                show_font_browser(&mut self.ctrl, &ctx);
                show_graph_editor_window(&mut self.ctrl, &ctx);
                show_export_dialog(&mut self.ctrl, &ctx);
                show_stock_media_window(&mut self.ctrl, &ctx);
            }
        }
        if self.ctrl.effects_dirty {
            if let Some(bridge) = self.gpu_bridge.as_mut() {
                bridge.sync_effects(&self.ctrl.effect_registry);
            }
            self.ctrl.effects_dirty = false;
        }
        show_plugins_window(&mut self.ctrl, &ctx);
        show_settings_dialog(&mut self.ctrl, &ctx);
        show_about_dialog(&mut self.ctrl, self.app_icon_tex.as_ref(), &ctx);
    }
}

fn show_layers_panel(ctrl: &mut EditorController, pal: Palette, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(icons::glyph_colored(code::LAYERS, 14.0, pal.accent));
        ui.label(RichText::new("Layers").strong().size(13.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icons::icon_button(ui, code::TRASH, 13.0, "Delete Layer (Del)").clicked() {
                ctrl.remove_selected_layer();
            }
            if icons::icon_button(ui, code::COPY, 13.0, "Duplicate Layer (Ctrl+D)").clicked() {
                ctrl.duplicate_selected_layer();
            }
        });
    });

    ui.add_space(6.0);
    if icons::primary_icon_button(
        ui,
        code::PLUS,
        "Add Layer",
        pal.accent_fill,
        "Open categorized layer menu (20 Shapes, Media, Audio, Text, Drawing, Objects)",
    )
    .clicked()
    {
        ctrl.add_layer_open = true;
    }
    ui.add_space(4.0);
    if icons::icon_text_button(
        ui,
        code::SEARCH,
        "Stock Media",
        "Browse Pexels stock photos and videos (BYOK, offline-first)",
    )
    .clicked()
    {
        ctrl.stock_media_open = true;
    }
    ui.add_space(6.0);
    // Contextual multi-selection Group / Mask Group / Exclude Group strip OR single-group Ungroup bar
    let sel_count = ctrl.selected_elements.len();
    let sel_group = ctrl.selected_group_id();
    if sel_count >= 2 {
        egui::Frame::new()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(0.75, pal.accent))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(6, 5))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("{sel_count} selected"))
                        .small()
                        .strong()
                        .color(pal.accent_text),
                );
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if icons::icon_text_button(
                        ui,
                        code::GROUP,
                        "Group",
                        "Group selected layers (Ctrl+G)",
                    )
                    .clicked()
                    {
                        ctrl.group_selected(dm_core::GroupMode::Normal);
                    }
                    if icons::icon_button(
                        ui,
                        code::SQUARES_INTERSECT,
                        13.5,
                        "Mask Group (top layer masks layers below)",
                    )
                    .clicked()
                    {
                        ctrl.group_selected(dm_core::GroupMode::Mask);
                    }
                    if icons::icon_button(
                        ui,
                        code::SQUARES_EXCLUDE,
                        13.5,
                        "Exclude Group (top layer cuts out layers below)",
                    )
                    .clicked()
                    {
                        ctrl.group_selected(dm_core::GroupMode::Exclude);
                    }
                });
            });
        ui.add_space(6.0);
    } else if let Some(gid) = sel_group {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icons::icon_text_button(
                ui,
                code::UNGROUP,
                "Ungroup",
                "Dissolve group back into scene (Ctrl+Shift+G)",
            )
            .clicked()
            {
                ctrl.ungroup_selected();
            }
            if icons::icon_text_button(
                ui,
                code::FOLDER_INPUT,
                "Enter",
                "Edit layers inside this group",
            )
            .clicked()
            {
                ctrl.enter_group(gid);
            }
        });
        ui.add_space(6.0);
    }
    ui.separator();

    let mut reorder_op: Option<(usize, usize)> = None;
    let mut parent_op: Option<(u64, Option<u64>)> = None;
    let mut toggle_hide: Option<(u64, bool)> = None;
    let mut tag_op: Option<(u64, ElementTag)> = None;
    let mut pending_menu_action: Option<LayerMenuAction> = None;

    let count = ctrl.scene.elements.len();
    let choices: Vec<(u64, String)> = ctrl
        .scene
        .elements
        .iter()
        .map(|e| (e.id, e.label.clone()))
        .collect();

    let active_drag = ctrl
        .layer_drag
        .filter(|d| d.source == LayerDragSource::LayersPanel && d.from_idx < count);
    let mut row_rects: Vec<egui::Rect> = Vec::with_capacity(count);
    let mut started_drag: Option<LayerDragState> = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for idx in 0..count {
            let el = ctrl.scene.elements[idx].clone();
            let selected = ctrl.is_selected(el.id);
            let is_dragging_this = active_drag.is_some_and(|d| d.from_idx == idx);

            let mut row_fill = if selected {
                pal.accent_soft
            } else {
                pal.bg_elevated
            };
            if is_dragging_this {
                row_fill = egui::Color32::from_rgba_unmultiplied(
                    row_fill.r(),
                    row_fill.g(),
                    row_fill.b(),
                    110,
                );
            }
            let row_stroke = if is_dragging_this {
                Stroke::new(1.25, pal.accent)
            } else if selected {
                Stroke::new(1.0, pal.accent)
            } else {
                Stroke::new(0.75, pal.border)
            };

            let frame_resp = egui::Frame::new()
                .fill(row_fill)
                .stroke(row_stroke)
                .inner_margin(egui::Margin::symmetric(6, 5))
                .corner_radius(6.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;

                        // GripVertical drag handle
                        let (grip_rect, grip_resp) =
                            ui.allocate_exact_size(egui::vec2(14.0, 20.0), egui::Sense::click_and_drag());
                        ui.painter().text(
                            grip_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            code::GRIP_VERTICAL.to_string(),
                            egui::FontId::new(13.0, icons::lucide_family()),
                            if is_dragging_this || grip_resp.hovered() {
                                pal.accent
                            } else {
                                pal.text_muted
                            },
                        );
                        if grip_resp.hovered() && active_drag.is_none() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        if grip_resp.drag_started_by(egui::PointerButton::Primary) {
                            started_drag = Some(LayerDragState {
                                source: LayerDragSource::LayersPanel,
                                from_idx: idx,
                                element_id: el.id,
                            });
                        }

                        // ElementTag color pill
                        let tag_col = EditorController::tag_color(el.tag);
                        let tag_col = if is_dragging_this {
                            egui::Color32::from_rgba_unmultiplied(
                                tag_col.r(),
                                tag_col.g(),
                                tag_col.b(),
                                120,
                            )
                        } else {
                            tag_col
                        };
                        if ui
                            .add(
                                egui::Button::new("")
                                    .fill(tag_col)
                                    .stroke(Stroke::NONE)
                                    .min_size(egui::vec2(5.0, 18.0))
                                    .corner_radius(3.0),
                            )
                            .on_hover_text("Cycle layer tag color")
                            .clicked()
                        {
                            tag_op = Some((el.id, next_tag(el.tag)));
                        }

                        // Type icon (Lucide)
                        let type_icon = match el.element_type {
                            SceneElementType::Shape => code::SHAPES,
                            SceneElementType::Drawing => code::PEN_TOOL,
                            SceneElementType::Text => code::TYPE_ICON,
                            SceneElementType::Audio => code::MUSIC,
                            SceneElementType::Camera => code::CAMERA,
                            SceneElementType::NullObject => code::CROSSHAIR,
                            SceneElementType::Scene => code::BOX,
                        };
                        ui.label(icons::glyph_colored(
                            type_icon,
                            12.5,
                            if is_dragging_this || el.hidden {
                                egui::Color32::from_rgba_unmultiplied(
                                    pal.text_muted.r(),
                                    pal.text_muted.g(),
                                    pal.text_muted.b(),
                                    if is_dragging_this { 130 } else { 255 },
                                )
                            } else {
                                pal.text_muted
                            },
                        ));

                        // Layer name area (click to select, drag to reorder, right-click for menu)
                        let name_color = if is_dragging_this {
                            egui::Color32::from_rgba_unmultiplied(
                                pal.text_primary.r(),
                                pal.text_primary.g(),
                                pal.text_primary.b(),
                                130,
                            )
                        } else if el.hidden {
                            pal.text_muted
                        } else {
                            pal.text_primary
                        };
                        let name_w = (ui.available_width() - 26.0).max(40.0);
                        let (name_rect, name_resp) = ui.allocate_exact_size(
                            egui::vec2(name_w, 20.0),
                            egui::Sense::click_and_drag(),
                        );
                        ui.painter().with_clip_rect(name_rect).text(
                            name_rect.left_center(),
                            egui::Align2::LEFT_CENTER,
                            &el.label,
                            egui::FontId::proportional(12.2),
                            name_color,
                        );
                        if name_resp.clicked() {
                            let (c_held, s_held) = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
                            ctrl.handle_layer_click(el.id, c_held, s_held);
                        }
                        if name_resp.double_clicked() {
                            if el.element_type == SceneElementType::Text {
                                ctrl.select_only(el.id);
                                ctrl.inspector_tab = InspectorTab::Text;
                            } else if el.element_type == SceneElementType::Scene && el.nested_scene.is_some() {
                                ctrl.enter_group(el.id);
                            }
                        }
                        if name_resp.drag_started_by(egui::PointerButton::Primary) {
                            started_drag = Some(LayerDragState {
                                source: LayerDragSource::LayersPanel,
                                from_idx: idx,
                                element_id: el.id,
                            });
                        }
                        if name_resp.secondary_clicked() && !ctrl.is_selected(el.id) {
                            ctrl.select_only(el.id);
                        }
                        let sel_cnt = ctrl.selected_elements.len();
                        name_resp.context_menu(|ui| {
                            if !ctrl.is_selected(el.id) {
                                ctrl.select_only(el.id);
                            }
                            if let Some(act) = show_layer_context_menu(ui, &el, idx, count, sel_cnt.max(1), pal) {
                                pending_menu_action = Some(act);
                            }
                        });

                        // Eye visibility toggle anchored on the right
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let eye_icon = if el.hidden { code::EYE_OFF } else { code::EYE };
                            if ui
                                .add(
                                    egui::Button::new(icons::glyph_colored(
                                        eye_icon,
                                        13.0,
                                        if el.hidden {
                                            pal.text_muted
                                        } else {
                                            pal.text_primary
                                        },
                                    ))
                                    .frame(false),
                                )
                                .on_hover_text(if el.hidden { "Show layer" } else { "Hide layer" })
                                .clicked()
                            {
                                toggle_hide = Some((el.id, !el.hidden));
                            }
                        });
                    });

                    if selected && !is_dragging_this {
                        ui.add_space(3.0);
                        let parent_label = el
                            .parent
                            .and_then(|pid| choices.iter().find(|(id, _)| *id == pid))
                            .map(|(_, name)| name.as_str())
                            .unwrap_or("None");
                        egui::ComboBox::from_id_salt(("parent_pick", el.id))
                            .width(ui.available_width())
                            .selected_text(format!("Parent: {parent_label}"))
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(el.parent.is_none(), "None").clicked() {
                                    parent_op = Some((el.id, None));
                                }
                                for (cid, cname) in &choices {
                                    if *cid == el.id {
                                        continue;
                                    }
                                    if ui
                                        .selectable_label(el.parent == Some(*cid), cname)
                                        .clicked()
                                    {
                                        parent_op = Some((el.id, Some(*cid)));
                                    }
                                }
                            });
                    }
                });
            row_rects.push(frame_resp.response.rect);
        }

        // Empty space below layer rows: click to deselect active layer
        let empty_h = ui.available_height().max(48.0);
        let (_, empty_resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), empty_h),
            egui::Sense::click(),
        );
        if empty_resp.clicked() && ctrl.layer_drag.is_none() {
            ctrl.deselect_layer();
        }
    });

    if let Some(drag) = started_drag {
        ctrl.layer_drag = Some(drag);
        if !ctrl.is_selected(drag.element_id) {
            ctrl.select_only(drag.element_id);
        }
    }

    // Active drag insertion indicator & drop commit for Layers Panel
    if let Some(drag) = ctrl
        .layer_drag
        .filter(|d| d.source == LayerDragSource::LayersPanel && d.from_idx < count)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let ptr_pos = ui.input(|i| i.pointer.latest_pos());
        let ptr_down = ui.input(|i| i.pointer.primary_down());

        let mut target_gap = drag.from_idx;
        if let (Some(pos), false) = (ptr_pos, row_rects.is_empty()) {
            target_gap = row_rects.len();
            for (i, r) in row_rects.iter().enumerate() {
                if pos.y < r.center().y {
                    target_gap = i;
                    break;
                }
            }

            let line_y = if target_gap == 0 {
                row_rects[0].top() - 2.0
            } else if target_gap >= row_rects.len() {
                row_rects[row_rects.len() - 1].bottom() + 2.0
            } else {
                (row_rects[target_gap - 1].bottom() + row_rects[target_gap].top()) * 0.5
            };
            let left_x = row_rects[0].left();
            let right_x = row_rects[0].right();
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("layers_drop_indicator"),
            ));
            painter.line_segment(
                [egui::pos2(left_x, line_y), egui::pos2(right_x, line_y)],
                Stroke::new(2.5, pal.accent),
            );
            painter.circle_filled(egui::pos2(left_x + 2.0, line_y), 3.8, pal.accent);
            painter.circle_filled(egui::pos2(right_x - 2.0, line_y), 3.8, pal.accent);
        }

        if !ptr_down {
            if let Some(to) = resolve_drop_index(drag.from_idx, target_gap, count) {
                reorder_op = Some((drag.from_idx, to));
            }
            ctrl.layer_drag = None;
        }
    }

    if let Some((from, to)) = reorder_op {
        ctrl.reorder_layer(from, to);
    }
    if let Some(act) = pending_menu_action {
        apply_layer_menu_action(ctrl, act);
    }
    if let Some((child, parent)) = parent_op {
        ctrl.set_layer_parent(child, parent);
    }
    if let Some((id, hidden)) = toggle_hide {
        if let Some(before) = ctrl.scene.element(id).cloned() {
            let mut after = before.clone();
            after.hidden = hidden;
            ctrl.commit_element_edit("Toggle Visibility", before, after);
        }
    }
    if let Some((id, tag)) = tag_op {
        if let Some(before) = ctrl.scene.element(id).cloned() {
            let mut after = before.clone();
            after.tag = tag;
            ctrl.commit_element_edit("Set Tag Color", before, after);
        }
    }
}

fn next_tag(tag: ElementTag) -> ElementTag {
    match tag {
        ElementTag::None => ElementTag::Blue,
        ElementTag::Blue => ElementTag::Green,
        ElementTag::Green => ElementTag::Yellow,
        ElementTag::Yellow => ElementTag::Orange,
        ElementTag::Orange => ElementTag::Red,
        ElementTag::Red => ElementTag::Ruby,
        ElementTag::Ruby => ElementTag::Magenta,
        ElementTag::Magenta => ElementTag::Purple,
        ElementTag::Purple => ElementTag::DarkBlue,
        ElementTag::DarkBlue => ElementTag::Gray,
        ElementTag::Gray => ElementTag::Black,
        ElementTag::Black => ElementTag::None,
    }
}

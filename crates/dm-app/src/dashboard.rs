use dm_core::Color;
use egui::{self, Align, Color32, Layout, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use uuid::Uuid;

use crate::icons::{self, code};
use crate::state::{DashboardSort, EditorController};
use crate::theme::Palette;

const CARD_GAP: f32 = 16.0;
const CARD_PAD: f32 = 14.0;
const CARD_MIN_W: f32 = 264.0;
const CARD_MAX_W: f32 = 340.0;

/// Home / Project Dashboard screen for **Mosyn Studio** with a responsive vertical card grid
/// (zero overlapping elements across 1280×720, 1920×1080, and any desktop width).
pub fn show_dashboard(
    ctrl: &mut EditorController,
    app_icon: Option<&egui::TextureHandle>,
    ui: &mut egui::Ui,
) {
    let pal = Palette::for_theme(ctrl.config.theme);
    let mut open_id: Option<Uuid> = None;
    let mut dup_id: Option<Uuid> = None;
    let mut confirm_delete_id: Option<Uuid> = None;
    let mut commit_rename: Option<(Uuid, String)> = None;

    // 1. Clean Top Bar (Brand + Aligned Search Pill + Actions)
    egui::Panel::top("dash_header")
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(pal.bg_panel)
                .inner_margin(egui::Margin::symmetric(24, 12))
                .stroke(Stroke::new(0.75, pal.border)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Brand app icon
                if let Some(tex) = app_icon {
                    ui.add(
                        egui::Image::new((tex.id(), Vec2::splat(28.0)))
                            .corner_radius(6.0),
                    );
                } else {
                    egui::Frame::new()
                        .fill(pal.accent_soft)
                        .stroke(Stroke::new(1.0, pal.accent))
                        .corner_radius(7.0)
                        .inner_margin(egui::Margin::symmetric(7, 5))
                        .show(ui, |ui| {
                            ui.label(icons::glyph_colored(code::FILM, 16.0, pal.accent));
                        });
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Mosyn Studio")
                        .strong()
                        .size(18.0)
                        .color(pal.text_primary),
                );

                ui.add_space(28.0);

                // Vertically aligned search box (`--bg-input`)
                egui::Frame::new()
                    .fill(pal.bg_input)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.add(
                                egui::Label::new(icons::glyph_colored(
                                    code::SEARCH,
                                    14.0,
                                    pal.text_secondary,
                                ))
                                .selectable(false),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut ctrl.dashboard_search)
                                    .frame(egui::Frame::NONE)
                                    .hint_text("Search projects...")
                                    .desired_width(240.0),
                            );
                            if !ctrl.dashboard_search.is_empty()
                                && ui
                                    .add(
                                        egui::Button::new(icons::glyph_colored(
                                            code::CLOSE,
                                            12.0,
                                            pal.text_secondary,
                                        ))
                                        .frame(false),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Clear search")
                                    .clicked()
                            {
                                ctrl.dashboard_search.clear();
                            }
                        });
                    });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if icons::primary_icon_button(
                        ui,
                        code::PLUS,
                        "New Project",
                        pal.accent_fill,
                        "Create a new Mosyn Studio project",
                    )
                    .clicked()
                    {
                        ctrl.new_project_form.open = true;
                    }
                    if icons::icon_text_button(
                        ui,
                        code::FOLDER_OPEN,
                        "Open Project…",
                        "Open a .dmproj project file (Ctrl+O)",
                    )
                    .clicked()
                    {
                        ctrl.open_project_dialog();
                    }
                    if icons::icon_button(
                        ui,
                        code::REFRESH_CW,
                        14.5,
                        "Refresh projects folder (pick up files created by MosynMCP)",
                    )
                    .clicked()
                    {
                        ctrl.refresh_projects_from_disk(true);
                    }
                    if icons::icon_text_button(
                        ui,
                        code::UPLOAD,
                        "Import XML Template",
                        "Import a Mosyn Studio XML template (.xml)",
                    )
                    .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Mosyn XML Template", &["xml"])
                            .pick_file()
                        {
                            ctrl.import_xml_template_path(&p);
                        }
                    }
                    if icons::icon_text_button(
                        ui,
                        code::BOX,
                        "Plugins",
                        "Open Plugin Store & Manager",
                    )
                    .clicked()
                    {
                        ctrl.plugins.open = true;
                    }
                    if icons::icon_button(ui, code::INFO, 15.0, "About & Shortcuts").clicked() {
                        ctrl.about_open = true;
                    }
                    if icons::icon_button(ui, code::SETTINGS, 15.0, "Settings").clicked() {
                        ctrl.settings_open = true;
                    }
                });
            });
        });

    // 2. Main Dashboard Content
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(pal.bg_deep)
                .inner_margin(egui::Margin::symmetric(28, 22)),
        )
        .show(ui, |ui| {
            // Optional lightweight crash-recovery banner
            if let Some(meta) = ctrl.pending_recovery.clone() {
                egui::Frame::new()
                    .fill(pal.accent_soft)
                    .stroke(Stroke::new(1.0, pal.accent))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Recovery snapshot found for '{}'",
                                    meta.scene_title
                                ))
                                .strong()
                                .color(pal.text_primary),
                            );
                            if icons::primary_icon_button(
                                ui,
                                code::ROTATE_CCW,
                                "Recover",
                                pal.accent_fill,
                                "Restore unsaved work from recovery snapshot",
                            )
                            .clicked()
                            {
                                ctrl.recover_autosave();
                            }
                            if ui.button("Discard").clicked() {
                                ctrl.discard_autosave();
                            }
                        });
                    });
                ui.add_space(12.0);
            }

            let mut filtered: Vec<_> = ctrl
                .index
                .search(&ctrl.dashboard_search)
                .into_iter()
                .cloned()
                .collect();

            match ctrl.dashboard_sort {
                DashboardSort::Recent => {
                    filtered.sort_by(|a, b| b.modified_epoch_ms.cmp(&a.modified_epoch_ms));
                }
                DashboardSort::Name => {
                    filtered.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
                }
            }

            // Recent Projects strip (up to 10 entries; missing files never crash)
            if !ctrl.config.recent_projects.is_empty() {
                let mut open_recent: Option<std::path::PathBuf> = None;
                let mut remove_recent: Option<String> = None;
                egui::Frame::new()
                    .fill(pal.bg_panel)
                    .stroke(Stroke::new(0.75, pal.border))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Recent Projects")
                                    .strong()
                                    .size(12.5)
                                    .color(pal.text_secondary),
                            );
                            ui.add_space(6.0);
                            egui::ScrollArea::horizontal()
                                .id_salt("dash_recent_projects")
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        for raw in &ctrl.config.recent_projects {
                                            let path = std::path::PathBuf::from(raw);
                                            let exists = path.is_file();
                                            let raw_key = raw.trim().to_ascii_lowercase();
                                            let index_title = ctrl
                                                .index
                                                .projects
                                                .iter()
                                                .find(|s| {
                                                    s.file_path
                                                        .to_string_lossy()
                                                        .trim()
                                                        .to_ascii_lowercase()
                                                        == raw_key
                                                })
                                                .map(|s| s.title.as_str());
                                            let label = index_title
                                                .or_else(|| path.file_stem().and_then(|s| s.to_str()))
                                                .unwrap_or(raw.as_str());
                                            let display = if exists {
                                                label.to_string()
                                            } else {
                                                format!("{label} (missing)")
                                            };
                                            let btn = egui::Button::new(
                                                RichText::new(display).size(12.0).color(if exists {
                                                    pal.text_primary
                                                } else {
                                                    pal.text_muted
                                                }),
                                            )
                                            .corner_radius(5.0);
                                            let resp = ui
                                                .add(btn)
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(if exists {
                                                    raw.clone()
                                                } else {
                                                    format!("File not found: {raw} (click to remove from recent)")
                                                });
                                            if resp.clicked() {
                                                if exists {
                                                    open_recent = Some(path);
                                                } else {
                                                    remove_recent = Some(raw.clone());
                                                }
                                            }
                                        }
                                    });
                                });
                        });
                    });
                if let Some(p) = open_recent {
                    ctrl.open_bundle_path(&p);
                } else if let Some(missing) = remove_recent {
                    ctrl.config.remove_recent_project(&missing);
                    ctrl.save_config();
                    ctrl.status_message = "Removed missing project from Recent Projects".to_string();
                }
                ui.add_space(12.0);
            }

            // Section header row ("Projects", count pill, Open Folder, Sort dropdown)
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Projects")
                        .strong()
                        .size(20.0)
                        .color(pal.text_primary),
                );
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(0.75, pal.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(filtered.len().to_string())
                                .small()
                                .color(pal.text_muted),
                        );
                    });

                ui.add_space(8.0);
                let active_dir = ctrl.effective_projects_dir();
                ui.label(
                    RichText::new(active_dir.display().to_string())
                        .small()
                        .color(pal.text_muted),
                )
                .on_hover_text("Shared default folder for Mosyn Studio and MosynMCP (change in Settings)");

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let sort_label = match ctrl.dashboard_sort {
                        DashboardSort::Recent => "Sort: Recent",
                        DashboardSort::Name => "Sort: Name",
                    };
                    egui::ComboBox::from_id_salt("dash_sort")
                        .selected_text(sort_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut ctrl.dashboard_sort,
                                DashboardSort::Recent,
                                "Recent",
                            );
                            ui.selectable_value(
                                &mut ctrl.dashboard_sort,
                                DashboardSort::Name,
                                "Name (A–Z)",
                            );
                        });
                    if icons::icon_text_button(
                        ui,
                        code::FOLDER_OPEN,
                        "Open Projects Folder",
                        "Open the shared default projects folder in Explorer",
                    )
                    .clicked()
                    {
                        ctrl.open_projects_folder();
                    }
                });
            });

            ui.add_space(16.0);

            if filtered.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(104.0);
                    egui::Frame::new()
                        .fill(pal.bg_panel)
                        .stroke(Stroke::new(1.0, pal.border))
                        .corner_radius(12.0)
                        .inner_margin(20.0)
                        .show(ui, |ui| {
                            ui.label(icons::glyph_colored(code::FILM, 34.0, pal.accent_text));
                        });
                    ui.add_space(16.0);
                    let (heading, desc) = if ctrl.dashboard_search.trim().is_empty() {
                        (
                            "No projects yet",
                            "Create a project to open the editor canvas and timeline.",
                        )
                    } else {
                        (
                            "No matching projects",
                            "Try another search term or clear the search filter.",
                        )
                    };
                    ui.label(RichText::new(heading).strong().size(20.0));
                    ui.add_space(8.0);
                    ui.label(RichText::new(desc).color(pal.text_secondary));
                    ui.add_space(20.0);
                    if ctrl.dashboard_search.trim().is_empty() {
                        if icons::primary_icon_button(
                            ui,
                            code::PLUS,
                            "New Project",
                            pal.accent_fill,
                            "Open New Project dialog",
                        )
                        .clicked()
                        {
                            ctrl.new_project_form.open = true;
                        }
                    } else if icons::icon_text_button(
                        ui,
                        code::CLOSE,
                        "Clear Search",
                        "Show all projects",
                    )
                    .clicked()
                    {
                        ctrl.dashboard_search.clear();
                    }
                });
            } else {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                    // Reserve scrollbar width + safety slack so rows never clip on the right edge.
                    let avail_w = (ui.available_width() - 16.0).max(CARD_MIN_W);
                    let cols = ((avail_w + CARD_GAP) / (CARD_MIN_W + CARD_GAP))
                        .floor()
                        .max(1.0) as usize;
                    let card_w = ((avail_w - CARD_GAP * (cols.saturating_sub(1)) as f32)
                        / cols as f32)
                        .floor()
                        .clamp(240.0, CARD_MAX_W);
                    // Account for Frame inner_margin (2 * CARD_PAD) + Frame stroke (2 * 1.25px).
                    let inner_w = (card_w - (CARD_PAD + 2.0) * 2.0).floor().max(180.0);

                    for chunk in filtered.chunks(cols) {
                        ui.horizontal_top(|row| {
                            row.spacing_mut().item_spacing.x = CARD_GAP;
                            for p in chunk {
                                let renaming = ctrl
                                    .rename_target
                                    .as_ref()
                                    .is_some_and(|(rid, _)| *rid == p.id);

                                // Hover detection using pre-computed card footprint
                                let thumb_h = (inner_w * 9.0 / 16.0).round();
                                let card_est_h = CARD_PAD * 2.0 + thumb_h + 12.0 + 42.0 + 12.0 + 30.0;
                                let next_rect = Rect::from_min_size(
                                    row.cursor().min,
                                    Vec2::new(card_w, card_est_h),
                                );
                                let hovered = row.rect_contains_pointer(next_rect);

                                let card_fill = if hovered {
                                    pal.bg_hover
                                } else {
                                    pal.bg_elevated
                                };
                                let card_stroke = if hovered {
                                    Stroke::new(1.25, pal.accent)
                                } else {
                                    Stroke::new(0.85, pal.border)
                                };

                                egui::Frame::new()
                                    .fill(card_fill)
                                    .stroke(card_stroke)
                                    .corner_radius(10.0)
                                    .inner_margin(CARD_PAD)
                                    .show(row, |card_ui| {
                                        card_ui.set_min_width(inner_w);
                                        card_ui.set_max_width(inner_w);
                                        card_ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 0.0;

                                            // TOP: 16:9 thumbnail with subtle aspect wireframe & corner badge
                                            let (thumb_rect, thumb_resp) = ui.allocate_exact_size(
                                                Vec2::new(inner_w, thumb_h),
                                                Sense::click(),
                                            );
                                            if thumb_resp.clicked() {
                                                open_id = Some(p.id);
                                            }
                                            let thumb_tex = load_dashboard_thumb(ctrl, ui.ctx(), p);
                                            paint_project_thumbnail(
                                                ui.painter(),
                                                thumb_rect,
                                                p.width,
                                                p.height,
                                                pal,
                                                hovered,
                                                thumb_tex.as_ref(),
                                            );

                                            ui.add_space(12.0);

                                            // MIDDLE: Full-width title (never wraps to 1 letter) + metadata
                                            if renaming {
                                                if let Some((_, draft)) = ctrl.rename_target.as_mut()
                                                {
                                                    ui.horizontal(|ui| {
                                                        ui.add(
                                                            egui::TextEdit::singleline(draft)
                                                                .desired_width((inner_w - 34.0).max(100.0)),
                                                        );
                                                        if icons::icon_button(
                                                            ui,
                                                            code::CHECK,
                                                            13.0,
                                                            "Confirm rename",
                                                        )
                                                        .clicked()
                                                        {
                                                            commit_rename =
                                                                Some((p.id, draft.clone()));
                                                        }
                                                    });
                                                }
                                            } else {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&p.title)
                                                            .strong()
                                                            .size(15.0)
                                                            .color(pal.text_primary),
                                                    )
                                                    .truncate(),
                                                );
                                            }

                                            ui.add_space(4.0);
                                            let mod_label =
                                                format_relative_modified(p.modified_epoch_ms);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "{}×{} · {:.0} fps · {:.1}s · {mod_label}",
                                                        p.width,
                                                        p.height,
                                                        f64::from(p.fphs) / 100.0,
                                                        f64::from(p.duration_ms) / 1000.0,
                                                    ))
                                                    .small()
                                                    .color(pal.text_muted),
                                                )
                                                .truncate(),
                                            );

                                            ui.add_space(12.0);

                                            // Subtle hairline divider above action row
                                            let (div_rect, _) = ui.allocate_exact_size(
                                                Vec2::new(inner_w, 1.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(div_rect, 0.0, pal.border);

                                            ui.add_space(10.0);

                                            // BOTTOM: Strictly bounded action row so buttons never expand card width
                                            let open_w = 78.0;
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(inner_w, 28.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    let mut open_job = egui::text::LayoutJob::default();
                                                    open_job.append(
                                                        &code::FOLDER_OPEN.to_string(),
                                                        0.0,
                                                        egui::TextFormat {
                                                            font_id: egui::FontId::new(
                                                                13.5,
                                                                icons::lucide_family(),
                                                            ),
                                                            color: Color32::WHITE,
                                                            ..Default::default()
                                                        },
                                                    );
                                                    open_job.append(
                                                        "  Open",
                                                        0.0,
                                                        egui::TextFormat {
                                                            font_id: egui::FontId::proportional(12.5),
                                                            color: Color32::WHITE,
                                                            ..Default::default()
                                                        },
                                                    );
                                                    if ui
                                                        .add(
                                                            egui::Button::new(open_job)
                                                                .fill(pal.accent_fill)
                                                                .stroke(Stroke::NONE)
                                                                .min_size(Vec2::new(open_w, 28.0))
                                                                .corner_radius(6.0),
                                                        )
                                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                        .on_hover_text("Open project in editor")
                                                        .clicked()
                                                    {
                                                        open_id = Some(p.id);
                                                    }

                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.spacing_mut().item_spacing.x = 4.0;
                                                            if icons::icon_button(
                                                                ui,
                                                                code::TRASH,
                                                                13.0,
                                                                "Delete project",
                                                            )
                                                            .clicked()
                                                            {
                                                                ctrl.delete_confirm = Some(p.id);
                                                            }
                                                            if icons::icon_button(
                                                                ui,
                                                                code::COPY,
                                                                13.0,
                                                                "Duplicate project",
                                                            )
                                                            .clicked()
                                                            {
                                                                dup_id = Some(p.id);
                                                            }
                                                            if icons::icon_button(
                                                                ui,
                                                                code::PENCIL,
                                                                13.0,
                                                                "Rename project",
                                                            )
                                                            .clicked()
                                                            {
                                                                ctrl.rename_target =
                                                                    Some((p.id, p.title.clone()));
                                                            }
                                                        },
                                                    );
                                                },
                                            );
                                        });
                                    });
                            }
                        });
                        ui.add_space(CARD_GAP);
                    }
                });
            }
        });

    if let Some(id) = open_id {
        ctrl.open_project(id);
    }
    if let Some(id) = dup_id {
        ctrl.duplicate_project(id);
    }
    if let Some((id, title)) = commit_rename {
        ctrl.rename_project(id, title);
        ctrl.rename_target = None;
    }

    if let Some(del_id) = ctrl.delete_confirm {
        egui::Window::new("Delete Project?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                ui.label("This permanently removes the `.dmproj` bundle from disk.");
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Delete").color(Color32::WHITE))
                                .fill(pal.danger_fill)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(76.0, 28.0))
                                .corner_radius(6.0),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        confirm_delete_id = Some(del_id);
                    }
                    if icons::icon_text_button(ui, code::CLOSE, "Cancel", "Keep project").clicked()
                    {
                        ctrl.delete_confirm = None;
                    }
                });
            });
    }
    if let Some(id) = confirm_delete_id {
        ctrl.delete_project(id);
        ctrl.delete_confirm = None;
    }

    if ctrl.new_project_form.open {
        let mut create_now = false;
        let mut close_now = false;
        egui::Window::new("New Project")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                ui.set_min_width(470.0);
                let form = &mut ctrl.new_project_form;

                // Title
                ui.label(RichText::new("Project Title").small().color(pal.text_muted));
                ui.add(
                    egui::TextEdit::singleline(&mut form.title)
                        .desired_width(ui.available_width())
                        .hint_text("Enter composition name..."),
                );
                ui.add_space(12.0);

                // Visual Aspect Ratio Picker
                ui.label(RichText::new("Aspect Ratio").small().color(pal.text_muted));
                ui.add_space(4.0);
                let presets: [(&str, u32, u32, &str); 5] = [
                    ("16:9", 1920, 1080, "1920×1080"),
                    ("9:16", 1080, 1920, "1080×1920"),
                    ("4:5", 1080, 1350, "1080×1350"),
                    ("1:1", 1080, 1080, "1080×1080"),
                    ("4:3", 1440, 1080, "1440×1080"),
                ];
                let tile_gap = 8.0;
                let tile_w = ((ui.available_width() - tile_gap * 4.0) / 5.0).max(74.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tile_gap;
                    for (label, pw, ph, res_txt) in presets {
                        let active = form.width == pw && form.height == ph;
                        let (tile_rect, resp) =
                            ui.allocate_exact_size(Vec2::new(tile_w, 78.0), Sense::click());
                        let fill = if active {
                            pal.accent_soft
                        } else if resp.hovered() {
                            pal.bg_hover
                        } else {
                            pal.bg_deep
                        };
                        let stroke = if active {
                            Stroke::new(1.5, pal.accent)
                        } else if resp.hovered() {
                            Stroke::new(1.0, pal.border)
                        } else {
                            Stroke::new(0.75, pal.border)
                        };
                        let p = ui.painter();
                        p.rect_filled(tile_rect, 8.0, fill);
                        p.rect_stroke(tile_rect, 8.0, stroke, egui::StrokeKind::Inside);

                        // Proportional inner wireframe box
                        let ratio = pw as f32 / ph as f32;
                        let box_max_w = 34.0;
                        let box_max_h = 30.0;
                        let (bw, bh) = if ratio >= box_max_w / box_max_h {
                            (box_max_w, box_max_w / ratio)
                        } else {
                            (box_max_h * ratio, box_max_h)
                        };
                        let icon_rect = Rect::from_center_size(
                            Pos2::new(tile_rect.center().x, tile_rect.top() + 25.0),
                            Vec2::new(bw, bh),
                        );
                        let wire_col = if active { pal.accent } else { pal.text_muted };
                        p.rect_filled(
                            icon_rect,
                            2.5,
                            Color32::from_rgba_unmultiplied(
                                wire_col.r(),
                                wire_col.g(),
                                wire_col.b(),
                                if active { 64 } else { 24 },
                            ),
                        );
                        p.rect_stroke(
                            icon_rect,
                            2.5,
                            Stroke::new(1.2, wire_col),
                            egui::StrokeKind::Inside,
                        );
                        p.text(
                            Pos2::new(tile_rect.center().x, tile_rect.bottom() - 25.0),
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(12.5),
                            if active { Color32::WHITE } else { pal.text_primary },
                        );
                        p.text(
                            Pos2::new(tile_rect.center().x, tile_rect.bottom() - 10.0),
                            egui::Align2::CENTER_CENTER,
                            res_txt,
                            egui::FontId::monospace(11.0),
                            pal.text_secondary,
                        );
                        if resp.clicked() {
                            form.width = pw;
                            form.height = ph;
                        }
                    }
                });

                ui.add_space(12.0);
                egui::Grid::new("new_proj_grid")
                    .num_columns(2)
                    .spacing([18.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Resolution").color(pal.text_muted));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut form.width)
                                    .range(64..=7680)
                                    .suffix(" px"),
                            );
                            ui.label(RichText::new("×").color(pal.text_muted));
                            ui.add(
                                egui::DragValue::new(&mut form.height)
                                    .range(64..=4320)
                                    .suffix(" px"),
                            );
                        });
                        ui.end_row();

                        ui.label(RichText::new("Frame Rate").color(pal.text_muted));
                        ui.horizontal(|ui| {
                            for (label, val) in
                                [("24", 2400), ("29.97", 2997), ("30", 3000), ("60", 6000)]
                            {
                                let active = form.fphs == val;
                                let mut btn = egui::Button::new(
                                    RichText::new(format!("{label} fps")).color(if active {
                                        Color32::WHITE
                                    } else {
                                        pal.text_primary
                                    }),
                                )
                                .corner_radius(6.0);
                                if active {
                                    btn = btn.fill(pal.accent_fill).stroke(Stroke::NONE);
                                }
                                if ui.add(btn).clicked() {
                                    form.fphs = val;
                                }
                            }
                        });
                        ui.end_row();

                        ui.label(RichText::new("Duration").color(pal.text_muted));
                        let mut secs = form.duration_ms as f32 / 1000.0;
                        if ui
                            .add(
                                egui::DragValue::new(&mut secs)
                                    .range(0.5..=600.0)
                                    .speed(0.5)
                                    .suffix(" s"),
                            )
                            .changed()
                        {
                            form.duration_ms = (secs * 1000.0).round() as i32;
                        }
                        ui.end_row();

                        ui.label(RichText::new("Timeline").color(pal.text_muted));
                        ui.checkbox(&mut form.auto_duration, "Auto-fit duration to layers")
                            .on_hover_text("Automatically expands or shrinks timeline duration to match layers (minimum 1.0s).");
                        ui.end_row();

                        ui.label(RichText::new("Background").color(pal.text_muted));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let swatches: [(&str, Color, bool); 4] = [
                                ("Black", Color::rgba(0.0, 0.0, 0.0, 1.0), false),
                                ("White", Color::rgba(1.0, 1.0, 1.0, 1.0), false),
                                ("Gray", Color::rgba(0.32, 0.34, 0.38, 1.0), false),
                                ("Transparent", Color::rgba(0.0, 0.0, 0.0, 0.0), true),
                            ];
                            for (tip, col, is_trans) in swatches {
                                let selected = (form.background.r - col.r).abs() < 0.02
                                    && (form.background.g - col.g).abs() < 0.02
                                    && (form.background.b - col.b).abs() < 0.02
                                    && (form.background.a - col.a).abs() < 0.02;
                                let (sw_rect, sw_resp) =
                                    ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                                if is_trans {
                                    paint_checkerboard(ui.painter(), sw_rect, 6.0);
                                } else {
                                    ui.painter().rect_filled(
                                        sw_rect,
                                        6.0,
                                        Color32::from_rgb(
                                            (col.r * 255.0) as u8,
                                            (col.g * 255.0) as u8,
                                            (col.b * 255.0) as u8,
                                        ),
                                    );
                                }
                                ui.painter().rect_stroke(
                                    sw_rect,
                                    6.0,
                                    if selected {
                                        Stroke::new(2.0, pal.accent)
                                    } else {
                                        Stroke::new(1.0, pal.border)
                                    },
                                    egui::StrokeKind::Inside,
                                );
                                if sw_resp.on_hover_text(tip).clicked() {
                                    form.background = col;
                                }
                            }
                            ui.add_space(4.0);
                            let mut rgba = [
                                (form.background.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                                (form.background.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                                (form.background.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                                (form.background.a.clamp(0.0, 1.0) * 255.0).round() as u8,
                            ];
                            if ui
                                .color_edit_button_srgba_unmultiplied(&mut rgba)
                                .on_hover_text("Custom background color")
                                .changed()
                            {
                                form.background = Color::rgba(
                                    f32::from(rgba[0]) / 255.0,
                                    f32::from(rgba[1]) / 255.0,
                                    f32::from(rgba[2]) / 255.0,
                                    f32::from(rgba[3]) / 255.0,
                                );
                            }
                            ui.label(RichText::new("Custom").small().color(pal.text_muted));
                        });
                        ui.end_row();
                    });

                ui.add_space(16.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if icons::primary_icon_button(
                        ui,
                        code::PLUS,
                        "Create Project",
                        pal.accent_fill,
                        "Create and open editor",
                    )
                    .clicked()
                    {
                        create_now = true;
                    }
                    if icons::icon_text_button(ui, code::CLOSE, "Cancel", "Close dialog").clicked()
                    {
                        close_now = true;
                    }
                });
            });
        if create_now {
            ctrl.create_and_open_project();
        }
        if close_now {
            ctrl.new_project_form.open = false;
        }
    }
}

/// Paints a quiet 16:9 composition preview card with an inner aspect wireframe and corner badge.
fn load_dashboard_thumb(
    ctrl: &mut EditorController,
    ctx: &egui::Context,
    summary: &dm_storage::ProjectSummary,
) -> Option<egui::TextureHandle> {
    let candidate = summary
        .thumbnail_path
        .clone()
        .filter(|p| p.is_file())
        .or_else(|| {
            let fallback = ctrl
                .paths
                .thumbnails_dir
                .join(format!("{}.png", summary.id.simple()));
            fallback.is_file().then_some(fallback)
        })?;
    let mtime = std::fs::metadata(&candidate).and_then(|m| m.modified()).ok();
    if let Some((cached_mtime, handle)) = ctrl.dashboard_thumbs.get(&summary.id) {
        if *cached_mtime == mtime {
            return Some(handle.clone());
        }
    }
    let img = image::open(&candidate).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let color_img = egui::ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        img.as_raw(),
    );
    let handle = ctx.load_texture(
        format!("dash_thumb_{}", summary.id.simple()),
        color_img,
        egui::TextureOptions::LINEAR,
    );
    ctrl.dashboard_thumbs
        .insert(summary.id, (mtime, handle.clone()));
    Some(handle)
}

fn paint_project_thumbnail(
    painter: &egui::Painter,
    rect: Rect,
    comp_w: u32,
    comp_h: u32,
    pal: Palette,
    hovered: bool,
    thumb_tex: Option<&egui::TextureHandle>,
) {
    painter.rect_filled(rect, 8.0, pal.bg_deep);
    let aspect = (comp_w.max(1) as f32) / (comp_h.max(1) as f32);

    if let Some(tex) = thumb_tex {
        // Fit real rendered thumbnail cleanly inside the 16:9 card slot without distortion.
        let max_w = rect.width() - 6.0;
        let max_h = rect.height() - 6.0;
        let (fw, fh) = if aspect >= max_w / max_h {
            (max_w, max_w / aspect)
        } else {
            (max_h * aspect, max_h)
        };
        let img_rect = Rect::from_center_size(rect.center(), Vec2::new(fw, fh));
        painter.image(
            tex.id(),
            img_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        // Fallback scaled aspect wireframe when no thumbnail has been rendered yet.
        let max_fw = rect.width() * 0.56;
        let max_fh = rect.height() * 0.62;
        let (fw, fh) = if aspect >= max_fw / max_fh {
            (max_fw, max_fw / aspect)
        } else {
            (max_fh * aspect, max_fh)
        };
        let frame_rect = Rect::from_center_size(rect.center(), Vec2::new(fw, fh));
        painter.rect_filled(
            frame_rect,
            3.0,
            Color32::from_rgba_unmultiplied(
                pal.accent.r(),
                pal.accent.g(),
                pal.accent.b(),
                if hovered { 34 } else { 18 },
            ),
        );
        painter.rect_stroke(
            frame_rect,
            3.0,
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 155),
            ),
            egui::StrokeKind::Inside,
        );
    }

    painter.rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0, if hovered { pal.accent } else { pal.border }),
        egui::StrokeKind::Inside,
    );

    // Corner aspect badge (real ratio label, readable >= 11px)
    let badge_text = aspect_label(comp_w, comp_h);
    let badge_w = if badge_text.len() > 4 { 60.0 } else { 44.0 };
    let badge_h = 20.0;
    let badge_rect = Rect::from_min_size(
        Pos2::new(rect.right() - badge_w - 8.0, rect.top() + 8.0),
        Vec2::new(badge_w, badge_h),
    );
    painter.rect_filled(badge_rect, 4.0, pal.bg_panel);
    painter.rect_stroke(badge_rect, 4.0, Stroke::new(1.0, pal.border), egui::StrokeKind::Inside);
    painter.text(
        badge_rect.center(),
        egui::Align2::CENTER_CENTER,
        badge_text,
        egui::FontId::monospace(11.0),
        pal.text_primary,
    );
}

fn paint_checkerboard(painter: &egui::Painter, rect: Rect, cell: f32) {
    let dark = Color32::from_rgb(0x32, 0x36, 0x42);
    let light = Color32::from_rgb(0x64, 0x6B, 0x7C);
    let cols = (rect.width() / cell).ceil() as usize;
    let rows = (rect.height() / cell).ceil() as usize;
    for r in 0..rows {
        for c in 0..cols {
            let x0 = rect.left() + c as f32 * cell;
            let y0 = rect.top() + r as f32 * cell;
            let cr = Rect::from_min_max(
                Pos2::new(x0, y0),
                Pos2::new((x0 + cell).min(rect.right()), (y0 + cell).min(rect.bottom())),
            );
            painter.rect_filled(cr, 0.0, if (r + c) % 2 == 0 { light } else { dark });
        }
    }
}

fn aspect_label(w: u32, h: u32) -> &'static str {
    let r = (w.max(1) as f32) / (h.max(1) as f32);
    if (r - 16.0 / 9.0).abs() < 0.08 {
        "16:9"
    } else if (r - 9.0 / 16.0).abs() < 0.08 {
        "9:16"
    } else if (r - 4.0 / 5.0).abs() < 0.05 {
        "4:5"
    } else if (r - 1.0).abs() < 0.08 {
        "1:1"
    } else if (r - 4.0 / 3.0).abs() < 0.08 {
        "4:3"
    } else {
        "CUSTOM"
    }
}

fn format_relative_modified(epoch_ms: i64) -> String {
    if epoch_ms <= 0 {
        return "new".to_string();
    }
    let now = EditorController::now_epoch_ms();
    let diff_s = ((now - epoch_ms) / 1000).max(0);
    if diff_s < 60 {
        "just now".to_string()
    } else if diff_s < 3600 {
        format!("{}m ago", diff_s / 60)
    } else if diff_s < 86_400 {
        format!("{}h ago", diff_s / 3600)
    } else {
        format!("{}d ago", diff_s / 86_400)
    }
}

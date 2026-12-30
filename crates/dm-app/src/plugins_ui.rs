//! Offline-first **Plugin Store & Manager** window for Mosyn Studio.
//!
//! - Zero automatic network calls on startup or when opening the window.
//! - Fetches community catalog only when the user clicks **Refresh Catalog**.
//! - All HTTP requests, SHA-256 verification, and ZIP extraction run on background threads via `mpsc`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use dm_plugins::{
    download_plugin_zip_verified, fetch_catalog, resolve_store_url, scaffold_starter_plugin,
    PluginError, PluginKind, PluginManifest, PluginRegistry, StoreCatalog, StorePluginEntry,
};
use egui::{self, Color32, RichText, Stroke};

use crate::icons::{self, code};
use crate::state::EditorController;
use crate::theme::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PluginsTab {
    #[default]
    Installed,
    Store,
    Developer,
}

pub enum StoreInstallUpdate {
    Progress(f32),
    Done(Result<(PathBuf, PluginManifest), PluginError>),
}

pub struct ActivePluginInstall {
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<StoreInstallUpdate>,
    pub progress: f32,
}

pub struct PluginsUiState {
    pub open: bool,
    pub tab: PluginsTab,
    pub registry: PluginRegistry,
    pub store_search: String,
    pub store_kind_filter: Option<PluginKind>,
    pub catalog: Option<StoreCatalog>,
    pub catalog_loading: bool,
    pub catalog_error: Option<String>,
    pub catalog_rx: Option<Receiver<Result<StoreCatalog, PluginError>>>,
    pub active_installs: HashMap<String, ActivePluginInstall>,
    pub last_message: Option<String>,
    pub last_error: Option<String>,
    pub scaffold_id: String,
    pub scaffold_name: String,
    pub scaffold_author: String,
    pub scaffold_kind: PluginKind,
}

impl Default for PluginsUiState {
    fn default() -> Self {
        Self {
            open: false,
            tab: PluginsTab::Installed,
            registry: PluginRegistry::load_default(),
            store_search: String::new(),
            store_kind_filter: None,
            catalog: None,
            catalog_loading: false,
            catalog_error: None,
            catalog_rx: None,
            active_installs: HashMap::new(),
            last_message: None,
            last_error: None,
            scaffold_id: "com.example.my_plugin".to_string(),
            scaffold_name: "My Plugin".to_string(),
            scaffold_author: String::new(),
            scaffold_kind: PluginKind::Effect,
        }
    }
}

impl PluginsUiState {
    pub fn start_catalog_refresh(&mut self, configured_url: &str) {
        let url = resolve_store_url(Some(configured_url)).to_string();
        let (tx, rx) = mpsc::channel();
        self.catalog_loading = true;
        self.catalog_error = None;
        self.catalog_rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(fetch_catalog(&url));
        });
    }

    pub fn start_store_install(&mut self, entry: &StorePluginEntry) {
        if self.active_installs.contains_key(&entry.id) {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        let url = entry.download_url.clone();
        let sha = entry.sha256.clone();
        let id = entry.id.clone();
        let root = self.registry.root().to_path_buf();
        let (tx, rx) = mpsc::channel();

        self.active_installs.insert(
            id.clone(),
            ActivePluginInstall {
                cancel,
                rx,
                progress: 0.0,
            },
        );
        self.last_error = None;

        thread::spawn(move || {
            let cache_dir = root.join(".downloads");
            let dest_zip = cache_dir.join(format!("{id}.zip"));
            let dl_res = download_plugin_zip_verified(
                &url,
                &sha,
                &dest_zip,
                &cancel_bg,
                |p| {
                    let _ = tx.send(StoreInstallUpdate::Progress(p));
                },
            );
            match dl_res {
                Ok(zip_path) => {
                    let mut temp_reg = PluginRegistry::load(root);
                    let inst = temp_reg.install_from_zip(&zip_path, Some(&sha), "store");
                    let _ = std::fs::remove_file(&zip_path);
                    match inst {
                        Ok(manifest) => {
                            let _ = tx.send(StoreInstallUpdate::Done(Ok((zip_path, manifest))));
                        }
                        Err(e) => {
                            let _ = tx.send(StoreInstallUpdate::Done(Err(e)));
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(StoreInstallUpdate::Done(Err(e)));
                }
            }
        });
    }

    fn poll_background(&mut self, ctx: &egui::Context) -> bool {
        let mut need_effect_reload = false;
        if let Some(rx) = &self.catalog_rx {
            if let Ok(res) = rx.try_recv() {
                self.catalog_loading = false;
                self.catalog_rx = None;
                match res {
                    Ok(cat) => {
                        self.last_message = Some(format!(
                            "Loaded catalog ({} plugin(s))",
                            cat.plugins.len()
                        ));
                        self.catalog = Some(cat);
                        self.catalog_error = None;
                    }
                    Err(e) => {
                        self.catalog_error = Some(e.to_string());
                    }
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }

        let mut finished = Vec::new();
        for (id, active) in &mut self.active_installs {
            while let Ok(update) = active.rx.try_recv() {
                match update {
                    StoreInstallUpdate::Progress(p) => {
                        active.progress = p;
                    }
                    StoreInstallUpdate::Done(res) => {
                        finished.push((id.clone(), res));
                    }
                }
            }
        }
        if !self.active_installs.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        for (id, res) in finished {
            self.active_installs.remove(&id);
            match res {
                Ok((_, manifest)) => {
                    self.registry.scan();
                    self.last_message = Some(format!(
                        "Installed '{}' v{} from store",
                        manifest.name, manifest.version
                    ));
                    if manifest.kind == PluginKind::Effect {
                        need_effect_reload = true;
                    }
                }
                Err(PluginError::Cancelled) => {
                    self.last_message = Some(format!("Cancelled download for '{id}'"));
                }
                Err(e) => {
                    self.last_error = Some(format!("Failed to install '{id}': {e}"));
                }
            }
        }
        need_effect_reload
    }
}

/// Renders the **Plugin Store & Manager** floating modal window.
pub fn show_plugins_window(ctrl: &mut EditorController, ctx: &egui::Context) {
    if !ctrl.plugins.open {
        return;
    }

    let reload_effects = ctrl.plugins.poll_background(ctx);
    if reload_effects {
        ctrl.reload_effect_plugins();
    }

    let pal = Palette::for_theme(ctrl.config.theme);
    let mut open = ctrl.plugins.open;
    let mut trigger_reload_effects = false;

    egui::Window::new("Plugin Store & Manager")
        .open(&mut open)
        .default_size([760.0, 520.0])
        .min_size([560.0, 380.0])
        .resizable(true)
        .collapsible(false)
        .show(ctx, |ui| {
            // Tab strip
            ui.horizontal(|ui| {
                ui.selectable_value(&mut ctrl.plugins.tab, PluginsTab::Installed, "Installed");
                ui.selectable_value(&mut ctrl.plugins.tab, PluginsTab::Store, "Plugin Store");
                ui.selectable_value(&mut ctrl.plugins.tab, PluginsTab::Developer, "Developer");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("API v{}", dm_plugins::PLUGIN_API_VERSION))
                            .small()
                            .color(pal.text_muted),
                    );
                });
            });
            ui.separator();

            if let Some(msg) = ctrl.plugins.last_message.clone() {
                egui::Frame::new()
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(0.75, pal.border))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(msg).small().color(pal.text_primary));
                            if ui.small_button("Dismiss").clicked() {
                                ctrl.plugins.last_message = None;
                            }
                        });
                    });
                ui.add_space(6.0);
            }
            if let Some(err) = ctrl.plugins.last_error.clone() {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(180, 48, 48, 40))
                    .stroke(Stroke::new(0.75, Color32::from_rgb(220, 80, 80)))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(err)
                                    .small()
                                    .color(Color32::from_rgb(255, 190, 190)),
                            );
                            if ui.small_button("Dismiss").clicked() {
                                ctrl.plugins.last_error = None;
                            }
                        });
                    });
                ui.add_space(6.0);
            }

            match ctrl.plugins.tab {
                PluginsTab::Installed => {
                    trigger_reload_effects |= show_installed_tab(ctrl, ui, &pal);
                }
                PluginsTab::Store => {
                    show_store_tab(ctrl, ui, &pal);
                }
                PluginsTab::Developer => {
                    trigger_reload_effects |= show_developer_tab(ctrl, ui, &pal);
                }
            }
        });

    ctrl.plugins.open = open;
    if trigger_reload_effects {
        ctrl.reload_effect_plugins();
    }
}

fn show_installed_tab(
    ctrl: &mut EditorController,
    ui: &mut egui::Ui,
    pal: &Palette,
) -> bool {
    let mut reload_effects = false;

    ui.horizontal(|ui| {
        if icons::icon_text_button(
            ui,
            code::UPLOAD,
            "Install ZIP...",
            "Install a plugin from a .zip or .mosynplugin archive",
        )
        .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Mosyn Plugin Archive", &["zip", "mosynplugin"])
                .pick_file()
            {
                match ctrl.plugins.registry.install_from_zip(&path, None, "local_zip") {
                    Ok(m) => {
                        ctrl.plugins.last_message =
                            Some(format!("Installed '{}' v{}", m.name, m.version));
                        ctrl.plugins.last_error = None;
                        if m.kind == PluginKind::Effect {
                            reload_effects = true;
                        }
                    }
                    Err(e) => {
                        ctrl.plugins.last_error = Some(format!("ZIP install failed: {e}"));
                    }
                }
            }
        }
        if icons::icon_text_button(
            ui,
            code::FOLDER_OPEN,
            "Install Folder...",
            "Install a plugin directly from a local folder with mosyn-plugin.toml",
        )
        .clicked()
        {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                match ctrl.plugins.registry.install_from_dir(&dir) {
                    Ok(m) => {
                        ctrl.plugins.last_message =
                            Some(format!("Installed '{}' v{} from folder", m.name, m.version));
                        ctrl.plugins.last_error = None;
                        if m.kind == PluginKind::Effect {
                            reload_effects = true;
                        }
                    }
                    Err(e) => {
                        ctrl.plugins.last_error = Some(format!("Folder install failed: {e}"));
                    }
                }
            }
        }
        if icons::icon_button(ui, code::REFRESH_CW, 14.0, "Rescan installed plugins").clicked() {
            ctrl.plugins.registry.scan();
            reload_effects = true;
        }
    });
    ui.add_space(8.0);

    let list = ctrl.plugins.registry.installed().to_vec();
    if list.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.label(icons::glyph_colored(code::BOX, 28.0, pal.text_muted));
            ui.add_space(8.0);
            ui.label(RichText::new("No plugins installed yet").strong().size(15.0));
            ui.label(
                RichText::new(
                    "Browse the Plugin Store or install a local .zip / folder containing mosyn-plugin.toml.",
                )
                .color(pal.text_secondary),
            );
        });
        return reload_effects;
    }

    let mut toggle_action: Option<(String, bool, PluginKind)> = None;
    let mut uninstall_action: Option<(String, PluginKind)> = None;
    let mut open_dir_action: Option<PathBuf> = None;

    egui::ScrollArea::vertical().id_salt("plugins_installed_scroll").show(ui, |ui| {
        for p in &list {
            egui::Frame::new()
                .fill(pal.bg_panel)
                .stroke(Stroke::new(0.75, pal.border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&p.manifest.name)
                                        .strong()
                                        .size(14.0)
                                        .color(pal.text_primary),
                                );
                                ui.label(
                                    RichText::new(format!("v{}", p.manifest.version))
                                        .small()
                                        .color(pal.text_muted),
                                );
                                badge_pill(ui, p.manifest.kind.label(), pal);
                            });
                            ui.label(
                                RichText::new(&p.manifest.description)
                                    .size(12.0)
                                    .color(pal.text_secondary),
                            );
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · by {} · {}",
                                        p.manifest.id, p.manifest.author, p.source
                                    ))
                                    .small()
                                    .color(pal.text_muted),
                                );
                                for perm in &p.manifest.permissions {
                                    badge_pill(ui, perm.label(), pal);
                                }
                            });
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Uninstall").color(Color32::WHITE).size(12.0),
                                    )
                                    .fill(pal.danger_fill)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(5.0),
                                )
                                .clicked()
                            {
                                uninstall_action = Some((p.manifest.id.clone(), p.manifest.kind));
                            }
                            if icons::icon_button(ui, code::FOLDER_OPEN, 13.5, "Open plugin folder")
                                .clicked()
                            {
                                open_dir_action = Some(p.install_dir.clone());
                            }
                            let toggle_label = if p.enabled { "Disable" } else { "Enable" };
                            if ui.button(toggle_label).clicked() {
                                toggle_action =
                                    Some((p.manifest.id.clone(), !p.enabled, p.manifest.kind));
                            }
                        });
                    });
                });
            ui.add_space(6.0);
        }
    });

    if let Some((id, next_enabled, kind)) = toggle_action {
        match ctrl.plugins.registry.set_enabled(&id, next_enabled) {
            Ok(()) => {
                ctrl.plugins.last_message = Some(format!(
                    "{} '{id}'",
                    if next_enabled { "Enabled" } else { "Disabled" }
                ));
                if kind == PluginKind::Effect {
                    reload_effects = true;
                }
            }
            Err(e) => ctrl.plugins.last_error = Some(e.to_string()),
        }
    }
    if let Some((id, kind)) = uninstall_action {
        match ctrl.plugins.registry.uninstall(&id) {
            Ok(()) => {
                ctrl.plugins.last_message = Some(format!("Uninstalled '{id}'"));
                if kind == PluginKind::Effect {
                    reload_effects = true;
                }
            }
            Err(e) => ctrl.plugins.last_error = Some(e.to_string()),
        }
    }
    if let Some(dir) = open_dir_action {
        open_os_folder(&dir);
    }

    reload_effects
}

fn show_store_tab(ctrl: &mut EditorController, ui: &mut egui::Ui, pal: &Palette) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut ctrl.plugins.store_search)
                .hint_text("Search store plugins...")
                .desired_width(220.0),
        );
        let refresh_enabled = !ctrl.plugins.catalog_loading;
        ui.add_enabled_ui(refresh_enabled, |ui| {
            if icons::primary_icon_button(
                ui,
                code::REFRESH_CW,
                if ctrl.plugins.catalog_loading {
                    "Loading..."
                } else {
                    "Refresh Catalog"
                },
                pal.accent_fill,
                "Fetch plugin catalog JSON (offline-first, only fetches on click)",
            )
            .clicked()
            {
                let url = ctrl.config.plugin_store_url.clone();
                ctrl.plugins.start_catalog_refresh(&url);
            }
        });
        if icons::icon_text_button(
            ui,
            code::FOLDER_OPEN,
            "Load Local Catalog...",
            "Load a local registry.json catalog file for offline testing",
        )
        .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Plugin Catalog JSON", &["json"])
                .pick_file()
            {
                match dm_plugins::StoreCatalog::load_from_file(&path) {
                    Ok(cat) => {
                        ctrl.plugins.last_message = Some(format!(
                            "Loaded local catalog ({} plugin(s))",
                            cat.plugins.len()
                        ));
                        ctrl.plugins.catalog = Some(cat);
                        ctrl.plugins.catalog_error = None;
                    }
                    Err(e) => {
                        ctrl.plugins.catalog_error = Some(e.to_string());
                    }
                }
            }
        }
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut ctrl.plugins.store_kind_filter, None, "All");
        for kind in PluginKind::ALL {
            ui.selectable_value(
                &mut ctrl.plugins.store_kind_filter,
                Some(kind),
                kind.short_label(),
            );
        }
    });
    ui.add_space(6.0);

    if let Some(err) = &ctrl.plugins.catalog_error {
        ui.label(
            RichText::new(format!("Catalog error: {err}"))
                .color(Color32::from_rgb(240, 110, 110))
                .small(),
        );
        ui.add_space(6.0);
    }

    if ctrl.plugins.catalog_loading {
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.spinner();
            ui.label("Fetching plugin registry...");
        });
        return;
    }

    let Some(cat) = ctrl.plugins.catalog.clone() else {
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.label(icons::glyph_colored(code::SEARCH, 26.0, pal.text_muted));
            ui.add_space(8.0);
            ui.label(RichText::new("Offline-first Plugin Store").strong().size(15.0));
            ui.label(
                RichText::new(
                    "No automatic network request was made. Click Refresh Catalog or load a local registry.json.",
                )
                .color(pal.text_secondary),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Registry: {}",
                    resolve_store_url(Some(&ctrl.config.plugin_store_url))
                ))
                .small()
                .color(pal.text_muted),
            );
        });
        return;
    };

    let matches: Vec<StorePluginEntry> = cat
        .search(&ctrl.plugins.store_search, ctrl.plugins.store_kind_filter)
        .into_iter()
        .cloned()
        .collect();

    if matches.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.label(RichText::new("No plugins available in this catalog view").strong());
            ui.label(
                RichText::new(
                    "Contributors can submit plugins by opening a PR to plugins/registry.json.",
                )
                .color(pal.text_secondary),
            );
        });
        return;
    }

    let mut install_entry: Option<StorePluginEntry> = None;
    let mut cancel_id: Option<String> = None;

    egui::ScrollArea::vertical().id_salt("plugins_store_scroll").show(ui, |ui| {
        for entry in &matches {
            let installed_ver = ctrl
                .plugins
                .registry
                .get(&entry.id)
                .map(|p| p.manifest.version.clone());
            let active = ctrl.plugins.active_installs.get(&entry.id);

            egui::Frame::new()
                .fill(pal.bg_panel)
                .stroke(Stroke::new(0.75, pal.border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&entry.name)
                                        .strong()
                                        .size(14.0)
                                        .color(pal.text_primary),
                                );
                                ui.label(
                                    RichText::new(format!("v{}", entry.version))
                                        .small()
                                        .color(pal.text_muted),
                                );
                                badge_pill(ui, entry.kind.label(), pal);
                                if entry.verified {
                                    badge_pill(ui, "Verified", pal);
                                }
                            });
                            ui.label(
                                RichText::new(&entry.description)
                                    .size(12.0)
                                    .color(pal.text_secondary),
                            );
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · by {} · {}",
                                        entry.id, entry.author, entry.license
                                    ))
                                    .small()
                                    .color(pal.text_muted),
                                );
                                for perm in &entry.permissions {
                                    badge_pill(ui, perm.label(), pal);
                                }
                            });
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(act) = active {
                                if ui.button("Cancel").clicked() {
                                    cancel_id = Some(entry.id.clone());
                                }
                                ui.label(
                                    RichText::new(format!("{}%", (act.progress * 100.0).round() as u32))
                                        .small()
                                        .color(pal.text_secondary),
                                );
                            } else if installed_ver.as_deref() == Some(entry.version.as_str()) {
                                ui.label(
                                    RichText::new("Installed")
                                        .small()
                                        .color(pal.text_muted),
                                );
                            } else {
                                let label = if installed_ver.is_some() {
                                    "Update"
                                } else {
                                    "Install"
                                };
                                if icons::primary_icon_button(
                                    ui,
                                    code::DOWNLOAD,
                                    label,
                                    pal.accent_fill,
                                    "Download, verify SHA-256, and install plugin",
                                )
                                .clicked()
                                {
                                    install_entry = Some(entry.clone());
                                }
                            }
                        });
                    });
                });
            ui.add_space(6.0);
        }
    });

    if let Some(id) = cancel_id {
        if let Some(act) = ctrl.plugins.active_installs.get(&id) {
            act.cancel.store(true, Ordering::Relaxed);
        }
    }
    if let Some(entry) = install_entry {
        ctrl.plugins.start_store_install(&entry);
    }
}

fn show_developer_tab(
    ctrl: &mut EditorController,
    ui: &mut egui::Ui,
    pal: &Palette,
) -> bool {
    let mut reload_effects = false;

    ui.strong("Plugin Storage Location");
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(ctrl.plugins.registry.root().display().to_string())
                .small()
                .color(pal.text_secondary),
        );
        if icons::icon_text_button(
            ui,
            code::FOLDER_OPEN,
            "Open Plugins Folder",
            "Open local plugins directory in file manager",
        )
        .clicked()
        {
            open_os_folder(ctrl.plugins.registry.root());
        }
    });
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.strong("Custom Store Registry URL:");
        let resp = ui.add(
            egui::TextEdit::singleline(&mut ctrl.config.plugin_store_url)
                .hint_text(dm_plugins::DEFAULT_PLUGIN_STORE_URL)
                .desired_width(360.0),
        );
        if resp.changed() {
            ctrl.save_config();
        }
        if !ctrl.config.plugin_store_url.is_empty() && ui.button("Reset").clicked() {
            ctrl.config.plugin_store_url.clear();
            ctrl.save_config();
        }
    });

    ui.separator();
    ui.strong("Scaffold Starter Plugin");
    ui.label(
        RichText::new(
            "Generate a valid mosyn-plugin.toml template (and sample WGSL shader for Effect packs) to start contributing.",
        )
        .small()
        .color(pal.text_secondary),
    );
    ui.add_space(6.0);

    egui::Grid::new("plugin_scaffold_grid")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            ui.label("Plugin ID");
            ui.add(
                egui::TextEdit::singleline(&mut ctrl.plugins.scaffold_id)
                    .hint_text("com.yourname.plugin_name")
                    .desired_width(260.0),
            );
            ui.end_row();

            ui.label("Display Name");
            ui.add(
                egui::TextEdit::singleline(&mut ctrl.plugins.scaffold_name)
                    .desired_width(260.0),
            );
            ui.end_row();

            ui.label("Author");
            ui.add(
                egui::TextEdit::singleline(&mut ctrl.plugins.scaffold_author)
                    .hint_text("Your Name or GitHub handle")
                    .desired_width(260.0),
            );
            ui.end_row();

            ui.label("Kind");
            egui::ComboBox::from_id_salt("plugin_scaffold_kind")
                .selected_text(ctrl.plugins.scaffold_kind.label())
                .show_ui(ui, |ui| {
                    for kind in PluginKind::ALL {
                        ui.selectable_value(&mut ctrl.plugins.scaffold_kind, kind, kind.label());
                    }
                });
            ui.end_row();
        });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if icons::primary_icon_button(
            ui,
            code::PLUS,
            "Create Starter Plugin...",
            pal.accent_fill,
            "Pick an output folder to generate starter plugin files",
        )
        .clicked()
        {
            let author = if ctrl.plugins.scaffold_author.trim().is_empty() {
                "Community Contributor"
            } else {
                ctrl.plugins.scaffold_author.trim()
            };
            if let Some(parent) = rfd::FileDialog::new().pick_folder() {
                let target = parent.join(ctrl.plugins.scaffold_id.trim());
                match scaffold_starter_plugin(
                    &target,
                    ctrl.plugins.scaffold_id.trim(),
                    ctrl.plugins.scaffold_name.trim(),
                    author,
                    ctrl.plugins.scaffold_kind,
                ) {
                    Ok(()) => {
                        ctrl.plugins.last_message =
                            Some(format!("Created starter plugin at {}", target.display()));
                        ctrl.plugins.last_error = None;
                        open_os_folder(&target);
                    }
                    Err(e) => {
                        ctrl.plugins.last_error = Some(format!("Scaffold failed: {e}"));
                    }
                }
            }
        }
        if icons::icon_text_button(
            ui,
            code::REFRESH_CW,
            "Reload Effect Plugins",
            "Re-merge enabled Effect plugin shaders into EffectRegistry",
        )
        .clicked()
        {
            reload_effects = true;
        }
    });

    ui.add_space(10.0);
    ui.label(
        RichText::new("Full contributor guide: docs/PLUGIN_STANDARD.md | Submit PRs to plugins/registry.json")
            .small()
            .color(pal.text_muted),
    );

    reload_effects
}

fn badge_pill(ui: &mut egui::Ui, label: &str, pal: &Palette) {
    egui::Frame::new()
        .fill(pal.bg_elevated)
        .stroke(Stroke::new(0.75, pal.border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(label).small().color(pal.text_secondary));
        });
}

fn open_os_folder(dir: &std::path::Path) {
    #[cfg(target_os = "windows")]
    let _ = dm_media::hidden_command("explorer").arg(dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = dm_media::hidden_command("open").arg(dir).spawn();
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let _ = dm_media::hidden_command("xdg-open").arg(dir).spawn();
}

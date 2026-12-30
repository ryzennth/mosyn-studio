//! Offline-first **Stock Media Browser** (Pexels BYOK API).
//!
//! - Zero automatic network calls on startup or when opening the window.
//! - Fetches only when the user clicks Search, presses Enter, or navigates pages.
//! - All HTTP requests, thumbnail decodes, and downloads run on background threads via `mpsc`
//!   so the `egui` UI never freezes.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use dm_media::{
    cached_item_path, download_to_cache_atomic, fetch_bytes, resolve_pexels_cache_dir,
    search_pexels, PexelsError, PexelsItem, PexelsMediaKind, PexelsSearchResult,
    PEXELS_DEFAULT_PER_PAGE,
};
use egui::{self, Color32, ColorImage, RichText, Stroke, TextureHandle, TextureOptions, Vec2};

use crate::icons::{self, code};
use crate::state::EditorController;
use crate::theme::{radius, Palette};

type ItemKey = (PexelsMediaKind, u64);

pub enum DownloadUpdate {
    Progress(f32),
    Done(Result<PathBuf, PexelsError>),
}

pub struct ActiveDownload {
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<DownloadUpdate>,
    pub progress: f32,
    pub add_when_done: bool,
}

pub struct StockMediaState {
    pub kind: PexelsMediaKind,
    pub query: String,
    pub page: u32,
    pub results: Option<PexelsSearchResult>,
    pub last_error: Option<String>,
    pub is_searching: bool,
    pub search_rx: Option<Receiver<Result<PexelsSearchResult, PexelsError>>>,
    pub thumb_tx: Sender<(ItemKey, Vec<u8>)>,
    pub thumb_rx: Receiver<(ItemKey, Vec<u8>)>,
    pub thumbs: HashMap<ItemKey, TextureHandle>,
    pub requested_thumbs: HashSet<ItemKey>,
    pub downloads: HashMap<ItemKey, ActiveDownload>,
    pub cache_dir: PathBuf,
    pub show_api_key: bool,
    pub api_key_just_saved: bool,
}

impl Default for StockMediaState {
    fn default() -> Self {
        let (thumb_tx, thumb_rx) = mpsc::channel();
        let cache_dir = resolve_pexels_cache_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("Mosyn").join("media_cache").join("pexels"));
        Self {
            kind: PexelsMediaKind::Photos,
            query: String::new(),
            page: 1,
            results: None,
            last_error: None,
            is_searching: false,
            search_rx: None,
            thumb_tx,
            thumb_rx,
            thumbs: HashMap::new(),
            requested_thumbs: HashSet::new(),
            downloads: HashMap::new(),
            cache_dir,
            show_api_key: false,
            api_key_just_saved: false,
        }
    }
}

impl StockMediaState {
    pub fn start_search(&mut self, api_key: &str, page: u32) {
        let key = api_key.trim().to_string();
        if key.is_empty() {
            self.last_error = Some(PexelsError::MissingApiKey.to_string());
            return;
        }
        let query = self.query.trim().to_string();
        if query.is_empty() {
            self.last_error = Some("Enter a search keyword first.".to_string());
            return;
        }

        let kind = self.kind;
        let target_page = page.max(1);
        self.page = target_page;
        self.is_searching = true;
        self.last_error = None;

        let (tx, rx) = mpsc::channel();
        self.search_rx = Some(rx);
        thread::spawn(move || {
            let res = search_pexels(&key, kind, &query, target_page, PEXELS_DEFAULT_PER_PAGE);
            let _ = tx.send(res);
        });
    }

    pub fn request_thumbnail(&mut self, item: &PexelsItem) {
        let key = (item.kind, item.id);
        if item.thumbnail_url.trim().is_empty()
            || self.thumbs.contains_key(&key)
            || !self.requested_thumbs.insert(key)
        {
            return;
        }
        let url = item.thumbnail_url.clone();
        let tx = self.thumb_tx.clone();
        thread::spawn(move || {
            if let Ok(bytes) = fetch_bytes(&url, 4 * 1024 * 1024) {
                let _ = tx.send((key, bytes));
            }
        });
    }

    pub fn start_download(&mut self, item: &PexelsItem, add_when_done: bool) {
        let key = (item.kind, item.id);
        if self.downloads.contains_key(&key) {
            if let Some(dl) = self.downloads.get_mut(&key) {
                dl.add_when_done |= add_when_done;
            }
            return;
        }
        let dest = cached_item_path(&self.cache_dir, item);
        let url = item.download_url.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.downloads.insert(
            key,
            ActiveDownload {
                cancel,
                rx,
                progress: 0.0,
                add_when_done,
            },
        );
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = download_to_cache_atomic(&url, &dest, &cancel_bg, |p| {
                let _ = tx_prog.send(DownloadUpdate::Progress(p));
            });
            let _ = tx.send(DownloadUpdate::Done(res));
        });
    }

    pub fn poll_background(&mut self, ctx: &egui::Context) -> (Vec<PathBuf>, Option<String>) {
        let mut to_import = Vec::new();
        let mut status_toast = None;

        // 1. Search result
        if let Some(rx) = &self.search_rx {
            if let Ok(res) = rx.try_recv() {
                self.is_searching = false;
                self.search_rx = None;
                match res {
                    Ok(search_res) => {
                        self.page = search_res.page;
                        self.last_error = None;
                        self.results = Some(search_res);
                    }
                    Err(e) => {
                        self.last_error = Some(e.to_string());
                    }
                }
            } else {
                ctx.request_repaint();
            }
        }

        // 2. Thumbnails
        while let Ok((key, bytes)) = self.thumb_rx.try_recv() {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                let tex = ctx.load_texture(
                    format!("pexels_thumb_{:?}_{}", key.0, key.1),
                    color_img,
                    TextureOptions::LINEAR,
                );
                self.thumbs.insert(key, tex);
            }
        }

        // 3. Active downloads
        let mut finished = Vec::new();
        for (key, dl) in &mut self.downloads {
            while let Ok(evt) = dl.rx.try_recv() {
                match evt {
                    DownloadUpdate::Progress(p) => dl.progress = p,
                    DownloadUpdate::Done(res) => {
                        finished.push((*key, dl.add_when_done, res));
                        break;
                    }
                }
            }
        }
        if !self.downloads.is_empty() {
            ctx.request_repaint();
        }
        for (key, add_when_done, res) in finished {
            self.downloads.remove(&key);
            match res {
                Ok(path) => {
                    if add_when_done {
                        to_import.push(path);
                    } else {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "media".to_string());
                        status_toast = Some(format!("Cached Pexels media: {name}"));
                    }
                }
                Err(PexelsError::Cancelled) => {
                    status_toast = Some("Pexels download cancelled.".to_string());
                }
                Err(e) => {
                    self.last_error = Some(e.to_string());
                    status_toast = Some(format!("Download failed: {e}"));
                }
            }
        }

        (to_import, status_toast)
    }
}

/// Floating **Stock Media (Pexels)** browser window, closable via `Esc`.
pub fn show_stock_media_window(ctrl: &mut EditorController, ctx: &egui::Context) {
    // Always poll in-flight downloads even if the user closes the window temporarily.
    let (to_import, toast) = ctrl.stock_media.poll_background(ctx);
    for path in to_import {
        ctrl.import_media_path(&path);
    }
    if let Some(msg) = toast {
        ctrl.status_message = msg;
    }

    if !ctrl.stock_media_open {
        return;
    }

    let pal = Palette::for_theme(ctrl.config.theme);
    let has_key = !ctrl.config.pexels_api_key.trim().is_empty();
    let mut close_now = false;
    let mut open_settings = false;
    let mut trigger_search: Option<u32> = None;
    let mut import_paths: Vec<PathBuf> = Vec::new();
    let mut start_downloads: Vec<(PexelsItem, bool)> = Vec::new();
    let mut cancel_keys: Vec<ItemKey> = Vec::new();

    egui::Window::new("Stock Media (Pexels)")
        .collapsible(false)
        .resizable(true)
        .default_size([740.0, 560.0])
        .min_size([540.0, 420.0])
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            // 1. Controls bar: Photos/Videos toggle + Search input + Search button
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for kind in [PexelsMediaKind::Photos, PexelsMediaKind::Videos] {
                    let selected = ctrl.stock_media.kind == kind;
                    let icon = if kind == PexelsMediaKind::Photos {
                        code::IMAGE
                    } else {
                        code::VIDEO
                    };
                    let mut job = egui::text::LayoutJob::default();
                    let fg = if selected {
                        Color32::WHITE
                    } else {
                        pal.text_secondary
                    };
                    job.append(
                        &icon.to_string(),
                        0.0,
                        egui::TextFormat {
                            font_id: egui::FontId::new(13.0, icons::lucide_family()),
                            color: fg,
                            ..Default::default()
                        },
                    );
                    job.append(
                        &format!(" {}", kind.label()),
                        0.0,
                        egui::TextFormat {
                            font_id: egui::FontId::proportional(12.5),
                            color: fg,
                            ..Default::default()
                        },
                    );
                    let mut btn = egui::Button::new(job)
                        .min_size(Vec2::new(78.0, 28.0))
                        .corner_radius(radius::CONTROL);
                    if selected {
                        btn = btn.fill(pal.accent_fill).stroke(Stroke::NONE);
                    }
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !selected
                    {
                        ctrl.stock_media.kind = kind;
                        ctrl.stock_media.results = None;
                        ctrl.stock_media.page = 1;
                        ctrl.stock_media.last_error = None;
                    }
                }

                ui.add_space(4.0);
                let search_w = (ui.available_width() - 108.0).max(160.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut ctrl.stock_media.query)
                        .hint_text("Search Pexels (e.g. sunset, neon, city)...")
                        .desired_width(search_w),
                );
                let enter_pressed =
                    edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let can_search = has_key && !ctrl.stock_media.is_searching;
                if ui
                    .add_enabled(
                        can_search,
                        egui::Button::new(
                            RichText::new(if ctrl.stock_media.is_searching {
                                "Searching..."
                            } else {
                                "Search"
                            })
                            .color(Color32::WHITE),
                        )
                        .fill(pal.accent_fill)
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(88.0, 28.0))
                        .corner_radius(radius::CONTROL),
                    )
                    .clicked()
                    || (enter_pressed && can_search)
                {
                    trigger_search = Some(1);
                }
            });

            if let Some(err) = &ctrl.stock_media.last_error {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(pal.danger_fill.gamma_multiply(0.18))
                    .stroke(Stroke::new(1.0, pal.danger))
                    .corner_radius(radius::CONTROL)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.colored_label(pal.danger, err);
                    });
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // 2. Main content area (empty state, loading, or responsive grid)
            let body_h = (ui.available_height() - 52.0).max(180.0);
            egui::ScrollArea::vertical()
                .max_height(body_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if !has_key {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(icons::glyph_colored(code::HARD_DRIVE, 28.0, pal.text_muted));
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Pexels API Key Not Configured")
                                    .strong()
                                    .size(15.0)
                                    .color(pal.text_primary),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Offline-first mode: Mosyn Studio never connects to the internet automatically.")
                                    .color(pal.text_secondary),
                            );
                            ui.label(
                                RichText::new("Get a free API key and paste it into Settings to search stock photos and videos.")
                                    .color(pal.text_secondary),
                            );
                            ui.add_space(6.0);
                            ui.hyperlink_to(
                                "https://www.pexels.com/api/",
                                "https://www.pexels.com/api/",
                            );
                            ui.add_space(10.0);
                            if icons::primary_icon_button(
                                ui,
                                code::SETTINGS,
                                "Open Settings",
                                pal.accent_fill,
                                "Configure your Pexels API key",
                            )
                            .clicked()
                            {
                                open_settings = true;
                            }
                        });
                        return;
                    }

                    if ctrl.stock_media.is_searching && ctrl.stock_media.results.is_none() {
                        ui.add_space(48.0);
                        ui.vertical_centered(|ui| {
                            ui.spinner();
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Searching Pexels...").color(pal.text_secondary),
                            );
                        });
                        return;
                    }

                    let Some(res) = ctrl.stock_media.results.clone() else {
                        ui.add_space(48.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Enter a keyword and press Search to browse Pexels.")
                                    .color(pal.text_muted),
                            );
                            ui.label(
                                RichText::new("Videos automatically select HD 720p-1080p MP4 files to keep playback smooth.")
                                    .small()
                                    .color(pal.text_muted),
                            );
                        });
                        return;
                    };

                    if res.items.is_empty() {
                        ui.add_space(48.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("No matching results found on Pexels.")
                                    .color(pal.text_muted),
                            );
                        });
                        return;
                    }

                    let gap = 10.0;
                    let avail = ui.available_width();
                    let cols = if avail >= 660.0 { 3 } else { 2 };
                    let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).max(180.0);

                    for chunk in res.items.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for item in chunk {
                                ctrl.stock_media.request_thumbnail(item);
                                let key = (item.kind, item.id);
                                let cache_path =
                                    cached_item_path(&ctrl.stock_media.cache_dir, item);
                                let is_cached = cache_path.is_file();
                                let active_dl = ctrl.stock_media.downloads.get(&key);

                                egui::Frame::new()
                                    .fill(pal.bg_input)
                                    .stroke(Stroke::new(1.0, pal.border))
                                    .corner_radius(radius::CARD)
                                    .inner_margin(8.0)
                                    .show(ui, |ui| {
                                        ui.set_width(card_w - 18.0);
                                        let thumb_h = ((card_w - 18.0) * 0.58).round();

                                        // Thumbnail preview
                                        if let Some(tex) = ctrl.stock_media.thumbs.get(&key) {
                                            ui.add(
                                                egui::Image::new((
                                                    tex.id(),
                                                    Vec2::new(card_w - 18.0, thumb_h),
                                                ))
                                                .corner_radius(4.0),
                                            );
                                        } else {
                                            let (rect, _) = ui.allocate_exact_size(
                                                Vec2::new(card_w - 18.0, thumb_h),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().rect_filled(rect, 4.0, pal.bg_deep);
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                if item.kind == PexelsMediaKind::Photos {
                                                    code::IMAGE.to_string()
                                                } else {
                                                    code::VIDEO.to_string()
                                                },
                                                egui::FontId::new(20.0, icons::lucide_family()),
                                                pal.text_muted,
                                            );
                                        }

                                        ui.add_space(4.0);
                                        // Title & creator attribution
                                        let short_title: String =
                                            item.title.chars().take(28).collect();
                                        ui.label(
                                            RichText::new(short_title)
                                                .strong()
                                                .size(11.5)
                                                .color(pal.text_primary),
                                        );
                                        let meta = if let Some(dur) = item.duration_sec {
                                            format!(
                                                "{}x{} | {}s | {}",
                                                item.width, item.height, dur, item.creator
                                            )
                                        } else {
                                            format!(
                                                "{}x{} | {}",
                                                item.width, item.height, item.creator
                                            )
                                        };
                                        ui.label(
                                            RichText::new(meta)
                                                .small()
                                                .color(pal.text_secondary),
                                        );

                                        ui.add_space(4.0);
                                        // Status badge
                                        if let Some(dl) = active_dl {
                                            let label = if dl.progress >= 0.0 {
                                                format!(
                                                    "Downloading {}%",
                                                    (dl.progress * 100.0).round() as u32
                                                )
                                            } else {
                                                "Downloading...".to_string()
                                            };
                                            ui.label(
                                                RichText::new(label).small().color(pal.accent),
                                            );
                                            if dl.progress >= 0.0 {
                                                ui.add(egui::ProgressBar::new(dl.progress));
                                            }
                                        } else if is_cached {
                                            ui.label(
                                                RichText::new("Cached").small().color(pal.success),
                                            );
                                        } else {
                                            ui.label(
                                                RichText::new("Online")
                                                    .small()
                                                    .color(pal.text_muted),
                                            );
                                        }

                                        ui.add_space(4.0);
                                        // Actions
                                        ui.horizontal(|ui| {
                                            if active_dl.is_some() {
                                                if ui.button("Cancel").clicked() {
                                                    cancel_keys.push(key);
                                                }
                                            } else if is_cached {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Add to Timeline")
                                                                .size(11.0)
                                                                .color(Color32::WHITE),
                                                        )
                                                        .fill(pal.accent_fill)
                                                        .stroke(Stroke::NONE)
                                                        .corner_radius(5.0),
                                                    )
                                                    .clicked()
                                                {
                                                    import_paths.push(cache_path);
                                                }
                                            } else {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Add to Timeline")
                                                                .size(11.0)
                                                                .color(Color32::WHITE),
                                                        )
                                                        .fill(pal.accent_fill)
                                                        .stroke(Stroke::NONE)
                                                        .corner_radius(5.0),
                                                    )
                                                    .clicked()
                                                {
                                                    start_downloads.push((item.clone(), true));
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Cache").size(11.0),
                                                        )
                                                        .corner_radius(5.0),
                                                    )
                                                    .on_hover_text(
                                                        "Download to local cache without adding to timeline",
                                                    )
                                                    .clicked()
                                                {
                                                    start_downloads.push((item.clone(), false));
                                                }
                                            }
                                        });
                                    });
                            }
                        });
                        ui.add_space(gap);
                    }
                });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            // 3. Footer: Pagination + Attribution + Open Cache Folder + Close
            ui.horizontal(|ui| {
                let page = ctrl.stock_media.page;
                let has_next = ctrl
                    .stock_media
                    .results
                    .as_ref()
                    .is_some_and(|r| r.has_next);
                let busy = ctrl.stock_media.is_searching;

                if ui
                    .add_enabled(has_key && !busy && page > 1, egui::Button::new("Prev"))
                    .clicked()
                {
                    trigger_search = Some(page.saturating_sub(1));
                }
                ui.label(RichText::new(format!("Page {page}")).small().color(pal.text_secondary));
                if ui
                    .add_enabled(has_key && !busy && has_next, egui::Button::new("Next"))
                    .clicked()
                {
                    trigger_search = Some(page + 1);
                }

                ui.separator();
                ui.hyperlink_to(
                    RichText::new("Photos & videos provided by Pexels")
                        .small()
                        .color(pal.text_muted),
                    "https://www.pexels.com",
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close_now = true;
                    }
                    if icons::icon_text_button(
                        ui,
                        code::FOLDER_OPEN,
                        "Open Cache Folder",
                        "Open local Pexels media cache directory",
                    )
                    .clicked()
                    {
                        let _ = std::fs::create_dir_all(&ctrl.stock_media.cache_dir);
                        #[cfg(windows)]
                        {
                            let _ = dm_media::hidden_command("explorer")
                                .arg(&ctrl.stock_media.cache_dir)
                                .spawn();
                        }
                    }
                });
            });
        });

    if let Some(p) = trigger_search {
        ctrl.stock_media.start_search(&ctrl.config.pexels_api_key, p);
    }
    for key in cancel_keys {
        if let Some(dl) = ctrl.stock_media.downloads.get(&key) {
            dl.cancel.store(true, Ordering::Release);
        }
    }
    for (item, add_when_done) in start_downloads {
        ctrl.stock_media.start_download(&item, add_when_done);
    }
    for path in import_paths {
        ctrl.import_media_path(&path);
    }
    if open_settings {
        ctrl.settings_open = true;
    }
    if close_now {
        ctrl.stock_media_open = false;
    }
}

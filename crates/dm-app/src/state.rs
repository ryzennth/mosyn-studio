use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use dm_core::{
    AddElementCommand, BatchAddCommand, BatchRemoveCommand, BatchReplaceCommand, Color, Command,
    CoreError, DrawingTool, Easing, EffectCategory, EffectPreset, ElementId, ElementTag,
    GroupElementsCommand, GroupMode, Keyable, Keyframe, LiveShapeKind, LiveShapeRef, MediaInfo,
    ReorderElementCommand, Scene, SceneBookmark, SceneElement, SceneElementType, SetParentCommand,
    UndoStack, UngroupElementCommand, Vec2, Vec3,
};
use dm_media::{
    compute_waveform_peaks, extract_audio_pcm_f32, probe_media, AudioClock, ExportContainer,
    ExportHandle, ExportProgress,
};
use dm_storage::{
    clear_autosave, collect_assets_into_dir, collect_bundled_fonts, ensure_default_projects_dir,
    find_missing_media, list_effect_presets, load_bundle, load_latest_autosave, load_xml_template,
    peek_autosave_metadata, relink_media_path, resolve_autosave_dir, restore_bundled_fonts,
    save_bundle, save_xml_template, scan_projects_dir, write_autosave_snapshot, AppConfig,
    AppPaths, AutosaveMetadata, CacheManager, EffectRegistry, FontManager, MissingMediaRef,
    ProjectIndex, ProjectSummary,
};
use uuid::Uuid;

use crate::effects_ui::discover_effect_registry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardSort {
    Recent,
    Name,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Text,
    MoveTransform,
    ColorFill,
    BorderShadow,
    BlendingOpacity,
    Effects,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformSubTab {
    Move,
    Rotate,
    Scale,
    Skew,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddLayerCategory {
    Shape,
    Media,
    Audio,
    Object,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EyedropperTarget {
    LayerFill,
    SceneBackground,
    BorderColor,
    ShadowColor,
    GlowColor,
    TextBgPillColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontBrowserTab {
    AllBuiltin,
    Favorites,
    Recent,
    Sans,
    Display,
    Serif,
    Script,
    Mono,
    Imported,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerDragSource {
    LayersPanel,
    TimelineHeader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerDragState {
    pub source: LayerDragSource,
    pub from_idx: usize,
    pub element_id: ElementId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineDragMode {
    TrimLeft,
    TrimRight,
    MoveClip,
}

#[derive(Debug, Clone)]
pub struct TimelineDragState {
    pub element_id: ElementId,
    pub mode: TimelineDragMode,
    pub anchor_x: f32,
    pub initial_start_ms: i32,
    pub initial_end_ms: i32,
    pub initial_el: SceneElement,
}

/// Converts a visual insertion gap (`0..=len`) into a target index suitable for
/// `Vec::remove(from)` followed by `Vec::insert(to, item)`. Returns `None` for no-op drops.
pub fn resolve_drop_index(from: usize, gap: usize, len: usize) -> Option<usize> {
    if from >= len || gap > len || gap == from || gap == from + 1 {
        return None;
    }
    Some(if gap < from { gap } else { gap - 1 })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnimProp {
    Location,
    Pivot,
    Scale,
    Rotation,
    Opacity,
    Skew,
    TextSize,
    TextLineHeight,
    TextTracking,
}

impl AnimProp {
    pub const ALL: [Self; 6] = [
        Self::Location,
        Self::Pivot,
        Self::Scale,
        Self::Rotation,
        Self::Opacity,
        Self::Skew,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Location => "Position",
            Self::Pivot => "Pivot",
            Self::Scale => "Scale",
            Self::Rotation => "Rotation",
            Self::Opacity => "Opacity",
            Self::Skew => "Skew",
            Self::TextSize => "Font Size",
            Self::TextLineHeight => "Line Height",
            Self::TextTracking => "Tracking",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CopiedKeyframeValue {
    Vec3(Vec3),
    Vec2(Vec2),
    Float(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectedKeyframe {
    pub element_id: ElementId,
    pub prop: AnimProp,
    pub index: usize,
}

#[derive(Debug, Clone)]
pub struct NewProjectForm {
    pub open: bool,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub fphs: u32,
    pub duration_ms: i32,
    pub auto_duration: bool,
    pub background: Color,
}

impl Default for NewProjectForm {
    fn default() -> Self {
        Self {
            open: false,
            title: "New Motion Project".to_string(),
            width: 1920,
            height: 1080,
            fphs: 3000,
            duration_ms: 10_000,
            auto_duration: true,
            background: Color::rgba(0.08, 0.09, 0.12, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
    Rotate,
}

#[derive(Debug, Clone)]
pub struct CanvasDragState {
    pub element_id: ElementId,
    pub handle: CanvasHandle,
    pub anchor_scene: Vec2,
    pub center_scene: Vec2,
    pub initial_angle_rad: f32,
    pub initial_rot_deg: f32,
    pub initial_scale: Vec2,
    pub initial_loc: Vec3,
    pub base_half_w: f32,
    pub base_half_h: f32,
    pub rot_rad: f32,
    pub initial_el: SceneElement,
}

#[derive(Debug, Clone)]
pub struct ViewportState {
    pub zoom: f32,
    pub pan: Vec2,
    pub snap_enabled: bool,
    pub active_snap_x: Option<f32>,
    pub active_snap_y: Option<f32>,
    pub dragging_gizmo: bool,
    pub drag_before_el: Option<SceneElement>,
    pub bbox_drag: Option<CanvasDragState>,
}

impl Default for ViewportState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            snap_enabled: true,
            active_snap_x: None,
            active_snap_y: None,
            dragging_gizmo: false,
            drag_before_el: None,
            bbox_drag: None,
        }
    }
}

/// Reversible atomic command replacing a single [`SceneElement`] snapshot.
pub struct ReplaceElementCommand {
    label: &'static str,
    id: ElementId,
    before: SceneElement,
    after: SceneElement,
}

impl ReplaceElementCommand {
    pub fn new(label: &'static str, before: SceneElement, after: SceneElement) -> Self {
        Self {
            label,
            id: after.id,
            before,
            after,
        }
    }
}

impl Command for ReplaceElementCommand {
    fn label(&self) -> &str {
        self.label
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let el = scene
            .element_mut(self.id)
            .ok_or(CoreError::ElementNotFound(self.id))?;
        *el = self.after.clone();
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let el = scene
            .element_mut(self.id)
            .ok_or(CoreError::ElementNotFound(self.id))?;
        *el = self.before.clone();
        Ok(())
    }
}

/// Central controller separating app state & editing actions from immediate-mode UI drawing.
pub struct EditorController {
    pub paths: AppPaths,
    pub config: AppConfig,
    pub cache: CacheManager,
    pub index: ProjectIndex,
    pub screen: Screen,
    pub scene: Scene,
    pub active_bundle_path: Option<PathBuf>,
    pub active_assets: BTreeMap<String, Vec<u8>>,
    pub undo: UndoStack,
    pub selected_elements: Vec<ElementId>,
    pub selection_anchor: Option<ElementId>,
    /// Breadcrumb stack for editing nested Group scenes directly (`parent_group_id, parent_scene, parent_selection`).
    pub group_nav_stack: Vec<(ElementId, Scene, Vec<ElementId>)>,
    pub selected_keyframe: Option<SelectedKeyframe>,
    pub selected_keyframes: Vec<SelectedKeyframe>,
    pub selected_effect_instance: Option<u64>,
    pub active_prop: AnimProp,
    pub inspector_tab: InspectorTab,
    pub transform_subtab: TransformSubTab,
    pub move_pad_targets_pivot: bool,
    pub scale_link_aspect: bool,
    pub graph_editor_open: bool,
    pub effect_browser_open: bool,
    pub effect_browser_just_opened: bool,
    pub add_layer_open: bool,
    pub add_layer_category: AddLayerCategory,
    pub layer_drag: Option<LayerDragState>,
    pub timeline_drag: Option<TimelineDragState>,
    pub header_renaming: bool,
    pub header_rename_draft: String,
    pub playhead_ms: f64,
    pub is_playing: bool,
    pub timeline_zoom: f32,
    pub timeline_scroll_ms: f64,
    pub timeline_scroll_y: f32,
    pub timeline_vscroll_drag: Option<(f32, f32)>,
    pub timeline_reveal_playhead: bool,
    pub timeline_center_playhead: bool,
    pub timeline_reveal_selected: bool,
    pub timeline_last_selected: Option<ElementId>,
    pub timeline_scroll_drag: Option<(f32, f64)>,
    pub viewport: ViewportState,
    pub easing_clipboard: Option<Easing>,
    pub keyframe_clipboard: Option<(AnimProp, CopiedKeyframeValue, Easing)>,
    pub dashboard_search: String,
    pub dashboard_sort: DashboardSort,
    pub rename_target: Option<(Uuid, String)>,
    pub delete_confirm: Option<Uuid>,
    pub new_project_form: NewProjectForm,
    pub color_target_is_bg: bool,
    pub eyedropper_active: Option<EyedropperTarget>,
    pub eyedropper_hover_color: Option<Color>,
    pub status_message: String,
    pub effect_registry: EffectRegistry,
    pub presets_dir: PathBuf,
    pub elements_dir: PathBuf,
    pub layer_info_target: Option<ElementId>,
    pub saved_presets: Vec<EffectPreset>,
    pub preset_name_draft: String,
    pub effect_search: String,
    pub effect_category: Option<EffectCategory>,
    pub effect_only_favorites: bool,
    pub effect_only_recent: bool,
    pub draw_mode: bool,
    pub drawing_tool: DrawingTool,
    pub drawing_color: Color,
    pub drawing_width: f32,
    pub active_stroke_pts: Vec<dm_core::StrokePoint>,
    pub draw_before_el: Option<SceneElement>,
    pub audio_clock: AudioClock,
    pub waveforms: HashMap<ElementId, Vec<(f32, f32)>>,
    pub export_open: bool,
    pub export_format: ExportContainer,
    pub export_width: u32,
    pub export_height: u32,
    pub export_fps: f64,
    pub export_crf: u32,
    pub export_bitrate_kbps: u32,
    pub export_path: Option<PathBuf>,
    pub export_handle: Option<ExportHandle>,
    pub export_progress: Option<ExportProgress>,
    pub export_png_transparent: bool,
    pub export_frame_status: Option<(bool, String)>,
    pub settings_open: bool,
    pub about_open: bool,
    pub stock_media_open: bool,
    pub stock_media: crate::stock_media_ui::StockMediaState,
    pub playback_rate: f64,
    pub expr_draft: String,
    pub font_manager: FontManager,
    pub font_browser_open: bool,
    pub font_browser_just_opened: bool,
    pub font_browser_tab: FontBrowserTab,
    pub font_search: String,
    pub egui_preview_fonts: Vec<String>,
    pub preview_font_defs: Option<egui::FontDefinitions>,
    pub live_sync_enabled: bool,
    pub live_sync_last_mtime: Option<std::time::SystemTime>,
    pub live_sync_last_size: Option<u64>,
    pub live_sync_next_poll: Option<std::time::Instant>,
    pub live_sync_pending_since: Option<std::time::Instant>,
    pub live_sync_flash_until: Option<std::time::Instant>,
    pub inspector_collapsed: bool,
    pub timeline_collapsed: bool,
    pub fullscreen_preview: bool,
    pub autosave_dir: PathBuf,
    pub autosave_dirty_since: Option<std::time::Instant>,
    pub autosave_last_saved: Option<std::time::Instant>,
    pub pending_recovery: Option<AutosaveMetadata>,
    pub missing_media: Vec<MissingMediaRef>,
    pub plugins: crate::plugins_ui::PluginsUiState,
    pub effects_dirty: bool,
    pub dashboard_thumbs: HashMap<Uuid, (Option<std::time::SystemTime>, egui::TextureHandle)>,
}

impl EditorController {
    pub fn load_or_default() -> Self {
        let paths = AppPaths::resolve().unwrap_or_else(|_| {
            let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            AppPaths::from_roots(&root.join("dm_config"), &root.join("dm_data"), &root.join("dm_cache"))
        });
        let _ = paths.ensure_all();
        let presets_dir = paths
            .projects_dir
            .parent()
            .unwrap_or(&paths.projects_dir)
            .join("presets");
        let _ = std::fs::create_dir_all(&presets_dir);
        let elements_dir = paths
            .projects_dir
            .parent()
            .unwrap_or(&paths.projects_dir)
            .join("elements");
        let _ = std::fs::create_dir_all(&elements_dir);
        let config = AppConfig::load(&paths.config_file).unwrap_or_default();
        let index = ProjectIndex::load(&paths.index_file).unwrap_or_default();
        let cache = CacheManager::new(&paths.cache_dir);
        let mut font_manager = FontManager::load(&paths.fonts_dir);
        let mut builtin_candidates = vec![
            PathBuf::from("assets").join("fonts"),
            PathBuf::from("..").join("..").join("assets").join("fonts"),
        ];
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                builtin_candidates.push(dir.join("assets").join("fonts"));
                builtin_candidates.push(dir.join("..").join("..").join("assets").join("fonts"));
            }
        }
        for candidate in builtin_candidates {
            if candidate.is_dir() && font_manager.load_builtin_from_dir(&candidate) > 0 {
                break;
            }
        }
        let effect_registry = discover_effect_registry();
        let saved_presets = list_effect_presets(&presets_dir).unwrap_or_default();
        let max_undo = config.max_undo_depth.max(20);
        let autosave_dir = resolve_autosave_dir()
            .unwrap_or_else(|_| paths.cache_dir.join("autosave"));
        let pending_recovery = peek_autosave_metadata(&autosave_dir);

        let mut demo = Scene::new("Untitled Project", 1920, 1080, 3000, 10_000);
        demo.background = Color::rgba(0.08, 0.09, 0.12, 1.0);

        let mut ctrl = Self {
            paths,
            config,
            cache,
            index,
            screen: Screen::Dashboard,
            scene: demo,
            active_bundle_path: None,
            active_assets: BTreeMap::new(),
            undo: UndoStack::new(max_undo),
            selected_elements: Vec::new(),
            selection_anchor: None,
            group_nav_stack: Vec::new(),
            selected_keyframe: None,
            selected_keyframes: Vec::new(),
            selected_effect_instance: None,
            active_prop: AnimProp::Location,
            inspector_tab: InspectorTab::MoveTransform,
            transform_subtab: TransformSubTab::Move,
            move_pad_targets_pivot: false,
            scale_link_aspect: true,
            graph_editor_open: false,
            effect_browser_open: false,
            effect_browser_just_opened: false,
            add_layer_open: false,
            add_layer_category: AddLayerCategory::Shape,
            layer_drag: None,
            timeline_drag: None,
            header_renaming: false,
            header_rename_draft: String::new(),
            playhead_ms: 0.0,
            is_playing: false,
            timeline_zoom: 0.14, // pixels per ms
            timeline_scroll_ms: 0.0,
            timeline_scroll_y: 0.0,
            timeline_vscroll_drag: None,
            timeline_reveal_playhead: false,
            timeline_center_playhead: false,
            timeline_reveal_selected: false,
            timeline_last_selected: None,
            timeline_scroll_drag: None,
            viewport: ViewportState::default(),
            easing_clipboard: None,
            keyframe_clipboard: None,
            dashboard_search: String::new(),
            dashboard_sort: DashboardSort::Recent,
            rename_target: None,
            delete_confirm: None,
            new_project_form: NewProjectForm::default(),
            color_target_is_bg: false,
            eyedropper_active: None,
            eyedropper_hover_color: None,
            status_message: format!("Ready · {} effects loaded", effect_registry.len()),
            effect_registry,
            presets_dir,
            elements_dir,
            layer_info_target: None,
            saved_presets,
            preset_name_draft: String::new(),
            effect_search: String::new(),
            effect_category: None,
            effect_only_favorites: false,
            effect_only_recent: false,
            draw_mode: false,
            drawing_tool: DrawingTool::Pen,
            drawing_color: Color::rgb(1.0, 0.9, 0.3),
            drawing_width: 8.0,
            active_stroke_pts: Vec::new(),
            draw_before_el: None,
            audio_clock: AudioClock::silent(48_000),
            waveforms: HashMap::new(),
            export_open: false,
            export_format: ExportContainer::Mp4H264,
            export_width: 1280,
            export_height: 720,
            export_fps: 30.0,
            export_crf: 22,
            export_bitrate_kbps: 192,
            export_path: None,
            export_handle: None,
            export_progress: None,
            export_png_transparent: false,
            export_frame_status: None,
            settings_open: false,
            about_open: false,
            stock_media_open: false,
            stock_media: crate::stock_media_ui::StockMediaState::default(),
            playback_rate: 1.0,
            expr_draft: "sin(time * pi) * 100".to_string(),
            font_manager,
            font_browser_open: false,
            font_browser_just_opened: false,
            font_browser_tab: FontBrowserTab::AllBuiltin,
            font_search: String::new(),
            egui_preview_fonts: Vec::new(),
            preview_font_defs: None,
            live_sync_enabled: true,
            live_sync_last_mtime: None,
            live_sync_last_size: None,
            live_sync_next_poll: None,
            live_sync_pending_since: None,
            live_sync_flash_until: None,
            inspector_collapsed: false,
            timeline_collapsed: false,
            fullscreen_preview: false,
            autosave_dir,
            autosave_dirty_since: None,
            autosave_last_saved: None,
            pending_recovery,
            missing_media: Vec::new(),
            plugins: crate::plugins_ui::PluginsUiState::default(),
            effects_dirty: false,
            dashboard_thumbs: HashMap::new(),
        };
        ctrl.reload_effect_plugins();
        ctrl.refresh_projects_from_disk(false);
        ctrl
    }

    /// Rebuilds `effect_registry` from built-in effects merged with all enabled `Effect` plugins.
    pub fn reload_effect_plugins(&mut self) {
        let mut reg = discover_effect_registry();
        let mut plugin_fx_count = 0_usize;
        for dir in self.plugins.registry.enabled_effect_dirs() {
            if let Ok(n) = reg.merge_from_dir(&dir) {
                plugin_fx_count += n;
            }
        }
        self.effect_registry = reg;
        self.effects_dirty = true;
        if plugin_fx_count > 0 {
            self.status_message = format!(
                "Loaded {} effects ({plugin_fx_count} from plugins)",
                self.effect_registry.len()
            );
        }
    }

    /// Returns the shared default projects folder (Settings override or `<Documents>/Mosyn Studio/Projects`).
    pub fn effective_projects_dir(&self) -> PathBuf {
        let dir = self.config.effective_projects_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
            dir
        } else {
            self.paths.projects_dir.clone()
        }
    }

    /// Scans the shared default projects folder for `.dmproj` bundles (including files
    /// created externally by `MosynMCP.exe`) and refreshes the Dashboard index.
    pub fn refresh_projects_from_disk(&mut self, notify: bool) {
        let dir = ensure_default_projects_dir(Some(&self.config.default_projects_dir))
            .unwrap_or_else(|_| self.paths.projects_dir.clone());
        let scanned = scan_projects_dir(&dir);

        let before = self.index.projects.clone();
        // Drop stale entries that were inside the scanned folder and have been deleted/moved.
        self.index.projects.retain(|p| {
            if p.file_path.starts_with(&dir) {
                p.file_path.is_file()
            } else {
                true
            }
        });
        let count = scanned.len();
        for summary in scanned {
            self.index
                .projects
                .retain(|p| p.file_path != summary.file_path && p.id != summary.id);
            self.index.projects.push(summary);
        }
        self.index.sort_by_modified_desc();

        if self.index.projects != before {
            let _ = self.index.save(&self.paths.index_file);
        }
        if notify {
            self.status_message = format!("Refreshed: {count} project(s) in {}", dir.display());
        }
    }

    /// Opens the OS file picker (`*.dmproj`) starting at the shared default projects folder.
    pub fn open_project_dialog(&mut self) {
        let dir = self.effective_projects_dir();
        if let Some(path) = rfd::FileDialog::new()
            .set_directory(&dir)
            .add_filter("Mosyn Project", &["dmproj"])
            .pick_file()
        {
            self.open_bundle_path(&path);
        }
    }

    /// Opens the shared default projects folder in the OS file manager.
    pub fn open_projects_folder(&mut self) {
        let dir = self.effective_projects_dir();
        #[cfg(target_os = "windows")]
        let res = dm_media::hidden_command("explorer").arg(&dir).spawn();
        #[cfg(target_os = "macos")]
        let res = dm_media::hidden_command("open").arg(&dir).spawn();
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        let res = dm_media::hidden_command("xdg-open").arg(&dir).spawn();

        match res {
            Ok(_) => {
                self.status_message = format!("Opened folder {}", dir.display());
            }
            Err(e) => {
                self.status_message = format!("Could not open folder: {e}");
            }
        }
    }

    pub fn now_epoch_ms() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    pub fn save_config(&mut self) {
        if let Err(e) = self.config.save(&self.paths.config_file) {
            self.status_message = format!("Config save error: {e}");
        }
    }

    pub fn create_and_open_project(&mut self) {
        let form = &self.new_project_form;
        let mut scene = Scene::new(
            if form.title.trim().is_empty() {
                "Untitled Project"
            } else {
                form.title.trim()
            },
            form.width.clamp(64, 7680),
            form.height.clamp(64, 4320),
            form.fphs.clamp(100, 24000),
            form.duration_ms.clamp(100, 3_600_000),
        );
        scene.background = form.background;
        scene.auto_duration = form.auto_duration;
        scene.modified_epoch_ms = Self::now_epoch_ms();

        // Add one starter animated shape so users immediately see the live GPU canvas in action.
        let mut starter = SceneElement::new(1, "Hero Shape", SceneElementType::Shape);
        starter.end_time_ms = scene.total_time_ms;
        starter.out_time_ms = starter.end_time_ms;
        starter.fill_color = Keyable::constant(Color::rgba(0.24, 0.56, 0.98, 1.0));
        let _ = starter
            .transform
            .rotation
            .set_keyframe(Keyframe::new(0.0, 0.0).with_easing(Easing::EASE_IN_OUT), 1.0);
        let _ = starter
            .transform
            .rotation
            .set_keyframe(Keyframe::new(90.0, 2500.0), 1.0);
        scene.elements.push(starter);

        let bundle_path = self
            .effective_projects_dir()
            .join(format!("{}.dmproj", scene.id.simple()));
        if let Err(e) = save_bundle(&bundle_path, &scene, &BTreeMap::new()) {
            self.status_message = format!("Failed to create project: {e}");
            return;
        }
        let size = std::fs::metadata(&bundle_path).map(|m| m.len()).unwrap_or(0);
        self.index
            .upsert(ProjectSummary::from_scene(&scene, bundle_path.clone(), size));
        let _ = self.index.save(&self.paths.index_file);
        self.config
            .push_recent_project(bundle_path.display().to_string());
        self.save_config();

        self.scene = scene;
        self.active_bundle_path = Some(bundle_path.clone());
        self.record_bundle_stamp(&bundle_path);
        self.active_assets.clear();
        self.undo.clear();
        self.group_nav_stack.clear();
        self.select_only(1);
        self.selected_keyframe = None;
        self.playhead_ms = 0.0;
        self.timeline_scroll_ms = 0.0;
        self.timeline_scroll_y = 0.0;
        self.timeline_vscroll_drag = None;
        self.timeline_reveal_selected = true;
        self.timeline_last_selected = self.primary_selection();
        self.is_playing = false;
        self.viewport = ViewportState::default();
        self.new_project_form.open = false;
        self.header_renaming = false;
        self.screen = Screen::Editor;
        self.status_message = format!("Created '{}'", self.scene.title);
    }

    pub fn open_project(&mut self, id: Uuid) {
        let Some(summary) = self.index.projects.iter().find(|p| p.id == id).cloned() else {
            self.status_message = "Project not found in index".to_string();
            return;
        };
        match load_bundle(&summary.file_path) {
            Ok(loaded) => {
                let restored = restore_bundled_fonts(&loaded.assets, &mut self.font_manager);
                self.group_nav_stack.clear();
                self.selected_elements = loaded.scene.elements.first().map(|e| vec![e.id]).unwrap_or_default();
                self.selection_anchor = self.primary_selection();
                self.scene = loaded.scene;
                self.active_assets = loaded.assets;
                self.active_bundle_path = Some(summary.file_path.clone());
                self.record_bundle_stamp(&summary.file_path);
                self.config
                    .push_recent_project(summary.file_path.display().to_string());
                self.save_config();
                self.refresh_missing_media();
                self.undo.clear();
                self.selected_keyframe = None;
                self.playhead_ms = 0.0;
                self.timeline_scroll_ms = 0.0;
                self.timeline_scroll_y = 0.0;
                self.timeline_vscroll_drag = None;
                self.timeline_reveal_selected = true;
                self.timeline_last_selected = self.primary_selection();
                self.is_playing = false;
                self.viewport = ViewportState::default();
                self.header_renaming = false;
                self.screen = Screen::Editor;
                if restored > 0 {
                    self.status_message = format!("Opened '{}' (restored {restored} bundled font(s))", self.scene.title);
                } else {
                    self.status_message = format!("Opened '{}'", self.scene.title);
                }
            }
            Err(e) => {
                self.status_message = format!("Failed to open project: {e}");
            }
        }
    }

    pub fn save_current_project(&mut self) {
        self.scene.modified_epoch_ms = Self::now_epoch_ms();
        let bundled = collect_bundled_fonts(&self.scene, &self.font_manager, &mut self.active_assets);
        let path = self.active_bundle_path.clone().unwrap_or_else(|| {
            self.effective_projects_dir()
                .join(format!("{}.dmproj", self.scene.id.simple()))
        });
        match save_bundle(&path, &self.scene, &self.active_assets) {
            Ok(()) => {
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                let mut summary = ProjectSummary::from_scene(&self.scene, path.clone(), size);
                let thumb_path = self
                    .paths
                    .thumbnails_dir
                    .join(format!("{}.png", self.scene.id.simple()));
                if crate::export_ui::render_project_thumbnail(self, &thumb_path).is_ok() {
                    summary.thumbnail_path = Some(thumb_path);
                    self.dashboard_thumbs.remove(&self.scene.id);
                } else if thumb_path.is_file() {
                    summary.thumbnail_path = Some(thumb_path);
                }
                self.index.upsert(summary);
                if let Err(e) = self.index.save(&self.paths.index_file) {
                    self.status_message = format!("Saved bundle, index error: {e}");
                    return;
                }
                self.active_bundle_path = Some(path.clone());
                self.record_bundle_stamp(&path);
                self.config.push_recent_project(path.display().to_string());
                self.save_config();
                self.undo.mark_saved();
                clear_autosave(&self.autosave_dir);
                self.autosave_dirty_since = None;
                self.autosave_last_saved = Some(std::time::Instant::now());
                if bundled > 0 {
                    self.status_message = format!("Saved '{}' (+{bundled} bundled font(s))", self.scene.title);
                } else {
                    self.status_message = format!("Saved '{}'", self.scene.title);
                }
            }
            Err(e) => {
                self.status_message = format!("Save failed: {e}");
            }
        }
    }

    pub fn record_bundle_stamp(&mut self, path: &Path) {
        if let Ok(meta) = std::fs::metadata(path) {
            self.live_sync_last_mtime = meta.modified().ok();
            self.live_sync_last_size = Some(meta.len());
        } else {
            self.live_sync_last_mtime = None;
            self.live_sync_last_size = None;
        }
        self.live_sync_pending_since = None;
    }

    /// Opens an arbitrary `.dmproj` bundle path directly (e.g., from CLI argument).
    pub fn open_bundle_path(&mut self, path: &Path) {
        match load_bundle(path) {
            Ok(loaded) => {
                let restored = restore_bundled_fonts(&loaded.assets, &mut self.font_manager);
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                self.index.upsert(ProjectSummary::from_scene(
                    &loaded.scene,
                    path.to_path_buf(),
                    size,
                ));
                let _ = self.index.save(&self.paths.index_file);

                self.group_nav_stack.clear();
                self.selected_elements = loaded
                    .scene
                    .elements
                    .first()
                    .map(|e| vec![e.id])
                    .unwrap_or_default();
                self.selection_anchor = self.primary_selection();
                self.scene = loaded.scene;
                self.active_assets = loaded.assets;
                self.active_bundle_path = Some(path.to_path_buf());
                self.record_bundle_stamp(path);
                self.config.push_recent_project(path.display().to_string());
                self.save_config();
                self.refresh_missing_media();
                self.undo.clear();
                self.selected_keyframe = None;
                self.playhead_ms = 0.0;
                self.timeline_scroll_ms = 0.0;
                self.timeline_scroll_y = 0.0;
                self.timeline_vscroll_drag = None;
                self.timeline_reveal_selected = true;
                self.timeline_last_selected = self.primary_selection();
                self.is_playing = false;
                self.viewport = ViewportState::default();
                self.header_renaming = false;
                self.screen = Screen::Editor;
                if restored > 0 {
                    self.status_message = format!(
                        "Opened '{}' (restored {restored} bundled font(s))",
                        self.scene.title
                    );
                } else {
                    self.status_message = format!("Opened '{}'", self.scene.title);
                }
            }
            Err(e) => {
                self.status_message = format!("Failed to open project: {e}");
            }
        }
    }

    /// Lightweight `Live Sync` poll (~250ms interval with small debounce) that hot-reloads
    /// external `.dmproj` updates while preserving playhead, timeline zoom/scroll, and viewport.
    pub fn poll_live_sync(&mut self) -> bool {
        use std::time::{Duration, Instant};

        if !self.live_sync_enabled {
            self.live_sync_pending_since = None;
            return false;
        }
        let Some(bundle_path) = self.active_bundle_path.clone() else {
            return false;
        };

        let now = Instant::now();
        if let Some(next_poll) = self.live_sync_next_poll {
            if now < next_poll {
                return false;
            }
        }
        self.live_sync_next_poll = Some(now + Duration::from_millis(250));

        let Ok(meta) = std::fs::metadata(&bundle_path) else {
            return false;
        };
        let mtime = meta.modified().ok();
        let size = Some(meta.len());

        if mtime == self.live_sync_last_mtime && size == self.live_sync_last_size {
            self.live_sync_pending_since = None;
            return false;
        }

        // Small debounce so concurrent atomic renames or temporary locks settle cleanly.
        match self.live_sync_pending_since {
            None => {
                self.live_sync_pending_since = Some(now);
                self.live_sync_next_poll = Some(now + Duration::from_millis(65));
                return false;
            }
            Some(since) if now.duration_since(since) < Duration::from_millis(60) => {
                return false;
            }
            Some(_) => {}
        }

        let Ok(loaded) = load_bundle(&bundle_path) else {
            // Retry silently on the next tick in case the file is still being written/locked.
            return false;
        };

        restore_bundled_fonts(&loaded.assets, &mut self.font_manager);

        // Preserve playhead, timeline zoom/scroll, viewport, and valid selections across hot-reload.
        let prev_selected: Vec<ElementId> = self
            .selected_elements
            .iter()
            .copied()
            .filter(|id| loaded.scene.element(*id).is_some())
            .collect();
        // Drop any cached parent group snapshot so navigation stays consistent with the reloaded scene.
        self.group_nav_stack.clear();
        self.selected_elements = prev_selected;
        self.selection_anchor = self
            .selection_anchor
            .filter(|id| loaded.scene.element(*id).is_some());
        self.selected_keyframe = None;
        self.scene = loaded.scene;
        self.active_assets = loaded.assets;
        self.undo.clear();
        self.live_sync_last_mtime = mtime;
        self.live_sync_last_size = size;
        self.live_sync_pending_since = None;
        self.live_sync_flash_until = Some(now + Duration::from_millis(1200));
        self.status_message = "Live Sync: updated from disk".to_string();
        true
    }

    pub fn is_live_sync_flashing(&self) -> bool {
        self.live_sync_flash_until
            .is_some_and(|until| std::time::Instant::now() < until)
    }

    pub fn refresh_missing_media(&mut self) {
        let project_dir = self
            .active_bundle_path
            .as_deref()
            .and_then(Path::parent);
        self.missing_media = find_missing_media(&self.scene, project_dir);
    }

    pub fn is_media_missing(&self, el_id: ElementId) -> bool {
        self.missing_media.iter().any(|m| m.element_id == el_id)
    }

    /// Periodically writes a crash-recovery snapshot (debounced 45s while dirty) to
    /// `%LOCALAPPDATA%\Mosyn\autosave\` without overwriting the user's original `.dmproj`.
    pub fn poll_autosave(&mut self) -> bool {
        use std::time::{Duration, Instant};

        const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(45);
        if self.screen != Screen::Editor || !self.undo.is_dirty() {
            self.autosave_dirty_since = None;
            return false;
        }
        let now = Instant::now();
        let since = *self.autosave_dirty_since.get_or_insert(now);
        if now.duration_since(since) < AUTOSAVE_INTERVAL {
            return false;
        }
        if let Some(last) = self.autosave_last_saved {
            if now.duration_since(last) < AUTOSAVE_INTERVAL {
                return false;
            }
        }
        let ts = Self::now_epoch_ms();
        let ok = write_autosave_snapshot(
            &self.autosave_dir,
            &self.scene,
            &self.active_assets,
            self.active_bundle_path.as_deref(),
            ts,
        )
        .is_ok();
        if ok {
            self.autosave_last_saved = Some(now);
            self.autosave_dirty_since = None;
            self.status_message = "Auto-saved recovery snapshot".to_string();
        }
        ok
    }

    pub fn recover_autosave(&mut self) {
        if let Some((meta, loaded)) = load_latest_autosave(&self.autosave_dir) {
            let restored = restore_bundled_fonts(&loaded.assets, &mut self.font_manager);
            self.group_nav_stack.clear();
            self.selected_elements = loaded.scene.elements.first().map(|e| vec![e.id]).unwrap_or_default();
            self.selection_anchor = self.primary_selection();
            self.scene = loaded.scene;
            self.active_assets = loaded.assets;
            self.active_bundle_path = meta.original_bundle_path;
            if let Some(p) = self.active_bundle_path.clone() {
                self.record_bundle_stamp(&p);
            }
            self.refresh_missing_media();
            self.undo.clear();
            self.playhead_ms = 0.0;
            self.screen = Screen::Editor;
            self.pending_recovery = None;
            clear_autosave(&self.autosave_dir);
            self.status_message = if restored > 0 {
                format!("Recovered '{}' (+{restored} font(s)) — save to keep changes", self.scene.title)
            } else {
                format!("Recovered '{}' — press Ctrl+S to save", self.scene.title)
            };
        } else {
            self.discard_autosave();
        }
    }

    pub fn discard_autosave(&mut self) {
        clear_autosave(&self.autosave_dir);
        self.pending_recovery = None;
        self.status_message = "Discarded recovery snapshot".to_string();
    }

    /// Copies all external media & imported fonts used by the scene into `<project_dir>/assets/`
    /// and rewrites references to clean relative paths (`assets/...`).
    pub fn collect_assets_into_project(&mut self) {
        let Some(bundle_path) = self.active_bundle_path.clone() else {
            self.status_message = "Save the project first before collecting assets".to_string();
            return;
        };
        let Some(project_dir) = bundle_path.parent() else {
            self.status_message = "Unable to resolve project folder".to_string();
            return;
        };
        let custom_fonts: Vec<PathBuf> = self
            .font_manager
            .imported
            .iter()
            .map(|f| f.path.clone())
            .collect();
        match collect_assets_into_dir(&mut self.scene, project_dir, &custom_fonts) {
            Ok(report) => {
                self.refresh_missing_media();
                self.save_current_project();
                self.status_message = format!(
                    "Collected {} media, {} font(s) ({} rewritten, {} missing)",
                    report.copied_media,
                    report.copied_fonts,
                    report.rewritten_refs,
                    report.skipped_missing.len()
                );
            }
            Err(e) => {
                self.status_message = format!("Collect assets failed: {e}");
            }
        }
    }

    pub fn relink_missing_media(&mut self, old_path: &str, new_path: &Path) {
        let new_str = new_path.to_string_lossy().to_string();
        let updated = relink_media_path(&mut self.scene, old_path, &new_str);
        self.refresh_missing_media();
        if updated > 0 {
            self.status_message = format!("Relinked {updated} reference(s) to '{}'", new_str);
        }
    }

    pub fn export_xml_template_path(&mut self, path: &Path) {
        match save_xml_template(path, &self.scene) {
            Ok(()) => {
                self.status_message = format!("Exported XML template to '{}'", path.display());
            }
            Err(e) => {
                self.status_message = format!("XML export failed: {e}");
            }
        }
    }

    pub fn import_xml_template_path(&mut self, path: &Path) {
        match load_xml_template(path) {
            Ok(mut scene) => {
                // Always assign a fresh project UUID when importing a template so existing projects are never overwritten.
                scene.id = Uuid::new_v4();
                scene.modified_epoch_ms = Self::now_epoch_ms();
                let bundle_path = self
                    .paths
                    .projects_dir
                    .join(format!("{}.dmproj", scene.id.simple()));
                let mut assets = BTreeMap::new();
                collect_bundled_fonts(&scene, &self.font_manager, &mut assets);
                if let Err(e) = save_bundle(&bundle_path, &scene, &assets) {
                    self.status_message = format!("Imported XML, failed to save project: {e}");
                    return;
                }
                let size = std::fs::metadata(&bundle_path).map(|m| m.len()).unwrap_or(0);
                self.index
                    .upsert(ProjectSummary::from_scene(&scene, bundle_path.clone(), size));
                let _ = self.index.save(&self.paths.index_file);

                self.group_nav_stack.clear();
                self.selected_elements = scene.elements.first().map(|e| vec![e.id]).unwrap_or_default();
                self.selection_anchor = self.primary_selection();
                self.scene = scene;
                self.active_assets = assets;
                self.active_bundle_path = Some(bundle_path.clone());
                self.record_bundle_stamp(&bundle_path);
                self.undo.clear();
                self.selected_keyframe = None;
                self.playhead_ms = 0.0;
                self.timeline_scroll_ms = 0.0;
                self.timeline_scroll_y = 0.0;
                self.timeline_vscroll_drag = None;
                self.timeline_reveal_selected = true;
                self.timeline_last_selected = self.primary_selection();
                self.is_playing = false;
                self.viewport = ViewportState::default();
                self.header_renaming = false;
                self.screen = Screen::Editor;
                self.status_message = format!("Imported XML template '{}'", self.scene.title);
            }
            Err(e) => {
                self.status_message = format!("XML import rejected: {e}");
            }
        }
    }

    pub fn duplicate_project(&mut self, id: Uuid) {
        let new_title = self
            .index
            .projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| format!("{} Copy", p.title))
            .unwrap_or_else(|| "Copy".to_string());
        match self
            .index
            .duplicate(id, &self.paths.projects_dir, new_title, Self::now_epoch_ms())
        {
            Ok(summary) => {
                let _ = self.index.save(&self.paths.index_file);
                self.status_message = format!("Duplicated as '{}'", summary.title);
            }
            Err(e) => self.status_message = format!("Duplicate failed: {e}"),
        }
    }

    pub fn rename_project(&mut self, id: Uuid, new_title: String) {
        let trimmed = new_title.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if let Err(e) = self.index.rename(id, trimmed.clone()) {
            self.status_message = format!("Rename failed: {e}");
            return;
        }
        if let Some(summary) = self.index.projects.iter().find(|p| p.id == id).cloned() {
            if let Ok(mut loaded) = load_bundle(&summary.file_path) {
                loaded.scene.title = trimmed.clone();
                loaded.scene.modified_epoch_ms = Self::now_epoch_ms();
                let _ = save_bundle(&summary.file_path, &loaded.scene, &loaded.assets);
            }
        }
        let _ = self.index.save(&self.paths.index_file);
        if self.scene.id == id {
            self.scene.title = trimmed.clone();
        }
        self.status_message = format!("Renamed to '{trimmed}'");
    }

    pub fn delete_project(&mut self, id: Uuid) {
        match self.index.delete(id, true) {
            Ok(removed) => {
                let _ = self.index.save(&self.paths.index_file);
                self.status_message = format!("Deleted '{}'", removed.title);
            }
            Err(e) => self.status_message = format!("Delete failed: {e}"),
        }
    }

    pub fn add_layer(&mut self, element_type: SceneElementType) {
        let id = self.scene.next_element_id();
        let label = format!("{element_type:?} {id}");
        let mut el = SceneElement::new(id, label, element_type);
        el.end_time_ms = self.scene.total_time_ms.min(5000);
        el.out_time_ms = el.end_time_ms;
        if element_type == SceneElementType::Shape {
            let hue = ((id * 53) % 360) as f32;
            el.fill_color = Keyable::constant(Color::from_hsv(hue, 0.72, 0.92, 1.0));
            el.transform.location = Keyable::constant(Vec3::new(
                ((id as f32 * 37.0) % 160.0) - 80.0,
                ((id as f32 * 23.0) % 120.0) - 60.0,
                0.0,
            ));
        } else if element_type == SceneElementType::Drawing {
            self.draw_mode = true;
            el.tag = ElementTag::Yellow;
        } else if element_type == SceneElementType::Text {
            el.tag = ElementTag::Purple;
            if let Some(txt) = el.text.as_mut() {
                if let Some(def_font) = self.font_manager.find_font("Segoe UI", "Regular") {
                    txt.font_family = def_font.family.clone();
                    txt.font_style = def_font.style.clone();
                }
            }
        } else if element_type == SceneElementType::Camera {
            el.tag = ElementTag::Orange;
        } else if element_type == SceneElementType::NullObject {
            el.tag = ElementTag::Gray;
        } else if element_type == SceneElementType::Scene {
            el.tag = ElementTag::DarkBlue;
        }
        match self
            .undo
            .execute(&mut self.scene, Box::new(AddElementCommand::new(el, Some(0))))
        {
            Ok(()) => {
                self.select_only(id);
                self.timeline_reveal_selected = true;
                if element_type == SceneElementType::Text {
                    self.inspector_tab = InspectorTab::Text;
                }
                self.status_message = format!("Added {element_type:?} #{id}");
            }
            Err(e) => self.status_message = format!("Add failed: {e}"),
        }
    }

    pub fn add_live_shape(&mut self, kind: LiveShapeKind) {
        let id = self.scene.next_element_id();
        let label = format!("{kind:?} {id}");
        let mut el = SceneElement::new(id, label, SceneElementType::Shape);
        el.end_time_ms = self.scene.total_time_ms.min(5000);
        el.out_time_ms = el.end_time_ms;
        el.tag = ElementTag::Blue;
        let hue = ((id * 53) % 360) as f32;
        el.fill_color = Keyable::constant(Color::from_hsv(hue, 0.72, 0.92, 1.0));
        el.transform.location = Keyable::constant(Vec3::new(
            ((id as f32 * 37.0) % 140.0) - 70.0,
            ((id as f32 * 23.0) % 100.0) - 50.0,
            0.0,
        ));
        el.live_shape = Some(LiveShapeRef {
            kind,
            params: BTreeMap::new(),
        });
        match self
            .undo
            .execute(&mut self.scene, Box::new(AddElementCommand::new(el, Some(0))))
        {
            Ok(()) => {
                self.select_only(id);
                self.timeline_reveal_selected = true;
                self.inspector_tab = InspectorTab::MoveTransform;
                self.status_message = format!("Added {kind:?} shape #{id}");
            }
            Err(e) => self.status_message = format!("Add shape failed: {e}"),
        }
    }

    /// Collects sorted absolute keyframe times (ms) for the selected layer.
    pub fn keyframe_times_ms(&self, prop_filter: Option<AnimProp>) -> Vec<f64> {
        let Some(id) = self.primary_selection() else {
            return Vec::new();
        };
        let Some(el) = self.scene.element(id) else {
            return Vec::new();
        };
        let start = f64::from(el.start_time_ms);
        let mut times = Vec::new();
        let push_if = |out: &mut Vec<f64>, active: bool, kfs: &[f64]| {
            if active {
                for &t in kfs {
                    out.push(start + t);
                }
            }
        };
        let loc_t: Vec<f64> = el.transform.location.keyframes.iter().map(|k| k.time_ms).collect();
        let piv_t: Vec<f64> = el.transform.pivot.keyframes.iter().map(|k| k.time_ms).collect();
        let scl_t: Vec<f64> = el.transform.scale.keyframes.iter().map(|k| k.time_ms).collect();
        let rot_t: Vec<f64> = el.transform.rotation.keyframes.iter().map(|k| k.time_ms).collect();
        let opa_t: Vec<f64> = el.transform.opacity.keyframes.iter().map(|k| k.time_ms).collect();
        let skw_t: Vec<f64> = el.transform.skew.keyframes.iter().map(|k| k.time_ms).collect();
        let (ts_t, tlh_t, ttr_t): (Vec<f64>, Vec<f64>, Vec<f64>) = if let Some(txt) = &el.text {
            (
                txt.size.keyframes.iter().map(|k| k.time_ms).collect(),
                txt.line_height.keyframes.iter().map(|k| k.time_ms).collect(),
                txt.tracking.keyframes.iter().map(|k| k.time_ms).collect(),
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };

        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::Location), &loc_t);
        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::Pivot), &piv_t);
        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::Scale), &scl_t);
        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::Rotation), &rot_t);
        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::Opacity), &opa_t);
        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::Skew), &skw_t);
        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::TextSize), &ts_t);
        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::TextLineHeight), &tlh_t);
        push_if(&mut times, prop_filter.is_none() || prop_filter == Some(AnimProp::TextTracking), &ttr_t);

        times.sort_by(|a, b| a.total_cmp(b));
        times.dedup_by(|a, b| (*a - *b).abs() < 1.0);
        times
    }

    pub fn jump_to_prev_keyframe(&mut self, prop_filter: Option<AnimProp>) {
        let times = self.keyframe_times_ms(prop_filter);
        if let Some(&prev) = times.iter().rev().find(|&&t| t < self.playhead_ms - 1.5) {
            self.playhead_ms = prev.clamp(0.0, f64::from(self.scene.total_time_ms));
            self.is_playing = false;
            self.audio_clock.set_playing(false);
            self.timeline_reveal_playhead = true;
        } else {
            self.step_frame(-1);
        }
    }

    pub fn jump_to_next_keyframe(&mut self, prop_filter: Option<AnimProp>) {
        let times = self.keyframe_times_ms(prop_filter);
        if let Some(&next) = times.iter().find(|&&t| t > self.playhead_ms + 1.5) {
            self.playhead_ms = next.clamp(0.0, f64::from(self.scene.total_time_ms));
            self.is_playing = false;
            self.audio_clock.set_playing(false);
            self.timeline_reveal_playhead = true;
        } else {
            self.step_frame(1);
        }
    }

    pub fn has_bookmark_near_playhead(&self) -> Option<i32> {
        let cur = self.playhead_ms.round() as i32;
        self.scene
            .bookmarks
            .keys()
            .copied()
            .find(|&t| (t - cur).abs() <= 20)
    }

    pub fn toggle_bookmark_at_playhead(&mut self) {
        if let Some(existing) = self.has_bookmark_near_playhead() {
            self.scene.bookmarks.remove(&existing);
            self.status_message = format!("Removed bookmark at {existing} ms");
        } else {
            let t = self.playhead_ms.round() as i32;
            self.scene.bookmarks.insert(
                t,
                SceneBookmark {
                    time_ms: t,
                    label: format!("M {:.1}s", f64::from(t) / 1000.0),
                },
            );
            self.status_message = format!("Added bookmark at {t} ms");
        }
    }

    pub fn duplicate_selected_layer(&mut self) {
        let ordered = self.selected_elements_ordered();
        if ordered.is_empty() {
            return;
        }
        let mut next_id = self.scene.next_element_id();
        let mut items = Vec::with_capacity(ordered.len());
        let mut new_ids = Vec::with_capacity(ordered.len());
        for (offset, id) in ordered.into_iter().enumerate() {
            let Some(orig_idx) = self.scene.index_of(id) else {
                continue;
            };
            let mut clone = self.scene.elements[orig_idx].clone();
            clone.id = next_id;
            next_id += 1;
            clone.label = format!("{} Copy", clone.label);
            new_ids.push(clone.id);
            items.push((orig_idx + offset, clone));
        }
        if items.is_empty() {
            return;
        }
        let count = items.len();
        if let Err(e) = self
            .undo
            .execute(&mut self.scene, Box::new(BatchAddCommand::new("Duplicate Layers", items)))
        {
            self.status_message = format!("Duplicate layer failed: {e}");
        } else {
            self.selected_elements = new_ids;
            self.selection_anchor = self.selected_elements.first().copied();
            self.timeline_reveal_selected = true;
            self.sync_scene_duration();
            self.status_message = format!("Duplicated {count} layer(s)");
        }
    }

    pub fn remove_selected_layer(&mut self) {
        let ordered = self.selected_elements_ordered();
        if ordered.is_empty() {
            return;
        }
        let count = ordered.len();
        if let Err(e) = self
            .undo
            .execute(&mut self.scene, Box::new(BatchRemoveCommand::new("Delete Layers", ordered)))
        {
            self.status_message = format!("Delete layer failed: {e}");
        } else {
            if let Some(first) = self.scene.elements.first() {
                self.select_only(first.id);
            } else {
                self.deselect_layer();
            }
            self.selected_keyframe = None;
            self.sync_scene_duration();
            self.status_message = format!("Deleted {count} layer(s)");
        }
    }

    /// Trims selected layer's in-point (`start_time_ms`) to the current playhead.
    pub fn trim_selected_left(&mut self) {
        let Some(id) = self.primary_selection() else {
            return;
        };
        let Some(before) = self.scene.element(id).cloned() else {
            return;
        };
        let t = (self.playhead_ms.round() as i32).clamp(0, before.end_time_ms - 100);
        if t == before.start_time_ms {
            return;
        }
        let mut after = before.clone();
        after.start_time_ms = t;
        self.commit_element_edit("Trim Left", before, after);
        self.status_message = format!("Trimmed layer start to {t} ms");
    }

    /// Trims selected layer's out-point (`end_time_ms`) to the current playhead.
    pub fn trim_selected_right(&mut self) {
        let Some(id) = self.primary_selection() else {
            return;
        };
        let Some(before) = self.scene.element(id).cloned() else {
            return;
        };
        let t = (self.playhead_ms.round() as i32)
            .clamp(before.start_time_ms + 100, self.scene.total_time_ms);
        if t == before.end_time_ms {
            return;
        }
        let mut after = before.clone();
        after.end_time_ms = t;
        after.out_time_ms = t;
        self.commit_element_edit("Trim Right", before, after);
        self.status_message = format!("Trimmed layer end to {t} ms");
    }

    /// Splits the selected layer into two clips at the current playhead time.
    pub fn split_selected_at_playhead(&mut self) {
        let Some(id) = self.primary_selection() else {
            return;
        };
        let Some(before) = self.scene.element(id).cloned() else {
            return;
        };
        let split_t = self.playhead_ms.round() as i32;
        if split_t <= before.start_time_ms + 60 || split_t >= before.end_time_ms - 60 {
            self.status_message = "Move playhead inside the layer clip to split.".to_string();
            return;
        }
        let mut first = before.clone();
        first.end_time_ms = split_t;
        first.out_time_ms = split_t;

        let new_id = self.scene.next_element_id();
        let mut second = before.clone();
        second.id = new_id;
        second.label = format!("{} (Part 2)", before.label);
        second.start_time_ms = split_t;
        second.in_time_ms = split_t;

        self.commit_element_edit("Split Layer (Part 1)", before, first);
        let insert_idx = self.scene.index_of(id).map(|i| i + 1);
        if self
            .undo
            .execute(&mut self.scene, Box::new(AddElementCommand::new(second, insert_idx)))
            .is_ok()
        {
            self.select_only(new_id);
            self.timeline_reveal_selected = true;
            self.status_message = format!("Split layer at {split_t} ms");
        }
    }

    /// Toggles mute (`gain = 0.0` vs `1.0`) for the selected Audio/media layer.
    pub fn toggle_mute_selected(&mut self) {
        let Some(id) = self.primary_selection() else {
            return;
        };
        let Some(before) = self.scene.element(id).cloned() else {
            return;
        };
        let mut after = before.clone();
        let muted = after.gain.value <= 0.001;
        after.gain.value = if muted { 1.0 } else { 0.0 };
        self.commit_element_edit(if muted { "Unmute Layer" } else { "Mute Layer" }, before, after);
        self.status_message = if muted {
            "Layer unmuted".to_string()
        } else {
            "Layer muted".to_string()
        };
    }

    pub fn reorder_layer(&mut self, from: usize, to: usize) {
        if let Err(e) = self
            .undo
            .execute(&mut self.scene, Box::new(ReorderElementCommand::new(from, to)))
        {
            self.status_message = format!("Reorder failed: {e}");
        }
    }

    pub fn set_layer_parent(&mut self, child: ElementId, parent: Option<ElementId>) {
        if let Err(e) = self
            .undo
            .execute(&mut self.scene, Box::new(SetParentCommand::new(child, parent)))
        {
            self.status_message = format!("Parenting rejected: {e}");
        }
    }

    pub fn sync_scene_duration(&mut self) {
        self.scene.recompute_duration_to_fit_layers();
        let max_t = f64::from(self.scene.total_time_ms);
        if self.playhead_ms > max_t {
            self.playhead_ms = max_t;
        }
    }

    pub fn commit_element_edit(&mut self, label: &'static str, before: SceneElement, after: SceneElement) {
        if before == after {
            return;
        }
        if let Err(e) = self
            .undo
            .execute(&mut self.scene, Box::new(ReplaceElementCommand::new(label, before, after)))
        {
            self.status_message = format!("Edit error: {e}");
        } else {
            self.sync_scene_duration();
        }
    }

    pub fn perform_undo(&mut self) {
        match self.undo.undo(&mut self.scene) {
            Ok(true) => {
                self.sync_scene_duration();
                self.status_message = "Undone".to_string();
            }
            Ok(false) => {}
            Err(e) => self.status_message = format!("Undo error: {e}"),
        }
    }

    pub fn perform_redo(&mut self) {
        match self.undo.redo(&mut self.scene) {
            Ok(true) => {
                self.sync_scene_duration();
                self.status_message = "Redone".to_string();
            }
            Ok(false) => {}
            Err(e) => self.status_message = format!("Redo error: {e}"),
        }
    }

    pub fn primary_selection(&self) -> Option<ElementId> {
        self.selected_elements.last().copied()
    }

    pub fn is_selected(&self, id: ElementId) -> bool {
        self.selected_elements.contains(&id)
    }

    pub fn select_only(&mut self, id: ElementId) {
        self.selected_elements.clear();
        self.selected_elements.push(id);
        self.selection_anchor = Some(id);
    }

    pub fn select_toggle(&mut self, id: ElementId) {
        if let Some(pos) = self.selected_elements.iter().position(|&x| x == id) {
            self.selected_elements.remove(pos);
            if self.selection_anchor == Some(id) {
                self.selection_anchor = self.selected_elements.last().copied();
            }
        } else {
            self.selected_elements.push(id);
            self.selection_anchor = Some(id);
        }
    }

    pub fn select_range_to(&mut self, target_id: ElementId) {
        let Some(target_idx) = self.scene.index_of(target_id) else {
            return;
        };
        let anchor_idx = self
            .selection_anchor
            .and_then(|aid| self.scene.index_of(aid))
            .unwrap_or(target_idx);
        let lo = anchor_idx.min(target_idx);
        let hi = anchor_idx.max(target_idx);
        self.selected_elements = self.scene.elements[lo..=hi].iter().map(|e| e.id).collect();
    }

    pub fn handle_layer_click(&mut self, id: ElementId, ctrl_held: bool, shift_held: bool) {
        if shift_held {
            self.select_range_to(id);
        } else if ctrl_held {
            self.select_toggle(id);
        } else {
            self.select_only(id);
        }
    }

    /// Returns selected IDs ordered front-to-back matching `scene.elements` (`0` = frontmost).
    pub fn selected_elements_ordered(&self) -> Vec<ElementId> {
        self.scene
            .elements
            .iter()
            .filter(|e| self.selected_elements.contains(&e.id))
            .map(|e| e.id)
            .collect()
    }

    /// Returns the group ID when exactly one `SceneElementType::Scene` group is selected.
    pub fn selected_group_id(&self) -> Option<ElementId> {
        if self.selected_elements.len() != 1 {
            return None;
        }
        let id = self.selected_elements[0];
        let el = self.scene.element(id)?;
        (el.element_type == SceneElementType::Scene && el.nested_scene.is_some()).then_some(id)
    }

    /// Wraps `>= 2` selected layers into a `Group`, `Mask Group`, or `Exclude Group` atomically.
    pub fn group_selected(&mut self, mode: GroupMode) {
        let ordered = self.selected_elements_ordered();
        if ordered.len() < 2 {
            self.status_message = "Select at least 2 layers to group.".to_string();
            return;
        }
        let group_id = self.scene.next_element_id();
        let label = match mode {
            GroupMode::Normal => format!("Group {group_id}"),
            GroupMode::Mask => format!("Mask Group {group_id}"),
            GroupMode::Exclude => format!("Exclude Group {group_id}"),
        };
        let cmd = GroupElementsCommand::new(ordered, group_id, mode, label.clone());
        match self.undo.execute(&mut self.scene, Box::new(cmd)) {
            Ok(()) => {
                self.select_only(group_id);
                self.timeline_reveal_selected = true;
                self.sync_scene_duration();
                self.status_message = format!("Created '{label}'");
            }
            Err(e) => self.status_message = format!("Group failed: {e}"),
        }
    }

    /// Dissolves the selected group back into the current scene atomically.
    pub fn ungroup_selected(&mut self) {
        let Some(gid) = self.selected_group_id() else {
            self.status_message = "Select a single group layer to ungroup.".to_string();
            return;
        };
        let mut cmd = UngroupElementCommand::new(gid);
        match cmd.apply(&mut self.scene) {
            Ok(()) => {
                let restored = cmd.restored_child_ids().to_vec();
                // Undo the direct apply before executing through UndoStack cleanly.
                let _ = cmd.undo(&mut self.scene);
                if let Err(e) = self.undo.execute(&mut self.scene, Box::new(cmd)) {
                    self.status_message = format!("Ungroup failed: {e}");
                    return;
                }
                self.selected_elements = restored;
                self.selection_anchor = self.selected_elements.first().copied();
                self.timeline_reveal_selected = true;
                self.sync_scene_duration();
                self.status_message = "Ungrouped layers".to_string();
            }
            Err(e) => self.status_message = format!("Ungroup failed: {e}"),
        }
    }

    /// Enters a nested Group scene so its child layers can be edited directly.
    pub fn enter_group(&mut self, group_id: ElementId) {
        let Some(nested) = self
            .scene
            .element(group_id)
            .and_then(|e| e.nested_scene.clone())
        else {
            return;
        };
        let prev_sel = self.selected_elements.clone();
        let prev_scene = std::mem::replace(&mut self.scene, *nested);
        self.group_nav_stack.push((group_id, prev_scene, prev_sel));
        self.selected_elements = self.scene.elements.first().map(|e| vec![e.id]).unwrap_or_default();
        self.selection_anchor = self.primary_selection();
        self.selected_keyframe = None;
        self.playhead_ms = 0.0;
        self.status_message = format!("Editing group '{}'", self.scene.title);
    }

    /// Saves edits back into the parent group slot and returns up one level.
    pub fn exit_group(&mut self) {
        let Some((group_id, mut parent_scene, prev_sel)) = self.group_nav_stack.pop() else {
            return;
        };
        let edited_sub = std::mem::replace(&mut self.scene, parent_scene.clone());
        if let Some(group_el) = parent_scene.element_mut(group_id) {
            group_el.nested_scene = Some(Box::new(edited_sub));
        }
        self.scene = parent_scene;
        self.selected_elements = prev_sel;
        self.selection_anchor = self.selected_elements.last().copied();
        self.selected_keyframe = None;
        self.status_message = format!("Returned to '{}'", self.scene.title);
    }

    /// Commits a multi-layer edit atomically to `UndoStack`.
    pub fn commit_batch_edit(&mut self, label: &'static str, edits: Vec<(SceneElement, SceneElement)>) {
        if edits.is_empty() {
            return;
        }
        if let Err(e) = self
            .undo
            .execute(&mut self.scene, Box::new(BatchReplaceCommand::new(label, edits)))
        {
            self.status_message = format!("Batch edit error: {e}");
        } else {
            self.sync_scene_duration();
        }
    }

    pub fn is_keyframe_context_active(&self, el_id: ElementId, prop: AnimProp) -> bool {
        if !self.is_selected(el_id) {
            return false;
        }
        match self.inspector_tab {
            InspectorTab::MoveTransform => matches!(
                prop,
                AnimProp::Location
                    | AnimProp::Pivot
                    | AnimProp::Scale
                    | AnimProp::Rotation
                    | AnimProp::Opacity
                    | AnimProp::Skew
            ),
            InspectorTab::Text => matches!(
                prop,
                AnimProp::TextSize | AnimProp::TextLineHeight | AnimProp::TextTracking
            ),
            InspectorTab::BlendingOpacity => matches!(prop, AnimProp::Opacity),
            InspectorTab::ColorFill | InspectorTab::BorderShadow | InspectorTab::Effects => false,
        }
    }

    pub fn is_effect_keyframe_context_active(&self, el_id: ElementId, instance_id: u64) -> bool {
        self.is_selected(el_id)
            && self.inspector_tab == InspectorTab::Effects
            && self.selected_effect_instance == Some(instance_id)
    }

    pub fn deselect_layer(&mut self) {
        self.selected_elements.clear();
        self.selection_anchor = None;
        self.selected_keyframe = None;
        self.selected_keyframes.clear();
        self.selected_effect_instance = None;
    }

    /// Applies an eyedropper-sampled sRGB color to the requested target and records it in `UndoStack`.
    pub fn apply_eyedropper_color(&mut self, target: EyedropperTarget, color: Color) {
        match target {
            EyedropperTarget::SceneBackground => {
                self.scene.background = Color::rgba(color.r, color.g, color.b, 1.0);
                self.status_message = format!("Picked background {}", color.to_hex());
            }
            EyedropperTarget::LayerFill => {
                let Some(id) = self.primary_selection() else {
                    return;
                };
                let Some(before) = self.scene.element(id).cloned() else {
                    return;
                };
                let mut after = before.clone();
                let local_t = after.local_time_ms(self.playhead_ms);
                after.fill_type = dm_core::FillType::Color;
                let cur_a = after.fill_color.evaluate(local_t).a;
                let picked = Color::rgba(color.r, color.g, color.b, cur_a.max(0.05));
                if let Some(kf) = after
                    .fill_color
                    .keyframes
                    .iter_mut()
                    .find(|k| (k.time_ms - local_t).abs() <= 1.0)
                {
                    kf.value = picked;
                } else {
                    after.fill_color.value = picked;
                }
                self.commit_element_edit("Pick Fill Color", before, after);
                self.status_message = format!("Picked fill {}", picked.to_hex());
            }
            EyedropperTarget::BorderColor => {
                let Some(id) = self.primary_selection() else {
                    return;
                };
                let Some(before) = self.scene.element(id).cloned() else {
                    return;
                };
                let mut after = before.clone();
                if let Some(st) = after.stroke.as_mut() {
                    st.value.color = Color::rgba(color.r, color.g, color.b, 1.0);
                    self.commit_element_edit("Pick Border Color", before, after);
                    self.status_message = format!("Picked border {}", color.to_hex());
                }
            }
            EyedropperTarget::ShadowColor => {
                let Some(id) = self.primary_selection() else {
                    return;
                };
                let Some(before) = self.scene.element(id).cloned() else {
                    return;
                };
                let mut after = before.clone();
                if let Some(sh) = after.drop_shadow.as_mut() {
                    sh.value.color = Color::rgba(color.r, color.g, color.b, 1.0);
                    self.commit_element_edit("Pick Shadow Color", before, after);
                    self.status_message = format!("Picked shadow {}", color.to_hex());
                }
            }
            EyedropperTarget::GlowColor => {
                let Some(id) = self.primary_selection() else {
                    return;
                };
                let Some(before) = self.scene.element(id).cloned() else {
                    return;
                };
                let mut after = before.clone();
                if let Some(gl) = after
                    .borders
                    .iter_mut()
                    .find(|b| b.value.decoration_type == dm_core::EdgeDecorationType::Glow)
                {
                    gl.value.color = Color::rgba(color.r, color.g, color.b, 1.0);
                    self.commit_element_edit("Pick Glow Color", before, after);
                    self.status_message = format!("Picked glow {}", color.to_hex());
                }
            }
            EyedropperTarget::TextBgPillColor => {
                let Some(id) = self.primary_selection() else {
                    return;
                };
                let Some(before) = self.scene.element(id).cloned() else {
                    return;
                };
                let mut after = before.clone();
                if let Some(txt) = after.text.as_mut() {
                    let a = txt.bg_highlight_color.a;
                    txt.bg_highlight_color = Color::rgba(color.r, color.g, color.b, a.max(0.1));
                    self.commit_element_edit("Pick Text Pill Color", before, after);
                    self.status_message = format!("Picked text pill {}", color.to_hex());
                }
            }
        }
    }

    pub fn step_frame(&mut self, delta_frames: i32) {
        let frame_ms = 1000.0 / self.scene.fps().max(1.0);
        let next = self.playhead_ms + frame_ms * f64::from(delta_frames);
        self.playhead_ms = next.clamp(0.0, f64::from(self.scene.total_time_ms));
        self.timeline_reveal_playhead = true;
    }

    /// Selects a single keyframe (replacing any prior multi-keyframe selection).
    pub fn select_single_keyframe(&mut self, sk: SelectedKeyframe) {
        self.selected_keyframe = Some(sk);
        self.selected_keyframes = vec![sk];
    }

    /// Toggles a keyframe in the multi-keyframe selection (`Shift+Click` on Timeline).
    pub fn toggle_keyframe_selection(&mut self, sk: SelectedKeyframe) {
        if let Some(pos) = self.selected_keyframes.iter().position(|k| *k == sk) {
            self.selected_keyframes.remove(pos);
            self.selected_keyframe = self.selected_keyframes.last().copied();
        } else {
            self.selected_keyframes.push(sk);
            self.selected_keyframe = Some(sk);
        }
    }

    pub fn is_keyframe_selected(&self, sk: SelectedKeyframe) -> bool {
        self.selected_keyframe == Some(sk) || self.selected_keyframes.contains(&sk)
    }

    pub fn clear_keyframe_selection(&mut self) {
        self.selected_keyframe = None;
        self.selected_keyframes.clear();
    }

    /// Copies the currently selected keyframe's property, value, and easing curve.
    pub fn copy_selected_keyframe(&mut self) -> bool {
        let Some(sk) = self
            .selected_keyframe
            .filter(|sk| self.is_keyframe_context_active(sk.element_id, sk.prop))
        else {
            return false;
        };
        let Some(el) = self.scene.element(sk.element_id) else {
            return false;
        };
        let copied = match sk.prop {
            AnimProp::Location => el
                .transform
                .location
                .keyframes
                .get(sk.index)
                .map(|k| (CopiedKeyframeValue::Vec3(k.value), k.easing.clone())),
            AnimProp::Pivot => el
                .transform
                .pivot
                .keyframes
                .get(sk.index)
                .map(|k| (CopiedKeyframeValue::Vec2(k.value), k.easing.clone())),
            AnimProp::Scale => el
                .transform
                .scale
                .keyframes
                .get(sk.index)
                .map(|k| (CopiedKeyframeValue::Vec2(k.value), k.easing.clone())),
            AnimProp::Rotation => el
                .transform
                .rotation
                .keyframes
                .get(sk.index)
                .map(|k| (CopiedKeyframeValue::Float(k.value), k.easing.clone())),
            AnimProp::Opacity => el
                .transform
                .opacity
                .keyframes
                .get(sk.index)
                .map(|k| (CopiedKeyframeValue::Float(k.value), k.easing.clone())),
            AnimProp::Skew => el
                .transform
                .skew
                .keyframes
                .get(sk.index)
                .map(|k| (CopiedKeyframeValue::Vec2(k.value), k.easing.clone())),
            AnimProp::TextSize => el.text.as_ref().and_then(|t| {
                t.size
                    .keyframes
                    .get(sk.index)
                    .map(|k| (CopiedKeyframeValue::Float(k.value), k.easing.clone()))
            }),
            AnimProp::TextLineHeight => el.text.as_ref().and_then(|t| {
                t.line_height
                    .keyframes
                    .get(sk.index)
                    .map(|k| (CopiedKeyframeValue::Float(k.value), k.easing.clone()))
            }),
            AnimProp::TextTracking => el.text.as_ref().and_then(|t| {
                t.tracking
                    .keyframes
                    .get(sk.index)
                    .map(|k| (CopiedKeyframeValue::Float(k.value), k.easing.clone()))
            }),
        };
        if let Some((val, easing)) = copied {
            self.keyframe_clipboard = Some((sk.prop, val, easing));
            self.status_message = format!("Copied {:?} keyframe", sk.prop);
            true
        } else {
            false
        }
    }

    /// Pastes the copied keyframe onto the selected layer at the current playhead time.
    pub fn paste_keyframe_at_playhead(&mut self) -> bool {
        let Some((prop, val, easing)) = self.keyframe_clipboard.clone() else {
            return false;
        };
        let Some(sel_id) = self.primary_selection() else {
            self.status_message = "Select a layer before pasting keyframe".to_string();
            return false;
        };
        let Some(before) = self.scene.element(sel_id).cloned() else {
            return false;
        };
        let mut after = before.clone();
        let dur_ms = f64::from((after.end_time_ms - after.start_time_ms).max(0));
        let local_t = (self.playhead_ms - f64::from(after.start_time_ms)).clamp(0.0, dur_ms);
        let ok = match (prop, val) {
            (AnimProp::Location, CopiedKeyframeValue::Vec3(v)) => after
                .transform
                .location
                .set_keyframe(Keyframe::new(v, local_t).with_easing(easing), 0.5)
                .is_ok(),
            (AnimProp::Pivot, CopiedKeyframeValue::Vec2(v)) => after
                .transform
                .pivot
                .set_keyframe(Keyframe::new(v, local_t).with_easing(easing), 0.5)
                .is_ok(),
            (AnimProp::Scale, CopiedKeyframeValue::Vec2(v)) => after
                .transform
                .scale
                .set_keyframe(Keyframe::new(v, local_t).with_easing(easing), 0.5)
                .is_ok(),
            (AnimProp::Rotation, CopiedKeyframeValue::Float(f)) => after
                .transform
                .rotation
                .set_keyframe(Keyframe::new(f, local_t).with_easing(easing), 0.5)
                .is_ok(),
            (AnimProp::Opacity, CopiedKeyframeValue::Float(f)) => after
                .transform
                .opacity
                .set_keyframe(
                    Keyframe::new(f.clamp(0.0, 1.0), local_t).with_easing(easing),
                    0.5,
                )
                .is_ok(),
            (AnimProp::Skew, CopiedKeyframeValue::Vec2(v)) => after
                .transform
                .skew
                .set_keyframe(Keyframe::new(v, local_t).with_easing(easing), 0.5)
                .is_ok(),
            (AnimProp::TextSize, CopiedKeyframeValue::Float(f)) => after
                .text
                .as_mut()
                .is_some_and(|t| {
                    t.size
                        .set_keyframe(Keyframe::new(f.max(1.0), local_t).with_easing(easing), 0.5)
                        .is_ok()
                }),
            (AnimProp::TextLineHeight, CopiedKeyframeValue::Float(f)) => after
                .text
                .as_mut()
                .is_some_and(|t| {
                    t.line_height
                        .set_keyframe(Keyframe::new(f, local_t).with_easing(easing), 0.5)
                        .is_ok()
                }),
            (AnimProp::TextTracking, CopiedKeyframeValue::Float(f)) => after
                .text
                .as_mut()
                .is_some_and(|t| {
                    t.tracking
                        .set_keyframe(Keyframe::new(f, local_t).with_easing(easing), 0.5)
                        .is_ok()
                }),
            _ => false,
        };
        if ok {
            self.commit_element_edit("Paste Keyframe", before, after);
            self.timeline_reveal_playhead = true;
            self.status_message = format!("Pasted {:?} keyframe at {:.0} ms", prop, local_t);
            true
        } else {
            self.status_message = format!("Cannot paste {:?} keyframe onto this layer", prop);
            false
        }
    }

    /// Jumps playhead directly to the end (`end_time_ms`) of the selected layer
    /// (or the composition end when no layer is selected).
    pub fn jump_to_layer_end(&mut self) {
        let max_ms = f64::from(self.scene.total_time_ms.max(0));
        let (target_ms, label) = if let Some(el) =
            self.primary_selection().and_then(|id| self.scene.element(id))
        {
            (f64::from(el.end_time_ms).clamp(0.0, max_ms), Some(el.label.clone()))
        } else {
            (max_ms, None)
        };
        self.playhead_ms = target_ms;
        self.timeline_reveal_playhead = true;
        if self.is_playing {
            self.audio_clock.seek_ms(target_ms);
        }
        self.status_message = match label {
            Some(name) => format!("Jumped to end of '{name}' ({:.0} ms)", target_ms),
            None => format!("Jumped to end of composition ({:.0} ms)", target_ms),
        };
    }

    /// Jumps playhead directly to the start (`start_time_ms`) of the selected layer
    /// (or `0 ms` when no layer is selected).
    pub fn jump_to_layer_start(&mut self) {
        let max_ms = f64::from(self.scene.total_time_ms.max(0));
        let (target_ms, label) = if let Some(el) =
            self.primary_selection().and_then(|id| self.scene.element(id))
        {
            (f64::from(el.start_time_ms).clamp(0.0, max_ms), Some(el.label.clone()))
        } else {
            (0.0, None)
        };
        self.playhead_ms = target_ms;
        self.timeline_reveal_playhead = true;
        if self.is_playing {
            self.audio_clock.seek_ms(target_ms);
        }
        self.status_message = match label {
            Some(name) => format!("Jumped to start of '{name}' ({:.0} ms)", target_ms),
            None => "Jumped to start of composition (0 ms)".to_string(),
        };
    }

    /// Toggles distraction-free fullscreen preview and requests OS window fullscreen.
    pub fn set_fullscreen_preview(&mut self, ctx: &egui::Context, enabled: bool) {
        if self.fullscreen_preview == enabled {
            return;
        }
        self.fullscreen_preview = enabled;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(enabled));
        if enabled {
            self.viewport.zoom = 1.0;
            self.viewport.pan = Vec2::ZERO;
            self.status_message = "Fullscreen Preview (press F11 or Esc to exit)".to_string();
        } else {
            self.status_message = "Exited Fullscreen Preview".to_string();
        }
    }

    pub fn format_timecode(ms: f64, fps: f64) -> String {
        let total_sec = (ms / 1000.0).max(0.0);
        let mins = (total_sec / 60.0).floor() as u32;
        let secs = (total_sec % 60.0).floor() as u32;
        let frame = ((total_sec.fract()) * fps.max(1.0)).floor() as u32;
        format!("{mins:02}:{secs:02}:{frame:02}")
    }

    pub fn tag_color(tag: ElementTag) -> egui::Color32 {
        match tag {
            ElementTag::None => egui::Color32::from_rgb(90, 96, 112),
            ElementTag::Ruby => egui::Color32::from_rgb(200, 42, 86),
            ElementTag::Red => egui::Color32::from_rgb(230, 72, 72),
            ElementTag::Orange => egui::Color32::from_rgb(240, 145, 55),
            ElementTag::Yellow => egui::Color32::from_rgb(235, 200, 58),
            ElementTag::Green => egui::Color32::from_rgb(76, 195, 112),
            ElementTag::Blue => egui::Color32::from_rgb(70, 150, 245),
            ElementTag::DarkBlue => egui::Color32::from_rgb(48, 86, 185),
            ElementTag::Purple => egui::Color32::from_rgb(155, 96, 225),
            ElementTag::Magenta => egui::Color32::from_rgb(222, 84, 182),
            ElementTag::Gray => egui::Color32::from_rgb(132, 138, 150),
            ElementTag::Black => egui::Color32::from_rgb(40, 42, 48),
        }
    }

    /// Probes and imports a media file (image/video/audio) onto the timeline.
    pub fn import_media_path(&mut self, path: &Path) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let path_str = path.to_string_lossy().to_string();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Media")
            .to_string();

        self.config.push_recent_media(path_str.clone());
        self.save_config();

        let is_audio = matches!(ext.as_str(), "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac");
        if is_audio {
            self.import_audio_path(path);
            return;
        }

        let probed = probe_media(path).ok();
        let duration_ms = probed
            .as_ref()
            .map(|m| m.duration_ms.max(100) as i32)
            .unwrap_or(5000);
        let id = self.scene.next_element_id();
        let mut el = SceneElement::new(id, file_name, SceneElementType::Shape);
        el.fill_type = dm_core::FillType::Media;
        el.fill_media = Some(path_str.clone());
        el.end_time_ms = duration_ms.max(100);
        el.out_time_ms = el.end_time_ms;

        if let Some(m) = probed {
            self.scene.media_info.insert(
                path_str,
                MediaInfo {
                    path: m.path,
                    width: m.width,
                    height: m.height,
                    duration_ms: m.duration_ms,
                    has_audio: m.has_audio,
                    has_video: m.has_video,
                },
            );
        }

        if let Err(e) = self
            .undo
            .execute(&mut self.scene, Box::new(AddElementCommand::new(el, Some(0))))
        {
            self.status_message = format!("Import failed: {e}");
        } else {
            self.select_only(id);
            self.timeline_reveal_selected = true;
            self.sync_scene_duration();
            self.status_message = format!("Imported media layer #{id}");
        }
    }

    /// Extracts audio PCM via FFmpeg, builds timeline waveform peaks, and initializes the `cpal` AudioClock.
    pub fn import_audio_path(&mut self, path: &Path) {
        let path_str = path.to_string_lossy().to_string();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Audio")
            .to_string();

        let id = self.scene.next_element_id();
        let mut el = SceneElement::new(id, name, SceneElementType::Audio);
        el.audio_src = Some(path_str.clone());
        el.tag = ElementTag::Green;

        match extract_audio_pcm_f32(path, 48_000, 2) {
            Ok(buf) => {
                let dur_ms = (buf.duration_ms().round() as i32).max(100);
                el.end_time_ms = dur_ms.min(self.scene.total_time_ms.max(dur_ms));
                el.out_time_ms = el.end_time_ms;
                let peaks = compute_waveform_peaks(&buf.samples, buf.channels, 240);
                self.waveforms.insert(id, peaks);
                if let Ok(clock) =
                    AudioClock::open_with_buffer(Arc::new(buf), self.config.audio_resampler)
                {
                    self.audio_clock = clock;
                }
                self.status_message = format!("Imported audio #{id} with waveform & audio clock");
            }
            Err(e) => {
                self.status_message = format!("Audio decode failed: {e}");
            }
        }

        if let Err(e) = self
            .undo
            .execute(&mut self.scene, Box::new(AddElementCommand::new(el, Some(0))))
        {
            self.status_message = format!("Audio layer add failed: {e}");
        } else {
            self.select_only(id);
            self.timeline_reveal_selected = true;
            self.sync_scene_duration();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn live_sync_hot_reloads_external_change_and_preserves_view_state() {
        let tmp = std::env::temp_dir().join(format!("mosyn_livesync_test_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).expect("create temp dir");
        let bundle_path = tmp.join("project.dmproj");

        let mut scene = Scene::new("Sync Test", 1280, 720, 3000, 6000);
        scene.elements.push(SceneElement::new(1, "Original", SceneElementType::Shape));
        save_bundle(&bundle_path, &scene, &BTreeMap::new()).expect("save initial bundle");

        let mut ctrl = EditorController::load_or_default();
        // Confine test index writes strictly inside `tmp` so real user data is untouched.
        ctrl.paths = AppPaths::from_roots(&tmp.join("cfg"), &tmp.join("data"), &tmp.join("cache"));
        ctrl.paths.ensure_all().expect("ensure temp app paths");
        ctrl.index = ProjectIndex::new();
        ctrl.open_bundle_path(&bundle_path);
        assert_eq!(ctrl.scene.elements.len(), 1);
        assert!(ctrl.live_sync_enabled);

        // Set user navigation state that MUST be preserved across Live Sync reload.
        ctrl.playhead_ms = 1234.0;
        ctrl.timeline_zoom = 0.42;
        ctrl.timeline_scroll_ms = 500.0;
        ctrl.timeline_scroll_y = 64.0;
        ctrl.viewport.zoom = 1.75;
        ctrl.viewport.pan = Vec2::new(40.0, -25.0);
        ctrl.select_only(1);

        // Self-save stamp matches: poll must NOT trigger a reload.
        ctrl.live_sync_next_poll = None;
        assert!(!ctrl.poll_live_sync());

        // Simulate external MCP edit writing a new layer atomically.
        std::thread::sleep(Duration::from_millis(20));
        let mut ext_scene = scene.clone();
        let mut txt = SceneElement::new(2, "AI Added Text", SceneElementType::Text);
        if let Some(t) = txt.text.as_mut() {
            t.content = "Hello Live Sync!".to_string();
        }
        ext_scene.elements.insert(0, txt);
        save_bundle(&bundle_path, &ext_scene, &BTreeMap::new()).expect("save external update");

        // First poll detects change and enters debounce.
        ctrl.live_sync_next_poll = None;
        assert!(!ctrl.poll_live_sync());
        assert!(ctrl.live_sync_pending_since.is_some());

        // After debounce, poll reloads the new scene while keeping view state intact.
        std::thread::sleep(Duration::from_millis(75));
        ctrl.live_sync_next_poll = None;
        assert!(ctrl.poll_live_sync());
        assert_eq!(ctrl.scene.elements.len(), 2);
        assert_eq!(ctrl.scene.elements[0].label, "AI Added Text");
        assert_eq!(ctrl.status_message, "Live Sync: updated from disk");
        assert!(ctrl.is_live_sync_flashing());
        assert_eq!(ctrl.playhead_ms, 1234.0);
        assert_eq!(ctrl.timeline_zoom, 0.42);
        assert_eq!(ctrl.timeline_scroll_ms, 500.0);
        assert_eq!(ctrl.timeline_scroll_y, 64.0);
        assert_eq!(ctrl.viewport.zoom, 1.75);
        assert_eq!(ctrl.viewport.pan, Vec2::new(40.0, -25.0));
        assert!(ctrl.is_selected(1));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn keyframe_interaction_gates_require_layer_focus_and_matching_context() {
        let mut ctrl = EditorController::load_or_default();
        let mut el1 = SceneElement::new(1, "Layer 1", SceneElementType::Text);
        el1.id = 1;
        let mut el2 = SceneElement::new(2, "Layer 2", SceneElementType::Shape);
        el2.id = 2;
        ctrl.scene.elements = vec![el1, el2];
        ctrl.deselect_layer();

        // 1. No layer selected -> everything locked
        assert!(!ctrl.is_keyframe_context_active(1, AnimProp::Location));
        assert!(!ctrl.is_keyframe_context_active(1, AnimProp::TextSize));
        assert!(!ctrl.is_effect_keyframe_context_active(1, 10));

        // 2. Select Layer 1, tab MoveTransform -> only transform props unlocked on Layer 1
        ctrl.select_only(1);
        ctrl.inspector_tab = InspectorTab::MoveTransform;
        assert!(ctrl.is_keyframe_context_active(1, AnimProp::Location));
        assert!(ctrl.is_keyframe_context_active(1, AnimProp::Rotation));
        assert!(ctrl.is_keyframe_context_active(1, AnimProp::Opacity));
        assert!(!ctrl.is_keyframe_context_active(1, AnimProp::TextSize));
        assert!(!ctrl.is_keyframe_context_active(2, AnimProp::Location)); // Layer 2 unselected!

        // 3. Switch to ColorFill -> transform & text keyframes locked
        ctrl.inspector_tab = InspectorTab::ColorFill;
        assert!(!ctrl.is_keyframe_context_active(1, AnimProp::Location));
        assert!(!ctrl.is_keyframe_context_active(1, AnimProp::TextSize));

        // 4. Switch to Text -> only text props unlocked on Layer 1
        ctrl.inspector_tab = InspectorTab::Text;
        assert!(ctrl.is_keyframe_context_active(1, AnimProp::TextSize));
        assert!(ctrl.is_keyframe_context_active(1, AnimProp::TextTracking));
        assert!(!ctrl.is_keyframe_context_active(1, AnimProp::Location));

        // 5. Switch to Effects -> only focused effect instance on selected layer is unlocked
        ctrl.inspector_tab = InspectorTab::Effects;
        ctrl.selected_effect_instance = Some(10);
        assert!(!ctrl.is_keyframe_context_active(1, AnimProp::Location));
        assert!(ctrl.is_effect_keyframe_context_active(1, 10));
        assert!(!ctrl.is_effect_keyframe_context_active(1, 11));
        assert!(!ctrl.is_effect_keyframe_context_active(2, 10));
    }

    #[test]
    fn arrow_jump_targets_selected_layer_bounds_or_scene_bounds() {
        let mut ctrl = EditorController::load_or_default();
        ctrl.scene.total_time_ms = 10_000;
        let mut el = SceneElement::new(7, "Clip A", SceneElementType::Shape);
        el.id = 7;
        el.start_time_ms = 2_400;
        el.end_time_ms = 6_800;
        ctrl.scene.elements = vec![el];

        // Selected layer: Up -> end_time_ms, Down -> start_time_ms
        ctrl.select_only(7);
        ctrl.playhead_ms = 1_000.0;
        ctrl.jump_to_layer_end();
        assert!((ctrl.playhead_ms - 6_800.0).abs() < 1e-6);
        assert!(ctrl.timeline_reveal_playhead);

        ctrl.timeline_reveal_playhead = false;
        ctrl.jump_to_layer_start();
        assert!((ctrl.playhead_ms - 2_400.0).abs() < 1e-6);
        assert!(ctrl.timeline_reveal_playhead);

        // No selection: Up -> composition end, Down -> 0 ms
        ctrl.deselect_layer();
        ctrl.jump_to_layer_end();
        assert!((ctrl.playhead_ms - 10_000.0).abs() < 1e-6);
        ctrl.jump_to_layer_start();
        assert!((ctrl.playhead_ms - 0.0).abs() < 1e-6);
    }

    #[test]
    fn keyframe_copy_paste_at_playhead_with_undo() {
        let mut ctrl = EditorController::load_or_default();
        ctrl.scene.total_time_ms = 5_000;
        let mut el = SceneElement::new(10, "Animated", SceneElementType::Shape);
        el.id = 10;
        el.start_time_ms = 1_000;
        el.end_time_ms = 4_000;
        el.transform
            .rotation
            .set_keyframe(Keyframe::new(45.0, 0.0).with_easing(Easing::EASE_IN_OUT), 0.5)
            .unwrap();
        ctrl.scene.elements = vec![el];

        ctrl.select_only(10);
        ctrl.inspector_tab = InspectorTab::MoveTransform;
        ctrl.selected_keyframe = Some(SelectedKeyframe {
            element_id: 10,
            prop: AnimProp::Rotation,
            index: 0,
        });
        assert!(ctrl.copy_selected_keyframe());

        ctrl.playhead_ms = 2_500.0; // local_t = 1500ms
        assert!(ctrl.paste_keyframe_at_playhead());
        let kfs = &ctrl.scene.element(10).unwrap().transform.rotation.keyframes;
        assert_eq!(kfs.len(), 2);
        assert!((kfs[1].time_ms - 1_500.0).abs() < 1e-4);
        assert!((kfs[1].value - 45.0).abs() < 1e-4);
        assert_eq!(kfs[1].easing, Easing::EASE_IN_OUT);

        ctrl.perform_undo();
        assert_eq!(ctrl.scene.element(10).unwrap().transform.rotation.keyframes.len(), 1);
    }
}

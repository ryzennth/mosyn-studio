//! Mosyn Studio: Local configuration, project index, `.dmproj` ZIP bundle persistence,
//! schema migration, atomic writes, zip-slip protection, effect registry, presets, and cache management.

pub mod atomic;
pub mod autosave;
pub mod bundle;
pub mod cache;
pub mod config;
pub mod effect_registry;
pub mod error;
pub mod font_manager;
pub mod index;
pub mod platform;
pub mod portable;
pub mod xml_template;

pub use atomic::{atomic_write_bytes, sanitize_relative_path};
pub use autosave::{
    autosave_dir_from_root, clear_autosave, load_latest_autosave, peek_autosave_metadata,
    resolve_autosave_dir, write_autosave_snapshot, AutosaveMetadata, AUTOSAVE_BUNDLE_NAME,
    AUTOSAVE_META_NAME,
};
pub use bundle::{
    extract_assets_to, load_bundle, migrate_scene_value, save_bundle, BundleManifest, LoadedBundle,
    BUNDLE_ASSETS_PREFIX, BUNDLE_MANIFEST_NAME, BUNDLE_SCENE_NAME,
};
pub use cache::CacheManager;
pub use config::{
    default_projects_dir, ensure_default_projects_dir, migrate_legacy_roots,
    resolve_default_projects_dir, AppConfig, AppPaths, AudioResampler, PreviewScale,
    ThumbBoundsMode, UiTheme,
};
pub use effect_registry::{
    list_effect_presets, list_local_elements, load_effect_preset, save_effect_preset,
    save_local_element, EffectRegistry, LoadedEffect,
};
pub use error::StorageError;
pub use font_manager::{
    collect_bundled_fonts, restore_bundled_fonts, validate_font_bytes, FontCategory, FontEntry,
    FontManager, BUNDLED_FONTS_PREFIX,
};
pub use index::{scan_projects_dir, ProjectIndex, ProjectSummary};
pub use platform::{FileDialogProvider, NoopFileDialogProvider};
pub use portable::{
    collect_assets_into_dir, find_missing_media, relink_media_path, resolve_media_path,
    CollectAssetsReport, MissingMediaRef,
};
pub use xml_template::{
    export_scene_to_xml, import_scene_from_xml, load_xml_template, save_xml_template,
    MAX_XML_BYTES, MAX_XML_DEPTH, MAX_XML_ELEMENTS, XML_TEMPLATE_VERSION,
};

//! Mosyn Studio: Standardized Plugin SDK contracts, local Plugin Manager,
//! offline-first Plugin Store catalog client, SHA-256 verification, and Sidecar JSON-RPC host runner.

pub mod error;
pub mod manifest;
pub mod registry;
pub mod runner;
pub mod sha256;
pub mod store;

pub use error::PluginError;
pub use manifest::{
    scaffold_starter_plugin, validate_plugin_id, validate_safe_url, validate_sha256_hex,
    PluginKind, PluginManifest, PluginModelSpec, PluginPermission, PLUGIN_API_VERSION,
    PLUGIN_MANIFEST_FILE,
};
pub use registry::{
    resolve_plugins_dir, InstalledPlugin, PluginRegistry, PluginStateEntry, PluginsState,
    MAX_ARCHIVE_FILES, MAX_EXTRACTED_BYTES, MAX_PLUGIN_ZIP_BYTES, PLUGINS_STATE_FILE,
};
pub use runner::{
    query_sidecar_info, run_sidecar_command, PluginInfoResponse, PluginRunRequest,
    PluginRunResponse,
};
pub use sha256::{sha256_file_hex, sha256_hex};
pub use store::{
    download_plugin_zip_verified, fetch_catalog, resolve_store_url, StoreCatalog,
    StorePluginEntry, DEFAULT_PLUGIN_STORE_URL, STORE_SCHEMA_VERSION,
};

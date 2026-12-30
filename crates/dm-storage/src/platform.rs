//! Lightweight OS abstraction traits preparing **Mosyn Studio** for Android / tablet ports.

use std::path::PathBuf;

/// Cross-platform file picker abstraction (desktop uses `rfd`; Android uses SAF / Document Picker).
pub trait FileDialogProvider: Send + Sync {
    fn pick_open_file(&self, filter_label: &str, extensions: &[&str]) -> Option<PathBuf>;
    fn pick_save_file(
        &self,
        default_name: &str,
        filter_label: &str,
        extensions: &[&str],
    ) -> Option<PathBuf>;
}

/// No-op fallback provider for headless/test/Android-stub environments.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopFileDialogProvider;

impl FileDialogProvider for NoopFileDialogProvider {
    fn pick_open_file(&self, _filter_label: &str, _extensions: &[&str]) -> Option<PathBuf> {
        None
    }

    fn pick_save_file(
        &self,
        _default_name: &str,
        _filter_label: &str,
        _extensions: &[&str],
    ) -> Option<PathBuf> {
        None
    }
}

//! Desktop OS implementations of lightweight cross-platform traits (`dm-storage`).

use std::path::PathBuf;

use dm_storage::FileDialogProvider;

/// Windows/desktop file dialog backed by `rfd`.
#[derive(Debug, Default, Clone, Copy)]
pub struct DesktopFileDialogProvider;

impl FileDialogProvider for DesktopFileDialogProvider {
    fn pick_open_file(&self, filter_label: &str, extensions: &[&str]) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(filter_label, extensions)
            .pick_file()
    }

    fn pick_save_file(
        &self,
        default_name: &str,
        filter_label: &str,
        extensions: &[&str],
    ) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter(filter_label, extensions)
            .save_file()
    }
}

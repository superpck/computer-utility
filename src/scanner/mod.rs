pub mod duplicates;
pub mod junk;
pub mod large_files;

use crate::models::JunkItem;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::SystemTime;
use walkdir::{DirEntry, WalkDir};

pub struct ScanContext<'a> {
    pub cancelled: &'a AtomicBool,
    pub visited: &'a AtomicUsize,
}

impl ScanContext<'_> {
    pub fn stopped(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

pub fn item(path: PathBuf, category: &str, size: u64, modified: Option<SystemTime>) -> JunkItem {
    JunkItem {
        category: category.into(),
        path,
        modified,
        size,
        is_directory: false,
        selected: false,
    }
}

pub fn home() -> Result<PathBuf, String> {
    dirs::home_dir().ok_or_else(|| "Could not determine the home directory.".into())
}

// The workspace search skips OS-managed folders and stops at dependency trees.
pub fn allowed_entry(entry: &DirEntry, root: &Path) -> bool {
    if entry.path() == root {
        return true;
    }
    if entry.file_type().is_symlink() {
        return false;
    }
    if entry.file_type().is_dir() {
        let name = entry.file_name().to_string_lossy();
        if matches!(
            name.as_ref(),
            ".git" | ".Trash" | ".Trashes" | "node_modules"
        ) {
            return false;
        }
        #[cfg(target_os = "macos")]
        if entry.path() == root.join("Library") {
            return false;
        }
        #[cfg(target_os = "windows")]
        if entry.path() == root.join("AppData") {
            return false;
        }
    }
    true
}

pub fn walk_files(root: &Path, ctx: &ScanContext<'_>) -> (Vec<JunkItem>, Vec<String>) {
    let mut files = Vec::new();
    let mut errors = Vec::new();
    let iter = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if ctx.stopped() || e.file_type().is_symlink() {
                return false;
            }
            if e.path() == root {
                return true;
            }
            !e.file_type().is_dir()
                || !matches!(e.file_name().to_str(), Some(".git" | ".Trash" | ".Trashes"))
        });
    for entry in iter {
        if ctx.stopped() {
            break;
        }
        match entry {
            Ok(entry) if entry.file_type().is_file() => {
                ctx.visited.fetch_add(1, Ordering::Relaxed);
                match entry.metadata() {
                    Ok(meta) => files.push(item(
                        entry.into_path(),
                        "File",
                        meta.len(),
                        meta.modified().ok(),
                    )),
                    Err(err)
                        if err
                            .io_error()
                            .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) => {}
                    Err(err) => errors.push(err.to_string()),
                }
            }
            Ok(_) => {}
            Err(err)
                if err
                    .io_error()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) => {}
            Err(err) => errors.push(err.to_string()),
        }
    }
    (files, errors)
}

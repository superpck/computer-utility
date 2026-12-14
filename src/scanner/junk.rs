use super::{ScanContext, allowed_entry, home, item};
use crate::models::JunkItem;
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

const DAY: u64 = 24 * 60 * 60;

fn old_enough(time: Option<SystemTime>, days: u64) -> bool {
    time.and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age >= Duration::from_secs(days * DAY))
}

fn files_in_target(
    root: &Path,
    category: &str,
    min_age: Option<u64>,
    ctx: &ScanContext<'_>,
) -> (Vec<JunkItem>, Vec<String>) {
    if !root.exists() {
        return (Vec::new(), Vec::new());
    }
    let mut items = Vec::new();
    let mut errors = Vec::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !ctx.stopped() && !e.file_type().is_symlink())
    {
        if ctx.stopped() {
            break;
        }
        match entry {
            Ok(entry) if entry.file_type().is_file() => {
                ctx.visited.fetch_add(1, Ordering::Relaxed);
                match entry.metadata() {
                    Ok(meta) => {
                        let modified = meta.modified().ok();
                        if min_age.is_none_or(|days| old_enough(modified, days)) {
                            items.push(item(entry.into_path(), category, meta.len(), modified));
                        }
                    }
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
    (items, errors)
}

fn workspace_candidates(root: &Path, ctx: &ScanContext<'_>) -> (Vec<JunkItem>, Vec<String>) {
    let mut candidates = Vec::new();
    let mut errors = Vec::new();
    let iter = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if ctx.stopped() {
                return false;
            }
            let path = entry.path();
            if entry.file_type().is_dir()
                && (entry.file_name() == "node_modules"
                    || (entry.file_name() == "cache"
                        && path
                            .parent()
                            .and_then(Path::file_name)
                            .is_some_and(|n| n == ".angular")))
            {
                if let Ok(meta) = entry.metadata() {
                    if old_enough(meta.modified().ok(), 30) {
                        candidates.push((path.to_path_buf(), meta.modified().ok()));
                    }
                }
                return false;
            }
            allowed_entry(entry, root)
        });
    for entry in iter {
        if ctx.stopped() {
            break;
        }
        match entry {
            Ok(_) => {
                ctx.visited.fetch_add(1, Ordering::Relaxed);
            }
            Err(err)
                if err
                    .io_error()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) => {}
            Err(err) => errors.push(err.to_string()),
        }
    }
    let results: Vec<_> = candidates
        .par_iter()
        .map(|(path, modified)| {
            let mut size = 0u64;
            let mut safe_to_list = true;
            let mut errors = Vec::new();
            for entry in WalkDir::new(path)
                .follow_links(false)
                .into_iter()
                .filter_entry(|_| !ctx.stopped())
            {
                match entry {
                    Ok(entry) if entry.file_type().is_symlink() => {}
                    Ok(entry) => match entry.metadata() {
                        Ok(meta) if old_enough(meta.modified().ok(), 30) => {
                            if meta.is_file() {
                                size = size.saturating_add(meta.len());
                            }
                        }
                        Ok(_) => safe_to_list = false,
                        Err(err) => {
                            safe_to_list = false;
                            if !err
                                .io_error()
                                .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
                            {
                                errors.push(err.to_string());
                            }
                        }
                    },
                    Err(err) => {
                        safe_to_list = false;
                        if !err
                            .io_error()
                            .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
                        {
                            errors.push(err.to_string());
                        }
                    }
                }
            }
            let candidate = (safe_to_list && !ctx.stopped()).then(|| {
                let mut candidate = item(path.clone(), "Stale workspace", size, *modified);
                candidate.is_directory = true;
                candidate
            });
            (candidate, errors)
        })
        .collect();
    let mut items = Vec::new();
    for (candidate, mut scan_errors) in results {
        if let Some(candidate) = candidate {
            items.push(candidate);
        }
        errors.append(&mut scan_errors);
    }
    (items, errors)
}

pub fn scan(ctx: &ScanContext<'_>) -> Result<(Vec<JunkItem>, Vec<String>), String> {
    let home = home()?;
    let mut targets: Vec<(PathBuf, &str, Option<u64>)> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        for path in [
            "Library/Caches",
            "Library/Logs",
            ".npm",
            ".yarn/cache",
            "Library/pnpm/store",
            ".angular/cache",
            ".cargo/registry/cache",
            "Library/Developer/Xcode/DerivedData",
            "Library/Developer/CoreSimulator/Caches",
        ] {
            targets.push((home.join(path), "Cache / log", None));
        }
    }
    #[cfg(target_os = "windows")]
    for path in [
        "AppData/Local/npm-cache",
        "AppData/Local/Yarn/Cache",
        "AppData/Local/pnpm/store",
    ] {
        targets.push((home.join(path), "Developer cache", None));
    }
    #[cfg(target_os = "linux")]
    for path in [".cache", ".npm", ".yarn/cache", ".local/share/pnpm/store"] {
        targets.push((home.join(path), "Cache", None));
    }
    #[cfg(target_os = "linux")]
    targets.push((PathBuf::from("/tmp"), "Temporary", Some(3)));
    #[cfg(not(target_os = "linux"))]
    targets.push((std::env::temp_dir(), "Temporary", Some(3)));
    let mut results: Vec<_> = targets
        .par_iter()
        .map(|(path, category, age)| files_in_target(path, category, *age, ctx))
        .collect();
    results.push(workspace_candidates(&home, ctx));

    let downloads = home.join("Downloads");
    if downloads.is_dir() {
        match std::fs::read_dir(downloads) {
            Ok(entries) => {
                let mut installers = Vec::new();
                let mut errors = Vec::new();
                for entry in entries {
                    match entry {
                        Ok(entry) => {
                            let path = entry.path();
                            match entry.file_type() {
                                Ok(kind) if kind.is_file() => {}
                                Ok(_) => continue,
                                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                                    continue;
                                }
                                Err(e) => {
                                    errors.push(format!("{}: {e}", path.display()));
                                    continue;
                                }
                            }
                            let extension = path
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            if matches!(
                                extension.as_str(),
                                "dmg" | "pkg" | "exe" | "msi" | "deb" | "appimage"
                            ) {
                                match entry.metadata() {
                                    Ok(meta)
                                        if meta.is_file()
                                            && old_enough(meta.modified().ok(), 14) =>
                                    {
                                        installers.push(item(
                                            path,
                                            "Old installer",
                                            meta.len(),
                                            meta.modified().ok(),
                                        ))
                                    }
                                    Ok(_) => {}
                                    Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {}
                                    Err(e) => errors.push(format!("{}: {e}", path.display())),
                                }
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {}
                        Err(e) => errors.push(e.to_string()),
                    }
                }
                results.push((installers, errors));
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {}
            Err(e) => results.push((Vec::new(), vec![e.to_string()])),
        }
    }
    let mut unique = BTreeMap::new();
    let mut errors = Vec::new();
    for (items, mut found_errors) in results {
        for entry in items {
            unique.entry(entry.path.clone()).or_insert(entry);
        }
        errors.append(&mut found_errors);
    }
    let mut items: Vec<_> = unique.into_values().collect();
    let directories: Vec<_> = items
        .iter()
        .filter(|i| i.category == "Stale workspace")
        .map(|i| i.path.clone())
        .collect();
    items.retain(|i| {
        !directories
            .iter()
            .any(|d| i.path != *d && i.path.starts_with(d))
    });
    items.sort_by(|a, b| b.size.cmp(&a.size));
    Ok((items, errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_cutoff_rejects_recent_future_and_unknown_times() {
        let now = SystemTime::now();
        assert!(old_enough(Some(now - Duration::from_secs(4 * DAY)), 3));
        assert!(!old_enough(Some(now - Duration::from_secs(2 * DAY)), 3));
        assert!(!old_enough(Some(now + Duration::from_secs(DAY)), 3));
        assert!(!old_enough(None, 3));
    }
}

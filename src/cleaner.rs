use crate::models::{CleanResult, JunkItem};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CleanMode {
    Trash,
    Permanent,
}

fn overlaps(path: &Path, protected: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let path = PathBuf::from(path.to_string_lossy().to_lowercase());
        let protected = PathBuf::from(protected.to_string_lossy().to_lowercase());
        path.starts_with(&protected) || protected.starts_with(&path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        path.starts_with(protected) || protected.starts_with(path)
    }
}

fn protected_paths(home: &Path) -> Vec<PathBuf> {
    let paths = vec![
        PathBuf::from("/System"),
        PathBuf::from("/usr"),
        PathBuf::from("/bin"),
        PathBuf::from("/sbin"),
        PathBuf::from("/private/var/vm"),
        PathBuf::from(r"C:\Windows"),
        PathBuf::from(r"C:\Program Files"),
        home.join("Library/Application Support"),
        home.join("Library/Containers"),
        home.join("Library/Keychains"),
    ];
    paths
}

fn guard(path: &Path, home: &Path) -> Result<(), String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!("Refusing symbolic link: {}", path.display()));
    }
    let resolved = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let resolved_home = home
        .canonicalize()
        .map_err(|e| format!("Home directory: {e}"))?;
    if overlaps_home(path, home) || overlaps_home(&resolved, &resolved_home) {
        return Err(format!(
            "Refusing home directory or its ancestor: {}",
            path.display()
        ));
    }
    for protected in protected_paths(home) {
        if overlaps(path, &protected) || overlaps(&resolved, &protected) {
            return Err(format!("Protected path: {}", path.display()));
        }
        if let Ok(resolved_protected) = protected.canonicalize() {
            if overlaps(&resolved, &resolved_protected) {
                return Err(format!("Protected path: {}", path.display()));
            }
        }
    }
    Ok(())
}

fn overlaps_home(path: &Path, home: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let path = PathBuf::from(path.to_string_lossy().to_lowercase());
        let home = PathBuf::from(home.to_string_lossy().to_lowercase());
        home.starts_with(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        home.starts_with(path)
    }
}

fn check_stale_workspace(path: &Path) -> Result<(), String> {
    let cutoff = Duration::from_secs(30 * 24 * 60 * 60);
    for entry in WalkDir::new(path).follow_links(false) {
        let entry = entry.map_err(|e| format!("Cannot verify workspace contents: {e}"))?;
        let metadata = entry
            .metadata()
            .map_err(|e| format!("Cannot verify workspace contents: {e}"))?;
        let modified = metadata
            .modified()
            .map_err(|e| format!("Cannot verify workspace contents: {e}"))?;
        if !SystemTime::now()
            .duration_since(modified)
            .is_ok_and(|age| age >= cutoff)
        {
            return Err("Workspace contents changed or are newer than 30 days; scan again".into());
        }
    }
    Ok(())
}

pub fn clean(items: Vec<JunkItem>, mode: CleanMode) -> CleanResult {
    let mut result = CleanResult::default();
    let Some(home) = dirs::home_dir() else {
        result
            .errors
            .push("Could not determine the home directory; no files were deleted.".into());
        return result;
    };
    for item in items {
        let operation = || -> Result<(), String> {
            guard(&item.path, &home)?;
            let metadata = std::fs::symlink_metadata(&item.path).map_err(|e| e.to_string())?;
            if metadata.is_dir() != item.is_directory
                || (!metadata.is_file() && !metadata.is_dir())
                || item.modified.is_none()
                || metadata.modified().ok() != item.modified
                || (metadata.is_file() && metadata.len() != item.size)
            {
                return Err("File changed since the scan, or its modification time is unavailable; scan again".into());
            }
            if item.category == "Stale workspace" {
                check_stale_workspace(&item.path)?;
            }
            match mode {
                CleanMode::Trash => trash::delete(&item.path).map_err(|e| e.to_string()),
                CleanMode::Permanent if metadata.is_dir() => {
                    std::fs::remove_dir_all(&item.path).map_err(|e| e.to_string())
                }
                CleanMode::Permanent if metadata.is_file() => {
                    std::fs::remove_file(&item.path).map_err(|e| e.to_string())
                }
                CleanMode::Permanent => Err("Unsupported file type".into()),
            }
        };
        match operation() {
            Ok(()) => result.removed.push(item.path),
            Err(error) => result
                .errors
                .push(format!("{}: {error}", item.path.display())),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_both_descendants_and_ancestors() {
        assert!(overlaps(Path::new("/usr/local"), Path::new("/usr")));
        assert!(overlaps(Path::new("/"), Path::new("/usr")));
        assert!(!overlaps(Path::new("/usr-local"), Path::new("/usr")));
    }

    #[test]
    fn home_guard_allows_children_only() {
        assert!(overlaps_home(Path::new("/home"), Path::new("/home/alex")));
        assert!(overlaps_home(
            Path::new("/home/alex"),
            Path::new("/home/alex")
        ));
        assert!(!overlaps_home(
            Path::new("/home/alex/file"),
            Path::new("/home/alex")
        ));
    }

    #[test]
    fn refuses_home_and_unknown_modification_time() {
        let home = dirs::home_dir().expect("home directory");
        assert!(guard(&home, &home).is_err());
        let path = std::env::temp_dir().join(format!(
            "pk-utility-clean-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, b"keep me").unwrap();
        let result = clean(
            vec![JunkItem {
                category: "File".into(),
                path: path.clone(),
                modified: None,
                size: 7,
                is_directory: false,
                selected: true,
            }],
            CleanMode::Permanent,
        );
        assert!(result.removed.is_empty());
        assert_eq!(result.errors.len(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), b"keep me");
        let result = clean(
            vec![JunkItem {
                category: "Stale workspace".into(),
                path: path.clone(),
                modified: std::fs::metadata(&path).unwrap().modified().ok(),
                size: 7,
                is_directory: true,
                selected: true,
            }],
            CleanMode::Permanent,
        );
        assert!(result.removed.is_empty());
        assert_eq!(result.errors.len(), 1);
        assert!(path.exists());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn refuses_recent_workspace_contents() {
        let path = std::env::temp_dir().join(format!(
            "pk-utility-workspace-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&path).unwrap();
        assert!(check_stale_workspace(&path).is_err());
        std::fs::remove_dir(path).unwrap();
    }
}

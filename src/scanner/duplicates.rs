use super::{ScanContext, home, walk_files};
use crate::models::{DuplicateGroup, JunkItem};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use xxhash_rust::xxh3::Xxh3;

fn hash(path: &Path, partial: bool, ctx: &ScanContext<'_>) -> io::Result<u64> {
    let mut file = File::open(path)?;
    let mut hasher = Xxh3::new();
    let mut buffer = [0; 65536];
    let mut remaining = if partial { 4096 } else { usize::MAX };
    loop {
        if ctx.stopped() {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let limit = remaining.min(buffer.len());
        if limit == 0 {
            break;
        }
        let read = file.read(&mut buffer[..limit])?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        remaining -= read;
    }
    Ok(hasher.digest())
}

fn equal(a: &Path, b: &Path, ctx: &ScanContext<'_>) -> io::Result<bool> {
    let mut a = File::open(a)?;
    let mut b = File::open(b)?;
    let (mut aa, mut bb) = ([0; 65536], [0; 65536]);
    loop {
        if ctx.stopped() {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let na = a.read(&mut aa)?;
        let mut nb = 0;
        while nb < na {
            let n = b.read(&mut bb[nb..na])?;
            if n == 0 {
                return Ok(false);
            }
            nb += n;
        }
        if aa[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(b.read(&mut bb[..1])? == 0);
        }
    }
}

fn group_by_hash(
    files: Vec<JunkItem>,
    partial: bool,
    ctx: &ScanContext<'_>,
    errors: &mut Vec<String>,
) -> Vec<Vec<JunkItem>> {
    let hashes: Vec<_> = files
        .into_par_iter()
        .filter_map(|file| {
            if ctx.stopped() {
                return None;
            }
            Some((hash(&file.path, partial, ctx), file))
        })
        .collect();
    let mut groups: HashMap<(u64, u64), Vec<JunkItem>> = HashMap::new();
    for (result, file) in hashes {
        match result {
            Ok(value) => groups.entry((file.size, value)).or_default().push(file),
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted && ctx.stopped() => {}
            Err(e) => errors.push(format!("{}: {e}", file.path.display())),
        }
    }
    groups.into_values().filter(|g| g.len() > 1).collect()
}

pub fn scan(ctx: &ScanContext<'_>) -> Result<(Vec<DuplicateGroup>, Vec<String>), String> {
    let (files, mut errors) = walk_files(&home()?, ctx);
    let mut sizes: HashMap<u64, Vec<JunkItem>> = HashMap::new();
    for file in files {
        sizes.entry(file.size).or_default().push(file);
    }
    let same_sizes = sizes
        .into_values()
        .filter(|g| g.len() > 1)
        .flatten()
        .collect();
    let partial = group_by_hash(same_sizes, true, ctx, &mut errors)
        .into_iter()
        .flatten()
        .collect();
    let full = group_by_hash(partial, false, ctx, &mut errors);
    let mut groups = Vec::new();
    for group in full {
        let mut verified: Vec<Vec<JunkItem>> = Vec::new();
        for file in group {
            if ctx.stopped() {
                break;
            }
            let mut matching = None;
            let mut failed = false;
            for (index, existing) in verified.iter().enumerate() {
                match equal(&existing[0].path, &file.path, ctx) {
                    Ok(true) => {
                        matching = Some(index);
                        break;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        errors.push(format!("Comparing {}: {e}", file.path.display()));
                        failed = true;
                        break;
                    }
                }
            }
            if failed {
                continue;
            }
            if let Some(index) = matching {
                verified[index].push(file);
            } else {
                verified.push(vec![file]);
            }
        }
        for mut files in verified.into_iter().filter(|g| g.len() > 1) {
            files.sort_by_key(|f| f.modified.unwrap_or(std::time::SystemTime::UNIX_EPOCH));
            groups.push(DuplicateGroup { files });
        }
    }
    groups.sort_by(|a, b| b.files[0].size.cmp(&a.files[0].size));
    Ok((groups, errors))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    #[test]
    fn hashes_and_verifies_bytes_including_after_partial_prefix() {
        let root = std::env::temp_dir().join(format!(
            "pk-utility-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&root).unwrap();
        let a = root.join("a");
        let b = root.join("b");
        let mut contents = vec![42; 5000];
        std::fs::write(&a, &contents).unwrap();
        std::fs::write(&b, &contents).unwrap();
        let cancelled = AtomicBool::new(false);
        let visited = AtomicUsize::new(0);
        let ctx = ScanContext {
            cancelled: &cancelled,
            visited: &visited,
        };
        assert!(equal(&a, &b, &ctx).unwrap());
        contents[4999] = 43;
        std::fs::write(&b, &contents).unwrap();
        assert_eq!(hash(&a, true, &ctx).unwrap(), hash(&b, true, &ctx).unwrap());
        assert_ne!(
            hash(&a, false, &ctx).unwrap(),
            hash(&b, false, &ctx).unwrap()
        );
        assert!(!equal(&a, &b, &ctx).unwrap());
        cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            hash(&a, false, &ctx).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        std::fs::remove_file(a).unwrap();
        std::fs::remove_file(b).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}

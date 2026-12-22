use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::Config;

/// Fingerprint file metadata, even if the repository configuration cannot be parsed.
pub fn board_fingerprint(root: &Path) -> String {
    let mut files = BTreeMap::new();
    let mut visited = BTreeSet::new();
    if let Ok(dir) = crate::settings::checked_path(root, Path::new(".tasklode")) {
        scan(root, &dir, &mut visited, &mut files);
    }
    if let Ok(config) = Config::load(root) {
        for board in config.boards {
            scan(root, &root.join(board.path), &mut visited, &mut files);
        }
    }

    files.remove(Path::new(crate::tasks::ID_LOCK));
    let mut bytes = Vec::new();
    for (path, (len, modified)) in files {
        let path = path.as_os_str().as_encoded_bytes();
        bytes.extend_from_slice(path);
        bytes.push(0); // A file name cannot contain NUL.
        bytes.extend_from_slice(&len.to_le_bytes());
        bytes.extend_from_slice(&modified.to_le_bytes());
    }
    version(&bytes)
}

fn scan(
    root: &Path,
    dir: &Path,
    visited: &mut BTreeSet<PathBuf>,
    files: &mut BTreeMap<PathBuf, (u64, i128)>,
) {
    if !visited.insert(dir.to_owned()) {
        return;
    }
    // Match board reads: absent or unreadable folders are treated as empty.
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        // Configured folders may be symlinks, but do not recurse through links in a walk.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            scan(root, &path, visited, files);
            continue;
        }
        if entry
            .file_name()
            .as_encoded_bytes()
            .ends_with(b".tasklode-tmp")
        {
            continue;
        }
        let metadata = if kind.is_symlink() && path.extension().is_some_and(|ext| ext == "md") {
            let Ok(target) = crate::tasks::task_target(root, &path) else {
                continue;
            };
            target.metadata()
        } else {
            entry.metadata()
        };
        if let Ok(meta) = metadata
            && meta.is_file()
        {
            let modified =
                meta.modified()
                    .map_or(0, |time| match time.duration_since(UNIX_EPOCH) {
                        Ok(duration) => duration.as_nanos() as i128,
                        Err(error) => -(error.duration().as_nanos() as i128),
                    });
            files.insert(
                path.strip_prefix(root).unwrap_or(&path).into(),
                (meta.len(), modified),
            );
        }
    }
}

pub(crate) fn version(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

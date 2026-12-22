use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::Config;

/// Fingerprint file metadata, even if the repository configuration cannot be parsed.
pub fn board_fingerprint(root: &Path) -> String {
    let mut files = BTreeMap::new();
    for folder in [".tasklode", ".tasklode/preferences"] {
        if let Ok(dir) = crate::settings::checked_path(root, Path::new(folder)) {
            scan(root, &dir, "yml", &mut files);
        }
    }
    if let Ok(config) = Config::load(root) {
        let mut visited = HashSet::new();
        for board in config.boards {
            if visited.insert(board.resolved_path) {
                scan(root, &root.join(board.path), "md", &mut files);
            }
        }
    }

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

fn scan(root: &Path, dir: &Path, extension: &str, files: &mut BTreeMap<PathBuf, (u64, i128)>) {
    // Match board reads: absent or unreadable folders are treated as empty.
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != extension) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let metadata = if kind.is_symlink() && extension == "md" {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_board_ignores_nested_files_and_unrelated_extensions() {
        let repo = crate::tempdir::Dir::new();
        let root = &repo.0;
        fs::create_dir(root.join(".tasklode")).unwrap();
        fs::write(
            root.join(".tasklode/config.yml"),
            "statuses: [todo]\nboards: [{ id: main, path: . }]\n",
        )
        .unwrap();
        let before = board_fingerprint(root);
        for folder in [
            ".git",
            "target",
            "node_modules",
            "nested",
            ".tasklode/boards/unused",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
            fs::write(root.join(folder).join("ignored.md"), "note").unwrap();
        }
        fs::write(root.join("other.txt"), "text").unwrap();
        assert_eq!(board_fingerprint(root), before);
        fs::write(root.join("visible.md"), "note").unwrap();
        assert_ne!(board_fingerprint(root), before);
    }
}

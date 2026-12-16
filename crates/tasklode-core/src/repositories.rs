//! The user-level repository list shared by the CLI and the local server.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::WriteError;
use crate::settings::write_settings_file;

#[derive(Debug, Deserialize, Serialize)]
pub struct Repository {
    pub slug: String,
    pub path: PathBuf,
}

impl Repository {
    pub fn warning(&self) -> Option<&'static str> {
        if !self.path.is_dir() {
            Some("Repository folder is missing or inaccessible")
        } else if !self.path.join(".tasklode/config.yml").is_file() {
            Some(".tasklode/config.yml is missing or inaccessible")
        } else {
            None
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Registry {
    repositories: Vec<Repository>,
    // Keep an old address from sending bookmarks or open boards to a different repository.
    retired_slugs: Vec<String>,
}

pub fn discover(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|dir| dir.join(".tasklode/config.yml").is_file())
}

pub fn load(file: &Path) -> Result<Vec<Repository>, WriteError> {
    Ok(read(file)?.1.repositories)
}

fn read(file: &Path) -> Result<(Option<String>, Registry), WriteError> {
    match fs::read_to_string(file) {
        Ok(text) => {
            let registry =
                serde_json::from_str::<Registry>(&text).map_err(|e| file_error(file, e))?;
            let mut slugs = std::collections::HashSet::new();
            let mut paths = std::collections::HashSet::new();
            if registry
                .repositories
                .iter()
                .any(|repo| !repo.path.is_absolute() || !paths.insert(&repo.path))
                || registry
                    .repositories
                    .iter()
                    .map(|repo| &repo.slug)
                    .chain(&registry.retired_slugs)
                    .any(|slug| {
                        !valid_dns_label(slug)
                            || slug.bytes().any(|c| c.is_ascii_uppercase())
                            || !slugs.insert(slug)
                    })
            {
                return Err(file_error(
                    file,
                    "expected unique slugs and absolute repository paths",
                ));
            }
            Ok((Some(text), registry))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((None, Registry::default())),
        Err(e) => Err(file_error(file, e)),
    }
}

pub fn add(file: &Path, path: &Path) -> Result<(), WriteError> {
    let path = path.canonicalize().map_err(|e| file_error(path, e))?;
    let root = discover(&path).ok_or_else(|| {
        WriteError::NotFound(format!("no .tasklode/config.yml above {}", path.display()))
    })?;
    change(file, |registry| {
        if registry.repositories.iter().any(|repo| repo.path == root) {
            return false;
        }
        let name = root.file_name().unwrap_or_default().to_string_lossy();
        let taken = |slug: &str| {
            registry.repositories.iter().any(|repo| repo.slug == slug)
                || registry.retired_slugs.iter().any(|retired| retired == slug)
        };
        registry.repositories.push(Repository {
            slug: next_slug(&name, taken),
            path: root.to_path_buf(),
        });
        true
    })
}

/// A removed repository no longer exists, so resolve its nearest existing parent instead:
/// temp and home folders can sit behind a symlink (`/var` on macOS) or a verbatim prefix (Windows).
fn canonical_even_if_missing(path: &Path) -> Option<PathBuf> {
    if let Ok(path) = path.canonicalize() {
        return Some(path);
    }
    let parent = canonical_even_if_missing(path.parent()?)?;
    Some(parent.join(path.file_name()?))
}

pub fn remove(file: &Path, path: &Path) -> Result<(), WriteError> {
    let absolute = std::path::absolute(path).map_err(|e| file_error(path, e))?;
    let canonical = canonical_even_if_missing(&absolute);
    let root = canonical.as_deref().and_then(discover);
    change(file, |registry| {
        let repos = &mut registry.repositories;
        let index = repos
            .iter()
            .position(|repo| {
                same_path(&repo.path, &absolute)
                    || canonical
                        .as_ref()
                        .is_some_and(|path| same_path(&repo.path, path))
            })
            .or_else(|| {
                repos
                    .iter()
                    .position(|repo| root == Some(repo.path.as_path()))
            });
        if let Some(index) = index {
            registry.retired_slugs.push(repos.remove(index).slug);
        }
        index.is_some()
    })
}

fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    if let (Some(a), Some(b)) = (a.to_str(), b.to_str()) {
        // canonicalize uses a verbatim path, even for an ordinary drive or UNC path.
        fn ordinary(path: &str) -> std::borrow::Cow<'_, str> {
            if let Some(network) = path.strip_prefix(r"\\?\UNC\") {
                format!("\\\\{network}").into()
            } else {
                path.strip_prefix(r"\\?\").unwrap_or(path).into()
            }
        }
        return ordinary(a) == ordinary(b);
    }
    a == b
}

fn change(file: &Path, update: impl FnOnce(&mut Registry) -> bool) -> Result<(), WriteError> {
    fs::create_dir_all(file.parent().expect("repository list has a parent"))
        .map_err(|e| file_error(file, e))?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file.with_extension("lock"))
        .map_err(|e| file_error(file, e))?;
    lock.lock().map_err(|e| file_error(file, e))?;
    let (previous, mut registry) = read(file)?;
    if update(&mut registry) {
        let text = serde_json::to_string_pretty(&registry).map_err(|e| file_error(file, e))?;
        // A previous process may have stopped before renaming its temporary file.
        match fs::remove_file(file.with_extension("tasklode-tmp")) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(file_error(file, e)),
        }
        write_settings_file(file, previous.as_deref(), &(text + "\n"))?;
    }
    Ok(())
}

fn file_error(path: &Path, error: impl std::fmt::Display) -> WriteError {
    WriteError::File(format!("{}: {error}", path.display()))
}

pub fn valid_dns_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'-')
}

fn next_slug(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    // Avoid browser interpretation as Punycode by collapsing separators.
    let base = if base.is_empty() { "repo" } else { &base };
    let base = base[..base.len().min(63)].trim_end_matches('-');
    if !taken(base) {
        return base.to_string();
    }
    for number in 2.. {
        let suffix = format!("-{number}");
        let stem = base[..base.len().min(63 - suffix.len())].trim_end_matches('-');
        let slug = format!("{stem}{suffix}");
        if !taken(&slug) {
            return slug;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, tempdir::Dir};

    #[test]
    fn slugs_are_dns_labels_and_skip_taken_suffixes() {
        assert_eq!(next_slug("My Project__01", |_| false), "my-project-01");
        assert_eq!(next_slug("日本語", |_| false), "repo");
        assert_eq!(next_slug("xn--book", |_| false), "xn-book");
        let name = "a".repeat(90);
        let mut repos = Vec::new();
        for expected in [
            "a".repeat(63),
            format!("{}-2", "a".repeat(61)),
            format!("{}-3", "a".repeat(61)),
        ] {
            let slug = next_slug(&name, |slug| repos.iter().any(|taken| taken == slug));
            assert_eq!(slug, expected);
            assert!(valid_dns_label(&slug));
            repos.push(slug);
        }
    }

    #[test]
    fn list_dedupes_repositories_and_removes_missing_paths() {
        let dir = Dir::new();
        let file = dir.0.join("config/repos.json");
        assert!(load(&file).unwrap().is_empty());
        let first = dir.0.join("a/Notes");
        let second = dir.0.join("b/Notes");
        for repo in [&first, &second] {
            fs::create_dir_all(repo).unwrap();
            Config::init(repo, "tasks", "TL").unwrap().unwrap();
            add(&file, repo).unwrap();
        }
        add(&file, &first.join("tasks")).unwrap();
        let repos = load(&file).unwrap();
        assert_eq!(
            repos
                .iter()
                .map(|repo| repo.slug.as_str())
                .collect::<Vec<_>>(),
            ["notes", "notes-2"]
        );
        fs::remove_dir_all(&second).unwrap();
        remove(&file, &second).unwrap();
        assert_eq!(load(&file).unwrap().len(), 1);
        fs::create_dir_all(&second).unwrap();
        Config::init(&second, "tasks", "TL").unwrap().unwrap();
        add(&file, &second).unwrap();
        assert_eq!(load(&file).unwrap()[1].slug, "notes-3");
        remove(&file, &second).unwrap();
        remove(&file, &first).unwrap();
        assert!(load(&file).unwrap().is_empty());
    }
}

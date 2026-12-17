use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::board::{Config, resolve_board_path};
use crate::settings::{WriteError, quote, settings_error, valid_id_prefix, write_settings_file};

const CONFIG: &str = ".tasklode/config.yml";
const USERS: &str = ".tasklode/users.yml";

impl Config {
    /// Create a repository configuration. Return the paths that were created,
    /// or None when a configuration already exists.
    pub fn init(
        root: &Path,
        board: &str,
        prefix: &str,
    ) -> Result<Option<Vec<PathBuf>>, WriteError> {
        let config_path = root.join(CONFIG);
        if exists(&config_path)? {
            return Ok(None);
        }
        let board = crate::portable_path(Path::new(board)).map_err(|error| {
            WriteError::Invalid(format!("board `main` path `{board}`: {error}"))
        })?;
        let text = initial_config(root, "main", &board, prefix)?;
        let board_path = Path::new(&board);

        let mut created = Vec::new();
        let folder = root.join(board_path);
        if !folder.is_dir() {
            fs::create_dir_all(&folder).map_err(|e| settings_error(&folder, &e))?;
            created.push(board.into());
        }
        let metadata = root.join(".tasklode");
        fs::create_dir_all(&metadata).map_err(|e| settings_error(&metadata, &e))?;
        let users_path = root.join(USERS);
        if !exists(&users_path)? {
            match write_settings_file(&users_path, None, "users: []\n") {
                Ok(()) => created.push(USERS.into()),
                Err(error) if !exists(&users_path)? => return Err(error),
                Err(_) => {}
            }
        }
        // Publish the config last so a failed setup can be retried.
        match write_settings_file(&config_path, None, &text) {
            Ok(()) => created.push(CONFIG.into()),
            Err(error) if !exists(&config_path)? => return Err(error),
            Err(_) => return Ok(None),
        }
        Ok(Some(created))
    }
}

pub(crate) fn initial_config(
    root: &Path,
    id: &str,
    board: &str,
    prefix: &str,
) -> Result<String, WriteError> {
    if !valid_id_prefix(prefix) {
        return Err(WriteError::Invalid(
            "ID prefix must start with A-Z and contain up to 10 uppercase letters or digits".into(),
        ));
    }

    let board_path = Path::new(board);
    resolve_new_board_folder(root, id, board_path)?;
    let text = format!(
        "version: 1\nid_prefix: {prefix}\nstatuses: [todo, in-progress, review, done]\n\
         done_statuses: [done]\npriorities: [critical, high, medium, low]\n\
         boards:\n  - id: {}\n    path: {}\n",
        quote(id),
        quote(board)
    );
    Config::parse(root, &text).map_err(WriteError::Invalid)?;
    Ok(text)
}

pub(crate) fn resolve_new_board_folder(
    root: &Path,
    id: &str,
    path: &Path,
) -> Result<PathBuf, WriteError> {
    let resolve = |path| resolve_board_path(root, id, path).map_err(WriteError::Invalid);
    let resolved = resolve(path)?;
    let metadata = resolve(Path::new(".tasklode"))?;
    if [metadata.join("config.yml"), metadata.join("users.yml")]
        .iter()
        .flat_map(|file| [file.clone(), file.with_extension("tasklode-tmp")])
        .any(|file| overlaps_file(&resolved, &file))
    {
        return Err(WriteError::Invalid(format!(
            "board `{id}` path `{}` overlaps a Tasklode settings file",
            path.display()
        )));
    }
    Ok(resolved)
}

fn overlaps_file(folder: &Path, file: &Path) -> bool {
    if cfg!(windows) {
        let mut folder = folder.components();
        file.components().all(|part| {
            folder
                .next()
                .is_some_and(|dir| dir.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
        })
    } else {
        folder.starts_with(file)
    }
}

fn exists(path: &Path) -> Result<bool, WriteError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(settings_error(path, &e)),
    }
}

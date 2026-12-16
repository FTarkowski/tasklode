use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};

use saphyr::Yaml;
use serde::{Deserialize, Serialize};

use crate::board_settings::{board_entry, replace_node, replace_queue_setting};
use crate::edit::{read_mapping, yaml_key};
use crate::fingerprint::version;
use crate::init::{initial_config, resolve_new_board_folder};
use crate::settings::{settings_error, write_settings_bytes, write_settings_file};
use crate::tasks::{next_after, slug};
use crate::users::plan_new_users;
use crate::{AdoptReport, COLORS, Config, ImportFormat, ImportReport, NewUser, WriteError};

const META: &str = ".tasklode";
const CONFIG: &str = ".tasklode/config.yml";
const USERS: &str = ".tasklode/users.yml";
const MANIFEST: &str = ".tasklode/setup-manifest.json";

#[derive(Clone, Copy)]
pub enum SetupSource<'a> {
    Empty,
    Collection(&'a str, ImportFormat),
    Notes(&'a Path, &'a HashSet<PathBuf>),
}

pub struct Setup {
    pub board: String,
    pub import: Option<ImportReport>,
    pub adoption: Option<AdoptReport>,
    pub columns: BTreeMap<String, usize>,
    manifest: Manifest,
    contents: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    board_folder: PathBuf,
    folders: Vec<PathBuf>,
    files: Vec<WrittenFile>,
    config_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    users_before: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenFile {
    path: PathBuf,
    version: String,
}

impl Setup {
    pub fn plan(root: &Path, folder: &Path, source: SetupSource<'_>) -> Result<Self, WriteError> {
        if checked_path(root, Path::new(MANIFEST))?.exists() {
            return Err(WriteError::Refused(
                "a setup manifest already exists; use tasklode setup --undo to undo that setup"
                    .into(),
            ));
        }
        let target = checked_path(root, folder)?;
        if target.exists() {
            return Err(WriteError::Conflict(target));
        }
        let config_path = checked_path(root, Path::new(CONFIG))?;
        let original = read_optional(&config_path)?
            .map(String::from_utf8)
            .transpose()
            .map_err(|error| settings_error(&config_path, &error))?;
        let (board, mut text) = if let Some(text) = &original {
            let config = Config::parse(root, text).map_err(WriteError::Invalid)?;
            let id = (1..)
                .map(|n| {
                    if n == 1 {
                        "setup".into()
                    } else {
                        format!("setup-{n}")
                    }
                })
                .find(|id| !config.boards.iter().any(|board| board.id == *id))
                .expect("board IDs are finite");
            if config
                .boards
                .iter()
                .any(|board| board.resolved_path == target)
            {
                return Err(WriteError::Conflict(target));
            }
            resolve_new_board_folder(root, &id, folder)?;
            let mut yaml =
                read_mapping(text).map_err(|error| settings_error(&config_path, &error))?;
            let Some(Yaml::Sequence(boards)) = yaml.get_mut(&yaml_key("boards")) else {
                return Err(WriteError::Invalid("expected a boards list".into()));
            };
            boards.push(board_entry(&id, folder)?);
            let updated = replace_node(
                &config_path,
                text,
                "boards",
                Yaml::Sequence(std::mem::take(boards)),
            )?;
            drop(yaml);
            (id, updated)
        } else {
            let name = folder
                .to_str()
                .ok_or_else(|| WriteError::Invalid("board folder must be UTF-8".into()))?;
            ("main".into(), initial_config(root, name, "TL")?)
        };
        let mut config = Config::parse(root, &text).map_err(WriteError::Invalid)?;

        if original.is_none() {
            let ids = config.statuses.iter().map(|status| status.id.as_str());
            text = replace_node(&config_path, &text, "statuses", colored_statuses(ids))?;
        }

        if let Some(review) = config.statuses.iter().find(|status| status.is_review()) {
            if config.agent_queue.columns.is_none() {
                let columns = config
                    .statuses
                    .iter()
                    .filter(|status| {
                        matches!(
                            status.id.as_str(),
                            "todo" | "backlog" | "open" | "pending" | "queue"
                        ) && !status.is_review()
                            && !config.done_statuses.contains(&status.id)
                    })
                    .map(|status| yaml_key(&status.id))
                    .collect();
                text = replace_queue_setting(
                    &config_path,
                    &text,
                    "next",
                    "columns",
                    Some(Yaml::Sequence(columns)),
                )?;
            }
            if config.agent_queue.status.is_none() {
                text = replace_queue_setting(
                    &config_path,
                    &text,
                    "handoff",
                    "status",
                    Some(yaml_key(&review.id)),
                )?;
            }
        }

        let mut files = Vec::new();
        let mut import = None;
        let mut adoption = None;
        let mut columns = BTreeMap::new();
        match source {
            SetupSource::Empty => {}
            SetupSource::Collection(source, format) => {
                let (report, tasks) = config.preview_import(root, &board, source, format, None)?;
                text = config.import_areas(&config_path, &text, &report.areas)?;
                let (mut highest, _) = config.task_numbers(root);
                for (_, task) in tasks {
                    highest = next_after(highest)?;
                    let id = format!("{}-{highest}", config.id_prefix);
                    let (title, text) = config.render_imported_task(root, &task, &id)?;
                    let path = folder.join(format!("{id}-{}.md", slug(title, "task")));
                    files.push((path, text));
                }
                columns.clone_from(&report.columns);
                import = Some(report);
            }
            SetupSource::Notes(source, selected) => {
                let source_path = if source == Path::new(".") {
                    root.to_path_buf()
                } else {
                    checked_path(root, source)?
                };
                if config
                    .boards
                    .iter()
                    .any(|board| board.resolved_path == source_path)
                {
                    return Err(WriteError::Invalid(
                        "the notes folder already belongs to a board".into(),
                    ));
                }
                adoption = Some(config.adopt_notes(
                    root,
                    source,
                    None,
                    true,
                    Some(selected),
                    |path, _, text| {
                        let card = config
                            .card(String::new(), text)
                            .map_err(WriteError::Invalid)?;
                        *columns.entry(card.status).or_default() += 1;
                        files.push((folder.join(path.file_name().unwrap()), text.into()));
                        Ok(())
                    },
                )?);
            }
        }
        if original.is_none() && !checked_path(root, Path::new(USERS))?.exists() {
            files.push((USERS.into(), "users: []\n".into()));
        }
        files.push((CONFIG.into(), text));

        let mut folders = Vec::new();
        for path in [Path::new(META), folder] {
            for ancestor in path.ancestors().filter(|path| !path.as_os_str().is_empty()) {
                if !checked_path(root, ancestor)?.exists()
                    && !folders.iter().any(|dir| dir == ancestor)
                {
                    folders.push(ancestor.to_path_buf());
                }
            }
        }
        folders.sort_by_key(|path| path.components().count());
        let (files, contents) = files
            .into_iter()
            .map(|(path, text)| {
                (
                    WrittenFile {
                        path,
                        version: version(text.as_bytes()),
                    },
                    text,
                )
            })
            .unzip();
        let manifest = Manifest {
            board_folder: folder.into(),
            folders,
            files,
            config_before: original,
            users_before: None,
        };
        manifest.validate()?;
        Ok(Self {
            board,
            import,
            adoption,
            columns,
            manifest,
            contents,
        })
    }

    pub fn with_users(mut self, root: &Path, users: &[NewUser]) -> Result<Self, WriteError> {
        if users.is_empty() {
            return Ok(self);
        }
        let path = Path::new(USERS);
        checked_path(root, path)?;
        let (before, text) = plan_new_users(root, users)?;
        self.manifest.users_before = before;
        let file = WrittenFile {
            path: path.into(),
            version: version(text.as_bytes()),
        };
        if let Some(index) = self
            .manifest
            .files
            .iter()
            .position(|file| file.path == path)
        {
            self.manifest.files[index] = file;
            self.contents[index] = text;
        } else {
            // Publish the configuration after the registry.
            let index = self.manifest.files.len() - 1;
            self.manifest.files.insert(index, file);
            self.contents.insert(index, text);
        }
        Ok(self)
    }

    pub fn suggested_user_id(name: &str, email: &str) -> String {
        let local = email.split_once('@').map_or("", |(local, _)| local);
        format!("@{}", slug(name, &slug(local, "member")))
    }

    pub fn apply(self, root: &Path) -> Result<(), WriteError> {
        let manifest_path = checked_path(root, Path::new(MANIFEST))?;
        let json = serde_json::to_string_pretty(&self.manifest)
            .map_err(|error| settings_error(&manifest_path, &error))?;
        let mut applied = Manifest {
            board_folder: self.manifest.board_folder.clone(),
            folders: Vec::new(),
            files: Vec::new(),
            config_before: self.manifest.config_before.clone(),
            users_before: self.manifest.users_before.clone(),
        };
        let metadata = root.join(META);
        if self
            .manifest
            .folders
            .iter()
            .any(|path| path == Path::new(META))
        {
            fs::create_dir(&metadata).map_err(|error| settings_error(&metadata, &error))?;
            applied.folders.push(META.into());
        }
        let mut file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&manifest_path)
        {
            Ok(file) => file,
            Err(error) => {
                if !applied.folders.is_empty() {
                    let _ = remove_empty_folder(&metadata);
                }
                return Err(settings_error(&manifest_path, &error));
            }
        };
        let result = (|| {
            lock(&file, &manifest_path)?;
            file.write_all(json.as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|error| settings_error(&manifest_path, &error))?;
            for folder in self
                .manifest
                .folders
                .into_iter()
                .filter(|path| path != Path::new(META))
            {
                let target = checked_path(root, &folder)?;
                fs::create_dir(&target).map_err(|error| settings_error(&target, &error))?;
                applied.folders.push(folder);
            }
            for (file, content) in self.manifest.files.into_iter().zip(&self.contents) {
                let path = checked_path(root, &file.path)?;
                if file.path == Path::new(CONFIG) {
                    check_new_ids(root, content, &self.manifest.board_folder)?;
                }
                let before = applied.before(&file.path);
                write_settings_file(&path, before, content)?;
                applied.files.push(file);
            }
            Ok(())
        })();
        if let Err(error) = result {
            if let Err(rollback) = applied.remove(root, false, &manifest_path) {
                return Err(WriteError::File(format!(
                    "{error}; could not roll back setup: {rollback}"
                )));
            }
            return Err(error);
        }
        Ok(())
    }

    pub fn undo(root: &Path, force: bool) -> Result<(), WriteError> {
        let path = checked_path(root, Path::new(MANIFEST))?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|error| settings_error(&path, &error))?;
        lock(&file, &path)?;
        let mut json = String::new();
        file.read_to_string(&mut json)
            .map_err(|error| settings_error(&path, &error))?;
        let manifest: Manifest =
            serde_json::from_str(&json).map_err(|error| settings_error(&path, &error))?;
        manifest.validate()?;
        manifest.remove(root, force, &path)
    }
}

fn colored_statuses<'a>(ids: impl Iterator<Item = &'a str>) -> Yaml<'a> {
    let mut palette = COLORS
        .into_iter()
        .filter(|color| !matches!(*color, "gray" | "yellow" | "purple" | "green"))
        .cycle();
    Yaml::Sequence(
        ids.map(|id| {
            let color = match id {
                "todo" | "backlog" => "gray",
                "in-progress" | "doing" => "yellow",
                "review" => "purple",
                "done" => "green",
                _ => palette.next().expect("the palette has custom colors"),
            };
            Yaml::Mapping(
                [("id", id), ("color", color)]
                    .into_iter()
                    .map(|(key, value)| (yaml_key(key), yaml_key(value)))
                    .collect(),
            )
        })
        .collect(),
    )
}

fn check_new_ids(root: &Path, config: &str, folder: &Path) -> Result<(), WriteError> {
    let config = Config::parse(root, config).map_err(WriteError::Invalid)?;
    let (_, ids) = config.task_numbers(root);
    let mut seen = HashMap::new();
    // shortcut: recheck before publishing the new board, use a repository-wide lock if task
    // writers need to coordinate ID allocation across processes.
    for (id, path) in &ids {
        let new = Path::new(path).parent() == Some(folder);
        if seen.insert(id, new).is_some_and(|previous| previous || new) {
            return Err(WriteError::Refused(format!(
                "task ID {id} is already in use; rerun setup to allocate new IDs"
            )));
        }
    }
    Ok(())
}

impl Manifest {
    fn before(&self, path: &Path) -> Option<&str> {
        if path == Path::new(CONFIG) {
            self.config_before.as_deref()
        } else if path == Path::new(USERS) {
            self.users_before.as_deref()
        } else {
            None
        }
    }

    fn validate(&self) -> Result<(), WriteError> {
        let mut seen = HashSet::new();
        if !safe_relative(&self.board_folder)
            || self.board_folder == Path::new(META)
            || self.folders.iter().any(|path| {
                !safe_relative(path)
                    || !seen.insert(path)
                    || (path != Path::new(META) && !self.board_folder.starts_with(path))
            })
            || self.files.iter().any(|file| {
                !safe_relative(&file.path)
                    || !seen.insert(&file.path)
                    || !(file.path == Path::new(CONFIG)
                        || file.path == Path::new(USERS)
                        || file.path.parent() == Some(&self.board_folder)
                            && file.path.extension().is_some_and(|ext| ext == "md"))
            })
            || !self.files.iter().any(|file| file.path == Path::new(CONFIG))
        {
            return Err(WriteError::Invalid(
                "invalid paths in the setup manifest".into(),
            ));
        }
        Ok(())
    }

    fn remove(&self, root: &Path, force: bool, manifest_path: &Path) -> Result<(), WriteError> {
        let mut changes = Vec::new();
        for file in self.files.iter().rev() {
            let path = checked_path(root, &file.path)?;
            let current = read_optional(&path)?;
            let before = self.before(&file.path).map(str::as_bytes);
            if current.as_deref() == before {
                continue;
            }
            if !force
                && current
                    .as_ref()
                    .is_none_or(|bytes| version(bytes) != file.version)
            {
                return Err(WriteError::Refused(format!(
                    "{} changed after setup; use tasklode setup --undo --force to discard changes",
                    path.display()
                )));
            }
            changes.push((file, current, before));
        }
        for folder in &self.folders {
            let path = checked_path(root, folder)?;
            if path.exists() && !path.is_dir() {
                return Err(WriteError::Conflict(path));
            }
        }

        for (file, current, before) in changes {
            let path = checked_path(root, &file.path)?;
            if let Some(before) = before {
                write_settings_bytes(&path, current.as_deref(), before)?;
            } else {
                if read_optional(&path)? != current {
                    return Err(WriteError::Conflict(path));
                }
                fs::remove_file(&path).map_err(|error| settings_error(&path, &error))?;
            }
        }

        let mut folders = self.folders.iter().collect::<Vec<_>>();
        folders.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
        for folder in folders.into_iter().filter(|path| *path != Path::new(META)) {
            remove_empty_folder(&checked_path(root, folder)?)?;
        }
        fs::remove_file(manifest_path).map_err(|error| settings_error(manifest_path, &error))?;
        if self.folders.iter().any(|path| path == Path::new(META)) {
            remove_empty_folder(&checked_path(root, Path::new(META))?)?;
        }
        Ok(())
    }
}

fn lock(file: &File, path: &Path) -> Result<(), WriteError> {
    file.try_lock()
        .map_err(|error| settings_error(path, &error))
}

fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn checked_path(root: &Path, relative: &Path) -> Result<PathBuf, WriteError> {
    if !safe_relative(relative) {
        return Err(WriteError::Invalid(format!(
            "invalid setup path: {}",
            relative.display()
        )));
    }
    let mut path = root.to_path_buf();
    for part in relative.components() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_symlink() || !(meta.is_dir() || meta.is_file()) => {
                return Err(WriteError::Conflict(path));
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(settings_error(&path, &error)),
        }
    }
    Ok(path)
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, WriteError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(settings_error(path, &error)),
    }
}

fn remove_empty_folder(path: &Path) -> Result<(), WriteError> {
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(settings_error(path, &error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NewTask, tempdir::Dir};

    #[test]
    fn setup_colors_new_statuses() {
        let root = Dir::new();
        Setup::plan(&root.0, Path::new("tasks"), SetupSource::Empty)
            .unwrap()
            .apply(&root.0)
            .unwrap();
        let config = Config::load(&root.0).unwrap();
        let colors: Vec<_> = config.statuses.iter().map(|s| s.color.as_deref()).collect();
        assert_eq!(
            colors,
            [Some("gray"), Some("yellow"), Some("purple"), Some("green")]
        );

        let Yaml::Sequence(custom) =
            colored_statuses(["backlog", "doing", "waiting", "testing"].into_iter())
        else {
            panic!("expected statuses");
        };
        let colors: Vec<_> = custom.iter().map(|s| s["color"].as_str()).collect();
        assert_eq!(
            colors,
            [Some("gray"), Some("yellow"), Some("blue"), Some("orange")]
        );
    }

    #[test]
    fn setup_writes_queue_defaults_when_review_exists() {
        for statuses in [
            None,
            Some("[backlog, todo, done]"),
            Some("[backlog, todo, review, done]"),
        ] {
            let root = Dir::new();
            if let Some(statuses) = statuses {
                Config::init(&root.0, "existing", "TL").unwrap();
                let path = root.0.join(CONFIG);
                let before = fs::read_to_string(&path).unwrap();
                fs::write(
                    &path,
                    before.replace("[todo, in-progress, review, done]", statuses),
                )
                .unwrap();
            }
            Setup::plan(&root.0, Path::new("tasks"), SetupSource::Empty)
                .unwrap()
                .apply(&root.0)
                .unwrap();
            let config = Config::load(&root.0).unwrap();
            let expected = match statuses {
                None => Some(vec!["todo".into()]),
                Some(statuses) if statuses.contains("review") => {
                    Some(vec!["backlog".into(), "todo".into()])
                }
                _ => None,
            };
            assert_eq!(
                config.agent_queue.status.as_deref(),
                expected.as_ref().map(|_| "review")
            );
            assert_eq!(config.agent_queue.columns, expected);
        }
    }

    #[test]
    fn setup_users_round_trip_with_undo() {
        for existing in [false, true] {
            let root = Dir::new();
            let registry = root.0.join(USERS);
            let before = "# Local registry\r\nusers:\r\n  - id: '@owner'\r\n    kind: human\r\n";
            if existing {
                Config::init(&root.0, "existing", "TL").unwrap();
                fs::write(&registry, before).unwrap();
            }
            let user = NewUser {
                id: "@helper".into(),
                name: None,
                email: None,
                kind: crate::UserKind::Agent,
                github: None,
                gitlab: None,
            };
            Setup::plan(&root.0, Path::new("tasks"), SetupSource::Empty)
                .unwrap()
                .with_users(&root.0, &[user])
                .unwrap()
                .apply(&root.0)
                .unwrap();
            let (users, error) = crate::load_users(&root.0);
            assert!(error.is_none());
            assert_eq!(users.last().unwrap().id, "@helper");
            assert_eq!(users.last().unwrap().kind, "agent");
            if existing {
                assert!(fs::read_to_string(&registry).unwrap().starts_with(before));
            }
            Setup::undo(&root.0, false).unwrap();
            if existing {
                assert_eq!(fs::read_to_string(&registry).unwrap(), before);
            } else {
                assert!(!registry.exists());
            }
        }
    }

    #[test]
    fn rolls_back_if_an_existing_board_claims_a_planned_id() {
        let root = Dir::new();
        Config::init(&root.0, "existing", "TL").unwrap();
        let config_path = root.0.join(CONFIG);
        let before = fs::read(&config_path).unwrap();
        let plan = Setup::plan(
            &root.0,
            Path::new("imported"),
            SetupSource::Collection("- title: Plant mint\n", ImportFormat::Yaml),
        )
        .unwrap();
        let added = Config::load(&root.0)
            .unwrap()
            .create_task(
                &root.0,
                "main",
                &NewTask {
                    title: "Label seed tray".into(),
                    status: "todo".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(added.id, "TL-1");

        assert!(
            plan.apply(&root.0)
                .unwrap_err()
                .to_string()
                .contains("already in use")
        );
        assert!(!root.0.join("imported").exists());
        assert!(!root.0.join(MANIFEST).exists());
        assert_eq!(fs::read(config_path).unwrap(), before);
        assert!(root.0.join(added.path).is_file());
    }

    #[cfg(unix)]
    #[test]
    fn undo_refuses_a_replaced_folder_even_with_force() {
        let root = Dir::new();
        let outside = Dir::new();
        let target = Path::new("imported");
        let plan = Setup::plan(
            &root.0,
            target,
            SetupSource::Collection("- title: Store seeds\n", ImportFormat::Yaml),
        )
        .unwrap();
        plan.apply(&root.0).unwrap();
        fs::rename(root.0.join(target), outside.0.join(target)).unwrap();
        std::os::unix::fs::symlink(outside.0.join(target), root.0.join(target)).unwrap();

        assert!(Setup::undo(&root.0, true).is_err());
        assert!(outside.0.join("imported/TL-1-store-seeds.md").is_file());
        assert!(root.0.join(CONFIG).is_file());
        assert!(root.0.join(MANIFEST).is_file());
    }
}

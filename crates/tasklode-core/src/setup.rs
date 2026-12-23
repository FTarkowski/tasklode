use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use saphyr::Yaml;
use serde::{Deserialize, Serialize};

use crate::board_settings::{
    append_board, available_id, replace_node, replace_queue_setting, validate_board_id,
};
use crate::edit::{read_mapping, yaml_key};
use crate::fingerprint::version;
use crate::init::{initial_config, resolve_new_board_folder};
use crate::settings::{
    CONFIG, USERS, checked_path, safe_relative, settings_error, write_settings_bytes,
    write_settings_file,
};
use crate::tasks::{next_after, slug, today};
use crate::users::plan_new_users;
use crate::{AdoptReport, COLORS, Config, ImportFormat, ImportReport, NewUser, WriteError};

const META: &str = ".tasklode";
const MANIFEST: &str = ".tasklode/setup-manifest.json";

#[derive(Clone, Copy)]
pub enum SetupSource<'a> {
    Empty,
    Existing,
    Collection(&'a str, ImportFormat),
    AreaCollection(&'a str, ImportFormat, &'a str),
    FileCollection(&'a str, ImportFormat, &'a Path, Option<&'a str>),
    Notes(&'a Path, &'a HashSet<PathBuf>),
}

pub struct Setup {
    pub board: String,
    pub imports: Vec<ImportReport>,
    pub adoptions: Vec<AdoptReport>,
    pub columns: BTreeMap<String, usize>,
    pub areas: BTreeSet<String>,
    pub board_counts: Vec<usize>,
    manifest: Manifest,
    manifest_path: PathBuf,
    contents: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    board_folder: PathBuf,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extra_folders: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    files: Vec<WrittenFile>,
    config_before: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    migrations: Vec<Migration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    users_before: Option<String>,
}

const IMPORTED_FROM: &str = "# imported_from: ";
const MIGRATED: &str = "MIGRATED TO TASKLODE";
const MIGRATION_NOTICE: &str = "THIS FILE IS NO LONGER USED; add and change tasks with Tasklode";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Migration {
    path: PathBuf,
    header: String,
    before: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenFile {
    path: PathBuf,
    version: String,
}

impl Setup {
    pub fn plan(root: &Path, folder: &Path, source: SetupSource<'_>) -> Result<Self, WriteError> {
        let normalized = crate::portable_path(folder)?;
        let folder = Path::new(&normalized);
        Self::plan_many(
            root,
            &[(
                &Self::board_name(
                    folder
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .as_ref(),
                ),
                folder,
                &[source],
            )],
        )
    }

    pub fn read_import_source(
        root: &Path,
        path: &Path,
        format: ImportFormat,
    ) -> Result<(String, String), WriteError> {
        if path.components().next().is_some_and(|part| {
            let name = part.as_os_str();
            name.eq_ignore_ascii_case(".git") || name.eq_ignore_ascii_case(META)
        }) {
            return Err(WriteError::Invalid(
                "choose a source outside repository metadata".into(),
            ));
        }
        let source = checked_path(root, path)?;
        if format != ImportFormat::BacklogMd && !source.is_file() {
            return Err(WriteError::Invalid(
                "choose a task list file inside the repository".into(),
            ));
        }
        let original = format.read_source(&source)?;
        if Self::is_migrated(&original) {
            return Err(WriteError::Refused(
                "the source is already marked as migrated".into(),
            ));
        }
        let source_version = version(original.as_bytes());
        Ok((original, source_version))
    }

    pub fn plan_board_add(
        root: &Path,
        id: &str,
        folder: &Path,
        entry: SetupSource<'_>,
    ) -> Result<Self, WriteError> {
        let normalized = crate::portable_path(folder)?;
        let folder = Path::new(&normalized);
        Config::load(root).map_err(WriteError::File)?;
        let entries = [SetupSource::Existing, entry];
        let sources = if root.join(folder).is_dir() {
            &entries[..]
        } else {
            &entries[1..]
        };
        Self::plan_many(root, &[(id, folder, sources)])
    }

    pub fn plan_many(
        root: &Path,
        boards: &[(&str, &Path, &[SetupSource<'_>])],
    ) -> Result<Self, WriteError> {
        let root = root
            .canonicalize()
            .map_err(|error| settings_error(root, &error))?;
        let root = root.as_path();
        let normalized = boards
            .iter()
            .map(|&(_, folder, _)| crate::portable_path(folder))
            .collect::<Result<Vec<_>, _>>()?;
        let &(first_id, _, _) = boards
            .first()
            .ok_or_else(|| WriteError::Invalid("select a board".into()))?;
        let manifest_path = setup_manifest(root, true)?;
        let config_path = checked_path(root, Path::new(CONFIG))?;
        let original = read_optional(&config_path)?
            .map(String::from_utf8)
            .transpose()
            .map_err(|error| settings_error(&config_path, &error))?;
        validate_board_id(first_id)?;
        let mut text = original
            .clone()
            .map_or_else(|| initial_config(root, first_id, &normalized[0], "TL"), Ok)?;
        let mut planned = Vec::new();
        for (index, (&(id, _, sources), folder)) in boards.iter().zip(&normalized).enumerate() {
            let folder = Path::new(folder);
            let existing = sources
                .iter()
                .any(|source| matches!(source, SetupSource::Existing));
            let target = if existing && folder == Path::new(".") {
                root.to_path_buf()
            } else {
                checked_path(root, folder)?
            };
            if (existing && !target.is_dir()) || (!existing && target.exists()) {
                return Err(WriteError::Conflict(target));
            }
            let config = Config::parse(root, &text).map_err(WriteError::Invalid)?;
            if index != 0 || original.is_some() {
                if config
                    .boards
                    .iter()
                    .any(|board| board.resolved_path == target)
                {
                    return Err(WriteError::Conflict(target));
                }
                available_id(&config, id)?;
                resolve_new_board_folder(root, id, folder)?;
                text = append_board(&config_path, &text, id, folder)?;
            }
            planned.push((id, folder, sources));
        }
        let mut config = Config::parse(root, &text).map_err(WriteError::Invalid)?;

        if original.is_none() {
            let ids = config
                .defaults
                .statuses
                .iter()
                .map(|status| status.id.as_str());
            text = replace_node(&config_path, &text, "statuses", colored_statuses(ids))?;
        }

        if original.is_none()
            && let Some(review) = config
                .defaults
                .statuses
                .iter()
                .find(|status| status.is_review())
        {
            if config.defaults.agent_queue.columns.is_none() {
                let columns = config
                    .defaults
                    .statuses
                    .iter()
                    .filter(|status| {
                        matches!(
                            status.id.as_str(),
                            "todo" | "backlog" | "open" | "pending" | "queue"
                        ) && !status.is_review()
                            && !config.defaults.done_statuses.contains(&status.id)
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
            if config.defaults.agent_queue.status.is_none() {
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
        let mut imports = Vec::new();
        let mut adoptions = Vec::new();
        let mut columns = BTreeMap::new();
        let mut areas = BTreeSet::new();
        let mut board_counts = Vec::new();
        for (board, _, sources) in &planned {
            if sources
                .iter()
                .any(|source| matches!(source, SetupSource::Existing))
            {
                let (paths, _) = Config::board_markdown_paths(root, config.board(board)?);
                let found: BTreeSet<_> = paths
                    .into_iter()
                    .filter_map(|path| {
                        let text = fs::read_to_string(path).ok()?;
                        let file = crate::TaskFile::parse(&text).ok()?;
                        let yaml = read_mapping(file.frontmatter()).ok()?;
                        if yaml.get(&yaml_key("type"))?.as_str()? != "task" {
                            return None;
                        }
                        let area = crate::board::scalar(yaml.get(&yaml_key(&config.fields.area))?)?;
                        (!area.is_empty()
                            && area.trim() == area
                            && !area.chars().any(char::is_control))
                        .then_some(area)
                    })
                    .collect();
                text = config.import_areas(&config_path, &text, Some(board), &found)?;
                config = Config::parse(root, &text).map_err(WriteError::Invalid)?;
                areas.extend(found);
            }
        }
        let (mut highest, _) = config.task_numbers(root);
        for (board, folder, sources) in &planned {
            config.check_unlocked(config.board(board)?)?;
            let start = files.len();
            for &entry in *sources {
                match entry {
                    SetupSource::Empty | SetupSource::Existing => {}
                    SetupSource::Collection(source, format)
                    | SetupSource::AreaCollection(source, format, _)
                    | SetupSource::FileCollection(source, format, _, _) => {
                        let (source_path, area) = match entry {
                            SetupSource::FileCollection(_, _, path, area) => (Some(path), area),
                            SetupSource::AreaCollection(_, _, area) => (None, Some(area)),
                            _ => (None, None),
                        };
                        let (report, tasks) =
                            config.preview_import(root, board, source, format, None, area)?;
                        text =
                            config.import_areas(&config_path, &text, Some(board), &report.areas)?;
                        config = Config::parse(root, &text).map_err(WriteError::Invalid)?;
                        areas.extend(report.areas.iter().cloned());
                        let provenance = source_path
                            .map(|path| {
                                let path = path
                                    .to_string_lossy()
                                    .replace(std::path::MAIN_SEPARATOR, "/");
                                serde_json::to_string(&path)
                                    .map(|path| format!("{IMPORTED_FROM}{path}\n"))
                            })
                            .transpose()
                            .map_err(|error| WriteError::Invalid(error.to_string()))?;
                        let mut ids = crate::import::ImportIds::default();
                        let mut planned_tasks = Vec::with_capacity(tasks.len());
                        for (_, row) in tasks {
                            highest = next_after(highest)?;
                            let id = format!("{}-{highest}", config.id_prefix);
                            ids.record(&row, &id);
                            planned_tasks.push((id, row));
                        }
                        for (id, mut task) in planned_tasks {
                            ids.resolve(&mut task, &id);
                            let (title, text) = config.render_imported_task(
                                root,
                                config.board_options(board)?,
                                &task,
                                &id,
                            )?;
                            let path = folder.join(format!("{id}-{}.md", slug(title, "task")));
                            let text = if let Some(provenance) = &provenance {
                                let mut file = crate::TaskFile::parse(&text)
                                    .map_err(|error| WriteError::Invalid(error.to_string()))?;
                                file.frontmatter.insert_str(0, provenance);
                                file.to_text()
                            } else {
                                text
                            };
                            files.push((path, text));
                        }
                        for (column, count) in &report.columns {
                            *columns.entry(column.clone()).or_default() += count;
                        }
                        imports.push(report);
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
                        adoptions.push(config.adopt_notes(
                            root,
                            source,
                            (config.board_options(board)?, None),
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
            }
            board_counts.push(files.len() - start);
        }
        if original.is_none() && !checked_path(root, Path::new(USERS))?.exists() {
            files.push((USERS.into(), "users: []\n".into()));
        }
        files.push((CONFIG.into(), text));

        let mut folders = Vec::new();
        for path in
            std::iter::once(Path::new(META)).chain(planned.iter().map(|(_, folder, _)| *folder))
        {
            for ancestor in path.ancestors().filter(|path| !path.as_os_str().is_empty()) {
                if ancestor != Path::new(".")
                    && !checked_path(root, ancestor)?.exists()
                    && !folders.iter().any(|dir| dir == ancestor)
                {
                    folders.push(manifest_path_value(ancestor.to_path_buf()));
                }
            }
        }
        folders.sort_by_key(|path| path.components().count());
        let (files, contents) = files
            .into_iter()
            .map(|(path, text)| {
                (
                    WrittenFile {
                        path: manifest_path_value(path),
                        version: version(text.as_bytes()),
                    },
                    text,
                )
            })
            .unzip();
        let manifest = Manifest {
            board_folder: normalized[0].as_str().into(),
            extra_folders: planned
                .iter()
                .skip(1)
                .map(|(_, folder, _)| (*folder).into())
                .collect(),
            folders,
            files,
            config_before: original,
            migrations: Vec::new(),
            users_before: None,
        };
        manifest.validate()?;
        Ok(Self {
            board: first_id.into(),
            imports,
            adoptions,
            columns,
            areas,
            board_counts,
            manifest,
            manifest_path,
            contents,
        })
    }

    pub fn is_migrated(source: &str) -> bool {
        migration_header(source).is_some()
    }

    pub fn migrated_folder(source: &str) -> Option<String> {
        let (_, folder) = migration_header(source)?.split_once(" | FOLDER: ")?;
        Some(
            folder
                .trim_end_matches(" -->")
                .replace("&#45;&#45;", "--")
                .replace('\\', "/"),
        )
    }

    pub fn imported_from(text: &str) -> Option<String> {
        let file = crate::TaskFile::parse(text).ok()?;
        if let Some(path) = file
            .frontmatter()
            .lines()
            .find_map(|line| line.strip_prefix(IMPORTED_FROM))
        {
            return serde_json::from_str(path).ok();
        }
        let yaml = read_mapping(file.frontmatter()).ok()?;
        yaml.get(&yaml_key("imported_from"))
            .and_then(Yaml::as_str)
            .map(str::to_owned)
    }

    pub fn mark_migrated(
        &mut self,
        path: &Path,
        original: &str,
        format: ImportFormat,
        folder: &Path,
        count: usize,
    ) -> Result<(), WriteError> {
        if count == 0
            || matches!(
                format,
                ImportFormat::Csv | ImportFormat::Github | ImportFormat::BacklogMd
            )
        {
            return Ok(());
        }
        if Self::is_migrated(original) {
            return Err(WriteError::Refused(
                "the source is already marked as migrated".into(),
            ));
        }
        let eol = if original
            .lines()
            .next()
            .is_some_and(|line| original.as_bytes().get(line.len()) == Some(&b'\r'))
        {
            "\r\n"
        } else {
            "\n"
        };
        let mut displayed = String::new();
        for ch in crate::portable_path(folder)?.chars() {
            if ch.is_control() {
                displayed.extend(ch.escape_default());
            } else {
                displayed.push(ch);
            }
        }
        let summary = format!(
            "{MIGRATED}: {} | {count} TASKS | FOLDER: {displayed}",
            today()
        );
        let header = if format == ImportFormat::Gfm {
            format!(
                "<!-- {}{eol}{MIGRATION_NOTICE}{eol}-->{eol}{eol}",
                summary.replace("--", "&#45;&#45;")
            )
        } else {
            format!("# {summary}{eol}# {MIGRATION_NOTICE}{eol}")
        };
        self.manifest.migrations.push(Migration {
            path: manifest_path_value(path.into()),
            header,
            before: version(original.as_bytes()),
        });
        self.manifest.validate()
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

    pub fn is_task_file(text: &str) -> bool {
        let Ok(file) = crate::TaskFile::parse(text) else {
            return false;
        };
        let Ok(yaml) = read_mapping(file.frontmatter()) else {
            return false;
        };
        yaml.get(&yaml_key("type"))
            .and_then(crate::board::scalar)
            .as_deref()
            == Some("task")
            && yaml
                .get(&yaml_key("id"))
                .and_then(crate::board::scalar)
                .is_some_and(|id| !id.trim().is_empty())
    }

    pub fn board_name(source_name: &str) -> String {
        let name = slug(source_name, "todo");
        let reserved = matches!(name.as_str(), "con" | "prn" | "aux" | "nul")
            || matches!(
                name.as_bytes(),
                [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
            );
        if cfg!(windows) && reserved {
            return format!("{name}-board");
        }
        name
    }

    pub fn suggested_user_id(name: &str, email: &str) -> String {
        let local = email.split_once('@').map_or("", |(local, _)| local);
        format!("@{}", slug(name, &slug(local, "member")))
    }

    pub fn apply(self, root: &Path) -> Result<(), WriteError> {
        let manifest_path = checked_path(root, &self.manifest_path)?;
        let json = serde_json::to_string_pretty(&self.manifest)
            .map_err(|error| settings_error(&manifest_path, &error))?;
        let mut applied = Manifest {
            board_folder: self.manifest.board_folder.clone(),
            extra_folders: self.manifest.extra_folders.clone(),
            folders: Vec::new(),
            files: Vec::new(),
            config_before: self.manifest.config_before.clone(),
            migrations: Vec::new(),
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
            let mut migrations = self.manifest.migrations.into_iter();
            for (file, content) in self.manifest.files.into_iter().zip(&self.contents) {
                let path = checked_path(root, &file.path)?;
                if file.path == Path::new(CONFIG) {
                    check_new_ids(root, content, &applied)?;
                    for migration in migrations.by_ref() {
                        let path = checked_path(root, &migration.path)?;
                        if let Some(before) = &applied.config_before {
                            Config::parse(root, before)
                                .map_err(WriteError::Invalid)?
                                .check_task_write(root, &path)?;
                        }
                        let original = fs::read_to_string(&path)
                            .map_err(|error| settings_error(&path, &error))?;
                        if version(original.as_bytes()) != migration.before {
                            return Err(WriteError::Conflict(path));
                        }
                        let (bom, body) = split_bom(&original);
                        let marked = format!("{bom}{}{body}", migration.header);
                        write_settings_file(&path, Some(&original), &marked)?;
                        applied.migrations.push(migration);
                    }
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
        // A concurrent fork can keep a duplicate descriptor alive past close.
        // Setup is already committed, so fall back to close if unlocking fails.
        let _ = file.unlock();
        Ok(())
    }

    pub fn undo(root: &Path, force: bool) -> Result<(), WriteError> {
        let relative = setup_manifest(root, false)?;
        let start = Instant::now();
        let (path, mut file) = loop {
            // Another undo may remove the manifest while we wait. Reopen the same name.
            let path = checked_path(root, &relative)?;
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .map_err(|error| settings_error(&path, &error))?;
            match lock(&file, &path) {
                Ok(()) => break (path, file),
                Err(WriteError::Busy(_)) if start.elapsed() < Duration::from_secs(1) => {
                    drop(file);
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error),
            }
        };
        let mut json = String::new();
        file.read_to_string(&mut json)
            .map_err(|error| settings_error(&path, &error))?;
        let manifest: Manifest =
            serde_json::from_str(&json).map_err(|error| settings_error(&path, &error))?;
        manifest.validate()?;
        if let Ok(config) = Config::load(root) {
            let previous = manifest
                .config_before
                .as_deref()
                .and_then(|text| Config::parse(root, text).ok());
            for board in &config.boards {
                if !previous.as_ref().is_some_and(|before| {
                    before.boards.contains(board)
                        && before.board_options(&board.id).ok() == Some(config.effective(board))
                }) {
                    config.check_unlocked(board)?;
                }
            }
            for migration in &manifest.migrations {
                config.check_task_write(root, &checked_path(root, &migration.path)?)?;
            }
        }
        manifest.remove(root, force, &path)
    }
}

fn migration_header(source: &str) -> Option<&str> {
    let line = source.trim_start_matches('\u{feff}').lines().next()?;
    let header = line
        .strip_prefix("# ")
        .or_else(|| line.strip_prefix("<!-- "))?;
    header.strip_prefix(MIGRATED)?.strip_prefix(':')
}

fn split_bom(text: &str) -> (&str, &str) {
    text.strip_prefix('\u{feff}')
        .map_or(("", text), |body| ("\u{feff}", body))
}

fn setup_manifest(root: &Path, next: bool) -> Result<PathBuf, WriteError> {
    let dir = checked_path(root, Path::new(META))?;
    let mut latest = 0u64;
    match fs::read_dir(&dir) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|error| settings_error(&dir, &error))?;
                let name = entry.file_name();
                let number = name.to_str().and_then(|name| {
                    if name == "setup-manifest.json" {
                        return Some(1);
                    }
                    let number = name
                        .strip_prefix("setup-manifest-")?
                        .strip_suffix(".json")?;
                    let parsed = number.parse::<u64>().ok()?;
                    (parsed >= 2 && number == parsed.to_string()).then_some(parsed)
                });
                latest = latest.max(number.unwrap_or_default());
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(settings_error(&dir, &error)),
    }
    let number = if next { next_after(latest)? } else { latest };
    match number {
        0 => Err(WriteError::NotFound("no setup to undo".into())),
        1 => Ok(MANIFEST.into()),
        _ => Ok(Path::new(META).join(format!("setup-manifest-{number}.json"))),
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

fn check_new_ids(root: &Path, config: &str, manifest: &Manifest) -> Result<(), WriteError> {
    let config = Config::parse(root, config).map_err(WriteError::Invalid)?;
    let (_, ids) = config.task_numbers(root);
    let mut seen = HashMap::new();
    // shortcut: recheck before publishing the new board, use a repository-wide lock if task
    // writers need to coordinate ID allocation across processes.
    for (id, path) in &ids {
        let new = manifest.boards().any(|folder| {
            Path::new(path).parent().is_some_and(|parent| {
                parent == folder || (parent.as_os_str().is_empty() && folder == Path::new("."))
            })
        });
        if seen.insert(id, new).is_some_and(|previous| previous || new) {
            return Err(WriteError::Refused(format!(
                "task ID {id} is already in use; rerun setup to allocate new IDs"
            )));
        }
    }
    Ok(())
}

impl Manifest {
    fn boards(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.board_folder.as_path())
            .chain(self.extra_folders.iter().map(PathBuf::as_path))
    }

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
        if self
            .boards()
            .any(|path| (path != Path::new(".") && !safe_relative(path)) || path == Path::new(META))
            || self.folders.iter().any(|path| {
                !safe_relative(path)
                    || !seen.insert(path)
                    || (path != Path::new(META)
                        && !self.boards().any(|board| board.starts_with(path)))
            })
            || self.files.iter().any(|file| {
                !safe_relative(&file.path)
                    || !seen.insert(&file.path)
                    || !(file.path == Path::new(CONFIG)
                        || file.path == Path::new(USERS)
                        || self.boards().any(|board| file.path.parent() == Some(board))
                            && file.path.extension().is_some_and(|ext| ext == "md"))
            })
            || self.migrations.iter().any(|migration| {
                !safe_relative(&migration.path)
                    || migration.path.starts_with(META)
                    || migration.path.starts_with(".git")
                    || !seen.insert(&migration.path)
                    || !Setup::is_migrated(&migration.header)
                    || !migration.header.ends_with('\n')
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
        let mut sources = Vec::new();
        for migration in &self.migrations {
            let path = checked_path(root, &migration.path)?;
            let current =
                fs::read_to_string(&path).map_err(|error| settings_error(&path, &error))?;
            if version(current.as_bytes()) == migration.before {
                continue;
            }
            let (bom, body) = split_bom(&current);
            let restored = body
                .strip_prefix(&migration.header)
                .map(|body| format!("{bom}{body}"))
                .ok_or_else(|| {
                    WriteError::Refused(format!(
                        "the migration header in {} has changed",
                        path.display()
                    ))
                })?;
            sources.push((path, current, restored));
        }

        for folder in &self.folders {
            let path = checked_path(root, folder)?;
            if path.exists() && !path.is_dir() {
                return Err(WriteError::Conflict(path));
            }
        }

        for (path, current, restored) in sources {
            write_settings_file(&path, Some(&current), &restored)?;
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
    file.try_lock().map_err(|error| match error {
        fs::TryLockError::WouldBlock => WriteError::Busy(path.to_owned()),
        fs::TryLockError::Error(error) => settings_error(path, &error),
    })
}

fn manifest_path_value(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(text) = path.to_str() {
        return PathBuf::from(text.replace('\\', "/"));
    }
    path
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
    fn forced_undo_cannot_remove_a_locked_board() {
        let root = Dir::new();
        Setup::plan(&root.0, Path::new("tasks"), SetupSource::Empty)
            .unwrap()
            .apply(&root.0)
            .unwrap();
        let path = root.0.join(CONFIG);
        let locked = format!("{}\nlocked: true\n", fs::read_to_string(&path).unwrap());
        fs::write(&path, &locked).unwrap();
        assert!(matches!(
            Setup::undo(&root.0, true),
            Err(WriteError::Refused(_))
        ));
        assert_eq!(fs::read_to_string(path).unwrap(), locked);
        assert!(root.0.join("tasks").is_dir());
    }

    #[test]
    fn undo_waits_for_a_busy_manifest() {
        let root = Dir::new();
        Setup::plan(&root.0, Path::new("tasks"), SetupSource::Empty)
            .unwrap()
            .apply(&root.0)
            .unwrap();
        let path = root.0.join(MANIFEST);
        let file = File::options().read(true).write(true).open(&path).unwrap();
        file.try_lock().unwrap();
        assert!(matches!(Setup::undo(&root.0, false), Err(WriteError::Busy(p)) if p == path));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(file);
        });
        Setup::undo(&root.0, false).unwrap();
        release.join().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn setup_colors_new_statuses() {
        let root = Dir::new();
        Setup::plan(&root.0, Path::new("tasks"), SetupSource::Empty)
            .unwrap()
            .apply(&root.0)
            .unwrap();
        let config = Config::load(&root.0).unwrap();
        let colors: Vec<_> = config
            .defaults
            .statuses
            .iter()
            .map(|s| s.color.as_deref())
            .collect();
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
        let root = Dir::new();
        Setup::plan(&root.0, Path::new("tasks"), SetupSource::Empty)
            .unwrap()
            .apply(&root.0)
            .unwrap();
        let config = Config::load(&root.0).unwrap();
        assert_eq!(
            config.defaults.agent_queue.status.as_deref(),
            Some("review")
        );
        assert_eq!(
            config.defaults.agent_queue.columns,
            Some(vec!["todo".into()])
        );
    }

    #[test]
    fn setup_normalizes_board_paths_in_config_headers_and_undo() {
        let root = Dir::new();
        let folder = Path::new(r"docs\\todo\\");
        let extra = Path::new(r"docs/next\items");
        let source = Path::new("docs/list.yml");
        let original = "- title: Plant mint\r\n";
        fs::create_dir(root.0.join("docs")).unwrap();
        fs::write(root.0.join(source), original).unwrap();
        let sources = [SetupSource::Collection(original, ImportFormat::Yaml)];
        let mut plan = Setup::plan_many(
            &root.0,
            &[
                ("todo", folder, &sources),
                ("next", extra, &[SetupSource::Empty]),
            ],
        )
        .unwrap();
        plan.mark_migrated(source, original, ImportFormat::Yaml, folder, 1)
            .unwrap();
        plan.apply(&root.0).unwrap();
        let config = fs::read_to_string(root.0.join(CONFIG)).unwrap();
        assert!(config.contains("docs/todo"));
        assert!(config.contains("docs/next/items"));
        assert!(!config.contains('\\'));
        let manifest = fs::read_to_string(root.0.join(MANIFEST)).unwrap();
        assert!(manifest.contains("docs/todo/TL-1-plant-mint.md"));
        assert!(manifest.contains("docs/next/items"));
        assert!(!manifest.contains("\\\\"));
        let marked = fs::read_to_string(root.0.join(source)).unwrap();
        assert_eq!(
            Setup::migrated_folder(&marked).as_deref(),
            Some("docs/todo")
        );
        assert!(marked.contains("FOLDER: docs/todo\r\n"));
        Setup::undo(&root.0, false).unwrap();
        assert_eq!(fs::read_to_string(root.0.join(source)).unwrap(), original);
        assert!(!root.0.join("docs/todo").exists());
        assert!(!root.0.join("docs/next").exists());
    }

    #[cfg(windows)]
    #[test]
    fn manifest_paths_from_native_joins_use_forward_slashes() {
        let path = Path::new(r"docs\todo").join("task.md");
        assert_eq!(
            manifest_path_value(path).to_str(),
            Some("docs/todo/task.md")
        );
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

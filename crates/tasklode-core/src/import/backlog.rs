use super::*;
use crate::edit::{read_mapping, yaml_key};
use crate::settings::settings_error;

// Keep one deterministic snapshot for both setup's source version and parsing.
pub(super) fn read(path: &Path) -> Result<String, WriteError> {
    let tasks = checked_path(path, Path::new("tasks"))?;
    let dir = if tasks.is_dir() {
        tasks.as_path()
    } else {
        path
    };
    let mut files = BTreeMap::new();
    let error = |e| settings_error(dir, &e);
    for entry in fs::read_dir(dir).map_err(error)? {
        let entry = entry.map_err(error)?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let lower = name.to_ascii_lowercase();
        if !lower.starts_with("task-") || !lower.ends_with(".md") {
            continue;
        }
        if !entry.file_type().map_err(error)?.is_file() {
            return Err(WriteError::Conflict(entry.path()));
        }
        let text =
            fs::read_to_string(entry.path()).map_err(|e| settings_error(&entry.path(), &e))?;
        files.insert(name.to_owned(), text);
    }
    serde_json::to_string(&files).map_err(|e| settings_error(dir, &e))
}

pub(super) fn parse(source: &str, ctx: &Adapter<'_>, report: &mut ImportReport) -> Vec<Item<Row>> {
    let Ok(files) = serde_json::from_str::<BTreeMap<String, String>>(source) else {
        return vec![(1, Err("expected a Backlog.md folder".into()))];
    };
    let members = ctx.members();
    files
        .into_iter()
        .enumerate()
        .map(|(index, (name, text))| {
            let line = index + 1;
            let item = parse_file(&text, ctx, &members, line, report)
                .map_err(|error| format!("{name}: {error}"));
            (line, item)
        })
        .collect()
}

fn parse_file(
    text: &str,
    ctx: &Adapter<'_>,
    members: &HashSet<String>,
    line: usize,
    report: &mut ImportReport,
) -> Result<Row, String> {
    let file = TaskFile::parse(text).map_err(|e| e.to_string())?;
    let fields = read_mapping(file.frontmatter()).map_err(|e| e.to_string())?;
    let field = |key| fields.get(&yaml_key(key)).and_then(scalar);
    let list = |key| -> Result<Vec<String>, String> {
        match fields.get(&yaml_key(key)) {
            None | Some(Yaml::Value(Scalar::Null)) => Ok(Vec::new()),
            Some(Yaml::Sequence(values)) => values
                .iter()
                .map(scalar)
                .collect::<Option<_>>()
                .ok_or_else(|| format!("invalid {key} list")),
            Some(value) => scalar(value)
                .map(|s| vec![s])
                .ok_or_else(|| format!("invalid {key}")),
        }
    };
    let priority = field("priority")
        .map(|p| p.to_ascii_lowercase())
        .filter(|p| matches!(p.as_str(), "high" | "medium" | "low") && ctx.priorities.contains(p));
    Ok(Row {
        task: NewTask {
            title: field("title").ok_or("missing title")?,
            status: ctx.external_status(&field("status").unwrap_or_default())?,
            // Task files are written with LF, so a CRLF source must not mix line endings.
            body: Some(file.body().replace("\r\n", "\n")),
            tags: list("labels")?,
            assignees: assignees(list("assignee")?.into_iter(), members, line, report),
            priority,
            ..Default::default()
        },
        created: created(field("created_date").as_deref())?,
        source_id: field("id").filter(|id| !id.is_empty()),
        dependencies: list("dependencies")?,
        ..Default::default()
    })
}

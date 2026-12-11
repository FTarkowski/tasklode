use std::{collections::BTreeSet, path::Path};

use crate::{
    Config, Direction, Edit, TaskFile, WriteError,
    board::valid_color,
    settings::{
        edit_config, parse_settings, quote, read_settings, replace_setting, settings_error,
        write_changes,
    },
    users::referencing_tasks,
};

impl Config {
    pub fn add_priority(
        root: &Path,
        id: &str,
        color: Option<&str>,
        animate: Option<bool>,
    ) -> Result<(), WriteError> {
        valid_name(id)?;
        validate_color(color)?;
        edit_config(root, "priorities", |mut config| {
            config.require_priority_field()?;
            config.require_unused_priority(id)?;
            if config.priorities.is_empty() {
                // Introducing the allow-list must keep existing task priorities valid.
                config.priorities = config
                    .boards
                    .iter()
                    .flat_map(|board| config.read_board(root, board).0)
                    .filter_map(|card| card.priority)
                    .filter(|value| value != id)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
            }
            config.priorities.push(id.into());
            if let Some(color) = color {
                config.priority_colors.insert(id.into(), color.into());
            }
            if let Some(animate) = animate {
                config.priority_animations.insert(id.into(), animate);
            }
            Ok((render(&config), ()))
        })
    }

    pub fn move_priority(root: &Path, id: &str, direction: Direction) -> Result<(), WriteError> {
        edit_config(root, "priorities", |mut config| {
            let from = config.priority_index(id)?;
            let to = match direction {
                Direction::Left => from.checked_sub(1),
                Direction::Right => (from + 1 < config.priorities.len()).then_some(from + 1),
            }
            .ok_or_else(|| WriteError::Invalid("the priority is already at the edge".into()))?;
            config.priorities.swap(from, to);
            Ok((render(&config), ()))
        })
    }

    /// Keep explicit appearance settings on rename unless the caller changes them.
    pub fn rename_priority(
        root: &Path,
        id: &str,
        name: &str,
        color: Option<Option<&str>>,
        animate: Option<Option<bool>>,
    ) -> Result<(), WriteError> {
        if id != name {
            valid_name(name)?;
        }
        validate_color(color.flatten())?;
        change(root, id, Some(name), color, animate, true)
    }

    pub fn remove_priority(root: &Path, id: &str, clear: bool) -> Result<(), WriteError> {
        change(root, id, None, None, None, clear)
    }

    fn priority_index(&self, id: &str) -> Result<usize, WriteError> {
        self.priorities
            .iter()
            .position(|value| value == id)
            .ok_or_else(|| WriteError::NotFound(format!("no priority `{id}`")))
    }

    fn require_unused_priority(&self, id: &str) -> Result<(), WriteError> {
        if self.priorities.iter().any(|value| value == id) {
            return Err(WriteError::Invalid(format!(
                "priority `{id}` already exists"
            )));
        }
        Ok(())
    }

    fn require_priority_field(&self) -> Result<(), WriteError> {
        if self.status_field == "priority" {
            return Err(WriteError::Invalid(
                "`priority` is configured as the status field".into(),
            ));
        }
        Ok(())
    }
}

fn change(
    root: &Path,
    id: &str,
    next: Option<&str>,
    color: Option<Option<&str>>,
    animate: Option<Option<bool>>,
    clear: bool,
) -> Result<(), WriteError> {
    let path = root.join(".tasklode/config.yml");
    let text = read_settings(&path)?;
    let mut config = parse_settings(root, &path, &text)?;
    config.require_priority_field()?;
    let index = config.priority_index(id)?;
    let previous_color = config.priority_colors.remove(id);
    let previous_animation = config.priority_animations.remove(id);
    if let Some(name) = next {
        if id != name {
            config.require_unused_priority(name)?;
            config.priorities[index] = name.into();
        }
        if let Some(color) = color.unwrap_or(previous_color.as_deref()) {
            config.priority_colors.insert(name.into(), color.into());
        }
        if let Some(animate) = animate.unwrap_or(previous_animation) {
            config.priority_animations.insert(name.into(), animate);
        }
    } else {
        config.priorities.remove(index);
    }
    let updated = replace_setting(&path, &text, "priorities", &render(&config))?;
    let mut changes = Vec::new();
    if next != Some(id) {
        let tasks = referencing_tasks(root, &config, "priority", id, |card| {
            card.priority.as_deref() == Some(id)
        })?;
        if !clear && !tasks.is_empty() {
            return Err(WriteError::Refused(format!(
                "{} task(s) still use `{id}` (archived ones included); request clear to remove assignments",
                tasks.len()
            )));
        }
        let value = next.map(quote);
        let edit = match value.as_deref() {
            Some(value) => Edit::Set {
                key: "priority",
                value,
            },
            None => Edit::Remove { key: "priority" },
        };
        for (task_path, card) in tasks {
            let original = read_settings(&task_path)?;
            let current = config
                .card(card.path, &original)
                .map_err(|_| WriteError::Conflict(task_path.clone()))?;
            if current.id != card.id || current.priority != card.priority {
                return Err(WriteError::Conflict(task_path));
            }
            let mut file =
                TaskFile::parse(&original).map_err(|error| settings_error(&task_path, &error))?;
            file.apply(edit)
                .map_err(|error| settings_error(&task_path, &error))?;
            changes.push((task_path, original, file.to_text()));
        }
    }
    changes.push((path, text, updated));
    write_changes(&changes)
}

fn valid_name(name: &str) -> Result<(), WriteError> {
    if name.is_empty()
        || name.trim() != name
        || name.chars().count() > 60
        || name.chars().any(char::is_control)
    {
        return Err(WriteError::Invalid(
            "priority must be one line of 1 to 60 characters without surrounding spaces".into(),
        ));
    }
    Ok(())
}

fn validate_color(color: Option<&str>) -> Result<(), WriteError> {
    if color.is_some_and(|color| !valid_color(color)) {
        return Err(WriteError::Invalid(
            "color must be a palette name or #rrggbb".into(),
        ));
    }
    Ok(())
}

fn render(config: &Config) -> String {
    if config.priorities.is_empty() {
        return "[]".into();
    }
    if config.priority_colors.is_empty() && config.priority_animations.is_empty() {
        let ids: Vec<_> = config.priorities.iter().map(|id| quote(id)).collect();
        return format!("[{}]", ids.join(", "));
    }
    let mut value = String::new();
    for id in &config.priorities {
        let color = config.priority_colors.get(id);
        let animate = config.priority_animations.get(id);
        if color.is_none() && animate.is_none() {
            value += &format!("\n  - {}", quote(id));
            continue;
        }
        value += &format!("\n  - id: {}", quote(id));
        if let Some(color) = color {
            value += &format!("\n    color: {}", quote(color));
        }
        if let Some(animate) = animate {
            value += &format!("\n    animate: {animate}");
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn first_configured_priority_keeps_existing_unrestricted_values() {
        let root = crate::tempdir::Dir::new();
        let root = &root.0;
        fs::create_dir(root.join(".tasklode")).unwrap();
        fs::create_dir(root.join("tasks")).unwrap();
        let path = root.join(".tasklode/config.yml");
        let before = "statuses: [todo]\nboards: [{id: main, path: tasks}]\n";
        fs::write(&path, before).unwrap();
        let task = "---\ntype: task\nid: TL-1\ntitle: Sample\npriority: old\ntask_status: todo\ncreated: 2026-01-01\n---\n";
        let task_path = root.join("tasks/TL-1.md");
        fs::write(&task_path, task).unwrap();

        Config::add_priority(root, "new", None, None).unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            format!("{before}priorities: [old, new]\n")
        );
        assert_eq!(fs::read_to_string(task_path).unwrap(), task);
    }

    #[test]
    fn priorities_rewrite_only_the_edited_keys_and_roll_back() {
        let root = crate::tempdir::Dir::new();
        let root = &root.0;
        fs::create_dir(root.join(".tasklode")).unwrap();
        fs::create_dir(root.join("tasks")).unwrap();
        let path = root.join(".tasklode/config.yml");
        let before = "# settings\nstatuses: [todo]\npriorities: [high]\nboards: [{id: main, path: tasks}]\nextra: keep\n";
        fs::write(&path, before).unwrap();
        let task = "---\r\ntype: task\r\nid: TL-1\r\ntitle: Sample\r\npriority: high\r\ncustom: [yes, no] # keep\r\ntask_status: todo\r\ncreated: 2026-01-01\r\narchived: true\r\n---\r\nText with trailing spaces  ";
        let task_path = root.join("tasks/TL-1.md");
        fs::write(&task_path, task).unwrap();

        Config::add_priority(root, "low", None, None).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            before.replace("[high]", "[high, low]")
        );
        Config::move_priority(root, "low", Direction::Left).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            before.replace("[high]", "[low, high]")
        );

        let blocker = path.with_extension("tasklode-tmp");
        fs::write(&blocker, "").unwrap();
        assert!(
            Config::rename_priority(
                root,
                "high",
                "urgent",
                Some(Some("#ff0000")),
                Some(Some(false))
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&task_path).unwrap(), task);
        fs::remove_file(blocker).unwrap();

        Config::rename_priority(
            root,
            "high",
            "urgent",
            Some(Some("#ff0000")),
            Some(Some(false)),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            before.replace(
                "priorities: [high]",
                "priorities:\n  - low\n  - id: urgent\n    color: \"#ff0000\"\n    animate: false"
            )
        );
        assert_eq!(
            fs::read_to_string(&task_path).unwrap(),
            task.replace("priority: high", "priority: urgent")
        );
        Config::rename_priority(root, "urgent", "urgent", Some(None), None).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            before.replace(
                "priorities: [high]",
                "priorities:\n  - low\n  - id: urgent\n    animate: false"
            )
        );
        assert_eq!(
            fs::read_to_string(&task_path).unwrap(),
            task.replace("priority: high", "priority: urgent")
        );
        assert!(Config::remove_priority(root, "urgent", false).is_err());
        Config::remove_priority(root, "urgent", true).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            before.replace("[high]", "[low]")
        );
        assert_eq!(
            fs::read_to_string(&task_path).unwrap(),
            task.replace("priority: high\r\n", "")
        );
    }
}

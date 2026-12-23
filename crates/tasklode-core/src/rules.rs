use std::collections::HashMap;
use std::path::Path;

use saphyr::Yaml;

use crate::board::{get, scalar, strings};
use crate::{BoardDef, Config, Status, WriteError, load_users};

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Rules {
    transitions: HashMap<String, Vec<String>>,
    required_sections: HashMap<String, Vec<String>>,
    human_only: Vec<String>,
}

impl Rules {
    pub(crate) fn parse(doc: &Yaml, statuses: &[Status]) -> Result<Self, String> {
        let Some(node) = get(doc, "rules") else {
            return Ok(Self::default());
        };
        let mapping = node.as_mapping().ok_or("`rules` must be a mapping")?;
        for key in mapping.keys() {
            if !matches!(
                key.as_str(),
                Some("transitions" | "required_sections" | "human_only")
            ) {
                return Err(format!(
                    "unknown rules key `{}`",
                    scalar(key).unwrap_or_default()
                ));
            }
        }
        let column = |key: &str, id: &str| {
            if statuses.iter().any(|s| s.id == id) {
                Ok(())
            } else {
                Err(format!("rules.{key}: unknown column `{id}`"))
            }
        };
        let list = |key: &str, value: &Yaml| {
            let items =
                strings(Some(value)).ok_or_else(|| format!("rules.{key} must use lists"))?;
            for item in &items {
                if key != "required_sections" {
                    column(key, item)?;
                } else if item.trim().is_empty() || item.contains(['\n', '\r']) {
                    return Err("rules.required_sections: expected a nonempty heading".to_string());
                }
            }
            Ok(items)
        };
        let by_column = |key: &str| {
            let mut result = HashMap::new();
            if let Some(value) = get(node, key) {
                for (id, items) in value
                    .as_mapping()
                    .ok_or_else(|| format!("rules.{key} must be a mapping"))?
                {
                    let id = scalar(id).ok_or("expected a column ID")?;
                    column(key, &id)?;
                    result.insert(id, list(key, items)?);
                }
            }
            Ok::<_, String>(result)
        };
        Ok(Self {
            transitions: by_column("transitions")?,
            required_sections: by_column("required_sections")?,
            human_only: get(node, "human_only")
                .map(|v| list("human_only", v))
                .transpose()?
                .unwrap_or_default(),
        })
    }

    pub(crate) fn check(
        &self,
        root: &Path,
        actor: Option<&str>,
        from: Option<&str>,
        to: &str,
        body: &str,
    ) -> Result<(), WriteError> {
        if from == Some(to) {
            return Ok(());
        }
        let refused = |key: &str, reason: &str| {
            WriteError::Refused(format!(
                "rule: rules.{key} refused `{}` -> `{to}`: {reason}",
                from.unwrap_or("(new)")
            ))
        };
        if let Some(allowed) = from.and_then(|id| self.transitions.get(id))
            && !allowed.iter().any(|id| id == to)
        {
            return Err(refused("transitions", "destination is not allowed"));
        }
        if self.human_only.iter().any(|id| id == to)
            && !actor.is_some_and(|id| {
                id != "system"
                    && load_users(root)
                        .0
                        .iter()
                        .any(|u| u.id == id && u.kind == "human")
            })
        {
            return Err(refused(
                "human_only",
                "select a registered human member in users.yml",
            ));
        }
        if let Some(required) = self.required_sections.get(to) {
            for name in required {
                if !crate::notes::has_content(body, name) {
                    return Err(refused(
                        "required_sections",
                        &format!("missing or empty section `## {name}`"),
                    ));
                }
            }
        }
        Ok(())
    }
}

impl Config {
    pub(crate) fn check_unlocked(&self, board: &BoardDef) -> Result<(), WriteError> {
        if let Some(board) = self.boards.iter().find(|other| {
            other.resolved_path == board.resolved_path && self.effective(other).locked
        }) {
            return Err(WriteError::Refused(format!(
                "locked: board `{}` is read-only in config.yml",
                board.id
            )));
        }
        Ok(())
    }

    // A task can also belong to a locked board through a folder alias or a symbolic link.
    pub(crate) fn check_task_write(&self, root: &Path, target: &Path) -> Result<(), WriteError> {
        for board in self.boards.iter().filter(|b| self.effective(b).locked) {
            if target.parent() == Some(&board.resolved_path)
                || Self::board_markdown_paths(root, board)
                    .0
                    .iter()
                    .any(|p| p.canonicalize().as_deref().ok() == Some(target))
            {
                self.check_unlocked(board)?;
            }
        }
        Ok(())
    }
}

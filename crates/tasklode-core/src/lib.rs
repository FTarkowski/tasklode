//! Task files: Markdown with a YAML frontmatter block.

use std::fmt;

mod adopt;
mod auto_archive;
mod board;
mod board_settings;
mod edit;
mod fingerprint;
mod import;
mod init;
mod links;
mod notes;
mod preferences;
mod priorities;
mod renumber;
pub mod repositories;
mod rules;
mod schedule;
pub use schedule::ScheduledMove;
mod settings;
mod setup;
mod tasks;
mod users;

pub use adopt::{AdoptReport, Adoption};
pub use auto_archive::AutoArchived;
pub use board::{
    AgentQueue, Board, BoardDef, BoardOptions, COLORS, Card, Config, FieldMapping, Invalid,
    PriorityAppearance, Status, User, load_users, validate_actor,
};
pub use board_settings::{BoardChange, BoardSettings, portable_path};
pub use edit::{Edit, EditError};
pub use fingerprint::board_fingerprint;
pub use import::{ImportFormat, ImportReport};
pub use links::{LinkChange, LinkKind, LinkProblem, LinkTask};
pub use preferences::Preferences;
pub use renumber::Renumbered;
pub use settings::{Direction, NewStatus, StatusPatch, WriteError};
pub use setup::{Setup, SetupSource};
pub use tasks::{
    CardPosition, Created, NewNote, NewTask, TaskDetails, TaskFields, TaskPatch, tag_changes,
};
pub use users::{
    EMAIL_PRIVACY, NewUser, UserImportCandidate, UserImportSelection, UserKind, UserPatch,
    UserUsage, add_user, import_users, list_users, plan_user_import, update_user,
};

/// A task file split into parts that are written back exactly as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskFile {
    /// Optional BOM and the opening `---` line, including its line ending.
    head: String,
    /// Raw YAML between the delimiter lines.
    frontmatter: String,
    /// The closing `---` line, including its line ending (if any).
    close: String,
    /// Everything after the closing line.
    body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// The file does not start with a `---` line.
    MissingFrontmatter,
    /// The opening `---` has no matching closing line.
    UnclosedFrontmatter,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingFrontmatter => "file does not start with a '---' frontmatter line",
            Self::UnclosedFrontmatter => "frontmatter has no closing '---' line",
        })
    }
}

impl std::error::Error for ParseError {}

impl TaskFile {
    pub fn parse(src: &str) -> Result<Self, ParseError> {
        let mut lines = src.split_inclusive('\n');
        let first = lines.next().ok_or(ParseError::MissingFrontmatter)?;
        if !is_delimiter(first.strip_prefix('\u{feff}').unwrap_or(first)) {
            return Err(ParseError::MissingFrontmatter);
        }
        let mut pos = first.len();
        for line in lines {
            if is_delimiter(line) {
                return Ok(Self {
                    head: first.to_owned(),
                    frontmatter: src[first.len()..pos].to_owned(),
                    close: line.to_owned(),
                    body: src[pos + line.len()..].to_owned(),
                });
            }
            pos += line.len();
        }
        Err(ParseError::UnclosedFrontmatter)
    }

    pub fn frontmatter(&self) -> &str {
        &self.frontmatter
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    fn eol(&self) -> &'static str {
        if self.head.ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        }
    }

    /// Replace the Markdown body, using the file's line endings.
    pub fn set_body(&mut self, body: &str) {
        if !body.is_empty() && !self.close.ends_with('\n') {
            self.close.push_str(self.eol());
        }
        self.body = body.replace("\r\n", "\n").replace('\n', self.eol());
    }

    /// Change one top-level frontmatter key; on error the file is unchanged.
    pub fn apply(&mut self, edit: Edit<'_>) -> Result<(), EditError> {
        self.frontmatter = edit::apply(&self.frontmatter, edit, self.eol())?;
        Ok(())
    }

    /// The file contents to write to disk.
    pub fn to_text(&self) -> String {
        [&*self.head, &self.frontmatter, &self.close, &self.body].concat()
    }
}

fn is_delimiter(line: &str) -> bool {
    line.trim_end_matches(['\n', '\r']) == "---"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_frontmatter_and_body() {
        let f = TaskFile::parse("---\nid: TL-1\n---\n# Hi\n---\n").unwrap();
        assert_eq!(f.frontmatter(), "id: TL-1\n");
        assert_eq!(f.body(), "# Hi\n---\n");
    }

    #[test]
    fn handles_crlf_bom_and_no_trailing_newline() {
        let src = "\u{feff}---\r\nid: TL-1\r\n---";
        let f = TaskFile::parse(src).unwrap();
        assert_eq!(f.frontmatter(), "id: TL-1\r\n");
        assert_eq!(f.body(), "");
        assert_eq!(f.to_text(), src);
    }

    #[test]
    fn empty_frontmatter() {
        assert_eq!(TaskFile::parse("---\n---\n").unwrap().frontmatter(), "");
    }

    #[test]
    fn rejects_files_without_frontmatter() {
        assert_eq!(TaskFile::parse(""), Err(ParseError::MissingFrontmatter));
        assert_eq!(
            TaskFile::parse("# Title\n"),
            Err(ParseError::MissingFrontmatter)
        );
        assert_eq!(
            TaskFile::parse(" ---\n---\n"),
            Err(ParseError::MissingFrontmatter)
        );
        assert_eq!(
            TaskFile::parse("---\nid: 1\n"),
            Err(ParseError::UnclosedFrontmatter)
        );
    }
}

#[cfg(test)]
/// Minimal temporary directory removed on drop (no extra dependency).
mod tempdir {
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("tasklode-test-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

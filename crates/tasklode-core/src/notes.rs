use serde::Serialize;

use crate::{TaskFile, WriteError};

struct Section {
    start: usize,
    content_start: usize,
    end: usize,
    append_at: usize,
}

/// Offsets in UTF-16 code units for slicing the Markdown body in the browser.
#[derive(Debug, Serialize)]
pub(crate) struct NotesRange {
    start: usize,
    content_start: usize,
    end: usize,
}

pub(crate) fn notes_range(body: &str) -> Option<NotesRange> {
    let (section, _) = find_section(body, "Notes");
    section.map(|section| {
        let offset = |end| body[..end].encode_utf16().count();
        NotesRange {
            start: offset(section.start),
            content_start: offset(section.content_start),
            end: offset(section.end),
        }
    })
}

pub(crate) fn has_handoff(body: &str) -> bool {
    body.contains("Handoff") && find_section(body, "Handoff").0.is_some()
}

impl TaskFile {
    pub(crate) fn replace_handoff(&mut self, entries: &[(&str, &str)]) -> Result<(), WriteError> {
        let eol = self.eol();
        let (section, unclosed_block) = find_section(&self.body, "Handoff");
        if unclosed_block {
            return Err(WriteError::Invalid(
                "close the code fence or HTML comment before adding a handoff".into(),
            ));
        }
        let mut block = format!("## Handoff{eol}");
        if !entries.is_empty() {
            block.push_str(eol);
        }
        for (label, text) in entries {
            if text.trim().is_empty() || text.chars().any(char::is_control) {
                return Err(WriteError::Invalid(format!(
                    "{label} must be a non-empty single line"
                )));
            }
            block += &format!("- {label}: {text}{eol}");
        }
        if !self.close.ends_with('\n') {
            self.close.push_str(eol);
        }
        if let Some(section) = section {
            self.body
                .replace_range(section.start..section.append_at, &block);
        } else {
            if !self.body.is_empty() {
                if !self.body.ends_with('\n') {
                    self.body.push_str(eol);
                }
                self.body.push_str(eol);
            }
            self.body.push_str(&block);
        }
        Ok(())
    }

    pub(crate) fn append_note(&mut self, line: &str) -> Result<(), WriteError> {
        let eol = self.eol();
        let (section, unclosed_block) = find_section(&self.body, "Notes");
        if unclosed_block {
            return Err(WriteError::Invalid(
                "close the code fence or HTML comment before adding a note".into(),
            ));
        }
        if !self.close.ends_with('\n') {
            self.close.push_str(eol);
        }
        if let Some(section) = section {
            let before = &self.body[..section.append_at];
            let newline = if before.ends_with('\n') { "" } else { eol };
            let blank = if section.append_at == section.content_start {
                eol
            } else {
                ""
            };
            self.body
                .insert_str(section.append_at, &format!("{newline}{blank}{line}{eol}"));
        } else {
            if !self.body.is_empty() && !self.body.ends_with('\n') {
                self.body.push_str(eol);
            }
            self.body
                .push_str(&format!("{eol}## Notes{eol}{eol}{line}{eol}"));
        }
        Ok(())
    }
}

pub(crate) fn has_content(body: &str, heading: &str) -> bool {
    find_section(body, heading).0.is_some_and(|section| {
        let mut text = body[section.content_start..section.end].trim_start();
        while let Some(comment) = text.strip_prefix("<!--") {
            let Some((_, rest)) = comment.split_once("-->") else {
                return false;
            };
            text = rest.trim_start();
        }
        !text.is_empty()
    })
}

// shortcut: recognise top-level ATX headings, fences and comments; use a Markdown parser if other section styles are adopted.
fn find_section(body: &str, heading: &str) -> (Option<Section>, bool) {
    let mut section: Option<Section> = None;
    let mut fence = None;
    let mut comment = false;
    let mut pos = 0;
    for raw in body.split_inclusive('\n') {
        let start = pos;
        pos += raw.len();
        let line = raw.trim_end_matches(['\r', '\n']);
        let marker = line.trim_start_matches(' ');
        if comment {
            comment = !line.contains("-->");
        } else if line.len() - marker.len() <= 3 {
            match fence {
                Some((ch, size)) => {
                    if marker.len() >= size && marker.trim_end().bytes().all(|b| b == ch) {
                        fence = None;
                    }
                }
                None => {
                    if let Some(text) = marker.strip_prefix("<!--") {
                        comment = !text.contains("-->");
                    }
                    if let Some(&ch @ (b'`' | b'~')) = marker.as_bytes().first() {
                        let size = marker.bytes().take_while(|&b| b == ch).count();
                        if size >= 3 && (ch == b'~' || !marker[size..].contains('`')) {
                            fence = Some((ch, size));
                        }
                    }
                    let level = marker.bytes().take_while(|&b| b == b'#').count();
                    if matches!(level, 1 | 2)
                        && (marker.len() == level || marker[level..].starts_with([' ', '\t']))
                    {
                        if let Some(mut found) = section {
                            found.end = start;
                            return (Some(found), false);
                        }
                        if level == 2 && marker[level..].trim() == heading {
                            section = Some(Section {
                                start,
                                content_start: pos,
                                end: body.len(),
                                append_at: pos,
                            });
                            continue;
                        }
                    }
                }
            }
        }
        if let Some(found) = &mut section
            && !line.trim().is_empty()
        {
            found.append_at = pos;
        }
    }
    (section, fence.is_some() || comment)
}

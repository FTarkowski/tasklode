//! Edits to top-level frontmatter keys that keep every other byte.
//!
//! Only the text span of the edited key is replaced. saphyr checks the result:
//! it must parse, hold the requested value and leave every other key unchanged.
//! Input the editor cannot handle safely is refused, never rewritten.

use std::fmt;
use std::ops::Range;

use saphyr::{LoadableYamlNode, Mapping, Scalar, Yaml};

/// A change to one top-level key.
///
/// `value` is YAML text in the style to write, with `\n` line breaks; a value
/// starting with `\n` goes below the key (block list or mapping).
// shortcut: callers render YAML and choose list style; detect scalar quote style if preserving it becomes necessary.
#[derive(Clone, Copy, Debug)]
pub enum Edit<'a> {
    Set { key: &'a str, value: &'a str },
    Remove { key: &'a str },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditError(String);

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EditError {}

fn err<T>(message: impl Into<String>) -> Result<T, EditError> {
    Err(EditError(message.into()))
}

/// Apply `edit` to frontmatter text; `eol` is the line ending for appended keys.
pub(crate) fn apply(yaml: &str, edit: Edit<'_>, eol: &str) -> Result<String, EditError> {
    let (key, value) = match edit {
        Edit::Set { key, value } => (key, Some(value)),
        Edit::Remove { key } => (key, None),
    };
    if key.is_empty()
        || !key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return err("expected a simple task key");
    }

    let original = read_mapping(yaml)?;
    let snippet = value.map(|value| entry(key, value));
    let replacement = snippet.as_deref().map(read_mapping).transpose()?;
    let key_node = yaml_key(key);
    let wanted = match &replacement {
        Some(mapping) if mapping.len() == 1 && mapping.contains_key(&key_node) => {
            mapping.get(&key_node)
        }
        Some(_) => return err("expected exactly one replacement value"),
        None => None,
    };
    let existing = original.get(&key_node);
    if existing == wanted {
        return Ok(yaml.to_owned());
    }

    let output = splice(yaml, key, value, existing.is_some(), eol)?;

    let expected_len =
        original.len() - usize::from(existing.is_some()) + usize::from(wanted.is_some());
    let edited = read_mapping(&output)?;
    let same_meaning = edited.len() == expected_len
        && edited.get(&key_node) == wanted
        && original
            .iter()
            .all(|(key, value)| key == &key_node || edited.get(key) == Some(value));
    drop(edited);
    if !same_meaning {
        return err("edit changed the meaning of the mapping unexpectedly");
    }
    Ok(output)
}

pub(crate) fn yaml_key(key: &str) -> Yaml<'_> {
    Yaml::Value(Scalar::String(key.into()))
}

pub(crate) fn read_mapping(yaml: &str) -> Result<Mapping<'_>, EditError> {
    if only_trivia(yaml) {
        return Ok(Mapping::default());
    }
    match Yaml::load_from_str(yaml)
        .map_err(|error| EditError(error.to_string()))?
        .as_mut_slice()
    {
        [Yaml::Mapping(mapping)] => Ok(std::mem::take(mapping)),
        _ => err("expected a single YAML mapping"),
    }
}

/// Insert missing fields while retaining every byte of the original mapping.
pub(crate) fn insert_fields(
    yaml: &str,
    fields: &[(String, String)],
    eol: &str,
) -> Result<String, EditError> {
    let original = read_mapping(yaml)?;
    let mut offset = 0;
    for line in yaml.split_inclusive('\n') {
        if !is_trivia(line.trim()) {
            break;
        }
        offset += line.len();
    }

    let indent = indentation(&yaml[offset..]);
    let mut output = yaml.to_owned();
    if yaml[offset + indent..].starts_with('{') {
        let pairs = fields
            .iter()
            .map(|(key, value)| format!("{key}: {value}"))
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if original.is_empty() { "" } else { ", " };
        output.insert_str(offset + indent + 1, &format!("{pairs}{suffix}"));
    } else {
        let indent = " ".repeat(indent);
        let lines: String = fields
            .iter()
            .map(|(key, value)| format!("{indent}{key}: {value}{eol}"))
            .collect();
        output.insert_str(offset, &lines);
    }

    let edited = read_mapping(&output)?;
    if edited.len() != original.len() + fields.len()
        || original
            .iter()
            .any(|(key, value)| edited.get(key) != Some(value))
    {
        return err("insertion would change existing frontmatter");
    }
    drop(edited);
    Ok(output)
}

fn only_trivia(yaml: &str) -> bool {
    yaml.lines().all(|line| {
        let text = line.trim_matches([' ', '\t']);
        text.is_empty() || text.starts_with('#')
    })
}

fn entry(key: &str, value: &str) -> String {
    let separator = if value.starts_with('\n') { "" } else { " " };
    format!("{key}:{separator}{value}\n")
}

fn splice(
    yaml: &str,
    key: &str,
    value: Option<&str>,
    exists: bool,
    eol: &str,
) -> Result<String, EditError> {
    let mut offset = 0;
    let mut found = None;
    for line in yaml.split_inclusive('\n') {
        if let Some(colon) = key_colon(line, key)
            && found.replace((offset, colon, line)).is_some()
        {
            return err("ambiguous key span");
        }
        offset += line.len();
    }

    match (found, exists, value) {
        (None, false, Some(value)) => Ok([yaml, &entry(key, value).replace('\n', eol)].concat()),
        (Some((start, colon, header)), true, value) => {
            let tail_start = start + header.len();
            let old_tail = &yaml[tail_start..];
            let first_value = header[colon + 1..].trim_start();
            if first_value.starts_with(['!', '&', '*']) {
                return err("edited value has a tag, anchor or alias");
            }
            let block_indent = block_scalar_indent(first_value, old_tail);
            let tail = continuation(old_tail, block_indent);
            let old_trivia = protected_trivia(&old_tail[..tail], block_indent.is_some());
            let replacement = match value {
                Some(value) => replace_value(header, colon, value),
                None => {
                    let value = &header[colon + 1..];
                    comment_start(value).map_or_else(String::new, |comment| {
                        let before = value[..comment].trim_end_matches([' ', '\t']).len();
                        value[before..].to_owned()
                    })
                }
            };
            let new_tail = replacement.split_once('\n').map_or("", |(_, tail)| tail);
            let is_new_block_scalar = value.is_some_and(|value| value.starts_with(['|', '>']));
            if !old_trivia.eq(protected_trivia(new_tail, is_new_block_scalar)) {
                return err("edit would change a continuation comment or blank line");
            }
            let mut output = yaml.to_owned();
            output.replace_range(start..tail_start + tail, &replacement);
            Ok(output)
        }
        _ => err("expected an unambiguous column-zero task key"),
    }
}

pub(crate) fn key_colon(line: &str, key: &str) -> Option<usize> {
    let (spelling, rest) = line.split_once(':')?;
    let name = spelling.trim_end_matches([' ', '\t']);
    let name = name
        .strip_prefix('"')
        .and_then(|name| name.strip_suffix('"'))
        .or_else(|| {
            name.strip_prefix('\'')
                .and_then(|name| name.strip_suffix('\''))
        })
        .unwrap_or(name);
    if name == key && (rest.is_empty() || rest.starts_with([' ', '\t', '\r', '\n'])) {
        Some(spelling.len())
    } else {
        None
    }
}

/// Indent of the first item of a block list, including indentless lists.
pub(crate) fn block_list_indent(yaml: &str, key: &str) -> Option<usize> {
    let mut lines = yaml.lines();
    let (line, colon) = lines.find_map(|line| key_colon(line, key).map(|colon| (line, colon)))?;
    let value = &line[colon + 1..];
    if !inline_value(value).is_empty() {
        return None;
    }
    let item = lines.find(|line| !is_trivia(line.trim()))?;
    sequence_item(item.trim_start()).map(|_| indentation(item))
}

/// Byte spans of the entries in a simple block list. Keep trailing comments
/// and whitespace outside each span so a caller can leave them in place.
pub(crate) fn block_list_entries(
    yaml: &str,
    key: &str,
) -> Option<(usize, Range<usize>, Vec<Range<usize>>)> {
    let indent = block_list_indent(yaml, key)?;
    let mut offset = 0;
    for line in yaml.split_inclusive('\n') {
        offset += line.len();
        if key_colon(line, key).is_some() {
            break;
        }
    }
    let body = offset..offset + continuation(&yaml[offset..], None);
    let mut spans: Vec<Range<usize>> = Vec::new();
    for line in yaml[body.clone()].split_inclusive('\n') {
        let end = offset + line.len();
        let text = line.trim();
        if !is_trivia(text) {
            if indentation(line) == indent && sequence_item(text).is_some() {
                spans.push(offset..end);
            } else {
                spans.last_mut()?.end = end;
            }
        }
        offset = end;
    }
    Some((indent, body, spans))
}

pub(crate) fn has_protected_trivia(text: &str) -> bool {
    protected_trivia(text, false).next().is_some()
}

fn block_scalar_indent(header_value: &str, tail: &str) -> Option<usize> {
    let indicator = header_value.strip_prefix(['|', '>'])?;
    let explicit = indicator
        .trim_start_matches(['+', '-'])
        .chars()
        .next()
        .and_then(|character| character.to_digit(10));
    Some(explicit.map_or_else(
        || {
            tail.lines()
                .find(|line| !line.trim().is_empty())
                .map_or(1, |line| indentation(line).max(1))
        },
        |indent| indent as usize,
    ))
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn continuation(tail: &str, block_indent: Option<usize>) -> usize {
    let mut offset = 0;
    let mut end = 0;
    for line in tail.split_inclusive('\n') {
        let text = line.trim();
        offset += line.len();
        if let Some(indent) = block_indent {
            if text.is_empty() {
                continue;
            }
            if indentation(line) < indent {
                break;
            }
        } else if is_trivia(text) {
            continue;
        } else if !(line.starts_with([' ', ']', '}']) || sequence_item(text).is_some()) {
            break;
        }
        end = offset;
    }
    end
}

fn protected_trivia(tail: &str, block_scalar: bool) -> impl Iterator<Item = &str> {
    tail.split_inclusive('\n').filter_map(move |line| {
        if block_scalar {
            return None;
        }
        let text = line.trim();
        if is_trivia(text) {
            return Some(line);
        }
        let value = sequence_item(line.trim_start()).unwrap_or(line);
        let comment = comment_start(value)?;
        let leading = value[..comment].trim_end_matches([' ', '\t']).len();
        Some(&value[leading..])
    })
}

fn is_trivia(text: &str) -> bool {
    text.is_empty() || text.starts_with('#')
}

fn sequence_item(text: &str) -> Option<&str> {
    text.strip_prefix('-')
        .filter(|item| item.is_empty() || item.starts_with([' ', '\t', '\r', '\n']))
}

fn replace_value(header: &str, colon: usize, value: &str) -> String {
    let (header, eol) = match header.strip_suffix("\r\n") {
        Some(header) => (header, "\r\n"),
        None => (header.trim_end_matches('\n'), "\n"),
    };
    let (prefix, rest) = header.split_at(colon + 1);
    let span = inline_value(rest);
    let (first, continuation) = value.split_once('\n').unwrap_or((value, ""));
    // Value moves below the key and no comment follows: leave no trailing spaces.
    let bare = first.is_empty() && rest[span.end..].trim().is_empty();
    let after = if bare { "" } else { &rest[span.end..] };
    let leading = match &rest[..span.start] {
        _ if bare => "",
        "" if !first.is_empty() => " ",
        leading => leading,
    };
    let mut output = [prefix, leading, first, after, eol].concat();
    if !continuation.is_empty() {
        output.push_str(&continuation.replace('\n', eol));
        output.push_str(eol);
    }
    output
}

fn inline_value(text: &str) -> Range<usize> {
    let comment = comment_start(text);
    let before_comment = &text[..comment.unwrap_or(text.len())];
    let value = before_comment.trim_matches([' ', '\t']);
    if value.is_empty() {
        let insertion = if comment.is_some() { 0 } else { text.len() };
        return insertion..insertion;
    }
    let start = before_comment.len() - before_comment.trim_start_matches([' ', '\t']).len();
    start..start + value.len()
}

/// Find an inline comment outside quoted tokens on one physical line.
fn comment_start(text: &str) -> Option<usize> {
    let mut bytes = text.bytes().enumerate().peekable();
    let mut quote = None;
    let mut flow_depth = 0usize;
    let mut token_start = true;
    let mut separated = true;
    while let Some((index, byte)) = bytes.next() {
        match (quote, byte) {
            (Some(b'"'), b'\\') => {
                bytes.next();
            }
            (Some(b'\''), b'\'') if bytes.next_if(|&(_, next)| next == b'\'').is_some() => {}
            (Some(open), close) if open == close => quote = None,
            (Some(_), _) => {}
            (None, b'#') if separated => return Some(index),
            (None, b'"' | b'\'') if token_start => {
                quote = Some(byte);
                token_start = false;
            }
            (None, b' ' | b'\t') => {}
            (None, b'[' | b'{') if token_start => {
                flow_depth += 1;
            }
            (None, b']' | b'}') if flow_depth > 0 => {
                flow_depth -= 1;
                token_start = false;
            }
            (None, b',') if flow_depth > 0 => token_start = true,
            (None, b':')
                if flow_depth > 0
                    && bytes
                        .peek()
                        .is_some_and(|(_, next)| next.is_ascii_whitespace()) =>
            {
                token_start = true;
            }
            (None, _) => token_start = false,
        }
        separated = matches!(byte, b' ' | b'\t');
    }
    None
}

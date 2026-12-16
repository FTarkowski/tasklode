//! Repository-local .gitignore rules used during setup discovery.

use std::fs;
use std::path::{Path, PathBuf};

struct Rule {
    base: PathBuf,
    pattern: Vec<Token>,
    path: bool,
    directory: bool,
    negated: bool,
}

enum Token {
    Byte(u8),
    One,
    Star {
        cross_slash: bool,
    },
    Directories,
    Class {
        ranges: Vec<(u8, u8)>,
        negated: bool,
    },
}

pub fn files(root: &Path, find_existing: bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    walk(
        root,
        Path::new(""),
        &mut Vec::new(),
        &mut files,
        find_existing,
        false,
    );
    files
}

fn walk(
    root: &Path,
    dir: &Path,
    rules: &mut Vec<Rule>,
    files: &mut Vec<PathBuf>,
    find_existing: bool,
    ignored: bool,
) {
    let count = rules.len();
    let ignore = root.join(dir).join(".gitignore");
    if !ignored
        && fs::symlink_metadata(&ignore).is_ok_and(|meta| meta.is_file())
        && let Ok(text) = fs::read(ignore)
    {
        rules.extend(
            String::from_utf8_lossy(&text)
                .trim_start_matches('\u{feff}')
                .lines()
                .filter_map(|line| Rule::parse(dir, line)),
        );
    }
    for entry in fs::read_dir(root.join(dir)).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = dir.join(name);
        if kind.is_symlink()
            || name == ".git"
            || (name == ".tasklode"
                && kind.is_dir()
                && !(find_existing && path == Path::new(".tasklode")))
            || (dir == Path::new(".tasklode") && (name != "boards" || !kind.is_dir()))
            || (kind.is_dir() && matches!(name, "node_modules" | "target" | "dist" | "vendor"))
        {
            continue;
        }
        if kind.is_dir()
            && fs::symlink_metadata(entry.path().join(".git"))
                .is_ok_and(|meta| meta.is_dir() || meta.is_file())
        {
            walk(root, &path, &mut Vec::new(), files, find_existing, false);
            continue;
        }
        // Search ignored directories for repository boundaries without collecting their files.
        let ignored = ignored
            || rules
                .iter()
                .rev()
                .find(|rule| rule.matches(&path, name, kind.is_dir()))
                .is_some_and(|rule| !rule.negated);
        if kind.is_dir() {
            walk(root, &path, rules, files, find_existing, ignored);
        } else if kind.is_file() && !ignored {
            files.push(path);
        }
    }
    rules.truncate(count);
}

impl Rule {
    fn parse(base: &Path, mut line: &str) -> Option<Self> {
        while let Some(trimmed) = line.strip_suffix(' ') {
            if trimmed
                .bytes()
                .rev()
                .take_while(|byte| *byte == b'\\')
                .count()
                % 2
                == 1
            {
                break;
            }
            line = trimmed;
        }
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let negated = line.starts_with('!');
        let line = line.strip_prefix('!').unwrap_or(line);
        let directory = line.ends_with('/');
        let line = line.strip_suffix('/').unwrap_or(line);
        let path = line.starts_with('/') || line.contains('/');
        let line = line.strip_prefix('/').unwrap_or(line);
        if line.is_empty() {
            return None;
        }
        Some(Self {
            base: base.into(),
            pattern: tokens(line.as_bytes())?,
            path,
            directory,
            negated,
        })
    }

    fn matches(&self, path: &Path, name: &str, directory: bool) -> bool {
        if self.directory && !directory {
            return false;
        }
        if self.path {
            let Ok(path) = path.strip_prefix(&self.base) else {
                return false;
            };
            #[cfg(windows)]
            let path = path.to_string_lossy().replace('\\', "/");
            #[cfg(not(windows))]
            let path = path.to_string_lossy();
            matches(&self.pattern, path.as_bytes())
        } else {
            matches(&self.pattern, name.as_bytes())
        }
    }
}

fn tokens(pattern: &[u8]) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < pattern.len() {
        let byte = pattern[i];
        i += 1;
        tokens.push(match byte {
            b'\\' => {
                let literal = *pattern.get(i)?;
                i += 1;
                Token::Byte(literal)
            }
            b'?' => Token::One,
            b'*' => {
                let start = i - 1;
                while pattern.get(i) == Some(&b'*') {
                    i += 1;
                }
                let globstar = i - start >= 2 && (start == 0 || pattern[start - 1] == b'/');
                if globstar && pattern.get(i) == Some(&b'/') {
                    i += 1;
                    Token::Directories
                } else {
                    Token::Star {
                        cross_slash: globstar && i == pattern.len(),
                    }
                }
            }
            b'[' => {
                let negated = matches!(pattern.get(i), Some(b'!' | b'^'));
                i += usize::from(negated);
                let mut ranges = Vec::new();
                loop {
                    if let Some(class) = pattern[i..].strip_prefix(b"[:") {
                        let end = class.windows(2).position(|pair| pair == b":]")?;
                        ranges.extend_from_slice(class_ranges(&class[..end])?);
                        i += end + 4;
                        continue;
                    }
                    let mut first = *pattern.get(i)?;
                    i += 1;
                    if first == b']' && !ranges.is_empty() {
                        break;
                    }
                    if first == b'\\' {
                        first = *pattern.get(i)?;
                        i += 1;
                    }
                    let mut last = first;
                    if pattern.get(i) == Some(&b'-')
                        && pattern.get(i + 1).is_some_and(|byte| *byte != b']')
                    {
                        i += 1;
                        if pattern[i] == b'\\' {
                            i += 1;
                        }
                        last = *pattern.get(i)?;
                        i += 1;
                    }
                    ranges.push((first, last));
                }
                Token::Class { ranges, negated }
            }
            _ => Token::Byte(byte),
        });
    }
    Some(tokens)
}

fn class_ranges(name: &[u8]) -> Option<&'static [(u8, u8)]> {
    Some(match name {
        b"alnum" => &[(b'0', b'9'), (b'A', b'Z'), (b'a', b'z')],
        b"alpha" => &[(b'A', b'Z'), (b'a', b'z')],
        b"blank" => &[(b'\t', b'\t'), (b' ', b' ')],
        b"cntrl" => &[(0, 31), (127, 127)],
        b"digit" => &[(b'0', b'9')],
        b"graph" => &[(b'!', b'~')],
        b"lower" => &[(b'a', b'z')],
        b"print" => &[(b' ', b'~')],
        b"punct" => &[(b'!', b'/'), (b':', b'@'), (b'[', b'`'), (b'{', b'~')],
        b"space" => &[(b'\t', b'\r'), (b' ', b' ')],
        b"upper" => &[(b'A', b'Z')],
        b"xdigit" => &[(b'0', b'9'), (b'A', b'F'), (b'a', b'f')],
        _ => return None,
    })
}

fn matches(pattern: &[Token], path: &[u8]) -> bool {
    let mut next = vec![false; path.len() + 1];
    let mut here = next.clone();
    next[path.len()] = true;
    for token in pattern.iter().rev() {
        here[path.len()] =
            matches!(token, Token::Star { .. } | Token::Directories) && next[path.len()];
        let mut through_directory = false;
        for (i, &byte) in path.iter().enumerate().rev() {
            here[i] = match token {
                Token::Byte(expected) => byte == *expected && next[i + 1],
                Token::One => byte != b'/' && next[i + 1],
                Token::Star { cross_slash } => {
                    next[i] || (byte != b'/' || *cross_slash) && here[i + 1]
                }
                Token::Directories => {
                    through_directory |= byte == b'/' && next[i + 1];
                    next[i] || through_directory
                }
                Token::Class { ranges, negated } => {
                    byte != b'/'
                        && next[i + 1]
                        && (ranges
                            .iter()
                            .any(|(start, end)| (*start..=*end).contains(&byte))
                            != *negated)
                }
            };
        }
        std::mem::swap(&mut here, &mut next);
    }
    next[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_rooted_nested_and_escaped_patterns() {
        let rule = |pattern| Rule::parse(Path::new("docs"), pattern).unwrap();
        let check = |rule: Rule, path: &str, dir| {
            let path = Path::new(path);
            rule.matches(path, path.file_name().unwrap().to_str().unwrap(), dir)
        };
        assert!(!check(rule("/TODO.md"), "docs/sub/TODO.md", false));
        assert!(check(rule("TODO.md"), "docs/sub/TODO.md", false));
        assert!(check(
            rule("draft/**/task[1-3]?.yml"),
            "docs/draft/task2x.yml",
            false
        ));
        assert!(check(
            rule("draft/**/task[1-3]?.yml"),
            "docs/draft/a/b/task2x.yml",
            false
        ));
        assert!(!check(
            rule("draft/*/task?.yml"),
            "docs/draft/a/b/task2.yml",
            false
        ));
        assert!(check(rule(r"\!task\ "), "docs/!task ", false));
        assert!(!check(rule("draft/"), "docs/draft", false));
        assert!(rule("!TODO.md").negated);
        assert!(check(rule("task[[:digit:]].md"), "docs/task4.md", false));
        assert!(!check(rule("task[[:digit:]].md"), "docs/taska.md", false));
    }
}

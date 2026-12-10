//! Exit criterion of Milestone 0: every corpus file is written back byte-for-byte.

use std::fs;
use tasklode_core::TaskFile;

#[test]
fn corpus_round_trips_byte_for_byte() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
    let mut count = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let src = fs::read_to_string(&path).unwrap();
        let file = TaskFile::parse(&src).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            file.to_text(),
            src,
            "{} changed on round trip",
            path.display()
        );
        count += 1;
    }
    assert!(count >= 8, "corpus has only {count} files");
}

#[test]
fn status_change_touches_only_the_status_line() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let src = fs::read_to_string(&path).unwrap();
        let mut file = TaskFile::parse(&src).unwrap();
        let set = tasklode_core::Edit::Set {
            key: "task_status",
            value: "blocked",
        };
        file.apply(set)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let out = file.to_text();
        let changed: Vec<_> = src
            .split_inclusive('\n')
            .zip(out.split_inclusive('\n'))
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(changed.len(), 1, "{}: {changed:?}", path.display());
        let (before, after) = changed[0];
        let old = before["task_status:".len()..]
            .split_whitespace()
            .next()
            .unwrap();
        assert_eq!(
            after,
            before.replacen(old, "blocked", 1),
            "{}",
            path.display()
        );
    }
}

#[test]
fn set_body_does_not_change_frontmatter() {
    let prefix = "\u{feff}---\r\n# Keep me\r\nmeta: {x: 'one'}\r\n---";
    let mut file = TaskFile::parse(&format!("{prefix}\r\nOld body\r\n")).unwrap();
    file.set_body("First line\nSecond line");
    assert_eq!(
        file.to_text(),
        format!("{prefix}\r\nFirst line\r\nSecond line")
    );
    file.set_body("");
    assert_eq!(file.to_text(), format!("{prefix}\r\n"));

    let mut file = TaskFile::parse(prefix).unwrap();
    file.set_body("New body");
    assert_eq!(file.to_text(), format!("{prefix}\r\nNew body"));
}

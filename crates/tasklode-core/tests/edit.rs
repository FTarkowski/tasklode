//! Edits change only the edited key; every other byte of the file stays.
//! Expected outputs are written by hand.

use tasklode_core::{Edit, TaskFile};

fn edit(markdown: &str, edit: Edit<'_>) -> Result<String, String> {
    let mut file = TaskFile::parse(markdown).map_err(|e| e.to_string())?;
    file.apply(edit).map_err(|e| e.to_string())?;
    Ok(file.to_text())
}

#[test]
fn supported_cases_match_byte_for_byte() {
    let failures = CASES
        .iter()
        .filter(|case| !case.exploratory)
        .filter_map(|case| match edit(case.before, case.edit) {
            Ok(actual) if actual == case.after => None,
            Ok(actual) => Some(format!(
                "{}\n  expected {:?}\n  actual   {actual:?}",
                case.name, case.after
            )),
            Err(error) => Some(format!("{}\n  {error}", case.name)),
        })
        .collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn unsupported_layouts_are_refused() {
    for case in CASES.iter().filter(|case| case.exploratory) {
        assert!(edit(case.before, case.edit).is_err(), "{}", case.name);
    }
}

#[test]
fn refuses_to_drop_a_comment_inside_the_replaced_value() {
    let original = "---\ntags:\n  - red # keep this\n  - blue\n---\n";
    let set = Edit::Set {
        key: "tags",
        value: "\n  - green\n  - blue",
    };
    assert!(edit(original, set).is_err());
}

#[test]
fn refuses_invalid_input_and_injected_keys() {
    let set = Edit::Set {
        key: "task_status",
        value: "done",
    };
    for markdown in [
        "---\ntask_status: [broken\n---\n",
        "---\ntask_status: a\n\"task_status\": b\n---\n",
        "---\n- todo\n---\n",
    ] {
        assert!(edit(markdown, set).is_err(), "{markdown:?}");
    }
    let injected = Edit::Set {
        key: "task_status",
        value: "done\nother: false",
    };
    assert!(edit("---\ntask_status: todo\n---\n", injected).is_err());
}

#[test]
fn failed_edit_leaves_the_file_unchanged() {
    let src = "---\ntask_status: todo\n---\nBody\n";
    let mut file = TaskFile::parse(src).unwrap();
    let injected = Edit::Set {
        key: "task_status",
        value: "done\nother: false",
    };
    assert!(file.apply(injected).is_err());
    assert_eq!(file.to_text(), src);
}

struct Case {
    name: &'static str,
    before: &'static str,
    edit: Edit<'static>,
    after: &'static str,
    exploratory: bool,
}

const fn set(key: &'static str, value: &'static str) -> Edit<'static> {
    Edit::Set { key, value }
}

const fn remove(key: &'static str) -> Edit<'static> {
    Edit::Remove { key }
}

macro_rules! case {
    ($name:literal, $edit:expr, $before:expr, $after:expr $(, $exploratory:expr)?) => {
        Case {
            name: $name,
            edit: $edit,
            before: $before,
            after: $after,
            exploratory: false $(|| $exploratory)?,
        }
    };
}

const CASES: &[Case] = &[
    case!(
        "status and inline comment",
        set("task_status", "done"),
        "---\n# Pilot\ntask_status:  todo  # queue\n\ntitle: 'Paper Moon'\n---\n# Notes\n---\n",
        "---\n# Pilot\ntask_status:  done  # queue\n\ntitle: 'Paper Moon'\n---\n# Notes\n---\n"
    ),
    case!(
        "quoted key and scalar",
        set("task_status", "'done # staged'"),
        "---\n\"task_status\" : 'it''s # pending' # status\npath: a#b\n---\nBody",
        "---\n\"task_status\" : 'done # staged' # status\npath: a#b\n---\nBody"
    ),
    case!(
        "datetime, literal and folded neighbors",
        set("updated", "\"2026-02-13T10:20:30Z\""),
        "---\nnote: |+\n  sample\n  ---\n\nupdated: \"2026-02-12T10:20:30Z\"\nabout: >-\n  a folded\n  sample\n---\nText\n",
        "---\nnote: |+\n  sample\n  ---\n\nupdated: \"2026-02-13T10:20:30Z\"\nabout: >-\n  a folded\n  sample\n---\nText\n"
    ),
    case!(
        "flow list with cramped spacing",
        set("assignees", "[\"@a\",\"@b\"]"),
        "---\nassignees: [\"@a\"] # crew\ncustom: {labeled: [1,  2], word: \"yes\"}\n---\n",
        "---\nassignees: [\"@a\",\"@b\"] # crew\ncustom: {labeled: [1,  2], word: \"yes\"}\n---\n"
    ),
    case!(
        "indented block list",
        set("tags", "\n    - 'red'\n    - 'blue'"),
        "---\ntags:  # colors\n    - 'red'\n\n# Next field\narea: demo\n---\nLine\n",
        "---\ntags:  # colors\n    - 'red'\n    - 'blue'\n\n# Next field\narea: demo\n---\nLine\n"
    ),
    case!(
        "indentless block list",
        set("tags", "\n- teal\n- ochre"),
        "---\ntags:\n- teal\n- plum\nmeta:\n  tags: [nested]\n---\n",
        "---\ntags:\n- teal\n- ochre\nmeta:\n  tags: [nested]\n---\n"
    ),
    case!(
        "flow list becomes a block list without trailing spaces",
        set("tags", "\n  - red\n  - blue"),
        "---\ntags: [red]\nother: 1\n---\n",
        "---\ntags:\n  - red\n  - blue\nother: 1\n---\n"
    ),
    case!(
        "multiline flow list",
        set("tags", "[\n  red,\n  blue\n ]"),
        "---\ntags: [\n  red\n ]\nunknown: true\n---\n",
        "---\ntags: [\n  red,\n  blue\n ]\nunknown: true\n---\n"
    ),
    case!(
        "append after trailing trivia and nested keys",
        set("archived", "true"),
        "---\nmeta:\n  archived: false\n  title: 'Żółty'\n\n# Final note\n\n---\n- café\n",
        "---\nmeta:\n  archived: false\n  title: 'Żółty'\n\n# Final note\n\narchived: true\n---\n- café\n"
    ),
    case!(
        "remove literal value and keep adjacent trivia",
        remove("obsolete"),
        "---\nstate: nice\n\n# Section\nobsolete: |2-\n  old\n  # literal text\n\n # Kept\nother: >-\n  new\n  text\n---\n",
        "---\nstate: nice\n\n# Section\n\n # Kept\nother: >-\n  new\n  text\n---\n"
    ),
    case!(
        "remove sole key and keep its inline comment",
        remove("obsolete"),
        "---\n# Keep me\nobsolete: yes # attached\n\n---\n",
        "---\n# Keep me\n # attached\n\n---\n"
    ),
    case!(
        "CRLF scalar and untouched Markdown",
        set("task_status", "\"done\""),
        "---\r\n# café\r\ntask_status: \"todo\"\r\n\r\nother: >-\r\n  Fold\r\n  me\r\n---\r\nA\nB\r\nC",
        "---\r\n# café\r\ntask_status: \"done\"\r\n\r\nother: >-\r\n  Fold\r\n  me\r\n---\r\nA\nB\r\nC"
    ),
    case!(
        "CRLF list insertion",
        set("tags", "\n  - red\n  - blue"),
        "---\r\ntags:\r\n  - red\r\nuntouched: 'x'\r\n---\r\nBody",
        "---\r\ntags:\r\n  - red\r\n  - blue\r\nuntouched: 'x'\r\n---\r\nBody"
    ),
    case!(
        "CRLF append to comment-only frontmatter",
        set("archived", "true"),
        "---\r\n# Empty\r\n\r\n---",
        "---\r\n# Empty\r\n\r\narchived: true\r\n---"
    ),
    case!(
        "remove missing is a byte-for-byte no-op",
        remove("archived"),
        "---\ntitle: x\n---\n",
        "---\ntitle: x\n---\n"
    ),
    case!(
        "setting the same value is a byte-for-byte no-op",
        set("task_status", "todo"),
        "---\ntask_status: 'todo' # same meaning\n---\n",
        "---\ntask_status: 'todo' # same meaning\n---\n"
    ),
    case!(
        "comment within the edited list",
        set(
            "tags",
            "\n  - red # first\n\n  # Leave a note here\n  - blue\n  - green"
        ),
        "---\ntags:\n  - red # first\n\n  # Leave a note here\n  - blue\nother: true\n---\n",
        "---\ntags:\n  - red # first\n\n  # Leave a note here\n  - blue\n  - green\nother: true\n---\n"
    ),
    case!(
        "quote inside plain scalar before comment",
        set("task_status", "done"),
        "---\ntask_status: partial, \" # editorial note \" # still comment\n---\n",
        "---\ntask_status: done # editorial note \" # still comment\n---\n"
    ),
    case!(
        "explicit target key",
        set("task_status", "done"),
        "---\n? task_status\n: todo\nother: true\n---\n",
        "---\n? task_status\n: done\nother: true\n---\n",
        true
    ),
    case!(
        "flow root mapping",
        set("task_status", "done"),
        "---\n{task_status: todo, other: true}\n---\n",
        "---\n{task_status: done, other: true}\n---\n",
        true
    ),
];

//! The example repository in `examples/demo` loads as expected.

use std::path::Path;
use tasklode_core::Config;

#[test]
fn demo_board_loads() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo"));
    let config = Config::load(root).unwrap();
    let board = config.load_board(root, "main").unwrap();
    let order: Vec<_> = board
        .cards
        .iter()
        .map(|c| (c.status.as_str(), c.id.as_str()))
        .collect();
    assert_eq!(
        order,
        [
            ("todo", "TL-3"),
            ("todo", "TL-5"),
            ("in-progress", "TL-2"),
            ("review", "TL-4"),
            ("done", "TL-1"),
        ]
    );
    assert_eq!(board.invalid.len(), 1);
    assert!(board.invalid[0].path.ends_with("TL-6-broken-file.md"));
    assert!(board.invalid[0].error.contains("unknown status"));
    assert!(config.load_board(root, "nope").is_none());
}

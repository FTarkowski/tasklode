# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.0.1] — first preview

### Added
- Task file format v0.1: one Markdown file per task with YAML frontmatter; line-based edits that keep comments, key order and unknown fields.
- Board in the browser: drag and drop, Board and Table views, filter, task editor with Markdown and notes, archive and restore, live reload.
- Settings: profile, appearance, members (people and agents), board columns, priorities, areas and ID prefix; per-person preferences stored in the repository.
- Git panel: status of board files and commits limited to `.tasklode/`.
- CLI for people and agents: `list`, `show`, `new`, `move`, `edit`, `note`, `next`, `archive`, `restore`, `validate`, `user`, `priority`, `serve`; `--json`, `--fields`, `--as`.
- Agent workflow guide and a reusable skill.

[Unreleased]: https://github.com/FTarkowski/tasklode/compare/v0.0.1...HEAD
[0.0.1]: https://github.com/FTarkowski/tasklode/releases/tag/v0.0.1

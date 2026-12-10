# 0008 — Line-based frontmatter editor, validated with saphyr

- Date: 2026-12-10 · Status: accepted

**Decision.** Edits to task frontmatter replace only the text span of the edited top-level key; every other byte is copied. The `saphyr` crate parses the original and the result, and the edit is refused unless the result is valid YAML, the edited key has the requested value and every other key is unchanged. Files the editor cannot handle safely (explicit `? key` entries, flow-style root mappings, tags, anchors or aliases on the edited value) are refused, not rewritten.

**Why.** A prototype compared this approach with the `yaml-edit` crate on 19 tricky cases. The line editor kept all 17 ordinary cases byte-for-byte and refused the 2 unusual ones. `yaml-edit` silently reformatted block lists and removed keys in 4 ordinary cases. A refused edit can be fixed by hand; a silent reformat breaks the round-trip guarantee of the task format. The line editor was also faster (6 ms vs 38 ms for 1000 edits).

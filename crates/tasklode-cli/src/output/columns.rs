mod data;

use Class::*;
use data::{class, wide};

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Other,
    Cr,
    Lf,
    Control,
    L,
    V,
    T,
    Lv,
    Lvt,
    Extend,
    Zwj,
    Zwnj,
    SpacingMark,
    Prepend,
    Linker,
    BaseLinker,
    Consonant,
    Pictograph,
    Regional,
}

// UAX #29 extended grapheme boundaries, including Hangul, conjuncts and emoji.
fn joins(cluster: &str, previous: Class, next: Class) -> bool {
    match (previous, next) {
        (Cr, Lf) => true,
        (Cr | Lf | Control, _) | (_, Cr | Lf | Control) => false,
        (L, L | V | Lv | Lvt) | (Lv | V, V | T) | (Lvt | T, T) => true,
        (_, Extend | Linker | Zwnj | Zwj | SpacingMark) | (Prepend, _) => true,
        (_, Consonant) => matches!(
            cluster
                .chars()
                .rev()
                .map(class)
                .find(|c| !matches!(c, Extend | Zwj)),
            Some(Linker | BaseLinker)
        ),
        (Zwj, Pictograph) => {
            cluster
                .chars()
                .rev()
                .skip(1)
                .map(class)
                .find(|c| !matches!(c, Extend | Linker | Zwnj))
                == Some(Pictograph)
        }
        (Regional, Regional) => cluster.chars().rev().nth(1).map(class) != Some(Regional),
        _ => false,
    }
}

// Return each cluster's starting byte and terminal width together so clipping
// and padding agree even when several code points form a single glyph.
fn clusters(text: &str) -> impl Iterator<Item = (usize, usize)> {
    let mut chars = text
        .char_indices()
        .map(|(i, c)| (i, c, class(c)))
        .peekable();
    std::iter::from_fn(move || {
        let (start, mut c, mut kind) = chars.next()?;
        let mut width = 0;
        loop {
            // shortcut: ambiguous characters take one column, revisit for terminals using wide ambiguous glyphs.
            let columns = match (kind, chars.peek().map(|&(_, next, _)| next)) {
                (Pictograph, Some('\u{fe0e}')) => 1,
                (Pictograph, Some('\u{fe0f}' | '🏻'..='🏿')) => 2,
                (Other, Some('\u{fe0f}' | '\u{20e3}')) if matches!(c, '#' | '*' | '0'..='9') => 2,
                (Extend | Linker | Zwj | Zwnj | SpacingMark | Control | Cr | Lf | Prepend, _) => 0,
                (Regional, _) => 2,
                _ if wide(c) => 2,
                _ => 1,
            };
            width = width.max(columns);
            let Some(&(i, next, next_kind)) = chars.peek() else {
                break;
            };
            if !joins(&text[start..i], kind, next_kind) {
                break;
            }
            chars.next();
            c = next;
            kind = next_kind;
        }
        Some((start, width))
    })
}

pub(super) fn display_width(value: &str) -> usize {
    if value.is_ascii() {
        return value.len();
    }
    clusters(value).map(|(_, width)| width).sum()
}

pub(super) fn truncate(mut value: String, limit: usize) -> String {
    if limit == 0 {
        return String::new();
    }
    // UTF-8 byte length is an upper bound on the number of columns.
    if value.len() <= limit {
        return value;
    }
    let mut used = 0;
    let mut end = 0;
    for (start, width) in clusters(&value) {
        // Keep room for the ellipsis, but only add it on overflow.
        if used < limit {
            end = start;
        }
        used += width;
        if used > limit {
            break;
        }
    }
    if used > limit {
        value.truncate(end);
        value.push('…');
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_reserves_one_column_only_on_overflow() {
        assert_eq!(truncate("界".into(), 0), "");
        assert_eq!(truncate("界".into(), 1), "…");
        assert_eq!(truncate("e\u{301}ab".into(), 2), "e\u{301}…");
        for glyph in ["界", "❤️", "👩🏽‍💻", "🇵🇱", "1️⃣"] {
            assert_eq!(display_width(glyph), 2);
            assert_eq!(truncate(format!("{glyph}a"), 3), format!("{glyph}a"));
            assert_eq!(truncate(format!("{glyph}ab"), 3), format!("{glyph}…"));
            assert_eq!(truncate(format!("{glyph}a"), 2), "…");
        }
    }
}

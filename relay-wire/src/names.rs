//! Rider names: what is allowed. Checked by the relay and by every app (an
//! untrusted server could skip its check).
//!
//! A name is 1-24 characters and at most 72 bytes; letters, digits, spaces
//! and `.-_'`; letters from one script only; no leading, trailing or double
//! spaces; and nothing on the short word list below, however it is dressed
//! up (case, spacing, punctuation and number-for-letter swaps are ignored).

use crate::{NAME_MAX_BYTES, NAME_MAX_CHARS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    /// A character that isn't a letter, digit, space or `.-_'` (zero-width
    /// and control characters included).
    BadChar(char),
    /// Leading, trailing or double spaces.
    Spacing,
    /// Letters from more than one script.
    MixedScript,
    /// On the word list.
    Blocked,
}

/// Words that are never allowed in a name (matched inside the name once it
/// is simplified). Short on purpose: a start for the owner to extend.
const BLOCKED: &[&str] = &[
    "fuck", "cunt", "nigger", "nigga", "faggot", "whore", "bitch", "slut", "rapist", "hitler",
];

/// The groups of scripts a name may take letters from, one at a time. Han,
/// Hiragana and Katakana go together: Japanese mixes them.
#[derive(PartialEq, Eq, Clone, Copy)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Cjk,
    Hangul,
    Arabic,
    Hebrew,
    Thai,
    Devanagari,
    Other,
}

fn script(c: char) -> Script {
    match c as u32 {
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => Script::Latin,
        0x370..=0x3FF | 0x1F00..=0x1FFF => Script::Greek,
        0x400..=0x52F => Script::Cyrillic,
        0x590..=0x5FF => Script::Hebrew,
        0x600..=0x6FF => Script::Arabic,
        0x900..=0x97F => Script::Devanagari,
        0xE00..=0xE7F => Script::Thai,
        0x1100..=0x11FF | 0xAC00..=0xD7AF => Script::Hangul,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF => Script::Cjk,
        _ => Script::Other,
    }
}

/// Lower case, number-for-letter swaps undone, everything but letters
/// dropped: "F u c k", "f.u.c.k" and "fu0k"-style swaps all read the same.
fn simplify(name: &str) -> String {
    name.chars()
        .flat_map(|c| c.to_lowercase())
        .filter_map(|c| match c {
            '0' => Some('o'),
            '1' => Some('i'),
            '3' => Some('e'),
            '4' => Some('a'),
            '5' => Some('s'),
            '7' => Some('t'),
            c if c.is_alphabetic() => Some(c),
            _ => None,
        })
        .collect()
}

/// Whether `name` may be used. Never panics, for any string.
pub fn check_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.chars().count() > NAME_MAX_CHARS || name.len() > NAME_MAX_BYTES {
        return Err(NameError::TooLong);
    }
    let mut first_script: Option<Script> = None;
    for c in name.chars() {
        if c.is_alphabetic() {
            let s = script(c);
            match first_script {
                None => first_script = Some(s),
                Some(f) if f != s => return Err(NameError::MixedScript),
                _ => {}
            }
        } else if !(c.is_ascii_digit() || c == ' ' || matches!(c, '.' | '-' | '_' | '\'')) {
            return Err(NameError::BadChar(c));
        }
    }
    if name.starts_with(' ') || name.ends_with(' ') || name.contains("  ") {
        return Err(NameError::Spacing);
    }
    let simple = simplify(name);
    if BLOCKED.iter().any(|w| simple.contains(w)) {
        return Err(NameError::Blocked);
    }
    Ok(())
}

/// The name shown when a rider's own is not allowed: "Rider 7". `n` is
/// any number the receiver picks (its slot, say).
pub fn fallback_name(n: u32) -> String {
    format!("Rider {n}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed() {
        for n in [
            "Sam",
            "Sam K.",
            "O'Brien-Smith",
            "rider_42",
            "Zoë",
            "Łukasz",
            "Мария",
            "山田 太郎",
            "ひらがなカタカナ漢字",
            "김민준",
            "A",
            "abcdefghijklmnopqrstuvwx",
        ] {
            assert_eq!(check_name(n), Ok(()), "{n}");
        }
    }

    #[test]
    fn too_long_or_empty() {
        assert_eq!(check_name(""), Err(NameError::Empty));
        assert_eq!(
            check_name("abcdefghijklmnopqrstuvwxy"),
            Err(NameError::TooLong)
        );
        // 24 characters of 3 bytes is 72 bytes: allowed. 25 is not.
        assert_eq!(check_name(&"ก".repeat(24)), Ok(()));
        assert_eq!(check_name(&"ก".repeat(25)), Err(NameError::TooLong));
        // 24 characters but over 72 bytes (4-byte letters).
        assert_eq!(check_name(&"𠀀".repeat(24)), Err(NameError::TooLong));
    }

    #[test]
    fn mixed_script() {
        assert_eq!(check_name("Pаul"), Err(NameError::MixedScript)); // Cyrillic а
        assert_eq!(check_name("Sam Мария"), Err(NameError::MixedScript));
        assert_eq!(check_name("Sam 42"), Ok(()));
    }

    #[test]
    fn bad_characters() {
        assert_eq!(
            check_name("Sa\u{200B}m"),
            Err(NameError::BadChar('\u{200B}'))
        );
        assert_eq!(
            check_name("Sa\u{202E}m"),
            Err(NameError::BadChar('\u{202E}'))
        );
        assert_eq!(check_name("Sam\n"), Err(NameError::BadChar('\n')));
        assert_eq!(check_name("Sam!"), Err(NameError::BadChar('!')));
        assert_eq!(check_name("sam@x"), Err(NameError::BadChar('@')));
        assert_eq!(check_name("Sam 😀"), Err(NameError::BadChar('😀')));
        assert_eq!(check_name("Sam²"), Err(NameError::BadChar('²')));
        assert_eq!(
            check_name("Sam\u{FF11}"),
            Err(NameError::BadChar('\u{FF11}'))
        );
    }

    #[test]
    fn spacing() {
        assert_eq!(check_name(" Sam"), Err(NameError::Spacing));
        assert_eq!(check_name("Sam "), Err(NameError::Spacing));
        assert_eq!(check_name("Sam  K"), Err(NameError::Spacing));
    }

    #[test]
    fn word_list_and_dressing_up() {
        assert_eq!(check_name("Bitch"), Err(NameError::Blocked));
        assert_eq!(check_name("b1tch"), Err(NameError::Blocked));
        assert_eq!(check_name("B.i.t.c.h"), Err(NameError::Blocked));
        assert_eq!(check_name("f u c k"), Err(NameError::Blocked));
        assert_eq!(check_name("Sluts_R_Us"), Err(NameError::Blocked));
        assert_eq!(check_name("h1tl3r"), Err(NameError::Blocked));
        assert_eq!(check_name("Dickinson"), Ok(()));
    }

    #[test]
    fn fallback() {
        assert_eq!(fallback_name(7), "Rider 7");
        assert_eq!(check_name(&fallback_name(4_000_000_000)), Ok(()));
    }
}

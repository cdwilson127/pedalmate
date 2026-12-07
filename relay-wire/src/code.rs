//! Private ride codes: 6 characters from 31 letters and digits with no
//! look-alikes, shown as `K7M-4PX`. Typed in any case; dashes and spaces are
//! ignored.

/// The 31 characters a code is made from (no i, l, o, 0 or 1).
pub const CODE_ALPHABET: &[u8; 31] = b"abcdefghjkmnpqrstuvwxyz23456789";
pub const CODE_LEN: usize = 6;

/// For a **server** to issue a code (clients no longer choose them): a code made from random bytes the caller supplies (this crate has no
/// randomness of its own). A byte of 248 or more is skipped so that every
/// character is equally likely; 16 random bytes are plenty. Gives `None`
/// when the bytes run out first. The code is in its plain form: lower case,
/// no dash (see `format_code`).
pub fn generate_code(random: &[u8]) -> Option<String> {
    let n = CODE_ALPHABET.len();
    let limit = 256 - 256 % n; // 248
    let code: String = random
        .iter()
        .filter(|b| (**b as usize) < limit)
        .take(CODE_LEN)
        .map(|b| CODE_ALPHABET[*b as usize % n] as char)
        .collect();
    (code.len() == CODE_LEN).then_some(code)
}

/// A typed code in its plain form (lower case, no dashes or spaces), or
/// `None` if it isn't a code.
pub fn parse_code(typed: &str) -> Option<String> {
    let mut out = String::with_capacity(CODE_LEN);
    for c in typed.chars() {
        if c.is_whitespace() || matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}') {
            continue;
        }
        let c = c.to_ascii_lowercase();
        if !c.is_ascii() || !CODE_ALPHABET.contains(&(c as u8)) || out.len() == CODE_LEN {
            return None;
        }
        out.push(c);
    }
    (out.len() == CODE_LEN).then_some(out)
}

/// A code as it is shown: `K7M-4PX`. Gives `None` if `code` isn't one.
pub fn format_code(code: &str) -> Option<String> {
    let c = parse_code(code)?.to_ascii_uppercase();
    Some(format!("{}-{}", &c[..3], &c[3..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alphabet_is_31_and_has_no_lookalikes() {
        assert_eq!(CODE_ALPHABET.len(), 31);
        for b in b"il o01" {
            assert!(!CODE_ALPHABET.contains(b));
        }
        let mut seen = std::collections::HashSet::new();
        assert!(CODE_ALPHABET.iter().all(|b| seen.insert(*b)));
    }

    #[test]
    fn shown_and_parsed() {
        assert_eq!(format_code("k7m4px").as_deref(), Some("K7M-4PX"));
        for typed in [
            "K7M-4PX",
            "k7m4px",
            " k7m 4px ",
            "K7M\u{2013}4PX",
            "k-7-m-4-p-x",
        ] {
            assert_eq!(parse_code(typed).as_deref(), Some("k7m4px"), "{typed:?}");
        }
    }

    #[test]
    fn not_codes() {
        for typed in [
            "", "k7m4p", "k7m4pxx", "k7m-4p0", "k7m-4pi", "k7m-4pé", "k7m4p!",
        ] {
            assert_eq!(parse_code(typed), None, "{typed:?}");
        }
        assert_eq!(format_code("nope"), None);
    }

    #[test]
    fn generated_from_bytes() {
        let code = generate_code(&[0, 1, 2, 3, 4, 5]).unwrap();
        assert_eq!(code, "abcdef");
        // 248 and over are skipped; 31 wraps to the first character.
        assert_eq!(
            generate_code(&[248, 255, 31, 0, 1, 2, 3, 4]).unwrap(),
            "aabcde"
        );
        assert_eq!(generate_code(&[1, 2, 3]), None);
        assert_eq!(generate_code(&[255; 20]), None);
        assert_eq!(parse_code(&code).as_deref(), Some(code.as_str()));
    }

    #[test]
    fn every_byte_gives_a_valid_code() {
        for b in 0..=255u8 {
            if let Some(c) = generate_code(&[b; 6]) {
                assert!(parse_code(&c).is_some());
            }
        }
    }
}

// Copyright (c) 2026 BytePCM contributors
// SPDX-License-Identifier: AGPL-3.0-only

//! Safe plain-text normalization, bounding, and numeric field parsing.

/// Maximum byte length kept for single-line tag fields (title, artist, album, genre).
pub(crate) const MAX_TAG_TEXT_BYTES: usize = 512;

/// Maximum byte length kept for a single displayed lyric line.
pub(crate) const MAX_LYRIC_LINE_BYTES: usize = 512;

/// Maximum byte length inspected from an embedded lyrics tag value.
pub(crate) const MAX_EMBEDDED_LYRICS_BYTES: usize = 256 * 1024;

/// Strips a single leading UTF-8 byte order mark if present.
pub(crate) fn strip_bom(input: &str) -> &str {
    input.strip_prefix('\u{FEFF}').unwrap_or(input)
}

/// Truncates `input` to at most `max_bytes` bytes on a valid UTF-8 character boundary.
pub(crate) fn truncate_utf8(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

/// Sanitizes a value into a single safe plain-text line bounded by `max_bytes`.
///
/// Removes ANSI escape sequences, control characters, BOMs, and Unicode bidi
/// override/isolate controls, collapses whitespace, and trims edges.
pub(crate) fn clean_single_line(raw: &str, max_bytes: usize) -> Option<String> {
    if max_bytes == 0 {
        return None;
    }

    let mut out = String::with_capacity(raw.len().min(max_bytes));
    let mut chars = raw.chars().peekable();
    let mut pending_space = false;

    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            skip_ansi_escape(&mut chars);
            continue;
        }
        if ch == '\n' || ch == '\r' || ch == '\t' || ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if is_unsafe_char(ch) {
            continue;
        }

        let extra = ch.len_utf8() + usize::from(pending_space);
        if out.len() + extra > max_bytes {
            break;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }

    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Parses a positive integer from the leading ASCII digits (supports `"3/12"`).
pub(crate) fn parse_positive_u32(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let digits_end = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_end == 0 {
        return None;
    }
    let value: u32 = trimmed[..digits_end].parse().ok()?;
    (value > 0).then_some(value)
}

/// Parses a 4-digit year from the leading ASCII digits (supports ISO dates).
pub(crate) fn parse_year(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.len() < 4 || !trimmed.as_bytes()[..4].iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: u32 = trimmed[..4].parse().ok()?;
    (1..=9999).contains(&year).then_some(year)
}

fn is_unsafe_char(ch: char) -> bool {
    ch.is_control()
        || ch == '\u{FEFF}'
        || ('\u{202A}'..='\u{202E}').contains(&ch)
        || ('\u{2066}'..='\u{2069}').contains(&ch)
}

fn skip_ansi_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.peek().copied() {
        // CSI sequence: ESC [ ... <0x40..=0x7E>
        Some('[') => {
            chars.next();
            for ch in chars.by_ref() {
                if ('\u{40}'..='\u{7E}').contains(&ch) {
                    break;
                }
            }
        }
        // OSC sequence: ESC ] ... (BEL | ESC \)
        Some(']') => {
            chars.next();
            while let Some(ch) = chars.next() {
                if ch == '\x07' {
                    break;
                }
                if ch == '\x1b' && chars.peek() == Some(&'\\') {
                    chars.next();
                    break;
                }
            }
        }
        // Other two-byte ESC sequence.
        Some(_) => {
            chars.next();
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_single_line_strips_controls_ansi_and_bidi() {
        let input = "\u{FEFF}  \x1b[31mBlue\x1b[0m\t\u{202E}Harbor\u{0007}\r\n  Line  ";
        assert_eq!(
            clean_single_line(input, 64),
            Some("Blue Harbor Line".to_string())
        );
    }

    #[test]
    fn clean_single_line_strips_osc_escape() {
        let input = "\x1b]0;Window Title\x07Safe Text";
        assert_eq!(clean_single_line(input, 64), Some("Safe Text".to_string()));
    }

    #[test]
    fn clean_single_line_truncates_on_utf8_boundary() {
        // Each 'é' is 2 bytes in UTF-8.
        let input = "éééé";
        assert_eq!(clean_single_line(input, 5), Some("éé".to_string()));
    }

    #[test]
    fn clean_single_line_returns_none_when_empty_after_filtering() {
        assert_eq!(
            clean_single_line(" \t\r\n\u{FEFF}\x1b[1m\u{0000}", 64),
            None
        );
    }

    #[test]
    fn parse_positive_u32_handles_fraction_and_zero() {
        assert_eq!(parse_positive_u32("03/12"), Some(3));
        assert_eq!(parse_positive_u32(" 7 "), Some(7));
        assert_eq!(parse_positive_u32("0/10"), None);
        assert_eq!(parse_positive_u32("abc"), None);
    }

    #[test]
    fn parse_year_handles_iso_date_and_rejects_invalid() {
        assert_eq!(parse_year("2025-07-14T12:00:00Z"), Some(2025));
        assert_eq!(parse_year(" 1999 "), Some(1999));
        assert_eq!(parse_year("0000"), None);
        assert_eq!(parse_year("99"), None);
    }

    #[test]
    fn truncate_utf8_respects_multibyte_boundaries() {
        assert_eq!(truncate_utf8("abé", 3), "ab");
        assert_eq!(truncate_utf8("abé", 4), "abé");
    }
}

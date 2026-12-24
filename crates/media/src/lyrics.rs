// Copyright (c) 2026 BytePCM contributors
// SPDX-License-Identifier: AGPL-3.0-only

//! Safe plain-text LRC and unsynced lyrics parsing.

use crate::{text, LyricLine};

/// Maximum byte size accepted for a local `.lrc` or `.txt` lyrics file (256 KiB).
pub(crate) const MAX_LYRICS_FILE_BYTES: usize = 256 * 1024;

/// Maximum number of lyric lines returned from a single source.
pub(crate) const MAX_LYRIC_LINES: usize = 4_000;

/// Maximum timestamps expanded from a single LRC line.
const MAX_TIMESTAMPS_PER_LINE: usize = 64;

/// Maximum absolute global `[offset:...]` adjustment accepted (±1 hour).
const MAX_OFFSET_MS: i64 = 3_600_000;

/// Parses `.lrc` content into safe plain-text `LyricLine` values.
///
/// Handles UTF-8 BOM, `\r\n`/`\n`/`\r` line endings, `[mm:ss]`, `[mm:ss.x]`,
/// `[mm:ss.xx]`, `[mm:ss.xxx]` (truncating extra fractional digits to milliseconds),
/// multiple timestamps per line, metadata rows, and `[offset:+/-ms]`.
///
/// Offset convention matches standard LRC players: positive offset shifts lyrics
/// earlier (`effective_ms = raw_ms.saturating_sub(offset)`), clamped at `0`.
/// Timed lines are stably sorted by timestamp; any untimed non-metadata lines
/// preserve their original order after timed lines.
pub(crate) fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let body = text::strip_bom(raw);
    let mut offset_ms: i64 = 0;

    // Pass 1: discover global [offset:...] metadata regardless of line position.
    for_each_line(body, |line| {
        let trimmed = line.trim();
        if let Some((key, value)) = parse_metadata_tag(trimmed) {
            if key.eq_ignore_ascii_case("offset") {
                if let Some(parsed) = parse_offset_ms(value) {
                    offset_ms = parsed;
                }
            }
        }
    });

    // Pass 2: collect lyric lines applying global offset and line/text limits.
    let mut lines = Vec::new();
    let mut truncated = false;
    for_each_line(body, |line| {
        if truncated {
            return;
        }
        let cleaned_raw = line.trim();
        if cleaned_raw.is_empty() || is_comment_line(cleaned_raw) {
            return;
        }

        let (timestamps, remainder) = parse_leading_timestamps(cleaned_raw);
        if timestamps.is_empty() {
            if is_known_metadata_line(cleaned_raw) {
                return;
            }
            if let Some(safe) = text::clean_single_line(cleaned_raw, text::MAX_LYRIC_LINE_BYTES) {
                if lines.len() < MAX_LYRIC_LINES {
                    lines.push(LyricLine {
                        at_ms: None,
                        text: safe,
                    });
                } else {
                    truncated = true;
                }
            }
            return;
        }

        let Some(safe) = text::clean_single_line(remainder, text::MAX_LYRIC_LINE_BYTES) else {
            return;
        };

        for raw_ms in timestamps {
            if lines.len() >= MAX_LYRIC_LINES {
                truncated = true;
                break;
            }
            lines.push(LyricLine {
                at_ms: Some(apply_offset(raw_ms, offset_ms)),
                text: safe.clone(),
            });
        }
    });

    // Stable sort keeps equal timestamps and untimed lines in source order.
    lines.sort_by_key(|line| (line.at_ms.is_none(), line.at_ms.unwrap_or(0)));
    lines
}

/// Parses plain-text or embedded unsynced lyrics into safe untimed lines.
pub(crate) fn parse_plain_lyrics(raw: &str) -> Vec<LyricLine> {
    let body = text::strip_bom(raw);
    let mut lines = Vec::new();
    for_each_line(body, |line| {
        if lines.len() >= MAX_LYRIC_LINES {
            return;
        }
        if let Some(safe) = text::clean_single_line(line, text::MAX_LYRIC_LINE_BYTES) {
            lines.push(LyricLine {
                at_ms: None,
                text: safe,
            });
        }
    });
    lines
}

fn for_each_line(input: &str, mut f: impl FnMut(&str)) {
    let bytes = input.as_bytes();
    let mut start = 0;
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                f(&input[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                f(&input[start..i]);
                i += 1;
                if i < bytes.len() && bytes[i] == b'\n' {
                    i += 1;
                }
                start = i;
            }
            _ => i += 1,
        }
    }

    if start < bytes.len() {
        f(&input[start..]);
    }
}

fn parse_leading_timestamps(line: &str) -> (Vec<u64>, &str) {
    let mut timestamps = Vec::new();
    let mut rest = line;

    loop {
        let trimmed = rest.trim_start();
        let Some(after_open) = trimmed.strip_prefix('[') else {
            break;
        };
        let Some(close_idx) = after_open.find(']') else {
            break;
        };
        let body = &after_open[..close_idx];
        let Some(ms) = parse_timestamp_body(body) else {
            break;
        };
        if timestamps.len() < MAX_TIMESTAMPS_PER_LINE {
            timestamps.push(ms);
        }
        rest = &after_open[close_idx + 1..];
    }

    (timestamps, rest)
}

fn parse_timestamp_body(body: &str) -> Option<u64> {
    let (min_str, sec_part) = body.split_once(':')?;
    if min_str.is_empty() || min_str.len() > 5 || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let (sec_str, frac_str) = match sec_part.split_once('.') {
        Some((sec, frac)) => (sec, Some(frac)),
        None => (sec_part, None),
    };

    if sec_str.is_empty() || sec_str.len() > 2 || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let minutes: u64 = min_str.parse().ok()?;
    let seconds: u64 = sec_str.parse().ok()?;
    if seconds >= 60 {
        return None;
    }

    let millis = match frac_str {
        None => 0,
        Some(frac) => {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut value: u64 = 0;
            let mut digits = 0usize;
            for byte in frac.bytes().take(3) {
                value = value * 10 + u64::from(byte - b'0');
                digits += 1;
            }
            for _ in digits..3 {
                value *= 10;
            }
            value
        }
    };

    minutes
        .checked_mul(60)?
        .checked_add(seconds)?
        .checked_mul(1_000)?
        .checked_add(millis)
}

fn is_comment_line(trimmed: &str) -> bool {
    trimmed.starts_with("[#") && trimmed.ends_with(']')
}

fn parse_metadata_tag(trimmed: &str) -> Option<(&str, &str)> {
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?;
    if inner.contains(']') {
        return None;
    }
    let (key, value) = inner.split_once(':')?;
    let key = key.trim();
    if key.is_empty()
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    Some((key, value.trim()))
}

fn is_known_metadata_line(trimmed: &str) -> bool {
    let Some((key, _value)) = parse_metadata_tag(trimmed) else {
        return false;
    };
    matches!(
        key.to_ascii_lowercase().as_str(),
        "ar" | "ti"
            | "al"
            | "au"
            | "by"
            | "length"
            | "re"
            | "ve"
            | "la"
            | "tool"
            | "id"
            | "offset"
            | "lyricist"
            | "composer"
            | "creator"
            | "album"
            | "artist"
            | "title"
            | "encoding"
    )
}

fn parse_offset_ms(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let parsed: i64 = trimmed.parse().ok()?;
    Some(parsed.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS))
}

fn apply_offset(raw_ms: u64, offset_ms: i64) -> u64 {
    if offset_ms >= 0 {
        raw_ms.saturating_sub(offset_ms as u64)
    } else {
        raw_ms.saturating_add(offset_ms.unsigned_abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lrc_handles_bom_metadata_offsets_and_multi_timestamps() {
        let input = concat!(
            "\u{FEFF}[ti:Paper Compass]\r\n",
            "[ar:North Harbor Ensemble]\r\n",
            "[# synthetic fixture]\r\n",
            "[offset:+500]\r\n",
            "[00:00.20]Opening hum\r\n",
            "[00:05.5][00:20.250]Follow the tide line\r\n",
            "[00:10.00]Lantern on the pier\r\n",
            "[01:02]Quiet shore\r\n",
            "[100:03.4567]Long voyage note\r\n",
        );

        let lines = parse_lrc(input);
        assert_eq!(
            lines,
            vec![
                LyricLine {
                    at_ms: Some(0),
                    text: "Opening hum".to_string(),
                },
                LyricLine {
                    at_ms: Some(5_000),
                    text: "Follow the tide line".to_string(),
                },
                LyricLine {
                    at_ms: Some(9_500),
                    text: "Lantern on the pier".to_string(),
                },
                LyricLine {
                    at_ms: Some(19_750),
                    text: "Follow the tide line".to_string(),
                },
                LyricLine {
                    at_ms: Some(61_500),
                    text: "Quiet shore".to_string(),
                },
                LyricLine {
                    at_ms: Some(6_002_956),
                    text: "Long voyage note".to_string(),
                },
            ]
        );
    }

    #[test]
    fn parse_lrc_applies_negative_offset_even_when_trailing() {
        let input = "[00:02.00]First signal\r[offset:-250]\r";
        let lines = parse_lrc(input);
        assert_eq!(
            lines,
            vec![LyricLine {
                at_ms: Some(2_250),
                text: "First signal".to_string(),
            }]
        );
    }

    #[test]
    fn parse_lrc_preserves_tie_order_and_untimed_cues() {
        let input = concat!(
            "[Chorus]\n",
            "[00:10.00]First tied line\n",
            "[00:10.00]Second tied line\n",
            "[Verse: soft]\n",
        );
        let lines = parse_lrc(input);
        assert_eq!(
            lines,
            vec![
                LyricLine {
                    at_ms: Some(10_000),
                    text: "First tied line".to_string(),
                },
                LyricLine {
                    at_ms: Some(10_000),
                    text: "Second tied line".to_string(),
                },
                LyricLine {
                    at_ms: None,
                    text: "[Chorus]".to_string(),
                },
                LyricLine {
                    at_ms: None,
                    text: "[Verse: soft]".to_string(),
                },
            ]
        );
    }

    #[test]
    fn parse_lrc_rejects_invalid_seconds_and_skips_blank_timed_lines() {
        let input = "[00:60.00]Not a valid time\n[00:12.00]   \n[00:15.00]Valid line\n";
        let lines = parse_lrc(input);
        assert_eq!(
            lines,
            vec![
                LyricLine {
                    at_ms: Some(15_000),
                    text: "Valid line".to_string(),
                },
                LyricLine {
                    at_ms: None,
                    text: "[00:60.00]Not a valid time".to_string(),
                },
            ]
        );
    }

    #[test]
    fn parse_plain_lyrics_ignores_timestamps_and_sanitizes_text() {
        let input =
            "\u{FEFF}\n  [00:01.00] Literal bracket line\r\n\x1b[32mSecond\x1b[0m\u{202E} line\n";
        let lines = parse_plain_lyrics(input);
        assert_eq!(
            lines,
            vec![
                LyricLine {
                    at_ms: None,
                    text: "[00:01.00] Literal bracket line".to_string(),
                },
                LyricLine {
                    at_ms: None,
                    text: "Second line".to_string(),
                },
            ]
        );
    }

    #[test]
    fn parse_lrc_caps_repeated_timestamps_and_total_lines() {
        let mut many_tags = String::new();
        for i in 0..100u64 {
            let min = i / 60;
            let sec = i % 60;
            many_tags.push_str(&format!("[{min:02}:{sec:02}.00]"));
        }
        many_tags.push_str("Bounded refrain");
        let lines = parse_lrc(&many_tags);
        assert_eq!(lines.len(), MAX_TIMESTAMPS_PER_LINE);
        assert!(lines.iter().all(|l| l.text == "Bounded refrain"));

        let mut many_lines = String::new();
        for i in 0..(MAX_LYRIC_LINES + 50) {
            many_lines.push_str(&format!("Line {i}\n"));
        }
        assert_eq!(parse_plain_lyrics(&many_lines).len(), MAX_LYRIC_LINES);
    }
}

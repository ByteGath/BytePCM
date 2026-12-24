// Copyright (c) 2026 BytePCM contributors
// SPDX-License-Identifier: AGPL-3.0-only

//! Read-only media metadata, safe embedded cover transcoding, and lyric loading.

mod artwork;
mod lyrics;
mod text;

use std::fs::{self, File, Metadata};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{ItemKey, Tag};

/// Metadata and normalized thumbnail extracted from a local audio file.
#[derive(Debug, Clone, Default, serde::Serialize, PartialEq)]
pub struct Media {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub duration_ms: u64,
    pub artwork: Option<Vec<u8>>,
}

/// A single plain-text lyric line with an optional playback timestamp in milliseconds.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct LyricLine {
    pub at_ms: Option<u64>,
    pub text: String,
}

/// Reads metadata, duration, and an optional safe JPEG cover (`<= 640px`) from `path`.
///
/// Opens the file read-only without following symlinks or reparse points. Valid
/// tagless audio files are accepted with `None` metadata fields.
pub fn probe(path: &Path) -> Result<Media, String> {
    let file = open_regular_file(path, true)?;
    let tagged = read_tagged_file(file, true, true)?;
    let props = tagged.properties();

    let duration_ms = u64::try_from(props.duration().as_millis()).unwrap_or(u64::MAX);
    if duration_ms == 0
        && props.sample_rate().unwrap_or(0) == 0
        && props.channels().unwrap_or(0) == 0
    {
        return Err("no valid audio stream properties found".to_string());
    }

    let mut media = extract_metadata(&tagged);
    media.duration_ms = duration_ms;
    media.artwork = artwork::extract_cover(&tagged);
    Ok(media)
}

/// Loads plain-text lyrics for `path` in priority order:
///
/// 1. Same-stem local `.lrc` file (timestamped or untimed).
/// 2. Embedded unsynced lyrics inside the audio file tags.
///
/// Never scans directories, skips symlinks and reparse points, and caps text size.
pub fn lyrics(path: &Path) -> Result<Vec<LyricLine>, String> {
    let file = open_regular_file(path, true)?;
    let tagged = read_tagged_file(file, false, false)?;

    for candidate in same_stem_candidates(path, "lrc", "LRC") {
        if let Some(raw) = read_capped_utf8(&candidate, lyrics::MAX_LYRICS_FILE_BYTES) {
            let parsed = lyrics::parse_lrc(&raw);
            if !parsed.is_empty() {
                return Ok(parsed);
            }
        }
    }

    if let Some(embedded) = extract_embedded_lyrics(&tagged) {
        return Ok(embedded);
    }

    Ok(Vec::new())
}

fn read_tagged_file(
    file: File,
    read_properties: bool,
    read_cover_art: bool,
) -> Result<TaggedFile, String> {
    let options = ParseOptions::new()
        .read_properties(read_properties)
        .read_tags(true)
        .read_cover_art(read_cover_art);

    let probe = Probe::new(BufReader::new(file))
        .options(options)
        .guess_file_type()
        .map_err(|err| format!("failed to inspect audio header: {err}"))?;

    if probe.file_type().is_none() {
        return Err("unrecognized or unsupported audio format".to_string());
    }

    probe
        .read()
        .map_err(|err| format!("failed to read audio file: {err}"))
}

fn tags_in_priority_order(tagged: &TaggedFile) -> Vec<&Tag> {
    let primary = tagged.primary_tag();
    let mut tags = Vec::new();
    if let Some(tag) = primary {
        tags.push(tag);
    }
    for tag in tagged.tags() {
        let is_primary = primary.is_some_and(|p| std::ptr::eq(p, tag));
        if !is_primary {
            tags.push(tag);
        }
    }
    tags
}

fn extract_metadata(tagged: &TaggedFile) -> Media {
    let mut media = Media::default();
    let mut fallback_year: Option<u32> = None;

    for tag in tags_in_priority_order(tagged) {
        for item in tag.items() {
            let Some(raw) = item.value().text() else {
                continue;
            };
            match item.key() {
                ItemKey::TrackTitle if media.title.is_none() => {
                    media.title = text::clean_single_line(raw, text::MAX_TAG_TEXT_BYTES);
                }
                ItemKey::TrackArtist if media.artist.is_none() => {
                    media.artist = text::clean_single_line(raw, text::MAX_TAG_TEXT_BYTES);
                }
                ItemKey::AlbumTitle if media.album.is_none() => {
                    media.album = text::clean_single_line(raw, text::MAX_TAG_TEXT_BYTES);
                }
                ItemKey::AlbumArtist if media.album_artist.is_none() => {
                    media.album_artist = text::clean_single_line(raw, text::MAX_TAG_TEXT_BYTES);
                }
                ItemKey::Genre if media.genre.is_none() => {
                    media.genre = text::clean_single_line(raw, text::MAX_TAG_TEXT_BYTES);
                }
                ItemKey::Year | ItemKey::RecordingDate if media.year.is_none() => {
                    media.year = text::parse_year(raw);
                }
                ItemKey::OriginalReleaseDate if fallback_year.is_none() => {
                    fallback_year = text::parse_year(raw);
                }
                ItemKey::TrackNumber if media.track_no.is_none() => {
                    media.track_no = text::parse_positive_u32(raw);
                }
                ItemKey::DiscNumber if media.disc_no.is_none() => {
                    media.disc_no = text::parse_positive_u32(raw);
                }
                _ => {}
            }
        }
    }

    if media.year.is_none() {
        media.year = fallback_year;
    }

    media
}

fn extract_embedded_lyrics(tagged: &TaggedFile) -> Option<Vec<LyricLine>> {
    for tag in tags_in_priority_order(tagged) {
        for item in tag.items() {
            if !matches!(item.key(), ItemKey::Lyrics | ItemKey::UnsyncLyrics) {
                continue;
            }
            let Some(raw) = item.value().text() else {
                continue;
            };
            let bounded = text::truncate_utf8(raw, text::MAX_EMBEDDED_LYRICS_BYTES);
            let parsed = if bounded.trim_start().starts_with('[') {
                lyrics::parse_lrc(bounded)
            } else {
                lyrics::parse_plain_lyrics(bounded)
            };
            if !parsed.is_empty() {
                return Some(parsed);
            }
        }
    }
    None
}

fn open_regular_file(path: &Path, reject_empty: bool) -> Result<File, String> {
    if path.as_os_str().is_empty() {
        return Err("empty file path".to_string());
    }

    let link_meta =
        fs::symlink_metadata(path).map_err(|err| format!("cannot access file: {err}"))?;
    validate_regular_metadata(&link_meta)?;

    let file = open_no_follow(path).map_err(|err| format!("cannot open file: {err}"))?;
    let file_meta = file
        .metadata()
        .map_err(|err| format!("cannot inspect opened file: {err}"))?;
    validate_regular_metadata(&file_meta)?;
    verify_same_file(&link_meta, &file_meta)?;

    if reject_empty && file_meta.len() == 0 {
        return Err("empty media file".to_string());
    }

    Ok(file)
}

fn validate_regular_metadata(meta: &Metadata) -> Result<(), String> {
    if meta.file_type().is_symlink() || is_reparse_point(meta) {
        return Err("refusing symlink or reparse point".to_string());
    }
    if !meta.file_type().is_file() {
        return Err("path is not a regular file".to_string());
    }
    Ok(())
}

#[cfg(windows)]
fn open_no_follow(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

#[cfg(not(windows))]
fn open_no_follow(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

#[cfg(windows)]
fn is_reparse_point(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &Metadata) -> bool {
    false
}

#[cfg(unix)]
fn verify_same_file(link_meta: &Metadata, file_meta: &Metadata) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    if link_meta.dev() != file_meta.dev() || link_meta.ino() != file_meta.ino() {
        return Err("file changed while opening".to_string());
    }
    Ok(())
}

#[cfg(not(unix))]
fn verify_same_file(_link_meta: &Metadata, _file_meta: &Metadata) -> Result<(), String> {
    Ok(())
}

fn read_capped_utf8(path: &Path, max_bytes: usize) -> Option<String> {
    let file = open_regular_file(path, true).ok()?;
    let meta = file.metadata().ok()?;
    let limit = u64::try_from(max_bytes).ok()?;
    if meta.len() > limit {
        return None;
    }

    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0).min(max_bytes));
    let read_limit = limit.checked_add(1)?;
    file.take(read_limit).read_to_end(&mut buf).ok()?;
    if buf.len() > max_bytes {
        return None;
    }

    String::from_utf8(buf).ok()
}

fn same_stem_candidates(path: &Path, lower_ext: &str, upper_ext: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::with_capacity(2);
    if let Some(lower) = same_stem_sibling(path, lower_ext) {
        candidates.push(lower);
    }
    #[cfg(not(windows))]
    if upper_ext != lower_ext {
        if let Some(upper) = same_stem_sibling(path, upper_ext) {
            candidates.push(upper);
        }
    }
    #[cfg(windows)]
    let _ = upper_ext;
    candidates
}

fn same_stem_sibling(path: &Path, ext: &str) -> Option<PathBuf> {
    let _file_name = path.file_name()?;
    let stem = path.file_stem()?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    let mut sibling_name = stem.to_os_string();
    sibling_name.push(".");
    sibling_name.push(ext);
    let parent = path.parent()?;
    Some(if parent.as_os_str().is_empty() {
        PathBuf::from(sibling_name)
    } else {
        parent.join(sibling_name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_stem_sibling_replaces_only_final_extension() {
        let path = Path::new("music/album/01.live.take.flac");
        assert_eq!(
            same_stem_sibling(path, "lrc"),
            Some(PathBuf::from("music/album/01.live.take.lrc"))
        );
    }

    #[test]
    fn same_stem_sibling_handles_bare_filename() {
        let path = Path::new("signal.wav");
        assert_eq!(
            same_stem_sibling(path, "txt"),
            Some(PathBuf::from("signal.txt"))
        );
    }

    #[test]
    fn same_stem_sibling_rejects_empty_and_root_paths() {
        assert_eq!(same_stem_sibling(Path::new(""), "lrc"), None);
        assert_eq!(same_stem_sibling(Path::new("/"), "lrc"), None);
        assert_eq!(same_stem_sibling(Path::new(".."), "lrc"), None);
    }

    #[test]
    fn open_regular_file_rejects_empty_path() {
        assert!(open_regular_file(Path::new(""), true).is_err());
    }

    #[test]
    fn lyric_line_serializes_with_expected_fields() {
        let line = LyricLine {
            at_ms: Some(12_340),
            text: "Lanterns drift across the bay".to_string(),
        };
        let value = serde_json::to_value(&line).expect("serialize lyric line");
        assert_eq!(value["at_ms"], 12_340);
        assert_eq!(value["text"], "Lanterns drift across the bay");
    }

    #[test]
    fn media_default_represents_tagless_track() {
        let media = Media {
            duration_ms: 4_500,
            ..Media::default()
        };
        assert_eq!(media.title, None);
        assert_eq!(media.artwork, None);
        assert_eq!(media.duration_ms, 4_500);
    }
}

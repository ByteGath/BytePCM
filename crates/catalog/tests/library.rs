use bytepcm_catalog::{is_supported, Catalog, Track};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tempfile::TempDir;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TestSettings {
    volume_pct: u8,
    shuffle: bool,
    last_view: Option<String>,
}

fn temp_workspace() -> TempDir {
    tempfile::Builder::new()
        .prefix("bytepcm-catalog-test-")
        .tempdir_in(env::temp_dir())
        .expect("create temporary test directory")
}

/// Builds a canonical, tagless, mono 16-bit PCM WAV with deterministic synthetic samples.
fn make_mono_pcm_wav(seed: u16) -> Vec<u8> {
    let sample_rate: u32 = 8_000;
    let channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let num_samples: usize = 800; // 100 ms at 8 kHz
    let bytes_per_sample = usize::from(bits_per_sample / 8);
    let data_len = u32::try_from(num_samples * bytes_per_sample).expect("data length fits u32");
    let block_align = channels * (bits_per_sample / 8);
    let byte_rate = sample_rate * u32::from(block_align);

    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());

    let step = u32::from(seed).wrapping_mul(37).wrapping_add(113);
    for i in 0..num_samples {
        let phase = (i as u32).wrapping_mul(step);
        let sample = ((phase % 6_000) as i32 - 3_000) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

fn write_bytes(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent directory");
    }
    fs::write(path, bytes).expect("write test file");
}

fn write_wav(path: &Path, seed: u16) -> Vec<u8> {
    let bytes = make_mono_pcm_wav(seed);
    write_bytes(path, &bytes);
    bytes
}

fn dir_entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read directory")
        .map(|entry| {
            entry
                .expect("read dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fn file_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn path_str(path: &Path) -> String {
    path.to_str().expect("UTF-8 test path").to_owned()
}

fn track_by_path<'a>(tracks: &'a [Track], path: &Path) -> &'a Track {
    let target = path_str(path);
    tracks
        .iter()
        .find(|t| t.path == target)
        .unwrap_or_else(|| panic!("expected track at {target}"))
}

#[test]
fn imports_individual_files_and_nested_directories_read_only() {
    let ws = temp_workspace();
    let db_path = ws.path().join("catalog.db");
    let single_dir = ws.path().join("single");
    let single_file = single_dir.join("Solo Tone.wav");
    let music_dir = ws.path().join("music");
    let nested_dir = music_dir.join("disc1").join("inner");
    let nested_file = nested_dir.join("Nested Pulse.wav");

    let single_bytes = write_wav(&single_file, 1);
    let nested_bytes = write_wav(&nested_file, 2);
    let single_entries_before = dir_entries(&single_dir);
    let nested_entries_before = dir_entries(&nested_dir);
    let single_mtime_before = file_mtime(&single_file);
    let nested_mtime_before = file_mtime(&nested_file);

    let mut cat = Catalog::open(&db_path).expect("open catalog");

    let single_report = cat
        .import(std::slice::from_ref(&single_file), |_| {})
        .expect("import individual file");
    assert_eq!(single_report.seen, 1);
    assert_eq!(single_report.added, 1);
    assert_eq!(single_report.skipped, 0);
    assert_eq!(single_report.missing, 0);
    assert!(single_report.issues.is_empty());
    assert!(
        cat.roots().expect("roots").is_empty(),
        "importing a stand-alone file must not add its parent folder as a root"
    );

    let dir_report = cat
        .import(std::slice::from_ref(&music_dir), |_| {})
        .expect("import nested directory");
    assert_eq!(dir_report.seen, 1);
    assert_eq!(dir_report.added, 1);
    assert_eq!(dir_report.skipped, 0);
    assert_eq!(dir_report.missing, 0);
    assert!(dir_report.issues.is_empty());
    assert_eq!(cat.roots().expect("roots"), vec![path_str(&music_dir)]);

    let lib = cat.library().expect("library");
    assert_eq!(lib.tracks.len(), 2);
    for (path, expected_title) in [(&single_file, "Solo Tone"), (&nested_file, "Nested Pulse")] {
        let track = track_by_path(&lib.tracks, path);
        assert_eq!(track.title, expected_title);
        assert!(track.duration_ms > 0);
        assert!(!track.missing);
        assert_eq!(track.copies, 1);
        assert!(track.artwork.is_none());
        assert_eq!(cat.playable(track.id).expect("playable"), *path);
    }

    let rescan = cat.rescan(|_| {}).expect("rescan");
    assert_eq!(rescan.seen, 2);
    assert_eq!(rescan.unchanged, 2);
    assert_eq!(rescan.added, 0);
    assert_eq!(rescan.updated, 0);
    assert_eq!(rescan.duplicates, 0);
    assert_eq!(rescan.missing, 0);

    // Import and rescan must leave source directories and files untouched.
    assert_eq!(dir_entries(&single_dir), single_entries_before);
    assert_eq!(dir_entries(&nested_dir), nested_entries_before);
    assert_eq!(fs::read(&single_file).expect("read single"), single_bytes);
    assert_eq!(fs::read(&nested_file).expect("read nested"), nested_bytes);
    assert_eq!(file_mtime(&single_file), single_mtime_before);
    assert_eq!(file_mtime(&nested_file), nested_mtime_before);
}

#[test]
fn deduplicates_exact_copies_and_keeps_distinct_same_title_files() {
    let ws = temp_workspace();
    let db_path = ws.path().join("catalog.db");
    let lib_dir = ws.path().join("library");
    let dup_a = lib_dir.join("alpha").join("Signal.wav");
    let dup_b = lib_dir.join("beta").join("Signal.wav");
    let distinct = lib_dir.join("gamma").join("Signal.wav");

    let shared_bytes = make_mono_pcm_wav(11);
    write_bytes(&dup_a, &shared_bytes);
    write_bytes(&dup_b, &shared_bytes);
    write_wav(&distinct, 22);

    let mut cat = Catalog::open(&db_path).expect("open catalog");
    let report = cat
        .import(std::slice::from_ref(&lib_dir), |_| {})
        .expect("import library");
    assert_eq!(report.seen, 3);
    assert_eq!(report.added, 2);
    assert_eq!(report.duplicates, 1);
    assert_eq!(report.skipped, 0);
    assert_eq!(report.missing, 0);

    let lib = cat.library().expect("library");
    assert_eq!(lib.tracks.len(), 2);

    let dup_track = track_by_path(&lib.tracks, &dup_a);
    let distinct_track = track_by_path(&lib.tracks, &distinct);
    assert_ne!(dup_track.id, distinct_track.id);
    assert_eq!(dup_track.title, distinct_track.title);
    assert_eq!(dup_track.copies, 2);
    assert!(!dup_track.missing);
    assert_eq!(distinct_track.copies, 1);
    assert!(!distinct_track.missing);

    let dup_id = dup_track.id;
    fs::remove_file(&dup_a).expect("remove first duplicate copy");
    let rescan = cat.rescan(|_| {}).expect("rescan after removing one copy");
    assert_eq!(rescan.missing, 0);

    let updated = cat.track(dup_id).expect("duplicate track remains");
    assert!(!updated.missing);
    assert_eq!(updated.copies, 1);
    assert_eq!(updated.path, path_str(&dup_b));
    assert_eq!(
        cat.playable(dup_id).expect("remaining copy playable"),
        dup_b
    );
}

#[test]
fn preserves_id_playlist_and_star_across_verified_move() {
    let ws = temp_workspace();
    let db_path = ws.path().join("catalog.db");
    let root = ws.path().join("music");
    let original = root.join("original.wav");
    let moved = root.join("nested").join("moved.wav");
    write_wav(&original, 33);

    let mut cat = Catalog::open(&db_path).expect("open catalog");
    let initial = cat
        .import(std::slice::from_ref(&root), |_| {})
        .expect("import");
    assert_eq!(initial.added, 1);

    let id = cat.library().expect("library").tracks[0].id;
    cat.favorite(id, true).expect("star track");
    cat.played(id).expect("record playback");
    let playlist_id = cat
        .playlist(None, "Keep Across Move")
        .expect("create playlist");
    cat.membership(playlist_id, id, true)
        .expect("add track to playlist");

    fs::create_dir_all(moved.parent().expect("moved parent")).expect("create moved parent");
    fs::rename(&original, &moved).expect("move track file");

    let rescan = cat.rescan(|_| {}).expect("rescan after move");
    assert_eq!(rescan.missing, 0);

    let lib = cat.library().expect("library after move");
    assert_eq!(lib.tracks.len(), 1);
    let track = &lib.tracks[0];
    assert_eq!(track.id, id);
    assert!(track.favorite);
    assert!(!track.missing);
    assert_eq!(track.copies, 1);
    assert_eq!(track.play_count, 1);
    assert!(track.last_played.is_some());
    assert_eq!(track.path, path_str(&moved));
    assert_eq!(track.title, "moved");
    assert_eq!(cat.search("MOVED.wav").unwrap(), vec![id]);
    assert!(cat.search("original.wav").unwrap().is_empty());
    assert_eq!((rescan.updated, rescan.duplicates), (1, 0));
    assert_eq!(cat.playable(id).expect("moved track playable"), moved);

    assert_eq!(lib.playlists.len(), 1);
    assert_eq!(lib.playlists[0].id, playlist_id);
    assert_eq!(lib.playlists[0].name, "Keep Across Move");
    assert_eq!(lib.playlists[0].items, vec![id]);
}

#[test]
fn tracks_missing_and_reconnected_files() {
    let ws = temp_workspace();
    let db_path = ws.path().join("catalog.db");
    let orig = ws.path().join("solo").join("track.wav");
    let parked = ws.path().join("parked").join("track.wav");
    write_wav(&orig, 44);

    let mut cat = Catalog::open(&db_path).expect("open catalog");
    cat.import(std::slice::from_ref(&orig), |_| {})
        .expect("import stand-alone");
    let id = cat.library().expect("library").tracks[0].id;
    cat.favorite(id, true).expect("star track");
    let playlist_id = cat.playlist(None, "Offline").expect("create playlist");
    cat.membership(playlist_id, id, true)
        .expect("add to playlist");

    fs::create_dir_all(parked.parent().expect("parked parent")).expect("create parked dir");
    fs::rename(&orig, &parked).expect("disconnect file");

    let missing_report = cat.rescan(|_| {}).expect("rescan while missing");
    assert_eq!(missing_report.missing, 1);

    let missing_track = cat.track(id).expect("missing track retained");
    assert!(missing_track.missing);
    assert_eq!(missing_track.copies, 0);
    assert!(missing_track.favorite);
    assert!(cat.playable(id).is_err());

    fs::rename(&parked, &orig).expect("reconnect file");
    let reconnected_report = cat.rescan(|_| {}).expect("rescan after reconnect");
    assert_eq!(reconnected_report.missing, 0);
    assert_eq!(reconnected_report.added, 0);
    assert_eq!(reconnected_report.updated, 1);

    let lib = cat.library().expect("library after reconnect");
    assert_eq!(lib.tracks.len(), 1);
    assert_eq!(lib.tracks[0].id, id);
    assert!(!lib.tracks[0].missing);
    assert_eq!(lib.tracks[0].copies, 1);
    assert!(lib.tracks[0].favorite);
    assert_eq!(lib.playlists[0].id, playlist_id);
    assert_eq!(lib.playlists[0].items, vec![id]);
    assert_eq!(cat.playable(id).expect("reconnected track playable"), orig);
}

#[test]
fn relink_rejects_mismatch_and_succeeds_for_exact_copy() {
    let ws = temp_workspace();
    let db_path = ws.path().join("catalog.db");
    let orig = ws.path().join("src").join("target.wav");
    let moved_target = ws.path().join("moved").join("target.wav");
    let different = ws.path().join("moved").join("other.wav");
    let non_audio = ws.path().join("moved").join("notes.txt");
    let nonexistent = ws.path().join("moved").join("absent.wav");

    write_wav(&orig, 55);
    write_wav(&different, 66);
    write_bytes(&non_audio, b"not audio");

    let mut cat = Catalog::open(&db_path).expect("open catalog");
    cat.import(std::slice::from_ref(&orig), |_| {})
        .expect("import target");
    let id = cat.library().expect("library").tracks[0].id;
    cat.favorite(id, true).expect("star track");
    let playlist_id = cat.playlist(None, "Relink").expect("create playlist");
    cat.membership(playlist_id, id, true).expect("add track");

    fs::create_dir_all(moved_target.parent().expect("moved parent")).expect("create moved dir");
    fs::rename(&orig, &moved_target).expect("move target");
    assert_eq!(cat.rescan(|_| {}).expect("rescan").missing, 1);

    let mismatch = cat.locate(id, &different);
    assert!(mismatch.is_err(), "different audio file must not relink");
    assert!(cat.locate(id, &non_audio).is_err());
    assert!(cat.locate(id, &nonexistent).is_err());

    let still_missing = cat.track(id).expect("track still present");
    assert!(still_missing.missing);
    assert_eq!(still_missing.copies, 0);
    assert_eq!(cat.library().expect("library").tracks.len(), 1);

    cat.locate(id, &moved_target)
        .expect("exact copy should relink successfully");

    let lib = cat.library().expect("library after relink");
    assert_eq!(lib.tracks.len(), 1);
    assert!(
        lib.roots.is_empty(),
        "locate must not add parent folder as root"
    );
    let relinked = &lib.tracks[0];
    assert_eq!(relinked.id, id);
    assert!(!relinked.missing);
    assert_eq!(relinked.copies, 1);
    assert!(relinked.favorite);
    assert_eq!(relinked.path, path_str(&moved_target));
    assert_eq!(cat.playable(id).expect("relinked playable"), moved_target);
    assert_eq!(lib.playlists[0].id, playlist_id);
    assert_eq!(lib.playlists[0].items, vec![id]);
}

#[test]
fn handles_missing_art_and_invalid_or_unsupported_files() {
    assert!(is_supported(Path::new("song.WAV")));
    assert!(is_supported(Path::new("song.flac")));
    assert!(!is_supported(Path::new("notes.txt")));
    assert!(!is_supported(Path::new("no_extension")));

    let ws = temp_workspace();
    let db_path = ws.path().join("catalog.db");
    let mixed = ws.path().join("mixed");
    let valid = mixed.join("valid.wav");
    let empty = mixed.join("empty.wav");
    let corrupt = mixed.join("corrupt.wav");
    let truncated = mixed.join("truncated.wav");
    let unsupported = mixed.join("notes.txt");

    write_wav(&valid, 77);
    write_bytes(&empty, &[]);
    write_bytes(&corrupt, b"not a valid riff wave file");
    write_bytes(&truncated, b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00");
    write_bytes(&unsupported, b"plain text");

    let mut cat = Catalog::open(&db_path).expect("open catalog");
    let dir_report = cat
        .import(std::slice::from_ref(&mixed), |_| {})
        .expect("import mixed dir");
    assert_eq!(dir_report.seen, 4);
    assert_eq!(dir_report.added, 1);
    assert_eq!(dir_report.skipped, 3);
    assert_eq!(dir_report.missing, 0);
    assert_eq!(dir_report.issues.len(), 3);

    let tracks = cat.library().expect("library").tracks;
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].path, path_str(&valid));
    assert!(tracks[0].artwork.is_none());
    assert!(cat.cover("missing-art-key").is_err());

    let explicit_bad = cat
        .import(
            &[
                unsupported,
                PathBuf::from("relative.wav"),
                ws.path().join("does-not-exist.wav"),
            ],
            |_| {},
        )
        .expect("import invalid explicit paths");
    assert_eq!(explicit_bad.seen, 0);
    assert_eq!(explicit_bad.added, 0);
    assert_eq!(explicit_bad.skipped, 3);
    assert_eq!(explicit_bad.issues.len(), 3);
}

#[test]
fn search_handles_mixed_case_and_literal_wildcards() {
    let ws = temp_workspace();
    let db_path = ws.path().join("catalog.db");
    let dir = ws.path().join("search");
    let copper = dir.join("Copper Lantern 100% Mix.wav");
    let signal_pct = dir.join("Signal_Test 50% Cut.wav");
    let signal_x = dir.join("SignalXTest Plain.wav");

    write_wav(&copper, 81);
    write_wav(&signal_pct, 82);
    write_wav(&signal_x, 83);

    let mut cat = Catalog::open(&db_path).expect("open catalog");
    let report = cat
        .import(std::slice::from_ref(&dir), |_| {})
        .expect("import search dir");
    assert_eq!(report.added, 3);

    let tracks = cat.library().expect("library").tracks;
    let copper_id = track_by_path(&tracks, &copper).id;
    let signal_pct_id = track_by_path(&tracks, &signal_pct).id;
    let signal_x_id = track_by_path(&tracks, &signal_x).id;

    let all: HashSet<i64> = cat
        .search("   ")
        .expect("empty search")
        .into_iter()
        .collect();
    assert_eq!(all, HashSet::from([copper_id, signal_pct_id, signal_x_id]));

    assert_eq!(
        cat.search("cOpPeR lAnTeRn").expect("mixed-case"),
        vec![copper_id]
    );
    assert_eq!(cat.search("100%").expect("literal 100%"), vec![copper_id]);

    let with_percent: HashSet<i64> = cat.search("%").expect("literal %").into_iter().collect();
    assert_eq!(with_percent, HashSet::from([copper_id, signal_pct_id]));

    assert_eq!(
        cat.search("Signal_Test").expect("literal underscore"),
        vec![signal_pct_id]
    );
    assert_eq!(
        cat.search("100% mix").expect("multi-token"),
        vec![copper_id]
    );
    assert!(cat
        .search("copper cut")
        .expect("non-matching token combo")
        .is_empty());
    assert!(cat
        .search("200%")
        .expect("missing percent literal")
        .is_empty());
}

#[test]
fn settings_and_catalog_persist_across_reopen() {
    let ws = temp_workspace();
    let db_path = ws.path().join("catalog.db");
    let track_file = ws.path().join("music").join("Persist.wav");
    write_wav(&track_file, 99);

    let initial = TestSettings {
        volume_pct: 40,
        shuffle: false,
        last_view: Some("albums".to_owned()),
    };
    let updated = TestSettings {
        volume_pct: 85,
        shuffle: true,
        last_view: None,
    };

    let (track_id, playlist_id) = {
        let mut cat = Catalog::open(&db_path).expect("open catalog");
        assert_eq!(cat.load::<TestSettings>("ui").expect("load absent"), None);
        cat.save("ui", &initial).expect("save initial settings");
        assert_eq!(
            cat.load::<TestSettings>("ui").expect("load initial"),
            Some(initial)
        );

        cat.save("ui", &updated).expect("overwrite settings");
        cat.import(&[ws.path().join("music")], |_| {})
            .expect("import");
        let id = cat.library().expect("library").tracks[0].id;
        cat.favorite(id, true).expect("star track");
        let pl = cat.playlist(None, "Saved").expect("create playlist");
        cat.membership(pl, id, true).expect("add to playlist");
        (id, pl)
    };

    let reopened = Catalog::open(&db_path).expect("reopen catalog");
    assert_eq!(
        reopened
            .load::<TestSettings>("ui")
            .expect("load persisted settings"),
        Some(updated)
    );
    assert_eq!(
        reopened
            .load::<TestSettings>("never_written")
            .expect("load unknown key"),
        None
    );

    let lib = reopened.library().expect("reopened library");
    assert_eq!(lib.roots, vec![path_str(&ws.path().join("music"))]);
    assert_eq!(lib.tracks.len(), 1);
    assert_eq!(lib.tracks[0].id, track_id);
    assert!(lib.tracks[0].favorite);
    assert_eq!(lib.playlists.len(), 1);
    assert_eq!(lib.playlists[0].id, playlist_id);
    assert_eq!(lib.playlists[0].name, "Saved");
    assert_eq!(lib.playlists[0].items, vec![track_id]);
}

#[test]
fn swapping_names_keeps_playlists_and_history_with_the_recording() {
    let ws = temp_workspace();
    let dir = ws.path().join("songs");
    let a = dir.join("a.wav");
    let b = dir.join("b.wav");
    let temp = dir.join("swap");
    write_wav(&a, 7);
    std::thread::sleep(std::time::Duration::from_millis(25));
    write_wav(&b, 21);
    let path = ws.path().join("library.db");
    let mut cat = Catalog::open(&path).unwrap();
    cat.import(&[dir], |_| {}).unwrap();
    let before = cat.library().unwrap();
    let a_id = track_by_path(&before.tracks, &a).id;
    let b_id = track_by_path(&before.tracks, &b).id;
    cat.played(a_id).unwrap();
    cat.favorite(a_id, true).unwrap();
    let mix = cat.playlist(None, "Mix").unwrap();
    cat.membership(mix, a_id, true).unwrap();
    cat.save("queue", &[b_id, a_id]).unwrap();
    fs::rename(&a, &temp).unwrap();
    fs::rename(&b, &a).unwrap();
    fs::rename(&temp, &b).unwrap();
    cat.rescan(|_| {}).unwrap();
    assert_eq!(cat.playable(a_id).unwrap(), b);
    assert_eq!(cat.playable(b_id).unwrap(), a);
    assert_eq!(cat.track(a_id).unwrap().play_count, 1);
    assert!(!cat.track(b_id).unwrap().favorite);
    assert!(cat.track(a_id).unwrap().favorite);
    let after = cat.library().unwrap();
    assert_eq!(after.tracks.len(), 2);
    assert_eq!(after.playlists[0].items, [a_id]);
    assert_eq!(
        cat.load::<Vec<i64>>("queue").unwrap().unwrap(),
        [b_id, a_id]
    );
}

#[test]
fn replacing_a_file_does_not_substitute_new_audio_for_existing_favorites() {
    let ws = temp_workspace();
    let file = ws.path().join("track.wav");
    write_wav(&file, 60);
    let mut cat = Catalog::open(&ws.path().join("library.db")).unwrap();
    cat.import(std::slice::from_ref(&file), |_| {}).unwrap();
    let id = cat.library().unwrap().tracks[0].id;
    cat.favorite(id, true).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(25));
    write_wav(&file, 52);
    assert!(cat.playable(id).is_err());
    cat.rescan(|_| {}).unwrap();
    assert!(cat.track(id).unwrap().missing);
    assert!(cat.track(id).unwrap().favorite);
    let snapshot = cat.library().unwrap();
    assert_eq!(snapshot.tracks.len(), 2);
    let live = snapshot.tracks.iter().find(|t| !t.missing).unwrap();
    assert_ne!(id, live.id);
    assert!(!live.favorite);
}

#[test]
fn a_disconnected_folder_does_not_erase_or_mark_its_contents_missing() {
    let ws = temp_workspace();
    let dir = ws.path().join("drive");
    let other = ws.path().join("unmounted");
    let song = dir.join("track.wav");
    write_wav(&song, 13);
    let mut cat = Catalog::open(&ws.path().join("library.db")).unwrap();
    cat.import(std::slice::from_ref(&dir), |_| {}).unwrap();
    let id = cat.library().unwrap().tracks[0].id;
    fs::rename(&dir, &other).unwrap();
    let report = cat.rescan(|_| {}).unwrap();
    assert!(report.skipped > 0);
    assert!(!cat.track(id).unwrap().missing);
    assert!(cat.playable(id).is_err());
    fs::rename(&other, &dir).unwrap();
    cat.rescan(|_| {}).unwrap();
    assert_eq!(cat.playable(id).unwrap(), song);
}

#[test]
#[ignore = "Optional local timing run that creates 3000 tiny WAVs"]
fn synthetic_collection_timings() {
    use std::time::Instant;
    let tmp = temp_workspace();
    let root = tmp.path().join("Studies");
    let mut db = Catalog::open(&tmp.path().join("perf.db")).unwrap();
    for i in 0..3000u16 {
        let item = root
            .join(format!("Disc-{:02}", i / 100))
            .join(format!("Trial-{i:04}.wav"));
        write_wav(&item, i);
    }
    let started = Instant::now();
    let first = db.import(&[root], |_| {}).unwrap();
    assert_eq!(first.added, 3000);
    println!("Initial import {:?}", started.elapsed());
    let started = Instant::now();
    let check = db.rescan(|_| {}).unwrap();
    assert_eq!(check.unchanged, 3000);
    println!("Rescan {:?}", started.elapsed());
    let started = Instant::now();
    assert_eq!(db.library().unwrap().tracks.len(), 3000);
    println!("Catalog read {:?}", started.elapsed());
    let mut queries = Vec::new();
    for i in 0..100 {
        let q = format!("trial {i:04}.wav");
        let then = Instant::now();
        assert_eq!(db.search(&q).unwrap().len(), 1);
        queries.push(then.elapsed());
    }
    queries.sort();
    println!("Search p50 {:?} p95 {:?}", queries[49], queries[94]);
}

#[test]
fn reject_parent_traversal_before_import() {
    let ws = temp_workspace();
    let inside = ws.path().join("child");
    fs::create_dir(&inside).unwrap();
    write_wav(&ws.path().join("Outside.wav"), 71);
    let mut db = Catalog::open(&ws.path().join("test.db")).unwrap();
    let report = db
        .import(&[inside.join("..").join("Outside.wav")], |_| {})
        .unwrap();
    assert_eq!((report.added, report.skipped), (0, 1));
}

#[test]
#[cfg(windows)]
fn reject_share_device_and_alternate_stream_without_opening_them() {
    let ws = temp_workspace();
    let mut db = Catalog::open(&ws.path().join("test.db")).unwrap();
    let rejected = [
        r"\\example.invalid\music\song.wav",
        r"\\?\C:\file.wav",
        r"C:\test.wav:stream.wav",
    ];
    let paths: Vec<_> = rejected.iter().map(PathBuf::from).collect();
    let report = db.import(&paths, |_| {}).unwrap();
    assert_eq!((report.added, report.skipped), (0, 3));
    assert!(db.roots().unwrap().is_empty())
}

#[test]
fn stopped_folder_keeps_existing_music_and_stops_discovery() {
    let tmp = temp_workspace();
    let root = tmp.path().join("moved");
    let existing = root.join("stay.wav");
    let bytes = write_wav(&existing, 40);
    let db_path = tmp.path().join("catalog.db");
    let mut db = Catalog::open(&db_path).unwrap();
    db.import(std::slice::from_ref(&root), |_| {}).unwrap();
    let id = db.library().unwrap().tracks[0].id;
    db.favorite(id, true).unwrap();
    assert!(db.stop_watching("not a registered folder").is_err());
    db.stop_watching(root.to_str().unwrap()).unwrap();
    drop(db);
    write_wav(&root.join("arrives.wav"), 41);
    let mut reopened = Catalog::open(&db_path).unwrap();
    let check = reopened.rescan(|_| {}).unwrap();
    assert_eq!((check.added, check.unchanged), (0, 1));
    assert!(reopened.roots().unwrap().is_empty());
    assert!(reopened.track(id).unwrap().favorite);
    assert_eq!(fs::read(existing).unwrap(), bytes);
}

#[test]
fn removing_recording_keeps_copies_on_disk_and_a_manual_import_can_restore_it() {
    let tmp = temp_workspace();
    let root = tmp.path().join("album");
    let a = root.join("one.wav");
    let b = root.join("two.wav");
    let bytes = write_wav(&a, 100);
    write_bytes(&b, &bytes);
    let db_path = tmp.path().join("catalog.db");
    let mut db = Catalog::open(&db_path).unwrap();
    db.import(&[root], |_| {}).unwrap();
    let id = db.library().unwrap().tracks[0].id;
    let list = db.playlist(None, "Songs").unwrap();
    db.membership(list, id, true).unwrap();
    db.forget(id).unwrap();
    assert!(db.forget(id).is_err());
    drop(db);
    let mut db = Catalog::open(&db_path).unwrap();
    assert_eq!(db.rescan(|_| {}).unwrap().added, 0);
    let snapshot = db.library().unwrap();
    assert!(snapshot.tracks.is_empty() && snapshot.playlists[0].items.is_empty());
    assert_eq!(fs::read(&a).unwrap(), bytes);
    assert_eq!(fs::read(b).unwrap(), bytes);
    assert_eq!(db.import(&[a], |_| {}).unwrap().added, 1);
    let snapshot = db.library().unwrap();
    assert_eq!(snapshot.tracks.len(), 1);
    assert_ne!(snapshot.tracks[0].id, id);
}

#[test]
fn importing_a_portable_parent_never_indexes_its_profile() {
    let tmp = temp_workspace();
    let parent = tmp.path().join("Collection");
    let profile = parent.join("BytePCM-data");
    write_wav(&profile.join("webview").join("private-cache.wav"), 30);
    write_wav(&parent.join("song.wav"), 11);
    let mut db = Catalog::open(&profile.join("library.sqlite3")).unwrap();
    db.exclude_tree(profile.clone());
    let report = db.import(&[parent], |_| {}).unwrap();
    assert_eq!((report.added, report.seen), (1, 1));
    assert_eq!(db.rescan(|_| {}).unwrap().seen, 1);
    assert_eq!(db.import(&[profile], |_| {}).unwrap().skipped, 1);
    assert_eq!(db.roots().unwrap().len(), 1);
}

#[test]
fn validate_profile_before_using_private_database_or_cache() {
    let tmp = temp_workspace();
    let profile = tmp.path().join("portable").join("BytePCM-data");
    bytepcm_catalog::prepare_profile(&profile).unwrap();
    assert!(profile.is_dir());
    let wrong = profile.join("webview");
    fs::write(&wrong, b"unrelated file").unwrap();
    assert!(bytepcm_catalog::prepare_profile(&profile).is_err());
    assert_eq!(fs::read(&wrong).unwrap(), b"unrelated file");
    let bad = tmp.path().join("broken");
    fs::create_dir_all(bad.join("library.sqlite3-wal")).unwrap();
    assert!(bytepcm_catalog::prepare_profile(&bad).is_err());
}

#[cfg(windows)]
#[test]
fn case_variants_do_not_bypass_private_directory_or_restore_removed_song() {
    let tmp = temp_workspace();
    let root = tmp.path().join("Studio");
    let private = root.join("BytePCM-data");
    let private_alias = root.join("bytepcm-DATA");
    assert!(bytepcm_catalog::within(
        &private_alias.join("cache"),
        &private
    ));
    assert!(!bytepcm_catalog::within(
        &root.join("BytePCM-data2"),
        &private
    ));
    assert!(
        bytepcm_catalog::prepare_profile(Path::new(r"\\example.invalid\BytePCM-data")).is_err()
    );
    write_wav(&private.join("covered.wav"), 21);
    write_wav(&root.join("Test.wav"), 25);
    let mut db = Catalog::open(&tmp.path().join("check.db")).unwrap();
    db.exclude_tree(private_alias);
    db.import(&[root], |_| {}).unwrap();
    let list = db.library().unwrap();
    assert_eq!(list.tracks.len(), 1);
    db.forget(list.tracks[0].id).unwrap();
    let before = tmp.path().join("Studio").join("Test.wav");
    let after = tmp.path().join("Studio").join("TEST.wav");
    fs::rename(before, after).unwrap();
    assert_eq!(db.rescan(|_| {}).unwrap().added, 0);
}

#[cfg(windows)]
fn alias(path: &Path) -> PathBuf {
    let slash = path_str(path).replace('\\', "/");
    let lower = PathBuf::from(slash.to_ascii_lowercase());
    if fs::canonicalize(&lower).ok() == fs::canonicalize(path).ok() {
        lower
    } else {
        // Case-sensitive Windows directories still accept forward slashes.
        PathBuf::from(slash)
    }
}

#[cfg(windows)]
#[test]
fn alternate_spellings_do_not_add_watches_or_phantom_copies() {
    let ws = temp_workspace();
    let folder = ws.path().join("Sounds");
    let first = folder.join("Input.wav");
    let bytes = write_wav(&first, 151);
    let stamp = file_mtime(&first);
    let mut db = Catalog::open(&ws.path().join("library.db")).unwrap();
    db.import(&[alias(&first)], |_| {}).unwrap();
    let id = db.library().unwrap().tracks[0].id;

    let report = db
        .import(&[alias(&folder), folder.clone(), first.clone()], |_| {})
        .unwrap();
    assert_eq!(
        (report.seen, report.duplicates, report.unchanged),
        (1, 0, 1)
    );
    assert_eq!(db.roots().unwrap().len(), 1);
    assert_eq!(db.track(id).unwrap().copies, 1);
    let copy = folder.join("Mirror.wav");
    write_bytes(&copy, &bytes);
    assert_eq!(db.rescan(|_| {}).unwrap().duplicates, 1);
    db.locate(id, &alias(&first)).unwrap();
    assert_eq!(db.track(id).unwrap().copies, 2);
    assert_eq!(db.candidates(id).unwrap().verified().count(), 2);
    assert_eq!(fs::read(&first).unwrap(), bytes);
    assert_eq!(file_mtime(&first), stamp);
}

#[cfg(windows)]
#[test]
fn rescan_merges_old_path_aliases_without_losing_the_recording() {
    let ws = temp_workspace();
    let file = ws.path().join("Library").join("A.wav");
    let folder = file.parent().unwrap();
    let bytes = write_wav(&file, 152);
    write_bytes(&folder.join("B.wav"), &bytes);
    let path = ws.path().join("old.db");
    let mut db = Catalog::open(&path).unwrap();
    db.import(&[folder.to_owned()], |_| {}).unwrap();
    let track = db.library().unwrap().tracks.remove(0);
    db.favorite(track.id, true).unwrap();
    let list = db.playlist(None, "Test playlist").unwrap();
    db.membership(list, track.id, true).unwrap();
    drop(db);

    // An older catalog stored the spelling supplied by the file picker.
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute(
        "INSERT INTO roots(path) VALUES(?)",
        [path_str(&alias(folder))],
    )
    .unwrap();
    assert_eq!(
        sql.execute(
            "UPDATE locations SET path=? WHERE path=?",
            [path_str(&alias(&file)), track.path.clone()]
        )
        .unwrap(),
        1
    );
    drop(sql);

    let mut db = Catalog::open(&path).unwrap();
    for _ in 0..2 {
        let report = db.rescan(|_| {}).unwrap();
        assert_eq!((report.seen, report.duplicates, report.missing), (2, 0, 0));
        assert_eq!(db.roots().unwrap().len(), 1);
        let current = db.track(track.id).unwrap();
        assert_eq!(current.copies, 2);
        assert!(current.favorite);
        assert_eq!(db.library().unwrap().playlists[0].items, vec![track.id]);
    }
    // New content at the same address must never replace the favorite.
    write_wav(&file, 153);
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000))
        .unwrap();
    db.rescan(|_| {}).unwrap();
    assert_eq!(db.track(track.id).unwrap().copies, 1);
    assert_eq!(fs::read(db.playable(track.id).unwrap()).unwrap(), bytes);
}

#[cfg(windows)]
#[test]
fn locating_a_returned_file_clears_the_old_missing_alias() {
    let ws = temp_workspace();
    let input = ws.path().join("Returned.wav");
    write_wav(&input, 154);
    let path = ws.path().join("locate.db");
    let mut db = Catalog::open(&path).unwrap();
    db.import(std::slice::from_ref(&input), |_| {}).unwrap();
    let id = db.library().unwrap().tracks[0].id;
    drop(db);
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute(
        "UPDATE locations SET path=?, missing=1",
        [path_str(&alias(&input))],
    )
    .unwrap();
    drop(sql);

    let mut db = Catalog::open(&path).unwrap();
    db.locate(id, &input).unwrap();
    assert_eq!(db.candidates(id).unwrap().verified().count(), 1);
    assert_eq!(db.track(id).unwrap().copies, 1);
    assert!(db.roots().unwrap().is_empty());
}

#[test]
fn overlapping_imports_attempt_unusable_files_only_once() {
    let ws = temp_workspace();
    let root = ws.path().join("Samples");
    let nested = root.join("Subfolder");
    let bad = nested.join("Empty.wav");
    write_bytes(&bad, &[]);
    let mut db = Catalog::open(&ws.path().join("import.db")).unwrap();
    let report = db.import(&[root, nested, bad], |_| {}).unwrap();
    assert_eq!(
        (report.seen, report.skipped, report.issues.len()),
        (1, 1, 1)
    );
    let again = db.rescan(|_| {}).unwrap();
    assert_eq!((again.seen, again.skipped), (1, 1));
}

#[cfg(windows)]
#[test]
fn unsupported_aliases_only_report_one_skipped_file() {
    let ws = temp_workspace();
    let file = ws.path().join("Notes.txt");
    write_bytes(&file, b"Test");
    let mut db = Catalog::open(&ws.path().join("drop.db")).unwrap();
    let report = db.import(&[alias(&file), file], |_| {}).unwrap();
    assert_eq!(
        (report.seen, report.skipped, report.issues.len()),
        (0, 1, 1)
    );
}

//! The test-only command is compiled out of ordinary builds. The WebView is hidden by default.
//! Run once on a fresh test profile, then again on the same profile to test persistence.
use super::*;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

static PASSED: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn exercise(app: AppHandle, phase: String) -> Result<&'static str> {
    if let Some(action) = phase.strip_prefix("thumbnail-") {
        if std::env::var_os("BYTEPCM_TEST_TASKBAR").is_none() {
            return Ok("off");
        }
        return taskbar::exercise(action);
    }
    println!("WebView test: {phase}");
    // Use private copies, even if the contributor is running two profiles
    // against a single folder of tones. Never write to the fixture source.
    let dest = data().with_file_name("bytepcm-test-recordings");
    let from =
        PathBuf::from(std::env::var_os("BYTEPCM_FIXTURES").ok_or("Missing synthetic audio")?);
    if phase == "import" {
        std::fs::create_dir(&dest).map_err(|_| "Use a fresh test profile.")?;
        let disc = dest.join("Second disc");
        std::fs::create_dir(&disc).map_err(|e| e.to_string())?;
        for name in [
            "Study.mp3",
            "Study.flac",
            "Study.ogg",
            "Study.m4a",
            "Study.alac.m4a",
            "Study.wav",
        ] {
            let dir = if name == "Study.flac" { &disc } else { &dest };
            std::fs::copy(from.join(name), dir.join(name)).map_err(|e| e.to_string())?;
        }
        std::fs::write(
            disc.join("Study.lrc"),
            "[00:00.00]First light\n[00:01.50]Copper sky\n[00:03.00]Last light\n",
        )
        .map_err(|e| e.to_string())?;
        app.state::<Indexer>().request(Request::Add(vec![dest]))?;
    } else if phase == "incoming" {
        let dest = dest.join("New arrivals");
        std::fs::create_dir(&dest).map_err(|e| e.to_string())?;
        std::fs::copy(from.join("Study.aac"), dest.join("Study.aac")).map_err(|e| e.to_string())?;
    } else if phase == "rename" {
        let dest = dest.join("New arrivals");
        std::fs::rename(dest.join("Study.aac"), dest.join("River.aac"))
            .map_err(|e| e.to_string())?;
    } else if phase == "restore" {
        let dest = dest.join("New arrivals");
        std::fs::rename(dest.join("River.aac"), dest.join("Study.aac"))
            .map_err(|e| e.to_string())?;
    } else if phase == "finish" || phase.starts_with("fail") {
        if phase == "finish" {
            PASSED.store(true, Ordering::Relaxed)
        }
        if let Some(w) = app.get_webview_window("main") {
            w.close().map_err(|e| e.to_string())?;
        }
    }
    Ok("ok")
}
pub(super) fn data() -> PathBuf {
    let p = PathBuf::from(
        std::env::var_os("BYTEPCM_TEST_PROFILE")
            .expect("Set BYTEPCM_TEST_PROFILE to a dedicated test folder"),
    );
    assert!(p.is_absolute() && p.ends_with("bytepcm-test-profile"));
    p
}
pub(super) fn timeout(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(46));
        println!("Timed out waiting for desktop assertions");
        app.exit(1);
    });
}
#[test]
#[ignore = "Uses WebView2, synthetic WAVs and a dedicated test data directory"]
fn windows_webview_checks() {
    let folder = PathBuf::from(std::env::var_os("BYTEPCM_FIXTURES").expect("Set BYTEPCM_FIXTURES"));
    assert!(folder.join("Study.mp3").is_file());
    let _ = data();
    super::main();
    assert!(
        PASSED.load(Ordering::Relaxed),
        "UI test did not reach the final assertion"
    );
}

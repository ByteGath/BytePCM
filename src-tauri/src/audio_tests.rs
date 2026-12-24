//! Opt-in audio device tests. See docs/TESTING.md.
use super::audio::Output;
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "Requires a sound output device and generated fixtures"]
fn play_pause_seek_silent_fixtures() {
    let folder =
        PathBuf::from(std::env::var_os("BYTEPCM_FIXTURES").expect("Generate fixtures first"));
    let executor = thread::spawn(move || {
        #[cfg(windows)]
        let _guard = super::native_aac::on_audio_thread().unwrap();
        let mut sink = Output::new();
        let mut errors = Vec::new();
        for ext in ["mp3", "flac", "wav", "ogg", "alac.m4a", "m4a", "aac"] {
            let path = folder.join(format!("Study.{ext}"));
            println!("Testing {ext}");
            let probe = bytepcm_media::probe(&path);
            match &probe {
                Ok(info) => {
                    println!(
                        "{} ms, tagged={}, artwork={}",
                        info.duration_ms,
                        info.title.is_some(),
                        info.artwork.is_some()
                    );
                    if !(3200..4900).contains(&info.duration_ms) {
                        errors.push(format!("{ext} duration"))
                    }
                    if matches!(ext, "mp3" | "flac" | "m4a") && info.artwork.is_none() {
                        errors.push(format!("{ext} artwork"))
                    }
                }
                Err(e) => errors.push(format!("{ext} metadata: {e}")),
            }
            if ext == "mp3" {
                let lines = bytepcm_media::lyrics(&path).unwrap_or_default();
                if !lines.iter().any(|l| l.text.contains("silver")) {
                    errors.push("embedded lyrics".to_owned());
                }
            }
            let mut check = || -> Result<(), String> {
                sink.open(&path, 0.0, &|| false)?;
                sink.volume(0.0)?;
                sink.play()?;
                let started = Instant::now();
                while sink.position() < 150 && started.elapsed() < Duration::from_secs(4) {
                    if sink.finished()? {
                        return Err("ended too soon".into());
                    }
                    thread::sleep(Duration::from_millis(40));
                }
                sink.pause()?;
                thread::sleep(Duration::from_millis(130));
                let paused = sink.position();
                if paused < 100 {
                    return Err("playback did not advance".into());
                }
                thread::sleep(Duration::from_millis(180));
                if paused.abs_diff(sink.position()) > 100 {
                    return Err("pause did not hold".into());
                }
                sink.seek(2800)?;
                sink.play()?;
                thread::sleep(Duration::from_millis(260));
                let pos = sink.position();
                println!("paused at {paused}, seek advanced to {pos}");
                if pos < 2400 {
                    return Err(format!("seek landed at {pos}"));
                }
                let started = Instant::now();
                while !sink.finished()? {
                    if started.elapsed() > Duration::from_secs(5) {
                        return Err("no end event".into());
                    }
                    thread::sleep(Duration::from_millis(80));
                }
                Ok(())
            };
            if let Err(e) = check() {
                errors.push(format!("{ext}: {e}"))
            }
            sink.close();
        }
        assert!(errors.is_empty(), "{errors:?}");
    });
    executor.join().unwrap();
}

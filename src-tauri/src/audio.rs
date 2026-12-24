//! The UI never handles a path or a decoder. Keep the output device on the
//! playback thread and reuse it across tracks.
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::{
    fs::File,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

#[cfg(windows)]
use crate::native_aac::AacPlayer;

pub struct Output {
    stream: Option<MixerDeviceSink>,
    lost: Arc<AtomicBool>,
    current: Option<Voice>,
}
enum Voice {
    Native(Player),
    #[cfg(windows)]
    Aac(AacPlayer),
}
type Result<T> = std::result::Result<T, String>;

impl Output {
    pub fn new() -> Self {
        Self {
            stream: None,
            lost: Arc::new(AtomicBool::new(false)),
            current: None,
        }
    }
    pub fn loaded(&self) -> bool {
        self.current.is_some()
    }
    pub fn close(&mut self) {
        self.current = None
    }
    pub fn open(
        &mut self,
        path: &Path,
        volume: f32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<u64>> {
        self.close();
        if cancelled() {
            return Err("Cancelled".into());
        }
        if self.lost.load(Ordering::Acquire) {
            self.stream = None;
        }
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let file = File::open(path).map_err(|_| {
            "File unavailable. Check the drive or locate the recording.".to_string()
        })?;
        let source = Decoder::try_from(file);
        #[cfg(windows)]
        if ext == "aac" || (ext == "m4a" && source.is_err()) {
            self.current = Some(Voice::Aac(AacPlayer::open(path, volume, cancelled)?));
            return Ok(None);
        }
        let source = source.map_err(|_| {
            format!(
                "Cannot play this {ext} stream. The file may be damaged or its codec unsupported."
            )
        })?;
        let duration = source.total_duration().map(|d| d.as_millis() as u64);
        if self.stream.is_none() {
            self.lost = Arc::new(AtomicBool::new(false));
            let lost = self.lost.clone();
            let mut stream = DeviceSinkBuilder::from_default_device()
                .and_then(|b| {
                    b.with_error_callback(move |_| lost.store(true, Ordering::Release))
                        .open_sink_or_fallback()
                })
                .map_err(|_| {
                    "No audio output is available. Connect an output device and try again."
                        .to_string()
                })?;
            stream.log_on_drop(false);
            self.stream = Some(stream);
        }
        let player = Player::connect_new(self.stream.as_ref().unwrap().mixer());
        player.pause();
        player.set_volume(volume);
        player.append(source);
        self.current = Some(Voice::Native(player));
        Ok(duration)
    }
    fn ensure_device(&self) -> Result<()> {
        if matches!(self.current, Some(Voice::Native(_))) && self.lost.load(Ordering::Acquire) {
            Err("Audio output changed or was disconnected. Press play to reconnect.".into())
        } else {
            Ok(())
        }
    }
    pub fn play(&self) -> Result<()> {
        self.ensure_device()?;
        match self.current.as_ref() {
            Some(Voice::Native(p)) => {
                p.play();
                Ok(())
            }
            #[cfg(windows)]
            Some(Voice::Aac(p)) => p.play(),
            None => Err("Choose a track to play.".into()),
        }
    }
    pub fn pause(&self) -> Result<()> {
        match self.current.as_ref() {
            Some(Voice::Native(p)) => {
                p.pause();
                Ok(())
            }
            #[cfg(windows)]
            Some(Voice::Aac(p)) => p.pause(),
            None => Ok(()),
        }
    }
    pub fn volume(&self, v: f32) -> Result<()> {
        match self.current.as_ref() {
            Some(Voice::Native(p)) => {
                p.set_volume(v);
                Ok(())
            }
            #[cfg(windows)]
            Some(Voice::Aac(p)) => p.set_volume(v),
            None => Ok(()),
        }
    }
    pub fn seek(&self, ms: u64) -> Result<()> {
        self.ensure_device()?;
        match self.current.as_ref() {
            Some(Voice::Native(p)) => p.try_seek(Duration::from_millis(ms)).map_err(|_| {
                "This recording doesn't support seeking at that position.".to_string()
            }),
            #[cfg(windows)]
            Some(Voice::Aac(p)) => p.seek(ms),
            None => Ok(()),
        }
    }
    pub fn position(&self) -> u64 {
        match self.current.as_ref() {
            Some(Voice::Native(p)) => p.get_pos().as_millis() as u64,
            #[cfg(windows)]
            Some(Voice::Aac(p)) => p.position(),
            None => 0,
        }
    }
    pub fn finished(&self) -> Result<bool> {
        self.ensure_device()?;
        match self.current.as_ref() {
            Some(Voice::Native(p)) => Ok(p.empty()),
            #[cfg(windows)]
            Some(Voice::Aac(p)) => p.finished(),
            None => Ok(false),
        }
    }
}

//! All actions, including OS media keys, pass through this single-owner worker.
//! The scan and the audio callback never need to lock each other.
use crate::audio::Output;
use bytepcm_catalog::{Candidates, Catalog, Result, Track};
use bytepcm_play_order::Queue;
use serde::{Deserialize, Serialize};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

const SESSION: &str = "session-v1";
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    queue: Queue,
    volume: f32,
    position_ms: u64,
    duration_ms: u64,
    #[serde(default, skip_deserializing)]
    playing: bool,
    #[serde(default, skip_deserializing)]
    loading: bool,
    #[serde(default, skip_deserializing)]
    media_keys: bool,
}
enum VoiceEnd {
    Interrupted,
    Stopped,
}

impl Session {
    fn end_voice(&mut self, reason: VoiceEnd) {
        self.playing = false;
        self.loading = false;
        // On a failed open or a lost device the last reported position is
        // still valid. Only Stop or a new selection should rewind the track.
        if matches!(reason, VoiceEnd::Stopped) {
            self.position_ms = 0;
        }
    }

    fn recover(&mut self, ids: &std::collections::HashSet<i64>) {
        let before = self.queue.current();
        self.queue.retain_valid(ids);
        if before.is_none() || before != self.queue.current() {
            self.position_ms = 0;
            self.duration_ms = 0;
        }
    }
}
impl Default for Session {
    fn default() -> Self {
        Self {
            queue: Queue::default(),
            volume: 0.65,
            position_ms: 0,
            duration_ms: 0,
            playing: false,
            loading: false,
            media_keys: false,
        }
    }
}
#[derive(Clone, Serialize)]
struct Position {
    id: Option<i64>,
    position_ms: u64,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Control {
    Replace { ids: Vec<i64>, index: usize },
    Append { ids: Vec<i64> },
    PlayNext { ids: Vec<i64> },
    Jump { index: usize },
    Remove { index: usize },
    Move { from: usize, to: usize },
    Clear,
    Next,
    Previous,
    Toggle,
    Play,
    Pause,
    Stop,
    Shuffle,
    Repeat,
    Seek { ms: u64 },
    Adjust { delta: i64 },
    Volume { level: f32 },
    Reconcile,
}
// Opening a disk or initializing the Windows decoder can stall. Never wait
// for that on the command thread. Only the most recent request can start.
struct Load {
    generation: u64,
    candidates: Candidates,
    volume: f32,
    output: Output,
}
type Opened = Result<(Output, Option<u64>)>;
fn loader(to: Sender<Message>, generation: Arc<AtomicU64>) -> Result<Sender<Load>> {
    let (sender, queue) = mpsc::channel::<Load>();
    thread::Builder::new()
        .name("bytepcm-open".into())
        .spawn(move || open_loop(queue, to, generation))
        .map_err(|e| e.to_string())?;
    Ok(sender)
}

fn open_loop(queue: mpsc::Receiver<Load>, to: Sender<Message>, generation: Arc<AtomicU64>) {
    #[cfg(windows)]
    let _runtime = crate::native_aac::on_audio_thread();
    for request in queue {
        let id = request.generation;
        let cancelled = || generation.load(Ordering::Acquire) != id;
        if cancelled() {
            continue;
        }
        let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut output = request.output;
            let mut error =
                "File unavailable or changed. Reconnect its drive, rescan or locate an exact copy."
                    .to_string();
            for file in request.candidates.verified() {
                if cancelled() {
                    break;
                }
                match output.open(&file, request.volume, &cancelled) {
                    Ok(duration) => return Ok((output, duration)),
                    Err(e) => error = e,
                }
            }
            Err(error)
        }))
        .unwrap_or_else(|_| Err("The audio decoder rejected this file.".into()));
        if !cancelled() && to.send(Message::Loaded(id, Box::new(loaded))).is_err() {
            break;
        }
    }
}

enum Message {
    Loaded(u64, Box<Opened>),
    Control(Control),
    Shutdown(mpsc::SyncSender<()>),
}
pub struct Transport {
    sender: Sender<Message>,
    snapshot: Arc<Mutex<Session>>,
}
impl Transport {
    #[cfg(windows)]
    pub(super) fn taskbar_mode(&self) -> crate::taskbar::Mode {
        use crate::taskbar::Mode;
        self.snapshot.lock().map_or(Mode::Empty, |s| {
            Mode::from_session(s.queue.current().is_some(), s.playing, s.loading)
        })
    }

    pub fn snapshot(&self) -> Result<Session> {
        self.snapshot
            .lock()
            .map(|x| x.clone())
            .map_err(|_| "Player is unavailable.".into())
    }
    pub fn send(&self, c: Control) -> Result<()> {
        self.sender
            .send(Message::Control(c))
            .map_err(|_| "Audio service is unavailable. Restart BytePCM.".into())
    }
    pub fn shutdown(&self) {
        let (tx, rx) = mpsc::sync_channel(1);
        if self.sender.send(Message::Shutdown(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_millis(1500));
        }
    }
    pub fn start(app: AppHandle, db: Catalog, hwnd: Option<usize>) -> Result<Self> {
        let mut session: Session = db.load(SESSION).ok().flatten().unwrap_or_default();
        session.volume = db
            .load::<f32>("volume")
            .ok()
            .flatten()
            .unwrap_or(session.volume)
            .clamp(0., 1.);
        session.recover(&db.ids()?);
        let state = Arc::new(Mutex::new(session.clone()));
        let snapshot = state.clone();
        let (sender, rx) = mpsc::channel();
        let controls = sender.clone();
        let generation = Arc::new(AtomicU64::new(0));
        let opener = loader(sender.clone(), generation.clone())?;
        thread::Builder::new()
            .name("bytepcm-playback".into())
            .spawn(move || {
                #[cfg(windows)]
                let _runtime = crate::native_aac::on_audio_thread();
                let keys = attach_keys(hwnd, controls);
                session.media_keys = keys.is_some();
                let mut worker = Worker {
                    session,
                    generation,
                    opener,
                    output: Output::new(),
                    db,
                    keys,
                    app,
                    state,
                };
                let mut last_save = Instant::now();
                let mut last_tick = Instant::now();
                worker.publish(false);
                loop {
                    match rx.recv_timeout(Duration::from_millis(160)) {
                        Ok(Message::Loaded(epoch, result)) => {
                            if worker.generation.load(Ordering::Acquire) != epoch {
                                continue;
                            }
                            worker.session.loading = false;
                            if let Err(e) = worker.loaded(*result) {
                                worker.release(VoiceEnd::Interrupted);
                                worker.report(e)
                            }
                            worker.publish(true);
                            last_save = Instant::now();
                        }
                        Ok(Message::Control(cmd)) => {
                            let volume = matches!(cmd, Control::Volume { .. });
                            let result = worker.execute(cmd);
                            if let Err(e) = result {
                                worker.report(e)
                            }
                            if volume {
                                let level = worker.session.volume;
                                if let Ok(mut shared) = worker.state.lock() {
                                    shared.volume = level
                                }
                                let _ = worker.app.emit("volume-level", level);
                                if let Err(e) = worker.db.save("volume", &level) {
                                    worker.report(e)
                                }
                            } else {
                                worker.publish(true);
                                last_save = Instant::now();
                            }
                        }
                        Ok(Message::Shutdown(ack)) => {
                            worker.generation.fetch_add(1, Ordering::AcqRel);
                            // A disconnect can arrive between the last tick and shutdown.
                            if worker.session.playing && worker.output.finished().is_ok() {
                                worker.session.position_ms = worker.output.position();
                            }
                            worker.persist();
                            worker.output.close();
                            let _ = ack.send(());
                            break;
                        }
                        Err(RecvTimeoutError::Disconnected) => {
                            worker.persist();
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    if worker.session.playing && last_tick.elapsed() >= Duration::from_millis(150) {
                        last_tick = Instant::now();
                        match worker.output.finished() {
                            Ok(false) => {
                                worker.session.position_ms = worker.output.position();
                                if let Ok(mut shared) = worker.state.lock() {
                                    shared.position_ms = worker.session.position_ms;
                                }
                                let _ = worker.app.emit(
                                    "position",
                                    Position {
                                        id: worker.session.queue.current(),
                                        position_ms: worker.session.position_ms,
                                    },
                                );
                                if last_save.elapsed() >= Duration::from_secs(5) {
                                    worker.persist();
                                    last_save = Instant::now();
                                }
                            }
                            flag => {
                                if let Err(e) = flag {
                                    worker.report(e);
                                    worker.release(VoiceEnd::Interrupted);
                                } else if let Err(e) = worker.next(true) {
                                    worker.report(e)
                                }
                                worker.publish(true)
                            }
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { sender, snapshot })
    }
}
fn attach_keys(hwnd: Option<usize>, sender: Sender<Message>) -> Option<MediaControls> {
    #[cfg(windows)]
    hwnd?;
    let mut c = MediaControls::new(PlatformConfig {
        display_name: "BytePCM",
        dbus_name: "BytePCM",
        hwnd: hwnd.map(|v| v as *mut _),
    })
    .ok()?;
    c.attach(move |e| {
        use MediaControlEvent as M;
        let cmd = match e {
            M::Play => Control::Play,
            M::Pause => Control::Pause,
            M::Toggle => Control::Toggle,
            M::Previous => Control::Previous,
            M::Next => Control::Next,
            M::Stop => Control::Stop,
            M::SetPosition(p) => Control::Seek {
                ms: p.0.as_millis() as u64,
            },
            M::SetVolume(level) => Control::Volume {
                level: level as f32,
            },
            M::SeekBy(d, a) => Control::Adjust {
                delta: adjustment(d, a),
            },
            M::Seek(d) => Control::Adjust {
                delta: adjustment(d, Duration::from_secs(10)),
            },
            _ => return,
        };
        let _ = sender.send(Message::Control(cmd));
    })
    .ok()?;
    Some(c)
}
fn adjustment(d: SeekDirection, a: Duration) -> i64 {
    let ms = a.as_millis().min(i64::MAX as u128) as i64;
    match d {
        SeekDirection::Forward => ms,
        SeekDirection::Backward => -ms,
    }
}
struct Worker {
    opener: Sender<Load>,
    generation: Arc<AtomicU64>,
    session: Session,
    output: Output,
    db: Catalog,
    keys: Option<MediaControls>,
    app: AppHandle,
    state: Arc<Mutex<Session>>,
}
impl Worker {
    fn report(&self, msg: String) {
        let _ = self.app.emit("player-error", msg);
    }
    fn persist(&self) {
        if let Err(e) = self.db.save(SESSION, &self.session) {
            self.report(e)
        }
    }
    fn publish(&mut self, save: bool) {
        if save {
            self.persist()
        }
        if let Ok(mut x) = self.state.lock() {
            x.clone_from(&self.session)
        }
        if let Some(c) = &mut self.keys {
            let current = self
                .session
                .queue
                .current()
                .filter(|_| self.output.loaded())
                .and_then(|id| self.db.track(id).ok());
            let status = if let Some(track) = current {
                let _ = c.set_metadata(MediaMetadata {
                    title: Some(&track.title),
                    artist: Some(&track.artist),
                    album: Some(&track.album),
                    duration: Some(Duration::from_millis(self.session.duration_ms)),
                    cover_url: None,
                });
                let progress = Some(MediaPosition(Duration::from_millis(
                    self.session.position_ms,
                )));
                if self.session.playing {
                    MediaPlayback::Playing { progress }
                } else {
                    MediaPlayback::Paused { progress }
                }
            } else {
                MediaPlayback::Stopped
            };
            let _ = c.set_playback(status);
        }
        #[cfg(windows)]
        let _ = self.app.run_on_main_thread(crate::taskbar::refresh);
        let _ = self.app.emit("session", &self.session);
    }
    fn release(&mut self, reason: VoiceEnd) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.output.close();
        self.session.end_voice(reason);
    }
    fn stop(&mut self) {
        self.release(VoiceEnd::Stopped);
    }
    fn select(&mut self) -> Result<Track> {
        let track = self.db.track(
            self.session
                .queue
                .current()
                .ok_or("Select a track to play.")?,
        )?;
        self.session.duration_ms = track.duration_ms;
        Ok(track)
    }
    fn play(&mut self) -> Result<()> {
        if self.session.loading {
            return Ok(());
        }
        if self.output.loaded() {
            if let Err(e) = self.output.play() {
                self.release(VoiceEnd::Interrupted);
                return Err(e);
            }
            self.session.playing = true;
            return Ok(());
        }
        let track = self.select()?;
        let candidates = self.db.candidates(track.id)?;
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let output = std::mem::replace(&mut self.output, Output::new());
        self.opener
            .send(Load {
                generation,
                output,
                candidates,
                volume: self.session.volume,
            })
            .map_err(|_| "The decoder is unavailable. Restart BytePCM.".to_string())?;
        self.session.loading = true;
        Ok(())
    }
    fn loaded(&mut self, loaded: Opened) -> Result<()> {
        let (output, duration) = loaded?;
        let id = self
            .session
            .queue
            .current()
            .ok_or("No recording selected.")?;
        self.output = output;
        self.output.volume(self.session.volume)?;
        if let Some(n) = duration.filter(|n| *n > 0) {
            self.session.duration_ms = n
        }
        let pos = self.session.position_ms;
        let restart = pos > 0 && self.output.seek(pos).is_err();
        self.output.play()?;
        // An unseekable stream starts from zero only if playback succeeded.
        if restart {
            self.session.position_ms = 0;
        }
        self.session.playing = true;
        let _ = self.db.played(id);
        let _ = self.app.emit("started", id);
        Ok(())
    }
    fn next(&mut self, natural: bool) -> Result<()> {
        self.stop();
        if self.session.queue.advance(natural).is_some() {
            self.play()
        } else {
            Ok(())
        }
    }
    fn seek(&mut self, ms: u64) -> Result<()> {
        if self.session.queue.current().is_none() {
            return Ok(());
        }
        let pos = ms.min(self.session.duration_ms.saturating_sub(1));
        self.output.seek(pos)?;
        self.session.position_ms = pos;
        Ok(())
    }
    fn valid_ids(&self, ids: Vec<i64>) -> Result<Vec<i64>> {
        if ids.is_empty() {
            return Err("Choose music first.".into());
        }
        let valid = self.db.ids()?;
        if ids.iter().any(|i| !valid.contains(i)) {
            return Err("The library changed. Select the tracks again.".into());
        }
        Ok(ids)
    }
    fn execute(&mut self, c: Control) -> Result<()> {
        use Control::*;
        let immediate = matches!(&c, PlayNext { .. });
        match c {
            Replace { ids, index } => {
                let ids = self.valid_ids(ids)?;
                if index >= ids.len() {
                    return Err("Track selection out of range.".into());
                }
                self.stop();
                self.session.queue.replace(ids, index);
                self.play()?;
            }
            Append { ids } | PlayNext { ids } => {
                let ids = self.valid_ids(ids)?;
                if self.session.queue.items.is_empty() {
                    self.session.queue.replace(ids, 0);
                    self.select()?;
                } else if immediate {
                    self.session.queue.play_next(ids)
                } else {
                    self.session.queue.append(ids)
                }
            }
            Jump { index } => {
                if self.session.queue.jump(index) {
                    self.stop();
                    self.play()?;
                }
            }
            Move { from, to } => {
                self.session.queue.move_item(from, to);
            }
            Remove { index } => {
                let selected = self.session.queue.index == Some(index);
                if self.session.queue.remove_at(index) && selected {
                    let was = self.session.playing;
                    self.stop();
                    if self.session.queue.current().is_some() {
                        self.select()?;
                        if was {
                            self.play()?;
                        }
                    } else {
                        self.session.duration_ms = 0;
                    }
                }
            }
            Reconcile => {
                let was = self.session.queue.current();
                self.session.queue.retain_valid(&self.db.ids()?);
                if self.session.queue.current() != was {
                    self.stop();
                    self.session.duration_ms = 0;
                }
                if self.session.queue.current().is_some() && !self.output.loaded() {
                    self.select()?;
                }
            }
            Clear => {
                self.stop();
                self.session.queue.clear();
                self.session.duration_ms = 0;
            }
            Next => self.next(false)?,
            Previous => {
                if self.session.position_ms >= 3000 {
                    self.seek(0)?
                } else {
                    self.stop();
                    self.session.queue.previous();
                    if self.session.queue.current().is_some() {
                        self.play()?
                    }
                }
            }
            Toggle => self.execute(if self.session.playing || self.session.loading {
                Pause
            } else {
                Play
            })?,
            Play => self.play()?,
            Pause => {
                if self.session.loading {
                    self.generation.fetch_add(1, Ordering::AcqRel);
                    self.session.loading = false;
                }
                if self.session.playing {
                    if let Err(e) = self.output.finished().and_then(|_| self.output.pause()) {
                        self.release(VoiceEnd::Interrupted);
                        return Err(e);
                    }
                    self.session.position_ms = self.output.position();
                    self.session.playing = false;
                }
            }
            Stop => self.stop(),
            Seek { ms } => self.seek(ms)?,
            Adjust { delta } => self.seek(self.session.position_ms.saturating_add_signed(delta))?,
            Shuffle => self.session.queue.set_shuffle(!self.session.queue.shuffle),
            Repeat => self.session.queue.cycle_repeat(),
            Volume { level } => {
                if !level.is_finite() {
                    return Err("Invalid volume.".into());
                }
                self.session.volume = level.clamp(0., 1.);
                self.output.volume(self.session.volume)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_interruption_keeps_progress_across_restart_but_stop_rewinds() {
        for (loading, playing) in [(true, false), (false, true), (false, false)] {
            let mut session = Session {
                loading,
                playing,
                position_ms: 43_000,
                duration_ms: 120_000,
                ..Default::default()
            };
            session.queue.replace(vec![7, 8], 0);
            session.end_voice(VoiceEnd::Interrupted);
            assert!(!session.playing && !session.loading);

            let json = serde_json::to_string(&session).unwrap();
            let mut restored: Session = serde_json::from_str(&json).unwrap();
            restored.recover(&[7, 8].into_iter().collect());
            assert_eq!(restored.queue.current(), Some(7));
            assert_eq!(
                (restored.position_ms, restored.duration_ms),
                (43_000, 120_000)
            );

            restored.end_voice(VoiceEnd::Stopped);
            assert_eq!(restored.position_ms, 0);
            assert_eq!(restored.queue.current(), Some(7));
        }
    }

    #[test]
    fn reopening_never_seeks_an_unrelated_item() {
        let mut s = Session {
            position_ms: 55_000,
            duration_ms: 65_000,
            ..Default::default()
        };
        s.queue.replace(vec![4, 6, 9], 1);
        s.recover(&[6, 9].into_iter().collect());
        assert_eq!((s.queue.current(), s.position_ms), (Some(6), 55_000));
        s.recover(&[9].into_iter().collect());
        assert_eq!((s.position_ms, s.duration_ms), (0, 0));
        s.recover(&Default::default());
        assert_eq!(s.queue.current(), None);
    }
}

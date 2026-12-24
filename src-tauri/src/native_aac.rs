use std::cell::Cell;
use std::ffi::OsString;
use std::marker::PhantomData;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::core::{Error as WinError, IInspectable, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{
    IMediaPlaybackSource, MediaPlaybackSession, MediaPlaybackState, MediaPlayer,
    MediaPlayerAudioCategory, MediaPlayerError, MediaPlayerFailedEventArgs,
};
use windows::Storage::StorageFile;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

/// WinRT/COM HRESULT returned when a thread is already initialized in a different apartment mode.
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;
/// WinRT/COM HRESULT returned when COM/WinRT has not been initialized on the calling thread.
const CO_E_NOTINITIALIZED: i32 = 0x8004_01F0u32 as i32;
/// Number of 100-nanosecond `Windows::Foundation::TimeSpan` ticks in one millisecond.
const TICKS_PER_MS: u64 = 10_000;
/// Combined budget for storage access and media initialization.
const OPEN_TIMEOUT: Duration = Duration::from_secs(8);
/// Grace window for ignoring a stale `MediaEnded` that raced with a seek away from the end.
const SEEK_END_RACE_WINDOW: Duration = Duration::from_millis(500);
/// Tolerance near the end of the track where `MediaEnded` is treated as genuine even during a seek.
const END_TOLERANCE_MS: u64 = 500;

#[derive(Clone, Copy)]
struct ThreadWinRtState {
    depth: usize,
    owns_init: bool,
}

thread_local! {
    static THREAD_WINRT: Cell<ThreadWinRtState> = const { Cell::new(ThreadWinRtState {
        depth: 0,
        owns_init: false,
    }) };
}

/// Thread-affine guard keeping WinRT multi-threaded apartment (MTA) initialized on the audio
/// worker thread. Hold this guard for the lifetime of the worker thread, and drop all `AacPlayer`
/// instances created on that thread before dropping this guard.
pub struct WinRtGuard {
    _not_send: PhantomData<*const ()>,
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        let state = THREAD_WINRT.with(Cell::get);
        if state.depth > 1 {
            THREAD_WINRT.with(|cell| {
                cell.set(ThreadWinRtState {
                    depth: state.depth - 1,
                    owns_init: state.owns_init,
                });
            });
        } else if state.depth == 1 {
            let should_uninit = state.owns_init;
            THREAD_WINRT.with(|cell| {
                cell.set(ThreadWinRtState {
                    depth: 0,
                    owns_init: false,
                });
            });
            if should_uninit {
                // SAFETY: Paired 1:1 with the matching `RoInitialize(RO_INIT_MULTITHREADED)`
                // call that returned `Ok(())` (`S_OK` or `S_FALSE`) on this exact thread.
                // `WinRtGuard` is `!Send` and `!Sync`, so Drop runs on the same thread.
                unsafe {
                    RoUninitialize();
                }
            }
        }
    }
}

/// Initializes WinRT in MTA mode on the dedicated audio worker thread if not already initialized
/// by an active guard on this thread. Nested calls on the same thread share a refcount and do not
/// call `RoInitialize` again.
pub fn on_audio_thread() -> Result<WinRtGuard, String> {
    let state = THREAD_WINRT.with(Cell::get);
    if state.depth > 0 {
        let next_depth = state
            .depth
            .checked_add(1)
            .ok_or_else(|| "WinRT audio thread guard count overflowed".to_string())?;
        THREAD_WINRT.with(|cell| {
            cell.set(ThreadWinRtState {
                depth: next_depth,
                owns_init: state.owns_init,
            });
        });
        return Ok(WinRtGuard {
            _not_send: PhantomData,
        });
    }

    // SAFETY: Initializing the calling thread into the WinRT MTA. On `Ok(())` (`S_OK` or
    // `S_FALSE`), Windows increments the apartment refcount on this thread, which is balanced by
    // exactly one `RoUninitialize()` when the outermost `WinRtGuard` drops on the same thread.
    let init_result = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    if let Err(err) = init_result {
        if err.code().0 == RPC_E_CHANGED_MODE {
            return Err(
                "failed to initialize WinRT MTA on audio thread: thread is already initialized in an incompatible single-threaded apartment (RPC_E_CHANGED_MODE)"
                    .to_string(),
            );
        }
        return Err(format_win_err(
            "failed to initialize WinRT MTA on audio thread",
            &err,
        ));
    }

    THREAD_WINRT.with(|cell| {
        cell.set(ThreadWinRtState {
            depth: 1,
            owns_init: true,
        });
    });
    Ok(WinRtGuard {
        _not_send: PhantomData,
    })
}

#[derive(Default)]
struct SharedState {
    opened: bool,
    ended: bool,
    failed: Option<String>,
    last_position_ms: u64,
    duration_ms: u64,
    seek_target_ms: Option<u64>,
    seek_started_at: Option<Instant>,
    seek_suppresses_stale_end: bool,
}

struct SharedSignal {
    state: Mutex<SharedState>,
    cvar: Condvar,
}

impl SharedSignal {
    fn new() -> Self {
        Self {
            state: Mutex::new(SharedState::default()),
            cvar: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, SharedState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wait_until_opened(
        &self,
        path: &Path,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let mut state = self.lock();
        loop {
            if let Some(err) = state.failed.clone() {
                return Err(err);
            }
            if state.opened {
                return Ok(());
            }
            let now = Instant::now();
            if cancelled() {
                return Err("Cancelled".into());
            }
            if now >= deadline {
                return Err(format!(
                    "timed out waiting for Windows MediaPlayer to open '{}'",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
            let remaining = deadline
                .saturating_duration_since(now)
                .min(Duration::from_millis(80));
            // Expiring this short wait only asks us to check Stop or Skip
            // again. Storage and decoder startup share the original deadline.
            state = self
                .cvar
                .wait_timeout(state, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
    }
}

#[derive(Default)]
struct EventTokens {
    media_opened: Option<i64>,
    media_ended: Option<i64>,
    media_failed: Option<i64>,
    seek_completed: Option<i64>,
}

/// Windows native AAC / AAC-in-M4A player backed by WinRT `MediaPlayer`,
/// `StorageFile::GetFileFromPathAsync`, and `MediaSource::CreateFromStorageFile`.
///
/// Separate OS media session / transport command integration is disabled so the parent can own
/// system media controls via Souvlaki.
pub struct AacPlayer {
    player: MediaPlayer,
    session: MediaPlaybackSession,
    source: MediaSource,
    signal: Arc<SharedSignal>,
    tokens: EventTokens,
}

impl AacPlayer {
    /// Opens a local AAC or M4A file in the paused state with separate OS media controls disabled.
    ///
    /// Call [`on_audio_thread`] once on the audio worker thread and hold its guard before opening
    /// players. This method does not call `RoInitialize`, avoiding repeated initialization on each
    /// track load.
    pub fn open(path: &Path, volume: f32, cancelled: &dyn Fn() -> bool) -> Result<Self, String> {
        let deadline = Instant::now() + OPEN_TIMEOUT;
        let local_path = normalize_local_path(path)?;
        let metadata = std::fs::metadata(&local_path).map_err(|err| {
            format!(
                "cannot access local audio file '{}': {err}",
                local_path.file_name().unwrap_or_default().to_string_lossy()
            )
        })?;
        if !metadata.is_file() {
            return Err(format!(
                "local audio path is not a file: '{}'",
                local_path.file_name().unwrap_or_default().to_string_lossy()
            ));
        }

        let winrt_path = HSTRING::from(local_path.as_os_str());
        let opening = StorageFile::GetFileFromPathAsync(&winrt_path)
            .map_err(|e| format_win_err("Cannot start Windows file access", &e))?;
        // AsyncStatus::Started is zero in WinRT. GetResults is only called
        // after the operation has completed, failed or been canceled.
        while opening
            .Status()
            .map_err(|e| format_win_err("Windows storage status", &e))?
            .0
            == 0
        {
            if cancelled() || Instant::now() >= deadline {
                let _ = opening.Cancel();
                return Err("Opening the local recording was cancelled or timed out.".into());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let storage_file = opening
            .GetResults()
            .map_err(|e| format_win_err("Cannot access the selected recording", &e))?;

        let source = MediaSource::CreateFromStorageFile(&storage_file)
            .map_err(|err| format_win_err("failed to create MediaSource from StorageFile", &err))?;

        let player = MediaPlayer::new().map_err(|err| {
            let _ = source.Close();
            format_win_err("failed to create Windows MediaPlayer", &err)
        })?;

        if let Err(err) = configure_player(&player, volume) {
            let _ = player.Close();
            let _ = source.Close();
            return Err(err);
        }

        let session = player.PlaybackSession().map_err(|err| {
            let _ = player.Close();
            let _ = source.Close();
            format_win_err("failed to access MediaPlayer PlaybackSession", &err)
        })?;

        // Construct `Self` before registering event handlers or attaching the source so any early
        // error return invokes `Drop` and cleanly unregisters tokens and closes WinRT objects.
        let mut aac = Self {
            player,
            session,
            source,
            signal: Arc::new(SharedSignal::new()),
            tokens: EventTokens::default(),
        };

        aac.register_events()?;
        aac.player
            .SetSource(&aac.source)
            .map_err(|err| format_win_err("failed to attach MediaSource to MediaPlayer", &err))?;

        aac.signal
            .wait_until_opened(&local_path, deadline, cancelled)?;

        let duration_ms = aac
            .session
            .NaturalDuration()
            .ok()
            .and_then(timespan_to_ms)
            .unwrap_or(0);
        {
            let mut state = aac.signal.lock();
            state.duration_ms = duration_ms;
            state.ended = false;
        }

        // Keep newly opened media strictly paused even if the backend entered Playing unexpectedly.
        if matches!(aac.session.PlaybackState(), Ok(MediaPlaybackState::Playing)) {
            let _ = aac.player.Pause();
        }

        // Re-apply clamped volume after open in case the backend reset it when loading the source.
        aac.set_volume(volume)?;

        Ok(aac)
    }

    /// Starts or resumes playback. If playback previously reached end-of-stream, seeks back to 0
    /// when seekable and clears the ended flag before playing.
    pub fn play(&self) -> Result<(), String> {
        let was_ended = {
            let mut state = self.signal.lock();
            if let Some(err) = state.failed.clone() {
                return Err(err);
            }
            if !state.opened {
                return Err("media source is not open".to_string());
            }
            let was_ended = state.ended;
            if was_ended {
                state.ended = false;
                state.last_position_ms = 0;
                state.seek_target_ms = None;
                state.seek_started_at = None;
                state.seek_suppresses_stale_end = false;
            }
            was_ended
        };

        if was_ended && self.session.CanSeek().unwrap_or(false) {
            let _ = self.session.SetPosition(TimeSpan { Duration: 0 });
        }

        self.player
            .Play()
            .map_err(|err| format_win_err("MediaPlayer::Play failed", &err))
    }

    /// Pauses playback without marking the track as finished.
    pub fn pause(&self) -> Result<(), String> {
        {
            let state = self.signal.lock();
            if let Some(err) = state.failed.clone() {
                return Err(err);
            }
        }

        self.player
            .Pause()
            .map_err(|err| format_win_err("MediaPlayer::Pause failed", &err))
    }

    /// Seeks to `ms` milliseconds from the start of the track.
    pub fn seek(&self, ms: u64) -> Result<(), String> {
        let can_seek = self
            .session
            .CanSeek()
            .map_err(|err| format_win_err("failed to query MediaPlaybackSession::CanSeek", &err))?;
        if !can_seek {
            return Err("this local audio stream is not seekable".to_string());
        }

        let live_duration_ms = self
            .session
            .NaturalDuration()
            .ok()
            .and_then(timespan_to_ms)
            .unwrap_or(0);
        let live_position_ms = self.session.Position().ok().and_then(timespan_to_ms);

        let target_ms = {
            let mut state = self.signal.lock();
            if let Some(err) = state.failed.clone() {
                return Err(err);
            }
            if !state.opened {
                return Err("media source is not open".to_string());
            }
            if live_duration_ms > 0 {
                state.duration_ms = live_duration_ms;
            }
            let clamped = if state.duration_ms > 0 {
                ms.min(state.duration_ms)
            } else {
                ms
            };
            let current_ms = live_position_ms.unwrap_or(state.last_position_ms);
            let near_end = state.duration_ms > 0
                && current_ms.saturating_add(END_TOLERANCE_MS) >= state.duration_ms;
            let seeking_away_from_end = (state.ended || near_end)
                && state.duration_ms > 0
                && clamped.saturating_add(END_TOLERANCE_MS) < state.duration_ms;
            state.ended = false;
            state.last_position_ms = clamped;
            if current_ms != clamped {
                state.seek_target_ms = Some(clamped);
                state.seek_started_at = Some(Instant::now());
                state.seek_suppresses_stale_end = seeking_away_from_end;
            } else {
                state.seek_target_ms = None;
                state.seek_started_at = None;
                state.seek_suppresses_stale_end = false;
            }
            clamped
        };

        let target_ts = ms_to_timespan(target_ms)?;
        if let Err(err) = self.session.SetPosition(target_ts) {
            let mut state = self.signal.lock();
            state.seek_target_ms = None;
            state.seek_started_at = None;
            state.seek_suppresses_stale_end = false;
            return Err(format_win_err(
                "MediaPlaybackSession::SetPosition failed",
                &err,
            ));
        }

        Ok(())
    }

    /// Sets output volume clamped to `0.0..=1.0` (`NaN` maps to `0.0`).
    pub fn set_volume(&self, volume: f32) -> Result<(), String> {
        let clamped = clamp_volume(volume);
        self.player
            .SetVolume(f64::from(clamped))
            .map_err(|err| format_win_err("MediaPlayer::SetVolume failed", &err))
    }

    /// Returns the current playback position in milliseconds, falling back to the last known
    /// position if WinRT momentarily fails to report a valid position.
    pub fn position(&self) -> u64 {
        {
            let state = self.signal.lock();
            if let (Some(target_ms), Some(started_at)) =
                (state.seek_target_ms, state.seek_started_at)
            {
                if started_at.elapsed() < SEEK_END_RACE_WINDOW {
                    return target_ms;
                }
            }
        }

        match self.session.Position().ok().and_then(timespan_to_ms) {
            Some(pos_ms) => {
                let mut state = self.signal.lock();
                if !state.ended {
                    let clamped = if state.duration_ms > 0 {
                        pos_ms.min(state.duration_ms)
                    } else {
                        pos_ms
                    };
                    state.last_position_ms = clamped;
                    return clamped;
                }
                pos_ms
            }
            None => self.signal.lock().last_position_ms,
        }
    }

    /// Returns `Ok(true)` only after the media has opened and a genuine `MediaEnded` event has
    /// occurred, `Ok(false)` while loading, paused, buffering, or playing, and `Err(_)` if
    /// playback failed.
    pub fn finished(&self) -> Result<bool, String> {
        let state = self.signal.lock();
        if let Some(err) = state.failed.clone() {
            return Err(err);
        }
        if !state.opened {
            return Ok(false);
        }
        Ok(state.ended)
    }

    fn register_events(&mut self) -> Result<(), String> {
        let opened_signal = Arc::clone(&self.signal);
        let opened_handler = TypedEventHandler::<MediaPlayer, IInspectable>::new(move |_, _| {
            let mut state = opened_signal.lock();
            if state.failed.is_none() {
                state.opened = true;
                state.ended = false;
            }
            drop(state);
            opened_signal.cvar.notify_all();
            Ok(())
        });
        self.tokens.media_opened = Some(
            self.player
                .MediaOpened(&opened_handler)
                .map_err(|err| format_win_err("failed to subscribe to MediaOpened", &err))?,
        );

        let ended_signal = Arc::clone(&self.signal);
        let ended_handler = TypedEventHandler::<MediaPlayer, IInspectable>::new(move |_, _| {
            let mut state = ended_signal.lock();
            if !state.opened || state.failed.is_some() {
                return Ok(());
            }
            if state.seek_suppresses_stale_end {
                if let Some(started_at) = state.seek_started_at {
                    if started_at.elapsed() < SEEK_END_RACE_WINDOW {
                        return Ok(());
                    }
                }
            }
            state.ended = true;
            state.seek_target_ms = None;
            state.seek_started_at = None;
            state.seek_suppresses_stale_end = false;
            if state.duration_ms > 0 {
                state.last_position_ms = state.duration_ms;
            }
            drop(state);
            ended_signal.cvar.notify_all();
            Ok(())
        });
        self.tokens.media_ended = Some(
            self.player
                .MediaEnded(&ended_handler)
                .map_err(|err| format_win_err("failed to subscribe to MediaEnded", &err))?,
        );

        let failed_signal = Arc::clone(&self.signal);
        let failed_handler =
            TypedEventHandler::<MediaPlayer, MediaPlayerFailedEventArgs>::new(move |_, args| {
                // Format error details before locking to avoid calling into WinRT under the mutex.
                let message = format_failed_args(args.as_ref());
                let mut state = failed_signal.lock();
                if state.failed.is_none() {
                    state.failed = Some(message);
                }
                state.seek_target_ms = None;
                state.seek_started_at = None;
                state.seek_suppresses_stale_end = false;
                drop(state);
                failed_signal.cvar.notify_all();
                Ok(())
            });
        self.tokens.media_failed = Some(
            self.player
                .MediaFailed(&failed_handler)
                .map_err(|err| format_win_err("failed to subscribe to MediaFailed", &err))?,
        );

        let seek_signal = Arc::clone(&self.signal);
        let seek_handler =
            TypedEventHandler::<MediaPlaybackSession, IInspectable>::new(move |session, _| {
                let pos = session
                    .as_ref()
                    .and_then(|s| s.Position().ok())
                    .and_then(timespan_to_ms);
                let mut state = seek_signal.lock();
                if let (Some(target), Some(pos)) = (state.seek_target_ms, pos) {
                    if target.abs_diff(pos) < 250 {
                        state.last_position_ms = pos;
                        state.seek_target_ms = None;
                        // Keep the end-event grace window active after SeekCompleted.
                    }
                }
                Ok(())
            });
        self.tokens.seek_completed = Some(
            self.session
                .SeekCompleted(&seek_handler)
                .map_err(|err| format_win_err("failed to subscribe to SeekCompleted", &err))?,
        );

        Ok(())
    }
}

impl Drop for AacPlayer {
    fn drop(&mut self) {
        if let Some(token) = self.tokens.seek_completed.take() {
            let _ = self.session.RemoveSeekCompleted(token);
        }
        if let Some(token) = self.tokens.media_failed.take() {
            let _ = self.player.RemoveMediaFailed(token);
        }
        if let Some(token) = self.tokens.media_ended.take() {
            let _ = self.player.RemoveMediaEnded(token);
        }
        if let Some(token) = self.tokens.media_opened.take() {
            let _ = self.player.RemoveMediaOpened(token);
        }

        let _ = self.player.Pause();
        let _ = self.player.SetSource(None::<&IMediaPlaybackSource>);
        let _ = self.source.Close();
        let _ = self.player.Close();
    }
}

fn configure_player(player: &MediaPlayer, volume: f32) -> Result<(), String> {
    player
        .SetAutoPlay(false)
        .map_err(|err| format_win_err("failed to disable MediaPlayer auto-play", &err))?;
    player
        .SetIsLoopingEnabled(false)
        .map_err(|err| format_win_err("failed to disable MediaPlayer looping", &err))?;
    player
        .SetAudioCategory(MediaPlayerAudioCategory::Media)
        .map_err(|err| format_win_err("failed to set MediaPlayer audio category", &err))?;

    // Disable MediaPlayer's own OS media session and command integration because the parent
    // supplies Souvlaki for system media controls.
    let command_manager = player
        .CommandManager()
        .map_err(|err| format_win_err("failed to access MediaPlayer CommandManager", &err))?;
    command_manager
        .SetIsEnabled(false)
        .map_err(|err| format_win_err("failed to disable MediaPlayer CommandManager", &err))?;

    let smtc = player.SystemMediaTransportControls().map_err(|err| {
        format_win_err(
            "failed to access MediaPlayer SystemMediaTransportControls",
            &err,
        )
    })?;
    smtc.SetIsEnabled(false).map_err(|err| {
        format_win_err(
            "failed to disable MediaPlayer SystemMediaTransportControls",
            &err,
        )
    })?;

    player
        .SetVolume(f64::from(clamp_volume(volume)))
        .map_err(|err| format_win_err("failed to set initial MediaPlayer volume", &err))?;

    Ok(())
}

fn normalize_local_path(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() {
        return Err("local audio path must not be empty".to_string());
    }
    if let Some(as_str) = path.to_str() {
        if as_str.contains("://") {
            return Err("only local file paths are supported (URLs are rejected)".to_string());
        }
    }

    let resolved = if path.is_relative() {
        std::env::current_dir()
            .map_err(|err| {
                format!(
                    "failed to resolve relative audio path '{}': {err}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )
            })?
            .join(path)
    } else {
        path.to_path_buf()
    };

    // Strip `\\?\` only on verbatim local drive paths because `StorageFile::GetFileFromPathAsync`
    // rejects verbatim prefixes. Reject UNC/network and device namespace paths explicitly.
    let without_verbatim = match resolved.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) => resolved,
            Prefix::VerbatimDisk(_) => {
                let wide: Vec<u16> = resolved.as_os_str().encode_wide().collect();
                if wide.len() > 4 {
                    PathBuf::from(OsString::from_wide(&wide[4..]))
                } else {
                    return Err(format!(
                        "invalid verbatim local path: '{}'",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                }
            }
            Prefix::UNC(_, _) | Prefix::VerbatimUNC(_, _) => {
                return Err(
                    "only local file paths are supported (network/UNC paths are rejected)"
                        .to_string(),
                );
            }
            Prefix::DeviceNS(_) | Prefix::Verbatim(_) => {
                return Err(format!(
                    "unsupported Windows device or verbatim path for StorageFile: '{}'",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        },
        _ => resolved,
    };

    // Collapse `.` and `..` lexically without calling `std::fs::canonicalize` (which re-adds `\\?\`).
    let mut normalized = PathBuf::new();
    for component in without_verbatim.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    if normalized.as_os_str().is_empty() {
        return Err(format!(
            "invalid local audio path: '{}'",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
    }

    Ok(normalized)
}

fn clamp_volume(volume: f32) -> f32 {
    if volume.is_nan() {
        0.0
    } else {
        volume.clamp(0.0, 1.0)
    }
}

fn timespan_to_ms(ts: TimeSpan) -> Option<u64> {
    if ts.Duration >= 0 {
        Some((ts.Duration as u64) / TICKS_PER_MS)
    } else {
        None
    }
}

fn ms_to_timespan(ms: u64) -> Result<TimeSpan, String> {
    let ticks = ms
        .checked_mul(TICKS_PER_MS)
        .and_then(|v| i64::try_from(v).ok())
        .ok_or_else(|| format!("seek position out of range: {ms} ms"))?;
    Ok(TimeSpan { Duration: ticks })
}

fn format_win_err(context: &str, err: &WinError) -> String {
    let code = err.code().0;
    let code_hex = format!("0x{:08X}", code as u32);
    let msg = err.message();
    let hint = if code == CO_E_NOTINITIALIZED {
        " (hint: call native_aac::on_audio_thread() once on the audio worker thread and hold its guard)"
    } else {
        ""
    };
    if msg.is_empty() {
        format!("{context}: HRESULT {code_hex}{hint}")
    } else {
        format!("{context}: {msg} (HRESULT {code_hex}){hint}")
    }
}

fn format_failed_args(args: Option<&MediaPlayerFailedEventArgs>) -> String {
    let Some(args) = args else {
        return "Windows MediaPlayer playback failed (no error details provided)".to_string();
    };
    let kind = args
        .Error()
        .map(|err| match err {
            MediaPlayerError::Aborted => "Aborted",
            MediaPlayerError::NetworkError => "NetworkError",
            MediaPlayerError::DecodingError => "DecodingError",
            MediaPlayerError::SourceNotSupported => "SourceNotSupported",
            _ => "Unknown",
        })
        .unwrap_or("Unknown");
    let hresult = args
        .ExtendedErrorCode()
        .map(|hr| format!("0x{:08X}", hr.0 as u32))
        .unwrap_or_else(|_| "unknown".to_string());
    let detail = args
        .ErrorMessage()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    if detail.is_empty() {
        format!("Windows MediaPlayer failed ({kind}, HRESULT {hresult})")
    } else {
        format!("Windows MediaPlayer failed ({kind}, HRESULT {hresult}): {detail}")
    }
}

#[cfg(test)]
mod open_tests {
    use super::*;
    use std::{cell::Cell, sync::mpsc, thread};

    // Use a real condition variable with no player, device or OS media session.
    // The event producer waits until at least two polling intervals have passed.
    fn delayed_event(failure: bool) -> Result<(), String> {
        let signal = SharedSignal::new();
        let (tx, rx) = mpsc::channel();
        thread::scope(|scope| {
            let emitter = &signal;
            scope.spawn(move || {
                if rx.recv().is_ok() {
                    let mut state = emitter.lock();
                    if failure {
                        state.failed = Some("decoder failed".into());
                    } else {
                        state.opened = true;
                    }
                    drop(state);
                    emitter.cvar.notify_all();
                }
            });
            let polls = Cell::new(0);
            signal.wait_until_opened(
                Path::new("delayed.m4a"),
                Instant::now() + Duration::from_secs(3),
                &move || {
                    polls.set(polls.get() + 1);
                    if polls.get() == 3 {
                        tx.send(()).unwrap();
                    }
                    false
                },
            )
        })
    }

    #[test]
    fn opening_can_take_more_than_one_cancellation_poll() {
        assert_eq!(delayed_event(false), Ok(()));
    }

    #[test]
    fn delayed_decoder_error_is_reported() {
        assert_eq!(delayed_event(true).unwrap_err(), "decoder failed");
    }

    #[test]
    fn cancellation_is_checked_again_while_waiting() {
        let signal = SharedSignal::new();
        let seen = Cell::new(false);
        let result = signal.wait_until_opened(
            Path::new("stop.aac"),
            Instant::now() + Duration::from_secs(3),
            &|| seen.replace(true),
        );
        assert_eq!(result.unwrap_err(), "Cancelled");
    }

    #[test]
    fn no_event_expires_at_the_overall_deadline() {
        let signal = SharedSignal::new();
        let deadline = Instant::now() + Duration::from_millis(150);
        let err = signal
            .wait_until_opened(Path::new("library/slow.m4a"), deadline, &|| false)
            .unwrap_err();
        assert!(Instant::now() >= deadline);
        assert!(err.contains("timed out") && err.contains("slow.m4a") && !err.contains("library"));
    }
}

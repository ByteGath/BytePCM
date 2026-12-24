//! Single writer for imports. Only explicitly selected folders are watched.
use crate::transport::{Control, Transport};
use bytepcm_catalog::{is_supported, Catalog, Result};
use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

pub enum Request {
    Add(Vec<PathBuf>),
    Rescan,
    Locate(i64, PathBuf),
    Forget(i64),
    StopWatching(String),
    Changed,
}

fn relevant(event: &notify::Event, profile: &Path) -> bool {
    if matches!(event.kind, EventKind::Access(_)) {
        return false;
    }
    if event.need_rescan() || event.paths.is_empty() {
        return true;
    }
    // Do not probe a path delivered by a watcher. Removed and renamed
    // directories may have extensions or may already be gone.
    event.paths.iter().any(|p| {
        !bytepcm_catalog::within(p, profile)
            && (is_supported(p)
                || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lrc"))
                || matches!(
                    event.kind,
                    EventKind::Any
                        | EventKind::Create(_)
                        | EventKind::Remove(_)
                        | EventKind::Modify(notify::event::ModifyKind::Name(_))
                ))
    })
}

struct Folders {
    watcher: Option<RecommendedWatcher>,
    active: HashSet<PathBuf>,
    invalid: Arc<AtomicBool>,
    queued: Arc<AtomicBool>,
}
impl Folders {
    fn new(tx: &Sender<Request>, profile: PathBuf) -> Self {
        let invalid = Arc::new(AtomicBool::new(false));
        let queued = Arc::new(AtomicBool::new(false));
        let (changed, reset, sent) = (tx.clone(), invalid.clone(), queued.clone());
        let watcher = RecommendedWatcher::new(
            move |e: notify::Result<notify::Event>| {
                match e {
                    Ok(ev) if !relevant(&ev, &profile) => return,
                    Err(_) => reset.store(true, Ordering::Release),
                    _ => (),
                }
                if !sent.swap(true, Ordering::AcqRel) {
                    let _ = changed.send(Request::Changed);
                }
            },
            Config::default().with_follow_symlinks(false),
        )
        .ok();
        Self {
            watcher,
            active: HashSet::new(),
            invalid,
            queued,
        }
    }

    fn watch(&mut self, root: &Path) -> bool {
        if self.active.contains(root) {
            return true;
        }
        let Some(watcher) = self.watcher.as_mut() else {
            return false;
        };
        if watcher.watch(root, RecursiveMode::Recursive).is_err() {
            return false;
        }
        self.active.insert(root.to_owned());
        true
    }
    fn sync(&mut self, db: &Catalog) -> Result<usize> {
        let reset = self.invalid.swap(false, Ordering::AcqRel);
        let roots = db.roots()?;
        self.active.retain(|dir| {
            if roots.iter().any(|root| Path::new(root) == dir) {
                return true;
            }
            if let Some(watcher) = self.watcher.as_mut() {
                let _ = watcher.unwatch(dir);
            }
            false
        });
        let mut missed = 0;
        for path in roots {
            let p = Path::new(&path);
            let available = !db.excludes(p) && bytepcm_catalog::is_local_folder(p);
            if (reset || !available) && self.active.remove(p) {
                if let Some(w) = self.watcher.as_mut() {
                    let _ = w.unwatch(p);
                }
            }
            if !available || !self.watch(p) {
                missed += 1;
            }
        }
        Ok(missed)
    }
}

// Wait for a burst of copies to settle. A manual operation arriving during
// that time still follows the rescan, even if it imports a different folder.
fn settle(rx: &Receiver<Request>, queued: &AtomicBool) -> Option<Request> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        queued.store(false, Ordering::Release);
        let window = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(500));
        if window.is_zero() {
            return None;
        }
        match rx.recv_timeout(window).ok()? {
            Request::Changed => continue,
            other => return Some(other),
        }
    }
}

pub struct Indexer(Sender<Request>);
impl Indexer {
    pub fn request(&self, r: Request) -> Result<()> {
        self.0
            .send(r)
            .map_err(|_| "Scanner is unavailable. Restart BytePCM.".into())
    }
    pub fn start(app: AppHandle, db: Catalog, profile: PathBuf) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let changes = tx.clone();
        std::thread::Builder::new()
            .name("bytepcm-index".into())
            .spawn(move || {
                process(app, db, changes, rx, profile);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self(tx))
    }
}

fn process(
    app: AppHandle,
    mut db: Catalog,
    changes: Sender<Request>,
    rx: Receiver<Request>,
    profile: PathBuf,
) {
    let mut folders = Folders::new(&changes, profile);
    let _ = folders.sync(&db);
    let mut pending = None;
    while let Some(req) = pending.take().or_else(|| rx.recv().ok()) {
        let passive = matches!(req, Request::Changed);
        if passive {
            pending = settle(&rx, &folders.queued);
        }
        let _ = app.emit("index-begin", passive);
        let report = |v| {
            let _ = app.emit("index-progress", v);
        };
        let message = match &req {
            Request::Forget(_) => Some("Removed from the library. Your files are unchanged."),
            Request::StopWatching(_) => Some("Stopped watching the folder."),
            Request::Locate(..) => Some("Recording reconnected."),
            _ => None,
        };
        let result = match req {
            Request::Add(paths) => {
                // Subscribe before scanning so a copy made during a long
                // initial import cannot slip between import and watch.
                for p in paths
                    .iter()
                    .filter(|p| !db.excludes(p) && bytepcm_catalog::is_local_folder(p))
                {
                    folders.watch(p);
                }
                db.import(&paths, report)
            }
            Request::Rescan | Request::Changed => db.rescan(report),
            Request::Forget(id) => db.forget(id).map(|_| Default::default()),
            Request::StopWatching(path) => db.stop_watching(&path).map(|_| Default::default()),
            Request::Locate(id, path) => db.locate(id, &path).map(|_| Default::default()),
        };
        if let Some(player) = app.try_state::<Transport>() {
            let _ = player.send(Control::Reconcile);
        }
        match result.and_then(|data| Ok((data, folders.sync(&db)?))) {
            Ok((data, unmonitored)) => {
                let _ = app.emit(
                    "index-done",
                    serde_json::json!({
                        "report":data,
                        "message":message,
                        "automatic":passive,
                        "unmonitored":unmonitored
                    }),
                );
            }
            Err(err) => {
                let _ = app.emit("index-failed", err);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_profile_events_do_not_cause_scans() {
        let profile = Path::new("music/BytePCM-data");
        let motion = EventKind::Create(notify::event::CreateKind::Any);
        for (path, expected) in [
            ("music/BytePCM-data/webview/cache", false),
            ("music/BytePCM-data/library.sqlite3-wal", false),
            ("music/BytePCM-data/track.wav", false),
            ("music/BytePCM-data2/disc.1", true),
            ("music/Album/track.wav", true),
        ] {
            let event = notify::Event::new(motion).add_path(path.into());
            assert_eq!(relevant(&event, profile), expected);
        }
    }
    #[test]
    fn manual_request_survives_a_burst() {
        let (tx, rx) = mpsc::channel();
        let dirty = AtomicBool::new(true);
        tx.send(Request::Changed).unwrap();
        tx.send(Request::Locate(24, PathBuf::from("track.wav")))
            .unwrap();
        assert!(matches!(settle(&rx, &dirty), Some(Request::Locate(24, _))));
        assert!(!dirty.load(Ordering::Relaxed));
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
#[cfg(test)]
mod audio_tests;
mod indexer;
#[cfg(windows)]
mod native_aac;
#[cfg(windows)]
mod taskbar;
mod transport;

use base64::{engine::general_purpose::STANDARD, Engine};
use bytepcm_catalog::{Catalog, Library, Result};
use indexer::{Indexer, Request};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use transport::{Control, Session, Transport};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    theme: String,
    accent: String,
    scale: u16,
    panel: String,
    layout: String,
    sort: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            accent: "#ff895f".into(),
            scale: 100,
            panel: "now".into(),
            layout: "grid".into(),
            sort: "recent".into(),
        }
    }
}
impl Preferences {
    fn normalized(mut self) -> Self {
        if !matches!(self.theme.as_str(), "light" | "dark" | "system") {
            self.theme = "dark".into()
        }
        if !(self.accent.len() == 7
            && self.accent.starts_with('#')
            && self.accent[1..].bytes().all(|b| b.is_ascii_hexdigit()))
        {
            self.accent = "#ff895f".into()
        }
        self.scale = self.scale.clamp(85, 125);
        if !matches!(self.panel.as_str(), "now" | "queue" | "lyrics" | "closed") {
            self.panel = "now".into()
        }
        if !matches!(self.layout.as_str(), "grid" | "list") {
            self.layout = "grid".into()
        }
        if !matches!(
            self.sort.as_str(),
            "recent" | "name" | "artist" | "year" | "plays"
        ) {
            self.sort = "recent".into()
        }
        self
    }
}
struct Store(Mutex<Catalog>);
impl Store {
    fn db(&self) -> Result<std::sync::MutexGuard<'_, Catalog>> {
        self.0
            .lock()
            .map_err(|_| "Library lock unavailable.".to_string())
    }
}

#[tauri::command]
async fn library(store: State<'_, Store>) -> Result<Library> {
    store.db()?.library()
}
#[tauri::command]
async fn search(store: State<'_, Store>, query: String) -> Result<Vec<i64>> {
    if query.len() > 2048 {
        return Err("Search is too long.".into());
    }
    store.db()?.search(&query)
}
#[tauri::command]
async fn cover(store: State<'_, Store>, key: String) -> Result<String> {
    let bytes = store.db()?.cover(&key)?;
    Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)))
}
#[tauri::command]
async fn lyrics(store: State<'_, Store>, id: i64) -> Result<Vec<bytepcm_media::LyricLine>> {
    let files = store.db()?.candidates(id)?;
    tauri::async_runtime::spawn_blocking(move || bytepcm_media::lyrics(&files.resolve()?))
        .await
        .map_err(|_| "The lyric reader stopped.".to_string())?
}
#[tauri::command]
fn preferences(store: State<'_, Store>) -> Result<Preferences> {
    Ok(store
        .db()?
        .load::<Preferences>("prefs")?
        .unwrap_or_default()
        .normalized())
}
#[tauri::command]
fn save_preferences(store: State<'_, Store>, value: Preferences) -> Result<()> {
    store.db()?.save("prefs", &value.normalized())
}
#[tauri::command]
fn session(player: State<'_, Transport>) -> Result<Session> {
    player.snapshot()
}
#[tauri::command]
fn control(player: State<'_, Transport>, action: Control) -> Result<()> {
    player.send(action)
}
#[tauri::command]
fn favorite(store: State<'_, Store>, id: i64, on: bool) -> Result<()> {
    store.db()?.favorite(id, on)
}
#[tauri::command]
fn playlist(store: State<'_, Store>, id: Option<i64>, name: String) -> Result<i64> {
    store.db()?.playlist(id, &name)
}
#[tauri::command]
fn membership(store: State<'_, Store>, playlist: i64, track: i64, on: bool) -> Result<()> {
    store.db()?.membership(playlist, track, on)
}
#[tauri::command]
fn delete_playlist(store: State<'_, Store>, id: i64) -> Result<()> {
    store.db()?.delete_playlist(id)
}
#[tauri::command]
fn rescan(index: State<'_, Indexer>) -> Result<()> {
    index.request(Request::Rescan)
}

#[tauri::command]
fn forget(index: State<'_, Indexer>, id: i64) -> Result<()> {
    index.request(Request::Forget(id))
}

// Compared against the stored root inside SQLite. This argument cannot
// authorize reading a new folder or deleting anything from disk.
#[tauri::command]
fn stop_watching(index: State<'_, Indexer>, root: String) -> Result<()> {
    index.request(Request::StopWatching(root))
}

// The webview can ask for a picker, never specify what the Rust side should read.
#[tauri::command]
async fn choose(window: WebviewWindow, kind: String, id: Option<i64>) -> Result<bool> {
    let handle = window.app_handle().clone();
    if !matches!(kind.as_str(), "folder" | "files" | "locate") {
        return Err("Unknown picker.".into());
    }
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let dialog = window.dialog().file().set_parent(&window);
        let audio = ["mp3", "flac", "wav", "wave", "m4a", "aac", "ogg", "oga"];
        let request = match kind.as_str() {
            "folder" => dialog
                .set_title("Add a music folder")
                .blocking_pick_folders(),
            "files" => dialog
                .set_title("Add audio files")
                .add_filter("Audio", &audio)
                .blocking_pick_files(),
            _ => {
                let id = id.ok_or("No track selected.")?;
                return Ok(dialog
                    .set_title("Locate an exact copy")
                    .add_filter("Audio", &audio)
                    .blocking_pick_file()
                    .and_then(|f| f.into_path().ok())
                    .map(|p| Request::Locate(id, p)));
            }
        };
        Ok::<_, String>(request.map(|list| {
            Request::Add(
                list.into_iter()
                    .filter_map(|f| f.into_path().ok())
                    .collect(),
            )
        }))
    })
    .await
    .map_err(|_| "The file chooser could not open.".to_string())??;
    if let Some(req) = selected {
        handle.state::<Indexer>().request(req)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(not(all(test, windows)))]
fn data_directory(handle: &AppHandle) -> std::result::Result<PathBuf, Box<dyn std::error::Error>> {
    let exe = std::env::current_exe()?;
    let folder = exe.parent().ok_or("Application folder unavailable")?;
    if folder.join("BytePCM.portable").is_file() || std::env::args_os().any(|v| v == "--portable") {
        return Ok(folder.join("BytePCM-data"));
    }
    Ok(handle.path().app_local_data_dir()?)
}

#[cfg(all(test, windows))]
mod desktop_tests;

fn main() {
    macro_rules! commands {
        ($($extra:path),*) => { tauri::generate_handler![
            library, search, cover, lyrics, preferences, save_preferences, session,
            control, favorite, playlist, membership, delete_playlist, rescan, choose, forget, stop_watching, $($extra),*
        ] };
    }
    let builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
    #[cfg(all(test, windows))]
    let builder = builder
        .any_thread()
        .invoke_handler(commands!(desktop_tests::exercise));
    #[cfg(not(all(test, windows)))]
    let builder = builder.invoke_handler(commands!());
    let desktop = builder
        .setup(|app| {
            let handle = app.handle().clone();
            #[cfg(all(test, windows))]
            let root = desktop_tests::data();
            #[cfg(not(all(test, windows)))]
            let root = data_directory(&handle)?;
            if let Err(e) = bytepcm_catalog::prepare_profile(&root) {
                #[cfg(all(windows, not(test)))]
                {
                    use windows::{core::w,Win32::UI::WindowsAndMessaging::{MessageBoxW,MB_OK,MB_ICONERROR}};
                    // SAFETY: Static UTF-16 literals live throughout this synchronous call.
                    unsafe {
                        let _=MessageBoxW(None,
                            w!("The library needs a writable local folder. Check that the data folder and database are not linked or on a shared drive. For the portable edition, extract all files to a local folder and try again."),
                            w!("BytePCM could not open its data folder"),
                            MB_OK|MB_ICONERROR);
                    }
                }
                return Err(e.into());
            }
            let db = root.join("library.sqlite3");
            let catalog = Catalog::open(&db)?;
            let mut scan_db = Catalog::open(&db)?;
            scan_db.exclude_tree(root.clone());
            let worker_db = Catalog::open(&db)?;
            let config = &app.config().app.windows[0];
            let view = tauri::WebviewWindowBuilder::from_config(app, config)?
                .data_directory(root.join("webview"))
                .on_navigation(|url| {
                    matches!(
                        (url.scheme(), url.host_str()),
                        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
                    )
                });
            // Subscribe to TaskbarButtonCreated before Windows can show the window.
            #[cfg(windows)]
            let view = view.visible(false);
            #[cfg(all(test, windows))]
            let view = view
                .focused(false)
                .initialization_script(include_str!("desktop_test.js"));
            let window = view.build()?;
            #[cfg(windows)]
            let native_window = window.hwnd()?;
            #[cfg(windows)]
            let hwnd = Some(native_window.0 as usize);
            #[cfg(not(windows))]
            let hwnd = None;
            app.manage(Store(Mutex::new(catalog)));
            app.manage(Transport::start(handle.clone(), worker_db, hwnd)?);
            app.manage(Indexer::start(handle.clone(), scan_db, root)?);
            #[cfg(windows)]
            taskbar::install(native_window, handle.clone());
            #[cfg(all(windows, not(test)))]
            window.show()?;
            #[cfg(all(test, windows))]
            {
                desktop_tests::timeout(handle.clone());
                if std::env::var_os("BYTEPCM_TEST_TASKBAR").is_some() {
                    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWMINNOACTIVE};
                    // SAFETY: the opt-in test owns this window. Do not take focus.
                    unsafe { let _ = ShowWindow(native_window, SW_SHOWMINNOACTIVE); }
                }
            }
            window.on_window_event(move |e| match e {
                WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                    if let Err(e) = handle
                        .state::<Indexer>()
                        .request(Request::Add(paths.clone()))
                    {
                        let _ = handle.emit("index-failed", e);
                    }
                }
                WindowEvent::CloseRequested { .. } => handle.state::<Transport>().shutdown(),
                _ => (),
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect(
            "BytePCM could not start. Check WebView2 and the local application data directory.",
        );
    #[cfg(all(test, windows))]
    desktop.run_return(|_, _| {});
    #[cfg(not(all(test, windows)))]
    desktop.run(|_, _| {});
}

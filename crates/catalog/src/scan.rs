use super::{db, rows, Catalog, Result};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};
use walkdir::WalkDir;

#[derive(Default, Debug, Clone, Serialize)]
pub struct ImportReport {
    pub seen: u64,
    pub added: u64,
    pub unchanged: u64,
    pub duplicates: u64,
    pub updated: u64,
    pub skipped: u64,
    pub missing: u64,
    pub issues: Vec<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct ScanProgress {
    pub scanned: u64,
    pub added: u64,
}
impl ImportReport {
    fn problem(&mut self, p: &Path, msg: &str) {
        self.skipped += 1;
        if self.issues.len() < 8 {
            let leaf = p.file_name().unwrap_or_default().to_string_lossy();
            self.issues.push(format!(
                "{} — {}",
                leaf.chars().take(100).collect::<String>(),
                msg.chars().take(140).collect::<String>()
            ));
        }
    }
}
pub fn is_supported(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "mp3" | "flac" | "wav" | "wave" | "m4a" | "aac" | "ogg" | "oga"
    )
}
fn ordinary(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Skip reparse points and online-only placeholders rather than hydrating them.
        if meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
            return false;
        }
    }
    true
}
pub fn is_local_folder(p: &Path) -> bool {
    key(p).is_ok() && fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && ordinary(&m))
}

// Windows paths are ordinarily case-insensitive. Treat differently cased
// spellings conservatively when excluding private data from a scan.
pub fn within(path: &Path, root: &Path) -> bool {
    if path.starts_with(root) {
        return true;
    }
    #[cfg(windows)]
    {
        let mut components = path.components();
        for part in root.components() {
            let Some(candidate) = components.next() else {
                return false;
            };
            let (a, b) = (candidate.as_os_str(), part.as_os_str());
            if a != b
                && !a.eq_ignore_ascii_case(b)
                && a.to_string_lossy().to_uppercase() != b.to_string_lossy().to_uppercase()
            {
                return false;
            }
        }
        true
    }
    #[cfg(not(windows))]
    false
}

/// Check the app-owned targets as well as the volume before creating a
/// profile. Never repair, replace or follow an unexpected filesystem entry.
pub fn prepare_profile(root: &Path) -> Result<()> {
    key(root)?;
    let check = |path: &Path, directory: bool| -> Result<()> {
        match fs::symlink_metadata(path) {
            Ok(m) if ordinary(&m) && (if directory { m.is_dir() } else { m.is_file() }) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err("Application data must use ordinary local files and folders.".into()),
        }
    };
    check(root, true)?;
    for entry in [
        "library.sqlite3",
        "library.sqlite3-shm",
        "library.sqlite3-wal",
        "library.sqlite3-journal",
    ] {
        check(&root.join(entry), false)?;
    }
    check(&root.join("webview"), true)?;
    fs::create_dir_all(root)
        .map_err(|_| "Could not create the application data folder.".to_string())?;
    if !is_local_folder(root) {
        return Err("This data folder cannot be used.".into());
    }
    Ok(())
}
pub(super) fn regular(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && ordinary(&m))
}
fn file_stamp(m: &fs::Metadata) -> String {
    let Ok(modified) = m
        .modified()
        .and_then(|v| v.duration_since(UNIX_EPOCH).map_err(std::io::Error::other))
    else {
        return String::new();
    };
    let created = m
        .created()
        .ok()
        .and_then(|v| v.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default();
    format!("{}:{}", modified.as_nanos(), created.as_nanos())
}
pub(super) fn matches_recording(f: &super::Location) -> bool {
    if key(&f.path).is_err() || !is_supported(&f.path) {
        return false;
    }
    let Ok(m) = fs::symlink_metadata(&f.path) else {
        return false;
    };
    if !ordinary(&m) || !m.is_file() || m.len() as i64 != f.size || File::open(&f.path).is_err() {
        return false;
    }
    if !f.missing && !f.stamp.is_empty() && file_stamp(&m) == f.stamp {
        return true;
    }
    fingerprint(&f.path).is_ok_and(|hash| hash == f.digest)
}
fn fingerprint(p: &Path) -> Result<String> {
    let mut file = File::open(p).map_err(|e| e.to_string())?;
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    Ok(format!("{:x}", sha.finalize()))
}
pub(super) fn search_filename(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

// Validate the drive before touching any component. A mapped share has a drive
// letter like a local disk. A directory junction can redirect a child to a share.
#[cfg(windows)]
fn local_drive(p: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    };
    let Some(Component::Prefix(prefix)) = p.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: drive is a live, NUL-terminated UTF-16 root path for this call.
    let kind = unsafe { GetDriveTypeW(drive.as_ptr()) };
    matches!(
        kind,
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
    )
}

fn key(p: &Path) -> Result<&str> {
    if !p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Choose an absolute local path without parent traversal.".into());
    }
    let s = p.to_str().ok_or("The path is not valid Unicode.")?;
    #[cfg(windows)]
    if s.get(2..).is_some_and(|s| s.contains(':')) || !local_drive(p) {
        return Err("Choose a file on a local drive.".into());
    }
    // Check parents from the volume root down. The caller validates the final
    // file or folder. Missing ancestors may simply mean a file has moved.
    for dir in p.ancestors().skip(1).collect::<Vec<_>>().into_iter().rev() {
        match fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() && ordinary(&m) => (),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
            _ => return Err("Parent folder is linked, online only or inaccessible.".into()),
        }
    }
    Ok(s)
}

fn copy_stamp(path: &str, size: i64, mtime: &str) -> String {
    let mut hash = Sha256::new();
    #[cfg(windows)]
    let path = path.replace('/', "\\").to_uppercase();
    hash.update(path.as_bytes());
    hash.update([0]);
    hash.update(size.to_le_bytes());
    hash.update(mtime.as_bytes());
    format!("{:x}", hash.finalize())
}

impl Catalog {
    /// Remove database references only. Ignore unchanged copies during
    /// background rescans until the user deliberately adds the files again.
    pub fn forget(&mut self, id: i64) -> Result<()> {
        let tx = self.conn.transaction().map_err(db)?;
        {
            let mut q = tx
                .prepare("SELECT path,bytes,mtime FROM locations WHERE track=?")
                .map_err(db)?;
            let mut items = q.query([id]).map_err(db)?;
            while let Some(item) = items.next().map_err(db)? {
                let name: String = item.get(0).map_err(db)?;
                let time: String = item.get(2).map_err(db)?;
                let stamp = copy_stamp(&name, item.get(1).map_err(db)?, &time);
                tx.execute(
                    "INSERT OR IGNORE INTO ignored_copies(stamp) VALUES(?)",
                    [stamp],
                )
                .map_err(db)?;
            }
        }
        if tx
            .execute("DELETE FROM tracks WHERE id=?", [id])
            .map_err(db)?
            == 0
        {
            return Err("Track no longer in library.".into());
        }
        tx.execute("DELETE FROM covers WHERE NOT EXISTS(SELECT 1 FROM tracks WHERE tracks.artwork=covers.hash)",[]).map_err(db)?;
        tx.commit().map_err(db)
    }

    pub fn import(
        &mut self,
        paths: &[PathBuf],
        progress: impl FnMut(ScanProgress),
    ) -> Result<ImportReport> {
        self.scan(paths, false, progress)
    }

    fn scan(
        &mut self,
        paths: &[PathBuf],
        all: bool,
        mut progress: impl FnMut(ScanProgress),
    ) -> Result<ImportReport> {
        let mut report = ImportReport::default();
        let mut seen = HashSet::new();
        let mut last = Instant::now();
        let mut copies = HashSet::new();
        let excluded = self.excluded_tree.clone();
        for p in paths {
            if self.excludes(p) {
                report.problem(p, "BytePCM keeps that folder for application data.");
                continue;
            }
            let path = match key(p) {
                Ok(s) => s,
                Err(e) => {
                    report.problem(p, &e);
                    continue;
                }
            };
            let meta = match fs::symlink_metadata(p) {
                Ok(m) if ordinary(&m) => m,
                _ => {
                    report.problem(p, "Folder or file unavailable, linked or online only.");
                    continue;
                }
            };
            if meta.is_dir() {
                self.conn
                    .execute("INSERT OR IGNORE INTO roots(path) VALUES(?)", [path])
                    .map_err(db)?;
            } else if !is_supported(p) {
                report.problem(p, "Unsupported audio extension.");
                continue;
            }
            for entry in WalkDir::new(p)
                .follow_links(false)
                .follow_root_links(false)
                .max_open(12)
                .into_iter()
                .filter_entry(|e| {
                    !excluded.as_ref().is_some_and(|dir| within(e.path(), dir))
                        && !e.file_type().is_symlink()
                        && e.metadata().is_ok_and(|m| ordinary(&m))
                })
            {
                let f = match entry {
                    Ok(e) => e,
                    Err(err) => {
                        report.problem(err.path().unwrap_or(p), "Could not access subfolder.");
                        continue;
                    }
                };
                if !f.file_type().is_file()
                    || !is_supported(f.path())
                    || !seen.insert(f.path().to_owned())
                {
                    continue;
                }
                report.seen += 1;
                match self.index_file(f.path(), false, all) {
                    Ok(Outcome::Ignored) => continue,
                    Ok(Outcome::Added) => report.added += 1,
                    Ok(Outcome::Duplicate(id)) => {
                        copies.insert(id);
                        report.duplicates += 1;
                    }
                    Ok(Outcome::Unchanged) => report.unchanged += 1,
                    Ok(Outcome::Updated) => report.updated += 1,
                    Err(reason) if reason.starts_with("Catalog error:") => return Err(reason),
                    Err(reason) => report.problem(f.path(), &reason),
                }
                if last.elapsed().as_millis() >= 150 {
                    progress(ScanProgress {
                        scanned: report.seen,
                        added: report.added,
                    });
                    last = Instant::now()
                }
            }
        }
        report.missing = self.refresh_selected(if all { &[] } else { paths }, &seen)?;
        // A rename looks like another copy until the previous path is checked.
        for id in copies {
            if self.track(id)?.copies == 1 {
                report.duplicates -= 1;
                report.updated += 1;
            }
        }
        self.conn.execute("DELETE FROM covers WHERE NOT EXISTS(SELECT 1 FROM tracks WHERE tracks.artwork=covers.hash)",[]).map_err(db)?;
        Ok(report)
    }

    /// Check selected folders as well as remembered stand-alone files, without
    /// automatically adding their parents to the set of approved folders.
    pub fn rescan(&mut self, progress: impl FnMut(ScanProgress)) -> Result<ImportReport> {
        let mut selected: Vec<PathBuf> = self.roots()?.into_iter().map(PathBuf::from).collect();
        let files = {
            let mut s = self
                .conn
                .prepare("SELECT DISTINCT path FROM locations")
                .map_err(db)?;
            let it = s.query_map([], |r| r.get::<_, String>(0)).map_err(db)?;
            rows(it)?
        };
        let roots = selected.len();
        for p in files.into_iter().map(PathBuf::from) {
            if !selected[..roots].iter().any(|r| within(&p, r)) && key(&p).is_ok() && regular(&p) {
                selected.push(p)
            }
        }
        self.scan(&selected, true, progress)
    }

    /// A temporarily unavailable location stays in the database. A changed file
    /// needs to be inspected before it can be relinked to an old recording.
    pub fn refresh_missing(&mut self) -> Result<u64> {
        self.refresh_selected(&[], &HashSet::new())
    }
    fn refresh_selected(&mut self, scope: &[PathBuf], seen: &HashSet<PathBuf>) -> Result<u64> {
        let known = {
            let mut s = self
                .conn
                .prepare("SELECT path FROM locations WHERE missing=0")
                .map_err(db)?;
            let it = s.query_map([], |r| r.get::<_, String>(0)).map_err(db)?;
            rows(it)?
        };
        let roots: Vec<PathBuf> = self.roots()?.into_iter().map(PathBuf::from).collect();
        let offline: Vec<_> = roots.iter().filter(|p| !is_local_folder(p)).collect();
        let mut absent = Vec::new();
        for file in known {
            let p = Path::new(&file);
            if seen.contains(p) || (!scope.is_empty() && !scope.iter().any(|root| within(p, root)))
            {
                continue;
            }
            if offline.iter().any(|r| within(p, r)) || key(p).is_err() {
                continue;
            }
            if matches!(fs::symlink_metadata(p),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
                && (roots.iter().any(|r| within(p, r)) || p.parent().is_some_and(Path::is_dir))
            {
                absent.push(file)
            }
        }
        if !absent.is_empty() {
            let tx = self.conn.transaction().map_err(db)?;
            for key in absent {
                tx.execute(
                    "UPDATE locations SET missing=1 WHERE path=? AND missing=0",
                    [key],
                )
                .map_err(db)?;
            }
            tx.commit().map_err(db)?;
        }
        self.conn.query_row("SELECT count(*) FROM tracks WHERE NOT EXISTS(SELECT 1 FROM locations l WHERE l.track=tracks.id AND l.missing=0)",[],|r|r.get::<_,i64>(0)).map(|v|v as u64).map_err(db)
    }

    pub fn locate(&mut self, id: i64, p: &Path) -> Result<()> {
        key(p)?;
        if self.excludes(p) || !is_supported(p) || !regular(p) {
            return Err("Choose a local audio file.".into());
        }
        let digest: String = self
            .conn
            .query_row("SELECT digest FROM tracks WHERE id=?", [id], |r| r.get(0))
            .optional()
            .map_err(db)?
            .ok_or("Track no longer in library.")?;
        if fingerprint(p)? != digest {
            return Err(
                "This file is different. Choose an exact copy or import it separately.".into(),
            );
        }
        self.index_file(p, true, false)?;
        self.refresh_missing()?;
        Ok(())
    }

    fn index_file(&mut self, p: &Path, force: bool, rescan: bool) -> Result<Outcome> {
        // Called only after key() on a chosen file or root and a no-follow
        // directory walk that has checked each parent folder on the way down.
        let path = p.to_str().ok_or("The path is not valid Unicode.")?;
        let stat = fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        if !ordinary(&stat) || !stat.is_file() || stat.len() == 0 {
            return Err("Empty or unavailable audio file.".into());
        }
        let mtime = file_stamp(&stat);
        let old = self
            .conn
            .query_row(
                "SELECT track,bytes,mtime,missing FROM locations WHERE path=? ORDER BY missing LIMIT 1",
                [path],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, bool>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(db)?;
        if !force
            && old.as_ref().is_some_and(|(_, bytes, time, missing)| {
                !missing && *bytes == stat.len() as i64 && !mtime.is_empty() && *time == mtime
            })
        {
            return Ok(Outcome::Unchanged);
        }
        let stamp = copy_stamp(path, stat.len() as i64, &mtime);
        if rescan
            && self
                .conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM ignored_copies WHERE stamp=?)",
                    [&stamp],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(db)?
        {
            return Ok(Outcome::Ignored);
        }
        let digest = fingerprint(p)?;
        let matched: Option<i64> = self
            .conn
            .query_row("SELECT id FROM tracks WHERE digest=?", [&digest], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db)?;
        let previous = old.map(|o| o.0);
        let extracted = if matched.is_none() {
            Some(
                std::panic::catch_unwind(|| bytepcm_media::probe(p))
                    .map_err(|_| "Could not parse this file.")??,
            )
        } else {
            None
        };
        let after = fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        if !ordinary(&after)
            || !after.is_file()
            || stat.len() != after.len()
            || mtime != file_stamp(&after)
        {
            return Err("File changed while scanning. Rescan it.".into());
        }
        let tx = self.conn.transaction().map_err(db)?;
        // Preserve the displaced recording, its ID, stars, playlists and history.
        // A pair of renamed files can be discovered in either order.
        let (id, outcome) = if let Some(id) = matched {
            (
                id,
                if previous == Some(id) {
                    Outcome::Updated
                } else {
                    Outcome::Duplicate(id)
                },
            )
        } else {
            let m = extracted.ok_or("Missing metadata.")?;
            let title = m.title.unwrap_or_default();
            let artist = m.artist.unwrap_or_else(|| "Unknown artist".to_string());
            let album = m.album.unwrap_or_else(|| "Unknown album".to_string());
            let album_artist = m.album_artist.unwrap_or_else(|| artist.clone());
            let genre = m.genre.unwrap_or_else(|| "Unclassified".to_string());
            let search = format!(
                "{} {} {} {} {} {}",
                title,
                artist,
                album,
                album_artist,
                genre,
                m.year.unwrap_or_default()
            )
            .to_lowercase();
            let art = if let Some(data) = m.artwork {
                let hash = format!("{:x}", Sha256::digest(&data));
                tx.execute(
                    "INSERT OR IGNORE INTO covers(hash,data) VALUES(?,?)",
                    params![hash, data],
                )
                .map_err(db)?;
                Some(hash)
            } else {
                None
            };
            tx.execute("INSERT INTO tracks(digest,title,artist,album,album_artist,genre,year,track_no,disc_no,duration_ms,artwork,searchable)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
             params![digest,title,artist,album,album_artist,genre,m.year,m.track_no,m.disc_no,i64::try_from(m.duration_ms).unwrap_or(i64::MAX),art,search]).map_err(db)?;
            (tx.last_insert_rowid(), Outcome::Added)
        };
        tx.execute(
            "UPDATE locations SET missing=1 WHERE path=? AND track<>? AND missing=0",
            params![path, id],
        )
        .map_err(db)?;
        tx.execute("INSERT INTO locations(path,track,bytes,mtime,filename,missing) VALUES(?,?,?,?,?,0) ON CONFLICT(track,path)
            DO UPDATE SET bytes=excluded.bytes,mtime=excluded.mtime,filename=excluded.filename,missing=0",
            params![path,id,stat.len() as i64,mtime,search_filename(p)]).map_err(db)?;
        if !rescan {
            tx.execute("DELETE FROM ignored_copies WHERE stamp=?", [&stamp])
                .map_err(db)?;
        }
        tx.commit().map_err(db)?;
        Ok(outcome)
    }
}
enum Outcome {
    Ignored,
    Added,
    Updated,
    Unchanged,
    Duplicate(i64),
}

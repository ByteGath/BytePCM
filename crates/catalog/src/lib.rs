//! Local catalog. The desktop layer opens a separate connection for the scanner.
mod scan;
use rusqlite::{params, Connection, OptionalExtension};
pub use scan::{
    is_local_folder, is_supported, prepare_profile, within, ImportReport, ScanProgress,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

pub type Result<T> = std::result::Result<T, String>;
pub(crate) fn db(e: rusqlite::Error) -> String {
    match &e {
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            "That name or item is already in use.".to_owned()
        }
        _ => format!("Catalog error: {e}"),
    }
}
pub struct Catalog {
    conn: Connection,
    excluded_trees: Vec<PathBuf>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Track {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub duration_ms: u64,
    pub artwork: Option<String>,
    pub favorite: bool,
    pub path: String,
    pub missing: bool,
    pub copies: u32,
    pub added: i64,
    pub last_played: Option<i64>,
    pub play_count: u64,
}

#[derive(Debug, Serialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub items: Vec<i64>,
}
#[derive(Debug, Serialize)]
pub struct Library {
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub roots: Vec<String>,
}

const SELECT:&str="SELECT t.id,t.title,t.artist,t.album,t.album_artist,t.genre,t.year,t.track_no,t.disc_no,
 t.duration_ms,t.artwork,t.favorite,f.path,f.missing,
 (SELECT count(*) FROM locations l WHERE l.track=t.id AND l.missing=0),
 t.added,t.last_played,t.play_count
 FROM tracks t JOIN locations f ON f.track=t.id AND f.path=(SELECT path FROM locations l WHERE l.track=t.id ORDER BY missing,path LIMIT 1)";
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
    let path: String = r.get(12)?;
    let title: String = r.get(1)?;
    // Empty means no embedded title. Follow the chosen copy after a move.
    let title = if title.is_empty() {
        Path::new(&path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    } else {
        title
    };
    Ok(Track {
        id: r.get(0)?,
        title,
        artist: r.get(2)?,
        album: r.get(3)?,
        album_artist: r.get(4)?,
        genre: r.get(5)?,
        year: r.get(6)?,
        track_no: r.get(7)?,
        disc_no: r.get(8)?,
        duration_ms: r.get::<_, i64>(9)?.max(0) as u64,
        artwork: r.get(10)?,
        favorite: r.get(11)?,
        path,
        missing: r.get(13)?,
        copies: r.get(14)?,
        added: r.get(15)?,
        last_played: r.get(16)?,
        play_count: r.get::<_, i64>(17)?.max(0) as u64,
    })
}

fn rows<T>(r: impl Iterator<Item = rusqlite::Result<T>>) -> Result<Vec<T>> {
    r.collect::<rusqlite::Result<Vec<T>>>().map_err(db)
}

impl Catalog {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).map_err(db)?;
        conn.busy_timeout(Duration::from_secs(6)).map_err(db)?;
        let version = conn
            .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .map_err(db)?;
        if version > 5 {
            return Err(
                "This library was written by a newer BytePCM. Please update the app.".into(),
            );
        }
        conn.execute_batch("PRAGMA foreign_keys=ON;PRAGMA journal_mode=WAL;PRAGMA synchronous=NORMAL;PRAGMA trusted_schema=OFF;").map_err(db)?;
        if version < 5 {
            let tx = conn.unchecked_transaction().map_err(db)?;
            if version == 1 {
                tx.execute_batch("DROP INDEX IF EXISTS tracks_by_path; ALTER TABLE locations RENAME TO old_locations;").map_err(db)?;
            }
            if version == 2 {
                tx.execute_batch(
                    "ALTER TABLE locations ADD COLUMN filename TEXT NOT NULL DEFAULT '';",
                )
                .map_err(db)?;
            }
            tx.execute_batch(include_str!("schema.sql")).map_err(db)?;
            if version == 1 {
                tx.execute_batch("INSERT INTO locations(path,track,bytes,mtime,missing) SELECT path,track,bytes,mtime,missing FROM old_locations; DROP TABLE old_locations;").map_err(db)?;
            }
            if matches!(version, 1 | 2) {
                // Only pre-release libraries stored filenames inside searchable.
                // Preserve their titles and backfill file names without opening audio.
                let old = {
                    let mut q = tx
                        .prepare("SELECT DISTINCT path FROM locations")
                        .map_err(db)?;
                    let it = q.query_map([], |r| r.get::<_, String>(0)).map_err(db)?;
                    rows(it)?
                };
                for path in old {
                    let name = scan::search_filename(Path::new(&path));
                    tx.execute(
                        "UPDATE locations SET filename=? WHERE path=?",
                        params![name, path],
                    )
                    .map_err(db)?;
                    tx.execute("UPDATE tracks SET searchable=substr(searchable, 1, length(searchable) - length(?1) - 1)
                                WHERE id IN (SELECT track FROM locations WHERE path=?2)
                                AND substr(searchable, -length(?1)-1)=' ' || ?1",params![name,path]).map_err(db)?;
                }
            }
            tx.commit().map_err(db)?;
        }
        Ok(Self {
            conn,
            excluded_trees: Vec::new(),
        })
    }
    /// The portable shell can live inside a music folder. Never descend into
    /// its own webview cache when the user selects that folder as a source.
    pub fn exclude_tree(&mut self, path: PathBuf) {
        self.excluded_trees.clear();
        if let Ok(resolved) = scan::selected_path(&path) {
            if resolved != path {
                self.excluded_trees.push(resolved);
            }
        }
        self.excluded_trees.push(path);
    }
    pub fn excludes(&self, path: &Path) -> bool {
        self.excluded_trees.iter().any(|e| within(path, e))
    }
    pub fn roots(&self) -> Result<Vec<String>> {
        let mut s = self
            .conn
            .prepare("SELECT path FROM roots ORDER BY path COLLATE NOCASE")
            .map_err(db)?;
        let r = s.query_map([], |r| r.get(0)).map_err(db)?;
        rows(r)
    }
    /// Forget the watch subscription only. Keep existing individual locations.
    pub fn stop_watching(&self, path: &str) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM roots WHERE path=?", [path])
            .map_err(db)?
            == 0
        {
            return Err("This folder is no longer watched.".into());
        }
        Ok(())
    }

    pub fn track(&self, id: i64) -> Result<Track> {
        self.conn
            .query_row(&format!("{SELECT} WHERE t.id=?1"), [id], row)
            .optional()
            .map_err(db)?
            .ok_or_else(|| "Track no longer in library.".to_owned())
    }
    pub fn ids(&self) -> Result<HashSet<i64>> {
        let mut s = self.conn.prepare("SELECT id FROM tracks").map_err(db)?;
        let it = s.query_map([], |r| r.get(0)).map_err(db)?;
        it.collect::<rusqlite::Result<_>>().map_err(db)
    }
    pub fn library(&self) -> Result<Library> {
        let tx = self.conn.unchecked_transaction().map_err(db)?;
        let tracks = {
            let mut s = tx
                .prepare(&format!("{SELECT} ORDER BY t.added DESC,t.id DESC"))
                .map_err(db)?;
            let it = s.query_map([], row).map_err(db)?;
            rows(it)?
        };
        let mut lists: Vec<Playlist> = Vec::new();
        {
            let mut s=tx.prepare("SELECT p.id,p.name,m.track FROM playlists p LEFT JOIN membership m ON m.playlist=p.id ORDER BY p.id,m.id").map_err(db)?;
            let mut results = s.query([]).map_err(db)?;
            while let Some(r) = results.next().map_err(db)? {
                let id = r.get(0).map_err(db)?;
                if lists.last().map(|p| p.id) != Some(id) {
                    lists.push(Playlist {
                        id,
                        name: r.get(1).map_err(db)?,
                        items: Vec::new(),
                    });
                }
                if let Some(item) = r.get::<_, Option<i64>>(2).map_err(db)? {
                    lists.last_mut().unwrap().items.push(item);
                }
            }
        }
        let roots = self.roots()?;
        tx.commit().map_err(db)?;
        Ok(Library {
            tracks,
            playlists: lists,
            roots,
        })
    }
    /// Return matching IDs only. User text never becomes SQL or a wildcard pattern.
    pub fn search(&self, q: &str) -> Result<Vec<i64>> {
        let lower = q.to_lowercase();
        let tokens: Vec<_> = lower.split_whitespace().take(20).collect();
        if tokens.is_empty() {
            return Ok(self.library()?.tracks.iter().map(|r| r.id).collect());
        }
        let where_clause =
            vec!["instr(t.searchable || ' ' || l.filename, ?) > 0"; tokens.len()].join(" AND ");
        let mut s = self
            .conn
            .prepare_cached(&format!(
                "SELECT DISTINCT t.id FROM tracks t JOIN locations l ON t.id=l.track
                 WHERE (l.missing=0 OR NOT EXISTS (SELECT 1 FROM locations a WHERE a.track=t.id AND a.missing=0))
                 AND {where_clause} ORDER BY t.added DESC,t.id DESC"
            ))
            .map_err(db)?;
        let it = s
            .query_map(rusqlite::params_from_iter(tokens), |r| r.get(0))
            .map_err(db)?;
        rows(it)
    }
    pub fn cover(&self, key: &str) -> Result<Vec<u8>> {
        self.conn
            .query_row("SELECT data FROM covers WHERE hash=?1", [key], |r| r.get(0))
            .map_err(db)
    }
    pub fn favorite(&self, id: i64, on: bool) -> Result<()> {
        if self
            .conn
            .execute("UPDATE tracks SET favorite=?1 WHERE id=?2", params![on, id])
            .map_err(db)?
            == 0
        {
            return Err("Recording not found.".into());
        }
        Ok(())
    }
    pub fn played(&self, id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE tracks SET last_played=unixepoch(),play_count=play_count+1 WHERE id=?",
                [id],
            )
            .map_err(db)?;
        Ok(())
    }
    /// Resolve locations outside the SQLite lock. A remembered path alone does
    /// not prove the file at that path is still the requested recording.
    pub fn candidates(&self, id: i64) -> Result<Candidates> {
        let mut s=self.conn.prepare("SELECT l.path,l.bytes,l.mtime,l.missing,t.digest FROM locations l JOIN tracks t ON t.id=l.track WHERE l.track=? ORDER BY l.missing,l.path").map_err(db)?;
        let it = s
            .query_map([id], |r| {
                Ok(Location {
                    path: PathBuf::from(r.get::<_, String>(0)?),
                    size: r.get(1)?,
                    stamp: r.get(2)?,
                    missing: r.get(3)?,
                    digest: r.get(4)?,
                })
            })
            .map_err(db)?;
        Ok(Candidates(rows(it)?))
    }
    pub fn playable(&self, id: i64) -> Result<PathBuf> {
        self.candidates(id)?.resolve()
    }
    pub fn playlist(&self, id: Option<i64>, name: &str) -> Result<i64> {
        let title = name.trim();
        if title.is_empty() || title.chars().count() > 80 || title.chars().any(char::is_control) {
            return Err("Enter a playlist name from 1 to 80 characters.".into());
        }
        if let Some(key) = id {
            let n = self
                .conn
                .execute(
                    "UPDATE playlists SET name=? WHERE id=?",
                    params![title, key],
                )
                .map_err(db)?;
            if n == 0 {
                return Err("Playlist not found.".into());
            }
            Ok(key)
        } else {
            self.conn
                .execute("INSERT INTO playlists(name) VALUES(?)", [title])
                .map_err(db)?;
            Ok(self.conn.last_insert_rowid())
        }
    }
    pub fn membership(&self, playlist: i64, track: i64, on: bool) -> Result<()> {
        let sql = if on {
            "INSERT INTO membership(playlist,track) VALUES(?,?) ON CONFLICT(playlist,track) DO NOTHING"
        } else {
            "DELETE FROM membership WHERE playlist=? AND track=?"
        };
        self.conn
            .execute(sql, params![playlist, track])
            .map_err(db)?;
        Ok(())
    }
    pub fn delete_playlist(&self, playlist: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM playlists WHERE id=?", [playlist])
            .map_err(db)?;
        Ok(())
    }
    pub fn load<T: for<'de> Deserialize<'de>>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM state WHERE key=?", [key], |r| r.get(0))
            .optional()
            .map_err(db)?;
        raw.map(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
            .transpose()
    }
    pub fn save<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let data = serde_json::to_string(value).map_err(|e| e.to_string())?;
        self.conn.execute("INSERT INTO state(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,data]).map_err(db)?;
        Ok(())
    }
}

pub struct Candidates(Vec<Location>);
struct Location {
    path: PathBuf,
    size: i64,
    stamp: String,
    missing: bool,
    digest: String,
}
impl Candidates {
    pub fn verified(self) -> impl Iterator<Item = PathBuf> {
        self.0
            .into_iter()
            .filter(scan::matches_recording)
            .map(|f| f.path)
    }
    pub fn resolve(self) -> Result<PathBuf> {
        self.verified().next().ok_or_else(|| {
            "File unavailable or changed. Reconnect the drive, rescan, or locate an exact copy."
                .into()
        })
    }
}

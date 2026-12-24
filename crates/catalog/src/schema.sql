-- Files are replaceable locations. All references point at stable recording IDs.
CREATE TABLE IF NOT EXISTS tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    digest TEXT UNIQUE NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT NOT NULL,
    album_artist TEXT NOT NULL,
    genre TEXT NOT NULL,
    year INTEGER,
    track_no INTEGER,
    disc_no INTEGER,
    duration_ms INTEGER NOT NULL,
    artwork TEXT REFERENCES covers(hash),
    favorite INTEGER NOT NULL DEFAULT 0,
    searchable TEXT NOT NULL,
    added INTEGER NOT NULL DEFAULT (unixepoch()),
    last_played INTEGER,
    play_count INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS covers (hash TEXT PRIMARY KEY, data BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS locations (
    path TEXT NOT NULL,
    track INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    bytes INTEGER NOT NULL,
    filename TEXT NOT NULL DEFAULT '',
    mtime TEXT NOT NULL,
    missing INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(track, path)
);
CREATE UNIQUE INDEX IF NOT EXISTS active_path ON locations(path) WHERE missing=0;
CREATE INDEX IF NOT EXISTS artwork_owners ON tracks(artwork);
CREATE INDEX IF NOT EXISTS location_history ON locations(path, missing);
CREATE INDEX IF NOT EXISTS tracks_by_path ON locations(track, missing, path);
CREATE INDEX IF NOT EXISTS by_album ON tracks(album_artist, album, disc_no, track_no);
CREATE TABLE IF NOT EXISTS roots (path TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS playlists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE
);
CREATE TABLE IF NOT EXISTS membership (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    track INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    UNIQUE(playlist, track)
);
CREATE INDEX IF NOT EXISTS playlist_order ON membership(playlist, id);
CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- No plaintext path or song metadata is needed to keep a removed copy
-- out of scheduled rescans. A deliberate import accepts that copy again.
CREATE TABLE IF NOT EXISTS ignored_copies (stamp TEXT PRIMARY KEY);
PRAGMA user_version = 5;

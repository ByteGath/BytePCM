# BytePCM roadmap

The first release is a local Windows build for evaluation. Public releases, Android packages and hosted services are separate milestones.

## 0.1.0 · Windows desktop

- **Library** — File and folder import, drag and drop, folder monitoring and rescan, SQLite persistence, exact-copy grouping, safe relinking, read-only source handling, artwork thumbnails and fallback covers.
- **Listening** — Rust playback for MP3, FLAC, WAV, Vorbis and ALAC, a Windows AAC adapter, seek, volume, an editable queue, shuffle, repeat and a Windows media session.
- **Organization** — Browse albums, songs, artists, genres and folders. Search the catalog, star recordings, create and rename playlists, stop watching a folder or remove library entries.
- **Personalization** — Now Playing, synchronized local LRC files, embedded lyrics, keyboard navigation, an adjustable accent and scale, and light, dark and system themes.
- **Distribution** — Source archive, per-user NSIS installer, portable ZIP, checksums, original-code license and third-party notices.

See [the test record](TESTING.md) for what was verified. The [design study](../design/concept.html) is an early interactive concept. The executable starts empty.

## Before wider distribution

1. Validate interactive install, upgrade and uninstall in a disposable Windows account. Test the oldest supported WebView2 configuration, high DPI, Narrator and physical headset controls. Check Windows N with and without its media components.
2. Exercise device changes, suspend and reconnect, large embedded covers and large libraries. Profile scans and queue rendering with realistic, legally shareable media. Consider paged SQLite queries if the snapshot becomes a bottleneck.
3. Review accessible contrast, startup behavior with a damaged catalog, dependency terms and source provenance. Add signed packages only when a suitable signing process is available.

## Android

Start with local files, [scoped storage and Media3](ANDROID.md). Prove that the app can restore a queue offline, respect audio focus, respond to headset controls and keep working after permissions change. Share portable Rust logic behind a small interface.

## Optional sync and audio tools

- Explore a user-configured Navidrome or Jellyfin adapter and an explicit offline cache. No server, account or internet access should be necessary for a local collection.
- Give sound effects a separate workspace with custom tags, waveform previews and drag-out into video editors. Validate with real editors and preserve source files.
- Measure gapless transitions, output-device negotiation and lossless playback paths before offering advanced audio modes. Keep normal playback simple.

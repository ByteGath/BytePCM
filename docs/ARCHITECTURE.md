# BytePCM · Architecture

**Personal Catalog of Music** · Windows first · Android planned

BytePCM installs with zero tracks. A person chooses folders or files they have permission to use. The catalog, covers, queue and playlists stay on their computer. There is no account, hosted catalog, advertising, telemetry or listening port in the desktop application. No sample music or cover sheet is part of the installer.

## Stack decision

The desktop app uses a Rust workspace with a [Tauri 2](https://v2.tauri.app/concept/architecture/) desktop shell and a small TypeScript and CSS view. WebView2 renders the UI on Windows. All resources ship locally. No CDN fonts, remote art lookup or JS decoding.

| Option | Strength for this project | Cost or limitation |
| --- | --- | --- |
| Tauri 2, Rust and plain TypeScript | Small view layer, standard HTML accessibility and flexible styling. Windows can reuse its WebView2 runtime. | Two toolchains and WebView memory. Platform-specific testing is essential. |
| Tauri 2, Rust and React | Same native core plus familiar components and declarative state. | Adds a runtime and component lifecycle for a relatively small view. Revisit if editor complexity warrants it. |
| [Iced](https://github.com/iced-rs/iced) | Rust throughout, no webview. | More custom work for dense music lists, keyboard semantics and the proposed styling. Test the renderer on older graphics hardware. |
| [Avalonia](https://docs.avaloniaui.net/docs/supported-platforms) and [LibVLCSharp](https://docs.videolan.me/libvlcsharp/) | Mature desktop controls and playback across platforms. | Ships a .NET runtime or requires one to be installed. Native player binaries, plugins and notices need packaging. Less shared Rust. |
| [Electron](https://www.electronjs.org/docs/latest/) | Predictable embedded browser and broad JS tooling. | Bundles Chromium and Node. Larger baseline for a player that stays open all day. |

The browser runs in separate processes. Count their private memory when measuring the desktop footprint. One empty-library snapshot measured about 11 MiB for the native process and 229 MiB with its WebView2 children. See [testing notes](TESTING.md) for context. A larger window adds columns while the interface scale stays fixed.

### Compatibility

The initial target is 64-bit Windows 10 and 11 with [WebView2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/). The [normal Rust MSVC target](https://doc.rust-lang.org/rustc/platform-support/windows-msvc.html) starts at Windows 10. Do not advertise Windows 7/8, 32-bit or a platform that has not been tested. Use an [NSIS installer](https://v2.tauri.app/distribute/windows-installer/) that can run offline when WebView2 is present. Check for missing runtime and document it instead of silently fetching packages. A separate offline runtime distribution requires its own license and size review.

## Responsibilities

| Boundary | Owns | Never owns |
| --- | --- | --- |
| Rust catalog | SQLite migrations, stable track IDs, search, playlist order, favorites and preferences | Window handles or audio device state |
| Rust indexer | User-approved files and roots, bounded scanning, metadata and cover extraction, file changes | Audio editing, renames or deletion of originals |
| Rust transport | Current track, queue, repeat, shuffled history, seek, volume and events | UI components or database migrations |
| Playback adapter | File decoding, device output, end-of-stream and error reports | Choosing the next track or rewriting tags |
| Tauri desktop shell | Pickers, narrow commands, progress, local thumbnails and OS media controls | Network services and arbitrary path reads from the UI |
| TypeScript view | Rendering in batches, shortcuts, focus and theme | Direct disk access or independent queue state |

The native dialog and window drop event supply input paths. The webview sends track IDs for playback, artwork hashes for covers and the name of an already registered folder when stopping a watch. The UI never supplies a new path to open. The navigation filter only admits the local app origin. Its content security policy limits scripts, fonts, images and connections. Only event subscription permissions are enabled in the webview. No HTTP server runs.

### Catalog and file safety

[SQLite via rusqlite](https://github.com/rusqlite/rusqlite) holds separate tables for recordings, locations, source roots, covers, playlists, membership, ignored copies and player preferences. Connections enable foreign keys and write-ahead logging. The indexer, transport and command layer use separate connections. The schema version guards migrations and rejects newer databases.

A single background indexer handles explicit imports and rescans. It subscribes to chosen folders before the initial pass, coalesces filesystem events and retries on later scans if a subscription fails. An individual file never grants access to its siblings. The walker skips links and excludes the app profile. On startup the shell checks the location of the profile, database, journal and webview directory before opening them. For Windows paths, the entry point checks drive type and the parent chain. Only local fixed, removable, optical and RAM disks qualify. These checks prevent common accidental redirects. Concurrent filesystem changes by other software are still possible.

On first import, BytePCM calculates SHA-256 over the whole file. An unchanged size and creation/modification timestamps allow a fast repeat scan. A metadata edit can produce a new ID, and deliberately preserving every timestamp and size can defeat that shortcut. The digest makes a verified move or exact copy reuse the track ID. A swapped path never transfers the previous recording's playlists or stars. Missing locations remain recorded. A disconnected folder keeps its last known status.

The catalog stores a lowercase search field plus each filename. Search uses parameterized literal substring matching for up to 20 terms. SQLite returns matching IDs, and TypeScript draws the filtered library in batches of 80. Full library reads still allocate a metadata snapshot and the queue panel renders the full queue. Profile these before switching to paged queries or [FTS5](https://www.sqlite.org/fts5.html).

[Lofty](https://github.com/Serial-ATA/lofty-rs) extracts available tags. Artwork is decoded into JPEG thumbnails no larger than 640 pixels per edge. Input, pixel, allocation and output limits protect the thumbnail step. Rendering uses a small cache and requests art only when needed. Oversized or missing covers get a local fallback. Lyrics come from a same-stem UTF-8 LRC sidecar or embedded tags. The parser handles multiple timestamps and offsets. All displayed media text is escaped.

Stopping a watch deletes the subscription from the catalog. Existing paths remain known. Removing a recording transactionally drops its references and unreferenced cover, then the player reconciles its queue. Hashes of the removed copies' paths, sizes and times prevent an unchanged copy from being rediscovered on rescan. An explicit import reverses the suppression for that copy. Neither action writes to the original recording.

### Audio and transport

[Rodio](https://github.com/RustAudio/rodio) streams through CPAL using selected [Symphonia](https://github.com/pdeljanov/Symphonia) decoders for MP3, FLAC, PCM WAV, Ogg Vorbis and ALAC in M4A. The Windows adapter uses WinRT MediaPlayer on a local file for raw AAC and the M4A fallback. Availability depends on Windows media features. There is no bundled AAC decoder or DRM support.

The transport worker owns playback state. Native Windows media controls and UI commands both feed it. A separate loader opens candidate copies and decoders. Generation numbers discard stale opens after Stop, Skip or a newer selection. Windows media metadata includes title, artist and album. Position ticks update the UI while periodic checkpoints and a final shutdown save restore the queue and position on the next launch. Volume is saved separately. Playing and loading flags never restore as active.

The queue supports duplicate IDs, order edits, repeat one/all and shuffling upcoming songs. It tracks selection by occurrence. The next button can skip a track in repeat-one mode. A natural end honors repeat one. No hardware-exclusive, gapless or bit-perfect mode is assumed.

### Android and optional servers

Keep the portable core independent of Tauri. Use logical track IDs and source references rather than treating Windows absolute paths as global identities. An Android client can reuse Rust catalog and queue policies via [UniFFI](https://mozilla.github.io/uniffi-rs/latest/), with Kotlin for [system-selected file access](https://developer.android.com/training/data-storage/shared/documents-files) and [Media3 background playback](https://developer.android.com/media/media3/session/background-playback). Evaluate native playback first for reliable lock-screen controls and audio focus. Android must still work with local audio alone.

Later, support an optional user-configured music server. Separate remote credentials, remote metadata and cached audio from the local catalog. Use a documented protocol or independently implemented service. A personal server should require authentication, use encrypted transport and start without public sharing. The desktop and Android libraries must remain useful when it goes offline.

### Licensing

BytePCM uses the [GNU Affero General Public License, version 3 only](../LICENSE). The [CLA](../CLA.md) governs submissions to the upstream project and grants the steward separate rights in each signed contribution. Lock versions and retain applicable notices for distributed dependencies. Symphonia uses MPL 2.0, so identify the exact upstream source and make corresponding covered source available under its original terms, including any changes to those files. See the [Mozilla FAQ](https://www.mozilla.org/en-US/MPL/2.0/FAQ/). Review transitive dependencies and packaging before each public release. System runtimes have their own terms.

Build independently. Use original visuals, controls and text. No Jellyfin code, branding, accounts or mandatory server. A personal media library confers no distribution rights in the user’s media. This document describes engineering choices. Public distribution merits a separate license review.

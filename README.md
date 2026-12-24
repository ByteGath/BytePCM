# BytePCM

**Personal Catalog of Music** is a Windows player for the music you keep on disk. Choose a folder, search your collection, and press play. Your files stay where you put them. BytePCM works offline without an account, subscription or home server.

**Rust** handles playback and library indexing. The Tauri interface uses **TypeScript** and **CSS**.

[AGPLv3 only](LICENSE) · [First launch](docs/images/welcome.png) · [Light theme](docs/images/light-view.png) · [Build](#build-from-source) · [Testing](docs/TESTING.md) · [Contributing](CONTRIBUTING.md)

![Dark library grid with Now playing, the queue and playback controls](docs/images/albums.png)

*This interface test uses fictional albums and artwork. A new library starts empty.* [View all nine cover studies](design/cover-studies.png)

## Run on Windows

[Download the source ZIP](https://github.com/ByteGath/BytePCM/archive/refs/heads/main.zip) and follow the [build instructions](#build-from-source). This repository distributes source. You can build a portable app and installer locally.

Version 0.1.0 targets **Windows x64**. The tested host runs Windows 11. Use a current [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). The app and installer never download it. A Windows N installation may also need Microsoft's media components to play AAC.

After [packaging](docs/TESTING.md#packaging), choose an edition from the generated `dist/AGPL-3.0-only` folder.

- **Portable.** Extract the entire `BytePCM-0.1.0-windows-x64-portable.zip` to a writable local folder on a private drive. Open `BytePCM\BytePCM.exe`. Leave `BytePCM.portable` next to it.
- **Installed.** Run `BytePCM-0.1.0-windows-x64-setup.exe`. The wizard installs for your Windows account and adds a Start menu shortcut. Close BytePCM before updating.

The development build is unsigned. Windows may show an unknown-publisher warning. Check your copy with `Get-FileHash -Algorithm SHA256` and compare with the release's `SHA256SUMS.txt` obtained from a trusted source. If you cannot verify a download, build from reviewed source.

### First listen

1. Choose **Add folder** or **Choose files**, or drop local files and folders into the window. Adding a folder includes its subfolders. Adding a file leaves its neighbors alone.
2. Choose **Albums**, **Songs**, **Artists**, **Genres** or **Folders**. Open an album or click a song. **Ctrl+K** searches the whole catalog by words in titles, artists, albums, genres, years and filenames.
3. Use the heart to mark favorites. Use the song menu for playlists, Play next, Add to queue or Track information. The queue supports moving, jumping and removing. Repeating and shuffling change playback order independently of playlist order.
4. Open **Settings** to change the interface size, accent or theme. Larger windows fit more columns. Narrow windows put the side panel over the library. The app follows the system preference for reduced motion.
5. Use **Import music → Last scan results** for skipped files. **Settings → Rescan** checks again after reconnecting a drive.

**Artists.** Collaborations appear under the first credited artist. Songs keep the full credit, so you can still search for a guest. BytePCM recognizes common separators such as `/`, `;` and `feat.`. A slash can also be part of a band name, so grouping can be imperfect when the tags are ambiguous. Your files stay unchanged.

**Windows taskbar.** Start a track, then hover over the running BytePCM icon on the taskbar. Choose **Previous**, **Play/Pause** or **Next** in the thumbnail, even when the player is minimized. Previous restarts the track after three seconds. While a track is opening, the middle button cancels loading. The controls are disabled until the queue has a selection. Windows must show thumbnail previews for the buttons to appear.

The Windows media session provides common controls such as Play, Pause, Next and Previous. Windows can show the current title, artist and album on system media surfaces. Device buttons and codecs depend on the Windows environment.

### Local lyrics

Press **L** for lyrics. Put `Sunrise.lrc` beside `Sunrise.flac` or use embedded lyric text. A readable, nonempty sidecar takes priority. A timestamped line highlights as the song plays. Click it to seek. Plain lines display without timing. The file should be UTF-8 and at most 256 KiB.

```text
[00:00.00]First light
[00:01.50]Copper sky
[00:03.00]Last light
```

Use lyrics and recordings you have permission to use. There is no lyrics service, scraping or streaming integration.

### Keyboard

| Shortcut | Action |
| --- | --- |
| Ctrl+O / Ctrl+Shift+O | Add files / add a folder |
| Ctrl+K | Focus search |
| Ctrl+, | Open settings |
| Space | Play or pause when a button or field does not have focus |
| Left / Right | Seek five seconds |
| Ctrl+Left / Ctrl+Right | Previous / next |
| Up / Down | Adjust player volume outside scrollable views and form controls |
| Q / L | Toggle the queue / lyrics |
| Alt+Left / Alt+Right | Go back / forward |
| Escape | Dismiss a dialog, clear a search or close a panel |

## Your collection

BytePCM opens music for reading. It never rewrites tags, relocates files or deletes source audio. The SQLite catalog keeps metadata, small artwork previews, locations, favorites, play counts, playlists, queue state and preferences. A restart restores the selection without starting playback.

| Edition | Data location |
| --- | --- |
| Per-user installer | `%LOCALAPPDATA%\io.github.bytegath.bytepcm` |
| Portable marker or `--portable` | `BytePCM-data` next to the executable |

Close the app before backing up the data folder. These two locations are independent. Uninstalling leaves the catalog in place. The catalog contains local paths and listening information in plain text. Keep it private. Avoid sharing a portable folder after you have used it.

- **Copies and moves.** Byte-for-byte copies share one recording. The app remembers each location and tries another verified copy when necessary. Rescan a watched folder after a move, import the new location, or choose **Track information → Locate an exact copy**. A changed tag or a different encode can create a separate entry.
- **Disconnected storage.** Offline folders keep their last known state. Playback can report an unavailable file until you reconnect and rescan. Folders view shows the preferred location for each recording.
- **Stop watching.** This leaves imported music in your catalog. Later rescans still check known paths. A parent folder you also watch can continue discovering new files there.
- **Remove from library.** Confirmation removes the recording's references, including playlist entries, favorites and history. Existing unchanged copies are skipped on automatic rescans. Explicitly import a file or its folder again to bring it back as a fresh recording. Moved or changed copies can also return.
- **Privacy.** BytePCM includes no telemetry, ads, updater, online metadata requests, accounts or listening server. Its UI assets are local. Windows and WebView2 have their own operating-system policies. The app does not configure them.

## Formats and limits

| Tested local audio | Playback |
| --- | --- |
| MP3, FLAC, PCM WAV, Ogg Vorbis | Rust audio path using Rodio and Symphonia |
| ALAC in M4A | Rust audio path |
| AAC in M4A, raw ADTS AAC | Native Windows media support |

Ogg and M4A are containers. Unusual streams, DRM, missing platform decoders and damaged data can still fail. Seeking is approximate for some codecs. This release uses ordinary Windows output. There is no claim of bit-perfect or gapless playback. Oversized or unreadable artwork gets a local fallback.

Use downloaded local files on fixed or removable drives. The scanner skips Windows network paths, mapped remote volumes, reparse points and online-only placeholders. Folder notifications can be missed when storage disconnects. Search covers up to 20 terms. The app loads a metadata snapshot into memory and renders rows in batches. Very large libraries need further profiling.

## Build from source

Use Windows x64 with Visual Studio 2022 C++ Build Tools including MSVC and a Windows SDK, a recent stable [Rust MSVC toolchain](https://www.rust-lang.org/tools/install) (1.94+), [Node.js](https://nodejs.org/) 22 or newer with npm, and WebView2. Only the optional setup packaging script needs Python 3.11+ and NSIS 3.13. No Tauri CLI, server or FFmpeg is needed to play music.

From the project root in PowerShell, use these commands. The first dependency fetch requires a connection or an existing local cache.

```powershell
npm ci --ignore-scripts
cargo fetch --locked --target x86_64-pc-windows-msvc
npm run build:ui
cargo run --locked --offline -p bytepcm -- --portable
```

`npm run build` creates the release executable in Cargo's release directory. For the two Windows packages, source ZIP and checksums see [Packaging and verification](docs/TESTING.md#packaging). The packaging steps include a one-time fetch of three verified dependency notices. Playback never uses this tool.

## Project

- [Architecture and stack choices](docs/ARCHITECTURE.md) explain the Rust core, SQLite, playback adapters and Tauri shell.
- [Roadmap](docs/ROADMAP.md) covers the current desktop build, [Android](docs/ANDROID.md), optional private sync and sound effects.
- [Report a bug or suggest a feature](https://github.com/ByteGath/BytePCM/issues/new). [Contributing](CONTRIBUTING.md) covers testing and pull requests.

## License and contributions

Copyright © 2026 BytePCM contributors. You may use, modify and redistribute BytePCM under the [GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`). BytePCM comes without warranty. Third-party components keep their own terms. Windows packages include `LICENSE.txt` and `THIRD_PARTY_NOTICES.txt`.

- **Personal use.** The license has no household or user limit. Your media and private library data stay yours. This desktop release runs locally. A server is on the roadmap.
- **Sharing changes.** Distributors must meet the license's source and notice requirements. If people interact with your modified version over a network, section 13 requires a prominent, free offer of its corresponding source to those users.
- **Business use.** Companies may use BytePCM under the public license without requesting approval. For different terms, [contact ByteGath](https://github.com/ByteGath/BytePCM/issues/new?title=Licensing%20inquiry) to arrange a private discussion. Keep confidential information out of public issues. No exception is granted by asking.
- **Contributing upstream.** Before we merge a contribution, each contributor must sign the [BytePCM Contributor License Agreement](CLA.md) for the proposed revision. You keep ownership and grant the steward the right to relicense your work, including under paid, proprietary terms. [How to sign](CONTRIBUTING.md#sign-for-your-contribution). No signature is needed to use the player, run a fork or report a bug.

The [design study](design/concept.html) and screenshots use illustrative artwork and fictional albums. No music, commercial cover art or lyric database is included.

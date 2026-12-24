# Testing BytePCM

Run commands from the repository root in PowerShell. See the [Windows build prerequisites](../README.md#build-from-source). This project uses a local database and does not need production media, a test account or an internet connection at runtime.

## Standard suite

```powershell
npm ci --ignore-scripts
cargo fetch --locked --target x86_64-pc-windows-msvc
$env:CARGO_NET_OFFLINE = "true"
npm run test:release
npm run test:contributions
cargo fmt --all --check
cargo clippy --release --workspace --locked --all-targets -- -D warnings
```

Use Python 3.11+ for `npm run test:contributions`, which runs offline tests against synthetic pull requests. No live signatures or GitHub writes are used. For optional style checking, install Prettier 3.10.3 in a local development environment and run `npm run format:check` with it on PATH. The application has no runtime dependency on the formatter.

The standard suite compiles the frontend, runs Node's built-in test runner and tests the Rust workspace. For incremental debugging use `npm test`. On a machine with limited build resources, set `$env:CARGO_BUILD_JOBS = "2"`. Cargo supports a custom `CARGO_TARGET_DIR`. The UI build must precede building the desktop package because Tauri embeds those files.

Four Windows-only tests exercise the AAC startup signal without opening an audio endpoint. They check readiness across multiple cancellation polls, delayed errors, cancellation and expiration of the shared eight-second budget using a shorter test deadline.

The catalog tests construct PCM WAV files in disposable test directories. They check import scope, duplicates, search punctuation, moved and swapped files, replacement at an existing path, disconnected folders, relinking, restart, removal, reimport, stopped watches and the portable profile boundary. No production song is needed.

## Optional Windows integration checks

These tests open an audio endpoint with player volume set to zero. Endpoint changes may still trigger an audible notification from hardware or other software. No system volume changes are required. Run them only when the endpoint is free.

With a trusted FFmpeg executable on PATH, generate fixtures and use a new profile. The fixture command creates short synthesized samples locally. FFmpeg is a test tool and is never packaged with BytePCM.

```powershell
node scripts/fixtures.mjs
$env:BYTEPCM_FIXTURES = (Resolve-Path .local\samples\formats).Path
$run = Join-Path $PWD (".local\desktop-" + [guid]::NewGuid().ToString("N"))
$env:BYTEPCM_TEST_PROFILE = Join-Path $run "bytepcm-test-profile"
cargo test --release --locked -p bytepcm play_pause_seek_silent_fixtures -- --ignored --nocapture
cargo test --release --locked -p bytepcm windows_webview_checks -- --ignored --nocapture
cargo test --release --locked -p bytepcm windows_webview_checks -- --ignored --nocapture
```

Run the desktop test exactly twice on the same fresh profile. The first run uses private copies in a sibling `bytepcm-test-recordings` folder. The second verifies persisted data and removes one test catalog entry. Use a new run directory next time. Never supply a directory containing personal files.

The playback test exercises seven four-second recordings. It checks elapsed time, pause, seek, resume and end-of-stream for each. The desktop test boots a hidden Tauri window with the actual UI, database and playback worker. A command compiled only into Windows tests supplies the fixture directory instead of clicking the native picker. The test also creates and renames a file while a group menu is open, verifies a local LRC seek, reorders the queue and confirms an entry can be removed without being rediscovered by the next scan.

For the optional **taskbar** variant, set `$env:BYTEPCM_TEST_TASKBAR = "1"` before both desktop runs on a fresh profile in an interactive Windows session with Explorer. The test window starts minimized. It waits for Explorer to accept the thumbnail buttons, then sends the button notifications to that test window. It checks the initial state, play, pause, next, previous and stop against the player and thumbnail states. Use `Remove-Item Env:BYTEPCM_TEST_TASKBAR` in the same shell to return to the hidden test.

For a visual check, hover over the running app on the taskbar with a selected track. Check button labels, light and dark taskbar contrast, and a switch between pause and play while minimized. The automated test exercises the native message path and cannot verify how Explorer draws the preview.

The optional timing case creates 3,000 unique, very short WAVs and runs 100 two-term searches.

```powershell
cargo test --release --locked -p bytepcm-catalog synthetic_collection_timings -- --ignored --nocapture
```

## Optional layout suite

`tests/layout.cjs` uses a development-only `playwright-core` (tested with 1.62.1) and an existing Microsoft Edge installation. If needed, provide `playwright-core` on `NODE_PATH` and set `BYTEPCM_EDGE` to an absolute local browser path. Run `npm run test:layout`. No browser download is built into the test.

The suite intercepts the fixture page and serves only local assets. It supplies a fictional in-memory catalog through a mock bridge. It checks the empty and populated screens, navigation, search, queue focus, scroll keys and settings in eleven layout cases from 790 × 535 to 1920 × 1080, including 125% interface size. It writes screenshots to `.local/screens`. Native playback and indexing are covered separately.

## Packaging

Packaging needs Python 3.11 or newer, the locked dependencies from the standard suite and a local copy of [NSIS 3.13](https://github.com/tauri-apps/binary-releases/releases/tag/nsis-3.13). Verify tools before using them. The NSIS ZIP used for 0.1.0 had SHA-256 `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8`.

```powershell
# Prepare the pinned public dependency notices once while online.
python -B scripts/notices.py --prepare
# The package build now runs offline.
python -B scripts/package-windows.py --makensis "C:\path\to\nsis-3.13\makensis.exe"
Get-ChildItem .\dist\AGPL-3.0-only -File | Where-Object { $_.Extension -in '.exe','.zip' } | Get-FileHash -Algorithm SHA256
```

Three upstream license texts are absent from their Rust package archives. The explicit preparation command requests their pinned GitHub blobs over HTTPS, checks each SHA-256 and stores them in `.local/notices`. An offline builder can copy that verified cache. Missing or mismatched notices stop packaging. This helper is separate from the desktop application.

The script rebuilds the UI and the x64 executable, remaps local compiler paths, prepares a restricted payload and compiles `scripts/windows.nsi`. It uses the locked Windows dependency graph to generate notices offline, packages source and portable files from explicit lists and writes `dist/AGPL-3.0-only/SHA256SUMS.txt`. The original source archive contains no local build directories or catalog. The NSIS package checks for an installed [WebView2 Runtime](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). It has no download step.

To verify portable extraction without registering a Windows installation, copy the setup executable to a fresh local test directory. Run it with `/S /PORTABLE`. It creates `BytePCM Portable` beside that copy and refuses to overwrite an existing directory. `/S` alone is intentionally unsupported. Compare all five files with the portable ZIP. Only exercise the normal installation, update and removal flow in a disposable account prepared for that purpose.

## Local validation record · 0.1.0

On one Windows 11 x64 host, with Rust 1.97.1, Node 24.18.0 and Python 3.11.

| Check | Observed |
| --- | --- |
| Rust workspace and TypeScript model | 66 standard Rust tests and 11 Node tests on Windows, including four regression tests for the AAC startup wait |
| Contribution evidence | 38 Python cases passed with synthetic REST data. They exercise signature text, authors, changed heads, edits during review, agreement mismatch and the single-page commit limit |
| Playback through the device | MP3, FLAC, PCM WAV, Ogg Vorbis, ALAC/M4A, AAC/M4A and raw AAC passed at zero player volume |
| Native WebView2 and SQLite | Fresh and reopened profiles passed. The seven fixture copies matched the originals by SHA-256 after testing |
| UI layouts | 11 cases passed using synthetic metadata and artwork. Populated views checked the offline license text against the release license |
| Setup extraction | Portable payload matched the ZIP. Repeated extraction and a silent install without the portable flag were rejected |
| Simulated install, upgrade and removal | A test copy of the installer script redirected registration to an INI file and shortcuts to a local test folder. All three actions succeeded and preserved an unrelated WAV byte for byte |
| Offline reproduction | A fresh extraction of the initial candidate built with empty compiler output and cached dependencies. Its 62 Rust and 7 Node tests passed. Generated UI files matched the packaged build. License notices regenerated identically and all 272 referenced crate archives matched their locked hashes |
| Local executable | Opened in a separate Windows desktop with an empty portable database. Closed normally |
| Resource sample | A fresh portable launch used 10.7 MiB private bytes for the native process and 229.3 MiB including six WebView2 child processes shortly after startup. Memory varies by runtime, GPU and workload |
| Catalog timing | An intermediate build took about 1.46 s for 3,000 short WAVs and 141 ms to rescan them. Median SQL search time was under 1 ms. This excludes UI latency and full album artwork |

These results cover several stages of the same version. The audio-device and desktop playback checks ran on the initial candidate before the AAC timeout correction. The correction was tested with delayed signals without reopening the audio device. These checks verify playback behavior without evaluating listening quality. Physical media keys, interactive file picker use, drag and drop from Explorer, high-DPI hardware, screen readers, the normal registered installer/uninstaller, Windows 10 and other operating systems still need hands-on verification. Code signing and public release are separate steps.

# BytePCM for Android (Planned)

Android is a future [milestone](ROADMAP.md). The current release targets Windows desktop.

## Planned architecture

The Android client is planned as a native Kotlin application built around Android Media3 for playback, media sessions, and notifications. It will reuse the portable Rust crates through [UniFFI](https://mozilla.github.io/uniffi-rs/latest/) to share catalog and queue behavior.

- `bytepcm-catalog` owns recording identity, playlists, favorites, and search rules.
- `bytepcm-media` handles read-only metadata, bounded covers, and plain-text lyric parsing.
- `bytepcm-play-order` defines queue edits, repeat modes, and shuffle order.
- The Kotlin app will own Android UI, permissions, storage access, Media3 playback, and OS lifecycle integration.

Keeping Tauri and platform audio code out of those three crates allows desktop and mobile clients to share consistent catalog behavior.

## Storage handles and library migration

The Windows app stores text file paths in `locations.path` and `roots.path`. Android scoped storage works differently and grants persisted content URI handles from the system file picker instead of unrestricted filesystem paths.

Before an Android client can reuse the catalog database cleanly, the shared layer needs a clear boundary between recording identity and platform storage references.

- Logical tracks already use a stable numeric ID and a content `digest`, which keeps playlists, favorites, and play history independent of any single file path.
- Source locations will need to accept opaque platform handles alongside desktop paths, with root grants mapped to persisted URI permissions on Android.
- Code that reads tags, artwork, or audio will need alternatives to direct `std::fs` access or Windows path separators.
- Library migration must upgrade schema versions safely, preserve user curation when audio matches by content digest, and leave tracks visible as unavailable when a URI grant is revoked or an external drive is missing instead of deleting references.

## Optional sync

Android playback must work completely offline with local files alone and no server or account.

If optional sync is added in a later milestone, it will stay disabled by default and live behind a separate adapter for a user-configured server (such as the Navidrome-compatible or Jellyfin-compatible options noted in the roadmap).

- Store remote credentials, remote metadata, and offline cache entries separately from the local catalog.
- Require explicit user action to cache or remove remote tracks.
- Deleting a cached copy must never affect the original file on the source library.
- Handle revoked access, conflicts, and missing networks without blocking local playback.

## Lifecycle and audio focus

Using native Media3 sessions avoids duplicating platform playback behavior inside a webview. The planned Kotlin layer should handle Android lifecycle transitions directly.

- Acquire and release audio focus properly across interruptions, ducking requests, and calls.
- Pause playback when audio output becomes noisy, such as when headphones disconnect.
- Respond consistently to lock-screen controls, notification actions, Bluetooth controls, and wired headset buttons through the shared queue state.
- Persist the current selection and position across process death and device restarts without autoplaying unexpectedly.
- Avoid blocking the main thread or playback thread on scanning, hashing, or cover decoding.

## Planned testing approach

When mobile work begins, reuse the existing Rust unit tests for catalog, media, and play-order behavior and add binding checks across the UniFFI boundary.

On Android emulators and physical devices, verify these scenarios with synthetic, rights-cleared fixtures.

- Initial import from system-selected folders and individual files.
- Revoked, modified, or expired URI permissions and missing storage.
- Device restarts, process termination, and state restoration.
- Interrupted playback, audio focus changes, headset disconnects, and lock-screen controls.
- Offline operation with no network connection and large collections under constrained memory.
- Privacy hygiene in crash logs and bug reports, keeping paths, lyrics, and personal library metadata redacted.

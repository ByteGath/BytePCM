# Contributing to BytePCM

BytePCM (Personal Catalog of Music) is a local-first music player. The current Windows desktop MVP uses Tauri 2, Rust, TypeScript, and CSS with locked local dependencies.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the design boundaries, [docs/ROADMAP.md](docs/ROADMAP.md) for milestones, and [docs/ANDROID.md](docs/ANDROID.md) for the planned mobile client. See [Testing and packaging](docs/TESTING.md) for repeatable commands and known gaps.

## Sign for your contribution

Bug reports, suggestions and independent forks need no signature. Upstream submissions use the [AGPLv3-only public license](LICENSE) and a separate [Contributor License Agreement](CLA.md). Read it before investing time in a patch. Signing gives ByteGath broad, nonexclusive rights to relicense your contribution, including commercially and without source disclosure. You keep your copyright. A signature on one revision does not cover later edits.

1. Open a pull request to `main`. Identify other authors and third-party material. Don't post personal records or contact details.
2. Read [CLA v1.0](https://github.com/ByteGath/BytePCM/blob/main/CLA.md) on the upstream main branch and review the exact changes. If someone else controls rights, arrange written authorization with the steward before inclusion. A public [rights inquiry](https://github.com/ByteGath/BytePCM/issues/new?title=Contributor%20rights%20inquiry) can request a private channel.
3. From a trusted copy of upstream main, run `python -B scripts/cla.py 42 --statement` with your PR number. This reads public metadata and prints a statement. It never posts anything or runs the proposed code. You can also use the template below without running a script.
4. If you agree, fill in the PR number and its full 40-character head commit ID. Post the complete statement as a **new, standalone PR comment** from your own account. Omit code fences, signatures and extra lines. Each author signs personally. Post a fresh comment if the head changes or a correction is needed.

```text
I have read and agree to the BytePCM CLA v1.0 (SHA-256 f37254e78e56eb344e38ae7913600bd1176f4fa5dc10a66ded3fe85f1ea806e2) for ByteGath/BytePCM#[number] at [head commit]. I sign for my contributions and confirm my authority to grant these rights, including commercial relicensing.
```

The digest identifies the UTF-8 agreement with LF line endings. The PR number and head commit come from the upstream pull request. No legal names, emails or personal documents are requested in the public comment. For co-authored commits or organizational rights, the [maintainer review process](docs/CONTRIBUTIONS.md) requires extra verification.

## Repository layout

- `crates/catalog` owns the SQLite schema, migrations, indexing, playlists, favorites, and preferences.
- `crates/media` handles read-only tag extraction, bounded embedded cover decoding, and lyric loading.
- `crates/play-order` manages queue order, repeat modes, and shuffle state.
- `src-tauri` provides the Tauri 2 desktop shell, native file dialogs, background indexing, audio playback, and OS media controls.
- `ui` contains the plain TypeScript and CSS frontend.
- `tests` holds Node-based tests for the UI model logic.
- `scripts` contains build assembly, icon generation, and optional synthetic fixture helpers.

## Local setup and checks

Start with the [Windows prerequisites](README.md#build-from-source) and Python 3.11+ for the contribution checks. Fetch the locked dependencies once, then run the local checks.

```sh
npm ci --ignore-scripts
cargo fetch --locked --target x86_64-pc-windows-msvc
npm run test:contributions
npm test
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

`npm test` builds the UI, runs the Node tests under `tests/`, and executes `cargo test --workspace --locked`.

## Core principles

- Keep the app usable with no account, cloud service, or external network dependency. Ship all application assets locally.
- Never modify, rename, or delete original audio files. Treat file paths and source handles as replaceable references to read-only media.
- Preserve locked dependency files (`Cargo.lock` and `package-lock.json`) unless a change intentionally updates a dependency.
- Keep pull requests focused on a clear problem and avoid introducing external services or telemetry.
- Note any licensing implications when touching distributed dependencies or media codecs.

## Fixtures and accessibility

- Use synthetic, rights-cleared fixtures for tests and manual checks. The helper in `scripts/fixtures.mjs` generates short sine-wave studies into `.local/samples/formats` and never reads personal music.
- Keep personal audio files, local SQLite databases, logs, and screenshots of private libraries out of Git.
- Maintain keyboard accessibility across views and controls. Ensure visible focus states, accurate labels, sensible tab order, and support for reduced motion and both light and dark themes.

## Privacy in issues and pull requests

Protect listener privacy when filing reports or sharing debugging material.

- Redact local file paths, usernames, folder names, and drive layouts from logs and stack traces.
- Do not paste personal lyrics, cover art, or full library exports into issues or pull requests.
- Reproduce bugs with synthetic fixtures whenever possible and report the OS version, build state, and steps to reproduce.

## Before opening a pull request

Explain what a listener would notice, the smallest way to reproduce the problem and which tests you ran. Include a regression test when practical. A UI change benefits from screenshots in light and dark themes with an invented catalog. List any platforms or input devices you could not check. Discuss major playback, network or schema changes before writing a large patch.

Do not add personal details to test media. Keep dependency changes small and check the generated notices. A maintainer will check the signatures, rights and proposed code before approval. See the [review checklist](docs/CONTRIBUTIONS.md).

# Stash

**An instant, keyboard-first scratchpad for Windows.** Press `Ctrl+Space`, capture a thought, and get back to work.

Stash is a tiny native Windows app built with Rust, raw Win32 and GDI. There is no webview, no Electron, no GPU renderer and no background service. It starts hidden in the tray, stays out of the taskbar and Alt+Tab switcher, opens instantly, searches locally with SQLite FTS5, and stays out of your way.

| Dark | Light |
| --- | --- |
| ![Search in dark theme](docs/ui-refresh/01-dark-search.png) | ![Search in light theme](docs/ui-refresh/09-light-search.png) |
| ![Editor in dark theme](docs/ui-refresh/04-dark-editor.png) | ![Editor in light theme](docs/ui-refresh/10-light-editor.png) |

## Features

- **Instant palette** — global `Ctrl+Space` shows and hides Stash; falls back to `Ctrl+Shift+Space` if the primary hotkey is taken.
- **Fast local search** — ranked exact title, title prefix, partial title and content matches, with pinned entries first, phrase/relevance ordering, recency tie-breaks and highlighted matches.
- **Quick capture** — `Ctrl+N` opens a blank note; typing autosaves after 400 ms and a crash-recovery draft is written after 200 ms.
- **Create from search** — press `Enter` on the Create row to turn the query into a new note.
- **Smart paste** — short single-line paste stays in Search; multiline or >200-character paste opens a new Editor draft; paste inside the Editor inserts normally.
- **Copy and close** — `Ctrl+Enter` copies the current note to the clipboard and hides Stash.
- **Tray integration** — Open, New entry, Start with Windows and Quit. `Alt+F4` and focus loss hide to the tray instead of quitting.
- **Out of the way** — hidden from the taskbar and the Alt+Tab switcher; lives in the tray and appears only when summoned with `Ctrl+Space` or the tray icon.
- **Installer and portable builds** — a Windows installer adds Start Menu integration, an optional Desktop shortcut and a data-preserving uninstaller; portable ZIP and standalone executable are also available.
- **Original app and tray icon** — a cream note tucked into an amber pocket on a graphite tile, embedded in the executable, installer, shortcuts and tray.
- **Light and dark themes** — follows the Windows app theme and updates live.
- **Single instance** — launching Stash again exits cleanly and leaves the running instance alone.
- **Local-first storage** — one SQLite database in `%APPDATA%\Stash`; no account, no network, no telemetry.
- **Tiny footprint** — ~1.5 MB executable, ~19 MB working set when open (~14 MB hidden), 0 ms idle CPU, no GPU modules.

## Keyboard shortcuts

| Shortcut | Where | Action |
| --- | --- | --- |
| `Ctrl+Space` | Global | Show or hide Stash (fallback: `Ctrl+Shift+Space`) |
| `Ctrl+N` | Search / Editor | New note (flushes the current note first) |
| `Enter` | Search | Open the selected note, or create a note from the query on the Create row |
| `↑` / `↓` | Search | Move selection (wraps) |
| `Esc` | Search | Hide Stash |
| `Esc` | Editor | Save and return to Search |
| `Ctrl+Enter` | Editor | Copy the note to the clipboard and hide Stash |
| `Ctrl+V` / `Shift+Insert` | Search | Paste; short single-line text stays in Search, multiline or >200 characters opens a new draft |
| `Ctrl+V` | Editor | Insert clipboard text |
| `Ctrl+A` | Search / Editor | Select all |
| `Ctrl+C`, `Ctrl+X`, `Ctrl+Z`, `Ctrl+Y` | Editor | Standard text editing |
| `Alt+F4` | Any | Hide Stash to the tray |
| Mouse wheel | Search | Scroll results |

## What's new in 1.0.2

- Closing Stash with `Esc` no longer plays a Windows beep. Handled key presses no longer leak their follow-up control character to the native edit control.
- Includes the 1.0.1 release: Windows installer (`Stash-Setup-v1.0.2.exe`) with a Start Menu shortcut, optional Desktop shortcut, Windows Search / App Paths registration, graceful upgrade/uninstall and data-preserving uninstall defaults; the original Stash app and tray icon embedded in the executable, installer, shortcuts and tray; and Alt+Tab/taskbar exclusion while `Ctrl+Space`, the tray menu, focus-loss hiding and keyboard navigation keep working.

## Installation

### Installer (recommended)

1. Download `Stash-Setup-v1.0.2.exe` from the [Releases](../../releases) page.
2. Run the installer. It installs Stash to `C:\Program Files\Stash`, adds a **Stash** shortcut to the Start Menu (discoverable from Windows Search), and offers an optional Desktop shortcut on the Additional Tasks step.
3. Leave **Launch Stash** checked to start it, then press `Ctrl+Space` to open the palette.

To uninstall, use **Windows Settings → Apps → Installed apps → Stash** (or **Apps & features**). The uninstaller asks whether to also delete your notes, settings and logs: **No** is the default, so `%APPDATA%\Stash` and `%LOCALAPPDATA%\Stash` are kept for a future installation unless you explicitly choose **Yes**. Silent uninstalls (`unins000.exe /VERYSILENT`) keep your data. Uninstalling also removes the shortcuts, App Paths registration and the **Start with Windows** autostart entry, and gracefully closes Stash if it is running.

### Portable

1. Download `Stash-v1.0.2-windows-x64.zip` from the [Releases](../../releases) page, or the standalone `stash.exe`.
2. Extract the archive and run `stash.exe`.
3. Press `Ctrl+Space` to open Stash.

Stash supports Windows 10 (2004+) and Windows 11 x64. The release binaries are **not code-signed**, so Windows SmartScreen may show a warning on first launch. Verify downloads against `SHA256SUMS.txt`:

```powershell
Get-FileHash .\Stash-Setup-v1.0.2.exe -Algorithm SHA256
Get-FileHash .\Stash-v1.0.2-windows-x64.zip -Algorithm SHA256
Get-FileHash .\stash.exe -Algorithm SHA256
```

### Build from source

Prerequisites:

- Windows 10 or 11 (x64)
- [Rust](https://rustup.rs/) stable (the repository pins `stable` in `rust-toolchain.toml`)
- Visual Studio Build Tools with the **Desktop development with C++** workload and a Windows SDK (`rc.exe`/`mt.exe` are used to embed the manifest)

```powershell
cargo build --release -p stash-app
.\target\release\stash.exe
```

For development, `cargo run -p stash-app` builds and runs the debug binary.

## Usage

- **First launch:** Stash starts hidden in the notification area. Press `Ctrl+Space` to open it.
- **Taskbar and Alt+Tab:** Stash is a tray app and is intentionally absent from the taskbar and the Alt+Tab switcher; use `Ctrl+Space` or the tray icon to open it.
- **Data location:** `%APPDATA%\Stash\stash.db` (SQLite, WAL mode).
- **Logs:** `%LOCALAPPDATA%\Stash\logs\stash.log`.
- **Backup:** quit Stash from the tray, then copy `stash.db` (and any `stash.db-wal` / `stash.db-shm` files if present).
- **Reset:** quit Stash and delete `%APPDATA%\Stash`.
- **Start with Windows:** tray menu → **Start with Windows**. This writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Stash`.
- **Quit:** tray menu → **Quit Stash**.

## Search

Search runs locally against SQLite FTS5 and is deterministic:

1. **Exact title** (case-insensitive, Unicode-aware)
2. **Title prefix**
3. **Partial title** (substring, including punctuation)
4. **Content match** (FTS5 prefix tokens, all query terms required)

Within a tier, results are ordered by:

1. Pinned entries first
2. Literal phrase match (for multi-word and punctuation-heavy queries)
3. Relevance — `bm25` for content matches, a small deterministic score for pinned entries
4. Most recently updated
5. Highest entry id

Additional behaviour:

- Multi-word queries require every term; contiguous phrase matches rank above scattered token matches.
- Punctuation-heavy queries such as `--force-with-lease`, `origin/main`, `v1.2.0` and `docker-compose.yml` rank the literal phrase first.
- Punctuation-only queries such as `--` fall back to a literal content scan; queries with no alphanumeric tokens never reach FTS5 syntax.
- `tag:name` filters can be combined with text and with each other (`tag:work tag:ideas release`).
- Empty, whitespace-only and bare `tag:` queries return the recent list (pinned first, then newest).
- Results are de-duplicated by entry id and capped at 60 in the palette.
- Matching text is highlighted in titles and previews; previews are centered on the first content match.

### Search benchmark

The benchmark is a dependency-free example in `stash-core`:

```powershell
cargo run --release -p stash-core --example search_bench -- 1000 10000 100000
```

It builds deterministic in-memory databases and runs 31 measured iterations after 3 warm-ups for 18 query shapes. Full per-query results are in [`docs/search-benchmark.txt`](docs/search-benchmark.txt).

| Entries | p50 (all queries) | p95 (all queries) | Slowest query (p50 / p95) |
| ---: | ---: | ---: | --- |
| 1,000 | 1.00 ms | 3.37 ms | single char: 3.47 / 3.88 ms |
| 10,000 | 2.64 ms | 6.78 ms | multi-word common: 6.96 / 8.16 ms |
| 100,000 | 1.72 ms | 53.55 ms | no-match punctuation-only: 79.40 / 86.68 ms |

At 100,000 entries, exact title, title prefix, common-token and multi-word queries are ~1–2 ms; punctuation-heavy queries are ~12–16 ms; partial-title queries are ~24 ms. The worst case is a punctuation-only query with no matches (`:::`), which scans content and takes ~80 ms.

Before the search rework, the same 100,000-entry benchmark measured **p50 50.97 ms / p95 143.62 ms** (exact title 44.4 ms, punctuation literal 126.1 ms, no match 123.7 ms, empty 27.5 ms).

## Performance

Stash is measured with `K32GetProcessMemoryInfo` (`PROCESS_MEMORY_COUNTERS_EX2`). Working Set includes shared Windows DLL pages; Private Working Set is the app's own physical footprint; Private Bytes is committed private memory.

| State | Before: WS / Private WS / Private Bytes | After: WS / Private WS / Private Bytes |
| --- | ---: | ---: |
| Hidden | 12.72 / 1.45 / 3.45 MB | **12.84 / 1.48 / 3.52 MB** |
| Search open (12 notes) | 18.13 / 3.57 / 4.27 MB | **18.28 / 3.68 / 4.29 MB** |
| Editor open | 18.13 / 3.57 / 4.27 MB | **18.28 / 3.68 / 4.29 MB** |

- **Executable:** ~1.56 MB (`1,562,112` bytes), single file, including the embedded icon and version resources.
- **Idle CPU:** 0 ms over 4 s in Search; 0 ms over 3 s in Editor.
- **Modules:** 35 loaded, **zero graphics/GPU modules** (no `atio6axx`, `amdxc64`, `opengl32`, `d3d*`, `dxgi`, `d2d*`, `dwrite`, `gdiplus` or `vulkan`).
- **Show/hide stability:** over 5,000 show/hide cycles, GDI objects, USER objects and handles stay flat and working set stays ~19 MB; see [`docs/performance.md`](docs/performance.md) for the full measurement log.
- **Large databases:** recent-list and exact/prefix title lookups use indexes; the 100,000-entry benchmark above covers search latency.

The memory target is under 50 MB working set. On 1.0.x, with the embedded icon resources and hidden Alt+Tab owner window, the same measurement reads **13.74 / 1.59 / 3.61 MB** hidden and **19.05 / 3.68 / 4.27 MB** with the palette open (1 note); idle CPU remains 0 ms over 4 s in both states, with 31 modules and zero graphics/GPU modules. Stash therefore stays around 19 MB when open and ~14 MB hidden.

## Technology stack

- **Language:** Rust 2021 (MSRV 1.85)
- **Storage:** SQLite via `rusqlite` 0.44 (bundled), FTS5 (`unicode61` + `trigram`), WAL mode, embedded migrations
- **Hashing:** `blake3` for duplicate-content detection
- **Windows shell:** `windows` 0.101 — raw Win32, GDI, DWM, uxtheme, shell tray APIs
- **Rendering:** 32-bit DIB with CPU-antialiased rounded primitives and GDI ClearType text; native subclassed `EDIT` controls for search and editor input
- **Build:** `embed-resource` embeds the Win11 manifest (Common Controls v6, PerMonitorV2, long-path aware), app/tray icon resources and version information
- **No GUI framework, no GPU renderer, no webview, no async runtime**

### Project structure

```text
crates/
  stash-core/          SQLite store, migrations, FTS5 search, drafts, settings
    migrations/        0001_init.sql, 0002_search.sql
    examples/          search_bench.rs
    tests/             store.rs, search.rs
  stash-app/           Win32 shell and GDI UI
    src/app.rs         window, message loop, hotkey, tray, EDIT subclass, painting
    src/state.rs       pure Search/Editor state machines and timers
    src/ui/            theme tokens, GDI canvas, views
    src/platform/      DWM, clipboard, icon, paths, autostart, single instance
    stash.rc           manifest, icon resources and version info
assets/icon/           SVG masters, multi-resolution ICOs, PNG ladder, wizard art
installer/             Inno Setup script (Stash-Setup-v<version>.exe)
docs/                  screenshots, benchmark output, performance log, icon preview
prototypes/            standalone Win32 prototype (not part of the workspace)
.github/workflows/     CI and release workflows
```

## Development

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p stash-app
```

To build the Windows installer (after the release executable), install [Inno Setup 6](https://jrsoftware.org/isdl.php) and run:

```powershell
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" /DAppVersion=1.0.2 installer\stash.iss
```

The installer is written to `dist\Stash-Setup-v1.0.2.exe`. The wizard artwork and icons are regenerated from `assets/icon/` with Node and `sharp` (see [`assets/icon/README.md`](assets/icon/README.md)); `sharp` is not a project dependency.

The ignored autostart round-trip test touches and restores `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`:

```powershell
cargo test -p stash-app autostart_roundtrip -- --ignored
```

CI runs formatting, Clippy, tests and a release build on `windows-latest` for pushes to `main` and pull requests. Pushing a version tag such as `v1.0.2` runs the release workflow: it verifies the tag matches the workspace version, runs the checks, builds the release executable, compiles the Inno Setup installer, packages a portable zip, generates SHA-256 checksums for the installer, portable zip and standalone executable, and publishes a GitHub Release.

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for guidelines and the manual QA checklist.

## Known limitations

- Windows 10/11 x64 only.
- Release binaries are not code-signed.
- Plain-text notes only; no Markdown rendering, images or attachments.
- No cloud sync, accounts or encryption at rest; the database is a local SQLite file.
- Native `EDIT` selection uses the Windows accent color, not the Stash amber accent.
- Dark native menus use undocumented uxtheme ordinals with a graceful fallback to system styling.
- The editor uses native keyboard/wheel scrolling and has no custom visible scrollbar.
- Automated QA covers a single 1920×1080 display; multi-monitor and mixed-DPI setups are not exhaustively tested.
- Punctuation-only queries with no matches are the slowest search case (~80 ms at 100,000 entries).

## Contributing

Contributions are welcome. Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) first.

## License

Stash is dual-licensed under either of

- [MIT license](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

at your option. See [`LICENSE`](LICENSE) for the full notice.

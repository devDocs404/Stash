# Contributing to Stash

Thanks for taking the time to improve Stash. This project is intentionally small, native and fast; contributions should keep it that way.

## Ground rules

- **Windows-first.** Stash targets Windows 10/11 x64 and uses raw Win32 + GDI.
- **No GUI frameworks or GPU renderers.** Do not add egui, eframe, Tauri, Qt, Electron, WebView2, Direct2D, DirectWrite, GDI+, Skia or similar.
- **Keep dependencies minimal.** `stash-app` depends only on `stash-core`, `anyhow`, `log` and `windows`; `stash-core` uses bundled SQLite via `rusqlite`, `blake3` and `thiserror`. Justify any new dependency in the pull request.
- **Preserve the keyboard-first behaviour.** Global `Ctrl+Space`, `Ctrl+N`, `Esc` flows, autosave/draft timings, crash recovery, Create-on-Enter, paste routing, `Ctrl+Enter` copy-and-hide, focus-loss hide, `Alt+F4` hide-to-tray, single instance, tray actions and the hotkey fallback must keep working.
- **No unrelated features or cosmetic churn.** Keep pull requests focused.

## Development setup

Prerequisites:

- Windows 10 or 11 (x64)
- [Rust](https://rustup.rs/) stable (the repository pins `stable` in `rust-toolchain.toml`)
- Visual Studio Build Tools with the **Desktop development with C++** workload and a Windows SDK (provides `rc.exe`/`mt.exe` for the embedded manifest and the MSVC linker)
- [Inno Setup 6](https://jrsoftware.org/isdl.php) (only needed to build the Windows installer)

Build and run:

```powershell
cargo run -p stash-app
```

Release build:

```powershell
cargo build --release -p stash-app
.\target\release\stash.exe
```

## Checks before opening a pull request

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The ignored autostart round-trip test touches `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` and restores it. Run it only when you want to verify that path:

```powershell
cargo test -p stash-app autostart_roundtrip -- --ignored
```

## Search benchmark

The search benchmark is a dependency-free example in `stash-core`:

```powershell
cargo run --release -p stash-core --example search_bench -- 1000 10000 100000
```

It builds deterministic in-memory databases and reports p50/p95 latency for exact title, prefix, substring, content, multi-word, punctuation-heavy, case-insensitive, empty, invalid, tag and large-result queries. Record before/after numbers when changing search.

## Manual QA checklist

Automated tests cover state machines, storage, migrations and search ranking. Before merging UI or shell changes, also verify on Windows:

- `Ctrl+Space` shows and hides the palette instantly, including repeatedly after using `Alt+Tab`.
- Stash does not appear in the taskbar or the `Alt+Tab` switcher, whether hidden or while the palette is open.
- The app and tray icons display correctly in Explorer, the Start Menu shortcut, the installer and the notification area.
- The installer installs to Program Files, creates the Start Menu shortcut (and optional Desktop shortcut), launches Stash, and the uninstaller keeps notes by default while removing app files, shortcuts, App Paths and the autostart value.
- `Ctrl+N` opens a blank note; typing autosaves after ~400 ms; the recovery draft is written after ~200 ms.
- `Esc` in the editor returns to search; `Esc` in search hides the palette.
- Pressing `Enter` on the Create row creates a note from the query.
- `Ctrl+Enter` copies the note and hides the palette.
- Short single-line paste stays in Search; multiline or >200-character paste opens an Editor draft; paste inside the Editor inserts.
- Clicking another window hides the palette; `Alt+F4` hides it to the tray.
- Launching a second instance exits cleanly.
- Tray menu: Open, New entry, Start with Windows (toggles the registry value), Quit.
- Light/dark theme follows Windows and updates live.
- No new graphics/GPU modules are loaded, idle CPU stays at ~0, and memory stays well under 50 MB.

## Code layout

- `crates/stash-core` — SQLite store, migrations, FTS5 search, drafts, settings, title derivation. No Win32 code.
- `crates/stash-app/src/state.rs` — pure Search/Editor state machines and timers, unit-tested without a window.
- `crates/stash-app/src/app.rs` — Win32 window, message loop, hotkey, tray, EDIT subclass, painting orchestration.
- `crates/stash-app/src/ui/` — theme tokens, GDI canvas primitives and views.
- `crates/stash-app/src/platform/` — DWM, clipboard, icon, paths, autostart, single instance.
- `assets/icon/` — original SVG masters, multi-resolution ICOs, PNG ladder, installer wizard art and the reproducible Node renderer.
- `installer/` — Inno Setup script for `Stash-Setup-v<version>.exe`.
- `prototypes/win32-proto` — standalone benchmark prototype, not part of the root workspace.

## Reporting bugs

Open an issue with:

- Windows version and display/DPI setup
- Steps to reproduce
- Expected and actual behaviour
- Whether the problem happens in light or dark theme
- Any relevant lines from `%LOCALAPPDATA%\Stash\logs\stash.log`

Please do not attach your `stash.db` unless you are comfortable sharing its contents.

## License

Stash is dual-licensed under MIT OR Apache-2.0, at your option. By contributing, you agree that your contributions are dual-licensed under the same terms, without any additional terms or conditions.

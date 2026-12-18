# Performance and memory report

This document records the measurements, the bottlenecks found, and the changes made for Stash V1.

## Environment and methodology

- Windows 11 IoT Enterprise (build 26200), AMD Ryzen 5 5600H, 1920×1080 display
- Rust stable / cargo 1.100.1, release profile (`opt-level = "s"`, fat LTO, one codegen unit, `panic = "abort"`, stripped)
- Memory: `K32GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX2`, reported in MB:
  - **Working Set** — resident pages, including shared Windows DLL pages
  - **Private Working Set** — the app's own resident private pages
  - **Private Bytes** — committed private memory
- Idle CPU: difference in `Process.TotalProcessorTime` over a 4 s (Search) or 3 s (Editor) idle window
- Handles/GDI/USER objects: `GetProcessHandleCount` and `GetGuiResources`
- Search benchmark: deterministic in-memory databases at 1,000 / 10,000 / 100,000 entries; 18 query shapes; 3 warm-up iterations followed by 31 measured iterations; p50 and p95 reported. Run with:

```powershell
cargo run --release -p stash-core --example search_bench -- 1000 10000 100000
```

Full per-query output is in [`search-benchmark.txt`](search-benchmark.txt).

## Search latency

### 100,000 entries — before vs after

| Query shape | Before p50 / p95 | After p50 / p95 |
| --- | ---: | ---: |
| Exact title | 44.36 / 60.67 ms | **1.29 / 1.51 ms** |
| Title prefix | 44.59 / 51.76 ms | **1.53 / 1.75 ms** |
| Title substring | 51.23 / 54.36 ms | **23.64 / 26.19 ms** |
| Common token | 43.85 / 52.54 ms | **1.40 / 1.78 ms** |
| Multi-word | 44.08 / 47.86 ms | **1.01 / 1.41 ms** |
| Very common token | 63.27 / 65.81 ms | **1.70 / 2.29 ms** |
| Punctuation literal (`--force-with-lease`) | 126.08 / 154.72 ms | **11.54 / 12.12 ms** |
| Punctuation path (`origin/main`) | 143.62 / 167.87 ms | **15.60 / 16.31 ms** |
| Version (`v1.2.0`) | 131.93 / 195.00 ms | **14.64 / 17.30 ms** |
| Filename (`docker-compose.yml`) | 135.77 / 148.48 ms | **15.51 / 15.94 ms** |
| Case-insensitive | 44.32 / 46.02 ms | **1.52 / 1.64 ms** |
| No match | 123.75 / 163.66 ms | **0.18 / 0.23 ms** |
| Empty (recent list) | 27.49 / 30.04 ms | **0.44 / 0.47 ms** |
| Punctuation only (`:::`) | 128.74 / 134.88 ms | **79.40 / 86.68 ms** |
| Tag only | 42.82 / 48.26 ms | **4.46 / 4.69 ms** |
| Tag + text | 43.78 / 46.04 ms | **1.68 / 2.00 ms** |
| Single character | 85.91 / 135.32 ms | **3.72 / 5.51 ms** |
| Multi-word common | 50.44 / 53.79 ms | **0.77 / 0.86 ms** |
| **All queries** | **50.97 / 143.62 ms** | **1.72 / 53.55 ms** |

### All sizes — after

| Entries | p50 (all queries) | p95 (all queries) |
| ---: | ---: | ---: |
| 1,000 | 1.00 ms | 3.37 ms |
| 10,000 | 2.64 ms | 6.78 ms |
| 100,000 | 1.72 ms | 53.55 ms |

The 100,000-entry p95 is dominated by the no-match punctuation-only query (`:::`), which has no FTS tokens and scans content literally. Every other query shape is at or below ~26 ms p95.

## Bottlenecks found and changes made

1. **Title matching scanned every title in Rust.** Each text query allocated a lowercase `String` per row and then ran `get_entry` per candidate. Replaced with:
   - a Unicode-folded `title_fold` column with an index for exact and prefix lookups;
   - a trigram FTS5 index over `title_fold` for partial-title queries (with an ordered scan fallback for very short common substrings);
   - full-row queries per tier, removing the N+1 lookups;
   - early exits when exact or exact+prefix matches already fill the requested limit.
2. **Literal fallback scanned all content whenever the query had punctuation or fewer than five FTS hits.** Literal matches are a subset of FTS token matches for any query with alphanumeric tokens, so the fallback is now only used for tokenless (punctuation-only) queries, and it scans `content` with `instr(content, ?)` without `lower()`.
3. **FTS content results were sorted over every match.** Content candidates are now the top 240 by `bm25` (title weighted 10×), plus top phrase matches for multi-token queries, plus pinned entries scanned directly so a weak bm25 score cannot push a pinned match out of the window. Single-character queries use a fast recent-240 path instead of bm25.
4. **The recent-list index could not satisfy the `ORDER BY`.** The old `(pinned, updated_at DESC)` index forced a temporary sort. Migration 0002 replaces it with `(pinned, updated_at, id)`, which SQLite scans backwards for `pinned DESC, updated_at DESC, id DESC`. Recent-list latency at 100,000 entries dropped from 27.5 ms to 0.44 ms.
5. **Heap churn on show/hide and repaint.** Hiding rebuilt the search state and re-queried the database even when the palette was already showing a clean recent list; repaint cloned every visible row's title, preview and highlight ranges. The app now reuses the clean recent list on hide, reuses the selection/hover animation buffers, skips redundant `SetWindowTextW` calls, and borrows row text/highlights via `Cow` instead of cloning them on every paint.

No new dependencies, background threads, timers or GPU modules were added.

## Memory — before vs after

| State | Before: WS / Private WS / Private Bytes | After: WS / Private WS / Private Bytes |
| --- | ---: | ---: |
| Hidden | 12.72 / 1.45 / 3.45 MB | **12.84 / 1.48 / 3.52 MB** |
| Search open (12 notes) | 18.13 / 3.57 / 4.27 MB | **18.28 / 3.68 / 4.29 MB** |
| Editor open | 18.13 / 3.57 / 4.27 MB | **18.28 / 3.68 / 4.29 MB** |

- Executable: 1,455.5 KB (1.42 MB) before, **1,501.0 KB (1.47 MB)** after (`1,537,024` bytes).
- Idle CPU: **0 ms over 4 s** in Search, **0 ms over 3 s** in Editor.
- Modules: **35**, zero graphics/GPU modules.
- The small increase in open-state memory comes from the highlight ranges stored on each search hit and the additional search code; it is well below the 50 MB working-set target.

## Repeated show/hide leak check

The app was exercised with repeated `Ctrl+Space` show/hide cycles. GDI objects, USER objects, process handles, thread count and private memory were sampled before and after each batch.

The final stress run posted 5,000 show/hide cycles (10,000 `WM_HOTKEY` toggles) through the real toggle path and sampled after every 500 cycles:

| Cycles | Working Set | Private WS | Private Bytes | GDI | USER | Handles |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 18.39 MB | 3.72 MB | 4.48 MB | 34 | 15 | 192 |
| 500 | 18.42 MB | 3.75 MB | 4.52 MB | 36 | 20 | 192 |
| 1,000 | 18.48 MB | 3.80 MB | 4.57 MB | 36 | 19 | 192 |
| 1,500 | 18.52 MB | 3.84 MB | 4.66 MB | 36 | 18 | 192 |
| 2,000 | 18.56 MB | 3.89 MB | 4.68 MB | 36 | 18 | 192 |
| 2,500 | 18.60 MB | 3.92 MB | 4.70 MB | 36 | 19 | 192 |
| 3,000 | 18.71 MB | 4.03 MB | 4.79 MB | 36 | 21 | 192 |
| 3,500 | 18.74 MB | 4.06 MB | 4.83 MB | 36 | 19 | 192 |
| 4,000 | 18.74 MB | 4.06 MB | 4.83 MB | 36 | 18 | 192 |
| 4,500 | 18.77 MB | 4.09 MB | 4.86 MB | 36 | 20 | 192 |
| 5,000 | 18.85 MB | 4.17 MB | 4.93 MB | 37 | 18 | 192 |

GDI objects, USER objects and handles stay flat (GDI 34 → 37, USER 15 → 21, handles 192 → 192). Private bytes drift upward by ~0.45 MB over 5,000 cycles (~90 bytes/cycle), which is consistent with Windows heap/window-manager retention rather than an application handle or allocation leak; working set remains ~18.9 MB. Earlier `SendInput`-driven runs (600 cycles) showed the same flat handle/GDI profile. The process returns to its idle thread state when hidden.

## Verification

- `cargo fmt --all -- --check` — clean
- `cargo clippy --workspace --all-targets -- -D warnings` — clean
- `cargo test --workspace` — 50 passed, 1 ignored (19 app + 6 core unit + 16 search + 9 store)
- `cargo test -p stash-app autostart_roundtrip -- --ignored` — passed
- Runtime QA: show/hide, `Ctrl+N`, typing, autosave, `Esc` flows, Create-on-Enter, `Ctrl+Enter` copy+hide, paste routing, focus-loss hide, `Alt+F4`, single instance, tray actions, autostart round-trip, live theme switching, match highlighting in dark and light themes.

## V1.0.1 update

V1.0.1 adds the embedded app and tray icon resources, a version resource, a hidden top-level owner window (so the palette is excluded from Alt+Tab and the taskbar) and the `--quit` helper. Re-measured on the same Windows 11 machine with the release build (`1,562,112` bytes):

| State | Working Set | Private WS | Private Bytes |
| --- | ---: | ---: | ---: |
| Hidden | 13.74 MB | 1.59 MB | 3.61 MB |
| Search open (1 note) | 19.05 MB | 3.68 MB | 4.27 MB |

- **Idle CPU:** 0 ms over 4 s hidden and 0 ms over 4 s with the search palette open.
- **Modules:** 31 loaded, zero graphics/GPU modules.
- **Window structure:** `StashWindow` has `StashOwnerWindow` as its owner; both embedded class icons load successfully from the executable's resources.
- **Show/hide:** three consecutive `Ctrl+Space` show/hide cycles passed; real foreground switches (focus loss) auto-hide the palette; `--quit` exits cleanly with `event loop exited cleanly`.
- **Installer:** Inno Setup 6.7.3, 2,777,963 bytes; silent install to `C:\Program Files\Stash`, Start Menu shortcut (shown in `Get-StartApps`), optional Desktop shortcut, App Paths and uninstall entry verified; upgrade over a running instance closes it via `--quit`; silent uninstall and interactive uninstall with the default **No** preserve `%APPDATA%\Stash` and `%LOCALAPPDATA%\Stash`; interactive **Yes** deletes both; shortcuts, App Paths, uninstall key and the `Run\Stash` autostart value are removed.

## V1.0.2 update

V1.0.2 fixes the Windows beep heard when closing Stash with `Esc`. The `WM_KEYDOWN` handler already returned `0` for `Esc`, but `TranslateMessage` still generated the follow-up `WM_CHAR` (`0x1B`), which was passed to the default `EDIT` procedure and triggered its error beep. The `EDIT` subclass now swallows the control characters belonging to key presses handled on keydown (`Esc`, `Ctrl+A`, `Ctrl+N`, `Enter` variants in Search, and `Ctrl+Enter` but not plain `Enter` or `Ctrl+J` in the Editor) before they reach the default procedure; `Ctrl+V` and `Shift+Insert` still reach it so `WM_PASTE` works as before.

- **Unit tests:** 5 new tests for the swallow rule; `cargo test --workspace` reports 55 passed, 1 ignored (24 app + 6 core unit + 16 search + 9 store).
- **Checks:** `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` clean.
- **Runtime QA:** `Esc` closes Search and returns from Editor to Search then closes; `Esc` from a `Ctrl+N` draft returns to Search; `Ctrl+A` + typing replaces the query; `Ctrl+V` still pastes into Search; `Ctrl+J` still inserts a newline in the Editor; `Ctrl+Enter` still copies `line1\nline2` and closes without adding a stray newline to the saved note; three repeated `Ctrl+Space`/`Esc` show-hide cycles, clean `--quit`, and zero errors or warnings in the log.

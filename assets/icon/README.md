# Stash icon

An original mark for Stash: a cream note tucked into an amber pocket on a
graphite ruled-paper tile. The cream, amber and charcoal palette matches the
palette UI; the small sizes use a simplified cut (one note line, no folded
corner or ruled-paper lines) so the mark stays legible at 16-24 px, and the
tray icon drops the tile for a transparent background.

All files here are original artwork created for Stash and are covered by the
project's dual MIT OR Apache-2.0 license.

## Files

| File | Purpose |
| --- | --- |
| `stash-icon.svg` | Master 256 px viewBox source for the application icon |
| `stash-icon-16px.svg` | Simplified small-size cut used for 16 and 24 px frames |
| `stash-tray.svg` | Transparent-background tray icon source |
| `stash.ico` | Application/exe/installer/shortcut icon, 16-256 px PNG frames |
| `stash-tray.ico` | Tray icon, 16-64 px frames on transparency |
| `wizard-large.png` | Installer sidebar art (164:314) used by Inno Setup |
| `png/stash-*.png` | High-resolution PNG ladder (up to 1024 px) and review sizes |
| `png/stash-tray-*.png` | Tray PNG ladder |
| `generate-icons.mjs` | Reproducible renderer and ICO packer (Node + `sharp`) |

The rendered preview sheet is at
[`docs/icon/stash-icon-preview.png`](../../docs/icon/stash-icon-preview.png).

## Regenerate

Install Node.js and `sharp`, then run from the repository root:

```powershell
npm install sharp
node assets/icon/generate-icons.mjs
```

`sharp` is only needed to rebuild the artwork; it is not a project dependency.
The checked-in outputs are used directly by `crates/stash-app/stash.rc` (exe
resources via `embed-resource`) and by `installer/stash.iss`.

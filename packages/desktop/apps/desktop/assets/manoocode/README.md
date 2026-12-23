# ManooCode artwork

The owner's images live here (received 2026-12-23):

| File | What it is | Format / size |
| --- | --- | --- |
| `icon.ico` | Zombie "M" program icon: setup `.exe`, app `.exe`/DLL, runtime window + taskbar + Alt+Tab, shortcuts | Windows `.ico`, multi-size (16–256 px), PNG-compressed entries |
| `art-512.png` | Notification/toast icon | PNG, 512×512 |
| `32x32.png` | Tray icon (downscaled from `art-512.png`) | PNG, 32×32 |
| `background.png` | Theme wallpaper behind the app window (dark themes) | PNG, 2184×1413 (upscaled from a 728×471 source — soft; drop in a ≥1920×1080 original to sharpen) |

Wiring status:

- `icon.ico` — wired: `apps/desktop/build.rs`, `apps/desktop-thin/build.rs`,
  `apps/desktop-library/build.rs` and `apps/installer/build.rs` prefer
  `assets/manoocode/icon.ico`. The runtime window/taskbar icon comes from
  the same embedded resource (`launch::apply_app_icon` loads resource 1
  from the exe or the packaged DLL), so it is the zombie art too, not only
  the file icon.
- `art-512.png` — wired: `apps/installer/scripts/package.ps1` prefers
  `assets/manoocode/art-512.png` for the staged notification icon.
- `32x32.png` — wired: `apps/desktop/src/workspace/windows/tray.rs`
  embeds it as the tray icon on every channel.
- `background.png` — wired: embedded and drawn cover-fit behind the whole
  window under a black scrim by
  `apps/desktop/src/shell/view/manoocode_bg.rs` (dark themes only; light
  themes keep the upstream opaque grounds). Replacing the file and
  rebuilding is enough to change the wallpaper.

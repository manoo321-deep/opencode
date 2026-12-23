# ManooCode

ManooCode is a rebranded fork of [OpenCode](https://github.com/anomalyco/opencode)
(the open-source coding agent by Anomaly), focused on the Windows desktop app.
It is the same application with a ManooCode product surface — not a rewrite.

- Upstream base: `anomalyco/opencode` at commit
  `43a3de8ca15817ad9e35648c417a6b6080ee7685` (2026-12-22).
- License: MIT, unchanged. The upstream `LICENSE` and copyright notice are
  kept intact, as the MIT license requires; third-party notices ship in the
  installer payload exactly as upstream packages them.
- Safety audit of this tree: see `MANOOCODE_SAFETY_AUDIT.md`.

## What changed vs upstream

Product surface only — internal crate/package names (`opencode-desktop`,
`opencode-*` crates, the `opencode-cli` sidecar name) are deliberately kept,
so upstream fixes can still be merged without a rename war:

1. Display name: every channel now presents as **ManooCode**
   (`packages/desktop/crates/win-install/src/product.rs` `default_name`,
   publisher `ManooCode`, window-title fallback in
   `apps/desktop/src/workspace/lifecycle/launch/boot.rs`, app-menu label
   `desktop.menu.app` in all 62 locale files, Windows manifest assembly
   names `ManooCode.Desktop` / `ManooCode.Setup`).
2. Windows artifacts: `ManooCode-<version>-windows-<arch>-setup.exe`
   (plus `.zip` / `.tar.zst` of the install folder), setup PE
   `OriginalFilename` `manoocode-setup.exe`
   (`apps/installer/scripts/package.ps1`, `apps/installer/build.rs`).
3. Owner artwork drop-in: build scripts prefer
   `packages/desktop/apps/desktop/assets/manoocode/icon.ico` and
   `art-512.png` when present, falling back to the upstream icon otherwise.
4. Build workflow: `.github/workflows/manoocode-windows.yml` (manual
   dispatch) builds the Windows setup on `windows-latest` with upstream's
   own packaging script and uploads it as a workflow artifact. Nothing is
   published automatically.
5. Identity used by that workflow: window title `ManooCode`, bundle/app ID
   `app.manoocode.desktop`, URL scheme `manoocode://`, build channel
   `local`.
6. Updater safety: the upstream auto-updater points at
   `opencode.ai/update` and would replace ManooCode with upstream
   OpenCode, so auto-check is hard-disabled in
   `packages/desktop/features/updater/src/lib.rs` until ManooCode has its
   own update feed. The `local` channel also leaves the browser/office
   sidecar engine sources empty in release builds (fail-closed).
7. Removed `patches/install-korean-ime-fix.sh`, an unwired script that
   documented `curl | bash` from a third-party fork (audit §7).

Known leftovers (by design, for now): the installed executable is still
`opencode-desktop.exe` beside `opencode-desktop.dll`, in-app references to
the OpenCode provider/service remain (that is the actual upstream service),
and the bundled CLI is the official upstream `opencode-cli` binary, pinned
by version in the workflow and SHA-512-verified against npm metadata by
`packages/desktop/scripts/fetch-cli.mjs` during packaging. Because the
`local` channel also closes the upstream engine feeds, the optional
browser-engine and office-engine sidecars will not download in this build
(the core coding agent is unaffected) until ManooCode has its own feed.
The setup is
unsigned, so Windows SmartScreen warns on first run until a code-signing
certificate is added.

## Owner images (received and wired, 2026-12-23)

Both owner images are in
`packages/desktop/apps/desktop/assets/manoocode/`:

- `icon.ico` (multi-size) + `art-512.png` + `32x32.png`: the green zombie
  "M" logo. It is the setup `.exe` icon, the app `.exe`/DLL PE icon, and —
  because `launch::apply_app_icon` loads icon resource 1 from the module
  the window code is linked into (the one-file exe, or the packaged
  `opencode-desktop.dll` whose `build.rs` embeds the same `icon.ico`) —
  the runtime window, taskbar and Alt+Tab icon while the app is open. The
  tray icon (`apps/desktop/src/workspace/windows/tray.rs`) and the staged
  notification icon (`art-512.png`) use the same art.
- `background.png`: the dark anime wallpaper, drawn behind the whole
  window in dark themes by
  `apps/desktop/src/shell/view/manoocode_bg.rs` (embedded, cover-fit,
  under a 55% black scrim; the panel/sidebar/titlebar ground fills are
  washed translucent so it shows through). Light themes keep the upstream
  opaque grounds and draw no layer. Note: the source image was only
  728×471, upscaled to 2184×1413, so the backdrop is soft — replacing
  `background.png` with a ≥1920×1080 original and rebuilding sharpens it
  with no code change.

## Building the Windows .exe

Locally on Windows (Rust toolchain from
`packages/desktop/rust-toolchain.toml`, Node or Bun on PATH):

```powershell
cd packages/desktop
$env:OPENCODE_RUNE_VERSION = "0.1.0"
$env:OPENCODE_RUNE_BUILD_CHANNEL = "local"
$env:OPENCODE_RUNE_WINDOW_TITLE = "ManooCode"
$env:OPENCODE_RUNE_BUNDLE_ID = "app.manoocode.desktop"
$env:OPENCODE_RUNE_URL_SCHEME = "manoocode"
$env:OPENCODE_CLI_VERSION = "2.6.7"
apps/desktop/scripts/set-crate-version.sh "$PWD" $env:OPENCODE_RUNE_VERSION  # Git Bash
pwsh apps/installer/scripts/package.ps1 -Out "$PWD\..\..\manoocode-out" -Arch x64 -Profile release-thin
```

Or push this repo to GitHub and run the **ManooCode Windows** workflow
(Actions tab → Run workflow); the setup `.exe` is in the run's artifacts.

## Limit behavior (owner rule)

No "you've used your daily messages / resets at …" notice anywhere, and no
subscribe/connect upsell when a limit hits. When the agent's limit is
actually exhausted (`provider.free-limit`, `provider.go-limit`,
`provider.budget-limit`, `provider.model-budget-limit`):

- The timeline shows one plain line: "الليمت خلص · Limit reached" (or the
  plain Go/budget title) — never a reset time
  (`packages/desktop/crates/session-view/src/turn_errors.rs`,
  `apps/desktop/src/session/composer/go_limit/view.rs`).
- That chat stops: further sends in the session are blocked with the same
  plain notice and the draft is kept
  (`apps/desktop/src/session/composer/free_limit.rs` `session_ended`,
  guard in `apps/desktop/src/session/inbox/send.rs`). A plain panel over
  the composer says the chat has stopped. Switching the session's model or
  connecting a provider reopens it; a new chat is unaffected.
- TUI: the daily-limit upsell dialog no longer opens, the free-limit line
  is the plain limit line, and usage notices carry no reset time
  (`packages/tui/src/routes/session/index.tsx`,
  `packages/tui/src/component/usage.tsx`). Core's free-limit fallback
  message is just "Limit reached."
  (`packages/core/src/session/to-session-error.ts`).

The provider limit itself is fully respected: nothing retries around a
quota, rotates accounts/keys, or otherwise evades a limit. Not changed:
usage meters/settings screens may still show reset times as account info,
the Rust `cli-rs` TUI still has upstream wording, and locale strings for
the old notices remain in the i18n files (unused by these surfaces).

# ManooCode — Static Safety Audit of the Cloned OpenCode Repo

- **Repo audited:** `~/workspace/manoocode-opencode`
- **Upstream:** `https://github.com/anomalyco/opencode.git` (`.git/config:7`), branch `dev` (`.git/config:8-11`)
- **HEAD:** `43a3de8ca15817ad9e35648c417a6b6080ee7685` (`.git/shallow:1`)
- **License:** MIT (`LICENSE:1-21` area; root `package.json` declares `"license": "MIT"`)
- **Audit type:** static, read-only. Nothing was built, run, installed, or executed from the repo. The only file written is this report.
- **Context:** the user approved processing this clone after an execution-risk warning and asked specifically to check for planted code before rebranding it as ManooCode (desktop `.exe`).

---

## Verdict

**No evidence of planted / malicious code was found in the areas scanned.** Everything suspicious-looking that turned up traces back to a coherent, documented upstream purpose (model providers, the auto-updater, sidecar engine downloads, build-time toolchain fetching, the curl installer), and the riskiest of those paths are pinned and hash/signature-checked.

That is **not** a "100% safe" verdict, and this report does not claim one:

1. This is a very large codebase (~18,245 files, ~318 MB excluding `.git`). A pattern-based static scan cannot prove the absence of a cleverly hidden backdoor in 4,100 Rust files and 4,629 TypeScript files.
2. The clone is **shallow** (depth 1), so history-based checks (who added what, when, whether a file is a recent anomalous addition) were mostly impossible — see Limits.
3. **Dependencies were not audited line-by-line.** Installing/building will fetch and execute third-party code (Bun packages, Cargo crates including a git dependency, Zig, Ghostty, CEF). That supply chain is the largest remaining risk, larger than anything found in this tree.
4. Several **upstream trust surfaces are real risks for a rebrand** even though they are not "planted": the desktop updater points at upstream's servers with manifest signature verification disabled, credentials are stored unencrypted in SQLite, and remote sidecar engines (browser/office) are downloaded and executed. If ManooCode ships as-is, it will phone home to OpenCode/Anomaly infrastructure and can be updated/replaced by it. These must be repointed or disabled before distribution — see §9.

**Bottom line:** safe to proceed to the rebrand work in a controlled build environment, provided the §9 items are handled and the build itself is treated as executing untrusted code (sandbox/VM, no personal credentials on the build machine). Do not ship a build to end users with the upstream updater and sidecar sources still enabled.

---

## 1. Scope and method

Scanned, with `file:line` evidence for every finding:

- Install/postinstall/prepare scripts in all 42 `package.json` files in the tree.
- All 23 `build.rs` files (desktop, cli-rs, ai-rs, process-daemon), plus their `build_support` modules.
- `curl | sh` / `wget | sh` / PowerShell `iex` patterns repo-wide; all `curl`/`wget` call sites in shell/PowerShell/TS/JS/Rust.
- Remote download-then-execute paths (installer script, updater, sidecar engines, WSL/SSH plugins, CEF packaging, Zig/Ghostty bootstrapping).
- Obfuscation indicators: base64 blobs ≥300 chars, long minified lines (>2,000 chars), `eval`/`new Function`/`atob`/base64-decode call sites in desktop/core/cli code.
- Credential/keychain/token handling and possible exfiltration (hardcoded key patterns, webhook URLs, raw-IP endpoints, telemetry/analytics SDKs).
- Network endpoints/hostnames in desktop-relevant code (`packages/desktop`, `packages/core/src`, `packages/server/src`, plus `packages/cli/src` updater paths), excluding tests/fixtures/stories/locales.
- Git hooks: `.git/hooks/`, `.husky/`, `core.hooksPath` and filter drivers in `.git/config` and `.gitattributes`.
- Binary files: extension inventory, size outliers, and magic-byte check for ELF/PE/Mach-O/WASM disguised under other names.
- Cargo configuration (`.cargo/config.toml`), git dependencies, `patchedDependencies`, `trustedDependencies`.

Not done (by design or by limit): building, running, installing dependencies, dynamic analysis, line-by-line review of all source, dependency source audit, git history analysis beyond the single shallow commit.

---

## 2. Install scripts (`package.json`)

**Only two lifecycle scripts exist in the entire tree**, both in the root `package.json`:

| Script | Evidence | What it does | Assessment |
|---|---|---|---|
| `postinstall` | `package.json:29` → `packages/core/package.json:21` → `packages/core/script/fix-node-pty.ts:11-28` | On non-Windows, `chmod 0755` on `node-pty` prebuild `spawn-helper` binaries under `packages/core/node_modules` | Benign. No network, no downloads, no shelling out. |
| `prepare` | `package.json:30` (`husky`) | Installs the `.husky/pre-push` git hook (see §7) | Normal dev tooling. Note: it means a plain `bun install` wires a git hook into the clone. |

No `preinstall`, `install`, `prepublish`, or `prepack` scripts exist in any of the 42 `package.json` files.

**Dependency install scripts are the real exposure.** `package.json:141-145` declares `trustedDependencies: ["esbuild", "node-pty", "protobufjs"]` — Bun will run those three packages' install scripts on `bun install`. That is upstream-normal (native binaries), but it is third-party code execution at install time and was not audited here.

Positive sign: `bunfig.toml:3-5` sets `minimumReleaseAge = 259200` (3 days) for newly resolved package versions, with an explicit exclusion list — a supply-chain hygiene measure. Exact versions are pinned (`bunfig.toml:2`, `exact = true`).

`patchedDependencies` (`package.json:161-176` area) applies 14 local patches from `patches/*.patch` to dependencies at install time. The patches are in-tree and readable, but their contents were not line-audited in this pass; they modify provider/network-adjacent packages (`@ai-sdk/*`, `pacote`, `@npmcli/agent`, `gcp-metadata`, `vite`, …), so they deserve a read before a release build. One extra file in that folder is not a patch: `patches/install-korean-ime-fix.sh:11` documents a `curl … | bash` one-liner that clones a **third-party fork** (`claudianus/opencode`, `patches/install-korean-ime-fix.sh:21-23`). It is not wired into any install path — it only runs if a human runs it manually — but it should be deleted from ManooCode so nobody does.

---

## 3. Rust build scripts (`build.rs`)

23 `build.rs` files exist. Only three spawn external commands; the rest generate code/assets into `OUT_DIR` (i18n bundles, themes, sounds, plugin bytecode) or set linker flags.

### 3.1 Terminal crate — downloads Zig + Ghostty at build time (expected, well-guarded)

`packages/desktop/crates/terminal/build.rs:1-11` documents the design: locate or build `libghostty-vt.a`. On a cold cache it:

- Downloads a **SHA-256-pinned** Ghostty source tarball from `https://tip.files.ghostty.org/83fb95624b…/libghostty-vt-source.tar.gz` (`packages/desktop/crates/terminal/build_support.rs:16-22`).
- If no Zig 0.17.x is on `PATH`, downloads a **SHA-256-pinned** Zig 0.17.0 archive from `ziglang.org` (`build_support.rs:36-67`), trying 17 community mirrors first (`build_support.rs:76-93`, e.g. `pkg.hexops.org`, `zigmirror.hryx.net`, `zig.linus.dev`). Every mirror serves the same pinned hash, so a compromised mirror cannot substitute bytes.
- Fetches via `curl` with HTTPS-only protocol pinning, TLS ≥1.2, size caps and timeouts (`build_support.rs:209`, `build_support.rs:231-255`), and verifies SHA-256 before use (`build_support.rs:342-355`).
- Runs `zig build` (`build.rs:278`), which itself downloads Ghostty's Zig packages; a fallback path re-downloads failed packages via curl from an allow-list of hosts (`deps.files.ghostty.org`, `tip.files.ghostty.org`, `github.com`, `codeload.github.com`, `objects.githubusercontent.com`, `codeberg.org` — `build.rs:368-375`) and lets Zig verify its own pinned multihash before use (`build.rs:416-418`). One package (`arocc`) is additionally fetched from `codeload.github.com/Vexu/arocc` at a pinned commit and only accepted if Zig computes the exact pinned hash (`build.rs:490-492`, `build.rs:545-562`).

Assessment: this is the single largest "build executes downloaded code" surface in the desktop build, but it is pinned, hashed, HTTPS-only, and documented in-file. It is upstream behavior, not planted. For ManooCode, pre-seeding `GHOSTTY_VT_LIB` or a warm cache (offline override documented at `build.rs:3-7`) removes the network from the build entirely — recommended for release builds.

The same pattern exists in shell form for Linux packaging: `packages/desktop/scripts/setup-linux-zig-cc.sh:58-72` pins the same Zig hashes and verifies with `sha256sum -c` (`setup-linux-zig-cc.sh:101-114`, `setup-linux-zig-cc.sh:173-175`).

### 3.2 Process daemon — `git fetch` of Ghostty at a pinned revision

`packages/process-daemon/build.rs:33-48` runs `git init` + `git fetch --depth=1 https://github.com/ghostty-org/ghostty.git <revision>` + detached checkout, where the revision is pinned in `packages/process-daemon/ghostty-revision:1` (`ab0b9da9…`) and asserted against the checked-in bindings and the fetched HEAD (`build.rs:12-19`, `build.rs:57-72`). It then runs `zig build` (`build.rs:86-105`). Pinned and verified; upstream-normal. Note it invokes `git` inside a freshly fetched tree — another reason to build in a sandbox.

### 3.3 Desktop app — `git rev-parse` only

`packages/desktop/apps/desktop/build.rs:179-195` shells out to `git rev-parse` to embed the build commit (packaged builds only). No network. The rest of that 505-line script embeds JS plugins, sets Windows subsystem/delay-load flags, and embeds icon/manifest resources.

### 3.4 Everything else

The remaining 20 `build.rs` files (i18n, UI, platform, session-view, installer, browser-engine, libmimalloc-sys vendored, ai-rs, cli-rs, …) contain no `Command::new`, no network calls, and no downloads. Two are not build scripts at all despite the name (`packages/cli-rs/crates/plugin-abi/src/build.rs`, `packages/desktop/crates/opencode-code-view/src/file/view/build.rs` are ordinary modules).

**Cargo git dependency:** the desktop workspace depends on `anomalyco/rune` (the UI framework) as a git dependency pinned to rev `d2a013388cea7e5d9e11986ecf7d385a30f89bba` (`packages/desktop/Cargo.toml:130-152`, ~23 crates from that one repo). `packages/desktop/.cargo/config.toml:1-3` sets `git-fetch-with-cli = true`, i.e. Cargo fetches it with the system git and its configured credentials. Pinned rev is good; but this means a desktop build executes build scripts from the Rune repo too, which is **outside this audit's scope** and is effectively part of the trusted computing base. Same for all crates.io dependencies (109 `Cargo.toml` files).

---

## 4. `curl | sh` and download-then-execute

### 4.1 Documented installer one-liner (upstream marketing, not hidden)

`curl -fsSL https://opencode.ai/v2/install | bash` appears in every README (`README.md:50` and 22 translations), the docs site (`services/site/src/docs/content/index.mdx:15`, etc.), and the installer's own usage text (`install:25-26`). This is the product's public install method — expected, but ManooCode must not keep pointing users at upstream's installer.

### 4.2 The `install` script itself

Read in full (571 lines). It:

- Fetches latest-version metadata from `https://opencode.ai/update/api/latest/cli/npm` (`install:202`).
- Downloads the CLI tarball from the npm registry (default `https://registry.npmjs.org`, `install:5`; overridable via `NPM_CONFIG_REGISTRY`, validated to http/https at `install:218-234`) at `install:359` / `install:396`, extracts with `tar -xzf` (`install:406`), installs to `~/.opencode/bin`, `chmod 755` (`install:412`), and edits shell rc files to add it to `PATH` (unless `--no-modify-path`).
- **Weakness:** no checksum/signature verification of the downloaded tarball anywhere in the script — trust rests entirely on HTTPS + npm. Not planted, but below the standard the desktop sidecar code sets (§4.4). If ManooCode keeps an installer script, add hash verification.

### 4.3 In-app download-and-execute paths

| Path | Evidence | Guardrails | Assessment |
|---|---|---|---|
| CLI self-upgrade (curl method) | `packages/cli/src/services/updater.ts:535-552` downloads `https://opencode.ai/v2/install` to a file and runs it | User-invoked `upgrade`; version pinned | Upstream-normal. Must be repointed/disabled in ManooCode or it will "upgrade" ManooCode into OpenCode. |
| WSL plugin installs CLI inside a distro | `packages/desktop/plugins/wsl/runtime.js:191-199`: `curl -fsSL https://raw.githubusercontent.com/anomalyco/opencode/v2/install \| bash -s -- --version <v>` | Version string validated (`runtime.js:185-187`) and shell-quoted | Genuine `curl \| bash` inside the product. Upstream-normal, but it fetches a **moving branch** (`v2`), not a pinned commit. Repoint or remove for ManooCode. |
| SSH plugin installs CLI on a remote host | `packages/desktop/plugins/ssh/command.js:507` (npm tarball URL), `command.js:519-528` (curl/wget → tar → chmod → run `--version` → install) | Target allow-list (`command.js:499-506`), `umask 077`, quoted URL | No checksum verification of the tarball. Upstream-normal pattern, same weakness as §4.2. |
| Desktop auto-updater | §5 | Publisher/team checks on Win/mac; manifest signature **disabled** | See §5 — the top rebrand risk. |
| Browser-engine sidecar (CEF) | §4.4 | Publisher/hash trust rules | See §4.4. |
| Office-engine sidecar | §4.4 | Publisher/hash trust rules | See §4.4. |

Test files contain `curl evil | sh` strings as shell-scanner test cases (`packages/core/test/shell-scan/scan.test.ts:137-139`, `:442-443`) — that is the product's own command-safety scanner being tested, not an execution path. Likewise `Invoke-Expression` hits are scanner tests (`packages/core/test/shell-scan/adversarial.test.ts:90`).

### 4.4 Sidecar engines (browser + office) — downloaded and executed, with real trust rules

The desktop app downloads two native sidecars at runtime from upstream's update service:

- Browser engine: `https://opencode.ai/update/api/{latest,dev}/browser-engine/opencode` (`packages/desktop/crates/browser-pane/src/source.rs:51-71`).
- Office engine: `https://opencode.ai/update/api/{latest,dev}/office-engine/opencode` (`packages/desktop/features/office/src/engine/source.rs:44-64`).

Trust rules are explicit and fail-closed in release builds: Windows verifies every `.exe`/`.dll` against the Authenticode publisher `Anomaly Innovations, Inc https://anoma.ly/` (`source.rs:87-90`); macOS verifies the Developer ID team `5NZ4Q7NXJ4` (`source.rs:91-94`); Linux release builds must pin `sha256:<hex>` via build-time env, with empty trust meaning no install (`source.rs:95-104`). Archives are size-capped at 512 MiB (`source.rs:20`). Debug builds on Windows use a loopback source `http://127.0.0.1:47981/index.json` with `local` trust (`source.rs:79-83`) — dev-only, compiled out of release.

Assessment: well-engineered upstream behavior. **For ManooCode this is a hard blocker to rebrand naively:** a rebranded build either (a) keeps downloading Anomaly-signed engines from `opencode.ai` (works only while upstream serves them, and keeps ManooCode dependent on/identifiable to upstream), or (b) breaks the browser/office features, or (c) needs its own signing identity + update service. Decide explicitly; do not ship (a) by accident. Note also that on Linux the trust pin is supplied by the *release build environment*, not committed in-tree — a from-source Linux build with no pin gets no engine, which is the safe failure mode.

CEF packaging scripts follow the same pattern at build time: pinned CEF archive from `github.com/anomalyco/cef-builds` with hardcoded SHA-256 verification (`packages/desktop/apps/browser-engine/scripts/package-linux.sh:100-123`, `:218-224`). The Linux AppImage runtime is fetched from `github.com/AppImage/type2-runtime` (`packages/desktop/apps/desktop/scripts/package-linux.sh:302-303`).

---

## 5. Desktop auto-updater — the top finding for the rebrand

- Default service: `https://opencode.ai/update` (`packages/desktop/features/updater/src/config.rs:11`), dual-protocol with legacy `anoma.ly/release` (`config.rs:1-2`).
- **Manifest signature verification is disabled:** `ed25519_public_keys: Vec::new()`, `signature_mode: SignatureMode::Disabled`, `enforce_monotonic_sequence: false` (`config.rs:338-346`), with an in-code comment explaining Anomaly has not embedded a verifying key yet. Rollback protection is therefore also off.
- Mitigations that do exist: macOS updates must match signing team `5NZ4Q7NXJ4` (`config.rs:26`, `config.rs:309-321`); Windows updates must match accepted Authenticode publishers (`config.rs:323-336`, `packages/desktop/features/updater/src/windows.rs:10`); external download URLs are allow-listed (`config.rs:415-420`); debug feed overrides are compiled to debug builds only (`config.rs:66-78`); `OPENCODE_DISABLE_AUTOUPDATE=1` disables it (`config.rs:99-103`).

Assessment: not planted — the disabled signature is openly commented — but it means update integrity rests on TLS + OS code-signing of the payload, with no signed manifest and no anti-rollback. **For ManooCode:** if the updater stays pointed at `opencode.ai`, users' ManooCode installs will be offered (and, with install-on-quit, silently take) upstream OpenCode builds, replacing the rebrand. The updater must be disabled or repointed to a ManooCode-controlled feed with its own signing before any distribution. Same applies to the CLI updater (§4.3) and the `install` script (§4.2).

---

## 6. Credentials, keychain, tokens, exfiltration

### 6.1 Provider credentials: unencrypted in SQLite (upstream design, know it)

API keys and OAuth tokens for model providers are stored as JSON in a SQLite `credential` table (`packages/core/src/credential/sql.ts:5-14`, `value: text({ mode: "json" })`). No encryption at rest was found in the credential layer (`packages/core/src/credential.ts:1-14` imports; storage is plain Drizzle/SQLite). Mitigation: the database file and its WAL/SHM sidecars are chmodded `0600` on POSIX (`packages/core/src/database/database.ts:86-99`); on Windows it relies on the user-profile ACLs (same location, comment at `database.ts:84-85`). Legacy `auth.json` is imported by migration (`packages/core/src/database/migration/20260805200742_import_legacy_credentials.ts:35-39`).

Assessment: this matches how most local AI CLIs store keys (file-permission protected, not keychain-backed), and there is no sign of exfiltration — credentials flow to the provider they belong to (§8). But anyone/anything running as the user can read every provider key from one file. For ManooCode, consider OS-keychain storage as a differentiator, and at minimum document it. Do not copy a user's existing OpenCode database into ManooCode without telling them their keys come with it.

### 6.2 Plugin secrets: OS keyring, namespaced, fail-closed

Desktop plugin secrets use an OS-backed keyring strictly namespaced to `opencode.plugin.<id>/<key>`, fail-closed, in-memory only in headless runs (`packages/desktop/apps/desktop/src/plugin_host/services/secrets.rs:1-5`). Good design; note the namespace still says `opencode` — rename for ManooCode so plugins don't collide with a real OpenCode install.

### 6.3 Browser cookies: real OS encryption, with a mock-key fallback

The CEF browser engine uses DPAPI on Windows and a dedicated macOS Keychain item `OpenCode Browser Safe Storage` (`packages/desktop/apps/browser-engine/src/cef_runtime.rs:133-138`, `:343-350`); Linux uses `--password-store=basic` to avoid keyring prompts (`cef_runtime.rs:349-350`). Non-Developer-ID macOS builds fall back to Chromium's mock key (`cef_runtime.rs:346-348`, `packages/desktop/apps/browser-engine/src/mac_app.rs:212-220`), with profile isolation so mock-key cookies never mix into a Keychain profile (`packages/desktop/apps/browser-engine/src/profile.rs:92-103`). A ManooCode build signed with a different identity will land on the mock-key path on macOS — cookies then are only obfuscated, not encrypted. Rename the Keychain item and understand this before shipping the browser feature.

Cookie **import** from an existing Electron OpenCode install reads that app's DPAPI/Keychain/Secret-Service key (`packages/desktop/crates/browser-pane/src/cookies/electron.rs:7-14`, `:129-154`, `:265-286`). Purpose is migration; it is read-only and channel-scoped, but it is exactly the kind of code that would look like credential theft out of context — it isn't; it only targets OpenCode's own prior profile. Decide whether ManooCode keeps it (it would import from OpenCode, which may or may not be desired).

### 6.4 No exfiltration indicators found

- No hardcoded API keys/tokens matching common patterns (`sk-…`, `ghp_…`, `AKIA…`, `xox…`) in desktop/core/cli source.
- No Discord/Slack/Telegram webhook URLs in desktop/core/cli source (the release pipeline's Discord webhook is CI-only: `.github/release/publish-discord.sh:19`, env-supplied).
- No raw public-IP endpoints in desktop/core/cli source (only loopback/LAN placeholders and test strings).
- No analytics/telemetry SDKs (Sentry/PostHog/Segment/Amplitude/Mixpanel) in desktop/core/cli source. `@sentry/*` appears only in the root catalog for the website (`package.json` catalog), and PostHog mentions are MCP-server compatibility handling (`packages/core/src/plugin/mcp-codemode-defaults.ts:12-16`), not telemetry. See §6.5 for the one telemetry system that does exist.

### 6.5 Telemetry: local-only OpenTelemetry ("Motel"), loopback-gated

The desktop app has performance tracing, and it is unusually privacy-conservative:

- OTLP/HTTP JSON to **loopback only**; attributes carry ids/counts/sizes/timings, "never message text or image data" (`packages/desktop/crates/opencode-platform/src/telemetry.rs:1-6`).
- With `OPENCODE_RUNE_OTEL` unset, recording stays off unless something is already listening on `127.0.0.1:27686` (a local collector called Motel), probed off-thread with 30 s cooldown (`telemetry.rs:3-6`, `telemetry.rs:129-145`).
- The endpoint parser rejects any non-loopback address; `0`/empty/garbage means off (`packages/desktop/crates/otlp-lite/src/lib.rs:137-150`). Export is a plain HTTP POST to that loopback socket (`otlp-lite/src/lib.rs:463-478`), and span resources include service name/version, PID, and host name (`otlp-lite/src/lib.rs:413-423`).

Assessment: this is developer performance tooling, not product analytics, and it cannot send data off the machine as written. The only residue: if a user happens to run something on `127.0.0.1:27686`, spans (with session/message ids and host name) go to it. For ManooCode, either keep (renamed) or compile it out; setting `OPENCODE_RUNE_OTEL=0` disables it.

---

## 7. Git hooks and repo-level execution traps

- `.git/hooks/` contains **only the stock `.sample` files** (14 samples, no active hooks). Nothing runs on commit/checkout from the clone itself.
- `.git/config` has no `core.hooksPath`, no filter drivers, no `include.path` tricks — just core/remote/branch (`.git/config:1-11`).
- `.gitattributes` contains only `text=auto eol=lf`, `linguist-generated`, and `binary` markings — no `filter=`/`diff=`/`merge=` drivers that could execute code on checkout.
- `.husky/pre-push` is the one real hook, installed by `prepare: husky` on `bun install` (§2). It checks the Bun version and runs `bun run lint:changed --committed` and `bun run check` (`.husky/pre-push:1-21`). Dev-only, no network beyond what lint does, but be aware `bun install` + `git push` executes repo code — normal for a dev clone.
- `.cargo/config.toml` files contain linker flags and env, no `runner`/wrapper that hijacks execution (`packages/desktop/.cargo/config.toml:1-3` is the git-fetch setting noted in §3.4; Linux linker wrapper script path is declared there too and is in-tree).
- Symlinks: 16, all image assets pointing within the tree (e.g. `sdks/vscode/images/icon.png`, `services/site/public/favicon.ico`). None point outside the repo or at executables.

---

## 8. Network endpoints in desktop-relevant code

Method: extracted `http(s)://host` literals from `packages/desktop`, `packages/core/src`, `packages/server/src` (`.rs/.ts/.tsx/.js/.toml/.json`), excluding tests, fixtures, stories/scenes, locales, and vendored code. Counts include comments and docs strings, so treat this as an inventory, not a traffic log. Provider base URLs largely come from the model catalog (`https://models.opencode.ai`, `packages/core/src/models-dev.ts:931`, fetched and cached; snapshot bundled at `packages/core/src/models-dev/snapshot.txt`), so the full provider host list is data-driven and longer than the hardcoded one below.

### 8.1 Upstream (OpenCode/Anomaly) infrastructure — repoint or disable for ManooCode

| Host | Purpose | Evidence |
|---|---|---|
| `opencode.ai` | Desktop updater feed | `packages/desktop/features/updater/src/config.rs:11` |
| `opencode.ai` | Browser-engine + office-engine sidecar indexes | `packages/desktop/crates/browser-pane/src/source.rs:51-71`; `packages/desktop/features/office/src/engine/source.rs:44-64` |
| `opencode.ai` | Console account/workspace service (skills, artifacts, go limits) | `packages/core/src/console-access.ts:7`; `packages/desktop/crates/opencode-kit/src/model/console_extensions.rs:15` |
| `opencode.ai` | Installer + latest-version metadata (CLI) | `install:25-26`, `install:202`; `packages/cli/src/services/updater.ts:542` |
| `models.opencode.ai` | Model/provider catalog | `packages/core/src/models-dev.ts:931` |
| `opencode.ai` | Docs, feedback, go/mobile links (browser-open only) | `packages/desktop/apps/desktop/src/shell/menus/app_menu.rs:144`; `packages/desktop/apps/desktop/src/shell/commands/mod.rs:429` |
| `opncd.ai` (+ subdomains) | Session-share link recognition | `packages/desktop/apps/desktop/src/plugin_host/native/browser/session_links/classify.rs:324` |
| `anoma.ly` | Legacy release feed + publisher identity string | `packages/desktop/features/updater/src/config.rs:1-2`; `packages/desktop/crates/authenticode/src/lib.rs:11` |
| `api.github.com` | About-page contributor count for `anomalyco/opencode` | `packages/desktop/apps/desktop/src/dialogs/settings/mod.rs:84` |
| `github.com/anomalyco/rune` | Build-time git dependency (pinned rev) | `packages/desktop/Cargo.toml:130` |
| `github.com/anomalyco/cef-builds` | Build-time CEF archives (pinned + hashed) | `packages/desktop/apps/browser-engine/scripts/package-linux.sh:123` |
| `raw.githubusercontent.com/anomalyco/opencode` | WSL plugin CLI installer (moving `v2` branch) | `packages/desktop/plugins/wsl/runtime.js:195` |
| `registry.npmjs.org` | CLI tarballs (installer, SSH plugin) | `install:5`; `packages/desktop/plugins/ssh/command.js:507` |
| `discord.com/invite/opencode`, `chromewebstore.google.com` (OpenCode extension), `x.com/ludvigrask_` | Menu/tip/about links | `packages/desktop/apps/desktop/src/shell/menus/app_menu.rs:145`; `packages/desktop/features/tips/src/queue.rs:66`; `packages/desktop/features/settings/src/pages/about.rs:93` |

### 8.2 Model providers / AI services (user-configured; normal for this product)

Hardcoded examples found; the catalog adds many more at runtime. Credentials are sent only to the provider the user configured.

| Host | Purpose | Evidence |
|---|---|---|
| `api.openai.com`, `auth.openai.com`, `chatgpt.com` | OpenAI API + OAuth + usage page | `packages/core/src/plugin/provider/chatgpt.ts:25-28`; `packages/desktop/features/connect/src/usage_limit.rs:22` |
| `accounts.google.com`, `oauth2.googleapis.com`, `generativelanguage.googleapis.com`, `ai.dev`, `aistudio.google.com` | Google OAuth + Gemini | `packages/core/src/plugin/provider/google-ai-plan.ts:23-32` |
| `api.githubcopilot.com`, `api.github.com` (+ enterprise `*.ghe.com`) | GitHub Copilot | `packages/core/src/plugin/provider/github-copilot.ts:547-551` |
| `openrouter.ai` | OpenRouter gateway | `packages/core/src/plugin/provider/openrouter.ts:17` |
| `api.cloudflare.com` | Cloudflare Workers AI | `packages/core/src/plugin/provider/cloudflare-workers-ai.ts:65` |
| `management.azure.com`, `cognitiveservices.azure.com`, `ai.azure.com` | Azure OpenAI scopes | `packages/core/src/plugin/provider/azure.ts:21-23` |
| `cloud.digitalocean.com`, `api.digitalocean.com` | DigitalOcean GenAI | `packages/core/src/plugin/provider/digitalocean.ts:23-25` |
| `gitlab.com` (or self-hosted) | GitLab Duo | `packages/core/src/plugin/provider/gitlab.ts:285` |
| `api.poe.com`, `poe.com` | Poe | `packages/core/src/plugin/provider/poe.ts:94` |
| `api.portkey.ai` | Portkey gateway | `packages/core/src/plugin/provider/portkey.ts:26` |
| `auth.x.ai` | xAI OAuth | `packages/core/src/plugin/provider/xai.ts:10` |
| `api.kilo.ai`, `zenmux.ai`, `integrate.api.nvidia.com`, `api.llmgateway.io` | Attribution-matched gateways | `packages/core/src/plugin/provider/attribution.ts:28-50` |
| `mcp.exa.ai`, `mcp.firecrawl.dev`, `search.parallel.ai`, `api.perplexity.ai`, `api.tavily.com`, `agent.tinyfish.ai` | Optional web-search providers | `packages/core/src/plugin/websearch/exa.ts:7`; `firecrawl.ts:8`; `parallel.ts:8`; `perplexity.ts:9`; `tavily.ts:9`; `tinyfish.ts:9` |

### 8.3 Build-time downloads (pinned + hashed; see §3)

| Host | Purpose | Evidence |
|---|---|---|
| `ziglang.org` + 17 community mirrors (`pkg.hexops.org`, `zigmirror.hryx.net`, `zig.linus.dev`, `zig.squirl.dev`, `zig.mirror.mschae23.de`, `ziglang.freetls.fastly.net`, `zig.tilok.dev`, `zig-mirror.tsimnet.eu`, `zig.karearl.com`, `pkg.earth`, `fs.liujiacai.net`, `zigmirror.com`, `zig.chainsafe.dev`, `zig.savalione.com`, `zig.bcr.ist`, `zig.vortan.dev`, `pkg.alexrp.com`) | Zig 0.17.0 toolchain | `packages/desktop/crates/terminal/build_support.rs:36-93` |
| `tip.files.ghostty.org`, `deps.files.ghostty.org` | Ghostty source + Zig packages | `build_support.rs:18-19`; `packages/desktop/crates/terminal/build.rs:368-375` |
| `github.com/ghostty-org/ghostty` | Ghostty checkout (process-daemon) | `packages/process-daemon/build.rs:35-40` |
| `codeload.github.com/Vexu/arocc`, `codeberg.org` | One Zig package (hash-pinned) | `packages/desktop/crates/terminal/build.rs:490-492` |
| `crates.io` | Rust dependencies; version checks in CEF bump script | `packages/desktop/apps/browser-engine/scripts/bump-cef.sh:425` |
| `github.com/AppImage/type2-runtime`, `api.github.com` | Linux AppImage runtime | `packages/desktop/apps/desktop/scripts/package-linux.sh:302-303` |

### 8.4 Runtime features that fetch third-party content (user-triggered)

| Host | Purpose | Evidence |
|---|---|---|
| `clients2.google.com`, `edge.microsoft.com` | Browser extension (CRX) downloads | `packages/desktop/crates/browser-extensions/src/crx.rs:91-103` |
| `raw.githubusercontent.com/openooxml/betteroffice` (pinned commit) | CJK fonts for office engine | `packages/desktop/crates/office-protocol/src/cjk.rs:8` |
| `www.google.com/search` | Browser-pane search fallback | `packages/desktop/crates/browser-policy/src/lib.rs:355` |
| User-supplied MCP servers, provider base URLs, web-fetch tool targets | By design; fetch is permission-gated and credential-in-URL is refused | `packages/core/src/codemode/fetch.ts:45-47` |

### 8.5 Local only

`127.0.0.1` / `localhost` dominate the raw counts (local server, dev sidecar sources at `127.0.0.1:47981`/`47982`, OTLP at `127.0.0.1:27686` — §6.5). `192.168.1.2` appears only as a localized placeholder string for connecting to a LAN server. `cookie-check.opencode.invalid` is a deliberately unresolvable probe URL (`packages/desktop/crates/browser-pane/src/cookies/mod.rs:42`). Example/test hosts (`example.com`, `evil.com`, …) are fixtures and scanner tests.

**No unexpected or unexplainable hostname was found.** Every non-provider, non-build host is either upstream infrastructure, a documented feature endpoint, or a placeholder.

---

## 9. Obfuscation and binary files

- **Base64 blobs:** zero tokens ≥300 chars in desktop/core/cli/server/script source (excluding locales/fixtures). Base64 decode call sites are all explainable: JWT claim parsing (`packages/core/src/identity.ts:127`), image/asset handling (`packages/core/src/session/asset.ts:833`), PTY checkpoints, model-catalog gzip (`packages/core/src/models-dev.ts:969-982`), machine identity keys (`packages/core/src/machine/identity.ts:172-173`).
- **Minified code:** one real bundle — `packages/cli-rs/crates/plugin/src/pipe/compat.js` (160 KB, lines up to 73 KB), header-declared as generated by `script/gen/js-host.ts` from in-tree sources (`compat.js:1`; generator at `packages/cli-rs/script/gen/js-host.ts:34-36`), embedded via `include_str!` (`packages/cli-rs/crates/plugin/src/pipe/mod.rs:33`). Generated-and-committed is a reviewability smell, not evidence of planting; regenerate it during the rebrand and diff. Other long lines are generated type lists, SVG paths, and inline-JS strings.
- **`eval`:** no JS `eval`/`new Function` on remote or decoded content in desktop/core/cli. Hits are the plugin VM evaluating plugin/host chunks (`packages/desktop/crates/opencode-plugin-runtime/src/chunk.rs:363`), CEF renderer helpers with static JS (`packages/desktop/apps/browser-engine/src/helper/mod.rs:357`), and animation easing functions. Plugin execution itself is a designed feature — plugins are code the user installs; the secrets service (§6.2) and permission system are the containment story, not audited in depth here.
- **Binaries in-tree:** no `.exe/.dll/.so/.dylib/.a/.lib/.node/.msi/.dmg` files at all. Magic-byte scan found **no ELF/PE/Mach-O executables disguised under other names**. The only WASM files are two website assets (`services/site/public/arcade3d/basis/basis_transcoder.wasm`, 527 KB; `…/draco/draco_decoder.wasm`, 192 KB) — site-only, not desktop. Largest files are the model catalog snapshot (11.8 MB text), test recordings (JSON), PGO profiles (`packages/desktop/apps/desktop/pgo/*.profdata`, ~4 MB + 3.4 MB — compiler profile data, marked `binary` in `.gitattributes`), and a font (2.1 MB TTF). All explainable.
- **Executable-bit files:** ~110, all shell/PowerShell/TS scripts in `script/`, `.github/release/`, `packages/desktop/**/scripts/`, plus test-double shims under `packages/cli-rs/parity/scenarios/` (fake `opencode`/`browser`/`xdg-open` for parity tests). Nothing executable hides in source directories.

---

## 10. Recent-looking / anomalous additions

**Cannot be assessed from this clone.** It is depth-1 shallow: `.git/shallow:1` contains only HEAD, and `.git/logs/HEAD` has a single clone entry. There is no history to mine for "file added last week by an unusual author" signals, and file timestamps are all the clone time.

What can be said: the tree is internally coherent (naming, comments, tests, and docs all match the code's stated purposes, including candid comments about disabled signature verification and mock-key fallbacks — not the style of planted code). HEAD is a routine-looking fix commit on the `dev` branch of the official repo. To do this check properly, fetch full history (or at least deepen) and/or compare this tree against a second independent clone / the GitHub API tree hash for `43a3de8c` before building. That comparison is cheap and is the strongest available "is this really upstream" test — recommended in §11.

---

## 11. What must change before ManooCode ships (rebrand checklist from this audit)

1. **Desktop updater** (§5): disable, or repoint to a ManooCode feed with real manifest signing. As-is it will replace ManooCode with upstream OpenCode.
2. **CLI updater + `install` script + WSL/SSH plugin installers** (§4): repoint to ManooCode artifacts or remove; add checksum verification to any kept installer.
3. **Sidecar engines** (§4.4): decide — own signing + hosting, bundle engines in the installer, or drop browser/office features. Do not silently keep downloading Anomaly-signed engines. On Windows the trust rule names Anomaly as publisher, so a ManooCode-signed build will reject upstream engines anyway (fail-closed, good) unless the rule is changed.
4. **Console/models endpoints** (§8.1): `opencode.ai/console` account features and `models.opencode.ai` catalog — keep (with attribution/ToS check), self-host, or remove. The bundled catalog snapshot works offline.
5. **Identity strings that affect security boundaries:** plugin-secrets keyring namespace `opencode.plugin.*` (§6.2), browser Keychain item `OpenCode Browser Safe Storage` (§6.3), bundle IDs (`ai.opencode.desktop`, `packages/desktop/features/updater/src/config.rs:19-23`), URL scheme, and the cookie-import-from-OpenCode path (§6.3). Renaming these also prevents collisions with a real OpenCode install on the same machine.
6. **Credential storage** (§6.1): at minimum document plaintext-in-SQLite; preferably move to OS keychain. Decide whether ManooCode reads an existing OpenCode profile/database at all.
7. **Delete** `patches/install-korean-ime-fix.sh` (§2) and audit the 14 `patchedDependencies` patches before a release build.
8. **Telemetry** (§6.5): rename or compile out the loopback OTLP exporter; it is harmless but carries upstream naming (`opencode-rune` service name).
9. **Build hygiene:** build in a sandbox/VM with no personal credentials (build scripts fetch and execute Zig/Ghostty/CEF/Rune/crates/Bun packages — §3); pre-seed `GHOSTTY_VT_LIB`/caches for offline, reproducible release builds; pin and verify the Rune git rev and all lockfiles; regenerate `compat.js` and diff (§9).
10. **Verify the clone itself** (§10): compare tree hash against GitHub for commit `43a3de8c` from an independent channel before trusting it as the ManooCode base.
11. **License/attribution:** keep the MIT license and copyright notices in the fork, including vendored components (e.g. `packages/desktop/vendor/libmimalloc-sys`, Ghostty, CEF/Chromium notices for the browser engine).

---

## 12. Limits of this audit

- **Shallow clone (depth 1):** no history, authorship, or recency analysis (§10). A malicious commit at HEAD would look identical to a legitimate one without an external reference.
- **Pattern-based, not line-by-line:** ~18k files were scanned by pattern and inventory, with close reading of install/build/update/credential/telemetry paths. A backdoor that avoids every pattern searched (no new host, no eval, no blob, logic-level trigger) would not be caught.
- **Dependencies not audited:** Bun packages (including `trustedDependencies` install scripts), Cargo crates, the `anomalyco/rune` git dependency, Zig/Ghostty/CEF downloads, and the 14 dependency patches are trusted, not verified, by this report.
- **No dynamic analysis:** nothing was built or run, so runtime behavior (actual traffic, actual file writes) is inferred from code, not observed.
- **Scope edges:** website (`services/site`), Salesforce, VS Code SDK, and CI release scripts were only skimmed where they intersect the desktop/install paths. The `.github/release/*` pipeline handles real signing/publishing secrets in upstream CI — irrelevant to a local rebrand build, but do not reuse those workflows with ManooCode secrets without a separate review.
- **Point-in-time:** findings describe HEAD `43a3de8c` only. Upstream `dev` moves fast; re-audit the delta if the base is updated.

---

## Appendix: quick answers to the original checklist

| Check | Result |
|---|---|
| Install/postinstall scripts | 2 total, both benign (§2). Dependency install scripts exist via `trustedDependencies`. |
| `build.rs` files | 23; 3 spawn commands, all pinned/hashed downloads or `git rev-parse` (§3). |
| `curl \| sh` / download+exec | Documented installer; WSL plugin does `curl \| bash` from a moving branch; sidecars/updater download+exec with publisher/hash rules; installer tarballs lack checksums (§4–§5). |
| Obfuscated/base64 blobs | None found; one generated minified bundle, regenerable (§9). |
| Credentials/keychain/exfiltration | Keys plaintext in SQLite (0600); plugin secrets in OS keyring; browser cookies OS-encrypted with mock fallback; no exfiltration indicators (§6). |
| Unexpected network endpoints | None unexplained; full inventory in §8. |
| Git hooks | Only stock samples active in `.git/hooks`; one dev `pre-push` via husky; no `core.hooksPath`/filters (§7). |
| Binary files | No executables in-tree; 2 site-only WASM; PGO profiles + fonts + catalog explain the size (§9). |
| Suspicious recent additions | Undetectable from depth-1 clone; tree is internally coherent; verify against GitHub tree hash (§10). |
| Telemetry | Local-only loopback OTLP, off unless a local collector listens; no analytics SDKs (§6.5). |
| Planted code | **No evidence found.** Residual risk is supply chain + upstream trust surfaces, not this tree. |

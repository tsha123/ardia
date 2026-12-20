# Project and Custom Build Session Notes

This guide records the project overview, user decisions, local custom-build workflow, CLI repair, and command inventory established during the December 2026 session. Read it before changing the personal build commands, CLI setup, local automation, or answering questions about the conclusions below. The machine paths are a snapshot for one Mac and must be checked before they are relied on elsewhere.

## User's intended setup

- The user intends to run one personal Ardia build as their everyday browser, replacing the official release for their own use. They do not intend to run the official release and personal build side by side.
- They want a release-optimized local build copied into `~/Applications/Ardia.app` so Launch Services and Raycast can find it.
- They also want a separate developer build that rebuilds and restarts when source files change, to check code changes. This is a rebuild loop, not true hot patching.
- They are willing to sign in again and recreate browser setup from scratch.
- Dashlane is an important extension. Because Ardia uses Chromium and its extension services, the extension is expected to work in the Chromium-backed profile; still verify sign-in, autofill, and extension permissions in the personal build. A fresh data directory means extension state and cookies should not be assumed to carry over.
- The user is especially interested in the CLI, browser automation, and scripts that control the browser.
- Do not publish a release, deploy, or post publicly unless explicitly requested. A personal local build is not a public nightly release.

## Architecture and feature implications

- Desktop Ardia is a Rust/GPUI app in `crates/`; Chromium and ArdiaCore are in `engine/`. The phone app is Expo plus native Swift/Kotlin in `apps/phone/` and `packages/phone/`.
- A custom build from this checkout is still Ardia built from source. Its browser behavior depends on the code and engine framework included in the bundle. Local branding, signing, bundle identity, profile location, and update channel can differ from the official distribution, so don't assume official-release identity or update behavior.
- Ardia's macOS app has both Chromium integration and WebKit tab/page-script code. The personal build path does not inherently remove WebKit. The Chromium framework powers Chromium-backed browsing and Chrome services; WebKit-backed pages remain an app capability where selected by Ardia.
- Chromium-backed Chrome services include passwords/autofill, extensions, zoom, and search engines. These are engine-backed capabilities, not features added by `npm run build`.
- A new `ARDIA_DATA_DIR` is a new browser profile. Signing in again is a valid setup path, but cookies, local extension state, saved profile data, and other data in the old profile will not appear automatically.
- A custom build may have different signing/notarization and update behavior from the official release. The local app build is not equivalent to a signed public release package.
- An upstream update is eligible only when upstream has newer code and a compatible prebuilt ArdiaCore engine for the candidate commit and this Mac's platform/architecture is actually available. Verify the engine key and published artifact; do not rely on the prebuilt table alone. If either the code or engine is missing, stay on the current version and check again later rather than advancing with an older or mismatched engine. Once both are available, integrate the changes, run relevant checks, build, and make the app available. Do not blindly auto-merge or auto-publish: conflicts, migrations, and regressions still need gates. Public release still requires explicit user authorization.

## Desktop build commands

The root package manager is `pnpm@12.21.0`; Node is declared as `>=24`. `npm run` can invoke package scripts too, but use pnpm for normal repo work.

Two new root scripts were added in this session:

```sh
pnpm run app:daily
pnpm run app:dev
```

### `app:daily`

- Calls `scripts/install-gpui-daily.sh`.
- Builds the GPUI app with `scripts/build-gpui-macos.sh --release --brand release --out target/ardia-daily`.
- Copies the resulting `Ardia.app` into `~/Applications/Ardia.app` through a staging directory, replacing the previous personal app there.
- Removes the duplicate `target/ardia-daily` build output and staging bundle after installation succeeds; the installed app remains in `~/Applications`.
- Raycast's application launcher finds `.app` bundles in `/Applications` and `~/Applications` by path/name, so installing `~/Applications/Ardia.app` is enough to launch or switch to Ardia from Raycast without changing the bundle ID.
- Raycast's Ardia extension (`extras/raycast-ardia/src/scripts.ts`) is separate: it targets `application id "com.ardia.browser"` via AppleScript. However, `scripts/build-gpui-macos.sh --brand release` only keeps the `"Ardia"` display name and `AppIcon`; it leaves `CFBundleIdentifier` as `dev.ardia.browser` from `crates/ardia-app/resources/Info.plist` (only `scripts/release/gpui-archive.sh` sets `com.ardia.browser`).
- Keep `dev.ardia.browser` unless you deliberately want `com.ardia.browser`: in `crates/ardia-app/src/cli.rs`, `mac_data_folder` uses `Ardia GPUI` for `dev.ardia.browser`, whereas changing `CFBundleIdentifier` to `com.ardia.browser` shifts the default data directory to `~/Library/Application Support/com.ardia.browser` and breaks the CLI wrapper's `Ardia GPUI` default. If you need the Raycast extension's tab/profile commands on the personal build, changing `BUNDLE_ID` in a local build of `extras/raycast-ardia` to `"dev.ardia.browser"` avoids shifting the app's data directory.
- It does not publish a release and does not install to `/Applications`.

### `app:dev`

- Calls `scripts/gpui-dev-watch.mjs`.
- Builds a debug/dev-branded app into `target/ardia-dev` and starts its executable with `--background --data-dir "$HOME/Library/Caches/Ardia Dev Test"`.
- Watches Rust source under `crates/`, `third_party/gpui/`, `packages/core-rs/`, and `packages/ardiacore/`, plus root `Cargo.toml` and `Cargo.lock`.
- After a source change it stops the test process, incrementally rebuilds, and starts it again. Stop the watcher with Ctrl-C.
- The final `target/ardia-dev/Ardia.app` is retained while the watcher runs because it launches that executable. Packaging staging and temporary icon/download directories are cleaned after each build.
- This is not instantaneous hot reload. It recompiles and restarts; it is slower than applying a live patch but simpler and dependable.
- `engine/` is deliberately not watched. Chromium engine source changes require the documented engine build/publish workflow; rebuilding the GPUI app alone does not compile Chromium from source.
- Repository rules require test builds to run in the background with an isolated scratch data directory. The dev loop must not use the live profile or steal focus.

The macOS packager removes its partial app bundle, temporary prebuilt-engine download directories, icon compilation directories, and swap lock on exit, including build failures and handled termination signals. It keeps the final `--out` app, Cargo's `target` cache, the engine cache, and generated vendor caches for reuse. Never remove the Chromium build cache under `~/chromium-build/chromium_git/chromium/src/out`.

### Older commands and their scope

- `scripts/build-gpui-macos.sh --out <directory>` manually builds the desktop app (debug profile by default). Add `--release` for optimized code; it only creates the app bundle and does not install or publish it.
- Root `pnpm run build` runs `turbo run build` over `pnpm-workspace.yaml` (`packages/core`, `packages/plugin-sdk`, `packages/sync`), none of which define a `build` script; it does not build `apps/*` or the Rust/GPUI desktop browser. Most `apps/*`, `extras/*`, and `infra/*` sit outside the root pnpm workspace.
- Root `pnpm run dev` does not exist. `dev` commands in `apps/site`, `apps/docs`, `apps/phone`, `apps/dashboard`, and `apps/bot` launch those individual projects, not the desktop browser.
- `scripts/release.sh <version>` creates a signed/package release candidate according to release configuration; official nightly publishing uses the Release workflow and its smoke/performance gates. Do not use it for the everyday local app unless a release is explicitly requested.

## CLI and automation

- The `ardia` CLI is distributed as the official Command Line plugin, pinned in `apps/browser/official-plugins.json`; it is not the desktop browser executable and is not created by building `crates/ardia-app`.
- CLI 0.7 looked in the official app's data directory (`.../Application Support/Ardia`), while this local GPUI build uses `.../Application Support/Ardia GPUI`. The resulting socket lookup mismatch caused `Ardia isn't running, or Command Line isn't installed` even when the personal browser was running.
- The CLI and browser also need compatible control protocol versions. The repaired machine uses the official CLI 0.8.0, rather than a locally fabricated 0.8.0 CLI.
- The CLI needs `ARDIA_DATA_DIR` to target the GPUI profile. On this Mac that default is exported from the local `~/.zshenv`; the `ardia` command itself is a symlink directly to the installed CLI binary, with no wrapper.
- The CLI supports control operations such as listing tabs and browser automation; it requires Ardia to be running and the Command Line plugin/control endpoint to be available. Verify its own documented commands and protocol before assuming every command works with every app version.
- Signing in again does not fix a CLI data-directory mismatch; CLI path/version and browser profile are separate concerns.

## Local Mac state snapshot

Last checked on 2026-12-11. These are machine-specific details, not defaults for another contributor:

- `~/.local/bin/ardia` is a symlink directly to `~/Library/Application Support/Ardia/ProgramsV3/cli/current/bin/ardia`.
- The local `~/.zshenv` exports `ARDIA_DATA_DIR="${ARDIA_DATA_DIR:-$HOME/Library/Application Support/Ardia GPUI}"`, preserving a caller-provided value and otherwise selecting the GPUI profile.
- The former wrapper `~/.local/share/ardia-personal/ardia` and its now-empty directory were removed on 2026-12-11.
- `~/Library/Application Support/Ardia/ProgramsV3/cli/current` points to `0.8.0-b9b09897a106`; `current/bin/ardia --version` prints `ardia 0.8.0`.
- The old `0.7.0-28bf2a1def15` directory was removed. The old backup alias `~/.local/bin/ardia-before-personal` was also removed.
- The duplicate package formerly at `~/.local/share/ardia-personal/cli/` was removed on 2026-12-11. The active CLI remains in its app-support package; `ardia --version` still reports `0.8.0`.
- The CLI handshake was checked; a prior end-to-end smoke run also exercised tabs, browsing/page reading, JavaScript, clicking, userscripts, and hooks against a hidden scratch profile. Never infer that this validates future code changes.
- The local app bundle at `target/ardia-personal-release/Ardia.app` is a local ad-hoc-signed build with release optimization and dev branding. It initially used the nearest published ArdiaCore prebuilt, then was rebuilt on 2026-12-11 with the exact engine framework and replaced in place.
- On 2026-12-11, the current checkout's exact macOS engine key was `15fcc6d45b6e30f7c44ced23730783a302d9b6ad`. The official release `engine-15fcc6d45b6e` exists with the Apple Silicon archive, although the official `main` prebuilt table did not list this key at check time. Its release SHA-256 was verified from GitHub's release asset metadata and the matching row was added to this fork's `packages/ardiacore/prebuilt-engines.tsv`. The successful replacement build used that framework directly with `--framework`.
- Temporary CLI smoke builds/fixtures, the temporary engine download, the 14 GB Cargo target cache used for smoke/build work, and the duplicate CLI package were removed after the successful rebuild. The final app bundle and active CLI install were kept.
- Build caches under `target/` are generated artifacts, not installed software. In particular, never delete or clean the sacred Chromium tree at `~/chromium-build/chromium_git/chromium/src/out`.

## Project inventory

### Applications and services

- `crates/`: desktop browser application, GPUI interface, tabs/windows/sidebar/command bar, state/profile/theme, engine bridge, plugin host, control socket, telemetry, and shell runtime.
- `engine/`: patched Chromium framework and ArdiaCore native browser layer.
- `apps/browser/`: automation state, `official-plugins.json`, offline game assets, and boundary/convention tests (`conventions.test.mjs`, `boundaries.test.mjs`); the legacy web UI was retired in favor of GPUI.
- `apps/phone/`: iOS/Android browser app: browsing, tabs, search, history, library, media, permissions/privacy, settings, sync, voice, and phone-specific AI features documented in its guide.
- `apps/site/`: public landing/download page, release notes, device-specific download behavior, and first-party site analytics.
- `apps/docs/`: user/developer docs site, including CLI documentation.
- `apps/dashboard/`: internal telemetry, performance and issue-triage dashboard; includes replay/triage views.
- `apps/bot/`: Discord support bot that searches permitted Discord history, GitHub issues/PRs, and Ardia source; it also tracks release progress.
- `apps/vault/`: zero-knowledge Cloud Vault API/authentication and encrypted item/device sync service.
- `apps/videos/`: Remotion video compositions and rendering assets.

### Packages

- `packages/core`: shared TypeScript address-bar input parsing and suggestions.
- `packages/ardiacore`: shared ArdiaCore interface/page scripts and engine packaging helpers.
- `packages/core-rs`: shared Rust crypto, sync, import, update verification, and migration cores/FFI.
- `packages/import`: browser data import formats and fixtures.
- `packages/sync`: end-to-end encrypted sync through a user-selected folder/provider.
- `packages/plugin-sdk`: public APIs/types for Ardia plugins.
- `packages/shaders`: Meadow and window-backdrop shader code/assets.
- `packages/phone`: native phone modules/views for iOS and Android.

### Extras and infrastructure

- `extras/raycast-ardia`: Raycast extension to search/switch tabs and profiles and open tabs/windows through AppleScript.
- `extras/plugins/cloud-vault`: Cloud Vault sync plugin.
- `extras/plugins/kitchen-sink`: plugin API sample/feature playground.
- `extras/plugins/opencode-sidechat`: OpenCode side chat plugin.
- `extras/plugins/zen-tiling-shell`: programmable shell/layout example.
- `infra/feedback`: feedback service; `infra/telemetry`: OpenTelemetry collector and ClickHouse setup; `infra/site`, `infra/dashboard`, `infra/bot`, and `infra/vault`: deployment/runtime configuration; `infra/hexclave-cli`: Hexclave CLI dependency declaration.

## NPM/pnpm script inventory

These are scripts present in package manifests. Root `pnpm-workspace.yaml` only includes `packages/core`, `packages/plugin-sdk`, and `packages/sync`; most `apps/*`, `extras/*`, and `infra/*` are standalone and must be run from their own directory (for example `pnpm -C <dir> <script>`).

- Root: `app:daily` install personal daily app; `app:dev` watch/rebuild/restart dev app; `build` build JS workspaces; `typecheck` workspace typechecks; `test` workspace and root tests; `test:root` root-level tests; `test:portable`, `test:portable:mac`, `test:portable:packages` portable test groupings.
- `apps/site`: `dev` runs Astro locally; `build` creates the static site; `preview` serves the built site; `check` checks Astro; `deploy` runs the deploy script; `typecheck` runs Astro sync and TypeScript checks.
- `apps/docs`: `dev` watches docs locally; `build` generates the docs site. It has its own npm lockfile and is not in the pnpm workspace.
- `apps/dashboard`: `dev` runs Vite; `build` builds the dashboard; `start` runs its server; `test` runs tests; `typecheck` checks types.
- `apps/bot`: `dev` watches/runs the bot; `ask` asks a question from the terminal; `build` compiles TypeScript; `start` runs compiled output; `typecheck` checks types; `test` runs tests.
- `apps/phone`: `dev` starts Expo; `android` builds Android debug; `typecheck` checks app and test types; `test` runs app/script tests; `credits` updates credits data.
- `apps/vault`: `start` runs the API server; `migrate` runs database migrations; `test` runs service tests.
- `apps/videos`: `render` renders a composition; `studio` opens Remotion Studio; `typecheck` checks types.
- `extras/raycast-ardia`: `build` bundles the Raycast extension; `dev` installs/runs its development mode with rebuilds; `lint` checks it; `fix-lint` applies safe lint fixes; `test` tests AppleScript construction/response parsing.
- `infra/feedback`: `start` runs the feedback service; `local` runs it against local storage; `test` runs service tests.
- `packages/core`: `typecheck` checks types; `test` checks the shared bundle and runs package tests.
- `packages/sync`: `typecheck` checks types; `test:portable` runs portable tests and verifies the generated phone bundle; `test:bundle` tests the bundled sync script; `test` runs Rust/Swift and portable tests plus legacy migration coverage.
- `packages/plugin-sdk`: `typecheck` checks types; `test` runs SDK tests.
- `packages/shaders`: `typecheck` checks types; `test` validates Meadow shader output; `meadow` regenerates Meadow shader artifacts.
- `packages/phone`: `typecheck` checks native/shared phone package types.
- `infra/hexclave-cli` declares a dependency but has no npm scripts.

## Custom Features Todo

Planned personal customizations for this fork (`origin` is `https://github.com/tsha123/ardia`; upstream is `https://github.com/ardia-browser/ardia.git`):

1. **Update from upstream:** Add the official repository as the `upstream` remote. Before integrating, confirm there is newer upstream code and verify that a compatible prebuilt ArdiaCore engine for the candidate commit and this Mac's platform/architecture is published and downloadable. Proceed only when both are available; otherwise stay on the current version and check again later. Do not substitute an older or mismatched engine. Integrate the changes with this fork's custom changes in an isolated branch or worktree, stop for conflicts, run checks and rebuild, and replace the installed personal app only after success. Do not publish automatically.
2. **Optional per-profile passcode (implemented):** Any profile may be locked; Work and Personal are example names only. Switching into a locked profile prompts for its passcode, and leaving it relocks it so the next entry prompts again. Restored locked profiles show the unlock cover before the browser UI renders, and coordinator checks reject locked profile switches and window opens from other routes. The verifier is salted PBKDF2-HMAC-SHA256 in the device's OS secure storage; lock state and verifier do not sync. Changing or removing a passcode requires the current passcode, and there is no in-app recovery. This is an in-app access gate, not encryption of profile files or protection from someone with access to the same macOS account.
3. **Built-in personal password manager (low priority / optional):** Potentially build a custom password manager in-house if the user prefers not to rely on Dashlane.

## Verification status and limits

- The personal passcode feature has focused verifier tests and must pass the affected Rust crate checks before it is considered ready.
- The script behavior described above is based on its implementation and the existing build helper; verify it on the target Mac before relying on it.
- Do not describe the dev loop as GPUI hot reload: it performs an incremental Cargo build and restarts the process.
- Do not say the 0.8 CLI was downloaded from the browser's official website. It was obtained as the pinned official CLI plugin build and verified as version 0.8.0.
- Do not confuse CLI 0.7/0.8 with browser app version numbers. They are separate versioned components.

# AGENTS.md — Writer desktop app

A fully local Tauri 2 desktop writing app: Rust + rusqlite backend, vanilla
TypeScript frontend, bundled Quill editor. No server. Optional AI features call
OpenRouter only when an API key is configured.

## Environment and commands

The Node toolchain is managed by nvm but is not on the non-interactive shell
PATH. Prefix frontend commands with:

```sh
export PATH="$HOME/.nvm/versions/node/v26.15.0/bin:$PATH"
```

From the project root:

```sh
npm install
npm run tauri dev        # desktop development
npm run build            # tsc --noEmit + Vite production build
cd src-tauri
cargo test               # 38+ backend tests
cargo fmt --check
cargo clippy --all-targets
```

Release build (Apple Silicon):

```sh
APPLE_SIGNING_IDENTITY="-" npm run tauri build -- \
  --target aarch64-apple-darwin --bundles app
```

The bundle lands at
`src-tauri/target/aarch64-apple-darwin/release/bundle/macos/Writer.app`.

## Layout

```
src/                      TypeScript SPA
  main.ts                 bootstrap, hash router, page dispatch
  router.ts               hash routes
  api.ts                  typed invoke wrappers, run event subscription
  types.ts                DTOs shared with Rust serde structs
  components/
    dialogs.ts            in-app prompt/confirm/alert replacements
    nav.ts                shared page header
    trace.ts              AI run trace + streaming helper
  pages/                  home, story, settings, snapshots, AI pages
src-tauri/
  src/lib.rs              app setup, media protocol, command registry
  src/db.rs               schema/migrations, SQLite open
  src/models.rs           row structs + page DTOs + settings
  src/state.rs            shared AppState
  src/config.rs           app-data paths, config.json, env overrides
  src/delta.rs             Quill delta text/quote/splice helpers
  src/status.rs            claim/source/summary status resolution
  src/runs.rs              in-memory AI run registry + events
  src/commands/            Tauri command handlers
  src/ai/                  OpenRouter client, harness, tools, workflows
```

## Data and settings

All user data lives outside the repository, under the platform app-data
directory. On macOS:

```
~/Library/Application Support/com.cwpearson.writer2/
  writer.db
  media/
  config.json
```

- `config.json` stores AI settings, including the OpenRouter key in plaintext
  with `0600` permissions. Do not add it to source control.
- Environment variables such as `OPENROUTER_API_KEY` override file settings at
  load time. Saving settings persists the effective values.
- Schema migration is `CREATE TABLE IF NOT EXISTS` in `src/db.rs`. The schema is
  the app's own.
- SQLite runs WAL mode with one shared connection behind a mutex, matching the
  app's single-window assumptions.
- Media files are named with a timestamp and scene id. Rows and files must be
  cleaned together when deleting scenes/stories/trash/snapshots.

## Frontend rules and gotchas

- **Webview dialogs:** `window.prompt` does not work in WKWebView. Never use
  native `prompt`/`confirm`/`alert`. Use `src/components/dialogs.ts`
  (`askText`, `askConfirm`, `showAlert`). This applies to new pages too.
- **Quill container lookup:** construct Quill with the toolbar *element*, not a
  `"#toolbar"` selector when the editor DOM is still detached (the story page
  builds a `DocumentFragment` first). A selector lookup fails and leaves the
  toolbar module without `handlers`, causing
  `undefined is not an object (evaluating 'this.handlers[e]=t')`.
- **Quill images:** stock Quill sanitizes image URLs to `http`, `https`, and
  `data`, which rejects the custom media scheme. `src/pages/story.ts` registers
  a `LocalImage` blot allowing `writer-media://`. Keep that override.
- **Local assets only:** Quill, its resize module, CSS, and the favicon are
  bundled through npm/Vite. Do not reintroduce CDN links.
- **Routing:** the app uses hash routes (`#/stories/1/scene/2`) so it works
  under Tauri's production asset protocol. Navigate with `navigate()` or by
  setting `location.hash`; direct history API paths are avoided.
- **Tauri IPC typing:** command arguments use camelCase in TypeScript
  (`storyId`, `notesDelta`) and snake_case in Rust (`story_id`,
  `notes_delta`). Rust return structs serialize with snake_case fields.
- **Last scene:** updates the last opened scene per story in
  `localStorage` (`writer.lastScene.<storyId>`). Opening a story without a
  scene id resumes it; trashed/missing scenes fall back to the first active
  scene. Text size is also persisted in `localStorage`.
- **Destructive actions** must go through `askConfirm`; never rely on native
  confirm dialogs.
- **Run events:** AI pages subscribe with `listenRuns` from `api.ts`, then
  immediately call `api.getRun` to seed the log/content because Tauri events
  are not replayed. Filter events by `run_id`.

## Backend rules and gotchas

- Commands live in `src-tauri/src/commands/`, are registered in
  `src-tauri/src/lib.rs`, and return `Result<T, String>`. Keep errors as the
  short user-facing strings the frontend displays.
- Tauri commands are called by name exactly as registered. There is no HTTP
  routing layer.
- `AppState` is cheaply cloneable (`Arc` fields). Background AI work clones it
  and may outlive the command call.
- Media is served by the custom `writer-media://localhost/<mediaId>` protocol
  registered in `lib.rs`; the handler looks up the DB row and reads from the
  media directory. Scene deltas store that URL, not an absolute file path.
- Snapshots store authored state only (`snapshotData`: story title, scenes,
  media rows) and copy image bytes under `media/snapshots/<id>/`. AI-derived
  tables are intentionally excluded. A restore snapshots the live state first.
- Manual scene saves intentionally do **not** use optimistic concurrency
  checks: the app is single-window. `scene.version` still increments and is
  meaningful for AI summary/claim staleness and the AI `edit_scene` conflict
  check.
- The app is fully local and single-user. The OS account protects the data, and
  there is no network service.
- The capability file grants `core:default`, `core:event:default`,
  `opener:default`, and `dialog:default`. New native plugins need their
  capability added in `src-tauri/capabilities/default.json`.
- The custom protocol scheme and `writer-media` image URLs are sensitive to
  CSP. The current config uses `csp: null`; if tightening CSP, include
  `img-src ... writer-media:` and the Tauri IPC origins.

## AI specifics

- AI is enabled only when `settings.openrouter_api_key` is non-empty. Story
  navigation hides AI links otherwise; AI page commands return `not found`.
- Runs are intentionally in-memory only (`RunRegistry`): they are progress
  state, not durable data. Restarting the app loses in-flight/recent run
  traces. Chats and all derived character/plot/What's Next data are persisted
  in SQLite.
- The OpenRouter client uses blocking `tauri::async_runtime::block_on` on
  dedicated worker threads. Do not call that code from inside an async Tauri
  command/runtime thread.
- AI workflows must preserve the existing guarantees:
  - character claims cite verbatim scene quotes; sources store rune offsets and
    the scene version at capture time;
  - unavailable sources hide scene id and quote from model-facing views;
  - plot summaries are one per active scene, stamped with the scene version;
  - chat has one in-flight run per chat and truncates later turns when a user
    message is edited;
  - the first `edit_scene` write per run takes an automatic snapshot
    (`Auto-snapshot before AI scene edit`);
  - `edit_scene` requires one exact, case-sensitive match and refuses matches
    that span embedded objects.
- Tool results include `turn`, `turn_budget`, and `turns_remaining`. Keep that
  contract when adding tools.
- AI requests leave the machine only when configured; everything else stays
  local.

## Verification

- Run `cargo test` and `npm run build` after changes.
- `cargo fmt --check` should pass; clippy warnings are currently acceptable but
  avoid adding errors.
- Manual smoke test:
  1. Create a story, type, wait for **Saved**.
  2. Add/reorder/trash/restore scenes.
  3. Take a snapshot, change text, restore it.
  4. Insert an image and confirm it renders.
  5. Quit/reopen; confirm text and last-scene resume.
  6. Settings opens and reveals the data folder.
  7. With no API key, AI links stay hidden.
- Live AI has been tested with mocks, not against a real OpenRouter key. Treat
  a live characters/plot/chat run as the remaining integration check.

## Packaging and CI

`.github/workflows/build-mac.yml` builds an Apple Silicon `Writer.app` and
`Writer.dmg` on a GitHub macOS runner, ad-hoc signs it
(`APPLE_SIGNING_IDENTITY: "-"`), and uploads the `.dmg` as
`Writer-macos-arm64`. It runs on pushes to `master` and manual dispatch, and is
also called as a reusable workflow so the release path shares one build
definition.

`.github/workflows/release-mac.yml` runs on `v*` tags (or manual dispatch with
an existing tag). It calls `build-mac.yml`, verifies the tag equals
`v<tauri.conf.json version>`, and publishes a GitHub Release with the `.dmg`
attached. Bump `version` in `package.json`,
`src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml` (the runtime version
shown in Settings and the About panel comes from `CARGO_PKG_VERSION`) before
tagging.

The workflows expect the repository root to be this project (where
`package.json` and `src-tauri/` live). The upload step must leave
`archive` at its default: with `archive: false`, upload-artifact names the
artifact after the uploaded file and ignores `name`, so the release job's
download by name fails. Note that a tag-triggered run uses the workflow files
as of that tag; use `workflow_dispatch` on `master` to release an older tag
with the current workflow.

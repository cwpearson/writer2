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
cargo test               # 59+ backend tests
cargo fmt --check
cargo clippy --all-targets
```

Release and packaging steps (signed local build, version bumps, CI workflows)
live in [docs/release.md](docs/release.md).

## Layout

```
src/                      TypeScript SPA
  main.ts                 bootstrap, hash router, page dispatch
  router.ts               hash routes
  api.ts                  typed invoke wrappers, run event subscription
  types.ts                DTOs shared with Rust serde structs
  session.ts              in-memory scene drafts + serialized flush
  lifecycle.ts            active-page flush hook for route changes/quit
  components/
    dialogs.ts            in-app prompt/confirm/alert replacements
    nav.ts                shared page header
    trace.ts              AI run trace view + streaming helper
    scenePane.ts          scene list, reorder, trash/restore controls
    chatMessage.ts        chat message DOM + live assistant view
  editor/
    quill.ts              Quill setup, LocalImage blot, toolbar, image upload
    prefs.ts              localStorage pane/text-size/last-scene prefs
    saveController.ts     debounce/retry/periodic/lifecycle save policy
  chat/
    transcriptController.ts chat transcript render, streaming, inline edit
  pages/                  page composition (home, story, settings,
                          snapshots, AI pages)
src-tauri/
  src/lib.rs              app setup, media protocol, command registry
  src/db.rs               schema/migrations, SQLite open
  src/models/             shared Rust models (re-exported from mod.rs)
    rows.rs               persisted row structs
    pages.rs              page/view DTOs
    responses.rs          command response types
    settings.rs           Settings + defaults
    constants.rs          model/status constants
  src/state.rs            shared AppState
  src/config.rs           app-data paths, config.json, env overrides
  src/delta.rs             Quill delta text/quote/splice helpers
  src/media.rs            media paths/filenames, cleanup, snapshot dirs
  src/status.rs           claim/source/summary status computation only
  src/runs.rs             in-memory AI run registry + events
  src/commands/           thin Tauri command adapters
  src/store/              SQL queries, row mappers, typed loaders
    mod.rs                dynamic IN-clause query/execute helpers
    stories.rs            story rows/loaders + touch_story
    scenes.rs             scene rows/loaders + insert_scene
    chat.rs               chat + message persistence
  src/services/           domain operation modules
    scenes.rs             scene load/save/create/reorder/trash/restore/delete
    snapshots.rs          snapshot save/restore/delete + auto-snapshots
  src/characters/         character records, evaluation, services,
                          page/AI presenters, character tests
  src/backup/             export/import archive, database, and service
  src/ai/
    protocol.rs           OpenRouter wire types + serde helpers
    client.rs             LlmClient trait, blocking adapter, config mapping
    transport/openrouter.rs OpenRouter HTTP + SSE transport
    runtime.rs            run spawning/lifecycle/budget/model defaults
    harness.rs            tool loop, compaction, budgets
    tools/                tool schemas/handlers (character/ split by role)
    workflows.rs          characters/plot/what's-next/chat workflows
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
  `data`, which rejects the custom media scheme. `src/editor/quill.ts` registers
  a `LocalImage` blot allowing `writer-media://`. Keep that override.
- **Editor composition:** `pages/story.ts` composes `buildScenePane`,
  `editor/quill.ts`, `editor/prefs.ts`, `editor/saveController.ts`, and
  `StorySession`. Keep debounce/retry/periodic/visibility/lifecycle save policy
  in `SaveController`, and localStorage keys in `editor/prefs.ts`.
- **Chat composition:** `pages/chat.ts` delegates transcript rendering,
  streaming, and inline user-message editing to `ChatTranscriptController`;
  message DOM views live in `components/chatMessage.ts`.
- **Local assets only:** Quill, its resize module, and CSS are bundled through
  npm/Vite. Do not reintroduce CDN links.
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
- Keep command handlers thin adapters: SQL/row mappers/loaders belong in
  `store/`, domain operations in `services/` or `characters/`, media path and
  cleanup helpers in `media.rs`, and backup logic in `backup/`. `status.rs` is
  only for status computation, not repository loaders.
- Scene commands (`commands/scenes.rs`) delegate to `services/scenes.rs` for
  editor loading, saves, reorder, trash/restore policy, and media-aware deletion;
  shared scene/story write helpers (`insert_scene`, `touch_story`) live in
  `store/`.
- Shared model types stay split under `src/models/` (`rows`, `pages`,
  `responses`, `settings`, `constants`) and are re-exported from
  `src/models/mod.rs`; keep existing `crate::models::*` imports working.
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
  Persistence lives in `services/snapshots.rs`; snapshot commands are adapters.
- `backup/` splits export/import into archive read/write + manifest/path
  validation (`archive.rs`), SQLite backup/restore/validation (`database.rs`),
  and staged import/rollback orchestration (`service.rs`). Exported archives
  include `writer.db`, `media/`, and (when present) `config.json`.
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
- Keep the AI layers separated: `protocol.rs` holds wire types/serde helpers,
  `transport/openrouter.rs` handles HTTP + SSE, `client.rs` owns the
  `LlmClient` trait/blocking adapter/config mapping, and `runtime.rs` owns run
  spawning/lifecycle/budgets. Workflows launch runs through `spawn_ai_run`.
- Character domain operations and source resolution live in `characters/`
  (`domain.rs`, `store.rs`, `service.rs`), with separate page and AI presenters
  (`page_view.rs`, `ai_view.rs`). AI character tools under
  `ai/tools/character/` are adapters over that module; keep the page/AI view
  split so unavailable sources stay hidden from model-facing JSON.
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
- `cargo fmt --check` must pass, and `cargo clippy --all-targets` must be clean
  (zero warnings) — this is mandatory.
- Do not disable lints (for example `#[allow(...)]` attributes or config
  changes) without explicit user permission; fix the warning instead.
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

Release builds, version bumps, and the `build-mac.yml` / `release-mac.yml`
workflows are documented in [docs/release.md](docs/release.md).

# writer2

A fully local desktop port of the Writer web app, built with Tauri 2, Rust,
SQLite, and vanilla TypeScript.

## Development

```sh
export PATH="$HOME/.nvm/versions/node/v26.15.0/bin:$PATH"  # if using nvm
npm install
npm run tauri dev
```

The app stores its database, media, and settings under the platform app-data
directory:

- macOS: `~/Library/Application Support/com.cwpearson.writer2/`
  - `writer.db`
  - `media/`
  - `config.json` (0600)

Use **Settings → Reveal data folder** to open it.

## Build

```sh
npm run tauri build
```

## Features

- Stories, scenes, Quill rich-text editor, notes, autosave, and image uploads
- Scene and story trash with restore/permanent delete
- Restorable snapshots, including image copies
- Optional AI workflows through OpenRouter:
  - Grounded character sketches
  - Per-scene plot summaries
  - What's Next suggestions
  - Streaming, tool-enabled chat that can edit scenes

AI is disabled until an OpenRouter API key is entered in Settings. Only AI
requests leave the machine; writing data and media remain local.

## CI

`.github/workflows/build-mac.yml` builds an Apple Silicon `Writer.app` on a
GitHub-hosted macOS runner and uploads it as `Writer-macos-arm64`. The bundle is
ad-hoc signed (`APPLE_SIGNING_IDENTITY: "-"`), so no Apple account is required;
first launch may need right-click → Open on another Mac.

## Releases

Pushing a `v*` tag (for example `v2.0.0`) runs
`.github/workflows/release-mac.yml`, which builds the same app bundle and
publishes a GitHub Release with `Writer.app.tar.gz` attached. The tag must match
the version in `src-tauri/tauri.conf.json`, so bump `package.json` and
`src-tauri/tauri.conf.json` first:

```sh
git tag v2.0.0
git push origin v2.0.0
```

## Notes

- There is no login. The OS user account protects the local data.
- Fresh databases only; there is no importer from the Go web app.
- External assets are bundled locally (Quill, resize module, CSS, favicon).

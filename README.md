# writer2

A fully local desktop port of the Writer web app, built with Tauri 2, Rust,
SQLite, and vanilla TypeScript.

## Download

Grab the newest build from the **[latest release](https://github.com/cwpearson/writer2/releases/latest)**.
The direct link to the asset is
`https://github.com/cwpearson/writer2/releases/latest/download/Writer.app.tar.gz`
(Apple Silicon, `Writer.app.tar.gz`):

```sh
curl -LO https://github.com/cwpearson/writer2/releases/latest/download/Writer.app.tar.gz
tar xzf Writer.app.tar.gz
mv Writer.app /Applications/
xattr -dr com.apple.quarantine /Applications/Writer.app
```

The bundle is ad-hoc signed and not notarized, so on first launch macOS says
“Apple could not verify that ‘Writer’ is free of malware” and offers only
*Move to Trash* / *Done*. Since macOS 15 there is no right-click → *Open*
bypass for un-notarized apps; the `xattr` line above clears the quarantine flag
that the download carries, which is the fix. Downloading again re-applies the
flag, so re-run that line (or use *System Settings → Privacy & Security → Open
Anyway*).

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
first launch on another Mac needs `xattr -dr com.apple.quarantine Writer.app`
after downloading (see [Download](#download)).

## Releases

Pushing a `v*` tag (for example `v2.0.0`) runs
`.github/workflows/release-mac.yml`, which builds the same app bundle and
publishes a GitHub Release with `Writer.app.tar.gz` attached.

Bump the version in all three places and keep them identical:

1. `package.json` — the npm package version.
2. `src-tauri/tauri.conf.json` — the bundle version; the release workflow
   rejects a tag that is not `v<this version>`.
3. `src-tauri/Cargo.toml` — the Rust package version. The app reads it at
   compile time (`CARGO_PKG_VERSION`), so this is what **Settings** and the
   macOS **About** panel display. Forgetting it ships a build whose UI shows
   the previous version even though the bundle and tag are correct.

Then let Cargo update `src-tauri/Cargo.lock`, commit the version bump, and tag:

```sh
cd src-tauri && cargo check && cd ..
git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock
git commit -m "Release v2.0.0"
git tag v2.0.0
git push origin master
git push origin v2.0.0
```

## Notes

- There is no login. The OS user account protects the local data.
- Fresh databases only; there is no importer from the Go web app.
- External assets are bundled locally (Quill, resize module, CSS, favicon).

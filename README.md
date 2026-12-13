# writer2

A desktop writing app built with Tauri 2, Rust, SQLite, and vanilla TypeScript.

## Download

Grab the newest build from the **[latest release](https://github.com/cwpearson/writer2/releases/latest)**
(Apple Silicon).

Double-click the downloaded `.dmg` and drag **Writer** into your Applications folder.
Then run:

```sh
xattr -dr com.apple.quarantine /Applications/Writer.app
```

The app is ad-hoc signed and not notarized, so the above manually clears Apple's quarantine flag.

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

Signed release builds, version bumps, and publishing are covered in
[docs/release.md](docs/release.md).

## Features

- Stories, scenes, Quill rich-text editor, notes, autosave, and inline images
- Scene and story trash with restore/permanent delete
- Restorable snapshots, including image copies
- Optional AI workflows through OpenRouter:
  - Character sketches
  - Plot summaries
  - What's Next suggestions
  - Agentic tool-enabled chat about the story

AI features are disabled until an OpenRouter API key is entered in Settings.

> [!WARNING]
> Using AI features will almost certainly cause verbatim text of your story to be sent to the configured AI endpoint.

## Notes

- The OS user account protects the local data.
- External assets are bundled locally (Quill, resize module, CSS).

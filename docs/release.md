# Releases

How Writer is built and published. The app is Apple Silicon only and ad-hoc
signed: no Apple Developer account or notarization is involved, so first launch
on another Mac needs
`xattr -dr com.apple.quarantine /Applications/Writer.app`.

## Version bump

Bump the version in all three places and keep them identical:

1. `package.json` — the npm package version.
2. `src-tauri/tauri.conf.json` — the bundle version; the release workflow
   rejects a tag that is not `v<this version>`.
3. `src-tauri/Cargo.toml` — the Rust package version. The app reads it at
   compile time (`CARGO_PKG_VERSION`), so this is what **Settings** and the
   macOS **About** panel display. Forgetting it ships a build whose UI shows
   the previous version even though the bundle and tag are correct.

Then let Cargo update `src-tauri/Cargo.lock`, keep the root version in
`package-lock.json` in step, commit the version bump, and tag:

```sh
cd src-tauri && cargo check && cd ..
git add package.json package-lock.json src-tauri/tauri.conf.json \
  src-tauri/Cargo.toml src-tauri/Cargo.lock
git commit -m "Release v2.0.0"
git tag v2.0.0
git push origin master
git push origin v2.0.0
```

## Local release build

```sh
APPLE_SIGNING_IDENTITY="-" npm run tauri build -- \
  --target aarch64-apple-darwin --bundles app
```

The bundle lands at
`src-tauri/target/aarch64-apple-darwin/release/bundle/macos/Writer.app`.

## CI workflows

`.github/workflows/build-mac.yml` builds an Apple Silicon `Writer.app` and a
versioned `Writer_<version>_aarch64.dmg` on a GitHub macOS runner, ad-hoc signs
it (`APPLE_SIGNING_IDENTITY: "-"`), and uploads the `.dmg` as
`Writer-macos-arm64`. It runs on pushes to `master` and manual dispatch, and is
also called as a reusable workflow so the release path shares one build
definition. Doc-only changes (`README.md`, `AGENTS.md`, `docs/**`) are skipped.

`.github/workflows/release-mac.yml` runs on `v*` tags (or manual dispatch with
an existing tag). It calls `build-mac.yml`, verifies the tag equals
`v<tauri.conf.json version>`, and publishes a GitHub Release with the `.dmg`
attached as `Writer-<version>-aarch64.dmg`. The bundle inside is always
`Writer.app`.

The workflows expect the repository root to be this project (where
`package.json` and `src-tauri/` live). The upload step must leave `archive` at
its default: with `archive: false`, upload-artifact names the artifact after
the uploaded file and ignores `name`, so the release job's download by name
fails. Note that a tag-triggered run uses the workflow files as of that tag;
use `workflow_dispatch` on `master` to release an older tag with the current
workflow.

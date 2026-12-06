# Release and signing notes

This document covers shipping Sweep 0.1.x installers. The GitHub Actions
workflow `.github/workflows/build.yml` builds the Windows NSIS installer and both
macOS DMGs on tag pushes. `.github/workflows/ci.yml` runs tests and type checks
on every push and pull request.

## Version checklist

Update all five places before tagging:

1. `package.json` → `version`
2. `package-lock.json` → root `version` (run `npm install --package-lock-only`)
3. `src-tauri/Cargo.toml` → `version`
4. `src-tauri/Cargo.lock` → the `sweep` package entry (refreshed by the next
   `cargo check`)
5. `src-tauri/tauri.conf.json` → `version`

Then run:

```powershell
npm test
npm run typecheck
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

## Auto-update (GitHub Releases)

Sweep uses Tauri's updater plugin against:

```text
https://github.com/yixin8875/sweep/releases/latest/download/latest.json
```

The public key is stored in `src-tauri/tauri.conf.json`; the private key is
**not** in the repository. A key pair was generated locally at:

```text
%USERPROFILE%\.tauri\sweep.key       # private, keep secret and back it up
%USERPROFILE%\.tauri\sweep.key.pub   # public, already in tauri.conf.json
```

Losing the private key permanently prevents existing installations from
receiving updates. Never commit it.

The pair above was generated once with:

```powershell
npx tauri signer generate -w "$HOME\.tauri\sweep.key"
```

Do not regenerate it for an existing release line: the public key baked into
installed apps would no longer match new artifacts.

### GitHub secrets

Add these repository secrets (Settings → Secrets and variables → Actions):

| Secret | Value |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | full contents of `sweep.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | key password; leave unset/empty if the key has none |

The tag workflow builds with `bundle.createUpdaterArtifacts: true`, uploads the
installers plus `.sig` files, runs `scripts/verify-updater-signature.mjs`, and
only then undrafts the GitHub Release. Draft releases are ignored by
`/releases/latest/`, so a build that fails verification never becomes visible to
the updater. Signing secrets are passed only to the build step; earlier install
steps and third-party actions do not receive them, and every action is pinned
to a commit SHA.

### Local release builds

Every `tauri build` now needs the signing key:

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content "$HOME\.tauri\sweep.key" -Raw
npm run dist:win
```

On a Mac, `npm run dist:mac` builds both the `.app` and the DMG, which is what
produces the `.app.tar.gz` updater artifact and its `.sig`. Use
`npm run dist:mac:universal` for a universal build. Fix the bundled CLI
permissions before signing (see the README) so signing does not cover a bundle
that later changes on first launch.

### Publishing an update

1. Bump the version in `package.json`, `package-lock.json`,
   `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and
   `src-tauri/tauri.conf.json`.
2. Run the checks in the version checklist below.
3. Commit, tag (for example `v0.1.2`), and push the tag.
4. Wait for the three matrix builds to verify their signatures. The separate
   `publish` job then undrafts the release; confirm it contains `latest.json`,
   the installers, and the platform `.sig` assets.
5. An installed older version checks five seconds after launch when
   “启动时自动检查更新” is enabled, or immediately from Settings → About →
   “检查更新”. The dialog downloads, verifies the signature, installs, and
   restarts the app.

## Windows (NSIS)

Build locally with `npm run dist:win`. The installer is written under
`src-tauri/target/release/bundle/nsis/`.

- The build is unsigned unless a code-signing certificate is configured. Windows
  SmartScreen shows “Windows protected your PC” on first launch; users must
  choose “More info → Run anyway”.
- Put that explanation in every release note that ships an unsigned installer.
- The installer uses `downloadBootstrapper` for WebView2, so a machine without
  WebView2 needs network access during setup. Switch
  `bundle.windows.webviewInstallMode` to `embedBootstrapper` or
  `offlineInstaller` for offline distribution (larger installer).
- Verify a release build by installing into a clean VM snapshot, launching from
  the Start menu, and running one clean preview, one uninstall, and one
  optimization before signing off.

## macOS signing and notarization

Unsigned DMGs require users to right-click the app and choose “Open”, or to
remove the quarantine attribute manually. Prefer signing and notarizing.

The workflow imports a Developer ID Application certificate when these secrets
are present:

| Secret | Purpose |
| --- | --- |
| `APPLE_CERTIFICATE` | base64-encoded `.p12` certificate |
| `APPLE_CERTIFICATE_PASSWORD` | password for the `.p12` |
| `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID` | Apple ID used for notarization |
| `APPLE_PASSWORD` | app-specific password |
| `APPLE_TEAM_ID` | Apple developer team ID |

### Signing spike (run once on a Mac)

The bundled `status-go` and `analyze-go` binaries are nested Mach-O files. Sign
them before the outer app so `--deep` verification succeeds:

```bash
find resources/mole-cli-macos -type f -perm -111 -print0 \
  | xargs -0 file | grep 'Mach-O' | cut -d: -f1
codesign --force --timestamp --options runtime \
  --sign "$APPLE_SIGNING_IDENTITY" path/to/status-go
codesign --force --timestamp --options runtime \
  --sign "$APPLE_SIGNING_IDENTITY" path/to/analyze-go
codesign --force --timestamp --options runtime \
  --sign "$APPLE_SIGNING_IDENTITY" "Sweep.app"
codesign --verify --deep --strict --verbose=2 "Sweep.app"
spctl -a -vv "Sweep.app"
```

The Tauri bundler normally signs nested sidecars; confirm this on the actual
build output rather than assuming it. Then notarize and staple:

```bash
xcrun notarytool submit Sweep.dmg --apple-id "$APPLE_ID" \
  --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" --wait
xcrun stapler staple Sweep.dmg
spctl -a -vv -t open --context context:primary-signature Sweep.dmg
```

Finish with a cold start on a machine that never had the app installed, with the
network on for the first notarization check.

### Unsigned macOS path

If a DMG ships unsigned, release notes must say: drag Sweep to Applications,
right-click → Open, then confirm. Do not tell users to disable Gatekeeper
globally.

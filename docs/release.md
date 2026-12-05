# Release and signing notes

This document covers shipping Sweep 0.1.x installers. The GitHub Actions
workflow `.github/workflows/build.yml` builds the Windows NSIS installer and both
macOS DMGs on tag pushes. `.github/workflows/ci.yml` runs tests and type checks
on every push and pull request.

## Version checklist

Update all four places before tagging:

1. `package.json` → `version`
2. `package-lock.json` → root `version` (run `npm install --package-lock-only`)
3. `src-tauri/Cargo.toml` → `version`
4. `src-tauri/tauri.conf.json` → `version`

Then run:

```powershell
npm test
npm run typecheck
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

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

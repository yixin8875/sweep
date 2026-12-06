# Third-party notices

Sweep itself is distributed under the MIT license (see `package.json`).

## Mole CLI

Sweep invokes a bundled copy of the open-source Mole CLI for scanning, cleaning,
uninstalling, optimizing, and disk analysis. Sweep is an independent project and
is not affiliated with the Mole maintainers.

- Project: **Mole** — <https://github.com/tw93/Mole>
- License: **GNU General Public License v3.0**
- Bundled Windows build: `resources/mole-cli` — version **1.47.0**
- Bundled macOS builds: `resources/mole-cli-macos/{arm64,x64}` — version **1.76.0**
- Modifications: none. The bundled CLI files are copied unmodified from the
  upstream releases.
- License texts are shipped with each copy (`resources/mole-cli/LICENSE` and
  `resources/mole-cli-macos/*/LICENSE`) and are included in the Windows and
  macOS installers.
- Corresponding source: the complete source for these versions is published by
  the upstream project at <https://github.com/tw93/Mole> (release tags
  `v1.47.0` and `v1.76.0`). Anyone who received a Sweep binary may also request
  the corresponding source by opening an issue in this repository.

Because Mole is GPL-3.0, redistribution of Sweep installers that contain the
Mole CLI must preserve the license text and the source offer above. If you patch
the bundled CLI, publish the patched source as well.

## JavaScript and Rust dependencies

Sweep's frontend uses React, the Tauri JavaScript API, Vite, and TypeScript.
The Rust backend uses Tauri, serde, tokio, and the crates listed in
`src-tauri/Cargo.lock`. Their licenses are available from the respective
packages (`node_modules/*/LICENSE`, crate sources, and `cargo metadata`).

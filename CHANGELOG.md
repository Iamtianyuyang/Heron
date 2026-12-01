# Changelog

Heron uses `0.0.<build>` versions. Installer artifacts for each version are kept
under `dist/releases/<version>/` so the previous stable build remains available.

## 0.0.52 — 2026-12-01

- Add right-click menus to project files and folders, theory selections, and
  association rows. Menus are keyboard reachable with `Shift+F10` or the menu
  key, keep selection and focus, and clamp to the viewport.
- Guard code-anchor navigation and AI partition work against project switches,
  stale link views, and late async responses; keep stale links in review instead
  of acting on wrong files.
- Package the local network sidecar per target platform, with separate Windows
  and Linux Tauri resources. 0.0.52 ships Windows NSIS/MSI and Linux deb/AppImage
  installers; NSIS, deb, and AppImage were installed or launched with the bundled
  sidecar on their target platforms.
- Run TypeScript Node tests through the standard `npm test` script and keep the
  experiment submission test deterministic.
- Refresh README screenshots, product status, architecture, and subsystem notes.

## 0.0.51

- Summarize AI partition replies in the agent panel and keep the experiment
  submission test deterministic.

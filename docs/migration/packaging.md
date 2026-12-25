# Packaging and installed-layout verification

Status: **migration work in progress**. The Rust + GPUI target is not cut over and no distributable Windows or Linux installer has been produced yet. The legacy Tauri application remains the runnable fallback; see [the migration reference](rust-gpui-sqlite.md) and [parity checklist](parity.md).

## What is implemented

`tests/migration/run-package-smoke.mjs` validates the next packaging slice without claiming installer parity:

```powershell
node tests/migration/run-package-smoke.mjs --no-build
```

With no `--no-build`, the script builds `heron-gpui` first using the cached Rust dependencies. Options:

| Option | Effect |
| --- | --- |
| `--profile debug\|release` | Select `target/debug/heron-gpui.exe` or `target/release/heron-gpui.exe` (default: `debug`) |
| `--binary <path>` | Use an explicit built executable; no cargo build is run |
| `--no-build` | Use the existing executable without invoking cargo |
| `--timeout-ms <ms>` | Window wait timeout, minimum 5000 ms (default: 20000) |

For each run the script creates `tmp/dev/migration/package-smoke-*`, copies **only** `heron-gpui.exe` into `install/`, and records the source and installed SHA-256 hashes. It copies `examples/ddpm-2d` into a disposable project, creates an isolated `HERON_DATA_DIR`, and launches the installed executable from a separate temporary working directory outside the repository with `HERON_DOCUMENT=theory/ddpm.md`.

The probe requires Windows and no other running `heron-gpui.exe`. It verifies:

- a visible real `Zed::Window` titled `Heron`, a non-blank 1440×900 client capture, and the document-header control (evidence that the project document loaded rather than only an empty window);
- `.heron.lock` is created while the process is open, `heron.db` is created in the isolated data directory with a valid SQLite header, and `theory/links.yaml` is not written;
- the original `examples/ddpm-2d` and the disposable project copy keep identical file hashes;
- `WM_CLOSE` exits normally with code 0, the lock is released, and no `heron-gpui.exe` process remains;
- PE imports are audited when `objdump` is available, and the output records which Windows installer tools are present or missing on the machine.

The result is written to `tmp/dev/migration/package-smoke.json` (and a copy under the run directory). It contains source/install hashes, launch `cwd`, install file list, PE dependencies, screenshot metadata, lock/database lifecycle, fixture diffs, close result, steps and explicit scope boundaries.

When this report exists and still matches the current `heron-gpui.exe`, `node tests/migration/run-parity.mjs` validates it as the optional `packaging.portable-smoke` component and includes it under `packagingSmoke` in `tmp/dev/migration/report.json`. `packaging.cutover` remains partial until installer, signing, upgrade/rollback, clean-machine and Linux artifacts are verified.

The 2026-12-17 local run using `--no-build` and the debug executable passed all of these checks. The current executable reports 41 imported PE DLLs, all system libraries plus `VCRUNTIME140.dll`; no local resource directory or sidecar is needed for this smoke. The report records the exact binary SHA-256 and the current (dirty) work-tree state for each run.

## Local tooling audit (2026-12-17)

| Tool | Observed |
| --- | --- |
| `cargo` / `rustc` | `1.100.1` |
| `objdump` | GNU objdump 2.47 (MinGW-W64) |
| `makensis`, `wix` / `candle` / `light` / `heat`, `iscc` | missing |
| `signtool` | missing |
| `dpkg-deb`, `appimagetool`, `linuxdeploy` | missing |

No installer was built or installed by this probe. The report records `installerArtifactProduced: false` and the missing-tool list; a passing smoke is portable-layout evidence only.

## Remaining packaging and cutover work

### Windows

- Produce and sign an actual installer (for example MSI/WiX or NSIS) for `heron-gpui.exe`; choose a per-user or machine-wide install layout and verify Start Menu shortcuts, uninstall, upgrade and repair.
- Decide whether to link the C runtime statically or ship/install the VC++ runtime for `VCRUNTIME140.dll`; confirm the minimum supported Windows version for the system ICU and DirectComposition/GPU APIs.
- Verify the default data directory (`%APPDATA%\dev.heron.desktop`, or the documented `HERON_DATA_DIR` override), first-run backup/migration from any legacy data, and that upgrades never delete project folders or `heron.db` backups.
- Verify launching from a clean installed path without the repository, `node_modules`, or a Rust toolchain, including files with spaces and Unicode paths.
- Keep the legacy `heron-desktop.exe` install available for rollback until cutover is explicitly approved.

### Linux

- Determine the GPUI/display runtime dependencies (window system, GPU drivers, fonts including CJK), then build and inspect `.deb` and/or AppImage artifacts.
- Install the package in a clean environment and verify desktop entry, icon, data directory, file opening, CJK rendering, uninstall and upgrade/rollback.
- Record CI validation separately from Windows; the current packaging smoke is Windows-only.

### Cutover gate

Installer production, code signing, upgrade/rollback, clean-machine launch and the corresponding legacy-versus-GPUI comparison are still required before removing Tauri/Vue or changing the default application. Those results must be bound to the parity case `packaging.cutover`; this portable executable smoke does not complete that case.

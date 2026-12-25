# Linux CI

> **Migration status:** the CI and package jobs below validate the legacy Tauri 2 + Vue 3 baseline. The Rust + GPUI + SQLite target has no Linux CI/package validation recorded yet; add it per [the migration acceptance gates](migration/rust-gpui-sqlite.md#acceptance-gates).

The [CI workflow](../.github/workflows/ci.yml) runs two Linux jobs on GitHub's Ubuntu 24.04 runner, in addition to the existing Windows `check` job. Node, Go, Rust and Python are pinned to the versions used for verification: Node `24.22.3`, Go `1.26.11`, Rust `1.100.1` and Python `3.13.18`. The Rust toolchain action is pinned to a full commit SHA and receives the Rust version explicitly. No job uses `continue-on-error`.

## Check job

The `linux` job runs on every push and pull request, independently of the Windows job. It installs the GTK 3 and WebKitGTK 4.1 development libraries, Ayatana AppIndicator, librsvg, patchelf, and Noto CJK fonts. Go is also required by the desktop build script to build the network sidecar.

The job runs Go formatting, vet and tests; Rust formatting, Clippy and workspace tests; frontend typecheck, build and tests; and the DDPM Python example tests. It starts a systemd user manager and checks that a user scope can be created before running the tests that exercise Linux process cleanup. A failed prerequisite or test fails the job.

## Package job

The `linux-packages` job is gated on `workflow_dispatch` or a pushed tag starting with `v`. It waits for both the Windows `check` job and the Linux check job to succeed, then installs the same Linux dependencies and pinned Rust, Node and Go versions. It runs:

```bash
npm run tauri build -- --bundles deb,appimage
```

`APPIMAGE_EXTRACT_AND_RUN=1` keeps the AppImage tooling from requiring FUSE on the runner. The version is read from `src-tauri/tauri.conf.json`; the two Actions artifacts use the same names as the README build output:

- `Heron_<version>_amd64.deb`
- `Heron_<version>_amd64.AppImage`

Download them from the **Artifacts** section of the workflow run. The workflow does not create tags or releases and does not publish installers outside Actions artifacts. There is no package signing step, and the `.deb` and AppImage are not installed or launched by this job.

## CI-only checks

Some checks run only in this workflow and are not covered by local verification:

- The production dependency audit (`npm audit --omit=dev --audit-level=high`) runs only in the Windows `check` job. Because it passes `--omit=dev`, advisories in dev dependencies (Vite, Vitest, Playwright, and similar) are not audited and do not fail CI.
- The Rust advisory audit (`cargo audit --file Cargo.lock`, with `cargo-audit` 0.23.0 installed by the same job) runs only in the Windows `check` job.
- The systemd user manager prerequisite (`Start systemd user manager` and `Check systemd user scope`) exists only in the `linux` job.

The real-window Playwright E2E is a manual check against an already-running desktop app, not a CI job; see [tests/e2e/README.md](../tests/e2e/README.md).

## Coverage boundaries

This workflow verifies Linux compilation, tests and package creation. It does not exercise a desktop window, install the generated packages, or replace the real-window acceptance described in the [README](../README.md). Branch pushes and pull requests run the check jobs but do not build packages. Linux packaging and real-window acceptance still require separate verification.

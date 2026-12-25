# Linux CI

> **Status:** the Linux CI jobs validate the Rust + GPUI workspace. The Tauri 2 + Vue 3 packaging jobs were removed with that baseline on 2026-12-25, so there is no Linux package artifact any more; add one when a GPUI packaging path exists (see [the migration acceptance gates](migration/rust-gpui-sqlite.md#acceptance-gates)).

The [CI workflow](../.github/workflows/ci.yml) runs two jobs on GitHub's Ubuntu 24.04 runner, plus the Windows `check` job. Go, Rust and Python are pinned to the versions used for verification: Go `1.26.11`, Rust `1.100.1` and Python `3.13.18`. The Rust toolchain action is pinned to a full commit SHA and receives the Rust version explicitly. No job uses `continue-on-error`, and no job runs a Node or frontend step.

## Check job

The `linux` job runs on every push and pull request, independently of the Windows job. It installs the GTK 3 development libraries plus Noto CJK fonts. The package list is currently the pre-migration superset (WebKitGTK, AppIndicator, librsvg and patchelf are leftovers from the Tauri build and are not required by GPUI); it has not been trimmed because the exact GPUI Linux dependency set is unverified.

The job runs Go formatting, vet and tests; Rust formatting, Clippy and workspace tests; and the DDPM Python example tests. It starts a systemd user manager and checks that a user scope can be created before running the tests that exercise Linux process cleanup. A failed prerequisite or test fails the job.

## Package job

There is none. The `linux-packages` job built deb and AppImage with `npm run tauri build` and named the artifacts from the Tauri manifest; with the Tauri shell removed there is nothing left to bundle, so the job was deleted instead of being rewritten against a bundler that does not exist yet. `cargo build --release -p heron-gpui` produces a plain binary and is not wired into CI.

The single version source is `Cargo.toml` (`[workspace.package] version`); `node maintainer/scripts/release.mjs status` reads it.

## CI-only checks

Some checks run only in this workflow and are not covered by local verification:

- The Rust advisory audit (`cargo audit --file Cargo.lock`, with `cargo-audit` 0.23.0 installed by the same job) runs only in the Windows `check` job.
- The systemd user manager prerequisite (`Start systemd user manager` and `Check systemd user scope`) exists only in the `linux` job.

## Coverage boundaries

This workflow verifies Windows and Linux compilation and tests. It does not exercise a desktop window and does not create any installer. Real-window acceptance is manual: run the GPUI binary against an isolated `HERON_DATA_DIR` and keep the screenshots and logs (see the [README](../README.md)). Linux packaging still requires separate verification.

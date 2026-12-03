# Linux CI

The `linux` job in [CI](../.github/workflows/ci.yml) runs on GitHub's Ubuntu 24.04 runner independently of the existing Windows job. It installs the GTK 3 and WebKitGTK 4.1 development libraries, Ayatana AppIndicator, librsvg, patchelf, and Noto CJK fonts. Go is also required by the desktop build script to build the network sidecar.

The job runs Go formatting, vet and tests; Rust formatting, Clippy and workspace tests; frontend typecheck, build and tests; and the DDPM Python example tests. It starts a systemd user manager and checks that a user scope can be created before running the tests that exercise Linux process cleanup. A failed prerequisite or test fails the job.

These checks do not exercise a desktop window or build deb or AppImage packages. No installer artifacts are uploaded and the workflow does not create tags or releases. Linux packaging and real-window acceptance still require separate verification; see the build and testing sections of the [README](../README.md).

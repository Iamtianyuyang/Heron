# Third-party licenses

Heron declares no license of its own today. This file records the license of a
third-party dependency when a change adds a direct dependency whose terms
matter for distribution review. It is not a full software bill of materials;
`Cargo.lock` and the registry packages carry the authoritative metadata for the
complete dependency graph.

## Historical runner dependencies

The following versions and usage notes refer to the retired runner.

| Crate | Version | License | Source |
| --- | --- | --- | --- |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 | <https://crates.io/crates/windows-sys> |

| `libc` | 0.2.191 | MIT OR Apache-2.0 | <https://crates.io/crates/libc> |

`heron-exec` uses `libc` on Linux to kill the scope launcher's process group
before the scope is stopped, closing the pre-registration cancellation window.

`heron-exec` uses `windows-sys` directly on Windows to create a Job Object,
start the Runner inside it with `PROC_THREAD_ATTRIBUTE_JOB_LIST`, and confirm
that no active process remains. The package ships `license-mit` and
`license-apache-2.0`; both were read in the registry source for `0.61.2`.

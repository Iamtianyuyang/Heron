# Code standards

This document is the source of project-wide code standards. Add future standards here, with their scope and any references. Write project documentation in English.

## Scope and principles

These rules apply to project-owned code in every language. Third-party code and research materials retain their original structure and license; do not rewrite them solely to match these standards. A research example is not a Heron plugin. Plugins add external technologies and live under `plugins/`; examples live under `examples/`.

- Organize code around a clear responsibility. Keep related implementation and its tests close enough to find; separate source, configuration, tests, and generated artifacts by purpose.
- Define explicit interfaces between components. Keep implementation details private and dependencies directed toward the code they use; avoid cycles and unrelated cross-component imports.
- Put domain logic in its owning component. Keep entry points and transport adapters thin; avoid moving one-off logic into shared utilities.
- Add shared code only when it is genuinely shared. Make side effects, external dependencies, and ownership clear at component boundaries.
- Add a language-specific section here when the project adopts another language. Until then, apply these cross-language rules without imposing a framework or directory template.
- Check the relevant architecture, subsystem reference, and protocol documentation before changing a subsystem. Update the documentation when the change makes it inaccurate.

## Distribution and portability

Heron is distributed software. Code must work on another machine, from another install directory, and with a clean user profile; the development checkout is not a deployment layout.

- Do not hardcode developer-specific absolute paths, usernames, drive letters, repository locations, `.tools` binaries, or local tool installations in release or runtime paths. Development defaults may exist only behind explicit development or test configuration; release behavior must resolve installed resources and writable data from the application's runtime locations.
- Resolve bundled resources relative to the installed application or resource directory, and user data from the platform application-data directory or an explicit `HERON_*` override. Never assume the process working directory or that a source tree is present.
- Ask the operator for machine-specific executables such as Python or a coding agent through settings or environment variables, and validate them when used. Do not search for or assume a developer's installed locations.
- Build-time tools may be required to produce an artifact, such as Go for the network sidecar, but the artifact must bundle its runtime resources. The installed application must not need the source checkout or the build toolchain.
- Use `PathBuf` and platform path APIs rather than raw string concatenation. Handle spaces, non-ASCII characters, and Windows separators. Platform assumptions such as executable suffixes, path separators, and shell behavior must be explicit, centralized, and documented; do not leak one platform's assumptions into shared code.
- Tests must use temporary directories and injected tool paths. They must not depend on the developer's home directory, a checked-in data directory, or a developer-installed interpreter unless that dependency is documented and CI installs it. A missing required tool should fail with a clear message or a documented skip.
- Development-only shortcuts must be clearly gated by debug/test configuration, and the release path must never fall back to them.
- A change that claims distribution readiness must be checked from the packaged layout, not only with `cargo test` in the checkout. If the packaged check cannot run, report it as not run and do not claim distribution-ready.

## Rust

References: [Cargo](https://github.com/rust-lang/cargo) and [Rust API Guidelines](https://github.com/rust-lang/api-guidelines).

- Use the Cargo workspace for related crates. Keep each crate focused and declare its dependencies in Cargo; do not introduce circular dependencies.
- `heron-domain` is the shared core and must not depend on internal crates. `heron-index`, `heron-exec`, and `heron-store` may depend on `heron-domain`; `src-tauri` assembles and adapts them. Maintain dependency direction, not reverse dependencies.
- Keep Tauri commands thin: deserialize input, call the appropriate crate, and map errors. Keep business logic out of the command layer.
- Define shared DTOs and protocol types in `heron-domain` using serde and specta. Do not duplicate them for IPC.
- Default crate-internal modules and items to the narrowest appropriate visibility, typically `pub(crate)`. Expose the public API explicitly from `lib.rs`; do not use glob re-exports.
- Treat public APIs as commitments. Hide implementation details unless consumers need them, and expose fields when a type is intentionally a passive data structure.
- Each crate defines its own error enum using thiserror. Reserve `anyhow` for binary entry points.
- Do not block the UI thread with file I/O, SQLite, or subprocess waits; use async commands and `spawn_blocking` where applicable. A synchronous Tauri command performs its work on the desktop main thread, so subprocess or network waits belong in an async command.
- Capture a child process's redirected stdout and stderr through an independently opened handle (`tempfile::NamedTempFile::reopen()`), never a `File::try_clone()` of the child's handle. `try_clone` shares one file cursor, and Windows `FileExt::seek_read` moves that shared cursor to the end of the read even though the read begins at the explicit offset, so a descendant that keeps writing corrupts the parent's capture. Bound every wait and snapshot the length before reading.
- Read a project's Git metadata through libgit2 (`heron_store::project_git_state`) rather than spawning `git` in the project directory. Repository configuration such as `core.fsmonitor` can execute a program when `git status` runs.
- Never slice a `String` at an arbitrary byte count. When keeping a byte-bounded tail, move the start to `is_char_boundary`; when reading only a file tail, seek and read a bounded window instead of loading the whole file. Lossy UTF-8 decoding expands each invalid byte to a 3-byte replacement character, so re-check the decoded length and trim again before returning a byte-bounded payload.
- Never interpolate an external name (dependency, plugin field, or command argument) into interpreter or shell source. Pass it as a separate argument and validate it at the manifest boundary.
- Parse untrusted YAML (`plugin.yaml`, `theory/links.yaml`, `project.yaml`, `experiments/experiment.yaml`) only after `heron_domain::yaml_guard` has rejected anchors and aliases. The guard walks the parser event stream of the same parser over the same bytes, so the check cannot disagree with the parse about line breaks, a byte-order mark, or a flow-context `:` the way a hand-written lexical scan can. Alias expansion multiplies work by more than the file size, so the byte cap alone does not bound parsing.
- `is_safe_relative` rejects absolute and escaping paths. Windows-ambiguous names (`CON`, `...`, a `:` stream, trailing dots or spaces) are contained by canonicalize plus `starts_with` at every current consumer; rejecting them inside the helper is deferred hardening, so a new consumer must keep the containment check.
- Bound a file read by the read itself (`take(cap + 1)` through one open handle), not by a preceding metadata check; a file can grow or be a symlink to an endless source between the two opens.

## Go

References: [Magpie code standards](https://github.com/yetone/magpie/blob/main/docs/code-standards.md) and [Magpie Go packages](https://github.com/yetone/magpie/tree/main/internal). Apply Magpie's general Go practices to Heron; its application-specific helpers and release procedures do not automatically apply here.

- Organize related behavior into focused packages when boundaries are needed. Keep the sidecar entry point and JSON-lines transport separate from domain operations; avoid package cycles and export only the API other packages need. Do not split a small package solely to create directories.
- Preserve the source attribution and license for code adapted from Magpie. Check upstream behavior and relevant source before changing a port; record the source revision when adapting additional code.
- Use `any` rather than `interface{}`. Keep comments concise and explain purpose or non-obvious constraints; refer to functions rather than unstable line numbers.
- Validate externally supplied paths and path-valued environment variables at the boundary. Do not assume Magpie-specific helpers such as `appdir.Getenv` exist in Heron.
- Keep sidecar stdout reserved for JSON-lines protocol responses; send diagnostics to stderr. Treat malformed or unreadable inputs as errors rather than silently treating them as empty state.

## Python

References: [Python Packaging User Guide](https://github.com/pypa/packaging.python.org) and [PyPA sample project](https://github.com/pypa/sampleproject).

- Group related functions and types into focused modules. Keep imports explicit, avoid circular imports, and separate reusable computation from CLI, I/O, and plotting entry points.
- For a distributable Python package, place importable code under `src/<package>/`, declare package metadata and dependencies in `pyproject.toml`, and keep tests separate. Test the installed package so local imports do not conceal packaging errors.
- Small research examples and standalone scripts do not need packaging or a forced `src/` layout. Keep code, experiments, and tests identifiable within their own project; do not couple examples to Heron's plugin protocol unless explicitly requested.
- Declare dependencies and provide a repeatable way to run tests or experiments. Do not make network downloads or accelerator hardware implicit requirements.

## Frontend (TypeScript and Vue)

References: [Vue 3](https://vuejs.org/), [Dockview](https://dockview.dev/), [Monaco Editor](https://microsoft.github.io/monaco-editor/), and the [TypeScript handbook](https://www.typescriptlang.org/docs/).

- Use Vue 3 `<script setup lang="ts">` single-file components and the Composition API. Keep shared workspace state in `useWorkspace` and Agent state in `useAgentSession`, provided through their injection keys; do not add a global store until more than one feature demonstrably needs it.
- Project-scoped persisted state captures its project key when the owning view or session is created. Do not recompute that key from shared workspace state inside save or dispose: a project switch updates the shared state before the old view unmounts, which would copy one project's data into another.
- Use Dockview for the workbench layout. Only the left and right regions are Dockview groups; the center is one panel whose header is hidden, and primary surfaces switch inside it through `useNavigation`. Persist the layout per project, normalize side widths, and keep reset, left-toggle, and Agent-toggle working. Do not introduce a second layout system or move file/function/output chrome into the global bar.
- Keep the IPC boundary explicit. `frontend/src/lib/bindings.ts` is generated by tauri-specta and is never edited by hand. `frontend/src/lib/tauriBridge.ts` maps generated DTOs to the UI types in `frontend/src/lib/types.ts`; UI components do not call `invoke` directly.
- There is no browser preview fixture in this frontend. A browser without Tauri shows an unavailable state; do not present fixture data as real project, run, or Agent evidence.
- Use the design tokens in `frontend/src/styles/app.css`. Warm-white app ground (`#f7f7f4`), white panels, hairlines, and one deep-blue accent; no separate teal identity, no decorative shadows, warm cream cards, orange, or pastel timelines. Lazy-load the workbench, Monaco, and the math renderer so the start screen stays small.
- Use Monaco for source and diff reading. Keep the editor read-only with `readOnly`/`domReadOnly`, let its cursor selection drive the Agent context and status line, and do not reintroduce a parallel per-line tokenizer.
- The Coding Agent prompt and UI must separate behavior directly provable from source from unverified theoretical inference. Show reported changes in a read-only diff; never apply, commit, or claim verification on the user's behalf.
- Label unavailable product capabilities in the interface instead of simulating them. A disabled or empty state must name the gap and the recovery.
- Give every control an accessible name, preserve keyboard focus visibility, and honor `prefers-reduced-motion`.
- TypeScript runs in strict mode. Run `npm run typecheck`, `npm run build`, and `npm run test`; component and SSR tests use Vitest, Vue Test Utils, and Node's test runner.
- Frontend evidence must come from Playwright driving the real Tauri window. Playwright attaches to the running WebView2 over CDP (`chromium.connectOverCDP`); it does not launch Heron, and a plain browser page without Tauri IPC is not valid evidence. Start the app with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>`, an isolated `HERON_DATA_DIR`, a separate identifier, and a non-default Vite port, then run `CDP_URL=http://127.0.0.1:<port> npm run test:e2e`. Extend `tests/e2e/` for each changed frontend flow and drive real project state and real Agent replies, not fixtures. When no local coding agent is available, report the Agent check as not run instead of substituting a web-only page.
- Inspect the real window at 1440 and 960 CSS pixels, and keep the Playwright run's screenshots or logs as evidence. Unit, SSR, and jsdom tests supplement the real-window check; they do not replace it.

## Testing

References: Magpie's [Tests](https://github.com/yetone/magpie/blob/main/docs/code-standards.md#tests) and [Acceptance criteria](https://github.com/yetone/magpie/blob/main/docs/code-standards.md#acceptance-criteria). Apply the principles below to Heron; Magpie's release and PR automation does not apply here. The end-to-end repair sequence is in [bug-fix.md](bug-fix.md).

- Test behavior that callers or users depend on. Tests should survive internal refactoring unless exact bytes, formats, or protocol output are the contract.
- A bug fix includes a test that fails without the fix. Verify the failure names the broken behavior, then restore the fix and verify the test passes.
- Build fixtures from representative real inputs. Include missing fields, empty values, defaults, invalid input, and the boundaries the change touches. Do not substitute a similar invented sample when the real case is available.
- Tests must not contact live services or modify a user's real configuration. Use local test servers, temporary directories, and isolated `HERON_DATA_DIR` and `HERON_PLUGINS_DIR` roots. Keep credentials and live state out of tests.
- Whatever a test starts ends with it: goroutines, subprocesses, servers, timers, watchers, and temporary files are stopped, awaited, or removed. Do not leave state that can affect the next test.
- Do not block while holding a lock another goroutine needs. Run the race detector for concurrent code where available.
- Test the edges the change touches: numeric limits, platform-specific paths, invalid or unreadable input, concurrency, and stale state. A passing happy path is not coverage.
- Do not rely on wall-clock sleeps or narrow timing bounds. Wait for observable state or inject the delay that exposes the bug.
- A failing test on the main branch is a bug now. Fix the cause, or file it with the cause before building on it; "fails the same on main" is not a baseline.
- When a shared interface, schema, protocol, or contract changes, run the full relevant suite, not only the package or file you edited.
- For examples, experiments, and interfaces, run the real entry point and inspect the produced artifact. Unit tests alone do not establish the visible result.
- Frontend UI changes include a Playwright check against the real Tauri window. Shell tests and SSR component tests do not substitute for it; see [tests/e2e](../tests/e2e/README.md).
- An interaction test triggers the event through the control and asserts the emitted action, state change, or call. Asserting only rendered markup is not an interaction test.
- A fake child process that emits non-ASCII output must write explicit UTF-8 bytes (for example through `sys.stdout.buffer`); do not rely on the host locale or Python's pipe encoding. Run the test with a non-UTF-8 `PYTHONIOENCODING` when the fixture is portable enough to do so.

A change is ready to report complete when:

1. A test fails without the change and passes with it, or the report explains why that check is impossible.
2. Tests run against isolated temporary state.
3. Relevant format, build, vet, and test checks pass.
4. Real behavior is checked where feasible.
5. The report names what ran, against which revision or working tree, and what was skipped.

## Boundaries and execution

- APIs that accept file paths must take a restricted root and a relative path, canonicalize the result, and verify it stays inside the root.
- Do not execute commands through a shell or provide a general-purpose command execution interface. Spawn processes directly; Runner arguments must come from registered plugin protocols.
- When an unconfirmed process-tree cleanup keeps a session, run, or catalog probe registered, retain the containment boundary when the owner can hand it over without breaking its own worker's cleanup (the ACP adapter can once it is attached; a blocking backend whose reader threads join when the containment drops cannot), and re-check it on later close attempts. Do not keep only a flag whose owner has returned; such an entry can never clear. If no re-checkable handle exists, name the affected work and the recovery (end the Heron process and reopen) in the error. Treat an empty containment as confirmed even when the terminate call itself failed. Signal a Unix process group at most once after a delivered signal; a failed signal may be retried, but after a delivered signal later checks must only observe the group, because an empty group id can be reused by an unrelated process.
- Walk an untrusted directory tree with an explicit worklist and explicit depth, file-count, directory-count, and byte budgets; do not use recursion whose limit is only checked after descent. A junction or symlink tree can exhaust the thread stack before any configured depth limit fires. Bound a per-file read with the read itself (`take(cap + 1)`), never with a preceding metadata check alone. When the walk also has an aggregate byte budget, charge every source and reference byte inspected, including a partial read and bytes read from a file that is then skipped for the per-file cap; otherwise over-cap files or reference fan-out bypass the aggregate. Open the candidate once, inspect the opened handle, and use nonblocking open on Unix so a special file swapped in after path validation cannot stall the read.
- When several bounded calls make up one user-visible operation (for example cancel-and-confirm cleanup), derive one deadline for the operation and pass the remaining budget into each call. Individually bounded steps can still exceed the caller's wait by their sum; report the outcome as unconfirmed rather than confirmed when the budget runs out.

## Validation

Run the checks for the changed code, together with the testing rules above:

- Rust: `cargo fmt --all -- --check`, `cargo test --workspace`, and `cargo clippy --workspace --all-targets -- -D warnings` when the environment supports them.
- Go: from `services/heron-network`, run `gofmt -l .` (it must print nothing), `go vet ./...`, and `go test ./...`; add `go test -race ./...` for concurrency changes.
- Python: run the tests for the affected package or example. For `examples/ddpm-2d`, use `python -m unittest discover -s code/tests`.
- Frontend: run `npm run typecheck` and `npm run build`; start an isolated desktop instance and run `CDP_URL=<endpoint> npm run test:e2e` with Playwright; inspect the real rendered workspace at 1440 and 960 CSS pixels.
- Before merging, prove the merged delta from the true merge base and diagnose a gate failure that looks environmental before treating it as a code regression; see the LESSONS rules [Prove a merge delta against the true merge-base, not the nominal review base](../LESSONS.md#prove-a-merge-delta-against-the-true-merge-base-not-the-nominal-review-base) and [A failed gate can be the environment, not the change](../LESSONS.md#a-failed-gate-can-be-the-environment-not-the-change).
- A test fixture that reproduces a real failure keeps its scenario when the fix lands; see the LESSONS rule [A fix must not narrow the failing fixture](../LESSONS.md#a-fix-must-not-narrow-the-failing-fixture).

Report exactly what ran, at which revision, and which checks could not run. Do not present a skipped or unrun check as passed.

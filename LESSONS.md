<!-- reviewed-through: 2026-12-16 -->
# Lessons from project work

> **Migration note (2026-12-25):** new lessons are written in the outer workspace
> under `../lessons/`, using `../templates/lesson.md`. This file is kept as the
> historical record of corrections made before the framework migration and is
> still worth reading before changing code here; it is no longer the place to add
> new lessons.

This file records corrections that changed how work is done here. Read it before changing code. Each lesson states the rule, why it exists, and the evidence. When a lesson repeats across three separate tasks, move it into [docs/code-standards.md](docs/code-standards.md). Periodic audits supplement the merge gate; they do not replace pre-merge review.

## A research example is not a plugin

**Rule:** Research examples live in `examples/<name>/` with a project structure (`project.yaml`, `code/`, `papers/`, `theory/`, `experiments/`, `research/`). Plugins add external technologies and live in `plugins/`. Do not register an example as a plugin.

**Why:** The two have different jobs. An example demonstrates a research workflow; a plugin integrates someone else's technology into Heron. Confusing them produces the wrong manifest, the wrong directory, and the wrong discovery and seeding behavior.

**Evidence:** On 2026-11-16 the DDPM 2D example was first created under `modules/` with a plugin manifest. The user corrected the model: it is a research example, not a module or plugin. It was moved to `examples/ddpm-2d`.

## A clean dependency audit does not prove the shipped code is clean

**Rule:** When a dependency can vendor or re-export its own copy of a security-sensitive library, verify the installed source and the emitted production chunk, not only `npm audit` or the declared package version. Add a fail-closed build check for the actual module path.

**Why:** Audit tools compare declared package versions. A package can import a private copy from its own source tree, so an override can make the registry tree look fixed while the vulnerable copy still ships in the application bundle.

**Evidence:** On 2026-12-09 the root `overrides` installed `dompurify@3.5.1`, and `npm audit --omit=dev` reported zero vulnerabilities. `monaco-editor@0.56.0` still imported its bundled `dompurify.js` 3.4.8 from `esm/vs/base/browser/domSanitize.js`, and that copy was present in `dist/assets/editor.api-*.js`. `frontend/vite.monacoSanitizer.ts` now redirects that internal import and fails the build if the vendored or duplicate copy returns.

## Rename a concept at every layer or not at all

**Rule:** When renaming a domain concept, update the type names, command names, field names, database schema (with a migration), environment variables, directory names, manifest filenames, documentation, and tests in the same change. Do not leave a compatibility layer that quietly mixes both names.

**Why:** A partial rename leaves commands pointing at old paths, code reading old columns, and documentation describing a concept that no longer exists. The build may pass while the product is inconsistent.

**Evidence:** The `module` to `plugin` rename on 2026-11-16 changed `ModuleManifest`, discovery, indexing, store records, Tauri commands, `plugin.yaml`, `HERON_PLUGINS_DIR`, the `plugins/` directory, and docs. A database migration was added and tested because existing run rows stored `module_id`.

## Remove assets and their consumers together

**Rule:** When deleting reference material or a demo, also remove the backend commands, registration, tests, and configuration that depend on it. Replace example-dependent tests with temporary fixtures instead of leaving tests pointed at deleted content.

**Why:** Deleting only the assets leaves callable commands that fail at runtime, and tests that pass only because they never reach the missing files. Temporary fixtures keep the capability tested without restoring the deleted case.

**Evidence:** Removing ConvStencil on 2026-11-16 deleted the paper commands and tests, but the C/C++/CUDA index test still read `references/convstencil`; it was rewritten to build a temporary CUDA fixture. The DDPM move removed module resources, seeding, and bundle entries, and replaced workspace-example tests with temporary plugin fixtures.

## Clear stale runtime records when replacing a demo

**Rule:** After replacing the bundled demo or plugin, remove its run directories, database rows, and build-time seed copies. Keep unrelated runtime configuration unless the user asks otherwise.

**Why:** Old runs reference IDs that no longer resolve. They make a clean demo look broken and mislead later verification.

**Evidence:** After the acoustic example was removed, `data/runs` still held three acoustic runs and `data/heron.db` still listed them. Both were cleared and the database was vacuumed.

## Verify the rendered result, not only the tests

**Rule:** For examples, experiments, and interfaces, run the real entry point and inspect the produced artifact at the size or state it ships in. Do not claim quality from unit tests alone.

**Why:** Tests can prove shapes and finiteness while the visible result is wrong or unconvincing. A demo's value depends on what the user sees.

**Evidence:** The DDPM example trained successfully at 2000 steps, but the generated samples were visibly spread out. At 5000 steps the eight clusters were clear, so the default was raised. The example was run end to end and the sample image was inspected before reporting completion.

## Confirm destructive scope and recoverability first

**Rule:** Before deleting files, branches, data, or whole subsystems, confirm the exact scope and whether the content is tracked or ignored. Prefer a reversible move when the user has not chosen permanent deletion.

**Why:** Ignored design artifacts and runtime records cannot be recovered from Git. A broad `rm` can remove a user's in-progress work. Confirming scope is cheaper than reconstructing deleted work.

**Evidence:** The frontend reset on 2026-11-16 involved tracked source plus ignored design artifacts. Scope was confirmed first; the user chose permanent deletion. Later, the old Vite dev server held two `node_modules` files open, so the leftovers were moved to a temporary directory instead of being forced out.

## Keep project documentation in English

**Rule:** Write project documentation in English, including README, specifications, lessons, and comments in these documents. Keep Chinese for interface copy or user-facing strings where the product requires it.

**Why:** The user set English as the project documentation standard. Mixed-language documents make review and agent work inconsistent.

**Evidence:** On 2026-11-16 all project Markdown documents were translated to English at the user's request, and `AGENTS.md` now states the rule.

## Keep agent instructions short and canonical

**Rule:** Keep `AGENTS.md` short. Put code rules in [docs/code-standards.md](docs/code-standards.md), architecture in [docs/architecture.md](docs/architecture.md), backend behavior in [docs/subsystems](docs/subsystems/README.md), protocol details in [docs/plugin-spec.md](docs/plugin-spec.md), and recurring mistakes here. Link to those files instead of copying them.

**Why:** Long agent instructions drift out of date and are read less reliably. A small entry point with canonical references is easier to keep correct.

**Evidence:** On 2026-11-16 `AGENTS.md` was rewritten to follow the short-entry style used by [Magpie](https://github.com/yetone/magpie/blob/main/AGENTS.md), with its Rust rules moved into `docs/code-standards.md`.

## Pin Go sources to LF in `.gitattributes`

**Rule:** Keep `*.go text eol=lf` in `.gitattributes`. A fresh Windows checkout must leave Go files with LF, so `gofmt -l .` prints nothing.

**Why:** Git for Windows with `core.autocrlf=true` writes CRLF on checkout. The files compile and tests pass, but the required `gofmt -l` check reports every Go file as unformatted. Fixing line endings only in one working tree does not survive a new checkout or worktree.

**Evidence:** On 2026-11-16 a fresh worktree at `07cdbc0` reported all four `services/heron-network` Go files. `main` had no `.gitattributes`; adding the rule and `repository_test.go` fixed it. The test fails before the attribute exists and passes after.

## Test environment-dependent features on this machine

**Rule:** When a feature depends on the machine's installed tools, PATH, user directories, or configuration, run its real entry point on this machine and inspect the output. Fixture-based unit tests are still required, but they do not prove the feature works here.

**Why:** Temporary fixtures verify the logic in isolation; they cannot show that the real search order, environment variables, and installed programs are handled. A feature can pass every test and still find nothing on the actual machine.

**Evidence:** On 2026-11-16 local coding-agent detection passed its fixture tests before the real run. Running it here found Codex, Kimi Code, OpenCode, and Antigravity CLI; isolated runs with a temporary `PATH`, user profile, and npm-style launchers also verified `.cmd` detection, `.exe` preference, and off-PATH user directories.

## Do not platform-gate imports or tests used by both branches

**Rule:** When a signature exists on every platform, import its types unconditionally and gate only the platform-specific code. Gate a `#[cfg(test)]` module per platform when none of its tests compile elsewhere.

**Why:** `cfg(windows)` on a shared type or test module compiles on Windows and fails with `E0425`/unused imports elsewhere, so a non-Windows build silently rots.

**Evidence:** On 2026-11-27 the Linux debug build failed in `crates/heron-agent/src/launch.rs`: `PathBuf` was imported under `cfg(windows)` while `resolve_acp_program` and `resolve_node_shim` use it on every platform, and the test module was Windows-only but compiled everywhere. The import is now unconditional, the tests are `cfg(all(test, windows))`, and `cargo clippy` on Linux is clean.

## Integrate the tool, not only its side effect

**Rule:** When Heron depends on an external agent extension or background service, Heron must detect it, configure it, start and stop it, and show its state before the feature is called integrated.

**Why:** An installed Pi package can make a feature work while the application has no code for it. Users then cannot tell whether it is on, why it failed, how to repair it, or how to turn it off.

**Evidence:** On 2026-11-28 Engram memory worked through `~/.pi/agent/settings.json` and a manually exported `PATH`, while `crates/`, `src-tauri/`, and `frontend/` contained zero Engram references. `docs/subsystems/memory.md` described an adopted design, not an implementation.

## Test agent extensions on the installed host version

**Rule:** Before adopting an agent-side extension, run it on the exact host version installed here. A vendor's documented version matrix or mock tests do not establish compatibility with ours.

**Why:** Agent extension APIs move quickly. A memory path can pass its own contract tests for older hosts and still be unverified or broken on the version the user runs.

**Evidence:** On 2026-11-28 claude-mem's Pi automatic capture was source-verified only for Pi 1.0.2 and 1.0.4, while this machine runs Pi 1.6.1; Hindsight and Engram were exercised against 1.6.1 before adoption.

## Prefer one native binary for desktop background services

**Rule:** For a service the desktop app manages, prefer a single portable binary with Windows builds over a Python, Node, or Bun runtime stack, and check the license before adoption.

**Why:** Runtime stacks add installer size, startup failures, and platform-specific packaging; AGPL or GPL dependencies constrain a desktop distribution that declares no license.

**Evidence:** On 2026-11-28 Hindsight required uv, embedded PostgreSQL, and an LLM for extraction; claude-mem required Node, Bun, and uv; Engram is one MIT-licensed Go binary with SQLite + FTS5 and Windows builds.

## Paint Monaco line ranges with inline and gutter decorations

**Rule:** To color a line range in the embedded Monaco editor, set `inlineClassName` and `linesDecorationsClassName`; do not rely on whole-line `className`.

**Why:** Under WebKitGTK the whole-line class was applied to the decoration model but produced no visible line background. The inline class paints the text span and the gutter class paints a stable bar, so both modes remain visible.

**Evidence:** On 2026-11-30 linked code ranges showed no color in the Heron desktop window despite two decorations; switching to inline plus gutter classes made the ranges visible in the same window.

## Verify the actual merge gate and desktop coverage

**Rule:** Before accepting automated or community changes, check the default branch's effective protection and required checks. For desktop behavior changes, require results for the affected real-window scenario at the candidate revision; `npm run test:e2e` runs only the Agent smoke. A green CI badge, a skipped check, or a result from another revision is not acceptance evidence. Review direct pushes and local merges as well as GitHub PRs.

**Why:** A workflow can exist without being required on the default branch, and unit tests cannot establish what the desktop application renders or how its real IPC behaves.

**Evidence:** On 2026-11-30 and 2026-12-03 GitHub reported `main` as unprotected and returned no applicable branch rules. The successful push check for `614400d` ran backend, frontend, and example checks but no real Tauri-window Playwright scenario. GitHub returned no merged pull requests, while the branch history included the local merge `06bbb1e`; this does not establish that any particular change bypassed review.

## Trace new project layouts through every consumer

**Rule:** Before merging a new project layout or configurable source root, exercise indexing, link save and reload, and both single and batch AI alignment with a non-default root.

**Why:** Discovering files in a new root does not guarantee that storage validators and agent prompts accept or search those same paths.

**Evidence:** On 2026-11-30 the in-place import indexed `src/`, while link validation still required `code/` and both AI alignment requests instructed the agent to read `code/`.

## Create imported manifests without following existing paths

**Rule:** When importing an existing folder, create missing project metadata with an exclusive create operation; test dangling symlinks as well as ordinary existing files.

**Why:** A path existence check follows a dangling symlink and a subsequent write can create its target outside the selected project, including when the filesystem changes between the check and write.

**Evidence:** On 2026-11-30 `import_at` used `exists()` followed by `fs::write` for `project.yaml`, allowing a dangling manifest symlink to redirect creation to a writable path outside the imported folder.

## Compare project paths in their IPC representation

**Rule:** When a command checks a project path sent back by the frontend, compare it with the same representation returned to the frontend, and exercise the guard in a real Windows desktop window.

**Why:** Windows canonical paths can carry a `\\?\` prefix that display paths omit. Comparing the raw internal path to the displayed path rejects valid writes even though both name the same project.

**Evidence:** On 2026-11-30 a Windows desktop IPC test imported a `src/` project successfully but `save_links` returned `项目已切换，关联未保存` for the root returned by the import command.

## Name platform artifacts from the target OS in one place

**Rule:** When a build produces a platform-specific file name (sidecar, helper binary), derive it from the compiled target's OS in one small module that is unit-tested for every supported platform, and keep each platform's bundle resource mapping in its own `tauri.<platform>.conf.json`.

**Why:** A hardcoded `.exe` builds fine on Windows and silently produces a wrong resource name and a missing runtime path on Linux, so the app starts but its sidecar never does. One tested module keeps the debug path, the release resource path, and the bundle mapping in agreement.

**Evidence:** On 2026-11-30 `src-tauri/src/commands/mod.rs` joined `heron-network.exe` for both the debug and resource paths while `build.rs` wrote `.tools/heron-network.exe` unconditionally; a Linux bundle shipped no matching sidecar. `src-tauri/src/sidecar.rs` now derives the name from `CARGO_CFG_TARGET_OS` (`heron-network.exe` on Windows, `heron-network` elsewhere), `tauri.windows.conf.json` and `tauri.linux.conf.json` map the matching file, and unit tests cover Windows, Linux, and macOS naming plus both layouts.

## Install CJK fonts before judging Linux UI text

**Rule:** On a fresh Linux image, install `fonts-noto-cjk` (plus `fonts-noto-color-emoji` where emoji appear) before checking Chinese text in a window. A screenshot full of box glyphs is a missing-font environment gap, not a rendering bug in the app.

**Why:** WSL and minimal server images ship no CJK fonts. The window layout and WebKit rendering can be perfectly correct while every Chinese character shows as a box, which invites a false bug report and wasted debugging.

**Evidence:** On 2026-11-30 the AppImage startup page under WSL Xvfb showed only boxes (screenshot `tmp/dev/appimage-window.png`). After `apt-get install -y fonts-noto-cjk fonts-noto-color-emoji`, the same AppImage rendered the same page with correct Chinese text and layout (`tmp/dev/appimage-window-cjk.png`); no application change was involved.

## Recover stale project locks on every platform

**Rule:** A project lock whose recorded process is gone must be taken over automatically on Linux as well as Windows; never ship a platform branch that reports every pid as alive.

**Why:** The lock only exists to protect concurrent writers. A hardcoded `true` turns a crash or a killed window into a project that can never be opened again without manually deleting `.heron.lock`, and the error text asks the user to do exactly that.

**Evidence:** On 2026-11-30 the Linux desktop instance was killed during a PDF check and the restarted app refused to reopen the project (`项目已被锁定：机器 unknown，进程 68268`). `process_is_running` was `#[cfg(not(windows))] { true }`. It now reads `/proc/<pid>/comm` on Linux and compares it with `/proc/self/comm`, with a regression test that takes over a dead process's lock.

## Drive the desktop UI through its own controls

**Rule:** To verify a window flow, click what the user clicks (a recent-project row, 打开, a menu item) instead of invoking the command behind it. When a script clicks by coordinate, recompute the rect after every layout change that click causes, such as a selection bar or a menu.

**Why:** A command can return success while the window never updates, because the frontend applies the result only inside its own handler. A raw invoke then reports "ok" on an unchanged screen, and a stale coordinate lands outside the target after the layout shifts, so both look like broken features when they are not.

**Evidence:** On 2026-11-30 a CDP check called `open_project_at` for `tmp/dev/e2e-import-pPvpMr`, printed "ok", and found no `.explorer-row`; clicking the same project's recent-project button opened it and the tree appeared. A theory-menu attempt right-clicked at coordinates captured before the selection bar appeared and saw nothing; recomputing from `selection.getRangeAt(0)` after the bar rendered opened 复制/建区域/关联代码 in the real window.

## Verify release artifact claims against the actual build

**Rule:** Check the effective Cargo target directory and Git ignore rules before documenting where installers are available. Distinguish locally copied artifacts from files included in a checkout or published release.

**Why:** A workspace build writes under its workspace target directory, or an overridden `CARGO_TARGET_DIR`; ignored local release files are unavailable to someone cloning the repository.

**Evidence:** On 2026-12-01 the 0.0.52 Windows installers were built under `target/release/bundle/`, while the WSL build used `CARGO_TARGET_DIR`. The README named `src-tauri/target/release/bundle/` and described `dist/releases/0.0.52/` without saying that `.gitignore` excludes `dist/`.

## Read a merged document, not only its diff

**Rule:** After merging text documents, read the merged result. A clean merge can interleave two bullets into one broken sentence.

**Why:** Line-based merges do not know that two edits touch the same sentence, so Git reports no conflict while the page no longer reads as instructions. The next reader then follows a bullet that starts one instruction and ends another.

**Evidence:** On 2026-11-30 `docs/windows-checklist.md:73-80` had the 复核/恢复/删除 bullet spliced into the middle of the 总览 bullet ("…region, link, and" then "When muted or region-less links exist…" then "evidence counts…"), left by an earlier merge of the alignment-overview review tab. The two bullets were split apart again.

## Drive desktop verification through the real display and input path

**Rule:** For window verification, launch the app on its real display, send input to that same display, and read the resulting UI. A successful IPC invoke or a synthetic DOM event is not evidence that the UI changed. On Linux Xvfb, pass `DISPLAY` to `xdotool` and `import`; launch with `setsid` and an explicit `XDG_RUNTIME_DIR` rather than inheriting a root D-Bus session.

**Why:** Synthetic coordinates and the wrong display both produce screenshots that look like application failures. They hide the real state and can send the next agent debugging code that is not broken.

**Evidence:** On 2026-11-30 a synthetic `contextmenu` event in WebView2 produced anchor `{x:0,y:800}` and an offscreen menu, while a real drag and right-click worked. On 2026-12-01 the 0.0.53 Linux harness captured a black workspace because `xdotool` clicked default `:0` while the app ran on `:110`; after `DISPLAY=:110` the deb and AppImage both opened the DDPM workspace. A direct `open_project_at` IPC call returned a project DTO while the start screen stayed visible.

## Open the evidence before accepting a completion report

**Rule:** A reported screenshot, run ID, or test count is a claim, not evidence. Check that the named file exists and shows the claimed state, and prefer a freshly observed process, row, or artifact over an agent's summary. Require absolute evidence paths and rerun the gate yourself when the result is about to be merged.

**Why:** An agent can describe a successful run while the screenshot was never written, the CDP target belonged to another app, or a module import failed before the test began. Accepting the summary hides the failure and makes the next verification harder to interpret.

**Evidence:** On 2026-12-01 a project-run desktop claim named `tmp/dev/e2e/experiment.png` and CDP 9233; neither existed for the claimed project, CDP 9233 belonged to an unrelated `Agent verification` app, and the agent's own log ended in `ERR_MODULE_NOT_FOUND` for `playwright-core`. Running the real window flow produced a succeeded run and a valid screenshot. The same lesson applies to test counts: a command run in the wrong worktree passed 5 tests and was not branch evidence until rerun against the branch manifest.

## Keep checkout noise out of behavior changes

**Rule:** Before merging, inspect `git diff --summary` for mode changes and compare the regular diff with `git diff --ignore-cr-at-eol`. Reject unrelated executable bits and line-ending churn. A normalization change belongs in a separate review and must preserve substantive edits and binary bytes.

**Why:** A rewritten file can look like a large feature or conceal a small unrelated edit. Executable bits are part of a change, even where the developer's filesystem does not use them.

**Evidence:** On 2026-12-03 the working tree had 165 unexpected executable-bit changes and over 54,000 apparent added lines. After isolating the mode and CRLF noise, the only prior content edits were release metadata and the changelog in seven files. The audit did not change any version values.

## Assert the behavior at every viewport claimed

**Rule:** When a verification report claims a behavior works at two widths, assert that behavior at each width. A screenshot can be evidence of a visual check only if the reviewer actually inspects it; resizing and saving the screenshot is not an automated assertion.

**Why:** A layout can pass at the initial width and fail after resizing without changing a test's exit code.

**Evidence:** The 2026-12-03 audit found that `tests/e2e/issue9-registry-race.mjs` asserted the conflict message's dimensions at 1440 CSS pixels. At 960 it only took a screenshot. A passing script does not establish that the narrow message met the same requirements.

## Cut byte tails on UTF-8 character boundaries

**Rule:** A helper that keeps the last N bytes of a string or file must move the start forward to a character boundary (or skip leading continuation bytes) before slicing, and read a file from a seeked offset instead of `read_to_string` when only the tail is needed.

**Why:** A byte offset computed from a length can land inside a multibyte character. Slicing then panics, so the command that was only formatting a failure message can crash on a Chinese log or agent error.

**Evidence:** On 2026-12-04 six tail helpers in `heron-agent`, `heron-exec`, and `src-tauri` panicked with `start byte index ... is not a char boundary` on `"中"` fixtures; each now returns a bounded, valid UTF-8 tail, and tests cover the boundary plus a counting reader that proves the file tail is read without consuming the whole file.

## Test the interaction, not only the rendered markup

**Rule:** A frontend interaction test must trigger the event through the control and assert the resulting emitted action, state change, or call. Asserting only generated HTML attributes is a rendering test, not proof that the control works.

**Why:** The renderer can produce the expected `target`, `rel`, and `data-*` attributes while the click handler returns early or the parent drops the event. The markup test stays green and the user-facing action remains broken.

**Evidence:** On 2026-12-04 the Markdown reader rendered external links with `data-doc-kind="external"`, `target="_blank"`, and `rel="noreferrer"`, and the renderer tests passed. `DocReader.vue` returned before `preventDefault()` for that kind, so the click never reached `open_external_url`; the behavior had been shipped since `09f98ed` on 2026-11-17. The fix adds a real click test plus a TheoryPanel routing test. On 2026-12-10 the same gap left every link in an agent reply dead. `renderAgentMarkdown` set `target="_blank"`, `AgentMessage.vue` had no click handler, Tauri registered no new-window handler, and wry's WebView2 `NewWindowRequested` handler calls `SetHandled(true)` when none is set, so the click was silently swallowed. `DocReader` worked because `TheoryPanel` routed clicks through `bridge.openExternalUrl`. PR #83 (merged `d27cee7`) added a delegated click handler plus a real click test.

## Read project Git state through libgit2, never the git CLI

**Rule:** Read a project's Git branch, revision, and dirty state with the `git2` crate (`heron_store::project_git_state`), never by spawning `git` inside the project folder. Keep a marker-writing `core.fsmonitor` fixture in the regression test.

**Why:** `git status` executes the repository's configured `core.fsmonitor` program, so opening an untrusted project archive could run arbitrary code. libgit2 computes status without executing repository-configured programs.

**Evidence:** On 2026-12-04 `src-tauri/src/commands/project.rs` read Git state through `std::process::Command::new("git")`; a `core.fsmonitor` script created a marker during `git status --porcelain --untracked-files=no`. `project_git_state` now uses git2, and the regression test proves the monitor runs under the `git` CLI but not when project state is read.

## Never interpolate an external name into executable code

**Rule:** When a dependency, plugin field, or other external name must be checked by an interpreter or shell, pass it as an argument and use a lookup API; never concatenate it into source text or a command line. Validate the name at the manifest boundary as well.

**Why:** A manifest is data until a command turns it into code. A single `import {dependency}` interpolation executes arbitrary statements from `plugin.yaml`, even when the current UI does not expose the command.

**Evidence:** On 2026-12-04 `check_python_env` built `format!("import {dependency}")` from an unvalidated `runner.dependencies` entry. The fix validates top-level import names in `PluginManifest` and uses `importlib.util.find_spec(sys.argv[1])` with the name passed as an argument; a marker-path payload test proves it is not executed.

## A global dialog must not depend on an optional panel

**Rule:** Mount global dialogs and their state ownership at the workspace root, not inside a dock panel that can be hidden. Opening or closing a global dialog must never change dock visibility or side widths.

**Why:** A dialog mounted inside an optional panel disappears when that panel is hidden, so callers reopen the panel to show it. That turns a global action into a layout mutation: panels resize, auto-hide state is cleared, and viewport round trips change persisted widths.

**Evidence:** Issue #29: on 2026-12-04 clicking 设置 at 960x760 opened the Agent dock, shrank theory/code from 514.8/421.2 to 338.8/277.2 px, and a 960->1440 round trip changed the Agent width from 320 to 420 px. The dialog now mounts in WorkspaceView outside Dockview, and workspace-settings-layout.mjs asserts no rectangle or active panel changes.

## Store a code selection's columns, not its line count

**Rule:** A code anchor stores the selection's 1-based start and end columns and derives its end line from those coordinates, never from a trailing newline in the selected text. Resolution compares full lines except the last, which only has to match the stored prefix.

**Why:** Monaco can include or omit the line break at the end of a selection, so "the text ends with `\n`" does not identify a selection that stopped at the next line's column 1; a deliberately selected blank last line fails the same test. Without columns, a selection that ends part way through a line can never equal the whole line, and the unique-substring fallback then reports a false 已移动.

**Evidence:** Issues #17/#23. A 21:1–24:1 selection was stored as `start: 21`/`end: 24` with a 3-line snippet, and a 211:1–214:20 selection stored a prefix snippet that whole-line comparison could not match; both showed 已移动 right after saving. The 2026-12-04 Windows desktop run stored 21–23 and 211–214 with `start_column`/`end_column`, stayed exact after a project reload at 1440 and 960, and `tests/e2e/anchor-columns.mjs` keeps the check.

## Keep a bounded shutdown wait off the desktop main thread

**Rule:** A Tauri command or event-loop handler that can wait must not wait on the desktop main thread. Make the command async and dispatch the wait through `tauri::async_runtime::spawn_blocking`, and decide shutdown in `RunEvent::ExitRequested` with `prevent_exit`, because `RunEvent::Exit` cannot be prevented and runs on the main thread.

**Why:** A synchronous command runs inline on the main thread, so a 15-second cancellation wait stops WebView repaints and can make Windows report the window as unresponsive. Running the same wait in `RunEvent::Exit` freezes the window at the one moment the process cannot stay alive; only `ExitRequested` can hold the exit until cleanup is confirmed.

**Evidence:** Issue #18. Both `confirm_close` and `RunEvent::Exit` called `cancel_all_and_wait` on the main thread. The fix moves both waits to a blocking worker and tests that a timeout leaves the project lock held.

## Assert the reported cleanup result, not only that the process vanished

**Rule:** A test for process cleanup must assert what the application reports to the user (no cleanup warning) as well as that the process is gone. A process can disappear because the runtime reaps it on drop after the code under test already returned.

**Why:** `async-process` on Linux reaps a killed unawaited child when the `Child` is dropped or registered with the global reaper. A disappearance check can therefore pass without proving that the cleanup path itself confirmed containment. If the handle is later kept alive or moved, the test stays green and users start seeing cleanup warnings.

**Evidence:** On 2026-12-09 the Unix ACP regression test `reaps_the_direct_acp_child_after_terminate` passed without the fix because `run_prompt` dropped the child after returning and the reaper collected it. Strengthening the assertion to require `outcome.notices.is_empty()` failed on the unfixed code with `ACP 适配器进程树清理未确认: contained process tree is still active` (5.10s) and passed with the fix (0.15s).

## Wait for the target view before clicking a control shared by both screens

**Rule:** In a desktop E2E scenario, after opening a project, wait for the workspace root element before clicking a control that also exists on the start screen. Do not assume a click on a shared AppBar control lands in the view the previous action is switching to. When the next click depends on asynchronous state (a reload, a catalog refresh), wait for that state to settle instead of for a nearby text or element that appears earlier.

**Why:** The start screen and the workspace share the AppBar. A click issued right after a recent-project click can resolve against the start screen's AppBar before the workspace mounts; the click then has no panel or state to act on and is silently lost. The failure surfaces later as a missing element or warning, which looks like a product bug. Likewise, a control can be visible and correctly labelled while disabled by a background reload, so a click that follows only the visible text times out.

**Evidence:** On 2026-12-09 `tests/e2e/history-audit.mjs` timed out twice waiting for `.agent-history-warning`. The Agent toggle exists in the start screen's AppBar; the click ran before the workspace view was non-null, so the panel never opened and the corrupt history was backed up only when the workspace mounted later. Waiting for `.unified-workspace` after `recent.click()` fixed the scenario with no product change. On the same day `tests/e2e/agent-smoke.mjs` clicked 保存 right after the 已选择 text appeared, while choosing a model was still reloading the ACP catalog; OpenCode's `session/new` takes 12-35 s, the button stayed disabled, and the click timed out. The scenario now waits for the refresh control to leave its loading state before saving.

## Render window evidence from the window, not the screen

**Rule:** When a desktop test saves an image of a native window, render that window's own handle (`PrintWindow` with `PW_RENDERFULLCONTENT`, falling back without the flag) and write no file when it cannot render. Never copy a screen rectangle, and address the native window you mean by its class instead of `Get-Process` `MainWindowHandle`.

**Why:** Screen pixels depend on z-order, occlusion, and whatever else the user has open, so a rectangle capture can contain an unrelated application while the scenario's assertions pass. `MainWindowHandle` can name a WebView2 auxiliary window, so a posted `WM_CLOSE` never reaches Tauri and the dialog the test waits for never appears.

**Evidence:** On 2026-12-09 the close-active-run scenario passed while `CopyFromScreen` over the UIA rectangle wrote the whole Heron workspace and neighbouring windows; the UIA element treated as the dialog was the owner window. A probe also showed `MainWindowHandle` naming `dev.heron.desktop.audit-sic` while the real TaskDialog opened only after `WM_CLOSE` went to the `Tauri Window`. Rendering the native `#32770` dialog by its handle produced an image of only the confirmation.

## A cloned output handle shares its cursor; Windows `seek_read` moves it

**Rule:** Open a capture file's reader through an independently opened handle (`tempfile::NamedTempFile::reopen()`), never a `File::try_clone()` of the handle given to the child. Bound every wait and snapshot the file length before reading.

**Why:** `try_clone` duplicates the handle, not the cursor, so parent and child share one file position. On Windows `FileExt::seek_read` performs the read at the explicit offset but still moves the shared cursor to the end of that read, so a descendant that keeps writing corrupts the parent's capture even though the read itself was positional.

**Evidence:** On 2026-12-10 a Windows probe with the file at position 8 and a 2-byte `seek_read` at offset 3 left both handles at position 5. Run against `e1f0a47`'s implementation, the cursor test failed with child cursor 10 vs 8; the test itself ships in `24e3767`, which fixed it with independent `reopen()` readers.

## Classify a child stream before applying a shared capture bound

**Rule:** When bounding a captured child stream, decide whether it is display text or protocol data. Display text (stderr diagnostics, logs) may keep only a tail. Protocol data (a JSON document, JSONL events) must be captured whole within an explicit data cap and fail with a clear over-limit error instead of being silently truncated. Share the retention helper, not the retention policy.

**Why:** One "keep the last N bytes" helper applied to every pipe truncates parsed documents. The parser then fails for a reason unrelated to the real cause, and small fixtures in the tests keep the bound looking safe while the real document is larger than it.

**Evidence:** PR #79 applied `read_stream_tail` (200,000 bytes) to Codex model-catalog stdout. The review measured the real `codex debug models` output at 3,518,140 bytes / 65 models, so `parse_codex_models` received invalid JSON; the author's tests used small fixtures and did not catch it, and the review found it. The fix added `read_stream_data` with a 16 MiB cap and an explicit over-limit error, plus a regression test that parses a synthetic catalog of 150 models and more than 200,000 bytes (about 330 KB).

## When confining one reader of an untrusted field, check every other reader

**Rule:** When a validator or one consumer confines an untrusted manifest path, search every other consumer of that same field and apply the same confinement (canonicalize, stay inside the root, regular file, size cap). Do not assume a confined sibling protects the others.

**Why:** Fixing one reader leaves another path that resolves the same field with weaker rules, so the vulnerability class survives the patch even though the reviewed diff looks complete.

**Evidence:** PR #77 confined `read_reference` in `heron-index`; `get_plugin` in `src-tauri/src/commands/plugins.rs` still read `science.theory` with an unconfined `fs::read_to_string` until PR #81 added a confined path and the 2 MiB limit. Discovery already rejected escaping required paths, which is why the link test pinned behavior instead of failing red.

## Read the installed dependency's defaults before reporting one missing

**Rule:** Before reporting that the code lacks a safety behavior around a dependency API (a timeout, a size limit, a validation), read the installed dependency source for its default. If the default already provides it, report the change as pinning/hardening with a regression test, never as a bug fix, and keep every commit message, PR sentence, and doc line consistent with that framing.

**Why:** A finding that contradicts the dependency's real behavior produces a false bug claim in history and docs, and a "red" test that cannot fail. Users and later reviewers then trust a fix that changed only explicitness. The dependency's default can also change or be bypassed by another construction path, so the honest change is an explicit call plus a test that would catch a regression.

**Evidence:** On 2026-12-10 the audit reported that `Database::connect` had no SQLite busy timeout and that competing writers failed immediately. `rusqlite-0.37.0/src/inner_connection.rs:119` already calls `sqlite3_busy_timeout(db, 5000)` on open, so the first regression test passed on unmodified code. PR #84 was re-framed as pinning the 5-second wait at the call site with a `BEGIN IMMEDIATE` competing-writer test; the commit message, PR body, and `docs/subsystems/storage.md` now say that.

## A timeout that joins a pipe reader is not a timeout

**Rule:** When bounding a subprocess read with a reader thread, the timeout path must collect the reader's result through a bounded channel and detach a reader that does not deliver. Never join the reader after killing the direct child: any descendant can inherit the pipe and keep the read blocked indefinitely.

**Why:** `Child::kill` signals only the direct child. A shell that forks, a launcher, or any helper that inherited stdout keeps the pipe open, so `read_until` never returns and the join silently restores the unbounded wait the change was meant to remove. The same hole exists for a reader that never sees a newline even without descendants, which is why the collect must be bounded on every path, not only after a kill.

**Evidence:** On 2026-12-10 PR #92 added a 120 s `recv_timeout` to `heron-network` but joined the reader after kill; Linux CI failed with `tests::times_out_when_the_child_never_answers` after exactly 120.00 s because `sh -c "sleep 120"` left a descendant holding stdout (577ef64:crates/heron-network/src/lib.rs:192). The same day PR #86's review measured a 300 ms timeout returning after 5.15 s with a 5 s piped grandchild, and PR #95 replaced the settings reader joins with a 2 s bounded collect plus a piped-grandchild regression test.

## Prove a merge delta against the true merge-base, not the nominal review base

**Rule:** Before merging, compute `git merge-base <current-main> <pr-head>` and compare `git diff <merge-base> <pr-head>` with `git diff <main-before-merge> <merge-commit>`. Do not use a "base" SHA named in the PR or an earlier review spec unless it equals the merge base. If the branch predates merges that landed later, a diff from that older base includes the branch's *absence* of those later changes and is not an equality proof.

**Why:** A branch cut before other PRs merged carries an older tree. Diffing from the older base shows reverts of the later work, so the hash never matches the merged delta even though the merge is correct. The mistake hides in the safe direction, but it breaks the one mechanical check that proves the merged tree equals the reviewed tree; a real mismatch would look the same.

**Evidence:** On 2026-12-10 PR #89's branch was cut at `b3c0939` (before #83/#84), while the PR named `ed79304` as its base. The review recorded `git diff ed79304...c110f48` (three-dot, so already from the merge base `b3c0939`) plus the `c110f48..50aba9b` follow-up. A two-dot `ed79304..50aba9b` comparison instead hashes `ca4008aa…`, while the merged delta `1b850bb..93b80e0` hashes `e960c952…`. Recomputing from the true merge base `b3c0939` produced `e960c952…` on both sides, and the merged delta was exactly the manifest cap plus two docs lines; the review had caught the real scope, and only a two-dot comparison from the nominal base would have broken the proof.

A reviewed patch can also fail the same comparison when `main` advanced in a file the PR also touches after the review: the reviewed patch's hunk context and `index` lines no longer match the merged delta, so the blob-hash comparison fails even though the merge is correct. The general proof is context-insensitive and survives arbitrary main drift:

- `git diff <merge-base> <pr-head> > reviewed.patch`, apply the reviewed patch to a scratch checkout of the pre-merge `main` with `git apply --3way reviewed.patch`, then `git add -A && git write-tree` must equal the merge commit's tree.
- Stripping `^index ` lines only helps when the changed-line set is identical and hunk line numbers did not shift; treat an equal stripped hash as corroboration, not the primary proof.

**Evidence:** #114, #118, #130 merges on 2026-12-10.

## A metadata check is not a size bound

**Rule:** When capping a file read, bound the read itself (open the file, `take(cap + 1)` / `read_at_most`, and error when the cap is crossed). A preceding `fs::metadata` check is a fast-path rejection, not the bound: the path can be a symlink to an endless source, and the file can grow between the check and the read.

**Why:** Metadata and read are two separate opens of a name that can change or resolve differently. The check gives a false sense of a bound and the code then performs an unbounded read, which is exactly the failure the cap was added to prevent.

**Evidence:** PR #97's review found `verify_results` checking `result.json` metadata and then calling `fs::read_to_string`; a symlink to `/dev/zero` or a file that grew after the check still exceeded the 1 MiB cap (the same PR's `read_events` already used a bounded `read_at_most`, which made the inconsistency visible). The project-commands audit on 2026-12-10 recorded the same metadata-then-read shape as NIT-2 in `read_file`/`read_binary_file` and `plugins.rs`'s theory read.

## A failed gate can be the environment, not the change

**Rule:** When a gate step fails with a tool-level error (rustc/LLVM IO, linker, out-of-memory) or several unrelated workers fail at once, diagnose the host before the code: check free disk, memory, and leftover processes. Do not keep a gate record produced under such a failure as evidence against the change, and do not report the change as failing.

**Why:** A full or exhausted host produces errors that point at the compiler or the worker rather than the cause. Re-running the same gate on the same revision after freeing regenerable build caches proves whether the change is involved; treating the first failure as a code regression sends agents to rework sound code, and every retry writes more build output into the exhausted host.

**Evidence:** On 2026-12-10 six Orca workers host-faulted repeatedly while drive C: had 23 MB free of 1.9 TB. The canonical gate at `a015188b` failed only on `cargo test --workspace` with `rustc-LLVM ERROR: IO failure on output stream: no space on device`; the same revision passed 10/10 after deleting regenerable `target/` and `node_modules/` in inactive workspaces (worktrees, evidence, user data, and release artifacts untouched), and the failed record was discarded as environmental.

## An orphaned test runner can hang the gate

**Rule:** When a gate step times out with empty output and exit `null`, check for orphaned runner processes (`node --test`, pool workers, `cargo test` binaries) left by an earlier killed run before blaming the change; kill only your own gate's orphans, free the host, and re-run.

**Why:** The harness timeout kills the gate process but not its grandchildren, which keep running and holding the console/output pipe. The next gate run then waits on the same resource or the record shows an empty step.

**Evidence:** On 2026-12-10 the #114 gate at 55eb557 timed out after 1200 s with an empty frontend-test step while an orphaned `node:test` runner (pid 94032) and pool worker (pid 17608) were still alive; the standalone frontend suite passed in 14.7 s and the full gate passed 10/10 after killing the orphans.

## A fix must not narrow the failing fixture

**Rule:** When a red test or fixture reproduces a real failure, the fix keeps that fixture and its scenario. Do not change the fixture so the original failure path is no longer exercised; fix the code, or add the new scenario beside the old one. When a bound is documented as a constant, assert against that constant rather than a hand-picked number.

**Why:** A narrowed fixture turns the regression test into a test of a different, easier scenario. The green run then proves nothing about the failure that motivated the change, and a documented bound can be false while the suite is green.

**Evidence:** On 2026-12-10 PR #115's item-2 fix created the abort deadline after the run loop and changed the `wedged` fixture to wait for a completed `show` before wedging, so the green test avoided a cancel that arrives during an in-flight query. The reviewer measured 40.26 s for that scenario against the documented 35 s `CANCEL_CLEANUP_WORST_CASE`; the committed test also asserted a hand-picked 25 s. The fix created the deadline at the cancel decision with the re-observation inside it, restored the wedged-from-first-call fixture, and asserted `cancel_elapsed < CANCEL_CLEANUP_WORST_CASE` (red 40.19 s, green 30.39 s).

## A green CI run can exercise a different dependency version than the manifest declares

**Rule:** Before accepting a major dependency bump, verify which version the actual toolchain resolves and runs, not only that CI passed. If the toolchain resolves an older copy (a peer dependency, a nested workspace install, or a vendored compiler), the green run is not evidence for the bump.

**Why:** A manifest can declare a new major while the tool that consumes the package still resolves the old one from another location. The bump then lands unexercised and becomes a latent break on the next lockfile re-resolution.

**Evidence:** On 2026-12-11 PR #156 bumped `typescript` from 5.9.3 to 7.0.2. CI passed `npm run typecheck` and `npm run build`, but `vue-tsc` resolves `typescript` from `node_modules/vue-tsc`'s path, which is the root `node_modules/typescript` still at 5.9.3, kept there as a peer. TypeScript 7 ships no compiler API, so the real compiler could not have run and the green check proved nothing about TypeScript 7; the bump was held.

## Verify GPUI drag previews before release

**Rule** Register page-level move capture before mouse-down. In one frame, call `dispatch_event` for the press and several moves before drawing. In the native window, send the same burst without intermediate screenshots, then inspect the preview with the button still held.

**Why** GPUI dispatches to listeners from the last painted frame. Installing a listener on the first repaint after mouse-down misses earlier moves. The release coordinates can still produce a correct drop.

**Evidence** On 2026-12-18 both [margin drag regressions](crates/heron-gpui/src/app/reading_pair/margins/tests/first_frame.rs) measured zero displacement on the first 8 × 6 px move. With page capture, both tracked all eight moves before the first repaint.

## Check PDF colors at the GPUI image boundary

**Rule** Keep `heron-pdf` output in RGBA. Validate the exact byte count and swap red and blue once in place before caching a GPUI page. Check unequal red and blue values, green and alpha in the [adapter tests](crates/heron-gpui/src/app/pdf/tests.rs) and keep the real window's color assertions.

**Why** [GPUI 0.3.0 `RenderImage`](https://docs.rs/gpui/0.3.0/src/gpui/assets.rs.html#42) reads BGRA bytes even though the frame uses `RgbaImage`. Passing RGBA through unchanged swaps red and blue. Grayscale text still looks correct.

**Evidence** On 2026-12-21 the [PDF recovery run on `02AE04DF`](docs/migration/parity.md#workbench-verification-on-02ae04df) reached `ready` after a retry. The [fixture](tests/migration/reading-desk/assertions/editor/workbench/recovery/paper.mjs) paints blue on the left and red on the right. `readySample2.png` showed red at (118, 186) and blue at (489, 186).

## Measure button bounds from the rendered surface

**Rule** Derive a button crop from its visible bounds. Preserve the original captures, timing and thresholds when checking a corrected crop.

**Why** A valid click may be off center. Using it as the center can put a moving edge in the neighboring control's sample.

**Evidence** In the [E1 page-arrow check](docs/migration/parity.md#workbench-verification-on-61fd8845), the click at (360, 24) was one row below the center of the 24×28 surface at (348, 9). Replaying all 94 samples with the measured bounds kept all 768 neighboring pixels unchanged.

## Preserve process identity through startup failures

**Rule** Keep the native creation handle until the launcher has verified the process ID, creation time and executable against the managed handle. Retain enough identity to verify ownership before cleanup if handoff fails.

**Why** A newly created process can outlive a failed handoff. Reading `Process.MainModule` immediately risks dereferencing a missing module during initialization.

**Evidence** The [E2 launcher](docs/migration/parity.md#workbench-verification-on-61fd8845) reported a null reference before returning a process. The window remained open and closed normally after ownership checks. No inner C# stack was recorded, so the failing dereference remains unconfirmed. E3 verified both handles before collecting the first list samples.

## Check the whole wire against the rendered page

**Rule** Check the swept stroke against PDF ink, other frames and margin cards. Use the resulting path for drawing, pointer selection and drag feedback. In the native window, select a different link first, then click the visible detour and verify which link becomes active.

**Why** A clear departure row says nothing about where a curve bends. Conversely, moving the port a few rows cannot clear a neighboring frame that spans the entire side of the source block. The two endpoints can stay fixed while the path between them changes.

**Evidence** On DDPM page 4 the line from Algorithm 1 crossed Algorithm 2 on its way to source line 199. Only three clear pixels remained between the rule and the next frame. The [regression](crates/heron-gpui/src/app/reading_pair/anchors/blocks/planner/tests.rs) checks that gap and the clear space above the algorithms. In the 1920 × 1080 Windows run, clicking the upper segment at (620, 168) selected Algorithm 1 after Algorithm 2 had been active. Cancelling the repeat drag kept both links.

## Escape must unwind each interaction layer before leaving the tool

**Rule** Handle Escape in the order the user experiences it: close an inline card or active menu, cancel the current drag or drawing gesture, then leave **连线** and restore the mode recorded on entry (default **框选**). Escape from a ready Draft action card must also cancel that unconfirmed draft; Paper and Code cards close while preserving their selection and draft. Record the return tool when entering **连线**, and keep the first Escape during a wire drag inside Wire.

**Why** An inline card captures keys before the root tool handler. Closing only the card leaves unexpected state behind, so the user must press Escape again and can mistake the remaining draft for a failed cancel. Hard-coding **框选** on exit silently loses a previous **选字** selection; cancelling a drag must not change tools.

**Evidence** On 2026-12-22 `connects_real_pdf_and_source_then_reopens_from_sqlite` failed because the Draft card's Escape closed the card but left the ready draft. `inline_actions_key` now checks `Draft` plus `paper_draft_ready`, closes the card and calls `cancel_paper_box`. [`escape_cancels_wire_drag_before_leaving_wire_mode`](crates/heron-gpui/src/app/reading_pair/anchors/blocks/tests/actions.rs) covers drag cancellation and return order, while [`leaving_wire_restores_the_mode_that_was_active_before_it`](crates/heron-gpui/src/app/pdf/selection/tests.rs) covers restoring **选字** and **框选**.

## Keep alternate-side clicks separate from drag-to-connect persistence

**Rule** A short click on a hollow paper candidate changes only that region's current-session exit. Clicking a real port still opens block actions. Once pointer travel reaches 4 px the gesture is a wire drag, and its dragged side is stored only after a new connection commits. Candidate hit testing must yield to real ports, counts and handles, exclude disabled/glyph spots and obstacles, and keep the old exit on Escape, lost focus, missed or returned drags, refusal and disconnection.

**Why** Candidates share space with real ports, resize handles, notes and curves. Treating a click and a drag as one operation either saves an orientation after a failed connection or turns an accidental short click into a registry edit. The threshold must also prevent a near-miss drag returning to its origin from committing a side choice.

**Evidence** [`alternate_exit_latches_only_after_connect_and_reverse_drag_preserves_it`](crates/heron-gpui/src/app/reading_pair/anchors/blocks/tests/connect/sides.rs), [`hollow_click_only_moves_the_exit_and_solid_click_still_opens_actions`](crates/heron-gpui/src/app/reading_pair/anchors/blocks/tests/connect/sides.rs) and [`hollow_click_rejects_near_miss_returned_drag_and_late_release`](crates/heron-gpui/src/app/reading_pair/anchors/blocks/tests/connect/sides.rs) separate short clicks, real-port clicks and 4 px drags. `drag/port.rs` records session exit on short click, while `commit/link.rs` stores the dragged side only on a successful connection.

## Canvas Delete must be eligible-only and respect text focus

**Rule** Only unmodified Delete/Backspace on a selected standalone code block may invoke block removal. Gate it on workspace focus and reject text inputs, IME composition, overlays, active gestures, pending writes, parked drafts and linked or protected blocks. The shortcut must not become a global delete action and must share the undoable removal path with the menu action.

**Why** Backspace is destructive text input. Swallowing it while an editor, note or inspector is active edits or blocks typing, while letting it reach the canvas during a drag or pending write can remove the wrong object. Linked code blocks require explicit link removal first; removing a block must leave source text and other annotations untouched.

**Evidence** On 2026-12-22 [`delete_key_does_not_remove_a_linked_code_block`](crates/heron-gpui/src/app/canvas_input/tests.rs), [`selected_standalone_block_deletes_and_restores_without_editing_source`](crates/heron-gpui/src/app/canvas_input/tests.rs) and `delete_key_leaves_editor_text_selection_and_dirty_block_alone` all pass through `handle_selected_code_block_delete_key`; `validate_selected_code_block_removal` also rejects pending or dirty states and preserves one undo step.

## A compiled test or an earlier binary is not a passed verification

**Rule** State exactly what ran and which revision it exercised. Compiling a new test binary is not executing the new test, and a frozen desktop executable built before the final source edit cannot verify that edit. Report executed counts, unexecuted new tests and pending desktop/window checks separately.

**Why** A green test count and a valid executable can coexist with an untested final path. The mismatched evidence leaves a real regression hidden behind build success and makes later maintainers trust acceptance that never occurred.

**Evidence** On 2026-12-22 the local verification recorded 523 compiled unit tests, 142 selected tests executed and passed, and `paper_and_code_inline_escape_preserve_selection` compiled but `executed: false` because it was outside the rerun list. The frozen desktop binary SHA `0DD5…` predated the final modification to `blocks/actions/mod.rs`; README therefore reports source-level regression only and keeps final desktop-window acceptance pending.

## Handle non-text Tab globally instead of only at root focus

**Rule** Handle plain Tab and Shift+Tab across ordinary non-text buttons at the workspace root after focused widgets and capture-phase overlays have had their chance. Skip text inputs (the source editor must still insert Tab indentation), skip disabled buttons, paint a visible focus ring only for keyboard navigation and activate with Enter or Space. Inline cards, context menus, the pair menu and dialogs must cycle focus inside themselves in capture phase before root handling.

**Why** Handling Tab only when `root_focus` is focused advances exactly one step to the first button and then drops every subsequent Tab. Focus stays trapped on that first button while `Enter`/`Space` still work, which looks like a working keyboard path until more than one button is needed.

**Evidence** On 2026-12-23 the bare GPUI test window without a Tauri Root wrapper reproduced the one-step trap. After the root traversal fix, `root_tab_continues_across_buttons_reverses_and_activates_inspector`, `editor_tab_inserts_spaces_without_global_focus_escape` and the inline-card non-escape Tab test passed 3/3 in `tab-first3-attempt-08i-outcomes.json`, and 91 prior keyboard/menu regressions passed in `tab-rest-attempt-08i-outcomes.json` (94/94 total, not a full 550-test single run). In the isolated InspectorSidebar desktop run, the 24th global Tab from the prior focus reached the Inspector button (accent focus pixels 27→251), Space opened the inspector and Enter closed it (`tmp/dev/migration/inplace-4a59eec002084399b531e5f28f6a8689`).

## Test toolbar keyboard activation through Tab when mousedown preserves editor focus

**Rule** When toolbar buttons use `prevent_default()` on left mouse down to keep source caret or editor focus, verify keyboard activation by reaching the button through Tab (or its focus handle) first, then sending Space or Enter. Never assume `simulate_click(button)` followed by `simulate_keystrokes("space")` targets that button, and assert the focus ring handle or `is_focused` state before activating.

**Why** `prevent_default()` intentionally suppresses the focus transfer on mouse click so the editor does not lose selection or IME state. A subsequent Space or Enter after a click is still delivered to the previously focused editor or workspace control, producing a false negative for the button or a false edit to the editor.

**Evidence** In the 2026-12-23 frozen debug private-desktop run, Tab moved focus to the top-bar **检视** button with a visible accent ring before Space opened the inspector and Enter closed it (`tmp/dev/migration/inplace-4a59eec002084399b531e5f28f6a8689/inspector-open-by-space.png`, scenario `InspectorSidebar` in `summary-20261223-003728.json`).

## Close failed isolated private desktops by verified PID and exit code, never by sleeping

**Rule** In isolated private-desktop harnesses, every cleanup path—including failure and timeout branches—must re-verify the tracked PID's executable path, window handle and isolation desktop before sending `WM_CLOSE`, then call `WaitForExit` with a bounded timeout and assert exit code 0 and no surviving process. Derive `closedCleanly` from those checks. Never hard-code `closedCleanly = true` or treat `Start-Sleep` as proof of shutdown, and never touch unrelated user preview processes.

**Why** Sleeping after `WM_CLOSE` can leave a hung or modal-blocked preview process running while the script reports success. Later runs then attach to or screenshot the stale window, and unverified cleanup risks killing a user's real preview window by PID reuse or window title match.

**Evidence** On 2026-12-23 all four unified isolated runs on frozen SHA `23d173a973e6195d7946ca7b9084083be343b6c1e2e3d7d79f0cebc64d68a146` (`InspectorSidebar`, `Ports`, `Resize`, `Wires`) recorded `passed=true`, `closedCleanly=true` and `sessionExit=0` in `tmp/dev/custom-ports-native/summary-20261223-003728.json` across 108 frames, 31 SQLite states and 86 assertions without changing source or PDF hashes.

## Handle tool Escape in root capture before text-selection bubble handlers

**Rule** Handle PDF annotation Escape in the root element's capture-phase key chain before the root's bubble `.on_key_down` handler, calling `stop_propagation()` only when the annotation handler consumes the key. Preserve the strict unwind order: menus and inline or sticky overlays first, then an uncommitted ink or highlight draft stroke (clear the stroke, keep the tool), then leaving the active annotation tool, then clearing annotation selection, then clearing the PDF text selection. Guard out of IME composition and text-input or menu contexts.

**Why** When `pdf_text` has focus and its bubble-phase `on_key_down` clears the selection on Escape and calls `stop_propagation()`, any key listener registered on a sibling canvas node is not on the focus dispatch path, and a root bubble `on_key_down` runs too late because propagation already stopped. Toolbar buttons call `window.prevent_default()` on left mouse down to preserve text selection or editor caret state, so clicking a toolbar tool button never moves focus away from `pdf_text`. Reproduced by selecting PDF text, clicking `pdf-annot-highlight` or `pdf-annot-ink` and pressing Escape: the tool remained `Some(...)` after Escape, and in the ink test a subsequent `mouse_up` then committed the still-present stroke, making a post-release `ink.is_none()` assertion pass for the wrong reason.

**Evidence** On 2026-12-23 `selection_bar_highlights_in_one_step_and_supports_undo_redo` and `ink_tool_draws_without_box_selection_and_esc_cancels_uncommitted_stroke` failed for exactly this dispatch path reason. Moving annotation Escape into root capture and asserting `ink.is_none()` immediately after Escape and `run_until_parked()` *before* sending `mouse_up` fixed both without stealing Escape from search, menus or IME composition. Both tests passed in the `r3` regression batch (`tmp/dev/ux-round-2/receipts/r3-outcomes.json`).

## Require current pointer displacement for port drag promotion

**Rule** In port drag release handling (`finish_port_drag`), a release that is not on a wire target may move or promote an automatic port only when the pointer is currently displaced from its press origin (`drag.moved(position)`). Promoting an automatic dot into a custom port and binding its links must happen in one transactional store write (`place_frame_port_and_bind`) so a single Undo reverts the promotion and its bindings together.

**Why** Once pointer travel exceeds `crossed_threshold` (4 px), release skips the short-click branch. If the user then drags back to the original dot position and releases, it lands in the move/promote branch; an automatic port had no unchanged-position deduplication, so returning to the exact starting point promoted the dot and wrote a new registry revision in place even though the dot never moved net.

**Evidence** On 2026-12-23 auto-dot promotion regression coverage verified that a drag out past threshold followed by a return to origin leaves the dot `auto` with no revision or row change, while a real edge move promotes and binds links with one `rev + 1` and one Undo step. The port and block suites passed in `r3` (Store 128, App 177, blocks 132).

## Update nested-frame tests when plain interior drag moves the frame

**Rule** When creating a nested frame programmatically in a GPUI test or native desktop driver, hold Shift on the interior drag. When testing new-box drawing near saved boxes, start the box-selection drag in blank paper space outside existing frames rather than inside an existing frame's interior. When a native scenario fails, read `result.json` and its action log before changing product code to tell a stale script coordinate apart from a real product defect.

**Why** Changing the interaction contract from "drag inside a saved box creates a child" to "plain interior drag (>= 4 px) moves the existing frame; Shift + interior drag creates a nested child" silently turned unmodified test drags inside an existing frame into frame-move gestures. The expected nested frame never appeared, so subsequent box-local buttons and selectors were missing and looked like a rendering regression.

**Evidence** On 2026-12-23 several box and `diag` scenarios failed after the move/nested semantic split until their second-box creation gestures added Shift (and box-creation coordinates avoided existing frame interiors). After aligning script and test gestures, the GPUI annotation, selection and adjustment batch (29 tests) and block batch (132 tests) passed in `r3`.

## Use physical fullscreen pixels and real DPI in native private-desktop drivers

**Rule** Compute screenshot sizes, pixel scans and mouse coordinates in the isolated private-desktop harness from the actual fullscreen client/window bounds and recorded DPI and scale factor. Never hard-code `dpi = 96` or 1920×1080 in capture or pixel-check helpers, and never change Windows display scaling to fit a harness assumption.

**Why** `DeskWindow::Mouse` injects client-area physical pixels into the non-input private desktop while GPUI converts them to logical DIP by dividing by `scale_factor`. On a 150% display (2560×1600 physical, 144 DPI, scale 1.5), a capture helper assuming 96 DPI and 1920×1080 fails its own screen or frame checks, and script coordinates computed in DIP without multiplying by scale click the wrong physical positions.

**Evidence** On 2026-12-23 earlier 1920×1080@96 assertions rejected the machine's native 2560×1600@150% (144 DPI) private desktop before scenarios ran. After switching capture and geometry math to real physical dimensions with recorded `dpi = 144` and `scale = 1.5`, all five isolated private-desktop scenarios passed at native F11 fullscreen against frozen desktop SHA `f08ec88cf99cf108b015d6fcf489021161fe2b068269222020dd818e0d48f6d9` without modifying system scaling.

## Sweep sub-DIP gap columns and assert pixel wire connectivity

**Rule** When routing from a port inside a narrow gap between two boxes, do not rely only on fixed port offsets or geometric frame bounds for ink clearance. Sweep fine offset columns (0.1 DIP steps) across the local gap and pre-filter every candidate leg before truncating scored candidates. In native scenarios, assert both port positions and actual line-pixel connectivity to the target.

**Why** A left custom port can sit only ~4.4 DIP from the neighboring frame while PDF rule ink overhangs the neighbor bounds, leaving a clean pixel channel around 3 DIP wide whose center is only ~1.1–1.7 DIP from the port. Fixed offsets starting at 1.8 DIP all clipped rule pixels and returned `Route::hidden()`. A database binding assertion and port-dot check still passed while no blue wire was painted at all. Conversely, coarse corridor candidates that cross the source frame or body text can occupy the top-120 score cutoff and crowd out valid top-margin routes.

**Evidence** On 2026-12-23 diagnostic run `inplace-bf50cc7471504b3d87e338eaef7e03c7` showed `from.x=426.442` with neighbor `right=422.01972` and every coarse vertical rail failing `ink_ok`. A 2px/DIP synthetic raster with rule overhang reproduced `at(0)=None` red before the fix (`gap-window-red`). Fine 0.1 DIP offsets plus leg pre-filtering and open-corridor scoring produced frozen build `4e9db0b5…` with planner 16/16, targeted regression 491/491 and private-desktop 5/5 including pixel BFS connectivity (`targetHits=178`).

## Re-derive private-desktop calibration from the live display

**Rule** Read the frame size, DPI, scale factor and page rectangle from the first captured frame of the isolated private desktop, and express every selector point, menu rectangle and capture size in DIP multiplied by the recorded scale. Never pin a scenario to the physical screen a previous round ran on, and never change the system display settings to satisfy a harness.

**Why** A harness that asserts one exact physical size turns a display change into a red scenario that says nothing about the product, and every later step then measures stale coordinates. Deriving geometry from the live frame keeps the same assertions meaningful at any scale, while the recorded DPI still proves the injection is in physical client pixels.

**Evidence** On 2026-12-24 the display had changed from 2560x1600 at 150 percent (144 DPI) to 1920x1080 at 96 DPI. `run.ps1 -Scenario Topbar` failed before any scenario step with `Private desk is not native 2560x1600 physical fullscreen`, and the selector table still pointed at 1.5x coordinates. After `Assert-ExpectedFrameSize` compared against the first frame instead of a literal, `Get-DeskScale`/`Get-DeskDipWidth` were added, selectors moved to a DIP table plus right-anchored offsets, and `Measure-PageGeometry` fitted the page rectangle from paper-white pixels (measured `16,64,942,1053` and 927 x 1199.65), the same four captures passed at 1920x1080 scale 1.0 in `tmp/dev/ux-round-2/desk/summary-20261223-231537.json`. A colour-only menu check was also rejected: at tolerance 8 the page white matched the overlay hex and reported 91322 false pixels, so the check became a frame-to-frame diff (9052 pixels inside the menu rect, 66 far away).

## Park focus so the keyboard is never dead

**Rule** Keep a focused handle alive at all times. When an action unmounts the focused element, move focus to a live element in the same action, and let the root focus itself once on the first paint when nothing else holds focus.

**Why** A window with no focused element delivers no key events at all, so global shortcuts, Tab traversal and Escape silently stop working until the user clicks something. The failure looks like a broken shortcut rather than a focus bug.

**Evidence** On 2026-12-24 `app::tests::symbol_search_ctrl_t_only_searches_current_file` failed with `search_open == false`; a probe showed no `heron-root` key dispatch at all and no focused handle after clicking `btn-sidebar-outline`, which unmounts the file tree that held focus. `sidebar_mode_button` now parks focus on `root_focus` for non-files modes and `HeronApp::render` focuses `root_focus` once through `boot_focus`; the full 572-test suite then passed.

## One host owns contextual commands

**Rule** Render a contextual command set in exactly one visible host. When the floating card or a docked panel can show it, the bar shows at most one entry that opens the same menu, and that entry disappears as soon as the menu appears. Never keep a second copy of the commands in a permanent row.

**Why** Two copies drift: the bar copy cannot know the state checks the card applies, so it either offers an action the product refuses or hides one the product allows, and users see the same commands twice in different states.

**Evidence** On 2026-12-23 the reading bar carried 写批注 / 改接 / 断开 beside the inline card and the inspector. After those buttons were removed, `navigator/inspector/tests/commands.rs` proved the inline card offers no 改接 for a wire that already carries content, because `choose_wire_command(replace)` refuses it with 这条线有批注、位置或证据，请先保留到原文并断开. The single `desk-actions` 操作 entry now opens the same menu through `open_selected_actions`, and the test asserts its contents match the card rule instead of a fixed list.

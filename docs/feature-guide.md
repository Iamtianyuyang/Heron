# Adding a feature

> 注：本文中部分路径指向 2026-12-25 已删除的 legacy 目录（frontend/、src-tauri/、tests/、tmp/），仅作历史记录，已改为路径文本。

> **Migration target:** Rust + GPUI + SQLite. This guide currently documents the legacy Tauri 2 + Vue 3 baseline until each path is ported. Start target work from [the migration reference](migration/rust-gpui-sqlite.md) and the Desktop rules in [code standards](code-standards.md). Do not add new legacy-only UI paths.

Start with one sentence describing an action a researcher can take and what they should see. Locate the closest existing action and its test. Identify who owns the state, what can fail, and whether any project data must change. Choose the smallest matching row below.

## Where to change code

For the reading desk and all new interface elements, start with the [visual standard](visual-system.md). Keep the [MCP tool contract](mcp.md) and its stdio client tests current when changing project formats or anchor resolution.

Before adding or moving a file, choose its owner from [Project layout and code placement](code-standards.md#project-layout-and-code-placement). Feature-only code stays under `frontend/src/features/<name>/`; shared Vue UI goes in `components/`, shared reactive state in `composables/`, pure logic and adapters in `lib/`, and top-level workbench surfaces in `panels/`. Run the placement guard after changing layers.

| Request | Start here | Keep the change focused |
| --- | --- | --- |
| Add a feature, shared widget or helper module | [Project layout and code placement](code-standards.md#project-layout-and-code-placement) and `source-placement.test.mjs`（`../frontend/tests/source-placement.test.mjs`） | Put code and tests beside their owner; do not add a new top-level layer without updating the standard and guard. |
| Adjust spacing, focus or the appearance of a region | [Design](DESIGN.md), the owning component, `styles/app.css`（`../frontend/src/styles/app.css`） and `styles/ui-v2.css`（`../frontend/src/styles/ui-v2.css`） | Use existing tokens. For connectors, keep measurements in `UnifiedWorkspace`（`../frontend/src/components/UnifiedWorkspace.vue`） and geometry in `connectorGeometry`（`../frontend/src/lib/connectorGeometry.ts`）. Check both panes after resizing, scrolling and hiding one side. |
| Add another way to open a linked implementation | `TheoryPanel.vue`（`../frontend/src/panels/TheoryPanel.vue`） → `openRegistryLink` → `openCode` | Call the existing action. Keep focus, missing-file feedback, moved snippets and project switches covered. No new command or file field is needed. |
| Display an existing run result | `ExperimentsPanel.vue`（`../frontend/src/panels/ExperimentsPanel.vue`） → `useExperiments`（`../frontend/src/composables/useExperiments.ts`） → `projectRun.ts`（`../frontend/src/lib/projectRun.ts`） | Derive display values from the selected run. Check missing data, zero, read failure, retry and a different active run. Avoid a second poller or store. |
| Share selection or loading state across panels | `useWorkspace`（`../frontend/src/composables/useWorkspace.ts`） and the [frontend architecture](architecture.md#frontend) | Keep local disclosure and hover state in the component. Scope persisted view preferences to the project on this device. Keep them out of research files. |
| Accept an AI suggestion or edit a saved association | [Links contract example](subsystems/theory-code.md#links-contract-example) | Show a draft, wait for confirmation, then use `persistFile`. Cover a conflicting edit, a late response and a reopen. Preserve evidence and undo. |
| Read or write data the current adapters cannot supply | [Subsystem index](subsystems/README.md) → [workspace dependencies](architecture.md#processes-and-dependencies) → [desktop command procedure](subsystems/desktop-shell.md#adding-a-desktop-command) | Put validation in the owning crate. Keep session checks in Rust. Extend the relevant adapter and its unavailable path. Review the generated diff before changing the UI. |

If a change needs a new field on disk, describe how old files load, what the first save writes and how to recover. Test those cases on temporary projects before updating the schema reference. Keep dependency, permission, migration and release changes explicit in the scope and review.

## Work through one change

Suppose a keyboard action should open the implementation of a confirmed link from a focused review row. This is a practice change. The example does not assign a shortcut in Heron.

1. This walkthrough was written against the removed Vue panel. The same keyboard path now lives in the GPUI review-row view under `crates/heron-gpui/src/app/`: write the failing GPUI test first, then implement the shortcut there.
2. Resolve the selected link through the existing `heron-app` action so moved and missing code is handled once. Ignore text editors, handled events and unconfirmed links.
3. Re-run the focused test with `cargo test -p heron-gpui <filter>`, then confirm keyboard focus and editing in a real GPUI window before shipping the shortcut.

For a change that **writes** a link, follow the [shared JSON example and save path](subsystems/theory-code.md#links-contract-example).

## Verify the result

Run from the repository root using the Rust toolchain pinned by `rust-toolchain.toml`, Python and Go versions used by CI. For a bug, reproduce the failure first and follow [the repair workflow](bug-fix.md).

| Change | Focused check | What a failure means |
| --- | --- | --- |
| Rust workspace dependency | `cargo metadata --no-deps --format-version 1` plus the crate boundaries in [architecture](architecture.md#processes-and-dependencies) | Inspect the reported dependency direction. Compose peer services in `heron-app` and keep reusable crates independent of the desktop shell. |
| Link read or write | `cargo test -p heron-app` (link contract tests) | Compare the returned DTO and the saved file with the same sample. Check field names and the base hash before changing expectations. |
| Project experiment event | `cargo test -p heron-app` (project run tests) | Compare the stored result with the run input. Normalize optional fields where the value is read. |

There is no frontend, Node or binding-regeneration step left: run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. For a cross-language change also run the Go and Python checks below. Review the diff for unrelated files and generated churn.

Verify visible changes in the real GPUI window: run `cargo run -p heron-gpui` with an isolated `HERON_DATA_DIR` under `tmp/dev/`, walk the changed surface, and keep the screenshots and logs. The old WebView2/Playwright scenarios went with the removed frontend and are not GPUI evidence.

In the handoff, state the user-visible result, changed modules, checks and observed failures, any untested paths and how to revert. Distinguish automated tests from real window observations. Include the viewport sizes and evidence for visible changes.

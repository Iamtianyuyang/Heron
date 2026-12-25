# Adding a feature

> **Migration target:** Rust + GPUI + SQLite. This guide currently documents the legacy Tauri 2 + Vue 3 baseline until each path is ported. Start target work from [the migration reference](migration/rust-gpui-sqlite.md) and the Desktop rules in [code standards](code-standards.md). Do not add new legacy-only UI paths.

Start with one sentence describing an action a researcher can take and what they should see. Locate the closest existing action and its test. Identify who owns the state, what can fail, and whether any project data must change. Choose the smallest matching row below.

## Where to change code

For the reading desk and all new interface elements, start with the [visual standard](visual-system.md). Keep the [MCP tool contract](mcp.md) and its stdio client tests current when changing project formats or anchor resolution.

Before adding or moving a file, choose its owner from [Project layout and code placement](code-standards.md#project-layout-and-code-placement). Feature-only code stays under `frontend/src/features/<name>/`; shared Vue UI goes in `components/`, shared reactive state in `composables/`, pure logic and adapters in `lib/`, and top-level workbench surfaces in `panels/`. Run the placement guard after changing layers.

| Request | Start here | Keep the change focused |
| --- | --- | --- |
| Add a feature, shared widget or helper module | [Project layout and code placement](code-standards.md#project-layout-and-code-placement) and [`source-placement.test.mjs`](../frontend/tests/source-placement.test.mjs) | Put code and tests beside their owner; do not add a new top-level layer without updating the standard and guard. |
| Adjust spacing, focus or the appearance of a region | [Design](DESIGN.md), the owning component, [`styles/app.css`](../frontend/src/styles/app.css) and [`styles/ui-v2.css`](../frontend/src/styles/ui-v2.css) | Use existing tokens. For connectors, keep measurements in [UnifiedWorkspace](../frontend/src/components/UnifiedWorkspace.vue) and geometry in [connectorGeometry](../frontend/src/lib/connectorGeometry.ts). Check both panes after resizing, scrolling and hiding one side. |
| Add another way to open a linked implementation | [`TheoryPanel.vue`](../frontend/src/panels/TheoryPanel.vue) → `openRegistryLink` → `openCode` | Call the existing action. Keep focus, missing-file feedback, moved snippets and project switches covered. No new command or file field is needed. |
| Display an existing run result | [`ExperimentsPanel.vue`](../frontend/src/panels/ExperimentsPanel.vue) → [`useExperiments`](../frontend/src/composables/useExperiments.ts) → [`projectRun.ts`](../frontend/src/lib/projectRun.ts) | Derive display values from the selected run. Check missing data, zero, read failure, retry and a different active run. Avoid a second poller or store. |
| Share selection or loading state across panels | [`useWorkspace`](../frontend/src/composables/useWorkspace.ts) and the [frontend architecture](architecture.md#frontend) | Keep local disclosure and hover state in the component. Scope persisted view preferences to the project on this device. Keep them out of research files. |
| Accept an AI suggestion or edit a saved association | [Links contract example](subsystems/theory-code.md#links-contract-example) | Show a draft, wait for confirmation, then use `persistFile`. Cover a conflicting edit, a late response and a reopen. Preserve evidence and undo. |
| Read or write data the current adapters cannot supply | [Subsystem index](subsystems/README.md) → [workspace dependencies](architecture.md#processes-and-dependencies) → [desktop command procedure](subsystems/desktop-shell.md#adding-a-desktop-command) | Put validation in the owning crate. Keep session checks in Rust. Extend the relevant adapter and its unavailable path. Review the generated diff before changing the UI. |

If a change needs a new field on disk, describe how old files load, what the first save writes and how to recover. Test those cases on temporary projects before updating the schema reference. Keep dependency, permission, migration and release changes explicit in the scope and review.

## Work through one change

Suppose a keyboard action should open the implementation of a confirmed link from a focused review row. This is a practice change. The example does not assign a shortcut in Heron.

1. Start with the review-row menu test in [`TheoryPanel.context.spec.ts`](../frontend/src/panels/__tests__/TheoryPanel.context.spec.ts). Trigger the key on a focusable control. Expect `navigation.openCode` to receive the file and `workspace.setActiveLine` to receive the resolved line. Assert that `saveTheoryLinks` stays untouched. Run the test before implementing the shortcut.
2. Find `定位关联代码` in [`TheoryPanel.vue`](../frontend/src/panels/TheoryPanel.vue). It calls `openRegistryLink`, which already resolves moved and missing code. Find both rows with `data-review-link-id` and handle the key where it bubbles from the control. Ignore text editors, handled events and unconfirmed links. Pass the selected link to the existing action.
3. Run `npm exec --workspace frontend -- vitest run src/panels/__tests__/TheoryPanel.context.spec.ts src/panels/__tests__/TheoryPanel.races.spec.ts`. The [race tests](../frontend/src/panels/__tests__/TheoryPanel.races.spec.ts) check that a project switch during the read prevents navigation. Before shipping a shortcut, check keyboard focus and editing in the real window.

For a change that **writes** a link, follow the [shared JSON example and save path](subsystems/theory-code.md#links-contract-example).

## Verify the result

Run from the repository root using the versions in `package.json` and the Rust toolchain used by CI. For a bug, reproduce the failure first and follow [the repair workflow](bug-fix.md).

| Change | Focused check | What a failure means |
| --- | --- | --- |
| Desktop import in a panel or new utility | `node frontend/tests/run-node-tests.mjs tests/desktop-imports.test.mjs` | Follow the reported file and line. Use `BridgeKey` or the project run adapter. Keep generated commands inside their adapters. |
| Rust workspace dependency | `cargo test -p heron-desktop --test workspace_layers` | Inspect the reported dependency direction. Compose peer services in `src-tauri` and keep reusable crates independent of Tauri. |
| Link read or write | `npm exec --workspace frontend -- vitest run src/lib/__tests__/theoryLinks.contract.spec.ts` and `cargo test -p heron-desktop --lib theory_links_wire_contract` | Compare the request, returned DTO and the saved file with the same sample. Check field names and the base hash before changing expectations. |
| Project experiment event | `npm exec --workspace frontend -- vitest run src/lib/__tests__/projectRun.contract.spec.ts` and `npm run typecheck` | Compare the generated channel input with the stored result. Normalize optional fields at the adapter. |

Run `npm run typecheck`, `npm test` and `npm run build` for frontend work. For backend work run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. For a cross-language change run both sets. Follow the [desktop procedure](subsystems/desktop-shell.md#adding-a-desktop-command) to regenerate changed bindings. Review the diff for unrelated files and generated churn.

Verify visible changes in the [isolated desktop window](../tests/e2e/README.md). On Windows, `pwsh -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/import-links.mjs` checks actual command registration, project identity, save, reload and stale-write rejection. Use `tests/e2e/experiment-runs.mjs` for the experiment panel with `HERON_PYTHON` pointing to an interpreter satisfying the example manifest. Both scenarios use disposable data.

In the handoff, state the user-visible result, changed modules, checks and observed failures, any untested paths and how to revert. Distinguish automated tests from real window observations. Include the viewport sizes and evidence for visible changes.

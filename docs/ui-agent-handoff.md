# Coding Agent panel handoff

Branch: `feature/ui-agent`, created from baseline `0dcee97` in the `frontend-vue` worktree.

This slice owns the right-side Coding Agent panel and its transcript model. It does not change App.vue, global CSS, routing, Dockview layout ownership, package manifests, lockfiles, or the backend agent protocol.

## What changed

- `frontend/src/composables/agentTranscript.ts` (new): ordered transcript model for streamed text, adapter notices, tool-call notices, permission decisions, and reported diffs; history validation and migration; prompt context builder.
- `frontend/src/composables/useAgentSession.ts`: session state now exposes `live`, `connected`, and `sendFailed`; uses the transcript model; snapshots project context before a turn; records the user's permission decision; resets connection state after settings changes.
- `frontend/src/components/AgentPanel.vue`: context bar, connection status, fixed composer, transcript, permission card, and explainable failure card.
- `frontend/src/components/agent/AgentConversation.vue`: follow-the-live-edge scrolling with a `回到底部` control; stops following when the reader scrolls away.
- `frontend/src/components/agent/AgentMessage.vue`: AI Elements-style message content with Markdown, line breaks, notices, and tool cards.
- `frontend/src/components/agent/AgentTool.vue`: AI Elements-style tool card with status, coalesced adapter events, optional parameters/output/error slots, and a read-only Monaco diff.
- `frontend/src/components/agent/AgentConfirmation.vue`: AI Elements-style permission confirmation with the adapter's real options and kinds.
- `frontend/src/components/agent/AgentPromptInput.vue`: Enter to send, Shift+Enter for a newline, IME composition guard, stop button, auto-growing input.
- `frontend/src/components/agent/AgentContextBar.vue`: inspectable project/file/selection/theory references, including a selected-code preview and the theory-not-formally-associated caveat.
- `frontend/src/components/AgentSettingsDialog.vue`: current runtime is shown read-only; copy no longer claims ACP for every runtime.
- `frontend/src/lib/markdown.ts`: shared renderer refactored into document and agent instances; the agent instance preserves line breaks.
- `frontend/src/lib/types.ts`, `frontend/src/lib/tauriBridge.ts`: map the existing `agent_runtime` field into `AppSettings`; no backend change.
- `frontend/tests/agent-ui.test.mjs` (new): unit and SSR component tests.
- `docs/architecture.md`, `docs/subsystems/agent.md`: updated behavior and verification references.

## Dependencies and AI Elements

No dependency was added and no package or lockfile was edited.

The project has no Tailwind, Reka UI, or shadcn-vue registry setup. The official shadcn-vue AI Elements components depend on those packages and on Tailwind utility classes, so copying the registry would also require global CSS and package changes outside this worktree. The panel instead follows the AI Elements composition and behavior patterns (Conversation, Message, PromptInput, Tool, Confirmation) with local Vue components and the existing Heron design tokens.

If the integration worktree wants the registry implementation instead, it must add the registry dependencies, Tailwind (or equivalent utility styling), and update the global stylesheet in the integration worktree. The transcript model and event handling in `agentTranscript.ts` can be reused unchanged.

## Backend gaps to schedule separately

The frontend must not invent data the adapter does not send:

- `heron-agent` receives ACP `ToolCall`/`ToolCallUpdate` fields, including title, kind, status, raw input, and raw output, but forwards only a generic `agent 请求执行工具调用` notice plus diff content. The UI coalesces identical notices and labels parameters/outputs as not provided. Forwarding structured tool fields would let `AgentTool` fill its existing `input`, `output`, and `error` slots.
- Native Codex, Claude, and Pi tool items are forwarded as notice strings with a tool name only.
- `PermissionBroker` reports `Selected` as `已授权权限请求` regardless of whether the selected option was an allow or reject option. The UI uses the user's selected option kind and does not repeat a contradictory grant text; the backend notice still exists in the event stream.
- ACP adapters can emit many tool-call updates for one tool call. The UI coalesces consecutive identical generic notices and exposes the event count; a backend-side call ID would allow a more precise grouping.

## Verification performed

Commands:

```bash
node --test frontend/tests/agent-ui.test.mjs
npm run typecheck
npm run build
```

The test run passed 16 of 16. `npm run typecheck` and `npm run build` passed; the build reports the pre-existing large Monaco chunk warning.

Real Tauri verification used an isolated `HERON_DATA_DIR`, a separate identifier (`dev.heron.desktop.uiagent`), Vite on port 1425, and WebView2 remote debugging on port 9225. Kimi 0.42.0 over ACP was connected by configuring `kimi.exe` with the `acp` argument through the panel's settings dialog. The test wrapper is `.tools/run-ui-agent-phase.sh` (ignored test tooling, not product code).

Evidence captured under `.impeccable/review/` (ignored artifacts in this worktree):

| Screenshot | Scenario |
| --- | --- |
| `agent-ui-unconfigured.png` | No program configured: `未连接`, composer disabled, config action |
| `agent-ui-settings.png` | Settings dialog with detected commands and runtime label |
| `agent-ui-context.png` | Expanded context with project root, file, selection preview, and theory caveat |
| `agent-ui-streaming.png` | Real Kimi ACP reply streaming into the panel |
| `agent-ui-real-reply.png` | Real message sent with Enter, streamed reply `OK`, status `已连接` |
| `agent-ui-permission-real.png` | Real Kimi permission request: `Approve once`, `Approve for this session`, `Reject` |
| `agent-ui-real-tool-clean.png` | Real `Bash` approval and `heron-tool-check` stdout; tool metadata gap labeled |
| `agent-ui-permission-fixture.png` | Test fixture permission decision (test only) |
| `agent-ui-denied-fixture.png` | Test fixture reject branch; status `已拒绝`, diff remains display-only (test only) |
| `agent-ui-approved-fixture.png` | Test fixture allow branch with diff (test only) |
| `agent-ui-connection-failed.png` | Real failure: a non-ACP executable produces `连接失败` with the backend error |
| `agent-ui-project-switch.png` | Project B has its own empty session and own root |
| `agent-ui-history-restored.png` | Project A history restored; no project B messages |
| `agent-ui-scroll.png` | Reader scrolled away during streaming; `回到底部` visible; no forced jump |
| `agent-ui-long-reply.png` | Long reply with preserved line breaks |
| `agent-ui-hidden.png`, `agent-ui-hidden-restored.png` | Panel hidden and restored with the same session |
| `agent-ui-narrow-340.png` | 340px panel width with no horizontal overflow |
| `agent-ui-final-1280.png` | Final 1280px workspace |

The fixture screenshots are explicitly test-only. The feature screenshots use the real local Kimi session; no `stub reply` text is produced by product code.

## Residual constraints

- Dockview currently constrains the agent panel to 340–380px (the shell sets 340/380). The panel content was verified at 340px and 380px. Supporting 320px requires a layout change in the ui-shell/integration worktree.
- The panel does not implement apply/report/commit, a multi-agent marketplace, or advanced runtime selection. The Apply button remains disabled with an explanation.
- Conversation history remains WebView localStorage, not a project-owned record.

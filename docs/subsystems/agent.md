# Agent

## Responsibilities

Run the user's locally configured coding agent from the desktop shell through one session interface: a single CLI invocation, an ACP session, or a Codex-native JSON session, and detect which known coding-agent CLIs are installed on the machine. Runtime behavior is selected from a data-defined registry, not per-runtime code paths. Heron supplies the working directory, prompt, cancellation, permission decisions, and model choice; the agent supplies the response.

## Boundaries

- Agent output is assistance, not proof of correctness. Heron must not present it as a verified scientific result.
- Heron does not install, log in to, or configure the agent beyond the saved program and argument template.
- Detection is best effort. It reports a known command found on disk; it does not verify the vendor's package, run the program, or treat a config folder alone as an installation.
- On Windows, detection can report an npm `.cmd` launcher. The single CLI and Codex-native modes launch `.cmd`/`.bat` through `cmd.exe`; ACP sessions reject batch launchers.
- File diffs reported through ACP are collected and displayed. They are never applied automatically.
- Codex-native sessions run with `--sandbox workspace-write`; on Windows Codex can reject shell commands under that sandbox, and file changes are not converted into diff entries yet.
- Process isolation is not presented as a security sandbox. An ACP adapter's own tools and permissions determine what it can do.
- Model choice is best effort and runtime-owned. Heron lists models only when the installed runtime exposes a catalog; otherwise the operator types a model ID, and an empty value uses the runtime default. ACP adapters must advertise a model config option before Heron can select it.

## Runtime definitions

- [`runtime_defs.rs`](../../crates/heron-agent/src/runtime_defs.rs) holds one `RuntimeDef` per runtime: id, display name, detection command, stream format, model source, ACP launch flags, and a pure launch-plan builder. The registry rejects duplicate ids.
- ACP runtimes and their required launch arguments: OpenCode `acp`, Kimi `acp`, Gemini CLI `--acp`, Qwen Code `--acp`, GitHub Copilot CLI `--acp`, Goose `acp`, Factory Droid `exec --output-format acp`, Cline `--acp`, and Cursor CLI `acp`. `launch_plan` prepends a flag the operator has not already passed, so the argument field stays empty for a normal setup. The generic `acp` entry adds nothing: the operator supplies its adapter's own ACP arguments.
- `run_session` and model discovery dispatch on those fields. ACP, native JSONL, and Codex app-server remain transport modules, but no per-runtime branch selects the parser or model catalog. Adding a runtime is a definition; a genuinely new wire format adds a parser.
- The adapter shape follows OpenDesign's `RuntimeAgentDef` contract (Apache-2.0); Heron implements the pattern in Rust and keeps its interactive permission model.

## Desktop workspace

- The Vue Coding Agent panel calls `run_project_agent` with the project root, current file path and selection range, the open theory document path (labeled as not formally associated), and an instruction to separate source-provable behavior from unverified inference. It does not send the selected code text; the Agent reads project files itself. The context bar shows the project root, file path, selection range, and theory path before a turn is sent.
- Conversation history is stored per project in WebView local storage and restored when the project is reopened. It is not a backend or project-owned record yet. The session, storage key, and prompt context are bound to the project root, so switching projects starts a new session; hiding and reopening the panel keeps the current session.
- The transcript keeps streamed text, tool-call notices, permission outcomes, and reported diffs in one ordered timeline. Consecutive identical adapter tool notices are coalesced with an event count. Text renders as Markdown with line breaks preserved; code blocks scroll horizontally. A stopped turn records `会话已停止。` and returns the panel to `已配置` instead of reporting a successful connection.
- Codex user-message items are not tool calls; only real tool items become notices.
- The header reports `未连接` when no program is configured, `已配置` before the first completed turn, `运行中` during a turn, `已连接` after a successful turn, `连接失败` with the backend error when a turn cannot start, and `需要授权` while a permission decision is pending. The composer is disabled until a program is configured.
- Adapter permission requests follow the saved permission policy: `ask` presents an explicit confirmation card with the adapter's own option names and kinds; `auto` selects the adapter's allow option; `readonly` selects its reject option or cancels. `auto` and `readonly` are explicit operator policies, not silent grants; the transcript records the policy notice. An unanswered `ask` request is denied after 120 seconds.
- Reported diffs render in a read-only Monaco diff inside the tool card; the Apply action is disabled because apply, report, and commit are not implemented.
- The current backend event contract forwards text, generic tool-call notices, diffs, and permission payloads. It does not forward ACP tool parameters, outputs, or structured success/failure status. Tool cards display the real notices and label parameters and outputs as not provided; they must not be filled with demonstration data.
- Agent settings write the runtime through `update_agent_runtime`, the program, argument template, and model through `update_settings`, and the permission policy through `update_agent_permission`. The desktop UI dispatches project conversations through `run_project_agent` so the saved runtime is honored; `run_project_agent_acp` remains the explicit ACP-only command. The runtime selector lists Codex, Codex app-server, Claude, OpenCode, Kimi, Gemini CLI, Qwen Code, GitHub Copilot CLI, Goose, Factory Droid, Cline, Cursor CLI, Pi, and `自定义 ACP` for an adapter without a registry entry. `list_local_agents` results are path suggestions only; detection does not verify runtime support. The settings dialog can scan this machine explicitly (bypassing the development-only scan gate) and test the form's program and arguments with `probe_agent` before saving; the result is shown as `连接成功` or the agent's error.
- The composer places the permission selector, model/runtime chip, and send/stop control in one footer row; the model chip opens settings. The header shows the title, runtime/model, connection status, and settings/clear/hide actions; the context bar is a compact expandable summary rather than a row of bordered chips.
- The model field reads a real catalog when one exists: Codex `debug models`, Pi `--list-models`, and the ACP session model option for OpenCode, Kimi, and a saved generic adapter. Claude has no list command, so its model is typed manually. The current ACP default is marked in the list, the composer note shows the saved model, and a late model response from a previous runtime is ignored.
- Tool logs and automated experiment output are not piped into the workspace output tab.

## Source of truth

- ACP session, permission broker, cancellation, and diff collection: [`heron-agent`](../../crates/heron-agent/src/lib.rs).
- Runtime definitions, stream/model selection, and launch plans: [`runtime_defs.rs`](../../crates/heron-agent/src/runtime_defs.rs).
- Coding Agent transcript, history migration, permission decisions, and prompt context: [`agentTranscript.ts`](../../frontend/src/composables/agentTranscript.ts).
- Coding Agent session state, events, and settings: [`useAgentSession.ts`](../../frontend/src/composables/useAgentSession.ts); panel and AI Elements-style parts: [`AgentPanel.vue`](../../frontend/src/components/AgentPanel.vue) and [`components/agent/`](../../frontend/src/components/agent).
- Unified runtime dispatch: [`session.rs`](../../crates/heron-agent/src/session.rs); Codex and Claude native streams: [`native.rs`](../../crates/heron-agent/src/native.rs).
- Batch-safe process launch: [`launch.rs`](../../crates/heron-agent/src/launch.rs).
- Local agent registry and detection: [`detect.rs`](../../crates/heron-agent/src/detect.rs).
- Command layer, working directory selection, CLI execution, output limits, and model discovery: [`commands/agent.rs`](../../src-tauri/src/commands/agent.rs).
- Saved program, arguments, and runtime: [`AppState`](../../src-tauri/src/state.rs), [Desktop shell](desktop-shell.md).

## Runtime path

1. Settings store the agent runtime (`acp`, `codex`, `codex-app-server`, `claude`, `opencode`, `kimi`, `gemini`, `qwen`, `copilot`, `goose`, `droid`, `cline`, `cursor`, or `pi`), the agent program, one argument per line, an optional model, and the permission policy (`ask`, `auto`, or `readonly`). `.cmd` and `.bat` programs are accepted for the single CLI and native modes; ACP runtimes resolve an npm `.cmd` shim to its target `.exe` when possible, and Codex app-server resolves a `.cmd` shim to `node.exe` plus its script.
2. `list_local_agents` takes `scan`: an explicit scan, a development build, or `HERON_AGENT_SCAN` enables discovery, and a release build otherwise returns an empty list until the operator asks the settings dialog to scan. Discovery checks the built-in registry against PATH, then the folders where user tools install: `~/.local/bin`, npm, pnpm, Bun, Volta, and Scoop on Windows. Claude is also found inside a VS Code, VS Code Insiders, Cursor, or Windsurf extension when no PATH command exists. Scanning runs in development builds, or when `HERON_AGENT_SCAN` is explicitly set; a release build otherwise returns an empty list and the operator supplies the executable path. Each command is resolved once, preferring `.exe` over an npm `.cmd` launcher on Windows. Results keep registry order and report id, name, command, and path. Discovery does not run the program or read its config.
3. **Usability requires a message.** `probe_agent` sends a fixed message through the selected runtime and reports text, stop reason, and error. A detected CLI, a version response, or a completed handshake is not enough to call an agent usable; only a non-empty reply counts.
4. **Model discovery:** `list_agent_models` runs Codex `debug models`, Pi `--list-models`, or creates an ACP session and reads its advertised model config option; it never sends a prompt. OpenCode, Kimi, and a saved generic adapter use the ACP path. Claude exposes no catalog and returns an empty list. A catalog failure is reported in the settings dialog and manual model entry remains available.

   **Permission policy:** `ask` presents each ACP request as a card; `auto` selects the adapter's allow option; `readonly` selects its reject option or cancels. The policy also maps to native runtimes: Codex uses a read-only sandbox for `readonly`, Claude uses `plan` for `readonly` and `acceptEdits` for `auto`, and Pi adds `--no-tools` for `readonly`; `ask` leaves native permission behavior to the runtime's own configuration.
5. A request supplies an optional plugin ID. Plugin runs use that plugin's root as the working directory; `run_project_agent` uses the configured runtime inside the open project root; `run_project_agent_acp` forces ACP; otherwise the working directory is the data directory.
6. **Single CLI:** Heron replaces `{prompt}` in the argument template, or appends the prompt when no placeholder exists, spawns the program directly, and captures stdout and stderr. On Windows, a `.cmd`/`.bat` program is run through `cmd.exe /d /e:ON /v:OFF /s /c` with each argument quoted by Heron; line breaks and NUL are refused. The timeout is 180 seconds; each stream is trimmed to its last 200,000 characters.
7. **Codex native:** Heron runs `codex exec --json --skip-git-repo-check --sandbox workspace-write -C <cwd> -`, writes the prompt to stdin, and reads JSONL events. A saved model adds `--model <id>`. `agent_message` items become text, `error` items become notices, tool-call items become one notice each, and `turn.completed` sets the stop reason. Codex streams structured events as they occur, but its `exec --json` protocol carries assistant text when a message completes, not per token. The session timeout is 300 seconds.
8. **Codex app-server:** Heron runs `codex app-server --stdio`, resolves an npm `.cmd` to `node.exe` plus the Codex script, and drives JSON-RPC: initialize, initialized, thread/start, turn/start. A saved model adds `-c model="<id>"` to the app-server command. `item/agentMessage/delta` notifications stream each token chunk as text; `turn/completed` sets the result. This is the runtime to use when per-token Codex output is required.
9. **Claude native:** Heron runs `claude -p --output-format stream-json --verbose --include-partial-messages`, writes the prompt to stdin, and reads JSONL events. A saved model adds `--model <id>`. `stream_event` text deltas become text immediately; the assistant wrapper fills any unstreamed suffix; tool-use blocks become notices; the terminal `result` frame sets the stop reason or failure. The session timeout is 300 seconds. Permission mode is left to the user's Claude arguments and configuration.
10. **OpenCode / Kimi:** Heron runs the CLI's native `acp` subcommand and speaks ACP. An npm `.cmd` shim is resolved to the `.exe` it names before launch; a shim that only runs a Node script is rejected for ACP.
11. **Pi native:** Heron runs `pi -p --mode json`, writes the prompt to stdin, and reads JSONL events. A saved model adds `--model <id>`. `message_update` text deltas stream as text; `message_end` supplies any unstreamed suffix, tool calls become notices, and `agent_settled` sets the completed or aborted result.
12. **ACP:** Heron starts the configured adapter, sends initialize, creates a session in the working directory, and sends a text prompt. When a model is saved, Heron finds the advertised model option, rejects a value that is not in its list, and sends `session/set_config_option` before the prompt; an adapter that does not advertise a model option fails the turn with a clear error. Text chunks and tool-call notices stream to the caller; ACP diff content is collected as changes. The session timeout is 300 seconds.
13. A permission request asks the user through `PermissionBroker` with a 120-second timeout. A selected option is returned to the adapter; timeout or cancellation is reported as cancelled.
14. Cancellation sets an atomic flag. The ACP client sends a cancel notification; Codex, Claude, and Pi are terminated. Only one agent session may run at a time.

## State and contracts

- `AgentRunView` reports exit code, stdout, stderr, and timed-out state for CLI runs.
- `AgentAcpView` reports text, stop reason, notices, and changes for ACP, Codex, Codex app-server, Claude, and Pi sessions.
- `AgentProbeView` reports whether a fixed-message probe succeeded, with text, stop reason, and an error string.
- `SessionOutcome` is the runtime-independent result; `run_session` dispatches ACP, Codex, Codex app-server, Claude, OpenCode, Kimi, or Pi.
- Codex, Codex app-server, Claude, and Pi file changes are not converted into diff entries yet; they are reported as tool-call notices.
- `LocalAgentView` reports id, name, command, and resolved path for a detected agent. Detection returns results in registry order; an agent installed twice is reported once, at its first directory.
- `AgentModelView` reports id, name, and whether the model is the current ACP default. Codex and Pi lists do not mark a current value; Claude returns an empty list.
- Permission decisions are explicit user choices or a saved `ask`/`auto`/`readonly` policy; a missing `ask` decision does not grant access. `auto` and `readonly` emit a policy notice so the transcript never presents an automatic decision as a user approval.
- Agent arguments, program, runtime, model, and permission policy are persisted in `config.json`; a saved path must still exist when loaded. An empty model uses the runtime default; the permission policy defaults to `ask`.
- The project session command requires an open project and runs inside its root. ACP diffs remain display-only; Heron does not write project files from the agent response.
- Batch programs are launched only through `cmd.exe` in the single CLI, Codex, Claude, and Pi modes. ACP runtimes resolve an npm shim to an executable or require a direct interpreter.
- The data and plugin roots passed to the agent are existing directories.

## Failure behavior

- An empty prompt, missing program, missing plugin registration, or missing open project fails before the agent starts.
- An ACP model that the adapter does not advertise, or a value outside its advertised list, fails before the prompt; the error names the model problem.
- An ACP `auto` policy with no allow option falls back to the user card; a `readonly` policy with no reject option cancels the request. Neither silently grants access.
- A model catalog query that fails returns the agent's error to the settings dialog; manual model entry remains available.
- A batch program with a quoted path or a line break in an argument fails before launch; an ACP batch program without an `.exe` target fails before a session starts.
- A Codex session that exits non-zero without a completed turn, times out, or reports `turn.failed` returns an error; its stderr tail is included.
- A Claude session that reports `is_error` or exits non-zero returns an error; its stderr tail is included.
- A Pi session that ends aborted or exits non-zero returns an error; its stderr tail is included.
- A failed probe returns `ok: false` with the agent's error instead of failing the command, so onboarding can show the reason and let the user retry or skip.
- Detection never fails the caller: missing or unreadable search directories are skipped, and finding no agent is an empty list.
- A second agent session is rejected while one is active.
- Cancel and timeout leave the result marked as cancelled or timed out, never as a successful response.
- An adapter that fails or disconnects produces an error with its message; no partial text is presented as complete.

## Verification

- `cargo test -p heron-agent` runs the ACP client against a fake adapter fixture, covers local agent detection with temporary directories, parses recorded Codex, Claude, and Pi JSONL fixtures, resolves an npm shim, runs a fake Claude command through the real stream path, and checks the runtime-definition registry (unique ids, stream/model source, and ACP flag insertion without duplicates).
- After changing the registry or search directories, run detection on this machine and compare it with the installed commands. Fixture tests alone do not prove real discovery.
- After changing batch launch quoting, run a real npm `.cmd` agent (for example `codex --version`) through the single CLI path on Windows and inspect the output and exit code.
- After changing a runtime, send a message through `probe_agent`. Recorded probes on this machine returned `OK`: Codex 0.169.0 (`completed`), Codex app-server 0.169.0 (`completed`, 7 streamed deltas), Claude Code 2.1.325 from the VS Code extension (`completed`, with a streamed text event), OpenCode 1.19.5 (`EndTurn`), Kimi 0.42.0 (`EndTurn`), and Pi 1.5.2 (`completed`, with a streamed text event). A PATH-installed Claude CLI was not available. On 2026-11-27 the Linux probe path returned `OK` for Kimi 0.42.0, Codex 0.169.0, and Pi 1.5.2; Claude Code 2.1.332 exceeded the 60-second probe because that environment's CLI retried an unknown model, and the error named Claude instead of Codex. Cline (`cline --acp`) and Cursor CLI (`cursor-agent acp`) follow their published ACP launch instructions but are not installed on this host; their definitions are covered by registry tests only.
- `cargo test -p heron-desktop` covers CLI execution, permission decisions, runtime dispatch, probe behavior, and command-layer behavior.
- `node --test frontend/tests/agent-ui.test.mjs` loads the Vue components through Vite SSR and covers transcript ordering, tool-notice coalescing, permission decisions (including the backend's generic grant notice after a reject), history migration, prompt context, Markdown rendering, tool cards, confirmations, context details, and prompt states.
- The Coding Agent UI was exercised in a real Tauri window with Kimi 0.42.0 over ACP: a keyboard-sent message streamed a real reply, a shell tool request produced a real permission card with `Approve once`/`Approve for this session`/`Reject`, approving once returned `heron-tool-check`, a non-ACP executable produced an explainable `连接失败`, and project switching, scroll pause, hide/restore, and 340px width were checked. The deterministic fixture adapter was used only for the reject and diff branches and is labeled as test-only in the handoff.
- On 2026-11-17 the panel was re-exercised with Codex app-server 0.169.0 (per-token deltas, reply `HERON-AGENT-E2E-OK`) and Kimi 0.42.0 over ACP (real `Bash` permission approved once, output `HERON-TOOL-OK`, a stopped turn returned to `已配置` with `会话已停止。`); per-project history, a non-ACP failure, 1440px/980px layouts, and a zero-error console audit were also checked. `useAgentSession` now has a cancellation regression test in `frontend/tests/agent-ui.test.mjs`.
- All seven runtimes were exercised from the `feature/agent-verify` worktree with the real UI and a real message each: generic ACP (Kimi 0.42.0 with an explicit `acp` argument), Codex 0.169.0 native, Codex app-server (reply streamed), Claude Code 2.1.325, OpenCode 1.19.5, Kimi 0.42.0, and Pi 1.5.2. Each returned its marker text with `已连接`; no Codex run produced a user-message tool card; the final stop check returned to `已配置` with `会话已停止。` and the console audit had 0 errors.
- After the generic ACP entry was removed from the selector, the six selectable runtimes were re-run through the Playwright CDP runner in `tests/e2e/`: Codex native, Codex app-server (streamed), Claude, OpenCode, Kimi (streamed), and Pi all returned their markers with `已连接`; the stop check returned to `已配置` with `会话已停止。`, and the console audit had 0 errors. The committed `npm run test:e2e` smoke checks the selector, reads OpenCode's real model list, selects `opencode/deepseek-v4.1-flash`, and requires a real reply.
- Model selection was exercised with the real UI on 2026-11-17: Codex returned a 100-model catalog, Kimi 160, OpenCode 225, Pi 163, and Claude returned an empty list. OpenCode and Kimi applied the selected model through ACP `session/set_config_option` and returned markers; Claude returned `HERON-MODEL-CLAUDE-OK` with a manually entered `sonnet` model. The OpenCode smoke uses `opencode/deepseek-v4.1-flash`. Codex app-server accepted the selected model but its account had reached the usage limit, and Pi's configured provider endpoint was down, so neither produced a billed reply; their argument builders and catalogs are covered by unit tests.
- Permission policies were exercised with a real Kimi ACP shell request: `auto` produced no card, selected the allow option, and returned `HERON-AUTO-PERMISSION`; `readonly` produced no card, selected the reject option, and the agent reported that the command did not run. The backend tests also cover both policies with the fake adapter, and the 320px audit reported no overflow and 0 console errors.
- Tests must not use a real signed-in agent or modify the user's live configuration; the recorded probes were run outside the suite. The UI verification used an isolated `HERON_DATA_DIR` and a separate single-instance identifier.

## Related

- [Desktop shell](desktop-shell.md)
- [Workspace project](project.md)
- [Plugins](plugins.md)
- [Memory](memory.md)

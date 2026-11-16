# Agent

## Responsibilities

Run the user's locally configured coding agent from the desktop shell in two modes: a single CLI invocation and a single ACP session. Heron supplies the working directory, prompt, cancellation, and permission decisions; the agent supplies the response.

## Boundaries

- Agent output is assistance, not proof of correctness. Heron must not present it as a verified scientific result.
- Heron does not install, log in to, or configure the agent beyond the saved program and argument template.
- File diffs reported through ACP are collected and displayed. They are never applied automatically.
- Process isolation is not presented as a security sandbox. An ACP adapter's own tools and permissions determine what it can do.

## Source of truth

- ACP session, permission broker, cancellation, and diff collection: [`heron-agent`](../../crates/heron-agent/src/lib.rs).
- Command layer, working directory selection, CLI execution, and output limits: [`commands/agent.rs`](../../src-tauri/src/commands/agent.rs).
- Saved program and arguments: [`AppState`](../../src-tauri/src/state.rs), [Desktop shell](desktop-shell.md).

## Runtime path

1. Settings store the agent program and one argument per line. A `.cmd` program is rejected; point to `node.exe` and the CLI entry script instead.
2. A request supplies an optional plugin ID. Plugin runs use that plugin's root as the working directory; `run_project_agent_acp` uses the open project root; otherwise the working directory is the data directory.
3. **Single CLI:** Heron replaces `{prompt}` in the argument template, or appends the prompt when no placeholder exists, spawns the program directly, and captures stdout and stderr. The timeout is 180 seconds; each stream is trimmed to its last 200,000 characters.
4. **ACP:** Heron starts the configured adapter, sends initialize, creates a session in the working directory, and sends a text prompt. Text chunks and tool-call notices stream to the caller; ACP diff content is collected as changes. The session timeout is 300 seconds.
5. A permission request asks the user through `PermissionBroker` with a 120-second timeout. A selected option is returned to the adapter; timeout or cancellation is reported as cancelled.
6. Cancellation sets an atomic flag. The ACP client sends a cancel notification; if the adapter does not respond within 5 seconds, the session is reported as disconnected. Only one ACP session may run at a time.

## State and contracts

- `AgentRunView` reports exit code, stdout, stderr, and timed-out state for CLI runs.
- `AgentAcpView` reports text, stop reason, notices, and changes for ACP runs.
- Permission decisions are explicit user choices; a missing or late decision does not grant access.
- Agent arguments and program are persisted in `config.json`; a saved path must still exist when loaded.
- The project ACP command requires an open project and runs inside its root. ACP diffs remain display-only; Heron does not write project files from the agent response.
- The data and plugin roots passed to the agent are existing directories.

## Failure behavior

- An empty prompt, missing program, missing plugin registration, or missing open project fails before the agent starts.
- A second ACP session is rejected while one is active.
- Cancel and timeout leave the result marked as cancelled or timed out, never as a successful response.
- An adapter that fails or disconnects produces an error with its message; no partial text is presented as complete.

## Verification

- `cargo test -p heron-agent` runs the ACP client against a fake adapter fixture.
- `cargo test -p heron-desktop` covers CLI execution, permission decisions, and command-layer behavior.
- Tests must not use a real signed-in agent or modify the user's live configuration.

## Related

- [Desktop shell](desktop-shell.md)
- [Workspace project](project.md)
- [Plugins](plugins.md)

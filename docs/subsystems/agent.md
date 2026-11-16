# Agent

## Responsibilities

Run the user's locally configured coding agent from the desktop shell in two modes: a single CLI invocation and a single ACP session, and detect which known coding-agent CLIs are installed on the machine. Heron supplies the working directory, prompt, cancellation, and permission decisions; the agent supplies the response.

## Boundaries

- Agent output is assistance, not proof of correctness. Heron must not present it as a verified scientific result.
- Heron does not install, log in to, or configure the agent beyond the saved program and argument template.
- Detection is best effort. It reports a known command found on disk; it does not verify the vendor's package, run the program, or treat a config folder alone as an installation.
- On Windows, detection can report an npm `.cmd` launcher. The single CLI mode launches `.cmd`/`.bat` through `cmd.exe`; ACP sessions reject batch launchers.
- File diffs reported through ACP are collected and displayed. They are never applied automatically.
- Process isolation is not presented as a security sandbox. An ACP adapter's own tools and permissions determine what it can do.

## Desktop workspace

- The Vue Coding Agent panel calls `run_project_agent_acp` with an explicit prompt context: project, current file, Monaco selection range/text, the open theory document (labeled as not formally associated), and an instruction to separate source-provable behavior from unverified inference.
- Conversation history is stored per project in WebView local storage and restored when the project is reopened. It is not a backend or project-owned record yet.
- Text streams into the panel. Adapter permission requests become explicit buttons. Reported diffs render in a read-only Monaco diff; the Apply action is disabled because apply, report, and commit are not implemented.
- Agent settings write the program and argument template through `update_settings`. `list_local_agents` results are path suggestions only; detection does not verify ACP support.
- Tool logs and automated experiment output are not piped into the workspace output tab.

## Source of truth

- ACP session, permission broker, cancellation, and diff collection: [`heron-agent`](../../crates/heron-agent/src/lib.rs).
- Local agent registry and detection: [`detect.rs`](../../crates/heron-agent/src/detect.rs).
- Command layer, working directory selection, CLI execution, and output limits: [`commands/agent.rs`](../../src-tauri/src/commands/agent.rs).
- Saved program and arguments: [`AppState`](../../src-tauri/src/state.rs), [Desktop shell](desktop-shell.md).

## Runtime path

1. Settings store the agent program and one argument per line. `.cmd` and `.bat` programs are accepted for single CLI runs and rejected for ACP sessions, which need an executable or interpreter.
2. `list_local_agents` checks the built-in registry against PATH, then the folders where user tools install: `~/.local/bin`, npm, pnpm, Bun, Volta, and Scoop on Windows. Each command is resolved once, preferring `.exe` over an npm `.cmd` launcher on Windows. Results keep registry order and report id, name, command, and path. Discovery does not run the program or read its config.
3. A request supplies an optional plugin ID. Plugin runs use that plugin's root as the working directory; `run_project_agent_acp` uses the open project root; otherwise the working directory is the data directory.
4. **Single CLI:** Heron replaces `{prompt}` in the argument template, or appends the prompt when no placeholder exists, spawns the program directly, and captures stdout and stderr. On Windows, a `.cmd`/`.bat` program is run through `cmd.exe /d /e:ON /v:OFF /s /c` with each argument quoted by Heron; line breaks and NUL are refused. The timeout is 180 seconds; each stream is trimmed to its last 200,000 characters.
5. **ACP:** Heron starts the configured adapter, sends initialize, creates a session in the working directory, and sends a text prompt. Text chunks and tool-call notices stream to the caller; ACP diff content is collected as changes. The session timeout is 300 seconds.
6. A permission request asks the user through `PermissionBroker` with a 120-second timeout. A selected option is returned to the adapter; timeout or cancellation is reported as cancelled.
7. Cancellation sets an atomic flag. The ACP client sends a cancel notification; if the adapter does not respond within 5 seconds, the session is reported as disconnected. Only one ACP session may run at a time.

## State and contracts

- `AgentRunView` reports exit code, stdout, stderr, and timed-out state for CLI runs.
- `AgentAcpView` reports text, stop reason, notices, and changes for ACP runs.
- `LocalAgentView` reports id, name, command, and resolved path for a detected agent. Detection returns results in registry order; an agent installed twice is reported once, at its first directory.
- Permission decisions are explicit user choices; a missing or late decision does not grant access.
- Agent arguments and program are persisted in `config.json`; a saved path must still exist when loaded.
- The project ACP command requires an open project and runs inside its root. ACP diffs remain display-only; Heron does not write project files from the agent response.
- Batch programs are launched only through `cmd.exe` in the single CLI mode. The ACP path requires a direct executable or interpreter.
- The data and plugin roots passed to the agent are existing directories.

## Failure behavior

- An empty prompt, missing program, missing plugin registration, or missing open project fails before the agent starts.
- A batch program with a quoted path or a line break in an argument fails before launch; a batch program is rejected for ACP before a session starts.
- Detection never fails the caller: missing or unreadable search directories are skipped, and finding no agent is an empty list.
- A second ACP session is rejected while one is active.
- Cancel and timeout leave the result marked as cancelled or timed out, never as a successful response.
- An adapter that fails or disconnects produces an error with its message; no partial text is presented as complete.

## Verification

- `cargo test -p heron-agent` runs the ACP client against a fake adapter fixture and covers local agent detection with temporary directories.
- After changing the registry or search directories, run detection on this machine and compare it with the installed commands. Fixture tests alone do not prove real discovery.
- After changing batch launch quoting, run a real npm `.cmd` agent (for example `codex --version`) through the single CLI path on Windows and inspect the output and exit code.
- `cargo test -p heron-desktop` covers CLI execution, permission decisions, and command-layer behavior.
- Tests must not use a real signed-in agent or modify the user's live configuration.

## Related

- [Desktop shell](desktop-shell.md)
- [Workspace project](project.md)
- [Plugins](plugins.md)

# Heron MCP stdio server (Rust migration)

`heron-mcp` is the native Rust implementation of Heron's newline-delimited JSON-RPC 2.0 MCP server for the Rust + GPUI + SQLite desktop. It is the only server: the legacy Node server that used to live in `tools/heron-mcp/`, and the Vue/Tauri desktop it paired with, have been removed from this repository. The crate had 26 passing tests (13 unit, 2 `desktop_channel`, 11 `stdio`) when that baseline was removed; those numbers are not re-verified since (see [Verification](#verification)). The GPUI Agent dock consumes `desktop.rs` for an initial pairing/approval slice.

## Run

```powershell
cargo run -p heron-mcp --offline -- --project C:\path\to\project --data-dir C:\path\to\data

# Expose revision-checked SQLite registry edits for this process.
cargo run -p heron-mcp --offline -- --project C:\path\to\project --data-dir C:\path\to\data --allow-write
```

Both directories must be absolute and already exist; the data directory must contain the registered `heron.db` workspace. Requests are limited to 1 MiB and tool results to 128 KiB. The transport implements `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/templates/list`, and `resources/read`, including `heron://design/standards`.

## Tool catalog

The default process exposes 20 tools; `--allow-write` adds two more:

- SQLite registry snapshot: `heron_registry_snapshot`, `heron_registry_region`, `heron_registry_link`.
- Legacy project compatibility: `heron_project`, `heron_search`, `heron_notes`, `heron_context`, `heron_lookup_line`, `heron_read_document`, `heron_propose_links`, `heron_prepare_draft`.
- Desktop session and approved material: `heron_identity`, `heron_pair_desktop`, `heron_library_search`, `heron_symbol_lookup`, `heron_library_result`, `heron_take_task`, `heron_submit_result`, `heron_current_selection`, `heron_current_selection_result`.
- Write mode only: `heron_registry_update_link`, `heron_registry_update_region`.

Snapshot reads open SQLite read-only. They never create a missing database, acquire `.heron.lock`, or write `theory/links.yaml`. Read-only registry tools return the same visible view as the legacy server: muted records, links on muted regions, and `.heron-ref/` targets are omitted, while code blocks and evidence entries are not exposed; hidden records behave like missing IDs. Compatibility project tools read bounded Markdown/PDF/source files with project-root containment, hidden-path, symlink/reparse-point, hard-link, size, and change-during-read checks; muted records and `.heron-ref/` sources stay hidden, and `excludeRoots` applies per lookup. Python anchors also retain the legacy whitespace-only layout fallback, while duplicate or protected quoted/multiline text is never guessed.

`heron_prepare_draft` returns an unsigned review packet when `challenge` is absent. With an explicit task challenge it returns the legacy `heron-signed-v1` payload and ECDSA signature instead.

## Write mode

`--allow-write` adds revision-checked SQLite registry edits. Every call requires an `id`, a positive `expectedRevision`, and a non-empty `patch`:

- Link fields: `note`, `review`, `muted`, `role`.
- Region fields: `label`, `summary`, `review`, `muted`, `color`.

Writes run in one SQLite transaction, reject mismatched revisions, and return the new registry revision. They never edit project files or YAML and do not take `.heron.lock`.

## Identity and desktop channel

`heron_identity` returns a `heron-peer-v1` public receipt containing an SPKI P-256 key, SHA-256 fingerprint, normalized project digest, session UUID and persistence flag. The default key is ephemeral. `HERON_MCP_SIGNING_KEY` may point to an unencrypted P-256 PEM file outside the project; relative paths, hard links, non-owner permissions on Unix and non-P-256 keys are rejected.

`heron_pair_desktop` issues a two-minute `heron-channel-v1` receipt and replaces any previous channel. The channel implements the legacy per-user temporary-directory protocol:

- Signed pairing offer verified against the project, session, key fingerprint and channel address.
- Reusable P-256 ECDH keys, HKDF-SHA256 with separate request/response labels, and AES-256-GCM frames with direction-bound additional data. Rejected ciphertext, JSON, timestamp, serial or non-`connect` first frames do not consume the exchange key or pin a client; only a fully validated `connect` commits the session keys.
- Monotonic serials, send-time skew checks, bounded regular single-link files, channel-folder identity checks (using a directory handle on Windows as well as Unix), and cleanup only of frames whose identity and contents match what this process created or accepted. Failed pairing initialization leaves foreign frames and non-empty folders untouched.
- `connect`, `heartbeat`, `disconnect`, `decline` and `share` responses; single-use library results; requested scopes for card and symbol lookups.
- Task lifecycle (`queued`, `reading`, `returned`), contiguous document-read progress by revision, result validation for candidate/review packets, and a bounded 64-entry audit buffer.

The crate also contains the native desktop side of the protocol in `desktop.rs`: `verify_receipt` and `inspect_pairing` validate the pairing receipt, project digest, key fingerprint and signed offer without writing a response; `DesktopPairing::connect` performs the ECDH handshake and sends `connect`; `DesktopChannel::poll` validates encrypted snapshots, tracks host-provided tasks and sends heartbeats; `share`, `decline` and `dispatch_job` send bounded, explicitly chosen material or task data; and `disconnect` closes the session. Frame replacement preserves channel-folder identity and rejects changed or hard-linked response/request frames.

The GPUI Agent dock in `crates/heron-gpui/src/app/mcp.rs` uses this desktop side: it validates pasted pairing JSON with `inspect_pairing`, displays the full fingerprint, session and persistent/ephemeral key state, connects with `DesktopChannel::connect`, polls and sends heartbeats, deduplicates up to 200 audit entries, reviews local keyword/related card candidates from confirmed unmuted SQLite regions, shares at most eight selected cards within 64 KiB or declines per request, and disconnects. `semantic` requests currently use local keyword matching only. Directory grants, semantic-processing grants, dictionary/symbol definitions, task dispatch/approval and signed-draft/write flows are not yet implemented.

Library requests never fall back to plaintext or open paths supplied by project content. Pending, declined, expired and unknown results return the same generic error.

## Verification

```powershell
cargo fmt -p heron-mcp -- --check
cargo clippy -p heron-mcp --all-targets --offline -- -D warnings
cargo test -p heron-mcp --offline -- --test-threads=1
```

The suite covers SQLite snapshots and revision conflicts, project containment and encoding boundaries, PDF extraction, write gating, pairing/handshake audit and approvals, task progress, signed drafts, persistent signing-key safety, cleanup safety, receipt/offer/tamper rejection and desktop approval/task flows.

The old-versus-new channel comparison is gone: `tests/legacy_channel_driver.mjs` imported the legacy `frontend/src/lib/mcpChannel.ts` and `mcpGrants.ts` verbatim and drove a real native MCP process, and both the driver and the TypeScript reference implementation were removed with the legacy frontend. The Rust interoperability test that spawned that driver has no reference implementation left to compare against.

## Remaining gaps

- The GPUI Agent dock hosts an initial pairing, connection, heartbeat, audit and per-request card share/decline flow, but directory and semantic-processing grants, dictionary/symbol definitions, task dispatch/approval UI, signed-draft/write flows and real-window MCP E2E are still missing. Full desktop-to-MCP transaction parity and old-versus-new visible comparison are therefore not established; `mcp.compatibility` remains partial.
- Shared SQLite writes are verified against the same database from the desktop-storage boundary, not through a running GPUI application process.
- The legacy Node server is gone with the legacy frontend; the [MCP user guide](../../docs/mcp.md) documents this native server and the workflows that are still unported.

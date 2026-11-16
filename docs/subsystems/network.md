# Network

## Responsibilities

Search the Skills and MCP markets and manage a local skill library through a Go sidecar. The Rust bridge owns the subprocess and JSON-lines transport; the Go service owns HTTP requests, archive extraction, and the library record.

## Boundaries

- The sidecar is the only component here that contacts the network. The Tauri command layer and the rest of the backend stay offline for these operations.
- The sidecar does not install or enable MCP servers, and project-level enablement is not implemented.
- The sidecar does not handle user credentials. Requests go to public market endpoints; GitHub archives are fetched at explicit commits.
- The Go service is not a general HTTP proxy. Its methods are limited to the protocol below.

## Source of truth

- Rust process bridge and JSON-lines client: [`NetworkService`](../../crates/heron-network/src/lib.rs).
- Sidecar build and bundling: [`build.rs`](../../src-tauri/build.rs), [`tauri.conf.json`](../../src-tauri/tauri.conf.json).
- Tauri commands and lazy service ownership: [`commands/mod.rs`](../../src-tauri/src/commands/mod.rs), [`AppState`](../../src-tauri/src/state.rs).
- Go protocol, search, and library: [`main.go`](../../services/heron-network/main.go), [`library.go`](../../services/heron-network/library.go).

## Build and runtime path

1. The Tauri build script runs `go build` in `services/heron-network` and writes `.tools/heron-network.exe`. Go must be on PATH.
2. A release bundle includes that executable as a resource; a debug build uses the `.tools` path directly.
3. The first network command starts `NetworkService` lazily with `HERON_LIBRARY_ROOT` set to `<data>/library`. The process is kept in `AppState` behind a mutex and killed and waited for on drop.
4. Rust sends one JSON object per line with an `id` and receives one JSON response with the same `id`, either a `result` or an `error`. Responses are limited to 8 MiB per line.
5. A protocol or service error drops the service handle so the next command starts a fresh sidecar.

## Protocol

- `skills.search` queries the Skills market.
- `mcp.search` queries the MCP registry.
- `library.list` reads the local library record.
- `library.installSkill` installs a GitHub skill at a full 40-character commit.

## Library state

- The library record is `library.json` under the library root. Installed skills live under `skills/<directory>/`.
- A skill directory is the SHA-256 of repository, skill path, and commit joined by NUL bytes, so each repository/path/commit combination is separate.
- Installation fetches a GitHub archive at the requested commit, validates the repository and safe skill path, checks traversal and entry types, enforces archive limits (64 MiB compressed response, 128 MiB decompressed stream, 32 MiB selected files, 10,000 entries), stages extraction, and renames it into place.
- A duplicate installation returns the existing record. If saving the library record fails, the installed directory is moved back to staging; a failed rollback reports the remaining directory.
- `library.json` is written to a temporary file and renamed into place.

## Failure behavior

- Unknown methods, invalid JSON, missing library root, non-40-character commits, unsafe paths, oversized archives, and upstream HTTP errors become protocol errors.
- A service start failure or invalid response is surfaced to the command; the handle is reset rather than reused.
- Network failures do not change plugin execution, storage, or agent behavior; those subsystems do not depend on the sidecar.

## Verification

- From `services/heron-network`: `gofmt -l .`, `go vet ./...`, and `go test ./...`; use `go test -race ./...` for concurrency changes.
- Go tests use local archives and test servers; they do not contact GitHub or public markets.
- The Rust bridge has no live-network test; behavior is checked through protocol construction and workspace compilation.

## Related

- [Desktop shell](desktop-shell.md)
- [Code standards](../code-standards.md)

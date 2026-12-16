# Network

## Responsibilities

Search the Skills and MCP markets, manage a local skill library and retrieve public research resources through a Go sidecar. The Rust bridge owns the subprocess and JSON-lines transport; the Go service owns HTTP requests, archive extraction, and the library record.

## Boundaries

- The sidecar is the only component here that contacts the network. The Tauri command layer and the rest of the backend stay offline for these operations.
- The sidecar does not install or enable MCP servers, and project-level enablement is not implemented.
- Market requests use public endpoints. GitHub skill archives are fetched at explicit commits. External embeddings and individually confirmed Zotero changes have their own narrowly scoped operations below.
- `research.lookup` accepts a numeric arXiv identifier (optionally versioned), `github:owner/repo`, `find:keywords` or `source:owner/repo@sha`. It uses fixed HTTPS origins with redirects disabled. No arbitrary URL or destination path is accepted. Public GitHub search sends the explicitly entered keywords and returns up to eight repositories.
- Local requests use fixed loopback addresses without a proxy, cookie jar or redirects. The lightweight metadata path `zotero:keywords` returns up to 20 top-level personal items. The separate `zotero.read` RPC reads one selected personal or numeric group library. It supports paged titles, child notes, PDF attachments and annotation quotations or comments. Heron never opens Zotero's database. HTTP 403 preserves settings and leaves JSON import available. See the [local API](https://www.zotero.org/support/dev/web_api/v3/local_api).
- The `zotero.change` RPC supports only appending tags, creating a child note, editing a plain note or replacing a comment on a selected annotation. The [Go implementation](../../services/heron-network/zotero_changes.go) verifies item type, parent membership, current text and version. A native confirmation precedes each request. Zotero 10+ must provide a database ID and grant a fresh local key. The key stays within the current sidecar call. Each PATCH requires the item version. New notes require the library revision from the preview. A conflict or ambiguous response stops the operation without retry. See [conditional writes](https://www.zotero.org/support/dev/web_api/v3/write_requests). No deletion, file upload, automatic account sync or external HTTP fallback is supported.
- `local-models` reads [Ollama tags](https://docs.ollama.com/api/tags) from 127.0.0.1:11434. `local-ai:` supports capability checks, [local embeddings](https://docs.ollama.com/api/embed), bounded [text generation](https://docs.ollama.com/api/generate) and structured relevance scores. Model name, digest, declared capabilities and remote flags are checked before each batch. No redirects or model installs. Only use a trusted local service. A loopback address cannot guarantee how an independently managed service handles inputs. The existing `rank:` route returns cosine scores only.
- The optional `research.embeddings` request is separate from `research.lookup`. The native picker checks a single-key file outside projects and libraries and holds its path and digest in memory for the active project session. After acquiring the sidecar lock, native code checks the session, project and exact credential again. Neither the key nor its path is returned to the renderer. The sidecar allows one POST to the [OpenAI embeddings endpoint](https://developers.openai.com/api/docs/guides/embeddings) using `text-embedding-3-small`. Each request contains up to nine strings of at most 6,400 UTF-8 bytes each. There is no caller-supplied host, redirect, automatic retry or error-body propagation. Responses must match the requested model, indices and vector dimensions. Tests use a replacement HTTP transport and a synthetic credential.
- The [model settings](../../frontend/src/composables/useAiCenter.ts) enforce the user's explicit processing decision. The [ranker](../../frontend/src/lib/knowledgeIndex.ts) rechecks the authorized set for every request. The optional local index retains up to 4 MiB of binary vector data per project, library and model before base64 conversion. No client-side code has general network access.
- arXiv reads a single response stream in 768 KiB chunks. Start at offset zero, follow the exact returned byte offset and stop at `done`. The response includes base64 data and a total byte count (-1 for an unknown length). The 64 MiB input cap, ten-minute overall stream timeout and existing 120-second per-request IPC timeout apply. Starting a new download replaces the previous stream. The library saves only a complete PDF parsed locally.
- GitHub preview loads public metadata, up to 30 commits, branches and tags, a directory listing and at most 8,000 bytes of the README. Optional details can be unavailable. `github-page:` requests an additional page on demand using [GitHub pagination](https://docs.github.com/en/rest/using-the-rest-api/using-pagination-in-the-rest-api). A repeated ref with a different SHA requires a fresh preview.
- Manual checks use `github-tip:` for the saved branch or default branch and `github-diff:` for two full SHAs. Verify the returned base and flag [comparisons](https://docs.github.com/en/rest/commits/commits#compare-two-commits) of 300 files as potentially incomplete. Send no user documents, credentials or disk paths. Only counts, filenames and change types are returned, without patches. An unavailable result never implies the versions agree.
- A separate user action imports a public source snapshot. The Go sidecar accepts only a 40-character commit, checks the codeload archive prefix and any PAX commit comment, rejects links and unsafe paths, and filters out hidden files, large files and binary data. Limits are 32 MiB downloaded, 128 MiB decompressed, 10,000 entries, 2 MiB per text file, 16 MiB selected and 32 MiB encoded before chunk transport. Source downloads and arXiv share one stream. A new stream replaces the old one.
- The desktop command `import_source_commit` reads that stream itself, verifies the declared repository, commit and chunk boundaries and checks the selected project again under the transition lock. Heron Store validates paths and case collisions before creating a fresh `code/owner--repo-<sha12>` directory. No checkout, binary assets, Git history, dependency installation or script execution. SHA-256 fingerprints of the approved bytes are computed before writing. Batch items are independent. A failed disk write can leave a partial directory and must be inspected before retry.
- The Go service is not a general HTTP proxy. Its methods are limited to the protocol below.

## Source of truth

- Rust process bridge and JSON-lines client: [`NetworkService`](../../crates/heron-network/src/lib.rs).
- Sidecar naming and path resolution: [`sidecar.rs`](../../src-tauri/src/sidecar.rs).
- Sidecar build and bundling: [`build.rs`](../../src-tauri/build.rs), [`tauri.conf.json`](../../src-tauri/tauri.conf.json), [`tauri.windows.conf.json`](../../src-tauri/tauri.windows.conf.json), [`tauri.linux.conf.json`](../../src-tauri/tauri.linux.conf.json).
- Tauri commands and lazy service ownership: [`commands/mod.rs`](../../src-tauri/src/commands/mod.rs), [`AppState`](../../src-tauri/src/state.rs).
- Go protocol, search, and library: [`main.go`](../../services/heron-network/main.go), [`library.go`](../../services/heron-network/library.go).

## Build and runtime path

1. The Tauri build script names the sidecar after the target OS (`heron-network.exe` on Windows, `heron-network` elsewhere), runs `go build` in `services/heron-network`, and writes it under `.tools/`. Go must be on PATH.
2. The platform config ships that file into the bundle: `tauri.windows.conf.json` maps `../.tools/heron-network.exe` to `heron-network.exe`, and `tauri.linux.conf.json` maps `../.tools/heron-network` to `heron-network`. A debug build uses the `.tools` path directly; a release bundle uses the Tauri resource directory.
3. Sidecar names and paths come from `src-tauri/src/sidecar.rs`, which is unit-tested for Windows, Linux, and macOS naming. Do not hardcode `heron-network.exe` outside that module and the platform configs.
4. A bundle for another platform must be built on that platform (Windows installers on Windows, deb/AppImage in Linux such as WSL), so `.tools/heron-network` holds a Linux executable. The Go sources themselves are platform-independent.
5. The first network command starts `NetworkService` lazily with `HERON_LIBRARY_ROOT` set to `<data>/library`. The process is kept in `AppState` behind a mutex and killed and waited for on drop.
6. Rust sends one JSON object per line with an `id` and receives one JSON response with the same `id`, either a `result` or an `error`. Responses are limited to 8 MiB per line, and the client waits at most 120 s for one response before killing the sidecar and reporting a timeout; a reader still blocked on a pipe held by a descendant process is abandoned after a 2 s grace.
7. A protocol or service error drops the service handle so the next command starts a fresh sidecar.

## Protocol

- `skills.search` queries the Skills market.
- `mcp.search` queries the MCP registry.
- `library.list` reads the local library record.
- `library.installSkill` installs a GitHub skill at a full 40-character commit.
- A request line is limited to 1 MiB of content. An over-limit line gets one `invalid request: line exceeds 1048576 bytes` response and the sidecar keeps serving later lines instead of exiting.

## Library state

- The library record is `library.json` under the library root. Installed skills live under `skills/<directory>/`.
- A skill directory is the SHA-256 of repository, skill path, and commit joined by NUL bytes, so each repository/path/commit combination is separate.
- Installation fetches a GitHub archive at the requested commit, validates the repository and safe skill path, checks traversal and entry types, enforces archive limits (64 MiB compressed response, 128 MiB decompressed stream, 32 MiB selected files, 10,000 entries), stages extraction, and renames it into place.
- A duplicate installation returns the existing record. If saving the library record fails, the installed directory is moved back to staging; a failed rollback reports the remaining directory.
- `library.json` is written to a temporary file and renamed into place. It is read through a 4 MiB cap; an over-limit record fails with a `library state is too large` error instead of being allocated whole.

## Failure behavior

- Unknown methods, invalid JSON, missing library root, non-40-character commits, unsafe paths, oversized archives, and upstream HTTP errors become protocol errors.
- A service start failure or invalid response is surfaced to the command; the handle is reset rather than reused.
- Network failures do not change plugin execution, storage, or agent behavior; those subsystems do not depend on the sidecar.

## Verification

- From `services/heron-network`: `gofmt -l .`, `go vet ./...`, and `go test ./...`; use `go test -race ./...` for concurrency changes.
- Go tests use local archives and test servers; they do not contact GitHub or public markets.
- The Rust bridge has no live-network test; it is checked through protocol construction, fake-child response and timeout tests, and workspace compilation.

## Related

- [Desktop shell](desktop-shell.md)
- [Code standards](../code-standards.md)

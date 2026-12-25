# Bug-fix workflow

Use this sequence for broken behavior in any backend area. It connects the bug report, the affected subsystem reference, the regression test, and the verification record.

## 1. Report

The reporter uses the [bug report template](../.github/ISSUE_TEMPLATE/bug_report.yml). A useful report names the version and commit, the affected surface, the operating system and setup, the exact steps, the actual and expected results, and the relevant logs. Secrets and private paths are removed before the report is filed.

## 2. Triage and reproduce

- Read [AGENTS.md](../AGENTS.md), the affected [subsystem reference](subsystems/README.md), and [LESSONS.md](../LESSONS.md).
- Reproduce the reporter's exact case with the same entry point, inputs, and environment. Do not substitute a similar fixture.
- Trace the affected runtime path from the command or trigger to the stored result or visible artifact. Identify whether the fault is code, data, environment, or documentation.
- Check whether the relevant test is already failing on the current revision. A red test on the main branch is a bug now, not a baseline.
- Decide the scope before editing. Destructive changes, deleted evidence, and changes outside the reported behavior need explicit user confirmation.

## 3. Add a failing regression test

- Write the smallest test that expresses the broken behavior. Confirm it fails before the fix and that the failure names the behavior.
- Keep the test close to the implementation it covers and use the existing test framework.
- Use temporary directories and isolated `HERON_DATA_DIR` / `HERON_PLUGINS_DIR` roots. Do not contact live services or modify the user's real configuration.
- If the surface cannot be tested because it is missing (for example, the frontend has not been rebuilt), do not invent a passing test. Report the blocker and verify what can be verified.

## 4. Fix the cause

- Fix the root cause, not only the reported call site. Search for the same pattern in sibling commands, plugins, agents, and failure paths.
- Keep the change to the reported goal. Put unrelated refactors, formatting, and cleanup in separate changes.
- Update the affected subsystem reference when a responsibility, interface, state transition, runtime path, compatibility rule, or failure behavior changes.
- Update the [plugin protocol](plugin-spec.md) when the manifest or Runner contract changes.
- Do not weaken assertions, skip tests, or add fallbacks that hide the failure.

## 5. Verify

Run the checks that match the changed code:

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

For the Go sidecar:

```bash
cd services/heron-network
gofmt -l .
go vet ./...
go test ./...
```

For the Python example:

```bash
cd examples/ddpm-2d
python -m unittest discover -s code/tests
```

For a run, plugin, agent, or network bug, also use the real entry point and inspect the produced artifact, log, or run record. Unit tests alone do not establish visible behavior. Report exactly what ran, against which revision or working tree, and what could not run.

## 6. Commit and describe

- One commit has one goal. The title names the affected area and the user-visible behavior.
- The body records the reproduction, the root cause, the verification commands and results, and any documentation updated.
- Credit a reporter's patch or fixture when one is used.
- If a documentation-only change accompanies a behavior fix, keep it in the same commit when it describes that fix; unrelated documentation goes separately.

## 7. Learn from it

- If the fix reveals a repeatable mistake, add a rule, why, and evidence to [LESSONS.md](../LESSONS.md).
- When the same lesson appears in three separate fixes, move it into [code standards](code-standards.md).
- Re-check the subsystem reference and its source links after the fix.

## Current constraints

- The default branch has no required PR review gate. Check its effective branch rules instead of assuming that CI blocks merges. Do not merge a change that widens write, process, or network permissions without negative tests for the boundary it changes. Review new workflows, build scripts, and dependency sources before running candidate code; use disposable state without credentials.
- CI runs backend, frontend, and example checks; it does not build an installer or run the real-window scenarios in `tests/e2e`（`../tests/e2e/README.md`）. The default desktop smoke command runs only the Agent smoke scenario; run the scenario for the changed behavior explicitly.

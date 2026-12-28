# Changelog

Heron uses `0.0.<build>` versions. Download the current Windows ZIP and previous builds from [GitHub Releases](https://github.com/Iamtianyuyang/Heron/releases).

## 0.0.66 — 2026-12-29

- Review symbol pairs proposed by a connected MCP client. Accept a step and its numbered links together, add pairs to an existing link, or keep the step alone. One undo reverses the group.
- Follow the updated FlashAttention walkthrough from a formula to the Triton implementation. Try the Stable Softmax manuscript to edit LaTeX alongside the PDF and code.
- Ship the Windows x64 desktop and local MCP server together. Both now use the workspace version. Update both executables when upgrading from the 0.0.65 preview.
- Update the two locked zbus dependency lines to 5.19.1 and 6.9.0.

## 0.0.65 — 2026-12-03

- Save a code-menu theory link against the registry hash it was opened with,
  instead of the panel's latest hash. A menu left open while `theory/links.yaml`
  changed outside Heron is now rejected by the backend comparison instead of
  overwriting the newer regions and links; the panel refreshes and announces
  that the data changed so the user can reopen the menu.
- Recheck the project root and the active code file after the asynchronous
  code-anchor lookup, so a project or file switch cannot attach a link from the
  previous selection. Saving after a project switch stops with an explicit
  notice rather than writing into the new project.
- Keep the registry conflict visible in the theory footer: the message wraps
  onto its own row in narrow panes and is announced as an alert, instead of
  being squeezed into a vertical one-character column.
- Keep the current theory or experiment document when an older read finishes
  late. Each document channel now owns a request token and commits file, binary,
  error, and loading state only for the newest request in the same project and
  path; switching or closing a project discards pending document reads without
  disturbing source reads. Regression tests cover out-of-order Markdown, PDF,
  and experiment reads, project switches, and close.
- Add frontend regression tests for the stale hash, the project switch and the
  conflict refresh, and a real-window scenario (`tests/e2e/issue9-registry-race.mjs`)
  that appends a region outside Heron while the menu is open, links the selected
  region, and verifies the outside region survives with no link written. The
  scenario passed at 1440 and 960 CSS pixels in an isolated window on the Vite
  development build. Windows NSIS/MSI and Linux deb/AppImage packages were
  built from this commit; the Windows installers report version 0.0.65, and the
  AppImage and the deb payload started on Ubuntu 24.04 with the Chinese
  interface rendered correctly. The AppImage was also exercised by hand for the
  stale-registry rejection, and the deb payload for the late-document-read case
  with a 3-second file-open delay, keeping the newly selected document.
- 0.0.64 installers remain available under `dist/releases/0.0.64/`.

## 0.0.64 — 2026-12-02

- Apply one Agent file proposal only after the user clicks 「应用修改」 on its
  Diff. The backend holds the project transition lock, matches the displayed
  root, rejects escapes, dot-prefixed components, `.heron*`, `.heron.lock` and
  `project.yaml` aliases, caps files at 2 MiB, and refuses to overwrite a file
  that changed since the proposal was read. New files are published without
  replacing a concurrently created target; replacement re-reads the target
  immediately before publishing and aborts on a mismatch.
- Keep apply state per file: one request per click, failures keep the Diff and
  a retry, applied proposals become read-only with an open-file action, and a
  write that succeeds just before a project switch is reported as a refresh
  warning rather than a failed write. Reuse the Monaco diff models across
  proposal cards so a new-file card cannot inherit a previous card's red line.
- Add backend, frontend, and Node regression tests, and exercise a real ACP
  fixture end to end with the Windows release build in an isolated window: an
  existing file applied exact bytes, a new file appeared in the tree and editor
  without the inherited line, and an external edit produced a conflict that left
  the disk unchanged. The Windows NSIS installer was installed in isolation and
  reports version 0.0.64 with its `heron-network.exe` sidecar; the Linux deb and
  AppImage were extracted and launched with the Chinese interface. Linux ACP
  application remains unverified in this release.
- 0.0.63 installers remain available under `dist/releases/0.0.63/`.

## 0.0.63 — 2026-12-01

- Preserve a saved ACP reasoning value when Agent settings are reopened. The
  value for the advertised option now takes precedence over the temporary
  discovery session's current value; the discovery default is used only when no
  saved value exists, and the saved value is validated against the new options.
- Keep saved ACP options through a failed or empty catalog and block saving
  until discovery succeeds, instead of overwriting them with an empty config.
  Failed runtime settings reads keep the previous values and expose a retry.
- Ignore stale runtime settings responses so a late result from another runtime
  cannot replace the current dialog state.
- Add regression coverage for rediscovery, failed reads, compatible model
  changes, and the real settings dialog. The Windows debug window was exercised
  with a fake ACP agent: a saved `high` value survived discovery and model
  changes, and a failed discovery kept saving disabled until retry.
- Build and verify the Windows and Linux installers. The Windows verifier build
  ran a DDPM experiment from the selected code menu, while the installed deb and
  extracted AppImage each completed a 20-step experiment with four artifacts.
  MSI elevation and AppImage FUSE mounting remain unverified.

## 0.0.62 — 2026-12-01

- Add bidirectional selection menus. A code selection exposes copy, copy with
  project-relative location, navigation/editing for an existing link, a manual
  or automatically matched theory region, AI comparison, and Agent handoff.
  A theory selection exposes copy, open/edit its code link, create a region,
  link code, AI comparison, and Agent handoff. Empty code selections keep
  Monaco's native menu; `Shift+F10` and the menu key use the custom menu.
- Freeze the code-selection snapshot while a theory region picker is open, and
  revalidate root, file, selection, and links before saving; a changed selection
  is rejected instead of linking the wrong code.
- Keep the theory registry save root-scoped so a stale panel cannot claim a
  save intended for another project.
- Fix the selection candidate panel and notice background to use the defined
  canvas token instead of an undefined panel token, so content behind them no
  longer shows through.
- Add real Windows acceptance and `docs/images/selection-context-menu.png` /
  `docs/images/theory-selection-menu.png` to the README.
- Verify the 0.0.62 packages: Windows NSIS installed with the sidecar, and a
  same-commit build differing only in application identifier showed the real
  code-selection menu and copied `code/ddpm.py:L8-L8` plus the selected code.
  The Linux deb completed `project-1796152505841-2445` with validation passed
  and four artifacts; the extracted AppImage opened DDPM. MSI elevation,
  AppImage FUSE mounting, and an experiment inside the AppImage remain
  unverified.

## 0.0.61 — 2026-12-01

- Constrain AI partition drafts to the scope captured when the request was sent.
  A selected chapter keeps its own boundary anchors and snapshot, so a draft
  cannot silently move into an identical chapter elsewhere in the document.
- Preserve duplicate-chapter identity across re-renders and mark changed or
  ambiguous text for review instead of guessing a new location.
- Add regression coverage for repeated passages, boundary-ended selections, and
  edited duplicate text; the duplicate-chapter scenario was exercised in a real
  desktop window.
- Verify the 0.0.61 packages: the installed deb completed
  `project-1796144922774-6665` and the extracted AppImage completed
  `project-1796145035421-7147`; both passed validation and recorded four
  artifacts. Windows NSIS/MSI were built and payload-checked; MSI elevation
  and AppImage FUSE mounting remain unverified.

## 0.0.60 — 2026-12-01

- Make long and structured experiment metrics readable: a metric whose value is
  long or JSON-shaped takes a full-width row and wraps instead of overlapping
  its neighbors.
- Clear the previous file's “已复制代码位置” notice as soon as the selected
  project or file changes, including while a slow new file is still loading.
  Same-file refreshes keep the notice, and stale asynchronous results remain
  guarded.
- Correct the start-screen note to describe the actual behavior: source opens
  read-only, run records live in the application data directory, and theory
  links live in the project's `theory/links.yaml`.
- Correct the README's workspace split claim; the two modes default to
  55/45 and 45/55 rather than 65/35.
- Verify the packaged 0.0.60 build: NSIS installed with the bundled sidecar;
  the same-commit verifier build opened DDPM, copied
  `code/ddpm.py:L6-L6`, and ran the experiment successfully. The deb and
  extracted AppImage also opened DDPM and ran the experiment. MSI elevation
  and AppImage FUSE mounting remain unverified.

## 0.0.59 — 2026-12-01

- Add 复制代码位置 to the read-only code editor's context menu. It copies a
  project-relative range such as `code/ddpm.py:L3-L5`; an empty selection uses
  the cursor line, a reversed selection is normalized, and a trailing
  column-one line is excluded.
- Guard the action across project and file switches: it is disabled while a
  project, tree, or file is loading, and a request generation prevents a late
  clipboard write from an old workspace.
- Document the action and the current WebView2 limitation: Monaco's native Copy
  menu item does not write the selection to the system clipboard; Ctrl+C and
  复制代码位置 remain available.
- Verify the action in a real Windows WebView2 window with the matching debug
  backend: the menu copies `code/ddpm.py:L1-L1` to the system clipboard, and
  Shift+F10 opens the same action.
- Verify the packaged 0.0.59 build: the NSIS installer was silently installed
  and its sidecar inspected; because other running instances owned the
  single-instance lock, the UI run used an otherwise identical verifier build
  with a different identifier and completed a validated 20-step DDPM experiment.
  Linux deb and AppImage launched under Xvfb with CJK fonts and copied
  `code/ddpm.py:L6-L6`; the AppImage also completed a validated 20-step run.
  The MSI was built and payload-checked, but elevated installation was not
  exercised.

## 0.0.58 — 2026-12-01

- Merge the project experiment runner with the agent and theory updates made on
  the main line: per-runtime model and reasoning capabilities, validated runtime
  settings, clearer memory status rows, a dual-pane theory layout with connector
  lines and a stable split hint, whole-region KaTeX highlighting, and an
  explicit AI partition scope.
- Include the AppImage Python environment fix and the packaged experiment
  verification from 0.0.55.
- Rebuild and verify the 0.0.58 Windows NSIS, Linux deb, and Linux AppImage
  packages against the merged source; all three open the DDPM example and run a
  validated experiment.

## 0.0.55 — 2026-12-01

- Strip the `PYTHONHOME`/`PYTHONPATH` values injected by the AppImage runtime
  before starting a project runner, so the configured system Python can import
  NumPy and Matplotlib inside the AppImage.
- Verify real DDPM experiment runs in the packaged Windows NSIS, Linux deb, and
  Linux AppImage builds, including success, validation, artifacts, and
  cancellation where applicable.

## 0.0.54 — 2026-12-01

- Run project experiments declared by `experiments/experiment.yaml` from the
  Experiments surface: validated parameters, content-addressed inputs,
  project-scoped history, bounded logs, validation, metrics, and hashed
  artifacts.
- Enforce one active project run and refuse project switch or close until
  process cleanup is confirmed. Keep recovery markers outside the project so a
  deleted or read-only project root can still be recovered.
- Contain runner descendants with Windows Job Objects and Linux user systemd
  scopes; cancellation, timeout, and parent exit wait for the tree to disappear.
  An unconfirmed cleanup fails closed and keeps the project blocked.
- Fix project-run duration display to convert milliseconds to seconds.
- Add the DDPM example manifest and Runner, and document project-run behavior,
  ownership, recovery, and platform boundaries.
- Verify real DDPM runs in packaged/development Windows and Linux desktops,
  including cancellation with no surviving runner processes.

## 0.0.53 — 2026-12-01

- Refine workspace proportions and panel chrome: a 32px primary toolbar/header
  height, 20px source chips, and at least 11px secondary labels, counts, and
  Agent context text.
- Remove the duplicate Agent title inside the Agent panel; the dock tab carries
  the panel name and the internal header shows only runtime state and controls.
- Keep project layouts under collision-free encoded keys, preserve legacy data
  during migration, and make layout reset a tombstone that neither resurrects
  old layout nor deletes a colliding project's data.
- Keep the theory path row's primary actions visible at 1440 and 960; move
  directory, find, AI partition, create-region, undo, and redo into a
  keyboard-accessible 更多 menu without losing disabled reasons or shortcuts.
- Document the known limitation that manual sidebar drags below the responsive
  breakpoint are not persisted across close and reopen.

## 0.0.52 — 2026-12-01

- Add right-click menus to project files and folders, theory selections, and
  association rows. Menus are keyboard reachable with `Shift+F10` or the menu
  key, keep selection and focus, and clamp to the viewport.
- Guard code-anchor navigation and AI partition work against project switches,
  stale link views, and late async responses; keep stale links in review instead
  of acting on wrong files.
- Package the local network sidecar per target platform, with separate Windows
  and Linux Tauri resources. 0.0.52 ships Windows NSIS/MSI and Linux deb/AppImage
  installers; NSIS, deb, and AppImage were installed or launched with the bundled
  sidecar on their target platforms.
- Run TypeScript Node tests through the standard `npm test` script and keep the
  experiment submission test deterministic.
- Refresh README screenshots, product status, architecture, and subsystem notes.

## 0.0.51

- Summarize AI partition replies in the agent panel and keep the experiment
  submission test deterministic.

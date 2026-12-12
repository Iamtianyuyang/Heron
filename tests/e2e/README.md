# End-to-end checks

Frontend UI changes are verified in the real Tauri window with Playwright. Playwright does not launch Heron: start the desktop app with WebView2 remote debugging, then attach the runner over CDP.

1. Start an isolated desktop instance. Use a separate identifier, a non-default Vite port, an isolated `HERON_DATA_DIR`, and the WebView2 debugging argument. The test data root must contain a real recent project.

   ```bash
   HERON_DATA_DIR=<isolated-data> HERON_PLUGINS_DIR=<plugins> \
   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9224 \
   npm run tauri dev -- --config <isolated-tauri-config>
   ```

2. Run the smoke check:

   ```bash
   CDP_URL=http://127.0.0.1:9224 npm run test:e2e
   ```

The smoke opens the recent project, checks that the runtime selector lists the generic `acp` entry and the named ACP runtimes, configures OpenCode ACP with a detected OpenCode path, reads its real model list, selects `opencode-go/deepseek-v4-pro`, saves, sends a real message, and requires the reply marker. Set `HERON_E2E_OPENCODE` when detection is unavailable, `HERON_E2E_MODEL` to use a different model, and `HERON_E2E_SHOTS` to a directory to keep a screenshot. The tests must never modify the user's live configuration or project.

To verify Pi file changes, configure a working Pi CLI in the isolated desktop app. Open a disposable project with a `code/` directory. The check creates and edits a test file and verifies the read-only Monaco diff and the applied status.

```bash
HERON_E2E_ISOLATED=1 CDP_URL=http://127.0.0.1:9224 node tests/e2e/run.mjs tests/e2e/pi-diff.mjs
```

To verify theory-primary following, open a disposable copy of the DDPM example
with two nearby Markdown regions, one unlinked (or linked only through a muted
link) and a later region linked to a code line beyond line 1. Leave the code
file and Markdown document open in the workspace. Pass the two region IDs
from `theory/links.yaml` and the expected line label. The check scrolls both
regions into the follow band and checks the current line inside Monaco at both
1440 and 960 CSS pixels.

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:HERON_E2E_FOLLOW = 'reg_forward,reg_training,L170'
$env:CDP_URL = 'http://127.0.0.1:9224'
node tests/e2e/run.mjs tests/e2e/theory-follow.mjs
```

To verify importing a repository and persisting a link to a configured source
root through the real desktop IPC, start an isolated instance and run:

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:CDP_URL = 'http://127.0.0.1:9224'
node tests/e2e/run.mjs tests/e2e/import-links.mjs
```

The scenario creates a disposable project under `tmp/dev/` and rejects a save
with a different project root before checking save and reload of `src/model.py`.

To verify workspace proportions, keyboard resizing, navigation across the three
main surfaces, and split restoration at 1600 and 960 CSS pixels, open a recent
project with source and theory files in an isolated instance, then run:

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:CDP_URL = 'http://127.0.0.1:9224'
$env:HERON_E2E_SHOTS = 'tmp/dev/workspace-shots'
node tests/e2e/run.mjs tests/e2e/workspace-layout.mjs
node tests/e2e/run.mjs tests/e2e/workspace-responsive.mjs
```

The layout check explicitly opens the Agent after resetting. It checks sash
and split restoration at 1600px, then verifies that both reading panes still
fit with the Agent open at 1440px and 1280px. At 1280 it also clicks 导航 after
the navigation yields, requires the navigation to stay visible with the
single-pane fallback (including after reload and pane switching), then closes
the Agent and requires the split and navigation to return. It resets a 47%
collapsed layout at 1440 and requires a 50/50 expanded split, 220px navigation,
and the Agent closed before and after reload. The connector scenario opens the
footer association disclosure and verifies a visible link on a two-link fixture
one association at a time (its theory and code endpoints are far apart), while
the 14-link DDPM-B fixture requires at least two simultaneous paths. The
responsive check resets the isolated layout
and exercises explicit visibility, independent breakpoint crossings, narrow
reload, and malformed metadata. To check project-specific visibility, configure
two distinct recent projects in the isolated data directory and set
`HERON_E2E_PROJECT_A` and `HERON_E2E_PROJECT_B` to their full roots before
running `tests/e2e/workspace-project-layout.mjs`.

To verify that global settings never changes the workspace layout, open the same
kind of isolated project and run:

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:CDP_URL = 'http://127.0.0.1:9224'
$env:HERON_E2E_SHOTS = 'tmp/dev/settings-shots'
node tests/e2e/run.mjs tests/e2e/workspace-settings-layout.mjs
```

The settings check dismisses 设置 with Escape, the close button, and the
backdrop across 1440px, 1280px, 960px, and 960×640. It covers the Agent open,
automatically hidden, and manually closed. It checks both reading panes,
the 24px connector rail, and the 32px footer at every size. It also compares
before, open, and after rectangles and active Dockview groups, checks focus and
scroll lock, and verifies that 960→1440 restores the custom 380px Agent and
the pre-960 reading-pane rectangles.

To check the read-only Agent capability notes against the actual Tauri command,
open a disposable recent project in an isolated instance and run:

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:CDP_URL = 'http://127.0.0.1:9224'
$env:HERON_E2E_SHOTS = 'tmp/dev'
node tests/e2e/run.mjs tests/e2e/agent-capabilities.mjs
```

The check compares ACP, Codex and Codex app-server command results with the
settings dialog at 1440 and 960 pixels, including the absence of capability
controls. It also requires the dialog to render from the document root, cover
the viewport without another surface intercepting it, lock scrolling, contain
focus, and restore the opening control after Escape or a backdrop click. It
does not launch or query an external agent.

For native Windows client-area resizing at DPR 1, set `HERON_WINDOW_PID` to the
isolated Tauri process ID and `HERON_RESIZE_SCRIPT` to the path of a PowerShell
script accepting `-ProcessId`, `-Width`, and `-Height`. The runner waits for the
requested client dimensions before continuing. With both variables unset, the
runner sizes the WebView viewport using Playwright.

Run `node tests/e2e/run.mjs tests/e2e/issue4-reading-visual.mjs` with the same
`CDP_URL`, `HERON_E2E_ISOLATED`, and `HERON_E2E_SHOTS` settings. Use an isolated
DDPM copy containing ten regions, including the `reg_check_schedule` fixture
and a long label that must be ellipsized. The code needs a line near the top
that overflows at 1440px. The scenario records disclosure, reader, scrollbar,
and navigation measurements at 1440×900, 960×760, and 960×640, then verifies the
Agent and navigation breakpoint sequence.

`issue4-disclosure-budget.mjs` exercises 0, 1, 10, and 50 regions and a mixed
10-valid/24-invalid registry at all three sizes. It checks the 120px net reader
budget, internal list scrolling, pane-local details, keyboard return with scroll
and focus restoration, blocked-write status, unchanged YAML hashes, and a maximized output drawer temporarily capped while the disclosure is open. Set
`HERON_DISCLOSURE_PROJECT` to the disposable project and
`HERON_DISCLOSURE_FIXTURE` to a saved, valid `theory/links.yaml`; the scenario
restores that fixture when it finishes.

`issue4-scrollbar.mjs` uses `HERON_DISCLOSURE_PROJECT` and verifies the code
overflow scrollbar at DPR 1: 3:1 contrast at rest, hover, and focus, a unique
`aria-controls` target, value/range integrity, Home/End and arrow keys, track
click and drag, viewport separation, and removal/restoration when content changes.
It also checks a mid-drag overflow teardown and an emulated forced-colors pass;
the forced-colors result is labeled as emulation, not native Windows evidence.

`issue4-navigation-scroll.mjs` uses the same project and fixture. It opens the
list after a clamped scroll position, resizes, chooses a distant region with the
keyboard, and requires the resolved anchor to remain visible after the restore
retries expire. `issue4-registry-reread.mjs` checks a failed reread stays open
and actionable, a repaired reread closes cleanly with focus restored, and a
subsequent colour write succeeds.

To verify issue #14 (shared KaTeX formula identity) on Windows, let the desktop
launcher create the disposable project and clean registry for you:

```powershell
pwsh -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/issue14-formula-identity.mjs
```

The launcher uses `HERON_SEED_SCENARIO=issue14` with `tests/e2e/seed.mjs` and
passes the generated `project/` and `links-base.yaml` as `HERON_ISSUE14_PROJECT`
and `HERON_ISSUE14_BASE`. Use the same seed if attaching to an already-running
isolated instance. The scenario expects these exact fixture identities, not
arbitrary regions:

| Label | Region ID | Initial tone | Code line in `code/model.py` |
| --- | --- | --- | --- |
| QA 公式乙 | `reg_62d0cb1eeca7487c805f6955bc211543` | 7 | 2 |
| QA 公式甲 | `reg_8201143191ff492994d133ffd4be88c5` | 2 | 3 |

Both regions quote the same block formula in `theory/ddpm.md`. The project also
contains `theory/other.md` for the document-switch check and the unlinked
`code/notes.py`, which stays selected while a code read is held so a stale
follow is visible as a file change.

The scenario restores `HERON_ISSUE14_BASE` before each size and checks
1440x900 and 960x640 at DPR 1. It requires one formula root carrying both owner
ids with two connectors, selecting each owner switching the formula tone and
selection, deleting the first region and its link leaving the second formula
mark and connector, keyboard undo restoring both hover highlights without
pointer movement, redo and colour changes preserving the other owner, and a
document switch restoring both owners and tones. It also opens `code/notes.py`,
holds a real `code/model.py` read while switching the visible owner without
any new scroll event, and requires the held read to leave the code file
unchanged; only a later scroll follows the newly visible owner and opens
`code/model.py` at line 2. It requires zero nested KaTeX marks and
zero console errors. It writes screenshots plus `e2e.json`
with owner ids, visible owner, tone classes, selection, connector paths, boxes,
and console errors to `HERON_E2E_SHOTS`.

To verify issue #16, open a disposable project with eight saved regions and
`links: []`, plus a long-enough code file. Set `HERON_ISSUE16_PROJECT` to the
project and `HERON_ISSUE16_BASE` to a copy of that registry. The scenario
selects code lines, opens the candidate menu, appends a region outside Heron,
and requires the first notice to stay visible inside the candidate surface, the
first write to preserve the external region and leave links empty, and the
immediate second click to save with the refreshed hash at 1440×900 and 960×640.
At each viewport, undo must retain the external region and remove the new link,
and redo must restore the saved registry. The candidate body must actually
overflow; the scenario asserts `scrollHeight > clientHeight` and `scrollTop > 0`
before checking that the notice keeps its position.

To verify issue #48, run `tests/e2e/issue48-notice-consistency.mjs` with the same
isolated DDPM project and base registry as #16. Set `HERON_ISSUE48_PROJECT` and
`HERON_ISSUE48_BASE` to those paths and `HERON_E2E_SHOTS` to a new evidence
directory. The fixture needs `reg_clone_2` and `code/ddpm.py` from the #16 setup.
Use native Windows client-area resizing for 1440×900 and 960×640 at DPR 1. The
scenario checks notice typography, scrolls both panels and clicks their close
buttons, checks focus and the next Tab stop after a failed write, and verifies
that a deletion conflict preserves the external edit until the user confirms
removal again. Undo then restores the externally edited link, and redo
restores the deletion. The scenario restores the registry and writes
screenshots and `notice-consistency.json`.

To verify issue #46, use a project whose registry has valid records plus
warnings. Set `HERON_ISSUE46_PROJECT`, `HERON_ISSUE46_WARNINGS` and
`HERON_ISSUE46_VALID`; the scenario opens details, corrupts the YAML, rereads,
and requires only the error and retry to remain, the retry focused, and the
malformed file unchanged. It then repairs the file and verifies the panel closes
and a write succeeds.

To verify region-frame linkage, open the isolated app and run:

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:HERON_DATA_DIR = '<isolated-data>'   # or set HERON_FRAME_PROJECT
$env:CDP_URL = 'http://127.0.0.1:9224'
$env:HERON_E2E_SHOTS = 'tmp/dev/region-frames'
node tests/e2e/run.mjs tests/e2e/region-frames.mjs
```

The scenario seeds its own disposable project with live and stale pairs and
clears any saved frame padding before starting. It enables 区域框 and requires a
translucent tinted frame on both ends of a pair plus a connector; hovering the
theory frame activates the code frame and path; dragging the south-east handle
grows the frame and writes `right`/`bottom` padding to the
`heron.region-frames:<root>` key; a reload restores the size; an aggregated
offscreen hint with mixed tones uses the neutral marker with a count and opens a
picker that relocates the reader; a stale link stays dashed without a code frame
or connector segment; and frames plus connector remain at 960. It writes
screenshots and `region-frames.json` to `HERON_E2E_SHOTS` and fails on any
console error.

To verify issue #5's grouped selection menus and their submenus, run the same
kind of isolated instance:

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:CDP_URL = 'http://127.0.0.1:9224'
$env:HERON_E2E_SHOTS = 'tmp/dev/issue5-shots'
node tests/e2e/run.mjs tests/e2e/issue5-menus.mjs
```

The scenario seeds the shared DDPM region/link fixture, opens `code/ddpm.py`
and `theory/ddpm.md`, and drives both selection menus with Shift+F10. It
requires the exact grouped labels at 1440, the five theory and five code AI
intents inside their submenus, the note action opening the region summary form,
the AI partition scope submenu with the short-selection disabled reason, and
both the root menu and submenu inside a 960×760 viewport. It writes screenshots
plus `issue5-menus.json` to `HERON_E2E_SHOTS` and fails on any console error.

`tests/e2e/capture-workspace.mjs` records the start screen and the split
workspace at 1440 and 960 for visual review. It uses the same isolated instance
and writes `<prefix>-start/workspace/regions/links-<width>.png` under
`HERON_E2E_SHOTS`; set `HERON_VISUAL_PREFIX` to label a run and
`HERON_SEED_FRAMES=1` to install the shared region and link fixture first.

A plain browser page without Tauri IPC is not valid evidence. Unit, SSR, and jsdom tests supplement this check; they do not replace it.

To verify Monaco's shipped DOMPurify path, open a project with a text file in
an isolated instance. Run `npm test` for the redirect and production build
guards, then confirm the real window by attaching over CDP and rendering benign
Markdown through the live `markdownRenderer.js` module. The sanitizer request
must import `/node_modules/dompurify/dist/purify.es.mjs`, and the rendered
result must keep the heading, inline code, and safe link. The `editor.api`
production chunk must contain `3.5.1` and not `3.4.8`; the build guard fails if
Monaco's internal import or the vendored copy returns.

To verify that a stale code-menu snapshot cannot overwrite a newer registry,
open a disposable project under `tmp/dev/` with at least two saved theory regions,
no links, and `code/ddpm.py` in a `code/` directory. The scenario opens the code
file itself when a restored layout does not contain it, then runs:

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:HERON_ISSUE9_PROJECT = 'D:/code/Heron/tmp/dev/issue9-project'
$env:CDP_URL = 'http://127.0.0.1:9224'
node tests/e2e/run.mjs tests/e2e/issue9-registry-race.mjs
```

The scenario selects code, opens 关联理论 / 检索候选, appends a region to
`theory/links.yaml` outside Heron while the menu still holds its snapshot, and
then links the selected region. It requires the save to be rejected, the panel
to refresh with a readable error, and the file to keep the outside region with
no new link. The scenario restores the original registry bytes on exit.

To verify selection columns in code anchors (issues #17/#23), start an isolated
instance on a disposable copy of the DDPM example and run:

```powershell
$env:HERON_E2E_ISOLATED = '1'
$env:HERON_SEED_LINKS = '1'
$env:HERON_ANCHOR_PROJECT = 'D:/code/Heron/tmp/dev/e2e-xxxx/project'
$env:HERON_E2E_SHOTS = 'tmp/dev/evidence-anchors'
$env:CDP_URL = 'http://127.0.0.1:9224'
node tests/e2e/run.mjs tests/e2e/anchor-columns.mjs
```

`HERON_SEED_LINKS=1` seeds two regions from the DDPM theory document in a fresh
project under `tmp/dev` with no registry yet. The scenario uses real mouse and
keyboard input to select 21:1–24:1 and 211:1–214:20 in `code/ddpm.py`, then links
each selection through Shift+F10. It checks that `theory/links.yaml` is saved
as schema 3 with matching line counts and columns. It checks the code ranges
and theory quote status in the footer's association disclosure before and after
reload at both 1440 and 960 CSS pixels. It also records the text Monaco returns for 1:1–3:1, where
line 2 is blank. It writes `anchor-columns.json` and four screenshots to
`HERON_E2E_SHOTS` without invoking backend commands directly.

On a cold Vite cache the first project open waits for the app shell instead of
reloading the document, because Vite re-optimizes dependencies and reloads it on
its own; the post-save reopens wait for a settled document before reloading. A
wait that never sees the start screen or the workspace fails with the page URL,
`readyState`, Vite overlay presence, and visible text instead of retrying.

## Isolated desktop launcher

On Windows, `tests/e2e/run-desktop.ps1` seeds a disposable DDPM project under
`tmp/dev/`, starts the desktop app with `tests/e2e/tauri.audit.conf.json` on Vite
port 1477 and CDP port 9224, runs one scenario, and stops only the process tree
it started. Pass `-KeepApp` to leave the window open for inspection.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/external-link.mjs
```

The external-link scenario serves `http://127.0.0.1:8765/clicked` locally, clicks
the seeded `external-audit` link in the theory document, and requires the system
browser, not the WebView, to make the request. The launcher sets
`HERON_SEED_EXTERNAL_LINK=1` for that scenario; other scenarios seed the same
project without the extra link.

To verify the in-app close flow, the launcher also accepts
`tests/e2e/close-active-run.mjs`. It seeds a minimal project whose Python runner
sleeps for two minutes, resolves a real interpreter (an explicit
`HERON_E2E_PYTHON`, then `uv python find`, then `python3`/`python` outside
`WindowsApps`), and passes the app PID to the scenario. The scenario starts the
run through the Experiments UI, posts a real `WM_CLOSE`, and drives the modal in
the Tauri window. At the selected size it checks initial focus on 「继续运行」
through both the DOM and UIAutomation (`ControlType.Button`), background `inert`,
Tab/Shift+Tab wrapping through the DOM, the CDP accessibility tree contains the
modal buttons but not 「运行实验」, Escape dismissal with focus restoration, a
second X that dismisses the modal, the `取消并退出` progress state and
animation-frame ticks, and the final exit, canceled run row, released
lock/marker, and database integrity. The `delay-settle-2000` fault keeps the
progress state visible for two seconds before cleanup succeeds. Run it once per
size:

```powershell
$env:HERON_E2E_CLOSE_SIZE = '1440x900'
powershell -NoProfile -ExecutionPolicy Bypass -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/close-active-run.mjs -FaultMode delay-settle-2000
$env:HERON_E2E_CLOSE_SIZE = '960x640'
powershell -NoProfile -ExecutionPolicy Bypass -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/close-active-run.mjs -FaultMode delay-settle-2000
```

A window with no active work exits without a confirmation dialog: `WM_CLOSE` on a quiescent window goes straight to cleanup and exit, so the close scenario only appears when a run, Agent session, catalog probe, or admitted project transition is registered. The failure state in that dialog offers `重试清理` (which first reads the backend phase and only re-runs the same confirm command when it is idle) and `返回应用`, and a persisted close error is still shown if the `close-failed` event was missed.

To verify the real 15-second cleanup timeout, run
`tests/e2e/close-cleanup-timeout.mjs` with `retain-unsettled`. The scenario
waits for the actual timeout, then requires the in-app `role=alert` text
「清理尚未确认」/「保留项目锁」, no progress or `aria-busy`, no native dialog,
the app still alive, the project lock and pending marker still present, the run
row `canceled`, `PRAGMA integrity_check` `ok`, and focus restoration. It dismisses
the error and reopens the modal without exiting, then leaves the process for the
launcher to stop. Run it once per size because the retained synthetic entry keeps
the app unsettled:

```powershell
$env:HERON_E2E_CLOSE_SIZE = '1440x900'
powershell -NoProfile -ExecutionPolicy Bypass -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/close-cleanup-timeout.mjs -FaultMode retain-unsettled
$env:HERON_E2E_CLOSE_SIZE = '960x640'
powershell -NoProfile -ExecutionPolicy Bypass -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/close-cleanup-timeout.mjs -FaultMode retain-unsettled
```

`-FaultMode` adds `--features e2e-faults`; the feature is debug-only and inert
without `HERON_E2E_ISOLATED=1`. Use `-Config`, `-VitePort`, and `-CdpPort` when
another instance owns the default Vite 1477/CDP 9224 ports. Run at DPR 1; on a
scaled host launch the app DPI-unaware (`__COMPAT_LAYER=DPIUNAWARE`) so the
reported client size is the CSS size. Linux has no real-window close run in this
suite; the shared Rust state machine is covered by unit tests, and no Linux
real-window result is claimed.

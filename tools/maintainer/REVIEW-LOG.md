# Pull request review log

One row per reviewed PR. The head SHA is the revision that was actually
verified; if the PR head changes, add a new row. Evidence points to a
`tmp/maintainer/verify-*.json` record, an E2E screenshot, or a CI run URL.

| PR | Head SHA | Verdict | Evidence | Reviewer | Date |
| --- | --- | --- | --- | --- | --- |
| `issue-13-linux-ci` (branch, no PR) | `448b6c8` | Merge (fast-forward) | Local gate PASS `tmp/maintainer/issue13-448b6c8.json`; branch run `47231445640` (check/linux/linux-packages) success; main push run `47242063995` success; dispatch run `47241041545` exposed a flaky Unix-only test, fixed in `a4a21bf` | Steward (Claude Code) | 2026-12-04 |
| `maintainer/linux-ci-marker-flake` (branch, no PR) | `a4a21bf` | Merge (fast-forward) | Windows gate PASS `tmp/maintainer/fix-a4a21bf.json`; branch run `47243529861` (check/linux) success; main push run `47244947635` success | Steward (Claude Code) | 2026-12-04 |
| [#40](https://github.com/Iamtianyuyang/Heron/pull/40) | `db86ac9b624a3acad1b5bc98d8d9721545ac6373` | Request changes | [Guardian exact-head Windows review](https://github.com/Iamtianyuyang/Heron/pull/40#pullrequestreview-6251935613). CRLF regression and Windows/Linux CI passed. The short window loses usable reader height, and the custom scrollbar fails idle contrast and keyboard endpoint checks. Local screenshots and measurements: `tmp/qa/evidence-20261209-db86ac9/` | Guardian and development coordinator | 2026-12-09 |
| [#40](https://github.com/Iamtianyuyang/Heron/pull/40) | `281949ccc7e7f377d48e9703f6edc2e99563db73` | Hold for regression reproduction and repair | [Guardian Windows retest](https://github.com/Iamtianyuyang/Heron/pull/40#pullrequestreview-6253389273) passed the two prior P1 checks at DPR 1. Codex status `msg_808590dddfef` found that the persistent registry status omits generic save errors and that deferred reader restoration can compete with explicit region navigation. Source paths checked. Claude's supplementary review corroborated both paths and identified missing in-place reread for partial or blocked registries, possible clipping with the output drawer maximized, and insufficient forced-colors selector specificity on hover and focus. Windows reproduction and repair are assigned to `ctx_0af8d26c5b7b`. Native 125%/150% remains unverified. | Guardian, Codex, Claude, and development coordinator | 2026-12-09 |
| [#49](https://github.com/Iamtianyuyang/Heron/pull/49) | `c1835d747f4771af3d23814a72f436b4faf1463e` | Merge after Guardian exact-head PASS for #46 | [Guardian Windows review](https://github.com/Iamtianyuyang/Heron/pull/49#pullrequestreview-6256608702) verified in Tauri/WebView2 at 1440×900 and 960×640, DPR 1: failed reread hides stale summary and warnings, restores retry focus, preserves YAML hash and mtime, and allows a colour write after repair. Zero browser console errors. Coordinator gate: typecheck, 361 Vitest, 159 Node, and build passed. Local desktop evidence: `fix-reading-layout/tmp/dev/evidence-46/commit-c1835d7/`. Branch CI runs `48250695663` and `48250692390` passed. Merged as `5147a75658cc0844f0a8e5502499f22cd601dfc0`, with an identical tree. [Main CI](https://github.com/Iamtianyuyang/Heron/actions/runs/48261920354) pending. Native 125%/150% DPI and concurrent reread or project-switch cases remain unverified. | Guardian and development coordinator | 2026-12-09 |
| [#49](https://github.com/Iamtianyuyang/Heron/pull/49) | `db8cdab1903314ca0f1d7d3c334b68ca6917cc9a` | Hold for merge after independent Guardian exact-SHA verification | Guardian reproduced the red case on the merged tree and verified green on `db8cdab` in a real Windows Tauri window at 1440×900/960×640 ([#46 comment](https://github.com/Iamtianyuyang/Heron/issues/46)): only error + refocused retry after a failed reread, no stale summary/warnings, broken YAML hash/mtime unchanged, repair restores the panel and a colour write succeeds, 0 console errors. Coordinator gate at the exact SHA: typecheck 0, 353 Vitest + 159 Node, build 0; Rust untouched. Evidence `fix-reading-layout/tmp/dev/evidence-46/`. Codex approved the scoped fix (`msg_b504562428bf`). Source review identified a non-blocking race in `TheoryPanel.vue:599-604`: a superseded reread or a result from an earlier disclosure can refocus the current retry button. The desktop regression verifies recovery to a clean registry. A successful reread with warnings still needs a regression assertion. DPR 1 only. | Guardian, Codex, and development coordinator | 2026-12-09 |
| [#47](https://github.com/Iamtianyuyang/Heron/pull/47) | `b395ecde980c069f7ac4dc98cf68b7ce0475c426` | Merge (Guardian exact-head PASS: #16 functional/data-safety PASS; 4 P3 follow-ups → #48), merged as `927a363` | [Guardian Windows review 6255508852](https://github.com/Iamtianyuyang/Heron/pull/47#pullrequestreview-6255508852) at the exact head, 1440×900/960×640 DPR 1: conflict first write rejected with unchanged hash/mtime and `links: []`; candidate notice 354×36/344×36 sticky and hit-testable; editor refreshes external role/note and requires a second save; removed link/manual region handled; same-hash neutral wording; #9 data safety still passes; 0 console errors. P3 (→ [#48](https://github.com/Iamtianyuyang/Heron/issues/48)): editor notice inherits `p` color/line-height, 960 scrolled header under sticky notice, delete-intent copy, focus returns to Monaco after failure. Coordinator gate: typecheck 0, 360 Vitest + 159 Node, build 0; both branch CI runs `48242750034`/`48242700376` success. Claude review approved; Codex supplemental was quota-blocked. DPR 1 only. | Guardian, Claude reviewer, and development coordinator | 2026-12-09 |
| [#40](https://github.com/Iamtianyuyang/Heron/pull/40) | `f09aafe8e5b9265b8857c4398678e04f5f8fe18b` | Merge (Guardian exact-head PASS, later corrected: fix #3 FAIL P2 → #46), merged as `fb81c98` | [Guardian PR review](https://github.com/Iamtianyuyang/Heron/pull/40#pullrequestreview-6254537538) and [#27 verdict](https://github.com/Iamtianyuyang/Heron/issues/27#issuecomment-7541255464): four repairs PASS (durable save failure with unchanged YAML while blocked, explicit navigation winning over restore with focus return, 140px output cap restoring 420, forced-colors rest/hover/focus as media emulation), full regression matrix at 1440×900/960×760/960×640, connectors 1280/1440/1920, anchors, settings, 0 console errors. **Guardian correction ([#27 7541516334](https://github.com/Iamtianyuyang/Heron/issues/27#issuecomment-7541516334)): fix #3 (in-place reread) is FAIL (P2) on the merged tree — a failed reread shows 读取失败 together with the previous 已读取 N 条/warnings and no stale label; follow-up [#46](https://github.com/Iamtianyuyang/Heron/issues/46).** Gate 352 Vitest / 159 Node / 195 Rust / build; CI `check`+`linux` green on `f09aafe`; main run `48235472997` success on `fb81c98`; merge recorded on [#4](https://github.com/Iamtianyuyang/Heron/issues/4#issuecomment-7541456509). Three P3 observations recorded on #4 (path presentation in save-error details; two E2E precondition/fixture gaps). DPR 1 only; 125%/150% and native forced colors remain unverified. | Guardian and development coordinator | 2026-12-09 |
| [#51](https://github.com/Iamtianyuyang/Heron/pull/51) | `475084ebebfe95a6e4cc6f5235de35ad303361a5` | Merge (Guardian exact-head PASS for #14), merged as `367105f` | [Guardian Windows review](https://github.com/Iamtianyuyang/Heron/pull/51) at the exact head, 1440×900/960×640 DPR 1: one formula root with both owner ids/tones and 0 nested marks; per-owner selection/tone; two connector paths share the anchor with `--region-7`/`--region-2` strokes and cross no prose/code; hover both; delete/undo/redo; recolor/undo/redo; document switch plus full project close/reopen restore both owners; 0 console errors; `issue16`, `issue46`, `issue9` regressions pass at both viewports. Coordinator gate: typecheck 0, 368 Vitest + 170 Node, build 0; branch CI `48281426436` success; merge tree `80b3dd12…` equals the accepted head tree. Guardian evidence `tmp/qa-evidence/pr51-475084e/REPORT.md`; main run `48306155336` success on `367105f`. P3s → [#52](https://github.com/Iamtianyuyang/Heron/issues/52). Native 125%/150% DPI and a real-window PDF multi-owner formula remain UNVERIFIED. | Guardian, Claude reviewer, and development coordinator | 2026-12-09 |

| [#59](https://github.com/Iamtianyuyang/Heron/pull/59) | `a78ad7f687ace850c67cf9a43ea22704807df7d9` | Merge (Guardian exact-head PASS for #48), merged as `176ea88`; #48 auto-closed | [Guardian Windows review](https://github.com/Iamtianyuyang/Heron/pull/59#pullrequestreview-6265162115) at the exact head, 1440×900/960×640 DPR 1, isolated data/profile, DPI-unaware native resize: both notices `rgb(36, 39, 45)` (12px font-size, 18px line-height); fixed header with scrollable body, `scrollTop == maxScrollTop` (1440 candidate 440/440, editor 51/51; 960 615/615, 97/97), title/close/notice visible and hit-testable with no overlap; failed save focuses the panel `role=status` and the next Tab stays inside the panel; delete-conflict copy exact, external edits preserved, retry removes only the target link; undo/redo correct; `issue16`/`issue9` pass at both sizes; 0 unexpected console errors; `CodeContextMenu.spec.ts` 21/21; `vue-tsc` pass. Branch CI `check`+`linux` green at the head; coordinator gate typecheck 0, 399 Vitest / 173 Node, build 0 at `081a2e8`, with an empty runtime/scenario diff to `a78ad7f`. Guardian evidence `tmp/qa-evidence/2026-12-10-0618640/pr59-a78ad7f-issue48/`; local evidence `fix-reading-layout/tmp/dev/evidence-48/`. Non-blocking: scenario asserts color/line-height but not font-size; #16/#48 overflow fixtures need seeded summaries. Post-merge real-window regression on `176ea88` dispatched to Pi (`msg_f343e0d24ece`); main CI push run pending. DPR 1 only; native 125%/150% and assistive tech unverified. | Guardian and development coordinator | 2026-12-10 |

| [#63](https://github.com/Iamtianyuyang/Heron/pull/63) | `c0c8babe6bff1e27d802d69c85950655f12b3c7e` | Merge (Codex request-changes on `c4e6cb7` → fixed; delta approve; exact-head gate; CI green), merged as `b73aa50`; closes #28/#30/#32 | Batch-1 command-layer evidence: #28 five real plugin manifests with injection-shaped dependency names all rejected by manifest validation with the payload marker never created, a legitimate plugin still checked; #30 real plugin cancel with runner/descendant PIDs and heartbeats, both dead and heartbeats stopped after `canceled`, cleanup failure persisted as `failed`, unconfirmed-cleanup registration retained; #32 110k-event EventTail benchmark (6,377,780 initial + 660,000 appended bytes; 7,037,780 tail vs 710,815,780 legacy full-read bytes; 186 ms; every poll reads exactly the appended bytes, not ignored). Codex rejected the first head for a fixed 150 ms heartbeat sleep and an optional 300 ms sleep; the follow-up replaced them with `wait_for_heartbeat_change` (5 s, 20 ms poll) and `assert_heartbeat_stable` (250 ms after `wait_for_pid_gone`), focused test 10/10. Coordinator gate at `c0c8bab`: cargo workspace 265/0/1, fmt, `git diff --check`; CI runs `48368247774`/`48368235021` green; merged after #62 advanced main to `1049950`. Test-only diff (four files, +274/−6 at the first head; delta only `runs.rs`). Evidence `fix-reading-layout/tmp/dev/batch1-command-layer/`. | Codex and development coordinator | 2026-12-10 |

| [#65](https://github.com/Iamtianyuyang/Heron/pull/65) | `404e846a440563dd8fd69d19d59a708b52a132ea` (content `d16b735`) | Request changes (blocking shared temp-file cursor; merge-head CI pending) | [Review comment](https://github.com/Iamtianyuyang/Heron/pull/65#issuecomment-7562975084). Codex verified `File::try_clone` shares the file offset with the child/descendant (`src-tauri/src/memory.rs:210-215`, `:239-249`), so a descendant writing during capture can overwrite or truncate output; standalone reproduction captured 42,598,400 bytes then a spurious EOF. Fix: `NamedTempFile::reopen()` (tempfile 3.27.0) or `FileExt::read_at`/`seek_read`, plus a regression test where a descendant writes during capture. Non-blocking: direct-child-only kill, leaked `sleep`/`ping` fixtures, status `TimedOut` collapsed to `None`, unbounded `metadata().len()` read, tight 400 ms test deadline, late `start`/`stop` deadline checks. Branch merged main as `404e846`; `memory.rs`/docs identical to `d16b735`; merge-head CI pending. | Codex and development coordinator | 2026-12-10 |

| [#65](https://github.com/Iamtianyuyang/Heron/pull/65) | `e1f0a4794a4986edfa7b984fc9a2746102951320` | Request changes (Windows `seek_read` still moves the shared cursor; CI green; not mergeable yet) | [Delta review comment](https://github.com/Iamtianyuyang/Heron/pull/65#issuecomment-7563855725). The follow-up replaced `seek(0)`/`read_to_end` with positional reads, but `std::os::windows::fs::FileExt::seek_read` is not positional: std documents that it moves the cursor to the end of the read, and `try_clone` shares that cursor with the child/descendant (`src-tauri/src/memory.rs:253-284`). A short read can leave the cursor at `filled`, let a descendant overwrite the unread suffix, and make the next read return the descendant's bytes. Fixed on Windows by `tempfile::NamedTempFile::reopen()` (`ReOpenFile`, independent pointer) and a deterministic test asserting the original handle's `stream_position()` is unchanged. The timing-based descendant test passed 10/10 on Windows but does not reliably fail on `404e846`. Non-blocking remain: direct-child-only kill/wording, leaked `sleep`/`ping` fixtures, `TimedOut` -> `None`, unbounded `metadata().len()` allocation, 400 ms deadline, late start/stop deadline checks. Owner Run `run_06a5a46dd49f` notified (`msg_38e5f4855a28`); CI runs `48387779014`/`48387785688` green at the head. | Codex and development coordinator | 2026-12-10 |

| [#66](https://github.com/Iamtianyuyang/Heron/pull/66) | `b258adb346cc239c210979707cac55e021c44eb0` | Request changes (two close-state-machine bugs plus a silent background-close regression; evidence gaps) | Codex verdict `msg_c2a659408c23` on the exact head; `check`/`linux` green in both CI runs; coordinator gate `tmp/maintainer/pr66-b258adb-gate.json` PASS 10/10 in 128.2 s (`dirty:true` only from the untracked `target-issue14/`). Blocking: (1) a second title-bar X after the danger click but before Rust handles the confirm cancels the prompt and emits `close-cancelled`, which the frontend ignores while `canceling`; `confirm_close` then sees `begin_cleanup() == false` and returns `Ok(())`, so the modal stays on an endless progress state with both buttons disabled (`src-tauri/src/commands/close.rs:66-69`, `frontend/src/composables/useCloseDialog.ts:25-28,47-56`, `src-tauri/src/lib.rs:71-78`); (2) a `spawn_blocking` `JoinError` or panic returns through `?` without `abort_close`, leaving `ClosePhase::Cleaning` forever, which ignores later X and refuses all work (`close.rs:72-75`, `state.rs:776-780`; `abort_close` also `expect`s on the close lock); (3) `close_in_background` now only logs failures where the removed native dialog showed 「无法退出 Heron」, reachable through the `Quiescent` admission race, the `ExitRequested` timeout, or a `release_project` error (`lib.rs:60-67,319-328`, `state.rs:799-819`), so #19's readable-error proof covers only `confirm_close`. Evidence gaps: the real 15 s timeout test asserts neither the duration lower bound nor rAF responsiveness while waiting; #20's accessible-tree criterion rests on a manual `uia-tree.json` with no head SHA and no scripted AX query; progress is asserted only at 960 and second X only at 1440; docs overstate the UIA Tab-trap and native `SetWindowPos` resize claims because `run-desktop.ps1` exports no `HERON_WINDOW_PID`/`HERON_RESIZE_SCRIPT`. Non-blocking: 实验-only canceling copy, unhandled `start()`/`cancel()` rejections, `frames >= 10`, `tasklist` substring PID match, duplicate `abort_close`, stale `ExitRequested` documentation (the code at `lib.rs:335-348` already cancels the prompt and cleans up on an OS-initiated exit; the doc says it waits), and the webview-dependency risk. Fix brief `tmp/dispatch/pr66-fixes.md` sent to Pi (`msg_5bebc2803a44`); same branch and PR. | Codex and development coordinator | 2026-12-10 |

| [#66](https://github.com/Iamtianyuyang/Heron/pull/66) | `6ccca60a15382e54d90c49440f3fee8bec0a5efb` | Merge (Codex delta approve; Guardian exact-head PASS); merged as `712445e`; closes #18/#19/#20 | Codex approved the delta (`msg_02b305590897`, no blocking findings) after tracing the second-X/phase transitions, one abort per failure path, poison-safe close lock, `close-failed` delivery, and the `ExitRequested` phase match. Guardian's independent Windows QA at the exact head **PASS** ([PR #66 comment 7567857743](https://github.com/Iamtianyuyang/Heron/pull/66#issuecomment-7567857743)): native Tauri/WebView2, 1440×900/960×640 DPR 1, isolated profile; active close UIA `FocusedElement` `ControlType.Button`/继续运行, AX only 继续运行/取消并退出, second X closes and restores, Escape returns focus to 取消运行, confirmed exit leaves `canceled` with lock/marker released; timeout path 15419 ms with 2205 frames (137 mid-wait), `role=alert`, lock/marker kept, reopen works; quiescent WM_CLOSE exits in 545 ms with no dialog; dialog 420×212.78 centered, Tab cycle verified; 0 unexpected console errors. Coordinator gate `fix-reading-layout/tmp/maintainer/pr66-6ccca60-coordinator.json`: `ok:true`, `dirty:false`, 169.2 s, 10/10; CI `48401467812` (push) and `48401478539` (pull_request) green. Merged as `712445ec1f72639b26bcd6072b83a54ed333b84a` (parents `2654694` + `6ccca60`); the merge tree `297637bf` equals the simulated merge and the accepted head plus main's test-only `memory.rs`/docs delta. Main push CI `48422896275` started. Non-blocking: 7 hardening items → [#69](https://github.com/Iamtianyuyang/Heron/issues/69); Guardian's 5 close-dialog visual/copy P3s → [#71](https://github.com/Iamtianyuyang/Heron/issues/71). Evidence: `fix-reading-layout/tmp/dev/batch2-close-flow/` and `tmp/qa-evidence/2026-12-10-cfd4a03/pr66-6ccca60/`. Earlier note corrected: `ExitRequested` did change in this delta (`b258adb` waited with `prevent_exit` while the prompt was open; `6ccca60` cancels the prompt and cleans). | Codex, Guardian, and development coordinator | 2026-12-10 |

| [#65](https://github.com/Iamtianyuyang/Heron/pull/65) | `24e3767d8c179b0d909c9310d9f8b6721c36ac35` | Approve (delta `e1f0a47..24e3767`; coordinator gate PASS); merged as `aa9e106` | Codex verified `capture_reader` via `NamedTempFile::reopen()` (`src-tauri/src/memory.rs:205-207`): Windows `ReOpenFile` and Unix reopen both yield independent file descriptions; `read_snapshot` (`memory.rs:266-272`) seeks only the private reader and caps at the `metadata().len()` snapshot; `bounded_output` keeps the `NamedTempFile`s alive for both readers and the child-side handle matches the previous offset; all four call paths (`command_text`, `start`, `stop`, `install_pi`) use it and no `try_clone`/`read_at`/`seek_read` remains; the deterministic cursor test (`memory.rs:849-860`) passes in 0.00 s and the memory suite 10/10; the 4 MiB descendant test is unchanged and best-effort for overlap, with the deterministic test as the guard. Non-blocking unchanged: direct-child kill, leaked `ping`/`sleep` fixtures, `TimedOut`→`None` (`memory.rs:277`), unbounded capture allocation, 400 ms test deadline, late start/stop deadlines; new nit: named capture files are visible on disk during the call and survive a hard crash, normal drop removes them. CI green in both runs; coordinator gate `memory-timeout-fix/tmp/maintainer/pr65-24e3767-coordinator.json` `ok:true`, `dirty:false`, 126.8 s, 10/10. Owner merged as `aa9e10625d34a866807e99f9ec09cbed9b9f7229` (parents `b73aa50` + `24e3767`); the merge tree `447e7274` equals the verified head tree, and the first-parent delta is `src-tauri/src/memory.rs` + `docs/subsystems/memory.md` only. Main push CI run `48399810043` succeeded (`check` 9m21s, `linux` 8m13s, `linux-packages` skipped). | Codex and development coordinator | 2026-12-10 |

Sweep note (2026-12-10T02:53+08): batch 1 merged (`b73aa50`) and #28/#30/#32 closed. Batch 2 design memo (Codex, `ctx_dc51bf3b6109`) was recovered in full from the Codex session rollout after the dispatch transcript truncated the final message; decision: in-app close modal (option b), with Rust as the sole close authority, because rfd/TaskDialog exposes no safe default-button API and its custom buttons are not UIA-visible. Issue acceptance criteria were updated with decision comments: #20 `7562195697`, #18 `7562196399`, #19 `7562197026`. Implementation dispatched to Pi `ctx_cfda134780d3` (`msg_e53f4a228321`, task `task_ea64e29e4079`) on branch `fix/close-flow-modal` from `b73aa50`. PR #66 opened at `b258adb`; both CI runs green at that head. Evidence opened at `fix-reading-layout/tmp/dev/batch2-close-flow/`; the coordinator exact-head gate is at `tmp/maintainer/pr66-b258adb-gate.{log,json}`. Codex then requested changes; the consolidated fix brief is with Pi. PR #65's new head `24e3767` is green in both CI runs and its delta re-review was sent to Codex (`msg_31317adff63e`). No release.

Sweep note (2026-12-10T04:16+08): main checkout fast-forwarded from `a4a21bf` (104 behind) to `b73aa50`; pre-existing doc edits preserved in stash `pre-ff doc edits 20261210-0432` and `tmp/main-checkout-backup-20261210-0432/tracked.patch`, with the two older untracked e2e files moved to that backup directory. PR #66 at `b258adb` received request changes from Codex and the coordinator (comment `7564677482`); fix brief `tmp/dispatch/pr66-fixes.md` is with Pi. PR #65 at `24e3767` approved; awaiting the owner's merge commit.

Sweep note (2026-12-04T01:44Z): `a4a21bf` was merged to `main` after its branch CI
passed; `main` run `47244947635` passed both jobs. Remote branches
`issue-13-linux-ci` and `maintainer/linux-ci-marker-flake` are deleted; only `main`
remains. No release was published: 0.0.65 remains blocked by the independent
acceptance in #27 and the open blockers listed there.

Sweep note (2026-12-09T14:22Z): verified `origin/main` `9b94bfb` (PR #50 merge).
CI run `48310766860` passed `check` (Windows) and `linux` on that exact SHA; only
`v0.0.64` is tagged and no `v0.0.65` release exists. Deleted the five merged
remote branches (`audit/20261204-fixes`, `fix-reading-visual`,
`fix/formula-shared-identity`, `fix/link-conflict-retry`,
`fix/registry-reread-stale`). Kept `dialog-capture-fix` (now PR #54, head
`9023758`): it is unmerged and active, and the local gate at `c34e50c` failed
three `heron-agent` tests (`tmp/maintainer/verify-c34e50c2c3ac-…json`); the same
PR head also had a push-run `check` failure in
`model_probe_timeout_kills_the_launcher_child_tree` while its PR run passed →
[#55](https://github.com/Iamtianyuyang/Heron/issues/55). Created
[#53](https://github.com/Iamtianyuyang/Heron/issues/53) for the unresolved
PR #50 P1 (live experiment events merge into another run's details;
`useExperiments.ts` unchanged after `64add6f`; Guardian review
[6256439735](https://github.com/Iamtianyuyang/Heron/pull/50#pullrequestreview-6256439735)).
No release: #27 still has #48 FAIL and DPI/PDF/AI/#50-concurrency UNVERIFIED,
#12 is open, the 0.0.65 changelog only describes pre-#39 changes while main is
95 commits past `v0.0.64`, and no 0.0.65 installers were built. Tooling gap:
`tools/maintainer/scripts/release.mjs` implements only `status`; the PLAYBOOK's
`prepare`/`publish` commands do not exist, and CI has no tag/release job (only
Linux package artifacts on tag/manual dispatch). Release creation remains manual.

Sweep note (2026-12-10T01:30Z): Guardian's 00:00 round finished at 01:01 (baseline
`0618640`) and PASSed #48/PR #59 at `a78ad7f`; PR #59 merged as `176ea88` (the
main push CI run later reported success on that SHA). Pi verified merged main `176ea88` in a real window
at 1440×900 and 960×640 DPR 1 (DPI-unaware, native resize, isolated data/profile,
debug backend built from the exact tree, sha256 `d37d83b9…`): issue48, issue16 and
issue9 PASS at both sizes with 0 unexpected console errors; gate typecheck 0,
401 Vitest in 59 files, 173 Node, build 0, `git diff --check` clean. Evidence
`fix-reading-layout/tmp/dev/post-merge-176ea88/REPORT.md`. Batch 1 (#28/#30/#32
command-layer evidence) dispatched to Pi `msg_92c03592afb9` on branch
`fix/command-layer-evidence`. Guardian's same round recorded: #20 FAIL (dangerous
button is default, UIA focus is a Pane, trap/restore unverified), #53 FAIL (live
events not routed by run id; details merge by seq; history row stuck 运行中), #37
FAIL (no Python env UI; raw `os error 1920`), #31 PARTIAL/UI FAIL (10.5px, exposes
`heron.agent.history.backup.v1:<abs path>`, no recovery actions), #52 FAIL
(missing danger style for `.doc-region-link.is-warning`, 16×16 swatches; owned by
`ui-refresh`), #18 normal path PASS with slow-cleanup UNVERIFIED, #19 normal path
PASS with the cleanup-unconfirmed branch UNVERIFIED, #30 code PASS with the real
plugin-descendant scenario missing, #28 code PASS with the real malicious-name run
missing, #32 code PASS with the scale benchmark missing. Latest release remains
`v0.0.64`.

Sweep note (2026-12-10T18:45+08): PR #75 (Agent apply/history integrity, #15/#31/#8)
was merged by another automation at 12:43 as `b2ad314` from head `e5acf1b` after a
rebase onto `6692901`; CI was green at that head, and the merge delta proved equal to
the reviewed head by patch-id (`f4a33f0d…`: 25 files, +1286/−109, both sides from the
true merge base). No PR comments/reviews and no Guardian verdict are attached to #75.
Post-merge verification on `origin/main` `b08a521` (branch `verify/post-merge-75`,
product code unchanged) passed four deterministic scenarios at 1440×900 and 960×640
with self-contained JSON (`commit=b08a521…`): `issue8-acp-apply` (10 records: new-file,
absolute-path with `applied:false`+`toolCallId` before apply, conflict, gated
refresh-failure/retry with identical mtime, existing-file), `history-quota` (real
`QuotaExceededError` at ~5.24 MB, prior value intact, recovery), `pi-diff` and
`history-audit` (0/0 console errors). `issue8-real-adapter` could not run at this
head: OpenCode's own log records `AI_APICallError: OpenCode Go usage limit reached
(weekly, resets in 3d 13h)`; the real-adapter path therefore remains verified only at
the pre-rebase `d82c07c`, whose product delta is the merged one. Evidence
`fix-reading-layout/tmp/dev/post-merge-75/REPORT.md`. Issue closure pending Guardian's
18:00 round verdict on main.

Sweep note (2026-12-10T14:11Z, state checked through 14:37Z): release-readiness
sweep at `origin/main` `f97403e` (local main fast-forwarded from `66c7bfd`).
Main advanced during the sweep: PR #134 (test-only CI stabilization) was merged
by the other automation as `f97403e`, and PRs #137 (docs maintenance follow-ups)
and #138 (prebuilt `cargo-audit` install) were opened; the
`bed25fc..f97403e` delta is test-only. **No release.** The latest
independent Guardian acceptance is the 18:00 round at `559fffa`; the product
delta `559fffa..bed25fc` is 41 product files, +3171/−432 (shell IPC/navigation,
domain YAML-alias rejection, agent probe bounds, project commands, run
persistence), and the full delta through `f97403e` is 38 commits, 54 files,
+3600/−1044, so that verdict does not cover current main. That round still
records FAIL for #2
(settings-dialog geometry/focus), #37 (no Python environment UI/preflight), #53
(event cross-talk), #45, #42, #41, #44, #43, plus #31 PARTIAL and #132/#52 P3.
The release gates #12 and #27 remain open: there is no `v0.0.65` tag or Release,
the 0.0.65 installers were built on 2026-12-03 from `4a5f170` (276 commits
behind main), and the 0.0.65 CHANGELOG section predates nearly all of them;
`tools/maintainer/scripts/release.mjs` still implements only `status`, and CI has no
tag/Release job. Active work is unmerged: PR #133 (#53/#33) moved to `654ff60`
during the sweep with CI pending and is still under review, PR #64 is
CONFLICTING and awaits the owner's A/B visual choice, PRs #115/#137/#138 are
under review with CI pending at their latest heads, and PR #127 fails CI. No PR
was merged by this sweep. Branch
cleanup: deleted 60 merged remote branches (58 at `bed25fc`, plus
`fix/stabilize-ci-flakes` after PR #134 merged, plus `fix-ci-hardening` after
`git cherry` and patch-ids proved its three commits identical to main commits
`2a1dfac`/`b2577ea`/`ac0fe77`); the remaining remote branches are `main` and
the seven open-PR branches (`fix/experiment-run-state`,
`fix-containment-hardening`, `feature/ui-refresh-region-frames`,
`docs/maintenance-followups`, `ci-audit-install`,
`dependabot/cargo/sha2-0.11.3`, `dependabot/cargo/tauri-plugin-dialog-2.9.0`).
No unmerged work was deleted. CI at
`bed25fc`: main push run `48562469179` completed **success** on `check`
(Windows, 13m29s) and `linux` (7m02s). CI at `f97403e`: main push run
`48565479861` completed **success** on `check` (Windows, 16m36s) and `linux`
(7m11s); `linux-packages` was skipped, as expected for a non-tag push.

PR #133 (`fix/experiment-run-state`, #53/#33) accepted and merged as
`81f8929` from head `59092fe` after six Codex delta reviews (final APPROVE:
inclusive `from`, completeness-gated pruning with missing-vs-non-file
semantics and synthetic-event exclusion, poll ownership guards, deterministic
prune proof, drawer mirror clear/restore) and independent coordinator gates at
`23a9e10` and `59092fe` (`ok:true`/`dirty:false`). Exact-head real-window E2E
at `59092fe` passed at 1440×900 and 960×640 with 14/14 checks and 0/0 console
errors (`tmp/dev/batch4-experiments/59092fe/`). Merge delta proven equal to
the reviewed delta from the true merge base `eb90315`: patch-id `30626e53…`
on both sides (18 files, +1489/−65). Issues #53 and #33 closed with that
evidence. Known limits tracked separately: #135, #136, and the output drawer
not yet rendering `stdoutError`/`stderrError` (PR #64 owns `OutputPanel.vue`;
the branch's one-line watch dependency there will surface at its rebase).
CI at `81f8929`: main push run `48611186064` completed **success** on `check`
and `linux` (`linux-packages` skipped).

PR #143 (`fix/active-run-controls`, #135) accepted and merged as `55a1a7a`
from head `fef5930`, based on `81f8929`. One Codex review (APPROVE, report
`tmp/review/batch5-135.md`) verified `runningRun`/`cancel()` semantics, that
`schedulePoll` already clears the previous timer so polls cannot multiply,
non-vacuous unit tests red on the base (`red-active-run.log`: exactly the two
new tests fail for the old code's reasons), and unchanged strength of the
existing E2E checks. Independent gates at `fef5930`: Pi `gate-fef5930.json`
(`ok:true`/`dirty:false`, 164.7 s) and coordinator
`gate-coordinator-fef5930.json` (160.7 s, 10/10). Real-window E2E at
1440×900 and 960×640: `run_sha fef5930`, 18/18 checks including
`runDisabledWhileOtherRunActive`, `cancelTargetsActiveRun`,
`selectedRunUnchangedByCancel`, `runRecoversAfterCancel`, 0/0 console
errors; the 1440 pre-cancel screenshot visibly shows the disabled run
button, the reason naming the active run, 取消运行, and the selected
historical row. Merge delta proven equal to the reviewed delta from the true
merge base `81f8929`: patch-id `f7d9c6b68a2d885d2201d1aa7fd5c1f6bff55a46`
on both sides (5 files, +153/−13); PR checks were all SUCCESS at `fef5930`.
Issue #135 auto-closed by the merge and carries the evidence comment
(`7596824111`). Non-blocking follow-ups recorded there and in the handoff:
use the `runButton` locator for the recovery wait, scroll the 960 pre-cancel
screenshot to the control block, label the status chip as the selected run,
add cancel-race coverage and a `canceling` reentry guard; #142 tracks the
stale-active-entry poll-recovery gap.

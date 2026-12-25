# Heron roadmap

> **Status (2026-12-25):** historical planning record. Product direction and the
> current plan live in the outer workspace (`../../ORIGIN.md`,
> `../../ROADMAP.md`, `../../QUALITY.md`). Items below are kept for reference;
> do not treat them as the current priority order.

Maintained by the Heron Planner. Every item states the user problem, the
verifiable outcome, and what would make us reject or defer it. Dates are
absolute. A version in `CHANGELOG.md` is not a release; see
[the playbook](PLAYBOOK.md#release-protocol).

Last reviewed: 2026-12-03.

## Vision

Heron is the local-first research workspace where a claim can be traced from
theory to code to an experiment run to its evidence, on the researcher's own
machine, without the trail disappearing when the session ends.

The mature product is not a wider IDE. It is a trustworthy research record:
open a project a year later and still see why each code range exists, which
theory region it implements, which run validated it, and who changed what.

## Product pillars

1. **Theory ↔ code correspondence.** Regions, links, colors, and citation
   anchors are project data, not UI decoration.
2. **Reproducible evidence.** Runs record parameters, environment, artifacts,
   and hashes; a run is not a reproduction, and a confirmation is not proof.
3. **Local-first ownership.** Files are readable and migratable; the database is
   a rebuildable index; the user supplies Python and agents.
4. **Agent assistance without silent writes.** Agents propose; the user reviews
   and applies; every write has a report and a reversible path.
5. **Quiet, focused work.** One accent, restrained surfaces, real content, no
   invented demos.

## Current baseline (verified 2026-12-03)

- Version files: `0.0.65`; latest GitHub release: `v0.0.64`; `0.0.65` is
  prepared on `main` but not tagged or published.
- Workspace: theory/code dual pane, Markdown + text PDF reading, KaTeX, find,
  per-document scroll restore, layout persistence.
- Correspondence: region creation, hierarchical regions, code links, colors,
  evidence attachments, stale-link recovery, review queue, undo/redo,
  alignment overview, global search, Python symbol index.
- Coding Agent: ACP/Codex/Claude/OpenCode/Kimi/Pi runtimes, per-runtime
  model/reasoning settings, permission policies, streaming transcript,
  read-only Diff review, single-file apply with path and stale-content guards.
- Research workflow: AI partition, AI drafts, local candidate search, project
  create/import with `code_roots`, experiment runs with validation/metrics/
  artifacts and single-run locking.
- Distribution: Windows NSIS/MSI and Linux deb/AppImage builds; CI on
  `windows-latest` covers Go, Rust, frontend, and the DDPM example.
- Known evidence gaps: Linux ACP apply, MSI elevated install, AppImage FUSE,
  and several visible flows still rely on manual Windows checklist items rather
  than automated real-window scenarios.

## Milestone M0 — Trustworthy maintenance (now, 0.0.x)

**User problem:** A fast-moving 0.0.x project can look healthy while merges,
releases, and "verified" claims are not reproducible.

**Outcome:** Every change that reaches `main` has an exact-revision verification
record; every release has artifacts built from the tagged commit; every visible
flow that ships has a real-window scenario or an explicit unverified label.

Exit criteria:

- [ ] `main` protection requires the CI check; direct pushes and local merges
      are reviewed under the same gate.
- [ ] A `verified` label is added only after the local gate and the relevant
      real-window scenario pass on the exact head SHA; new commits remove it.
- [ ] Every open issue is either implemented and closed with evidence, or
      replied to with a decision and a reason.
- [ ] `0.0.65` (or the next patch) is published from a tagged commit with
      Windows artifacts and checksums; Linux artifacts are either built or
      explicitly marked not rebuilt.
- [ ] The maintainer sweep runs on a schedule, records state, and produces a
      report with evidence paths.
- [ ] `LESSONS.md` contains the fetch-before-triage and prepared-is-not-released
      lessons, and the Steward follows them.

Reject/defer: broad refactors, new surfaces, and dependency swaps during M0.

## Milestone M1 — Complete the research loop (0.1)

**User problem:** A researcher can link theory and code, but the run evidence is
not yet a first-class part of the correspondence, and scanned papers break the
flow.

Outcome: a new user can import a paper and a repository, create regions and
links, run an experiment, attach the run as evidence, review stale links, and
export a report — on a clean machine, without reading source code.

Scope:

1. **Run evidence linkage.** Attach a run record (parameters, environment,
   artifact hashes, metrics) to a link as evidence; open the artifact from the
   evidence; show coverage in the alignment overview.
2. **Scanned and mixed documents.** OCR for scanned PDFs (local engine,
   explicit language/quality limits), figure/table region references, and a
   clear "text layer unavailable" state. Do not pretend OCR is exact.
3. **Experiment orchestration.** Multi-run comparison, rerun with the same
   parameters, scheduled rerun, and a diff between run metrics/artifacts.
4. **Cross-document review.** Review stale links across documents, not only the
   current one; resolve in bulk with a report.
5. **Report and export.** A project report that lists regions, links, runs,
   evidence, and unresolved gaps; export as Markdown/PDF with stable anchors.

Exit criteria:

- [ ] The full loop is exercised in one real-window scenario on Windows and one
      packaged Linux build (or an explicit platform gap).
- [ ] A project opened on a second machine reproduces the links and evidence
      without the original app data.
- [ ] OCR failures and scanned-PDF limits are visible, not silent.
- [ ] No new second data model for links, runs, or evidence.

Reject/defer: cloud sync, real-time collaboration, plugin marketplace, and
general-purpose IDE features until the loop is complete.

## Milestone M2 — Scale and ecosystem (0.2)

**User problem:** Real projects are large, have many documents and runs, and
users want to bring their own agents and plugins without trusting blind
integrations.

Scope:

- Performance budgets for project open, indexing, search, and large PDFs;
  measured on a reproducible fixture.
- Plugin discovery, permissions, provenance, and a curated marketplace with
  explicit trust levels; no third-party relay/proxy services.
- Agent capability discovery: tools, plugins, MCP servers, reasoning options,
  and a clear "what will this agent see" summary before a session.
- Accessibility and keyboard coverage for the workbench; CJK/Linux font checks.
- Project templates and migration/versioning for `project.yaml` and
  `theory/links.yaml`.

Exit criteria:

- [ ] A 1 GB project with 10k files opens and searches within documented
      budgets on the reference machine.
- [ ] A plugin cannot read outside its declared scope without an explicit
      permission prompt.
- [ ] Every plugin/marketplace entry shows source, version, license, and
      install evidence.

## Milestone M3 — Mature distribution (1.0)

**User problem:** Researchers need to trust installation, updates, and data
longevity, not just features.

Scope:

- Signed Windows/macOS/Linux installers, auto-update with rollback, and
  reproducible builds.
- Crash recovery, project-lock recovery on every platform, and data migration
  tests from every prior schema.
- Security review of local agent execution, path handling, and plugin sandbox;
  a documented threat model.
- Documentation: user guide, contribution guide, release policy, support
  policy, and a public changelog.
- Quality gates: no open P0/P1 bugs, a real-window scenario for every visible
  flow, performance budgets, and an accessibility pass.
- Community: issue templates, PR template, code of conduct, and a maintainer
  rotation that does not depend on one person.

Exit criteria:

- [ ] A clean-machine install → import → link → run → export flow passes on all
      supported platforms.
- [ ] Auto-update and rollback are exercised, not just implemented.
- [ ] A security review and a data-migration rehearsal are published with the
      release.

## Now / Next / Later

| Horizon | Item | Why now | Evidence of done |
| --- | --- | --- | --- |
| Now | Maintainer gate and verified label | Prevents unverified merges while the project moves fast | `verify.mjs` record + `verified` label + review log |
| Now | Close or re-scope issues #8, #2, #10, #5, #4 | The tracker must reflect reality | Each issue has a code/release/decision comment |
| Now | Publish the prepared 0.0.65 or fold it into 0.0.66 | Version files already claim 0.0.65 | Tag, artifacts, checksums, release notes |
| Next | Run evidence linkage | Completes the core research loop | Link shows run record and artifact; real-window scenario |
| Next | OCR / scanned PDF path | Real papers are scanned | OCR result with confidence and failure states |
| Next | Experiment comparison and rerun | Reproducibility needs comparison | Two runs diffed by metrics/artifacts |
| Later | Plugin marketplace with trust levels | Ecosystem without blind integrations | Permissioned install + provenance |
| Later | Performance and large-project budgets | Real projects outgrow the demo | Measured budgets on a fixture |
| Later | Signed installers and auto-update | 1.0 distribution trust | Update + rollback evidence |

## Quality metrics

Track these in the sweep report; a drop blocks a release claim.

- CI pass rate on `main` and on the last 20 pushes.
- PRs merged with a verification record / total merged PRs (target 100%).
- Visible flows with a real-window scenario / visible flows shipped.
- Open P0 and P1 bugs (target 0 at release).
- Startup time to interactive on the reference machine.
- Project open and index time for the large fixture.
- Frontend bundle size and Rust release binary size.
- Test counts by layer (Rust, frontend, Go, Python example, E2E).
- Docs freshness: files whose behavior changed without a doc update.
- Release cadence and rollback count.

## Feature review rubric

Score each proposal 0–2 per criterion; record the reason, not only the total.

| Criterion | 0 | 1 | 2 |
| --- | --- | --- | --- |
| Real user problem | Invented/demo | Plausible, no evidence | Repeated user evidence |
| Product fit | Contradicts local-first/provenance | Neutral | Strengthens a pillar |
| Scope | Unbounded rewrite | Large but sliceable | One verifiable slice |
| Architecture fit | Second data model | Some duplication | Reuses domain model |
| Verification | Cannot test | Unit tests only | Code + real-window evidence |
| Distribution | Dev-only | Works in checkout | Works from packaged install |
| Security/privacy | Expands trust blindly | Documented risk | Permissioned, local-first |
| Maintenance cost | New platform/runtime burden | Moderate | Low, owned |
| Opportunity cost | Displaces M1 | Neutral | Accelerates M1 |

Recommend implement only when the total is at least 13/18 and no criterion is 0.
A score is a conversation starter, not a veto; the owner decides.

## Issue assessment snapshot (2026-12-03)

These are inputs, not decisions. The Planner verifies each against `origin/main`
before recommending closure.

| Issue | Title | Preliminary read | Next action |
| --- | --- | --- | --- |
| #8 | Apply Agent proposals safely | README/CHANGELOG indicate the apply flow shipped in 0.0.64; verify exact acceptance criteria | Verify on `main`; close with evidence or list remaining gaps |
| #2 | Per-runtime model/reasoning/tool/plugin configuration | Model and reasoning settings appear shipped; tools/plugins/MCP discovery may remain | Split shipped vs missing; keep the missing slice |
| #10 | Aggregated hint colors and multi-target positioning | Specific UI defect; likely still open | Reproduce in the real window; schedule if confirmed |
| #5 | Theory/code selection context menus | Menus shipped; AI submenu and some bidirectional flows may remain | Audit against acceptance criteria; re-scope |
| #4 | Theory-code workspace refactor and connectors | Broad visual/connector work; overlaps #10 | Keep as an umbrella; do not merge unrelated slices |

## Risks

- **Agent runtime fragmentation.** Six runtimes with different capability
  surfaces; a feature verified on one may be broken on another. Mitigation:
  capability matrix + fixture + real probe per runtime.
- **Untrusted local execution.** Community PRs, plugins, and agents can execute
  code. Mitigation: isolated worktrees, permission prompts, no secrets,
  disposable VM for untrusted code.
- **Windows-only evidence.** Linux packaging and ACP apply are less verified.
  Mitigation: explicit platform matrix and "not verified" labels.
- **Solo-maintainer bandwidth.** Automation can amplify mistakes. Mitigation:
  small changes, exact-SHA verification, lessons, and owner review for
  destructive/high-risk actions.
- **Scope creep.** A research IDE attracts general IDE requests. Mitigation:
  the rubric and the M1 loop.
- **OCR quality expectations.** OCR is probabilistic. Mitigation: confidence,
  language limits, and an explicit "verify the source" state.
- **Data longevity.** `project.yaml` and `theory/links.yaml` will evolve.
  Mitigation: schema versioning and migration tests before 0.1.

## Open questions

1. Which platform is the release gate for 0.1: Windows only, or Windows +
   Linux parity?
2. Is collaboration ever in scope, or is Heron permanently single-researcher
   local-first?
3. What is the trust model for the plugin marketplace: curated only, or
   community with permission prompts?
4. Is auto-update opt-in, and what telemetry (if any) is acceptable?
5. How long must old project schemas remain readable?
6. Which agent runtime is the reference for capability verification?

## Change log

- 2026-12-03: Initial roadmap written with the maintainer automation setup.

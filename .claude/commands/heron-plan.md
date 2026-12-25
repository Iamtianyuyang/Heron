---
description: Run one Heron long-term planning and feature-review cycle; update maintainer/ROADMAP.md and produce a decision memo.
argument-hint: "[optional focus, e.g. \"0.1 exit criteria\"]"
allowed-tools: Bash, Read, Grep, Glob, Edit, Write, Agent
---

Run one Heron planning cycle. Focus: `$ARGUMENTS` (optional).

1. Read `maintainer/PLAYBOOK.md`, `maintainer/ROADMAP.md`,
   `docs/PRODUCT.md`, `README.md`, `CHANGELOG.md`, `LESSONS.md`, and the
   relevant architecture/subsystem docs.
2. Gather evidence: `git fetch origin --prune --tags`, `gh issue list --state
   all`, `gh release list`, recent `git log`, and CI/release status.
3. Use the `heron-planner` subagent for the cycle:
   `Agent(subagent_type: "heron-planner", prompt: "Run one planning cycle. Focus: <focus>. Follow maintainer/PLAYBOOK.md and your planner rules. Update maintainer/ROADMAP.md only when the evidence supports a change, then return a decision memo.")`.
   If the subagent type is unavailable, execute the planner rules directly.
4. Evaluate every open feature issue with the feature rubric. Mark issues that
   are already implemented on `origin/main` for closure, with evidence.
5. Do not implement feature code, merge PRs, or publish releases. Hand
   correctness/security findings to the Steward.
6. End with a decision memo: roadmap changes, recommended next actions,
   rejected/deferred items with reasons, and evidence. If nothing changed, say
   so.

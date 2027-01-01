---
description: Run one Heron maintenance sweep (issues, PRs, Discord, cleanup, release) under the maintainer playbook.
argument-hint: "[all|issues|prs|discord|cleanup|release|dry-run]"
allowed-tools: Bash, Read, Grep, Glob, Edit, Write, Agent
---

Run one Heron maintenance sweep in mode `$ARGUMENTS` (default `all`).

1. Read `tools/maintainer/PLAYBOOK.md`, `tools/maintainer/STATE.json`,
   `tools/maintainer/BLACKLIST.md`, `tools/maintainer/REVIEW-LOG.md`, `AGENTS.md`, and
   `LESSONS.md`. Product direction and acceptance live outside this repository,
   in the outer workspace `QUALITY.md` and `ORIGIN.md` (`../../../QUALITY.md` and
   `../../../ORIGIN.md` from this file, `../QUALITY.md` and `../ORIGIN.md` from
   the repository root). Do not gate work on a planning record kept here.
2. Use the `heron-steward` subagent for the sweep:
   `Agent(subagent_type: "heron-steward", prompt: "Execute one maintenance sweep in mode <mode>. Follow tools/maintainer/PLAYBOOK.md exactly. <dry-run instruction if applicable>")`.
   If the subagent type is unavailable in this session, execute the same
   playbook directly and say so in the report.
3. In `dry-run` mode, do not post comments, merge, publish, push, or edit
   repository files; produce the report only.
4. Do not invent work when there are no issues, PRs, or messages. Report
   "no change" and stop.
5. End with the compact report from the playbook, including evidence paths and
   URLs.

---
version: 1
slug: "frontend-src-app-app-tsx"
primary_target: "frontend/src/app/app.tsx"
related_targets: ["frontend/src/app/styles.css"]
---

# Surface brief — Heron workspace

## Scope and mode

Operate. The main desktop workspace: module and symbol navigation, source/theory reading, experiment controls and results, paper case, settings, and agent entry. Redesign replaces the incumbent visual world; product truth and behavior stay.

## Audience and job

Researchers and research engineers reading scientific code. They need to know which theory, test, and run applies to the selected function, ask their local coding agent in that context, and run the real experiment without losing the evidence trail.

## Constraints

Local, offline-first; Chinese UI; Tauri + React + Ant Design; no accounts or cloud. Agent identity must come from real saved configuration, never from a fabricated detection result. Evidence status, run status, and validation status stay separate. No fake runs, papers, or agent replies.

## Direction contract

THESIS: Read code as a marked-up journal page: every source span carries a margin of theory, test, and run evidence, and the local agent writes into that margin instead of interrupting the work.

OWN-WORLD: Cool paper #F6F7F9 and near-white sheets, ink #171A1C, rubric red #B8342A, pencil blue #395C8C, hairline #C9CED6. Reading in a serif voice, interface in a compact grotesque, source in monospace. Evidence blocks are ruled margin notes with red/blue sign lines, not floating cards; corners stay square.

STORY: The reader selects a function and immediately sees which claim it implements, which test covers it, and what the latest run proved. The agent prompt is always present; asking it opens a real local session with the current function context.

FIRST VIEWPORT: 64px top bar: HERON and module identity at left, the agent prompt with a pencil-blue rule in the centre-right, paper/settings at right. Below: 196px index column, a flexible source sheet, and a 352px margin evidence column. Source lines linked to evidence are highlighted in pencil blue; margin notes carry numbered signs; the agent note is a red-ruled entry with real evidence counts.

FORM: Marginalia, position 1 of 7 grounded directions, chosen as IMPECCABLE’S PICK; seed: 3c6b3e71622e25fd. The picked sketch at `.impeccable/mocks/decision/model-pick.html` is the composition authority.

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance.

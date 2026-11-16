# Workspace surface brief

## Scope

Operate. A desktop research IDE and Coding Agent workbench for one local project.
Three core areas — algorithm modules, source beside mathematical principles, and
research experiments — plus a persistent, dockable Coding Agent panel that works
across all three. Applying Agent changes, reports, commits, tool-log streaming,
and project runs are not implemented; the interface labels those gaps.

## Direction contract

THESIS: The research project is one movable instrument panel: resources, modules,
source, math, experiment evidence, and the Coding Agent sit in the same physical
workspace and can be rearranged by the researcher. It refuses the marketing
hero/card stack and the decorated IDE chrome.

OWN-WORLD: Warm-white app ground (`#f7f7f4`), pure-white panels, hairlines instead
of decorative shadows, one deep-blue accent from the Heron mark, compact MiSans
interface type, a Monaco code surface with a mono stack, 6-8px control radii,
Dockview splits and tabs. No warm cream cards, orange CTA, teal identity, pastel
timeline, glass, or elevation.

STORY: Open a project, scan its resources and algorithm modules, read source
beside the theory that explains it, inspect experiment files, and ask the local
Coding Agent with the selected code and theory as context. Primary navigation
keeps the same working state while the center surface changes. Unimplemented
evidence is named, never invented.

FIRST VIEWPORT: A 54px global top bar with the Heron mark, a project dropdown
switcher, centered 工作台/算法/实验/文档 navigation, and working search, Agent, and
settings actions. Below it: a 232px left group tabbing project resources and
algorithm modules, a single center panel with source tabs and an optional
source/math split, a 360px full-height Coding Agent, and a collapsible output
drawer; 26px status bar with cursor line. Primary action: open project, switch
surface, or ask the Agent.

FORM: Docked Vue 3 workspace built with Dockview and Monaco, visually adapted from
the Cursor and Linear DESIGN.md references. seed: none (pinned) "界面围绕算法模块、源码与数学原理、科研实验三个核心区域设计。技术栈为 Tauri 2 + Vue 3 + TypeScript，使用 Dockview 构建工作区。将 Coding Agent 对话窗口作为右侧常驻、可停靠的面板。Monaco：源码与 Diff 阅读。"

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance

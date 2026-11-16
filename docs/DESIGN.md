# Design

## Surface and stance

Heron's workspace is an Operate surface: a desktop research project opened as one
real folder. The accepted composition is `.impeccable/mocks/decision/assigned.html`
(2026-11-16). The implementation keeps its light desktop-editor shell, cool
neutral surfaces, deep-blue accent, compact type, and side-by-side evidence. It
deliberately drops the comp's simulated menus, window controls, association card,
run status, and sample conversation; those capabilities do not exist yet, and the
interface names the gap instead.

## Color

| Token | Value | Role |
| --- | --- | --- |
| `--surface-shell` | `#f5f7f8` | Activity rail, explorer ground |
| `--surface-panel` | `#fbfcfc` | Agent column |
| `--surface-raised` | `#ffffff` | Editor, theory, dialogs |
| `--ink` | `#263c43` | Body text |
| `--ink-strong` | `#10262e` | Headings and selected files |
| `--muted` | `#5f777e` | Secondary text, labels, placeholders |
| `--line` | `#e0e8e9` | Hairline separators |
| `--line-strong` | `#ccd9db` | Inputs and dialog borders |
| `--accent` | `#08466d` | Primary action, selection, focus, theory links |
| `--accent-soft` | `#eaf2f8` | Selection fills and quiet hover |
| `--danger` | `#8a3b32` | Read errors, permission requests |
| `--danger-soft` | `#f8efed` | Error surfaces |

The accent comes from the deep blue in the Heron mark. There is no second accent;
syntax colors are code semantics, not brand color. Depth is a hairline border plus
one soft offset shadow on the Agent composer and dialog.

## Type

- Interface: `MiSans`, then `Segoe UI`, `PingFang SC`, `Microsoft YaHei`,
  `Noto Sans SC`, and the system sans stack. MiSans is used when installed;
  otherwise the interface falls back to the system Chinese sans. No hosted font.
- Code, paths, counts, and measurements: `Consolas`, `SFMono-Regular`,
  `Cascadia Mono`, `Courier New`. The CodeMirror editor uses the same stack and
  the code colors defined in its theme extension.
- Base 13px; panel labels 11px tracked uppercase; metadata 10–11px; code 12.5px
  on a 22px line; Markdown body 12.5px/1.75; Markdown h1 18px, h2 13px.
- Chinese interface copy is written as Chinese, with spaces around Latin terms.
  Long headings keep `word-break: keep-all` so a short title does not split inside
  a word.

## Layout

- App bar 46px; status bar 26px.
- Workspace columns: 46px activity rail, 280px Agent, 196px explorer, fluid code
  editor, 300px theory.
- At 1180px the theory panel collapses; at 1000px the explorer collapses. Panels
  that closed automatically reopen when the window grows. The rail toggles each
  panel manually.
- 4px spacing grid for dense controls, 8–14px padding inside panels, 18px theory
  gutters. Hairline separators do the grouping; cards are used only for the Agent
  composer, permission requests, and settings.
- The start screen is a two-column statement plus a real project-layout index, not
  a card grid. It is the only surface with a large display heading.

## Components

- **App bar:** logo, wordmark, project name, real Git branch/revision or an honest
  "未初始化项目仓库" chip, open/close project, settings.
- **Activity rail:** folder, book, Agent, settings; 36px targets; the active panel
  is tinted, not outlined.
- **Explorer:** project name, client-side filter, expandable real tree, file type
  badges, root path, missing top-level directories, truncation note.
- **Editor:** open-file tabs, real path breadcrumb, and a lazily loaded
  CodeMirror 6 view. It is read-only through `EditorState.readOnly`, with line
  numbers, active-line highlight, selection, Python/Markdown syntax highlighting,
  and default keyboard navigation; the cursor line feeds the status bar. Missing
  files, binary files, and files over 2 MiB get named errors with retry.
- **Theory:** one tab per real `theory/*.md` file; Markdown headings, lists, links,
  inline code, and LaTeX through KaTeX. A bottom note states that theory-to-code
  associations are not recorded yet.
- **Agent:** configured adapter name, single-turn transcript, streamed text,
  permission options from the adapter, cancel, display-only proposed changes. No
  Apply button exists because application is not implemented.
- **Settings dialog:** Agent program and arguments, Python interpreter, read-only
  data and plugin roots. The Agent program is the first focus target.
- **Status bar:** project Git state, read-only notice, loaded file language and
  encoding, active line, and local/preview mode.

## Motion

One authored moment: the streaming caret blinks while an Agent response arrives.
Tree chevrons rotate in 160ms ease-out; panel toggles are instant. All animation
is removed under `prefers-reduced-motion`. The interface has no entrance
animations that could hide content.

## Content rules

- Use real project data in Tauri mode. Browser preview data is labeled and cannot
  be mistaken for project evidence.
- Label absent capabilities in place: no mock associations, no mock run status,
  no mock conversation, no mock success counts.
- Errors name the file or action and the recovery. Buttons use verbs.
- English project documentation, Chinese interface copy.

## Assets

- Logo: `assets/brand/icons/logo-128.png`, project-owned brand asset.
- Favicon: `frontend/public/favicon.png`, copied from
  `assets/brand/icons/logo-32.png`; same project-owned mark.
- No generated imagery ships in this surface.

## Accessibility

- Visible `:focus-visible` ring on the accent; inset ring on the code scroller.
- Controls carry accessible names; icon-only buttons have titles and labels.
- Text contrast uses the ink/muted tokens on white or shell; placeholder text uses
  the muted token, not the faint token.
- The CodeMirror content is focusable and keyboard-navigable with arrows, Home,
  End, PageUp, and PageDown; its selection and active line feed the status bar,
  and the content carries `aria-readonly="true"`.
- Dialogs use `role="dialog"`, `aria-modal`, Escape to close, and focus the Agent
  program field.

## Not in this slice

Project creation/import, project lock, file editing, theory-to-code associations,
project experiment runs, PDF reading, plugin browsing, parameter forms, run
history, and artifact export. The code that owns these gaps lives in the backend
or is still to be built; the frontend does not fake them.

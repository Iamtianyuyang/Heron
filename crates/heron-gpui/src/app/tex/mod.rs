//! Native paper inserts and manuscript editor share the existing source pane.
use super::*;
use gpui::{ClickEvent, MouseButton};
use gpui_component::input::{Editor, EditorState};
use heron_app::{StickyAnchor, StickyChange, StickyNote, WritingContext};
use serde::{Deserialize, Serialize};

mod columns;
mod formula;
mod inserts;
mod links;
mod manuscript;
#[cfg(test)]
mod tests;
mod wires;

const MANUSCRIPT: &str = "theory/main.tex";
const TEMPLATE: &str =
    "\\documentclass{article}\n\\begin{document}\n\\section{Method}\n\n\\end{document}\n";

#[derive(Default)]
pub(super) struct Desk {
    pub(super) open: bool,
    columns: columns::Columns,
    widths: Option<columns::Widths>,
    discard: bool,
    pending_path: Option<String>,
    draft: Option<Manuscript>,
    preview: Option<Preview>,
    running: bool,
    xetex: bool,
    error: Option<String>,
    cutting: bool,
    moving: Option<String>,
    folded: HashSet<String>,
    actual_size: std::collections::HashMap<String, ScrollHandle>,
    hidden: bool,
    paper_math: std::cell::RefCell<formula::PaperMath>,
    show_tools: Option<String>,
    insert: Option<Insert>,
    scroll: ScrollHandle,
    pair: Option<Binding>,
    hits: Vec<Hit>,
    pub(super) saving: bool,
    guide: Option<u32>,
    reveal: Option<String>,
    ports: std::cell::RefCell<Vec<wires::Port>>,
}

struct Field {
    state: Entity<EditorState>,
    _watch: gpui::Subscription,
}
impl Field {
    fn new(
        value: String,
        manuscript: bool,
        window: &mut Window,
        cx: &mut Context<HeronApp>,
    ) -> Self {
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(manuscript)
                // A code editor would append an extra ] after a typed \[ ... \].
                .auto_close(manuscript)
                .soft_wrap(true)
                .default_value(value)
        });
        let watch = cx.subscribe_in(
            &state,
            window,
            |app, _, _: &gpui_component::input::InputEditsEvent, _, cx| {
                app.tex.discard = false;
                app.tex.pair = None;
                cx.notify()
            },
        );
        Self {
            state,
            _watch: watch,
        }
    }
    fn text(&self, cx: &gpui::App) -> String {
        self.state.read(cx).text().to_string()
    }
    fn focus(&self, window: &mut Window, cx: &mut Context<HeronApp>) {
        self.state.update(cx, |s, cx| s.focus(window, cx));
    }
    fn view(&self, label: &'static str, font: f32, line: f32) -> AnyElement {
        Editor::new(&self.state)
            .aria_label(label)
            .appearance(false)
            .bordered(false)
            .font_family(code_font())
            .text_size(px(font))
            .line_height(px(line))
            .h_full()
            .into_any_element()
    }
}
struct Manuscript {
    path: String,
    field: Field,
    file: Option<EditorDocument>,
    original: String,
}
struct Preview {
    text: String,
    build: Arc<heron_app::latex::Build>,
    pdf: Arc<PdfDocument>,
    image: Arc<RenderImage>,
    page: usize,
    zoom: f32,
    spot: Option<heron_app::latex::Location>,
    scroll: ScrollHandle,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Mode {
    Source,
    Rendered,
    Both,
}
struct Insert {
    field: Field,
    id: Option<String>,
    anchor: StickyAnchor,
    mode: Mode,
    targets: Vec<Target>,
    original: String,
    stamp: heron_app::StickyStamp,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Target {
    path: String,
    hash: String,
    first: usize,
    last: usize,
}
#[derive(Clone, Serialize, Deserialize)]
enum Record {
    Formula {
        text: String,
        mode: Mode,
        targets: Vec<Target>,
    },
    Passage {
        start: usize,
        end: usize,
        target: Target,
    },
}
#[derive(Clone)]
struct Hit {
    id: String,
    anchor: StickyAnchor,
    record: Record,
}
enum Binding {
    Formula,
    Passage { start: usize, end: usize },
}
const PREFIX: &str = "heron:latex/1\n";
impl Record {
    fn read(note: &StickyNote) -> Option<Self> {
        let r = serde_json::from_str(note.body.strip_prefix(PREFIX)?).ok()?;
        match (&note.anchor, &r) {
            (StickyAnchor::Paper { .. }, Self::Formula { .. }) => Some(r),
            (StickyAnchor::Source { path, .. }, Self::Passage { start, end, .. })
                if start < end && path.to_ascii_lowercase().ends_with(".tex") =>
            {
                Some(r)
            }
            _ => None,
        }
    }
    fn body(&self) -> String {
        format!(
            "{PREFIX}{}",
            serde_json::to_string(self).expect("serializable TeX record")
        )
    }
}
pub(super) fn is_record(note: &StickyNote) -> bool {
    Record::read(note).is_some()
}
impl Desk {
    pub(super) fn focused(&self, window: &Window, cx: &gpui::App) -> bool {
        let field = if self.open {
            self.draft.as_ref().map(|d| &d.field)
        } else {
            self.insert.as_ref().map(|i| &i.field)
        };
        field.is_some_and(|f| f.state.read(cx).focus_handle(cx).is_focused(window))
    }
    pub(super) fn selecting_code(&self) -> bool {
        self.pair.is_some()
    }
    pub(super) fn editing_insert(&self) -> bool {
        self.insert.is_some()
    }
    pub(super) fn expanded(&self) -> bool {
        self.open || self.cutting || self.insert.is_some()
    }
}
fn tool(
    id: impl Into<String>,
    label: impl Into<String>,
    active: bool,
    cx: &mut Context<HeronApp>,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
) -> AnyElement {
    sized_tool(tokens::CAPTION, id, label, active, cx, action)
}
fn sized_tool(
    font_size: f32,
    id: impl Into<String>,
    label: impl Into<String>,
    active: bool,
    cx: &mut Context<HeronApp>,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
) -> AnyElement {
    let label: String = label.into();
    tool_button(
        font_size,
        id,
        (label.clone(), label),
        active,
        false,
        cx,
        action,
    )
}
/// A saved insert's own control. The accessible name states the action, and
/// `quiet` keeps the compact hairline in the muted paper ink so a reading
/// insert does not compete with its formula or source text.
fn insert_option_tool(
    id: impl Into<String>,
    label: impl Into<String>,
    aria: &'static str,
    quiet: bool,
    cx: &mut Context<HeronApp>,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
) -> AnyElement {
    tool_button(
        tokens::CAPTION,
        id,
        (label.into(), aria.to_owned()),
        false,
        quiet,
        cx,
        action,
    )
}
fn tool_button(
    font_size: f32,
    id: impl Into<String>,
    (label, aria): (String, String),
    active: bool,
    quiet: bool,
    cx: &mut Context<HeronApp>,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
) -> AnyElement {
    let id = id.into();
    let button = div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id.clone())
        .role(gpui::Role::Button)
        .aria_label(aria)
        .cursor_pointer()
        .flex_none()
        .h(px(26.))
        .px(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(tokens::GRID))
        .text_size(px(font_size))
        .text_color(rgb(if active {
            tokens::ACCENT
        } else if quiet {
            tokens::MUTED
        } else {
            TEXT
        }))
        .when(active, |b| {
            b.bg(rgb(tokens::NAV_SELECTED))
                .font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .hover(move |b| {
            b.bg(if active {
                rgb(tokens::ACCENT_SOFT)
            } else {
                rgba(tokens::HOVER_RGBA)
            })
        })
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .child(label);
    design::controls::press_button(
        button,
        cx.listener(move |app, _: &ClickEvent, w, cx| action(app, w, cx)),
    )
    .immediate_feedback()
    .into_any_element()
}
fn row() -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .min_w(px(0.))
        .px(px(8.))
        .py(px(4.))
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(MUTED))
}
impl HeronApp {
    fn tex_message(&mut self, message: impl Into<String>, tone: Tone, cx: &mut Context<Self>) {
        self.status = Status {
            message: message.into(),
            tone,
        };
        cx.notify()
    }
    pub(super) fn guard_tex(&mut self, cx: &mut Context<Self>) -> bool {
        if self.tex.saving
            || self.tex.insert.is_some()
            || self
                .tex
                .draft
                .as_ref()
                .is_some_and(|d| d.field.text(cx) != d.original)
        {
            self.tex_message(
                "请先保存或取消当前插入内容，或打开 LaTeX 处理手稿改动",
                Tone::Warn,
                cx,
            );
            return true;
        }
        false
    }
    pub(super) fn request_tex_file(&mut self, path: &str, cx: &mut Context<Self>) -> bool {
        if self.center_view != CenterView::Document
            || self.canvas.active
            || self.document.is_none()
            || !path.to_ascii_lowercase().ends_with(".tex")
        {
            return false;
        }
        self.tex.pending_path = Some(path.to_owned());
        cx.notify();
        true
    }
    pub(super) fn prepare_tex(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tex.ports.get_mut().clear();
        if let Some(path) = self.tex.pending_path.take() {
            self.open_tex(path, w, cx)
        }
    }
    pub(super) fn tex_keys(
        &mut self,
        e: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.center_view != CenterView::Document || self.search_open || self.shell_menu_open() {
            return;
        }
        if e.keystroke.key == "escape" && self.tex.dragging_columns() {
            self.tex.columns.cancel();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if e.keystroke.key == "escape"
            && self.tex.pair.is_none()
            && !self.tex.saving
            && self
                .tex
                .insert
                .as_ref()
                .is_some_and(|d| d.id.is_none() && d.field.text(cx).trim().is_empty())
        {
            self.tex.insert = None;
            w.focus(&self.root_focus, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if e.keystroke.key == "escape"
            && (self.tex.cutting || self.tex.pair.is_some() || !self.tex.hits.is_empty())
        {
            self.tex.cutting = false;
            self.tex.moving = None;
            self.tex.pair = None;
            self.tex.hits.clear();
            cx.stop_propagation();
            cx.notify()
        } else if e.keystroke.modifiers.control && e.keystroke.key == "s" && self.tex.focused(w, cx)
        {
            if self.tex.open {
                self.save_tex(cx)
            } else if self.insert_needs_confirmation(cx) {
                self.tex_message(
                    "插入内容已修改，请核对代码后点击「确认原关联并保存」",
                    Tone::Warn,
                    cx,
                );
            } else {
                self.save_insert(cx)
            }
            cx.stop_propagation()
        }
    }
    /// Scissors state for the seam shelf, which replaces the toolbar button on
    /// wide paired PDF splits.
    pub(in crate::app) fn shelf_cutting(&self) -> bool {
        self.tex.cutting
    }

    pub(in crate::app) fn shelf_toggle_cut(&mut self, cx: &mut Context<Self>) {
        self.toggle_cut(cx);
    }

    pub(super) fn tex_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .flex_none()
            .font_weight(gpui::FontWeight::MEDIUM)
            .bg(gpui::transparent_black())
            .border_1()
            .border_color(gpui::transparent_black())
            .rounded(px(tokens::CONTROL_RADIUS))
            .px(px(2.));
        if !self.tex.open && self.document.as_ref().is_some_and(|d| d.pdf.is_some()) {
            if !self.tool_shelf_visible() {
                bar = bar.child(sized_tool(
                    self.nav_font,
                    "tex-cut",
                    if self.tex.cutting {
                        "取消剪开"
                    } else {
                        "剪开"
                    },
                    self.tex.cutting,
                    cx,
                    |a, _, cx| a.toggle_cut(cx),
                ));
            }
            if self.has_inserts() {
                bar = bar.child(sized_tool(
                    self.nav_font,
                    "tex-original",
                    if self.tex.hidden {
                        "显示插入内容"
                    } else {
                        "原文"
                    },
                    self.tex.hidden,
                    cx,
                    |a, _, cx| {
                        if a.tex.insert.is_none() {
                            a.tex.hidden = !a.tex.hidden;
                            a.tex.cutting = false;
                            a.tex.moving = None;
                            cx.notify()
                        } else {
                            a.tex_message("请先保存或取消当前插入内容", Tone::Warn, cx)
                        }
                    },
                ))
            }
        }
        if self.tex.open && self.reading_pair.is_some() {
            for (enabled, id, label) in [(false, "tex-stack", "上下"), (true, "tex-three", "三栏")]
            {
                bar = bar.child(sized_tool(
                    self.nav_font,
                    id,
                    label,
                    self.tex.columns.enabled == enabled,
                    cx,
                    move |a, _, cx| {
                        if a.guard_panel_toggle(cx) {
                            return;
                        }
                        a.tex.columns.enabled = enabled;
                        if enabled {
                            a.reveal_pair_side(true, cx);
                        }
                        cx.notify();
                    },
                ))
            }
        }
        bar.child(sized_tool(
            self.nav_font,
            "tex-writing",
            "LaTeX",
            self.tex.open && self.reading_pair.is_none(),
            cx,
            |a, w, cx| {
                if a.tex.open {
                    a.close_tex(w, cx);
                    return;
                }
                let path = a
                    .tex
                    .draft
                    .as_ref()
                    .map(|d| d.path.clone())
                    .unwrap_or_else(|| {
                        if a.session
                            .as_ref()
                            .is_some_and(|s| s.root().join("main.tex").is_file())
                        {
                            "main.tex".into()
                        } else {
                            MANUSCRIPT.into()
                        }
                    });
                a.open_tex(path, w, cx)
            },
        ))
        .into_any_element()
    }
}

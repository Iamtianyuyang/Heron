use super::*;
use commands::RedirectAccess;

#[derive(Clone, Copy)]
enum Feedback {
    Blank,
    Current(usize),
    Duplicate(usize),
    Unavailable,
    Ready { target: usize, paper: bool },
}

impl Feedback {
    fn hint(self) -> &'static str {
        match self {
            Self::Blank => "松开空白处取消 · 保留原连线",
            Self::Current(_) => "当前端点 · 请换一个块",
            Self::Duplicate(_) => "目标已有关联 · 保留原连线",
            Self::Unavailable => "端点不可用 · 保留原连线",
            Self::Ready { paper: true, .. } => "松开改接论文端 · 代码端不变 · Esc 取消",
            Self::Ready { paper: false, .. } => "松开改接代码端 · 论文端不变 · Esc 取消",
        }
    }
}

pub(super) struct Redirect {
    selection: records::PendingLink,
    revision: u64,
    generation: u64,
    paper: u64,
    hint: Option<&'static str>,
    target: Option<ports::CustomPortSelection>,
}

impl Redirect {
    pub(super) fn id(&self) -> &str {
        &self.selection.id
    }

    pub(super) fn hint(&self) -> &'static str {
        self.hint.unwrap_or("拖到新的论文块或代码块 · Esc 取消")
    }

    pub(super) fn dragging(&self) -> bool {
        self.hint.is_some()
    }

    pub(super) fn update(&mut self, overlay: &Overlay, position: Point<Pixels>, window: &Window) {
        let target = overlay
            .replace_target(position, window)
            .and_then(|index| overlay.port_selection(index));
        self.hint = Some(overlay.redirect_target(self.id(), target.as_ref()).hint());
        if self.target != target {
            self.target = target;
        }
    }

    pub(super) fn finish(
        &self,
        app: &mut HeronApp,
        overlay: &Overlay,
        position: Point<Pixels>,
        moved: bool,
        window: &Window,
        cx: &mut Context<HeronApp>,
    ) {
        if app.pdf_generation != self.paper
            || app.session.as_ref().is_none_or(|session| {
                session.generation() != self.generation
                    || session.state().registry_revision != self.revision
            })
            || !self.selection.is_current(app)
            || app.redirect_access(self.id()) != RedirectAccess::Editable
        {
            return;
        }
        if !moved && !self.dragging() {
            app.select_link(self.id(), cx);
            return;
        }
        let target = overlay
            .replace_target(position, window)
            .and_then(|index| overlay.port_selection(index));
        let result = overlay.redirect_target(self.id(), target.as_ref());
        let Feedback::Ready { target, .. } = result else {
            app.status = Status {
                tone: Tone::PaperCancelled,
                message: result.hint().into(),
            };
            return;
        };
        if app.locate_drag_wire(self.id(), cx) {
            if let Some(selection) = overlay.port_selection(target) {
                app.rewire_endpoint(self.id(), &selection.endpoint, &selection.key, cx);
            }
        }
    }
}

impl HeronApp {
    pub(super) fn locate_drag_wire(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.selected_link.as_deref() != Some(id) {
            if !self.select_link_in_memory(id, cx) {
                return false;
            }
            self.prepare_pair_route(cx);
        }
        self.located_wire(id)
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn start_redirect(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let access = self.redirect_access(id);
        if access != RedirectAccess::Editable {
            if access == RedirectAccess::SelectOnly && self.selected_link.as_deref() != Some(id) {
                if !self.locate_drag_wire(id, cx) {
                    return;
                }
                self.save_current_reading_selection();
            }
            if let Some(pair) = &mut self.reading_pair {
                pair.anchors.blocks.refusal = Some(id.to_owned());
            }
            self.status = Status {
                tone: Tone::Warn,
                message: "无法改接 · 请检查草稿、批注、证据或研究断点".into(),
            };
            cx.notify();
            return;
        }
        let (Some(session), Some(editor)) = (&self.session, &self.editor) else {
            return;
        };
        let redirect = Redirect {
            selection: records::PendingLink::new(self, editor, id.to_owned(), None),
            revision: session.state().registry_revision,
            generation: session.generation(),
            paper: self.pdf_generation,
            hint: None,
            target: None,
        };
        self.start_wire_drag(Origin::Curve(Box::new(redirect)), position, window, cx);
    }
}

impl Overlay {
    fn redirect_wire(&self, id: &str) -> Option<&overlay::Wire> {
        self.wires.iter().find(|wire| {
            wire.id == id
                && wire.stroke != density::Stroke::Omitted
                && self.ports[wire.paper].enabled
                && self.ports[wire.code].enabled
        })
    }

    fn redirect_target(&self, id: &str, target: Option<&ports::CustomPortSelection>) -> Feedback {
        let Some(wire) = self.redirect_wire(id) else {
            return Feedback::Unavailable;
        };
        let Some(target) = target else {
            return Feedback::Blank;
        };
        let Some(index) = self.find_port(&target.key) else {
            return Feedback::Unavailable;
        };
        let wire_keys = self.key_pair(wire);
        if target.key == wire_keys.0 || target.key == wire_keys.1 {
            return Feedback::Current(index);
        }
        let paper = target.endpoint.paper;
        let pair = if paper {
            (target.key.clone(), wire_keys.1)
        } else {
            (wire_keys.0, target.key.clone())
        };
        if self.wires.iter().any(|other| self.key_pair(other) == pair) {
            Feedback::Duplicate(index)
        } else {
            Feedback::Ready {
                target: index,
                paper,
            }
        }
    }

    fn preview_target(
        &self,
        redirect: &Redirect,
        position: Point<Pixels>,
        window: &Window,
    ) -> Option<ports::CustomPortSelection> {
        if !window.last_input_was_keyboard() {
            return self
                .painted_target(window)
                .and_then(|index| self.port_selection(index));
        }
        let target = redirect.target.as_ref()?;
        let pane = self.targets.get(usize::from(!target.endpoint.paper))?;
        let visible = pane.bounds.intersect(&pane.content_mask.bounds);
        if window.mouse_position() != position || !visible.contains(&position) {
            return None;
        }
        let index =
            ports::wire_drop_keyed(&self.ports, &self.keys, position, target.endpoint.paper)?;
        (self.key(index) == target.key).then(|| self.port_selection(index))?
    }

    pub(super) fn preview_redirect(
        &self,
        app: &HeronApp,
        redirect: &Redirect,
        position: Point<Pixels>,
        window: &mut Window,
    ) -> Option<overlay::Snap> {
        if !redirect.dragging() {
            return None;
        }
        let wire = self.redirect_wire(redirect.id())?;
        // A redraw may rebuild or reorder the visible ports between pointer events.
        let target = self.preview_target(redirect, position, window);
        match self.redirect_target(redirect.id(), target.as_ref()) {
            Feedback::Ready { target, .. } => return Some(self.redirect_snap(wire, target, None)),
            Feedback::Current(target) => {
                return Some(self.redirect_snap(wire, target, Some("当前端点")))
            }
            Feedback::Duplicate(target) => {
                return Some(self.redirect_snap(wire, target, Some("已有关联")))
            }
            _ => {}
        }
        let source = if position.x < self.targets.get(1)?.bounds.left() {
            wire.code
        } else {
            wire.paper
        };
        if let Some(path) = self.free_route(app, source, position).build(1.5, true) {
            window.paint_path(path, rgb(MUTED));
        }
        None
    }
}

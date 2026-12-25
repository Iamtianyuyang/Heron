use super::*;
use crate::app::reading_pair::PdfTool;
use gpui::{MouseButton, Point};
use heron_pdf::{NormalizedPoint, TextMatch};
use std::cell::Cell;

mod input;
mod loading;
#[cfg(test)]
mod tests;
mod view;

pub(in crate::app) use loading::TextRequest;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    generation: u64,
    page: usize,
    paired: bool,
}

enum Layer {
    Waiting,
    Empty,
    Failed,
    Ready(Arc<PageText>),
}

struct Drag {
    start: NormalizedPoint,
    end: NormalizedPoint,
    anchor: Option<usize>,
    released: bool,
}

pub(in crate::app) struct Reader {
    pub(in crate::app) focus: FocusHandle,
    target: Option<Target>,
    loading: bool,
    epoch: u64,
    layer: Layer,
    bounds: Cell<Option<Bounds<Pixels>>>,
    drag: Option<Drag>,
    selected: Option<(Range<usize>, TextMatch)>,
}

impl Reader {
    pub(in crate::app) fn new(cx: &Context<HeronApp>) -> Self {
        Self {
            focus: cx.focus_handle(),
            target: None,
            loading: false,
            epoch: 0,
            layer: Layer::Waiting,
            bounds: Cell::default(),
            drag: None,
            selected: None,
        }
    }

    pub(in crate::app) fn clear(&mut self) {
        self.drag = None;
        self.selected = None;
    }

    pub(in crate::app) fn hint(&self) -> &'static str {
        match self.layer {
            Layer::Waiting => "正在准备文字…",
            Layer::Empty => "本页没有可选文字",
            Layer::Failed => "无法读取本页文字",
            Layer::Ready(_) if self.selected.is_some() => "Ctrl+C 复制 · Esc 取消选择",
            Layer::Ready(_) => "拖选文字 · Ctrl+C 复制",
        }
    }

    pub(in crate::app) fn show_hint(&self) -> bool {
        self.selected.is_some() || matches!(self.layer, Layer::Empty | Layer::Failed)
    }
}

impl HeronApp {
    pub(in crate::app) fn current_pdf_text_selection(
        &self,
    ) -> Option<(Vec<heron_pdf::NormalizedRect>, String)> {
        self.pdf_text
            .selected
            .as_ref()
            .map(|(_, matched)| (matched.rects.clone(), matched.text.clone()))
    }

    pub(in crate::app) fn pdf_text_highlight_between(
        &self,
        start: heron_pdf::NormalizedPoint,
        end: heron_pdf::NormalizedPoint,
    ) -> Option<(Vec<heron_pdf::NormalizedRect>, String)> {
        let Layer::Ready(text) = &self.pdf_text.layer else {
            return None;
        };
        let anchor = text.selection_anchor(start)?;
        let range = text.selection_range(anchor, end)?;
        let matched = text.selection(range)?;
        if matched.rects.is_empty() || matched.text.trim().is_empty() {
            return None;
        }
        Some((matched.rects, matched.text))
    }

    pub(in crate::app) fn pdf_text_mode(&self) -> bool {
        self.reading_pair
            .as_ref()
            .is_none_or(|pair| pair.tool == PdfTool::Text)
    }

    pub(in crate::app) fn pdf_wire_mode(&self) -> bool {
        self.reading_pair
            .as_ref()
            .is_some_and(|pair| pair.tool == PdfTool::Wire)
            && self.both_panes_visible()
    }

    pub(in crate::app) fn exit_wire_tool(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.pdf_wire_mode()
            || self.center_view != CenterView::Document
            || !self.root_focus.is_focused(window)
            || self.editing_paper_note()
            || self.choosing_stroke()
            || self.pair_menu_open()
            || self.search_open
            || self.project_prompt_open
            || self.paper_box_active()
            || self.paper_gesture_active()
        {
            return false;
        }
        if let Some(pair) = &mut self.reading_pair {
            pair.leave_wire();
            cx.notify();
        }
        true
    }

    fn selection_target(&self) -> Option<Target> {
        if self.center_view != CenterView::Document || !self.pdf_text_mode() {
            return None;
        }
        let pdf = self.document.as_ref()?.pdf.as_ref()?;
        pdf.pages.get(&pdf.current_page)?;
        Some(Target {
            generation: self.pdf_generation,
            page: pdf.current_page,
            paired: self.reading_pair.is_some(),
        })
    }
}

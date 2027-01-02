use super::*;
use crate::app::sidebar::ContextMenuItem;
use gpui::{MouseButton, Pixels, Point};
use heron_app::{
    AnnotationChange, AnnotationColor, AnnotationPoint, AnnotationShape, PdfAnnotation,
    PdfAnnotationDraft, StickyAnchor,
};
use heron_pdf::NormalizedPoint;
use std::cell::RefCell;
use std::collections::VecDeque;

mod controls;
mod geometry;
mod layer;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum AnnotateTool {
    Highlight,
    Ink,
}

#[derive(Clone, Debug)]
pub(in crate::app) struct InkDraft {
    pub context: AnnotationPageContext,
    pub color: AnnotationColor,
    pub thickness_ppm: u32,
    pub points: Vec<AnnotationPoint>,
}

#[derive(Clone, Debug)]
pub(in crate::app) struct HighlightDraft {
    pub start: NormalizedPoint,
    pub current: NormalizedPoint,
}

struct QueuedAnnotation {
    token: u64,
    change: AnnotationChange,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SelectionToken {
    document: u64,
    page: usize,
    x_ppm: u32,
    y_ppm: u32,
    count: usize,
}

#[derive(Clone, Debug)]
pub(in crate::app) struct AnnotationPageContext {
    pub path: String,
    pub digest: String,
    pub page: u32,
    pub page_count: u32,
}

pub(in crate::app) struct State {
    pub(in crate::app) tool: Option<AnnotateTool>,
    pub(in crate::app) highlight_color: AnnotationColor,
    pub(in crate::app) ink_color: AnnotationColor,
    pub(in crate::app) selected: Option<String>,
    pub(in crate::app) page_bounds: RefCell<Option<gpui::Bounds<Pixels>>>,
    pub(in crate::app) visible_page_bounds: RefCell<Option<gpui::Bounds<Pixels>>>,
    pub(in crate::app) bar_bounds: RefCell<Option<gpui::Bounds<Pixels>>>,
    /// 模式提示条压在页面上，页面捕获层要放行落在它身上的点击。
    pub(in crate::app) mode_chip_bounds: RefCell<Option<gpui::Bounds<Pixels>>>,
    pub(in crate::app) ink: Option<InkDraft>,
    pub(in crate::app) highlight: Option<HighlightDraft>,
    /// 高亮是一次性工具；保存完成时用它决定状态栏是否提醒“工具已退出”。
    pub(in crate::app) one_shot_notice: bool,
    queued: VecDeque<QueuedAnnotation>,
    active_write: Option<u64>,
    serial: u64,
    dismissed_selection: RefCell<Option<SelectionToken>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tool: None,
            highlight_color: AnnotationColor::Yellow,
            ink_color: AnnotationColor::Red,
            selected: None,
            page_bounds: RefCell::new(None),
            visible_page_bounds: RefCell::new(None),
            bar_bounds: RefCell::new(None),
            mode_chip_bounds: RefCell::new(None),
            ink: None,
            highlight: None,
            one_shot_notice: false,
            queued: VecDeque::new(),
            active_write: None,
            serial: 0,
            dismissed_selection: RefCell::new(None),
        }
    }
}

pub(super) fn highlight_fill(color: AnnotationColor) -> u32 {
    match color {
        AnnotationColor::Yellow => 0xFDE04752,
        AnnotationColor::Green => 0x4ADE8048,
        AnnotationColor::Pink => 0xF472B650,
        AnnotationColor::Blue => 0x60A5FA4C,
        AnnotationColor::Red => 0xFB718540,
        AnnotationColor::Charcoal => 0x9CA3AF40,
    }
}

pub(super) fn ink_color(color: AnnotationColor) -> u32 {
    match color {
        AnnotationColor::Red => 0xDC2626,
        AnnotationColor::Blue => 0x2563EB,
        AnnotationColor::Charcoal => 0x1F2937,
        AnnotationColor::Yellow => 0xCA8A04,
        AnnotationColor::Green => 0x16A34A,
        AnnotationColor::Pink => 0xDB2777,
    }
}

pub(super) fn swatch_color(color: AnnotationColor) -> u32 {
    match color {
        AnnotationColor::Yellow => 0xFACC15,
        AnnotationColor::Green => 0x22C55E,
        AnnotationColor::Pink => 0xEC4899,
        AnnotationColor::Blue => 0x3B82F6,
        AnnotationColor::Red => 0xEF4444,
        AnnotationColor::Charcoal => 0x374151,
    }
}

pub(super) fn recolor_palette(is_ink: bool) -> Vec<AnnotationColor> {
    if is_ink {
        vec![
            AnnotationColor::Red,
            AnnotationColor::Blue,
            AnnotationColor::Charcoal,
            AnnotationColor::Yellow,
        ]
    } else {
        vec![
            AnnotationColor::Yellow,
            AnnotationColor::Green,
            AnnotationColor::Pink,
            AnnotationColor::Blue,
        ]
    }
}

impl HeronApp {
    pub(in crate::app) fn pdf_annotation_context(&self) -> Option<AnnotationPageContext> {
        let document = self.document.as_ref()?;
        let pdf = document.pdf.as_ref()?;
        let digest = document.pdf_digest.as_deref()?;
        if !document.is_pdf
            || document.error.is_some()
            || pdf.error.is_some()
            || !pdf.pages.contains_key(&pdf.current_page)
            || digest.len() != 64
        {
            return None;
        }
        let page = u32::try_from(pdf.current_page).ok()?.checked_add(1)?;
        let page_count = u32::try_from(pdf.document.page_count()).ok()?;
        (page <= page_count).then(|| AnnotationPageContext {
            path: document.path.clone(),
            digest: digest.to_owned(),
            page,
            page_count,
        })
    }

    #[allow(dead_code)]
    pub(in crate::app) fn pdf_annotations_busy(&self) -> bool {
        self.pdf_annotations.active_write.is_some() || !self.pdf_annotations.queued.is_empty()
    }

    #[allow(dead_code)]
    pub(in crate::app) fn pdf_annotation_tool(&self) -> Option<AnnotateTool> {
        self.pdf_annotations.tool
    }

    pub(in crate::app) fn page_annotations(&self) -> Vec<PdfAnnotation> {
        let Some(context) = self.pdf_annotation_context() else {
            return Vec::new();
        };
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let mut list: Vec<PdfAnnotation> = session
            .annotations()
            .iter()
            .filter(|note| {
                note.matches_page(
                    &context.path,
                    &context.digest,
                    context.page,
                    context.page_count,
                )
            })
            .cloned()
            .collect();
        for item in &self.pdf_annotations.queued {
            match &item.change {
                AnnotationChange::Recolor { id, color } => {
                    if let Some(note) = list.iter_mut().find(|note| &note.id == id) {
                        note.color = *color;
                    }
                }
                AnnotationChange::Delete { id } => {
                    list.retain(|note| &note.id != id);
                }
                AnnotationChange::Create { draft } => {
                    if draft.page == context.page
                        && draft.page_count == context.page_count
                        && draft.path == context.path
                        && draft.digest == context.digest
                    {
                        list.push(PdfAnnotation {
                            id: format!("pending-{:x}", item.token),
                            path: draft.path.clone(),
                            digest: draft.digest.clone(),
                            page: draft.page,
                            page_count: draft.page_count,
                            color: draft.color,
                            shape: draft.shape.clone(),
                            thickness_ppm: draft.thickness_ppm,
                            excerpt: draft.excerpt.clone(),
                        });
                    }
                }
            }
        }
        list
    }

    pub(in crate::app) fn selected_pdf_annotation(&self) -> Option<PdfAnnotation> {
        let id = self.pdf_annotations.selected.as_deref()?;
        self.page_annotations()
            .into_iter()
            .find(|note| note.id == id)
    }

    pub(in crate::app) fn toggle_annotate_tool(
        &mut self,
        tool: AnnotateTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_paper_navigation(cx) || self.editing_paper_note() {
            return;
        }
        let next = if self.pdf_annotations.tool == Some(tool) {
            None
        } else {
            Some(tool)
        };
        self.cancel_sticky_placement(cx);
        self.cancel_paper_box(cx);
        if let Some(pair) = self.reading_pair.as_mut() {
            pair.cancel_wire_drag();
        }
        self.pdf_annotations.ink = None;
        self.pdf_annotations.highlight = None;
        self.pdf_annotations.selected = None;
        self.pdf_annotations.tool = next;
        self.pdf_annotations.highlight_color = match next {
            Some(AnnotateTool::Highlight)
                if !matches!(
                    self.pdf_annotations.highlight_color,
                    AnnotationColor::Yellow
                        | AnnotationColor::Green
                        | AnnotationColor::Pink
                        | AnnotationColor::Blue
                ) =>
            {
                AnnotationColor::Yellow
            }
            _ => self.pdf_annotations.highlight_color,
        };
        self.status = Status {
            tone: Tone::Info,
            message: match next {
                Some(AnnotateTool::Highlight) => {
                    format!(
                        "{}高亮 · 拖选文字，Esc 退出",
                        color_name(self.pdf_annotations.highlight_color)
                    )
                }
                Some(AnnotateTool::Ink) => format!(
                    "{}手写笔 · 按住拖动，Esc 取消当前笔画",
                    color_name(self.pdf_annotations.ink_color)
                ),
                None => "已退出标注工具".into(),
            },
        };
        window.prevent_default();
        cx.notify();
    }

    pub(in crate::app) fn place_annotate_sticky(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pdf_annotations.tool = None;
        self.pdf_annotations.selected = None;
        self.pdf_annotations.ink = None;
        self.pdf_annotations.highlight = None;
        if let Some(anchor) = self.annotate_paper_sticky_anchor(position) {
            self.open_paper_sticky_anchor(anchor, window, cx);
            return;
        }
        self.open_sticky_at(position, window, cx);
    }

    pub(in crate::app) fn clear_annotate_tool(&mut self, cx: &mut Context<Self>) {
        if self.pdf_annotations.tool.is_none()
            && self.pdf_annotations.ink.is_none()
            && self.pdf_annotations.highlight.is_none()
        {
            return;
        }
        self.pdf_annotations.tool = None;
        self.pdf_annotations.ink = None;
        self.pdf_annotations.highlight = None;
        self.status = Status {
            tone: Tone::Info,
            message: "已退出标注工具".into(),
        };
        cx.notify();
    }

    /// 页面捕获层先于元素命中运行；浮条和模式提示是页面上的界面，不能当成画布。
    pub(in crate::app) fn annotation_press_blocked(&self, position: Point<Pixels>) -> bool {
        let bar = self.pdf_annotations.bar_bounds.borrow();
        let chip = self.pdf_annotations.mode_chip_bounds.borrow();
        self.editing_paper_note()
            || self.sticky_hit_needed()
            || self.sidebar_context_menu_open()
            || bar.as_ref().is_some_and(|rect| rect.contains(&position))
            || (self.pdf_annotations.tool.is_some()
                && chip.as_ref().is_some_and(|rect| rect.contains(&position)))
    }

    pub(in crate::app) fn arm_annotate_sticky(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pdf_annotations.tool = None;
        self.pdf_annotations.ink = None;
        self.pdf_annotations.highlight = None;
        self.pdf_annotations.selected = None;
        self.toggle_sticky(window, cx);
        cx.notify();
    }

    pub(in crate::app) fn highlight_pdf_selection(
        &mut self,
        color: AnnotationColor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(context) = self.pdf_annotation_context() else {
            return false;
        };
        let Some((rects, excerpt)) = self.current_pdf_text_selection() else {
            return false;
        };
        let rects = geometry::rects_from_text(&rects);
        if rects.is_empty() {
            return false;
        }
        let token = selection_token(self);
        if let Some(token) = token {
            *self.pdf_annotations.dismissed_selection.borrow_mut() = Some(token);
        }
        self.pdf_annotations.highlight_color = color;
        let excerpt: String = excerpt.chars().take(240).collect();
        self.queue_annotation(
            AnnotationChange::Create {
                draft: PdfAnnotationDraft {
                    path: context.path,
                    digest: context.digest,
                    page: context.page,
                    page_count: context.page_count,
                    color,
                    shape: AnnotationShape::Highlight { rects },
                    thickness_ppm: 0,
                    excerpt,
                },
            },
            window,
            cx,
        );
        self.pdf_text.clear();
        cx.notify();
        true
    }

    pub(in crate::app) fn recolor_pdf_annotation(
        &mut self,
        id: &str,
        color: AnnotationColor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.queue_annotation(
            AnnotationChange::Recolor {
                id: id.to_owned(),
                color,
            },
            window,
            cx,
        );
        cx.notify();
    }

    pub(in crate::app) fn delete_pdf_annotation(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pdf_annotations.selected.as_deref() == Some(id) {
            self.pdf_annotations.selected = None;
        }
        self.queue_annotation(AnnotationChange::Delete { id: id.to_owned() }, window, cx);
        cx.notify();
    }

    pub(in crate::app) fn annotate_paper_sticky_anchor(
        &self,
        position: Point<Pixels>,
    ) -> Option<StickyAnchor> {
        let page = (*self.pdf_annotations.page_bounds.borrow())?;
        let context = self.pdf_annotation_context()?;
        if !page.contains(&position) || page.is_empty() {
            return None;
        }
        let norm = geometry::norm_point(page, position)?;
        Some(StickyAnchor::Paper {
            path: context.path,
            digest: context.digest,
            page: context.page,
            page_count: context.page_count,
            x_ppm: (norm.x * 1_000_000.0).round() as u32,
            y_ppm: (norm.y * 1_000_000.0).round() as u32,
        })
    }

    pub(in crate::app) fn annotate_paper_pin(
        &self,
        anchor: &StickyAnchor,
    ) -> Option<Point<Pixels>> {
        let StickyAnchor::Paper {
            path,
            digest,
            page,
            page_count,
            x_ppm,
            y_ppm,
        } = anchor
        else {
            return None;
        };
        if !self.sticky_matches(anchor) {
            return None;
        }
        let context = self.pdf_annotation_context()?;
        if context.path.as_str() != path.as_str()
            || context.digest.as_str() != digest.as_str()
            || context.page != *page
            || context.page_count != *page_count
        {
            return None;
        }
        let page_bounds = (*self.pdf_annotations.page_bounds.borrow())?;
        if page_bounds.is_empty() {
            return None;
        }
        let position = page_bounds.origin
            + point(
                page_bounds.size.width * (*x_ppm as f32 / 1_000_000.0),
                page_bounds.size.height * (*y_ppm as f32 / 1_000_000.0),
            );
        if !page_bounds.contains(&position) {
            return None;
        }
        if let Some(visible) = *self.pdf_annotations.visible_page_bounds.borrow() {
            if !visible.contains(&position) {
                return None;
            }
        }
        Some(position)
    }

    pub(in crate::app) fn hit_pdf_annotation(
        &self,
        position: Point<Pixels>,
    ) -> Option<PdfAnnotation> {
        let page = (*self.pdf_annotations.page_bounds.borrow())?;
        let visible = self
            .pdf_annotations
            .visible_page_bounds
            .borrow()
            .unwrap_or(page);
        if !visible.contains(&position) || self.pdf_annotations.tool.is_some() {
            return None;
        }
        let session = self.session.as_ref()?;
        for note in self.page_annotations().into_iter().rev() {
            if session.pdf_annotation(&note.id).is_none() {
                continue;
            }
            let hit = match &note.shape {
                AnnotationShape::Highlight { rects } => rects
                    .iter()
                    .map(|rect| geometry::screen_rect(page, *rect))
                    .any(|rect| rect.dilate(px(2.)).contains(&position)),
                AnnotationShape::Ink { points } => geometry::hit_ink(page, points, position),
            };
            if hit {
                return Some(note);
            }
        }
        None
    }

    pub(in crate::app) fn annotation_context_items(
        &self,
        note: &PdfAnnotation,
    ) -> Vec<ContextMenuItem> {
        let is_ink = matches!(note.shape, AnnotationShape::Ink { .. });
        let mut items: Vec<ContextMenuItem> = recolor_palette(is_ink)
            .into_iter()
            .map(|color| {
                let id = note.id.clone();
                let label = if color == note.color {
                    let kind = if is_ink { "笔画" } else { "高亮" };
                    format!("{}{} · 当前", color_name(color), kind)
                } else {
                    color_label(color, is_ink)
                };
                ContextMenuItem::action(label, move |app, window, cx| {
                    app.recolor_pdf_annotation(&id, color, window, cx);
                })
            })
            .collect();
        let id = note.id.clone();
        items.push(ContextMenuItem::dangerous(
            "删除标注",
            move |app, window, cx| {
                app.delete_pdf_annotation(&id, window, cx);
            },
        ));
        items
    }

    pub(in crate::app) fn handle_pdf_annotation_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.sidebar_context_menu_open()
            || self.editing_paper_note()
            || self.canvas.note_marked_range.is_some()
            || self.search_marked_range.is_some()
            || self.editor_marked_range.is_some()
            || self.search_open
            || self.inline_actions_open()
            || self.pair_menu_open()
            || self.choosing_stroke()
            || self.project_prompt_open
        {
            return false;
        }
        let key = &event.keystroke;
        if key.key == "escape"
            && !key.modifiers.control
            && !key.modifiers.platform
            && !key.modifiers.alt
        {
            if self.pdf_annotations.ink.is_some() || self.pdf_annotations.highlight.is_some() {
                self.pdf_annotations.ink = None;
                self.pdf_annotations.highlight = None;
                cx.notify();
                return true;
            }
            if self.pdf_annotations.tool.is_some() {
                self.pdf_annotations.tool = None;
                self.status = Status {
                    tone: Tone::Info,
                    message: "已退出标注工具".into(),
                };
                cx.notify();
                return true;
            }
            if self.pdf_annotations.selected.is_some() {
                self.pdf_annotations.selected = None;
                cx.notify();
                return true;
            }
            return false;
        }
        if matches!(key.key.as_str(), "delete" | "backspace")
            && !key.modifiers.control
            && !key.modifiers.platform
            && !key.modifiers.alt
            && self.pdf_annotations.selected.is_some()
            && !self.search_open
            && !self.project_prompt_open
            && !self.pair_menu_open()
            && !self.choosing_stroke()
            && !self.research_copy_open()
            && !self.editor_focus.is_focused(window)
            && !self.pdf_text.focus.is_focused(window)
        {
            if let Some(id) = self.pdf_annotations.selected.clone() {
                self.delete_pdf_annotation(&id, window, cx);
            }
            return true;
        }
        false
    }

    pub(in crate::app) fn queue_annotation(
        &mut self,
        change: AnnotationChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.is_none() {
            return;
        }
        self.pdf_annotations.serial = self.pdf_annotations.serial.wrapping_add(1);
        let token = self.pdf_annotations.serial;
        self.pdf_annotations
            .queued
            .push_back(QueuedAnnotation { token, change });
        self.pump_annotation_queue(window, cx);
    }

    fn pump_annotation_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        loop {
            if self.pdf_annotations.active_write.is_some() {
                return;
            }
            let Some(next) = self.pdf_annotations.queued.front() else {
                return;
            };
            let token = next.token;
            let change = next.change.clone();
            let Some(session) = self.session.as_ref() else {
                return;
            };
            let stamp = session.annotation_stamp();
            let write = match session.prepare_annotation_change(&stamp, change) {
                Ok(write) => write,
                Err(error) => {
                    self.pdf_annotations
                        .queued
                        .retain(|item| item.token != token);
                    self.annotation_error(error.to_string(), cx);
                    continue;
                }
            };
            self.pdf_annotations.active_write = Some(token);
            let task = cx.background_executor().spawn(async move { write.run() });
            cx.spawn_in(window, async move |this, cx| {
                let result = task.await;
                let _ = this.update_in(cx, |app, window, cx| {
                    app.finish_queued_annotation(token, result, window, cx);
                });
            })
            .detach();
            return;
        }
    }

    fn finish_queued_annotation(
        &mut self,
        token: u64,
        result: Result<heron_app::AnnotationReceipt, heron_app::AppError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pdf_annotations
            .queued
            .retain(|item| item.token != token);
        self.pdf_annotations.active_write = None;
        let outcome = match result {
            Ok(receipt) => self
                .session
                .as_mut()
                .map(|session| session.finish_annotation_write(receipt))
                .unwrap_or_else(|| Err(heron_app::AppError::Validation("项目已关闭。".into()))),
            Err(error) => Err(error),
        };
        match outcome {
            Ok(_) => {
                if self.pdf_annotations.queued.is_empty() {
                    let one_shot = std::mem::take(&mut self.pdf_annotations.one_shot_notice);
                    self.status = Status {
                        tone: Tone::Success,
                        message: if one_shot {
                            "已划高亮并保存 · 需要继续划重点时再点「高亮」".into()
                        } else {
                            "PDF 标注已保存 · Ctrl+Z 可撤销".into()
                        },
                    };
                }
            }
            Err(error) => {
                self.pdf_annotations.one_shot_notice = false;
                self.annotation_error(error.to_string(), cx);
            }
        }
        self.pump_annotation_queue(window, cx);
        cx.notify();
    }

    pub(in crate::app) fn annotation_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.status = Status {
            tone: Tone::Error,
            message,
        };
        cx.notify();
    }

    pub(in crate::app) fn copy_current_pdf_selection(&self, cx: &mut Context<Self>) {
        if let Some((_, text)) = self.current_pdf_text_selection() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
            if let Some(token) = selection_token(self) {
                *self.pdf_annotations.dismissed_selection.borrow_mut() = Some(token);
            }
        }
    }
}

fn selection_token(app: &HeronApp) -> Option<SelectionToken> {
    let (rects, _) = app.current_pdf_text_selection()?;
    let first = rects.first()?;
    let pdf = app.document.as_ref()?.pdf.as_ref()?;
    Some(SelectionToken {
        document: app.pdf_generation,
        page: pdf.current_page,
        x_ppm: (first.x * 1_000_000.0).round() as u32,
        y_ppm: (first.y * 1_000_000.0).round() as u32,
        count: rects.len(),
    })
}

fn color_name(color: AnnotationColor) -> &'static str {
    match color {
        AnnotationColor::Yellow => "黄色",
        AnnotationColor::Green => "绿色",
        AnnotationColor::Pink => "粉色",
        AnnotationColor::Blue => "蓝色",
        AnnotationColor::Red => "红色",
        AnnotationColor::Charcoal => "墨色",
    }
}

pub(super) fn color_label(color: AnnotationColor, is_ink: bool) -> String {
    let name = color_name(color);
    if is_ink {
        format!("改为{name}笔画")
    } else {
        format!("改为{name}高亮")
    }
}

//! `app.rs` 拆出的搜索输入元素。

use super::*;

pub(crate) struct SearchInputElement {
    pub(super) app: gpui::Entity<HeronApp>,
}

pub(crate) struct SearchInputPrepaint {
    pub(super) line: ShapedLine,
    pub(super) cursor: PaintQuad,
}

impl Element for SearchInputElement {
    type RequestLayoutState = ();
    type PrepaintState = SearchInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(24.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let display_text: SharedString = if app.search_query.is_empty() {
            match app.search_mode {
                SearchMode::QuickOpen => "输入文件名，快速打开…".into(),
                SearchMode::Content => "搜索区域、笔记和文件内容（内容至少 2 个字符）…".into(),
                SearchMode::Associations => "按原文、源码路径、符号、行号或批注查找关联…".into(),
                SearchMode::Symbols => "搜索当前文件的类、函数、方法…".into(),
            }
        } else {
            app.search_query.clone().into()
        };
        let color = if app.search_query.is_empty() {
            rgb(FAINT).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if app.search_query.is_empty() {
            0
        } else {
            app.search_cursor.min(app.search_query.len())
        };
        let cursor_x = line.x_for_index(cursor_index);
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(ACCENT),
        );
        SearchInputPrepaint { line, cursor }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).search_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        prepaint
            .line
            .paint(
                bounds.origin,
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        if focus_handle.is_focused(window) {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.search_last_layout = Some(line);
            app.search_last_bounds = Some(bounds);
        });
    }
}

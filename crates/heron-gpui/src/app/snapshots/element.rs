//! 快照面板的按钮与文本输入元素。

use super::super::{design, HeronApp};
use super::*;
pub(crate) fn snapshot_button<F>(
    label: impl Into<SharedString>,
    selector: &'static str,
    primary: bool,
    enabled: bool,
    action: F,
    cx: &mut Context<HeronApp>,
) -> AnyElement
where
    F: Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
{
    let label = label.into();
    let danger = selector == "snapshot-confirm-restore";
    let fill = if danger {
        tokens::DANGER
    } else {
        tokens::ACCENT
    };
    let (border, background, color) = if primary && enabled {
        (rgb(fill), rgb(fill), tokens::PANEL)
    } else if !enabled {
        (
            rgba(tokens::BORDER_RGBA),
            rgb(tokens::ACCENT_SOFT),
            tokens::DISABLED,
        )
    } else {
        (rgba(tokens::BORDER_RGBA), rgb(tokens::PANEL), tokens::TEXT)
    };
    let button = div()
        .id(selector)
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .debug_selector(move || selector.to_string())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .px_2()
        .rounded(px(tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(border)
        .bg(background)
        .text_size(px(tokens::BODY))
        .font_weight(if primary {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(color))
        .child(label);
    if !enabled {
        return button.aria_description("不可用").into_any_element();
    }
    let button = button.cursor_pointer();
    let button = if primary && !danger {
        button.hover(|style| style.bg(rgb(tokens::ACCENT_HOVER)))
    } else if primary {
        button.hover(|style| style.opacity(0.88))
    } else {
        button.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
    };
    let action = design::controls::press_button(
        button,
        cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }),
    );
    if primary { action.on_accent() } else { action }.into_any_element()
}

pub(crate) struct SnapshotInputElement {
    pub(crate) app: Entity<HeronApp>,
}

pub(crate) struct SnapshotInputPrepaint {
    pub(crate) line: ShapedLine,
    pub(crate) selection: Option<PaintQuad>,
    pub(crate) cursor: PaintQuad,
    pub(crate) scroll_x: gpui::Pixels,
}

impl Element for SnapshotInputElement {
    type RequestLayoutState = ();
    type PrepaintState = SnapshotInputPrepaint;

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
        // 这四个文件按归位表判在应用层，等到拆出视图代码时再共用 design::layout。
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(22.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let text = app.snapshot_field_text().to_owned();
        let placeholder = app
            .snapshot_ui
            .active_field
            .unwrap_or(SnapshotField::ForkName)
            .placeholder();
        let display_text: SharedString = if text.is_empty() {
            placeholder.into()
        } else {
            text.clone().into()
        };
        let display_color = if text.is_empty() {
            rgb(tokens::DISABLED).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_boundary(&text, app.snapshot_ui.cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(tokens::ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.snapshot_field_selection_bytes(&text)
                .filter(|range| range.end > range.start)
                .and_then(|range| {
                    let start_x = (line.x_for_index(range.start) - scroll_x).max(px(0.));
                    let end_x = (line.x_for_index(range.end) - scroll_x).max(start_x);
                    (end_x > start_x).then(|| {
                        fill(
                            Bounds::from_corners(
                                point(bounds.left() + start_x, bounds.top() + px(2.)),
                                point(bounds.left() + end_x, bounds.bottom() - px(2.)),
                            ),
                            rgba((tokens::ACCENT << 8) | 51),
                        )
                    })
                })
        };
        SnapshotInputPrepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).snapshot_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        if let Some(selection) = &prepaint.selection {
            window.paint_quad(selection.clone());
        }
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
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
        let scroll_x = prepaint.scroll_x;
        self.app.update(cx, |app, _| {
            app.snapshot_ui.last_layout = Some(line);
            app.snapshot_ui.last_bounds = Some(bounds);
            app.snapshot_ui.last_scroll_x = scroll_x;
        });
    }
}

pub(crate) fn snapshot_kind_label(kind: SnapshotChangeKind) -> &'static str {
    match kind {
        SnapshotChangeKind::OnlyInSnapshot => "仅在快照中",
        SnapshotChangeKind::AddedLater => "后来新增",
        SnapshotChangeKind::Changed => "已变化",
    }
}

pub(crate) fn short_snapshot_id(id: &str) -> &str {
    id.get(..10).unwrap_or(id)
}

pub(crate) fn format_snapshot_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let value = bytes as f64;
    if value >= GIB {
        format!("{:.2} GiB", value / GIB)
    } else if value >= MIB {
        format!("{:.2} MiB", value / MIB)
    } else if value >= KIB {
        format!("{:.1} KiB", value / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[test]
fn snapshot_size_picks_the_readable_unit() {
    assert_eq!(format_snapshot_size(0), "0 B");
    assert_eq!(format_snapshot_size(900), "900 B");
    assert_eq!(format_snapshot_size(1024), "1.0 KiB");
    assert_eq!(format_snapshot_size(1536), "1.5 KiB");
    assert_eq!(format_snapshot_size(1_048_576), "1.00 MiB");
    assert_eq!(format_snapshot_size(106_115_481), "101.20 MiB");
    assert_eq!(format_snapshot_size(2 * 1024 * 1_048_576), "2.00 GiB");
}

#[test]
pub(crate) fn changing_snapshot_clears_restore_intent_and_keeps_session_history() {
    let snapshot = |id: &str| ProjectSnapshot {
        id: id.to_owned(),
        records: None,
        files: Default::default(),
        bytes: 0,
        branch: None,
        revision: None,
        dirty: false,
    };
    let mut ui = SnapshotUiState::default();
    ui.record_snapshot(snapshot("first"));
    ui.record_snapshot(snapshot("second"));
    ui.record_snapshot(snapshot("second"));
    assert_eq!(ui.history.len(), 2);
    assert_eq!(ui.history[0].1.id, "second");
    ui.selected.push("src/main.rs".into());
    ui.confirming_restore = true;
    ui.select_base(ui.history[1].1.clone());
    assert_eq!(ui.base.as_ref().unwrap().id, "first");
    assert!(ui.selected.is_empty());
    assert!(!ui.confirming_restore);
    assert_eq!(ui.history[0].1.id, "second");
}

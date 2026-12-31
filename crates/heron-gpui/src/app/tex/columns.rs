//! Session-only manuscript layout. Neither divider writes the paper reader's split.
use super::*;

// 1152 px of available width after the rails; below that the triple falls back
// to the compact layout, and `resolve` recovers the remembered ratios above it.
const MIN_SOURCE: f32 = 360.;
const MIN_PDF: f32 = 372.;
const MIN_CODE: f32 = 420.;

#[derive(Clone, Copy)]
pub(in crate::app) struct Widths {
    pub(in crate::app) source: Pixels,
    pub(in crate::app) pair: Pixels,
    total: Pixels,
}
#[derive(Clone, Copy)]
struct Drag {
    right: bool,
    start: Pixels,
    initial: Widths,
    ratios: Option<(f32, f32)>,
}

#[derive(Default)]
pub(super) struct Columns {
    pub(super) enabled: bool,
    ratios: Option<(f32, f32)>,
    drag: Option<Drag>,
}
impl Columns {
    fn resolve(&self, total: Pixels) -> Option<Widths> {
        if !self.enabled || total < px(MIN_SOURCE + MIN_PDF + MIN_CODE) {
            return None;
        }
        let (left, right) = self.ratios.unwrap_or((0.32, 0.66));
        let pair = (total * right).clamp(px(MIN_SOURCE + MIN_PDF), total - px(MIN_CODE));
        let source = (total * left).clamp(px(MIN_SOURCE), pair - px(MIN_PDF));
        Some(Widths {
            source,
            pair,
            total,
        })
    }
    fn resize(&mut self, widths: Widths, right: bool, delta: Pixels) {
        let (left, pair) = if right {
            (
                widths.source,
                (widths.pair + delta)
                    .clamp(widths.source + px(MIN_PDF), widths.total - px(MIN_CODE)),
            )
        } else {
            (
                (widths.source + delta).clamp(px(MIN_SOURCE), widths.pair - px(MIN_PDF)),
                widths.pair,
            )
        };
        self.ratios = Some((left / widths.total, pair / widths.total));
    }
    pub(super) fn cancel(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.ratios = drag.ratios;
        }
    }
}
impl Desk {
    pub(in crate::app) fn resolve_columns(&self, width: Pixels) -> Option<Widths> {
        if !self.open {
            return None;
        }
        self.columns.resolve(width)
    }
    /// Reference width for the paired source type: the narrower of the source
    /// and code columns times `1.25`, so a wide triple still earns larger type.
    pub(in crate::app) fn paired_type_width(&self) -> Option<f32> {
        self.widths
            .map(|widths| f32::from(widths.source.min(widths.pair - widths.source)) * 1.25)
    }
    pub(in crate::app) fn dragging_columns(&self) -> bool {
        self.columns.drag.is_some()
    }
    pub(in crate::app) fn set_columns(&mut self, widths: Option<Widths>) {
        if self
            .columns
            .drag
            .is_some_and(|drag| widths.is_none_or(|w| w.total != drag.initial.total))
        {
            self.columns.cancel()
        }
        self.widths = widths;
    }
}
impl HeronApp {
    pub(in crate::app) fn tex_dividers(
        &self,
        widths: Widths,
        left: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut overlay = div().absolute().size_full();
        for (right, x, id, label) in [
            (false, widths.source, "tex-divider", "调整手稿与 PDF 宽度"),
            (true, widths.pair, "tex-code-divider", "调整 PDF 与代码宽度"),
        ] {
            let active = self.tex.columns.drag.is_some_and(|d| d.right == right);
            let handle = div()
                .id(id)
                .debug_selector(move || id.to_string())
                .aria_label(label)
                .focusable()
                .tab_stop(true)
                .focus_visible(|s| {
                    s.bg(rgb(tokens::ACCENT_SOFT))
                        .border_1()
                        .border_color(rgb(tokens::ACCENT))
                })
                .on_key_down(cx.listener(move |a, e: &gpui::KeyDownEvent, _, cx| {
                    if e.keystroke.modifiers.modified() || a.tex.dragging_columns() {
                        return;
                    }
                    let columns = &mut a.tex.columns;
                    match e.keystroke.key.as_str() {
                        "left" => columns.resize(widths, right, px(-16.)),
                        "right" => columns.resize(widths, right, px(16.)),
                        "enter" | "space" => columns.ratios = None,
                        _ => return,
                    }
                    cx.stop_propagation();
                    cx.notify()
                }))
                .absolute()
                .left(left + x - px(4.))
                .top(px(if right { 0. } else { 35. }))
                .bottom(px(0.))
                .w(px(8.))
                .cursor_col_resize()
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(rgba((tokens::ACCENT << 8) | 0x24)))
                .when(active, |s| s.bg(rgb(tokens::ACCENT_SOFT)))
                .child(div().w(px(3.)).h(px(28.)).rounded_full().bg(rgb(if active {
                    tokens::ACCENT
                } else {
                    tokens::DISABLED
                })))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, e: &gpui::MouseDownEvent, w, cx| {
                        if app.guard_panel_toggle(cx) {
                            return;
                        }
                        w.prevent_default();
                        cx.stop_propagation();
                        let layout = &mut app.tex.columns;
                        if e.click_count == 2 {
                            layout.ratios = None;
                        } else {
                            layout.drag = Some(Drag {
                                right,
                                start: e.position.x,
                                initial: widths,
                                ratios: layout.ratios,
                            });
                        }
                        cx.notify();
                    }),
                );
            overlay = overlay.child(handle)
        }
        if self.tex.dragging_columns() {
            let app = cx.entity();
            overlay = overlay.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        w.set_window_cursor_style(gpui::CursorStyle::ResizeColumn);
                        let moving = app.clone();
                        w.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase.capture() && moving.read(cx).tex.dragging_columns() {
                                moving.update(cx, |a, cx| {
                                    let columns = &mut a.tex.columns;
                                    if let Some(d) = columns.drag {
                                        if e.pressed_button == Some(MouseButton::Left) {
                                            columns.resize(
                                                d.initial,
                                                d.right,
                                                e.position.x - d.start,
                                            );
                                        } else {
                                            columns.cancel()
                                        }
                                        cx.notify();
                                    }
                                });
                                cx.stop_propagation()
                            }
                        });
                        let end = app.clone();
                        w.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, _, cx| {
                            if phase.capture()
                                && e.button == MouseButton::Left
                                && end.read(cx).tex.dragging_columns()
                            {
                                end.update(cx, |a, cx| {
                                    let columns = &mut a.tex.columns;
                                    if let Some(d) = columns.drag.take() {
                                        columns.resize(d.initial, d.right, e.position.x - d.start);
                                        cx.notify()
                                    }
                                });
                                cx.stop_propagation()
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
        }
        overlay.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_protects_neighbors_and_recovers_after_compact_fallback() {
        let mut c = Columns {
            enabled: true,
            ..Default::default()
        };
        assert!(c.resolve(px(1151.)).is_none());
        let min = c.resolve(px(1152.)).unwrap();
        assert_eq!(min.source, px(360.));
        assert_eq!(min.pair, px(732.));
        assert_eq!(min.total - min.pair, px(420.));
        let initial = c.resolve(px(1450.)).unwrap();
        c.resize(initial, false, px(2000.));
        let a = c.resolve(initial.total).unwrap();
        assert_eq!(a.pair, initial.pair);
        assert_eq!(a.pair - a.source, px(MIN_PDF));
        c.resize(a, true, px(2000.));
        let b = c.resolve(initial.total).unwrap();
        assert_eq!(b.source, a.source);
        assert_eq!(b.total - b.pair, px(MIN_CODE));
        assert!(c.resolve(px(870.)).is_none());
        assert_eq!(c.resolve(initial.total).unwrap().pair, b.pair);
    }
}

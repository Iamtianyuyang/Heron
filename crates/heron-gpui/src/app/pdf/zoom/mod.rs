use super::*;
use gpui::{Point, ScrollEvent};

mod controls;
mod geometry;
#[cfg(test)]
mod tests;

pub(in crate::app) use geometry::reflow_offset;
pub(in crate::app) use geometry::width;
use geometry::zoom_offset;
pub(in crate::app) use geometry::{sheet_left, FIT_LIMIT, INSET};

const MIN: i16 = 50;
const MAX: i16 = 300;
const STEP: i16 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct Zoom(i16);

impl Default for Zoom {
    fn default() -> Self {
        Self(100)
    }
}

impl Zoom {
    fn adjusted(self, delta: i16) -> Self {
        Self(((self.0 + delta).clamp(MIN, MAX) + 2) / 5 * 5)
    }

    pub(in crate::app) fn factor(self) -> f32 {
        f32::from(self.0) / 100.
    }
}

impl HeronApp {
    fn change_pdf_zoom(
        &mut self,
        next: Zoom,
        cursor: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if self.pdf_zoom == next || self.paper_gesture_active() {
            return;
        }
        let Some(pdf) = self.document.as_ref().and_then(|doc| doc.pdf.as_ref()) else {
            return;
        };
        let scroll = self
            .insert_paper_scroll()
            .or_else(|| self.paired_pdf_scroll())
            .unwrap_or(&pdf.scroll);
        let bounds = scroll.bounds();
        let pane = bounds.size.width;
        let focus = cursor.map_or(point(pane * 0.5, px(0.)), |position| {
            position - bounds.origin
        });
        scroll.set_offset(zoom_offset(
            pane,
            scroll.offset(),
            focus,
            self.pdf_zoom.factor(),
            next.factor(),
        ));
        self.pdf_zoom = next;
        cx.notify();
    }

    pub(in crate::app) fn on_pdf_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paper_gesture_active() {
            cx.stop_propagation();
            return;
        }
        let movement = event.delta.pixel_delta(window.line_height());
        if !event.modifiers.control {
            if movement.y != px(0.) && movement.y.abs() >= movement.x.abs() {
                cx.stop_propagation();
                self.scroll_pdf_pages(-f32::from(movement.y), cx);
            }
            return;
        }
        let delta = movement.y;
        if delta == px(0.) {
            return;
        }
        cx.stop_propagation();
        let step = if delta > px(0.) { STEP } else { -STEP };
        self.change_pdf_zoom(self.pdf_zoom.adjusted(step), Some(event.position), cx);
    }

    pub(in crate::app) fn pdf_viewport(
        &self,
        pdf: &PdfViewerState,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let factor = self.pdf_zoom.factor();
        let scroll = self.paired_pdf_scroll().unwrap_or(&pdf.scroll);
        let loading = pdf.error.is_none() && !pdf.pages.contains_key(&pdf.current_page);
        let chip_shown = self.pdf_annotations.tool.is_some();
        let entity = cx.entity();
        div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .when(self.reading_pair.is_none(), |viewport| {
                let scroll = scroll.clone();
                viewport.child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            let previous = scroll.bounds().size.width;
                            let next = bounds.size.width;
                            if previous > px(0.) && next > px(0.) && previous != next {
                                scroll.set_offset(reflow_offset(
                                    previous,
                                    next,
                                    scroll.offset(),
                                    factor,
                                ));
                            }
                        },
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .child(
                div()
                    .id("pdf-scroll")
                    .debug_selector(|| "pdf-scroll".into())
                    .track_scroll(scroll)
                    .size_full()
                    .overflow_scroll()
                    .p(px(INSET))
                    .child(
                        div()
                            .relative()
                            .w(relative(factor))
                            .max_w(px(FIT_LIMIT * factor))
                            .mx_auto()
                            .child(self.pdf_width_probe(cx))
                            .child(self.pdf_page_window(pdf, content, cx)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .when(loading, |layer| {
                        layer
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_features(self.numerals.features())
                            .child(Self::pdf_loading(format!(
                                "正在渲染第 {} 页…",
                                pdf.current_page + 1
                            )))
                    })
                    .on_scroll(cx.listener(Self::on_pdf_scroll)),
            )
            // 标注模式提示挂在视口上而不是页面里：页面自己接管了鼠标事件，
            // 放在页面里的按钮点不到；视口最上层既能看见也能点。
            .when(chip_shown, |viewport| {
                viewport.child(self.annotate_mode_chip(cx))
            })
            .on_children_prepainted(move |children, _, cx| {
                *entity
                    .read(cx)
                    .pdf_annotations
                    .mode_chip_bounds
                    .borrow_mut() = chip_shown.then(|| children.last().copied()).flatten();
            })
    }
}

use super::geometry;
use super::*;
use crate::app::design::{controls, tokens};

const BAR_HEIGHT: f32 = 28.;

pub(super) struct FloatingBar {
    pub origin: Point<Pixels>,
    pub size: gpui::Size<Pixels>,
    pub element: AnyElement,
}

fn bar_button(
    label: &'static str,
    selector: &'static str,
    width: f32,
    text_color: u32,
    entity: &Entity<HeronApp>,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
) -> AnyElement {
    let target = entity.clone();
    div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .role(gpui::Role::Button)
        .flex_none()
        .w(px(width))
        .h(px(20.))
        .rounded(px(tokens::GRID))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(text_color))
        .when(text_color == tokens::ACCENT, |item| {
            item.bg(rgb(tokens::ACCENT_SOFT))
                .font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            target.update(cx, |app, cx| action(app, window, cx));
        })
        .child(label)
        .into_any_element()
}

fn color_dot(
    color: AnnotationColor,
    is_ink: bool,
    selector: String,
    entity: &Entity<HeronApp>,
    action: impl Fn(&mut HeronApp, AnnotationColor, &mut Window, &mut Context<HeronApp>) + 'static,
) -> AnyElement {
    let target = entity.clone();
    div()
        .id(gpui::ElementId::Name(selector.clone().into()))
        .debug_selector(move || selector.clone())
        .role(gpui::Role::Button)
        .aria_label(color_label(color, is_ink))
        .flex_none()
        .w(px(16.))
        .h(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .rounded(px(tokens::GRID))
        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            target.update(cx, |app, cx| action(app, color, window, cx));
        })
        .child(
            div()
                .w(px(3. * tokens::GRID))
                .h(px(3. * tokens::GRID))
                .rounded(px(tokens::GRID))
                .bg(rgb(swatch_color(color)))
                .border_1()
                .border_color(rgba(tokens::BORDER_RGBA)),
        )
        .into_any_element()
}

fn wrap_bar(width: f32, children: Vec<AnyElement>) -> AnyElement {
    tokens::overlay()
        .w(px(width))
        .h(px(BAR_HEIGHT))
        .rounded(px(tokens::CONTROL_RADIUS))
        .flex()
        .items_center()
        .gap(px(2.))
        .px(px(tokens::GRID))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .children(children)
        .into_any_element()
}

impl HeronApp {
    /// 当前标注工具的常驻提示：工具藏在「更多」里，激活后必须在页面上看得见。
    pub(in crate::app) fn annotate_mode_chip(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(tool) = self.pdf_annotations.tool else {
            return div().into_any_element();
        };
        let (label, hint) = match tool {
            AnnotateTool::Highlight => ("高亮模式", "在页面上拖动文字"),
            AnnotateTool::Ink => ("涂鸦模式", "按住拖动绘制"),
        };
        div()
            .id("pdf-annot-mode-chip")
            .debug_selector(|| "pdf-annot-mode-chip".into())
            .absolute()
            .left(px(2. * tokens::GRID))
            .top(px(2. * tokens::GRID))
            .flex()
            .items_center()
            .gap(px(tokens::GRID))
            .px_2()
            .py(px(4.))
            .rounded(px(tokens::CONTROL_RADIUS))
            .bg(rgb(tokens::TEXT))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::PANEL))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(label))
            .child(div().child("·"))
            .child(hint)
            .child(
                div()
                    .id("pdf-annot-mode-exit")
                    .debug_selector(|| "pdf-annot-mode-exit".into())
                    .ml(px(tokens::GRID))
                    .px_1()
                    .rounded(px(3.))
                    .bg(rgb(tokens::PANEL))
                    .text_color(rgb(tokens::TEXT))
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        cx.stop_propagation();
                        app.clear_annotate_tool(cx);
                    }))
                    .child("退出 Esc"),
            )
            .into_any_element()
    }

    pub(in crate::app) fn pdf_annotate_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tool = self.pdf_annotations.tool;
        let note_active = self.sticky_hit_needed();
        let generation = self.pdf_generation;
        let item = |label: &'static str, id: &'static str, active: bool, hint: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .role(gpui::Role::Button)
                .aria_label(hint)
                .aria_selected(active)
                .tooltip(move |_, cx| {
                    cx.new(|_| crate::app::sidebar::NavigationTip(hint.to_owned()))
                        .into()
                })
                .focusable()
                .tab_stop(true)
                .focus_visible(|style| {
                    style.shadow(vec![gpui::BoxShadow::new(
                        px(0.),
                        px(0.),
                        rgb(tokens::ACCENT).into(),
                    )
                    .spread_radius(px(2.))
                    .inset()])
                })
                .flex_none()
                .w(px(controls::TOOL_WIDTH))
                .h(px(controls::TOOL_HEIGHT))
                .rounded(px(tokens::CONTROL_RADIUS))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(if active {
                    tokens::ACCENT
                } else {
                    tokens::MUTED
                }))
                .when(active, |item| {
                    item.bg(rgb(tokens::ACCENT_SOFT))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .when(!active, |item| {
                    item.hover(|style| style.bg(rgb(tokens::BG)).text_color(rgb(tokens::TEXT)))
                })
                .child(label)
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .debug_selector(|| "desk-annotate-group".into())
            .h(px(controls::TOOL_HEIGHT))
            .gap(px(tokens::GRID))
            .text_size(px(tokens::CAPTION))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child({
                let button = item(
                    "高亮",
                    "pdf-annot-highlight",
                    tool == Some(AnnotateTool::Highlight),
                    "直接拖动文字划重点，Esc 退出",
                )
                .on_click(cx.listener(move |app, _, window, cx| {
                    if app.pdf_generation == generation {
                        app.toggle_annotate_tool(AnnotateTool::Highlight, window, cx);
                    }
                }));
                button
            })
            .child({
                let button = item(
                    "涂鸦",
                    "pdf-annot-ink",
                    tool == Some(AnnotateTool::Ink),
                    "在页面上手绘标注，Esc 取消",
                )
                .on_click(cx.listener(move |app, _, window, cx| {
                    if app.pdf_generation == generation {
                        app.toggle_annotate_tool(AnnotateTool::Ink, window, cx);
                    }
                }));
                button
            })
            .child({
                let button = item(
                    "批注",
                    "pdf-annot-note",
                    note_active,
                    "在页面点击放置便签批注，Esc 取消",
                )
                .on_click(cx.listener(move |app, _, window, cx| {
                    if app.pdf_generation == generation {
                        app.arm_annotate_sticky(window, cx);
                    }
                }));
                button
            })
    }

    pub(super) fn pdf_annotation_floating_bar(
        &self,
        entity: &Entity<HeronApp>,
        page: Bounds<Pixels>,
        viewport: Bounds<Pixels>,
    ) -> Option<FloatingBar> {
        *self.pdf_annotations.bar_bounds.borrow_mut() = None;
        if self.editing_paper_note()
            || self.sticky_hit_needed()
            || self.sidebar_context_menu_open()
            || self.pdf_annotations.tool.is_some()
        {
            return None;
        }
        let viewport = page.intersect(&viewport);
        let viewport = if viewport.is_empty() { page } else { viewport };
        if let Some(note) = self.selected_pdf_annotation() {
            let is_ink = matches!(note.shape, AnnotationShape::Ink { .. });
            let colors = recolor_palette(is_ink);
            let mut children = Vec::new();
            for color in &colors {
                let id = note.id.clone();
                children.push(color_dot(
                    *color,
                    is_ink,
                    format!("pdf-annot-recolor-{:?}", color),
                    entity,
                    move |app, color, window, cx| {
                        app.recolor_pdf_annotation(&id, color, window, cx);
                    },
                ));
            }
            let delete_id = note.id.clone();
            children.push(bar_button(
                "删除",
                "pdf-annot-selected-delete",
                36.,
                tokens::DANGER,
                entity,
                move |app, window, cx| app.delete_pdf_annotation(&delete_id, window, cx),
            ));
            let width = 64. + 36. + 22.;
            let anchor = annotation_anchor_bounds(&note, page);
            let origin = geometry::bar_origin(viewport, anchor, size(px(width), px(BAR_HEIGHT)));
            *self.pdf_annotations.bar_bounds.borrow_mut() =
                Some(Bounds::new(origin, size(px(width), px(BAR_HEIGHT))));
            return Some(FloatingBar {
                origin,
                size: size(px(width), px(BAR_HEIGHT)),
                element: wrap_bar(width, children),
            });
        }
        let Some((rects, _)) = self.current_pdf_text_selection() else {
            self.pdf_annotations.dismissed_selection.borrow_mut().take();
            return None;
        };
        let token = super::selection_token(self)?;
        if self
            .pdf_annotations
            .dismissed_selection
            .borrow()
            .as_ref()
            .is_some_and(|dismissed| dismissed == &token)
        {
            return None;
        }
        let first_rect = *rects.first()?;
        let anchor = geometry::union_rects(
            &rects
                .iter()
                .map(|rect| geometry::text_screen_rect(page, *rect))
                .collect::<Vec<_>>(),
        )?;
        let default_color = self.pdf_annotations.highlight_color;
        let mut children = Vec::new();
        children.push(bar_button(
            "高亮",
            "pdf-annot-apply-highlight",
            36.,
            tokens::ACCENT,
            entity,
            move |app, window, cx| {
                app.highlight_pdf_selection(default_color, window, cx);
            },
        ));
        for color in [
            AnnotationColor::Yellow,
            AnnotationColor::Green,
            AnnotationColor::Pink,
            AnnotationColor::Blue,
        ] {
            children.push(color_dot(
                color,
                false,
                format!("pdf-annot-color-{:?}", color),
                entity,
                |app, color, window, cx| {
                    app.highlight_pdf_selection(color, window, cx);
                },
            ));
        }
        let note_point = page.origin
            + point(
                page.size.width * (first_rect.x + first_rect.width * 0.5),
                page.size.height * (first_rect.y + first_rect.height * 0.5),
            );
        children.push(bar_button(
            "批注",
            "pdf-annot-selection-note",
            36.,
            tokens::TEXT,
            entity,
            move |app, window, cx| {
                app.place_annotate_sticky(note_point, window, cx);
            },
        ));
        children.push(bar_button(
            "复制",
            "pdf-annot-copy-selection",
            36.,
            tokens::TEXT,
            entity,
            move |app, _, cx| {
                app.copy_current_pdf_selection(cx);
                app.status = Status {
                    tone: Tone::Success,
                    message: "已复制选中文字".into(),
                };
                cx.notify();
            },
        ));
        let width = 36. + 64. + 36. + 36. + 16.;
        let origin = geometry::bar_origin(viewport, anchor, size(px(width), px(BAR_HEIGHT)));
        *self.pdf_annotations.bar_bounds.borrow_mut() =
            Some(Bounds::new(origin, size(px(width), px(BAR_HEIGHT))));
        Some(FloatingBar {
            origin,
            size: size(px(width), px(BAR_HEIGHT)),
            element: wrap_bar(width, children),
        })
    }
}

fn annotation_anchor_bounds(note: &PdfAnnotation, page: Bounds<Pixels>) -> Bounds<Pixels> {
    match &note.shape {
        AnnotationShape::Highlight { rects } => {
            let bounds: Vec<_> = rects
                .iter()
                .map(|rect| geometry::screen_rect(page, *rect))
                .collect();
            geometry::union_rects(&bounds).unwrap_or(page)
        }
        AnnotationShape::Ink { points } => {
            let mut min_x = f32::MAX;
            let mut min_y = f32::MAX;
            let mut max_x = f32::MIN;
            let mut max_y = f32::MIN;
            for point_ppm in points {
                let position = geometry::screen_point(page, *point_ppm);
                let x = f32::from(position.x);
                let y = f32::from(position.y);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            if min_x > max_x {
                return page;
            }
            Bounds::new(
                point(px(min_x), px(min_y)),
                size(px((max_x - min_x).max(8.)), px((max_y - min_y).max(8.))),
            )
        }
    }
}

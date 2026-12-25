use super::geometry;
use super::*;
use crate::app::design::tokens;
use gpui::{fill, PathBuilder};

struct PaintedStroke {
    points: Vec<Point<Pixels>>,
    color: u32,
    width: Pixels,
}

struct LayerFrame {
    highlights: Vec<(Bounds<Pixels>, AnnotationColor, bool)>,
    strokes: Vec<PaintedStroke>,
    bar: Option<(Point<Pixels>, AnyElement)>,
}

fn ink_width(page_width: Pixels, thickness_ppm: u32) -> Pixels {
    (page_width * (thickness_ppm as f32 / 1_000_000.0)).max(px(1.5))
}

fn default_thickness(page_width: Pixels) -> u32 {
    ((2.0 / f32::from(page_width).max(1.0)) * 1_000_000.0).clamp(800.0, 20_000.0) as u32
}

fn drag_norm_point(
    page: Bounds<Pixels>,
    position: Point<Pixels>,
) -> Option<heron_pdf::NormalizedPoint> {
    if page.is_empty() {
        return None;
    }
    let clamped_x = position.x.clamp(page.left(), page.right());
    let clamped_y = position.y.clamp(page.top(), page.bottom());
    Some(heron_pdf::NormalizedPoint {
        x: (f32::from(clamped_x - page.left()) / f32::from(page.size.width)).clamp(0.0, 1.0),
        y: (f32::from(clamped_y - page.top()) / f32::from(page.size.height)).clamp(0.0, 1.0),
    })
}

impl HeronApp {
    pub(in crate::app) fn pdf_annotation_layer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        gpui::canvas(
            {
                let entity = entity.clone();
                move |page, window, cx| {
                    let app = entity.read(cx);
                    *app.pdf_annotations.page_bounds.borrow_mut() = Some(page);
                    let visible = page.intersect(&window.content_mask().bounds);
                    *app.pdf_annotations.visible_page_bounds.borrow_mut() = Some(visible);
                    let mut highlights = Vec::new();
                    let mut strokes = Vec::new();
                    for note in app.page_annotations() {
                        let selected =
                            app.pdf_annotations.selected.as_deref() == Some(note.id.as_str());
                        match &note.shape {
                            AnnotationShape::Highlight { rects } => {
                                for rect in rects {
                                    highlights.push((
                                        geometry::screen_rect(page, *rect),
                                        note.color,
                                        selected,
                                    ));
                                }
                            }
                            AnnotationShape::Ink { points } => {
                                strokes.push(PaintedStroke {
                                    points: points
                                        .iter()
                                        .map(|point| geometry::screen_point(page, *point))
                                        .collect(),
                                    color: ink_color(note.color),
                                    width: ink_width(page.size.width, note.thickness_ppm),
                                });
                            }
                        }
                    }
                    if let Some(draft) = &app.pdf_annotations.ink {
                        strokes.push(PaintedStroke {
                            points: draft
                                .points
                                .iter()
                                .map(|point| geometry::screen_point(page, *point))
                                .collect(),
                            color: ink_color(draft.color),
                            width: ink_width(page.size.width, draft.thickness_ppm),
                        });
                    }
                    if let Some(draft) = &app.pdf_annotations.highlight {
                        let rects = app
                            .pdf_text_highlight_between(draft.start, draft.current)
                            .map(|(rects, _)| geometry::rects_from_text(&rects))
                            .filter(|rects| !rects.is_empty())
                            .unwrap_or_else(|| {
                                geometry::fallback_highlight_rect(draft.start, draft.current)
                            });
                        for rect in rects {
                            highlights.push((
                                geometry::screen_rect(page, rect),
                                app.pdf_annotations.highlight_color,
                                false,
                            ));
                        }
                    }
                    let bar = app
                        .pdf_annotation_floating_bar(&entity, page, visible)
                        .map(|bar| {
                            let mut element = bar.element;
                            element.prepaint_as_root(bar.origin, bar.size.into(), window, cx);
                            (bar.origin, element)
                        });
                    LayerFrame {
                        highlights,
                        strokes,
                        bar,
                    }
                }
            },
            move |bounds, frame, window, cx| {
                for (rect, color, selected) in &frame.highlights {
                    window.paint_quad(
                        fill(*rect, rgba(highlight_fill(*color))).corner_radii(px(1.5)),
                    );
                    if *selected {
                        window.paint_quad(
                            fill(rect.dilate(px(1.)), rgba(0xFFFFFF00))
                                .border_color(rgb(tokens::ACCENT))
                                .border_widths(px(1.))
                                .corner_radii(px(2.)),
                        );
                    }
                }
                for stroke in &frame.strokes {
                    if stroke.points.len() == 1 {
                        let center = stroke.points[0];
                        let half = stroke.width * 0.75;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    center - point(half, half),
                                    size(half * 2.0, half * 2.0),
                                ),
                                rgb(stroke.color),
                            )
                            .corner_radii(half),
                        );
                    } else if stroke.points.len() > 1 {
                        let mut builder = PathBuilder::stroke(stroke.width);
                        builder.move_to(stroke.points[0]);
                        for point in stroke.points.iter().skip(1) {
                            builder.line_to(*point);
                        }
                        if let Ok(path) = builder.build() {
                            window.paint_path(path, rgb(stroke.color));
                        }
                    }
                }
                if let Some((_, mut element)) = frame.bar {
                    element.paint(window, cx);
                }
                register_layer_events(bounds, &entity, window, cx);
            },
        )
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .size_full()
    }
}

fn register_layer_events(
    page: Bounds<Pixels>,
    entity: &Entity<HeronApp>,
    window: &mut Window,
    _: &mut gpui::App,
) {
    let visible_page = move |app: &HeronApp| {
        app.pdf_annotations
            .visible_page_bounds
            .borrow()
            .unwrap_or(page)
    };
    let on_bar = |app: &HeronApp, position: Point<Pixels>| {
        app.pdf_annotations
            .bar_bounds
            .borrow()
            .as_ref()
            .is_some_and(|rect| rect.contains(&position))
    };
    {
        let entity = entity.clone();
        window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
            if !phase.capture() || !visible_page(&entity.read(cx)).contains(&event.position) {
                return;
            }
            let blocked = {
                let app = entity.read(cx);
                app.editing_paper_note()
                    || app.sticky_hit_needed()
                    || app.sidebar_context_menu_open()
                    || on_bar(&app, event.position)
            };
            if blocked {
                return;
            }
            match (event.button, entity.read(cx).pdf_annotations.tool) {
                (MouseButton::Left, Some(AnnotateTool::Ink)) => {
                    let Some(norm) = drag_norm_point(page, event.position) else {
                        return;
                    };
                    entity.update(cx, |app, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        if app.guard_paper_navigation(cx) {
                            return;
                        }
                        let Some(context) = app.pdf_annotation_context() else {
                            return;
                        };
                        let color = app.pdf_annotations.ink_color;
                        let Some(point_ppm) = AnnotationPoint::from_normalized(norm.x, norm.y)
                        else {
                            return;
                        };
                        app.pdf_annotations.ink = Some(InkDraft {
                            context,
                            color,
                            thickness_ppm: default_thickness(page.size.width),
                            points: vec![point_ppm],
                        });
                        app.pdf_annotations.highlight = None;
                        app.pdf_annotations.selected = None;
                        cx.notify();
                    });
                }
                (MouseButton::Left, Some(AnnotateTool::Highlight)) => {
                    let Some(norm) = drag_norm_point(page, event.position) else {
                        return;
                    };
                    entity.update(cx, |app, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        app.pdf_annotations.highlight = Some(HighlightDraft {
                            start: norm,
                            current: norm,
                        });
                        app.pdf_annotations.ink = None;
                        app.pdf_annotations.selected = None;
                        cx.notify();
                    });
                }
                (MouseButton::Right, None) => {
                    entity.update(cx, |app, cx| {
                        if app.pair_menu_open() || app.research_copy_open() {
                            return;
                        }
                        let hit = app.hit_pdf_annotation(event.position);
                        if let Some(note) = hit {
                            window.prevent_default();
                            cx.stop_propagation();
                            app.pdf_annotations.selected = Some(note.id.clone());
                            let items = app.annotation_context_items(&note);
                            app.open_sidebar_context_menu(
                                event.position,
                                app.root_focus.clone(),
                                items,
                                window,
                                cx,
                            );
                        }
                    });
                }
                (MouseButton::Left, None) => {
                    let text_mode = entity.read(cx).pdf_text_mode();
                    if text_mode {
                        return;
                    }
                    entity.update(cx, |app, cx| {
                        let hit = app.hit_pdf_annotation(event.position);
                        if let Some(note) = hit {
                            window.prevent_default();
                            cx.stop_propagation();
                            app.pdf_annotations.selected = Some(note.id.clone());
                            cx.notify();
                        } else if app.pdf_annotations.selected.is_some() {
                            app.pdf_annotations.selected = None;
                            cx.notify();
                        }
                    });
                }
                _ => {}
            }
        });
    }
    {
        let entity = entity.clone();
        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
            if !phase.capture() {
                return;
            }
            let drawing = {
                let app = entity.read(cx);
                app.pdf_annotations.ink.is_some() || app.pdf_annotations.highlight.is_some()
            };
            if !drawing {
                return;
            }
            cx.stop_propagation();
            entity.update(cx, |app, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    app.pdf_annotations.ink = None;
                    app.pdf_annotations.highlight = None;
                    cx.notify();
                    return;
                }
                if let Some(ink) = &mut app.pdf_annotations.ink {
                    if let Some(norm) = drag_norm_point(page, event.position) {
                        if let Some(candidate) = AnnotationPoint::from_normalized(norm.x, norm.y) {
                            if geometry::push_ink_point(
                                &mut ink.points,
                                candidate,
                                f32::from(page.size.width),
                            ) {
                                cx.notify();
                            }
                        }
                    }
                }
                if let Some(highlight) = &mut app.pdf_annotations.highlight {
                    if let Some(norm) = drag_norm_point(page, event.position) {
                        if norm != highlight.current {
                            highlight.current = norm;
                            cx.notify();
                        }
                    }
                }
            });
        });
    }
    {
        let entity = entity.clone();
        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
            if !phase.capture() || event.button != MouseButton::Left {
                return;
            }
            let drawing = {
                let app = entity.read(cx);
                app.pdf_annotations.ink.is_some() || app.pdf_annotations.highlight.is_some()
            };
            if !drawing {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();
            entity.update(cx, |app, cx| {
                if let Some(mut ink) = app.pdf_annotations.ink.take() {
                    if let Some(norm) = drag_norm_point(page, event.position) {
                        if let Some(last) = AnnotationPoint::from_normalized(norm.x, norm.y) {
                            if ink.points.last() != Some(&last) {
                                ink.points.push(last);
                            }
                        }
                    }
                    if !ink.points.is_empty() {
                        app.queue_annotation(
                            AnnotationChange::Create {
                                draft: PdfAnnotationDraft {
                                    path: ink.context.path,
                                    digest: ink.context.digest,
                                    page: ink.context.page,
                                    page_count: ink.context.page_count,
                                    color: ink.color,
                                    shape: AnnotationShape::Ink { points: ink.points },
                                    thickness_ppm: ink.thickness_ppm,
                                    excerpt: String::new(),
                                },
                            },
                            window,
                            cx,
                        );
                    }
                }
                if let Some(draft) = app.pdf_annotations.highlight.take() {
                    let rects = app
                        .pdf_text_highlight_between(draft.start, draft.current)
                        .map(|(rects, _)| geometry::rects_from_text(&rects))
                        .filter(|rects| !rects.is_empty())
                        .unwrap_or_else(|| {
                            geometry::fallback_highlight_rect(draft.start, draft.current)
                        });
                    if rects.is_empty() {
                        app.status = Status {
                            tone: Tone::Info,
                            message: "请按住拖动一段范围来划重点".into(),
                        };
                        cx.notify();
                    } else if let Some(context) = app.pdf_annotation_context() {
                        app.queue_annotation(
                            AnnotationChange::Create {
                                draft: PdfAnnotationDraft {
                                    path: context.path,
                                    digest: context.digest,
                                    page: context.page,
                                    page_count: context.page_count,
                                    color: app.pdf_annotations.highlight_color,
                                    shape: AnnotationShape::Highlight { rects },
                                    thickness_ppm: 0,
                                    excerpt: String::new(),
                                },
                            },
                            window,
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        });
    }
    {
        let entity = entity.clone();
        window.on_mouse_event(move |_: &gpui::ScrollEvent, phase, _, cx| {
            if !phase.capture() {
                return;
            }
            let drawing = {
                let app = entity.read(cx);
                app.pdf_annotations.ink.is_some() || app.pdf_annotations.highlight.is_some()
            };
            if drawing {
                entity.update(cx, |app, cx| {
                    app.pdf_annotations.ink = None;
                    app.pdf_annotations.highlight = None;
                    cx.notify();
                });
            }
        });
    }
}

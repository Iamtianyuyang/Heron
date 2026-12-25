use super::*;
use gpui::{CursorStyle, Hitbox};
use heron_app::{CodeFramePreview, CodeFrameRange};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResizeEdge {
    Top,
    Bottom,
}

impl ResizeEdge {
    pub(super) fn top(self) -> bool {
        self == Self::Top
    }
}

#[derive(Clone)]
pub(super) struct ResizeBand {
    pub(super) frame: FrameKey,
    pub(super) edge: ResizeEdge,
    pub(super) bar: Bounds<Pixels>,
    pub(super) hit: Bounds<Pixels>,
}

pub(super) struct ResizeHandle {
    pub(super) endpoint_id: String,
    pub(super) anchor: CodeAnchor,
    pub(super) frame: FrameKey,
    pub(super) edge: ResizeEdge,
    pub(super) bar: Bounds<Pixels>,
    pub(super) bounds: Bounds<Pixels>,
    pub(super) hitbox: Hitbox,
    pub(super) color: u32,
}

pub(super) fn code_resize_band(
    bounds: Bounds<Pixels>,
    edge_y: Pixels,
    edge: ResizeEdge,
    viewport: Bounds<Pixels>,
) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
    if bounds.size.width <= px(0.) || viewport.is_empty() {
        return None;
    }
    let width = bounds
        .size
        .width
        .clamp(px(20.), px(40.))
        .min(viewport.size.width);
    let bar_height = px(4.).min(viewport.size.height);
    let hit_height = px(10.).min(viewport.size.height);
    if width <= px(0.) || bar_height <= px(0.) || hit_height <= px(0.) {
        return None;
    }
    let half = width * 0.5;
    let center_x = bounds
        .center()
        .x
        .max(viewport.left() + half)
        .min(viewport.right() - half);
    let gap = px(2.);
    let mut top = if edge.top() {
        if edge_y - gap - bar_height >= viewport.top() {
            edge_y - gap - bar_height
        } else {
            edge_y
        }
    } else if edge_y + gap + bar_height <= viewport.bottom() {
        edge_y + gap
    } else {
        edge_y - bar_height
    };
    top = top.max(viewport.top()).min(viewport.bottom() - bar_height);
    let bar = Bounds::new(point(center_x - half, top), size(width, bar_height));
    let hit_width = (width + px(16.)).max(px(30.)).min(viewport.size.width);
    let hit_half = hit_width * 0.5;
    let hit_center_x = center_x
        .max(viewport.left() + hit_half)
        .min(viewport.right() - hit_half);
    let hit_top = (bar.center().y - hit_height * 0.5)
        .max(viewport.top())
        .min(viewport.bottom() - hit_height);
    let hit = Bounds::new(
        point(hit_center_x - hit_half, hit_top),
        size(hit_width, hit_height),
    );
    Some((bar, hit))
}

fn handle_distance(position: Point<Pixels>, bar: Bounds<Pixels>) -> f32 {
    let center = bar.center();
    let dx = f32::from(position.x - center.x);
    let dy = f32::from(position.y - center.y);
    dx * dx + dy * dy
}

impl Overlay {
    pub(super) fn resize_handle_at(
        &self,
        position: Point<Pixels>,
        window: &Window,
    ) -> Option<&ResizeHandle> {
        self.resize_handles
            .iter()
            .filter(|handle| {
                handle.hitbox.contains(&position) && handle.hitbox.is_hovered_at(position, window)
            })
            .min_by(|left, right| {
                handle_distance(position, left.bar).total_cmp(&handle_distance(position, right.bar))
            })
    }

    pub(super) fn resize_hover_at(
        &self,
        position: Point<Pixels>,
    ) -> Option<(FrameKey, ResizeEdge)> {
        self.resize_bands
            .iter()
            .filter(|band| band.hit.contains(&position))
            .min_by(|left, right| {
                handle_distance(position, left.bar).total_cmp(&handle_distance(position, right.bar))
            })
            .map(|band| (band.frame.clone(), band.edge))
    }

    pub(super) fn paint_resize_handles(&self, app: &HeronApp, window: &mut Window) {
        let active = app
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.blocks.code_resize.as_ref())
            .map(|resize| (&resize.frame, resize.edge));
        for handle in &self.resize_handles {
            window.set_cursor_style(CursorStyle::ResizeRow, &handle.hitbox);
            let active_here =
                active.is_some_and(|(frame, edge)| frame == &handle.frame && edge == handle.edge);
            let hovered = self
                .resize_hovered
                .as_ref()
                .is_some_and(|(frame, edge)| frame == &handle.frame && *edge == handle.edge);
            let hot = active_here || hovered;
            let background = if hot { rgb(ACCENT_SOFT) } else { rgb(PANEL) };
            let border = if hot { rgb(ACCENT) } else { rgb(handle.color) };
            window.paint_quad(
                fill(handle.bar, background)
                    .border_color(border)
                    .border_widths(px(1.))
                    .corner_radii(px(2.)),
            );
            let grip = Bounds::new(
                handle.bar.center() - point(px(if hot { 6. } else { 4. }), px(0.5)),
                size(px(if hot { 12. } else { 8. }), px(1.)),
            );
            window.paint_quad(fill(grip, border));
        }
    }
}

pub(super) struct CodeResize {
    pub(super) endpoint_id: String,
    pub(super) original: CodeAnchor,
    pub(super) frame: FrameKey,
    pub(super) edge: ResizeEdge,
    pub(super) file_hash: String,
    pub(super) range: CodeFrameRange,
    pub(super) preview: Option<CodeFramePreview>,
    pub(super) bounds: Bounds<Pixels>,
    pub(super) original_bounds: Bounds<Pixels>,
    pub(super) error: Option<String>,
    _observers: [gpui::Subscription; 2],
}

impl CodeResize {
    pub(super) fn hint(&self) -> String {
        if let Some(error) = &self.error {
            return error.clone();
        }
        let edge = match self.edge {
            ResizeEdge::Top => "上边",
            ResizeEdge::Bottom => "下边",
        };
        format!(
            "拖动{}调整代码框 L{}–{} · 松手保存，Esc 取消",
            edge, self.range.start, self.range.end
        )
    }
}

impl Blocks {
    pub(super) fn code_resize(&self) -> Option<&CodeResize> {
        self.code_resize.as_ref()
    }
}

impl HeronApp {
    pub(super) fn code_resizing(&self) -> bool {
        self.reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.blocks.code_resizing())
    }

    pub(super) fn start_code_resize(
        &mut self,
        endpoint_id: &str,
        anchor: &CodeAnchor,
        edge: ResizeEdge,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = self.port_edit_blocked("调整代码框") {
            self.port_edit_error(message, cx);
            return;
        }
        if self.pdf_wire_mode() {
            return;
        }
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let file_hash = editor.file_hash().to_owned();
        let range = CodeFrameRange::preserve_columns(anchor, anchor.start, anchor.end);
        let preview = {
            let session = self.session.as_ref().expect("checked session");
            session.preview_code_frame_resize(endpoint_id, range, &file_hash)
        };
        let preview = match preview {
            Ok(preview) => preview,
            Err(error) => {
                self.port_edit_error(format!("无法调整代码框 · {error}"), cx);
                return;
            }
        };
        let original_bounds = self.visible_code_bounds(anchor).unwrap_or(bounds);
        let preview_bounds = self
            .visible_code_bounds(&preview.code)
            .unwrap_or(original_bounds);
        let observers = [
            cx.observe_window_activation(window, |app, window, cx| {
                if !window.is_window_active() {
                    app.cancel_paper_box(cx);
                }
            }),
            cx.observe_window_bounds(window, |app, _, cx| {
                app.cancel_paper_box(cx);
            }),
        ];
        if let Some(pair) = &mut self.reading_pair {
            let frame = FrameKey::from_anchor(anchor);
            pair.anchors.blocks.code_resize = Some(CodeResize {
                endpoint_id: endpoint_id.to_owned(),
                original: anchor.clone(),
                frame,
                edge,
                file_hash,
                range,
                preview: Some(preview),
                bounds: preview_bounds,
                original_bounds,
                error: None,
                _observers: observers,
            });
        }
        self.status = Status {
            tone: Tone::Info,
            message: self
                .reading_pair
                .as_ref()
                .and_then(|pair| pair.anchors.blocks.code_resize())
                .map(CodeResize::hint)
                .unwrap_or_default(),
        };
        window.focus(&self.root_focus, cx);
        cx.notify();
    }

    pub(super) fn update_code_resize(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((endpoint_id, original, top, previous, file_hash, original_bounds)) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.blocks.code_resize())
            .map(|resize| {
                (
                    resize.endpoint_id.clone(),
                    resize.original.clone(),
                    resize.edge.top(),
                    resize.range,
                    resize.file_hash.clone(),
                    resize.original_bounds,
                )
            })
        else {
            return;
        };
        let Some(range) = self.code_frame_resize_range(&original, top, position) else {
            return;
        };
        if range == previous
            && self
                .reading_pair
                .as_ref()
                .and_then(|pair| pair.anchors.blocks.code_resize())
                .is_some_and(|resize| resize.preview.is_some())
        {
            return;
        }
        let editor_matches = self.editor.as_ref().is_some_and(|editor| {
            !editor.dirty()
                && editor.file_hash() == file_hash
                && self.editor_error.is_none()
                && self.editor_marked_range.is_none()
        });
        let result = if editor_matches {
            self.session
                .as_ref()
                .map(|session| {
                    session
                        .preview_code_frame_resize(&endpoint_id, range, &file_hash)
                        .map_err(|error| error.to_string())
                })
                .unwrap_or_else(|| Err("项目已关闭".into()))
        } else {
            Err("源码已变化或有未保存草稿，请重新核对代码框".into())
        };
        let (preview, bounds, error) = match result {
            Ok(preview) => {
                let bounds = self
                    .visible_code_bounds(&preview.code)
                    .unwrap_or(original_bounds);
                (Some(preview), bounds, None)
            }
            Err(error) => (None, original_bounds, Some(error)),
        };
        if let Some(resize) = self
            .reading_pair
            .as_mut()
            .and_then(|pair| pair.anchors.blocks.code_resize.as_mut())
        {
            resize.range = range;
            resize.preview = preview;
            resize.bounds = bounds;
            resize.error = error.clone();
        }
        if let Some(error) = error {
            self.status = Status {
                tone: Tone::Warn,
                message: error,
            };
        } else {
            self.status = Status {
                tone: Tone::Info,
                message: self
                    .reading_pair
                    .as_ref()
                    .and_then(|pair| pair.anchors.blocks.code_resize())
                    .map(CodeResize::hint)
                    .unwrap_or_default(),
            };
        }
        cx.notify();
    }

    pub(super) fn finish_code_resize(
        &mut self,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((endpoint_id, original, top, previous, file_hash)) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.blocks.code_resize())
            .map(|resize| {
                (
                    resize.endpoint_id.clone(),
                    resize.original.clone(),
                    resize.edge.top(),
                    resize.range,
                    resize.file_hash.clone(),
                )
            })
        else {
            return;
        };
        let range = self
            .code_frame_resize_range(&original, top, position)
            .unwrap_or(previous);
        if range == CodeFrameRange::preserve_columns(&original, original.start, original.end) {
            if let Some(pair) = &mut self.reading_pair {
                pair.anchors.blocks.code_resize = None;
            }
            self.status = Status {
                tone: Tone::Info,
                message: "代码框范围未改变".into(),
            };
            cx.notify();
            return;
        }
        let editor_matches = self.editor.as_ref().is_some_and(|editor| {
            !editor.dirty()
                && editor.file_hash() == file_hash
                && self.editor_error.is_none()
                && self.editor_marked_range.is_none()
        });
        let outcome = if editor_matches {
            self.session
                .as_mut()
                .ok_or_else(|| "项目已关闭".to_string())
                .and_then(|session| {
                    session
                        .plan_code_frame_resize(&endpoint_id, range, &file_hash)
                        .and_then(|edit| session.commit_code_frame_resize(edit))
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
        } else {
            Err("源码已变化或有未保存草稿，请重新核对代码框".into())
        };
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.code_resize = None;
        }
        match outcome {
            Ok(()) => {
                self.prepare_paper_anchors();
                self.refresh_highlight();
                self.refresh_excerpt();
                self.prepare_pair_route(cx);
                self.status = Status {
                    tone: Tone::Success,
                    message: "已调整代码框 · 可撤销".into(),
                };
            }
            Err(message) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message,
                };
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_band_tracks_frame_edges_and_clamps_to_the_viewport() {
        let frame = Bounds::new(point(px(100.), px(100.)), size(px(200.), px(100.)));
        let viewport = Bounds::new(point(px(0.), px(6.)), size(px(800.), px(600.)));
        let (top_bar, top_hit) =
            code_resize_band(frame, frame.top(), ResizeEdge::Top, viewport).unwrap();
        assert_eq!(
            top_bar,
            Bounds::new(point(px(180.), px(94.)), size(px(40.), px(4.)))
        );
        assert!(top_hit.contains(&point(px(200.), px(96.))));
        assert!(top_hit.size.width >= px(30.) && top_hit.size.height >= px(10.));

        let (bottom_bar, bottom_hit) =
            code_resize_band(frame, frame.bottom(), ResizeEdge::Bottom, viewport).unwrap();
        assert_eq!(
            bottom_bar,
            Bounds::new(point(px(180.), px(202.)), size(px(40.), px(4.)))
        );
        assert!(bottom_hit.contains(&point(px(200.), px(204.))));

        let (clamped, _) = code_resize_band(frame, px(1.), ResizeEdge::Top, viewport).unwrap();
        assert_eq!(clamped.top(), viewport.top());
        assert!(code_resize_band(
            Bounds::new(point(px(100.), px(100.)), size(px(0.), px(100.))),
            px(100.),
            ResizeEdge::Top,
            viewport,
        )
        .is_none());
        assert!(code_resize_band(frame, px(100.), ResizeEdge::Top, Bounds::default()).is_none());
    }
}

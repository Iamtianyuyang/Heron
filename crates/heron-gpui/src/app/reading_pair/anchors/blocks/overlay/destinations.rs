use super::plan::*;
use super::*;

impl HeronApp {
    /// A destination outside the open file names its file, never a fake range.
    pub(in crate::app) fn other_code_label(path: &str, line: u32) -> String {
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
        let count = name.chars().count();
        let tail: String = if count <= 12 {
            name.to_owned()
        } else {
            format!("…{}", name.chars().skip(count - 11).collect::<String>())
        };
        format!("{tail} L{line}")
    }

    /// Measure once during prepaint so the visible label and its hit area stay in sync.
    pub(in crate::app) fn prepare_destinations(
        leads: Vec<(gpui::Point<Pixels>, String, u32, Option<AssociationHit>)>,
        view: Bounds<Pixels>,
        window: &mut Window,
    ) -> Vec<Destination> {
        let mut prepared = Vec::with_capacity(leads.len());
        let top = view.top() + px(60.);
        let bottom = view.bottom() - px(10.);
        if leads.is_empty() || bottom < top + px(24.) {
            return prepared;
        }
        let mut pending = Vec::new();
        for (from, label, color, hit) in leads {
            if view.left() - from.x < px(56.) {
                continue;
            }
            let x = (view.left() - px(122.)).max(from.x + px(6.));
            pending.push((x, from.y, from, label, color, hit));
        }
        let preferred: Vec<f32> = pending
            .iter()
            .map(|(_, y, _, _, _, _)| f32::from(*y) + 23.)
            .collect();
        let gap = 19_f32.min(f32::from(bottom - top) / (preferred.len().max(2) - 1) as f32);
        let rows = place_lead_rows(&preferred, top.into(), bottom.into(), gap);
        for ((x, _, from, label, color, hit), row) in pending.into_iter().zip(rows) {
            let to = point(x, px(row));
            let ink = wire_ink(color, false, false);
            let mut font = window.text_style().font();
            font.weight = gpui::FontWeight::SEMIBOLD;
            let label: gpui::SharedString = label.into();
            let run = gpui::TextRun {
                len: label.len(),
                font,
                color: ink,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(label, px(11.), &[run], None);
            let mut x = to.x + px(4.);
            if x + line.width() > view.left() - px(2.) {
                // Keep the label in the gap: slide it back towards the paper.
                x = (view.left() - px(2.) - line.width()).max(from.x + px(2.));
            }
            let bounds = Bounds::new(
                point(x - px(3.), to.y - px(9.)),
                size(line.width() + px(6.), px(18.)),
            );
            let action = hit.map(|target| {
                (
                    window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll),
                    target,
                )
            });
            prepared.push(Destination {
                from,
                to,
                line,
                bounds,
                ink,
                action,
            });
        }
        prepared
    }

    pub(in crate::app) fn paint_destinations(
        entity: &Entity<Self>,
        destinations: Vec<Destination>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        for Destination {
            from,
            to,
            line,
            bounds,
            ink,
            action,
        } in destinations
        {
            if let Some(path) = crate::app::canvas_ui::wire_path(
                crate::app::canvas::CanvasPoint::new(from.x.into(), from.y.into()),
                crate::app::canvas::CanvasPoint::new(to.x.into(), to.y.into()),
                true,
                1.25,
                false,
            ) {
                window.paint_path(path, ink.opacity(0.55));
            }
            let hovered = action
                .as_ref()
                .is_some_and(|(box_, _)| box_.is_hovered(window));
            window.paint_quad(fill(bounds, gpui::white().opacity(0.92)).corner_radii(px(2.)));
            if hovered {
                window.paint_quad(fill(bounds, ink.opacity(0.11)).corner_radii(px(2.)));
            }
            let _ = line.paint(
                bounds.origin + point(px(3.), px(2.)),
                px(14.),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
            if let Some((hitbox, hit)) = action {
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                let entity = entity.clone();
                window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                    if phase.bubble()
                        && event.button == gpui::MouseButton::Left
                        && hitbox.contains(&event.position)
                        && hitbox.is_hovered_at(event.position, window)
                    {
                        entity.update(cx, |app, cx| {
                            if app.shelf_cutting() {
                                app.shelf_toggle_cut(cx);
                            }
                            app.navigate_association(hit.clone(), Some(window), cx);
                        });
                        cx.stop_propagation();
                    }
                });
            }
        }
    }
}

use super::super::*;

pub(crate) fn canvas_scene_points(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
) -> (
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
) {
    let (from_extra, from_noise, to, blank) = app.read_with(&cx.cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = crate::app::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let extra = scene.region("reg_extra").expect("extra region card");
        let noise = scene.region("reg_noise").expect("noise region card");
        let code = scene.code_cards.first().expect("code card");
        let to_window = |content: crate::app::canvas::CanvasPoint| {
            point(
                px(bounds.origin_x + content.x),
                px(bounds.origin_y + content.y - app.canvas.scroll_y),
            )
        };
        let mut blank = None;
        for y in (24..(bounds.height as i32 - 24)).step_by(24) {
            for x in (24..(bounds.width as i32 - 24)).step_by(24) {
                let candidate = crate::app::canvas::CanvasPoint::new(x as f32, y as f32);
                if matches!(
                    scene.hit_test(candidate, app.canvas.scroll_y),
                    crate::app::canvas::CanvasHit::Empty
                ) {
                    blank = Some(to_window(candidate));
                    break;
                }
            }
            if blank.is_some() {
                break;
            }
        }
        (
            to_window(extra.output_port),
            to_window(noise.output_port),
            to_window(code.input_port),
            blank.expect("blank canvas point"),
        )
    });
    (from_extra, from_noise, to, blank)
}

pub(crate) fn canvas_wire_points(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    link_id: &str,
) -> (
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
) {
    app.read_with(&cx.cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = crate::app::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let wire = scene
            .wires
            .iter()
            .find(|wire| wire.link_id == link_id)
            .expect("wire");
        let (control_a, control_b) =
            crate::app::canvas::wire_curve_control_points(wire.from, wire.to, scene.narrow);
        let midpoint =
            crate::app::canvas::cubic_point(wire.from, control_a, control_b, wire.to, 0.54);
        let to_window = |content: crate::app::canvas::CanvasPoint| {
            canvas_window_position(bounds, content, app.canvas.scroll_y)
        };
        let mut blank = None;
        for y in (24..(bounds.height as i32 - 24)).step_by(24) {
            for x in (24..(bounds.width as i32 - 24)).step_by(24) {
                let candidate = crate::app::canvas::CanvasPoint::new(x as f32, y as f32);
                if matches!(
                    scene.hit_test(candidate, app.canvas.scroll_y),
                    crate::app::canvas::CanvasHit::Empty
                ) && scene
                    .hit_region_endpoint(candidate, app.canvas.scroll_y)
                    .is_none()
                    && scene
                        .hit_code_card(candidate, app.canvas.scroll_y)
                        .is_none()
                {
                    blank = Some(to_window(candidate));
                    break;
                }
            }
            if blank.is_some() {
                break;
            }
        }
        (
            to_window(wire.from),
            to_window(wire.to),
            to_window(midpoint),
            blank.expect("blank canvas point"),
        )
    })
}

pub(crate) fn canvas_region_point(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    region_id: &str,
) -> gpui::Point<gpui::Pixels> {
    app.read_with(&cx.cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = crate::app::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let region = scene.region(region_id).expect("region card");
        canvas_window_position(bounds, region.rect.center(), app.canvas.scroll_y)
    })
}

pub(crate) fn canvas_code_point(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    code_key: &str,
) -> gpui::Point<gpui::Pixels> {
    app.read_with(&cx.cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = crate::app::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let code = scene.code(code_key).expect("code card");
        canvas_window_position(bounds, code.rect.center(), app.canvas.scroll_y)
    })
}

pub(crate) fn canvas_window_position(
    bounds: crate::app::canvas::CanvasBounds,
    content: crate::app::canvas::CanvasPoint,
    scroll_y: f32,
) -> gpui::Point<gpui::Pixels> {
    point(
        px(bounds.origin_x + content.x),
        px(bounds.origin_y + content.y - scroll_y),
    )
}

pub(crate) fn margin_position_from_saved(
    saved: crate::app::canvas::CanvasSavedPosition,
) -> heron_store::MarginPosition {
    heron_store::MarginPosition {
        document_path: saved.document_path,
        note_key: saved.note_key,
        page: saved.page,
        x: saved.x,
        y: saved.y,
        width: saved.width,
        height: saved.height,
        inline: saved.inline,
        updated_at: 0,
    }
}

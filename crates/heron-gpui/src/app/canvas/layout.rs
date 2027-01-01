use super::base_scene::*;
use super::*;

pub(in crate::app) fn region_anchor_order(region: &Region) -> f32 {
    if let Some(area) = &region.theory.area {
        return area.top as f32 / 1_000_000.0;
    }
    let start = &region.theory.start;
    if start.ordinal > 0 {
        start.ordinal as f32
    } else {
        start.text.chars().take(32).map(|ch| ch as u32).sum::<u32>() as f32 / 1_000_000.0
    }
}

pub(in crate::app) fn apply_saved_position(
    rect: &mut CanvasRect,
    auto_rect: CanvasRect,
    position: &CanvasSavedPosition,
    canvas_width: f32,
    canvas_height: f32,
) {
    let x_fraction = position.x.clamp(0, 1_000_000) as f32 / 1_000_000.0;
    let y_fraction = position.y.clamp(-1_000_000, 1_000_000) as f32 / 1_000_000.0;
    let width_fraction = position.width.clamp(1, 1_000_000) as f32 / 1_000_000.0;
    let minimum_width = CANVAS_MIN_CARD_WIDTH.min(canvas_width - 16.0);
    let minimum_height = CANVAS_MIN_CARD_HEIGHT.min((canvas_height - 16.0).max(48.0));
    if position.page > 0 {
        rect.x = x_fraction * canvas_width;
        rect.y = y_fraction * canvas_height;
    } else {
        rect.x = x_fraction * canvas_width;
        rect.y = auto_rect.y + y_fraction * canvas_height;
    }
    rect.width = (width_fraction * canvas_width).max(minimum_width);
    if let Some(saved_height) = position.height {
        let height_fraction = saved_height.clamp(1, 1_000_000) as f32 / 1_000_000.0;
        rect.height = (height_fraction * canvas_height).max(minimum_height);
    }
    clamp_card_rect(rect, canvas_width, canvas_height);
}

pub(in crate::app) fn clamp_card_rect(
    rect: &mut CanvasRect,
    canvas_width: f32,
    canvas_height: f32,
) {
    let minimum_width = CANVAS_MIN_CARD_WIDTH.min((canvas_width - 8.0).max(80.0));
    rect.width = rect
        .width
        .clamp(minimum_width, (canvas_width - 8.0).max(minimum_width));
    rect.x = rect
        .x
        .clamp(4.0, (canvas_width - rect.width - 4.0).max(4.0));
    let minimum_height = CANVAS_MIN_CARD_HEIGHT.min((canvas_height - 8.0).max(48.0));
    rect.height = rect
        .height
        .clamp(minimum_height, (canvas_height - 8.0).max(minimum_height));
    rect.y = rect.y.max(4.0);
}

pub(in crate::app) fn saved_position_from_rect(
    document_path: &str,
    target: &CanvasTarget,
    preview: CanvasRect,
    auto_rect: CanvasRect,
    viewport: CanvasViewport,
    page: u32,
    inline: bool,
) -> Option<CanvasSavedPosition> {
    let note_key = target.note_key()?;
    let width = viewport.width.max(1) as f32;
    let height = viewport.height.max(1) as f32;
    let y = if page > 0 {
        ((preview.y / height) * 1_000_000.0)
            .round()
            .clamp(0.0, 1_000_000.0) as i32
    } else {
        (((preview.y - auto_rect.y) / height) * 1_000_000.0)
            .round()
            .clamp(-1_000_000.0, 1_000_000.0) as i32
    };
    Some(CanvasSavedPosition {
        document_path: document_path.to_string(),
        note_key,
        page,
        x: ((preview.x / width) * 1_000_000.0)
            .round()
            .clamp(0.0, 1_000_000.0) as i32,
        y,
        width: ((preview.width / width) * 1_000_000.0)
            .round()
            .clamp(1.0, 1_000_000.0) as i32,
        height: Some(
            ((preview.height / height) * 1_000_000.0)
                .round()
                .clamp(1.0, 1_000_000.0) as i32,
        ),
        inline,
    })
}

pub(in crate::app) fn updated_move_rect(drag: &mut CanvasDrag, pointer: CanvasPoint) {
    if let CanvasDrag::Move {
        start_pointer,
        original_rect,
        preview_rect,
        moved,
        followers,
        ..
    } = drag
    {
        let dx = pointer.x - start_pointer.x;
        let dy = pointer.y - start_pointer.y;
        if (dx * dx + dy * dy).sqrt() >= CANVAS_MOVE_THRESHOLD {
            *moved = true;
        }
        *preview_rect = original_rect.shifted(dx, dy);
        for follower in followers {
            follower.preview_rect = follower.original_rect.shifted(dx, dy);
        }
    }
}

pub(in crate::app) fn align_move_followers(drag: &mut CanvasDrag) {
    if let CanvasDrag::Move {
        original_rect,
        preview_rect,
        followers,
        ..
    } = drag
    {
        let dx = preview_rect.x - original_rect.x;
        let dy = preview_rect.y - original_rect.y;
        for follower in followers {
            follower.preview_rect = follower.original_rect.shifted(dx, dy);
        }
    }
}

pub(in crate::app) fn updated_rewire_drag(drag: &mut CanvasDrag, pointer: CanvasPoint) {
    if let CanvasDrag::Rewire {
        start_pointer,
        current,
        moved,
        ..
    } = drag
    {
        let dx = pointer.x - start_pointer.x;
        let dy = pointer.y - start_pointer.y;
        if (dx * dx + dy * dy).sqrt() >= CANVAS_MOVE_THRESHOLD {
            *moved = true;
        }
        *current = pointer;
    }
}

pub(in crate::app) fn rect_contains_rect(outer: CanvasRect, inner: CanvasRect) -> bool {
    outer.x <= inner.x + 1.0
        && outer.y <= inner.y + 1.0
        && outer.right() >= inner.right() - 1.0
        && outer.bottom() >= inner.bottom() - 1.0
}

pub(in crate::app) fn updated_resize_rect(
    drag: &mut CanvasDrag,
    pointer: CanvasPoint,
    canvas_width: f32,
    canvas_height: f32,
) {
    if let CanvasDrag::Resize {
        corner,
        start_pointer,
        original_rect,
        preview_rect,
        moved,
        ..
    } = drag
    {
        let dx = pointer.x - start_pointer.x;
        let dy = pointer.y - start_pointer.y;
        if (dx * dx + dy * dy).sqrt() >= CANVAS_RESIZE_THRESHOLD {
            *moved = true;
        }
        let minimum_width = CANVAS_MIN_CARD_WIDTH.min((canvas_width - 8.0).max(80.0));
        let maximum_width = (canvas_width - 8.0).max(minimum_width);
        let minimum_height = CANVAS_MIN_CARD_HEIGHT.min((canvas_height - 8.0).max(48.0));
        let maximum_height = (canvas_height - 8.0).max(minimum_height);
        let mut left = original_rect.x;
        let mut right = original_rect.right();
        let mut top = original_rect.y;
        let mut bottom = original_rect.bottom();
        if corner.is_left() {
            let minimum_x = (right - maximum_width).max(4.0);
            let maximum_x = (right - minimum_width).max(minimum_x);
            left = (original_rect.x + dx).clamp(minimum_x, maximum_x);
        } else {
            let minimum_right = left + minimum_width;
            let maximum_right = (left + maximum_width).min(canvas_width - 4.0);
            right =
                (original_rect.right() + dx).clamp(minimum_right, maximum_right.max(minimum_right));
        }
        if corner.is_top() {
            let minimum_y = (bottom - maximum_height).max(4.0);
            let maximum_y = (bottom - minimum_height).max(minimum_y);
            top = (original_rect.y + dy).clamp(minimum_y, maximum_y);
        } else {
            let minimum_bottom = top + minimum_height;
            let maximum_bottom = top + maximum_height;
            bottom = (original_rect.bottom() + dy).clamp(minimum_bottom, maximum_bottom);
        }
        preview_rect.x = left;
        preview_rect.y = top;
        preview_rect.width = right - left;
        preview_rect.height = bottom - top;
        clamp_card_rect(preview_rect, canvas_width, canvas_height);
    }
}

pub(in crate::app) fn wire_curve_control_points(
    from: CanvasPoint,
    to: CanvasPoint,
    narrow: bool,
) -> (CanvasPoint, CanvasPoint) {
    if narrow {
        let bend = (to.y - from.y) * 0.42;
        (
            CanvasPoint::new(from.x, from.y + bend),
            CanvasPoint::new(to.x, to.y - bend),
        )
    } else {
        // Signed, proportional handles keep even short or reversed curves monotone.
        let bend = (to.x - from.x) * 0.38;
        (
            CanvasPoint::new(from.x + bend, from.y),
            CanvasPoint::new(to.x - bend, to.y),
        )
    }
}

pub(in crate::app) fn cubic_point(
    from: CanvasPoint,
    control_a: CanvasPoint,
    control_b: CanvasPoint,
    to: CanvasPoint,
    t: f32,
) -> CanvasPoint {
    let one_minus = 1.0 - t;
    let a = one_minus * one_minus * one_minus;
    let b = 3.0 * one_minus * one_minus * t;
    let c = 3.0 * one_minus * t * t;
    let d = t * t * t;
    CanvasPoint::new(
        a * from.x + b * control_a.x + c * control_b.x + d * to.x,
        a * from.y + b * control_a.y + c * control_b.y + d * to.y,
    )
}

pub(in crate::app) fn wire_bounds(from: CanvasPoint, to: CanvasPoint, narrow: bool) -> CanvasRect {
    let (control_a, control_b) = wire_curve_control_points(from, to, narrow);
    let min_x = from.x.min(to.x).min(control_a.x).min(control_b.x) - CANVAS_WIRE_HIT_WIDTH;
    let max_x = from.x.max(to.x).max(control_a.x).max(control_b.x) + CANVAS_WIRE_HIT_WIDTH;
    let min_y = from.y.min(to.y).min(control_a.y).min(control_b.y) - CANVAS_WIRE_HIT_WIDTH;
    let max_y = from.y.max(to.y).max(control_a.y).max(control_b.y) + CANVAS_WIRE_HIT_WIDTH;
    CanvasRect::new(min_x, min_y, max_x - min_x, max_y - min_y)
}

pub(in crate::app) fn cubic_distance(
    point: CanvasPoint,
    from: CanvasPoint,
    to: CanvasPoint,
    narrow: bool,
) -> f32 {
    let (control_a, control_b) = wire_curve_control_points(from, to, narrow);
    let mut minimum = f32::INFINITY;
    let mut previous = from;
    for step in 1..=28 {
        let t = step as f32 / 28.0;
        let current = cubic_point(from, control_a, control_b, to, t);
        minimum = minimum.min(point_segment_distance(point, previous, current));
        previous = current;
    }
    minimum
}

pub(in crate::app) fn point_segment_distance(
    point: CanvasPoint,
    start: CanvasPoint,
    end: CanvasPoint,
) -> f32 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_squared = dx * dx + dy * dy;
    if length_squared <= f32::EPSILON {
        return point.distance(start);
    }
    let t =
        (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_squared).clamp(0.0, 1.0);
    let projection = CanvasPoint::new(start.x + dx * t, start.y + dy * t);
    point.distance(projection)
}

pub(in crate::app) fn resize_corner_at(
    rect: CanvasRect,
    point: CanvasPoint,
) -> Option<CanvasCorner> {
    CANVAS_CORNERS
        .into_iter()
        .find(|corner| corner.point(rect).distance(point) <= CANVAS_HANDLE_HIT_SIZE / 2.0)
}

pub(in crate::app) fn edit_button_contains(rect: CanvasRect, point: CanvasPoint) -> bool {
    rect.inset(-4.0).contains(point)
}

pub(in crate::app) fn would_create_parent_cycle(
    scene: &CanvasBaseScene,
    child_id: &str,
    parent_id: &str,
) -> bool {
    let mut cursor = Some(parent_id.to_string());
    let mut visited = HashSet::new();
    while let Some(current) = cursor {
        if current == child_id {
            return true;
        }
        if !visited.insert(current.clone()) {
            return true;
        }
        cursor = scene
            .region(&current)
            .and_then(|region| region.parent_id.clone());
    }
    false
}

pub(in crate::app) fn estimate_text_lines(
    text: &str,
    width: f32,
    max_lines: usize,
    minimum_lines: usize,
) -> usize {
    let capacity = ((width.max(40.0)) / 10.2).floor().max(6.0);
    let mut lines = 0usize;
    let mut paragraphs = text.split('\n').peekable();
    if paragraphs.peek().is_none() {
        return minimum_lines;
    }
    for paragraph in paragraphs {
        let mut units = 0.0f32;
        for character in paragraph.chars() {
            units += if character.is_ascii() { 0.56 } else { 1.0 };
        }
        lines += ((units / capacity).ceil() as usize).max(1);
    }
    lines.clamp(minimum_lines.max(1), max_lines.max(minimum_lines).max(1))
}

pub(in crate::app) fn region_kind_label(kind: heron_domain::RegionKind) -> String {
    use heron_domain::RegionKind;
    match kind {
        RegionKind::Assumption => "假设",
        RegionKind::Definition => "定义",
        RegionKind::Derivation => "推导",
        RegionKind::Objective => "目标",
        RegionKind::Algorithm => "算法",
        RegionKind::Experiment => "历史标注",
        RegionKind::Caveat => "限制",
        RegionKind::Other => "其他",
    }
    .to_string()
}

pub(in crate::app) fn role_label(role: heron_domain::Role) -> String {
    use heron_domain::Role;
    match role {
        Role::Implements => "实现",
        Role::Assumes => "假设",
        Role::Validates => "验证",
        Role::Caveat => "限制",
        Role::Reference => "参考",
    }
    .to_string()
}

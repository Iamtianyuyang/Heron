use super::geometry::*;
use super::*;

pub(in crate::app::reading_pair::anchors::blocks) fn emit(
    kind: Kind,
    style: Style,
    ids: Vec<String>,
    items: &[&Span],
    explicit: Option<Point<Pixels>>,
    plan: &mut Plan,
    auto_y: &mut Option<Pixels>,
) {
    let pinned = explicit.is_some();
    let n = ids.len();
    if n < 2 || style == Style::Plain {
        return;
    }
    let auto = kind != Kind::Manual;
    if auto && style == Style::Auto && kind == Kind::Auto {
        if n <= 3 {
            return;
        }
        if n > 15 {
            let count = n.div_ceil(10);
            let size = n.div_ceil(count).min(10);
            for (id_chunk, item_chunk) in ids.chunks(size).zip(items.chunks(size)) {
                emit(
                    Kind::Chunk,
                    style,
                    id_chunk.to_vec(),
                    item_chunk,
                    None,
                    plan,
                    auto_y,
                );
            }
            return;
        }
    }

    let (low, high) = shared_x(items);
    if high - low < px(MIN_SHARED_X) {
        return;
    }
    let mut center = match explicit {
        Some(center) => point(clamp_x(center.x, low, high), center.y),
        None => center_of(items, low, high),
    };

    if auto && n >= 7 {
        if let Some(previous) = *auto_y {
            let minimum = previous + px(AUTO_GAP_Y);
            if center.y < minimum {
                center.y = minimum;
            }
        }
        *auto_y = Some(center.y);
    }

    if auto && style == Style::Auto && (4..=6).contains(&n) {
        let middle = (n as f32 - 1.0) * 0.5;
        let room = max_px(px(0.0), (high - low) * 0.5 - px(EDGE_INSET));
        let spread = px(LANE_STEP) * middle;
        let step = if spread > room {
            room / middle
        } else {
            px(LANE_STEP)
        };
        for (index, id) in ids.iter().enumerate() {
            let lane = center.x + step * (index as f32 - middle);
            plan.lanes.insert(id.clone(), lane);
        }
        return;
    }

    let merged = style != Style::Parallel;
    plan.groups.push(Group {
        ids,
        center,
        pinned,
        merged,
    });
}

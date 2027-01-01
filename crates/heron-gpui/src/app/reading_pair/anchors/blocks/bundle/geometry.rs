use super::*;

pub(in crate::app::reading_pair::anchors::blocks) fn tie_items<'a>(
    tie: &Tie,
    by_id: &HashMap<String, &'a Span>,
    used: &[String],
) -> (Vec<String>, Vec<&'a Span>) {
    let mut ids = Vec::new();
    let mut items = Vec::new();
    for id in &tie.ids {
        if used.contains(id) {
            continue;
        }
        if let Some(&span) = by_id.get(id) {
            ids.push(id.clone());
            items.push(span);
        }
    }
    (ids, items)
}

pub(in crate::app::reading_pair::anchors::blocks) fn min_px(a: Pixels, b: Pixels) -> Pixels {
    if a < b {
        a
    } else {
        b
    }
}

pub(in crate::app::reading_pair::anchors::blocks) fn max_px(a: Pixels, b: Pixels) -> Pixels {
    if a > b {
        a
    } else {
        b
    }
}

pub(in crate::app::reading_pair::anchors::blocks) fn span_low_y(span: &Span) -> Pixels {
    min_px(span.a.y, span.b.y)
}

pub(in crate::app::reading_pair::anchors::blocks) fn span_high_y(span: &Span) -> Pixels {
    max_px(span.a.y, span.b.y)
}

pub(in crate::app::reading_pair::anchors::blocks) fn span_low_x(span: &Span) -> Pixels {
    min_px(span.a.x, span.b.x)
}

pub(in crate::app::reading_pair::anchors::blocks) fn span_high_x(span: &Span) -> Pixels {
    max_px(span.a.x, span.b.x)
}

pub(in crate::app::reading_pair::anchors::blocks) fn cmp_px(a: Pixels, b: Pixels) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

pub(in crate::app::reading_pair::anchors::blocks) fn compare(a: &Span, b: &Span) -> Ordering {
    cmp_px(a.a.y, b.a.y)
        .then_with(|| cmp_px(a.b.y, b.b.y))
        .then_with(|| a.id.cmp(&b.id))
}

pub(in crate::app::reading_pair::anchors::blocks) fn clusters<'a>(
    spans: &[&'a Span],
    strict: bool,
) -> Vec<Vec<&'a Span>> {
    let mut out: Vec<Vec<&'a Span>> = Vec::new();
    let mut cur: Vec<&'a Span> = Vec::new();
    let mut last_high = px(0.0);
    let mut shared_low = px(0.0);
    let mut shared_high = px(0.0);
    for &span in spans {
        let fits = !cur.is_empty() && {
            let gap = span_low_y(span) - last_high;
            let low = max_px(shared_low, span_low_x(span));
            let high = min_px(shared_high, span_high_x(span));
            gap <= px(MAX_Y_GAP) && (!strict || high - low >= px(MIN_SHARED_X))
        };
        if fits {
            cur.push(span);
            last_high = max_px(last_high, span_high_y(span));
            shared_low = max_px(shared_low, span_low_x(span));
            shared_high = min_px(shared_high, span_high_x(span));
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            cur.push(span);
            last_high = span_high_y(span);
            shared_low = span_low_x(span);
            shared_high = span_high_x(span);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub(in crate::app::reading_pair::anchors::blocks) fn shared_x(items: &[&Span]) -> (Pixels, Pixels) {
    let first = items[0];
    let mut low = span_low_x(first);
    let mut high = span_high_x(first);
    for span in &items[1..] {
        low = max_px(low, span_low_x(span));
        high = min_px(high, span_high_x(span));
    }
    (low, high)
}

pub(in crate::app::reading_pair::anchors::blocks) fn clamp_x(
    x: Pixels,
    low: Pixels,
    high: Pixels,
) -> Pixels {
    if high - low >= px(EDGE_INSET * 2.0) {
        let left = low + px(EDGE_INSET);
        let right = high - px(EDGE_INSET);
        if x < left {
            left
        } else if x > right {
            right
        } else {
            x
        }
    } else {
        (low + high) * 0.5
    }
}

pub(in crate::app::reading_pair::anchors::blocks) fn center_of(
    items: &[&Span],
    low: Pixels,
    high: Pixels,
) -> Point<Pixels> {
    let mut sum_x = px(0.0);
    let mut sum_y = px(0.0);
    for span in items {
        sum_x += (span.a.x + span.b.x) * 0.5;
        sum_y += (span.a.y + span.b.y) * 0.5;
    }
    let n = items.len() as f32;
    point(clamp_x(sum_x / n, low, high), sum_y / n)
}

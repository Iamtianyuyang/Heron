//! Small vector flourishes for tool affordances: vintage scissors, a nylon
//! ratchet buckle, a folded page corner and a clipped paper note. Pure
//! painting only: no layout, no hitboxes and no retained state.

use gpui::{fill, point, px, rgb, size, Bounds, Hsla, PathBuilder, Pixels, Point, Window};

#[inline]
fn tint(color: u32, alpha: f32) -> Hsla {
    Hsla::from(rgb(color)).opacity(alpha)
}

#[inline]
fn quad(
    window: &mut Window,
    x: Pixels,
    y: Pixels,
    w: Pixels,
    h: Pixels,
    radius: f32,
    (color, alpha): (u32, f32),
) {
    let bounds = Bounds::new(point(x, y), size(w, h));
    window.paint_quad(fill(bounds, tint(color, alpha)).corner_radii(px(radius)));
}

fn line(
    window: &mut Window,
    a: Point<Pixels>,
    b: Point<Pixels>,
    width: f32,
    color: u32,
    alpha: f32,
) {
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(a);
    path.line_to(b);
    if let Ok(path) = path.build() {
        window.paint_path(path, tint(color, alpha));
    }
}

fn wire(
    window: &mut Window,
    origin: Point<Pixels>,
    pts: &[(f32, f32)],
    width: f32,
    color: u32,
    alpha: f32,
) {
    if pts.len() < 2 {
        return;
    }
    let mut path = PathBuilder::stroke(px(width));
    for (i, (dx, dy)) in pts.iter().enumerate() {
        let p = point(origin.x + px(*dx), origin.y + px(*dy));
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, tint(color, alpha));
    }
}

fn ring(
    window: &mut Window,
    center: Point<Pixels>,
    radius: f32,
    width: f32,
    color: u32,
    alpha: f32,
) {
    let mut path = PathBuilder::stroke(px(width));
    let segments = 20;
    let mut i = 0;
    while i <= segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        let p = point(center.x + px(c * radius), center.y + px(s * radius));
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
        i += 1;
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, tint(color, alpha));
    }
}

fn tri(window: &mut Window, a: Point<Pixels>, b: Point<Pixels>, c: Point<Pixels>, color: Hsla) {
    let mut path = PathBuilder::fill();
    path.move_to(a);
    path.line_to(b);
    path.line_to(c);
    path.line_to(a);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A 50×30 vintage hinged pair of scissors centred on `center`. The two arms
/// swing about the screw with `sin_cos`; three open/close cycles run over the
/// normalized progress. Rings and shanks are painted first so the silver
/// blades cross them, and the brass screw closes the pivot.
pub(in crate::app) fn scissors(
    window: &mut Window,
    center: Point<Pixels>,
    progress: f32,
    skin: Option<&super::tool_skins::Pack>,
) {
    let t = progress.clamp(0.0, 1.0);
    if let Some(skin) = skin {
        let height = px(27. - 3. * (1. - (t * std::f32::consts::TAU * 3.0).cos()));
        let bounds = Bounds::new(
            point(center.x - px(25.), center.y - height / 2.),
            size(px(50.), height),
        );
        if skin.paint(0, window, bounds) {
            return;
        }
    }
    let cycle = (t * std::f32::consts::TAU * 3.0).cos();
    let open = 0.012 + 0.115 * (1.0 + cycle);

    // Brass handles first: they sit behind the crossing steel. Their swing is
    // widened so the rings stay clear of each other at closure.
    for sign in [-1.0f32, 1.0] {
        let (s, c) = ((open * 0.60 + 0.275) * sign).sin_cos();
        let handle_end = point(center.x - px(c * 17.0), center.y - px(s * 17.0));
        let hoop = point(center.x - px(c * 19.4), center.y - px(s * 19.4));

        line(window, center, handle_end, 2.3, 0x9C7833, 1.0);
        ring(window, hoop, 4.2, 2.0, 0xA87C2E, 1.0);
        ring(window, hoop, 3.55, 0.7, 0xE9CD8A, 0.85);

        // A short golden highlight following the upper-left of each ring.
        let mut prev = point(hoop.x - px(4.2), hoop.y);
        let mut step = 1;
        while step <= 3 {
            let a = std::f32::consts::PI + step as f32 * (std::f32::consts::FRAC_PI_2 / 3.0);
            let (rs, rc) = a.sin_cos();
            let p = point(hoop.x + px(rc * 4.2), hoop.y + px(rs * 4.2));
            line(window, prev, p, 0.8, 0xF4DC9D, 0.95);
            prev = p;
            step += 1;
        }
    }

    // Steel blades, each a dark silhouette with converging edges and a bright
    // spine so the stroke reads as a tapered, layered blade.
    for sign in [-1.0f32, 1.0] {
        let (s, c) = (open * sign).sin_cos();
        let tail = point(center.x - px(c * 2.2), center.y - px(s * 2.2));
        let tip = point(center.x + px(c * 22.0), center.y + px(s * 22.0));

        line(window, tail, tip, 2.4, 0x99A3AA, 1.0);

        let bright_from = point(center.x + px(c * 3.2), center.y + px(s * 3.2));
        let bright_to = point(tip.x - px(c * 1.0), tip.y - px(s * 1.0));
        line(window, bright_from, bright_to, 0.95, 0xDCE3E7, 0.9);

        for side in [-1.0f32, 1.0] {
            let near = point(center.x - px(s * side * 1.5), center.y + px(c * side * 1.5));
            let far = point(tip.x - px(s * side * 0.2), tip.y + px(c * side * 0.2));
            line(window, near, far, 0.55, 0x5E6970, 0.95);
        }
    }

    // Brass pivot screw over the crossing blades.
    quad(
        window,
        center.x - px(2.6),
        center.y - px(2.6),
        px(5.2),
        px(5.2),
        2.6,
        (0x8B6A2C, 1.0),
    );
    quad(
        window,
        center.x - px(2.1),
        center.y - px(2.1),
        px(2.2),
        px(2.2),
        1.1,
        (0xD5B76B, 0.9),
    );
    line(
        window,
        point(center.x - px(1.7), center.y - px(0.5)),
        point(center.x + px(1.5), center.y + px(0.7)),
        0.55,
        0x4A3A1C,
        0.9,
    );
}

/// A dark graphite ratchet clasp on the left edge of an existing count chip.
/// The clasp sits outside the chip so the count and padlock stay untouched;
/// its toothed nylon strap retracts leftward as the progress advances.
pub(in crate::app) fn buckle(
    window: &mut Window,
    rect: Bounds<Pixels>,
    progress: f32,
    skin: Option<&super::tool_skins::Pack>,
) {
    let t = progress.clamp(0.0, 1.0);
    let clasp_x = rect.origin.x - px(7.0);
    let clasp_y = rect.origin.y + rect.size.height / 2.0 - px(7.0);
    let strap = px(11.0) * (1.0 - t);

    if strap > px(0.6) {
        let sy = clasp_y + px(4.5);
        quad(
            window,
            clasp_x - strap,
            sy,
            strap + px(1.5),
            px(5.0),
            1.2,
            (0x373D43, 1.0),
        );

        let mut i = 0;
        while i < 3 {
            let tx = clasp_x - strap + strap * ((i as f32 + 0.4) / 3.0);
            line(
                window,
                point(tx, sy + px(0.6)),
                point(tx + px(1.4), sy + px(4.4)),
                0.7,
                0x20252A,
                0.85,
            );
            i += 1;
        }

        line(
            window,
            point(clasp_x - strap, sy + px(0.7)),
            point(clasp_x + px(0.4), sy + px(0.7)),
            0.5,
            0x6D757C,
            0.5,
        );
    }

    if let Some(skin) = skin {
        let bounds = Bounds::new(
            point(rect.left() - px(7.), rect.center().y - px(8.)),
            size(px(9.), px(16.)),
        );
        if skin.paint(1, window, bounds) {
            return;
        }
    }

    quad(
        window,
        clasp_x,
        clasp_y,
        px(7.0),
        px(14.0),
        2.0,
        (0x272C31, 1.0),
    );
    quad(
        window,
        clasp_x + px(0.7),
        clasp_y + px(0.7),
        px(5.6),
        px(12.6),
        1.6,
        (0x3B4248, 1.0),
    );
    quad(
        window,
        clasp_x + px(0.9),
        clasp_y + px(1.6),
        px(1.0),
        px(10.4),
        0.5,
        (0xB6C1C8, 0.4),
    );
    quad(
        window,
        clasp_x + px(1.8),
        clasp_y + px(0.9),
        px(1.2),
        px(1.4),
        0.3,
        (0xDCE6EC, 0.45),
    );

    let mut i = 0;
    while i < 3 {
        let ry = clasp_y + px(4.2) + px(i as f32 * 3.0);
        quad(
            window,
            clasp_x + px(1.4),
            ry,
            px(4.3),
            px(1.0),
            0.5,
            (0x596168, 1.0),
        );
        quad(
            window,
            clasp_x + px(1.4),
            ry + px(0.9),
            px(4.3),
            px(0.35),
            0.2,
            (0x9AA4AB, 0.35),
        );
        i += 1;
    }
}

/// A translucent warm folded corner at the top right of a 16 px number label.
/// The fold rolls from 6 px down to 3 px while leaving the digit readable.
pub(in crate::app) fn curl(window: &mut Window, rect: Bounds<Pixels>, progress: f32, color: u32) {
    let t = progress.clamp(0.0, 1.0);
    let fold = 6.0 - 1.8 * t;
    let right = rect.origin.x + rect.size.width;
    let top = rect.origin.y;

    let a = point(right - px(fold), top);
    let b = point(right, top);
    let c = point(right, top + px(fold));

    tri(window, a, b, c, tint(color, 0.58));
    tri(
        window,
        point(right - px(fold), top + px(fold * 0.58)),
        c,
        point(right - px(fold * 0.16), top + px(fold)),
        tint(color, 0.2),
    );

    // Crease under the fold and a narrow diagonal highlight above it.
    line(window, a, c, 0.6, color, 0.55);
    line(
        window,
        point(a.x + px(0.9), a.y + px(0.75)),
        point(c.x - px(0.75), c.y - px(0.85)),
        0.65,
        0xFFF4DC,
        0.9,
    );
    line(window, b, c, 0.35, 0xFFFFFF, 0.35);
}

/// A 26×18 square-grid cream paper accent at the upper left of `rect`, with a
/// narrow double-loop silver paperclip settling onto its left edge. Every
/// stroke stays inside `rect` and no shadow is painted.
pub(in crate::app) fn clip(
    window: &mut Window,
    rect: Bounds<Pixels>,
    progress: f32,
    skin: Option<&super::tool_skins::Pack>,
) {
    let t = progress.clamp(0.0, 1.0);
    if let Some(skin) = skin {
        let side = (rect.size.width - px(2.))
            .min(rect.size.height - px(2.))
            .min(px(24.));
        if side > px(0.) {
            let bounds = Bounds::new(
                point(
                    rect.center().x - side / 2.,
                    rect.center().y - side / 2. - px(5. * (1. - t)),
                ),
                size(side, side),
            );
            if skin.paint(3, window, bounds) {
                return;
            }
        }
    }
    let inset = px(2.0);
    let avail_w = rect.size.width - inset * 2.0;
    let avail_h = rect.size.height - inset * 2.0;
    let pw = if avail_w < px(26.0) {
        avail_w
    } else {
        px(26.0)
    };
    let ph = if avail_h < px(18.0) {
        avail_h
    } else {
        px(18.0)
    };
    if pw < px(8.0) || ph < px(8.0) {
        return;
    }

    let x = rect.origin.x + inset;
    let y = rect.origin.y + inset;

    quad(window, x, y, pw, ph, 1.2, (0xF3E7CE, 0.96));
    quad(window, x, y, pw, px(0.8), 0.4, (0xFFFBF0, 0.55));

    let right = x + pw - px(0.6);
    let bottom = y + ph - px(0.6);
    let mut gx = x + px(4.0);
    while gx < right {
        line(
            window,
            point(gx, y + px(1.0)),
            point(gx, y + ph - px(1.0)),
            0.45,
            0xA28E6C,
            0.38,
        );
        gx += px(4.0);
    }
    let mut gy = y + px(4.0);
    while gy < bottom {
        line(
            window,
            point(x + px(1.0), gy),
            point(x + pw - px(1.0), gy),
            0.45,
            0xA28E6C,
            0.38,
        );
        gy += px(4.0);
    }

    let origin = point(x + pw * 0.5 - px(3.5), y + px(2.3) - px(7.0 * (1.0 - t)));
    const CLIP: [(f32, f32); 18] = [
        (4.9, 0.9),
        (6.2, 2.1),
        (6.45, 3.6),
        (6.45, 9.5),
        (5.9, 11.4),
        (4.4, 12.4),
        (2.8, 12.4),
        (1.4, 11.3),
        (0.7, 9.3),
        (0.7, 3.3),
        (1.25, 1.6),
        (2.4, 0.7),
        (3.7, 0.9),
        (4.55, 2.1),
        (4.55, 8.2),
        (3.95, 9.6),
        (2.95, 9.6),
        (2.35, 8.4),
    ];
    wire(window, origin, &CLIP, 2.1, 0x515962, 1.0);
    wire(window, origin, &CLIP, 0.85, 0xE6ECEF, 1.0);
    line(
        window,
        point(origin.x + px(0.72), origin.y + px(3.4)),
        point(origin.x + px(0.72), origin.y + px(7.6)),
        0.35,
        0xFFFFFF,
        0.5,
    );
}

/// One-shot flourishes that should not replay when a card is merely redrawn.
/// Each timestamp is set by the interaction that started the effect; `None`
/// means that no effect is pending for that surface.
#[derive(Default)]
pub(super) struct Effects {
    pub(super) cut: Option<std::time::Instant>,
    pub(super) clip: Option<(String, std::time::Instant)>,
    pub(super) tie: Option<(Vec<String>, std::time::Instant)>,
}

/// Hermite smoothstep: zero velocity at both ends, so a tool flourish settles
/// into its final pose instead of stopping abruptly.
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// How much of the effect remains, or `None` when it is already complete.
/// Idle (`start` absent), reduced motion and reached deadlines all finish at
/// once so no frame is requested for them.
fn remaining(
    start: Option<std::time::Instant>,
    elapsed_ms: f32,
    ms: f32,
    reduced: bool,
) -> Option<f32> {
    if start.is_none() || reduced {
        return None;
    }
    let total = ms.max(1.);
    (elapsed_ms < total).then(|| smoothstep(elapsed_ms / total))
}

/// Eased progress for a one-shot effect, driving a repaint while it runs.
/// Returns `1.` immediately for an absent start, reduced motion or a finished
/// deadline; otherwise requests the next animation frame and returns the
/// smoothstepped fraction of the elapsed window.
pub(super) fn progress(
    start: Option<std::time::Instant>,
    ms: f32,
    window: &mut gpui::Window,
    cx: &gpui::App,
) -> f32 {
    let elapsed = start.map_or(0., |s| s.elapsed().as_secs_f32() * 1_000.);
    match remaining(start, elapsed, ms, cx.reduce_motion()) {
        Some(p) => {
            window.request_animation_frame();
            p
        }
        None => 1.,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_reduced_and_finished_effects_report_done() {
        let start = Some(std::time::Instant::now());
        assert_eq!(remaining(None, 0., 420., false), None);
        assert_eq!(remaining(start, 90., 420., true), None);
        assert_eq!(remaining(start, 420., 420., false), None);
        assert_eq!(remaining(start, 9_000., 420., false), None);
    }

    #[test]
    fn a_running_effect_eases_towards_its_deadline() {
        let start = std::time::Instant::now();
        let quarter = remaining(Some(start), 105., 420., false).expect("mid-flight");
        assert!((quarter - smoothstep(0.25)).abs() < 1e-6);
        assert!(quarter < 0.25);
        let late = remaining(Some(start), 419., 420., false).expect("still running");
        assert!(late > quarter && late < 1.);
    }

    #[test]
    fn easing_clamps_to_both_endpoints() {
        assert_eq!(smoothstep(-1.), 0.);
        assert_eq!(smoothstep(0.), 0.);
        assert!((smoothstep(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(smoothstep(1.), 1.);
        assert_eq!(smoothstep(2.), 1.);
    }
}

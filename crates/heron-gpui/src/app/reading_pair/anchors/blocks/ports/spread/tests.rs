use super::*;

fn paper(right: f32, middle: f32, height: f32) -> Port {
    Port {
        endpoint: Endpoint {
            id: String::new(),
            paper: true,
        },
        bounds: Bounds::new(
            point(px(right - 90.), px(middle - height * 0.5)),
            size(px(90.), px(height)),
        ),
        center: point(px(right), px(middle)),
        color: 0,
        active: false,
        enabled: true,
    }
}

fn compare(cache: &mut SpreadCache, mut ports: Vec<Port>, hits: usize) -> Vec<Port> {
    let centers = |ports: &[Port]| ports.iter().map(|port| port.center).collect::<Vec<_>>();
    let initial = centers(&ports);
    spread_ports(&mut ports);
    let expected = centers(&ports);
    for (port, center) in ports.iter_mut().zip(initial) {
        port.center = center;
    }
    assert_eq!(cache.apply(&mut ports), hits);
    assert_eq!(centers(&ports), expected);
    ports
}

#[test]
fn top_exit_spreads_along_the_edge_and_cached_frames_keep_both_coordinates() {
    let mut cache = SpreadCache::default();
    let nested = || {
        let mut pair = vec![paper(140., 130., 60.), paper(140., 150., 100.)];
        for port in &mut pair {
            port.center = Side::Top.center(port.bounds);
        }
        pair
    };
    let ports = compare(&mut cache, nested(), 0);
    assert_eq!(ports[0].center.y, px(100.));
    assert_eq!(ports[1].center.y, px(100.));
    assert_eq!((ports[0].center.x - ports[1].center.x).abs(), px(26.));
    compare(&mut cache, nested(), 2);
}

#[test]
fn fractional_preferred_center_change_moves_the_unchanged_parent() {
    let mut cache = SpreadCache::default();
    let nested = |offset| {
        let mut child = paper(142., 100., 12.);
        child.center.y += px(offset);
        vec![paper(150., 100., 160.), child]
    };
    let first = compare(&mut cache, nested(0.), 0);
    assert_eq!(first[0].center.y, px(74.));
    compare(&mut cache, nested(0.), 2);
    let moved = compare(&mut cache, nested(0.125), 0);
    assert_eq!(moved[0].center.y, px(74.125));
    let mut clipped = nested(0.125);
    clipped[0].bounds.size.width -= px(0.25);
    compare(&mut cache, clipped, 1);
}

#[test]
fn stable_height_order_and_shorter_frames_invalidate_the_suffix() {
    let mut cache = SpreadCache::default();
    let row = || {
        vec![
            paper(40., 100., 16.),
            paper(140., 100., 120.),
            paper(150., 100., 120.),
        ]
    };
    compare(&mut cache, row(), 0);
    let mut swapped = row();
    swapped.swap(1, 2);
    compare(&mut cache, swapped, 1);
    let mut shorter = row();
    shorter[1].enabled = false;
    shorter[2].endpoint.paper = false;
    compare(&mut cache, shorter, 1);
    compare(&mut cache, row(), 1);
    compare(&mut cache, Vec::new(), 0);
    compare(&mut cache, row(), 0);
}

#[test]
fn overflow_still_checks_cached_positions_and_other_overflow_ports() {
    let mut cache = SpreadCache::default();
    let inputs = || {
        let mut ports: Vec<_> = (0..MAX_PREFIX)
            .map(|index| paper(100. + index as f32 * 30., 100., 12.))
            .collect();
        ports.push(paper(100., 100., 120.));
        ports.push(paper(100., 100., 140.));
        ports
    };
    compare(&mut cache, inputs(), 0);
    let result = compare(&mut cache, inputs(), MAX_PREFIX);
    assert_eq!(cache.inputs.len(), MAX_PREFIX);
    assert_eq!(cache.placed.len(), MAX_PREFIX);
    assert_eq!(result[MAX_PREFIX].center.y, px(74.));
    assert_eq!(result[MAX_PREFIX + 1].center.y, px(126.));
}

#[test]
fn dense_drag_reuses_the_static_grid_and_matches_uncached_placements() {
    let mut cache = SpreadCache::default();
    let frame = |step: f32| {
        let mut ports = vec![
            paper(787. - step, 364. + step, 150.),
            paper(764. - step, 384. + step, 28.),
        ];
        ports.extend((0..98).map(|index| {
            let right = 156. + (index % 7) as f32 * 119.;
            let middle = 528. + (index / 7) as f32 * 36.;
            paper(right, middle, 24.)
        }));
        ports
    };
    compare(&mut cache, frame(0.), 0);
    for step in [1., 16., 32., 16., 0.] {
        compare(&mut cache, frame(step), 98);
        compare(&mut cache, frame(step), 100);
    }
}

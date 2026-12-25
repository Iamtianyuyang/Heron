use super::*;

#[test]
fn the_same_socket_only_enters_once_and_reduce_motion_finishes_it() {
    let mut cue = Callout::default();
    let now = Instant::now();
    let endpoint = Endpoint {
        id: "block".into(),
        paper: false,
    };
    let label = SharedString::from("松开连接 L199");
    assert_eq!(cue.enter(&endpoint, &label, now, false), Some(0.));
    assert_eq!(
        cue.enter(&endpoint, &label, now + CONFIRM / 2, false),
        Some(0.5)
    );
    assert_eq!(cue.enter(&endpoint, &label, now + CONFIRM, false), None);
    let refused = SharedString::from("已有关联");
    assert_eq!(cue.enter(&endpoint, &refused, now, true), None);
    assert_eq!(cue.enter(&endpoint, &refused, now, false), None);
}

#[test]
fn callout_flips_away_from_ink_and_falls_back_if_both_panes_are_full() {
    let paper = Rect::new(Point::default(), size(px(400.), px(350.)));
    let code = Rect::new(point(px(480.), px(0.)), size(px(400.), px(350.)));
    let anchor = point(px(428.), px(120.));
    let source = point(px(240.), px(220.));
    let size = size(px(110.), px(24.));
    let first = placement::place(anchor, source, paper, code, size, |_, _| true).unwrap();
    assert!(first.is_contained_within(&paper) && first.bottom() < anchor.y);
    let flipped = placement::place(anchor, source, paper, code, size, |_, page| !page).unwrap();
    assert!(flipped.is_contained_within(&code));
    assert!(placement::place(anchor, source, paper, code, size, |_, _| false).is_none());
    let path = Route::direct(source, anchor);
    assert_eq!(path.at(0.), Some(source));
    assert_eq!(path.at(1.), Some(anchor));
}

#[test]
fn both_rejected_and_valid_drops_snap_to_the_existing_port() {
    let mut scene = Overlay::default();
    for paper in [true, false, false] {
        let center = point(px(80. * scene.ports.len() as f32), px(100.));
        scene.ports.push(Port {
            center,
            endpoint: Endpoint {
                id: scene.ports.len().to_string(),
                paper,
            },
            bounds: Rect::new(center, size(px(64.), px(20.))),
            active: false,
            enabled: true,
            color: ACCENT,
        });
    }
    let wire = Wire {
        id: "wire".into(),
        paper: 0,
        code: 1,
        active: true,
        stroke: Stroke::Full,
        color: 0x2563EB,
    };
    for reason in [None, Some("已有关联")] {
        let snap = scene.redirect_snap(&wire, 2, reason);
        assert_eq!(scene.ports[snap.paper].center, scene.ports[0].center);
        assert_eq!(scene.ports[snap.code].center, scene.ports[2].center);
        assert_eq!(snap.refused, reason);
        assert_eq!(&*snap.label(Some(199)), reason.unwrap_or("松开改接 L199"));
    }
}

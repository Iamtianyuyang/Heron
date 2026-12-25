use super::*;

fn port(paper: bool) -> Port {
    let (center, bounds) = if paper {
        (
            point(px(787.), px(364.)),
            Bounds::new(point(px(480.), px(289.)), size(px(307.), px(150.))),
        )
    } else {
        (
            point(px(973.), px(364.)),
            Bounds::new(point(px(1021.), px(354.)), size(px(210.), px(20.))),
        )
    };
    Port {
        endpoint: Endpoint {
            id: "shared".into(),
            paper,
        },
        bounds,
        center,
        color: PALETTE[0],
        active: true,
        enabled: true,
    }
}

#[test]
fn paper_count_grows_left_without_changing_the_port() {
    let parent = port(true);
    for (count, width) in [(2, 22.), (10, 29.), (123, 36.)] {
        let label = paper_position(&parent, count, |_| true).unwrap();
        assert_eq!(label.size, size(px(width), px(16.)));
        assert_eq!(label.right(), px(780.));
        assert_eq!(label.center().y, px(364.));
        assert!(!label.dilate(px(1.)).intersects(&obstacle(&parent)));
    }
}

#[test]
fn paper_count_stays_inside_all_four_edges() {
    let mut paper = port(true);
    for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
        paper.center = side.center(paper.bounds);
        let label = paper_position(&paper, 2, |_| true).unwrap();
        assert!(label.is_contained_within(&paper.bounds));
        assert!(!label.dilate(px(1.)).intersects(&obstacle(&paper)));
    }
}

#[test]
fn nested_port_or_occupied_space_moves_or_suppresses_the_label() {
    let parent = port(true);
    let mut child = port(true);
    child.center.x -= px(23.);
    let blocked = obstacle(&child);
    let label = paper_position(&parent, 2, |rect| !rect.intersects(&blocked)).unwrap();
    assert_eq!(label.center().y, px(346.));
    assert!(paper_position(&parent, 2, |_| false).is_none());
    let mut badges = parameters::Badges::default();
    assert!(badges.reserve_count(label, None));
    assert!(!badges.reserve_count(label, None));
}

#[test]
fn no_count_on_single_disabled_or_glyph_ports() {
    let mut parent = port(true);
    for count in [0, 1] {
        assert!(paper_position(&parent, count, |_| true).is_none());
    }
    parent.enabled = false;
    assert!(paper_position(&parent, 2, |_| true).is_none());
    parent.enabled = true;
    parent.bounds.size = size(px(31.), px(37.));
    assert!(paper_position(&parent, 2, |_| true).is_none());
}

#[test]
fn fourteen_shared_code_rows_keep_their_own_centers_and_hit_areas() {
    let rows: Vec<_> = (0..14)
        .map(|index| px(363.5 + index as f32 * 20.))
        .collect();
    for left in [959.5, 959.75, 961.] {
        let view = Bounds::new(point(px(left), px(70.)), size(px(900.), px(900.)));
        for &row in &rows {
            let mut code = port(false);
            code.center = point(view.left() + px(12.), row);
            code.bounds.origin.y = row - px(10.);
            let label = code_position(&code, 7, view, &rows).unwrap();
            assert_eq!(label.size, size(px(16.), px(16.)));
            assert_eq!(label.center(), point(code.center.x.round(), row));
            assert!(label.left() >= px(964.) && label.right() <= px(981.));
            assert_eq!(code.hit_area().size, size(px(24.), px(12.)));
            assert_eq!(code.hit_area().center(), code.center);
            assert!(label.contains(&code.center));
        }
    }
    assert_eq!(code_background(0xEA580C, false), PANEL);
    assert_eq!(code_background(0xEA580C, true), 0xFCEAE0);
}

#[test]
fn narrow_or_crowded_code_ports_keep_the_original_dot() {
    let mut code = port(false);
    let view = Bounds::new(point(px(961.), px(70.)), size(px(900.), px(900.)));
    let center = code.center.y;
    for rows in [
        [center - px(12.), center],
        [center, center + px(13.)],
        [center, center + px(17.)],
        [center, center],
    ] {
        assert!(code_position(&code, 7, view, &rows).is_none());
    }
    assert!(code_position(&code, 7, view, &[center, center + px(18.)]).is_some());
    for count in [0, 1, 10, 100] {
        assert!(code_position(&code, count, view, &[center]).is_none());
    }
    let narrow = Bounds::new(view.origin, size(px(58.), view.size.height));
    assert!(code_position(&code, 7, narrow, &[center]).is_none());
    code.enabled = false;
    assert!(code_position(&code, 7, view, &[center]).is_none());
    code.enabled = true;
    code.bounds.size.width = px(22.);
    assert!(code_position(&code, 7, view, &[center]).is_none());
}

#[test]
fn a_clipped_or_displaced_code_port_never_labels_the_next_row() {
    let code = port(false);
    for (top, bottom) in [(359., 900.), (70., 369.)] {
        let view = Bounds::from_corners(point(px(961.), px(top)), point(px(1861.), px(bottom)));
        assert!(code_position(&code, 7, view, &[code.center.y]).is_none());
    }
    let mut displaced = code;
    displaced.center.y += px(13.);
    let view = Bounds::new(point(px(961.), px(70.)), size(px(900.), px(900.)));
    assert!(code_position(&displaced, 7, view, &[displaced.center.y]).is_none());
}

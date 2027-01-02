use super::*;
use ports::Endpoint;
use Stroke::{Faint, Full, Omitted};

fn scene(rows: &[(f32, f32)], selected: Option<usize>) -> Overlay {
    let mut overlay = Overlay::default();
    for (index, &(paper, code)) in rows.iter().enumerate() {
        let active = selected == Some(index);
        for (left, height, is_paper) in [(100., paper, true), (300., code, false)] {
            let center = point(px(left), px(height));
            overlay.ports.push(Port {
                endpoint: Endpoint {
                    id: index.to_string(),
                    paper: is_paper,
                },
                bounds: Bounds::new(center, size(px(20.), px(20.))),
                center,
                color: 0,
                active,
                enabled: true,
            });
        }
        overlay.wires.push(Wire {
            id: index.to_string(),
            paper: index * 2,
            code: index * 2 + 1,
            active,
            stroke: Full,
            color: 0x2563EB,
        });
    }
    overlay
}

fn strokes(overlay: &Overlay, hovered: Option<usize>) -> Vec<Stroke> {
    overlay
        .wires
        .iter()
        .map(|wire| wire.displayed(hovered))
        .collect()
}

#[test]
fn dense_frame_tones_preserve_family_and_shared_ports() {
    let mut blocks = Blocks::default();
    blocks.parents.insert("1".into(), "0".into());
    let selected = Some("0");
    assert_eq!(blocks.paper_emphasis("0", selected, true), Emphasis::Paper);
    assert_eq!(
        blocks.paper_emphasis("1", selected, true),
        Emphasis::Related
    );
    assert_eq!(blocks.paper_emphasis("2", selected, true), Emphasis::Quiet);
    assert_eq!(blocks.paper_emphasis("2", selected, false), Emphasis::Rest);
    let mut overlay = scene(&[(20., 20.); 100], Some(0));
    overlay.wires[3].code = overlay.wires[0].code;
    let before = overlay.ports.iter().map(Port::hit_area).collect::<Vec<_>>();
    overlay.plan_strokes(StrokeMode::Auto, selected, &blocks.parents);
    assert!(overlay.related[overlay.wires[1].code]);
    assert!(!overlay.related[overlay.wires[2].paper]);
    assert!(overlay.related[overlay.wires[3].paper]);
    assert!(overlay.ports.iter().map(Port::hit_area).eq(before));
}

#[test]
fn auto_keeps_sparse_wires_full_and_dims_a_crowded_page() {
    let mut sparse = scene(&[(10., 10.), (20., 20.), (30., 30.)], None);
    sparse.plan_strokes(StrokeMode::Auto, None, &HashMap::new());
    assert_eq!(strokes(&sparse, None), [Full; 3]);

    let mut crowded = scene(&[(10., 10.); 4], None);
    crowded.plan_strokes(StrokeMode::Auto, None, &HashMap::new());
    assert_eq!(strokes(&crowded, None), [Faint; 4]);
}

#[test]
fn auto_faintens_unrelated_wires_behind_a_selection_and_hover_restores_one() {
    let mut overlay = scene(&[(10., 30.), (20., 20.), (10., 20.)], Some(0));
    overlay.plan_strokes(StrokeMode::Auto, Some("0"), &HashMap::new());
    assert_eq!(strokes(&overlay, None), [Full, Faint, Faint]);
    let hovered = overlay.wires[1].paper;
    assert_eq!(strokes(&overlay, Some(hovered)), [Full, Full, Faint]);
}

#[test]
fn auto_faintens_at_eight_wires_and_omits_unrelated_at_nine() {
    let mut eight = scene(&[(10., 10.); 8], None);
    eight.plan_strokes(StrokeMode::Auto, None, &HashMap::new());
    assert_eq!(strokes(&eight, None), [Faint; 8]);

    let mut nine = scene(&[(10., 10.); 9], None);
    nine.plan_strokes(StrokeMode::Auto, None, &HashMap::new());
    assert_eq!(strokes(&nine, None), [Omitted; 9]);
    let hovered = nine.wires[3].code;
    let mut revealed = [Omitted; 9];
    revealed[3] = Full;
    assert_eq!(strokes(&nine, Some(hovered)), revealed);
}

#[test]
fn focus_omits_unrelated_wires_only_when_a_selection_exists() {
    let mut selected = scene(&[(10., 30.), (20., 20.), (10., 20.)], Some(0));
    selected.plan_strokes(StrokeMode::Focus, Some("0"), &HashMap::new());
    assert_eq!(strokes(&selected, None), [Full, Omitted, Omitted]);

    let mut crowded = scene(&[(10., 10.); 4], None);
    crowded.plan_strokes(StrokeMode::Focus, None, &HashMap::new());
    assert_eq!(strokes(&crowded, None), [Faint; 4]);

    let mut sparse = scene(&[(10., 10.), (20., 20.)], None);
    sparse.plan_strokes(StrokeMode::Focus, None, &HashMap::new());
    assert_eq!(strokes(&sparse, None), [Full; 2]);
}

#[test]
fn all_keeps_every_wire_full_and_hidden_omits_every_wire() {
    for rows in [&[(10., 10.), (20., 20.)][..], &[(10., 10.); 12]] {
        let mut all = scene(rows, Some(0));
        all.plan_strokes(StrokeMode::All, Some("0"), &HashMap::new());
        assert_eq!(strokes(&all, None), vec![Full; rows.len()]);

        let mut hidden = scene(rows, Some(0));
        hidden.plan_strokes(StrokeMode::Hidden, Some("0"), &HashMap::new());
        assert_eq!(strokes(&hidden, None), vec![Omitted; rows.len()]);
    }
}

#[test]
fn opacity_orders_hover_selected_related_faint_sparse_and_hidden() {
    assert_eq!(
        (
            SELECTED_OPACITY,
            HOVERED_OPACITY,
            RELATED_OPACITY,
            FAINT_OPACITY,
            SPARSE_OPACITY,
        ),
        (0.90, 0.76, 0.55, 0.16, 0.72)
    );
    assert_eq!(wire_opacity(Full, true, false, false), SELECTED_OPACITY);
    assert_eq!(wire_opacity(Faint, true, false, false), SELECTED_OPACITY);
    assert_eq!(wire_opacity(Faint, true, true, false), HOVERED_OPACITY);
    assert_eq!(wire_opacity(Full, false, false, true), RELATED_OPACITY);
    assert_eq!(wire_opacity(Faint, false, false, false), FAINT_OPACITY);
    assert_eq!(wire_opacity(Full, false, false, false), SPARSE_OPACITY);
    assert_eq!(wire_opacity(Omitted, false, false, false), 0.);
    const {
        assert!(HOVERED_OPACITY < SELECTED_OPACITY);
        assert!(RELATED_OPACITY < HOVERED_OPACITY);
        assert!(FAINT_OPACITY < RELATED_OPACITY);
        assert!(RELATED_OPACITY < SPARSE_OPACITY && SPARSE_OPACITY < SELECTED_OPACITY);
    }
    assert!(FAINT_WIDTH < super::super::overlay::stroke_width(false));
}

#[test]
fn current_group_includes_shared_ports_and_immediate_family_only() {
    let mut overlay = scene(&[(20., 20.); 7], Some(1));
    let parents = HashMap::from([
        ("1".into(), "0".into()),
        ("2".into(), "1".into()),
        ("3".into(), "0".into()),
        ("4".into(), "2".into()),
    ]);
    overlay.wires[5].paper = overlay.wires[1].paper;
    overlay.wires[6].code = overlay.wires[1].code;
    overlay.plan_strokes(StrokeMode::Focus, Some("1"), &parents);
    assert_eq!(
        strokes(&overlay, None),
        [Full, Full, Full, Omitted, Full, Full, Full]
    );
    assert!(overlay.related[overlay.wires[1].code]);
    assert!(overlay.related[overlay.wires[5].paper]);
    assert!(overlay.related[overlay.wires[6].code]);
}

#[test]
fn all_keeps_current_family_related_and_every_wire_full_on_hover() {
    let mut overlay = scene(&[(20., 20.); 100], Some(0));
    let parents = HashMap::from([("1".into(), "0".into())]);
    for group in overlay.wires[2..].chunks_mut(7) {
        let shared = group[0].code;
        for wire in group {
            wire.code = shared;
        }
    }
    overlay.plan_strokes(StrokeMode::All, Some("0"), &parents);
    assert_eq!(strokes(&overlay, None), [Full; 100]);
    assert_eq!(strokes(&overlay, Some(overlay.wires[2].paper)), [Full; 100]);
    assert_eq!(strokes(&overlay, Some(overlay.wires[2].code)), [Full; 100]);
}

#[test]
fn all_keeps_crossing_wires_visible_and_emphasizes_the_selected_endpoints() {
    let mut overlay = scene(&[(10., 90.), (90., 10.), (50., 50.)], Some(1));
    overlay.wires[2].code = overlay.wires[1].code;
    overlay.plan_strokes(StrokeMode::All, Some("1"), &HashMap::new());
    assert_eq!(strokes(&overlay, None), [Full, Full, Full]);
}

#[test]
fn sparse_pages_stay_full_without_a_selection() {
    let rows = [(20., 20.), (60., 60.), (80., 80.), (100., 100.)];
    let mut sparse = scene(&rows[..3], None);
    sparse.plan_strokes(StrokeMode::Auto, None, &HashMap::new());
    assert_eq!(strokes(&sparse, None), [Full; 3]);

    let mut all = scene(&rows, None);
    all.plan_strokes(StrokeMode::All, None, &HashMap::new());
    assert_eq!(strokes(&all, None), [Full; 4]);
}

#[test]
fn offscreen_selection_still_dims_and_keeps_unrelated_wires_hit_testable() {
    let rows = [(20., 20.), (60., 60.), (80., 80.), (100., 100.)];
    for selected in [None, Some("outside")] {
        for mode in [StrokeMode::Auto, StrokeMode::Focus] {
            let mut dense = scene(&rows, None);
            dense.plan_strokes(mode, selected, &HashMap::new());
            let expected = if mode == StrokeMode::Focus && selected.is_some() {
                Omitted
            } else {
                Faint
            };
            assert_eq!(strokes(&dense, None), [expected; 4], "mode {mode:?}");
            let mut hovered = [expected; 4];
            hovered[0] = Full;
            assert_eq!(strokes(&dense, Some(1)), hovered, "mode {mode:?}");
            if expected == Faint {
                assert!(dense.closest_wire(point(px(280.), px(20.))).is_some());
            }
        }
    }
}

#[test]
fn divider_selects_visible_wires_and_skips_omitted_ones() {
    let rows = [(20., 20.), (60., 60.), (80., 80.), (100., 100.)];
    for (mode, unrelated) in [
        (StrokeMode::All, Some("1")),
        (StrokeMode::Auto, Some("1")),
        (StrokeMode::Hidden, None),
        (StrokeMode::Focus, None),
    ] {
        let mut overlay = scene(&rows, Some(0));
        overlay.plan_strokes(mode, Some("0"), &HashMap::new());
        let selected = (mode != StrokeMode::Hidden).then_some("0");
        assert_eq!(
            overlay.closest_wire(point(px(280.), px(20.))),
            selected,
            "mode {mode:?}"
        );
        assert_eq!(
            overlay.closest_wire(point(px(280.), px(60.))),
            unrelated,
            "mode {mode:?}"
        );
    }
}

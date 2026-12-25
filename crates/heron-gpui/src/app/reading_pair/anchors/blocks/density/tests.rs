use super::*;
use ports::Endpoint;
use Stroke::Full;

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
fn auto_focus_and_all_modes_keep_every_crossing_or_dense_wire_full() {
    for (rows, expected) in [
        (
            &[(10., 10.), (20., 20.), (30., 30.)][..],
            vec![Full, Full, Full],
        ),
        (
            &[(10., 10.), (20., 20.), (30., 30.), (40., 40.)],
            vec![Full, Full, Full, Full],
        ),
        (&[(10., 30.), (20., 20.)], vec![Full, Full]),
        (&[(10., 30.), (10., 20.)], vec![Full, Full]),
        (&[(10., 30.), (20., 30.)], vec![Full, Full]),
        (
            &[(10., 10.), (20., 40.), (30., 30.)],
            vec![Full, Full, Full],
        ),
    ] {
        for mode in [StrokeMode::Auto, StrokeMode::Focus, StrokeMode::All] {
            let mut overlay = scene(rows, Some(0));
            overlay.plan_strokes(mode, Some("0"), &HashMap::new());
            assert_eq!(strokes(&overlay, None), expected, "mode {mode:?}");
        }
    }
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
    assert_eq!(strokes(&overlay, None), [Full; 7]);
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
fn no_selection_or_offscreen_selection_still_draws_every_wire_in_non_hidden_modes() {
    let rows = [(20., 20.), (60., 60.), (80., 80.), (100., 100.)];
    for selected in [None, Some("outside")] {
        let mut sparse = scene(&rows[..3], None);
        sparse.plan_strokes(StrokeMode::Auto, selected, &HashMap::new());
        assert_eq!(strokes(&sparse, None), [Full; 3]);
        let mut all = scene(&rows, None);
        all.plan_strokes(StrokeMode::All, selected, &HashMap::new());
        assert_eq!(strokes(&all, None), [Full; 4]);
        for mode in [StrokeMode::Auto, StrokeMode::Focus] {
            let mut dense = scene(&rows, None);
            dense.plan_strokes(mode, selected, &HashMap::new());
            assert_eq!(strokes(&dense, None), [Full; 4]);
            assert_eq!(strokes(&dense, Some(1)), [Full; 4]);
            assert!(dense.closest_wire(point(px(280.), px(20.))).is_some());
        }
    }
}

#[test]
fn divider_selects_every_visible_wire_and_skips_explicitly_hidden_wires() {
    let rows = [(20., 20.), (60., 60.), (80., 80.), (100., 100.)];
    for mode in [
        StrokeMode::All,
        StrokeMode::Auto,
        StrokeMode::Hidden,
        StrokeMode::Focus,
    ] {
        let mut overlay = scene(&rows, Some(0));
        overlay.plan_strokes(mode, Some("0"), &HashMap::new());
        let selected = (mode != StrokeMode::Hidden).then_some("0");
        let unrelated = (mode != StrokeMode::Hidden).then_some("1");
        assert_eq!(overlay.closest_wire(point(px(280.), px(20.))), selected);
        assert_eq!(overlay.closest_wire(point(px(280.), px(60.))), unrelated);
    }
}

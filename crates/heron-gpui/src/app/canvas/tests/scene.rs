use super::*;
use heron_domain::{
    CodeAnchor, LinksFile, PageArea, QuoteAnchor, RegionKind, Review, Role, Source, TheoryAnchor,
    TheoryRange,
};

fn quote(text: &str) -> QuoteAnchor {
    QuoteAnchor {
        text: text.to_string(),
        prefix: String::new(),
        suffix: String::new(),
        ordinal: 1,
        hash: format!("sha256:{}", "a".repeat(64)),
    }
}

fn region(id: &str, summary: &str, top: u32) -> Region {
    Region {
        id: id.to_string(),
        parent_id: None,
        theory: TheoryRange {
            path: "theory/ddpm.md".to_string(),
            heading: Vec::new(),
            start: quote("alpha"),
            end: quote("beta"),
            area: Some(PageArea {
                page: 1,
                left: 100_000,
                top,
                right: 500_000,
                bottom: top + 100_000,
                digest: "b".repeat(64),
            }),
        },
        kind: RegionKind::Objective,
        label: id.to_string(),
        summary: summary.to_string(),
        source: Source::User,
        review: Review::Confirmed,
        muted: false,
        color: Some(0),
        created_at: String::new(),
        updated_at: String::new(),
    }
}

fn link(id: &str, region_id: &str, note: &str) -> Link {
    Link {
        id: id.to_string(),
        region_id: Some(region_id.to_string()),
        role: Role::Implements,
        theory: TheoryAnchor {
            path: "theory/ddpm.md".to_string(),
            heading: Vec::new(),
            quote: quote("alpha"),
        },
        code: CodeAnchor {
            path: "src/train.py".to_string(),
            symbol: None,
            language: Some("python".to_string()),
            start: 10,
            end: 10,
            start_column: Some(5),
            end_column: Some(15),
            snippet: "return model(x, t)".to_string(),
            hash: format!("sha256:{}", "c".repeat(64)),
        },
        note: note.to_string(),
        source: Source::User,
        review: Review::Confirmed,
        muted: false,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

fn sample_scene(width: u32, height: u32) -> CanvasBaseScene {
    let regions = vec![
        region("region_b", "second summary", 300_000),
        region("region_a", "first summary", 100_000),
    ];
    let links = vec![link("link_a", "region_a", "实现备注")];
    let mut standalone = link("standalone", "none", "").code;
    standalone.start = 24;
    standalone.end = 28;
    standalone.snippet = "optimizer.zero_grad()".to_string();
    standalone.hash = format!("sha256:{}", "e".repeat(64));
    let code_blocks = vec![CodeBlock {
        id: "code_1".to_string(),
        color: 1,
        code: standalone,
    }];
    CanvasBaseScene::build(
        "theory/ddpm.md",
        &regions,
        &links,
        &code_blocks,
        &[],
        None,
        Some(&"b".repeat(64)),
        CanvasViewport { width, height },
    )
}

#[test]
fn scene_orders_regions_and_builds_wires_and_notes() {
    let scene = sample_scene(804, 700);
    assert_eq!(scene.regions.len(), 2);
    assert_eq!(scene.regions[0].id, "region_a");
    assert_eq!(scene.code_cards.len(), 2);
    assert_eq!(scene.notes.len(), 1);
    assert_eq!(scene.wires.len(), 1);
    assert!(scene.regions[1].rect.y > scene.regions[0].rect.y);
    assert!(!scene.regions[0].rect.intersects(scene.regions[1].rect));
}

#[test]
fn hit_testing_prioritizes_edit_handles_ports_and_wire() {
    let scene = sample_scene(804, 700);
    let region = &scene.regions[0];
    assert!(matches!(
        scene.hit_test(region.edit_button.center(), 0.0),
        CanvasHit::EditButton { .. }
    ));
    assert!(matches!(
        scene.hit_test(CanvasCorner::BottomRight.point(region.rect), 0.0),
        CanvasHit::ResizeHandle { .. }
    ));
    assert!(matches!(
        scene.hit_test(region.output_port, 0.0),
        CanvasHit::Port { .. }
    ));
    let wire = &scene.wires[0];
    let (control_a, control_b) = wire_curve_control_points(wire.from, wire.to, false);
    let midpoint = cubic_point(wire.from, control_a, control_b, wire.to, 0.5);
    assert!(matches!(
        scene.hit_test(midpoint, 0.0),
        CanvasHit::Wire { .. }
    ));
}

#[test]
fn manual_positions_survive_layout_with_relative_y() {
    let saved = CanvasSavedPosition {
        document_path: "theory/ddpm.md".to_string(),
        note_key: "region_a".to_string(),
        page: 0,
        x: 250_000,
        y: 100_000,
        width: 400_000,
        height: None,
        inline: false,
    };
    let regions = vec![region("region_a", "first", 100_000)];
    let scene = CanvasBaseScene::build(
        "theory/ddpm.md",
        &regions,
        &[],
        &[],
        &[saved],
        None,
        Some(&"b".repeat(64)),
        CanvasViewport {
            width: 800,
            height: 600,
        },
    );
    let rect = scene.regions[0].rect;
    assert_eq!(rect.x, 200.0);
    assert_eq!(rect.width, 320.0);
    assert!(rect.y > scene.regions[0].auto_rect.y);
}

#[test]
fn narrow_layout_stacks_code_cards_below_regions() {
    let scene = sample_scene(324, 480);
    assert!(scene.narrow);
    assert!(scene.code_cards[0].rect.y >= scene.regions.last().unwrap().rect.bottom());
    assert_eq!(
        scene.regions[0].output_port.x,
        scene.regions[0].rect.center().x
    );
}

#[test]
fn manual_region_move_does_not_shift_later_auto_layout() {
    let saved = CanvasSavedPosition {
        document_path: "theory/ddpm.md".to_string(),
        note_key: "region_a".to_string(),
        page: 0,
        x: 250_000,
        y: 100_000,
        width: 400_000,
        height: None,
        inline: false,
    };
    let regions = vec![
        region("region_b", "second", 300_000),
        region("region_a", "first", 100_000),
    ];
    let scene = CanvasBaseScene::build(
        "theory/ddpm.md",
        &regions,
        &[],
        &[],
        &[saved],
        None,
        None,
        CanvasViewport {
            width: 800,
            height: 600,
        },
    );
    let first = &scene.regions[0];
    let second = &scene.regions[1];
    assert_eq!(first.rect.x, 200.0);
    assert_eq!(first.rect.y, 88.0);
    assert_eq!(first.auto_rect.y, 28.0);
    assert_eq!(second.auto_rect.y, 126.0);
    assert_eq!(second.rect.y, 126.0);
    assert!(scene.content_height >= first.rect.bottom() + 18.0);
}

#[test]
fn normalized_document_paths_restore_positions() {
    let saved = CanvasSavedPosition {
        document_path: "theory/ddpm.md".to_string(),
        note_key: "region_a".to_string(),
        page: 0,
        x: 250_000,
        y: 100_000,
        width: 400_000,
        height: None,
        inline: false,
    };
    let mut region = region("region_a", "first", 100_000);
    region.theory.path = "THEORY\\DDPM.MD".to_string();
    let scene = CanvasBaseScene::build(
        "theory/ddpm.md",
        &[region],
        &[],
        &[],
        &[saved],
        None,
        None,
        CanvasViewport {
            width: 800,
            height: 600,
        },
    );
    assert_eq!(scene.regions.len(), 1);
    assert_eq!(scene.regions[0].rect.x, 200.0);
    assert_eq!(scene.regions[0].rect.width, 320.0);
}

#[test]
fn pdf_positions_round_trip_only_on_their_saved_page() {
    let mut pdf_region = region("region_a", "first", 100_000);
    pdf_region.theory.path = "papers/paper.pdf".to_string();
    pdf_region.theory.area = None;
    let saved = CanvasSavedPosition {
        document_path: "papers/paper.pdf".to_string(),
        note_key: "region_a".to_string(),
        page: 2,
        x: 400_000,
        y: 300_000,
        width: 300_000,
        height: Some(300_000),
        inline: false,
    };
    let viewport = CanvasViewport {
        width: 800,
        height: 600,
    };
    let first_page = CanvasBaseScene::build(
        "papers/paper.pdf",
        std::slice::from_ref(&pdf_region),
        &[],
        &[],
        std::slice::from_ref(&saved),
        Some(0),
        None,
        viewport,
    );
    assert_eq!(first_page.regions[0].rect.x, 28.0);
    assert_eq!(first_page.regions[0].rect.y, 28.0);

    let second_page = CanvasBaseScene::build(
        "papers/paper.pdf",
        &[pdf_region],
        &[],
        &[],
        std::slice::from_ref(&saved),
        Some(1),
        None,
        viewport,
    );
    let rect = second_page.regions[0].rect;
    assert_eq!(rect.x, 320.0);
    assert!((rect.y - 180.0).abs() < 0.01);
    assert!((rect.width - 240.0).abs() < 0.01);
    assert!((rect.height - 180.0).abs() < 0.01);
    let target = CanvasTarget::Region {
        id: "region_a".to_string(),
    };
    let pdf_saved = saved_position_from_rect(
        "papers/paper.pdf",
        &target,
        rect,
        second_page.regions[0].auto_rect,
        viewport,
        2,
        true,
    )
    .unwrap();
    assert_eq!(pdf_saved.page, 2);
    assert_eq!(pdf_saved.x, 400_000);
    assert_eq!(pdf_saved.y, 300_000);
    assert_eq!(pdf_saved.width, 300_000);
    assert_eq!(pdf_saved.height, Some(300_000));
    assert!(pdf_saved.inline);

    let markdown_saved = saved_position_from_rect(
        "theory/ddpm.md",
        &target,
        CanvasRect::new(200.0, 88.0, 320.0, 88.0),
        CanvasRect::new(28.0, 28.0, 476.0, 88.0),
        viewport,
        0,
        false,
    )
    .unwrap();
    assert_eq!(markdown_saved.page, 0);
    assert_eq!(markdown_saved.y, 100_000);
    assert_eq!(markdown_saved.height, Some(146_667));
}

#[test]
fn code_key_distinguishes_hash_and_missing_columns() {
    let base = link("link_a", "region_a", "").code;
    let mut hash_changed = base.clone();
    hash_changed.hash = format!("sha256:{}", "f".repeat(64));
    assert_ne!(code_key(&base), code_key(&hash_changed));

    let mut zero_column = base.clone();
    zero_column.start_column = Some(0);
    let mut missing_column = base.clone();
    missing_column.start_column = None;
    assert_ne!(code_key(&zero_column), code_key(&missing_column));
    assert_ne!(code_key(&base), code_key(&zero_column));

    let regions = vec![region("region_a", "first", 100_000)];
    let links = vec![link("link_a", "region_a", "shared note")];
    let duplicate = CodeBlock {
        id: "code_duplicate".to_string(),
        color: 1,
        code: links[0].code.clone(),
    };
    let scene = CanvasBaseScene::build(
        "theory/ddpm.md",
        &regions,
        &links,
        &[duplicate],
        &[],
        None,
        None,
        CanvasViewport {
            width: 804,
            height: 700,
        },
    );
    assert_eq!(scene.code_cards.len(), 1);
    assert_eq!(scene.wires.len(), 1);
}

#[test]
fn muted_records_are_hidden_and_stale_pdf_notes_are_flagged() {
    let mut active = region("region_a", "first", 100_000);
    active.theory.area.as_mut().unwrap().digest = "d".repeat(64);
    let mut muted = region("region_muted", "hidden", 200_000);
    muted.muted = true;
    let visible_link = link("link_visible", "region_a", "visible note");
    let mut muted_link = link("link_muted", "region_a", "hidden note");
    muted_link.muted = true;
    let scene = CanvasBaseScene::build(
        "theory/ddpm.md",
        &[active, muted],
        &[visible_link, muted_link],
        &[],
        &[],
        Some(0),
        Some(&"b".repeat(64)),
        CanvasViewport {
            width: 804,
            height: 700,
        },
    );
    assert_eq!(scene.regions.len(), 1);
    assert_eq!(scene.regions[0].id, "region_a");
    assert!(scene.regions[0].stale);
    assert_eq!(scene.notes.len(), 1);
    assert_eq!(scene.notes[0].link_id, "link_visible");
    assert!(scene.notes[0].stale);
    assert_eq!(scene.wires.len(), 1);
    assert_eq!(scene.wires[0].link_id, "link_visible");
}

#[test]
fn scrolled_wire_hit_testing_uses_content_coordinates() {
    let scene = sample_scene(804, 700);
    let wire = &scene.wires[0];
    let (control_a, control_b) = wire_curve_control_points(wire.from, wire.to, scene.narrow);
    let midpoint = cubic_point(wire.from, control_a, control_b, wire.to, 0.5);
    let scroll_y = 40.0;
    let hit = scene.hit_test(midpoint.shifted(0.0, -scroll_y), scroll_y);
    assert!(matches!(
        hit,
        CanvasHit::Wire { link_id } if link_id == wire.link_id
    ));
}

#[test]
fn note_only_shows_and_accepts_bottom_right_resize_handle() {
    let scene = sample_scene(804, 700);
    let note = &scene.notes[0];
    assert!(matches!(
        scene.hit_test(CanvasCorner::BottomRight.point(note.rect), 0.0),
        CanvasHit::ResizeHandle {
            target: CanvasTarget::LinkNote { .. },
            corner: CanvasCorner::BottomRight,
        }
    ));
    assert!(!matches!(
        scene.hit_test(CanvasCorner::TopLeft.point(note.rect), 0.0),
        CanvasHit::ResizeHandle { .. }
    ));
    let region = &scene.regions[0];
    assert!(matches!(
        scene.hit_test(CanvasCorner::TopLeft.point(region.rect), 0.0),
        CanvasHit::ResizeHandle {
            target: CanvasTarget::Region { .. },
            corner: CanvasCorner::TopLeft,
        }
    ));
}

#[test]
fn nearest_glyph_position_prefers_the_clicked_visual_line() {
    let positions = vec![
        CanvasNoteGlyphPosition {
            byte: 0,
            x: 10.0,
            y: 10.0,
            line_height: 18.0,
        },
        CanvasNoteGlyphPosition {
            byte: 1,
            x: 30.0,
            y: 10.0,
            line_height: 18.0,
        },
        CanvasNoteGlyphPosition {
            byte: 2,
            x: 10.0,
            y: 28.0,
            line_height: 18.0,
        },
        CanvasNoteGlyphPosition {
            byte: 3,
            x: 25.0,
            y: 28.0,
            line_height: 18.0,
        },
    ];
    assert_eq!(
        nearest_glyph_position(&positions, CanvasPoint::new(400.0, 38.0)),
        3
    );
    assert_eq!(
        nearest_glyph_position(&positions, CanvasPoint::new(0.0, 12.0)),
        0
    );
    assert_eq!(
        nearest_glyph_position(&positions, CanvasPoint::new(22.0, 36.0)),
        3
    );
}

#[test]
fn resize_clamps_width_and_height_without_flipping() {
    let target = CanvasTarget::Region {
        id: "region_a".to_string(),
    };
    let mut drag = CanvasDrag::Resize {
        target,
        corner: CanvasCorner::TopLeft,
        start_pointer: CanvasPoint::new(40.0, 40.0),
        original_rect: CanvasRect::new(40.0, 40.0, 300.0, 100.0),
        preview_rect: CanvasRect::new(40.0, 40.0, 300.0, 100.0),
        moved: false,
    };
    updated_resize_rect(&mut drag, CanvasPoint::new(900.0, 40.0), 804.0, 700.0);
    let CanvasDrag::Resize {
        preview_rect,
        moved,
        ..
    } = drag
    else {
        unreachable!()
    };
    assert!(moved);
    assert!(preview_rect.width >= CANVAS_MIN_CARD_WIDTH);
    assert!(preview_rect.height >= CANVAS_MIN_CARD_HEIGHT);
    assert!(preview_rect.x >= 4.0);
    assert!(preview_rect.y >= 4.0);
    assert!((preview_rect.right() - 340.0).abs() < 0.01);
    assert!((preview_rect.bottom() - 140.0).abs() < 0.01);
}

#[test]
fn resize_updates_both_dimensions_around_opposite_anchor() {
    let target = CanvasTarget::LinkNote {
        link_id: "link_a".to_string(),
    };
    let mut drag = CanvasDrag::Resize {
        target,
        corner: CanvasCorner::BottomRight,
        start_pointer: CanvasPoint::new(300.0, 160.0),
        original_rect: CanvasRect::new(100.0, 80.0, 200.0, 80.0),
        preview_rect: CanvasRect::new(100.0, 80.0, 200.0, 80.0),
        moved: false,
    };
    updated_resize_rect(&mut drag, CanvasPoint::new(360.0, 190.0), 804.0, 700.0);
    let CanvasDrag::Resize {
        preview_rect,
        moved,
        ..
    } = drag
    else {
        unreachable!()
    };
    assert!(moved);
    assert_eq!(preview_rect.x, 100.0);
    assert_eq!(preview_rect.y, 80.0);
    assert!((preview_rect.width - 260.0).abs() < 0.01);
    assert!((preview_rect.height - 110.0).abs() < 0.01);
}

#[test]
fn stale_pdf_digest_is_flagged() {
    let scene = sample_scene(804, 700);
    assert!(scene.regions.iter().all(|region| !region.stale));
    let stale = CanvasBaseScene::build(
        "theory/ddpm.md",
        &[region("region_a", "", 100_000)],
        &[],
        &[],
        &[],
        Some(0),
        Some(&"d".repeat(64)),
        CanvasViewport {
            width: 804,
            height: 700,
        },
    );
    assert!(stale.regions[0].stale);
}

#[test]
fn utf16_mapping_clamps_inside_emoji() {
    let text = "a😀b";
    assert_eq!(byte_offset_from_utf16(text, 0), 0);
    assert_eq!(byte_offset_from_utf16(text, 1), 1);
    assert_eq!(byte_offset_from_utf16(text, 2), 1);
    assert_eq!(byte_offset_from_utf16(text, 3), 5);
    assert_eq!(byte_offset_from_utf16(text, 99), text.len());
}

#[test]
fn empty_links_file_has_positive_content_height() {
    let file = LinksFile::default();
    assert!(file.regions.is_empty());
    let scene = CanvasBaseScene::build(
        "theory/ddpm.md",
        &file.regions,
        &file.links,
        &file.code_blocks,
        &[],
        None,
        None,
        CanvasViewport {
            width: 324,
            height: 480,
        },
    );
    assert!(scene.content_height >= 480.0);
}

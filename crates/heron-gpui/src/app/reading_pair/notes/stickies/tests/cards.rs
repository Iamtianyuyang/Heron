use super::*;

/// The shared card frame keeps the flourish inset inside the paper and leaves
/// the rest of the row to the note text.
#[test]
fn clip_inset_stays_inside_the_paper_and_leaves_the_text_its_row() {
    let card = Bounds::new(
        point(px(10.), px(20.)),
        size(
            px(crate::app::reading_pair::notes::stickies::pins::WIDTH),
            px(crate::app::reading_pair::notes::stickies::pins::HEIGHT),
        ),
    );
    let rect = crate::app::reading_pair::notes::stickies::pins::clip_rect(card);
    assert!(card.contains(&rect.origin));
    // tool_motion::clip needs 8 DIP of paper plus its 2 DIP inset on each side.
    assert!(rect.size.width >= px(12.));
    assert!(rect.size.height >= px(22.));
    assert!(rect.right() <= card.right());
    assert!(rect.bottom() <= card.bottom());
    // The text keeps more than half the card beside the inset.
    assert!(f32::from(rect.size.width) < f32::from(card.size.width) * 0.5);
}

#[gpui::test]
fn pinned_note_keeps_one_paper_card_and_opens_full_text_in_the_editor(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let source = source_point(view);
    place(view, source);
    let body = "一条足够长的便签正文用于确认纸片只显示一行预览而全文仍由既有展开编辑器呈现";
    view.simulate_input(body);
    click(view, "desk-note-save");
    pump_visual_until(view, &app, |app| !app.sticky_pending());

    let card = view.debug_bounds("desk-source-note-pin").unwrap();
    assert_eq!(
        f32::from(card.size.width),
        crate::app::reading_pair::notes::stickies::pins::WIDTH
    );
    assert_eq!(
        f32::from(card.size.height),
        crate::app::reading_pair::notes::stickies::pins::HEIGHT
    );
    let grip = view.debug_bounds("desk-note-grip").unwrap();
    assert!((grip.origin.x - card.origin.x).abs() <= px(1.5));
    assert!((grip.origin.y - card.origin.y).abs() <= px(1.5));
    assert!(
        f32::from(grip.size.width) <= f32::from(card.size.width) / 3.,
        "the flourish inset must leave the note text most of the card"
    );
    assert!(
        f32::from(grip.size.height) + 2. >= f32::from(card.size.height),
        "the flourish spans the paper's full height"
    );

    // Full text is not crammed into the card: the existing expanded editor
    // still opens from the paper area.
    click(view, "desk-source-note-pin");
    assert!(view.debug_bounds("desk-note-editor").is_some());
    assert_eq!(saved(&app, view).body, body);
}

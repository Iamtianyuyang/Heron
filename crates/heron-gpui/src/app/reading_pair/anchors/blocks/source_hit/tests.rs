use super::*;
use crate::app::reading_pair::tests::locked::paired;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, TestAppContext};

#[gpui::test]
fn body_and_gutter_reselect_saved_code_without_stealing_text_input(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    app.update_in(view, |app, _, cx| app.jump_to_source_line(4, cx));
    view.run_until_parked();
    click(view, "desk-code-block");
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    let (id, body, gutter) = app.update_in(view, |app, _, _| {
        app.select_code_block(None);
        let file = &app.session.as_ref().unwrap().registry().file;
        let block = &file.code_blocks[0];
        let body = app.visible_code_bounds(&block.code).unwrap().center();
        let gutter = point(app.editor_scroll.bounds().left() + px(40.), body.y);
        (block.id.clone(), body, gutter)
    });
    for position in [gutter, body] {
        view.simulate_click(position, Modifiers::none());
        view.run_until_parked();
        assert!(view.debug_bounds("desk-inline-actions").is_some());
        app.read_with(&*view, |app, _| {
            assert_eq!(app.selected_code_id(), Some(id.as_str()));
            assert_eq!(
                app.editor_cursor_position(),
                app.editor_position_for_window_point(position)
            );
        });
        view.simulate_keystrokes("escape");
    }
    view.simulate_click(body, Modifiers::none());
    view.simulate_input("Z");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    app.read_with(&*view, |app, _| {
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .line_text(3)
            .unwrap()
            .contains('Z'));
    });
}

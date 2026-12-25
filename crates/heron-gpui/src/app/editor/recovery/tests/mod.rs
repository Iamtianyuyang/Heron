use std::fs;

use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::app::tests::{click, setup_project};

mod paired;
mod standalone;

const SOURCE: &str = "src/train.py";

fn request_revert(view: &mut VisualTestContext) {
    assert!(view.debug_bounds("editor-error").is_none());
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    let trigger = view
        .debug_bounds("btn-revert-file")
        .expect("dirty source needs 还原");
    click(view, "btn-revert-file");
    let confirm = view.debug_bounds("btn-confirm-reload").unwrap();
    let cancel = view.debug_bounds("btn-cancel-reload").unwrap();
    assert!(
        !confirm.contains(&trigger.center()),
        "double click would discard"
    );
    assert!(confirm.right() <= cancel.left());
}

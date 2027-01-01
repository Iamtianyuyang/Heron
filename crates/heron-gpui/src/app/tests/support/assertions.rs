use super::super::*;

pub(crate) fn assert_outline_bounds(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    for selector in ["btn-sidebar-files", "btn-sidebar-outline", "outline-panel"] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
    let panel = cx
        .debug_bounds("outline-panel")
        .expect("outline panel bounds");
    for selector in [
        "outline-header",
        "outline-provider",
        "outline-filter",
        "outline-list",
        "outline-row-0",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(
            bounds.origin.x >= panel.origin.x,
            "{selector} escapes panel left"
        );
        assert!(
            bounds.origin.y >= panel.origin.y,
            "{selector} escapes panel top"
        );
        assert!(
            bounds.right() <= panel.right(),
            "{selector} escapes panel right"
        );
        assert!(
            bounds.bottom() <= panel.bottom(),
            "{selector} escapes panel bottom"
        );
    }
}

pub(crate) fn assert_algorithm_bounds(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    for selector in [
        "algorithms-panel",
        "algorithm-header",
        "algorithm-toolbar",
        "algorithm-search-input",
        "algorithm-filter-all",
        "algorithm-filter-linked",
        "algorithm-filter-attention",
        "algorithm-reload",
        "algorithm-module-list",
        "algorithm-detail",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector}"));
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
}

pub(crate) fn assert_dirty_link_draft(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    expected_note: &str,
    expected_role: Role,
) {
    assert_link_draft(app, cx, expected_note, expected_role);
    app.read_with(cx, |app, _| {
        assert!(app.status.tone == Tone::Warn);
        assert!(app.status.message.contains("未保存修改"));
        assert!(app.status.message.contains("已保留草稿"));
        assert!(app.status.message.contains("保存或取消"));
    });
}

pub(crate) fn assert_link_draft(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    expected_note: &str,
    expected_role: Role,
) {
    app.read_with(cx, |app, _| {
        let Some(InspectorEdit::Link { note, role, .. }) = app.inspector_edit.as_ref() else {
            panic!("dirty link draft should remain open");
        };
        assert_eq!(note, expected_note);
        assert_eq!(*role, expected_role);
    });
}

pub(crate) const FILE_ACTIONS: [&str; 5] = [
    "btn-open-project",
    "btn-quick-open",
    "btn-import",
    "btn-export",
    "btn-reload",
];

pub(crate) const MENU_ACTIONS: [&str; 10] = [
    "desk-code-block",
    "desk-return",
    "btn-undo",
    "btn-redo",
    "desk-lines",
    "desk-place-note",
    "btn-save",
    "pdf-zoom-out",
    "pdf-zoom-in",
    "pdf-zoom-reset",
];

pub(crate) const INLINE_ACTIONS: [(&str, &str); 4] = [
    ("desk-unpair", "desk-inline-unpair"),
    ("desk-note-edit", "desk-inline-note"),
    ("desk-rewire", "desk-inline-replace"),
    ("desk-disconnect", "desk-inline-disconnect"),
];

#[track_caller]
pub(crate) fn click_bounds(cx: &mut VisualTestContext, selector: &'static str) {
    let Some(bounds) = cx.debug_bounds(selector) else {
        panic!("missing bounds for {selector}");
    };
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

#[track_caller]
pub(crate) fn click(cx: &mut VisualTestContext, selector: &'static str) {
    // The paper inspector has one trigger per context. In a pair it is the
    // association count, directly on the toolbar, never behind a menu.
    let selector =
        if selector == "desk-toggle-inspector" && cx.debug_bounds("desk-associations").is_some() {
            "desk-associations"
        } else {
            selector
        };
    if cx.debug_bounds(selector).is_none() {
        if FILE_ACTIONS.contains(&selector) {
            click_bounds(cx, "btn-shell-more");
        } else if MENU_ACTIONS.contains(&selector) && cx.debug_bounds("desk-more").is_some() {
            click_bounds(cx, "desk-more");
        } else if let Some((_, item)) = INLINE_ACTIONS.iter().find(|(name, _)| *name == selector) {
            click_bounds(cx, "desk-actions");
            return click_bounds(cx, item);
        }
    }
    click_bounds(cx, selector);
}

#[track_caller]
pub(crate) fn click_inside(
    cx: &mut VisualTestContext,
    selector: &'static str,
    container: &'static str,
) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing bounds for {selector}"));
    let clip = cx
        .debug_bounds(container)
        .unwrap_or_else(|| panic!("missing bounds for {container}"));
    assert!(
        bounds.left() >= clip.left()
            && bounds.right() <= clip.right()
            && bounds.top() >= clip.top()
            && bounds.bottom() <= clip.bottom(),
        "{selector} at {bounds:?} is clipped by {container} at {clip:?}"
    );
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

pub(crate) fn assert_layout(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    let assert_visible = |cx: &mut VisualTestContext, selector: &'static str| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    };
    for selector in [
        "btn-view-document",
        "btn-view-algorithms",
        "btn-view-snapshots",
        "btn-view-writing",
        "btn-view-settings",
        "btn-shell-more",
        "btn-mcp",
        "btn-search",
        "btn-undo",
        "btn-redo",
        "region-reg_noise",
        "region-edit",
        "region-duplicate",
        "link-lnk_noise",
        "link-edit-lnk_noise",
        "region-label",
        "status-message",
    ] {
        assert_visible(cx, selector);
    }
    click(cx, "btn-shell-more");
    for selector in FILE_ACTIONS {
        assert_visible(cx, selector);
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("btn-import").is_none());
}

pub(crate) fn assert_writing_bounds(
    cx: &mut VisualTestContext,
    width: f32,
    height: f32,
    with_document: bool,
) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    let mut selectors = vec![
        "btn-search",
        "btn-mcp",
        "btn-shell-more",
        "writing-panel",
        "writing-drafts-pane",
        "btn-view-writing",
        "writing-new-title",
        "writing-create",
        "writing-drafts-list",
    ];
    let editing = ["writing-header", "writing-save", "writing-preview-toggle"];
    if with_document {
        selectors.extend(editing);
        assert!(cx.debug_bounds("btn-undo").is_none());
        assert!(cx.debug_bounds("btn-redo").is_none());
        selectors.extend([
            "writing-draft-0",
            "writing-document-meta",
            "writing-document-title",
            "writing-dirty-badge",
            "writing-document-info",
            "writing-export-panel",
            "writing-export-title",
            "writing-export",
            "writing-editor",
            "writing-editor-scroll",
        ]);
    } else {
        for id in editing {
            assert!(cx.debug_bounds(id).is_none(), "{id} without a draft");
        }
        selectors.push("writing-empty");
    }
    for selector in selectors {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
}

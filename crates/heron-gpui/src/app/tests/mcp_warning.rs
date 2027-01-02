use super::*;

#[gpui::test]
fn mcp_desktop_pairing_approval_decline_audit_and_disconnect(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    let server = heron_mcp::Server::new(fixture.project.clone(), &fixture.data, false)
        .expect("start in-process MCP server");
    let receipt = server
        .channel()
        .pair(server.identity())
        .expect("create pairing receipt");
    let folder = channel::channel_folder(&receipt);
    let receipt = serde_json::to_string(&receipt).unwrap();

    click(cx, "btn-mcp");
    assert!(cx.debug_bounds("mcp-access").is_some());
    click_inside(cx, "mcp-receipt-input", "mcp-panel");
    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(Some(0..0), "{}", window, cx);
    });
    cx.run_until_parked();
    click_inside(cx, "mcp-identify", "mcp-panel");
    pump_mcp_until(cx, &app, |app| app.mcp_ui.error.is_some());
    app.read_with(&*cx, |app, _| {
        assert!(app.mcp_ui.checked.is_none());
        let error = app.mcp_ui.error.as_deref().unwrap();
        assert!(error.contains("不是有效的配对 JSON"), "{error}");
        assert!(error.contains("完整原始 JSON"), "{error}");
    });

    // 出错后输入框里还留着旧内容，用户必须能点回去改，而不是只能重开面板。
    app.update_in(cx, |app, window, cx| {
        app.mcp_ui.field.clear_input_focus();
        window.focus(&app.root_focus, cx);
    });
    click_inside(cx, "mcp-receipt-input", "mcp-panel");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.mcp_ui.field.active, Some(super::mcp::McpField::Receipt));
    });
    app.update_in(cx, |app, window, _| {
        assert!(app.mcp_focus.is_focused(window));
    });

    // 真实键盘路径也要能用：Ctrl+A 选中后退格清空，而不是被文档编辑器截走。
    cx.simulate_keystrokes("ctrl-a");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.mcp_ui.field.anchor, Some(0));
        assert_eq!(app.mcp_ui.field.cursor, app.mcp_ui.receipt.len());
    });
    cx.simulate_keystrokes("backspace");
    app.read_with(&*cx, |app, _| assert!(app.mcp_ui.receipt.is_empty()));

    click_inside(cx, "mcp-receipt-input", "mcp-panel");
    app.update_in(cx, |app, window, cx| {
        let length = app.mcp_ui.receipt.len();
        app.mcp_replace_input_range(Some(0..length), "", window, cx);
        app.replace_text_in_range(Some(0..0), &receipt, window, cx);
    });
    cx.run_until_parked();
    click_inside(cx, "mcp-identify", "mcp-panel");
    pump_mcp_until(cx, &app, |app| app.mcp_ui.checked.is_some());
    app.read_with(&*cx, |app, _| {
        let checked = app.mcp_ui.checked.as_ref().unwrap();
        assert_eq!(checked.fingerprint.len(), 64);
        assert!(!checked.persistent);
        assert!(app.mcp_ui.error.is_none());
    });

    click_inside(cx, "mcp-name-input", "mcp-panel");
    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(Some(0..0), "测试客户端", window, cx);
    });
    cx.run_until_parked();
    click_inside(cx, "mcp-connect", "mcp-panel");
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui.connected.is_some() && app.mcp_ui.heartbeat > 0
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.mcp_ui.connected.as_ref().unwrap().label, "测试客户端");
        assert!(app.mcp_ui.has_worker());
    });

    let request = server
        .channel()
        .request("噪声", "keyword", None)
        .expect("create library request");
    let request_id = request["requestId"].as_str().unwrap().to_string();
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui
            .request
            .as_ref()
            .is_some_and(|request| request.id == request_id)
    });
    click_inside(cx, "mcp-review", "mcp-panel");
    pump_mcp_until(cx, &app, |app| app.mcp_ui.choices.is_some());
    app.read_with(&*cx, |app, _| {
        let choices = app.mcp_ui.choices.as_ref().unwrap();
        assert!(!choices.dictionary);
        assert_eq!(choices.rows.len(), 1);
        assert_eq!(choices.rows[0].title, "预测噪声");
        assert_eq!(choices.rows[0].source, "theory/ddpm.md");
    });
    click_inside(cx, "mcp-material-0", "mcp-panel");
    app.read_with(&*cx, |app, _| assert_eq!(app.mcp_ui.selected_count(), 1));
    click_inside(cx, "mcp-share", "mcp-panel");
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui.request.is_none()
            && app
                .mcp_ui
                .status
                .as_deref()
                .is_some_and(|status| status.contains("提供 1 张卡片"))
    });
    let shared = wait_mcp_result(&server, &request_id);
    assert_eq!(shared["materials"][0]["title"], "预测噪声");
    assert_eq!(shared["materials"][0]["text"], "");
    assert!(server.channel().result(&request_id).is_err());

    server
        .channel()
        .record("heron_search", &["theory/ddpm.md".to_string()]);
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui
            .audit
            .iter()
            .any(|entry| entry.tool == "heron_search" && entry.client == "测试客户端")
    });

    let declined = server
        .channel()
        .request("其他内容", "keyword", None)
        .expect("create second library request");
    let declined_id = declined["requestId"].as_str().unwrap().to_string();
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui
            .request
            .as_ref()
            .is_some_and(|request| request.id == declined_id)
    });
    click_inside(cx, "mcp-decline", "mcp-panel");
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui.request.is_none() && app.mcp_ui.status.as_deref() == Some("本次未分享资料。")
    });
    assert!(server.channel().result(&declined_id).is_err());

    click_inside(cx, "mcp-disconnect", "mcp-panel");
    app.read_with(&*cx, |app, _| {
        assert!(app.mcp_ui.confirm_disconnect);
        assert!(app.mcp_ui.connected.is_some());
    });
    click_inside(cx, "mcp-disconnect-cancel", "mcp-panel");
    app.read_with(&*cx, |app, _| {
        assert!(!app.mcp_ui.confirm_disconnect);
        assert!(app.mcp_ui.connected.is_some());
        assert_eq!(app.mcp_ui.status.as_deref(), Some("已保留当前连接。"));
    });
    click_inside(cx, "mcp-disconnect", "mcp-panel");
    click_inside(cx, "mcp-disconnect", "mcp-panel");
    // 断开是先拆连接、后写状态文案，只等 connected 会撞上一个还没更新的 status。
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui.connected.is_none()
            && !app.mcp_ui.has_worker()
            && app.mcp_ui.status.as_deref() == Some("已断开资料连接。")
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.mcp_ui.status.as_deref(), Some("已断开资料连接。"));
        assert!(!app.mcp_ui.audit.is_empty());
    });
    channel::wait_folder_removed(&folder);
    assert!(server.channel().result(&request_id).is_err());
    close_mcp_app(cx, &app);
}

#[test]
fn status_warning_badge_shows_read_side_warnings_without_skips() {
    assert_eq!(super::status_warning_badge(0, 0), String::new());
    // 读侧修数（越界连线色回退）不跳过记录，但 warning 必须可见。
    assert_eq!(super::status_warning_badge(1, 0), " · 警告 1");
    assert_eq!(super::status_warning_badge(1, 2), " · 警告 1（跳过 2 条）");
}

#[gpui::test]
fn warning_badge_stays_visible_while_a_source_draft_is_waiting(cx: &mut TestAppContext) {
    let fixture = setup_project();
    // 库里留一份本地草稿：重开时状态栏右侧会被「待恢复 N」占住。
    {
        let mut session = open_project(&fixture.project, &fixture.data).unwrap();
        let editor = EditorDocument::open_project(&session, "src/train.py").unwrap();
        session
            .prepare_source_draft("src/train.py")
            .unwrap()
            .run(Some(heron_app::SourceDraft {
                base_hash: editor.file_hash().to_string(),
                encoding: editor.encoding().name().into(),
                text: "local edit\n".into(),
            }))
            .unwrap();
        session.close().unwrap();
    }
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1280.), px(800.)));
    view.run_until_parked();
    app.update_in(view, |app, _, cx| {
        app.warnings
            .push("框间关联 `flk` 的颜色档超出 0-7，已回退为默认色。".into());
        cx.notify();
    });
    view.run_until_parked();
    // 草稿状态确实占住了右侧……
    assert!(
        view.debug_bounds("source-draft-available").is_some(),
        "待恢复草稿提示没渲染，这条测试就没有覆盖到覆盖场景"
    );
    // ……警告徽标仍然存在（以前它和摘要一起被顶掉）。
    let badge = view
        .debug_bounds("status-warning")
        .expect("草稿提示出现时警告徽标仍然要渲染");
    assert!(badge.size.width > px(0.), "警告徽标宽度为 0");
}

#[gpui::test]
fn mcp_current_selection_expands_saved_region_only_on_request(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    click(cx, "tree-src");
    click(cx, "tree-src/train.py");
    pump_mcp_until(cx, &app, |app| {
        app.reading_pair.is_some() && app.editor.is_some()
    });
    select_source_line(cx, &app, (0, 0), (0, 6));
    app.update(cx, |app, cx| {
        app.selected_region = Some("reg_noise".to_string());
        cx.notify();
    });
    cx.run_until_parked();

    let hidden = app
        .read_with(cx, |app, _| app.current_selection_snapshot(false))
        .expect("snapshot");
    assert!(hidden.theory_ranges.is_empty());
    assert!(hidden.has_selected_saved_items);
    assert_eq!(hidden.code_ranges.len(), 1);

    let expanded = app
        .read_with(cx, |app, _| app.current_selection_snapshot(true))
        .expect("snapshot");
    assert_eq!(expanded.theory_ranges.len(), 1);
    assert_eq!(
        expanded.theory_ranges[0].origin,
        heron_domain::TheoryOrigin::SavedRegion
    );
    assert_eq!(
        expanded.theory_ranges[0].saved_region_id.as_deref(),
        Some("reg_noise")
    );
    assert!(!expanded.has_selected_saved_items);

    // Unlike an explicit combined snapshot, a question about a fresh code
    // selection must not attach the old saved focus or its document.
    let question = app
        .read_with(cx, |app, _| app.analysis_selection_snapshot(true))
        .expect("analysis");
    assert_eq!(question.code_ranges, hidden.code_ranges);
    assert!(question.theory_ranges.is_empty() && question.paper.is_none());
    assert!(question.links.is_empty() && question.frame_links.is_empty());
    assert!(!question.has_selected_saved_items);
    close_mcp_app(cx, &app);
}

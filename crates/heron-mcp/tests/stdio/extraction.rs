use super::*;

#[test]
fn registry_writes_require_allow_write_and_atomic_expected_revision() {
    let fixture = compat_fixture();
    let desktop_database = Database::open(fixture.data.join("heron.db")).unwrap();
    let yaml_before = hash(&fixture.root.join(LINKS_PATH));
    let db_before = hash(&fixture.data.join("heron.db"));

    let mut reader = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut reader);
    assert_eq!(
        reader.call("tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        21
    );
    let denied = reader.tool(
        "heron_registry_update_link",
        json!({
            "id": "lnk_noise",
            "expectedRevision": 1,
            "patch": { "note": "must not write" }
        }),
    );
    assert_eq!(denied["result"]["isError"], true);
    assert!(denied["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("--allow-write"));
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);
    assert_eq!(hash(&fixture.data.join("heron.db")), db_before);

    let mut writer = RpcClient::spawn_write(&fixture.root, &fixture.data);
    initialize_client(&mut writer);
    let tools = writer.call("tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(tools.len(), 23);
    for name in ["heron_registry_update_link", "heron_registry_update_region"] {
        let definition = tools.iter().find(|tool| tool["name"] == name).unwrap();
        assert_eq!(definition["annotations"]["readOnlyHint"], false);
        assert_eq!(definition["annotations"]["destructiveHint"], false);
        assert_eq!(definition["annotations"]["openWorldHint"], false);
    }

    let updated = writer.tool(
        "heron_registry_update_link",
        json!({
            "id": "lnk_noise",
            "expectedRevision": 1,
            "patch": {
                "note": "新的批注",
                "review": "draft",
                "role": "caveat"
            }
        }),
    );
    let payload = &updated["result"]["structuredContent"];
    assert_eq!(payload["registryRevision"], 2);
    assert_eq!(payload["link"]["note"], "新的批注");
    assert_eq!(payload["link"]["review"], "draft");
    assert_eq!(payload["link"]["role"], "caveat");
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);
    assert!(!fixture.root.join(".heron.lock").exists());
    let snapshot_after_write = reader.tool("heron_registry_snapshot", json!({}));
    assert_eq!(
        snapshot_after_write["result"]["structuredContent"]["registryRevision"],
        2
    );
    assert_eq!(
        snapshot_after_write["result"]["structuredContent"]["file"]["links"]
            .as_array()
            .unwrap()
            .iter()
            .find(|link| link["id"] == "lnk_noise")
            .unwrap()["note"],
        "新的批注"
    );
    let desktop_state = desktop_database
        .project_state_by_root(&fixture.root)
        .unwrap()
        .unwrap();
    assert_eq!(desktop_state.registry_revision, 2);
    let desktop_registry = desktop_database
        .load_registry(&desktop_state.project_key)
        .unwrap();
    assert_eq!(
        desktop_registry
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap()
            .note,
        "新的批注"
    );

    let db_after_write = hash(&fixture.data.join("heron.db"));
    let stale = writer.tool(
        "heron_registry_update_link",
        json!({
            "id": "lnk_noise",
            "expectedRevision": 1,
            "patch": { "note": "stale write must not apply" }
        }),
    );
    assert_eq!(stale["result"]["isError"], true);
    assert!(stale["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("revision conflict"));
    assert_eq!(hash(&fixture.data.join("heron.db")), db_after_write);
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);

    for invalid in [
        json!({
            "id": "lnk_noise",
            "expectedRevision": 2,
            "patch": { "path": "../outside.py" }
        }),
        json!({
            "id": "lnk_noise",
            "expectedRevision": 2,
            "patch": { "note": "a".repeat(4097) }
        }),
        json!({
            "id": "lnk_noise",
            "expectedRevision": 2,
            "patch": {},
            "file": "code/sub/main.py"
        }),
    ] {
        let rejected = writer.tool("heron_registry_update_link", invalid);
        assert_eq!(rejected["error"]["code"], -32602);
        assert_eq!(hash(&fixture.data.join("heron.db")), db_after_write);
    }

    let region = writer.tool(
        "heron_registry_update_region",
        json!({
            "id": "reg_noise",
            "expectedRevision": 2,
            "patch": {
                "label": "新的标签",
                "summary": "新的摘要",
                "color": 3
            }
        }),
    );
    assert_eq!(region["result"]["structuredContent"]["registryRevision"], 3);
    assert_eq!(
        region["result"]["structuredContent"]["region"]["label"],
        "新的标签"
    );
    assert_eq!(region["result"]["structuredContent"]["region"]["color"], 3);
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);
    assert!(!fixture.root.join(".heron.lock").exists());
    let desktop_state = desktop_database
        .project_state_by_root(&fixture.root)
        .unwrap()
        .unwrap();
    assert_eq!(desktop_state.registry_revision, 3);
    let desktop_registry = desktop_database
        .load_registry(&desktop_state.project_key)
        .unwrap();
    assert_eq!(
        desktop_registry
            .file
            .regions
            .iter()
            .find(|region| region.id == "reg_noise")
            .unwrap()
            .summary,
        "新的摘要"
    );

    reader.close();
    writer.close();

    let mut reopened = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut reopened);
    let persisted = reopened.tool("heron_registry_region", json!({ "id": "reg_noise" }));
    assert_eq!(
        persisted["result"]["structuredContent"]["registryRevision"],
        3
    );
    assert_eq!(
        persisted["result"]["structuredContent"]["region"]["summary"],
        "新的摘要"
    );
    let persisted_link = reopened.tool("heron_registry_link", json!({ "id": "lnk_noise" }));
    assert_eq!(
        persisted_link["result"]["structuredContent"]["link"]["note"],
        "新的批注"
    );
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);
    reopened.close();
}

#[test]
fn read_document_uses_native_pdf_text_extraction_without_mutating_pdf() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(root.join("papers")).unwrap();
    fs::create_dir_all(root.join("theory")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(
        root.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Paper project\n",
    )
    .unwrap();
    let example_pdf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flash-attention/papers/flash-attention.pdf");
    fs::copy(&example_pdf, root.join("papers/paper.pdf")).unwrap();
    let database = Database::open(data.join("heron.db")).unwrap();
    let state = database.ensure_project(&root).unwrap();
    database
        .initialize_registry(&state.project_key, &LinksFile::default())
        .unwrap();
    let pdf_hash = hash(&root.join("papers/paper.pdf"));
    let mut client = RpcClient::spawn(&root, &data);
    initialize_client(&mut client);
    let overview = client.tool("heron_project", json!({}));
    assert_eq!(
        overview["result"]["structuredContent"]["documents"],
        json!(["papers/paper.pdf"])
    );
    let page = client.tool(
        "heron_read_document",
        json!({ "file": "papers/paper.pdf", "page": 1 }),
    );
    assert_eq!(page["result"]["structuredContent"]["pages"], 34);
    assert_eq!(page["result"]["structuredContent"]["digest"], pdf_hash);
    let extracted = page["result"]["structuredContent"]["text"]
        .as_str()
        .unwrap();
    let compact = extracted
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    assert!(
        compact.contains("flashattention") && compact.contains("exactattention"),
        "unexpected extracted page text: {extracted:?}"
    );
    let out_of_bounds = client.tool(
        "heron_read_document",
        json!({ "file": "papers/paper.pdf", "page": 35 }),
    );
    assert_eq!(out_of_bounds["result"]["isError"], true);
    assert_eq!(hash(&root.join("papers/paper.pdf")), pdf_hash);
    client.close();
}

#[test]
fn client_can_request_analysis_only_after_the_desktop_approves_that_ticket() {
    use heron_mcp::desktop::{DesktopChannel, DesktopMaterial};
    use heron_mcp::selection_task::{Intent, SelectionTask};
    let fixture = fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);
    let receipt =
        client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let mut desktop = DesktopChannel::connect(&fixture.root, &receipt.to_string()).unwrap();
    for _ in 0..150 {
        desktop.poll().unwrap();
        if desktop.connected() {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    assert!(desktop.connected());
    let invalid = client.tool("heron_current_selection", json!({"intent":"auto-apply"}));
    assert_eq!(invalid["result"]["isError"], true);
    let ticket = client.tool(
        "heron_current_selection",
        json!({"intent":"split","note":"分段"}),
    );
    let id = ticket["result"]["structuredContent"]["requestId"]
        .as_str()
        .unwrap();
    let mut request = None;
    for _ in 0..150 {
        if let Some(r) = desktop.poll().unwrap().and_then(|s| s.request) {
            request = Some(r);
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    let request = request.unwrap();
    assert_eq!(request.id, id);
    assert!(request.include_selected);
    assert_eq!(request.intent, Some(Intent::Split));
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["isError"],
        true
    );
    let selection = serde_json::from_value(json!({
        "format":"heron-current-selection-v1","capturedAt":now_ms(),"registryRevision":1,
        "theoryRanges":[{"origin":"unsaved_draft","path":"papers/ddpm.pdf","label":"p.2",
        "startQuote":{"text":"one"},"endQuote":{"text":"two"},"quote":{"text":"one\ntwo"}}]
    }))
    .unwrap();
    let mut task = SelectionTask::new(Intent::Split, selection).unwrap();
    let row = DesktopMaterial {
        title: "sample".to_string(),
        text: serde_json::to_string(&task.selection).unwrap(),
    };
    assert!(
        desktop.share_analysis(&task, row.clone()).is_err(),
        "wrong ticket"
    );
    task.id = id.to_owned();
    task.intent = Intent::Explain;
    assert!(
        desktop.share_analysis(&task, row.clone()).is_err(),
        "wrong purpose"
    );
    task.intent = Intent::Split;
    desktop.share_analysis(&task, row).unwrap();
    let mut shared = Value::Null;
    for _ in 0..150 {
        let response = client.tool("heron_current_selection_result", json!({"requestId":id}));
        shared = response["result"]["structuredContent"].clone();
        if shared["status"] == "shared" {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(shared["taskId"], id);
    let job = client.tool("heron_take_task", json!({}));
    assert_eq!(
        job["result"]["structuredContent"]["paperLines"],
        json!(["one", "two"])
    );
    assert!(desktop.cancel_job("other").is_err());
    desktop.cancel_job(id).unwrap();
    for _ in 0..150 {
        desktop.poll().unwrap();
        if client.tool("heron_take_task", json!({}))["result"]["isError"] == true {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["isError"],
        true
    );
    desktop.disconnect().unwrap();
    channel::wait_folder_removed(&channel::channel_folder(&receipt));
    client.close();
}

#[test]
fn selection_tasks_scope_source_search_and_only_return_checked_candidates() {
    use heron_mcp::selection_task::{Intent, SelectionTask};
    let fixture = fixture();
    let file = "code/model.py";
    fs::create_dir_all(fixture.root.join("code/.private")).unwrap();
    let path = fixture.root.join(file);
    let text = "def forward(x):\n    y = noise(x)\n    return y\n";
    fs::write(&path, text).unwrap();
    fs::write(
        fixture.root.join("code/.private/hidden.py"),
        "def forward(secret): pass",
    )
    .unwrap();
    let unchanged = hash(&fixture.root.join(LINKS_PATH));
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);
    let receipt =
        client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let mut desktop = DesktopSimulator::from_receipt(&receipt);
    desktop.reply(json!({ "kind": "connect" }));
    desktop.wait_for("paired", |v| v["acceptsJobs"] == true);
    let selection = serde_json::from_value(json!({
        "format":"heron-current-selection-v1","capturedAt":now_ms(),"registryRevision":1,
        "theoryRanges":[{"origin":"unsaved_draft","path":"papers/ddpm.pdf",
          "startQuote":{"text":"training"},"endQuote":{"text":"sample"},
          "quote":{"text":"training\nsample"},"label":"p.4"}]
    }))
    .unwrap();
    let job = SelectionTask::new(Intent::Split, selection).unwrap();
    let search = json!({"taskId":job.id,"query":"forward"});
    assert_eq!(
        client.tool("heron_find_code", search.clone())["result"]["isError"],
        true
    );
    desktop.reply(json!({"kind":"heartbeat","job":job}));
    desktop.wait_for("queued", |v| v["job"]["stage"] == "queued");
    assert_eq!(
        client.tool("heron_find_code", search.clone())["result"]["isError"],
        true
    );
    let taken = client.tool("heron_take_task", json!({}))["result"]["structuredContent"].clone();
    assert_eq!(taken["paperLines"], json!(["training", "sample"]));
    let response = client.tool("heron_find_code", search.clone());
    let hits = response["result"]["structuredContent"]["hits"]
        .as_array()
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["file"], file);
    for bad in [
        "code/.private/hidden.py",
        "src/train.py",
        "code/../src/train.py",
        "code/model.py:bad.py",
    ] {
        assert_eq!(
            client.tool("heron_find_code", json!({"taskId":job.id,"file":bad}))["result"]
                ["isError"],
            true
        );
    }
    let range = client.tool(
        "heron_find_code",
        json!({"taskId":job.id,"file":file,"start":2,"end":2}),
    );
    assert_eq!(
        range["result"]["structuredContent"]["hits"][0]["text"],
        "    y = noise(x)"
    );
    let mut result = json!({"taskId":job.id,"result":{"answer":"See forward.","parts":[{
        "title":"sample","detail":"noise is applied", "firstLine":2,"lastLine":3,
        "source":{"file":file,"start":2,"end":2,"revision":hits[0]["revision"]}}]}});
    assert_eq!(
        client.tool("heron_submit_result", result.clone())["result"]["isError"],
        true
    );
    result["result"]["parts"][0]["lastLine"] = json!(2);
    fs::write(&path, "other source\n").unwrap();
    assert_eq!(
        client.tool("heron_submit_result", result.clone())["result"]["isError"],
        true
    );
    fs::write(&path, text).unwrap();
    assert!(taken["prompt"].as_str().unwrap().contains("bindings"));
    result["result"]["parts"][0]["bindings"] = json!([{
        "paperLine":2,"symbol":"sample","codeLine":2,"variable":"noise"
    }]);
    for (field, value) in [("symbol", "missing"), ("variable", "noi")] {
        let mut bad = result.clone();
        bad["result"]["parts"][0]["bindings"][0][field] = json!(value);
        assert_eq!(
            client.tool("heron_submit_result", bad)["result"]["isError"],
            true
        );
    }
    let reply = client.tool("heron_submit_result", result.clone());
    assert_eq!(
        reply["result"]["structuredContent"]["status"], "queued-for-review",
        "{reply}"
    );
    let returned = desktop.wait_for("answer", |v| v["job"]["stage"] == "returned");
    assert_eq!(
        returned["job"]["result"]["parts"][0]["bindings"],
        result["result"]["parts"][0]["bindings"]
    );
    assert_eq!(
        returned["job"]["result"]["parts"][0]["source"]["excerpt"],
        "    y = noise(x)"
    );
    assert_eq!(
        client.tool("heron_submit_result", result)["result"]["isError"],
        true
    );
    assert_eq!(
        client.tool("heron_find_code", search)["result"]["isError"],
        true
    );
    let cancel = SelectionTask::new(Intent::Explain, job.selection).unwrap();
    desktop.reply(json!({"kind":"heartbeat","job":cancel}));
    desktop.wait_for("queued", |v| v["job"]["id"] == cancel.id);
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["structuredContent"]["id"],
        cancel.id
    );
    desktop.reply(json!({"kind":"heartbeat"}));
    desktop.wait_for("cancelled", |v| v.get("job").is_none());
    assert_eq!(
        client.tool("heron_find_code", json!({"taskId":cancel.id,"file":file}))["result"]
            ["isError"],
        true
    );
    desktop.disconnect();
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), unchanged);
    assert_eq!(fs::read_to_string(path).unwrap(), text);
    client.close();
}

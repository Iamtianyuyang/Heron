use super::*;

#[test]
fn stdio_fixture_releases_database_before_directory_cleanup() {
    let fixture = fixture();
    let root = fixture._temp.path().to_owned();
    drop(fixture);
    assert!(!root.try_exists().unwrap(), "leaked MCP fixture: {root:?}");
}

#[test]
fn initialize_negotiates_supported_versions_with_current_and_future_clients() {
    let fixture = fixture();
    for (requested, expected) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("2024-11-05", "2024-11-05"),
        ("2099-01-01", "2025-11-25"),
    ] {
        let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
        let response = client.call(
            "initialize",
            json!({
                "protocolVersion": requested, "capabilities": {},
                "clientInfo": {"name": "client", "version": "1"}
            }),
        );
        assert_eq!(
            response["result"]["protocolVersion"], expected,
            "{response}"
        );
        client.notify("notifications/initialized");
        assert!(client.call("tools/list", json!({}))["result"]["tools"].is_array());
        client.close();
    }
}

#[test]
fn stdio_snapshot_tracks_revisions_without_touching_project_files() {
    let fixture = fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    let initialized = client.call(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "contract-test", "version": "1" }
        }),
    );
    assert_eq!(initialized["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(initialized["result"]["serverInfo"]["name"], "heron");
    client.notify("notifications/initialized");

    let tools = client.call("tools/list", json!({}));
    let definitions = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(definitions.len(), 21);
    let session_tools = [
        "heron_current_selection",
        "heron_current_selection_result",
        "heron_library_result",
        "heron_library_search",
        "heron_pair_desktop",
        "heron_submit_result",
        "heron_symbol_lookup",
        "heron_take_task",
    ];
    assert_eq!(
        definitions
            .iter()
            .filter(|tool| tool["annotations"]["readOnlyHint"] == false)
            .count(),
        session_tools.len()
    );
    for tool in definitions {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(
            tool["annotations"]["readOnlyHint"],
            !session_tools.contains(&name),
            "{name}"
        );
        assert_eq!(tool["annotations"]["destructiveHint"], false, "{name}");
        assert_eq!(tool["annotations"]["openWorldHint"], false, "{name}");
    }
    assert!(!definitions.iter().any(|tool| {
        tool["name"] == "heron_registry_update_link"
            || tool["name"] == "heron_registry_update_region"
    }));
    let selection = definitions
        .iter()
        .find(|tool| tool["name"] == "heron_current_selection")
        .expect("current selection tool");
    assert_eq!(selection["inputSchema"]["additionalProperties"], false);
    assert_eq!(
        selection["inputSchema"].get("required"),
        None,
        "the note and includeSelected arguments are optional"
    );
    let selection_result = definitions
        .iter()
        .find(|tool| tool["name"] == "heron_current_selection_result")
        .expect("current selection result tool");
    assert_eq!(
        selection_result["inputSchema"]["additionalProperties"],
        false
    );
    assert_eq!(
        selection_result["inputSchema"]["required"],
        json!(["requestId"])
    );
    let resources = client.call("resources/list", json!({}));
    assert_eq!(
        resources["result"]["resources"][0]["uri"],
        "heron://design/standards"
    );
    let resource = client.call(
        "resources/read",
        json!({ "uri": "heron://design/standards" }),
    );
    assert!(resource["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("--type-code"));
    let missing_resource =
        client.call("resources/read", json!({ "uri": "heron://design/unknown" }));
    assert_eq!(missing_resource["error"]["code"], -32602);

    let snapshot = client.tool("heron_registry_snapshot", json!({}));
    assert_eq!(
        snapshot["result"]["structuredContent"]["registryRevision"],
        1
    );
    let mut visible_file = fixture.file.clone();
    visible_file.code_blocks.clear();
    visible_file.evidence.clear();
    assert_eq!(
        snapshot["result"]["structuredContent"]["file"],
        serde_json::to_value(&visible_file).unwrap()
    );

    let mut region = fixture.file.regions[0].clone();
    region.label = "MCP 可见的新标签".to_string();
    let updated = fixture
        .database
        .upsert_region(&fixture.project_key, 1, &region)
        .unwrap();
    assert_eq!(updated.registry_revision, 2);
    let database_hash = hash(&fixture.data.join("heron.db"));
    let yaml_hash = hash(&fixture.root.join(LINKS_PATH));
    let pdf_hash = hash(&fixture.root.join("papers/ddpm.pdf"));

    let snapshot = client.tool("heron_registry_snapshot", json!({}));
    let structured = &snapshot["result"]["structuredContent"];
    assert_eq!(structured["registryRevision"], 2);
    assert_eq!(structured["registrySchema"], 3);
    assert_eq!(
        structured["file"]["regions"][0]["label"],
        "MCP 可见的新标签"
    );

    let region = client.tool("heron_registry_region", json!({ "id": "reg_noise" }));
    assert_eq!(region["result"]["structuredContent"]["registryRevision"], 2);
    assert_eq!(
        region["result"]["structuredContent"]["region"]["theory"]["start"]["text"],
        "predict"
    );
    let link = client.tool("heron_registry_link", json!({ "id": "lnk_noise" }));
    assert_eq!(
        link["result"]["structuredContent"]["link"]["code"]["start"],
        10
    );
    assert_eq!(
        link["result"]["structuredContent"]["link"]["theory"]["quote"]["text"],
        "predict noise"
    );

    let missing = client.tool("heron_registry_region", json!({ "id": "missing" }));
    assert_eq!(missing["result"]["isError"], true);
    let escape = client.tool("heron_registry_region", json!({ "id": "../outside" }));
    assert_eq!(escape["error"]["code"], -32602);
    let malformed = {
        client.raw(b"not-json");
        client.response()
    };
    assert_eq!(malformed["error"]["code"], -32700);
    let unknown = client.call("unknown/method", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);

    let oversized = vec![b'x'; 1024 * 1024 + 20];
    client.raw(&oversized);
    assert_eq!(client.response()["error"]["code"], -32700);
    let ping = client.call("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    assert_eq!(hash(&fixture.data.join("heron.db")), database_hash);
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_hash);
    assert_eq!(hash(&fixture.root.join("papers/ddpm.pdf")), pdf_hash);
    assert!(!fixture.root.join(".heron.lock").exists());
    client.close();
}

#[test]
fn unregistered_project_is_a_tool_error_without_database_changes() {
    let fixture = fixture();
    let other = fixture._temp.path().join("other-project");
    fs::create_dir_all(&other).unwrap();
    let before = hash(&fixture.data.join("heron.db"));
    let mut client = RpcClient::spawn(&other, &fixture.data);
    let response = client.tool("heron_registry_snapshot", json!({}));
    assert_eq!(response["result"]["isError"], true);
    assert!(response["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("not registered"));
    assert_eq!(hash(&fixture.data.join("heron.db")), before);
    client.close();
}

#[test]
fn startup_rejects_relative_paths_and_never_creates_a_missing_database() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&data).unwrap();
    let missing = Command::new(env!("CARGO_BIN_EXE_heron-mcp"))
        .arg("--project")
        .arg(&root)
        .arg("--data-dir")
        .arg(&data)
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(!data.join("heron.db").exists());

    let relative = Command::new(env!("CARGO_BIN_EXE_heron-mcp"))
        .arg("--project")
        .arg("..")
        .arg("--data-dir")
        .arg(&data)
        .output()
        .unwrap();
    assert!(!relative.status.success());
}

#[test]
fn compatibility_read_tools_are_bounded_and_preserve_the_project() {
    let fixture = compat_fixture();
    let (line, start_column, _) = source_line();
    let database_hash = hash(&fixture.data.join("heron.db"));
    let yaml_hash = hash(&fixture.root.join(LINKS_PATH));
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);

    let project = client.tool("heron_project", json!({}));
    assert_eq!(project["result"]["structuredContent"]["name"], "Diffusion");
    assert_eq!(
        project["result"]["structuredContent"]["documents"],
        json!(["theory/note.md"])
    );
    assert_eq!(project["result"]["structuredContent"]["regionCount"], 1);
    assert_eq!(project["result"]["structuredContent"]["linkCount"], 1);
    let snapshot = client.tool("heron_registry_snapshot", json!({}));
    let snapshot_text = snapshot["result"]["structuredContent"].to_string();
    assert_eq!(
        snapshot["result"]["structuredContent"]["file"]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|region| region["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["reg_noise"]
    );
    assert_eq!(
        snapshot["result"]["structuredContent"]["file"]["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|link| link["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["lnk_noise"]
    );
    for secret in [
        "private summary",
        "private-card",
        "private-link",
        "private-muted-snippet",
        "private-external",
        "private-external-snippet",
        "private-block-snippet",
        "private-evidence-note",
        ".heron-ref",
        "lnk_muted",
        "lnk_external",
        "reg_private",
    ] {
        assert!(
            !snapshot_text.contains(secret),
            "visible registry snapshot leaked {secret:?}"
        );
    }
    assert!(snapshot["result"]["structuredContent"]["file"]
        .get("code_blocks")
        .is_none());
    assert_eq!(
        snapshot["result"]["structuredContent"]["file"]["evidence"],
        json!([])
    );
    assert_eq!(
        client.tool("heron_registry_region", json!({ "id": "reg_private" }))["result"],
        client.tool("heron_registry_region", json!({ "id": "missing" }))["result"]
    );
    assert_eq!(
        client.tool("heron_registry_link", json!({ "id": "lnk_muted" }))["result"],
        client.tool("heron_registry_link", json!({ "id": "lnk_external" }))["result"]
    );
    assert_eq!(
        client.tool("heron_registry_link", json!({ "id": "lnk_external" }))["result"],
        client.tool("heron_registry_link", json!({ "id": "missing" }))["result"]
    );

    let search = client.tool("heron_search", json!({ "query": "先乘后加" }));
    assert_eq!(search["result"]["structuredContent"]["total"], 1);
    assert_eq!(
        search["result"]["structuredContent"]["cards"][0]["id"],
        "reg_noise"
    );
    assert_eq!(
        search["result"]["structuredContent"]["cards"][0]["targets"],
        1
    );
    assert_eq!(
        client.tool("heron_search", json!({ "query": "private" }))["result"]["structuredContent"]
            ["total"],
        0
    );
    assert_eq!(
        client.tool(
            "heron_search",
            json!({ "query": "先乘后加", "excludeRoots": ["code/sub"] })
        )["result"]["structuredContent"]["total"],
        0
    );
    assert_eq!(
        client.tool("heron_search", json!({ "excludeRoots": ["code/.."] }))["error"]["code"],
        -32602
    );

    let notes = client.tool("heron_notes", json!({ "regionId": "reg_noise" }));
    assert_eq!(notes["result"]["structuredContent"]["total"], 2);
    let items = notes["result"]["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(items[0]["kind"], "region");
    assert_eq!(items[0]["text"], "整块注解");
    assert_eq!(items[1]["kind"], "link");
    assert_eq!(items[1]["linkId"], "lnk_noise");
    assert_eq!(items[1]["text"], "先乘后加");
    assert_eq!(items[1]["status"], "exact");
    assert!(items[1].get("excerpt").is_none());
    assert_eq!(
        client.tool("heron_notes", json!({ "regionId": "reg_private" }))["result"]
            ["structuredContent"]["total"],
        0
    );
    assert_eq!(
        client.tool("heron_notes", json!({ "query": "private-link" }))["result"]
            ["structuredContent"]["total"],
        0
    );

    let context = client.tool("heron_context", json!({ "regionId": "reg_noise" }));
    let context = &context["result"]["structuredContent"];
    assert_eq!(context["card"]["summary"], "整块注解");
    assert_eq!(context["sources"][0]["status"], "exact");
    assert_eq!(context["sources"][0]["selection"], "steps");
    assert_eq!(context["sources"][0]["startColumn"], start_column);
    assert_eq!(context["sources"][0]["excerpt"], line);
    assert_eq!(context["sources"][0]["note"], "先乘后加");
    assert!(
        client.tool("heron_context", json!({ "regionId": "reg_private" }))["result"]["isError"]
            == true
    );

    let lookup = client.tool(
        "heron_lookup_line",
        json!({ "file": "code/sub/main.py", "line": 1, "column": start_column }),
    );
    assert_eq!(
        lookup["result"]["structuredContent"]["hits"][0]["regionId"],
        "reg_noise"
    );
    assert_eq!(
        lookup["result"]["structuredContent"]["hits"][0]["startColumn"],
        start_column
    );
    let before_column = client.tool(
        "heron_lookup_line",
        json!({ "file": "code/sub/main.py", "line": 1, "column": start_column - 1 }),
    );
    assert_eq!(
        before_column["result"]["structuredContent"]["hits"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let candidate = client.tool(
        "heron_propose_links",
        json!({
            "regionId": "reg_noise",
            "candidates": [{
                "file": "code/sub/main.py",
                "start": 1,
                "excerpt": line,
                "evidence": "Eq. 1"
            }]
        }),
    );
    assert_eq!(
        candidate["result"]["structuredContent"]["format"],
        "heron-candidates-v1"
    );
    assert_eq!(candidate["result"]["structuredContent"]["quote"], "predict");
    assert!(
        client.tool(
            "heron_propose_links",
            json!({
                "regionId": "reg_noise",
                "candidates": [{
                    "file": "code/../../outside.py",
                    "start": 1,
                    "excerpt": line,
                    "evidence": "Eq. 1"
                }]
            }),
        )["result"]["isError"]
            == true
    );

    let draft = client.tool(
        "heron_prepare_draft",
        json!({
            "purpose": "rename parameter",
            "evidence": "Eq. 1",
            "changes": [{
                "linkId": "lnk_noise",
                "before": line,
                "after": "v = f('🌊', iterations, bias)"
            }]
        }),
    );
    assert_eq!(
        draft["result"]["structuredContent"]["format"],
        "heron-draft-v1"
    );
    assert_eq!(
        draft["result"]["structuredContent"]["changes"][0]["file"],
        "code/sub/main.py"
    );
    assert!(
        client.tool(
            "heron_prepare_draft",
            json!({
                "purpose": "rename parameter",
                "evidence": "Eq. 1",
                "changes": [{
                    "linkId": "lnk_noise",
                    "before": line,
                    "after": "other = f('🌊', iterations, bias)"
                }]
            }),
        )["result"]["isError"]
            == true
    );
    let challenge = "00000000-0000-0000-0000-000000000000";
    let signed = client.tool(
        "heron_prepare_draft",
        json!({
            "challenge": challenge,
            "purpose": "rename",
            "evidence": "Eq. 1",
            "changes": [{
                "linkId": "lnk_noise",
                "before": line,
                "after": "v = f('🌊', iterations, bias)"
            }]
        }),
    );
    let signed = &signed["result"]["structuredContent"];
    assert_eq!(signed["format"], "heron-signed-v1");
    let payload = signed["payload"].as_str().unwrap();
    let signature = b64_decode(signed["signature"].as_str().unwrap(), 256).unwrap();
    assert_eq!(signature.len(), 64);
    let identity = client.tool("heron_identity", json!({}));
    let peer = &identity["result"]["structuredContent"];
    let spki = b64_decode(peer["key"].as_str().unwrap(), 256).unwrap();
    assert!(point_from_spki(&spki).is_some());
    assert!(verify_spki_fixed(&spki, payload.as_bytes(), &signature));
    let mut tampered = signature.clone();
    tampered[0] ^= 1;
    assert!(!verify_spki_fixed(&spki, payload.as_bytes(), &tampered));
    let data: Value = serde_json::from_str(payload).unwrap();
    assert_eq!(data["project"], peer["project"]);
    assert_eq!(data["session"], peer["session"]);
    assert_eq!(data["challenge"], challenge);
    assert_eq!(data["packet"]["format"], "heron-draft-v1");
    assert_eq!(
        data["packet"]["changes"][0]["after"],
        "v = f('🌊', iterations, bias)"
    );

    fs::write(
        fixture.root.join("code/sub/main.py"),
        "# note\r\n    v = f('🌊', steps, bias)\r\n",
    )
    .unwrap();
    let moved = client.tool("heron_context", json!({ "regionId": "reg_noise" }));
    let moved_source = &moved["result"]["structuredContent"]["sources"][0];
    assert_eq!(moved_source["status"], "moved");
    assert_eq!(moved_source["start"], 2);
    assert_eq!(moved_source["startColumn"], start_column + 4);
    assert_eq!(moved_source["selection"], "steps");
    fs::write(fixture.root.join("code/sub/main.py"), "steps steps\n").unwrap();
    let stale = client.tool("heron_context", json!({ "regionId": "reg_noise" }));
    let stale_source = &stale["result"]["structuredContent"]["sources"][0];
    assert_eq!(stale_source["status"], "stale");
    assert!(stale_source.get("excerpt").is_none());
    let no_hits = client.tool(
        "heron_lookup_line",
        json!({ "file": "code/sub/main.py", "line": 1, "column": 1 }),
    );
    assert_eq!(
        no_hits["result"]["structuredContent"]["hits"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(no_hits["result"]["structuredContent"]["stale"], 1);

    fs::write(fixture.root.join("code/sub/main.py"), format!("{line}\r\n")).unwrap();
    let read = client.tool("heron_read_document", json!({ "file": "theory/note.md" }));
    assert_eq!(
        read["result"]["structuredContent"]["text"],
        "predict noise\n"
    );
    assert_eq!(
        read["result"]["structuredContent"]["digest"],
        hash(&fixture.root.join("theory/note.md"))
    );
    let long_text = format!("{}尾", "文".repeat(8000));
    fs::write(fixture.root.join("theory/note.md"), &long_text).unwrap();
    let first = client.tool("heron_read_document", json!({ "file": "theory/note.md" }));
    assert_eq!(first["result"]["structuredContent"]["nextOffset"], 8000);
    assert_eq!(
        first["result"]["structuredContent"]["text"],
        "文".repeat(8000)
    );
    let second = client.tool(
        "heron_read_document",
        json!({ "file": "theory/note.md", "offset": 8000 }),
    );
    assert_eq!(second["result"]["structuredContent"]["text"], "尾");
    assert!(second["result"]["structuredContent"]["nextOffset"].is_null());
    assert!(
        client.tool(
            "heron_read_document",
            json!({ "file": "theory/note.md", "page": 2 })
        )["result"]["isError"]
            == true
    );

    fs::write(
        fixture.root.join("theory/oversized.md"),
        vec![b'a'; 2 * 1024 * 1024 + 1],
    )
    .unwrap();
    fs::write(
        fixture._temp.path().join("outside.md"),
        "SENSITIVE OUTSIDE SECRET",
    )
    .unwrap();
    for file in [
        "theory/../../outside.md",
        "theory/..\\outside.md",
        "theory/.hidden.md",
        "project.yaml",
        "code/sub/main.py",
        "theory/oversized.md",
    ] {
        let result = client.tool("heron_read_document", json!({ "file": file }));
        assert_eq!(result["result"]["isError"], true, "{file}");
        assert!(
            !result.to_string().contains("SENSITIVE OUTSIDE SECRET"),
            "{file}"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(fixture._temp.path(), fixture.root.join("theory/jump")).unwrap();
        let result = client.tool(
            "heron_read_document",
            json!({ "file": "theory/jump/outside.md" }),
        );
        assert_eq!(result["result"]["isError"], true);
        assert!(!result.to_string().contains("SENSITIVE OUTSIDE SECRET"));
    }

    assert_eq!(hash(&fixture.data.join("heron.db")), database_hash);
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_hash);
    assert!(!fixture.root.join(".heron.lock").exists());
    client.close();
}

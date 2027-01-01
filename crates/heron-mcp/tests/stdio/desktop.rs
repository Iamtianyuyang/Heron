use super::*;

#[test]
fn native_desktop_channel_supports_pairing_requests_jobs_and_disconnect() {
    let fixture = compat_fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);

    let before_pair = client.tool("heron_library_search", json!({ "query": "private-query" }));
    assert_eq!(before_pair["result"]["isError"], true);

    let receipt_response = client.tool("heron_pair_desktop", json!({}));
    let receipt = receipt_response["result"]["structuredContent"].clone();
    assert_eq!(receipt["format"], "heron-channel-v1");
    let mut desktop = DesktopSimulator::from_receipt(&receipt);
    let before_connect = client.tool("heron_library_search", json!({ "query": "private-query" }));
    assert_eq!(before_connect["result"]["isError"], true);

    desktop.reply(json!({ "kind": "connect" }));
    let connected = desktop.wait_for("connected snapshot", |snapshot| {
        snapshot["sequence"].as_u64().unwrap_or(0) > 0
    });
    assert_eq!(connected["acceptsJobs"], true);

    let context = client.tool("heron_context", json!({ "regionId": "reg_noise" }));
    assert_eq!(
        context["result"]["structuredContent"]["card"]["id"],
        "reg_noise"
    );
    desktop.wait_for("audited context tool", |snapshot| {
        snapshot["audit"].as_array().is_some_and(|rows| {
            rows.iter().any(|row| {
                row["tool"] == "heron_context"
                    && row["paths"]
                        .as_array()
                        .is_some_and(|paths| paths.iter().any(|path| path == "code/sub/main.py"))
            })
        })
    });

    let queued = client.tool("heron_library_search", json!({ "query": "private-query" }));
    let queued = &queued["result"]["structuredContent"];
    assert_eq!(queued["status"], "pending");
    let request_id = queued["requestId"].as_str().unwrap().to_string();
    assert_eq!(
        queued
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .len(),
        2
    );
    let denied =
        client.tool("heron_library_result", json!({ "requestId": request_id }))["result"].clone();
    let unknown = client.tool(
        "heron_library_result",
        json!({ "requestId": random_uuid_v4().unwrap() }),
    );
    assert_eq!(denied, unknown["result"]);
    assert_eq!(denied["isError"], true);
    let during = client.tool("heron_library_search", json!({ "query": "private-query" }));
    assert_eq!(during["result"]["isError"], true);
    let frame = desktop.wait_for("library request", |snapshot| {
        snapshot["request"]["id"] == request_id
    });
    assert_eq!(frame["request"]["text"], "private-query");
    assert_eq!(frame["request"]["method"], "keyword");
    let wire = fs::read_to_string(desktop.folder.join("request")).unwrap();
    assert!(!wire.contains("private-query"));
    assert!(!wire.contains("Allowed"));

    desktop.reply(json!({
        "kind": "share",
        "id": random_uuid_v4().unwrap(),
        "rows": [{ "title": "Wrong", "text": "ignored" }]
    }));
    let rows = json!([{
        "title": "Allowed",
        "text": "Another secret",
        "paths": ["no"],
        "notes": "no"
    }]);
    desktop.reply(json!({ "kind": "share", "id": request_id, "rows": rows }));
    desktop.wait_for("library request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    let released = client.tool("heron_library_result", json!({ "requestId": request_id }));
    assert_eq!(
        released["result"]["structuredContent"],
        json!({ "materials": [{ "title": "Allowed", "text": "Another secret" }] })
    );
    let repeated = client.tool("heron_library_result", json!({ "requestId": request_id }));
    assert_eq!(repeated["result"], denied);

    let invalid_symbol = client.tool(
        "heron_symbol_lookup",
        json!({ "regionId": "", "query": "x" }),
    );
    assert_eq!(invalid_symbol["result"]["isError"], true);
    let symbol = client.tool(
        "heron_symbol_lookup",
        json!({ "regionId": "reg_noise", "query": "steps" }),
    );
    let symbol = &symbol["result"]["structuredContent"];
    let symbol_id = symbol["requestId"].as_str().unwrap().to_string();
    let manual = desktop.wait_for("symbol request", |snapshot| {
        snapshot["request"]["id"] == symbol_id
    });
    assert_eq!(manual["request"]["regionId"], "reg_noise");
    assert_eq!(manual["request"]["text"], "steps");
    let denied_symbol =
        client.tool("heron_library_result", json!({ "requestId": symbol_id }))["result"].clone();
    assert_eq!(denied_symbol["isError"], true);
    desktop.reply(json!({ "kind": "decline", "id": symbol_id }));
    desktop.wait_for("declined symbol request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    assert_eq!(
        client.tool("heron_library_result", json!({ "requestId": symbol_id }))["result"],
        denied_symbol
    );

    let (line, _, _) = source_line();
    let proposal = client.tool(
        "heron_propose_links",
        json!({
            "regionId": "reg_noise",
            "candidates": [{
                "file": "code/sub/main.py",
                "start": 1,
                "excerpt": line,
                "evidence": "test",
                "suggestion": "review x"
            }]
        }),
    )["result"]["structuredContent"]
        .clone();
    assert_eq!(proposal["format"], "heron-candidates-v1");
    let task_id = random_uuid_v4().unwrap();
    let job = json!({
        "id": task_id,
        "prompt": "inert-proposal",
        "regionId": "reg_noise",
        "paper": "theory/note.md",
        "expires": now_ms() + 300_000
    });
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["isError"],
        true
    );
    desktop.reply(json!({ "kind": "heartbeat", "job": job }));
    desktop.wait_for("queued job", |snapshot| {
        snapshot["job"]["id"] == task_id && snapshot["job"]["stage"] == "queued"
    });
    assert_eq!(
        submit_tool(&mut client, &task_id, &proposal)["result"]["isError"],
        true
    );
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["structuredContent"],
        job
    );
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["structuredContent"],
        job
    );

    fs::write(
        fixture.root.join("theory/note.md"),
        format!("{}尾", "A".repeat(8000)),
    )
    .unwrap();
    let _ = client.tool(
        "heron_read_document",
        json!({ "file": "theory/note.md", "offset": 8000 }),
    );
    let first_read = desktop.wait_for("job reading page", |snapshot| snapshot["job"]["page"] == 1);
    assert_eq!(first_read["job"]["complete"], 0);
    let _ = client.tool(
        "heron_read_document",
        json!({ "file": "theory/note.md", "offset": 0 }),
    );
    fs::write(
        fixture.root.join("theory/note.md"),
        format!("{}尾", "B".repeat(8000)),
    )
    .unwrap();
    for offset in [8000u64, 0, 8000, 8000] {
        let _ = client.tool(
            "heron_read_document",
            json!({ "file": "theory/note.md", "offset": offset }),
        );
    }
    let read = desktop.wait_for("completed document read", |snapshot| {
        snapshot["job"]["complete"] == 1
    });
    assert_eq!(read["job"]["pages"], 1);

    assert_eq!(
        submit_tool(&mut client, &random_uuid_v4().unwrap(), &proposal)["result"]["isError"],
        true
    );
    let mut wrong_region = proposal.clone();
    wrong_region["regionId"] = json!("private");
    assert_eq!(
        submit_tool(&mut client, &task_id, &wrong_region)["result"]["isError"],
        true
    );
    assert_eq!(
        submit_tool(
            &mut client,
            &task_id,
            &json!({ "format": "heron-signed-v1" })
        )["result"]["isError"],
        true
    );
    let huge = "太".repeat(30_000);
    assert_eq!(
        submit_tool(
            &mut client,
            &task_id,
            &json!({ "format": "heron-batch-v1", "groups": [], "report": huge })
        )["result"]["isError"],
        true
    );
    let submitted = submit_tool(&mut client, &task_id, &proposal);
    assert_eq!(
        submitted["result"]["structuredContent"]["status"],
        "queued-for-review"
    );
    assert_eq!(
        submit_tool(&mut client, &task_id, &proposal)["result"]["isError"],
        true
    );
    let returned = desktop.wait_for("returned job", |snapshot| {
        snapshot["job"]["stage"] == "returned"
    });
    assert_eq!(returned["job"]["result"], proposal);
    let wire = fs::read_to_string(desktop.folder.join("request")).unwrap();
    assert!(!wire.contains("review x"));
    assert!(!wire.contains("inert-proposal"));

    let other_id = random_uuid_v4().unwrap();
    let other_job = json!({
        "id": other_id,
        "prompt": "inert-proposal",
        "regionId": "reg_noise",
        "paper": "theory/note.md",
        "expires": now_ms() + 300_000
    });
    desktop.reply(json!({ "kind": "heartbeat", "job": other_job }));
    desktop.wait_for("replacement job", |snapshot| {
        snapshot["job"]["id"] == other_id
    });
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["structuredContent"],
        other_job
    );
    desktop.reply(json!({ "kind": "heartbeat" }));
    desktop.wait_for("cleared job", |snapshot| snapshot.get("job").is_none());
    assert_eq!(
        submit_tool(&mut client, &other_id, &proposal)["result"]["isError"],
        true
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("code/sub/main.py")).unwrap(),
        format!("{line}\r\npass\r\n")
    );

    desktop.disconnect();
    let after_disconnect = client.tool("heron_library_search", json!({ "query": "private-query" }));
    assert_eq!(after_disconnect["result"], denied);
    client.close();
}

#[test]
fn handshake_bad_packets_are_retryable_and_do_not_pin_client() {
    let fixture = compat_fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);
    let receipt =
        client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let mut desktop = DesktopSimulator::from_receipt(&receipt);

    let (rogue_client, rogue_keys) = desktop.foreign_keys();
    let invalid_json = rogue_keys.seal(Direction::Response, b"not-json").unwrap();
    desktop.inject_encrypted(&rogue_client, &invalid_json);

    let wrong_keys = ChannelKeys::from_secret(b"different secret", &desktop.address).unwrap();
    let wrong_ciphertext = wrong_keys.seal(Direction::Response, b"{}").unwrap();
    desktop.inject_encrypted(&rogue_client, &wrong_ciphertext);

    let invalid_point = b64_encode(&[0u8; 65]);
    desktop.inject_encrypted(&invalid_point, "AAAA");

    let non_connect = serde_json::to_vec(&json!({
        "kind": "heartbeat",
        "serial": 1,
        "sent": now_ms()
    }))
    .unwrap();
    let non_connect_ciphertext = rogue_keys.seal(Direction::Response, &non_connect).unwrap();
    desktop.inject_encrypted(&rogue_client, &non_connect_ciphertext);

    let stale_connect = serde_json::to_vec(&json!({
        "kind": "connect",
        "serial": 1,
        "sent": now_ms().saturating_sub(60_000)
    }))
    .unwrap();
    let stale_ciphertext = desktop
        .keys
        .seal(Direction::Response, &stale_connect)
        .unwrap();
    let correct_client = desktop.client_exchange.clone();
    desktop.inject_encrypted(&correct_client, &stale_ciphertext);

    desktop.reply(json!({ "kind": "connect" }));
    let connected = desktop.wait_for("connected snapshot after rejected frames", |snapshot| {
        snapshot["sequence"].as_u64().unwrap_or(0) > 0
    });
    assert_eq!(connected["acceptsJobs"], true);

    let queued = client.tool("heron_library_search", json!({ "query": "after retries" }));
    assert_eq!(queued["result"]["structuredContent"]["status"], "pending");
    let request_id = queued["result"]["structuredContent"]["requestId"]
        .as_str()
        .unwrap()
        .to_string();
    let request = desktop.wait_for("library request after retry", |snapshot| {
        snapshot["request"]["id"] == request_id
    });
    assert_eq!(request["request"]["text"], "after retries");
    desktop.reply(json!({
        "kind": "share",
        "id": request_id,
        "rows": [{ "title": "Recovered", "text": "Channel accepted the valid client" }]
    }));
    desktop.wait_for("library request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    let released = client.tool("heron_library_result", json!({ "requestId": request_id }));
    assert_eq!(
        released["result"]["structuredContent"],
        json!({ "materials": [{ "title": "Recovered", "text": "Channel accepted the valid client" }] })
    );
    desktop.disconnect();
    client.close();
}

#[test]
fn pair_renewal_leaves_foreign_frames_and_files_untouched() {
    let fixture = compat_fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);
    let first = client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let peer = &first["peer"];
    let address = channel_id(
        "heron-channel-v1",
        peer["project"].as_str().unwrap(),
        peer["session"].as_str().unwrap(),
        peer["fingerprint"].as_str().unwrap(),
        first["exchange"].as_str().unwrap(),
    );
    let folder = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("heron-mcp-v1-{address}"));
    let invalid = format!(
        "heron-mcp-v1/{address}/{}\nforeign",
        peer["project"].as_str().unwrap()
    );
    let extra = folder.join("other");
    let response = folder.join("response");
    fs::write(&extra, &invalid).unwrap();
    fs::write(&response, &invalid).unwrap();
    let second = client.tool("heron_pair_desktop", json!({}));
    assert_eq!(
        second["result"]["structuredContent"]["format"],
        "heron-channel-v1"
    );
    assert_eq!(fs::read_to_string(&response).unwrap(), invalid);
    assert_eq!(fs::read_to_string(&extra).unwrap(), invalid);
    assert!(!folder.join("request").exists());
    let _ = fs::remove_file(extra);
    let _ = fs::remove_file(response);
    let _ = fs::remove_dir(&folder);
    client.close();
}

#[test]
fn persistent_signing_key_is_reused_and_unsafe_locations_are_rejected() {
    let fixture = compat_fixture();
    let key_path = fixture._temp.path().join("heron-test-signing.pem");
    fs::write(&key_path, generate_p256_pkcs8_pem().unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let environment = [(
        "HERON_MCP_SIGNING_KEY",
        key_path.to_string_lossy().to_string(),
    )];
    let mut first = RpcClient::spawn_with_env(&fixture.root, &fixture.data, &[], &environment);
    initialize_client(&mut first);
    let peer1 = first.tool("heron_identity", json!({}))["result"]["structuredContent"].clone();
    assert_eq!(peer1["format"], "heron-peer-v1");
    assert_eq!(peer1["persistent"], true);
    let spki = b64_decode(peer1["key"].as_str().unwrap(), 256).unwrap();
    assert!(point_from_spki(&spki).is_some());
    assert_eq!(peer1["fingerprint"], sha256_hex(&spki));
    let canonical = fs::canonicalize(&fixture.root).unwrap();
    let normalized = display_path(&canonical).replace('\\', "/");
    assert_eq!(peer1["project"], sha256_hex(normalized.as_bytes()));
    first.close();

    let mut second = RpcClient::spawn_with_env(&fixture.root, &fixture.data, &[], &environment);
    initialize_client(&mut second);
    let peer2 = second.tool("heron_identity", json!({}))["result"]["structuredContent"].clone();
    assert_eq!(peer2["persistent"], true);
    assert_eq!(peer2["fingerprint"], peer1["fingerprint"]);
    assert_eq!(peer2["key"], peer1["key"]);
    assert_ne!(peer2["session"], peer1["session"]);
    second.close();

    let inside = fixture.root.join("signing.pem");
    fs::write(&inside, generate_p256_pkcs8_pem().unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&inside, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let rejected = Command::new(env!("CARGO_BIN_EXE_heron-mcp"))
        .arg("--project")
        .arg(&fixture.root)
        .arg("--data-dir")
        .arg(&fixture.data)
        .env("HERON_MCP_SIGNING_KEY", &inside)
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    let relative = Command::new(env!("CARGO_BIN_EXE_heron-mcp"))
        .arg("--project")
        .arg(&fixture.root)
        .arg("--data-dir")
        .arg(&fixture.data)
        .env("HERON_MCP_SIGNING_KEY", "relative.pem")
        .output()
        .unwrap();
    assert!(!relative.status.success());
}

#[test]
fn desktop_current_selection_round_trip_names_every_terminal_state() {
    let fixture = compat_fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);

    let receipt =
        client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let mut desktop = DesktopSimulator::from_receipt(&receipt);
    desktop.reply(json!({ "kind": "connect" }));
    desktop.wait_for("connected snapshot", |snapshot| {
        snapshot["sequence"].as_u64().unwrap_or(0) > 0
    });

    let sentinel = "SENTINEL_UNSAVED_7c9e";
    let started = client.tool(
        "heron_current_selection",
        json!({ "note": "冒烟", "includeSelected": true }),
    );
    let started = &started["result"]["structuredContent"];
    assert_eq!(started["status"], "pending");
    let request_id = started["requestId"].as_str().unwrap().to_string();
    let expires = started["expires"].as_u64().unwrap();
    assert!(expires > now_ms(), "expires is ahead of now");

    let frame = desktop.wait_for("current selection request", |snapshot| {
        snapshot["request"]["id"] == request_id
    });
    let request = &frame["request"];
    assert_eq!(request["method"], "current_selection");
    assert_eq!(request["includeSelected"], true);
    assert!(request.get("regionId").is_none());
    let wire_text = request["text"].as_str().unwrap();
    assert!(wire_text.contains("冒烟"), "{wire_text}");
    assert!(wire_text.encode_utf16().count() <= 240);
    let wire_expires = request["expires"].as_u64().unwrap();
    let remaining = wire_expires.saturating_sub(now_ms());
    assert!(
        (115_000..=120_000).contains(&remaining),
        "unexpected selection window {remaining}"
    );

    // The library tool must not see or consume a selection ticket.
    let library_view = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": request_id }),
    );
    assert_eq!(
        library_view["result"]["structuredContent"]["status"],
        "pending"
    );
    let old_tool = client.tool("heron_library_result", json!({ "requestId": request_id }));
    assert_eq!(old_tool["result"]["isError"], true);

    // A pending ticket still occupies the single slot.
    let busy = client.tool("heron_current_selection", json!({}));
    assert_eq!(busy["result"]["isError"], true);
    assert!(busy["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Another desktop request is awaiting review or pickup"));

    desktop.reply(json!({
        "kind": "share",
        "id": request_id,
        "rows": [{
            "title": "p.4 → main.py:41-58",
            "text": selection_payload(sentinel).to_string()
        }]
    }));
    desktop.wait_for("selection request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });

    let shared = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": request_id }),
    )["result"]["structuredContent"]
        .clone();
    assert_eq!(shared["status"], "shared");
    assert_eq!(shared["selection"]["format"], "heron-current-selection-v1");
    assert_eq!(shared["selection"]["empty"], false);
    assert_eq!(shared["selection"]["theoryRanges"][0]["label"], "p.4");
    assert_eq!(
        shared["selection"]["codeRanges"][0]["label"],
        "main.py:41-58"
    );
    assert_eq!(
        shared["selection"]["links"][0]["label"],
        "p.4 → main.py:41-58"
    );
    assert_eq!(shared["selection"]["pairings"][0]["theoryIndex"], 0);
    assert_eq!(
        shared["selection"]["frameLinks"][0]["label"],
        "region → region"
    );
    assert_eq!(shared["items"][0]["path"], "code/sub/main.py");
    assert_eq!(shared["items"][0]["document"], "papers/paper.pdf");

    desktop.wait_for("selection audit", |snapshot| {
        snapshot["audit"].as_array().is_some_and(|rows| {
            rows.iter().any(|row| {
                row["tool"] == "heron_current_selection_result"
                    && row["paths"]
                        .as_array()
                        .is_some_and(|paths| paths.iter().any(|path| path == "code/sub/main.py"))
            })
        })
    });

    let consumed = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": request_id }),
    );
    let consumed = &consumed["result"]["structuredContent"];
    assert_eq!(consumed["status"], "consumed");
    assert!(consumed.get("selection").is_none());
    assert!(consumed.get("items").is_none());
    assert!(!consumed.to_string().contains(sentinel));

    // A second request can be declined, and a refusal never carries data.
    let second =
        client.tool("heron_current_selection", json!({}))["result"]["structuredContent"].clone();
    let second_id = second["requestId"].as_str().unwrap().to_string();
    desktop.wait_for("second selection request", |snapshot| {
        snapshot["request"]["id"] == second_id
    });
    desktop.reply(json!({ "kind": "decline", "id": second_id }));
    desktop.wait_for("second request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    let declined = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": second_id }),
    );
    let declined = &declined["result"];
    assert_eq!(declined["structuredContent"]["status"], "declined");
    assert!(declined["structuredContent"].get("selection").is_none());
    assert!(declined["structuredContent"].get("items").is_none());
    assert!(!declined.to_string().contains(sentinel));

    // The slot is free again, and library tickets stay invisible to G2.
    let library = client.tool("heron_library_search", json!({ "query": "private-query" }))
        ["result"]["structuredContent"]
        .clone();
    let library_id = library["requestId"].as_str().unwrap().to_string();
    let wrong_tool = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": library_id }),
    );
    assert_eq!(
        wrong_tool["result"]["structuredContent"]["status"],
        "not_found"
    );
    desktop.wait_for("library request", |snapshot| {
        snapshot["request"]["id"] == library_id
    });
    desktop.reply(json!({ "kind": "decline", "id": library_id }));
    desktop.wait_for("library request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    let still_waiting = client.tool("heron_library_result", json!({ "requestId": library_id }));
    assert_eq!(still_waiting["result"]["isError"], true);
    assert!(still_waiting["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Desktop approval required"));

    let unknown = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": random_uuid_v4().unwrap() }),
    );
    assert_eq!(
        unknown["result"]["structuredContent"]["status"],
        "not_found"
    );
    desktop.disconnect();
    client.close();
}

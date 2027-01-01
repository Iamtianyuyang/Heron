use super::*;

#[test]
fn lenient_load_skips_one_invalid_region_and_keeps_readable_records() {
    let mut file = parse_links(YAML).unwrap();
    let mut invalid = file.regions[0].clone();
    invalid.id = "reg_bad".to_string();
    invalid.label = "长".repeat(70);
    file.regions.push(invalid);
    let text = serde_norway::to_string(&file).unwrap();

    let (loaded, warnings, _skipped) = parse_links_lenient(&text).unwrap();
    assert_eq!(loaded.regions.len(), 1);
    assert_eq!(loaded.regions[0].id, "reg_one");
    assert_eq!(loaded.links.len(), 1);
    assert_eq!(loaded.evidence.len(), 0);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("theory/links.yaml")
                && warning.contains("label")
                && warning.contains("reg_bad")),
        "warnings should name the file, field and record: {warnings:?}"
    );
}

#[test]
fn lenient_load_drops_links_that_point_at_a_skipped_region() {
    let mut file = parse_links(YAML).unwrap();
    file.regions[0].label = "x".repeat(201);
    let text = serde_norway::to_string(&file).unwrap();

    let (loaded, warnings, skipped) = parse_links_lenient(&text).unwrap();
    assert_eq!(skipped, 2);
    assert!(loaded.regions.is_empty());
    assert!(loaded.links.is_empty());
    assert!(warnings
        .iter()
        .any(|warning| warning.contains("label") && warning.contains("200")));
}

#[test]
fn lenient_load_skips_a_malformed_record_without_hiding_other_entries() {
    let text = YAML.replace("links:\n", "links:\n  - id: broken\n    code: 123\n");
    let (loaded, warnings, _skipped) = parse_links_lenient(&text).unwrap();
    assert_eq!(loaded.regions.len(), 1);
    assert_eq!(loaded.links[0].id, "lnk_one");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("theory/links.yaml") && warnings[0].contains("links[0]"));
}

#[test]
fn lenient_load_skips_a_parent_cycle_and_its_dependants() {
    let mut file = parse_links(YAML).unwrap();
    let base = file.regions[0].clone();
    let mut first = base.clone();
    first.id = "reg_a".to_string();
    first.parent_id = Some("reg_b".to_string());
    let mut second = base.clone();
    second.id = "reg_b".to_string();
    second.parent_id = Some("reg_a".to_string());
    let mut child = base;
    child.id = "reg_child".to_string();
    child.parent_id = Some("reg_a".to_string());
    file.regions.extend([first, second, child]);
    let mut dependent = file.links[0].clone();
    dependent.id = "lnk_cycle".to_string();
    dependent.region_id = Some("reg_a".to_string());
    file.links.push(dependent);
    let text = serde_norway::to_string(&file).unwrap();

    let (loaded, warnings, _skipped) = parse_links_lenient(&text).unwrap();
    assert_eq!(loaded.regions.len(), 1);
    assert_eq!(loaded.regions[0].id, "reg_one");
    assert_eq!(loaded.links.len(), 1);
    assert_eq!(loaded.links[0].id, "lnk_one");
    assert_eq!(loaded.regions[0].parent_id, None);
    for id in ["reg_a", "reg_b", "reg_child"] {
        assert!(
            warnings.iter().any(|warning| warning.contains(id)
                && warning.contains("parent_id")
                && warning.contains("循环")),
            "missing cycle warning for {id}: {warnings:?}"
        );
    }
    assert!(warnings
        .iter()
        .any(|warning| warning.contains("lnk_cycle") && warning.contains("region_id")));
}

#[test]
fn lenient_load_drops_a_self_parent_region() {
    let mut file = parse_links(YAML).unwrap();
    file.regions[0].parent_id = Some("reg_one".to_string());
    let text = serde_norway::to_string(&file).unwrap();
    let (loaded, warnings, _skipped) = parse_links_lenient(&text).unwrap();
    assert!(loaded.regions.is_empty());
    assert!(loaded.links.is_empty());
    assert!(warnings
        .iter()
        .any(|warning| warning.contains("parent_id") && warning.contains("reg_one")));
}

#[test]
fn lenient_load_still_rejects_unparseable_yaml_and_unknown_schema() {
    assert!(parse_links_lenient("regions: [").is_err());
    let unsupported = FRAME_LINKS_SCHEMA + 1;
    let yaml = YAML.replace("schema: 1", &format!("schema: {unsupported}"));
    assert!(parse_links_lenient(&yaml).is_err());
}

#[test]
fn lenient_load_rejects_an_alias_bomb_split_by_carriage_returns() {
    // `\r` is a libyaml line break, so the parser sees an anchored
    // sequence and an alias per record. A scanner that only splits on
    // `\n` reads the whole file as one line, accepts it, and the lenient
    // loader used to expand every alias before skipping the records.
    let mut text = String::from("schema: 1\rregions:\r");
    text.push_str("  - id: reg_0\r    note_extra:\r      &a [x, x, x, x, x, x, x, x]\r");
    for index in 1..200 {
        text.push_str(&format!("  - id: reg_{index}\r    note_extra:\r      *a\r"));
    }
    serde_norway::from_str::<serde_norway::Value>(&text)
        .expect("fixture must parse for the guard to matter");
    let error = match parse_links_lenient(&text) {
        Ok((file, _, _)) => panic!(
            "lenient loader accepted an alias bomb: {} regions",
            file.regions.len()
        ),
        Err(error) => error,
    };
    assert!(error.contains("锚点/别名"), "{error}");
}

fn ported_drawing() -> LinksFile {
    let mut file = drawing();
    file.schema = CUSTOM_PORTS_SCHEMA;
    file.frame_ports = vec![
        FramePortSet {
            owner: FrameOwner::region("reg_one"),
            ports: vec![
                FramePort {
                    id: "port_paper_top".into(),
                    side: FrameSide::Top,
                    offset_milli: 250,
                },
                FramePort {
                    id: "port_paper_right".into(),
                    side: FrameSide::Right,
                    offset_milli: 750,
                },
            ],
        },
        FramePortSet {
            owner: FrameOwner::code(&file.code_blocks[0].code),
            ports: vec![FramePort {
                id: "port_code_left".into(),
                side: FrameSide::Left,
                offset_milli: 500,
            }],
        },
    ];
    file.port_bindings = vec![PortBinding {
        link_id: "lnk_one".into(),
        paper_port: Some("port_paper_top".into()),
        code_port: Some("port_code_left".into()),
    }];
    file.sort();
    file
}

#[test]
fn round_trips_custom_ports_bindings_and_endpoint_lookup() {
    let file = ported_drawing();
    let text = links_yaml(&file).unwrap();
    assert!(text.contains("schema: 5"));
    assert!(text.contains("frame_ports:"));
    assert!(text.contains("port_bindings:"));
    let loaded = parse_links(&text).unwrap();
    assert_eq!(loaded, file);
    assert_eq!(links_yaml(&loaded).unwrap(), text);
    let code = FrameEndpoint::Code(file.code_blocks[0].id.clone());
    assert_eq!(
        file.frame_owner(&code),
        Some(FrameOwner::code(&file.code_blocks[0].code))
    );
    assert_eq!(
        file.frame_ports_for_endpoint(&code).unwrap()[0].id,
        "port_code_left"
    );
    assert_eq!(
        file.frame_ports_for_endpoint(&FrameEndpoint::Region("reg_one".into()))
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        file.frame_port(&FrameOwner::region("reg_one"), "port_paper_top")
            .unwrap()
            .offset_milli,
        250
    );
    assert_eq!(
        file.port_binding("lnk_one").unwrap().paper_port.as_deref(),
        Some("port_paper_top")
    );

    let mut legacy = drawing();
    legacy.schema = legacy.canonical_schema();
    let legacy_text = links_yaml(&legacy).unwrap();
    assert!(!legacy_text.contains("frame_ports"));
    assert!(!legacy_text.contains("port_bindings"));
    let loaded = parse_links(&legacy_text).unwrap();
    assert_eq!(loaded, legacy);
    assert_eq!(links_yaml(&loaded).unwrap(), legacy_text);
}

#[test]
fn rejects_invalid_custom_ports_and_bindings() {
    fn paper_ports_mut(file: &mut LinksFile) -> &mut Vec<FramePort> {
        file.frame_ports
            .iter_mut()
            .find(|set| set.owner == FrameOwner::region("reg_one"))
            .map(|set| &mut set.ports)
            .unwrap()
    }

    fn paper_port_mut<'a>(file: &'a mut LinksFile, id: &str) -> &'a mut FramePort {
        paper_ports_mut(file)
            .iter_mut()
            .find(|port| port.id == id)
            .unwrap()
    }

    let base = ported_drawing();

    let mut file = base.clone();
    file.schema = DRAWING_SCHEMA;
    assert!(file.validate().unwrap_err().contains("schema 4"));

    let mut file = base.clone();
    paper_ports_mut(&mut file).clear();
    assert!(file.validate().unwrap_err().contains("cannot be empty"));

    let mut file = base.clone();
    file.frame_ports
        .iter_mut()
        .find(|set| set.owner == FrameOwner::region("reg_one"))
        .unwrap()
        .owner = FrameOwner::region("missing");
    assert!(file
        .validate()
        .unwrap_err()
        .contains("owner does not exist"));

    let mut file = base.clone();
    let duplicate = file
        .frame_ports
        .iter()
        .find(|set| set.owner == FrameOwner::region("reg_one"))
        .unwrap()
        .clone();
    file.frame_ports.push(duplicate);
    assert!(file.validate().unwrap_err().contains("duplicate"));

    let mut file = base.clone();
    let port = paper_port_mut(&mut file, "port_paper_right");
    port.side = FrameSide::Top;
    port.offset_milli = 250;
    assert!(file.validate().unwrap_err().contains("position"));

    let mut file = base.clone();
    paper_port_mut(&mut file, "port_paper_right").id = "port_paper_top".into();
    assert!(file.validate().unwrap_err().contains("port id"));

    let mut file = base.clone();
    paper_port_mut(&mut file, "port_paper_top").offset_milli = 1001;
    assert!(file.validate().unwrap_err().contains("offset"));

    let mut file = base.clone();
    let mut extra = paper_port_mut(&mut file, "port_paper_right").clone();
    for index in 0..MAX_FRAME_PORTS_PER_OWNER {
        extra.id = format!("overflow_{index}");
        extra.side = FrameSide::Bottom;
        extra.offset_milli = index as u16;
        paper_ports_mut(&mut file).push(extra.clone());
    }
    assert!(file.validate().unwrap_err().contains("more than"));

    let mut file = base.clone();
    file.port_bindings[0].link_id = "missing".into();
    assert!(file.validate().unwrap_err().contains("missing link"));

    let mut file = base.clone();
    file.port_bindings[0].code_port = Some("port_paper_top".into());
    assert!(file.validate().unwrap_err().contains("another frame"));

    let mut file = base.clone();
    file.port_bindings[0].code_port = None;
    file.port_bindings[0].paper_port = None;
    assert!(file.validate().unwrap_err().contains("no selected port"));

    let mut file = base.clone();
    file.port_bindings[0].paper_port = Some("missing".into());
    assert!(file.validate().unwrap_err().contains("missing port"));

    let mut file = base.clone();
    file.port_bindings.push(file.port_bindings[0].clone());
    assert!(file
        .validate()
        .unwrap_err()
        .contains("duplicate port binding"));
}

#[test]
fn strict_and_lenient_loaders_handle_malformed_custom_ports() {
    let mut file = ported_drawing();
    file.frame_ports
        .iter_mut()
        .find(|set| set.owner == FrameOwner::region("reg_one"))
        .unwrap()
        .ports
        .iter_mut()
        .find(|port| port.id == "port_paper_top")
        .unwrap()
        .offset_milli = 1001;
    let text = serde_norway::to_string(&file).unwrap();
    assert!(parse_links(&text).is_err());
    let (loaded, warnings, skipped) = parse_links_lenient(&text).unwrap();
    assert_eq!(loaded.regions.len(), 1);
    assert_eq!(loaded.links.len(), 1);
    assert_eq!(
        loaded
            .frame_ports
            .iter()
            .find(|set| set.owner == FrameOwner::region("reg_one"))
            .unwrap()
            .ports
            .len(),
        1
    );
    assert_eq!(loaded.port_bindings[0].paper_port.as_deref(), None);
    assert_eq!(
        loaded.port_bindings[0].code_port.as_deref(),
        Some("port_code_left")
    );
    assert_eq!(skipped, 0);
    assert!(warnings.iter().any(|warning| warning.contains("已清除")));

    let unknown = format!(
            "{}frame_ports:\n  - owner:\n      kind: region\n      id: reg_one\n      extra: 1\n    ports: []\n",
            YAML.replace("schema: 1", "schema: 5")
        );
    let error = parse_links(&unknown).unwrap_err();
    assert!(
        error.contains("extra") || error.contains("unknown field"),
        "{error}"
    );
}

#[test]
fn anchor_overlap_respects_columns_and_line_boundaries() {
    let anchor = |start, end, start_column, end_column| CodeAnchor {
        path: "src/model.py".into(),
        symbol: None,
        language: Some("python".into()),
        start,
        end,
        start_column,
        end_column,
        snippet: String::new(),
        hash: "sha256:aaaa".into(),
    };
    let left = anchor(2, 2, Some(3), Some(6));
    let touching = anchor(2, 2, Some(6), Some(9));
    let overlapping = anchor(2, 2, Some(5), Some(8));
    let next_line = anchor(3, 3, None, None);
    assert!(!left.overlaps(&touching));
    assert!(left.overlaps(&overlapping));
    assert!(!left.overlaps(&next_line));
    assert!(anchor(2, 2, None, None).overlaps(&left));
    assert!(!anchor(1, 1, None, None).overlaps(&left));
    assert!(anchor(2, 3, Some(3), Some(6)).overlaps(&anchor(3, 4, Some(5), None)));
    assert!(!anchor(2, 3, Some(3), Some(4)).overlaps(&anchor(3, 4, Some(4), None)));
    assert!(anchor(2, 2, Some(3), Some(1)).overlaps(&left));
}

#[test]
fn out_of_range_frame_link_color_falls_back_with_warning_on_lenient_load() {
    let mut file = parse_links(YAML).unwrap();
    let mut second = file.regions[0].clone();
    second.id = "reg_two".to_string();
    let (from_id, to_id) = (file.regions[0].id.clone(), second.id.clone());
    file.regions.push(second);
    file.frame_links.push(FrameLink {
        id: "flk_tone".to_string(),
        from_region_id: from_id,
        to_region_id: to_id,
        from_port: None,
        to_port: None,
        color: Some(9),
        created_at: String::new(),
        updated_at: String::new(),
    });
    file.schema = file.canonical_schema();
    let text = serde_norway::to_string(&file).unwrap();
    assert!(parse_links(&text).is_err(), "严格解析必须拒绝越界 color");
    let (loaded, warnings, _) = parse_links_lenient(&text).unwrap();
    assert_eq!(loaded.frame_links.len(), 1);
    assert_eq!(loaded.frame_links[0].color, None, "宽松回退应为默认色");
    assert!(
        warnings.iter().any(|w| w.contains("颜色档超出")),
        "{warnings:?}"
    );
}

use super::*;

pub(super) const YAML: &str = r#"
schema: 1
regions:
  - id: reg_one
    theory:
      path: theory/ddpm.md
      heading: ["4. Training"]
      start:
        text: "start"
        hash: "sha256:aaaa"
      end:
        text: "end"
        hash: "sha256:bbbb"
    kind: objective
    label: "Loss"
    summary: "Noise prediction"
    source: user
    review: confirmed
links:
  - id: lnk_one
    region_id: reg_one
    theory:
      path: theory/ddpm.md
      quote:
        text: "noise prediction"
        hash: "sha256:cccc"
    code:
      path: code/ddpm.py
      start: 10
      end: 12
      hash: "sha256:dddd"
"#;

#[test]
fn parses_and_round_trips_a_links_file() {
    let file = parse_links(YAML).unwrap();
    assert_eq!(file.regions.len(), 1);
    assert_eq!(file.links[0].role, Role::Implements);
    assert_eq!(file.links[0].review, Review::Confirmed);
    let text = links_yaml(&file).unwrap();
    let reparsed = parse_links(&text).unwrap();
    assert_eq!(reparsed, file);
}

#[test]
fn round_trips_code_links_outside_the_default_root() {
    let mut file = parse_links(YAML).unwrap();
    file.links[0].code.path = "src/model.py".to_string();
    let text = links_yaml(&file).unwrap();
    assert_eq!(parse_links(&text).unwrap(), file);
}

#[test]
fn accepts_markdown_and_pdf_theory_paths() {
    let mut file = parse_links(YAML).unwrap();
    for path in ["theory/ddpm.md", "theory/notes.pdf", "papers/ddpm.pdf"] {
        file.regions[0].theory.path = path.to_string();
        assert!(file.validate().is_ok(), "{path} should be accepted");
    }
    for path in [
        "papers/notes.md",
        "theory/plot.png",
        "code/ddpm.py",
        "../x.pdf",
    ] {
        file.regions[0].theory.path = path.to_string();
        assert!(file.validate().is_err(), "{path} should be rejected");
    }
}

pub(super) fn drawing() -> LinksFile {
    let mut file = parse_links(&YAML.replace("theory/ddpm.md", "papers/ddpm.pdf")).unwrap();
    file.regions[0].theory.area = Some(PageArea {
        page: 4,
        left: 500_000,
        top: 10_000,
        right: 900_000,
        bottom: 80_000,
        digest: "ab".repeat(32),
    });
    file.code_blocks.push(CodeBlock {
        id: "code_one".into(),
        color: 3,
        code: file.links[0].code.clone(),
    });
    file
}

#[test]
fn drawing_schema_keeps_both_endpoints_after_detaching_the_last_wire() {
    let mut file = drawing();
    file.links.clear();
    let text = links_yaml(&file).unwrap();
    assert!(text.contains("schema: 4"));
    let (loaded, warnings, _) = parse_links_lenient(&text).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(loaded.code_blocks, file.code_blocks);
    assert_eq!(loaded.regions, file.regions);
    assert!(loaded.links.is_empty());
    assert_eq!(links_yaml(&parse_links(&text).unwrap()).unwrap(), text);
}

#[test]
fn invalid_drawing_data_cannot_silently_overwrite_the_registry() {
    let file = drawing();
    for field in ["page", "digest", "width", "bottom", "path", "tone", "id"] {
        let mut broken = file.clone();
        let area = broken.regions[0].theory.area.as_mut().unwrap();
        match field {
            "page" => area.page = 0,
            "digest" => area.digest = "z".repeat(64),
            "width" => area.right = area.left,
            "bottom" => area.bottom = 1_000_001,
            "path" => broken.code_blocks[0].code.path = "../unsafe".into(),
            "tone" => broken.code_blocks[0].color = 8,
            "id" => broken.code_blocks[0].id = broken.links[0].id.clone(),
            _ => unreachable!(),
        }
        assert!(links_yaml(&broken).is_err(), "{field}");
        let raw = serde_norway::to_string(&broken).unwrap();
        let (_, warnings, _) = parse_links_lenient(&raw).unwrap();
        assert!(!warnings.is_empty(), "{field}");
    }
}

#[test]
fn identical_excerpts_at_different_positions_have_distinct_edges() {
    let mut file = drawing();
    let mut second = file.links[0].clone();
    second.id = "lnk_two".to_string();
    second.code.start += 10;
    second.code.end += 10;
    file.links.push(second);
    let mut child = file.regions[0].clone();
    child.id = "reg_child".into();
    child.parent_id = Some(file.regions[0].id.clone());
    let mut third = file.links[0].clone();
    third.id = "lnk_child".into();
    third.region_id = Some(child.id.clone());
    file.regions.push(child);
    file.links.push(third);
    let text = links_yaml(&file).unwrap();
    assert_eq!(parse_links(&text).unwrap().links.len(), 3);
}

#[test]
fn stores_a_region_color_tone() {
    let mut file = parse_links(YAML).unwrap();
    assert_eq!(file.regions[0].color, None);
    file.regions[0].color = Some(3);
    let text = links_yaml(&file).unwrap();
    assert!(text.contains("color: 3"));
    assert_eq!(parse_links(&text).unwrap().regions[0].color, Some(3));
    file.regions[0].color = Some(8);
    assert!(file.validate().is_err());
}

#[test]
fn rejects_escaping_paths_and_duplicate_edges() {
    let mut file = parse_links(YAML).unwrap();
    file.links[0].code.path = "../outside.py".to_string();
    assert!(file.validate().is_err());

    let mut file = parse_links(YAML).unwrap();
    let mut duplicate = file.links[0].clone();
    duplicate.id = "lnk_two".to_string();
    file.links.push(duplicate);
    assert!(file.validate().is_err());
}

#[test]
fn rejects_missing_parents_and_cycles() {
    let mut file = parse_links(YAML).unwrap();
    file.regions[0].parent_id = Some("missing".to_string());
    assert!(file.validate().is_err());

    let mut file = parse_links(YAML).unwrap();
    let mut parent = file.regions[0].clone();
    parent.id = "reg_parent".to_string();
    file.regions[0].parent_id = Some(parent.id.clone());
    parent.parent_id = Some("reg_one".to_string());
    file.regions.push(parent);
    assert!(file.validate().is_err());
}

pub(super) fn chained_regions_yaml(count: usize) -> String {
    let mut yaml = String::from("schema: 3\nregions:\n");
    for index in 0..count {
        yaml.push_str(&format!(
            "  - id: reg_{index}\n\
                 \x20   theory:\n\
                 \x20     path: theory/ddpm.md\n\
                 \x20     start:\n\
                 \x20       text: start\n\
                 \x20       hash: sha256:aaaa\n\
                 \x20     end:\n\
                 \x20       text: end\n\
                 \x20       hash: sha256:bbbb\n\
                 \x20   kind: objective\n\
                 \x20   label: Loss\n\
                 \x20   summary: Noise prediction\n\
                 \x20   source: user\n\
                 \x20   review: confirmed\n"
        ));
        if index > 0 {
            yaml.push_str(&format!("    parent_id: reg_{}\n", index - 1));
        }
    }
    yaml
}

#[test]
fn validates_a_long_parent_chain_in_linear_time() {
    let yaml = chained_regions_yaml(5_000);
    let started = std::time::Instant::now();
    let file = parse_links(&yaml).unwrap();
    assert_eq!(file.regions.len(), 5_000);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "strict validation took {:?}",
        started.elapsed()
    );

    let started = std::time::Instant::now();
    let (file, warnings, skipped) = parse_links_lenient(&yaml).unwrap();
    assert_eq!(file.regions.len(), 5_000);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(skipped, 0);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "lenient validation took {:?}",
        started.elapsed()
    );
}

#[test]
fn rejects_anchors_and_aliases_in_both_loaders() {
    let aliased = YAML
        .replace("label: \"Loss\"", "label: &loss \"Loss\"")
        .replace("summary: \"Noise prediction\"", "summary: *loss");
    let bomb = YAML.replace(
        "summary: \"Noise prediction\"",
        "summary: &a [x, x, x]\n    note_extra: [*a, *a, *a]",
    );
    for text in [&aliased, &bomb] {
        let strict = parse_links(text).unwrap_err();
        assert!(
            strict.contains("theory/links.yaml") && strict.contains("锚点/别名"),
            "{strict}"
        );
        let lenient = parse_links_lenient(text).unwrap_err();
        assert!(
            lenient.contains("theory/links.yaml") && lenient.contains("锚点/别名"),
            "{lenient}"
        );
    }
}

#[test]
fn upgrades_schemas_one_and_two_in_memory_and_on_write() {
    for schema in [LINKS_SCHEMA_V1, LINKS_SCHEMA_V2] {
        let yaml = YAML.replace("schema: 1", &format!("schema: {schema}"));
        let mut file = parse_links(&yaml).unwrap();
        assert_eq!(file.schema, 3);
        assert_eq!(file.links[0].code.start_column, None);
        assert_eq!(file.links[0].code.end_column, None);
        // Save accepts legacy command payloads as well as upgraded registries.
        file.schema = schema;
        let yaml = links_yaml(&file).unwrap();
        assert!(yaml.contains("schema: 3"));
        assert!(!yaml.contains("start_column"));
        assert!(!yaml.contains("end_column"));
    }
}

#[test]
fn upgrades_schema_two_and_round_trips_evidence() {
    let mut file = parse_links(YAML).unwrap();
    file.schema = LINKS_SCHEMA_V2;
    file.evidence.push(Evidence {
        id: "ev_one".to_string(),
        link_id: Some("lnk_one".to_string()),
        region_id: None,
        path: "experiments/artifacts/loss.png".to_string(),
        note: "training loss".to_string(),
        created_at: String::new(),
    });
    let text = links_yaml(&file).unwrap();
    assert!(text.contains("schema: 3"));
    let schema_two = text.replace("schema: 3", "schema: 2");
    let reparsed = parse_links(&schema_two).unwrap();
    assert_eq!(reparsed.schema, 3);
    assert_eq!(reparsed.evidence, file.evidence);
}

#[test]
fn rejects_invalid_evidence_entries() {
    let mut file = parse_links(YAML).unwrap();
    file.evidence.push(Evidence {
        id: "ev_one".to_string(),
        link_id: Some("lnk_one".to_string()),
        region_id: None,
        path: "experiments/loss.png".to_string(),
        note: String::new(),
        created_at: String::new(),
    });
    file.schema = LINKS_SCHEMA_V1;
    assert!(file.validate().is_err(), "schema 1 must not carry evidence");

    file.schema = LINKS_SCHEMA;
    file.evidence[0].link_id = None;
    file.evidence[0].region_id = None;
    assert!(file.validate().is_err(), "evidence needs a target");

    file.evidence[0].link_id = Some("missing".to_string());
    assert!(file.validate().is_err(), "unknown link target");

    file.evidence[0].link_id = Some("lnk_one".to_string());
    file.evidence[0].path = "../outside.png".to_string();
    assert!(file.validate().is_err(), "escaping evidence path");

    file.evidence[0].path = "experiments/loss.png".to_string();
    let mut duplicate = file.evidence[0].clone();
    duplicate.path = "experiments/other.png".to_string();
    file.evidence.push(duplicate);
    assert!(file.validate().is_err(), "duplicate evidence id");
}

#[test]
fn stores_selection_columns_without_breaking_older_anchors() {
    let mut file = parse_links(YAML).unwrap();
    assert_eq!(file.links[0].code.start_column, None);
    assert_eq!(file.links[0].code.end_column, None);
    let legacy = links_yaml(&file).unwrap();
    assert!(
        !legacy.contains("start_column"),
        "columns stay out of legacy files"
    );

    file.links[0].code.start_column = Some(1);
    file.links[0].code.end_column = Some(20);
    let text = links_yaml(&file).unwrap();
    assert!(text.contains("start_column: 1"));
    assert!(text.contains("end_column: 20"));
    let reparsed = parse_links(&text).unwrap();
    assert_eq!(reparsed.links[0].code, file.links[0].code);
}

#[test]
fn requires_paired_positive_code_columns_and_an_ordered_range() {
    let mut file = parse_links(YAML).unwrap();
    for (start, end) in [
        (Some(1), None),
        (None, Some(1)),
        (Some(0), Some(1)),
        (Some(1), Some(0)),
    ] {
        file.links[0].code.start_column = start;
        file.links[0].code.end_column = end;
        assert!(
            file.validate().is_err(),
            "accepted columns {start:?}–{end:?}"
        );
    }
    let code = &mut file.links[0].code;
    code.start_column = Some(5);
    code.end_column = Some(2);
    assert!(file.validate().is_ok(), "columns may decrease across lines");
    file.links[0].code.end = file.links[0].code.start;
    assert!(
        file.validate().is_err(),
        "same-line columns must be ordered"
    );
    file.links[0].code.end_column = Some(1);
    assert!(file.validate().is_ok(), "column 1 marks a full last line");
    file.links[0].code.end -= 1;
    assert!(
        file.validate().is_err(),
        "end line cannot precede start line"
    );
}

#[test]
fn rejects_unsupported_schema_and_invalid_ids() {
    // Derive the unsupported version from the current maximum so this test
    // cannot silently go stale when a schema is added (as it did for schema 6).
    let unsupported = FRAME_LINKS_SCHEMA + 1;
    let yaml = YAML.replace("schema: 1", &format!("schema: {unsupported}"));
    assert!(parse_links(&yaml).unwrap_err().contains(&format!(
        "unsupported theory/links.yaml schema {unsupported}"
    )));

    let mut file = parse_links(YAML).unwrap();
    file.links[0].id = "bad id".to_string();
    assert!(file.validate().is_err());
}

mod lenient;

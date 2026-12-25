use super::*;
use crate::app::tests::legacy_contract_file;

fn shared_source() -> LinksFile {
    let mut file = legacy_contract_file();
    let mut region = file.regions[0].clone();
    region.id = "second-region".into();
    region.theory.path = "papers/second.pdf".into();
    let mut link = file.links[0].clone();
    link.id = "second-link".into();
    link.region_id = Some(region.id.clone());
    link.theory.path = region.theory.path.clone();
    file.code_blocks.push(CodeBlock {
        id: "source-block".into(),
        color: 0,
        code: link.code.clone(),
    });
    file.regions.push(region);
    file.links.push(link);
    file.schema = file.canonical_schema();
    file
}

#[test]
fn shared_endpoints_include_other_papers_and_source_files_without_counting_aliases() {
    let mut file = shared_source();
    let mut other = file.links[0].clone();
    other.id = "other-source".into();
    other.code.path = "src/other.py".into();
    other.role = Role::Reference;
    other.review = Review::Draft;
    file.links.push(other);
    let mut blocks = Blocks::default();
    blocks.connections.refresh(&file, (1, 0));
    for id in [
        &file.links[0].id,
        &file.links[1].id,
        &file.code_blocks[0].id,
    ] {
        assert_eq!(blocks.shared_count(id, false), 2);
        assert_eq!(blocks.shared_count(id, true), 0);
    }
    assert_eq!(blocks.shared_count("other-source", false), 0);
    assert_eq!(blocks.shared_count(&file.regions[0].id, true), 2);
    assert_eq!(blocks.shared_count("second-region", true), 0);
}

#[test]
fn muted_or_unbound_links_neither_count_nor_inherit_a_shared_alias() {
    let mut file = shared_source();
    let mut hidden = file.regions[0].clone();
    hidden.id = "hidden".into();
    hidden.muted = true;
    file.regions.push(hidden);
    for (id, region, muted) in [
        ("muted", Some(file.regions[0].id.clone()), true),
        ("hidden-region", Some("hidden".into()), false),
        ("missing-region", Some("missing".into()), false),
        ("unbound", None, false),
    ] {
        let mut link = file.links[0].clone();
        link.id = id.into();
        link.region_id = region;
        link.muted = muted;
        file.links.push(link);
    }
    let mut blocks = Blocks::default();
    blocks.connections.refresh(&file, (1, 1));
    assert_eq!(blocks.shared_count("source-block", false), 2);
    assert_eq!(blocks.shared_count(&file.regions[0].id, true), 0);
    for link in &file.links[2..] {
        assert_eq!(blocks.shared_count(&link.id, false), 0);
    }
}

#[test]
fn source_identity_includes_both_columns_and_hash_but_not_symbol() {
    let mut file = shared_source();
    file.links[1].code.symbol = Some("model".into());
    for id in ["first-column", "last-column", "hash"] {
        let mut link = file.links[0].clone();
        link.id = id.into();
        match id {
            "first-column" => link.code.start_column = Some(6),
            "last-column" => link.code.end_column = Some(16),
            _ => link.code.hash = format!("sha256:{}", "a".repeat(64)),
        }
        file.links.push(link);
    }
    let mut blocks = Blocks::default();
    blocks.connections.refresh(&file, (1, 1));
    assert_eq!(blocks.shared_count("source-block", false), 2);
    assert_eq!(blocks.shared_count(&file.regions[0].id, true), 4);
    for link in &file.links[2..] {
        assert_eq!(blocks.shared_count(&link.id, false), 0);
    }
}

#[test]
fn index_rebuilds_only_when_session_or_registry_revision_changes() {
    let mut file = shared_source();
    let mut blocks = Blocks::default();
    blocks.connections.refresh(&file, (1, 7));
    file.links[1].muted = true;
    blocks.connections.refresh(&file, (1, 7));
    assert_eq!(blocks.shared_count("source-block", false), 2);
    blocks.connections.refresh(&file, (1, 8));
    assert_eq!(blocks.shared_count("source-block", false), 0);
    file.links[1].muted = false;
    blocks.connections.refresh(&file, (2, 8));
    assert_eq!(blocks.shared_count("source-block", false), 2);
}

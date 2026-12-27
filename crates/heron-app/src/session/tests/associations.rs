use super::*;
use crate::session::associations::Index;

#[test]
fn association_index_checks_inclusive_ranges_and_registry_identity() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let role = |_: heron_domain::Role| "实现";
    assert!(Index::new(&session, role).search("").unwrap().is_empty());
    let (mut region, mut link) = region_link::pair("reg_a", "link_a");
    region.summary = "边界校验".into();
    link.code.end = 281;
    session.create_region_link(region, link.clone()).unwrap();
    let loaded = Index::new(&session, role);
    let delayed = Index::new(&session, role);
    let excerpts = Index::with_passages(&session, role, |region| {
        (region.id == "reg_a").then_some("a visible PDF excerpt".to_owned())
    });
    assert_eq!(excerpts.search("Visible Softmax L276").unwrap().len(), 1);
    assert!(excerpts.search("visible L282").unwrap().is_empty());
    assert!(loaded.search("visible").unwrap().is_empty());
    for line in [276, 278, 281] {
        let query = format!("L{line} 边界校验 实现 softmax");
        assert_eq!(loaded.search(&query).unwrap().len(), 1);
    }
    let relocated = Some(("link_a", (277, 282)));
    assert_eq!(
        loaded.search_at("softmax L282", relocated).unwrap().len(),
        1
    );
    assert!(loaded.search_at("L276", relocated).unwrap().is_empty());
    assert_eq!(loaded.search_at("L277", relocated).unwrap().len(), 1);
    assert!(loaded
        .search_at("L282", Some(("other", (277, 282))))
        .unwrap()
        .is_empty());
    assert!(loaded.search("L282").unwrap().is_empty());
    let hit = loaded.search("").unwrap().pop().unwrap();
    assert_eq!(hit.resolve(&session).unwrap().0.id, link.id);
    link.note = "更新".into();
    session.upsert_link(link).unwrap();
    assert!(delayed.search("").is_err());
    assert!(hit.resolve(&session).is_none());
    let current = Index::new(&session, role)
        .search("更新")
        .unwrap()
        .pop()
        .unwrap();
    session.close().unwrap();
    drop(session);
    let reopened = open_project(&project, &data).unwrap();
    assert!(current.resolve(&reopened).is_none());
}

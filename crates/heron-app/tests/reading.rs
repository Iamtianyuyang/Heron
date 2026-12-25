use std::fs;

use heron_app::open_project;
use tempfile::tempdir;

#[test]
fn reading_position_and_selection_resume_without_registry_writes() {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("theory")).unwrap();
    fs::create_dir_all(project.join("papers")).unwrap();
    fs::write(
        project.join("theory/links.yaml"),
        "schema: 3\nregions: []\nlinks: []\nevidence: []\n",
    )
    .unwrap();
    fs::write(project.join("theory/notes.md"), "# Notes\n").unwrap();
    fs::write(project.join("papers/paper.pdf"), b"%PDF-1.4\n").unwrap();

    let mut session = open_project(&project, &data).unwrap();
    let revision = session.state().registry_revision;
    session
        .save_reading_position("papers/paper.pdf", 1, Some(3))
        .unwrap();
    session
        .save_reading_selection(Some("papers/paper.pdf"), None, None)
        .unwrap();
    session.close().unwrap();

    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.state().registry_revision, revision);
    let reading = reopened.reading_state().unwrap();
    assert_eq!(reading.positions.len(), 1);
    assert_eq!(reading.positions[0].document_path, "papers/paper.pdf");
    assert_eq!(reading.positions[0].pdf_page, Some(3));
    assert_eq!(
        reading.selection.unwrap().document_path.as_deref(),
        Some("papers/paper.pdf")
    );
    reopened.close().unwrap();
}

use super::*;
use crate::session::{open_project, tests::setup_project};

fn draft() -> PdfAnnotationDraft {
    PdfAnnotationDraft {
        path: "papers/paper.pdf".into(),
        digest: "c".repeat(64),
        page: 2,
        page_count: 8,
        color: AnnotationColor::Yellow,
        shape: AnnotationShape::Highlight {
            rects: vec![AnnotationRect::from_normalized(0.2, 0.3, 0.3, 0.02).unwrap()],
        },
        thickness_ppm: 0,
        excerpt: "Algorithm".into(),
    }
}

#[test]
fn session_annotation_writes_undo_redo_and_reopen_restore_sorted_state() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let stamp = session.annotation_stamp();
    let write = session
        .prepare_annotation_change(&stamp, AnnotationChange::Create { draft: draft() })
        .unwrap();
    let receipt = write.run().unwrap();
    let id = session.finish_annotation_write(receipt).unwrap();
    assert_eq!(session.annotations().len(), 1);
    assert!(session
        .prepare_annotation_change(&stamp, AnnotationChange::Delete { id: id.clone() },)
        .is_err());

    session.undo().unwrap();
    assert!(session.annotations().is_empty());
    session.redo().unwrap();
    assert_eq!(
        session.pdf_annotation(&id).map(|note| note.color),
        Some(AnnotationColor::Yellow)
    );
    let stamp = session.annotation_stamp();
    let receipt = session
        .prepare_annotation_change(
            &stamp,
            AnnotationChange::Recolor {
                id: id.clone(),
                color: AnnotationColor::Blue,
            },
        )
        .unwrap()
        .run()
        .unwrap();
    session.finish_annotation_write(receipt).unwrap();
    assert_eq!(
        session.pdf_annotation(&id).map(|note| note.color),
        Some(AnnotationColor::Blue)
    );
    session.close().unwrap();
    drop(session);

    let mut reopened = open_project(&root, &data).unwrap();
    assert_eq!(reopened.annotations().len(), 1);
    assert_eq!(
        reopened.pdf_annotation(&id).map(|note| note.color),
        Some(AnnotationColor::Blue)
    );
    reopened.undo().unwrap();
    assert_eq!(
        reopened.pdf_annotation(&id).map(|note| note.color),
        Some(AnnotationColor::Yellow)
    );
}

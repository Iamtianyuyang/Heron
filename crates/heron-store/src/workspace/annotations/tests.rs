use super::*;
use tempfile::tempdir;

fn draft(color: AnnotationColor) -> PdfAnnotationDraft {
    PdfAnnotationDraft {
        path: "papers/论文.pdf".into(),
        digest: "a".repeat(64),
        page: 4,
        page_count: 12,
        color,
        shape: AnnotationShape::Highlight {
            rects: vec![AnnotationRect::from_normalized(0.12, 0.24, 0.4, 0.03).unwrap()],
        },
        thickness_ppm: 0,
        excerpt: "for t in T...1 do".into(),
    }
}

#[test]
fn rejects_invalid_paths_pages_rects_and_stroke_points() {
    let mut valid = draft(AnnotationColor::Yellow);
    valid.validate().unwrap();
    for path in [
        "", "../a.pdf", "a\\b.pdf", "./a.pdf", "src/a.py", "C:/a.pdf",
    ] {
        valid.path = path.into();
        assert!(valid.validate().is_err(), "{path}");
    }
    valid.path = "papers/论文.pdf".into();
    valid.page = 0;
    assert!(valid.validate().is_err());
    valid.page = 13;
    assert!(valid.validate().is_err());
    valid.page = 4;
    valid.digest = "A".repeat(64);
    assert!(valid.validate().is_err());
    valid.digest = "b".repeat(64);
    valid.shape = AnnotationShape::Highlight { rects: vec![] };
    assert!(valid.validate().is_err());
    valid.shape = AnnotationShape::Highlight {
        rects: vec![AnnotationRect {
            x_ppm: 999_990,
            y_ppm: 10,
            w_ppm: 20,
            h_ppm: 10,
        }],
    };
    assert!(valid.validate().is_err());
    valid.shape = AnnotationShape::Highlight {
        rects: vec![AnnotationRect {
            x_ppm: 10,
            y_ppm: 999_990,
            w_ppm: 10,
            h_ppm: 20,
        }],
    };
    assert!(valid.validate().is_err());
    valid.shape = AnnotationShape::Ink {
        points: vec![AnnotationPoint { x_ppm: 1, y_ppm: 2 }],
    };
    valid.thickness_ppm = 100;
    assert!(valid.validate().is_err());
    valid.thickness_ppm = 2_000;
    valid.validate().unwrap();
    valid.shape = AnnotationShape::Ink {
        points: vec![AnnotationPoint {
            x_ppm: ANNOTATION_PPM + 1,
            y_ppm: 2,
        }],
    };
    assert!(valid.validate().is_err());
    assert!(AnnotationPoint::from_normalized(f32::NAN, 0.2).is_none());
    assert!(AnnotationRect::from_normalized(0.5, 0.5, 0.0, 0.02).is_none());
    let clamped = AnnotationRect::from_normalized(-0.1, 0.9, 1.5, 0.5).unwrap();
    assert_eq!(clamped.x_ppm, 0);
    assert_eq!(clamped.x_ppm + clamped.w_ppm, ANNOTATION_PPM);
}

#[test]
fn create_recolor_delete_undo_redo_and_reopen_preserve_annotations() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("data/workspace.db");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (key, id, restored);
    {
        let db = Database::open(&path).unwrap();
        let initial = db.ensure_project(temp.path()).unwrap();
        key = initial.project_key.clone();
        let (state, created_id, created) = db
            .write_annotation(
                &key,
                initial.registry_revision,
                None,
                AnnotationChange::Create {
                    draft: draft(AnnotationColor::Yellow),
                },
                || Ok(()),
            )
            .unwrap();
        id = created_id;
        assert_eq!(
            created.as_ref().map(|note| note.color),
            Some(AnnotationColor::Yellow)
        );
        let (state, _, pink) = db
            .write_annotation(
                &key,
                state.registry_revision,
                created.as_ref(),
                AnnotationChange::Recolor {
                    id: id.clone(),
                    color: AnnotationColor::Pink,
                },
                || Ok(()),
            )
            .unwrap();
        assert_eq!(
            pink.as_ref().map(|note| note.color),
            Some(AnnotationColor::Pink)
        );

        let (undone_state, undone) = db.undo_with_changes(&key, state.registry_revision).unwrap();
        assert_eq!(
            undone
                .annotations
                .get(&id)
                .and_then(|item| item.as_ref())
                .map(|note| note.color),
            Some(AnnotationColor::Yellow)
        );
        let (redone_state, redone) = db
            .redo_with_changes(&key, undone_state.state.registry_revision)
            .unwrap();
        assert_eq!(
            redone
                .annotations
                .get(&id)
                .and_then(|item| item.as_ref())
                .map(|note| note.color),
            Some(AnnotationColor::Pink)
        );

        let (deleted_state, _, deleted) = db
            .write_annotation(
                &key,
                redone_state.state.registry_revision,
                redone.annotations.get(&id).and_then(|item| item.as_ref()),
                AnnotationChange::Delete { id: id.clone() },
                || Ok(()),
            )
            .unwrap();
        assert!(deleted.is_none());
        assert!(db
            .load_annotations(&key, deleted_state.registry_revision)
            .unwrap()
            .is_empty());
        let (reopen_state, mut changes) = db
            .undo_with_changes(&key, deleted_state.registry_revision)
            .unwrap();
        restored = changes
            .annotations
            .remove(&id)
            .flatten()
            .expect("undo delete restores annotation");
        assert_eq!(
            db.load_annotations(&key, reopen_state.state.registry_revision)
                .unwrap(),
            vec![restored.clone()]
        );
    }
    let reopened = Database::open(&path).unwrap();
    let revision = reopened
        .load_registry(&key)
        .unwrap()
        .state
        .registry_revision;
    assert_eq!(
        reopened.load_annotations(&key, revision).unwrap(),
        vec![restored.clone()]
    );
}

#[test]
fn failed_live_check_rolls_back_rows_revision_and_undo_history() {
    let temp = tempdir().unwrap();
    let db = Database::open(temp.path().join("workspace.db")).unwrap();
    let initial = db.ensure_project(temp.path()).unwrap();
    let key = &initial.project_key;
    let (state, id, _) = db
        .write_annotation(
            key,
            initial.registry_revision,
            None,
            AnnotationChange::Create {
                draft: draft(AnnotationColor::Green),
            },
            || Ok(()),
        )
        .unwrap();
    let undone = db.undo(key, state.registry_revision).unwrap();
    assert!(db
        .write_annotation(
            key,
            undone.registry_revision,
            None,
            AnnotationChange::Create {
                draft: draft(AnnotationColor::Blue),
            },
            || Err(WorkspaceError::Validation("closed".into())),
        )
        .is_err());
    assert!(db
        .load_annotations(key, undone.registry_revision)
        .unwrap()
        .is_empty());
    let redone = db.redo(key, undone.registry_revision).unwrap();
    let notes = db.load_annotations(key, redone.registry_revision).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id, id);
}

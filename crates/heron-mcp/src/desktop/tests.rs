use super::validate::*;

use super::*;

fn valid_id() -> &'static str {
    "00000000-0000-4000-8000-000000000000"
}

fn valid_snapshot(now: u64) -> Value {
    json!({
        "sequence": 1,
        "time": now - 500,
        "acceptsJobs": true,
        "audit": [{
            "seq": 1,
            "time": now - 600,
            "tool": "heron_context",
            "paths": ["theory/note.md"]
        }],
        "request": {
            "id": valid_id(),
            "text": "query",
            "method": "keyword",
            "expires": now + 60_000
        },
        "job": {
            "id": valid_id(),
            "stage": "returned",
            "page": 1,
            "pages": 1,
            "complete": 1,
            "empty": 0,
            "result": { "format": "heron-draft-v1", "changes": [] }
        }
    })
}

#[test]
fn snapshot_validation_rejects_stale_sequence_and_time() {
    let now = 1_000_000;
    let snapshot = valid_snapshot(now);
    validate_snapshot(&snapshot, 0, now).unwrap();
    validate_snapshot(&snapshot, 1, now).unwrap();
    assert!(validate_snapshot(&snapshot, 2, now).is_err());

    let mut future = snapshot.clone();
    future["time"] = json!(now + 1);
    assert!(validate_snapshot(&future, 0, now).is_err());

    let mut too_old = snapshot.clone();
    too_old["time"] = json!(now - SNAPSHOT_AGE_MS - 1);
    assert!(validate_snapshot(&too_old, 0, now).is_err());
}

#[test]
fn snapshot_validation_bounds_requests_jobs_and_audit() {
    let now = 1_000_000;
    let snapshot = valid_snapshot(now);

    let mut wrong_region_method = snapshot.clone();
    wrong_region_method["request"]["method"] = json!("semantic");
    wrong_region_method["request"]["regionId"] = json!("reg_noise");
    assert!(validate_snapshot(&wrong_region_method, 0, now).is_err());

    let mut control_text = snapshot.clone();
    control_text["request"]["regionId"] = json!("reg_noise");
    control_text["request"]["text"] = json!("bad\u{0007}text");
    assert!(validate_snapshot(&control_text, 0, now).is_err());

    let mut missing_result = snapshot.clone();
    missing_result["job"]
        .as_object_mut()
        .unwrap()
        .remove("result");
    assert!(validate_snapshot(&missing_result, 0, now).is_err());

    let mut bad_counts = snapshot.clone();
    bad_counts["job"]["complete"] = json!(2);
    assert!(validate_snapshot(&bad_counts, 0, now).is_err());

    let mut huge_result = snapshot.clone();
    huge_result["job"]["result"] = json!({ "text": "x".repeat(70_000) });
    assert!(validate_snapshot(&huge_result, 0, now).is_err());

    let mut too_many_audit = snapshot.clone();
    let entry = snapshot["audit"][0].clone();
    too_many_audit["audit"] = Value::Array(vec![entry; 65]);
    assert!(validate_snapshot(&too_many_audit, 0, now).is_err());

    let mut direct_requirement = snapshot.clone();
    direct_requirement["request"]
        .as_object_mut()
        .unwrap()
        .remove("id");
    assert!(validate_snapshot(&direct_requirement, 0, now).is_err());
}

#[test]
fn public_rows_accepts_the_limit_and_rejects_excess() {
    let row = DesktopMaterial {
        title: "标题".into(),
        text: "正文".into(),
    };
    let rows = vec![row.clone(); 8];
    assert_eq!(public_rows(&rows).unwrap().len(), 8);
    assert!(public_rows(&vec![row.clone(); 9]).is_err());
    let huge = DesktopMaterial {
        title: row.title,
        text: "x".repeat(8193),
    };
    assert!(public_rows(&[huge]).is_err());
}

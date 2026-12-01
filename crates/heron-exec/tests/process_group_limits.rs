#![cfg(target_os = "linux")]

use std::process::Command;

#[test]
fn setsid_descendant_escapes_a_process_group() {
    let fixture = tempfile::tempdir().unwrap();
    let script = fixture.path().join("probe_setsid.py");
    std::fs::write(&script, include_str!("fixtures/probe_setsid.py")).unwrap();
    let python = std::env::var_os("HERON_TEST_PYTHON").unwrap_or_else(|| "python3".into());
    let output = Command::new(python).arg(script).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

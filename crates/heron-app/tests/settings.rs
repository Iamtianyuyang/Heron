use std::fs;
use std::path::Path;

use heron_app::{python_setting, set_python_interpreter, stored_python_path};
use heron_exec::PythonSource;

fn write_interpreter(path: &Path) {
    fs::write(
        path,
        "#!/bin/sh
",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn persists_and_clears_python_interpreter() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let python = temp.path().join("python.exe");
    write_interpreter(&python);

    assert_eq!(stored_python_path(&data).unwrap(), None);
    set_python_interpreter(&data, Some(&python)).unwrap();
    assert_eq!(
        stored_python_path(&data).unwrap().as_deref(),
        Some(python.as_path())
    );
    let setting = python_setting(&data).unwrap();
    assert_eq!(setting.path.as_deref(), Some(python.as_path()));
    assert_eq!(setting.source, Some(PythonSource::Stored));

    let reopened = data.join("config.json");
    let parsed: serde_json::Value = serde_json::from_slice(&fs::read(&reopened).unwrap()).unwrap();
    assert_eq!(
        parsed.get("python").and_then(|value| value.as_str()),
        Some(python.to_string_lossy().as_ref())
    );

    set_python_interpreter(&data, None).unwrap();
    assert_eq!(stored_python_path(&data).unwrap(), None);
    assert_ne!(
        python_setting(&data).unwrap().source,
        Some(PythonSource::Stored)
    );
}

#[test]
fn preserves_unrelated_config_fields_when_updating_or_clearing() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let config = data.join("config.json");
    fs::write(
        &config,
        r#"{
  "python": "C:/old/python.exe",
  "agent_runtime": "codex",
  "recent_projects": [{"root": "C:/work/a", "name": "a"}],
  "extra": {"nested": [1, 2, 3]}
}"#,
    )
    .unwrap();
    let python = temp.path().join("python.exe");
    write_interpreter(&python);

    set_python_interpreter(&data, Some(&python)).unwrap();
    let after_save: serde_json::Value =
        serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    assert_eq!(
        after_save
            .get("agent_runtime")
            .and_then(|value| value.as_str()),
        Some("codex")
    );
    assert_eq!(
        after_save
            .get("recent_projects")
            .and_then(|value| value.get(0))
            .and_then(|value| value.get("name"))
            .and_then(|value| value.as_str()),
        Some("a")
    );
    assert_eq!(
        after_save
            .get("extra")
            .and_then(|value| value.get("nested"))
            .and_then(|value| value.as_array())
            .map(Vec::len),
        Some(3)
    );

    set_python_interpreter(&data, None).unwrap();
    let after_clear: serde_json::Value =
        serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    assert!(after_clear.get("python").is_none());
    assert_eq!(
        after_clear
            .get("agent_runtime")
            .and_then(|value| value.as_str()),
        Some("codex")
    );
    assert_eq!(
        after_clear
            .get("recent_projects")
            .and_then(|value| value.get(0))
            .and_then(|value| value.get("name"))
            .and_then(|value| value.as_str()),
        Some("a")
    );
    assert_eq!(
        after_clear
            .get("extra")
            .and_then(|value| value.get("nested"))
            .and_then(|value| value.as_array())
            .map(Vec::len),
        Some(3)
    );
}

#[test]
fn rejects_relative_missing_and_directory_paths() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let directory = temp.path().join("folder");
    fs::create_dir_all(&directory).unwrap();

    assert!(set_python_interpreter(&data, Some(Path::new("python"))).is_err());
    assert!(set_python_interpreter(&data, Some(&temp.path().join("missing.exe"))).is_err());
    assert!(set_python_interpreter(&data, Some(&directory)).is_err());
    assert_eq!(stored_python_path(&data).unwrap(), None);
    assert!(!data.join("config.json").exists());
}

#[cfg(unix)]
#[test]
fn unix_requires_executable_and_keeps_symlink_unresolved() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let plain = temp.path().join("python");
    fs::write(&plain, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&plain, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(set_python_interpreter(&data, Some(&plain)).is_err());

    fs::set_permissions(&plain, fs::Permissions::from_mode(0o755)).unwrap();
    let link = temp.path().join("python-link");
    symlink(&plain, &link).unwrap();
    set_python_interpreter(&data, Some(&link)).unwrap();
    assert_eq!(
        stored_python_path(&data).unwrap().as_deref(),
        Some(link.as_path())
    );
    assert_eq!(
        python_setting(&data).unwrap().path.as_deref(),
        Some(link.as_path())
    );
}

#[test]
fn stale_stored_path_remains_stored() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let python = temp.path().join("python.exe");
    write_interpreter(&python);
    set_python_interpreter(&data, Some(&python)).unwrap();
    fs::remove_file(&python).unwrap();

    let setting = python_setting(&data).unwrap();
    assert_eq!(setting.path.as_deref(), Some(python.as_path()));
    assert_eq!(setting.source, Some(PythonSource::Stored));
    assert_eq!(
        stored_python_path(&data).unwrap().as_deref(),
        Some(python.as_path())
    );
}

#[test]
fn corrupt_config_is_backed_up_before_fallback_or_write() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let config = data.join("config.json");
    let corrupt_bytes = b"{not valid json";
    fs::write(&config, corrupt_bytes).unwrap();

    let setting = python_setting(&data).unwrap();
    assert_ne!(setting.source, Some(PythonSource::Stored));
    assert!(!config.exists());
    let backups: Vec<_> = fs::read_dir(&data)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("config.json.corrupt-")
        })
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read(backups[0].path()).unwrap(), corrupt_bytes);

    fs::write(&config, corrupt_bytes).unwrap();
    let python = temp.path().join("python.exe");
    write_interpreter(&python);
    set_python_interpreter(&data, Some(&python)).unwrap();
    let reparsed: serde_json::Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    assert_eq!(
        reparsed.get("python").and_then(|value| value.as_str()),
        Some(python.to_string_lossy().as_ref())
    );
    let backup_contents: Vec<_> = fs::read_dir(&data)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("config.json.corrupt-")
        })
        .map(|entry| fs::read(entry.path()).unwrap())
        .collect();
    assert_eq!(backup_contents.len(), 2);
    assert!(backup_contents
        .iter()
        .all(|contents| contents.as_slice() == corrupt_bytes));
}

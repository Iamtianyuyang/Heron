use std::fs;

use heron_app::settings::{load_ui_settings, save_ui_settings, UiSettings};

#[test]
fn corrupt_config_is_backed_up_before_fallback_or_write() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let config = data.join("config.json");
    let corrupt_bytes = b"{not valid json";
    fs::write(&config, corrupt_bytes).unwrap();

    assert!(load_ui_settings(&data).unwrap().damaged);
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
    save_ui_settings(&data, &UiSettings::default()).unwrap();
    assert!(config.exists());
    assert!(!load_ui_settings(&data).unwrap().damaged);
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

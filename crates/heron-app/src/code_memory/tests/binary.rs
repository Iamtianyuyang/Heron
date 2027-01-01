use super::*;

#[test]
fn discovers_binary_from_override_path_home_and_standard_locations() {
    let directory = tempfile::tempdir().unwrap();
    let name = format!("{BINARY_STEM}{}", std::env::consts::EXE_SUFFIX);
    let override_file = directory.path().join("custom-bin");
    fs::write(&override_file, b"x").unwrap();
    assert_eq!(
        discover_binary_from(Some(override_file.as_os_str()), None, None, None),
        Some(override_file)
    );
    assert_eq!(
        discover_binary_from(
            Some(directory.path().join("missing").as_os_str()),
            None,
            None,
            None
        ),
        None
    );
    let home = directory.path().join("home");
    let local_bin = home.join(".local").join("bin");
    fs::create_dir_all(&local_bin).unwrap();
    let home_bin = local_bin.join(&name);
    fs::write(&home_bin, b"x").unwrap();
    assert_eq!(
        discover_binary_from(None, None, Some(home.as_os_str()), None),
        Some(home_bin)
    );
    let local = directory.path().join("local");
    let installed_dir = local.join("Programs").join(BINARY_STEM);
    fs::create_dir_all(&installed_dir).unwrap();
    let installed = installed_dir.join(&name);
    fs::write(&installed, b"x").unwrap();
    assert_eq!(
        discover_binary_from(None, None, None, Some(local.as_os_str())),
        Some(installed)
    );
    assert_eq!(discover_binary_from(None, None, None, None), None);
}

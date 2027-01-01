use super::*;

fn frame(prefix: &[u8], body: &[u8]) -> Vec<u8> {
    [prefix, body].concat()
}

#[test]
fn failed_frame_initialization_preserves_foreign_files() {
    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    let folder = base.join("channel");
    let folder_id = create_channel_folder(&folder).unwrap();
    let prefix = b"heron-mcp-v1/address/project\n";
    let response = frame(prefix, b".");
    let request = frame(prefix, b"offer");

    let foreign_request = b"foreign request";
    fs::write(folder.join("request"), foreign_request).unwrap();
    assert!(initialize_channel_frames(&folder, folder_id, &response, &request).is_err());
    assert_eq!(fs::read(folder.join("request")).unwrap(), foreign_request);
    assert!(!folder.join("response").exists());
    assert!(folder.exists());

    fs::remove_file(folder.join("request")).unwrap();
    let foreign_response = b"foreign response";
    fs::write(folder.join("response"), foreign_response).unwrap();
    assert!(initialize_channel_frames(&folder, folder_id, &response, &request).is_err());
    assert_eq!(fs::read(folder.join("response")).unwrap(), foreign_response);
    assert!(!folder.join("request").exists());
    assert!(folder.exists());

    fs::write(folder.join("request"), foreign_request).unwrap();
    assert!(initialize_channel_frames(&folder, folder_id, &response, &request).is_err());
    assert_eq!(fs::read(folder.join("request")).unwrap(), foreign_request);
    assert_eq!(fs::read(folder.join("response")).unwrap(), foreign_response);
    assert!(folder.exists());
}

#[test]
fn folder_identity_detects_directory_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    let folder = base.join("channel");
    let original = create_channel_folder(&folder).unwrap();
    assert_eq!(folder_identity(&folder).unwrap(), original);

    let moved = base.join("original-channel");
    fs::rename(&folder, &moved).unwrap();
    let replacement = create_channel_folder(&folder).unwrap();
    assert_ne!(replacement, original);
    assert_eq!(folder_identity(&folder).unwrap(), replacement);
    assert_eq!(folder_identity(&moved).unwrap(), original);
}

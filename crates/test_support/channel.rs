use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use heron_mcp::crypto::channel_id;
use serde_json::Value;

pub fn channel_folder(receipt: &Value) -> PathBuf {
    let peer = &receipt["peer"];
    let address = channel_id(
        "heron-channel-v1",
        peer["project"].as_str().unwrap(),
        peer["session"].as_str().unwrap(),
        peer["fingerprint"].as_str().unwrap(),
        receipt["exchange"].as_str().unwrap(),
    );
    std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("heron-mcp-v1-{address}"))
}

pub fn wait_folder_removed(folder: &Path) {
    for _ in 0..300 {
        if !folder.try_exists().unwrap() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("channel folder was not cleaned up: {}", folder.display());
}

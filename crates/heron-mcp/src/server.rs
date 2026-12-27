use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use crate::channel::ChannelManager;
use crate::identity::SigningIdentity;
use crate::store::SnapshotStore;

pub struct Server {
    store: SnapshotStore,
    identity: SigningIdentity,
    channel: Arc<ChannelManager>,
}

impl Server {
    pub fn new(root: PathBuf, data_dir: &Path, allow_write: bool) -> Result<Self, String> {
        let store = SnapshotStore::new(root.clone(), data_dir, allow_write)
            .map_err(|_| "Cannot open the existing Heron SQLite data directory.".to_string())?;
        let identity = SigningIdentity::load(&root).map_err(|_| {
            "Cannot start Heron MCP. Check the runtime and signing key settings.".to_string()
        })?;
        let channel = Arc::new(ChannelManager::new(
            root,
            identity.project().to_string(),
            identity.session().to_string(),
        ));
        channel.start_background();
        Ok(Self {
            store,
            identity,
            channel,
        })
    }

    pub fn store(&self) -> &SnapshotStore {
        &self.store
    }

    pub fn identity(&self) -> &SigningIdentity {
        &self.identity
    }

    pub fn channel(&self) -> &ChannelManager {
        &self.channel
    }

    pub fn record_tool(
        &self,
        name: &str,
        arguments: &serde_json::Map<String, Value>,
        result: &Value,
    ) {
        if matches!(name, "heron_identity" | "heron_pair_desktop") {
            return;
        }
        let mut paths = Vec::new();
        if let Some(file) = arguments.get("file").and_then(Value::as_str) {
            paths.push(file.to_string());
        }
        if let Some(document) = result
            .get("card")
            .and_then(|card| card.get("document"))
            .and_then(Value::as_str)
        {
            paths.push(document.to_string());
        }
        if let Some(paper) = result.get("paper").and_then(Value::as_str) {
            paths.push(paper.to_string());
        }
        for key in ["sources", "changes", "cards", "hits"] {
            collect_paths(result.get(key), &["file", "path", "document"], &mut paths);
        }
        if name == "heron_take_task" {
            if let Some(selection) = result.get("selection") {
                for item in crate::channel::selection_audit_items(selection) {
                    for field in ["document", "path"] {
                        if let Some(path) = item[field].as_str() {
                            paths.push(path.to_owned());
                        }
                    }
                }
            }
        }
        if let Some(items) = result.get("items").and_then(Value::as_array) {
            for item in items {
                for field in ["document", "path"] {
                    if let Some(path) = item.get(field).and_then(Value::as_str) {
                        paths.push(path.to_string());
                    }
                }
            }
        }
        self.channel.record(name, &paths);
    }
}

fn collect_paths(value: Option<&Value>, fields: &[&str], output: &mut Vec<String>) {
    let Some(items) = value.and_then(Value::as_array) else {
        return;
    };
    for item in items {
        for field in fields {
            if let Some(path) = item.get(*field).and_then(Value::as_str) {
                output.push(path.to_string());
            }
        }
    }
}

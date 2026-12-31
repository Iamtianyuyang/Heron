//! Managed tool-skin library: the selected builtin or custom atlas, the
//! installed custom digest, and the managed copy of every custom upload.
//!
//! A custom atlas is stored under `<data_dir>/tool-skins/<sha256>.png`, so the
//! selection survives the user deleting or moving the source image. The
//! selection itself lives in `config.json` beside the other app preferences.
//! Builtin atlases are decoded once per process and cloned from a cache.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use heron_app::settings;

use super::{decode, decode_import, Pack, BUILTINS, MAX_BYTES};

const MANAGED_DIR: &str = "tool-skins";

pub(in crate::app) struct Library {
    /// Tool slot this library belongs to; its preference key carries the index.
    pub(in crate::app) index: usize,
    pub(in crate::app) key: String,
    pub(in crate::app) pack: Option<Pack>,
    /// Digest of the installed custom atlas; kept when another skin is
    /// selected, so the user can return to it or replace it later.
    pub(in crate::app) custom: Option<String>,
}

static BRASS: LazyLock<Result<Pack, String>> = LazyLock::new(|| decode(BUILTINS[0].2));
static SAGE: LazyLock<Result<Pack, String>> = LazyLock::new(|| decode(BUILTINS[1].2));
static TITANIUM: LazyLock<Result<Pack, String>> = LazyLock::new(|| decode(BUILTINS[2].2));

fn builtin_pack(key: &str) -> Option<Result<Pack, String>> {
    match key {
        "brass" => Some(BRASS.clone()),
        "sage" => Some(SAGE.clone()),
        "titanium" => Some(TITANIUM.clone()),
        _ => None,
    }
}

fn brass_pack() -> Option<Pack> {
    BRASS.clone().ok()
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn custom_path(dir: &Path, digest: &str) -> PathBuf {
    dir.join(MANAGED_DIR).join(format!("{digest}.png"))
}

/// Read a custom image with an explicit 8 MiB + 1 bound, then decode it for
/// the given tool slot (a valid 2x2 atlas or a single transparent icon).
pub(in crate::app) fn read_pack(path: &Path, index: usize) -> Result<(Vec<u8>, Pack), String> {
    let bytes = read_bounded(path)?;
    let pack = decode_import(&bytes, index)?;
    Ok((bytes, pack))
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path)
        .map_err(|error| format!("无法读取皮肤图片 {}: {error}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("无法读取皮肤图片 {}: {error}", path.display()))?;
    if bytes.len() > MAX_BYTES {
        return Err("皮肤图片超过 8 MiB".to_string());
    }
    Ok(bytes)
}

impl Library {
    /// Load the persisted selection. A broken, unknown or unavailable skin
    /// falls back to brass; the stored custom digest is kept only while the
    /// managed file is still readable and decodable.
    pub(in crate::app) fn load(dir: &Path, index: usize) -> Self {
        let (selected, digest) =
            settings::load_tool_style(dir, index).unwrap_or_else(|_| ("brass".to_string(), None));
        let (custom, custom_pack) = match digest {
            Some(digest) if valid_digest(&digest) => {
                match read_pack(&custom_path(dir, &digest), index) {
                    Ok((_, pack)) => (Some(digest), Some(pack)),
                    Err(_) => (None, None),
                }
            }
            _ => (None, None),
        };

        let mut key = "brass".to_string();
        let mut pack = None;
        match selected.as_str() {
            "plain" => key = "plain".to_string(),
            "custom" => match custom_pack {
                Some(custom_pack) => {
                    key = "custom".to_string();
                    pack = Some(custom_pack);
                }
                None => pack = brass_pack(),
            },
            other => match builtin_pack(other) {
                Some(Ok(builtin)) => {
                    key = other.to_string();
                    pack = Some(builtin);
                }
                Some(Err(_)) | None => pack = brass_pack(),
            },
        }

        Self {
            index,
            key,
            pack,
            custom,
        }
    }

    /// Select a skin. The pack is decoded before anything is persisted, and
    /// the in-memory selection changes only after the preference write lands.
    pub(in crate::app) fn choose(&mut self, dir: &Path, key: &str) -> Result<(), String> {
        match key {
            "plain" => {
                settings::save_tool_style(dir, self.index, "plain", self.custom.as_deref())
                    .map_err(|error| error.to_string())?;
                self.key = "plain".to_string();
                self.pack = None;
            }
            "custom" => {
                let digest = self
                    .custom
                    .clone()
                    .ok_or_else(|| "尚未安装自定义皮肤".to_string())?;
                if !valid_digest(&digest) {
                    return Err("自定义皮肤摘要无效".to_string());
                }
                let (_, pack) = read_pack(&custom_path(dir, &digest), self.index)?;
                settings::save_tool_style(dir, self.index, "custom", Some(&digest))
                    .map_err(|error| error.to_string())?;
                self.key = "custom".to_string();
                self.pack = Some(pack);
            }
            other => {
                let Some(result) = builtin_pack(other) else {
                    return Err(format!("未知皮肤：{other}"));
                };
                let pack = result?;
                settings::save_tool_style(dir, self.index, other, self.custom.as_deref())
                    .map_err(|error| error.to_string())?;
                self.key = other.to_string();
                self.pack = Some(pack);
            }
        }
        Ok(())
    }

    /// Store a verified custom atlas in the managed directory and select it.
    ///
    /// The caller decodes first and passes the exact bytes plus the decoded
    /// pack. An existing file with the same digest is reused only when its
    /// contents match; it is never overwritten.
    pub(in crate::app) fn install(
        &mut self,
        dir: &Path,
        bytes: &[u8],
        pack: Pack,
    ) -> Result<(), String> {
        if bytes.is_empty() {
            return Err("皮肤图片为空".to_string());
        }
        if bytes.len() > MAX_BYTES {
            return Err("皮肤图片超过 8 MiB".to_string());
        }
        let digest = heron_store::sha256_hex(bytes);
        let managed = dir.join(MANAGED_DIR);
        fs::create_dir_all(&managed)
            .map_err(|error| format!("无法创建皮肤目录 {}: {error}", managed.display()))?;
        let path = managed.join(format!("{digest}.png"));
        match OpenOptions::new().create_new(true).write(true).open(&path) {
            Ok(mut file) => {
                let write_result = file.write_all(bytes).and_then(|()| file.sync_all());
                if let Err(error) = write_result {
                    let _ = fs::remove_file(&path);
                    return Err(format!("无法保存皮肤图片: {error}"));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if read_bounded(&path)? != bytes {
                    return Err("同名皮肤文件内容不一致".to_string());
                }
            }
            Err(error) => return Err(format!("无法保存皮肤图片: {error}")),
        }
        settings::save_tool_style(dir, self.index, "custom", Some(&digest))
            .map_err(|error| error.to_string())?;
        self.key = "custom".to_string();
        self.pack = Some(pack);
        self.custom = Some(digest);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn atlas(index: usize) -> Vec<u8> {
        BUILTINS[index].2.to_vec()
    }

    fn empty_library() -> Library {
        Library {
            index: 0,
            key: "plain".to_string(),
            pack: None,
            custom: None,
        }
    }

    #[test]
    fn installed_custom_skin_survives_its_source_file() {
        let dir = tempdir().unwrap();
        let source = tempdir().unwrap();
        let bytes = atlas(1);
        let path = source.path().join("atlas.png");
        std::fs::write(&path, &bytes).unwrap();
        let (read, pack) = read_pack(&path, 0).unwrap();

        let mut library = empty_library();
        library.install(dir.path(), &read, pack).unwrap();
        let digest = heron_store::sha256_hex(&bytes);
        assert_eq!(library.key, "custom");
        assert_eq!(library.custom.as_deref(), Some(digest.as_str()));

        std::fs::remove_file(&path).unwrap();
        drop(source);
        assert!(!path.exists());

        let reloaded = Library::load(dir.path(), 0);
        assert_eq!(reloaded.key, "custom");
        assert!(reloaded.pack.is_some());
        assert_eq!(reloaded.custom.as_deref(), Some(digest.as_str()));
    }

    #[test]
    fn choosing_a_builtin_keeps_the_custom_skin_available() {
        let dir = tempdir().unwrap();
        let bytes = atlas(2);
        let pack = decode(&bytes).unwrap();
        let mut library = empty_library();
        library.install(dir.path(), &bytes, pack).unwrap();
        let digest = library.custom.clone().expect("custom installed");

        library.choose(dir.path(), "sage").unwrap();
        assert_eq!(library.key, "sage");
        assert!(library.pack.is_some());
        assert_eq!(library.custom.as_deref(), Some(digest.as_str()));

        let mut reloaded = Library::load(dir.path(), 0);
        assert_eq!(reloaded.key, "sage");
        assert_eq!(reloaded.custom.as_deref(), Some(digest.as_str()));

        reloaded.choose(dir.path(), "custom").unwrap();
        assert_eq!(reloaded.key, "custom");
        assert!(reloaded.pack.is_some());
    }

    #[test]
    fn invalid_custom_digest_falls_back_without_traversing() {
        let dir = tempdir().unwrap();
        let bad = format!("{}{}", "../".repeat(16), "a".repeat(16));
        assert_eq!(bad.len(), 64);
        assert!(!valid_digest(&bad));
        std::fs::write(
            dir.path().join("config.json"),
            format!(r#"{{"toolStyle":"custom","customToolDigest":"{bad}"}}"#),
        )
        .unwrap();

        let library = Library::load(dir.path(), 0);
        assert_eq!(library.key, "brass");
        assert!(library.pack.is_some());
        assert!(library.custom.is_none());
    }

    #[test]
    fn install_never_clobbers_a_mismatched_managed_file() {
        let dir = tempdir().unwrap();
        let bytes = atlas(1);
        let digest = heron_store::sha256_hex(&bytes);
        let managed = dir.path().join(MANAGED_DIR);
        std::fs::create_dir_all(&managed).unwrap();
        let path = managed.join(format!("{digest}.png"));
        std::fs::write(&path, b"not the atlas").unwrap();

        let pack = decode(&bytes).unwrap();
        let mut library = empty_library();
        assert!(library.install(dir.path(), &bytes, pack).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), &b"not the atlas"[..]);
        assert!(library.custom.is_none());
        assert_eq!(
            settings::load_tool_style(dir.path(), 0).unwrap(),
            ("brass".to_string(), None)
        );
    }

    #[test]
    fn each_slot_persists_its_own_skin() {
        let dir = tempdir().unwrap();
        let mut library = Library {
            index: 2,
            key: "plain".to_string(),
            pack: None,
            custom: None,
        };
        library.choose(dir.path(), "sage").unwrap();
        assert_eq!(
            settings::load_tool_style(dir.path(), 2).unwrap(),
            ("sage".to_string(), None)
        );
        assert_eq!(
            settings::load_tool_style(dir.path(), 0).unwrap(),
            ("brass".to_string(), None)
        );
        assert_eq!(Library::load(dir.path(), 2).key, "sage");
        assert_eq!(Library::load(dir.path(), 0).key, "brass");
    }
}

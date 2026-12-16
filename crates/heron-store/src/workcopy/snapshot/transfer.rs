//! Portable, non-executable research records. Opening the exported project does
//! not grant rights or install a history. Only the fixed metadata paths below
//! may be read, by explicit request. Hashes detect damage, not authorship.
use super::{component, describe, err, identity, inventory, publish, scan, sha256_hex, valid_hash};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const ARCHIVE: &str = ".heron-archive";
const RECORDS: &str = "records.json";
const STAMP: &str = "manifest.txt";
const VERSION: &str = "heron-research-v1";
pub const RECORD_LIMIT: usize = 16 * 1024 * 1024;

pub struct Receipt {
    pub records: String,
    pub checksum: String,
    pub changed: bool,
}

fn read_fixed(dir: &Path, name: &str, max: usize) -> Result<String, String> {
    let path = dir.join(name);
    let meta = path.symlink_metadata().map_err(err)?;
    if !meta.is_file() || meta.len() > max as u64 || path.canonicalize().map_err(err)? != path {
        return Err("记录路径无效或数据量过大。".into());
    }
    let mut s = String::new();
    fs::File::open(path)
        .map_err(err)?
        .take(max as u64 + 1)
        .read_to_string(&mut s)
        .map_err(err)?;
    if s.len() as u64 != meta.len() {
        return Err("读取时记录已变化，请重试。".into());
    }
    Ok(s)
}

fn load(root: &Path) -> Result<Option<(String, String, String)>, String> {
    let dir = root.join(ARCHIVE);
    let attr = match dir.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err(e)),
    };
    if !attr.is_dir() || dir.canonicalize().map_err(err)? != dir {
        return Err("研究包目录已被重定向。".into());
    }
    let stamp = read_fixed(&dir, STAMP, 256)?;
    let parts: Vec<_> = stamp.lines().collect();
    if parts.len() != 3 || parts[0] != VERSION || !valid_hash(parts[1]) || !valid_hash(parts[2]) {
        return Err("无法识别研究包清单。".into());
    }
    let records = read_fixed(&dir, RECORDS, RECORD_LIMIT)?;
    let hash = sha256_hex(records.as_bytes());
    if hash != parts[2] {
        return Err("研究记录校验失败，未导入。".into());
    }
    Ok(Some((records, hash, parts[1].into())))
}

pub fn read(root: &Path) -> Result<Option<Receipt>, String> {
    let root = root.canonicalize().map_err(err)?;
    let Some((records, checksum, id)) = load(&root)? else {
        return Ok(None);
    };
    Ok(Some(Receipt {
        records,
        checksum,
        changed: inventory(&root)?.id != id,
    }))
}

/// The live project is read into memory once. The bytes written are precisely
/// those compared against the user's accepted preview, including empty dirs.
pub fn export(
    root: &Path,
    parent: &Path,
    name: &str,
    expected: &str,
    previous: Option<&str>,
    records: String,
) -> Result<PathBuf, String> {
    if !component(name) || name.chars().count() > 80 {
        return Err("请填写 1 到 80 字的有效目录名。".into());
    }
    if !valid_hash(expected) || records.is_empty() || records.len() > RECORD_LIMIT {
        return Err("请重新预览，研究记录不能超过 16 MiB。".into());
    }
    let root = root.canonicalize().map_err(err)?;
    let parent = parent.canonicalize().map_err(err)?;
    if parent.starts_with(&root) || !parent.is_dir() {
        return Err("请在当前项目以外选择输出目录。".into());
    }
    if load(&root)?.as_ref().map(|(_, hash, _)| hash.as_str()) != previous {
        return Err("旧研究记录有变化，请重新预览。".into());
    }
    let mut plan = scan(&root)?;
    if identity(&describe(&plan)?) != expected {
        return Err("预览后项目有变化，未导出。请重新核对。".into());
    }
    let checksum = sha256_hex(records.as_bytes());
    let stamp = format!("{VERSION}\n{expected}\n{checksum}\n");
    plan.dirs.push(PathBuf::from(ARCHIVE));
    plan.files
        .push((Path::new(ARCHIVE).join(RECORDS), records.into_bytes()));
    plan.files
        .push((Path::new(ARCHIVE).join(STAMP), stamp.into_bytes()));
    plan.files
        .sort_by_key(|(p, _)| p == Path::new("project.yaml"));
    publish(parent.join(name), plan)
}

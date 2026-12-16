//! Explicitly selected external originals. A record contains a canonical path
//! and a content digest and is stored only in this local application profile.
use super::*;
const SOURCES: &str = "knowledge-pdf-references";

#[derive(serde::Serialize, specta::Type)]
pub struct Original {
    pub id: String,
    pub digest: String,
    pub path: String,
    pub name: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Reference {
    path: PathBuf,
    digest: String,
}

fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
    {
        return Err("请选择本机 PDF 文件。".into());
    }
    let bytes = read_fixed(path, PDF_LIMIT)?;
    if !bytes.starts_with(b"%PDF-") {
        return Err("不是可读取的 PDF 原文。".into());
    }
    Ok(bytes)
}
pub fn enroll(data: &Path, file: &Path, expected: Option<&str>) -> Result<Original, String> {
    if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("请直接选择原始 PDF。".into());
    }
    let path = file.canonicalize().map_err(err)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("原文文件名无效。")?
        .to_owned();
    let digest = sha256_hex(&bytes(&path)?);
    if expected.is_some_and(|id| id != digest) {
        return Err("所选文件属于其他版本，原引用保持不变。".into());
    }
    let entry = Reference {
        path,
        digest: digest.clone(),
    };
    let token = register(data, SOURCES, serde_json::to_vec(&entry).map_err(err)?)?;
    Ok(Original {
        id: token,
        digest,
        path: display_path(&entry.path),
        name,
    })
}

pub fn read(data: &Path, id: &str, expected: &str) -> Result<Vec<u8>, String> {
    let entry: Reference = serde_json::from_slice(&resolve(data, SOURCES, id)?).map_err(err)?;
    if entry.digest != expected {
        return Err("原文引用与论文版本不同。".into());
    }
    let content = bytes(&entry.path).map_err(|_| "原文不可用，请重新定位同一版本的文件。")?;
    verify_pdf(&content, expected)?;
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_requires_enrollment_and_exact_bytes_even_after_relocation() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("a.pdf");
        fs::write(&path, b"%PDF-1.6 A").unwrap();
        let record = enroll(t.path(), &path, None).unwrap();
        assert!(read(t.path(), "../a.pdf", &record.digest).is_err());
        assert!(read(t.path(), &record.id, "bad").is_err());
        fs::write(&path, b"%PDF-1.6 B").unwrap();
        assert!(read(t.path(), &record.id, &record.digest).is_err());
        assert!(enroll(t.path(), &path, Some(&record.digest)).is_err());
        let new = t.path().join("b.pdf");
        fs::write(&new, b"%PDF-1.6 A").unwrap();
        let record2 = enroll(t.path(), &new, Some(&record.digest)).unwrap();
        assert_ne!(record.id, record2.id);
        assert_eq!(
            read(t.path(), &record2.id, &record.digest).unwrap(),
            b"%PDF-1.6 A"
        );
        assert_eq!(fs::read(path).unwrap(), b"%PDF-1.6 B");
    }
}

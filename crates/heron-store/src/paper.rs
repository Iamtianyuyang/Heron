//! A project attachment is a portable, immutable copy of a library version.
use crate::sha256_hex;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

pub const PDF_LIMIT: usize = 64 * 1024 * 1024;
pub const IMAGE_LIMIT: usize = 20 * 1024 * 1024;

fn local_dir(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = parent.join(name);
    if let Err(e) = fs::create_dir(&dir) {
        if e.kind() != ErrorKind::AlreadyExists {
            return Err(e.to_string());
        }
    }
    if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir())
        || dir.canonicalize().map_err(|e| e.to_string())? != dir
    {
        return Err("附件目录必须是项目内的真实目录。".into());
    }
    Ok(dir)
}

/// A raster attachment has a fixed relative path derived only from the
/// validated bytes. No caller-supplied base name, extension or parent.
pub fn image_destination(
    root: &Path,
    digest: &str,
    bytes: &[u8],
) -> Result<(PathBuf, String), String> {
    if bytes.len() > IMAGE_LIMIT || sha256_hex(bytes) != digest {
        return Err("图片内容已变化或超出 20 MiB 限制。".into());
    }
    let extension = if bytes.len() >= 33
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR")
        && bytes.ends_with(b"IEND\xae\x42\x60\x82")
    {
        "png"
    } else if bytes.len() >= 12
        && bytes.starts_with(b"\xff\xd8\xff")
        && bytes.ends_with(b"\xff\xd9")
    {
        "jpg"
    } else if bytes.len() >= 20
        && bytes.starts_with(b"RIFF")
        && &bytes[8..12] == b"WEBP"
        && matches!(&bytes[12..16], b"VP8 " | b"VP8L" | b"VP8X")
        && u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize == bytes.len() - 8
    {
        "webp"
    } else {
        return Err("仅可保存 PNG、JPEG 或 WebP 图片。".into());
    };
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let theory = local_dir(&root, "theory")?;
    let dir = local_dir(&theory, "media")?;
    let name = format!("figure-{digest}.{extension}");
    Ok((dir.join(&name), format!("theory/media/{name}")))
}

/// The client never chooses an arbitrary output path. The full hash identifies
/// the version, even for two papers with the same title and file name.
pub fn destination(root: &Path, digest: &str, pdf: &[u8]) -> Result<(PathBuf, String), String> {
    if pdf.len() > PDF_LIMIT || !pdf.starts_with(b"%PDF-") || sha256_hex(pdf) != digest {
        return Err("PDF 无效、内容已改变或超出 64 MiB 限制。".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let dir = local_dir(&root, "papers")?;
    let name = format!("paper-{}.pdf", &digest[..16]);
    Ok((dir.join(&name), format!("papers/{name}")))
}

/// Reuse a prior attachment only if all bytes still match. Never replace a
/// different file or follow an existing link.
pub fn exists(path: &Path, digest: &str) -> Result<bool, String> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.to_string()),
        Ok(meta) => meta,
    };
    if meta.is_file() && meta.len() <= PDF_LIMIT as u64 {
        let mut previous = vec![];
        fs::File::open(path)
            .and_then(|f| f.take(PDF_LIMIT as u64 + 1).read_to_end(&mut previous))
            .map_err(|e| e.to_string())?;
        if sha256_hex(&previous) == digest {
            return Ok(true);
        }
    }
    Err("附件目标文件已被占用或修改，未覆盖。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_versions_only_and_no_external_paths() {
        let root = tempfile::tempdir().unwrap();
        let bytes = b"%PDF-1.4\n%%EOF";
        let hash = sha256_hex(bytes);
        assert!(destination(root.path(), "../outside", bytes).is_err());
        assert!(destination(root.path(), &sha256_hex(b"bad"), b"bad").is_err());
        let (path, relative) = destination(root.path(), &hash, bytes).unwrap();
        assert!(relative.starts_with("papers/paper-"));
        assert!(!exists(&path, &hash).unwrap());
        fs::write(&path, bytes).unwrap();
        assert!(exists(&path, &hash).unwrap());
        fs::write(&path, b"external edit").unwrap();
        assert!(exists(&path, &hash).is_err());
        assert_eq!(fs::read(path).unwrap(), b"external edit");
    }

    #[test]
    fn pictures_are_immutable_and_placed_below_theory() {
        let root = tempfile::tempdir().unwrap();
        let bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00IEND\xae\x42\x60\x82";
        let hash = sha256_hex(bytes);
        assert!(image_destination(root.path(), "../../x", bytes).is_err());
        let html = b"<svg onload='alert(1)'/>";
        assert!(image_destination(root.path(), &sha256_hex(html), html).is_err());
        assert!(!root.path().join("theory").exists());
        let (file, path) = image_destination(root.path(), &hash, bytes).unwrap();
        assert_eq!(path, format!("theory/media/figure-{hash}.png"));
        assert!(!exists(&file, &hash).unwrap());
        fs::write(&file, bytes).unwrap();
        assert!(exists(&file, &hash).unwrap());
        fs::write(&file, "altered").unwrap();
        assert!(exists(&file, &hash).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"altered");
    }

    #[test]
    fn verifies_format_before_creating_directories() {
        let root = tempfile::tempdir().unwrap();
        let bytes = b"RIFF\x0c\x00\x00\x00WEBPVP8Xdata";
        let jpg = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x00\xff\xd9";
        for (data, extension) in [(bytes.as_slice(), ".webp"), (jpg.as_slice(), ".jpg")] {
            let truncated = &data[..data.len() - 2];
            assert!(image_destination(root.path(), &sha256_hex(truncated), truncated).is_err());
            let (_, path) = image_destination(root.path(), &sha256_hex(data), data).unwrap();
            assert!(path.ends_with(extension));
        }
    }

    #[test]
    fn a_file_or_link_in_the_figure_path_is_not_a_folder() {
        let bytes = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x00\xff\xd9";
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("theory")).unwrap();
        fs::write(root.path().join("theory/media"), b"keep").unwrap();
        assert!(image_destination(root.path(), &sha256_hex(bytes), bytes).is_err());
        assert_eq!(fs::read(root.path().join("theory/media")).unwrap(), b"keep");
        #[cfg(unix)]
        {
            let other = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(root.path(), other.path().join("theory")).unwrap();
            assert!(image_destination(other.path(), &sha256_hex(bytes), bytes).is_err());
            assert!(!root.path().join("media").exists());
        }
    }

    #[test]
    fn refuses_occupied_parent() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("papers"), b"existing file").unwrap();
        let bytes = b"%PDF-1.4";
        assert!(destination(root.path(), &sha256_hex(bytes), bytes).is_err());
    }
}

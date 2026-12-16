//! The stdio process creates both files. Callers can never supply a path,
//! create a channel from the webview, read a project or write an arbitrary file.
//! The renderer validates the signed handshake and decrypts scoped messages.
use super::{err, folder, read_fixed, valid_id, write_fixed};
use crate::state::display_path;
use heron_store::sha256_hex;
use std::path::Path;

const LIMIT: usize = 192 * 1024;
const INVALID: &str = "请在同一台电脑上重新连接 MCP。";

fn frame(body: &str) -> bool {
    (1..=LIMIT).contains(&body.len())
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=.".contains(&b))
}

pub(crate) fn exchange(
    project: &Path,
    address: &str,
    reply: Option<&str>,
) -> Result<String, String> {
    if !valid_id(address) || reply.is_some_and(|v| !frame(v)) {
        return Err(INVALID.into());
    }
    let dir = std::env::temp_dir()
        .canonicalize()
        .map_err(err)?
        .join(format!("heron-mcp-v1-{address}"));
    exchange_at(&dir, project, address, reply).map_err(|_| INVALID.into())
}

fn exchange_at(
    dir: &Path,
    project: &Path,
    address: &str,
    reply: Option<&str>,
) -> Result<String, String> {
    folder(dir)?;
    if dir.starts_with(project) || project.starts_with(dir) {
        return Err(INVALID.into());
    }
    let digest = sha256_hex(display_path(project).replace('\\', "/").as_bytes());
    let prefix = format!("heron-mcp-v1/{address}/{digest}\n");
    let read = |name: &str| -> Result<String, String> {
        let bytes = read_fixed(&dir.join(name), LIMIT + prefix.len())?;
        let text = std::str::from_utf8(&bytes).map_err(err)?;
        let data = text.strip_prefix(&prefix).ok_or(INVALID)?;
        if !frame(data) {
            return Err(INVALID.into());
        }
        Ok(data.to_owned())
    };
    let request = read("request")?;
    if let Some(value) = reply {
        read("response")?;
        write_fixed(
            &dir.join("response"),
            format!("{prefix}{value}").as_bytes(),
            true,
        )?;
    }
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn relay_requires_the_enrolled_session_and_exact_project() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let dir = root.join("pair");
        let project = root.join("project");
        fs::create_dir(&dir).unwrap();
        fs::create_dir(&project).unwrap();
        let digest = sha256_hex(display_path(&project).replace('\\', "/").as_bytes());
        let address = "f".repeat(64);
        let prefix = format!("heron-mcp-v1/{address}/{digest}\n");
        let relay = |data| exchange_at(&dir, &project, &address, data);
        fs::write(dir.join("request"), format!("{prefix}hello")).unwrap();
        assert!(relay(Some("answer")).is_err());
        assert!(!dir.join("response").exists());
        fs::write(dir.join("response"), "unrelated").unwrap();
        assert!(relay(Some("answer")).is_err());
        assert_eq!(fs::read(dir.join("response")).unwrap(), b"unrelated");
        fs::write(dir.join("response"), format!("{prefix}.")).unwrap();
        assert!(exchange_at(&dir, &root.join("other"), &address, Some("no")).is_err());
        assert!(exchange_at(&dir, &root, &address, None).is_err());
        assert!(exchange(&project, "../dir", None).is_err());
        assert!(exchange(&project, &address, Some("unsafe\n")).is_err());
        assert!(!frame(&"a".repeat(LIMIT + 1)));
        assert_eq!(relay(Some("reply")).unwrap(), "hello");
        assert_eq!(
            fs::read_to_string(dir.join("response")).unwrap(),
            format!("{prefix}reply")
        );
        fs::hard_link(dir.join("response"), dir.join("second")).unwrap();
        assert!(relay(Some("again")).is_err());
        assert_eq!(
            fs::read_to_string(dir.join("response")).unwrap(),
            format!("{prefix}reply")
        );
    }
}

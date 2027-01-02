use super::frames::*;
use super::validate::*;
use super::*;

pub fn verify_receipt(project_root: &Path, input: &str) -> Result<DesktopReceipt, String> {
    verify_receipt_with_key(project_root, input).map(|(receipt, _)| receipt)
}

pub fn inspect_pairing(project_root: &Path, input: &str) -> Result<DesktopPairing, String> {
    let (receipt, spki) = verify_receipt_with_key(project_root, input)?;
    let root = fs::canonicalize(project_root)
        .map_err(|_| "Cannot resolve the project root".to_string())?;
    let address = channel_address(&receipt);
    let (folder, folder_id) = channel_folder(&root, &address)?;
    let prefix = format!("heron-mcp-v1/{address}/{}\n", receipt.peer.project);
    let mut pairing = DesktopPairing {
        folder,
        prefix,
        address,
        receipt,
        spki,
        folder_id,
        offer_expires: 0,
    };
    let offer = pairing.read_offer()?;
    pairing.offer_expires = validate_offer_body(
        &offer,
        &pairing.spki,
        &pairing.receipt,
        &pairing.address,
        now_ms(),
    )?;
    Ok(pairing)
}

pub(super) fn verify_receipt_with_key(
    project_root: &Path,
    input: &str,
) -> Result<(DesktopReceipt, Vec<u8>), String> {
    if input.is_empty() || input.len() > RECEIPT_LIMIT {
        return Err("Invalid MCP pairing receipt".into());
    }
    let receipt: DesktopReceipt =
        serde_json::from_str(input).map_err(|_| "Invalid MCP pairing receipt".to_string())?;
    if receipt.format != "heron-channel-v1"
        || receipt.peer.format != "heron-peer-v1"
        || !is_protocol_id36(&receipt.peer.session)
    {
        return Err("Invalid MCP pairing receipt".into());
    }
    let spki = b64_decode(&receipt.peer.key, 256)
        .map_err(|_| "Invalid MCP pairing receipt".to_string())?;
    validate_spki_point(&spki).map_err(|_| "Invalid MCP pairing receipt".to_string())?;
    if receipt.peer.fingerprint != sha256_hex(&spki) {
        return Err("MCP pairing receipt does not match its signing key".into());
    }
    validate_exchange_point(&receipt.exchange)
        .map_err(|_| "Invalid MCP pairing receipt".to_string())?;
    let root = fs::canonicalize(project_root)
        .map_err(|_| "Cannot resolve the project root".to_string())?;
    let normalized = display_path(&root).replace('\\', "/");
    if receipt.peer.project != sha256_hex(normalized.as_bytes()) {
        return Err("MCP pairing receipt belongs to another project".into());
    }
    let address = channel_address(&receipt);
    if address.len() != 64 {
        return Err("Invalid MCP pairing receipt".into());
    }
    Ok((receipt, spki))
}

pub(super) fn channel_address(receipt: &DesktopReceipt) -> String {
    channel_id(
        "heron-channel-v1",
        &receipt.peer.project,
        &receipt.peer.session,
        &receipt.peer.fingerprint,
        &receipt.exchange,
    )
}

pub(super) fn channel_folder(root: &Path, address: &str) -> Result<(PathBuf, FileId), String> {
    let temp = fs::canonicalize(std::env::temp_dir())
        .map_err(|_| "Cannot resolve the temporary directory".to_string())?;
    let folder = temp.join(format!("heron-mcp-v1-{address}"));
    let canonical = fs::canonicalize(&folder).map_err(|_| STALE_CHANNEL.to_string())?;
    if canonical != folder || canonical.starts_with(root) || root.starts_with(&canonical) {
        return Err(STALE_CHANNEL.into());
    }
    let metadata = fs::symlink_metadata(&folder).map_err(|_| STALE_CHANNEL.to_string())?;
    if !metadata.is_dir() || is_link_or_reparse(&metadata) {
        return Err(STALE_CHANNEL.into());
    }
    let folder_id = folder_identity(&folder).map_err(|_| STALE_CHANNEL.to_string())?;
    Ok((canonical, folder_id))
}

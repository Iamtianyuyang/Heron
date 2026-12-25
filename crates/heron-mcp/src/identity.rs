use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::{json, Value};

use crate::crypto::{
    b64_encode, display_path, now_ms, pkcs8_from_pem, random_uuid_v4, sha256_hex, spki_from_point,
};

pub struct SigningIdentity {
    peer: Value,
    key_pair: EcdsaKeyPair,
    rng: SystemRandom,
    project: String,
    session: String,
}

impl SigningIdentity {
    pub fn load(root: &Path) -> Result<Self, String> {
        let root =
            fs::canonicalize(root).map_err(|_| "Cannot resolve the project root".to_string())?;
        let normalized = display_path(&root).replace('\\', "/");
        let project = sha256_hex(normalized.as_bytes());
        let session = random_uuid_v4()?;
        let rng = SystemRandom::new();
        let (key_pair, persistent) = load_signing_key(&root, &rng)?;
        let point = key_pair.public_key().as_ref();
        let spki = spki_from_point(point);
        let key = b64_encode(&spki);
        let fingerprint = sha256_hex(&spki);
        let peer = json!({
            "format": "heron-peer-v1",
            "key": key,
            "fingerprint": fingerprint,
            "session": session,
            "project": project,
            "persistent": persistent
        });
        Ok(Self {
            peer,
            key_pair,
            rng,
            project,
            session,
        })
    }

    pub fn peer(&self) -> Value {
        self.peer.clone()
    }

    pub fn project(&self) -> &str {
        &self.project
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    pub fn seal(&self, packet: Value, challenge: &str) -> Result<Value, String> {
        let packet_json = serde_json::to_string(&packet)
            .map_err(|_| "Cannot encode the review packet".to_string())?;
        let project = serde_json::to_string(&self.project).unwrap_or_default();
        let session = serde_json::to_string(&self.session).unwrap_or_default();
        let challenge_json = serde_json::to_string(challenge).unwrap_or_default();
        let payload = format!(
            "{{\"project\":{project},\"session\":{session},\"challenge\":{challenge_json},\"issued\":{},\"packet\":{packet_json}}}",
            now_ms()
        );
        let signature = self
            .key_pair
            .sign(&self.rng, payload.as_bytes())
            .map_err(|_| "Cannot sign the review packet".to_string())?;
        Ok(json!({
            "format": "heron-signed-v1",
            "payload": payload,
            "signature": b64_encode(signature.as_ref())
        }))
    }
}

fn load_signing_key(root: &Path, rng: &SystemRandom) -> Result<(EcdsaKeyPair, bool), String> {
    let Some(path) = std::env::var_os("HERON_MCP_SIGNING_KEY") else {
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, rng)
            .map_err(|_| "Cannot generate a signing key".to_string())?;
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), rng)
            .map_err(|_| "Cannot load the generated signing key".to_string())?;
        return Ok((pair, false));
    };
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("Signing key path must be absolute".into());
    }
    let metadata =
        fs::symlink_metadata(&path).map_err(|_| "Cannot open the signing key file".to_string())?;
    if !metadata.is_file() || metadata.len() > 8192 || !owner_permissions_ok(&metadata) {
        return Err("Signing key file is not a private regular file".into());
    }
    let mut file =
        fs::File::open(&path).map_err(|_| "Cannot open the signing key file".to_string())?;
    if heron_exec::file_link_count(&file) != Some(1) {
        return Err("Signing key file must not be hard linked".into());
    }
    let canonical =
        fs::canonicalize(&path).map_err(|_| "Cannot resolve the signing key file".to_string())?;
    if canonical.starts_with(root) {
        return Err("Signing key must stay outside the project".into());
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read the signing key file".to_string())?;
    if bytes.len() > 8192 {
        return Err("Signing key file is too large".into());
    }
    let pkcs8 = pkcs8_from_pem(&bytes)?;
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pkcs8, rng)
        .map_err(|_| "Signing key is not an unencrypted P-256 PKCS#8 key".to_string())?;
    Ok((pair, true))
}

#[cfg(unix)]
fn owner_permissions_ok(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    metadata.mode() & 0o077 == 0
}

#[cfg(not(unix))]
fn owner_permissions_ok(_metadata: &fs::Metadata) -> bool {
    true
}

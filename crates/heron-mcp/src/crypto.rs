use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::digest::{digest, SHA256};
use ring::hkdf::{KeyType, Salt, HKDF_SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{
    EcdsaKeyPair, UnparsedPublicKey as SignaturePublicKey, ECDSA_P256_SHA256_FIXED,
    ECDSA_P256_SHA256_FIXED_SIGNING,
};

pub const CHANNEL_LIMIT: usize = 192 * 1024;

type Field = [u64; 4];

const FIELD_ZERO: Field = [0, 0, 0, 0];
const FIELD_ONE: Field = [1, 0, 0, 0];
const FIELD_P: Field = [
    0xFFFF_FFFF_FFFF_FFFF,
    0x0000_0000_FFFF_FFFF,
    0,
    0xFFFF_FFFF_0000_0001,
];
const FIELD_P_MINUS_TWO: Field = [
    0xFFFF_FFFF_FFFF_FFFD,
    0x0000_0000_FFFF_FFFF,
    0,
    0xFFFF_FFFF_0000_0001,
];
const ORDER_N: Field = [
    0xF3B9_CAC2_FC63_2551,
    0xBCE6_FAAD_A717_9E84,
    0xFFFF_FFFF_FFFF_FFFF,
    0xFFFF_FFFF_0000_0000,
];
const CURVE_B: Field = [
    0x3BCE_3C3E_27D2_604B,
    0x651D_06B0_CC53_B0F6,
    0xB3EB_BD55_7698_86BC,
    0x5AC6_35D8_AA3A_93E7,
];
const BASE_X: Field = [
    0xF4A1_3945_D898_C296,
    0x7703_7D81_2DEB_33A0,
    0xF8BC_E6E5_63A4_40F2,
    0x6B17_D1F2_E12C_4247,
];
const BASE_Y: Field = [
    0xCBB6_4068_37BF_51F5,
    0x2BCE_3357_6B31_5ECE,
    0x8EE7_EB4A_7C0F_9E16,
    0x4FE3_42E2_FE1A_7F9B,
];

const SPKI_P256_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Request,
    Response,
}

impl Direction {
    fn label(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Response => "response",
        }
    }
}

pub fn b64_encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub fn b64_decode(value: &str, max_chars: usize) -> Result<Vec<u8>, String> {
    if value.is_empty()
        || value.len() > max_chars
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
    {
        return Err("Invalid base64 value".into());
    }
    STANDARD
        .decode(value)
        .map_err(|_| "Invalid base64 value".into())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in digest(&SHA256, bytes).as_ref() {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub fn display_path(path: &std::path::Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
    }
}

pub fn random_uuid_v4() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Cannot generate a random identifier".to_string())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    ))
}

pub fn is_uuid_format(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

pub fn is_legacy_job_id(value: &str) -> bool {
    value.len() == 36
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f' | b'-'))
}

pub fn spki_from_point(point: &[u8]) -> Vec<u8> {
    let mut spki = Vec::with_capacity(SPKI_P256_PREFIX.len() + point.len());
    spki.extend_from_slice(&SPKI_P256_PREFIX);
    spki.extend_from_slice(point);
    spki
}

pub fn point_from_spki(spki: &[u8]) -> Option<&[u8]> {
    let point = spki.strip_prefix(&SPKI_P256_PREFIX)?;
    (point.len() == 65 && point[0] == 0x04).then_some(point)
}

pub fn verify_p256_fixed(public_point: &[u8], message: &[u8], signature: &[u8]) -> bool {
    if public_point.len() != 65 || signature.len() != 64 {
        return false;
    }
    SignaturePublicKey::new(&ECDSA_P256_SHA256_FIXED, public_point)
        .verify(message, signature)
        .is_ok()
}

pub fn verify_spki_fixed(spki: &[u8], message: &[u8], signature: &[u8]) -> bool {
    point_from_spki(spki).is_some_and(|point| verify_p256_fixed(point, message, signature))
}

pub fn validate_exchange_point(value: &str) -> Result<(), String> {
    let bytes = b64_decode(value, 128)?;
    point_from_uncompressed(&bytes).map(|_| ())
}

pub fn validate_spki_point(spki: &[u8]) -> Result<(), String> {
    let point = point_from_spki(spki).ok_or_else(|| "Invalid P-256 public key".to_string())?;
    point_from_uncompressed(point).map(|_| ())
}

pub fn generate_p256_pkcs8_pem() -> Result<String, String> {
    let pkcs8 =
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
            .map_err(|_| "Cannot generate a P-256 signing key".to_string())?;
    let encoded = b64_encode(pkcs8.as_ref());
    let mut pem = String::from("-----BEGIN PRIVATE KEY-----\n");
    for chunk in encoded.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        pem.push('\n');
    }
    pem.push_str("-----END PRIVATE KEY-----\n");
    Ok(pem)
}

pub fn channel_id(
    format: &str,
    project: &str,
    session: &str,
    fingerprint: &str,
    exchange: &str,
) -> String {
    let parts = serde_json::json!([format, project, session, fingerprint, exchange]);
    sha256_hex(serde_json::to_string(&parts).unwrap_or_default().as_bytes())
}

pub struct ExchangeKeyPair {
    scalar: Field,
    exchange: String,
}

impl ExchangeKeyPair {
    pub fn generate() -> Result<Self, String> {
        let scalar = random_scalar()?;
        let public = point_to_affine(&scalar_multiply(&base_point(), &scalar))
            .map_err(|_| "Cannot derive an ephemeral channel key".to_string())?;
        let mut uncompressed = Vec::with_capacity(65);
        uncompressed.push(0x04);
        uncompressed.extend_from_slice(&field_to_be(&public.0));
        uncompressed.extend_from_slice(&field_to_be(&public.1));
        Ok(Self {
            scalar,
            exchange: b64_encode(&uncompressed),
        })
    }

    pub fn exchange(&self) -> &str {
        &self.exchange
    }

    pub fn agree(&self, remote_exchange: &str, address: &str) -> Result<ChannelKeys, String> {
        let remote = b64_decode(remote_exchange, 128)?;
        let point = point_from_uncompressed(&remote)?;
        let shared = point_to_affine(&scalar_multiply(&point, &self.scalar))
            .map_err(|_| "Cannot agree on a channel secret".to_string())?;
        let secret = field_to_be(&shared.0);
        ChannelKeys::from_secret(&secret, address)
    }
}

impl Drop for ExchangeKeyPair {
    fn drop(&mut self) {
        self.scalar.fill(0);
    }
}

fn field_compare(left: &Field, right: &Field) -> std::cmp::Ordering {
    for index in (0..4).rev() {
        match left[index].cmp(&right[index]) {
            std::cmp::Ordering::Equal => {}
            ordering => return ordering,
        }
    }
    std::cmp::Ordering::Equal
}

fn field_sub_raw(left: &Field, right: &Field) -> (Field, bool) {
    let mut output = FIELD_ZERO;
    let mut borrow = 0u128;
    for index in 0..4 {
        let lhs = u128::from(left[index]);
        let rhs = u128::from(right[index]) + borrow;
        if lhs >= rhs {
            output[index] = (lhs - rhs) as u64;
            borrow = 0;
        } else {
            output[index] = (lhs + (1u128 << 64) - rhs) as u64;
            borrow = 1;
        }
    }
    (output, borrow != 0)
}

fn field_add_raw(left: &Field, right: &Field) -> (Field, bool) {
    let mut output = FIELD_ZERO;
    let mut carry = 0u128;
    for index in 0..4 {
        let sum = u128::from(left[index]) + u128::from(right[index]) + carry;
        output[index] = sum as u64;
        carry = sum >> 64;
    }
    (output, carry != 0)
}

fn field_add(left: &Field, right: &Field) -> Field {
    let (mut output, carry) = field_add_raw(left, right);
    if carry || field_compare(&output, &FIELD_P) != std::cmp::Ordering::Less {
        output = field_sub_raw(&output, &FIELD_P).0;
    }
    output
}

fn field_sub(left: &Field, right: &Field) -> Field {
    let (mut output, borrow) = field_sub_raw(left, right);
    if borrow {
        output = field_add_raw(&output, &FIELD_P).0;
    }
    output
}

fn field_mul(left: &Field, right: &Field) -> Field {
    let mut output = FIELD_ZERO;
    for bit in (0..256).rev() {
        output = field_add(&output, &output);
        if (right[bit / 64] >> (bit % 64)) & 1 == 1 {
            output = field_add(&output, left);
        }
    }
    output
}

fn field_square(value: &Field) -> Field {
    field_mul(value, value)
}

fn field_triple(value: &Field) -> Field {
    let twice = field_add(value, value);
    field_add(&twice, value)
}

fn field_double(value: &Field) -> Field {
    field_add(value, value)
}

fn field_four(value: &Field) -> Field {
    field_double(&field_double(value))
}

fn field_eight(value: &Field) -> Field {
    let four = field_four(value);
    field_double(&four)
}

fn field_inverse(value: &Field) -> Field {
    let mut result = FIELD_ONE;
    let mut base = *value;
    for bit in 0..256 {
        if (FIELD_P_MINUS_TWO[bit / 64] >> (bit % 64)) & 1 == 1 {
            result = field_mul(&result, &base);
        }
        base = field_square(&base);
    }
    result
}

fn field_from_be(bytes: &[u8]) -> Option<Field> {
    if bytes.len() != 32 {
        return None;
    }
    let mut limbs = FIELD_ZERO;
    for (limb, chunk) in limbs.iter_mut().rev().zip(bytes.as_chunks::<8>().0) {
        *limb = u64::from_be_bytes(*chunk);
    }
    (field_compare(&limbs, &FIELD_P) == std::cmp::Ordering::Less).then_some(limbs)
}

fn field_to_be(value: &Field) -> [u8; 32] {
    let mut output = [0u8; 32];
    for (slot, limb) in value.iter().rev().enumerate() {
        let start = slot * 8;
        output[start..start + 8].copy_from_slice(&limb.to_be_bytes());
    }
    output
}

fn random_scalar() -> Result<Field, String> {
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 32];
    loop {
        rng.fill(&mut bytes)
            .map_err(|_| "Cannot generate an ephemeral channel key".to_string())?;
        if let Some(scalar) = field_from_be(&bytes) {
            if !scalar.iter().all(|limb| *limb == 0)
                && field_compare(&scalar, &ORDER_N) == std::cmp::Ordering::Less
            {
                return Ok(scalar);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct JacobianPoint {
    x: Field,
    y: Field,
    z: Field,
}

fn infinity() -> JacobianPoint {
    JacobianPoint {
        x: FIELD_ZERO,
        y: FIELD_ZERO,
        z: FIELD_ZERO,
    }
}

fn base_point() -> JacobianPoint {
    JacobianPoint {
        x: BASE_X,
        y: BASE_Y,
        z: FIELD_ONE,
    }
}

fn point_double(point: &JacobianPoint) -> JacobianPoint {
    if point.z == FIELD_ZERO || point.y == FIELD_ZERO {
        return infinity();
    }
    let z_squared = field_square(&point.z);
    let gamma = field_square(&point.y);
    let beta = field_mul(&point.x, &gamma);
    let alpha = field_triple(&field_mul(
        &field_sub(&point.x, &z_squared),
        &field_add(&point.x, &z_squared),
    ));
    let beta_four = field_four(&beta);
    let x3 = field_sub(&field_square(&alpha), &field_eight(&beta));
    let y_plus_z = field_add(&point.y, &point.z);
    let z3 = field_sub(&field_sub(&field_square(&y_plus_z), &gamma), &z_squared);
    let gamma_squared_eight = field_eight(&field_square(&gamma));
    let y3 = field_sub(
        &field_mul(&alpha, &field_sub(&beta_four, &x3)),
        &gamma_squared_eight,
    );
    JacobianPoint {
        x: x3,
        y: y3,
        z: z3,
    }
}

fn point_add(left: &JacobianPoint, right: &JacobianPoint) -> JacobianPoint {
    if left.z == FIELD_ZERO {
        return *right;
    }
    if right.z == FIELD_ZERO {
        return *left;
    }
    let z1_squared = field_square(&left.z);
    let z2_squared = field_square(&right.z);
    let u1 = field_mul(&left.x, &z2_squared);
    let u2 = field_mul(&right.x, &z1_squared);
    let s1 = field_mul(&left.y, &field_mul(&right.z, &z2_squared));
    let s2 = field_mul(&right.y, &field_mul(&left.z, &z1_squared));
    if u1 == u2 {
        return if s1 == s2 {
            point_double(left)
        } else {
            infinity()
        };
    }
    let h = field_sub(&u2, &u1);
    let r = field_sub(&s2, &s1);
    let h_squared = field_square(&h);
    let h_cubed = field_mul(&h, &h_squared);
    let v = field_mul(&u1, &h_squared);
    let x3 = field_sub(&field_sub(&field_square(&r), &h_cubed), &field_double(&v));
    let y3 = field_sub(
        &field_mul(&r, &field_sub(&v, &x3)),
        &field_mul(&s1, &h_cubed),
    );
    let z3 = field_mul(&field_mul(&left.z, &right.z), &h);
    JacobianPoint {
        x: x3,
        y: y3,
        z: z3,
    }
}

fn scalar_multiply(point: &JacobianPoint, scalar: &Field) -> JacobianPoint {
    let mut output = infinity();
    for bit in (0..256).rev() {
        output = point_double(&output);
        if (scalar[bit / 64] >> (bit % 64)) & 1 == 1 {
            output = point_add(&output, point);
        }
    }
    output
}

fn point_to_affine(point: &JacobianPoint) -> Result<(Field, Field), ()> {
    if point.z == FIELD_ZERO {
        return Err(());
    }
    let inverse = field_inverse(&point.z);
    let inverse_squared = field_square(&inverse);
    let x = field_mul(&point.x, &inverse_squared);
    let y = field_mul(&point.y, &field_mul(&inverse_squared, &inverse));
    Ok((x, y))
}

fn point_from_uncompressed(bytes: &[u8]) -> Result<JacobianPoint, String> {
    if bytes.len() != 65 || bytes[0] != 0x04 {
        return Err("Invalid channel exchange key".into());
    }
    let x =
        field_from_be(&bytes[1..33]).ok_or_else(|| "Invalid channel exchange key".to_string())?;
    let y =
        field_from_be(&bytes[33..65]).ok_or_else(|| "Invalid channel exchange key".to_string())?;
    let x_squared = field_square(&x);
    let left = field_square(&y);
    let right = field_add(
        &field_sub(&field_mul(&x_squared, &x), &field_triple(&x)),
        &CURVE_B,
    );
    if left != right {
        return Err("Invalid channel exchange key".into());
    }
    Ok(JacobianPoint { x, y, z: FIELD_ONE })
}

#[derive(Clone)]
pub struct ChannelKeys {
    address: String,
    request: [u8; 32],
    response: [u8; 32],
}

struct KeyLength(usize);

impl KeyType for KeyLength {
    fn len(&self) -> usize {
        self.0
    }
}

impl ChannelKeys {
    pub fn from_secret(secret: &[u8], address: &str) -> Result<Self, String> {
        let salt = Salt::new(HKDF_SHA256, address.as_bytes());
        let prk = salt.extract(secret);
        let derive = |direction: Direction| -> Result<[u8; 32], String> {
            let info = format!("heron-channel-v1/{}", direction.label());
            let mut key = [0u8; 32];
            prk.expand(&[info.as_bytes()], KeyLength(32))
                .map_err(|_| "Cannot derive a channel key".to_string())?
                .fill(&mut key)
                .map_err(|_| "Cannot derive a channel key".to_string())?;
            Ok(key)
        };
        Ok(Self {
            address: address.to_string(),
            request: derive(Direction::Request)?,
            response: derive(Direction::Response)?,
        })
    }

    fn key(&self, direction: Direction) -> &[u8; 32] {
        match direction {
            Direction::Request => &self.request,
            Direction::Response => &self.response,
        }
    }

    fn aad(&self, direction: Direction) -> String {
        format!("{}/{}", self.address, direction.label())
    }

    pub fn seal(&self, direction: Direction, plaintext: &[u8]) -> Result<String, String> {
        let key = LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, self.key(direction))
                .map_err(|_| "Cannot initialize the channel cipher".to_string())?,
        );
        let mut iv = [0u8; 12];
        SystemRandom::new()
            .fill(&mut iv)
            .map_err(|_| "Cannot generate a channel nonce".to_string())?;
        let mut in_out = plaintext.to_vec();
        let aad = self.aad(direction);
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(iv),
            Aad::from(aad.as_bytes()),
            &mut in_out,
        )
        .map_err(|_| "Cannot encrypt a channel frame".to_string())?;
        let frame = format!("{}.{}", b64_encode(&iv), b64_encode(&in_out));
        if frame.len() > CHANNEL_LIMIT - 256 {
            return Err("Encrypted channel frame is too large".into());
        }
        Ok(frame)
    }

    pub fn open(&self, direction: Direction, frame: &str) -> Result<Vec<u8>, String> {
        if frame.len() > CHANNEL_LIMIT {
            return Err("Encrypted channel frame is too large".into());
        }
        let (iv, ciphertext) = frame
            .split_once('.')
            .filter(|(_, rest)| !rest.contains('.'))
            .ok_or_else(|| "Invalid encrypted channel frame".to_string())?;
        let iv = b64_decode(iv, 16)?;
        if iv.len() != 12 {
            return Err("Invalid channel nonce".into());
        }
        let mut iv_array = [0u8; 12];
        iv_array.copy_from_slice(&iv);
        let mut in_out = b64_decode(ciphertext, CHANNEL_LIMIT)?;
        let key = LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, self.key(direction))
                .map_err(|_| "Cannot initialize the channel cipher".to_string())?,
        );
        let aad = self.aad(direction);
        let plaintext = key
            .open_in_place(
                Nonce::assume_unique_for_key(iv_array),
                Aad::from(aad.as_bytes()),
                &mut in_out,
            )
            .map_err(|_| "Cannot decrypt a channel frame".to_string())?;
        Ok(plaintext.to_vec())
    }
}

pub fn pkcs8_from_pem(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| "Signing key is not UTF-8 PEM".to_string())?;
    let trimmed = text.trim();
    if let Some(body) = pem_body(trimmed, "PRIVATE KEY") {
        let der = b64_decode(&strip_pem_whitespace(body), 16 * 1024)?;
        return Ok(der);
    }
    if let Some(body) = pem_body(trimmed, "EC PRIVATE KEY") {
        let sec1 = b64_decode(&strip_pem_whitespace(body), 16 * 1024)?;
        return wrap_sec1_p256(&sec1);
    }
    Err("Unsupported signing key PEM block".into())
}

fn pem_body<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    let header = format!("-----BEGIN {label}-----");
    let footer = format!("-----END {label}-----");
    let rest = text.strip_prefix(&header)?;
    let body = rest.strip_suffix(&footer)?;
    Some(body)
}

fn strip_pem_whitespace(body: &str) -> String {
    body.chars()
        .filter(|character| !character.is_ascii_whitespace())
        .collect()
}

fn der_element(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() + 6);
    out.push(tag);
    if content.len() < 128 {
        out.push(content.len() as u8);
    } else {
        let length = content.len();
        let bytes = length.to_be_bytes();
        let first = bytes
            .iter()
            .position(|byte| *byte != 0)
            .unwrap_or(bytes.len() - 1);
        let significant = &bytes[first..];
        out.push(0x80 | significant.len() as u8);
        out.extend_from_slice(significant);
    }
    out.extend_from_slice(content);
    out
}

fn wrap_sec1_p256(sec1: &[u8]) -> Result<Vec<u8>, String> {
    let ec_public_key_oid = [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
    let prime256v1_oid = [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
    let mut algorithm = der_element(0x06, &ec_public_key_oid);
    algorithm.extend_from_slice(&der_element(0x06, &prime256v1_oid));
    let algorithm = der_element(0x30, &algorithm);
    let mut content = vec![0x02, 0x01, 0x00];
    content.extend_from_slice(&algorithm);
    content.extend_from_slice(&der_element(0x04, sec1));
    Ok(der_element(0x30, &content))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchange_key_can_be_reused_after_invalid_remote_keys() {
        let server = ExchangeKeyPair::generate().unwrap();
        let client = ExchangeKeyPair::generate().unwrap();
        let address = "test-channel-address";

        let first = server.agree(client.exchange(), address).unwrap();
        let response = first
            .seal(Direction::Response, b"reusable exchange")
            .unwrap();
        let request = first.seal(Direction::Request, b"reusable request").unwrap();

        let repeated = server.agree(client.exchange(), address).unwrap();
        assert_eq!(
            repeated.open(Direction::Response, &response).unwrap(),
            b"reusable exchange"
        );
        let peer = client.agree(server.exchange(), address).unwrap();
        assert_eq!(
            peer.open(Direction::Response, &response).unwrap(),
            b"reusable exchange"
        );
        assert_eq!(
            peer.open(Direction::Request, &request).unwrap(),
            b"reusable request"
        );

        assert!(server.agree("invalid", address).is_err());
        let mut invalid_point = vec![0u8; 65];
        invalid_point[0] = 0x04;
        assert!(server.agree(&b64_encode(&invalid_point), address).is_err());

        let after_failures = server.agree(client.exchange(), address).unwrap();
        assert_eq!(
            after_failures.open(Direction::Response, &response).unwrap(),
            b"reusable exchange"
        );
    }
}

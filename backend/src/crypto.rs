use argon2::{
    password_hash::{
        rand_core::OsRng as PasswordOsRng, PasswordHash, PasswordHasher, PasswordVerifier,
        SaltString,
    },
    Argon2,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

pub const PASSWORD_MIN_CHARS: usize = 8;
pub const PASSWORD_MAX_CHARS: usize = 128;

/// 32 random bytes, base64url (no padding): 43 characters.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// 16 random bytes, base64url (no padding): 22 characters.
pub fn random_nonce() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(data);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    let bytes = sha256_bytes(data);
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn hash_token(token: &str) -> Vec<u8> {
    sha256_bytes(token.as_bytes()).to_vec()
}

/// Constant-time comparison over fixed-size SHA-256 digests, so length
/// differences cannot leak timing information.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ah = sha256_bytes(a.as_bytes());
    let bh = sha256_bytes(b.as_bytes());
    bool::from(ah.ct_eq(&bh))
}

pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut PasswordOsRng);
    let hash = Argon2::default().hash_password(password.as_bytes(), &salt)?;
    Ok(hash.to_string())
}

pub fn verify_password(password: &str, encoded_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(encoded_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn password_policy_error(password: &str, username: Option<&str>) -> Option<&'static str> {
    let length = password.chars().count();
    if length < PASSWORD_MIN_CHARS {
        return Some("password must be at least 8 characters");
    }
    if length > PASSWORD_MAX_CHARS {
        return Some("password must be at most 128 characters");
    }
    if let Some(username) = username {
        if !username.is_empty() && password.eq_ignore_ascii_case(username) {
            return Some("password must not equal the username");
        }
    }
    None
}

pub fn generate_api_token() -> (String, Vec<u8>, String) {
    let raw = format!("tml_{}", random_token());
    let hash = hash_token(&raw);
    let prefix: String = raw.chars().take(12).collect();
    (raw, hash, prefix)
}

/// True for values that are clearly template placeholders; never include the
/// value itself in an error.
pub fn is_template_placeholder(value: &str) -> bool {
    let upper = value.to_ascii_uppercase();
    upper.contains("CHANGE_ME")
        || upper.contains("INSERT_PLACEHOLDER")
        || upper.contains("REPLACE_ME")
        || upper.contains("PLACEHOLDER")
        || upper == "TODO"
}

/// Values that appear in documentation as demo credentials. Production refuses
/// these even when an admin already exists; development may use the operator's
/// local 8-character value. Digests are stored instead of plaintext examples.
pub fn is_demo_password(value: &str) -> bool {
    const DEMO_PASSWORD_SHA256: [&str; 2] = [
        "8776f108e247ab1e2b323042c049c266407c81fbad41bde1e8dfc1bb66fd267e",
        "f9958c530bb8d312ac3087411da4e12ea6f597b0e4a6208ff2701326278a72aa",
    ];
    let digest = sha256_hex(value.as_bytes());
    DEMO_PASSWORD_SHA256.contains(&digest.as_str())
}

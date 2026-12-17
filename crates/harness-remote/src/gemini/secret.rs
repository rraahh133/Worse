//! Random tokens, digests and the checks the OAuth server needs.

use base64::Engine as _;

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// 32 random bytes, base64url.
pub(crate) fn random_token() -> String {
    let mut bytes = [0_u8; 32];
    let _ = getrandom::fill(&mut bytes);
    b64(&bytes)
}

/// base64url(SHA-256(text)); also the PKCE S256 transform.
pub(crate) fn digest(text: &str) -> String {
    b64(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref())
}

pub(super) fn same(a: &str, b: &str) -> bool {
    use subtle::ConstantTimeEq as _;
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

pub(super) fn approval_code() -> String {
    let mut bytes = [0_u8; 4];
    let _ = getrandom::fill(&mut bytes);
    format!("{:08}", u32::from_le_bytes(bytes) % 100_000_000)
}

/// Google's OAuth callback hosts for connected apps:
/// `https://oauth-redirect[-sandbox|-test].googleusercontent.com/{r|a}/<id>`.
pub(crate) fn redirect_ok(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix("https://oauth-redirect") else {
        return false;
    };
    let rest = rest
        .strip_prefix("-sandbox")
        .or_else(|| rest.strip_prefix("-test"))
        .unwrap_or(rest);
    let Some(rest) = rest.strip_prefix(".googleusercontent.com/") else {
        return false;
    };
    let Some(id) = rest.strip_prefix("r/").or_else(|| rest.strip_prefix("a/")) else {
        return false;
    };
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub(super) fn same_resource(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

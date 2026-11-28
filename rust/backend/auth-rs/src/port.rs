//! Rust port of the auth harness: login, register, BCrypt hashes and JWT issuance.
//!
//! The Kotlin facade calls the original `AuthController` with a fake repository, so every
//! observable value here is a recording of the original's behavior. Tokens and salts are random;
//! the facade records only their stable consequences (parsed user id, `$2a$10$` prefix and
//! whether the original's password encoder accepts the hash).

#![forbid(unsafe_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use bcrypt::{Version, hash_with_result, verify as bcrypt_verify};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use serde_json::json;

const WEAK_KEY_MESSAGE: &str = "The specified key byte array is {bits} bits which is not secure enough for any JWT HMAC-SHA algorithm.  The JWT JWA Specification (RFC 7518, Section 3.2) states that keys used with HMAC-SHA algorithms MUST have a size >= 256 bits (the key size must be greater than or equal to the hash output size).  Consider using the Jwts.SIG.HS256.key() builder (or HS384.key() or HS512.key()) to create a key guaranteed to be secure enough for your preferred HMAC-SHA algorithm.  See https://tools.ietf.org/html/rfc7518#section-3.2 for more information.";

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: Option<String>,
    iat: Option<i64>,
    exp: Option<i64>,
}

fn api_error(message: &str) -> String {
    format!("ApiException: {message}")
}

fn npe() -> String {
    "java.lang.NullPointerException: null".to_owned()
}

fn check_secret(secret: &str) -> Result<(), String> {
    let bits = secret.len() * 8;
    if bits < 256 {
        return Err(format!(
            "io.jsonwebtoken.security.WeakKeyException: {}",
            WEAK_KEY_MESSAGE.replace("{bits}", &bits.to_string())
        ));
    }
    Ok(())
}

/// Kotlin's `Char.isWhitespace` on the JVM: Unicode spaces plus U+001C..U+001F, but not U+0085.
fn kotlin_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'..='\u{000D}'
            | '\u{001C}'..='\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'..='\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
    )
}

fn trim(value: &str) -> &str {
    value.trim_matches(kotlin_whitespace)
}

fn valid_phone(phone: &str) -> bool {
    let bytes = phone.as_bytes();
    bytes.len() == 11 && bytes[0] == b'1' && bytes[1..].iter().all(u8::is_ascii_digit)
}

fn password_length(password: &str) -> usize {
    password.encode_utf16().count()
}

fn encode_password(password: &str) -> Result<String, String> {
    hash_with_result(password.as_bytes(), 10)
        .map(|hash| hash.format_for_version(Version::TwoA))
        .map_err(|e| format!("java.lang.IllegalArgumentException: {e}"))
}

fn password_matches(password: &str, hash: &str) -> bool {
    bcrypt_verify(password.as_bytes(), hash).unwrap_or(false)
}

fn validation() -> Validation {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    validation.required_spec_claims.clear();
    validation
}

fn decode_user_id(token: &str, secret: &str) -> Result<Option<i64>, String> {
    check_secret(secret)?;
    let key = DecodingKey::from_secret(secret.as_bytes())
        .map_err(|e| format!("java.lang.IllegalArgumentException: {e}"))?;
    Ok(decode::<Claims>(token, &key, &validation())
        .ok()
        .and_then(|data| data.claims.sub)
        .and_then(|sub| sub.parse::<i64>().ok()))
}

fn generate_token(user_id: i64, secret: &str, expire_days: i64) -> Result<String, String> {
    check_secret(secret)?;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("java.lang.RuntimeException: {e}"))?
        .as_millis();
    let now_ms =
        i64::try_from(now_ms).map_err(|_| "java.lang.RuntimeException: clock".to_owned())?;
    let exp_ms = now_ms.wrapping_add(expire_days.wrapping_mul(86_400_000));
    let claims = Claims {
        sub: Some(user_id.to_string()),
        iat: Some(now_ms / 1000),
        exp: Some(exp_ms / 1000),
    };
    let key = EncodingKey::from_secret(secret.as_bytes())
        .map_err(|e| format!("java.lang.IllegalArgumentException: {e}"))?;
    encode(&Header::new(Algorithm::HS256), &claims, &key)
        .map_err(|e| format!("java.lang.RuntimeException: {e}"))
}

/// Rust-only inputs for the front door: the recorded facade hides the random hash, so the app
/// needs the prepared values directly. Not part of the bridged API.
pub struct PreparedRegistration {
    pub phone: String,
    pub nickname: String,
    pub password_hash: String,
}

/// Rust-only helper for the front door; mirrors the validation and hash step of `register_auth`.
pub fn prepare_registration(
    phone: Option<String>,
    password: Option<String>,
    nickname: Option<String>,
    existing_phones: Vec<String>,
) -> Result<PreparedRegistration, String> {
    let phone = trim(&phone.ok_or_else(npe)?).to_owned();
    let password = password.ok_or_else(npe)?;
    if !valid_phone(&phone) {
        return Err(api_error("手机号格式不正确"));
    }
    if password_length(&password) < 6 {
        return Err(api_error("密码至少 6 位"));
    }
    if existing_phones.iter().any(|known| known == &phone) {
        return Err(api_error("该手机号已注册"));
    }
    let nickname = nickname
        .as_deref()
        .map(trim)
        .filter(|nickname| !nickname.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("用户{phone}").chars().take(12).collect());
    let password_hash = encode_password(&password)?;
    Ok(PreparedRegistration {
        phone,
        nickname,
        password_hash,
    })
}

/// Rust-only helper for the front door; applies Kotlin's `String.trim()` to a phone number.
pub fn normalize_phone_for_app(phone: &str) -> String {
    trim(phone).to_owned()
}

/// Rust-only helper for the front door; mirrors `passwordEncoder.matches` on a database hash.
pub fn matches_password(password: &str, hash: &str) -> bool {
    password_matches(password, hash)
}

/// Rust-only helper for the front door; emits the same HS256 token as `generate_token`.
pub fn issue_token(user_id: i64, secret: &str, expire_days: i64) -> Result<String, String> {
    generate_token(user_id, secret, expire_days)
}

fn auth_result(
    user_id: Option<i64>,
    phone: &str,
    nickname: &str,
    avatar_url: Option<&str>,
    hash: &str,
    password: &str,
) -> String {
    json!({
        "userId": user_id,
        "phone": phone,
        "nickname": nickname,
        "avatarUrl": avatar_url,
        "hashPrefix": hash.chars().take(7).collect::<String>(),
        "hashMatches": password_matches(password, hash),
    })
    .to_string()
}

/// Port of `registerAuth` (`harness/src/main/kotlin/com/aacheck/harness/AuthFacade.kt:72`).
pub fn register_auth(
    phone: Option<String>,
    password: Option<String>,
    nickname: Option<String>,
    existing_phones: Vec<String>,
    secret: String,
    expire_days: i64,
) -> Result<String, String> {
    check_secret(&secret)?;
    let plain_password = password.clone().ok_or_else(npe)?;
    let prepared = prepare_registration(phone, password, nickname, existing_phones)?;
    let token = generate_token(1000, &secret, expire_days)?;
    let user_id = decode_user_id(&token, &secret)?;
    Ok(auth_result(
        user_id,
        &prepared.phone,
        &prepared.nickname,
        None,
        &prepared.password_hash,
        &plain_password,
    ))
}

/// Port of `loginAuth` (`harness/src/main/kotlin/com/aacheck/harness/AuthFacade.kt:90`).
#[expect(
    clippy::too_many_arguments,
    reason = "the recorded facade passes every AuthController dependency explicitly"
)]
pub fn login_auth(
    phone: Option<String>,
    password: Option<String>,
    stored_phone: String,
    stored_password: String,
    stored_user_id: i64,
    stored_nickname: String,
    stored_avatar_url: Option<String>,
    secret: String,
    expire_days: i64,
) -> Result<String, String> {
    check_secret(&secret)?;
    let phone = phone.ok_or_else(npe)?;
    let password = password.ok_or_else(npe)?;
    let hash = encode_password(&stored_password)?;
    if trim(&phone) != stored_phone || !password_matches(&password, &hash) {
        return Err(api_error("手机号或密码错误"));
    }
    let token = generate_token(stored_user_id, &secret, expire_days)?;
    let user_id = decode_user_id(&token, &secret)?;
    Ok(auth_result(
        user_id,
        &stored_phone,
        &stored_nickname,
        stored_avatar_url.as_deref(),
        &hash,
        &password,
    ))
}

/// Port of `generateTokenUserId` (`harness/src/main/kotlin/com/aacheck/harness/AuthFacade.kt:115`).
pub fn generate_token_user_id(
    user_id: i64,
    secret: String,
    expire_days: i64,
) -> Result<Option<i64>, String> {
    let token = generate_token(user_id, &secret, expire_days)?;
    decode_user_id(&token, &secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "change-me-in-production-0123456789abcdef0123456789abcdef";

    #[test]
    fn kotlin_trim_matches_jvm_whitespace() {
        assert_eq!(trim("\u{00a0}13800000001\u{2007}"), "13800000001");
        assert_eq!(trim("\u{0085}13800000001"), "\u{0085}13800000001");
        assert_eq!(trim("\u{001c}abc\u{001f}"), "abc");
    }

    #[test]
    fn password_length_uses_utf16_units() {
        assert_eq!(password_length("😀😀😀"), 6);
        assert_eq!(password_length("一二三四五"), 5);
    }

    #[test]
    fn phone_regex_is_ascii_only() {
        assert!(valid_phone("13800000001"));
        assert!(!valid_phone("１３８０００００００１"));
        assert!(!valid_phone("13800000001\n"));
    }

    #[test]
    fn hash_is_compatible_with_spring_2a() {
        let hash = encode_password("secret1").expect("cost 10 is valid");
        assert!(hash.starts_with("$2a$10$"));
        assert!(password_matches("secret1", &hash));
    }

    #[test]
    fn token_round_trips_and_overflow_is_none() {
        assert_eq!(generate_token_user_id(42, SECRET.into(), 30), Ok(Some(42)));
        assert_eq!(generate_token_user_id(1, SECRET.into(), i64::MAX), Ok(None));
    }
}

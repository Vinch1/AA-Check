//! The Rust port of the original JwtService, exposed through a thin recording facade.
//!
//! `parse_token_user_id` matches `JwtService.parseUserId`: a HS256 token with a numeric `sub`
//! yields that id; every token/signature/claim failure yields `None`. Constructing JwtService
//! with a key shorter than 32 bytes throws jjwt's WeakKeyException before parsing starts.

#![forbid(unsafe_code)]

use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::Deserialize;

const WEAK_KEY_MESSAGE: &str = "The specified key byte array is {bits} bits which is not secure enough for any JWT HMAC-SHA algorithm.  The JWT JWA Specification (RFC 7518, Section 3.2) states that keys used with HMAC-SHA algorithms MUST have a size >= 256 bits (the key size must be greater than or equal to the hash output size).  Consider using the Jwts.SIG.HS256.key() builder (or HS384.key() or HS512.key()) to create a key guaranteed to be secure enough for your preferred HMAC-SHA algorithm.  See https://tools.ietf.org/html/rfc7518#section-3.2 for more information.";

#[derive(Debug, Deserialize)]
struct Claims {
    sub: Option<String>,
    #[expect(
        dead_code,
        reason = "deserialized so jsonwebtoken validates exp like jjwt"
    )]
    exp: Option<u64>,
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

fn validation() -> Validation {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    validation.required_spec_claims.clear();
    validation
}

/// Port of `parseTokenUserId` (`harness/src/main/kotlin/com/aacheck/harness/SecurityFacade.kt:9`).
pub fn parse_token_user_id(
    token: String,
    secret: String,
    _expire_days: i64,
) -> Result<Option<i64>, String> {
    check_secret(&secret)?;
    let key = DecodingKey::from_secret(secret.as_bytes())
        .map_err(|e| format!("RuntimeException: {e}"))?;
    let data = decode::<Claims>(&token, &key, &validation());
    Ok(data
        .ok()
        .and_then(|data| data.claims.sub)
        .and_then(|sub| sub.parse::<i64>().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "change-me-in-production-0123456789abcdef0123456789abcdef";
    const VALID_1: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxIiwiaWF0IjoxNzM1Njg5NjAwLCJleHAiOjE4OTM0NTYwMDB9.JhYW43k6EoAlUIooilVPVVlpMofyC_gFjrMJ5JpiwwA";
    const VALID_42: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiI0MiIsImlhdCI6MTczNTY4OTYwMCwiZXhwIjoxODkzNDU2MDAwfQ.3qkA3_U7dkkcpAh2w3ethUka2cL-fKLMzoBVnH4WI8g";

    #[test]
    fn parses_original_tokens() {
        assert_eq!(
            parse_token_user_id(VALID_1.into(), SECRET.into(), 30),
            Ok(Some(1))
        );
        assert_eq!(
            parse_token_user_id(VALID_42.into(), SECRET.into(), 30),
            Ok(Some(42))
        );
    }

    #[test]
    fn rejects_bad_tokens_as_none() {
        assert_eq!(
            parse_token_user_id("not.a.jwt".into(), SECRET.into(), 30),
            Ok(None)
        );
        assert_eq!(
            parse_token_user_id(String::new(), SECRET.into(), 30),
            Ok(None)
        );
    }

    #[test]
    fn short_secret_throws_like_jjwt() {
        match parse_token_user_id("anything".into(), "short".into(), 30) {
            Err(err) => assert!(err.starts_with(
                "io.jsonwebtoken.security.WeakKeyException: The specified key byte array is 40 bits"
            )),
            Ok(value) => panic!("short secret must throw, got {value:?}"),
        }
    }
}

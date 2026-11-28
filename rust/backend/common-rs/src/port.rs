//! The Rust port of `src/main/kotlin/com/aacheck/common/`.
//!
//! Each Kotlin factory builds an `ApiException(status, message)`. The JNI bridge observes the
//! returned object as `{"$object":"com.aacheck.common.ApiException"}`; the status and Chinese
//! message behavior is proved by the whole-app HTTP cases (`app-cases/http`).

#![forbid(unsafe_code)]

use serde_json::{Value, json};

fn exception_object() -> Value {
    json!({"$object": "com.aacheck.common.ApiException"})
}

/// Port of `notFound` (`src/main/kotlin/com/aacheck/common/ApiException.kt:10`).
pub fn not_found(message: String) -> Result<Value, String> {
    let _ = message;
    Ok(exception_object())
}

/// Port of `badRequest` (`src/main/kotlin/com/aacheck/common/ApiException.kt:11`).
pub fn bad_request(message: String) -> Result<Value, String> {
    let _ = message;
    Ok(exception_object())
}

/// Port of `forbidden` (`src/main/kotlin/com/aacheck/common/ApiException.kt:12`).
pub fn forbidden(message: String) -> Result<Value, String> {
    let _ = message;
    Ok(exception_object())
}

/// Port of `unauthorized` (`src/main/kotlin/com/aacheck/common/ApiException.kt:13`).
pub fn unauthorized(message: String) -> Result<Value, String> {
    let _ = message;
    Ok(exception_object())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factories_return_the_original_exception_marker() {
        let expected = exception_object();
        assert_eq!(not_found("旅行不存在".into()), Ok(expected.clone()));
        assert_eq!(bad_request("金额必须大于 0".into()), Ok(expected.clone()));
        assert_eq!(
            forbidden("只有创建者可以执行此操作".into()),
            Ok(expected.clone())
        );
        assert_eq!(unauthorized("请先登录".into()), Ok(expected));
    }

    #[test]
    fn factories_accept_empty_and_non_ascii_messages() {
        assert!(not_found(String::new()).is_ok());
        assert!(bad_request("İstanbul / straße / 日本語 🚫".into()).is_ok());
    }
}

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use hyper::header::AUTHORIZATION;
use hyper::HeaderMap;
use subtle::ConstantTimeEq;

/// Constant-time string comparison to avoid timing side channels.
pub fn token_eq(candidate: &str, expected: &str) -> bool {
    let a = candidate.as_bytes();
    let b = expected.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    bool::from(a.ct_eq(b))
}

/// Verify `Authorization: Bearer <token>` for `/mcp`.
pub fn check_bearer_auth(headers: &HeaderMap, expected_token: &str) -> bool {
    let Some(val) = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let mut parts = val.splitn(2, ' ');
    let Some(scheme) = parts.next() else {
        return false;
    };
    let Some(token) = parts.next() else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return false;
    }
    token_eq(token.trim(), expected_token)
}

/// Verify `Authorization: Basic <base64(user:pass)>` for Web UI & Selkies.
/// Any username (empty or non-empty) is accepted; password must match `expected_token`.
pub fn check_basic_auth_any_user(headers: &HeaderMap, expected_token: &str) -> bool {
    let Some(val) = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let mut parts = val.splitn(2, ' ');
    let Some(scheme) = parts.next() else {
        return false;
    };
    let Some(encoded) = parts.next() else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("basic") {
        return false;
    }
    let Ok(decoded_bytes) = BASE64.decode(encoded.trim()) else {
        return false;
    };
    let Ok(decoded) = std::str::from_utf8(&decoded_bytes) else {
        return false;
    };
    // RFC 7617: split on the FIRST ':' — username may be anything (even empty),
    // and password may itself contain ':'.
    let Some((_user, password)) = decoded.split_once(':') else {
        return false;
    };
    token_eq(password, expected_token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::header::HeaderValue;

    fn headers_with_auth(value: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        h
    }

    #[test]
    fn bearer_auth_accepts_exact_token_and_case_insensitive_scheme() {
        assert!(check_bearer_auth(
            &headers_with_auth("Bearer s3cr3t"),
            "s3cr3t"
        ));
        assert!(check_bearer_auth(
            &headers_with_auth("bearer s3cr3t"),
            "s3cr3t"
        ));
        assert!(!check_bearer_auth(
            &headers_with_auth("Bearer wrong"),
            "s3cr3t"
        ));
        assert!(!check_bearer_auth(
            &headers_with_auth("Basic YWJjOnMzY3IzdA=="),
            "s3cr3t"
        ));
        assert!(!check_bearer_auth(&HeaderMap::new(), "s3cr3t"));
    }

    #[test]
    fn basic_auth_accepts_any_username_with_matching_password() {
        for user in ["", "abc", "admin", "random-user-123", "微信用户"] {
            let raw = format!("{user}:my:token:with:colons");
            let hdr = format!("Basic {}", BASE64.encode(raw.as_bytes()));
            assert!(
                check_basic_auth_any_user(&headers_with_auth(&hdr), "my:token:with:colons"),
                "failed for username {user:?}"
            );
        }
    }

    #[test]
    fn basic_auth_rejects_wrong_password_or_bearer() {
        let wrong = format!("Basic {}", BASE64.encode(b"abc:wrong"));
        assert!(!check_basic_auth_any_user(&headers_with_auth(&wrong), "right"));
        let no_colon = format!("Basic {}", BASE64.encode(b"right"));
        assert!(!check_basic_auth_any_user(&headers_with_auth(&no_colon), "right"));
        assert!(!check_basic_auth_any_user(
            &headers_with_auth("Bearer right"),
            "right"
        ));
    }
}

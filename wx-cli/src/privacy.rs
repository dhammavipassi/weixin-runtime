//! Optional `--redact` masking for API keys, tokens, URL credential query params,
//! PEM blocks, mainland mobile numbers, emails, and mainland ID numbers.

use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

struct RedactPatterns {
    pem: Regex,
    api_token: Regex,
    bearer: Regex,
    query_secret: Regex,
    email: Regex,
    cn_mobile: Regex,
    cn_id: Regex,
}

fn patterns() -> &'static RedactPatterns {
    static PATS: OnceLock<RedactPatterns> = OnceLock::new();
    PATS.get_or_init(|| RedactPatterns {
        pem: Regex::new(r"(?s)-----BEGIN [A-Z0-9 ]+-----.*?-----END [A-Z0-9 ]+-----").unwrap(),
        api_token: Regex::new(
            r"(?-u:\b)(?:sk-(?:proj-|ant-|live-|test-)?[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{35}|xox[baprs]-[0-9A-Za-z-]{16,})(?-u:\b)",
        )
        .unwrap(),
        bearer: Regex::new(r"(?i)(Bearer\s+)[A-Za-z0-9._~+/=-]{16,}").unwrap(),
        query_secret: Regex::new(
            r"(?i)([?&](?:token|key|api[_-]?key|access[_-]?token|refresh[_-]?token|auth|signature|secret|password)=)[^&\s'\x22<>]+",
        )
        .unwrap(),
        email: Regex::new(
            r"(?-u:\b)([A-Za-z0-9._%+-]{1,64})@([A-Za-z0-9.-]+\.[A-Za-z]{2,})(?-u:\b)",
        )
        .unwrap(),
        cn_mobile: Regex::new(r"(^|[^\d])(1[3-9]\d)\d{4}(\d{4})([^\d]|$)").unwrap(),
        cn_id: Regex::new(r"(^|[^\d])(\d{6})(?:19|20)\d{6}(\d{3}[0-9Xx])([^\d]|$)").unwrap(),
    })
}

/// Mask sensitive credential and personal-identity patterns in free text.
pub fn redact_sensitive_text(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let p = patterns();
    let s = p.pem.replace_all(input, "[REDACTED_PEM]");
    let s = p.api_token.replace_all(&s, "[REDACTED_TOKEN]");
    let s = p.bearer.replace_all(&s, "${1}[REDACTED_TOKEN]");
    let s = p.query_secret.replace_all(&s, "${1}[REDACTED]");
    let s = p.email.replace_all(&s, |caps: &regex::Captures<'_>| {
        let user = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let dom = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let head: String = user.chars().take(1).collect();
        format!("{head}***@{dom}")
    });
    // Two passes handle adjacent numbers separated by a single delimiter.
    let s = p.cn_mobile.replace_all(&s, "${1}${2}****${3}${4}");
    let s = p.cn_mobile.replace_all(&s, "${1}${2}****${3}${4}");
    let s = p.cn_id.replace_all(&s, "${1}${2}********${3}${4}");
    let s = p.cn_id.replace_all(&s, "${1}${2}********${3}${4}");
    s.into_owned()
}

fn is_technical_id_key(key: &str) -> bool {
    matches!(
        key,
        "username"
            | "sender_username"
            | "attachment_id"
            | "local_id"
            | "svr_id"
            | "server_id"
            | "tid"
            | "md5"
            | "data_id"
            | "type_id"
            | "chat_type"
            | "status"
            | "schema"
    )
}

/// Recursively redact sensitive patterns inside user-visible JSON text fields.
pub fn redact_value(val: &mut Value) {
    match val {
        Value::String(s) => {
            *s = redact_sensitive_text(s);
        }
        Value::Array(arr) => {
            for item in arr {
                redact_value(item);
            }
        }
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if is_technical_id_key(k) || matches!(k.as_str(), "time" | "timestamp" | "date") {
                    continue;
                }
                redact_value(v);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_tokens_url_secrets_phones_emails_and_ids() {
        let raw = "我的 key 是 sk-proj-abcdefghijklmnop1234，链接 https://a.com/x?token=secret99&id=1 手机 13812345678 邮箱 alice@example.com 身份证 11010519900307123X";
        let out = redact_sensitive_text(raw);
        assert!(out.contains("[REDACTED_TOKEN]"), "out={out}");
        assert!(!out.contains("sk-proj-abc"));
        assert!(out.contains("?token=[REDACTED]&id=1"), "out={out}");
        assert!(out.contains("138****5678"), "out={out}");
        assert!(out.contains("a***@example.com"), "out={out}");
        assert!(out.contains("110105********123X"), "out={out}");
    }

    #[test]
    fn redacts_pem_and_bearer_token() {
        let raw = "Authorization: Bearer abcdef0123456789abcdef\n-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----";
        let out = redact_sensitive_text(raw);
        assert!(out.contains("Bearer [REDACTED_TOKEN]"), "out={out}");
        assert!(out.contains("[REDACTED_PEM]"), "out={out}");
        assert!(!out.contains("abcdef0123456789abcdef"));
    }

    #[test]
    fn redact_value_preserves_technical_ids() {
        let mut v = json!({
            "username": "wxid_13812345678",
            "content": "联系 13812345678，key sk-1234567890abcdef1234",
            "time": "2026-12-29 15:00"
        });
        redact_value(&mut v);
        assert_eq!(v["username"], "wxid_13812345678");
        assert_eq!(v["time"], "2026-12-29 15:00");
        assert!(v["content"].as_str().unwrap().contains("138****5678"));
        assert!(v["content"].as_str().unwrap().contains("[REDACTED_TOKEN]"));
    }

    #[test]
    fn redacts_cjk_adjacent_secrets_and_consecutive_phone_numbers() {
        let raw = "密钥sk-proj-abcdefghijklmnop1234已发，邮箱alice@example.com，电话13812345678 13987654321";
        let out = redact_sensitive_text(raw);
        assert!(out.contains("密钥[REDACTED_TOKEN]已发"), "out={out}");
        assert!(out.contains("邮箱a***@example.com"), "out={out}");
        assert!(out.contains("138****5678 139****4321"), "out={out}");
    }

    #[test]
    fn negative_control_normal_text_and_idempotent_redaction() {
        let benign = "订单号 1234567890 流水 123456789012 历史编号 11010518900307123X 会议在三楼";
        assert_eq!(redact_sensitive_text(benign), benign);

        let mixed = "手机 13812345678 邮箱 alice@example.com 证件 11010519900307123X";
        let once = redact_sensitive_text(mixed);
        let twice = redact_sensitive_text(&once);
        assert_eq!(once, twice);
        assert!(once.contains("138****5678"));
        assert!(once.contains("a***@example.com"));
        assert!(once.contains("110105********123X"));
    }
}

use hyper::header::{HeaderValue, CACHE_CONTROL, CONTENT_TYPE, HOST};
use hyper::HeaderMap;
use std::path::Path;

const DEFAULT_SKILL_TEMPLATE: &str = include_str!("../../skills/weixin-runtime/SKILL.md");

/// Render the public `/skill` Markdown document.
/// Never requires auth and MUST NEVER leak the configured token.
pub fn render_skill(
    skill_file: &Path,
    headers: &HeaderMap,
    is_tls: bool,
    subfolder: &str,
    forbidden_token: &str,
) -> String {
    let template = std::fs::read_to_string(skill_file)
        .unwrap_or_else(|_| DEFAULT_SKILL_TEMPLATE.to_string());

    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s == "http" || s == "https")
        .unwrap_or_else(|| if is_tls { "https" } else { "http" }.to_string());

    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(HOST))
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim())
        .filter(|s| is_safe_host(s))
        .unwrap_or(if is_tls {
            "localhost:3001"
        } else {
            "localhost:3000"
        });

    let web_url = format!("{scheme}://{host}{subfolder}/");
    let mcp_url = format!("{scheme}://{host}{subfolder}/mcp");

    let mut rendered = template
        .replace("{{WEB_URL}}", &web_url)
        .replace("{{MCP_URL}}", &mcp_url);

    // Defense-in-depth: never accidentally leak the token even if someone customized SKILL.md.
    if !forbidden_token.is_empty() && rendered.contains(forbidden_token) {
        rendered = rendered.replace(forbidden_token, "<REDACTED_TOKEN>");
    }

    rendered
}

pub fn skill_response_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/markdown; charset=utf-8"),
    );
    h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h
}

fn is_safe_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 255
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_skill_replaces_urls_and_never_leaks_token() {
        let mut headers = HeaderMap::new();
        headers.insert(HOST, HeaderValue::from_static("wx.example.com:3001"));
        let token = "super-secret-token-xyz";
        let body = render_skill(
            Path::new("/nonexistent/SKILL.md"),
            &headers,
            true,
            "",
            token,
        );
        assert!(body.contains("https://wx.example.com:3001/mcp"));
        assert!(!body.contains(token));
    }

    #[test]
    fn render_skill_strips_host_injection() {
        let mut headers = HeaderMap::new();
        headers.insert(HOST, HeaderValue::from_static("evil.com/path?x=1"));
        let body = render_skill(
            Path::new("/nonexistent/SKILL.md"),
            &headers,
            false,
            "/sub",
            "tok",
        );
        assert!(body.contains("http://localhost:3000/sub/mcp"));
    }
}

use hyper::header::{HeaderValue, CACHE_CONTROL, CONTENT_TYPE};
use hyper::HeaderMap;
use std::path::Path;

const DEFAULT_SKILL_TEMPLATE: &str = include_str!("../../skills/weixin-runtime/SKILL.md");

/// Render the public `/skill` Markdown document.
/// Uses generic default ports (3000 HTTP / 3001 HTTPS) instead of reflecting
/// machine-local Host headers (such as *.orb.local), requires no auth,
/// and MUST NEVER leak the configured token.
pub fn render_skill(
    skill_file: &Path,
    _headers: &HeaderMap,
    _is_tls: bool,
    subfolder: &str,
    forbidden_token: &str,
) -> String {
    let template = std::fs::read_to_string(skill_file)
        .unwrap_or_else(|_| DEFAULT_SKILL_TEMPLATE.to_string());

    let mut rendered = template.replace("{{SUBFOLDER}}", subfolder);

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

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::header::HOST;

    #[test]
    fn render_skill_uses_generic_ports_and_never_reflects_local_host_or_token() {
        let mut headers = HeaderMap::new();
        headers.insert(HOST, HeaderValue::from_static("weixin-runtime.orb.local"));
        let token = "super-secret-token-xyz";
        let body = render_skill(
            Path::new("/nonexistent/SKILL.md"),
            &headers,
            true,
            "",
            token,
        );
        assert!(body.contains("http://localhost:3000/mcp"));
        assert!(body.contains("3001"));
        assert!(!body.contains("orb.local"));
        assert!(!body.contains(token));
    }

    #[test]
    fn render_skill_applies_subfolder_prefix() {
        let headers = HeaderMap::new();
        let body = render_skill(
            Path::new("/nonexistent/SKILL.md"),
            &headers,
            false,
            "/sub",
            "tok",
        );
        assert!(body.contains("http://localhost:3000/sub/mcp"));
        assert!(body.contains("/sub/skill"));
    }
}

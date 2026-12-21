use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct PelorusClient {
    base_url: String,
    http: reqwest::Client,
}

impl PelorusClient {
    pub fn new(upstream_base_url: String) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .context("Failed to build internal HTTP client for Pelorus")?;
        Ok(Self {
            base_url: upstream_base_url.trim_end_matches('/').to_string(),
            http,
        })
    }

    pub async fn get_desktop(&self) -> Result<Value> {
        self.get_json("/api/pelorus/desktop").await
    }

    pub async fn get_window_tree(&self, id: u64) -> Result<Value> {
        self.get_json(&format!("/api/pelorus/window/{id}/tree")).await
    }

    pub async fn get_window_outline(&self, id: u64) -> Result<Value> {
        self.get_json(&format!("/api/pelorus/window/{id}/outline"))
            .await
    }

    pub async fn window_action(&self, id: u64, verb: &str) -> Result<Value> {
        let verb = verb.trim();
        if verb.is_empty()
            || !verb
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            bail!("Invalid window verb: {verb:?}");
        }
        self.post_json(&format!("/api/pelorus/window/{id}/{verb}"), json!({}))
            .await
    }

    pub async fn get_tools(&self) -> Result<Value> {
        self.get_json("/api/pelorus/tools").await
    }

    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value> {
        let payload = json!({
            "name": name,
            "arguments": arguments,
        });
        self.post_json("/api/pelorus/tool", payload).await
    }

    async fn get_json(&self, path: &str) -> Result<Value> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Pelorus GET {path} failed"))?;
        parse_pelorus_response(path, resp).await
    }

    async fn post_json(&self, path: &str, body: Value) -> Result<Value> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await
            .with_context(|| format!("Pelorus POST {path} failed"))?;
        parse_pelorus_response(path, resp).await
    }
}

async fn parse_pelorus_response(path: &str, resp: reqwest::Response) -> Result<Value> {
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        bail!("Pelorus {path} returned HTTP {}: {}", status.as_u16(), text);
    }
    if text.trim().is_empty() {
        return Ok(json!({ "ok": true }));
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(v) => Ok(v),
        Err(_) => Ok(json!({ "text": text })),
    }
}

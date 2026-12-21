use anyhow::{bail, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;
use tokio::process::Command;

const DEFAULT_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone)]
pub struct WxRunner {
    pub bin: String,
}

#[derive(Debug)]
pub struct WxOutput {
    pub stdout: String,
    pub stderr: String,
}

impl WxRunner {
    pub fn new(bin: String) -> Self {
        Self { bin }
    }

    /// Run `wx` with arguments and return stdout/stderr (or an error with combined diagnostics).
    pub async fn run(&self, args: &[String], timeout_secs: Option<u64>) -> Result<WxOutput> {
        let mut cmd = Command::new(&self.bin);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        let timeout = Duration::from_secs(timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS));
        let output = tokio::time::timeout(timeout, cmd.output())
            .await
            .with_context(|| format!("`{} {}` timed out after {}s", self.bin, args.join(" "), timeout.as_secs()))?
            .with_context(|| format!("Failed to spawn `{}`", self.bin))?;

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if !output.status.success() {
            let detail = if !stderr.is_empty() && !stdout.is_empty() {
                format!("{stderr}\n{stdout}")
            } else if !stderr.is_empty() {
                stderr
            } else if !stdout.is_empty() {
                stdout
            } else {
                format!("exit status {}", output.status)
            };
            bail!("wx failed: {detail}");
        }

        Ok(WxOutput { stdout, stderr })
    }

    /// Run a `wx` subcommand expecting JSON on stdout.
    pub async fn run_json(&self, args: &[String]) -> Result<Value> {
        let out = self.run(args, None).await?;
        if out.stdout.is_empty() {
            return Ok(json!({ "ok": true, "stderr": out.stderr }));
        }
        match serde_json::from_str::<Value>(&out.stdout) {
            Ok(v) => Ok(v),
            Err(_) => Ok(json!({ "output": out.stdout, "stderr": out.stderr })),
        }
    }

    /// Decrypt an image attachment via `wx extract`, returning (metadata_json, base64_data, mime_type).
    pub async fn extract_attachment(
        &self,
        attachment_id: &str,
        save_path: Option<&str>,
    ) -> Result<(Value, String, String)> {
        let temp_path: Option<PathBuf>;
        let target_path = if let Some(path) = save_path.filter(|s| !s.trim().is_empty()) {
            temp_path = None;
            PathBuf::from(path)
        } else {
            let p = std::env::temp_dir().join(format!("wx-attach-{}.bin", uuid::Uuid::new_v4()));
            temp_path = Some(p.clone());
            p
        };

        let args = vec![
            "extract".to_string(),
            attachment_id.to_string(),
            "-o".to_string(),
            target_path.to_string_lossy().to_string(),
            "--overwrite".to_string(),
            "--json".to_string(),
        ];
        if args[1].is_empty() {
            bail!("attachment_id must not be empty");
        }

        let res = self.run_json(&args).await;
        if let Err(err) = res {
            if let Some(p) = temp_path {
                let _ = tokio::fs::remove_file(p).await;
            }
            return Err(err);
        }
        let meta = res?;

        let bytes = tokio::fs::read(&target_path)
            .await
            .with_context(|| format!("Failed to read extracted attachment {}", target_path.display()))?;
        if let Some(p) = temp_path {
            let _ = tokio::fs::remove_file(p).await;
        }

        let format = meta
            .get("format")
            .and_then(|v| v.as_str())
            .unwrap_or("jpeg")
            .to_ascii_lowercase();
        let mime = match format.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "bmp" => "image/bmp",
            "heic" | "heif" | "hevc" => "image/heic",
            _ => "application/octet-stream",
        }
        .to_string();

        let b64 = BASE64.encode(&bytes);
        Ok((meta, b64, mime))
    }
}

use chrono::{Local, TimeZone};
use std::sync::atomic::{AtomicBool, Ordering};

static GLOBAL_REDACT: AtomicBool = AtomicBool::new(false);

pub fn set_global_redact(enabled: bool) {
    GLOBAL_REDACT.store(enabled, Ordering::Relaxed);
}

pub fn is_global_redact() -> bool {
    GLOBAL_REDACT.load(Ordering::Relaxed)
}

pub fn apply_redact(value: &mut serde_json::Value, enabled: bool) {
    if enabled {
        crate::privacy::redact_value(value);
    }
}

/// 输出格式
pub enum Fmt {
    Yaml,
    Json,
}

#[derive(Clone, Copy, Debug)]
pub struct OutputOpts {
    pub json: bool,
    pub with_meta: bool,
    pub debug_source: bool,
}

impl OutputOpts {
    pub fn request_flags(self) -> (bool, bool) {
        (self.with_meta || self.debug_source, self.debug_source)
    }
}

/// 默认 YAML，--json 时输出 JSON
pub fn resolve(json: bool) -> Fmt {
    if json {
        Fmt::Json
    } else {
        Fmt::Yaml
    }
}

pub fn print_value(value: &serde_json::Value, fmt: &Fmt) -> anyhow::Result<()> {
    if is_global_redact() {
        let mut copy = value.clone();
        apply_redact(&mut copy, true);
        return print_value_raw(&copy, fmt);
    }
    print_value_raw(value, fmt)
}

fn print_value_raw(value: &serde_json::Value, fmt: &Fmt) -> anyhow::Result<()> {
    match fmt {
        Fmt::Json => println!("{}", serde_json::to_string_pretty(value)?),
        Fmt::Yaml => print!("{}", serde_yaml::to_string(value)?),
    }
    Ok(())
}

pub fn print_response(data: &serde_json::Value, opts: &OutputOpts) -> anyhow::Result<()> {
    print_value(data, &resolve(opts.json))
}

pub fn emit_warnings(data: &serde_json::Value) {
    for line in warning_lines(data) {
        eprintln!("[wx] 警告：{}", line);
    }
}

pub fn warning_lines(data: &serde_json::Value) -> Vec<String> {
    let mut lines = Vec::new();
    let meta = match data.get("meta") {
        Some(v) if v.is_object() => v,
        _ => return lines,
    };

    let unknown_shards: Vec<String> = meta
        .get("unknown_shards")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    if !unknown_shards.is_empty() {
        lines.push(format!(
            "磁盘上发现 daemon 不认识的分片 {}，结果可能不完整；请在本机 Terminal 运行 {}",
            unknown_shards.join(", "),
            crate::config::RECOMMENDED_KEY_EXTRACT_HINT
        ));
    }

    let status = meta.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if status == "possibly_stale" || status == "possibly_stale_unknown_shards" {
        let session_ts = meta.get("session_last_timestamp").and_then(|v| v.as_i64());
        let chat_ts = meta.get("chat_latest_timestamp").and_then(|v| v.as_i64());
        if let (Some(session_ts), Some(chat_ts)) = (session_ts, chat_ts) {
            let subject = data
                .get("chat")
                .and_then(|v| v.as_str())
                .or_else(|| data.get("username").and_then(|v| v.as_str()))
                .unwrap_or("当前查询");
            lines.push(format!(
                "session.db 显示 '{}' 最新到 {}，但本次扫描只到 {}，结果可能过期或不完整。",
                subject,
                fmt_meta_ts(session_ts),
                fmt_meta_ts(chat_ts),
            ));
        }
    }

    lines
}

pub fn warning_block_text(data: &serde_json::Value) -> Option<String> {
    let lines = warning_lines(data);
    if lines.is_empty() {
        return None;
    }
    Some(
        lines
            .into_iter()
            .map(|line| format!("[wx] 警告：{}", line))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

pub fn warning_block_markdown(data: &serde_json::Value) -> Option<String> {
    let lines = warning_lines(data);
    if lines.is_empty() {
        return None;
    }
    let mut out = String::from("> [!WARNING]\n");
    for line in lines {
        out.push_str("> ");
        out.push_str(&line);
        out.push('\n');
    }
    Some(out)
}

fn fmt_meta_ts(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| ts.to_string())
}

#[cfg(test)]
mod tests {
    use super::apply_redact;
    use serde_json::json;

    #[test]
    fn apply_redact_disabled_is_negative_control() {
        let mut value = json!({"content": "电话 13812345678 token sk-proj-abcdefghijklmnop1234"});
        let original = value.clone();
        apply_redact(&mut value, false);
        assert_eq!(value, original);
    }

    #[test]
    fn apply_redact_enabled_masks_user_visible_text() {
        let mut value = json!({"content": "电话 13812345678 token sk-proj-abcdefghijklmnop1234"});
        apply_redact(&mut value, true);
        let content = value["content"].as_str().unwrap();
        assert!(content.contains("138****5678"));
        assert!(content.contains("[REDACTED_TOKEN]"));
    }
}

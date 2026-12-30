use super::history::{parse_time, parse_time_end};
use super::output::{emit_warnings, warning_block_markdown, warning_block_text, OutputOpts};
use super::transport;
use crate::ipc::Request;
use anyhow::Result;

pub fn cmd_export(
    chat: String,
    since: Option<String>,
    until: Option<String>,
    limit: usize,
    format: String,
    output: Option<String>,
    opts: OutputOpts,
) -> Result<()> {
    let since_ts = since.as_deref().map(parse_time).transpose()?;
    let until_ts = until.as_deref().map(parse_time_end).transpose()?;
    let (with_meta, debug_source) = opts.request_flags();

    let req = Request::History {
        chat,
        limit,
        offset: 0,
        since: since_ts,
        until: until_ts,
        after_ts: None,
        before_ts: None,
        msg_type: None,
        with_meta,
        debug_source,
    };

    let mut resp = transport::send(req)?;
    super::output::apply_redact(&mut resp.data, super::output::is_global_redact());
    emit_warnings(&resp.data);
    let (text, count) = format_export_data(&resp.data, &format)?;

    match output {
        Some(path) => {
            std::fs::write(&path, &text)?;
            println!("已导出 {} 条消息到 {}", count, path);
        }
        None => println!("{}", text),
    }

    Ok(())
}

fn format_export_data(data: &serde_json::Value, format: &str) -> Result<(String, usize)> {
    let messages = data["messages"].as_array().cloned().unwrap_or_default();
    let chat_name = data["chat"].as_str().unwrap_or("").to_string();
    let is_group = data["is_group"].as_bool().unwrap_or(false);
    let count = messages.len();

    let text = match format {
        "json" => serde_json::to_string_pretty(data)?,
        "yaml" => serde_yaml::to_string(data)?,
        "txt" => {
            let group_str = if is_group { "[群]" } else { "" };
            let mut lines = vec![format!(
                "=== {}{} ({} 条) ===\n",
                chat_name, group_str, count
            )];
            if let Some(warn) = warning_block_text(data) {
                lines.push(warn);
                lines.push(String::new());
            }
            for m in &messages {
                let time = m["time"].as_str().unwrap_or("");
                let sender = m["sender"].as_str().unwrap_or("");
                let content = m["content"].as_str().unwrap_or("");
                let sender_str = if !sender.is_empty() {
                    format!("{}: ", sender)
                } else {
                    String::new()
                };
                lines.push(format!("[{}] {}{}", time, sender_str, content));
            }
            lines.join("\n")
        }
        _ => {
            // markdown (default)
            let group_str = if is_group { "（群聊）" } else { "" };
            let mut lines = vec![
                format!("# {}{}", chat_name, group_str),
                format!("\n> 导出 {} 条消息\n", count),
            ];
            if let Some(warn) = warning_block_markdown(data) {
                lines.push(warn);
            }
            for m in &messages {
                let time = m["time"].as_str().unwrap_or("");
                let sender = m["sender"].as_str().unwrap_or("");
                let content = m["content"].as_str().unwrap_or("").replace('\n', "\n> ");
                let sender_md = if !sender.is_empty() {
                    format!("**{}**: ", sender)
                } else {
                    String::new()
                };
                lines.push(format!("### {}\n\n{}{}\n", time, sender_md, content));
            }
            lines.join("\n")
        }
    };

    Ok((text, count))
}

#[cfg(test)]
mod tests {
    use super::format_export_data;
    use crate::cli::output::apply_redact;
    use serde_json::json;

    fn sample_export_payload() -> serde_json::Value {
        json!({
            "chat": "测试会话",
            "is_group": false,
            "messages": [
                {
                    "time": "2026-12-30 10:00",
                    "sender": "Alice",
                    "content": "联系 13812345678 或 alice@example.com"
                }
            ]
        })
    }

    #[test]
    fn export_redacts_markdown_and_txt_when_enabled() {
        let mut data = sample_export_payload();
        apply_redact(&mut data, true);

        let (md, count_md) = format_export_data(&data, "markdown").unwrap();
        assert_eq!(count_md, 1);
        assert!(md.contains("138****5678"));
        assert!(md.contains("a***@example.com"));
        assert!(!md.contains("13812345678"));
        assert!(!md.contains("alice@example.com"));

        let (txt, count_txt) = format_export_data(&data, "txt").unwrap();
        assert_eq!(count_txt, 1);
        assert!(txt.contains("138****5678"));
        assert!(txt.contains("a***@example.com"));
        assert!(!txt.contains("13812345678"));
    }

    #[test]
    fn export_preserves_content_when_redact_disabled() {
        let mut data = sample_export_payload();
        apply_redact(&mut data, false);

        let (md, _) = format_export_data(&data, "markdown").unwrap();
        assert!(md.contains("13812345678"));
        assert!(md.contains("alice@example.com"));

        let (txt, _) = format_export_data(&data, "txt").unwrap();
        assert!(txt.contains("13812345678"));
        assert!(txt.contains("alice@example.com"));
    }
}

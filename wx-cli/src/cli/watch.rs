//! `wx watch` — 轮询 session 变更并打印新消息事件（原子断点持久化 + (mtime_ns, size) WAL 变更签名 + `--redact`）

use super::output::{print_value, OutputOpts};
use super::transport;
use crate::ipc::Request;
use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

fn state_file() -> PathBuf {
    crate::config::cli_dir().join("watch_state.json")
}

fn load_state_from(path: &Path) -> HashMap<String, i64> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return HashMap::new();
    };
    v.get("sessions")
        .and_then(|s| s.as_object())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_i64().map(|t| (k.clone(), t)))
                .collect()
        })
        .unwrap_or_default()
}

/// 原子持久化断点（写临时文件再 rename），避免 Ctrl+C 中断写坏 `watch_state.json`。
fn save_state_to(path: &Path, map: &HashMap<String, i64>) -> Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let payload = serde_json::to_string_pretty(&serde_json::json!({ "sessions": map }))?;
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, &payload)?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        #[cfg(windows)]
        {
            let _ = std::fs::remove_file(path);
            if std::fs::rename(&tmp, path).is_ok() {
                return Ok(());
            }
        }
        let _ = std::fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

fn file_mtime_and_size(p: &Path) -> (u64, u64) {
    let Ok(meta) = std::fs::metadata(p) else {
        return (0, 0);
    };
    let mt = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    (mt, meta.len())
}

/// 取 `session.db` / `-wal` / `-shm` 的 `(max_mtime_ns, total_size_bytes)` 签名。
/// 同时跟踪 mtime 与总字节数，避免同秒多次 WAL append 漏检。
pub(crate) fn session_source_signature_in(session_dir: &Path) -> (u64, u64) {
    let mut max_mt = 0u64;
    let mut total_sz = 0u64;
    for name in ["session.db", "session.db-wal", "session.db-shm"] {
        let (mt, sz) = file_mtime_and_size(&session_dir.join(name));
        if mt > max_mt {
            max_mt = mt;
        }
        total_sz = total_sz.saturating_add(sz);
    }
    (max_mt, total_sz)
}

fn session_source_signature() -> (u64, u64) {
    let Ok(cfg) = crate::config::load_config() else {
        return (0, 0);
    };
    session_source_signature_in(&cfg.db_dir.join("session"))
}

pub fn cmd_watch(interval_ms: u64, limit: usize, opts: OutputOpts) -> Result<()> {
    let interval = Duration::from_millis(interval_ms.max(200));
    let state_path = state_file();
    let mut state = load_state_from(&state_path);
    let mut last_sig = session_source_signature();
    eprintln!(
        "watching session.db(+wal) (poll {}ms). Ctrl+C 退出…",
        interval.as_millis()
    );

    // 首次：若无 state，只同步快照不刷屏
    if state.is_empty() {
        let resp = transport::send(Request::NewMessages {
            state: None,
            limit,
            with_meta: false,
            debug_source: false,
        })?;
        if let Some(obj) = resp.data.get("new_state").and_then(|v| v.as_object()) {
            state = obj
                .iter()
                .filter_map(|(k, v)| v.as_i64().map(|t| (k.clone(), t)))
                .collect();
            let _ = save_state_to(&state_path, &state);
            eprintln!("已建立 baseline（{} 会话），等待新消息…", state.len());
        }
    }

    loop {
        thread::sleep(interval);
        let sig = session_source_signature();
        if sig != (0, 0) && sig == last_sig {
            continue;
        }
        last_sig = sig;

        // 偶发错误（daemon 重启中 / 单次查询失败）不应带崩整个 watch 循环
        let resp = match transport::send(Request::NewMessages {
            state: Some(state.clone()),
            limit,
            with_meta: false,
            debug_source: false,
        }) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("watch 查询失败（继续轮询）: {:#}", e);
                continue;
            }
        };

        if let Some(obj) = resp.data.get("new_state").and_then(|v| v.as_object()) {
            state = obj
                .iter()
                .filter_map(|(k, v)| v.as_i64().map(|t| (k.clone(), t)))
                .collect();
            let _ = save_state_to(&state_path, &state);
        }

        let mut messages = resp
            .data
            .get("messages")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![]));
        super::output::apply_redact(&mut messages, super::output::is_global_redact());
        let n = messages.as_array().map(|a| a.len()).unwrap_or(0);
        if n == 0 {
            continue;
        }

        if opts.json {
            let _ = print_value(&messages, &super::output::resolve(true));
        } else {
            // 逐条打印一行摘要
            if let Some(arr) = messages.as_array() {
                for m in arr {
                    let time = m.get("time").and_then(|v| v.as_str()).unwrap_or("");
                    let chat = m.get("chat").and_then(|v| v.as_str()).unwrap_or("");
                    let sender = m.get("sender").and_then(|v| v.as_str()).unwrap_or("");
                    let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
                    let one_line: String = content.chars().take(80).collect();
                    if sender.is_empty() {
                        println!("{time} [{chat}] {one_line}");
                    } else {
                        println!("{time} [{chat}] {sender}: {one_line}");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wx-watch-test-{}-{}-{}",
            tag,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atomic_state_save_and_load_roundtrip() {
        let dir = temp_test_dir("state");
        let path = dir.join("watch_state.json");
        let mut map = HashMap::new();
        map.insert("wxid_alice".into(), 1735500000);
        map.insert("123@chatroom".into(), 1735500123);

        save_state_to(&path, &map).unwrap();
        assert!(!path
            .with_extension(format!("json.{}.tmp", std::process::id()))
            .exists());
        let loaded = load_state_from(&path);
        assert_eq!(loaded, map);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_signature_detects_size_change() {
        let dir = temp_test_dir("sig");
        let wal = dir.join("session.db-wal");
        std::fs::write(&wal, b"1234").unwrap();
        let s1 = session_source_signature_in(&dir);
        std::fs::write(&wal, b"1234567890").unwrap();
        let s2 = session_source_signature_in(&dir);
        assert_ne!(s1, s2);
        assert!(s2.1 > s1.1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

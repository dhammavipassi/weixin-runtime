/// Linux WeChat 进程内存密钥扫描器
///
/// 通过 /proc/<pid>/maps 枚举内存区域，
/// 通过 /proc/<pid>/mem 读取内存内容，
/// 搜索 x'<64hex><32hex>'（含 4.1+ XOR 混淆）与 salt-adjacent 二进制 SQLCipher 密钥。
use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::{
    collect_db_salts, collect_salt_adjacent_keys, decode_salt_hex, match_key_hexes,
    scan_key_patterns, unique_key_hexes, KeyEntry, MAX_PATTERN_BYTES,
};

const CHUNK_SIZE: usize = 2 * 1024 * 1024;

/// 查找所有 WeChat/Weixin 进程 PID
pub(super) fn find_wechat_pids() -> Vec<u32> {
    let mut pids = Vec::new();
    let Ok(proc_dir) = std::fs::read_dir("/proc") else {
        return pids;
    };
    for entry in proc_dir.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        // 只处理数字目录（PID）
        if !name_str.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let comm_path = format!("/proc/{}/comm", name_str);
        if let Ok(comm) = std::fs::read_to_string(&comm_path) {
            let comm = comm.trim().to_lowercase();
            if comm == "wechat" || comm == "weixin" {
                if let Ok(pid) = name_str.parse::<u32>() {
                    pids.push(pid);
                }
            }
        }
    }
    pids.sort_unstable();
    pids
}

/// 解析 /proc/<pid>/maps 文件，返回可读写的内存区域 (start, end)
fn parse_maps(pid: u32) -> Result<Vec<(u64, u64)>> {
    let maps_path = format!("/proc/{}/maps", pid);
    let content =
        std::fs::read_to_string(&maps_path).with_context(|| format!("读取 {} 失败", maps_path))?;

    let mut regions = Vec::new();
    for line in content.lines() {
        // 格式: start-end perms offset dev inode pathname
        let parts: Vec<&str> = line.splitn(2, ' ').collect();
        if parts.len() < 2 {
            continue;
        }
        let perms = parts[1].trim_start();
        // 只选取 r 和 w 权限的区域
        if !perms.starts_with("rw") {
            continue;
        }
        let addr_parts: Vec<&str> = parts[0].splitn(2, '-').collect();
        if addr_parts.len() != 2 {
            continue;
        }
        if let (Ok(start), Ok(end)) = (
            u64::from_str_radix(addr_parts[0], 16),
            u64::from_str_radix(addr_parts[1], 16),
        ) {
            if end > start {
                regions.push((start, end));
            }
        }
    }
    Ok(regions)
}

pub fn scan_keys(db_dir: &Path) -> Result<Vec<KeyEntry>> {
    let pids = find_wechat_pids();
    if pids.is_empty() {
        bail!("找不到 WeChat 进程，请确认 WeChat 正在运行");
    }
    eprintln!("WeChat PIDs: {:?}", pids);

    let db_salts = collect_db_salts(db_dir);
    eprintln!("找到 {} 个加密数据库", db_salts.len());

    let raw_salts: Vec<[u8; 16]> = db_salts
        .iter()
        .filter_map(|(s, _)| decode_salt_hex(s))
        .collect();

    let mut raw_keys: Vec<(String, String)> = Vec::new();
    let mut adjacent_keys: Vec<String> = Vec::new();
    let mut adjacent_seen: HashSet<String> = HashSet::new();
    let mut opened_any = false;
    let mut last_open_err: Option<anyhow::Error> = None;

    for pid in pids {
        let regions = match parse_maps(pid) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("[wx] 跳过 PID {} (maps): {}", pid, e);
                continue;
            }
        };
        let mem_path = format!("/proc/{}/mem", pid);
        let mut mem_file = match std::fs::File::open(&mem_path) {
            Ok(f) => f,
            Err(e) => {
                last_open_err = Some(anyhow::Error::new(e).context(format!(
                    "打开 {} 失败（检查容器同 UID / ptrace 权限或以 root 运行）",
                    mem_path
                )));
                continue;
            }
        };
        opened_any = true;
        eprintln!("扫描 PID {} ({} 个可读写内存区域)...", pid, regions.len());
        for (start, end) in &regions {
            scan_region(
                &mut mem_file,
                *start,
                *end,
                &raw_salts,
                &mut raw_keys,
                &mut adjacent_keys,
                &mut adjacent_seen,
            );
        }
    }

    if !opened_any {
        if let Some(err) = last_open_err {
            return Err(err);
        }
        bail!("未能打开任何 WeChat 进程内存");
    }

    let mut pure_keys = unique_key_hexes(&raw_keys);
    let mut seen: HashSet<String> = pure_keys.iter().cloned().collect();
    for k in adjacent_keys {
        if seen.insert(k.clone()) {
            pure_keys.push(k);
        }
    }
    eprintln!(
        "找到 {} 个模式候选密钥，{} 个去重候选 key",
        raw_keys.len(),
        pure_keys.len()
    );

    let entries = match_key_hexes(db_dir, &pure_keys, &raw_keys, &db_salts);

    eprintln!(
        "匹配到 {}/{} 个数据库密钥（来自 {} 个候选 key）",
        entries.len(),
        db_salts.len(),
        pure_keys.len()
    );
    Ok(entries)
}

fn scan_region(
    mem: &mut std::fs::File,
    start: u64,
    end: u64,
    raw_salts: &[[u8; 16]],
    results: &mut Vec<(String, String)>,
    adjacent_keys: &mut Vec<String>,
    adjacent_seen: &mut HashSet<String>,
) {
    let total_len = (end - start) as usize;
    let overlap = MAX_PATTERN_BYTES;
    let mut offset = 0usize;

    loop {
        if offset >= total_len {
            break;
        }
        let chunk_size = std::cmp::min(CHUNK_SIZE, total_len - offset);
        let addr = start + offset as u64;

        if mem.seek(SeekFrom::Start(addr)).is_err() {
            break;
        }
        let mut buf = vec![0u8; chunk_size];
        match mem.read(&mut buf) {
            Ok(n) if n > 0 => {
                buf.truncate(n);
                scan_key_patterns(&buf, results);
                collect_salt_adjacent_keys(&buf, raw_salts, adjacent_keys, adjacent_seen);
            }
            _ => {}
        }

        if chunk_size > overlap {
            offset += chunk_size - overlap;
        } else {
            offset += chunk_size;
        }
    }
}

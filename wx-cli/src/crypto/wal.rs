use anyhow::Result;
use std::io::{SeekFrom, Seek, Write};
use std::path::Path;

use super::{decrypt_page, PAGE_SZ};

pub const WAL_HDR_SZ: usize = 32;
pub const WAL_FRAME_HDR: usize = 24;

/// 将 WAL 文件中的变更应用到已解密的数据库文件
///
/// WAL 格式（SQLite 标准，SQLCipher 4 的 WAL 帧也被加密）：
/// - WAL header (32 bytes): magic(4) + format(4) + page_sz(4) + ckpt_seq(4) + salt1(4) + salt2(4) + cksum1(4) + cksum2(4)
/// - 每帧：frame_header(24 bytes) + page_data(PAGE_SZ bytes)
///   - frame_header: pgno(4) + commit_pgcnt(4) + salt1(4) + salt2(4) + cksum1(4) + cksum2(4)
///
/// 重放纪律（2026-12-27 根因修复，实证于真机 WAL）：
/// 1. **pgno=1 的帧页带 salt**（实测帧前 16 字节与主库 salt 完全一致），必须与主库
///    一样走 decrypt_page(pgno=1) 的盐跳过路径。旧实现注释「帧不含 SALT 头」是错的：
///    用整页解密把 page 1 写成垃圾——page 1 正是 sqlite_master 根页，
///    随后 probe_decrypted_db 必然失败，且每次重试重新制造坏页（成块爆发），
///    直到微信 checkpoint 换主库 mtime 走全量解密自愈。这是缓存自检失败的根因。
/// 2. **按提交边界重放**：WAL 里 commit_pgcnt==0 的帧属于未提交事务；SQLite 恢复时
///    只重放到最后一次提交帧。旧实现把未提交的事务页也写进缓存——数据页被写到一半
///    的幻影状态。现只应用「连续活代前缀内最后一个 commit 帧（含）之前」的帧。
/// 3. **首个 salt 不匹配即停止扫描**：活代帧是文件前缀，其后的帧全部属于已被
///    checkpoint 取代的旧代（实测 25 个 WAL 全部为死帧或前缀活帧）。继续往后扫只会
///    增加误配概率，不增加任何正确性。
/// 4. 提交截断：最后一个 commit 帧的 commit_pgcnt 给出提交时刻的库大小（页数），
///    重放后把文件截到该长度——否则 vacuum/截断类事务不会生效。
/// 5. 文件级撕裂容忍：拷贝快照的尾部可能是不完整帧，循环上界天然排除之；
///    跨代撕裂由 salt 过滤兜住，无需解析帧校验和（SQLCipher 帧校验和的输入口径
///    与标准 SQLite 不一致，实证不可复现，故不依赖之）。
pub fn apply_wal(wal_path: &Path, out_path: &Path, enc_key: &[u8; 32]) -> Result<()> {
    if !wal_path.exists() {
        return Ok(());
    }

    let wal_data = std::fs::read(wal_path)?;
    if wal_data.len() <= WAL_HDR_SZ {
        return Ok(());
    }

    // 读取 WAL 头中的 salt1 / salt2
    let s1 = u32::from_be_bytes(wal_data[16..20].try_into().unwrap());
    let s2 = u32::from_be_bytes(wal_data[20..24].try_into().unwrap());

    let frame_size = WAL_FRAME_HDR + PAGE_SZ;
    let frame_area = &wal_data[WAL_HDR_SZ..];

    // 第一遍：扫描连续活代前缀，定位最后一个 commit 帧。
    // frames[i] = (帧在 frame_area 的字节偏移, pgno, commit_pgcnt)
    let mut live: Vec<(usize, u32, u32)> = Vec::new();
    let mut pos = 0usize;
    while pos + frame_size <= frame_area.len() {
        let fh = &frame_area[pos..pos + WAL_FRAME_HDR];
        let pgno = u32::from_be_bytes(fh[0..4].try_into().unwrap());
        let commit_pgcnt = u32::from_be_bytes(fh[4..8].try_into().unwrap());
        let fs1 = u32::from_be_bytes(fh[8..12].try_into().unwrap());
        let fs2 = u32::from_be_bytes(fh[12..16].try_into().unwrap());

        if fs1 != s1 || fs2 != s2 {
            break; // 活代前缀结束；其后全是旧代死帧
        }
        if pgno == 0 {
            pos += frame_size;
            continue; // 未用帧占位，不算断裂
        }
        live.push((pos, pgno, commit_pgcnt));
        pos += frame_size;
    }

    let Some(last_commit_idx) = live.iter().rposition(|(_, _, cc)| *cc != 0) else {
        return Ok(()); // 活代里没有任何已提交事务——无东西可放
    };
    let final_db_pages = live[last_commit_idx].2 as u64;

    // 打开输出文件做随机写
    let mut db_file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(out_path)?;

    for &(fpos, pgno, _) in &live[..=last_commit_idx] {
        if pgno > (1 << 24) {
            eprintln!(
                "[wal] 警告：跳过可疑 WAL 帧 pgno={}（超出 64GB 上界，疑似损坏）",
                pgno
            );
            continue;
        }
        let page_data = &frame_area[fpos + WAL_FRAME_HDR..fpos + frame_size];
        let mut page_buf = page_data.to_vec();
        if page_buf.len() < PAGE_SZ {
            page_buf.resize(PAGE_SZ, 0);
        }

        // pgno=1 的帧页与主库同构（带 salt），走盐跳过解密路径——与 decrypt_page
        // 的 pgno==1 分支语义一致，会写入 SQLite 文件头魔数。
        let dec = decrypt_page(enc_key, &page_buf, pgno)?;
        let file_offset = (pgno as u64 - 1) * PAGE_SZ as u64;
        db_file.seek(SeekFrom::Start(file_offset))?;
        db_file.write_all(&dec)?;
    }

    // 提交截断：库在提交时刻的逻辑大小
    let target_len = final_db_pages * PAGE_SZ as u64;
    if target_len > 0 {
        db_file.set_len(target_len)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::RESERVE_SZ;
    use aes::Aes256;
    use cbc::cipher::{BlockEncryptMut, KeyIvInit};
    use cbc::Encryptor;
    use rusqlite::Connection;

    type Aes256CbcEnc = Encryptor<Aes256>;

    const TEST_KEY: [u8; 32] = [7u8; 32];
    const TEST_SALT: [u8; 16] = [9u8; 16];

    fn aes_cbc_encrypt(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
        assert_eq!(data.len() % 16, 0);
        let mut buf = data.to_vec();
        let len = buf.len();
        let cipher = Aes256CbcEnc::new(key.into(), iv.into());
        let out = cipher
            .encrypt_padded_mut::<cbc::cipher::block_padding::NoPadding>(&mut buf, len)
            .expect("NoPadding exact multiple");
        out.to_vec()
    }

    /// 与 decrypt_page 互逆的加密器（仅测试用）：
    /// 明文页 → SQLCipher 布局（IV 在 reserve 区，页尾 HMAC 区置零——decrypt 不校验 HMAC）。
    /// pgno==1 走盐跳过语义：帧页前 16 字节放 salt（明文），密文从 byte16 开始。
    fn encrypt_frame_page(plain: &[u8], pgno: u32) -> Vec<u8> {
        assert_eq!(plain.len(), PAGE_SZ);
        let iv = [3u8; 16];
        let mut out = vec![0u8; PAGE_SZ];
        let body_len = PAGE_SZ - RESERVE_SZ;
        if pgno == 1 {
            out[..16].copy_from_slice(&TEST_SALT);
            let ct = aes_cbc_encrypt(&TEST_KEY, &iv, &plain[16..body_len]);
            out[16..body_len].copy_from_slice(&ct);
        } else {
            let ct = aes_cbc_encrypt(&TEST_KEY, &iv, &plain[..body_len]);
            out[..body_len].copy_from_slice(&ct);
        }
        out[body_len..body_len + 16].copy_from_slice(&iv);
        out
    }

    struct FrameSpec {
        pgno: u32,
        commit_pgcnt: u32,
        salt_delta: u32, // 0=活代，非0=死帧（salt1+delta）
        plain: [u8; PAGE_SZ],
    }

    fn build_wal(frames: &[FrameSpec]) -> Vec<u8> {
        let s1 = 0xAAAAu32;
        let s2 = 0xBBBBu32;
        let mut wal = Vec::new();
        // header: magic/format/psz/ckpt/salt1/salt2/cksum(占位即可，apply 不校验头部)
        wal.extend_from_slice(&0x377f0682u32.to_be_bytes());
        wal.extend_from_slice(&3007000u32.to_be_bytes());
        wal.extend_from_slice(&(PAGE_SZ as u32).to_be_bytes());
        wal.extend_from_slice(&0u32.to_be_bytes());
        wal.extend_from_slice(&s1.to_be_bytes());
        wal.extend_from_slice(&s2.to_be_bytes());
        wal.extend_from_slice(&0u32.to_be_bytes());
        wal.extend_from_slice(&0u32.to_be_bytes());
        for f in frames {
            wal.extend_from_slice(&f.pgno.to_be_bytes());
            wal.extend_from_slice(&f.commit_pgcnt.to_be_bytes());
            wal.extend_from_slice(&(s1 + f.salt_delta).to_be_bytes());
            wal.extend_from_slice(&s2.to_be_bytes());
            wal.extend_from_slice(&0u32.to_be_bytes());
            wal.extend_from_slice(&0u32.to_be_bytes());
            wal.extend_from_slice(&encrypt_frame_page(&f.plain, f.pgno));
        }
        wal
    }

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "wx-wal-test-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// 造一个合法两页 SQLite 库当缓存基底：page1 模式 A 内容，page2 模式 X。
    fn make_base_db(path: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("CREATE TABLE t(x TEXT); INSERT INTO t VALUES ('base');")
            .unwrap();
    }

    fn page_bytes(path: &Path, pgno: u32) -> Vec<u8> {
        use std::io::Read;
        let mut f = std::fs::File::open(path).unwrap();
        f.seek(SeekFrom::Start((pgno as u64 - 1) * PAGE_SZ as u64))
            .unwrap();
        let mut buf = vec![0u8; PAGE_SZ];
        let n = f.read(&mut buf).unwrap();
        buf.truncate(n.max(0));
        buf.resize(PAGE_SZ, 0);
        buf
    }

    #[test]
    fn page1_frame_roundtrips_through_salt_skip_semantics() {
        // 正向实证语义：pgno=1 帧页带 salt，解密必须还原 SQLite 文件头与页内容。
        // 这是 2026-12-27 根因修复的核心命题（旧实现整页解密 → page1 垃圾 → probe 必败）。
        let dir = tmpdir("p1round");
        let db = dir.join("c.db");
        make_base_db(&db);

        let mut new_p1 = [0u8; PAGE_SZ];
        new_p1[..16].copy_from_slice(crate::crypto::SQLITE_HDR);
        new_p1[100..108].copy_from_slice(b"P1MARKER");
        let frames = vec![FrameSpec {
            pgno: 1,
            commit_pgcnt: 2,
            salt_delta: 0,
            plain: new_p1,
        }];
        let wal_path = dir.join("c.db-wal");
        std::fs::write(&wal_path, build_wal(&frames)).unwrap();

        apply_wal(&wal_path, &db, &TEST_KEY).unwrap();

        let got = page_bytes(&db, 1);
        assert_eq!(&got[..16], crate::crypto::SQLITE_HDR, "page1 魔数必须在");
        assert_eq!(&got[100..108], b"P1MARKER", "page1 明文内容必须按盐跳过语义还原");
        assert_ne!(&got[100..108], &[0u8; 8][..], "整页解密（旧错误路径）写出的不会是明文标记");
    }

    #[test]
    fn uncommitted_tail_frames_are_not_replayed() {
        // 提交边界：最后一帧 commit_pgcnt==0（未提交事务）→ 该事务的页绝不写入。
        let dir = tmpdir("commitbound");
        let db = dir.join("c.db");
        make_base_db(&db);

        let mut p2_committed = [0u8; PAGE_SZ];
        p2_committed[50..58].copy_from_slice(b"COMMITED");
        let mut p2_uncommitted = [0u8; PAGE_SZ];
        p2_uncommitted[50..58].copy_from_slice(b"UNCOMITD");

        let frames = vec![
            FrameSpec { pgno: 2, commit_pgcnt: 2, salt_delta: 0, plain: p2_committed }, // 已提交
            FrameSpec { pgno: 2, commit_pgcnt: 0, salt_delta: 0, plain: p2_uncommitted }, // 未提交覆盖同页
        ];
        let wal_path = dir.join("c.db-wal");
        std::fs::write(&wal_path, build_wal(&frames)).unwrap();

        apply_wal(&wal_path, &db, &TEST_KEY).unwrap();

        let got = page_bytes(&db, 2);
        assert_eq!(&got[50..58], b"COMMITED", "未提交事务帧不得覆盖已提交内容");
    }

    #[test]
    fn no_commit_frame_means_noop() {
        let dir = tmpdir("nocommit");
        let db = dir.join("c.db");
        make_base_db(&db);
        let before = std::fs::read(&db).unwrap();

        let mut p2 = [0u8; PAGE_SZ];
        p2[50..58].copy_from_slice(b"UNCOMITD");
        let frames = vec![FrameSpec { pgno: 2, commit_pgcnt: 0, salt_delta: 0, plain: p2 }];
        let wal_path = dir.join("c.db-wal");
        std::fs::write(&wal_path, build_wal(&frames)).unwrap();

        apply_wal(&wal_path, &db, &TEST_KEY).unwrap();
        assert_eq!(std::fs::read(&db).unwrap(), before, "无提交帧时整库必须零改动");
    }

    #[test]
    fn dead_generation_frames_stop_scan() {
        // 死帧前缀终止：活代只有第 1 帧，其后 salt 不匹配的死帧即便内容诱人也不应用。
        let dir = tmpdir("deadgen");
        let db = dir.join("c.db");
        make_base_db(&db);

        let mut p2_live = [0u8; PAGE_SZ];
        p2_live[50..58].copy_from_slice(b"LIVEOK!\0");
        let mut p2_dead = [0u8; PAGE_SZ];
        p2_dead[50..58].copy_from_slice(b"DEADOLD\0");

        let frames = vec![
            FrameSpec { pgno: 2, commit_pgcnt: 2, salt_delta: 0, plain: p2_live },
            FrameSpec { pgno: 2, commit_pgcnt: 2, salt_delta: 1, plain: p2_dead }, // 旧代死帧
        ];
        let wal_path = dir.join("c.db-wal");
        std::fs::write(&wal_path, build_wal(&frames)).unwrap();

        apply_wal(&wal_path, &db, &TEST_KEY).unwrap();

        let got = page_bytes(&db, 2);
        assert_eq!(&got[50..58], b"LIVEOK!\0", "死帧不得覆盖活帧");
    }

    #[test]
    fn commit_truncates_db_to_committed_size() {
        // 提交截断：commit_pgcnt=1 时文件必须截到一页。
        let dir = tmpdir("trunc");
        let db = dir.join("c.db");
        make_base_db(&db);
        assert!(std::fs::metadata(&db).unwrap().len() >= 2 * PAGE_SZ as u64);

        let mut new_p1 = [0u8; PAGE_SZ];
        new_p1[..16].copy_from_slice(crate::crypto::SQLITE_HDR);
        let frames = vec![FrameSpec { pgno: 1, commit_pgcnt: 1, salt_delta: 0, plain: new_p1 }];
        let wal_path = dir.join("c.db-wal");
        std::fs::write(&wal_path, build_wal(&frames)).unwrap();

        apply_wal(&wal_path, &db, &TEST_KEY).unwrap();
        assert_eq!(
            std::fs::metadata(&db).unwrap().len(),
            PAGE_SZ as u64,
            "commit_pgcnt=1 必须截到一页"
        );
    }
}

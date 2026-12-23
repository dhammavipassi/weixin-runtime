#![cfg(unix)]

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct CmdOutput {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

fn run_with_timeout(mut cmd: Command, timeout: Duration, context: &str) -> CmdOutput {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {context}: {e}"));
    let mut stdout = child.stdout.take().expect("stdout pipe");
    let mut stderr = child.stderr.take().expect("stderr pipe");
    let started = Instant::now();

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = Vec::new();
                let mut err = Vec::new();
                stdout.read_to_end(&mut out).expect("read stdout");
                stderr.read_to_end(&mut err).expect("read stderr");
                return CmdOutput {
                    status,
                    stdout: String::from_utf8_lossy(&out).into_owned(),
                    stderr: String::from_utf8_lossy(&err).into_owned(),
                };
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("timeout waiting for {context}");
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("wait for {context}: {e}"),
        }
    }
}

fn wx_command(home: &Path, state_dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_wx"));
    cmd.current_dir(home)
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("WX_CONFIG", state_dir.join("config.json"))
        .env("WX_CLI_DIR", state_dir);
    cmd
}

fn write_account_state(
    root: &Path,
    home: &Path,
    dir_name: &str,
    db_name: &str,
) -> (PathBuf, PathBuf) {
    let state_dir = home.join(dir_name);
    let db_dir = root.join(db_name);
    let decrypted_dir = root.join(format!("{db_name}-decrypted"));
    fs::create_dir_all(&state_dir).unwrap();
    fs::create_dir_all(&db_dir).unwrap();
    fs::create_dir_all(&decrypted_dir).unwrap();
    let keys_file = state_dir.join("all_keys.json");
    fs::write(&keys_file, "{}").unwrap();
    let config = serde_json::json!({
        "db_dir": db_dir,
        "keys_file": keys_file,
        "decrypted_dir": decrypted_dir,
    });
    fs::write(
        state_dir.join("config.json"),
        serde_json::to_string_pretty(&config).unwrap(),
    )
    .unwrap();
    (state_dir, db_dir)
}

struct Fixture {
    root: PathBuf,
    home: PathBuf,
    account_states: Vec<PathBuf>,
}

impl Fixture {
    fn new() -> Self {
        let unique = format!(
            "wx-cli-config-discovery-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let root = PathBuf::from("/tmp").join(unique);
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();

        write_account_state(&root, &home, ".wx-cli", "default-db");
        let account_states = vec![
            write_account_state(&root, &home, ".wx-cli-account1", "account1-db").0,
            write_account_state(&root, &home, ".wx-cli-account2", "account2-db").0,
        ];

        Self {
            root,
            home,
            account_states,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for state_dir in &self.account_states {
            let mut cmd = wx_command(&self.home, state_dir);
            cmd.args(["daemon", "stop"]);
            let _ = cmd.stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        let default_state = self.home.join(".wx-cli");
        let mut cmd = wx_command(&self.home, &default_state);
        cmd.args(["daemon", "stop"]);
        let _ = cmd.stdout(Stdio::null()).stderr(Stdio::null()).status();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn wx_config_and_cli_dir_keep_two_account_daemons_isolated() {
    let fixture = Fixture::new();
    let default_sock = fixture.home.join(".wx-cli/daemon.sock");

    for state_dir in &fixture.account_states {
        let mut cmd = wx_command(&fixture.home, state_dir);
        cmd.args(["sessions", "-n", "1", "--json"]);
        let out = run_with_timeout(cmd, Duration::from_secs(15), "wx sessions");
        assert!(
            out.status.code().is_some(),
            "sessions should exit normally; stdout={} stderr={}",
            out.stdout,
            out.stderr
        );
    }

    for (state_dir, db_name) in fixture
        .account_states
        .iter()
        .zip(["account1-db", "account2-db"])
    {
        let sock = state_dir.join("daemon.sock");
        let pid = state_dir.join("daemon.pid");
        let log = state_dir.join("daemon.log");
        assert!(sock.exists(), "missing account socket: {}", sock.display());
        assert!(pid.exists(), "missing account pid: {}", pid.display());
        let log_text =
            fs::read_to_string(&log).unwrap_or_else(|e| panic!("read {}: {e}", log.display()));
        let expected_db = fixture.root.join(db_name);
        assert!(
            log_text.contains(&format!("DB_DIR: {}", expected_db.display())),
            "{} did not load its own config.json; expected DB_DIR {}, log:\n{}",
            state_dir.join("config.json").display(),
            expected_db.display(),
            log_text
        );
    }

    assert!(
        !default_sock.exists(),
        "default fallback daemon socket must not be used: {}",
        default_sock.display()
    );
}

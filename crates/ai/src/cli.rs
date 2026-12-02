// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use serde_json::json;

use crate::error::AiError;
use crate::provider::{Provider, Request};

const HELPER: &str = "tarn-cli-bridge";
pub const NO_HELPER: &str = "This build of Tarn does not include tarn-cli-bridge, which runs your CLI.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliKind {
    Claude,
    Codex,
}

/// Talks to the `tarn-cli-bridge` helper, which runs the user's Claude Code or Codex CLI with its
/// tools off, or with them on in all-access mode (`AGENTS.md` hard rule 7).
#[derive(Debug, Clone)]
pub struct Cli {
    kind: CliKind,
    cli_path: PathBuf,
    model: Option<String>,
    all_access: bool,
    helper: PathBuf,
}

impl Cli {
    pub fn new(kind: CliKind, cli_path: PathBuf, model: Option<String>, all_access: bool) -> Self {
        Self { kind, cli_path, model, all_access, helper: helper_path() }
    }

    /// Whether this build has `tarn-cli-bridge` beside the app, so the provider can run.
    pub fn available() -> bool {
        helper_path().is_file()
    }
}

fn helper_path() -> PathBuf {
    let name = format!("{HELPER}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(name))).unwrap_or_default()
}

impl Provider for Cli {
    fn stream(&self, req: &Request, cancel: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<(), AiError> {
        let cli_err = |e: std::io::Error| AiError::Cli(e.to_string());
        let input = json!({
            "cli_path": self.cli_path,
            "kind": match self.kind {
                CliKind::Claude => "claude",
                CliKind::Codex => "codex",
            },
            "all_access": self.all_access,
            "model": self.model,
            "prompt": format!("{}\n\n{}", req.system, req.user_message()),
        });
        if !self.helper.is_file() {
            return Err(AiError::Unavailable(NO_HELPER.into()));
        }
        let mut child = helper_command(&self.helper).spawn().map_err(cli_err)?;
        // One line, then stdin stays open: the bridge stops the CLI when it closes.
        let mut stdin = child.stdin.take().ok_or_else(|| AiError::Cli("no stdin".into()))?;
        stdin.write_all(format!("{input}\n").as_bytes()).map_err(cli_err)?;

        let mut stdout = child.stdout.take().ok_or_else(|| AiError::Cli("no stdout".into()))?;
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = stdout.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let mut pending = Vec::new();
        loop {
            if cancel.load(Ordering::Relaxed) {
                drop(stdin);
                let deadline = std::time::Instant::now() + Duration::from_secs(2);
                while matches!(child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(20));
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(AiError::Cancelled);
            }
            let chunk = match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(chunk) => chunk,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            pending.extend_from_slice(&chunk);
            let valid = match std::str::from_utf8(&pending) {
                Ok(s) => s.len(),
                Err(e) => e.valid_up_to(),
            };
            if valid > 0 {
                on_text(std::str::from_utf8(&pending[..valid]).unwrap_or_default());
                pending.drain(..valid);
            }
        }
        drop(stdin);
        let mut stderr = String::new();
        if let Some(e) = child.stderr.take() {
            let _ = e.take(1024).read_to_string(&mut stderr);
        }
        let status = child.wait().map_err(cli_err)?;
        if status.success() { Ok(()) } else { Err(AiError::Cli(stderr.trim().chars().filter(|c| !c.is_control()).take(300).collect())) }
    }
}

/// The helper gets only what the CLI needs to find its login (and, on Windows, a temporary folder,
/// Git Bash and the system folders); the bridge keeps the same list for the CLI.
fn helper_command(helper: &Path) -> Command {
    let keep: &[&str] = if cfg!(windows) {
        &[
            "USERPROFILE",
            "USERNAME",
            "APPDATA",
            "LOCALAPPDATA",
            "SystemRoot",
            "SystemDrive",
            "TEMP",
            "TMP",
            "HOMEDRIVE",
            "HOMEPATH",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "ComSpec",
            "PATHEXT",
            "CLAUDE_CODE_GIT_BASH_PATH",
        ]
    } else {
        &["HOME", "USER"]
    };
    let mut command = Command::new(helper);
    command
        .env_clear()
        .envs(keep.iter().filter_map(|k| std::env::var_os(k).map(|v| (*k, v))))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn streams_helper_stdout_and_reports_failure() {
        let dir = tempfile::tempdir().unwrap();
        let helper = dir.path().join("helper");
        std::fs::write(&helper, "#!/bin/sh\nhead -n 1\n").unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        let cli = Cli { kind: CliKind::Claude, cli_path: "/x/claude".into(), model: None, all_access: false, helper: helper.clone() };
        let req = Request { system: "S".into(), page: None, question: "ünïcode?".into() };
        let mut out = String::new();
        cli.stream(&req, &AtomicBool::new(false), &mut |t| out.push_str(t)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["cli_path"], "/x/claude");
        assert_eq!(v["prompt"], "S\n\nünïcode?");
        assert_eq!((v["kind"].as_str(), v["all_access"].as_bool()), (Some("claude"), Some(false)));

        std::fs::write(&helper, "#!/bin/sh\necho refused >&2\nexit 2\n").unwrap();
        let e = cli.stream(&req, &AtomicBool::new(false), &mut |_| {}).unwrap_err();
        assert!(matches!(e, AiError::Cli(ref m) if m == "refused"));

        std::fs::write(&helper, "#!/bin/sh\nprintf %s \"$HOME|$USER\"\n").unwrap();
        let mut env = String::new();
        cli.stream(&req, &AtomicBool::new(false), &mut |t| env.push_str(t)).unwrap();
        assert_eq!(env, format!("{}|{}", std::env::var("HOME").unwrap(), std::env::var("USER").unwrap_or_default()));

        let missing = Cli { helper: dir.path().join("gone"), ..cli };
        assert!(matches!(missing.stream(&req, &AtomicBool::new(false), &mut |_| {}), Err(AiError::Unavailable(ref m)) if m == NO_HELPER));
    }

    #[test]
    fn cancel_closes_the_bridge_input() {
        let dir = tempfile::tempdir().unwrap();
        let helper = dir.path().join("helper");
        let closed = dir.path().join("closed");
        std::fs::write(&helper, format!("#!/bin/sh\nhead -n 1 >/dev/null\necho started\ncat >/dev/null\ntouch '{}'\n", closed.display())).unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        let cli = Cli { kind: CliKind::Claude, cli_path: "/x/claude".into(), model: None, all_access: false, helper };
        let req = Request { system: "S".into(), page: None, question: "q".into() };
        let cancel = AtomicBool::new(false);
        let e = cli.stream(&req, &cancel, &mut |_| cancel.store(true, Ordering::Relaxed)).unwrap_err();
        assert!(matches!(e, AiError::Cancelled));
        assert!(closed.exists(), "the bridge saw its input close before it was killed");
    }
}

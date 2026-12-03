// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub(crate) fn validate_cli(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("cli path must be absolute".into());
    }
    let real = path.canonicalize().map_err(|e| format!("cli path: {e}"))?;
    let meta = real.metadata().map_err(|e| format!("cli path: {e}"))?;
    if !meta.is_file() {
        return Err("cli path is not a regular file".into());
    }
    let me = tempfile::tempdir().and_then(|dir| dir.path().metadata()).map_err(|e| format!("temp dir: {e}"))?.uid();
    // The binary and every directory above it (as given and as resolved) must be owned by the
    // user or root and writable by nobody else, or another account could swap the CLI. On macOS
    // group write is allowed only for `wheel` and `admin` (Homebrew's bin is 775 admin), whose
    // members can become root anyway; every local user is in `staff`. On Linux only for root's group.
    let admin_groups: &[u32] = if cfg!(target_os = "macos") { &[0, 80] } else { &[0] };
    let mut checks: Vec<PathBuf> = real.ancestors().map(Path::to_path_buf).collect();
    checks.extend(path.ancestors().skip(1).map(Path::to_path_buf));
    for p in checks {
        let meta = p.metadata().map_err(|e| format!("{}: {e}", p.display()))?;
        let mode = meta.permissions().mode();
        let foreign = meta.uid() != me && meta.uid() != 0;
        let sticky_dir = meta.is_dir() && mode & 0o1000 != 0;
        let group_write = mode & 0o020 != 0 && !admin_groups.contains(&meta.gid());
        if foreign || group_write || (mode & 0o002 != 0 && !sticky_dir) {
            return Err(format!("not safe to run, writable by others: {}", p.display()));
        }
    }
    Ok(real)
}

pub(crate) fn home() -> Result<OsString, String> {
    std::env::var_os("HOME").ok_or_else(|| "HOME is not set".into())
}

/// Only `HOME`, `USER` (the CLI finds its login with them), a system `PATH` and `LANG`, in a
/// process group of its own.
pub(crate) fn isolate(command: &mut Command, home: &OsStr) {
    command
        .process_group(0)
        .env_clear()
        .env("HOME", home)
        .envs(std::env::var_os("USER").map(|user| ("USER", user)))
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "en_US.UTF-8");
}

/// The CLI's process group: the CLI and everything it started, ended together.
pub(crate) struct Group;

pub(crate) fn spawn(command: &mut Command) -> Result<(Child, Group), String> {
    let child = command.spawn().map_err(|e| format!("starting cli: {e}"))?;
    Ok((child, Group))
}

impl Group {
    pub(crate) fn kill(&self, child: &mut Child) {
        let _ = Command::new("/bin/kill").args(["-KILL", "--", &format!("-{}", child.id())]).stderr(Stdio::null()).status();
        let _ = child.kill();
        let _ = child.wait();
    }
}

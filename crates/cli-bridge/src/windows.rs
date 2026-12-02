use std::ffi::{OsStr, OsString};
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::{Child, Command};

use platform::process::Job;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Only a program (`.exe`; a `.cmd`, `.bat` or `.ps1` would need a shell) that no account but the
/// user and the machine's administrators can replace, plant a file beside or move.
pub(crate) fn validate_cli(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("cli path must be absolute".into());
    }
    let real = path.canonicalize().map_err(|e| format!("cli path: {e}"))?;
    let meta = real.metadata().map_err(|e| format!("cli path: {e}"))?;
    if !meta.is_file() {
        return Err("cli path is not a regular file".into());
    }
    // A share's access list names the server's accounts, not this machine's.
    if !matches!(real.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_))) {
        return Err("cli path must be on a local drive".into());
    }
    if !real.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Err("cli path must name an .exe program".into());
    }
    match platform::process::changeable_by_others(&real) {
        Ok(None) => Ok(real),
        Ok(Some(open)) => Err(format!("not safe to run, writable by others: {}", open.display())),
        Err(e) => Err(format!("cli path: {e}")),
    }
}

pub(crate) fn home() -> Result<OsString, String> {
    std::env::var_os("USERPROFILE").ok_or_else(|| "USERPROFILE is not set".into())
}

/// The variables the CLI needs to find its login, a temporary folder, Git Bash (which Claude Code
/// on Windows starts with) and the system folders, without a console window.
pub(crate) fn isolate(command: &mut Command, home: &OsStr) {
    let keep = [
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
    ];
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    let git =
        std::env::var_os("ProgramFiles").and_then(|p| safe(&PathBuf::from(p).join(r"Git\cmd\git.exe"))).and_then(|git| git.parent().map(Path::to_path_buf));
    let bash = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").and_then(|p| safe(Path::new(&p)));
    let path = std::env::join_paths([system.join("System32"), system].into_iter().chain(git)).unwrap_or_default();
    command
        .creation_flags(CREATE_NO_WINDOW)
        .env_clear()
        .env("USERPROFILE", home)
        .envs(keep.into_iter().filter_map(|k| std::env::var_os(k).map(|v| (k, v))))
        .envs(bash.map(|p| ("CLAUDE_CODE_GIT_BASH_PATH", p)))
        .env("PATH", path);
}

/// Git Bash, which Claude Code starts, is offered (resolved) only where no other account can change it.
fn safe(program: &Path) -> Option<PathBuf> {
    let real = program.canonicalize().ok()?;
    let local = matches!(real.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)));
    let plain = PathBuf::from(real.to_str()?.strip_prefix(r"\\?\")?);
    (local && matches!(platform::process::changeable_by_others(&real), Ok(None))).then_some(plain)
}

/// The CLI's job: the CLI and every process it starts, ended together.
pub(crate) struct Group(Job);

impl Group {
    pub(crate) fn new(child: &mut Child) -> Result<Group, String> {
        let job = Job::new().map_err(|e| format!("job: {e}"))?;
        match job.assign(child) {
            Ok(()) => Ok(Group(job)),
            // A CLI that already exited (a fast `--version`) cannot join; nothing of it is left to hold.
            Err(_) if matches!(child.try_wait(), Ok(Some(_))) => Ok(Group(job)),
            Err(e) => Err(format!("job: {e}")),
        }
    }

    pub(crate) fn kill(&self, child: &mut Child) {
        self.0.kill();
        let _ = child.kill();
        let _ = child.wait();
    }
}

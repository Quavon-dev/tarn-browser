// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opt-in media downloads using a user-installed `yt-dlp` binary, without cookies.
//!
//! Tarn never bundles, downloads or updates `yt-dlp`, never passes cookies from any profile or
//! browser, and refuses to run it in private spaces, burner tabs or Lockdown pages.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use store::Store;
use url::Url;

use crate::prefs::Switch;

/// Off by default: `yt-dlp` contacts the target site outside Tarn's Shield rules.
pub const ENABLED: Switch = Switch { key: "ytdlp_enabled", default: false };
/// Setting key storing the user-selected absolute path to `yt-dlp`.
pub const PATH_KEY: &str = "ytdlp_path";
/// Prefer audio-only output when enabled; off downloads video.
pub const AUDIO_ONLY: Switch = Switch { key: "ytdlp_audio_only", default: false };

/// Format selector preferring merged video+audio, falling back to a single progressive file.
pub const VIDEO_FORMAT: &str = "bestvideo[ext=mp4]+bestaudio[ext=m4a]/bestvideo+bestaudio/best[ext=mp4]/best";
/// Audio-only selector; `m4a` usually avoids post-processing.
pub const AUDIO_FORMAT: &str = "bestaudio[ext=m4a]/bestaudio";

pub const MAX_PATH_CHARS: usize = 1024;
pub const MAX_URL_CHARS: usize = 4096;
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;
pub const MAX_ERROR_CHARS: usize = 300;
pub const TIMEOUT: Duration = Duration::from_secs(30 * 60);

pub const DISABLED_MESSAGE: &str = "Enable yt-dlp downloads and set its path in Settings › Downloads.";
pub const BAD_PATH_MESSAGE: &str = "Enter the full path to the yt-dlp program.";
pub const NOT_HERE_MESSAGE: &str = "yt-dlp downloads are not available in a private space, a burner tab or on a Lockdown page.";

const PROGRESS_PREFIX: &str = "PROGRESS ";
const FILE_PREFIX: &str = "FILE ";
const PROGRESS_TEMPLATE: &str = "download:PROGRESS %(progress._percent_str)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress._speed_str)s|%(progress._eta_str)s";

/// Output mode passed to `yt-dlp`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Video,
    Audio,
}

impl Format {
    pub fn selector(self) -> &'static str {
        match self {
            Format::Video => VIDEO_FORMAT,
            Format::Audio => AUDIO_FORMAT,
        }
    }
}

/// Parsed progress report from `--progress-template`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub percent: f32,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
}

/// A recognised line from `yt-dlp` stdout.
#[derive(Clone, Debug, PartialEq)]
pub enum OutputLine {
    Progress(Progress),
    File(PathBuf),
}

/// Whether `yt-dlp` may run for the current tab context.
pub fn may_use(enabled: bool, private: bool, burner: bool, lockdown: bool) -> bool {
    enabled && !private && !burner && !lockdown
}

/// Whether `path` is a plausible absolute path of printable characters.
/// Executable and permission checks run right before spawning.
pub fn valid_path(path: &str) -> bool {
    Path::new(path).is_absolute() && (1..=MAX_PATH_CHARS).contains(&path.chars().count()) && !path.chars().any(|c| c.is_control() || store::is_invisible(c))
}

/// The saved `yt-dlp` binary path, if any and still syntactically valid.
pub fn binary_path(store: &Store) -> Option<String> {
    store.setting(PATH_KEY).ok().flatten().filter(|p| valid_path(p))
}

/// Saves or clears the user-selected `yt-dlp` path.
pub fn set_binary_path(store: &Store, path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return store.set_setting(PATH_KEY, "").is_ok();
    }
    if !valid_path(trimmed) {
        return false;
    }
    store.set_setting(PATH_KEY, trimmed).is_ok()
}

/// Validates a target URL before passing it to `yt-dlp`.
///
/// Only public `http` / `https` URLs without embedded credentials are accepted, so `yt-dlp`
/// cannot be steered to local files, custom schemes, loopback services or home-network hosts.
pub fn valid_url(raw: &str) -> Result<Url, &'static str> {
    if raw.is_empty() || raw.chars().count() > MAX_URL_CHARS || raw.chars().any(|c| c.is_control() || store::is_invisible(c)) {
        return Err("Invalid page URL.");
    }
    let url = Url::parse(raw).map_err(|_| "Invalid page URL.")?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https pages can be downloaded with yt-dlp.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URLs with embedded credentials cannot be downloaded with yt-dlp.");
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("Invalid page URL.");
    }
    if shield::rules::is_local(&url, true) || shield::rules::home_network_name(&url) {
        return Err("Local and home-network addresses cannot be downloaded with yt-dlp.");
    }
    Ok(url)
}

/// Builds the fixed argument list for `yt-dlp`.
///
/// No cookie arguments are ever emitted. `--ignore-config` and `--no-exec` stop user config files
/// or post-download hooks from running arbitrary commands, and `--` terminates option parsing.
pub fn build_args(url: &Url, format: Format, out_dir: &Path, temp_dir: &Path) -> Vec<OsString> {
    let mut temp_path = OsString::from("temp:");
    temp_path.push(temp_dir.as_os_str());
    vec![
        "--no-update".into(),
        "--no-warnings".into(),
        "--ignore-config".into(),
        "--no-exec".into(),
        "--no-playlist".into(),
        "--newline".into(),
        "--progress".into(),
        "-f".into(),
        format.selector().into(),
        "--progress-template".into(),
        PROGRESS_TEMPLATE.into(),
        "--print".into(),
        "after_move:FILE %(filepath)s".into(),
        "-o".into(),
        "%(title).120B [%(id)s].%(ext)s".into(),
        "-P".into(),
        out_dir.as_os_str().to_owned(),
        "--paths".into(),
        temp_path,
        "--".into(),
        url.as_str().into(),
    ]
}

fn parse_bytes(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("NA") || s.eq_ignore_ascii_case("None") {
        return None;
    }
    s.parse::<u64>().ok()
}

fn clean_field(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("NA") || s.eq_ignore_ascii_case("None") || s.eq_ignore_ascii_case("Unknown") {
        return None;
    }
    let cleaned: String = s.chars().filter(|c| !c.is_control() && !store::is_invisible(*c)).take(48).collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Parses a single stdout line emitted by `yt-dlp`.
pub fn parse_line(line: &str) -> Option<OutputLine> {
    if let Some(rest) = line.strip_prefix(PROGRESS_PREFIX) {
        let mut fields = rest.split('|');
        let percent_raw = fields.next()?;
        let downloaded = fields.next().and_then(parse_bytes);
        let total_raw = fields.next();
        let estimate_raw = fields.next();
        let total = total_raw.and_then(parse_bytes).or_else(|| estimate_raw.and_then(parse_bytes));
        let speed = fields.next().and_then(clean_field);
        let eta = fields.next().and_then(clean_field);
        let percent = percent_raw
            .trim()
            .trim_end_matches('%')
            .parse::<f32>()
            .ok()
            .filter(|p| p.is_finite())
            .or(match (downloaded, total) {
                (Some(d), Some(t)) if t > 0 => Some((d as f64 * 100.0 / t as f64) as f32),
                _ => None,
            })
            .unwrap_or(0.0)
            .clamp(0.0, 100.0);
        return Some(OutputLine::Progress(Progress { percent, downloaded, total, speed, eta }));
    }
    if let Some(raw_path) = line.strip_prefix(FILE_PREFIX) {
        let trimmed = raw_path.trim();
        if !trimmed.is_empty() && !trimmed.chars().any(|c| c.is_control() || store::is_invisible(c)) {
            return Some(OutputLine::File(PathBuf::from(trimmed)));
        }
    }
    None
}

/// Checks that a reported output path stays inside `dir` (after resolving symlinks when possible).
pub fn is_inside_dir(dir: &Path, path: &Path) -> bool {
    match (dir.canonicalize(), path.canonicalize()) {
        (Ok(base), Ok(target)) => target.starts_with(&base) && target != base,
        _ => false,
    }
}

/// Turns raw `yt-dlp` stderr into a short, safe user-facing error message.
pub fn describe_error(stderr: &str, exit_code: Option<i32>) -> String {
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("unsupported url") {
        return "This site or URL is not supported by yt-dlp.".into();
    }
    if lower.contains("ffmpeg") && (lower.contains("not installed") || lower.contains("not found") || lower.contains("required")) {
        return "ffmpeg is required to merge this format.".into();
    }
    if lower.contains("sign in to confirm") || lower.contains("use --cookies") || lower.contains("private video") || lower.contains("login required") {
        return "This video requires signing in. Tarn runs yt-dlp without cookies.".into();
    }
    let last_line = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| {
            let clean: String = line.chars().filter(|c| !c.is_control() && !store::is_invisible(*c)).take(MAX_ERROR_CHARS).collect();
            clean.trim().to_owned()
        })
        .filter(|line| !line.is_empty());
    match last_line {
        Some(line) => line,
        None => match exit_code {
            Some(code) => format!("yt-dlp exited with status {code}."),
            None => "yt-dlp failed.".into(),
        },
    }
}

/// Checks that `binary` is an absolute path to a regular executable file that is not world-writable.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn check_binary(binary: &Path) -> Result<(), &'static str> {
    if !binary.is_absolute() {
        return Err(BAD_PATH_MESSAGE);
    }
    let meta = std::fs::metadata(binary).map_err(|_| "yt-dlp was not found at the configured path.")?;
    if !meta.is_file() {
        return Err("The configured yt-dlp path is not a file.");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        if mode & 0o111 == 0 {
            return Err("The configured yt-dlp file is not executable.");
        }
        if mode & 0o002 != 0 {
            return Err("The configured yt-dlp file is writable by everyone.");
        }
    }
    Ok(())
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
struct TempDir(PathBuf);

#[cfg(not(any(target_os = "ios", target_os = "android")))]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn minimal_env(cmd: &mut std::process::Command) {
    cmd.env_clear();
    for key in ["PATH", "HOME", "USERPROFILE", "TMPDIR", "TEMP", "TMP", "LANG", "LC_ALL", "SystemRoot"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.env("PYCRYPTODOME_DISABLE_GMP", "1");
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn read_bounded(reader: impl std::io::Read, limit: usize) -> String {
    use std::io::Read;
    let mut buf = Vec::new();
    let _ = reader.take(limit as u64).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Runs the user-configured `yt-dlp` binary for `raw_url`, saving into `out_dir`.
///
/// The caller is responsible for applying platform quarantine/mark-of-the-web metadata to the
/// returned file path and never opening it automatically.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn run(
    binary: &Path,
    raw_url: &str,
    format: Format,
    out_dir: &Path,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    mut on_progress: impl FnMut(Progress),
) -> Result<PathBuf, String> {
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled.".into());
    }
    check_binary(binary)?;
    let url = valid_url(raw_url)?;
    if !out_dir.is_dir() {
        return Err("The Downloads folder is not available.".into());
    }

    let temp_path = out_dir.join(format!(".tarn-ytdlp-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&temp_path).map_err(|e| format!("Cannot create temporary download folder: {e}"))?;
    let _temp = TempDir(temp_path.clone());

    let mut cmd = Command::new(binary);
    minimal_env(&mut cmd);
    cmd.args(build_args(&url, format, out_dir, &temp_path)).current_dir(out_dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| format!("Cannot run yt-dlp: {e}"))?;
    let stdout = child.stdout.take().ok_or_else(|| "Cannot read yt-dlp output.".to_owned())?;
    let stderr = child.stderr.take().ok_or_else(|| "Cannot read yt-dlp errors.".to_owned())?;

    let child = Arc::new(Mutex::new(child));
    let done = Arc::new(AtomicBool::new(false));
    let timed_out = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + TIMEOUT;

    let watcher = {
        let child = Arc::clone(&child);
        let cancel = Arc::clone(&cancel);
        let done = Arc::clone(&done);
        let timed_out = Arc::clone(&timed_out);
        std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) {
                    if let Ok(mut guard) = child.lock() {
                        let _ = guard.kill();
                    }
                    break;
                }
                if Instant::now() >= deadline {
                    timed_out.store(true, Ordering::Relaxed);
                    if let Ok(mut guard) = child.lock() {
                        let _ = guard.kill();
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        })
    };

    let stderr_handle = std::thread::spawn(move || read_bounded(stderr, MAX_OUTPUT_BYTES));

    let mut file: Option<PathBuf> = None;
    let mut read_bytes: usize = 0;
    let mut reader = std::io::BufReader::new(stdout);
    let mut line = String::new();
    while read_bytes < MAX_OUTPUT_BYTES {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(n) => {
                read_bytes = read_bytes.saturating_add(n);
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
                match parse_line(trimmed) {
                    Some(OutputLine::Progress(progress)) => on_progress(progress),
                    Some(OutputLine::File(path)) => file = Some(path),
                    None => {}
                }
            }
            Err(_) => break,
        }
    }

    let status = {
        let mut guard = child.lock().map_err(|_| "yt-dlp watcher failed.".to_owned())?;
        if cancel.load(Ordering::Relaxed) || timed_out.load(Ordering::Relaxed) {
            let _ = guard.kill();
        }
        guard.wait().map_err(|e| format!("Failed waiting for yt-dlp: {e}"))?
    };
    done.store(true, Ordering::Relaxed);
    let _ = watcher.join();
    let stderr_text = stderr_handle.join().unwrap_or_default();

    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled.".into());
    }
    if timed_out.load(Ordering::Relaxed) {
        return Err("yt-dlp timed out.".into());
    }
    if !status.success() {
        return Err(describe_error(&stderr_text, status.code()));
    }
    let path = file.ok_or_else(|| "yt-dlp finished without reporting a saved file.".to_owned())?;
    if !is_inside_dir(out_dir, &path) {
        return Err("yt-dlp reported a file outside the Downloads folder.".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_private_and_off() {
        let store = Store::open_in_memory().unwrap();
        assert!(!ENABLED.on(&store));
        assert!(!AUDIO_ONLY.on(&store));
        assert_eq!(binary_path(&store), None);
    }

    #[test]
    fn may_use_blocks_private_burner_and_lockdown() {
        assert!(may_use(true, false, false, false));
        assert!(!may_use(false, false, false, false));
        assert!(!may_use(true, true, false, false));
        assert!(!may_use(true, false, true, false));
        assert!(!may_use(true, false, false, true));
    }

    #[test]
    fn binary_path_validates_and_clears() {
        let store = Store::open_in_memory().unwrap();
        let abs = if cfg!(windows) { r"C:\Tools\yt-dlp.exe" } else { "/opt/homebrew/bin/yt-dlp" };
        assert!(set_binary_path(&store, &format!("  {abs}  ")));
        assert_eq!(binary_path(&store).as_deref(), Some(abs));
        assert!(!set_binary_path(&store, "relative/yt-dlp"));
        assert!(!set_binary_path(&store, &format!("{abs}\n--exec")));
        assert!(set_binary_path(&store, ""));
        assert_eq!(binary_path(&store), None);
    }

    #[test]
    fn valid_url_rejects_dangerous_and_local_targets() {
        assert!(valid_url("https://example.com/watch?v=123").is_ok());
        assert!(valid_url("http://example.org/video").is_ok());
        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
            "https://user:pass@example.com/v",
            "http://127.0.0.1/video",
            "http://localhost:8080/video",
            "http://192.168.1.10/video",
            "http://nas.local/video",
            "https://example.com/v\n--exec",
        ] {
            assert!(valid_url(bad).is_err(), "expected error for {bad}");
        }
    }

    #[test]
    fn build_args_is_hardened_and_omits_cookies() {
        let url = Url::parse("https://example.com/watch?v=abc").unwrap();
        let out = Path::new("/tmp/downloads");
        let tmp = Path::new("/tmp/downloads/.tmp");
        let args: Vec<String> = build_args(&url, Format::Audio, out, tmp).into_iter().map(|s| s.to_string_lossy().into_owned()).collect();
        for required in ["--no-update", "--ignore-config", "--no-exec", "--no-playlist", "--"] {
            assert!(args.iter().any(|a| a == required), "missing {required}");
        }
        assert!(!args.iter().any(|a| a.contains("cookie")), "cookie flag must never be emitted");
        let sep = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(args.get(sep + 1).map(String::as_str), Some(url.as_str()));
        assert!(args.iter().any(|a| a == AUDIO_FORMAT));
    }

    #[test]
    fn parse_line_handles_progress_and_file() {
        let p = match parse_line("PROGRESS  42.5% |1048576|2097152|NA|1.5MiB/s|00:10") {
            Some(OutputLine::Progress(p)) => p,
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(p.percent, 42.5);
        assert_eq!(p.downloaded, Some(1_048_576));
        assert_eq!(p.total, Some(2_097_152));
        assert_eq!(p.speed.as_deref(), Some("1.5MiB/s"));
        assert_eq!(p.eta.as_deref(), Some("00:10"));

        let est = match parse_line("PROGRESS NA|512|NA|1024|NA|Unknown") {
            Some(OutputLine::Progress(p)) => p,
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(est.percent, 50.0);
        assert_eq!(est.total, Some(1024));
        assert_eq!(est.speed, None);
        assert_eq!(est.eta, None);

        assert_eq!(parse_line("FILE /tmp/downloads/video.mp4"), Some(OutputLine::File(PathBuf::from("/tmp/downloads/video.mp4"))));
        assert_eq!(parse_line("FILE /tmp/downloads/bad\u{202e}.mp4"), None);
        assert_eq!(parse_line("noise"), None);
    }

    #[test]
    fn is_inside_dir_checks_canonical_containment() {
        let base = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let inside = base.path().join("video.mp4");
        let outside = other.path().join("evil.mp4");
        std::fs::write(&inside, b"ok").unwrap();
        std::fs::write(&outside, b"no").unwrap();
        assert!(is_inside_dir(base.path(), &inside));
        assert!(!is_inside_dir(base.path(), base.path()));
        assert!(!is_inside_dir(base.path(), &outside));
    }

    #[test]
    fn describe_error_classifies_common_cases() {
        assert_eq!(describe_error("ERROR: Unsupported URL: https://example.com", Some(1)), "This site or URL is not supported by yt-dlp.");
        assert_eq!(describe_error("ERROR: You have requested merging but ffmpeg is not installed.", Some(1)), "ffmpeg is required to merge this format.");
        assert_eq!(
            describe_error("ERROR: Sign in to confirm you're not a bot. Use --cookies-from-browser", Some(1)),
            "This video requires signing in. Tarn runs yt-dlp without cookies."
        );
        assert_eq!(describe_error("", Some(2)), "yt-dlp exited with status 2.");
    }

    #[cfg(unix)]
    #[test]
    fn check_binary_rejects_world_writable_and_non_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("yt-dlp");
        std::fs::write(&bin, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(check_binary(&bin).is_err());
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(check_binary(&bin).is_err());
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(check_binary(&bin).is_ok());
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
use std::cell::RefCell;
#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
use std::sync::atomic::{AtomicU64, Ordering};

/// Why a page's download over `view_policy::DOWNLOAD_BURST` is refused.
pub const TOO_MANY: &str = "Too many downloads from this page; blocked.";

/// Where a download that failed may be tried again from: a plain GET of a web address, without its
/// credentials. A form's answer would send the form again.
pub fn retry_url(method: &str, url: Option<&url::Url>) -> Option<url::Url> {
    let url = url.filter(|u| method.eq_ignore_ascii_case("GET") && matches!(u.scheme(), "http" | "https"))?;
    crate::view_policy::without_credentials(url.as_str()).parse().ok()
}

/// Why a Chromium download stopped, from its `DownloadInterruptReason`.
pub fn interrupted(reason: i32) -> &'static str {
    match reason {
        2 | 11 => "Tarn may not save to the Downloads folder.",
        3 => "There is not enough space on the disk.",
        5 => "The file’s name is too long.",
        6 => "The file is too large for the disk.",
        7 => "The system found malware in the file.",
        1..=19 => "The file could not be saved.",
        21 => "The connection timed out.",
        20..=29 | 37 => "The connection was lost.",
        34 | 36 => "The site did not allow this download.",
        35 => "The site’s certificate is not valid.",
        33 => "The site does not have this file.",
        30..=39 => "The site stopped the download.",
        _ => "The download did not finish.",
    }
}

/// Below NAME_MAX (255) so `unique_path` can still add a " (n)" suffix.
const MAX_NAME_BYTES: usize = 240;

#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A download the shell started (`WebView::download`): the file name it asked for, and who
/// learns the download's id once it saves, or why it did not.
#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
pub(crate) struct Requested {
    name: Option<String>,
    started: Option<Started>,
}

#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
type Started = Box<dyn FnOnce(Result<u64, String>)>;

#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
impl Requested {
    pub(crate) fn new(name: Option<&str>, started: impl FnOnce(Result<u64, String>) + 'static) -> Self {
        Requested { name: name.map(str::to_owned), started: Some(Box::new(started)) }
    }

    pub(crate) fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub(crate) fn saved(mut self, id: u64) {
        if let Some(started) = self.started.take() {
            started(Ok(id));
        }
    }
}

#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
impl Drop for Requested {
    fn drop(&mut self) {
        if let Some(started) = self.started.take() {
            started(Err("The download did not start.".into()));
        }
    }
}

/// A download id unique in the process, so a WebKit and a Chromium download never share one.
#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
pub(crate) fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
thread_local! {
    /// Destinations handed to downloads that have not finished, across all profiles and engines.
    static RESERVED: RefCell<HashSet<PathBuf>> = RefCell::new(HashSet::new());
}

/// A free path for `name` in `dir`, held for one download until `release`, so two downloads
/// that have not created their files yet never get the same one, whichever engine saves them.
#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
pub(crate) fn reserve(dir: &Path, name: &str) -> PathBuf {
    RESERVED.with_borrow_mut(|reserved| {
        let path = free_path(dir, name, |p| reserved.contains(p));
        reserved.insert(path.clone());
        path
    })
}

#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
pub(crate) fn release(path: &Path) {
    RESERVED.with_borrow_mut(|r| r.remove(path));
}

/// Extensions macOS will execute or install on open.
const DANGEROUS: &[&str] = &[
    "app",
    "command",
    "tool",
    "sh",
    "zsh",
    "bash",
    "csh",
    "pkg",
    "mpkg",
    "dmg",
    "terminal",
    "scpt",
    "scptd",
    "applescript",
    "workflow",
    "action",
    "jar",
    "py",
    "pl",
    "rb",
    "dylib",
    "kext",
    "prefpane",
    "webloc",
    "inetloc",
    "fileloc",
    "url",
    "exe",
    "msi",
    "bat",
    "cmd",
    "ps1",
    "vbs",
    "mobileconfig",
    "configprofile",
    "shortcut",
    "iso",
    "img",
    "sparseimage",
    "sparsebundle",
    "bundle",
    "plugin",
    "osax",
    "saver",
    "jnlp",
    "html",
    "htm",
    "svg",
    "xhtml",
    "xht",
    "shtml",
    "mht",
    "mhtml",
    "xml",
    "xsl",
    "webarchive",
    "xpc",
    "appex",
    "framework",
    "systemextension",
    "qlgenerator",
    "mdimporter",
    "service",
    "wdgt",
    "xip",
    "mobileprovision",
    "provisionprofile",
    "definition",
    "inputplugin",
    "afploc",
    "ftploc",
    "smbloc",
    "vncloc",
    "atloc",
    "mailloc",
    "nfsloc",
    "lnk",
    "scr",
    "hta",
    "js",
    "jse",
    "vbe",
    "wsf",
    "wsh",
    "com",
    "pif",
    "reg",
    "cpl",
    "msc",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "application",
    "gadget",
    "inf",
    "psm1",
    "chm",
    "msp",
    "mst",
    "dll",
    "vb",
    "ws",
    "wsc",
    "ps1xml",
    "psd1",
    "settingcontent-ms",
    "library-ms",
    "search-ms",
    "appref-ms",
    "xbap",
    "website",
    "diagcab",
    "xll",
    "vhd",
    "vhdx",
    "desktop",
    "appimage",
    "run",
    "bin",
    "deb",
    "rpm",
    "snap",
    "flatpak",
    "flatpakref",
    "flatpakrepo",
    "so",
    "ksh",
    "fish",
    "apk",
    "apks",
    "xapk",
];

/// Names Windows maps to devices whatever their extension.
#[cfg_attr(not(windows), allow(dead_code))]
const DEVICES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7",
    "LPT8", "LPT9", "COM¹", "COM²", "COM³", "LPT¹", "LPT²", "LPT³", "CONIN$", "CONOUT$",
];

pub(crate) fn is_bidi_or_control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061C}' | '\u{115F}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{3164}' | '\u{FEFF}' | '\u{FFA0}' | '\u{E0000}'..='\u{E007F}')
}

/// Reduces a server-suggested name to a single safe path component.
pub fn sanitize_filename(suggested: &str) -> String {
    let base = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String =
        base.chars().filter(|c| !is_bidi_or_control(*c)).map(|c| if c == ':' || (cfg!(windows) && "<>\"|?*".contains(c)) { '_' } else { c }).collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let name = if trimmed.is_empty() { "download" } else { trimmed };
    let device = cfg!(windows) && DEVICES.iter().any(|d| name.split('.').next().is_some_and(|stem| stem.trim_end().eq_ignore_ascii_case(d)));
    truncate_keeping_extension(&if device { format!("_{name}") } else { name.to_owned() }).trim_end_matches(['.', ' ']).to_owned()
}

/// The name for a PDF the page shows: sanitised, and always ending in `.pdf`.
pub fn pdf_name(suggested: &str) -> String {
    let name = sanitize_filename(suggested);
    if name.to_ascii_lowercase().ends_with(".pdf") { name } else { sanitize_filename(&format!("{name}.pdf")) }
}

/// The name for the PDF shown as the page at `page`: the response's suggested name, else the
/// address's last path segment.
pub fn shown_pdf_name(suggested: Option<&str>, page: Option<&url::Url>) -> String {
    let last = page.and_then(|p| p.path_segments()?.next_back().and_then(percent_decode));
    pdf_name(suggested.map(str::to_owned).filter(|s| !s.is_empty()).or(last).as_deref().unwrap_or_default())
}

/// `raw` with its `%XX` escapes decoded, or `None` when an escape is malformed or the result is not UTF-8.
pub fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn truncate_keeping_extension(name: &str) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name.to_owned();
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e).filter(|e| e.len() < 16).unwrap_or("");
    let budget = MAX_NAME_BYTES - if ext.is_empty() { 0 } else { ext.len() + 1 };
    let mut stem_end = budget.min(name.len());
    while !name.is_char_boundary(stem_end) {
        stem_end -= 1;
    }
    if ext.is_empty() { name[..stem_end].to_owned() } else { format!("{}.{ext}", &name[..stem_end]) }
}

/// First path for `name` in `dir` that is neither on disk (a link counts, even a dangling one) nor
/// `in_use` by a download still being saved, which may not have created its file yet.
pub fn free_path(dir: &Path, name: &str, in_use: impl Fn(&Path) -> bool) -> PathBuf {
    unique_path(dir, name, |p| p.symlink_metadata().is_ok() || in_use(p))
}

/// True when opening the file could run code, including disguised names like `photo.jpg.app`.
pub fn is_dangerous(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| DANGEROUS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// First free path for `name` in `dir`, adding " (2)", " (3)" … before the extension.
pub fn unique_path(dir: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let candidate = dir.join(name);
    if !exists(&candidate) {
        return candidate;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !exists(p)).expect("unbounded range")
}

/// The first of `urls` (request, response, then the page that started it) whose host is on the
/// switched-on malware set: such a download waits until the user chooses to keep it.
pub fn flagged_source(urls: impl IntoIterator<Item = Option<url::Url>>, site_for: impl Fn(&url::Url) -> crate::nav_policy::Site) -> Option<url::Url> {
    urls.into_iter().flatten().find(|u| site_for(u).malware)
}

/// What the prompt to keep a download from `from`, the URL `flagged_source` found, says.
pub fn malware_warning(from: &url::Url) -> String {
    let device = match std::env::consts::OS {
        "macos" => "Mac",
        "windows" => "PC",
        _ => "computer",
    };
    format!("{} is on the malware list. The file may harm your {device}.", from.host_str().unwrap_or_default())
}

pub fn flagged_note(host: &str) -> String {
    format!("From {host}, a site on the malware list. Not saved until you keep it.")
}

pub fn flagged_notice(name: &str, host: &str) -> String {
    format!("{name} comes from {host}, a site on the malware list.")
}

/// Downloads subfolders by lowercase extension; other types stay at the top.
const FOLDERS: &[(&str, &[&str])] = &[
    ("Images", &["jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "tif", "tiff", "bmp", "ico", "svg", "dng"]),
    ("Videos", &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg"]),
    ("Audio", &["mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "aif", "aiff"]),
    ("Documents", &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "key", "pages", "numbers", "odt", "ods", "odp", "rtf", "txt", "md", "csv", "epub"]),
    ("Archives", &["zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "zst"]),
    ("Installers", &["dmg", "pkg", "mpkg", "iso", "xip", "exe", "msi", "msix", "appx"]),
];

/// The Downloads subfolder a file of this name is sorted into, `None` for other types.
pub fn folder_for(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    FOLDERS.iter().find(|(_, exts)| exts.contains(&ext.as_str())).map(|(folder, _)| *folder)
}

/// Where downloads go: `platform`, the user's Downloads folder, or a `Downloads` folder inside the
/// data folder `TARN_DATA_DIR` names, so a run on throwaway data leaves the user's own alone.
pub fn folder(platform: Option<PathBuf>) -> Option<PathBuf> {
    folder_in(std::env::var_os("TARN_DATA_DIR"), platform)
}

/// `folder` for the Downloads folder in the user's home folder.
pub fn default_folder() -> Option<PathBuf> {
    folder(std::env::home_dir().map(|home| home.join("Downloads")))
}

fn folder_in(data: Option<std::ffi::OsString>, platform: Option<PathBuf>) -> Option<PathBuf> {
    let Some(data) = data.filter(|d| !d.is_empty()) else { return platform };
    let dir = PathBuf::from(data).join("Downloads");
    // A failure surfaces when the file is written there; falling back would reach the user's own folder.
    std::fs::create_dir_all(&dir).ok();
    Some(dir)
}

/// `downloads/folder`, created when missing; `None` when the name is taken by anything but a real
/// folder, so a link there is never followed.
pub fn sorted_dir(downloads: &Path, folder: &str) -> Option<PathBuf> {
    let dir = downloads.join(folder);
    match dir.symlink_metadata() {
        Ok(meta) => meta.is_dir().then_some(dir),
        Err(_) => std::fs::create_dir(&dir).ok().map(|()| dir),
    }
}

/// Where a started download is. `D` is the engine's handle to it, `R` the data to continue from.
#[derive(Debug, PartialEq, Eq)]
pub enum Transfer<D, R> {
    Saving(D),
    /// Cancelled to pause, until the engine hands over the data to continue from.
    Pausing(D),
    Paused(D, R),
    /// Asked to continue, until the engine hands over the new handle.
    Resuming,
}

impl<D, R> Transfer<D, R> {
    /// The engine's handle, by which its later reports are matched.
    pub fn handle(&self) -> Option<&D> {
        match self {
            Transfer::Saving(d) | Transfer::Pausing(d) | Transfer::Paused(d, _) => Some(d),
            Transfer::Resuming => None,
        }
    }

    /// The engine is writing it and will report it finished or failed. A decline at the malware
    /// prompt cancels such a download and lets that report remove it, and quit keeps its part;
    /// any other is removed at once, as no report follows.
    pub fn running(&self) -> bool {
        matches!(self, Transfer::Saving(_))
    }

    pub fn is_saving(&self) -> bool {
        matches!(self, Transfer::Saving(_) | Transfer::Resuming)
    }

    /// Saving to pausing; true when the download must now be cancelled.
    pub fn pause(&mut self) -> bool {
        match std::mem::replace(self, Transfer::Resuming) {
            Transfer::Saving(d) => {
                *self = Transfer::Pausing(d);
                true
            }
            other => {
                *self = other;
                false
            }
        }
    }

    /// Pausing to paused once the data to continue from arrived; false if it was not pausing.
    pub fn paused(&mut self, data: R) -> bool {
        match std::mem::replace(self, Transfer::Resuming) {
            Transfer::Pausing(d) => {
                *self = Transfer::Paused(d, data);
                true
            }
            other => {
                *self = other;
                false
            }
        }
    }

    /// Paused to resuming; the data to continue from, `None` if it was not paused.
    pub fn resume(&mut self) -> Option<R> {
        match std::mem::replace(self, Transfer::Resuming) {
            Transfer::Paused(_, data) => Some(data),
            other => {
                *self = other;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_plain_web_get_can_be_tried_again() {
        let retry = |method, url: &str| super::retry_url(method, url::Url::parse(url).ok().as_ref()).map(String::from);
        assert_eq!(retry("GET", "https://u:p@a.test/f.zip?x=1").as_deref(), Some("https://a.test/f.zip?x=1"));
        assert_eq!(retry("get", "http://a.test/f").as_deref(), Some("http://a.test/f"));
        for (method, url) in
            [("POST", "https://a.test/f"), ("", "https://a.test/f"), ("GET", "blob:https://a.test/x"), ("GET", "data:text/plain,x"), ("GET", "")]
        {
            assert_eq!(retry(method, url), None, "{method} {url}");
        }
    }

    #[test]
    fn a_stopped_chromium_download_says_why() {
        assert_eq!(super::interrupted(3), "There is not enough space on the disk.");
        assert_eq!(super::interrupted(22), "The connection was lost.");
        assert_eq!(super::interrupted(34), "The site did not allow this download.");
        assert_eq!(super::interrupted(0), "The download did not finish.");
    }

    #[test]
    fn a_run_on_its_own_data_folder_downloads_into_it() {
        let data = tempfile::tempdir().unwrap();
        let platform = Some(std::path::PathBuf::from("home/Downloads"));
        assert_eq!(super::folder_in(None, platform.clone()), platform);
        assert_eq!(super::folder_in(Some("".into()), platform.clone()), platform);
        let own = super::folder_in(Some(data.path().into()), platform).unwrap();
        assert_eq!(own, data.path().join("Downloads"));
        assert!(own.is_dir());
        let blocked = tempfile::tempdir().unwrap();
        std::fs::write(blocked.path().join("Downloads"), "").unwrap();
        assert_eq!(super::folder_in(Some(blocked.path().into()), Some("home/Downloads".into())), Some(blocked.path().join("Downloads")));
    }

    use super::*;

    #[test]
    #[cfg(any(target_os = "macos", windows, feature = "chromium"))]
    fn download_ids_are_never_reused() {
        let first = next_id();
        assert!(next_id() > first);
    }

    #[test]
    #[cfg(any(target_os = "macos", windows, feature = "chromium"))]
    fn reserved_paths_are_not_handed_out_twice() {
        let dir = tempfile::tempdir().unwrap();
        let first = reserve(dir.path(), "a.zip");
        let second = reserve(dir.path(), "a.zip");
        assert_eq!(first, dir.path().join("a.zip"));
        assert_eq!(second, dir.path().join("a (2).zip"));
        release(&first);
        assert_eq!(reserve(dir.path(), "a.zip"), first);
        release(&first);
        release(&second);
    }

    #[test]
    fn pdf_names_always_end_in_pdf() {
        assert_eq!(pdf_name("report.pdf"), "report.pdf");
        assert_eq!(pdf_name("Report.PDF"), "Report.PDF");
        assert_eq!(pdf_name("../x.command"), "x.command.pdf");
        assert_eq!(pdf_name(""), "download.pdf");
        let long = pdf_name(&"a".repeat(400));
        assert!(long.len() <= MAX_NAME_BYTES && long.ends_with(".pdf"));
    }

    #[test]
    fn a_shown_pdf_is_named_by_its_response_else_its_address() {
        let page = url::Url::parse("https://example.test/papers/Annual%20Report?v=2").unwrap();
        assert_eq!(shown_pdf_name(Some("q3.pdf"), Some(&page)), "q3.pdf");
        assert_eq!(shown_pdf_name(None, Some(&page)), "Annual Report.pdf");
        assert_eq!(shown_pdf_name(Some(""), Some(&url::Url::parse("https://example.test/").unwrap())), "download.pdf");
        assert_eq!(shown_pdf_name(None, None), "download.pdf");
    }

    #[cfg(windows)]
    #[test]
    fn windows_names_are_never_devices_or_invalid() {
        assert_eq!(sanitize_filename("CON"), "_CON");
        assert_eq!(sanitize_filename("nul.txt"), "_nul.txt");
        assert_eq!(sanitize_filename("com1 .tar.gz"), "_com1 .tar.gz");
        assert_eq!(sanitize_filename("a<b>c|d?.txt"), "a_b_c_d_.txt");
        assert_eq!(sanitize_filename("report. "), "report");
        assert_eq!(sanitize_filename("console.log"), "console.log");
        assert_eq!(sanitize_filename("COM¹.txt"), "_COM¹.txt");
        assert_eq!(sanitize_filename("conout$"), "_conout$");
        assert!(is_dangerous("manual.chm") && is_dangerous("x.settingcontent-ms"));
        assert!(is_dangerous("setup.lnk") && is_dangerous("x.HTA") && is_dangerous("app.msix"));
    }

    #[test]
    fn unique_path_numbers_before_extension() {
        let taken = ["/d/a.pdf", "/d/a (2).pdf", "/d/noext"];
        let exists = |p: &Path| taken.iter().any(|t| Path::new(t) == p);
        assert_eq!(unique_path(Path::new("/d"), "a.pdf", exists), Path::new("/d/a (3).pdf"));
        assert_eq!(unique_path(Path::new("/d"), "b.pdf", exists), Path::new("/d/b.pdf"));
        assert_eq!(unique_path(Path::new("/d"), "noext", exists), Path::new("/d/noext (2)"));
    }

    #[test]
    fn free_path_skips_files_links_and_downloads_in_progress() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.zip"), b"x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("missing"), dir.path().join("a (2).zip")).unwrap();
        #[cfg(not(unix))]
        std::fs::write(dir.path().join("a (2).zip"), b"x").unwrap();
        let saving = dir.path().join("a (3).zip");
        assert_eq!(free_path(dir.path(), "a.zip", |p| p == saving), dir.path().join("a (4).zip"));
        assert_eq!(free_path(dir.path(), "b.zip", |_| false), dir.path().join("b.zip"));
    }

    #[test]
    fn strips_paths_and_traversal() {
        assert_eq!(sanitize_filename("../../x"), "x");
        assert_eq!(sanitize_filename("..\\..\\evil.txt"), "evil.txt");
        assert_eq!(sanitize_filename("/etc/passwd"), "passwd");
        assert_eq!(sanitize_filename(".."), "download");
        assert_eq!(sanitize_filename(""), "download");
        assert_eq!(sanitize_filename(".hidden"), "hidden");
        assert_eq!(sanitize_filename("a:b\0c\n.txt"), "a_bc.txt");
    }

    #[test]
    fn double_extensions_and_bidi_spoofing() {
        assert!(is_dangerous("photo.jpg.app"));
        assert!(is_dangerous("Invoice.PDF.Command"));
        assert!(is_dangerous("share.afploc") && is_dangerous("server.SMBLOC") && is_dangerous("mount.nfsloc"));
        assert!(!is_dangerous("report.pdf"));
        assert!(!is_dangerous("archive.tar.gz"));
        for name in ["Tarn.AppImage", "evil.desktop", "setup.run", "pkg.deb", "pkg.rpm", "app.flatpakref", "lib.so", "app.apk"] {
            assert!(is_dangerous(name), "{name}");
        }
        let spoofed = sanitize_filename("invoice\u{202E}fdp.app");
        assert_eq!(spoofed, "invoicefdp.app");
        assert!(is_dangerous(&spoofed));
        assert_eq!(sanitize_filename("a\u{3164}b\u{E0041}.txt"), "ab.txt");
    }

    #[test]
    fn only_a_saving_transfer_waits_for_the_engine() {
        let states: [Transfer<u8, &str>; 4] = [Transfer::Saving(1), Transfer::Pausing(1), Transfer::Paused(1, "data"), Transfer::Resuming];
        assert_eq!(states.map(|t| t.running()), [true, false, false, false]);
    }

    #[test]
    fn transfers_pause_and_resume_only_in_order() {
        let mut t: Transfer<u8, &str> = Transfer::Saving(1);
        assert!(t.is_saving() && !t.paused("early") && t.resume().is_none());
        assert!(t.pause() && !t.pause());
        assert_eq!(t, Transfer::Pausing(1));
        assert!(!t.is_saving() && t.resume().is_none() && t.handle() == Some(&1));
        assert!(t.paused("data") && !t.paused("again"));
        assert_eq!(t, Transfer::Paused(1, "data"));
        assert_eq!(t.handle(), Some(&1));
        assert_eq!(t.resume(), Some("data"));
        assert_eq!(t, Transfer::Resuming);
        assert!(t.is_saving() && t.handle().is_none() && !t.pause() && t.resume().is_none());
    }

    #[test]
    fn the_first_listed_url_flags_a_download() {
        let site = |malware| crate::nav_policy::Site { malware, ..crate::nav_policy::Site::new(shield::ShieldLevel::Standard) };
        let u = |s: &str| Some(url::Url::parse(s).unwrap());
        let listed = |url: &url::Url| site(url.host_str() == Some("bad.test"));
        assert_eq!(flagged_source([u("https://ok.test/f"), None, u("https://bad.test/p")], listed), u("https://bad.test/p"));
        assert_eq!(flagged_source([u("https://ok.test/f"), None], listed), None);
        let expected = if cfg!(windows) {
            "bad.test is on the malware list. The file may harm your PC."
        } else if cfg!(target_os = "linux") {
            "bad.test is on the malware list. The file may harm your computer."
        } else {
            "bad.test is on the malware list. The file may harm your Mac."
        };
        assert_eq!(malware_warning(&u("https://bad.test/p").unwrap()), expected);
    }

    #[test]
    fn types_map_to_folders() {
        assert_eq!(folder_for("Photo.JPG"), Some("Images"));
        assert_eq!(folder_for("clip.webm"), Some("Videos"));
        assert_eq!(folder_for("song.flac"), Some("Audio"));
        assert_eq!(folder_for("paper.pdf"), Some("Documents"));
        assert_eq!(folder_for("src.tar.gz"), Some("Archives"));
        assert_eq!(folder_for("Tarn.dmg"), Some("Installers"));
        assert_eq!(folder_for("photo.jpg.app"), None);
        assert_eq!(folder_for("README"), None);
        assert_eq!(folder_for("data.bin"), None);
    }

    #[cfg(unix)]
    #[test]
    fn sorting_never_follows_a_link() {
        let root = tempfile::tempdir().unwrap();
        let downloads = root.path().join("Downloads");
        std::fs::create_dir(&downloads).unwrap();
        assert_eq!(sorted_dir(&downloads, "Images"), Some(downloads.join("Images")));
        assert!(downloads.join("Images").is_dir());
        assert_eq!(sorted_dir(&downloads, "Images"), Some(downloads.join("Images")));
        std::fs::create_dir(root.path().join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(root.path().join("elsewhere"), downloads.join("Videos")).unwrap();
        assert_eq!(sorted_dir(&downloads, "Videos"), None);
        std::fs::write(downloads.join("Audio"), b"").unwrap();
        assert_eq!(sorted_dir(&downloads, "Audio"), None);
    }

    #[test]
    fn long_names_keep_extension() {
        let name = sanitize_filename(&format!("{}.pdf", "é".repeat(300)));
        assert!(name.len() <= MAX_NAME_BYTES && name.ends_with(".pdf"));
    }
}

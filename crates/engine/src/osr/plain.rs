// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell and its pages tell each other in either engine; none of it needs Chromium.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use url::Url;

use crate::agent_scripts::Gate;
use crate::tarn_ext::{self, WorldScripts};
use crate::{Event, nav_policy};

/// What a page reports to the shell.
#[derive(Debug)]
pub enum OsrEvent {
    Title(String),
    /// A new document's address; a change within one is `Event::UrlChanged`.
    Address(String),
    /// Another site's page takes the place of the one painted last, whose picture is gone.
    Blank,
    Loading {
        loading: bool,
        back: bool,
        forward: bool,
    },
    /// The address the page has as its loading ends, sent ahead of that end.
    Shown(Url),
    /// Loading ended without a new document: the page changed its address itself, the load became a
    /// download, or it was stopped.
    Stayed {
        back: bool,
        forward: bool,
    },
    /// What every engine reports alike: prompts, blocked and failed loads, links for new tabs,
    /// downloads.
    Engine(Event),
    Cursor(Cursor),
    /// The link under the pointer, `None` when it leaves.
    Status(Option<String>),
    /// Matches of a find and the one selected, counted from 1.
    Found(usize, usize),
    /// The page asked for its menu (right click); Chromium's own stays closed.
    Menu(Box<Menu>),
    /// The page entered (`true`) or left full screen, as for a video.
    Fullscreen(bool),
    /// The fingers scroll over a native page, by points right and down.
    Swipe(SwipePhase, f32, f32),
    /// The page left a key press alone, by the code of its key (`Key::code`).
    KeyLeft(i32, Mods),
    /// The pointer drags something of the page; `None` once it let go.
    Carries(Option<Box<Carried>>),
    /// Files dropped on the page that it left alone.
    FilesLeft(Vec<PathBuf>),
}

/// Where the page's menu opened and what is under the pointer.
#[derive(Debug, Clone, Default)]
pub struct Menu {
    pub x: f32,
    pub y: f32,
    pub link: Option<String>,
    pub image: Option<String>,
    pub selection: String,
    pub editable: bool,
    /// The same place as extensions are told it.
    pub context: crate::tarn_ext::MenuContext,
}

/// The pointer shape the page asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Pointer,
    Hand,
    Text,
    Wait,
    Progress,
    Crosshair,
    Move,
    NotAllowed,
    ResizeColumn,
    ResizeRow,
    Grab,
    Grabbing,
    Help,
}

/// A frame: RGBA pixels at the device scale, `width` × `height`.
#[derive(Clone)]
pub struct PageFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl std::fmt::Debug for PageFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "PageFrame({} x {})", self.width, self.height)
    }
}

/// Held for as long as this process may touch the data, so that no second Tarn does.
pub(super) static DATA_LOCK: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// How long another process may take to let go of the data.
const LET_GO_WITHIN: Duration = Duration::from_secs(2);

/// How pages are shown; see the module's documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Native,
    Offscreen,
}

/// Makes the folder Chromium's data lives in and keeps other processes from it.
pub(super) fn hold_data(root: &Path) -> Result<PathBuf, NoStart> {
    // Chromium compares a store's folder with the canonical root.
    let root = std::fs::create_dir_all(root).and_then(|()| root.canonicalize()).map_err(|_| NoStart::NoData)?;
    // Chromium opens no cookie file under the `\\?\` form `canonicalize` gives on Windows.
    #[cfg(windows)]
    let root = root.to_str().and_then(|r| r.strip_prefix(r"\\?\")).filter(|r| r.as_bytes().get(1) == Some(&b':')).map(PathBuf::from).unwrap_or(root);
    let mut held = DATA_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_none() {
        *held = Some(lock_data(&root)?);
    }
    Ok(root)
}

/// Locks the data in `root` for this process, waiting a little for one that is quitting. Data that
/// cannot be locked, as on some network drives, stays closed: a second Tarn could damage it.
fn lock_data(root: &Path) -> Result<std::fs::File, NoStart> {
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(root.join("Lock")).map_err(|_| NoStart::NoData)?;
    let until = Instant::now() + LET_GO_WITHIN;
    loop {
        match file.try_lock().map_err(not_locked) {
            Err(NoStart::DataInUse) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            locked => return locked.map(|()| file),
        }
    }
}

fn not_locked(why: std::fs::TryLockError) -> NoStart {
    match why {
        std::fs::TryLockError::WouldBlock => NoStart::DataInUse,
        std::fs::TryLockError::Error(_) => NoStart::NoLock,
    }
}

/// Why Chromium did not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoStart {
    /// This system or account does not let Chromium's children into their sandbox.
    NoSandbox,
    /// Another running Tarn holds the same data.
    DataInUse,
    /// The data's file system cannot lock it against a second Tarn.
    NoLock,
    /// The data's folder cannot be made or written to.
    NoData,
    Failed,
}

/// Who asked for a page's first load: the user, or a page through a link opened in a new tab, which
/// is judged as that page's (S10).
pub enum By {
    User,
    Page(Option<Url>),
    /// The user, as far as this goes.
    Anyway(nav_policy::OpenedAnyway),
}

/// A mouse button, as the shell reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// Whether a key press the page left alone comes back (`OsrEvent::KeyLeft`): one with Ctrl or Alt, or a
/// key that types nothing (Escape, paging, Home, End and the arrows). `key` is its `Key::code`.
pub fn comes_back(key: i32, mods: Mods) -> bool {
    mods.ctrl || mods.alt || matches!(key, 0x1B | 0x21..=0x28)
}

/// Modifier keys held during an input event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
}

/// A key the page gets: text it types, a character pressed as a shortcut, or a named key.
#[derive(Clone, Debug)]
pub enum Key {
    Text(String),
    Shortcut(char),
    Enter,
    Backspace,
    Delete,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

impl Key {
    /// The system's own code of a named key and its Windows key code.
    pub(super) fn codes(&self) -> Option<(i32, i32)> {
        // macOS virtual key code, X11 key code, Windows scan code.
        let (codes, windows) = match self {
            Key::Enter => ((36, 36, 0x1C), 0x0D),
            Key::Backspace => ((51, 22, 0x0E), 0x08),
            Key::Delete => ((117, 119, 0x153), 0x2E),
            Key::Tab => ((48, 23, 0x0F), 0x09),
            Key::Escape => ((53, 9, 0x01), 0x1B),
            Key::Left => ((123, 113, 0x14B), 0x25),
            Key::Right => ((124, 114, 0x14D), 0x27),
            Key::Down => ((125, 116, 0x150), 0x28),
            Key::Up => ((126, 111, 0x148), 0x26),
            Key::Home => ((115, 110, 0x147), 0x24),
            Key::End => ((119, 115, 0x14F), 0x23),
            Key::PageUp => ((116, 112, 0x149), 0x21),
            Key::PageDown => ((121, 117, 0x151), 0x22),
            Key::Text(_) | Key::Shortcut(_) => return None,
        };
        let native = if cfg!(target_os = "macos") {
            codes.0
        } else if cfg!(windows) {
            // As in a key message's parameter.
            codes.2 << 16
        } else {
            codes.1
        };
        Some((native, windows))
    }

    /// The Windows key code of the key that types `c`, on Windows on the user's keyboard and elsewhere
    /// on a US one; 0 for any other character.
    #[cfg(windows)]
    pub(super) fn windows_code(c: char) -> i32 {
        // SAFETY: takes a character by value and only reads the thread's keyboard layout.
        let key = u16::try_from(u32::from(c)).map_or(-1, |c| unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW(c) });
        if key == -1 { 0 } else { i32::from(key & 0xFF) }
    }

    #[cfg(not(windows))]
    pub(super) fn windows_code(c: char) -> i32 {
        match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | ' ' => c.to_ascii_uppercase() as i32,
            ';' | ':' => 0xBA,
            '=' | '+' => 0xBB,
            ',' | '<' => 0xBC,
            '-' | '_' => 0xBD,
            '.' | '>' => 0xBE,
            '/' | '?' => 0xBF,
            '`' | '~' => 0xC0,
            '[' | '{' => 0xDB,
            '\\' | '|' => 0xDC,
            ']' | '}' => 0xDD,
            '\'' | '"' => 0xDE,
            _ => 0,
        }
    }

    /// The Windows key code the page gets for a press of this key; 0 where it has none.
    pub fn code(&self) -> i32 {
        match self {
            Key::Shortcut(c) => Key::windows_code(*c),
            Key::Text(t) => t.chars().next().map_or(0, Key::windows_code),
            named => named.codes().map_or(0, |(_, windows)| windows),
        }
    }
}

/// A page to open: whose it is, what it loads first and for whom, its size in points, its
/// extensions, what holds in it from the start, and where its events and its downloads' go.
pub struct Opening<'a> {
    pub seat: Seat,
    pub url: &'a str,
    pub by: By,
    pub size: (f32, f32),
    pub ext: Option<Extended>,
    pub rules: Rules,
    pub sink: Rc<dyn Fn(OsrEvent)>,
    pub downloads: Rc<dyn Fn(Event)>,
}

/// The profile a Chromium page belongs to and the data store it runs in, as the keys the request
/// filter, downloads and contexts know them by; empty for the one in `Default`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub(super) profile: String,
    pub(super) store: String,
}

pub(super) fn valid(uuid: &str) -> bool {
    !uuid.is_empty() && uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

impl Seat {
    /// `own` is the profile's own store and `store` the one it uses (another's when shared);
    /// `default` is the store that lives in `Default`, empty when none does.
    pub fn new(own: &str, store: &str, default: &str) -> Option<Seat> {
        let key = |uuid: &str| if uuid == default { String::new() } else { uuid.to_owned() };
        (valid(own) && valid(store)).then(|| Seat { profile: key(own), store: key(store) })
    }

    /// A profile of its own whose store is kept in memory, for a private space, a burner tab or an
    /// agent: nothing of it reaches the disk, and `forget` ends it.
    pub fn in_memory() -> Seat {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let key = format!("e:{}", NEXT.fetch_add(1, Ordering::Relaxed));
        Seat { profile: key.clone(), store: key }
    }

    /// The key `take_blocked` counts this profile's requests under.
    pub fn profile(&self) -> &str {
        &self.profile
    }
}

/// Whether pages of a seat can open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    /// Chromium is opening the store; ask again after the next `pump`.
    Opening,
    /// Not in this run: no Shield choices were set, the store was wiped or Chromium refused it.
    Unavailable,
}

/// What the pointer carries: its picture and the point of it that is under the pointer.
#[derive(Debug)]
pub struct Carried {
    pub picture: PageFrame,
    pub hotspot: (f32, f32),
}

/// What a page of a profile with extensions is made with, so its first document has them too.
pub struct Extended {
    pub gate: tarn_ext::Gate,
    pub scripts: Vec<Rc<WorldScripts>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwipePhase {
    Started,
    Moved,
    Ended,
}

/// Where a page may go and what may run in it.
#[derive(Default)]
pub struct Rules {
    /// No JavaScript and no service workers, for a site at Lockdown; it stays so for the page's life.
    pub lockdown: bool,
    /// The address is a file the user picked with Open File (`nav_policy::Source::FileOpen`).
    pub file: bool,
    pub agent_gate: Option<Gate>,
    pub refuse_downloads: bool,
    pub refuse_passkeys: bool,
    /// Requests nothing once Chromium is outdated, also while the user goes on with it (S45).
    pub stays_closed: bool,
    /// The user's scripts (S34), one `page_scripts::site_script` each.
    pub site_scripts: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_shortcut_comes_back_never_what_the_user_types() {
        let shift = Mods { shift: true, ..Mods::default() };
        for mods in [Mods::default(), shift] {
            let text = |t: String| Key::Text(t);
            let typed = (' '..='~').map(|c| text(c.into())).chain([text("é".into()), Key::Enter, Key::Backspace, Key::Delete, Key::Tab]);
            for key in typed {
                assert!(!comes_back(key.code(), mods), "{key:?}");
            }
            for key in [Key::Escape, Key::PageUp, Key::PageDown, Key::Home, Key::End, Key::Left, Key::Right, Key::Up, Key::Down] {
                assert!(comes_back(key.code(), mods), "{key:?}");
            }
        }
        for mods in [Mods { ctrl: true, ..Mods::default() }, Mods { alt: true, ..shift }] {
            assert!(comes_back(Key::Shortcut('f').code(), mods));
        }
    }

    #[test]
    fn a_second_tarn_is_kept_from_the_data_until_the_first_lets_go() {
        let root = tempfile::tempdir().unwrap();
        let first = lock_data(root.path()).unwrap();
        assert_eq!(lock_data(root.path()).err(), Some(NoStart::DataInUse));
        drop(first);
        assert!(lock_data(root.path()).is_ok());
    }

    #[test]
    fn data_that_cannot_be_locked_or_written_stays_closed() {
        for kind in [std::io::ErrorKind::Unsupported, std::io::ErrorKind::Other] {
            assert_eq!(not_locked(std::fs::TryLockError::Error(kind.into())), NoStart::NoLock);
        }
        let file = tempfile::NamedTempFile::new().unwrap();
        assert_eq!(hold_data(file.path()).err(), Some(NoStart::NoData));
    }
}

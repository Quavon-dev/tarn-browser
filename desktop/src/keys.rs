//! Every command a shortcut can run, its default keys, and the user's bindings. Rune's `Keymap`
//! runs them before any text field sees the keys, so they work wherever focus is.

use rune::{KeySequence, Keymap, MenuItem, Shortcut};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::enum_variant_names)]
pub enum Command {
    BurnerTab,
    SetUp,
    BookmarkPage,
    BookmarkAll,
    SaveForLater,
    ShowBookmarks,
    ShowHistory,
    ShowDownloads,
    ImportData,
    ClearHistory,
    Reader,
    PictureInPicture,
    Screenshot,
    ScreenshotArea,
    ScreenshotFull,
    SavePdf,
    OpenFile,
    Share,
    QrCode,
    NewFolder,
    NewGroup,
    CleanUp,
    CloseOthers,
    CloseBelow,
    AddToGroup,
    RecentTab,
    RecentTabBack,
    FindInTabs,
    ToggleSplit,
    RotateSplit,
    SwapPanes,
    LeaveSplit,
    NextPane,
    PreviousPane,
    HoverCards,
    UnreadDots,
    DimSleeping,
    UndoClose,
    RenameTab,
    ResetTitle,
    CloseDuplicates,
    CloseAll,
    SleepOthers,
    MoveToSpace,
    ReturnPinned,
    SetPinned,
    Recent,
    ReloadOrigin,
    Stop,
    FindNext,
    FindPrevious,
    CopyClean,
    CopyMarkdown,
    CopyTitle,
    Shortcuts,
    EditSpace,
    DeleteSpace,
    HideSpace,
    NewProfile,
    EditProfile,
    SiteSettings,
    PauseSite,
    DarkSite,
    PrivacySettings,
    MuteSite,
    SiteDefault,
    SiteStandard,
    SiteStrict,
    SiteLockdown,
    BackHistory,
    ForwardHistory,
    ClearSite,
    DeleteProfile,
    NewTab,
    EditAddress,
    CommandBar,
    CloseTab,
    ReopenTab,
    NextTab,
    PreviousTab,
    ToggleSidebar,
    NextSpace,
    PreviousSpace,
    Back,
    Forward,
    Reload,
    Find,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    PinTab,
    MuteTab,
    PrivateSpace,
    Print,
    Settings,
}

pub struct Spec {
    pub command: Command,
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    /// Rune key syntax; `mod` is ⌘ on macOS and Ctrl elsewhere.
    pub default: &'static str,
}

pub const ALL: &[Spec] = &[
    Spec { command: Command::NewTab, id: "tarn.new-tab", title: "New Tab", group: "Tabs", default: "mod+t" },
    Spec { command: Command::CloseTab, id: "tarn.close-tab", title: "Close Tab", group: "Tabs", default: "mod+w" },
    Spec { command: Command::ReopenTab, id: "tarn.reopen-tab", title: "Reopen Closed Tab", group: "Tabs", default: "mod+shift+t" },
    Spec { command: Command::NextTab, id: "tarn.next-tab", title: "Next Tab", group: "Tabs", default: "mod+alt+down" },
    Spec { command: Command::PreviousTab, id: "tarn.previous-tab", title: "Previous Tab", group: "Tabs", default: "mod+alt+up" },
    Spec { command: Command::EditAddress, id: "tarn.edit-address", title: "Edit Address", group: "Navigation", default: "mod+l" },
    Spec { command: Command::CommandBar, id: "tarn.command-bar", title: "Command Bar", group: "Navigation", default: "mod+k" },
    Spec { command: Command::Back, id: "tarn.back", title: "Back", group: "Navigation", default: "mod+[" },
    Spec { command: Command::Forward, id: "tarn.forward", title: "Forward", group: "Navigation", default: "mod+]" },
    Spec { command: Command::Reload, id: "tarn.reload", title: "Reload", group: "Navigation", default: "mod+r" },
    Spec { command: Command::Find, id: "tarn.find", title: "Find in Page", group: "Page", default: "mod+f" },
    Spec { command: Command::ZoomIn, id: "tarn.zoom-in", title: "Zoom In", group: "Page", default: "mod+=" },
    Spec { command: Command::ZoomOut, id: "tarn.zoom-out", title: "Zoom Out", group: "Page", default: "mod+-" },
    Spec { command: Command::ZoomReset, id: "tarn.zoom-reset", title: "Actual Size", group: "Page", default: "mod+0" },
    Spec { command: Command::Print, id: "tarn.print", title: "Print…", group: "Page", default: "mod+p" },
    Spec { command: Command::PinTab, id: "tarn.pin-tab", title: "Pin or Unpin Tab", group: "Tabs", default: "mod+shift+d" },
    Spec { command: Command::MuteTab, id: "tarn.mute-tab", title: "Mute or Unmute Tab", group: "Tabs", default: "ctrl+m" },
    Spec { command: Command::PrivateSpace, id: "tarn.private-space", title: "Private Space", group: "Window", default: "mod+shift+n" },
    Spec { command: Command::ToggleSidebar, id: "tarn.toggle-sidebar", title: "Show or Hide Sidebar", group: "Window", default: "mod+s" },
    Spec { command: Command::NextSpace, id: "tarn.next-space", title: "Next Space", group: "Window", default: "mod+alt+right" },
    Spec { command: Command::PreviousSpace, id: "tarn.previous-space", title: "Previous Space", group: "Window", default: "mod+alt+left" },
    Spec { command: Command::Settings, id: "tarn.settings", title: "Settings", group: "Window", default: "mod+," },
    Spec { command: Command::UndoClose, id: "tarn.undo-close", title: "Undo Tab Change", group: "Tabs", default: "mod+z" },
    Spec { command: Command::ReloadOrigin, id: "tarn.reload-origin", title: "Reload Without Cache", group: "Navigation", default: "mod+shift+r" },
    Spec { command: Command::Stop, id: "tarn.stop", title: "Stop Loading", group: "Navigation", default: "mod+." },
    Spec { command: Command::FindNext, id: "tarn.find-next", title: "Find Next", group: "Page", default: "mod+g" },
    Spec { command: Command::FindPrevious, id: "tarn.find-previous", title: "Find Previous", group: "Page", default: "mod+shift+g" },
    Spec { command: Command::CopyClean, id: "tarn.copy-clean", title: "Copy Clean Link", group: "Page", default: "ctrl+mod+shift+c" },
    Spec { command: Command::Shortcuts, id: "tarn.shortcuts", title: "Keyboard Shortcuts", group: "Window", default: "mod+/" },
    Spec { command: Command::BurnerTab, id: "tarn.burner-tab", title: "Burner Tab", group: "Window", default: "mod+alt+shift+n" },
    Spec { command: Command::RecentTab, id: "tarn.recent-tab", title: "Switch to Recent Tab", group: "Tabs", default: "ctrl+tab" },
    Spec { command: Command::RecentTabBack, id: "tarn.recent-tab-back", title: "Switch to Recent Tab, Backwards", group: "Tabs", default: "ctrl+shift+tab" },
    Spec { command: Command::FindInTabs, id: "tarn.find-in-tabs", title: "Find in Tabs…", group: "Tabs", default: "mod+shift+f" },
    Spec { command: Command::ToggleSplit, id: "tarn.split", title: "Open or Close Split View", group: "Split View", default: "mod+ctrl+n" },
    Spec { command: Command::NextPane, id: "tarn.next-pane", title: "Focus Next Pane", group: "Split View", default: "mod+ctrl+]" },
    Spec { command: Command::PreviousPane, id: "tarn.previous-pane", title: "Focus Previous Pane", group: "Split View", default: "mod+ctrl+[" },
    Spec { command: Command::SwapPanes, id: "tarn.swap-panes", title: "Swap Panes", group: "Split View", default: "mod+ctrl+s" },
    Spec { command: Command::RotateSplit, id: "tarn.rotate-split", title: "Rotate Split", group: "Split View", default: "mod+ctrl+r" },
    Spec { command: Command::LeaveSplit, id: "tarn.leave-split", title: "Remove Tab from Split View", group: "Split View", default: "mod+ctrl+w" },
    Spec { command: Command::BookmarkPage, id: "tarn.bookmark", title: "Bookmark Page", group: "Library", default: "mod+d" },
    Spec { command: Command::ShowBookmarks, id: "tarn.bookmarks", title: "Show Bookmarks", group: "Library", default: "mod+alt+b" },
    Spec { command: Command::ShowHistory, id: "tarn.history", title: "Show History", group: "Library", default: "mod+y" },
    Spec { command: Command::ShowDownloads, id: "tarn.downloads", title: "Show Downloads", group: "Library", default: "mod+shift+j" },
    Spec { command: Command::Reader, id: "tarn.reader", title: "Reader", group: "Page", default: "mod+alt+r" },
    Spec { command: Command::PictureInPicture, id: "tarn.pip", title: "Picture in Picture", group: "Page", default: "ctrl+mod+p" },
    Spec { command: Command::Screenshot, id: "tarn.screenshot", title: "Take Screenshot", group: "Page", default: "mod+alt+s" },
    Spec { command: Command::OpenFile, id: "tarn.open-file", title: "Open File…", group: "Page", default: "mod+o" },
];

const UNBOUND: &[Spec] = &[
    Spec { command: Command::SetUp, id: "tarn.set-up", title: "Set Up Tarn Again…", group: "Window", default: "" },
    Spec { command: Command::BookmarkAll, id: "tarn.bookmark-all", title: "Bookmark All Tabs", group: "Library", default: "" },
    Spec { command: Command::SaveForLater, id: "tarn.save-for-later", title: "Save to Reading List", group: "Library", default: "" },
    Spec { command: Command::ImportData, id: "tarn.import", title: "Import from Another Browser…", group: "Library", default: "" },
    Spec { command: Command::ClearHistory, id: "tarn.clear-history", title: "Clear History…", group: "History", default: "" },
    Spec { command: Command::ScreenshotArea, id: "tarn.screenshot-area", title: "Capture Area…", group: "Page", default: "" },
    Spec { command: Command::ScreenshotFull, id: "tarn.screenshot-full", title: "Capture Full Page", group: "Page", default: "" },
    Spec { command: Command::SavePdf, id: "tarn.save-pdf", title: "Save Page as PDF", group: "Page", default: "" },
    Spec { command: Command::Share, id: "tarn.share", title: "Share…", group: "Page", default: "" },
    Spec { command: Command::QrCode, id: "tarn.qr-code", title: "Show QR Code", group: "Page", default: "" },
    Spec { command: Command::NewFolder, id: "tarn.new-folder", title: "New Folder", group: "Tabs", default: "" },
    Spec { command: Command::NewGroup, id: "tarn.new-group", title: "New Tab Group", group: "Tabs", default: "" },
    Spec { command: Command::AddToGroup, id: "tarn.add-to-group", title: "Add Tab to Group…", group: "Tabs", default: "" },
    Spec { command: Command::CleanUp, id: "tarn.clean-up", title: "Tidy Tabs into Groups", group: "Tabs", default: "" },
    Spec { command: Command::CloseOthers, id: "tarn.close-others", title: "Close Other Tabs", group: "Tabs", default: "" },
    Spec { command: Command::CloseBelow, id: "tarn.close-below", title: "Close Tabs Below", group: "Tabs", default: "" },
    Spec { command: Command::HoverCards, id: "tarn.hover-cards", title: "Show or Hide Tab Cards on Hover", group: "Tabs", default: "" },
    Spec { command: Command::UnreadDots, id: "tarn.unread-dots", title: "Show or Hide Unread Dots", group: "Tabs", default: "" },
    Spec { command: Command::DimSleeping, id: "tarn.dim-sleeping", title: "Dim Sleeping Tabs or Not", group: "Tabs", default: "" },
    Spec { command: Command::DeleteProfile, id: "tarn.delete-profile", title: "Delete Profile…", group: "Spaces", default: "" },
    Spec { command: Command::ClearSite, id: "tarn.clear-site", title: "Clear Site Data…", group: "Site", default: "" },
    Spec { command: Command::ForwardHistory, id: "tarn.forward-history", title: "Show Forward History", group: "History", default: "" },
    Spec { command: Command::BackHistory, id: "tarn.back-history", title: "Show Back History", group: "History", default: "" },
    Spec { command: Command::SiteLockdown, id: "tarn.site-lockdown", title: "Lockdown for Site", group: "Site", default: "" },
    Spec { command: Command::SiteStrict, id: "tarn.site-strict", title: "Strict Shield for Site", group: "Site", default: "" },
    Spec { command: Command::SiteStandard, id: "tarn.site-standard", title: "Standard Shield for Site", group: "Site", default: "" },
    Spec { command: Command::SiteDefault, id: "tarn.site-default", title: "Use Profile Shield for Site", group: "Site", default: "" },
    Spec { command: Command::MuteSite, id: "tarn.mute-site", title: "Mute or Unmute Site", group: "Site", default: "" },
    Spec { command: Command::PrivacySettings, id: "tarn.privacy-settings", title: "Privacy & Shield Settings", group: "Window", default: "" },
    Spec { command: Command::PauseSite, id: "tarn.pause-site", title: "Turn Blocking Off or On for Site", group: "Site", default: "" },
    Spec { command: Command::DarkSite, id: "tarn.dark-site", title: "Dark Mode for Site", group: "Site", default: "" },
    Spec { command: Command::SiteSettings, id: "tarn.site-settings", title: "Site Settings…", group: "Site", default: "" },
    Spec { command: Command::EditProfile, id: "tarn.edit-profile", title: "Edit Profile…", group: "Spaces", default: "" },
    Spec { command: Command::NewProfile, id: "tarn.new-profile", title: "New Profile…", group: "Spaces", default: "" },
    Spec { command: Command::HideSpace, id: "tarn.hide-space", title: "Hide or Show Space", group: "Spaces", default: "" },
    Spec { command: Command::DeleteSpace, id: "tarn.delete-space", title: "Delete Space…", group: "Spaces", default: "" },
    Spec { command: Command::EditSpace, id: "tarn.edit-space", title: "Edit Space…", group: "Spaces", default: "" },
    Spec { command: Command::RenameTab, id: "tarn.rename-tab", title: "Rename Tab…", group: "Tabs", default: "" },
    Spec { command: Command::ResetTitle, id: "tarn.reset-title", title: "Reset Title", group: "Tabs", default: "" },
    Spec { command: Command::CloseDuplicates, id: "tarn.close-duplicates", title: "Close Duplicate Tabs", group: "Tabs", default: "" },
    Spec { command: Command::CloseAll, id: "tarn.close-all", title: "Close All Tabs", group: "Tabs", default: "" },
    Spec { command: Command::SleepOthers, id: "tarn.sleep-others", title: "Sleep Other Tabs", group: "Tabs", default: "" },
    Spec { command: Command::MoveToSpace, id: "tarn.move-to-space", title: "Move Tab to Space…", group: "Tabs", default: "" },
    Spec { command: Command::ReturnPinned, id: "tarn.return-pinned", title: "Return to Pinned URL", group: "Tabs", default: "" },
    Spec { command: Command::SetPinned, id: "tarn.set-pinned", title: "Set Pinned URL to Current Page", group: "Tabs", default: "" },
    Spec { command: Command::Recent, id: "tarn.recent", title: "Recently Closed", group: "History", default: "" },
    Spec { command: Command::CopyMarkdown, id: "tarn.copy-markdown", title: "Copy Link as Markdown", group: "Page", default: "" },
    Spec { command: Command::CopyTitle, id: "tarn.copy-title", title: "Copy Title", group: "Page", default: "" },
];

pub fn specs() -> impl Iterator<Item = &'static Spec> {
    ALL.iter().chain(UNBOUND)
}

/// Keys a command had by default before another took them over; stored, they are not the user's own.
pub fn retired_default(c: Command, keys: &str) -> bool {
    matches!((c, keys), (Command::NextSpace, "ctrl+tab") | (Command::PreviousSpace, "ctrl+shift+tab"))
}

fn menu_of(c: Command) -> &'static str {
    match c {
        Command::OpenFile | Command::SavePdf | Command::Share | Command::QrCode | Command::ImportData => "File",
        Command::Reader | Command::PictureInPicture | Command::Screenshot | Command::ScreenshotArea | Command::ScreenshotFull | Command::ShowDownloads => {
            "View"
        }
        Command::BookmarkPage | Command::BookmarkAll | Command::SaveForLater | Command::ShowBookmarks => "Bookmarks",
        Command::ShowHistory | Command::ClearHistory => "History",
        Command::NewTab | Command::EditAddress | Command::CommandBar | Command::CloseTab | Command::ReopenTab | Command::PrivateSpace | Command::Print => {
            "File"
        }
        Command::Find | Command::FindNext | Command::FindPrevious | Command::CopyClean | Command::CopyMarkdown | Command::CopyTitle | Command::UndoClose => {
            "Edit"
        }
        Command::ReloadOrigin | Command::Stop | Command::ToggleSidebar | Command::Reload | Command::ZoomIn | Command::ZoomOut | Command::ZoomReset => "View",
        Command::PinTab | Command::MuteTab => "Window",
        Command::BackHistory | Command::ForwardHistory | Command::Recent | Command::Back | Command::Forward => "History",
        _ => "Window",
    }
}

pub fn spec(c: Command) -> &'static Spec {
    specs().find(|s| s.command == c).expect("every command has a spec")
}

/// The keys bound to each command, in `specs()` order; `None` is unbound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings(pub Vec<(Command, Option<String>)>);

impl Default for Bindings {
    fn default() -> Self {
        Bindings(specs().map(|s| (s.command, (!s.default.is_empty()).then(|| s.default.to_owned()))).collect())
    }
}

impl Bindings {
    pub fn get(&self, c: Command) -> Option<&str> {
        self.0.iter().find(|(k, _)| *k == c).and_then(|(_, v)| v.as_deref())
    }

    /// Binds `keys` to `c`. Whatever command had those keys loses them: one key, one command.
    pub fn set(&mut self, c: Command, keys: &str) {
        for (k, v) in &mut self.0 {
            if *k != c && v.as_deref() == Some(keys) {
                *v = None;
            }
        }
        if let Some((_, v)) = self.0.iter_mut().find(|(k, _)| *k == c) {
            *v = Some(keys.to_owned());
        }
    }

    pub fn unbind(&mut self, c: Command) {
        if let Some((_, v)) = self.0.iter_mut().find(|(k, _)| *k == c) {
            *v = None;
        }
    }

    pub fn reset(&mut self, c: Command) {
        if spec(c).default.is_empty() {
            self.unbind(c);
        } else {
            self.set(c, spec(c).default);
        }
    }

    /// The menu bar: every command with its keys. macOS sends a menu's key equivalents before the
    /// focused view, so the shortcuts work while the page has the keyboard too.
    /// The menu bar. While a shortcut is being recorded every item lets the window hear its keys
    /// first (`keys_first`), since AppKit otherwise hands a ⌘ chord to the menu before any view.
    pub fn menu(&self, recording: bool) -> Vec<MenuItem<crate::state::State>> {
        specs()
            .map(|spec| {
                let c = spec.command;
                let item = MenuItem::with_action(spec.title, move |s: &mut crate::state::State, tx| crate::views::run_command(s, c, tx)).id(spec.id);
                let item = if recording { item.keys_first() } else { item };
                let item = match c {
                    Command::Settings => item,
                    _ => item.menu(menu_of(c)),
                };
                match self.get(c).and_then(|k| k.parse::<Shortcut>().ok()) {
                    Some(k) => item.key_equivalent(k),
                    None => item,
                }
            })
            .collect()
    }

    pub fn keymap(&self) -> Keymap {
        self.0.iter().filter_map(|(c, keys)| Some((spec(*c).id, keys.as_deref()?))).fold(Keymap::new(), |km, (id, keys)| km.bind(keys, id))
    }
}

/// How the keys read on this platform: "⌘T" on macOS, "Ctrl+T" elsewhere.
pub fn label(keys: &str) -> String {
    KeySequence::parse(keys).map(|k| k.label()).unwrap_or_else(|_| keys.to_owned())
}

/// The Rune key syntax for a chord pressed while recording, read from the physical key so it
/// does not depend on what the layout types under ⌥ or ⇧. `None` for a key that cannot be a
/// shortcut on its own (a letter without a modifier).
pub fn from_physical(key: rune::PhysicalKeyCode, m: rune::Mods) -> Option<String> {
    let name = rune::Shortcut::from_physical_key(key, rune::Mods::default()).ok()?.to_string();
    let key = match name.as_str() {
        "minus" => "-",
        "equal" => "=",
        "comma" => ",",
        "period" => ".",
        "slash" => "/",
        "semicolon" => ";",
        "quote" => "'",
        "bracketleft" => "[",
        "bracketright" => "]",
        "backslash" => "\\",
        "backquote" => "`",
        other => other,
    };
    let mut parts: Vec<&str> = Vec::new();
    // The defaults' order (mod, ctrl, alt, shift): the same chord is then the same string, so
    // taking another command's keys finds it.
    if m.cmd {
        parts.push("mod");
    }
    if m.ctrl && (cfg!(target_os = "macos") || !m.cmd) {
        parts.push("ctrl");
    }
    if m.alt {
        parts.push("alt");
    }
    if m.shift {
        parts.push("shift");
    }
    if parts.is_empty() && !(key.len() > 1 && key.starts_with('f')) {
        return None;
    }
    parts.push(key);
    let keys = parts.join("+");
    KeySequence::parse(&keys).ok().map(|_| keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_chords_read_as_bindings() {
        use rune::{Mods, PhysicalKeyCode as K};
        let cmd = Mods { cmd: true, ..Mods::default() };
        assert_eq!(from_physical(K::KeyT, cmd).as_deref(), Some("mod+t"));
        assert_eq!(from_physical(K::Equal, cmd).as_deref(), Some("mod+="));
        assert_eq!(from_physical(K::KeyN, Mods { shift: true, ..cmd }).as_deref(), Some("mod+shift+n"));
        assert_eq!(from_physical(K::KeyT, Mods::default()), None);
        assert_eq!(from_physical(K::F5, Mods::default()).as_deref(), Some("f5"));
    }

    #[test]
    fn every_default_parses_and_no_two_commands_share_keys() {
        for s in ALL {
            assert!(KeySequence::parse(s.default).is_ok(), "{}", s.default);
        }
        let mut keys: Vec<_> = ALL.iter().map(|s| s.default).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), ALL.len());
    }

    #[test]
    fn taking_another_commands_keys_unbinds_it() {
        let mut b = Bindings::default();
        b.set(Command::Reload, "mod+t");
        assert_eq!((b.get(Command::Reload), b.get(Command::NewTab)), (Some("mod+t"), None));
        b.reset(Command::NewTab);
        assert_eq!((b.get(Command::NewTab), b.get(Command::Reload)), (Some("mod+t"), None));
    }
}

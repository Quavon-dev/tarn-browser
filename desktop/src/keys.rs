// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every command a shortcut can run, its default keys, and the user's bindings. Rune's `Keymap`
//! runs them before any text field sees the keys, so they work wherever focus is.

use browser_core::shortcuts::{self, CtrlTab, Keyboard, already_used};
use rune::{KeySequence, Keymap, MenuItem};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::enum_variant_names)]
pub enum Command {
    Themes,
    AddTheme,
    TabsOnTop,
    GesturesBar,
    SidebarChats,
    SidebarBookmarks,
    BookmarksBar,
    ShowLibrary,
    ReadingList,
    DuplicateTab,
    CopyLink,
    LiveSource,
    StopLive,
    RefreshClips,
    ToastAction,
    NextBackdrop,
    NextEffect,
    LiquidGlass,
    GlassStyle,
    SpaceTheme,
    CheckForUpdates,
    RestartToUpdate,
    SyncSettings,
    SyncNow,
    Assistant,
    AskPage,
    AskVoice,
    NewChat,
    GroupWithAssistant,
    TidyTitles,
    AiSettings,
    StopAgent,
    StopOutdated,
    Inspector,
    /// Only macOS lets Tarn place Chromium's inspector.
    #[cfg(target_os = "macos")]
    MoveInspector,
    ViewSource,
    Measure,
    DeviceSize,
    LocalServers,
    DeveloperTools,
    BurnerTab,
    SetUp,
    BookmarkPage,
    BookmarkAll,
    SaveForLater,
    ShowBookmarks,
    ShowHistory,
    ShowDownloads,
    ImportData,
    ImportBookmarks,
    ExportBookmarks,
    ClearHistory,
    ShowNotes,
    NewNote,
    ShowSnippets,
    NewSnippet,
    ShowEasels,
    NewEasel,
    ClipToEasel,
    ShowSnapshots,
    SaveSnapshot,
    ShowMemory,
    ShowArchived,
    AddQuickLink,
    ToggleQuickLinks,
    NewWindow,
    #[cfg(target_os = "macos")]
    NewChromiumWindow,
    ZoomWindow,
    #[cfg(target_os = "macos")]
    BringAllToFront,
    PrivateWindow,
    BurnerWindow,
    CloseWindow,
    #[cfg(not(target_os = "macos"))]
    Quit,
    TabToWindow,
    NextRegion,
    PreviousRegion,
    NewSpace,
    ShareSpace,
    ShareSpaces,
    ImportSpace,
    DeveloperProfile,
    ExportProfile,
    DeleteProfileData,
    DefaultBrowser,
    LiveFolder,
    Reader,
    PictureInPicture,
    Screenshot,
    ScreenshotArea,
    ScreenshotFull,
    SavePdf,
    OpenFile,
    Extensions,
    InstallExtension,
    CloseSidePanel,
    Share,
    QrCode,
    ZapElement,
    ScreenshotElement,
    InsertSnippet,
    #[cfg(target_os = "macos")]
    FillPassword,
    ReadAloud,
    KeepPeek,
    OpenInTarn,
    PlayPause,
    ShowPlaying,
    TranslatePage,
    AllTabs,
    SwipeGestures,
    AutoPictureInPicture,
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
    AutoHideSidebar,
    SidebarCalendar,
    HideToolbar,
    CompactToolbar,
    SidebarToolbar,
    FullScreen,
    FavoritesEverywhere,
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
    SeparateSignIns,
    DeleteSpace,
    HideSpace,
    NewProfile,
    EditProfile,
    SiteSettings,
    PauseSite,
    DarkSite,
    EditSiteScript,
    PrivacySettings,
    ManageProfiles,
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
    ClosePrivateSpace,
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

/// The Mac's keys, or another system's, where Ctrl is what ⌘ is on the Mac and cannot join it.
const fn per_system(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

pub const ALL: &[Spec] = &[
    Spec { command: Command::NewWindow, id: "tarn.new-window", title: "New Window", group: "Window", default: "mod+n" },
    Spec { command: Command::CloseWindow, id: "tarn.close-window", title: "Close Window", group: "Window", default: "mod+shift+w" },
    #[cfg(not(target_os = "macos"))]
    Spec { command: Command::Quit, id: "tarn.quit", title: "Quit Tarn", group: "Window", default: "mod+q" },
    Spec { command: Command::NextRegion, id: "tarn.next-region", title: "Focus Next Region", group: "Window", default: "f6" },
    Spec { command: Command::PreviousRegion, id: "tarn.previous-region", title: "Focus Previous Region", group: "Window", default: "shift+f6" },
    Spec { command: Command::NewTab, id: "tarn.new-tab", title: "New Tab", group: "Tabs", default: "mod+t" },
    Spec { command: Command::CloseTab, id: "tarn.close-tab", title: "Close Tab", group: "Tabs", default: "mod+w" },
    Spec { command: Command::ReopenTab, id: "tarn.reopen-tab", title: "Reopen Closed Tab", group: "Tabs", default: "mod+shift+t" },
    Spec { command: Command::NextTab, id: "tarn.next-tab", title: "Next Tab", group: "Tabs", default: "ctrl+pagedown" },
    Spec { command: Command::PreviousTab, id: "tarn.previous-tab", title: "Previous Tab", group: "Tabs", default: "ctrl+pageup" },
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
    Spec { command: Command::PinTab, id: "tarn.pin-tab", title: "Pin or Unpin Tab", group: "Tabs", default: "mod+d" },
    Spec { command: Command::MuteTab, id: "tarn.mute-tab", title: "Mute or Unmute Tab", group: "Tabs", default: "ctrl+m" },
    Spec { command: Command::PrivateSpace, id: "tarn.private-space", title: "Private Space", group: "Window", default: "mod+shift+n" },
    Spec { command: Command::ToggleSidebar, id: "tarn.toggle-sidebar", title: "Show or Hide Sidebar", group: "Window", default: "mod+s" },
    Spec {
        command: Command::FullScreen,
        id: "tarn.full-screen",
        title: "Enter or Exit Full Screen",
        group: "Window",
        default: per_system("ctrl+mod+f", "f11"),
    },
    Spec { command: Command::NextSpace, id: "tarn.next-space", title: "Next Space", group: "Window", default: "mod+alt+down" },
    Spec { command: Command::PreviousSpace, id: "tarn.previous-space", title: "Previous Space", group: "Window", default: "mod+alt+up" },
    Spec { command: Command::Settings, id: "tarn.settings", title: "Settings", group: "Window", default: "mod+," },
    Spec { command: Command::UndoClose, id: "tarn.undo-close", title: "Undo Tab Change", group: "Tabs", default: "mod+z" },
    Spec { command: Command::ReloadOrigin, id: "tarn.reload-origin", title: "Reload Without Cache", group: "Navigation", default: "mod+shift+r" },
    Spec { command: Command::Stop, id: "tarn.stop", title: "Stop Loading", group: "Navigation", default: "mod+." },
    Spec { command: Command::FindNext, id: "tarn.find-next", title: "Find Next", group: "Page", default: "mod+g" },
    Spec { command: Command::FindPrevious, id: "tarn.find-previous", title: "Find Previous", group: "Page", default: "mod+shift+g" },
    Spec {
        command: Command::CopyClean,
        id: "tarn.copy-clean",
        title: "Copy Clean Link",
        group: "Page",
        default: per_system("ctrl+mod+shift+c", "mod+alt+shift+c"),
    },
    Spec { command: Command::Shortcuts, id: "tarn.shortcuts", title: "Keyboard Shortcuts", group: "Window", default: "mod+/" },
    Spec { command: Command::BurnerTab, id: "tarn.burner-tab", title: "Burner Tab", group: "Window", default: "mod+alt+shift+n" },
    Spec { command: Command::RecentTab, id: "tarn.recent-tab", title: "Tab Switcher", group: "Tabs", default: "ctrl+tab" },
    Spec { command: Command::RecentTabBack, id: "tarn.recent-tab-back", title: "Tab Switcher, Backwards", group: "Tabs", default: "ctrl+shift+tab" },
    Spec { command: Command::FindInTabs, id: "tarn.find-in-tabs", title: "Find in Tabs…", group: "Tabs", default: "mod+shift+f" },
    Spec {
        command: Command::ToggleSplit,
        id: "tarn.split",
        title: "Open or Close Split View",
        group: "Split View",
        default: per_system("mod+ctrl+n", "mod+alt+n"),
    },
    Spec { command: Command::NextPane, id: "tarn.next-pane", title: "Focus Next Pane", group: "Split View", default: per_system("mod+ctrl+]", "mod+alt+]") },
    Spec {
        command: Command::PreviousPane,
        id: "tarn.previous-pane",
        title: "Focus Previous Pane",
        group: "Split View",
        default: per_system("mod+ctrl+[", "mod+alt+["),
    },
    Spec { command: Command::SwapPanes, id: "tarn.swap-panes", title: "Swap Panes", group: "Split View", default: per_system("mod+ctrl+s", "mod+alt+s") },
    Spec { command: Command::RotateSplit, id: "tarn.rotate-split", title: "Rotate Split", group: "Split View", default: per_system("mod+ctrl+r", "mod+alt+o") },
    Spec {
        command: Command::LeaveSplit,
        id: "tarn.leave-split",
        title: "Remove Tab from Split View",
        group: "Split View",
        default: per_system("mod+ctrl+w", "mod+alt+w"),
    },
    Spec { command: Command::BookmarkPage, id: "tarn.bookmark", title: "Bookmark Page", group: "Library", default: "mod+shift+d" },
    Spec { command: Command::ShowBookmarks, id: "tarn.bookmarks", title: "Manage Bookmarks", group: "Library", default: "mod+alt+b" },
    Spec { command: Command::ShowHistory, id: "tarn.history", title: "Show History", group: "Library", default: "mod+y" },
    Spec { command: Command::ShowDownloads, id: "tarn.downloads", title: "Show Downloads", group: "Library", default: "mod+shift+j" },
    Spec { command: Command::Reader, id: "tarn.reader", title: "Reader", group: "Page", default: "mod+alt+r" },
    Spec { command: Command::PictureInPicture, id: "tarn.pip", title: "Picture in Picture", group: "Page", default: per_system("ctrl+mod+p", "mod+alt+p") },
    Spec { command: Command::Screenshot, id: "tarn.screenshot", title: "Take Screenshot", group: "Page", default: per_system("mod+alt+s", "mod+alt+shift+s") },
    Spec { command: Command::ZapElement, id: "tarn.zap-element", title: "Zap Element…", group: "Page", default: "mod+alt+k" },
    Spec { command: Command::AllTabs, id: "tarn.all-tabs", title: "Show All Tabs", group: "Tabs", default: "mod+shift+\\" },
    Spec { command: Command::KeepPeek, id: "tarn.keep-peek", title: "Open Peek as Tab", group: "Tabs", default: "mod+shift+o" },
    Spec { command: Command::OpenFile, id: "tarn.open-file", title: "Open File…", group: "Page", default: "mod+o" },
    Spec {
        command: Command::Inspector,
        id: "tarn.inspector",
        title: "Show or Hide Inspector",
        group: "Developer",
        default: per_system("mod+alt+i", "mod+shift+i"),
    },
    Spec { command: Command::ViewSource, id: "tarn.view-source", title: "View Page Source", group: "Developer", default: "mod+alt+u" },
    Spec { command: Command::Assistant, id: "tarn.assistant", title: "Open or Close Assistant", group: "Assistant", default: "shift+escape" },
    Spec { command: Command::AskPage, id: "tarn.ask-page", title: "Ask About This Page", group: "Assistant", default: "mod+alt+a" },
    Spec { command: Command::CloseAll, id: "tarn.close-all", title: "Close All Tabs", group: "Tabs", default: "mod+shift+k" },
    Spec { command: Command::NewGroup, id: "tarn.new-group", title: "New Tab Group", group: "Tabs", default: "mod+alt+g" },
    Spec { command: Command::CopyLink, id: "tarn.copy-link", title: "Copy Link", group: "Page", default: "mod+shift+c" },
    Spec {
        command: Command::CopyMarkdown,
        id: "tarn.copy-markdown",
        title: "Copy Link as Markdown",
        group: "Page",
        default: per_system("mod+alt+shift+c", "mod+alt+c"),
    },
    Spec { command: Command::ShowLibrary, id: "tarn.library", title: "Show Library", group: "Library", default: "mod+shift+a" },
    Spec { command: Command::NewSpace, id: "tarn.new-space", title: "New Space…", group: "Spaces", default: "mod+shift+s" },
    Spec { command: Command::TabsOnTop, id: "tarn.tabs-on-top", title: "Tabs on Top", group: "Window", default: "mod+alt+shift+t" },
    Spec { command: Command::BookmarksBar, id: "tarn.bookmarks-bar", title: "Bookmarks Bar", group: "Window", default: "mod+shift+b" },
];

const UNBOUND: &[Spec] = &[
    #[cfg(target_os = "macos")]
    Spec { command: Command::MoveInspector, id: "tarn.move-inspector", title: "Move Inspector to Other Side", group: "Developer", default: "" },
    Spec { command: Command::ScreenshotElement, id: "tarn.screenshot-element", title: "Capture Element…", group: "Page", default: "" },
    Spec { command: Command::InsertSnippet, id: "tarn.insert-snippet", title: "Insert Snippet…", group: "Page", default: "" },
    #[cfg(target_os = "macos")]
    Spec { command: Command::FillPassword, id: "tarn.fill-password", title: "Fill Password…", group: "Page", default: "" },
    Spec { command: Command::ReadAloud, id: "tarn.read-aloud", title: "Read Aloud or Pause", group: "Page", default: "" },
    Spec { command: Command::TranslatePage, id: "tarn.translate", title: "Translate Page", group: "Page", default: "" },
    Spec { command: Command::PlayPause, id: "tarn.play-pause", title: "Play or Pause Media", group: "Page", default: "" },
    Spec { command: Command::ShowPlaying, id: "tarn.show-playing", title: "Show Playing Tab", group: "Tabs", default: "" },
    Spec { command: Command::OpenInTarn, id: "tarn.open-in-tarn", title: "Open Mini Window in Tarn", group: "Tabs", default: "" },
    Spec { command: Command::SwipeGestures, id: "tarn.gestures", title: "Turn Swipe Gestures On or Off", group: "Window", default: "" },
    Spec {
        command: Command::AutoPictureInPicture,
        id: "tarn.auto-pip",
        title: "Turn Picture in Picture When Leaving a Tab On or Off",
        group: "Page",
        default: "",
    },
    Spec { command: Command::Extensions, id: "tarn.extensions", title: "Extensions…", group: "Extensions", default: "" },
    Spec { command: Command::InstallExtension, id: "tarn.install-extension", title: "Install Extension from File…", group: "Extensions", default: "" },
    Spec { command: Command::CloseSidePanel, id: "tarn.close-side-panel", title: "Close Side Panel", group: "Extensions", default: "" },
    Spec { command: Command::Themes, id: "tarn.themes", title: "Themes…", group: "Appearance", default: "" },
    Spec { command: Command::AddTheme, id: "tarn.add-theme", title: "Add Theme from File…", group: "Appearance", default: "" },
    Spec { command: Command::SpaceTheme, id: "tarn.space-theme", title: "Theme for This Space…", group: "Appearance", default: "" },
    Spec { command: Command::NextBackdrop, id: "tarn.next-backdrop", title: "Next Backdrop", group: "Appearance", default: "" },
    Spec { command: Command::NextEffect, id: "tarn.next-effect", title: "Next Search Bar Effect", group: "Appearance", default: "" },
    Spec { command: Command::LiquidGlass, id: "tarn.liquid-glass", title: "Turn Liquid Glass On or Off", group: "Appearance", default: "" },
    Spec { command: Command::GlassStyle, id: "tarn.glass-style", title: "Frosted or Clear Glass", group: "Appearance", default: "" },
    Spec { command: Command::CheckForUpdates, id: "tarn.check-for-updates", title: "Check for Updates…", group: "Window", default: "" },
    Spec { command: Command::RestartToUpdate, id: "tarn.restart-to-update", title: "Restart to Update", group: "Window", default: "" },
    Spec { command: Command::SyncSettings, id: "tarn.sync-settings", title: "Sync Settings", group: "Window", default: "" },
    Spec { command: Command::SyncNow, id: "tarn.sync-now", title: "Sync Now", group: "Window", default: "" },
    Spec { command: Command::AskVoice, id: "tarn.ask-voice", title: "Ask by Voice", group: "Assistant", default: "" },
    Spec { command: Command::NewChat, id: "tarn.new-chat", title: "New Chat", group: "Assistant", default: "" },
    Spec { command: Command::GroupWithAssistant, id: "tarn.group-with-assistant", title: "Group Tabs with Assistant…", group: "Assistant", default: "" },
    Spec { command: Command::TidyTitles, id: "tarn.tidy-titles", title: "Tidy Tab Titles…", group: "Assistant", default: "" },
    Spec { command: Command::AiSettings, id: "tarn.ai-settings", title: "AI Settings", group: "Assistant", default: "" },
    Spec { command: Command::StopAgent, id: "tarn.stop-agent", title: "Stop the Agent Using Tarn", group: "Assistant", default: "" },
    Spec { command: Command::StopOutdated, id: "tarn.stop-outdated", title: "Stop Using the Outdated Browser", group: "Window", default: "" },
    Spec { command: Command::PrivateWindow, id: "tarn.private-window", title: "New Private Window", group: "Window", default: "" },
    #[cfg(target_os = "macos")]
    Spec { command: Command::NewChromiumWindow, id: "tarn.new-chromium-window", title: "New Chromium Window", group: "Window", default: "" },
    Spec { command: Command::ZoomWindow, id: "tarn.zoom-window", title: "Zoom Window", group: "Window", default: "" },
    #[cfg(target_os = "macos")]
    Spec { command: Command::BringAllToFront, id: "tarn.bring-all-to-front", title: "Bring All to Front", group: "Window", default: "" },
    Spec { command: Command::BurnerWindow, id: "tarn.burner-window", title: "New Burner Window", group: "Window", default: "" },
    Spec { command: Command::TabToWindow, id: "tarn.tab-to-window", title: "Move Tab to New Window", group: "Window", default: "" },
    Spec { command: Command::DefaultBrowser, id: "tarn.default-browser", title: "Set as Default Browser…", group: "Window", default: "" },
    Spec { command: Command::LiveFolder, id: "tarn.live-folder", title: "Make Live Folder…", group: "Tabs", default: "" },
    Spec { command: Command::LiveSource, id: "tarn.live-source", title: browser_core::live_folder::OPEN_SOURCE, group: "Tabs", default: "" },
    Spec { command: Command::StopLive, id: "tarn.stop-live", title: browser_core::live_folder::STOP, group: "Tabs", default: "" },
    Spec { command: Command::DuplicateTab, id: "tarn.duplicate-tab", title: "Duplicate Tab", group: "Tabs", default: "" },
    Spec { command: Command::GesturesBar, id: "tarn.gestures-bar", title: "Gestures Bar", group: "Window", default: "" },
    Spec { command: Command::SidebarChats, id: "tarn.sidebar-chats", title: "Chats in Sidebar", group: "Window", default: "" },
    Spec { command: Command::SidebarBookmarks, id: "tarn.sidebar-bookmarks", title: "Bookmarks in Sidebar", group: "Window", default: "" },
    Spec { command: Command::ToastAction, id: "tarn.toast-action", title: "Notification Action", group: "Window", default: "" },
    Spec { command: Command::ReadingList, id: "tarn.reading-list", title: "Reading List", group: "Library", default: "" },
    Spec { command: Command::RefreshClips, id: "tarn.refresh-clips", title: browser_core::easel::REFRESH, group: "Library", default: "" },
    Spec { command: Command::ShareSpace, id: "tarn.share-space", title: "Share Space…", group: "Spaces", default: "" },
    Spec { command: Command::ShareSpaces, id: "tarn.share-spaces", title: "Share All Spaces…", group: "Spaces", default: "" },
    Spec { command: Command::ImportSpace, id: "tarn.import-space", title: "Import Space…", group: "Spaces", default: "" },
    Spec { command: Command::DeveloperProfile, id: "tarn.developer-profile", title: "Open Developer Profile", group: "Spaces", default: "" },
    Spec { command: Command::ExportProfile, id: "tarn.export-profile", title: "Export Profile Data", group: "Spaces", default: "" },
    Spec { command: Command::DeleteProfileData, id: "tarn.delete-profile-data", title: "Delete Everything in Profile…", group: "Spaces", default: "" },
    Spec { command: Command::ShowNotes, id: "tarn.notes", title: "Open Notes", group: "Library", default: "" },
    Spec { command: Command::NewNote, id: "tarn.new-note", title: "New Note", group: "Library", default: "" },
    Spec { command: Command::ShowSnippets, id: "tarn.snippets", title: "Open Snippets", group: "Library", default: "" },
    Spec { command: Command::NewSnippet, id: "tarn.new-snippet", title: "New Snippet", group: "Library", default: "" },
    Spec { command: Command::ShowEasels, id: "tarn.easels", title: "Open Easels", group: "Library", default: "" },
    Spec { command: Command::NewEasel, id: "tarn.new-easel", title: "New Easel", group: "Library", default: "" },
    Spec { command: Command::ClipToEasel, id: "tarn.clip-to-easel", title: "Clip to Easel", group: "Page", default: "" },
    Spec { command: Command::ShowSnapshots, id: "tarn.snapshots", title: "Restore Snapshot…", group: "Library", default: "" },
    Spec { command: Command::SaveSnapshot, id: "tarn.save-snapshot", title: "Save Space as Snapshot", group: "Library", default: "" },
    Spec { command: Command::ShowMemory, id: "tarn.memory", title: "Show Memory Use", group: "Library", default: "" },
    Spec { command: Command::ShowArchived, id: "tarn.archived-tabs", title: "Show Archived Tabs", group: "Library", default: "" },
    Spec { command: Command::AddQuickLink, id: "tarn.add-quick-link", title: "Add Quick Link…", group: "Library", default: "" },
    Spec { command: Command::ToggleQuickLinks, id: "tarn.quick-links", title: "Show or Hide Quick Links", group: "Library", default: "" },
    Spec { command: Command::Measure, id: "tarn.measure", title: "Measure", group: "Developer", default: "" },
    Spec { command: Command::DeviceSize, id: "tarn.device-size", title: "Next Device Size", group: "Developer", default: "" },
    Spec { command: Command::LocalServers, id: "tarn.local-servers", title: "Local Servers", group: "Developer", default: "" },
    Spec { command: Command::DeveloperTools, id: "tarn.developer-tools", title: "Turn Developer Tools On or Off", group: "Developer", default: "" },
    Spec { command: Command::SetUp, id: "tarn.set-up", title: "Set Up Tarn Again…", group: "Window", default: "" },
    Spec { command: Command::BookmarkAll, id: "tarn.bookmark-all", title: "Bookmark All Tabs", group: "Library", default: "" },
    Spec { command: Command::SaveForLater, id: "tarn.save-for-later", title: "Save to Reading List", group: "Library", default: "" },
    Spec { command: Command::ImportData, id: "tarn.import", title: "Import from Another Browser…", group: "Library", default: "" },
    Spec { command: Command::ImportBookmarks, id: "tarn.import-bookmarks", title: "Import Bookmarks from File…", group: "Library", default: "" },
    Spec { command: Command::ExportBookmarks, id: "tarn.export-bookmarks", title: "Export Bookmarks…", group: "Library", default: "" },
    Spec { command: Command::ClearHistory, id: "tarn.clear-history", title: "Clear History…", group: "History", default: "" },
    Spec { command: Command::ScreenshotArea, id: "tarn.screenshot-area", title: "Capture Area…", group: "Page", default: "" },
    Spec { command: Command::ScreenshotFull, id: "tarn.screenshot-full", title: "Capture Full Page", group: "Page", default: "" },
    Spec { command: Command::SavePdf, id: "tarn.save-pdf", title: "Save Page as PDF", group: "Page", default: "" },
    Spec { command: Command::Share, id: "tarn.share", title: "Share…", group: "Page", default: "" },
    Spec { command: Command::QrCode, id: "tarn.qr-code", title: "Show QR Code", group: "Page", default: "" },
    Spec { command: Command::NewFolder, id: "tarn.new-folder", title: "New Folder", group: "Tabs", default: "" },
    Spec { command: Command::AddToGroup, id: "tarn.add-to-group", title: "Add Tab to Group…", group: "Tabs", default: "" },
    Spec { command: Command::CleanUp, id: "tarn.clean-up", title: "Tidy Tabs into Groups", group: "Tabs", default: "" },
    Spec { command: Command::CloseOthers, id: "tarn.close-others", title: "Close Other Tabs", group: "Tabs", default: "" },
    Spec { command: Command::CloseBelow, id: "tarn.close-below", title: "Close Tabs Below", group: "Tabs", default: "" },
    Spec { command: Command::HoverCards, id: "tarn.hover-cards", title: "Show or Hide Tab Cards on Hover", group: "Tabs", default: "" },
    Spec { command: Command::FavoritesEverywhere, id: "tarn.favorites-everywhere", title: "Favorites in Every Space", group: "Spaces", default: "" },
    Spec { command: Command::AutoHideSidebar, id: "tarn.auto-hide-sidebar", title: "Hide Sidebar Automatically", group: "Window", default: "" },
    Spec { command: Command::SidebarCalendar, id: "tarn.sidebar-calendar", title: "Calendar in Sidebar", group: "Window", default: "" },
    Spec { command: Command::HideToolbar, id: "tarn.hide-toolbar", title: "Hide Toolbar", group: "Window", default: "" },
    Spec { command: Command::CompactToolbar, id: "tarn.compact-toolbar", title: "Compact Toolbar", group: "Window", default: "" },
    Spec { command: Command::SidebarToolbar, id: "tarn.sidebar-toolbar", title: "Toolbar in Sidebar", group: "Window", default: "" },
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
    Spec { command: Command::EditSiteScript, id: "tarn.edit-site-script", title: "Edit Site Script", group: "Site", default: "" },
    Spec { command: Command::SiteSettings, id: "tarn.site-settings", title: "Site Settings…", group: "Site", default: "" },
    Spec { command: Command::ManageProfiles, id: "tarn.manage-profiles", title: "Manage Profiles…", group: "Spaces", default: "" },
    Spec { command: Command::EditProfile, id: "tarn.edit-profile", title: "Edit Profile…", group: "Spaces", default: "" },
    Spec { command: Command::NewProfile, id: "tarn.new-profile", title: "New Profile…", group: "Spaces", default: "" },
    Spec { command: Command::HideSpace, id: "tarn.hide-space", title: "Hide or Show Space", group: "Spaces", default: "" },
    Spec { command: Command::ClosePrivateSpace, id: "tarn.close-private-space", title: "Close Private Space", group: "Spaces", default: "" },
    Spec { command: Command::DeleteSpace, id: "tarn.delete-space", title: "Delete Space…", group: "Spaces", default: "" },
    Spec { command: Command::EditSpace, id: "tarn.edit-space", title: "Edit Space…", group: "Spaces", default: "" },
    Spec { command: Command::SeparateSignIns, id: "tarn.separate-sign-ins", title: "Keep This Space's Sign-Ins Separate", group: "Spaces", default: "" },
    Spec { command: Command::RenameTab, id: "tarn.rename-tab", title: "Rename Tab…", group: "Tabs", default: "" },
    Spec { command: Command::ResetTitle, id: "tarn.reset-title", title: "Reset Title", group: "Tabs", default: "" },
    Spec { command: Command::CloseDuplicates, id: "tarn.close-duplicates", title: "Close Duplicate Tabs", group: "Tabs", default: "" },
    Spec { command: Command::SleepOthers, id: "tarn.sleep-others", title: "Sleep Other Tabs", group: "Tabs", default: "" },
    Spec { command: Command::MoveToSpace, id: "tarn.move-to-space", title: "Move Tab to Space…", group: "Tabs", default: "" },
    Spec { command: Command::ReturnPinned, id: "tarn.return-pinned", title: "Return to Pinned URL", group: "Tabs", default: "" },
    Spec { command: Command::SetPinned, id: "tarn.set-pinned", title: "Set Pinned URL to Current Page", group: "Tabs", default: "" },
    Spec { command: Command::Recent, id: "tarn.recent", title: "Recently Closed", group: "History", default: "" },
    Spec { command: Command::CopyTitle, id: "tarn.copy-title", title: "Copy Title", group: "Page", default: "" },
];

pub fn specs() -> impl Iterator<Item = &'static Spec> {
    ALL.iter().chain(UNBOUND)
}

/// Which of `ALL`'s defaults the stored keys were saved with; a missing or other one is older.
pub const DEFAULTS: &str = "2";

pub fn keyboard() -> Keyboard {
    match () {
        () if cfg!(target_os = "macos") => Keyboard::Apple,
        () if cfg!(target_os = "linux") => Keyboard::Linux,
        () => Keyboard::Other,
    }
}

/// The keys the user chose in Tarn's earlier shell.
pub fn earlier_choices(disk: &store::Store) -> Vec<(Command, String)> {
    let keyboard = keyboard();
    let stored = shortcuts::stored(disk);
    shortcuts::SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .filter_map(|(_, action, _)| Some((of(*action)?, shortcuts::portable(stored.get(&action.setting_key())?, keyboard)?)))
        .filter(|(_, keys)| KeySequence::parse(keys).is_ok())
        .collect()
}

/// Keys a command had before `DEFAULTS`; stored back then, they are not the user's own.
pub fn retired_default(c: Command, keys: &str) -> bool {
    match c {
        Command::NextSpace => ["ctrl+tab", "mod+alt+right"].contains(&keys),
        Command::PreviousSpace => ["ctrl+shift+tab", "mod+alt+left"].contains(&keys),
        Command::NextTab | Command::RecentTab => keys == "mod+alt+down",
        Command::PreviousTab | Command::RecentTabBack => keys == "mod+alt+up",
        Command::PinTab => keys == "mod+shift+d",
        Command::BookmarkPage => keys == "mod+d",
        Command::ZapElement => keys == "mod+shift+k",
        Command::AskPage => keys == "mod+shift+a",
        Command::CopyClean => keys == "mod+alt+c",
        Command::Screenshot => keys == "mod+alt+s",
        Command::SwapPanes => keys == "mod+alt+x",
        Command::CloseAll | Command::NewGroup | Command::CopyLink | Command::CopyMarkdown | Command::ShowLibrary | Command::NewSpace | Command::TabsOnTop => {
            keys.is_empty()
        }
        _ => false,
    }
}

/// The Dock icon's menu: windows to open without one in front.
pub fn dock() -> [MenuItem<crate::state::State>; 3] {
    [Command::NewWindow, Command::PrivateWindow, Command::BurnerWindow].map(|c| {
        let action = move |s: &mut crate::state::State, tx: &mut rune::Tx| crate::views::run_command(s, c, tx);
        MenuItem::with_action(spec(c).title, action).id(format!("dock.{}", spec(c).id)).dock()
    })
}

pub fn spec(c: Command) -> &'static Spec {
    specs().find(|s| s.command == c).expect("every command has a spec")
}

/// The command of a shortcut in the core's table.
pub fn of(a: browser_core::shortcuts::Action) -> Option<Command> {
    use browser_core::shortcuts::Action as A;
    Some(match a {
        A::NewTab => Command::NewTab,
        A::OpenLocation => Command::EditAddress,
        A::OpenFile => Command::OpenFile,
        A::CommandBar => Command::CommandBar,
        A::CloseTab => Command::CloseTab,
        A::ReopenClosedTab => Command::ReopenTab,
        A::CloseAllTabs => Command::CloseAll,
        A::NextTab => Command::NextTab,
        A::PreviousTab => Command::PreviousTab,
        A::RecentTab => Command::RecentTab,
        A::RecentTabBack => Command::RecentTabBack,
        A::TogglePin => Command::PinTab,
        A::NewGroup => Command::NewGroup,
        A::ToggleSplitView => Command::ToggleSplit,
        A::FocusNextPane => Command::NextPane,
        A::FocusPreviousPane => Command::PreviousPane,
        A::SwapPanes => Command::SwapPanes,
        A::RotateSplitLayout => Command::RotateSplit,
        A::RemoveFromSplitView => Command::LeaveSplit,
        A::Reload => Command::Reload,
        A::ReloadFromOrigin => Command::ReloadOrigin,
        A::StopLoading => Command::Stop,
        A::Back => Command::Back,
        A::Forward => Command::Forward,
        A::Find => Command::Find,
        A::FindNext => Command::FindNext,
        A::FindPrevious => Command::FindPrevious,
        A::FindInTabs => Command::FindInTabs,
        A::ZoomIn => Command::ZoomIn,
        A::ZoomOut => Command::ZoomOut,
        A::ZoomReset => Command::ZoomReset,
        A::CopyLink => Command::CopyLink,
        A::CopyCleanLink => Command::CopyClean,
        A::CopyMarkdownLink => Command::CopyMarkdown,
        A::TakeScreenshot => Command::Screenshot,
        A::ToggleReader => Command::Reader,
        A::PictureInPicture => Command::PictureInPicture,
        A::Print => Command::Print,
        A::BookmarkTab => Command::BookmarkPage,
        A::ToggleLibrary => Command::ShowLibrary,
        A::ToggleDownloads => Command::ShowDownloads,
        A::ManageBookmarks => Command::ShowBookmarks,
        A::ShowHistory => Command::ShowHistory,
        A::NewWindow => Command::NewWindow,
        A::CloseWindow => Command::CloseWindow,
        A::ToggleSidebar => Command::ToggleSidebar,
        A::ToggleTabsOnTop => Command::TabsOnTop,
        A::NewSpace => Command::NewSpace,
        A::PrivateSpace => Command::PrivateSpace,
        A::BurnerTab => Command::BurnerTab,
        A::ToggleFullScreen => Command::FullScreen,
        A::Settings => Command::Settings,
        A::ToggleShortcuts => Command::Shortcuts,
        _ => return None,
    })
}

/// The commands whose keys come before the page.
pub fn before_page() -> impl Iterator<Item = &'static Spec> {
    specs().filter(|s| s.id.strip_prefix("tarn.").is_some_and(|id| browser_core::shortcuts::BEFORE_PAGE.contains(&id)))
}

/// Keys no command may take, besides those of tabs and spaces: those of text fields and of the system.
const FIXED: &[&str] = &[
    "mod+shift+z",
    "mod+x",
    "mod+c",
    "mod+v",
    "mod+a",
    "mod+left",
    "mod+right",
    "mod+shift+left",
    "mod+shift+right",
    "mod+backspace",
    "mod+delete",
    "mod+plus",
    #[cfg(not(target_os = "macos"))]
    "f10",
    #[cfg(target_os = "macos")]
    "mod+ctrl+space",
    #[cfg(target_os = "macos")]
    "ctrl+a",
    #[cfg(target_os = "macos")]
    "ctrl+e",
    #[cfg(target_os = "macos")]
    "ctrl+k",
    #[cfg(target_os = "macos")]
    "mod+tab",
    #[cfg(target_os = "macos")]
    "mod+q",
    #[cfg(target_os = "macos")]
    "mod+h",
    #[cfg(target_os = "macos")]
    "mod+alt+h",
    #[cfg(target_os = "macos")]
    "mod+m",
];

/// Further keys of a command, which stay whatever the user binds it to.
const ALSO: &[(Command, &str)] = &[
    (Command::NextTab, "mod+alt+right"),
    (Command::PreviousTab, "mod+alt+left"),
    (Command::NextTab, "mod+shift+]"),
    (Command::PreviousTab, "mod+shift+["),
    #[cfg(not(target_os = "macos"))]
    (Command::Back, "alt+left"),
    #[cfg(not(target_os = "macos"))]
    (Command::Forward, "alt+right"),
    #[cfg(not(target_os = "macos"))]
    (Command::Reload, "f5"),
    #[cfg(not(target_os = "macos"))]
    (Command::ShowHistory, "mod+h"),
    #[cfg(not(target_os = "macos"))]
    (Command::ShowDownloads, "mod+j"),
];

fn fixed(keys: &KeySequence) -> bool {
    let numbers = (1..=9).flat_map(|n| [format!("mod+{n}"), format!("{}+{n}", per_system("ctrl", "alt"))]);
    FIXED.iter().chain(ALSO.iter().map(|(_, k)| k)).map(|k| (*k).to_owned()).chain(numbers).any(|k| KeySequence::parse(&k).is_ok_and(|k| k == *keys))
}

/// The commands that trade keys when the user chooses what ⌃Tab does.
const CTRL_TAB: [(Command, Command); 2] = [(Command::RecentTab, Command::NextTab), (Command::RecentTabBack, Command::PreviousTab)];

/// The keys bound to each command, in `specs()` order; `None` is unbound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings(pub Vec<(Command, Option<String>)>);

impl Default for Bindings {
    fn default() -> Self {
        Bindings(specs().map(|s| (s.command, (!s.default.is_empty()).then(|| s.default.to_owned()))).collect())
    }
}

/// What the choices of ⌃Tab are called: this shell's switcher shows every tab, in the sidebar's order.
pub fn ctrl_tab_words(mode: CtrlTab) -> (&'static str, &'static str) {
    match mode {
        CtrlTab::Step => (mode.label(), mode.note()),
        CtrlTab::Recent => ("Tab switcher", "Shows your tabs as cards; let go to switch."),
    }
}

impl Bindings {
    pub fn get(&self, c: Command) -> Option<&str> {
        self.0.iter().find(|(k, _)| *k == c).and_then(|(_, v)| v.as_deref())
    }

    /// What has `keys` other than `c`, as a message names it.
    pub fn user(&self, c: Command, keys: &str) -> Option<&'static str> {
        let keys = KeySequence::parse(keys).ok()?;
        if fixed(&keys) {
            return Some("a fixed shortcut");
        }
        let same = |bound: &Option<String>| bound.as_deref().and_then(|k| KeySequence::parse(k).ok()).is_some_and(|k| k == keys);
        self.0.iter().find(|(other, bound)| *other != c && same(bound)).map(|(other, _)| spec(*other).title.trim_end_matches('…'))
    }

    /// Binds `keys` to `c`. Whatever command had those keys loses them: one key, one command.
    pub fn set(&mut self, c: Command, keys: &str) {
        let taken = KeySequence::parse(keys).ok();
        for (k, v) in &mut self.0 {
            if *k != c && taken.is_some() && v.as_deref().and_then(|v| KeySequence::parse(v).ok()) == taken {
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

    pub fn ctrl_tab(&self) -> CtrlTab {
        if self.get(Command::NextTab) == Some(spec(Command::RecentTab).default) { CtrlTab::Step } else { CtrlTab::Recent }
    }

    /// Trades the keys for `mode`, unless another command has one of them. The mode already in use
    /// keeps the user's own keys.
    pub fn set_ctrl_tab(&mut self, mode: CtrlTab) -> Result<(), String> {
        let traded = || CTRL_TAB.into_iter().flat_map(|(recent, step)| [recent, step]);
        for keys in traded().map(|c| spec(c).default) {
            let mut others = self.clone();
            traded().for_each(|c| others.unbind(c));
            if let Some(user) = others.user(Command::RecentTab, keys) {
                return Err(already_used(&label(keys), user));
            }
        }
        if self.ctrl_tab() != mode {
            for (recent, step) in CTRL_TAB {
                let own = (spec(recent).default, spec(step).default);
                let (recent_keys, step_keys) = if mode == CtrlTab::Recent { own } else { (own.1, own.0) };
                self.set(recent, recent_keys);
                self.set(step, step_keys);
            }
        }
        Ok(())
    }

    /// The bound keys, `ALSO` and, while Zoom In has its own, the plus that key types with Shift and the
    /// number pad's.
    pub fn keymap(&self) -> Keymap {
        let zoom = spec(Command::ZoomIn);
        let plus = (self.get(Command::ZoomIn) == Some(zoom.default)).then_some((zoom.id, "mod+plus"));
        plus.into_iter()
            .chain(ALSO.iter().map(|(c, keys)| (spec(*c).id, *keys)))
            .chain(self.0.iter().filter_map(|(c, keys)| Some((spec(*c).id, keys.as_deref()?))))
            .fold(Keymap::new(), |km, (id, keys)| km.bind(keys, id))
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
    if m.logo && !cfg!(target_os = "macos") {
        parts.push("super");
    }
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
        let keys: std::collections::HashSet<_> = ALL.iter().map(|s| KeySequence::parse(s.default).unwrap()).collect();
        assert_eq!(keys.len(), ALL.len());
    }

    #[test]
    fn a_default_shortcut_without_ctrl_or_alt_reaches_tarn_from_a_page() {
        let plain: Vec<_> = specs()
            .map(|s| s.default)
            .chain(ALSO.iter().map(|(_, keys)| *keys))
            .filter(|k| !k.is_empty() && !k.split('+').any(|part| matches!(part, "mod" | "ctrl" | "alt" | "super")))
            .collect();
        let mut expected = vec!["f6", "shift+f6", "shift+escape"];
        if !cfg!(target_os = "macos") {
            expected.extend(["f11", "f5"]);
        }
        assert_eq!(plain.len(), expected.len(), "{plain:?}");
        assert!(expected.iter().all(|k| plain.contains(k)), "{plain:?}");
        for keys in plain.into_iter().chain(["escape"]) {
            let shift = keys.starts_with("shift+");
            let key = match keys.trim_start_matches("shift+") {
                "escape" => rune::Key::Escape,
                f => rune::Key::Function(f[1..].parse().unwrap()),
            };
            let mods = engine::osr::Mods { shift, ..Default::default() };
            assert!(crate::views::osr_key(&key).is_none_or(|k| engine::osr::comes_back(k.code(), mods)), "{keys}");
        }
    }

    #[test]
    fn the_keys_no_page_can_keep_are_those_that_leave_it() {
        let keys: Vec<_> = before_page().map(|s| s.default).collect();
        // The Mac's own menu has Quit.
        let own = ["mod+l", "mod+t", "mod+w", "mod+n", "mod+shift+w", "mod+shift+n"].into_iter().chain((!cfg!(target_os = "macos")).then_some("mod+q"));
        assert_eq!(keys.len(), own.clone().count());
        for own in own {
            assert!(keys.contains(&own), "{own}");
        }
        for page in ["mod+f", "mod+s", "mod+k", "mod+p"] {
            assert!(!keys.contains(&page), "{page}");
        }
    }

    #[test]
    fn the_keys_of_todays_app_are_the_defaults() {
        use browser_core::shortcuts::{Action as A, Keyboard, SECTIONS, default_keys};
        let mac = cfg!(target_os = "macos");
        let keyboard = if mac { Keyboard::Apple } else { Keyboard::Other };
        for (_, a, _) in SECTIONS.iter().flat_map(|(_, rows)| rows.iter()) {
            // Off the Mac full screen has the system's key, and Rotate Split's is Reader's too.
            let own = !mac && matches!(a, A::ToggleFullScreen | A::RotateSplitLayout);
            let Some(c) = of(*a).filter(|_| !own) else { continue };
            let today = default_keys(*a, keyboard).unwrap();
            assert_eq!(KeySequence::parse(spec(c).default).unwrap(), KeySequence::parse(&today).unwrap(), "{}", spec(c).title);
        }
        let b = Bindings::default();
        for (c, keys) in ALSO {
            assert!(KeySequence::parse(keys).is_ok() && !ALL.iter().any(|s| s.default == *keys), "{keys}");
            assert_eq!(b.user(*c, keys), Some("a fixed shortcut"));
        }
    }

    #[test]
    fn keys_in_use_name_what_has_them() {
        let mut b = Bindings::default();
        assert_eq!(b.user(Command::Reload, "mod+t"), Some("New Tab"));
        assert_eq!((b.user(Command::NewTab, "mod+t"), b.user(Command::NewTab, "mod+alt+shift+9")), (None, None));
        assert!(FIXED.iter().all(|k| KeySequence::parse(k).is_ok() && b.user(Command::NewTab, k) == Some("a fixed shortcut")));
        assert!(["mod+1", "mod+9", per_system("ctrl+3", "alt+3")].iter().all(|k| b.user(Command::NewTab, k).is_some()));
        assert!(specs().filter(|s| !s.default.is_empty()).all(|s| b.user(s.command, s.default).is_none()));
        b.unbind(Command::NewTab);
        assert_eq!(b.user(Command::Reload, "mod+t"), None);
    }

    #[test]
    fn ctrl_tab_steps_or_switches_and_takes_no_other_commands_keys() {
        let mut b = Bindings::default();
        assert_eq!(b.ctrl_tab(), CtrlTab::Recent);
        b.set_ctrl_tab(CtrlTab::Step).unwrap();
        assert_eq!((b.ctrl_tab(), b.get(Command::NextTab), b.get(Command::RecentTab)), (CtrlTab::Step, Some("ctrl+tab"), Some("ctrl+pagedown")));
        assert_eq!((b.get(Command::PreviousTab), b.get(Command::RecentTabBack)), (Some("ctrl+shift+tab"), Some("ctrl+pageup")));
        b.set_ctrl_tab(CtrlTab::Recent).unwrap();
        assert_eq!(b, Bindings::default());
        b.set(Command::NextTab, "mod+alt+j");
        b.set_ctrl_tab(CtrlTab::Recent).unwrap();
        assert_eq!(b.get(Command::NextTab), Some("mod+alt+j"), "choosing the mode in use keeps the user's keys");
        b.set(Command::Reload, "ctrl+pagedown");
        assert!(b.set_ctrl_tab(CtrlTab::Step).is_err_and(|why| why.contains("Reload")));
        assert_eq!((b.ctrl_tab(), b.get(Command::Reload)), (CtrlTab::Recent, Some("ctrl+pagedown")));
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

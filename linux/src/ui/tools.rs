// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use browser_core::palette;
use browser_core::toast::Countdown;
use nsh_core::file_dialog::{FileDialog, FileFilter};
use nsh_core::prelude::*;

use super::{Panel, Ui, act, read, show};
use crate::browser::spaces::SpaceCommand;
use crate::browser::{Browser, ToastAction};
use crate::controls::{body, icon_button, label, pill, small};
use crate::icons;
use crate::shortcuts::Action;
use crate::speech::{self, SPEEDS};
use crate::theme::{ROW_HEIGHT, Theme};
use nsh_core::{RevealOptions, ScrollAlignment};
use store::TabKind;
use tarn_nsh_shared::motion::Smooth;

const TOAST_TIME: Duration = Duration::from_secs(5);
/// A toast with a button stays longer, so there is time to reach it.
const ACTION_TIME: Duration = Duration::from_secs(10);
/// How often a toast under the pointer checks whether the pointer left.
const HOVER_CHECK: Duration = Duration::from_secs(1);
/// How many command rows the field lists before a `>` list scrolls.
const LISTED: f32 = 8.;
const READER_SIZES: [f32; 6] = [14., 16., 18., 20., 23., 26.];
const READER_WIDTHS: [(f32, &str); 2] = [(620., "Narrow"), (820., "Wide")];
const QR_SIZE: f32 = 204.;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Copy(String),
    PageHistory(bool),
    CloseDuplicates,
    EditSiteScript,
    ZapElement,
    CaptureArea,
    CaptureElement,
    CaptureFullPage,
    Measure,
    ToggleInspector,
    InsertSnippet,
    Reader,
    SaveForLater,
    BurnerTab,
    FindInTabs,
    GesturesBar,
    TabDeck,
    CopyLink,
    CopyCleanLink,
    CopyMarkdownLink,
    CopyTitle,
    SiteSettings,
    EditSpace,
    SeparateSignIns,
    ShareSpace,
    ShareAllSpaces,
    ImportSpace,
    ShowQrCode,
    SavePdf,
    DownloadMedia,
    DownloadAudio,
    Print,
    BookmarkAllTabs,
    SaveSnapshot,
    Snapshots,
    Memory,
    ReadingList,
    Archived,
    ImportBrowserData,
    SetUpTarn,
    SyncSettings,
    SyncNow,
    MakeLiveFolder,
    OpenLiveSource,
    StopLiveFolder,
    NewWindow,
    FullScreen,
    Key(Action),
    CloseSplit,
    Space(SpaceCommand),
    Extension(tarn_nsh_shared::extensions::CommandRow),
    DuplicateTab,
    ToggleMute,
    RenameTab,
    ResetTitle,
    ReturnToPinned,
    SetPinnedUrl,
    SleepOthers,
    StopLoading,
    GlassDesign,
    NextSearchEffect,
    NextBackdrop,
    Pref(browser_core::prefs::Switch),
    ToastAction,
    Ask,
    AskPage,
    OpenInTarn,
    CloseSidePanel,
    NewProfile,
    EditProfile,
    AutoHideSidebar,
    CompactToolbar,
    Share,
    AddQuickLink,
    ToggleQuickLinks,
    SidebarCalendar,
    Notes,
    SnippetList,
    Easels,
    RefreshLiveClips,
    ClipToEasel,
    ViewSource,
}

fn command_for(command: palette::Command) -> Option<Command> {
    use palette::Command as C;
    Some(match command {
        C::Settings => Command::Key(Action::Settings),
        C::OpenFile => Command::Key(Action::OpenFile),
        C::NewGroup => Command::Key(Action::NewGroup),
        C::BookmarkTab => Command::Key(Action::BookmarkTab),
        C::BookmarkAllTabs => Command::BookmarkAllTabs,
        C::ManageBookmarks => Command::Key(Action::ManageBookmarks),
        C::NewSpace => Command::Key(Action::NewSpace),
        C::EditSpace => Command::EditSpace,
        C::SeparateSignIns => Command::SeparateSignIns,
        C::ShareSpace => Command::ShareSpace,
        C::ShareAllSpaces => Command::ShareAllSpaces,
        C::ImportSpace => Command::ImportSpace,
        C::PrivateSpace => Command::Key(Action::PrivateSpace),
        C::BurnerTab => Command::BurnerTab,
        C::ReopenClosedTab => Command::Key(Action::ReopenClosedTab),
        C::ToastAction => Command::ToastAction,
        C::ToggleSidebar => Command::Key(Action::ToggleSidebar),
        C::TabsOnTop => Command::Key(Action::ToggleTabsOnTop),
        C::GesturesBar => Command::GesturesBar,
        C::TabDeck => Command::TabDeck,
        C::SidebarCalendar => Command::SidebarCalendar,
        C::OpenEasels => Command::Easels,
        C::RefreshLiveClips => Command::RefreshLiveClips,
        C::ClipToEasel => Command::ClipToEasel,
        C::CloseAllTabs => Command::Key(Action::CloseAllTabs),
        C::SaveSnapshot => Command::SaveSnapshot,
        C::Snapshots => Command::Snapshots,
        C::ShowDownloads => Command::Key(Action::ToggleDownloads),
        C::DownloadMedia => Command::DownloadMedia,
        C::DownloadAudio => Command::DownloadAudio,
        C::DuplicateTab => Command::DuplicateTab,
        C::CopyLink => Command::CopyLink,
        C::CopyCleanLink => Command::CopyCleanLink,
        C::TogglePin => Command::Key(Action::TogglePin),
        C::ToggleMute => Command::ToggleMute,
        C::ShowHistory => Command::Key(Action::ShowHistory),
        C::BackHistory => Command::PageHistory(true),
        C::ForwardHistory => Command::PageHistory(false),
        C::RenameTab => Command::RenameTab,
        C::ResetTitle => Command::ResetTitle,
        C::ReturnToPinned => Command::ReturnToPinned,
        C::SetPinnedUrl => Command::SetPinnedUrl,
        C::SleepOthers => Command::SleepOthers,
        C::Memory => Command::Memory,
        C::CloseDuplicates => Command::CloseDuplicates,
        C::SiteSettings => Command::SiteSettings,
        C::EditSiteScript => Command::EditSiteScript,
        C::ZapElement => Command::ZapElement,
        C::ToggleSplitView => Command::Key(Action::ToggleSplitView),
        C::FocusNextPane => Command::Key(Action::FocusNextPane),
        C::FocusPreviousPane => Command::Key(Action::FocusPreviousPane),
        C::SwapPanes => Command::Key(Action::SwapPanes),
        C::RotateSplitLayout => Command::Key(Action::RotateSplitLayout),
        C::RemoveFromSplitView => Command::Key(Action::RemoveFromSplitView),
        C::CloseSplit => Command::CloseSplit,
        C::Reader => Command::Reader,
        C::SaveForLater => Command::SaveForLater,
        C::ReadingList => Command::ReadingList,
        C::Archived => Command::Archived,
        C::TakeScreenshot => Command::Key(Action::TakeScreenshot),
        C::CaptureArea => Command::CaptureArea,
        C::CaptureElement => Command::CaptureElement,
        C::CaptureFullPage => Command::CaptureFullPage,
        C::Measure => Command::Measure,
        C::ToggleInspector => Command::ToggleInspector,
        C::InsertSnippet => Command::InsertSnippet,
        C::SavePdf => Command::SavePdf,
        C::CopyMarkdownLink => Command::CopyMarkdownLink,
        C::CopyTitle => Command::CopyTitle,
        C::ShowQrCode => Command::ShowQrCode,
        C::FindInTabs => Command::FindInTabs,
        C::ImportBrowserData => Command::ImportBrowserData,
        C::SetUpTarn => Command::SetUpTarn,
        C::NewWindow => Command::NewWindow,
        C::FullScreen => Command::FullScreen,
        C::StopLoading => Command::StopLoading,
        C::GlassDesign => Command::GlassDesign,
        C::NextSearchEffect => Command::NextSearchEffect,
        C::NextBackdrop => Command::NextBackdrop,
        C::SidebarToolbar => Command::Pref(browser_core::prefs::SIDEBAR_TOOLBAR),
        C::SidebarChats => Command::Pref(browser_core::prefs::SIDEBAR_CHATS),
        C::SidebarBookmarks => Command::Pref(browser_core::prefs::SIDEBAR_BOOKMARKS),
        C::FavoritesEverywhere => Command::Pref(browser_core::prefs::FAVORITES_EVERYWHERE),
        C::ReloadFromOrigin => Command::Key(Action::ReloadFromOrigin),
        C::CloseWindow => Command::Key(Action::CloseWindow),
        C::KeyboardShortcuts => Command::Key(Action::ToggleShortcuts),
        C::NewProfile => Command::NewProfile,
        C::EditProfile => Command::EditProfile,
        C::AutoHideSidebar => Command::AutoHideSidebar,
        C::CompactToolbar => Command::CompactToolbar,
        C::ShowLibrary => Command::Key(Action::ToggleLibrary),
        C::Share => Command::Share,
        C::ReloadInChromium | C::ReloadInWebKit | C::PictureInPicture | C::MoveInspector | C::AskByVoice | C::HideToolbar | C::FillPassword => return None,
        C::ViewSource => Command::ViewSource,
        C::AddQuickLink => Command::AddQuickLink,
        C::ToggleQuickLinks => Command::ToggleQuickLinks,
        C::OpenInTarn => Command::OpenInTarn,
        C::CloseSidePanel => Command::CloseSidePanel,
        C::SyncSettings => Command::SyncSettings,
        C::SyncNow => Command::SyncNow,
        C::MakeLiveFolder => Command::MakeLiveFolder,
        C::OpenLiveSource => Command::OpenLiveSource,
        C::StopLiveFolder => Command::StopLiveFolder,
        C::Ask => Command::Ask,
        C::AskPage => Command::AskPage,
        C::OpenNotes => Command::Notes,
        C::OpenSnippets => Command::SnippetList,
    })
}

/// Runs a palette command, as its row in the command bar does.
pub fn run_palette(ui: Ui, command: palette::Command) {
    if let Some(command) = command_for(command) {
        run(ui, command);
    }
}

pub use palette::listing;

/// The commands `query` names, leaving out those with nothing to act on, and those that toggle
/// named by what they do now.
pub fn commands(ui: Ui, query: &str) -> Vec<(String, Command)> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let Some((state, spaces)) = state(ui) else { return Vec::new() };
    let extensions = if browser_core::command::names_commands(query) { super::extensions::command_rows(ui) } else { Vec::new() };
    let extra: Vec<(String, &str)> = spaces
        .iter()
        .map(|(l, _)| (l.clone(), "space workspace"))
        .chain(extensions.iter().map(|(l, _)| (l.clone(), tarn_nsh_shared::extensions::COMMAND_KEYWORDS)))
        .collect();
    let answers = palette::answers(query).into_iter().map(|a| (a.label, Command::Copy(a.copy)));
    answers
        .chain(palette::rows(query, state, offered, &extra).into_iter().filter_map(|(label, row)| match row {
            palette::Row::Command(c) => Some((label, command_for(c)?)),
            palette::Row::Extra(ix) if ix < spaces.len() => Some((label, Command::Space(spaces[ix].1))),
            palette::Row::Extra(ix) => Some((label, Command::Extension(extensions[ix - spaces.len()].1.clone()))),
        }))
        .collect()
}

/// The empty command bar's sections, one row each, the first of a section with its heading, and
/// the address a page or tab row's icon shows.
pub fn sections(ui: Ui, history: &[store::HistoryEntry]) -> Vec<SectionRow> {
    let Some((state, _)) = state(ui) else { return Vec::new() };
    read(ui, |b| {
        let url = |id| b.model.tabs.iter().find(|t| t.id == id).map(|t| t.url.clone()).unwrap_or_default();
        let mut rows = Vec::new();
        for (section, entries) in b.palette_sections(&state, offered, history) {
            for (ix, entry) in entries.into_iter().enumerate() {
                let address = match &entry.item {
                    palette::Item::Command(_) => String::new(),
                    palette::Item::Tab(id) => url(*id),
                    palette::Item::Bookmark(u) | palette::Item::History(u) => u.clone(),
                };
                rows.push(((ix == 0).then_some(section), entry, address));
            }
        }
        rows
    })
    .unwrap_or_default()
}

pub type SectionRow = (Option<browser_core::command::Section>, palette::Entry, String);

/// The command a section row runs, and its shortcut.
pub fn section_command(ui: Ui, command: palette::Command) -> Option<(Command, Option<String>)> {
    let command = command_for(command)?;
    let keys = action(&command).and_then(|a| super::shortcut_of(ui, a));
    Some((command, keys))
}

/// The palette command a command row runs; `None` for an answer or a space row.
pub fn palette_command(command: &Command) -> Option<palette::Command> {
    palette::COMMANDS.iter().map(|(_, _, c)| *c).find(|c| command_for(*c).as_ref() == Some(command))
}

fn offered(c: palette::Command) -> bool {
    command_for(c).is_some() && (c != palette::Command::ImportBrowserData || browser_core::import::available())
}

fn state(ui: Ui) -> Option<(palette::State, Vec<(String, SpaceCommand)>)> {
    let toast = ui.snap.with_untracked(|s| s.toast.as_ref().and_then(|t| Some(format!("{} \u{2014} {}", t.action.as_ref()?.label(), t.text))));
    let (spaces, pinned, split, reopenable, duplicates, private, tab, developer, inspector, assistant, mini_window) = read(ui, |b| {
        let active = b.model.active;
        (
            b.space_commands(),
            active.and_then(|k| b.model.tab(k)).is_some_and(|t| t.kind != TabKind::Ephemeral),
            active.is_some_and(|k| b.splits.contains(k)),
            b.model.closed_tabs.newest().is_some(),
            !b.duplicate_tabs().is_empty(),
            b.model.private(),
            ActiveTab::of(b),
            b.devtools_on(),
            b.inspector_on(),
            b.model.assistant_offered(&b.core, b.model.active.and_then(|k| b.pages.get(&k)).map(|p| p.url.as_str())),
            b.mini_window(),
        )
    })?;
    let state = palette::State {
        pinned,
        split,
        reopenable,
        duplicates,
        private,
        no_tab: !tab.open,
        no_page: ui.snap.with_untracked(super::no_page),
        muted: tab.muted,
        reader: Some(tab.reader),
        separate: ui.snap.with_untracked(|s| s.separate),
        custom_title: tab.custom,
        renamable: tab.renamable,
        drifted: tab.drifted,
        returns: tab.returns,
        sleep_others: tab.sleep_others,
        unpinned: tab.unpinned,
        loading: tab.loading,
        toast,
        developer,
        inspector,
        assistant,
        mini_window,
        side_panel: ui.ext_side.with_untracked(Option::is_some),
        live_folder: active_folder(ui).map(|(_, live)| live),
        back: ui.snap.with_untracked(|s| s.can_back),
        forward: ui.snap.with_untracked(|s| s.can_forward),
        quick_links: ui.snap.with_untracked(|s| s.quick_links.is_some()),
        calendar: (crate::calendar::SOURCE_EDS.access)() != browser_core::calendar::Access::Unavailable,
        ..palette::State::default()
    };
    Some((state, spaces))
}

fn active_folder(ui: Ui) -> Option<(store::Id, bool)> {
    read(ui, |b| browser_core::live_folder::active_folder(&b.model)).flatten()
}

pub fn run(ui: Ui, command: Command) {
    ui.panel.set(Panel::None);
    match command {
        Command::Copy(text) => {
            drop(set_clipboard_text(text));
            act(ui, |b| b.show_toast_as(browser_core::toast::Tone::Success, "Copied", None));
        }
        Command::PageHistory(back) => super::page_history::ask(ui, back),
        Command::CloseDuplicates => act(ui, Browser::close_duplicates),
        Command::ViewSource => act(ui, Browser::view_source),
        Command::ZapElement => act(ui, Browser::zap_element),
        Command::OpenInTarn => super::link_peek::to_tab(ui),
        Command::CloseSidePanel => super::extensions::close_side(ui),
        Command::CaptureArea => super::capture::open(ui, tarn_nsh_shared::page_overlay::Purpose::Area),
        Command::CaptureElement => super::capture::capture_element(ui),
        Command::CaptureFullPage => act(ui, Browser::capture_full_page),
        Command::Measure => super::capture::open(ui, tarn_nsh_shared::page_overlay::Purpose::Measure),
        Command::ToggleInspector => act(ui, Browser::toggle_inspector),
        Command::InsertSnippet => open_snippets(ui),
        Command::Reader => act(ui, Browser::toggle_reader),
        Command::SaveForLater => act(ui, Browser::save_for_later),
        Command::BurnerTab => act(ui, Browser::open_burner),
        Command::FindInTabs => open_find_tabs(ui),
        Command::CopyLink => copy_link(ui, false),
        Command::CopyCleanLink => copy_link(ui, true),
        Command::CopyMarkdownLink => copy_page(ui, true),
        Command::CopyTitle => copy_page(ui, false),
        Command::SiteSettings => show(ui, Panel::Shield),
        Command::EditSiteScript => edit_site_script(ui),
        Command::EditSpace => show(ui, Panel::Space),
        Command::SeparateSignIns => super::library::toggle_separate(ui),
        Command::ShareSpace => {
            if let Some(key) = read(ui, |b| b.model.current_space().map(|s| (s.private, s.space.id))).flatten() {
                super::profiles::share_space(ui, key);
            }
        }
        Command::ShareAllSpaces => super::profiles::share_all_spaces(ui),
        Command::ImportSpace => super::profiles::import_space(ui),
        Command::ShowQrCode => show_qr(ui),
        Command::SavePdf => save_pdf(ui),
        Command::DownloadMedia => download_with_ytdlp(ui, Some(browser_core::ytdlp::Format::Video)),
        Command::DownloadAudio => download_with_ytdlp(ui, Some(browser_core::ytdlp::Format::Audio)),
        Command::Print => act(ui, Browser::print),
        Command::BookmarkAllTabs => super::library::bookmark_all_tabs(ui),
        Command::SaveSnapshot => act(ui, Browser::save_snapshot),
        Command::Snapshots => show(ui, Panel::Space),
        Command::Memory => show(ui, Panel::Memory),
        Command::ReadingList => show(ui, Panel::ReadingList),
        Command::Notes => show(ui, Panel::Notes),
        Command::SnippetList => show(ui, Panel::SnippetList),
        Command::Easels | Command::RefreshLiveClips => show(ui, Panel::Easels),
        Command::ClipToEasel => super::capture::clip_to_easel(ui),
        Command::Archived => show(ui, Panel::Archived),
        Command::ImportBrowserData => super::import::open(ui),
        Command::SetUpTarn => super::onboarding::reopen(ui),
        Command::SyncSettings => {
            ui.settings_pane.set(tarn_nsh_shared::panes::Pane::Sync);
            show(ui, Panel::Settings);
        }
        Command::SyncNow => super::sync::run(ui, || {}),
        Command::MakeLiveFolder => {
            if let Some((id, _)) = active_folder(ui) {
                show(ui, Panel::Folder(id));
            }
        }
        Command::OpenLiveSource => {
            if let Some((id, _)) = active_folder(ui) {
                act(ui, |b| b.open_live_source(id));
            }
        }
        Command::StopLiveFolder => {
            if let Some((id, _)) = active_folder(ui) {
                act(ui, |b| b.stop_live_folder(id));
            }
        }
        Command::NewWindow => super::new_window(ui),
        Command::FullScreen => act(ui, Browser::toggle_full_screen),
        Command::StopLoading => act(ui, Browser::stop),
        Command::GlassDesign => {
            act(ui, Browser::toggle_glass_design);
            super::themes_changed();
        }
        Command::NextSearchEffect => {
            act(ui, |b| {
                if let Err(e) = browser_core::theme_library::next_effect(&b.core.disk) {
                    b.notice = Some(crate::browser::Notice::Message(e));
                }
            });
            super::themes_changed();
        }
        Command::NextBackdrop => {
            act(ui, |b| {
                if let Err(e) = browser_core::theme_library::next_backdrop(&b.core.disk) {
                    b.notice = Some(crate::browser::Notice::Message(e));
                }
            });
            super::themes_changed();
        }
        Command::Pref(switch) => super::set_pref(switch, !read(ui, |b| b.pref(switch)).unwrap_or(switch.default)),
        Command::ToastAction => take_toast_action(ui),
        Command::Ask => super::assistant::open(ui, false),
        Command::AskPage => super::assistant::open(ui, true),
        Command::Key(action) => super::run_action(ui, action),
        Command::CloseSplit => act(ui, |b| b.model.active.into_iter().for_each(|k| b.close_split(k))),
        Command::Space(c) => act(ui, |b| b.run_space_command(c)),
        Command::Extension(row) => super::extensions::run_row(ui, row),
        Command::GesturesBar => super::toggle_placement(ui, browser_core::layout::TabPlacement::Gestures),
        Command::TabDeck => act(ui, Browser::toggle_deck),
        Command::DuplicateTab => act(ui, |b| b.model.active.into_iter().for_each(|k| b.duplicate_tab(k))),
        Command::ToggleMute => act(ui, |b| b.model.active.into_iter().for_each(|k| b.toggle_site_muted(k))),
        Command::RenameTab => {
            ui.tab_menu.set(None);
            show(ui, Panel::Tab);
        }
        Command::ResetTitle => act(ui, |b| b.model.active.into_iter().for_each(|k| b.reset_tab_title(k))),
        Command::ReturnToPinned => act(ui, |b| b.model.active.into_iter().for_each(|k| b.return_to_pinned(k))),
        Command::SetPinnedUrl => act(ui, |b| b.model.active.into_iter().for_each(|k| b.set_pinned_url(k))),
        Command::SleepOthers => act(ui, |b| b.model.active.into_iter().for_each(|k| b.sleep_tabs(b.model.other_tabs(k)))),
        Command::NewProfile => super::profiles::open_profile_card(ui, None),
        Command::EditProfile => {
            if let Some(id) = read(ui, Browser::current_profile).flatten() {
                super::profiles::open_profile_card(ui, Some(id));
            }
        }
        Command::AutoHideSidebar => super::set_auto_hide_sidebar(ui),
        Command::CompactToolbar => {
            let compact = read(ui, |b| b.compact_toolbar() && !b.pref(browser_core::prefs::SIDEBAR_TOOLBAR)).unwrap_or_default();
            super::set_pref(browser_core::prefs::SIDEBAR_TOOLBAR, false);
            super::set_pref(browser_core::prefs::COMPACT_TOOLBAR, !compact);
        }
        Command::Share => show(ui, Panel::Share),
        Command::AddQuickLink => super::quick_links::open_card(ui, None),
        Command::ToggleQuickLinks => super::set_pref(browser_core::quick_links::SHOW, ui.snap.with_untracked(|s| s.quick_links.is_none())),
        Command::SidebarCalendar => super::set_calendar(ui, ui.snap.with_untracked(|s| s.calendar.is_none())),
    }
}

#[derive(Default)]
struct ActiveTab {
    open: bool,
    unpinned: bool,
    renamable: bool,
    muted: Option<bool>,
    custom: bool,
    drifted: bool,
    returns: bool,
    sleep_others: bool,
    loading: bool,
    reader: bool,
}

impl ActiveTab {
    fn of(b: &Browser) -> ActiveTab {
        let unpinned = !b.model.ephemeral_keys().is_empty();
        let Some((key, tab)) = b.model.active.and_then(|k| Some((k, b.model.tab(k)?))) else { return ActiveTab { unpinned, ..ActiveTab::default() } };
        ActiveTab {
            open: true,
            unpinned,
            renamable: tab.kind != TabKind::Tile,
            muted: b.can_mute(key).then(|| b.tab_muted(key)),
            custom: !tab.custom_title.is_empty(),
            drifted: b.pinned_drift(key).is_some(),
            returns: b.return_url(key).is_some(),
            sleep_others: b.can_sleep_others(key),
            loading: b.pages.get(&key).is_some_and(|p| p.loading),
            reader: b.reader.as_ref().is_some_and(|r| r.key == key),
        }
    }
}

/// Runs a command row of the address field or the start card.
pub fn pick(ui: Ui, command: Command) {
    ui.editing.set(false);
    ui.address_ref.blur();
    ui.command.set(String::new());
    run_from_menu(ui, command);
}

/// Runs a command picked from a menu or the command bar, then perhaps names its shortcut.
pub fn run_from_menu(ui: Ui, command: Command) {
    let shortcut = action(&command).and_then(|a| Some((a, super::shortcut_of(ui, a)?)));
    run(ui, command);
    offer_hint(ui, shortcut);
}

fn offer_hint(ui: Ui, shortcut: Option<(Action, String)>) {
    let Some((action, keys)) = shortcut else { return };
    let typing = ui.editing.get_untracked() || ui.finding.get_untracked() || ui.find_tabs.get_untracked() || ui.panel.get_untracked() != Panel::None;
    act(ui, |b| b.offer_hint(browser_core::shortcuts::label(action), &keys, typing));
}

pub fn copy_link(ui: Ui, clean: bool) {
    let mut link = None;
    act(ui, |b| link = b.copy_link(clean));
    if let Some(link) = link {
        drop(set_clipboard_text(link));
    }
}

pub(super) fn tick(ui: Ui, what: &'static str, then: impl FnOnce() + 'static) {
    ui.ticked.set(Some(what));
    super::peek::later(ui, browser_core::motion::CONFIRM, move || {
        if ui.ticked.get_untracked() == Some(what) {
            ui.ticked.set(None);
            then();
        }
    });
}

pub(super) fn ticked_glyph(ui: Ui, what: &'static str, glyph: &'static str, size: f32) -> AnyElement {
    dynamic(move || {
        if ui.ticked.get() == Some(what) {
            view().text_color(Theme::accent_text()).bind_motion(&tarn_nsh_shared::motion::pop_in()).child(icons::icon(icons::CHECK, size)).into_element()
        } else {
            icons::icon(glyph, size).into_element()
        }
    })
}

pub(super) fn copy_row(ui: Ui, name: &'static str, command: Command) -> nsh_base::ButtonElement {
    let panel = ui.panel.get_untracked();
    let shortcut = action(&command).and_then(|a| Some((a, super::shortcut_of(ui, a)?)));
    let keys = shortcut.as_ref().map(|(_, k)| k.clone());
    let clean = command == Command::CopyCleanLink;
    crate::controls::row(name.to_owned(), move || {
        copy_link(ui, clean);
        offer_hint(ui, shortcut.clone());
        tick(ui, name, move || {
            if ui.panel.get_untracked() == panel {
                ui.panel.set(Panel::None);
            }
        });
    })
    .px_2()
    .gap(px(10.))
    .child(view().w(px(16.)).items_center().text_color(Theme::muted()).child(ticked_glyph(ui, name, icons::glyph(browser_core::command::glyph(name)), 15.)))
    .child(label(name.to_owned()).flex_1())
    .children(keys.map(|k| tarn_nsh_shared::controls::key_caps(&k)))
}

pub fn copy_page(ui: Ui, markdown: bool) {
    let mut text = None;
    act(ui, |b| text = b.copy_page(markdown));
    if let Some(text) = text {
        drop(set_clipboard_text(text));
    }
}

pub fn show_qr(ui: Ui) {
    let mut code = None;
    act(ui, |b| code = b.qr_code());
    if code.is_some() {
        ui.qr.set(code);
        ui.panel.set(Panel::Qr);
        act(ui, |_| {});
    }
}

fn download_with_ytdlp(ui: Ui, forced: Option<browser_core::ytdlp::Format>) {
    use browser_core::toast::Tone;
    use browser_core::ytdlp;
    let state = read(ui, |b| {
        let Some(key) = b.model.active else {
            return Err("No active tab to download.");
        };
        let Some((_, profile_id)) = b.model.profile() else {
            return Err("No active profile.");
        };
        let raw_url = b.page_url(key).map(|u| u.to_string()).unwrap_or_default();
        let lockdown = b.level_for(key, &raw_url) == shield::ShieldLevel::Lockdown;
        let enabled = b.pref(ytdlp::ENABLED);
        let format = forced.unwrap_or_else(|| if b.pref(ytdlp::AUDIO_ONLY) { ytdlp::Format::Audio } else { ytdlp::Format::Video });
        let binary = ytdlp::binary_path(&b.core.disk);
        Ok((key.private, profile_id, raw_url, b.model.burner_shown(), lockdown, enabled, format, binary))
    });
    let (private, profile_id, raw_url, burner, lockdown, enabled, format, binary) = match state {
        Some(Ok(values)) => values,
        Some(Err(message)) => {
            act(ui, |b| b.show_toast_as(Tone::Warning, message, None));
            return;
        }
        None => return,
    };
    if !ytdlp::may_use(enabled, private, burner, lockdown) {
        let message = if !enabled { ytdlp::DISABLED_MESSAGE } else { ytdlp::NOT_HERE_MESSAGE };
        act(ui, |b| b.show_toast_as(Tone::Warning, message, None));
        return;
    }
    let Some(binary) = binary else {
        act(ui, |b| b.show_toast_as(Tone::Warning, ytdlp::DISABLED_MESSAGE, None));
        return;
    };
    let url = match ytdlp::valid_url(&raw_url) {
        Ok(u) => u,
        Err(message) => {
            act(ui, |b| b.show_toast_as(Tone::Warning, message, None));
            return;
        }
    };
    let dir = crate::webview::session::downloads_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        act(ui, |b| b.show_toast_as(Tone::Warning, format!("Cannot access Downloads folder: {e}"), None));
        return;
    }
    act(ui, |b| b.show_toast_as(Tone::Success, "Starting yt-dlp download…", None));
    let url_str = url.to_string();
    let bin_path = std::path::PathBuf::from(binary);
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (tx, rx) = futures_channel::mpsc::unbounded::<Result<(std::path::PathBuf, bool), String>>();
    std::thread::spawn(move || {
        let res = ytdlp::run(&bin_path, &url_str, format, &dir, cancel, |_| {}).map(|path| {
            let quarantined = crate::webview::session::mark_origin(&path, &url_str);
            (path, quarantined)
        });
        let _ = tx.unbounded_send(res);
    });
    ui.root.run(|| {
        drop(spawn(async move {
            use futures_util::StreamExt;
            let mut rx = rx;
            if let Some(result) = rx.next().await {
                match result {
                    Ok((path, quarantined)) => {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let state = if quarantined { "finished" } else { "finished-unquarantined" };
                        let started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
                        act(ui, |b| {
                            b.core.store(private).add_download(profile_id, url.as_str(), &path.to_string_lossy(), state, started).ok();
                            let (tone, message) = browser_core::toast::finished(&name, quarantined, "origin metadata");
                            b.show_toast_as(tone, message, None);
                        });
                    }
                    Err(message) => {
                        act(ui, |b| b.show_toast_as(Tone::Warning, format!("Download failed: {message}"), None));
                    }
                }
            }
        }))
    });
}

fn save_pdf(ui: Ui) {
    let Some((key, url, name)) = read(ui, Browser::pdf_name).flatten() else { return };
    let dialog = FileDialog::new().file_name(name).filter(FileFilter::new("PDF document", ["pdf"])).directory(crate::webview::session::downloads_dir());
    ui.root.run(|| {
        drop(spawn(async move {
            if let Ok(Some(path)) = dialog.save_file().await {
                act(ui, |b| b.save_pdf(key, &url, &path));
            }
        }))
    });
}

pub fn open_find_tabs(ui: Ui) {
    ui.find_tabs.set(true);
    ui.address.set(String::new());
    ui.editing.set(true);
    ui.address_ref.focus();
    act(ui, |b| b.find_in_tabs(""));
}

pub fn expire_toast(ui: Ui) {
    let Some((serial, held, action)) = ui.snap.with_untracked(|s| s.toast.as_ref().map(|t| (t.serial, t.held, t.action.is_some()))) else { return };
    if ui.toast_timer.get_untracked() == serial || held {
        return;
    }
    ui.toast_timer.set(serial);
    ui.toast_clock.set(Some(Countdown::start(if action { ACTION_TIME } else { TOAST_TIME }, Instant::now())));
    hold_toast(ui, ui.toast_hovered.get_untracked());
    toast_timer(ui, serial, Duration::ZERO);
}

/// Ends toast `serial` once its clock runs out; the clock stands still while the pointer is on it.
fn toast_timer(ui: Ui, serial: u64, wait: Duration) {
    ui.root.run(|| {
        drop(set_timeout(wait, move || {
            if ui.toast_timer.get_untracked() != serial {
                return;
            }
            let Some(clock) = ui.toast_clock.get_untracked() else { return };
            match (clock.running(), clock.left(Instant::now())) {
                (false, _) => toast_timer(ui, serial, HOVER_CHECK),
                (true, Duration::ZERO) => act(ui, |b| b.expire_toast(serial)),
                (true, left) => toast_timer(ui, serial, left),
            }
        }))
    });
}

fn hold_toast(ui: Ui, held: bool) {
    ui.toast_hovered.set(held);
    let now = Instant::now();
    ui.toast_clock.update(|clock| {
        if let Some(clock) = clock {
            if held { clock.hold(now) } else { clock.resume(now) }
        }
    });
}

/// The toast's button, from the toast or its command row.
fn take_toast_action(ui: Ui) {
    match ui.snap.with_untracked(|s| s.toast.as_ref().and_then(|t| t.action.clone())) {
        Some(ToastAction::Reveal(path)) => drop(reveal_path(std::path::PathBuf::from(&path))),
        Some(ToastAction::UndoSort(_)) => tarn_nsh_shared::motion::resort(),
        _ => {}
    }
    act(ui, Browser::take_toast_action);
}

/// The toast, with the ones waiting behind it peeking out above, smaller and dimmer; pointing at
/// the stack spreads it and holds the toast's clock.
pub fn toast_bar(ui: Ui) -> AnyElement {
    let shown = computed(move || ui.snap.with(|s| s.toast.clone()));
    let behind = computed(move || ui.snap.with(|s| s.toasts_behind.clone()));
    let height = signal(0.);
    dynamic(move || {
        let toast = shown.get()?;
        let held = toast.held;
        let action = toast.action.map(|action| tarn_nsh_shared::controls::toast_action(action.label(), move || take_toast_action(ui)));
        let front = tarn_nsh_shared::controls::toast(toast.tone)
            .on_layout(move |b: &Bounds<Points>| height.set(b.size.height.0))
            .child(label(toast.text).flex_shrink(1.).number_of_lines(2))
            .children(action)
            .child(tarn_nsh_shared::controls::toast_close(
                move || if held { None } else { ui.toast_clock.get() },
                move || act(ui, |b| b.expire_toast(toast.serial)),
            ));
        let cards = behind.get().into_iter().enumerate().rev().map(|(ix, toast)| {
            let place = move || browser_core::motion::stacked(ix + 1, height.get(), ui.toast_hovered.get());
            tarn_nsh_shared::controls::toast(toast.tone)
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .translate_y(move || px(-place().0))
                .scale(move || place().1)
                .opacity(move || place().2)
                .smooth()
                .child(label(toast.text).flex_shrink(1.).number_of_lines(2))
        });
        let stack = view()
            .relative()
            .mt_2()
            .max_w(px(560.))
            .on_mouse_enter(move |_: &MouseEvent| hold_toast(ui, true))
            .on_mouse_leave(move |_: &MouseEvent| hold_toast(ui, false))
            .children(cards.collect::<Vec<_>>())
            .child(front);
        Some(view().flex_row().justify_center().child(tarn_nsh_shared::motion::popping_up(stack)))
    })
}

fn action(command: &Command) -> Option<Action> {
    match command {
        Command::Key(action) => Some(*action),
        Command::CopyLink => Some(Action::CopyLink),
        Command::CopyCleanLink => Some(Action::CopyCleanLink),
        Command::CopyMarkdownLink => Some(Action::CopyMarkdownLink),
        Command::Reader => Some(Action::ToggleReader),
        Command::Print => Some(Action::Print),
        Command::BurnerTab => Some(Action::BurnerTab),
        Command::FindInTabs => Some(Action::FindInTabs),
        Command::NewWindow => Some(Action::NewWindow),
        Command::CloseSplit => Some(Action::ToggleSplitView),
        _ => None,
    }
}

pub fn command_rows(ui: Ui, query: Signal<String>, opening: tarn_nsh_shared::motion::Opening) -> AnyElement {
    dynamic(move || {
        let rows = commands(ui, &query.get());
        let shown = rows.iter().any(|(_, c)| !matches!(c, Command::Copy(_)));
        let items: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(ix, (name, command))| {
                let at = element_ref();
                effect(move || {
                    if ui.picked.get() == ix + 1 {
                        at.reveal(RevealOptions::default().vertical(ScrollAlignment::Nearest));
                    }
                });
                let keys = action(&command).and_then(|a| super::shortcut_of(ui, a));
                let (glyph, detail) = match command {
                    Command::Copy(_) => (icons::COPY, Some(palette::ANSWER_DETAIL)),
                    _ => (icons::glyph(browser_core::command::glyph(&name)), None),
                };
                super::suggestion_row(name.clone(), move || pick(ui, command.clone()))
                    .bind_motion(&opening.row(ix + 1))
                    .element_ref(&at)
                    .bg(move || super::picked_fill(ui, ix + 1))
                    .child(super::row_glyph(ui, glyph, move || ix + 1))
                    .child(label(name).flex_1().truncate())
                    .children(detail.map(super::detail))
                    .children(keys.map(|k| super::row_keys(ui, &k, move || ix + 1)))
                    .into_element()
            })
            .collect();
        view()
            .flex_col()
            .children(shown.then(|| super::row_section("Commands")))
            .child(scroll().max_h(px(LISTED * (ROW_HEIGHT + 8.))).child(view().flex_col().gap(px(2.)).children(items)))
    })
}

/// Switches to the tab of `row`, and for a match in its text finds the query on it.
pub fn open_find_row(ui: Ui, row: &crate::browser::FindRow) {
    let mut query = String::new();
    act(ui, |b| query = b.open_find_row(row.key));
    close_find_tabs(ui);
    if row.text {
        ui.find.set(query.clone());
        ui.finding.set(true);
        act(ui, |b| b.find_typed(&query));
    }
}

pub fn find_rows(ui: Ui) -> View {
    let rows = each(
        move || ui.snap.with(|s| s.find_rows.iter().cloned().enumerate().collect::<Vec<_>>()),
        |(ix, r)| format!("{ix}-{}-{}", r.label, r.key.id),
        move |item, _| {
            let (_, row) = item.get_untracked();
            let picked = row.clone();
            super::suggestion_row(row.label.clone(), move || open_find_row(ui, &picked))
                .child(tarn_nsh_shared::controls::glyph_tile(icons::SEARCH, 28., Theme::control, Theme::muted))
                .child(label(row.label.clone()).flex_1().truncate())
                .child(super::detail(row.detail.clone()))
        },
    );
    let empty = move || ui.snap.with(|s| s.find_rows.is_empty()) && !ui.address.with(|a| a.trim().is_empty());
    view()
        .flex_col()
        .gap(px(2.))
        .py(px(6.))
        .child(rows)
        .child(when(empty, || view().h(px(ROW_HEIGHT)).px_4().justify_center().child(small("No tab mentions this"))))
}

pub fn close_find_tabs(ui: Ui) {
    ui.find_tabs.set(false);
    ui.editing.set(false);
    ui.address.set(String::new());
    ui.address_ref.blur();
    act(ui, |b| b.find_in_tabs(""));
}

fn open_snippets(ui: Ui) {
    let mut target = None;
    act(ui, |b| target = b.snippet_target());
    if target.is_some() {
        show(ui, Panel::Snippets);
    }
}

/// Insert Snippet's list, filtered as the user types; a choice types the snippet into the page.
pub fn snippets_panel(ui: Ui) -> AnyElement {
    let query = signal(String::new());
    let all = read(ui, Browser::snippets).unwrap_or_default();
    let field = nsh_base::input()
        .value(move || query.get())
        .on_change(move |v: &str| query.set(v.to_owned()))
        .placeholder("Filter snippets")
        .placeholder_color(Theme::faint)
        .label("Filter snippets")
        .auto_focus(true)
        .w_full()
        .px(px(8.))
        .py(px(4.))
        .rounded(px(Theme::radius_row()))
        .bg(Theme::raised())
        .border_1()
        .border_color(Theme::hairline())
        .text_color(Theme::text());
    let rows = dynamic(move || {
        if all.is_empty() {
            return Some(view().child(note(browser_core::snippets::EMPTY)));
        }
        let found = query.with(|q| browser_core::snippets::matching(q, &all).into_iter().cloned().collect::<Vec<_>>());
        let rows: Vec<AnyElement> = found
            .into_iter()
            .map(|s| {
                let body = s.body.clone();
                crate::controls::row(format!("Insert {}", s.name), move || {
                    let body = body.clone();
                    ui.panel.set(Panel::None);
                    act(ui, move |b| b.insert_snippet(&body));
                })
                .child(label(format!(";{}", s.name)).flex_none())
                .child(small(browser_core::snippets::preview(&s.body)).truncate())
                .into_element()
            })
            .collect();
        Some(view().flex_col().gap(px(2.)).children(rows))
    });
    super::panels::popover().child(super::panels::heading(ui, label("Insert Snippet"))).child(field).child(rows).into_element()
}

pub fn qr_panel(ui: Ui) -> AnyElement {
    let Some((code, host)) = ui.qr.get_untracked() else { return view().into_element() };
    super::panels::popover()
        .items_center()
        .w(px(260.))
        .self_center()
        .child(super::panels::heading(ui, small("Scan to open on a phone")).w_full())
        .child(view().p_2().rounded(px(Theme::radius_row())).bg(rgb(0xffffff)).child(tarn_nsh_shared::qr::qr_code(
            &code,
            crate::browser::tools::QUIET,
            QR_SIZE,
        )))
        .child(small(host).truncate())
        .into_element()
}

pub fn share_panel(ui: Ui) -> AnyElement {
    let (title, url, host) = ui.snap.with(|s| (s.title.clone(), s.url.clone(), s.host.clone()));
    if host.is_empty() {
        return super::panels::popover().child(super::panels::heading(ui, note("This page has no link to share."))).into_element();
    }
    let header = view()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .pb_2()
        .border_b_1()
        .border_color(Theme::hairline())
        .child(super::site_tile(ui, &host, 28.))
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .child(label(if title.is_empty() { host.clone() } else { title }).font_weight(FontWeight::SEMIBOLD).truncate())
                .child(small(url.trim_start_matches("https://").to_owned()).text_color(Theme::faint()).truncate()),
        )
        .child(icon_button(icons::CLOSE, "Close", move || show(ui, Panel::None)));
    let item = |name: &'static str, command: Command, action: Option<Action>| {
        super::panels::menu_row(name, action.and_then(|a| super::shortcut_of(ui, a)), move || run_from_menu(ui, command.clone()))
    };
    super::panels::popover()
        .gap_1()
        .p_2()
        .child(header.px_2().pt_1())
        .child(copy_row(ui, "Copy Link", Command::CopyLink))
        .child(copy_row(ui, "Copy Clean Link", Command::CopyCleanLink))
        .child(item("Show QR Code", Command::ShowQrCode, None))
        .child(
            view().flex_col().gap_1().pt_1().border_t_1().border_color(Theme::hairline()).child(item("Save Page as PDF", Command::SavePdf, None)).child(item(
                "Print…",
                Command::Print,
                Some(Action::Print),
            )),
        )
        .into_element()
}

pub fn reader_view(ui: Ui) -> AnyElement {
    when(
        move || ui.snap.with(|s| s.reader.is_some()) && ui.panel.get() == Panel::None && !ui.editing.get(),
        move || {
            dynamic(move || {
                let reader = ui.snap.with(|s| s.reader.clone())?;
                let (size, width, speed) = (ui.reader_size.get(), ui.reader_width.get(), ui.reader_speed.get());
                let size_px = READER_SIZES[size];
                let (speaking, paused) = (ui.speaking.get(), ui.speech_paused.get());
                let mut tools = view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(pill("A−", move || ui.reader_size.update(|s| *s = s.saturating_sub(1))))
                    .child(pill("A+", move || ui.reader_size.update(|s| *s = (*s + 1).min(READER_SIZES.len() - 1))))
                    .child(crate::controls::segmented(
                        "reader-width",
                        READER_WIDTHS.iter().enumerate().map(|(ix, (_, n))| (ix, (*n).to_owned())).collect(),
                        width,
                        move |ix| ui.reader_width.set(ix),
                    ));
                if speech::available() {
                    let (full, key) = (reader.text(), reader.key);
                    let label = match (speaking, paused) {
                        (false, _) => "Read Aloud",
                        (true, Some(_)) => "Resume",
                        (true, None) => "Pause",
                    };
                    tools = tools
                        .child(pill(label, move || {
                            let from = match (ui.speaking.get_untracked(), ui.speech_paused.get_untracked()) {
                                (true, None) => {
                                    ui.speech_paused.set(Some((key, speech::heard())));
                                    return speech::stop();
                                }
                                (_, paused) => paused.filter(|(k, _)| *k == key).map_or(0, |(_, at)| at),
                            };
                            ui.speech_paused.set(None);
                            if speech::speak(&full, from, SPEEDS[ui.reader_speed.get_untracked()]) {
                                ui.speaking.set(true);
                            } else {
                                ui.speaking.set(false);
                                act(ui, |b| b.show_toast_as(browser_core::toast::Tone::Warning, "This computer could not start speaking", None));
                            }
                        }))
                        .children(speaking.then(|| pill("Stop", move || stop_reading(ui))))
                        .child(pill(format!("{}×", SPEEDS[speed]), move || ui.reader_speed.update(|s| *s = (*s + 1) % SPEEDS.len())));
                }
                tools = tools
                    .child(pill("Save for Later", move || act(ui, Browser::save_for_later)))
                    .child(view().flex_1())
                    .child(small("Esc to close"))
                    .child(icon_button(icons::CLOSE, "Close Reader", move || close_reader(ui)));
                let blocks: Vec<AnyElement> = reader
                    .blocks
                    .iter()
                    .map(|(t, heading)| {
                        let block = text(t.clone()).text_size(px(if *heading { size_px * 1.2 } else { size_px })).text_color(Theme::text());
                        if *heading { block.font_weight(FontWeight::SEMIBOLD).pt_2().into_element() } else { block.into_element() }
                    })
                    .collect();
                let article = view()
                    .flex_col()
                    .gap_3()
                    .w(px(READER_WIDTHS[width].0))
                    .self_center()
                    .py_6()
                    .child(text(reader.title.clone()).text_size(px(size_px * 1.6)).font_weight(FontWeight::BOLD).text_color(Theme::text()))
                    .children((!reader.byline.is_empty()).then(|| small(reader.byline.clone())))
                    .children(blocks);
                Some(
                    view()
                        .flex_col()
                        .flex_1()
                        .bg(Theme::page())
                        .child(view().px_4().py_2().border_b_1().border_color(Theme::hairline()).child(tools))
                        .child(scroll().flex_1().child(view().flex_col().px_6().child(article))),
                )
            })
        },
    )
    .into_element()
}

fn stop_reading(ui: Ui) {
    speech::stop();
    ui.speaking.set(false);
    ui.speech_paused.set(None);
}

pub fn close_reader(ui: Ui) {
    stop_reading(ui);
    act(ui, Browser::close_reader);
}

pub fn note(content: impl Into<String>) -> Text {
    small(content.into()).text_color(Theme::muted())
}

pub fn line(name: impl Into<String>) -> View {
    view().flex_row().items_center().gap_2().min_h(px(32.)).child(body(name.into()).flex_1().truncate())
}

/// Site settings with their more settings open, where the site's script is edited.
pub(super) fn edit_site_script(ui: Ui) {
    ui.site_more.set(true);
    if ui.panel.get_untracked() != Panel::Shield {
        show(ui, Panel::Shield);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_row_names_the_palette_command_it_runs() {
        for (_, _, c) in palette::COMMANDS {
            if let Some(command) = command_for(c) {
                assert_eq!(palette_command(&command), Some(c), "{c:?}");
            }
        }
        assert_eq!(palette_command(&Command::Copy("1".into())), None);
    }
}

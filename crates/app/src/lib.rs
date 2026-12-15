// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![forbid(unsafe_code)]

mod address;
mod agent;
mod assistant;
mod auth_window;
mod bar;
mod blocking;
mod browser;
mod calendar;
mod capture;
mod capture_overlay;
mod content;
mod devtools;
mod dialog;
mod downloads;
mod easel;
mod manager;
use browser_core::ext_package;
use browser_core::layout::TabPlacement;
mod ext_sources;
mod extensions;
mod filters;
mod find_tabs;
mod gestures;
mod groups;
mod haptics;
mod hover_card;
mod library;
mod link_peek;
mod link_status;
mod memory;
mod menu_glyphs;
mod menubar;
mod mini_player;
mod onboarding;
mod page_history;
mod peek;
mod prefs;
mod profiles;
mod qr;
mod quick_links;
mod reader;
mod settings;
mod share;
mod shared;
mod shield_card;
mod shortcuts;
mod sidebar;
mod site_settings;
mod snippets;
mod space_share;
mod spaces;
mod split;
mod switcher;
mod sync;
mod tab_deck;
mod tab_strip;
mod tabs;
mod tarn_ext;
mod tear_off;
mod themes;
mod toast;
mod toolbar;
#[cfg(feature = "translation")]
mod translate;
mod zaps;

use browser::{Browser, CommandMode};
use gpui::{
    App, Application, Context, Focusable, InteractiveElement, IntoElement, KeyBinding, Menu, MenuItem, MouseButton, NavigationDirection, OsAction,
    ParentElement, Render, Styled, SystemMenuType, Window, actions, canvas, div, prelude::FluentBuilder, px,
};
use ui::text_input;
use ui::theme::Theme;

actions!(
    tarn,
    [
        Quit,
        NewTab,
        OpenLocation,
        OpenFile,
        CloseTab,
        Reload,
        Back,
        Forward,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        TogglePin,
        NewSpace,
        PrivateSpace,
        Find,
        FocusNextRegion,
        FocusPreviousRegion,
        FindNext,
        FindPrevious,
        Print,
        Space1,
        Space2,
        Space3,
        Space4,
        Space5,
        Space6,
        Space7,
        Space8,
        Space9,
        ToggleSidebar,
        ToggleTabsOnTop,
        ToggleGesturesBar,
        ToggleTabDeck,
        Settings,
        CloseOverlay,
    ]
);

actions!(
    tarn,
    [
        ReopenClosedTab,
        CloseAllTabs,
        DuplicateTab,
        CopyLink,
        CopyCleanLink,
        ToggleCompactToolbar,
        ToggleSidebarToolbar,
        ToggleSidebarChats,
        ToggleSidebarBookmarks,
        ToggleBookmarkBar,
        ToggleFavoritesEverywhere,
        ToggleGlassDesign,
        NextSearchEffect,
        NextBackdrop,
        OpenAppMenu
    ]
);
actions!(tarn, [AboutTarn, CheckForUpdates, RestartToUpdate, HideTarn, HideOthers, ShowAll, ToggleFullScreen, NewChromiumWindow, NewWindow]);
actions!(tarn, [NewGroup, ToggleLibrary, BookmarkTab, BookmarkAllTabs, ToggleAutoHideSidebar, ToggleHideToolbar, ToggleDownloads]);
actions!(tarn, [Tab1, Tab2, Tab3, Tab4, Tab5, Tab6, Tab7, Tab8, LastTab, NextTab, PreviousTab, RecentTab, RecentTabBack, BurnerTab]);
actions!(tarn, [CloseWindow, StopLoading, ReloadFromOrigin, NewPrivateWindow, NewBurnerWindow, SetUpTarn]);
actions!(tarn, [MakeLiveFolder, OpenLiveSource, StopLiveFolder]);

pub(crate) fn command_action(command: browser_core::palette::Command) -> Option<&'static dyn gpui::Action> {
    use browser_core::palette::Command as C;
    Some(match command {
        C::Settings => &Settings,
        C::SetUpTarn => &SetUpTarn,
        C::OpenInTarn => &link_peek::OpenInTarn,
        C::CloseSidePanel => &tarn_ext::CloseSidePanel,
        C::OpenFile => &OpenFile,
        C::NewGroup => &NewGroup,
        C::BookmarkTab => &BookmarkTab,
        C::BookmarkAllTabs => &BookmarkAllTabs,
        C::NewSpace => &NewSpace,
        C::EditSpace => &spaces::EditSpace,
        C::ShareSpace => &space_share::ShareSpace,
        C::ShareAllSpaces => &space_share::ShareAllSpaces,
        C::ImportSpace => &space_share::ImportSpace,
        C::PrivateSpace => &PrivateSpace,
        C::BurnerTab => &BurnerTab,
        C::NewProfile => &profiles::NewProfile,
        C::EditProfile => &profiles::EditProfile,
        C::ReopenClosedTab => &ReopenClosedTab,
        C::ToastAction => &toast::ToastAction,
        C::ToggleSidebar => &ToggleSidebar,
        C::TabsOnTop => &ToggleTabsOnTop,
        C::GesturesBar => &ToggleGesturesBar,
        C::TabDeck => &ToggleTabDeck,
        C::AutoHideSidebar => &ToggleAutoHideSidebar,
        C::HideToolbar => &ToggleHideToolbar,
        C::CompactToolbar => &ToggleCompactToolbar,
        C::SidebarToolbar => &ToggleSidebarToolbar,
        C::SidebarChats => &ToggleSidebarChats,
        C::SidebarBookmarks => &ToggleSidebarBookmarks,
        C::BookmarkBar => &ToggleBookmarkBar,
        C::FavoritesEverywhere => &ToggleFavoritesEverywhere,
        C::GlassDesign => &ToggleGlassDesign,
        C::NextSearchEffect => &NextSearchEffect,
        C::NextBackdrop => &NextBackdrop,
        C::CloseAllTabs => &CloseAllTabs,
        C::ShowLibrary => &ToggleLibrary,
        C::SaveSnapshot => &library::SaveSnapshot,
        C::Snapshots => &library::RestoreSnapshot,
        C::ShowDownloads => &ToggleDownloads,
        C::DuplicateTab => &DuplicateTab,
        C::ReloadInChromium => &tabs::ReloadInChromium,
        C::ReloadInWebKit => &tabs::ReloadInWebKit,
        C::CopyLink => &CopyLink,
        C::CopyCleanLink => &CopyCleanLink,
        C::TogglePin => &TogglePin,
        C::ToggleMute => &menubar::ToggleMute,
        C::ShowHistory => &menubar::ShowHistory,
        C::BackHistory => &page_history::ShowBackHistory,
        C::ForwardHistory => &page_history::ShowForwardHistory,
        C::RenameTab => &tabs::RenameTab,
        C::ResetTitle => &tabs::ResetTabTitle,
        C::ReturnToPinned => &tabs::ReturnToPinnedUrl,
        C::SetPinnedUrl => &tabs::SetPinnedUrl,
        C::SleepOthers => &tabs::SleepOtherTabs,
        C::Memory => &menubar::ShowMemory,
        C::CloseDuplicates => &tabs::CloseDuplicateTabs,
        C::SiteSettings => &site_settings::SiteSettings,
        C::EditSiteScript => &site_settings::EditSiteScript,
        C::ZapElement => &zaps::ZapElement,
        C::ToggleSplitView => &split::ToggleSplitView,
        C::FocusNextPane => &split::FocusNextPane,
        C::FocusPreviousPane => &split::FocusPreviousPane,
        C::SwapPanes => &split::SwapPanes,
        C::RotateSplitLayout => &split::RotateSplitLayout,
        C::RemoveFromSplitView => &split::RemoveFromSplitView,
        C::CloseSplit => &split::CloseSplitView,
        C::Reader => &reader::ToggleReader,
        C::SaveForLater => &reader::SaveForLater,
        C::PictureInPicture => &capture::PictureInPicture,
        C::TakeScreenshot => &capture::TakeScreenshot,
        C::CaptureArea => &capture::CaptureArea,
        C::InsertSnippet => &snippets::InsertSnippet,
        C::Measure => &capture::Measure,
        C::ToggleInspector => &capture::ToggleInspector,
        C::MoveInspector => &capture::MoveInspector,
        C::ViewSource => &capture::ViewSource,
        C::CaptureElement => &capture::CaptureElement,
        C::CaptureFullPage => &capture::CaptureFullPage,
        C::SavePdf => &capture::SavePdf,
        C::CopyMarkdownLink => &capture::CopyMarkdownLink,
        C::CopyTitle => &capture::CopyTitle,
        C::Share => &qr::ShareLink,
        C::ShowQrCode => &qr::ShowQrCode,
        C::FindInTabs => &find_tabs::FindInTabs,
        C::NewWindow => &NewWindow,
        C::FullScreen => &ToggleFullScreen,
        C::StopLoading => &StopLoading,
        C::ReloadFromOrigin => &ReloadFromOrigin,
        C::CloseWindow => &CloseWindow,
        C::KeyboardShortcuts => &shortcuts::ToggleShortcuts,
        C::SyncSettings => &sync::SyncSettings,
        C::SyncNow => &sync::SyncNow,
        C::MakeLiveFolder => &MakeLiveFolder,
        C::OpenLiveSource => &OpenLiveSource,
        C::StopLiveFolder => &StopLiveFolder,
        C::AddQuickLink => &quick_links::AddQuickLink,
        C::ToggleQuickLinks => &quick_links::ToggleQuickLinks,
        C::OpenNotes => &library::OpenNotes,
        C::OpenEasels => &easel::OpenEasels,
        C::ClipToEasel => &easel::ClipToEasel,
        C::RefreshLiveClips => &easel::RefreshLiveClips,
        C::SidebarCalendar => &calendar::ToggleSidebarCalendar,
        C::OpenSnippets => &library::OpenSnippets,
        C::ManageBookmarks => &menubar::ManageBookmarks,
        C::ImportBrowserData => &menubar::ImportBrowserData,
        C::Ask => &assistant::Ask,
        C::AskPage => &assistant::AskPage,
        C::AskByVoice => &assistant::AskByVoice,
        C::ReadingList | C::Archived => return None,
    })
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        engine::startup::mark("first window render");
        self.fullscreen = window.is_fullscreen();
        if !engine::startup::frames_traced() {
            return self.render_root(window, cx);
        }
        let started = std::time::Instant::now();
        if let Some(drawn) = self.drawn_at.replace(started) {
            engine::startup::frame("interval", started - drawn);
        }
        let root = self.render_root(window, cx);
        engine::startup::frame("render", started.elapsed());
        root
    }
}

macro_rules! indexed_actions {
    ($root:ident, $cx:ident, $method:ident: $($action:ident => $ix:expr),*) => {
        $($root = $root.on_action($cx.listener(|b, _: &$action, w, cx| b.$method($ix, w, cx)));)*
    };
}

impl Browser {
    fn render_root(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.follow_theme();
        ui::motion::set_reduced(self.pref(prefs::Pref::ReduceMotion));
        ui::theme::Theme::set_compact(self.pref(prefs::Pref::CompactDensity));
        self.note_motion();
        // The menu bar is the app's; only the window in front decides what it lists.
        if self.shell_active(window) {
            self.refresh_menus(cx);
        }
        self.keep_spinning(window, cx);
        // A field that is dropped or no longer drawn keeps no focus path, and with it no action reaches the browser.
        let stranded = window.focused(cx).is_none();
        if self.hidden_field_focused(window, cx) || (std::mem::take(&mut self.refocus) || stranded) && !self.overlay_open() && self.active_prompt().is_none() {
            window.focus(&self.focus_handle(cx));
        }
        let start = (self.command_mode.is_some() && !self.inline_editing()) || self.model.active.is_none();
        let page = self.active_view().filter(|_| !start).and_then(|v| v.page_colour());
        let content = self.address.content.get();
        let on_screen = gpui::Bounds::new(window.bounds().origin + content.origin, content.size);
        ui::glass::set_page(window.window_handle().window_id(), page.map(|colour| (on_screen, colour)));
        let watch = self.watch.element(start, [self.start_backdrop.entity_id(), self.search_fx.entity_id()], window, cx);
        let mut root = self.root_shell(cx);
        root = self.root_tab_actions(root, cx);
        root = self.root_listeners(root, cx);
        root = self.root_late_actions(root, cx);
        self.model.seen();
        self.model.loose_first = self.tab_placement == browser_core::layout::TabPlacement::Side;
        self.settle_toolbar();
        let shown = self.sidebar_shown();
        // A list taken away under the pointer sends no hover-out.
        if shown < 1. {
            self.motion.pointer = None;
        }
        let sidebar = (shown > 0.).then(|| {
            div()
                .flex_none()
                .flex()
                .justify_end()
                .child(timed(engine::startup::SIDEBAR_FRAME, || sidebar::render(self, window, cx)))
                .when(shown < 1., |d| d.w(px((self.sidebar_width + sidebar::SIDEBAR_MARGIN) * shown)).overflow_hidden().opacity(shown))
        });
        if !self.page_fullscreen_holds() {
            self.leave_page_fullscreen(window);
        }
        let side_panel = tarn_ext::side_panel(self, window, cx);
        if let Some(view) = self.active_view().filter(|v| self.page_fullscreen.is_on() && !v.owns_fullscreen_window()) {
            self.dock_side_panel(None);
            let page = canvas(
                move |bounds, _, _| {
                    view.set_frame(
                        f32::from(bounds.origin.x).into(),
                        f32::from(bounds.origin.y).into(),
                        f32::from(bounds.size.width).into(),
                        f32::from(bounds.size.height).into(),
                    )
                },
                |_, _, _, _| {},
            );
            self.strip_revealed = None;
            self.strip_width = gpui::px(0.);
            return root.bg(gpui::black()).child(page.size_full()).into_any_element();
        }
        root.children(sidebar)
            .children(side_panel)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(timed("toolbar", || toolbar::render(self, cx)))
                    .map(|d| {
                        if self.tab_placement == TabPlacement::Top {
                            d.child(tab_strip::render(self, window, cx))
                        } else {
                            self.strip_revealed = None;
                            self.strip_width = gpui::px(0.);
                            d
                        }
                    })
                    .when(self.pref(prefs::Pref::BookmarkBar), |d| d.child(sidebar::bookmark_bar(self, cx)))
                    .child(timed("content", || content::render(self, window, cx)))
                    .when(self.tab_placement == TabPlacement::Gestures, |d| d.child(tab_deck::render_bar(self, cx))),
            )
            .children(assistant::render(self, window, cx))
            .child(watch)
            .children(bar::render(self, window, cx))
            .children(onboarding::tour_overlay(self, window, cx))
            .children(onboarding::intro_overlay(self, window, cx))
            .into_any_element()
    }

    fn root_shell(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .key_context("Browser")
            .track_focus(&self.focus_handle(cx))
            .size_full()
            .flex()
            .flex_row()
            .map(|d| match Theme::liquid() {
                Some(_) => d.child(ui::glass::native_fill(Theme::backdrop_gradient(), 0., None)),
                None => d.bg(Theme::backdrop()),
            })
            .text_color(Theme::text())
            .font_family(Theme::font())
            .text_size(px(ui::theme::TEXT))
            .on_action(cx.listener(|b, _: &ToggleSidebar, _, cx| b.toggle_sidebar(cx)))
            .on_action(cx.listener(|b, _: &ToggleTabsOnTop, _, cx| b.toggle_tabs_on_top(cx)))
            .on_action(cx.listener(|b, _: &ToggleGesturesBar, _, cx| b.toggle_gestures_bar(cx)))
            .on_action(cx.listener(|b, _: &ToggleTabDeck, w, cx| b.toggle_tab_deck(w, cx)))
            .on_action(cx.listener(|b, _: &Settings, w, cx| b.open_settings(w, cx)))
            .on_action(cx.listener(|b, _: &AboutTarn, w, cx| b.open_settings_pane(settings::SettingsPane::General, w, cx)))
            .on_action(cx.listener(|b, _: &sync::SyncSettings, w, cx| b.open_settings_pane(settings::SettingsPane::Sync, w, cx)))
            .on_action(cx.listener(|_, _: &sync::SyncNow, _, cx| sync::run(cx)))
            .on_action(cx.listener(|b, _: &ToggleFullScreen, w, _| {
                // Out of a page's full screen, the shell's toolbar and origin come back with the window.
                if b.page_fullscreen.is_on() { b.leave_page_fullscreen(w) } else { w.toggle_fullscreen() }
            }))
            .on_action(cx.listener(|b, _: &CloseOverlay, w, cx| {
                if b.bar.visible() {
                    b.close_bar(cx);
                } else if b.close_capture_overlay(cx) {
                } else if b.overlay_open() {
                    b.dismiss_overlay(w, cx);
                } else if b.active_prompt().is_some() {
                    b.dismiss_prompt(w, cx);
                } else if b.find_open {
                    b.close_find(w, cx);
                } else {
                    b.setup_escape(w, cx);
                }
            }))
            .on_modifiers_changed(cx.listener(|b, e: &gpui::ModifiersChangedEvent, w, cx| {
                if b.tab_switcher.is_some() && !e.modifiers.modified() {
                    b.commit_switcher(w, cx);
                }
            }))
            .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, w, cx| {
                if b.tab_switcher.is_none() {
                    return;
                }
                // With Ctrl still held these arrive as ctrl-enter and ctrl-escape, which no binding takes.
                match e.keystroke.key.as_str() {
                    "enter" => b.commit_switcher(w, cx),
                    "escape" => b.cancel_switcher(w, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, w, cx| b.prompt_key(e, w, cx)))
            .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, w, cx| b.deck_key(e, w, cx)))
            .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, w, cx| b.setup_key(e, w, cx)))
            .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, w, cx| {
                let m = e.keystroke.modifiers;
                let in_field = w.context_stack().iter().any(|c| c.contains("TextInput"));
                if e.keystroke.key == "tab" && !(m.control || m.platform || m.alt || m.function) && !in_field {
                    if !b.setup_tab(m.shift, w, cx) {
                        if m.shift { w.focus_prev() } else { w.focus_next() }
                    }
                    cx.stop_propagation();
                }
            }))
            .on_drag_move(cx.listener(|b, e: &gpui::DragMoveEvent<sidebar::DraggedTab>, w, cx| {
                let dragged = e.drag(cx).clone();
                b.tab_drag = Some(dragged.key);
                b.follow_tab_drag(dragged.key, dragged.title, e.event.position, w, cx);
            }))
            .capture_any_mouse_up(cx.listener(Browser::end_tab_drag))
            .on_mouse_up_out(MouseButton::Right, cx.listener(Browser::end_tab_drag))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Browser::end_tab_drag))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|b, e: &gpui::MouseUpEvent, w, cx| {
                    // Hitboxes that block the mouse leave the root unhovered inside the window too.
                    let inside = gpui::Bounds::new(gpui::Point::default(), w.viewport_size()).contains(&e.position);
                    b.drop_ghost(cx);
                    if let Some(key) = b.tab_drag.take().filter(|_| cx.has_active_drag() && !inside) {
                        b.tear_off(key, e.position, w, cx);
                    }
                }),
            )
    }

    fn root_tab_actions(&self, mut root: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let [back, forward, close_tab, bookmark, print, stop, reload, reload_fresh] =
            [&Back as &dyn gpui::Action, &Forward, &CloseTab, &BookmarkTab, &Print, &StopLoading, &Reload, &ReloadFromOrigin].map(|a| !self.idle(a));
        root = root
            .on_action(cx.listener(|b, _: &NewTab, w, cx| b.new_tab_page(w, cx)))
            .on_action(cx.listener(|b, _: &NewChromiumWindow, w, cx| b.new_chromium_window(w, cx)))
            .on_action(cx.listener(|b, _: &profiles::NewProfile, w, cx| b.open_profile_editor(None, w, cx)))
            .on_action(cx.listener(|b, _: &profiles::EditProfile, w, cx| b.edit_current_profile(w, cx)))
            .on_action(cx.listener(|b, _: &OpenLocation, w, cx| b.open_command(CommandMode::Current, w, cx)))
            .on_action(cx.listener(|b, _: &OpenFile, w, cx| b.choose_file(w, cx)))
            .when(close_tab, |d| {
                d.on_action(cx.listener(|b, _: &CloseTab, w, cx| {
                    if b.card_open() {
                        b.dismiss_overlay(w, cx);
                    } else if let Some(key) = b.model.active {
                        b.close_tab(key, w, cx);
                    }
                }))
            })
            .on_action(cx.listener(|b, _: &CloseWindow, w, cx| {
                b.closing(cx);
                w.remove_window();
            }))
            .when(reload, |d| d.on_action(cx.listener(|b, _: &Reload, _, cx| b.reload(cx))))
            .when(reload_fresh, |d| d.on_action(cx.listener(|b, _: &ReloadFromOrigin, _, cx| b.reload_page(true, cx))))
            .when(stop, |d| d.on_action(cx.listener(|b, _: &StopLoading, _, cx| b.stop_loading(cx))))
            .when(back, |d| d.on_action(cx.listener(|b, _: &Back, _, _| b.back())))
            .when(forward, |d| d.on_action(cx.listener(|b, _: &Forward, _, _| b.forward())))
            .when(back, |d| {
                d.on_action(cx.listener(|b, _: &page_history::ShowBackHistory, w, cx| {
                    b.history_menu(true, w, cx);
                }))
            })
            .when(forward, |d| {
                d.on_action(cx.listener(|b, _: &page_history::ShowForwardHistory, w, cx| {
                    b.history_menu(false, w, cx);
                }))
            })
            .when(!self.idle(&ZoomIn), |d| {
                d.on_action(cx.listener(|b, _: &ZoomIn, _, cx| b.zoom(Some(1.1), cx)))
                    .on_action(cx.listener(|b, _: &ZoomOut, _, cx| b.zoom(Some(1.0 / 1.1), cx)))
                    .on_action(cx.listener(|b, _: &ZoomReset, _, cx| b.zoom(None, cx)))
            })
            .when(!self.idle(&TogglePin), |d| d.on_action(cx.listener(|b, _: &TogglePin, _, cx| b.toggle_pin(cx))))
            .when(!self.idle(&Find), |d| d.on_action(cx.listener(|b, _: &Find, w, cx| b.open_find(w, cx))))
            .on_action(cx.listener(|b, _: &FindNext, _, cx| b.find(false, cx)))
            .on_action(cx.listener(|b, _: &FindPrevious, _, cx| b.find(true, cx)))
            .when(print, |d| d.on_action(cx.listener(|b, _: &Print, _, _| b.print())))
            .on_action(cx.listener(|b, _: &NewSpace, w, cx| b.new_space(w, cx)))
            .on_action(cx.listener(|b, _: &spaces::EditSpace, w, cx| b.open_space_card(Some(b.model.space_ix), w, cx)))
            .on_action(cx.listener(|b, _: &space_share::ShareSpace, w, cx| b.share_space(b.model.space_ix, w, cx)))
            .on_action(cx.listener(|b, _: &space_share::ShareAllSpaces, w, cx| b.share_all_spaces(w, cx)))
            .on_action(cx.listener(|b, _: &space_share::ImportSpace, w, cx| b.import_space(w, cx)))
            .on_action(cx.listener(|b, _: &MakeLiveFolder, w, cx| b.on_active_folder(browser_core::palette::Command::MakeLiveFolder, w, cx)))
            .on_action(cx.listener(|b, _: &OpenLiveSource, w, cx| b.on_active_folder(browser_core::palette::Command::OpenLiveSource, w, cx)))
            .on_action(cx.listener(|b, _: &StopLiveFolder, w, cx| b.on_active_folder(browser_core::palette::Command::StopLiveFolder, w, cx)))
            .on_action(cx.listener(|b, _: &PrivateSpace, w, cx| b.open_private_space(w, cx)))
            .on_action(cx.listener(|b, _: &BurnerTab, w, cx| b.open_burner(w, cx)))
            .on_action(cx.listener(|b, _: &NewGroup, w, cx| b.new_group(b.model.active, w, cx)))
            .on_action(cx.listener(|b, _: &ToggleLibrary, w, cx| b.toggle_library(w, cx)))
            .on_action(cx.listener(|b, _: &ToggleDownloads, w, cx| b.toggle_downloads(w, cx)))
            .on_action(cx.listener(|b, _: &site_settings::SiteSettings, w, cx| b.toggle_site_settings(w, cx)))
            .on_action(cx.listener(|b, _: &site_settings::EditSiteScript, w, cx| b.edit_site_script(w, cx)))
            .on_action(cx.listener(|b, _: &zaps::ZapElement, _, _| b.zap_element()))
            .when(bookmark, |d| {
                d.on_action(cx.listener(|b, _: &BookmarkTab, w, cx| {
                    if let Some(id) = b.bookmark_tab(None, cx) {
                        b.show_library(Some(id), w, cx);
                    }
                }))
            })
            .on_action(cx.listener(|b, _: &BookmarkAllTabs, _, cx| b.bookmark_all_tabs(cx)))
            .on_action(cx.listener(|b, _: &library::SaveSnapshot, w, cx| b.save_snapshot(w, cx)))
            .on_action(cx.listener(|b, _: &library::RestoreSnapshot, w, cx| b.open_library(library::Page::Snapshots, None, w, cx)))
            .on_action(cx.listener(|b, _: &ToggleAutoHideSidebar, _, cx| b.set_pref(prefs::Pref::AutoHideSidebar, !b.pref(prefs::Pref::AutoHideSidebar), cx)))
            .on_action(cx.listener(|b, _: &ToggleHideToolbar, _, cx| b.set_pref(prefs::Pref::HideToolbar, !b.pref(prefs::Pref::HideToolbar), cx)));
        indexed_actions!(root, cx, select_tab: Tab1 => 1, Tab2 => 2, Tab3 => 3, Tab4 => 4, Tab5 => 5, Tab6 => 6, Tab7 => 7, Tab8 => 8, LastTab => 9);
        indexed_actions!(root, cx, cycle_tab: NextTab => true, PreviousTab => false);
        indexed_actions!(root, cx, recent_tab: RecentTab => true, RecentTabBack => false);
        root
    }

    fn root_listeners(&self, mut root: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        root = assistant::listen(menubar::listen(root, self, cx), cx);
        root = quick_links::listen(tabs::listen(root, cx), cx);
        let page = self.model.active.is_some();
        root = toast::listen(root.when(page, |r| qr::listen(reader::listen(r, cx), cx)), cx);
        root = calendar::listen(easel::listen(root, cx), cx);
        root = find_tabs::listen(shortcuts::listen(root, cx).when(page, |r| snippets::listen(capture::listen(split::listen(r, cx), cx), cx)), cx);
        #[cfg(windows)]
        {
            use engine::chromium::EditCommand as E;
            root = root
                .capture_any_mouse_down(cx.listener(|b, e: &gpui::MouseDownEvent, _, cx| {
                    if b.bar.outside(e.position) {
                        b.close_bar(cx);
                    }
                }))
                .capture_any_mouse_down(|_, _, _| engine::dismiss_extension_popup())
                .on_action(cx.listener(|b, _: &text_input::Redo, w, _| b.edit_page(E::Redo, w)))
                .on_action(cx.listener(|b, _: &text_input::Cut, w, _| b.edit_page(E::Cut, w)))
                .on_action(cx.listener(|b, _: &text_input::Copy, w, _| b.edit_page(E::Copy, w)))
                .on_action(cx.listener(|b, _: &text_input::Paste, w, _| b.edit_page(E::Paste, w)))
                .on_action(cx.listener(|b, _: &text_input::SelectAll, w, _| b.edit_page(E::SelectAll, w)));
        }
        root = root.on_action(cx.listener(|b, _: &text_input::Undo, w, cx| b.undo(w, cx)));
        root
    }

    fn root_late_actions(&self, mut root: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        indexed_actions!(root, cx, switch_space: Space1 => 0, Space2 => 1, Space3 => 2, Space4 => 3, Space5 => 4, Space6 => 5, Space7 => 6, Space8 => 7, Space9 => 8);
        root = root
            .when(!self.idle(&ReopenClosedTab), |d| d.on_action(cx.listener(|b, _: &ReopenClosedTab, w, cx| b.reopen_closed_tab(w, cx))))
            .when(!self.idle(&CloseAllTabs), |d| d.on_action(cx.listener(|b, _: &CloseAllTabs, w, cx| b.close_all_tabs(w, cx))))
            .when(!self.idle(&DuplicateTab), |d| {
                d.on_action(cx.listener(|b, _: &DuplicateTab, w, cx| {
                    if let Some(key) = b.model.active {
                        b.duplicate_tab(key, w, cx);
                    }
                }))
                .on_action(cx.listener(|b, _: &CopyLink, _, cx| {
                    if let Some(key) = b.model.active {
                        b.copy_link(key, false, cx);
                    }
                }))
                .on_action(cx.listener(|b, _: &CopyCleanLink, _, cx| {
                    if let Some(key) = b.model.active {
                        b.copy_link(key, true, cx);
                    }
                }))
            })
            .on_action(cx.listener(|b, _: &ToggleCompactToolbar, _, cx| {
                let compact = b.pref(prefs::Pref::CompactToolbar) && !b.pref(prefs::Pref::SidebarToolbar);
                b.set_pref(prefs::Pref::SidebarToolbar, false, cx);
                b.set_pref(prefs::Pref::CompactToolbar, !compact, cx);
            }))
            .on_action(cx.listener(|b, _: &ToggleSidebarToolbar, _, cx| b.set_pref(prefs::Pref::SidebarToolbar, !b.pref(prefs::Pref::SidebarToolbar), cx)))
            .on_action(cx.listener(|b, _: &ToggleSidebarChats, _, cx| b.set_pref(prefs::Pref::SidebarChats, !b.pref(prefs::Pref::SidebarChats), cx)))
            .on_action(
                cx.listener(|b, _: &ToggleSidebarBookmarks, _, cx| b.set_pref(prefs::Pref::SidebarBookmarks, !b.pref(prefs::Pref::SidebarBookmarks), cx)),
            )
            .on_action(cx.listener(|b, _: &ToggleBookmarkBar, _, cx| b.set_pref(prefs::Pref::BookmarkBar, !b.pref(prefs::Pref::BookmarkBar), cx)))
            .on_action(cx.listener(|b, _: &ToggleFavoritesEverywhere, _, cx| {
                b.set_pref(prefs::Pref::FavoritesEverywhere, !b.pref(prefs::Pref::FavoritesEverywhere), cx)
            }))
            .on_action(cx.listener(|b, _: &NextSearchEffect, _, cx| {
                if let Err(e) = browser_core::theme_library::next_effect(&b.core.disk) {
                    b.show_toast_as(browser_core::toast::Tone::Warning, e, None, cx);
                }
                cx.defer(themes::changed);
            }))
            .on_action(cx.listener(|b, _: &NextBackdrop, _, cx| {
                if let Err(e) = browser_core::theme_library::next_backdrop(&b.core.disk) {
                    b.show_toast_as(browser_core::toast::Tone::Warning, e, None, cx);
                }
                cx.defer(themes::changed);
            }))
            .on_action(cx.listener(|b, _: &ToggleGlassDesign, _, cx| {
                let on = browser_core::theme_library::glass_on(&b.core.disk);
                if let Err(e) = browser_core::theme_library::set_glass_on(&b.core.disk, !on) {
                    b.show_toast_as(browser_core::toast::Tone::Warning, e, None, cx);
                }
                cx.defer(themes::changed);
            }))
            .on_action(cx.listener(|b, _: &OpenAppMenu, window, cx| b.open_app_menu(window, cx)))
            .on_action(cx.listener(|b, _: &SetUpTarn, window, cx| b.open_setup(window, cx)))
            .on_action(cx.listener(|b, _: &link_peek::OpenInTarn, window, cx| b.link_peek_to_tab(window, cx)))
            .on_action(cx.listener(|b, _: &tarn_ext::CloseSidePanel, _, cx| {
                b.close_side_panel();
                cx.notify();
            }))
            .on_action(cx.listener(|b, _: &FocusNextRegion, w, cx| b.cycle_focus(false, w, cx)))
            .on_action(cx.listener(|b, _: &FocusPreviousRegion, w, cx| b.cycle_focus(true, w, cx)))
            // The mouse's buttons never arrive here, `watch_navigation_buttons` takes them; GPUI reports swipe events as these.
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|b, _, _, _| b.swipe_history(true)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|b, _, _, _| b.swipe_history(false)));
        root
    }
}

fn timed<T>(section: &'static str, f: impl FnOnce() -> T) -> T {
    let _span = engine::startup::span(section);
    f()
}

pub(crate) fn bind_keys(cx: &mut App, keymap: &[(String, &'static dyn gpui::Action)]) {
    // First, so that every key of Tarn's own, bound later, wins over an extension's.
    let extension_keys = tarn_ext::command_bindings(cx);
    cx.bind_keys(extension_keys);
    text_input::bind_keys(cx);
    profiles::bind_keys(cx);
    // Windows opens an app's menu with F10; the toolbar's menu button stands in for the menu bar.
    if cfg!(windows) {
        cx.bind_keys([KeyBinding::new("f10", OpenAppMenu, Some("Browser"))]);
    }
    cx.bind_keys(keymap.iter().filter_map(|(keys, action)| shortcuts::binding(keys, *action)));
    // After the keymap: menus show an action's first keys, which stay the rebindable ones.
    cx.bind_keys([
        KeyBinding::new(&shortcuts::platform("cmd-+"), ZoomIn, None),
        KeyBinding::new(&shortcuts::platform("cmd-}"), NextTab, None),
        KeyBinding::new(&shortcuts::platform("cmd-{"), PreviousTab, None),
        KeyBinding::new(&shortcuts::platform("alt-cmd-right"), NextTab, None),
        KeyBinding::new(&shortcuts::platform("alt-cmd-left"), PreviousTab, None),
        KeyBinding::new("escape", CloseOverlay, Some("Browser")),
        KeyBinding::new("shift-escape", assistant::ToggleAssistant, Some("Browser")),
        KeyBinding::new("escape", CloseOverlay, Some("Settings")),
        KeyBinding::new("f6", FocusNextRegion, Some("Browser")),
        KeyBinding::new("shift-f6", FocusPreviousRegion, Some("Browser")),
        KeyBinding::new(&shortcuts::platform("cmd-q"), Quit, None),
        KeyBinding::new(&shortcuts::platform("cmd-z"), text_input::Undo, None),
        KeyBinding::new(&shortcuts::platform("cmd-shift-z"), text_input::Redo, None),
        KeyBinding::new(&shortcuts::platform("ctrl-1"), Space1, None),
        KeyBinding::new(&shortcuts::platform("ctrl-2"), Space2, None),
        KeyBinding::new(&shortcuts::platform("ctrl-3"), Space3, None),
        KeyBinding::new(&shortcuts::platform("ctrl-4"), Space4, None),
        KeyBinding::new(&shortcuts::platform("ctrl-5"), Space5, None),
        KeyBinding::new(&shortcuts::platform("ctrl-6"), Space6, None),
        KeyBinding::new(&shortcuts::platform("ctrl-7"), Space7, None),
        KeyBinding::new(&shortcuts::platform("ctrl-8"), Space8, None),
        KeyBinding::new(&shortcuts::platform("ctrl-9"), Space9, None),
        KeyBinding::new(&shortcuts::platform("cmd-1"), Tab1, None),
        KeyBinding::new(&shortcuts::platform("cmd-2"), Tab2, None),
        KeyBinding::new(&shortcuts::platform("cmd-3"), Tab3, None),
        KeyBinding::new(&shortcuts::platform("cmd-4"), Tab4, None),
        KeyBinding::new(&shortcuts::platform("cmd-5"), Tab5, None),
        KeyBinding::new(&shortcuts::platform("cmd-6"), Tab6, None),
        KeyBinding::new(&shortcuts::platform("cmd-7"), Tab7, None),
        KeyBinding::new(&shortcuts::platform("cmd-8"), Tab8, None),
    ]);
    if cfg!(windows) {
        cx.bind_keys([
            KeyBinding::new("alt-left", Back, None),
            KeyBinding::new("alt-right", Forward, None),
            KeyBinding::new("f5", Reload, None),
            KeyBinding::new("ctrl-h", menubar::ShowHistory, None),
            KeyBinding::new("ctrl-j", ToggleDownloads, None),
        ]);
    }
}

fn set_menus(cx: &mut App, dynamic: menubar::Dynamic) {
    let (all, marks) = menus(dynamic);
    cx.set_menus(all);
    for (menu, marks) in &marks {
        engine::menu::decorate(menu, marks);
    }
    engine::menu::list_windows();
}

/// The app's menus with one window's dynamic ones, and per menu the check marks and images GPUI
/// cannot set.
pub(crate) type MenuMarks = Vec<(&'static str, Vec<engine::menu::Mark>)>;

pub(crate) fn menus(dynamic: menubar::Dynamic) -> (Vec<Menu>, MenuMarks) {
    let mut all = vec![
        Menu {
            name: "Tarn".into(),
            items: vec![
                MenuItem::action("About Tarn", AboutTarn),
                MenuItem::action("Check for Updates…", CheckForUpdates),
                MenuItem::separator(),
                MenuItem::action("Settings…", Settings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide Tarn", HideTarn),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Tarn", Quit),
            ],
        },
        Menu {
            name: "File".into(),
            items: [MenuItem::action("New Tab", NewTab), MenuItem::action("New Window", NewWindow)]
                .into_iter()
                .chain(cfg!(feature = "chromium").then(|| MenuItem::action("New Chromium Window", NewChromiumWindow)))
                .chain([
                    MenuItem::action("New Burner Tab", BurnerTab),
                    MenuItem::action("Private Space", PrivateSpace),
                    MenuItem::separator(),
                    MenuItem::action("Open Location…", OpenLocation),
                    MenuItem::action("Open File…", OpenFile),
                    MenuItem::action("Reopen Closed Tab", ReopenClosedTab),
                    MenuItem::separator(),
                    MenuItem::action("New Tab Group", NewGroup),
                    MenuItem::action("New Space…", NewSpace),
                    MenuItem::action("Edit Space…", spaces::EditSpace),
                    MenuItem::action("Share Space…", space_share::ShareSpace),
                    MenuItem::action("Share All Spaces…", space_share::ShareAllSpaces),
                    MenuItem::action("Import Space…", space_share::ImportSpace),
                    MenuItem::action("New Profile…", profiles::NewProfile),
                    MenuItem::action("Edit Profile…", profiles::EditProfile),
                    MenuItem::separator(),
                    MenuItem::action("Print…", Print),
                    MenuItem::action("Save Page as PDF", capture::SavePdf),
                    MenuItem::action("Take Screenshot", capture::TakeScreenshot),
                    MenuItem::action("Clip to Easel", easel::ClipToEasel),
                    MenuItem::action("Capture Area", capture::CaptureArea),
                    MenuItem::action("Capture Element", capture::CaptureElement),
                    MenuItem::action("Capture Full Page", capture::CaptureFullPage),
                    MenuItem::separator(),
                    MenuItem::action("Close Window", CloseWindow),
                    MenuItem::action(dynamic.close_tab, CloseTab),
                    MenuItem::action("Close All Tabs", CloseAllTabs),
                ])
                .collect(),
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::os_action("Undo", text_input::Undo, OsAction::Undo),
                MenuItem::os_action("Redo", text_input::Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", text_input::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", text_input::Copy, OsAction::Copy),
                MenuItem::os_action("Paste", text_input::Paste, OsAction::Paste),
                MenuItem::os_action("Select All", text_input::SelectAll, OsAction::SelectAll),
                MenuItem::action("Insert Snippet\u{2026}", snippets::InsertSnippet),
                MenuItem::separator(),
                MenuItem::action("Find…", Find),
                MenuItem::action("Find Next", FindNext),
                MenuItem::action("Find Previous", FindPrevious),
                MenuItem::action("Find in Tabs…", find_tabs::FindInTabs),
            ],
        },
        Menu { name: "View".into(), items: dynamic.view },
        Menu { name: "Tabs".into(), items: dynamic.tabs },
        Menu { name: "Bookmarks".into(), items: dynamic.bookmarks },
        Menu { name: "History".into(), items: dynamic.history },
        Menu { name: "Window".into(), items: dynamic.window },
    ];
    if cfg!(windows) {
        all[0].items.insert(2, MenuItem::action("Restart to Update", RestartToUpdate));
    }
    (all, dynamic.marks)
}

/// Panics abort (release builds and GPUI's AppKit callbacks), and an app started from Finder has
/// no stderr, so the last panic is kept in the data folder (PRIVACY.md: crash reports stay local).
/// Release backtraces are unsymbolized; the message and location still name the cause. The folder
/// is never created here: one made before the container move would block that move for good.
/// Only a literal message is kept: a formatted one may carry a page address (S8).
fn record_panics(dir: std::path::PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map(|l| l.to_string()).unwrap_or_default();
        let message = info.payload().downcast_ref::<&'static str>().copied().unwrap_or("<formatted message left out>");
        let report = format!("{}\npanicked at {location}:\n{message}\n{}", browser::now(), std::backtrace::Backtrace::force_capture());
        std::fs::write(dir.join("last-panic.txt"), report).ok();
        previous(info);
    }));
}

/// Runs Tarn: a Chromium child process when CEF started this process as one, else the browser.
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = browser_core::agent::cli::main(&args, &browser::data_dir()) {
        std::process::exit(code);
    }
    if args.get(1).map(String::as_str) == Some("--mcp") {
        let relayed = engine::agent_socket::relay(&browser::data_dir(), browser_core::agent::NOT_RUNNING);
        std::process::exit(relayed.map_or_else(
            |e| {
                eprintln!("tarn: {e}");
                1
            },
            |()| 0,
        ));
    }
    #[cfg(windows)]
    if let Some(code) = engine::chromium::subprocess() {
        std::process::exit(code);
    }
    #[cfg(windows)]
    let data_dir = browser::data_dir().to_string_lossy().into_owned();
    #[cfg(windows)]
    if !engine::instance::claim(&data_dir, &browser::launch_urls(std::env::args().skip(1))) {
        return;
    }
    #[cfg(windows)]
    engine::chromium::prepare_browser_process();
    #[cfg(windows)]
    engine::refresh_browser_registration();
    engine::startup::mark("main");
    record_panics(browser::data_dir());
    #[cfg(feature = "chromium")]
    engine::chromium::register_early_malloc_zone();
    engine::prepare_builtin_rules();
    engine::menu::disable_saved_application_state();
    // macOS hands links from other apps to the default browser as an event, also at a cold launch.
    let (urls, mut opened) = futures::channel::mpsc::unbounded();
    std::thread::spawn(|| std::sync::LazyLock::force(&content::MARK_IMAGES[0]));
    let app = Application::new().with_assets(ui::icon::Assets);
    #[cfg(windows)]
    let links = urls.clone();
    app.on_open_urls(move |list| drop(urls.unbounded_send(list)));
    app.on_reopen(shared::reopen);
    app.run(move |cx: &mut App| {
        #[cfg(windows)]
        engine::instance::listen(&data_dir, move |list| drop(links.unbounded_send(list)));
        cx.on_action(|_: &Quit, cx| cx.quit());
        #[cfg(target_os = "macos")]
        {
            cx.on_action(|_: &HideTarn, cx| cx.hide());
            cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
            cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
        }
        if shared::start(cx) {
            agent::init(cx);
            cx.on_action(|_: &NewWindow, cx| shared::new_window(crate::browser::WindowStart::Saved, cx));
            cx.on_action(|_: &NewPrivateWindow, cx| shared::new_window(crate::browser::WindowStart::Private, cx));
            cx.on_action(|_: &NewBurnerWindow, cx| shared::new_window(crate::browser::WindowStart::Burner, cx));
            shortcuts::rebind(cx);
            cx.set_dock_menu(vec![
                MenuItem::action("New Window", NewWindow),
                MenuItem::action("New Private Window", NewPrivateWindow),
                MenuItem::action("New Burner Window", NewBurnerWindow),
            ]);
            if shared::core(cx).updater.is_some() {
                cx.on_action(|_: &CheckForUpdates, cx| shared::check_for_updates(cx));
                cx.on_action(|_: &RestartToUpdate, cx| shared::restart_to_update(cx));
            }
            let disk = &shared::core(cx).disk;
            if browser_core::onboarding::intro_due(disk) && !browser_core::prefs::REDUCE_MOTION.on(disk) {
                onboarding::warm_intro();
            }
            shared::open_windows(cx);
            if browser_core::onboarding::needed(&shared::core(cx).disk) {
                let mut first = true;
                shared::each(cx, |b, window, cx| {
                    if first && b.model.agent_profile.is_none() {
                        let over_link = b.model.active.is_some();
                        if over_link {
                            b.queue_setup(window, cx);
                        } else {
                            b.open_setup(window, cx);
                        }
                        first = b.setup.is_none();
                        if !first && !over_link && browser_core::onboarding::take_intro(&b.core.disk) {
                            b.play_setup_intro();
                        }
                    }
                });
            }
            // A jump-list entry that started Tarn arrives as its arguments, not from a running instance.
            #[cfg(windows)]
            if let [flag, index] = std::env::args().skip(1).collect::<Vec<_>>().as_slice()
                && flag == "--dock-action"
                && let Ok(index) = index.parse()
            {
                cx.perform_dock_menu_action(index);
            }
            cx.spawn(async move |cx| {
                while let Some(list) = futures::StreamExt::next(&mut opened).await {
                    // A Windows launch with no links asks the running Tarn to come to the front.
                    #[cfg(windows)]
                    if list.is_empty() {
                        if cx.update(shared::bring_forward).is_err() {
                            break;
                        }
                        continue;
                    }
                    #[cfg(windows)]
                    if let [flag, index] = list.as_slice()
                        && flag == "--dock-action"
                    {
                        let Ok(index) = index.parse() else { continue };
                        if cx.update(|cx| cx.perform_dock_menu_action(index)).is_err() {
                            break;
                        }
                        continue;
                    }
                    if cx.update(|cx| shared::open_urls(list, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
            cx.activate(true);
        } else {
            bind_keys(cx, &shortcuts::keymap(&Default::default()));
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn panics_are_kept_in_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        super::record_panics(dir.path().to_owned());
        let caught = std::panic::catch_unwind(|| panic!("tab click went wrong"));
        drop(std::panic::take_hook());
        assert!(caught.is_err());
        let report = std::fs::read_to_string(dir.path().join("last-panic.txt")).unwrap();
        assert!(report.contains("tab click went wrong") && report.contains("lib.rs"), "{report}");
        let url = url::Url::parse("https://bank.test/a?x=1").unwrap();
        super::record_panics(dir.path().to_owned());
        for message in [format!("{url} failed"), format!("no tab for {url:?}")] {
            std::panic::catch_unwind(|| panic!("{message}")).ok();
            let report = std::fs::read_to_string(dir.path().join("last-panic.txt")).unwrap();
            assert!(!report.contains("bank.test") && report.contains("lib.rs"), "{report}");
        }
        drop(std::panic::take_hook());

        let missing = dir.path().join("missing");
        super::record_panics(missing.clone());
        std::panic::catch_unwind(|| panic!("before the data folder exists")).ok();
        drop(std::panic::take_hook());
        assert!(!missing.exists(), "the hook created the data folder");
    }
}

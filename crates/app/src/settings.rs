// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::library::HistoryRange;
use browser_core::prefs::TileShape;
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Div, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    PromptLevel, Render, ScrollAnchor, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, TitlebarOptions, WeakEntity,
    Window, WindowBounds, WindowHandle, WindowOptions, div, point, prelude::FluentBuilder, px, rgb, size,
};
use shield::ShieldLevel;
use std::time::Duration;
use store::{Id, Profile, WebEngine};
use ui::command::ENGINES;
use ui::controls::{
    Depth, button, disabled_segment, field, group, icon_text_button, last_row, note, row, row_fill, section, segment, segmented, swatch, switch, switch_row,
    tab_stop, text_block, titled, wide_row,
};
use ui::icon::{Icon, icon};
use ui::motion::fade_in;
use ui::text::OneLine;
use ui::text::bounded_title;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{ACCENTS, Secure, TEXT, TEXT_HEADING, TEXT_SMALL, TEXT_TINY, Theme};

use crate::browser::Browser;

mod ai;
mod appearance;
mod extensions;
mod privacy;
mod profile_card;
mod sync;
use crate::filters;
use crate::prefs::{Choice, LIVE_TABS, Pref, Prefs};
use crate::profiles::{EditProfile, NewProfile, profile_dot};
use crate::shield_card::{self, Card};
use crate::{CloseOverlay, CloseTab};

pub use browser_core::settings_layout::Pane as SettingsPane;
use browser_core::settings_layout::{self as layout, Fold, TABS, tab_of, visible};

#[cfg(target_os = "macos")]
const SCREENSHOT_FOLDER: &str = "Tarn reads the folder macOS saves screenshots in, only the names and dates of files named like a screenshot, and never opens or changes them. macOS may ask to allow access to that folder.";
#[cfg(windows)]
const SCREENSHOT_FOLDER: &str =
    "Tarn reads the folder Windows saves screenshots in, only the names and dates of files named like a screenshot, and never opens or changes them.";

fn pane_icon(pane: SettingsPane) -> Icon {
    match pane {
        SettingsPane::Profile => Icon::Shield,
        SettingsPane::Sync => Icon::Reload,
        SettingsPane::Search => Icon::Search,
        SettingsPane::Tabs => Icon::AppWindow,
        SettingsPane::Appearance => Icon::Palette,
        SettingsPane::Privacy => Icon::Hand,
        SettingsPane::Extensions => Icon::Braces,
        SettingsPane::Ai => Icon::Sparkles,
        SettingsPane::General => Icon::Gear,
        SettingsPane::Developer => Icon::Code,
    }
}

/// A row of a [`SettingsWindow::folds`] group: a fold with its summary and, while open, its
/// content; or a plain row drawn with whether it comes first.
enum FoldRow {
    Fold(Fold, Icon, Option<String>, Option<AnyElement>),
    Row(Box<dyn FnOnce(bool) -> Div>),
}

fn fold_head(title: &'static str, glyph: Icon, summary: String, open: bool, first: bool, last: bool) -> Stateful<Div> {
    tab_stop(row(first).id(title))
        .when(last, last_row)
        .cursor_pointer()
        .gap_3()
        .child(row_fill(first, last))
        .child(icon(glyph, 16., Theme::muted()))
        .child(text_block(title, summary).flex_1())
        .child(icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }, 14., Theme::faint()))
}

const TAB_ICONS: [Icon; 6] = [Icon::Person, Icon::Globe, Icon::Palette, Icon::Shield, Icon::Braces, Icon::Gear];

pub(crate) use browser_core::profiles::{LOCKDOWN_WIPE, lockdown_question};

const PLACEMENTS: [browser_core::layout::TabPlacement; 3] =
    [browser_core::layout::TabPlacement::Side, browser_core::layout::TabPlacement::Top, browser_core::layout::TabPlacement::Gestures];

type Pick = fn(&mut Browser, usize, &mut Context<Browser>);

pub(crate) fn level_description(level: ShieldLevel) -> &'static str {
    match level {
        ShieldLevel::Standard => {
            "Blocks trackers and ads with the installed filter lists, removes tracking parameters from links you open and blocks pages from reaching your local network."
        }
        ShieldLevel::Strict => "Standard, plus HTTPS-only browsing and no referrer sent to other sites unless a page asks for one.",
        ShieldLevel::Lockdown => {
            "Strict, plus JavaScript off, no saved page state, no site permission requests and no website data kept after Tarn quits. Choosing it deletes the cookies and site data this profile has stored, except data it shares with another profile."
        }
    }
}

/// `1234567` as `1,234,567`.
pub(crate) use browser_core::shield_card::thousands;

struct Detail {
    line: SharedString,
    more: Option<SharedString>,
}

impl From<&'static str> for Detail {
    fn from(line: &'static str) -> Self {
        Detail { line: line.into(), more: None }
    }
}

impl From<String> for Detail {
    fn from(line: String) -> Self {
        Detail { line: line.into(), more: None }
    }
}

impl<L: Into<SharedString>, M: Into<SharedString>> From<(L, M)> for Detail {
    fn from((line, more): (L, M)) -> Self {
        Detail { line: line.into(), more: Some(more.into()) }
    }
}

fn value(text: impl Into<SharedString>) -> gpui::Div {
    div().text_color(Theme::muted()).child(text.into())
}

fn label(text: impl Into<SharedString>) -> gpui::Div {
    div().flex_1().one_line(text.into())
}

fn card_fill() -> ui::motion::Hover<gpui::Div> {
    ui::motion::hover_fill((Theme::radius_group() - 1.).max(0.))
}

/// A section title with a button at its right end.
pub(crate) fn heading(title: impl Into<SharedString>, action: impl IntoElement) -> Div {
    section(title).flex().items_center().justify_between().gap_3().child(action)
}

pub(crate) fn warning(text: impl Into<SharedString>) -> Div {
    note(text).text_color(Theme::warning())
}

type Click = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;

/// A list editor's buttons: Cancel, then Save while an item is edited or Add.
pub(crate) fn editor_actions(id: &'static str, editing: bool, cancel: Click, save: Click) -> Div {
    div()
        .pt_2()
        .flex()
        .justify_end()
        .gap_2()
        .child(tab_stop(button((id, 0usize), "Cancel", false)).on_click(cancel))
        .child(tab_stop(button((id, 1usize), if editing { "Save" } else { "Add" }, true)).on_click(save))
}

/// One labelled field of a list editor.
pub(crate) fn editor_row(first: bool, name: &'static str, input: &gpui::Entity<TextInput>, focused: bool) -> Div {
    row(first).child(div().w(px(64.)).flex_none().text_color(Theme::muted()).child(name)).child(field(focused).flex_1().min_w_0().py_0p5().child(input.clone()))
}

/// A list's title with its Add button, which opens the list's editor.
pub(crate) fn list_heading(title: &'static str, add: Option<Stateful<Div>>) -> Div {
    heading(title, div().h(px(26.)).children(add))
}

fn licenses() -> Option<std::path::PathBuf> {
    static PATH: std::sync::LazyLock<Option<std::path::PathBuf>> = std::sync::LazyLock::new(|| {
        let exe = std::env::current_exe().ok()?;
        #[cfg(windows)]
        let path = exe.parent()?.join("Third-Party-Licenses.txt");
        #[cfg(not(windows))]
        let path = exe.parent()?.parent()?.join("Resources/Third-Party-Licenses.txt");
        path.is_file().then_some(path)
    });
    PATH.clone()
}

fn available(button: Stateful<Div>, on: bool, reason: &'static str) -> Stateful<Div> {
    if on { button } else { button.opacity(0.45).cursor_default().tooltip(ui::controls::tooltip(reason, None)) }
}

/// Values read from the database, kept until a setting changes or the profile or space does.
#[derive(Clone)]
struct Stored {
    accent: usize,
    live_tabs: usize,
    sleep_after: usize,
    archive_after: usize,
    engine: usize,
    profiles: Vec<Profile>,
}

type StoredKey = (usize, usize, Option<Profile>, bool, u64, u64);

/// What the panes show, read from the browser once per render.
struct Snapshot {
    prefs: Prefs,
    reduce: bool,
    accent: usize,
    live_tabs: usize,
    sleep_after: usize,
    archive_after: usize,
    engine: usize,
    web_engine: WebEngine,
    updater: bool,
    update_ready: Option<String>,
    update_check: (bool, bool),
    update_checks: bool,
    chromium_allowed: bool,
    chromium_closed: Option<&'static str>,
    profile: Option<Profile>,
    private: bool,
    burner: bool,
    ai_provider: browser_core::assistant::settings::Provider,
    ai_features: [bool; browser_core::ai_features::AiFeature::ALL.len()],
    ollama_model: String,
    model: usize,
    cli_path: Option<String>,
    ytdlp_path: Option<String>,
    all_access: bool,
    ai_commands: Vec<store::AiCommand>,
    chats: usize,
    overrides: Vec<(String, ShieldLevel)>,
    zooms: Vec<(String, f64)>,
    muted: Vec<String>,
    permissions: Vec<browser_core::permissions::SitePermission>,
    cert_exceptions: Vec<(String, u16, String)>,
    zapped: Vec<(String, String)>,
    paused: Vec<String>,
    profiles: Vec<Profile>,
    space_rules: Vec<(Id, String, String)>,
    filters: filters::Status,
    notice: Option<String>,
    shared_data: bool,
    developer: bool,
    local_servers: Option<Vec<u16>>,
    extensions: Vec<crate::extensions::Row>,
    extensions_allowed: bool,
    extension_downloads: bool,
    all_sites_notice: bool,
    extension_notices: Vec<String>,
    extension_busy: Option<String>,
    /// Check for Updates is under way, and the last one ended without an error.
    extension_check: (bool, bool),
    extension_choice: Vec<String>,
    consent: Option<crate::extensions::Consent>,
    store_sheet: Option<(crate::extensions::StoreToken, String, Vec<String>)>,
    catalog: (Vec<crate::extensions::CatalogRow>, bool),
    card: Option<Card>,
    /// `None` outside an app bundle, which cannot become the default browser.
    default_browser: Option<bool>,
}

pub struct SettingsWindow {
    browser: WeakEntity<Browser>,
    main: WindowHandle<Browser>,
    pane: SettingsPane,
    focus: FocusHandle,
    stored: Option<(StoredKey, Stored)>,
    repo_input: gpui::Entity<TextInput>,
    ytdlp_input: gpui::Entity<TextInput>,
    ytdlp_message: Option<String>,
    server_input: gpui::Entity<TextInput>,
    /// The install whose field for adding a server is open.
    server_for: Option<String>,
    search: gpui::Entity<TextInput>,
    card: Option<(CardKey, Option<Card>)>,
    motion: shield_card::Motion,
    /// `None` until asked; asking LaunchServices on every render would be wasteful.
    default_browser: Option<Option<bool>>,
    polling_default: bool,
    card_notice: Option<String>,
    more: Option<&'static str>,
    /// The folded groups that are open.
    folds: Vec<Fold>,
    /// The search result shown now, which Up and Down move from.
    hit: Option<layout::Hit>,
    scroll: ScrollHandle,
    /// The fold search opened, closed again when search moves on.
    search_fold: Option<Fold>,
    /// The fold of the search result, which the next frame scrolls to.
    anchor: Option<(Fold, ScrollAnchor)>,
    scroll_to_anchor: bool,
    appearance: appearance::Pane,
    ai: ai::Pane,
    sync: sync::Pane,
    _inputs: [Subscription; 4],
    _observe: Option<Subscription>,
    _activation: Subscription,
    _window_buttons: [Subscription; 2],
    _release: Subscription,
}

impl SettingsWindow {
    pub fn open(browser: WeakEntity<Browser>, main: WindowHandle<Browser>, cx: &mut App) -> Option<WindowHandle<SettingsWindow>> {
        let sheet = size(px(900.), px(720.));
        let over = main
            .update(cx, |_, window, cx| window.display(cx).map(|d| (window.bounds().center(), crate::shared::usable_bounds(&*d), Some(d.id()))))
            .ok()
            .flatten();
        let primary = || cx.primary_display().map(|d| crate::shared::usable_bounds(&*d)).map(|s| (s.center(), s, None));
        let (bounds, display_id) = match over.or_else(primary) {
            Some((center, screen, display)) => {
                let sheet = size(sheet.width.min(screen.size.width), sheet.height.min(screen.size.height));
                let at = center - point(sheet.width / 2., sheet.height / 2.);
                let x = at.x.clamp(screen.origin.x, screen.right() - sheet.width);
                let y = at.y.clamp(screen.origin.y, screen.bottom() - sheet.height);
                (Bounds::new(point(x, y), sheet), display)
            }
            None => (Bounds::centered(None, sheet, cx), None),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id,
            window_min_size: Some(size(px(760.), px(480.))),
            titlebar: Some(TitlebarOptions { title: Some("Settings".into()), appears_transparent: true, traffic_light_position: None }),
            window_background: crate::themes::window_background(),
            is_minimizable: false,
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| {
                let observe = browser.upgrade().map(|b| cx.observe(&b, |_, _, cx| cx.notify()));
                // The default browser can change in System Settings while this window is open.
                let activation = cx.observe_window_activation(window, |this: &mut SettingsWindow, window, cx| {
                    if window.is_window_active() {
                        this.default_browser = None;
                        cx.notify();
                        crate::shared::each(cx, |_, _, cx| cx.notify());
                    }
                });
                // The pane list is a tab stop, so Tab and Shift+Tab come back to its Up and Down.
                let focus = cx.focus_handle().tab_stop(true);
                window.focus(&focus);
                let repo_input = cx.new(|cx| TextInput::new("owner/repository, a github.com or Chrome Web Store address", cx).tab_stop());
                let ytdlp_input = cx.new(|cx| TextInput::new("/opt/homebrew/bin/yt-dlp", cx).tab_stop());
                let search = cx.new(|cx| TextInput::new("Search", cx).tab_stop());
                let server_input = cx.new(|cx| TextInput::new("https://vault.example or http://192.168.1.10:8080", cx).tab_stop());
                let inputs = [
                    cx.subscribe(&repo_input, |this: &mut SettingsWindow, _, event, cx| {
                        if matches!(event, TextInputEvent::Submit) {
                            this.install_from_github(cx);
                        }
                    }),
                    cx.subscribe(&ytdlp_input, |this: &mut SettingsWindow, _, event, cx| {
                        if matches!(event, TextInputEvent::Submit) {
                            this.save_ytdlp_path(cx);
                        }
                    }),
                    cx.subscribe(&search, |this: &mut SettingsWindow, _, event, cx| this.on_search(event, cx)),
                    cx.subscribe(&server_input, |this: &mut SettingsWindow, _, event, cx| match event {
                        TextInputEvent::Submit => this.add_server(cx),
                        TextInputEvent::Cancel => this.close_server_field(cx),
                        _ => {}
                    }),
                ];
                SettingsWindow {
                    browser,
                    main,
                    pane: SettingsPane::Profile,
                    focus,
                    stored: None,
                    repo_input,
                    ytdlp_input,
                    ytdlp_message: None,
                    server_input,
                    server_for: None,
                    search,
                    motion: shield_card::Motion::default(),
                    card: None,
                    default_browser: None,
                    polling_default: false,
                    card_notice: None,
                    more: None,
                    folds: Vec::new(),
                    hit: None,
                    scroll: ScrollHandle::new(),
                    search_fold: None,
                    anchor: None,
                    scroll_to_anchor: false,
                    appearance: appearance::Pane::new(cx),
                    ai: ai::Pane::new(cx),
                    sync: sync::Pane::new(cx),
                    _inputs: inputs,
                    _observe: observe,
                    _activation: activation,
                    _window_buttons: crate::shared::keep_window_buttons((18., 10.), window, cx),
                    _release: cx.on_release(|this: &mut SettingsWindow, cx| {
                        crate::shared::core(cx).themes.borrow_mut().store_busy = false;
                        this.main
                            .update(cx, |b, _, cx| {
                                b.cancel_store_offer(cx);
                                b.cancel_theme_offer(cx);
                            })
                            .ok();
                    }),
                }
            })
        })
        .ok()
    }

    fn snapshot(&mut self, cx: &App) -> Option<Snapshot> {
        let b = self.browser.upgrade()?;
        let b = b.read(cx);
        let current = b.model.current_space().map(|s| (s.private, s.space.profile_id));
        let key = (
            b.model.space_ix,
            b.model.spaces.len(),
            b.current_profile(),
            b.profile_editor.is_some(),
            b.store(false).settings_changes(),
            b.store(true).settings_changes(),
        );
        let stored = match &self.stored {
            Some((k, stored)) if *k == key => stored.clone(),
            _ => {
                let stored = Stored {
                    accent: b.choice(Choice::Accent),
                    live_tabs: b.choice(Choice::LiveTabs),
                    sleep_after: b.choice(Choice::SleepAfter),
                    archive_after: b.choice(Choice::ArchiveAfter),
                    engine: b.search_engine(),
                    profiles: b.all_profiles(),
                };
                self.stored = Some((key, stored.clone()));
                stored
            }
        };
        let profile_pane = self.shows(SettingsPane::Profile);
        let sites = profile_pane || self.shows(SettingsPane::Privacy);
        let card_key = (shield_card::changes(), browser_core::now() / 60_000, b.current_profile(), current);
        let card = if !profile_pane {
            None
        } else if let Some((_, card)) = self.card.as_ref().filter(|(k, _)| *k == card_key) {
            card.clone()
        } else {
            let card = shield_card::for_profile(b);
            self.card = Some((card_key, card.clone()));
            card
        };
        Some(Snapshot {
            card,
            default_browser: if profile_pane { *self.default_browser.get_or_insert_with(default_browser) } else { None },
            prefs: b.core.prefs.get(),
            reduce: b.pref(Pref::ReduceMotion),
            accent: stored.accent,
            live_tabs: stored.live_tabs,
            sleep_after: stored.sleep_after,
            archive_after: stored.archive_after,
            engine: stored.engine,
            web_engine: b.core.default_web_engine.get(),
            updater: b.core.updater.is_some(),
            update_ready: if self.shows(SettingsPane::General) { b.core.updater.as_ref().and_then(platform::updater::Updater::ready_version) } else { None },
            update_check: b.core.update_check.get(),
            update_checks: b.core.update_checks(),
            chromium_allowed: b.core.chromium_allowed(),
            chromium_closed: b.chromium_closed(),
            profile: b.current_profile(),
            private: b.model.current_space().is_some_and(|s| s.private),
            burner: b.model.burner_shown(),
            ai_provider: browser_core::assistant::settings::provider(&b.core.disk),
            ai_features: b
                .model
                .profile()
                .map(|(_, id)| browser_core::ai_features::AiFeature::ALL.map(|f| b.core.disk.ai_feature(id, f.key())))
                .unwrap_or_default(),
            ollama_model: if self.shows(SettingsPane::Ai) { browser_core::assistant::settings::ollama_model(&b.core.disk) } else { String::new() },
            model: if self.shows(SettingsPane::Ai) {
                let disk = &b.core.disk;
                browser_core::assistant::settings::model(disk, browser_core::assistant::settings::provider(disk))
            } else {
                0
            },
            cli_path: if self.shows(SettingsPane::Ai) {
                let disk = &b.core.disk;
                browser_core::assistant::settings::cli_path(disk, browser_core::assistant::settings::provider(disk))
            } else {
                None
            },
            ytdlp_path: if self.shows(SettingsPane::General) { browser_core::ytdlp::binary_path(&b.core.disk) } else { None },
            all_access: self.shows(SettingsPane::Ai) && {
                let disk = &b.core.disk;
                browser_core::assistant::settings::all_access(disk, browser_core::assistant::settings::provider(disk))
            },
            ai_commands: match (self.shows(SettingsPane::Ai), b.model.profile()) {
                (true, Some((false, id))) => b.core.disk.ai_commands(id).unwrap_or_default(),
                _ => Vec::new(),
            },
            chats: match (self.shows(SettingsPane::Ai), b.model.profile()) {
                (true, Some((false, id))) => b.core.disk.chat_titles(id).map(|c| c.len()).unwrap_or_default(),
                _ => 0,
            },
            overrides: if sites { b.site_overrides() } else { Vec::new() },
            zooms: if sites { b.site_zooms() } else { Vec::new() },
            muted: if sites { b.muted_sites() } else { Vec::new() },
            permissions: if sites { b.profile_permissions() } else { Vec::new() },
            cert_exceptions: match (sites, b.model.profile()) {
                (true, Some((false, id))) => b.core.disk.cert_exceptions(id).unwrap_or_default(),
                _ => Vec::new(),
            },
            zapped: if sites { b.zapped(None) } else { Vec::new() },
            paused: if sites { b.paused_sites() } else { Vec::new() },
            profiles: stored.profiles,
            space_rules: if sites { b.space_rule_rows() } else { Vec::new() },
            developer: b.developer,
            local_servers: b.local_servers.clone(),
            extensions: if self.shows(SettingsPane::Extensions) { b.extension_rows() } else { Vec::new() },
            extensions_allowed: b.extensions_allowed(),
            extension_downloads: b.extension_downloads(),
            all_sites_notice: self.shows(SettingsPane::Extensions) && !b.pref(Pref::ExtensionsEverySite) && b.all_sites_notice(),
            extension_notices: b.core.extensions.borrow().notices.clone(),
            extension_busy: b.core.extensions.borrow().busy.clone(),
            extension_check: (b.core.extensions.borrow().checking_updates, !b.core.extensions.borrow().check_failed),
            extension_choice: b
                .core
                .extensions
                .borrow()
                .choice
                .as_ref()
                .map(|(_, a)| a.iter().map(|a| crate::extensions::shown(&a.name)).collect())
                .unwrap_or_default(),
            consent: if self.shows(SettingsPane::Extensions) { b.core.extensions.borrow().consent() } else { None },
            store_sheet: if self.shows(SettingsPane::Extensions) { b.store_sheet() } else { None },
            catalog: if self.shows(SettingsPane::Extensions) { b.catalog_rows() } else { (Vec::new(), false) },
            filters: b.core.filters.borrow().clone(),
            shared_data: self.shows(SettingsPane::Privacy)
                && b.model.current_space().is_some_and(|s| !s.private)
                && b.current_profile().is_some_and(|p| b.store_is_shared(p.id, &p.data_store_uuid)),
            notice: b.privacy_notice.as_ref().filter(|(owner, _)| Some(*owner) == current).map(|(_, n)| n.clone()),
        })
    }

    fn with_browser(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Browser, &mut Window, &mut Context<Browser>)) {
        self.stored = None;
        self.main.update(cx, |b, window, cx| f(b, window, cx)).ok();
    }

    /// Brings the browser that owns Settings forward for something that opens there, so it acts on the profile Settings shows.
    fn in_main(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Browser, &mut Window, &mut Context<Browser>) + 'static) {
        self.raise(self.main, cx, f);
    }

    /// Brings the browser window used last forward for something that opens there, as File's items do.
    fn in_browser(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Browser, &mut Window, &mut Context<Browser>) + 'static) {
        if let Some(front) = crate::shared::front_browser(cx) {
            self.raise(front, cx, f);
        }
    }

    fn raise(&mut self, browser: WindowHandle<Browser>, cx: &mut Context<Self>, f: impl FnOnce(&mut Browser, &mut Window, &mut Context<Browser>) + 'static) {
        self.stored = None;
        browser
            .update(cx, |_, window, cx| {
                window.activate_window();
                cx.defer_in(window, f);
            })
            .ok();
    }

    fn save_ytdlp_path(&mut self, cx: &mut Context<Self>) {
        let path = self.ytdlp_input.read(cx).text().trim().to_owned();
        let mut saved = false;
        self.with_browser(cx, |b, _, _| saved = browser_core::ytdlp::set_binary_path(&b.core.disk, &path));
        if saved {
            self.ytdlp_input.update(cx, |t, cx| t.set_text("", cx));
        }
        self.ytdlp_message = (!saved).then(|| browser_core::ytdlp::BAD_PATH_MESSAGE.to_owned());
        cx.notify();
    }

    fn pref_row(
        &self,
        first: bool,
        pref: Pref,
        title: &'static str,
        detail: impl Into<Detail>,
        on: bool,
        cx: &mut Context<Self>,
    ) -> ui::motion::Hover<Stateful<Div>> {
        switch_row(title, first, self.described(title, detail, cx), on).on_click(cx.listener(move |this, _, _, cx| {
            crate::haptics::play(browser_core::haptics::Event::Toggle, cx);
            this.with_browser(cx, |b, _, cx| b.set_pref(pref, !on, cx))
        }))
    }

    /// The sidebar calendar's switch for the window's saved profile, where the system has a
    /// calendar Tarn can read.
    fn calendar_row(&self, cx: &mut Context<Self>) -> Option<ui::motion::Hover<Stateful<Div>>> {
        let profile = saved_profile(&self.browser, cx).filter(|_| platform::calendar::access() != platform::calendar::Access::Unavailable)?;
        let on = crate::shared::core(cx).disk.calendar_on(profile).unwrap_or(false);
        let (title, note) = (browser_core::calendar::LABEL, browser_core::calendar::NOTE);
        Some(switch_row(title, false, self.described(title, note, cx), on).on_click(cx.listener(move |this, _, _, cx| {
            crate::haptics::play(browser_core::haptics::Event::Toggle, cx);
            this.with_browser(cx, |b, _, cx| b.set_sidebar_calendar(!on, cx))
        })))
    }

    #[allow(clippy::too_many_arguments)]
    fn choice_row(
        &self,
        first: bool,
        title: &'static str,
        detail: impl Into<Detail>,
        options: &[&'static str],
        selected: usize,
        pick: Pick,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = options.iter().enumerate().map(|(ix, option)| (SharedString::from(*option), ix)).collect();
        let control = Self::choices(title, choices, selected, move |this, ix, cx| this.with_browser(cx, |b, _, cx| pick(b, ix, cx)), cx);
        wide_row(first, self.described(title, detail, cx), control)
    }

    pub(super) fn choices<T: Copy + PartialEq + 'static>(
        key: &'static str,
        choices: Vec<(SharedString, T)>,
        current: T,
        pick: impl Fn(&mut Self, T, &mut Context<Self>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if browser_core::settings::in_menu(choices.iter().map(|(label, _)| label.as_ref())) {
            let this = cx.entity().downgrade();
            let choices = choices.into_iter().map(|(label, value)| (value, label)).collect();
            return ui::controls::select(key, choices, &current, move |value, _, cx| {
                this.update(cx, |this, cx| pick(this, value, cx)).ok();
            })
            .into_any_element();
        }
        segmented(key)
            .children(choices.into_iter().enumerate().map(|(ix, (label, value))| {
                tab_stop(segment((key, ix), label, value == current)).on_click(cx.listener(move |this, _, _, cx| pick(this, value, cx)))
            }))
            .into_any_element()
    }

    fn described(&self, title: &'static str, detail: impl Into<Detail>, cx: &mut Context<Self>) -> Div {
        let Detail { line, more } = detail.into();
        let Some(more) = more else { return text_block(title, line) };
        let open = self.more == Some(title);
        let mark = tab_stop(div().id(SharedString::from(format!("more-{title}"))))
            .size(px(16.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(Theme::radius_control(16.)))
            .bg(Theme::panel_row())
            .cursor_pointer()
            .child(icon(Icon::Info, 13., if open { Theme::accent_text() } else { Theme::faint() }))
            .tooltip(ui::controls::tooltip(if open { "Show Less" } else { "Show More" }, None))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.more = if open { None } else { Some(title) };
                cx.notify();
            }));
        let heading = div().flex().items_center().gap_1p5().child(title).child(mark);
        titled(heading, std::iter::once(line).chain(open.then_some(more)))
    }

    pub(crate) fn set_pane(&mut self, pane: SettingsPane, cx: &mut Context<Self>) {
        let leaves = |this: &Self, p: SettingsPane| this.shows(p) && !visible(pane, p);
        if leaves(self, SettingsPane::Extensions) {
            self.server_for = None;
            self.with_browser(cx, |b, _, cx| b.cancel_store_offer(cx));
        }
        if leaves(self, SettingsPane::Appearance) {
            self.appearance.drop_awaiting();
            self.with_browser(cx, |b, _, cx| b.cancel_theme_offer(cx));
        }
        if pane == SettingsPane::Developer {
            self.with_browser(cx, |b, _, cx| b.refresh_local_servers(cx));
        }
        self.pane = pane;
        self.more = None;
        self.card_notice = None;
        (self.motion.hover, self.motion.pressed) = (false, false);
        self.default_browser = None;
        cx.notify();
    }

    fn shows(&self, pane: SettingsPane) -> bool {
        visible(self.pane, pane)
    }

    fn set_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        if tab < TABS.len() {
            self.hit = None;
            self.search_fold = None;
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.set_pane(layout::first(tab), cx);
        }
    }

    fn pane_body(&mut self, pane: SettingsPane, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = self.snapshot(cx) else { return note("The browser window is closed.").into_any_element() };
        match pane {
            SettingsPane::Profile => self.profile_tab(&s, window, cx),
            SettingsPane::General => self.general(&s, cx),
            SettingsPane::Appearance => self.appearance(&s, window, cx),
            SettingsPane::Tabs => self.tabs(&s, cx),
            SettingsPane::Search => self.search(&s, cx),
            SettingsPane::Privacy => self.privacy(s, cx),
            SettingsPane::Developer => self.developer(s, cx),
            SettingsPane::Extensions => self.extensions(s, window, cx),
            SettingsPane::Ai => self.ai(&s, window, cx),
            SettingsPane::Sync => self.sync_pane(&s, window, cx),
        }
    }

    fn folded(&self, fold: Fold) -> bool {
        !self.folds.contains(&fold)
    }

    fn toggle_fold(&mut self, fold: Fold, cx: &mut Context<Self>) {
        self.search_fold = self.search_fold.filter(|f| *f != fold);
        self.folds =
            if self.folds.contains(&fold) { self.folds.iter().copied().filter(|f| *f != fold).collect() } else { [self.folds.as_slice(), &[fold]].concat() };
        cx.notify();
    }

    /// One group of rows that each open what they summarise below the group; the tab's More
    /// panes join it as its last rows when `owner` is the tab's last main pane.
    fn folds(&self, owner: SettingsPane, rows: Vec<FoldRow>, cx: &mut Context<Self>) -> Div {
        let tab = &TABS[tab_of(owner)];
        let panes = if tab.main.last() == Some(&owner) { tab.more } else { &[] };
        let count = rows.len() + panes.len();
        let mut heads: Vec<AnyElement> = Vec::with_capacity(count);
        let mut opened = Vec::new();
        for (ix, r) in rows.into_iter().enumerate() {
            let (first, last) = (ix == 0, ix + 1 == count);
            heads.push(match r {
                FoldRow::Fold(fold, glyph, summary, content) => {
                    let info = layout::fold_info(fold);
                    let anchor = self.anchor.as_ref().filter(|(f, _)| *f == fold).map(|(_, a)| a.clone());
                    let head = fold_head(info.title, glyph, summary.unwrap_or_else(|| info.summary.to_owned()), content.is_some(), first, last)
                        .anchor_scroll(anchor)
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_fold(fold, cx)));
                    opened.push((heads.len() + 1, content));
                    head.into_any_element()
                }
                FoldRow::Row(row) => row(first).when(last, last_row).into_any_element(),
            });
        }
        for (ix, &pane) in panes.iter().enumerate() {
            let info = layout::info(pane);
            let open = self.pane == pane;
            let main = tab.main[0];
            let at = heads.len();
            heads.push(
                fold_head(info.name, pane_icon(pane), info.summary.to_owned(), open, at == 0, ix + 1 == panes.len())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.hit = None;
                        this.search_fold = None;
                        this.set_pane(if open { main } else { pane }, cx)
                    }))
                    .into_any_element(),
            );
        }
        for (at, content) in opened.into_iter().rev() {
            if let Some(c) = content {
                heads.insert(at, div().p_3().child(c).into_any_element());
            }
        }
        div().pt_2().child(group().children(heads))
    }

    fn found(&self, cx: &App) -> Vec<layout::Hit> {
        let browser = self.browser.upgrade();
        let b = browser.as_ref().map(|b| b.read(cx));
        let personal = b.and_then(|b| b.current_profile().filter(|_| !b.model.current_space().is_some_and(|s| s.private) && !b.model.burner_shown()));
        let extensions = b.is_some_and(|b| b.extensions_allowed());
        let shown = |fold: Fold| match fold {
            Fold::Week => !matches!(self.card, Some((_, None))),
            Fold::Engine => cfg!(windows) || cfg!(feature = "chromium"),
            Fold::OfficialExtensions => extensions && crate::extensions::catalog_configured(),
            Fold::ExtensionAccess => extensions,
            Fold::Chats => personal.is_some(),
            Fold::Commands => personal.as_ref().is_some_and(|p| p.ai_enabled && p.shield_level != ShieldLevel::Lockdown),
            _ => true,
        };
        layout::search(self.search.read(cx).text()).into_iter().filter(|h| h.fold.is_none_or(shown)).collect()
    }

    fn open_hit(&mut self, hit: layout::Hit, cx: &mut Context<Self>) {
        self.set_pane(hit.pane, cx);
        let tab = &TABS[tab_of(hit.pane)];
        let item = tab.main.iter().position(|p| *p == hit.pane).or_else(|| tab.more.contains(&hit.pane).then_some(tab.main.len()));
        self.scroll.scroll_to_top_of_item(item.unwrap_or(0));
        self.anchor = hit.fold.map(|f| (f, ScrollAnchor::for_handle(self.scroll.clone())));
        self.scroll_to_anchor = self.anchor.is_some();
        if let Some(earlier) = self.search_fold.filter(|f| hit.fold != Some(*f)) {
            self.folds = self.folds.iter().copied().filter(|f| *f != earlier).collect();
            self.search_fold = None;
        }
        if let Some(fold) = hit.fold.filter(|f| !self.folds.contains(f)) {
            self.folds = [self.folds.as_slice(), &[fold]].concat();
            self.search_fold = Some(fold);
        }
    }

    /// Opens a page outside Settings that search found, in the browser window used last.
    fn open_elsewhere(&mut self, command: browser_core::palette::Command, cx: &mut Context<Self>) {
        let Some(action) = crate::command_action(command) else { return };
        let shown = move |b: &Browser| command == browser_core::palette::Command::KeyboardShortcuts && b.shortcuts_open;
        self.in_browser(cx, move |b, window, cx| {
            if !shown(b) {
                window.dispatch_action(action.boxed_clone(), cx);
            }
        });
    }

    fn on_search(&mut self, event: &TextInputEvent, cx: &mut Context<Self>) {
        let found = self.found(cx);
        if matches!(event, TextInputEvent::Submit)
            && found.is_empty()
            && let Some(away) = layout::elsewhere(self.search.read(cx).text()).first()
        {
            return self.open_elsewhere(away.command, cx);
        }
        let remembered = self.hit.and_then(|h| found.iter().position(|f| *f == h));
        let at = remembered.or_else(|| found.iter().position(|h| h.pane == self.pane && h.fold.is_none()));
        let empty = self.search.read(cx).text().trim().is_empty();
        if empty || matches!(event, TextInputEvent::Cancel) {
            self.hit = None;
            self.search_fold = None;
        }
        if matches!(event, TextInputEvent::Changed) && (remembered.is_some() || empty) {
            cx.notify();
            return;
        }
        let pick = match event {
            TextInputEvent::Changed => found.first(),
            TextInputEvent::Submit => at.or(Some(0)).and_then(|ix| found.get(ix)),
            TextInputEvent::Down => found.get(at.map_or(0, |ix| ix + 1)),
            TextInputEvent::Up => at.and_then(|ix| ix.checked_sub(1)).and_then(|ix| found.get(ix)),
            TextInputEvent::Cancel => {
                self.search.update(cx, |s, cx| s.set_text("", cx));
                None
            }
            _ => None,
        };
        self.hit = pick.copied();
        match pick {
            Some(hit) => self.open_hit(*hit, cx),
            None => cx.notify(),
        }
    }

    fn install_from_github(&mut self, cx: &mut Context<Self>) {
        let repo = self.repo_input.read(cx).text().trim().to_owned();
        if let Some(page) = browser_core::extensions::web_store_page(&repo).and_then(|p| url::Url::parse(&p).ok()) {
            self.repo_input.update(cx, |input, cx| input.set_text("", cx));
            self.in_main(cx, move |b, w, cx| {
                b.core.extensions.borrow_mut().notices.push(browser_core::extensions::WEB_STORE_NOTE.to_owned());
                b.new_tab(&page, w, cx);
            });
        } else if !repo.is_empty() {
            self.with_browser(cx, move |b, _, cx| b.install_extension(crate::extensions::Install::Github(repo), None, cx));
        }
    }

    fn ask(
        &self,
        message: &str,
        detail: Option<&str>,
        answers: &[&str],
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, usize, &mut Context<Self>) + 'static,
    ) {
        let count = answers.len();
        let buttons: Vec<&str> = answers.iter().copied().chain(["Cancel"]).collect();
        let answer = crate::dialog::ask(PromptLevel::Warning, message, detail, &buttons, window, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(ix) = answer.await
                && ix < count
            {
                this.update(cx, |this, cx| then(this, ix, cx)).ok();
            }
        })
        .detach();
    }

    fn set_level(&mut self, level: ShieldLevel, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.browser.upgrade().and_then(|b| b.read(cx).shield_target()) else { return };
        let apply = move |this: &mut Self, _: usize, cx: &mut Context<Self>| this.with_browser(cx, |b, w, cx| b.apply_profile_shield(target, level, w, cx));
        if self.browser.upgrade().is_some_and(|b| b.read(cx).shield_wipes_data(level)) {
            self.ask(&lockdown_question(name), Some(LOCKDOWN_WIPE), &["Use Lockdown"], window, cx, apply);
        } else {
            apply(self, 0, cx);
        }
    }

    /// Renders the card off the main thread and writes it to Downloads; nothing is uploaded.
    fn save_card(&mut self, card: Card, cx: &mut Context<Self>) {
        self.card_notice = Some("Saving…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let name = engine::downloads::sanitize_filename(&format!("Tarn Shield {}.png", card.name));
            let png = cx.background_spawn(async move { shield_card::card_png(&card) }).await;
            let notice = match png.map(|png| crate::capture::write_download(&name, &png)) {
                Some(Ok(path)) => format!("Saved to {}.", path.display()),
                Some(Err(e)) => format!("Could not save the image: {e}."),
                None => "Could not draw the image.".into(),
            };
            this.update(cx, |this, cx| {
                this.card_notice = Some(notice);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// macOS asks the user before changing the default browser, so the answer is polled for up
    /// to a minute; another click while it polls only asks macOS again.
    fn make_default(&mut self, cx: &mut Context<Self>) {
        engine::make_default_browser();
        if std::mem::replace(&mut self.polling_default, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            for _ in 0..120 {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let now = default_browser();
                if this
                    .update(cx, |this, cx| {
                        this.default_browser = Some(now);
                        cx.notify();
                    })
                    .is_err()
                    || now == Some(true)
                {
                    break;
                }
            }
            this.update(cx, |this, _| this.polling_default = false).ok();
        })
        .detach();
    }
}

impl Focusable for SettingsWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.pane;
        let tab = tab_of(current);
        let (reduce, profile) = self.browser.upgrade().map_or((false, None), |b| {
            let b = b.read(cx);
            (b.pref(Pref::ReduceMotion), b.current_profile().map(|p| p.name))
        });
        if std::mem::take(&mut self.scroll_to_anchor)
            && let Some((_, anchor)) = &self.anchor
        {
            anchor.scroll_to(window, cx);
            window.on_next_frame(|window, _| window.refresh());
        }
        let found = self.found(cx);
        let searching = !self.search.read(cx).text().trim().is_empty();
        let search_focused = self.search.focus_handle(cx).is_focused(window);
        // With no focus path, the window's own actions (Close Window, ⌘W, Esc) never reach it.
        if window.focused(cx).is_none() {
            window.focus(&self.focus);
        }

        let radius = Theme::radius_control(TAB_HEIGHT);
        let tabs = ui::glide::track("settings-tab-glide", div().flex().items_end().gap_1())
            .pill(move || ui::glass::control(div().rounded(px(radius)).bg(Theme::lifted()).shadow(Theme::lifted_shadow()).raised(radius), radius))
            .hover(move || div().rounded(px(radius)).bg(Theme::hover()))
            .children(TABS.iter().enumerate().map(|(ix, t)| {
                let selected = ix == tab;
                let name: SharedString = if ix == 0 { profile.clone().unwrap_or_else(|| "You".into()).into() } else { t.name.into() };
                let colour = if selected { Theme::accent_text() } else { Theme::muted() };
                let matched = !searching || found.iter().any(|h| tab_of(h.pane) == ix);
                div()
                    .id(("settings-tab", ix))
                    .occlude()
                    .relative()
                    .min_w(px(76.))
                    .max_w(px(140.))
                    .h(px(TAB_HEIGHT))
                    .px_3()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .rounded(px(radius))
                    .cursor_pointer()
                    .when(!matched, |d| d.opacity(0.4))
                    .child(ui::glide::spot(selected, radius).opacity(if matched { 1. } else { 0.4 }))
                    .child(icon(TAB_ICONS[ix], 20., colour))
                    .child(div().max_w_full().text_size(px(TEXT_SMALL)).text_color(colour).when(selected, |d| d.font_weight(FontWeight::MEDIUM)).one_line(name))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus);
                        this.set_tab(ix, cx);
                    }))
            }));

        let bar = div()
            .h(px(TAB_BAR_HEIGHT))
            .flex_none()
            .w_full()
            .relative()
            .flex()
            .items_end()
            .justify_center()
            .pb_2()
            .map(|d| ui::glass::GlassExt::panel(d, 0., Theme::panel_nav()))
            .window_control_area(gpui::WindowControlArea::Drag)
            .child(tabs)
            .child(
                div()
                    .absolute()
                    .top(px(6.))
                    .right(px(12.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field(search_focused).w(px(SEARCH_WIDTH)).occlude().py_0p5().child(self.search.clone()))
                    .when(cfg!(windows), |d| d.children(ui::controls::window_controls())),
            );

        let (main, more) = (TABS[tab].main, TABS[tab].more);
        let away = layout::elsewhere(self.search.read(cx).text());
        let mut items: Vec<AnyElement> = main.iter().map(|&pane| self.pane_body(pane, window, cx)).collect();
        if searching && found.is_empty() {
            items = if away.is_empty() { vec![note("No settings match.").pt_6().into_any_element()] } else { Vec::new() };
        } else if more.contains(&current) {
            items.push(self.pane_body(current, window, cx));
        }
        if !away.is_empty() {
            let rows = away.into_iter().enumerate().map(|(ix, e)| {
                let command = e.command;
                tab_stop(row(ix == 0).id(("elsewhere", ix)))
                    .cursor_pointer()
                    .gap_3()
                    .child(text_block(e.name, e.summary).flex_1())
                    .child(icon(Icon::ExternalLink, 14., Theme::faint()))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_elsewhere(command, cx)))
            });
            let first = div().pt_4().child(group().children(rows)).children((!items.is_empty()).then(|| items.remove(0)));
            items.insert(0, first.into_any_element());
        }

        let content = fade_in(
            div()
                .id("settings-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .pb_10()
                .children(items.into_iter().map(|item| div().w_full().max_w(px(CONTENT_WIDTH)).mx_auto().px_8().child(item))),
            if tab == 0 { "profile" } else { TABS[tab].name },
            reduce,
        );

        div()
            .key_context("Settings")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &CloseTab, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &crate::CloseWindow, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &CloseOverlay, window, _| window.remove_window()))
            .on_action(cx.listener(|this, _: &NewProfile, _, cx| this.in_main(cx, |b, w, cx| b.open_profile_editor(None, w, cx))))
            .on_action(cx.listener(|this, _: &EditProfile, _, cx| this.in_main(cx, |b, w, cx| b.edit_current_profile(w, cx))))
            .when(crate::shared::front_browser(cx).is_some(), |d| {
                d.on_action(cx.listener(|this, _: &crate::NewTab, _, cx| this.in_browser(cx, |b, w, cx| b.new_tab_page(w, cx))))
                    .on_action(cx.listener(|this, _: &crate::BurnerTab, _, cx| this.in_browser(cx, |b, w, cx| b.open_burner(w, cx))))
                    .on_action(cx.listener(|this, _: &crate::PrivateSpace, _, cx| this.in_browser(cx, |b, w, cx| b.open_private_space(w, cx))))
                    .on_action(cx.listener(|this, _: &crate::ReopenClosedTab, _, cx| this.in_browser(cx, |b, w, cx| b.reopen_closed_tab(w, cx))))
                    .on_action(cx.listener(|this, _: &crate::OpenFile, _, cx| this.in_browser(cx, |b, w, cx| b.choose_file(w, cx))))
                    .on_action(
                        cx.listener(|this, _: &crate::OpenLocation, _, cx| this.in_browser(cx, |b, w, cx| b.open_command(crate::CommandMode::Current, w, cx))),
                    )
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                if keys.modifiers.secondary() && !keys.modifiers.shift && !keys.modifiers.alt {
                    match keys.key.as_str() {
                        "f" => window.focus(&this.search.focus_handle(cx)),
                        digit => match digit.parse::<usize>() {
                            Ok(n @ 1..=6) => this.set_tab(n - 1, cx),
                            _ => return,
                        },
                    }
                    return cx.stop_propagation();
                }
                let step = match keys.key.as_str() {
                    "left" => -1,
                    "right" => 1,
                    "tab" if keys.modifiers.shift => return window.focus_prev(),
                    "tab" => return window.focus_next(),
                    _ => return,
                };
                if this.focus.is_focused(window) && !keys.modifiers.modified() {
                    this.set_tab((tab_of(this.pane) as isize + step).clamp(0, TABS.len() as isize - 1) as usize, cx);
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .map(|d| ui::glass::GlassExt::panel(d, 0., Theme::panel()))
            .text_size(px(TEXT))
            .text_color(Theme::text())
            .font_family(Theme::font())
            .child(bar)
            .child(content)
    }
}

/// The minute is part of the key so the days shown move on, on the next repaint, without a new count.
type CardKey = (u64, i64, Option<Profile>, Option<(bool, Id)>);

/// Whether Tarn is the default browser; `None` outside an app bundle.
fn default_browser() -> Option<bool> {
    engine::bundle_identifier().map(|_| engine::is_default_browser())
}

/// The traffic lights sit in the top 30 pt; the tabs below them.
const HAPTICS_NOTE: &str = "A tap on a haptic trackpad for switches, closed tabs, Reload, copies and addresses Tarn does not open.";
const TAB_BAR_HEIGHT: f32 = 84.;
const TAB_HEIGHT: f32 = 52.;
const SEARCH_WIDTH: f32 = 150.;
const CONTENT_WIDTH: f32 = 760.;

impl SettingsWindow {
    fn general(&self, s: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        div()
            .child(section("Updates"))
            .child(if s.updater {
                group()
                    .child(self.pref_row(
                        true,
                        Pref::UpdateChecks,
                        "Check for updates automatically",
                        (
                            "Once a day from GitHub.",
                            if cfg!(windows) {
                                "Updates are signed; Tarn offers to restart once one is downloaded."
                            } else {
                                "Updates are signed and install when you quit Tarn."
                            },
                        ),
                        s.prefs.get(Pref::UpdateChecks),
                        cx,
                    ))
                    .child(self.pref_row(
                        false,
                        Pref::NightlyUpdates,
                        "Nightly builds",
                        (
                            "Daily builds of the latest changes, before release testing.",
                            "They are signed too. Switching back keeps this build until a newer release.",
                        ),
                        s.prefs.get(Pref::NightlyUpdates),
                        cx,
                    ))
                    .child(Self::update_row(s))
            } else {
                group().child(row(true).child(label("Check for updates automatically")).child(value("Not set up in this build")))
            })
            .child(
                group().mt_3().child(row(true).child(label("Tarn version")).child(value(platform::updater::VERSION))).child(
                    row(false)
                        .child(text_block("Set up Tarn again", "The first-run choices: tabs, colours, frame, search, Shield and apps."))
                        .child(button("setup-again", "Start…", false).on_click(cx.listener(|this, _, _, cx| this.in_main(cx, |b, w, cx| b.open_setup(w, cx))))),
                ),
            )
            .child(section("More"))
            .child(
                self.folds(
                    SettingsPane::General,
                    (cfg!(windows) || cfg!(feature = "chromium"))
                        .then(|| {
                            FoldRow::Fold(
                                Fold::Engine,
                                Icon::Globe,
                                cfg!(windows).then(|| "Chromium, and what it may ask Google.".to_owned()),
                                (!self.folded(Fold::Engine)).then(|| {
                                    div()
                                        .when(cfg!(feature = "chromium"), |d| {
                                            d.child(section("Default engine")).child(group().child(self.web_engine_row(s, cx)))
                                        })
                                        .when(cfg!(windows) || (cfg!(feature = "chromium") && s.chromium_allowed), |d| {
                                            d.child(section("Chromium and Google")).child(self.google_requests(s, cx))
                                        })
                                        .into_any_element()
                                }),
                            )
                        })
                        .into_iter()
                        .chain([FoldRow::Fold(Fold::About, Icon::Info, None, (!self.folded(Fold::About)).then(|| self.about(cx)))])
                        .collect(),
                    cx,
                ),
            )
            .into_any_element()
    }

    fn about(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .pt_2()
            .child(
                group()
                    .child(self.link_row(
                        true,
                        "about-licence",
                        browser_core::LICENCE,
                        "Free software you may share and change.",
                        browser_core::LICENCE_URL,
                        cx,
                    ))
                    .child(self.link_row(false, "about-source", "Source code", "Tarn's full source is public on GitHub.", browser_core::SOURCE_URL, cx))
                    .child(self.link_row(
                        false,
                        "about-privacy",
                        "Privacy notice",
                        "What Tarn stores and which connections it makes.",
                        browser_core::PRIVACY_URL,
                        cx,
                    ))
                    .child(self.link_row(false, "about-imprint", "Imprint", "Quavon UG (haftungsbeschränkt), Tarn's publisher.", browser_core::IMPRINT_URL, cx))
                    .when_some(licenses(), |d, path| {
                        d.child(
                            row(false)
                                .child(text_block("Open-source licences", "Chromium, CEF, Sparkle and the Rust crates Tarn is built from."))
                                .child(button("show-licenses", ui::controls::REVEAL, false).on_click(move |_, _, _| engine::reveal_in_finder(&path))),
                        )
                    }),
            )
            .into_any_element()
    }

    fn update_row(s: &Snapshot) -> Div {
        let (checking, checked_well) = s.update_check;
        let check =
            ui::controls::progress_button("update-check", "Check Now", false, checking, checked_well).on_click(|_, _, cx| crate::shared::check_for_updates(cx));
        let text = match (&s.update_ready, s.prefs.get(Pref::NightlyUpdates)) {
            (Some(version), _) => text_block(format!("Tarn {version} is ready"), "Downloaded and verified; it installs when Tarn restarts."),
            (None, true) => text_block("Nightly channel", "A new release reaches it as the next nightly build."),
            (None, false) => text_block("Release channel", "Tested releases only."),
        };
        row(false).child(text).child(div().flex().gap_2().child(check).when(s.update_ready.is_some(), |d| {
            d.child(button("update-restart", "Restart to Update", true).on_click(|_, _, cx| crate::shared::restart_to_update(cx)))
        }))
    }

    fn link_row(&self, first: bool, id: &'static str, title: &'static str, detail: &'static str, url: &'static str, cx: &mut Context<Self>) -> Div {
        row(first).child(text_block(title, detail)).child(ui::controls::row_action(id, Icon::ExternalLink, "Open").on_click(cx.listener(
            move |this, _, _, cx| {
                if let Ok(url) = url::Url::parse(url) {
                    this.in_main(cx, move |b, w, cx| b.new_tab(&url, w, cx));
                }
            },
        )))
    }

    fn google_requests(&self, s: &Snapshot, cx: &mut Context<Self>) -> Div {
        const TIME: &str = "Off: Tarn blocks this request. When on, Chromium asks Google's time server (clients2.google.com) for the current time when it starts; Google sees the request and your IP address. Turn it on only if your computer's clock is often wrong. Applies to every profile, the next time Tarn starts.";
        group().child(last_row(self.pref_row(
            true,
            Pref::ChromiumNetworkTime,
            "Let Chromium check the time with Google",
            TIME,
            s.prefs.get(Pref::ChromiumNetworkTime),
            cx,
        )))
    }

    fn web_engine_row(&self, s: &Snapshot, cx: &mut Context<Self>) -> Div {
        let closed = s.chromium_closed.filter(|_| s.chromium_allowed);
        let detail = if let Some(closed) = closed {
            closed
        } else if s.chromium_allowed {
            "For new tabs and tabs restored without an engine of their own. Lockdown sites always open in WebKit."
        } else if s.updater {
            "Chromium can be the default only while Tarn checks for updates automatically."
        } else {
            "Chromium can become the default once Tarn checks for updates automatically, which this build does not."
        };
        let options = [WebEngine::WebKit, WebEngine::Chromium].into_iter().enumerate().map(|(ix, engine)| {
            let available = engine == WebEngine::WebKit || (s.chromium_allowed && closed.is_none());
            let (name, selected) = (crate::tabs::web_engine_name(engine), engine == s.web_engine);
            if !available && !selected {
                return disabled_segment(("web-engine", ix), name).into_any_element();
            }
            tab_stop(segment(("web-engine", ix), name, selected))
                .when(available, |d| d.on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, w, cx| b.set_default_web_engine(engine, w, cx)))))
                .into_any_element()
        });
        wide_row(true, text_block("Default web engine", detail), segmented("default-engine").children(options))
    }

    fn appearance(&self, s: &Snapshot, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(card) = self.store_card(cx) {
            return card;
        }
        let theme_accent = crate::themes::theme_accent(&crate::shared::core(cx)) >> 8;
        let colors = std::iter::once((crate::prefs::THEME_ACCENT, theme_accent)).chain(ACCENTS.iter().copied());
        let accents = div().flex().gap_2().children(colors.enumerate().map(|(ix, (name, color))| {
            let glyph = (ix == 0).then(|| icon(Icon::Palette, 11., Theme::on_fill(rgb(color))));
            tab_stop(swatch(("accent", ix), rgb(color), ix == s.accent, 18.))
                .children(glyph)
                .tooltip(ui::controls::tooltip(if ix == 0 { "The theme's own accent" } else { name }, None))
                .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, _, cx| b.set_choice(Choice::Accent, ix, cx))))
        }));
        let toolbar = if s.prefs.get(Pref::SidebarToolbar) { 0 } else { 1 + s.prefs.get(Pref::CompactToolbar) as usize };
        let tabs = self.browser.upgrade().and_then(|b| PLACEMENTS.iter().position(|p| *p == b.read(cx).tab_placement)).unwrap_or(0);
        let motion = "Pop-ups, cards, tabs and the sidebar appear without animation, and the search bar effect and the backdrop hold still.";
        let reduce_motion = if s.reduce && !s.prefs.get(Pref::ReduceMotion) {
            let system = if cfg!(windows) {
                "On while animations are off in Windows settings."
            } else {
                "On while Reduce motion is on in macOS Accessibility settings."
            };
            row(true).child(self.described("Reduce motion", (system, motion), cx)).child(switch(true).opacity(0.5)).into_any_element()
        } else {
            self.pref_row(true, Pref::ReduceMotion, "Reduce motion", motion, s.prefs.get(Pref::ReduceMotion), cx).into_any_element()
        };
        div()
            .child(section("Theme"))
            .child(group().children(self.theme_rows(cx)).child(row(false).child(text_block("Accent", "Buttons, selection and focus.")).child(accents)).child(
                self.choice_row(
                    false,
                    "Logo",
                    browser_core::prefs::LOGO_NOTE,
                    &browser_core::prefs::LOGO_CHOICES,
                    s.prefs.get(Pref::OriginalLogo) as usize,
                    |b, ix, cx| b.set_pref(Pref::OriginalLogo, ix == 1, cx),
                    cx,
                ),
            ))
            .child(section("Layout"))
            .child(
                group()
                    .child(self.choice_row(
                        true,
                        "Design",
                        browser_core::settings::DESIGN_NOTE,
                        &["Sidebar", "Classic", "Compact"],
                        toolbar,
                        |b, ix, cx| {
                            b.set_pref(Pref::SidebarToolbar, ix == 0, cx);
                            if ix > 0 {
                                b.set_pref(Pref::CompactToolbar, ix == 2, cx);
                            }
                        },
                        cx,
                    ))
                    .child(self.choice_row(
                        false,
                        "Tabs",
                        (
                            "In the sidebar, in a strip across the top, or behind a gestures bar at the bottom.",
                            format!(
                                "With tabs on top or the gestures bar the sidebar is hidden; Toggle Sidebar ({}) brings it back. Swipe sideways on the bar to switch tabs, up to see them all.",
                                crate::shortcuts::shown(&crate::ToggleSidebar, cx)
                            ),
                        ),
                        &["Sidebar", "Top", "Gestures"],
                        tabs,
                        |b, ix, cx| {
                            let placement = PLACEMENTS[ix];
                            placement.save(&b.core.disk).ok();
                            b.set_tab_placement(placement, cx);
                            crate::shared::others(cx, move |b, _, cx| b.set_tab_placement(placement, cx));
                        },
                        cx,
                    ))
                    .child(self.pref_row(
                        false,
                        Pref::QuickLinks,
                        browser_core::quick_links::SHOW_LABEL,
                        browser_core::quick_links::SHOW_NOTE,
                        s.prefs.get(Pref::QuickLinks),
                        cx,
                    ))
                    .children(self.calendar_row(cx)),
            )
            .child(section("More"))
            .children(self.folded(Fold::Themes).then(|| self.appearance_message()).flatten())
            .child(self.folds(
                SettingsPane::Appearance,
                vec![
                    FoldRow::Fold(Fold::Themes, Icon::Palette, None, (!self.folded(Fold::Themes)).then(|| self.theme_sections(window, cx).into_any_element())),
                    FoldRow::Fold(Fold::Effects, Icon::Zap, None, (!self.folded(Fold::Effects)).then(|| self.effect_sections(cx))),
                    FoldRow::Fold(
                        Fold::Window,
                        Icon::AppWindow,
                        None,
                        (!self.folded(Fold::Window)).then(|| {
                            div()
                                .pt_2()
                                .child(
                                    group()
                                        .child(self.pref_row(
                                            true,
                                            Pref::CompactDensity,
                                            "Compact density",
                                            browser_core::prefs::COMPACT_NOTE,
                                            s.prefs.get(Pref::CompactDensity),
                                            cx,
                                        ))
                                        .child(self.pref_row(
                                            false,
                                            Pref::AutoHideSidebar,
                                            "Hide sidebar automatically",
                                            (
                                                "It slides in at the window's left edge.",
                                                format!(
                                                    "While the sidebar is hidden ({}), resting the pointer at the left edge slides it in over the page.",
                                                    crate::shortcuts::shown(&crate::ToggleSidebar, cx)
                                                ),
                                            ),
                                            s.prefs.get(Pref::AutoHideSidebar),
                                            cx,
                                        ))
                                        .child(last_row(self.pref_row(
                                            false,
                                            Pref::HideToolbar,
                                            "Hide toolbar",
                                            (
                                                "It comes back at the window's top edge.",
                                                "While the sidebar is shown and the address field sits above the page, the bar above the page stays hidden until the pointer reaches the window's top edge or you open the address field.",
                                            ),
                                            s.prefs.get(Pref::HideToolbar),
                                            cx,
                                        ))),
                                )
                                .child(section("Window"))
                                .child(group().children(self.design_rows(true, cx)))
                                .child(section("Shape"))
                                .child(group().children(self.shape_rows(cx)))
                                .child(section("Sidebar"))
                                .child(
                                    group()
                                        .child(self.choice_row(
                                            true,
                                            "Pinned sites",
                                            TileShape::NOTE,
                                            &TileShape::NAMES,
                                            TileShape::new(s.prefs.get(Pref::SmallTiles), s.prefs.get(Pref::WideTiles)).index(),
                                            |b, ix, cx| {
                                                let shape = TileShape::from_index(ix);
                                                b.set_pref(Pref::SmallTiles, shape == TileShape::Compact, cx);
                                                b.set_pref(Pref::WideTiles, shape == TileShape::Wide, cx);
                                            },
                                            cx,
                                        ))
                                        .child(self.choice_row(
                                            false,
                                            "Groups and folders",
                                            browser_core::settings::GROUPS_NOTE,
                                            &["Cards", "Classic"],
                                            !s.prefs.get(Pref::SidebarCards) as usize,
                                            |b, ix, cx| b.set_pref(Pref::SidebarCards, ix == 0, cx),
                                            cx,
                                        ))
                                        .child(self.choice_row(
                                            false,
                                            "Tab previews",
                                            browser_core::settings::PREVIEWS_NOTE,
                                            &["Page", "Title", "Off"],
                                            if !s.prefs.get(Pref::HoverCards) {
                                                2
                                            } else if s.prefs.get(Pref::PagePreviews) {
                                                0
                                            } else {
                                                1
                                            },
                                            |b, ix, cx| {
                                                b.set_pref(Pref::HoverCards, ix < 2, cx);
                                                b.set_pref(Pref::PagePreviews, ix == 0, cx);
                                                b.hide_hover_card(cx);
                                            },
                                            cx,
                                        ))
                                        .child(self.pref_row(
                                            false,
                                            Pref::SidebarChats,
                                            "Chats",
                                            "Your latest assistant chats, while the profile's AI is on.",
                                            s.prefs.get(Pref::SidebarChats),
                                            cx,
                                        ))
                                        .child(self.pref_row(
                                            false,
                                            Pref::SidebarBookmarks,
                                            "Bookmarks",
                                            "The profile's bookmarks and folders, folded until you open them.",
                                            s.prefs.get(Pref::SidebarBookmarks),
                                            cx,
                                        ))
                                        .child(self.pref_row(
                                            false,
                                            Pref::FavoritesEverywhere,
                                            "Favorites in every space",
                                            browser_core::settings::FAVORITES_NOTE,
                                            s.prefs.get(Pref::FavoritesEverywhere),
                                            cx,
                                        ))
                                        .child(self.pref_row(
                                            false,
                                            Pref::UnreadDots,
                                            "Mark changed tabs",
                                            browser_core::settings::UNREAD_NOTE,
                                            s.prefs.get(Pref::UnreadDots),
                                            cx,
                                        ))
                                        .child(self.pref_row(
                                            false,
                                            Pref::PullRequestGroup,
                                            "Group pull requests",
                                            "Pull and merge request tabs you open from now on gather under the pinned tabs.",
                                            s.prefs.get(Pref::PullRequestGroup),
                                            cx,
                                        ))
                                        .child(last_row(self.pref_row(
                                            false,
                                            Pref::DimSleeping,
                                            "Dim sleeping tabs",
                                            "Greyed icons with a moon beside them.",
                                            s.prefs.get(Pref::DimSleeping),
                                            cx,
                                        ))),
                                )
                                .into_any_element()
                        }),
                    ),
                    FoldRow::Fold(
                        Fold::Motion,
                        Icon::Sparkles,
                        None,
                        (!self.folded(Fold::Motion)).then(|| {
                            div()
                                .pt_2()
                                .child(
                                    group()
                                        .child(reduce_motion)
                                        .when(cfg!(target_os = "macos"), |g| {
                                            g.child(self.pref_row(false, Pref::Haptics, "Haptics", HAPTICS_NOTE, s.prefs.get(Pref::Haptics), cx))
                                        })
                                        .child(last_row(self.pref_row(
                                            false,
                                            Pref::FeatureHints,
                                            "Shortcut tips",
                                            browser_core::hints::NOTE,
                                            s.prefs.get(Pref::FeatureHints),
                                            cx,
                                        ))),
                                )
                                .into_any_element()
                        }),
                    ),
                ],
                cx,
            ))
            .into_any_element()
    }

    fn tabs(&self, s: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        div()
            .child(section("Sleeping tabs"))
            .child(
                group()
                    .child(self.choice_row(
                        true,
                        "Tabs kept awake",
                        ("The others sleep; fewer saves memory.", "A sleeping tab reloads when you return. Tabs playing video or audio stay awake."),
                        &LIVE_TABS,
                        s.live_tabs,
                        |b, ix, cx| b.set_choice(Choice::LiveTabs, ix, cx),
                        cx,
                    ))
                    .child(self.choice_row(
                        false,
                        "Sleep background tabs after",
                        (
                            "Tabs playing video or audio stay awake.",
                            "A tab left for this long sleeps and reloads when you return. Past 1 GB of background tabs, the heaviest sleep after ten minutes, pinned tabs after 30.",
                        ),
                        &Choice::SleepAfter.options(),
                        s.sleep_after,
                        |b, ix, cx| b.set_choice(Choice::SleepAfter, ix, cx),
                        cx,
                    ))
                    .child(self.choice_row(
                        false,
                        "Close unused tabs after",
                        "Unpinned tabs left unopened this long move to Library › Bookmarks › Archived Tabs.",
                        &Choice::ArchiveAfter.options(),
                        s.archive_after,
                        |b, ix, cx| b.set_choice(Choice::ArchiveAfter, ix, cx),
                        cx,
                    )),
            )
            .child(section("Opening and closing"))
            .child(
                group()
                    .child(self.choice_row(
                        true,
                        "New tab opens",
                        "The command card with the search field, or the start page.",
                        &["Command card", "Start page"],
                        s.prefs.get(Pref::NewTabStartPage) as usize,
                        |b, ix, cx| b.set_pref(Pref::NewTabStartPage, ix == 1, cx),
                        cx,
                    ))
                    .child(self.choice_row(
                        false,
                        "After closing a tab",
                        "Which neighbour becomes active.",
                        &["Next", "Previous"],
                        s.prefs.get(Pref::ClosePrevious) as usize,
                        |b, ix, cx| b.set_pref(Pref::ClosePrevious, ix == 1, cx),
                        cx,
                    ))
                    .child(self.choice_row(
                        false,
                        "A tab dragged out of the window opens",
                        (browser_core::settings::TEAR_OFF_NOTE, browser_core::settings::TEAR_OFF_MORE),
                        &["Temporary window", "Full window"],
                        usize::from(!s.prefs.get(Pref::TearOffTemporary)),
                        |b, ix, cx| b.set_pref(Pref::TearOffTemporary, ix == 0, cx),
                        cx,
                    )),
            )
            .child(section("Gestures and media"))
            .child(
                group()
                    .child(self.pref_row(
                        true,
                        Pref::Gestures,
                        if cfg!(windows) { "Touchpad gestures" } else { "Trackpad gestures" },
                        if cfg!(windows) {
                            Detail::from(("Swipe between pages and tabs.", "Swiping between pages follows this after Tarn restarts."))
                        } else {
                            Detail::from("Swipe between pages and tabs.")
                        },
                        s.prefs.get(Pref::Gestures),
                        cx,
                    ))
                    .child(last_row(self.pref_row(
                        false,
                        Pref::AutoPictureInPicture,
                        "Picture in Picture when switching tabs",
                        (
                            "A playing video floats while you are in another tab.",
                            "Only a video playing with sound. It goes back into its page when you return.",
                        ),
                        s.prefs.get(Pref::AutoPictureInPicture),
                        cx,
                    ))),
            )
            .into_any_element()
    }

    fn search(&self, s: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let name = s.profile.as_ref().map(|p| bounded_title(&p.name)).unwrap_or_default();
        let choices = ENGINES.iter().enumerate().map(|(ix, engine)| (SharedString::from(engine.name), ix)).collect();
        let engine = Self::choices("engine", choices, s.engine, |this, ix, cx| this.with_browser(cx, |b, _, cx| b.set_search_engine(ix, cx)), cx);
        let engines = group()
            .child(row(true).child(text_block("Search engine", format!("For words you type that are not an address, in the profile “{name}”."))).child(engine));
        div()
            .child(section("Engine"))
            .child(engines)
            .child(section("Suggestions"))
            .child(group().child(last_row(self.pref_row(
                true,
                Pref::Suggestions,
                "Suggest open tabs and history",
                format!("Nothing you type leaves {} before you press {}.", ui::controls::THIS_DEVICE, if cfg!(windows) { "Enter" } else { "Return" }),
                s.prefs.get(Pref::Suggestions),
                cx,
            ))))
            .child(section("More"))
            .child(self.folds(
                SettingsPane::Search,
                vec![
                    FoldRow::Fold(
                        Fold::SearchMore,
                        Icon::Zap,
                        None,
                        (!self.folded(Fold::SearchMore)).then(|| {
                            group()
                                .child(self.pref_row(
                                    true,
                                    Pref::SearchShortcuts,
                                    "Search shortcuts",
                                    browser_core::settings::SEARCH_SHORTCUTS_NOTE,
                                    s.prefs.get(Pref::SearchShortcuts),
                                    cx,
                                ))
                                .child(last_row(self.pref_row(
                                    false,
                                    Pref::HistoryText,
                                    "Search the text of visited pages",
                                    (
                                        format!("Keeps up to 4 KB of each page's text on {}.", ui::controls::THIS_DEVICE),
                                        browser_core::settings::HISTORY_TEXT_MORE,
                                    ),
                                    s.prefs.get(Pref::HistoryText),
                                    cx,
                                )))
                                .into_any_element()
                        }),
                    ),
                    FoldRow::Fold(
                        Fold::Links,
                        Icon::Link,
                        None,
                        (!self.folded(Fold::Links)).then(|| {
                            group()
                                .mt_2()
                                .child(self.choice_row(
                                    true,
                                    "Open links from other apps in",
                                    browser_core::prefs::MINI_WINDOW_NOTE,
                                    &browser_core::prefs::MINI_WINDOW_CHOICES,
                                    if s.prefs.get(Pref::MiniWindow) { 0 } else { 1 },
                                    |b, ix, cx| b.set_pref(Pref::MiniWindow, ix == 0, cx),
                                    cx,
                                ))
                                .child(last_row(self.pref_row(
                                    false,
                                    Pref::LocalhostFromApps,
                                    "Open localhost links from other apps",
                                    (
                                        format!(
                                            "A link to {} opens like a typed address and may lead elsewhere on your network. Off: Tarn refuses it.",
                                            ui::controls::THIS_DEVICE
                                        ),
                                        format!("{} Applies to every profile.", browser_core::settings::LOCALHOST_MORE),
                                    ),
                                    s.prefs.get(Pref::LocalhostFromApps),
                                    cx,
                                )))
                                .into_any_element()
                        }),
                    ),
                    FoldRow::Fold(
                        Fold::Downloads,
                        Icon::Download,
                        None,
                        (!self.folded(Fold::Downloads)).then(|| {
                            group()
                                .mt_2()
                                .child(self.pref_row(
                                    true,
                                    Pref::SortDownloads,
                                    "Sort downloads into folders",
                                    (
                                        "Images, Videos, Documents and more, inside Downloads.",
                                        "Audio, Archives and Installers get folders too; other types stay at the top.",
                                    ),
                                    s.prefs.get(Pref::SortDownloads),
                                    cx,
                                ))
                                .child(self.pref_row(
                                    false,
                                    Pref::SystemScreenshots,
                                    "Show system screenshots in the Library",
                                    ("Lists the screenshots the system saved, newest first, on the Downloads page.", SCREENSHOT_FOLDER),
                                    s.prefs.get(Pref::SystemScreenshots),
                                    cx,
                                ))
                                .child(self.pref_row(
                                    false,
                                    Pref::YtDlp,
                                    "Enable yt-dlp downloads",
                                    (
                                        "Uses your own yt-dlp program without cookies. Off by default.",
                                        "yt-dlp contacts the target site outside Tarn's Shield rules. Unavailable in private spaces, burner tabs and Lockdown pages.",
                                    ),
                                    s.prefs.get(Pref::YtDlp),
                                    cx,
                                ))
                                .child(self.pref_row(
                                    false,
                                    Pref::YtDlpAudioOnly,
                                    "Download audio only with yt-dlp",
                                    "Saves an audio stream (m4a when available) instead of video.",
                                    s.prefs.get(Pref::YtDlpAudioOnly),
                                    cx,
                                ))
                                .child(last_row(wide_row(
                                    false,
                                    self.described(
                                        "yt-dlp path",
                                        match &s.ytdlp_path {
                                            Some(path) => format!("Using {path}"),
                                            None => "Enter the full path to the yt-dlp program you installed.".to_owned(),
                                        },
                                        cx,
                                    ),
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(field(self.ytdlp_input.clone(), px(260.)))
                                        .child(button("ytdlp-save", "Save", Depth::Flat).on_click(cx.listener(|this, _, _, cx| this.save_ytdlp_path(cx))))
                                        .into_any_element(),
                                )))
                                .children(self.ytdlp_message.clone().map(|m| div().px_3().pb_2().text_size(px(TEXT_SMALL)).text_color(Theme::warning()).child(m)))
                                .into_any_element()
                        }),
                    ),
                ],
                cx,
            ))
            .into_any_element()
    }
}

/// Arms on the first call for `target`; returns true on a second call for the same target.
pub(crate) fn confirm_twice<T: PartialEq>(armed: &mut Option<T>, target: T) -> bool {
    if armed.take().is_some_and(|a| a == target) {
        return true;
    }
    *armed = Some(target);
    false
}

/// The saved profile of `browser` that Settings and the Library edit; none in a private space.
pub(crate) fn saved_profile(browser: &gpui::WeakEntity<Browser>, cx: &gpui::App) -> Option<Id> {
    match browser.upgrade()?.read(cx).model.profile()? {
        (false, id) => Some(id),
        (true, _) => None,
    }
}

pub(crate) fn password_colours() -> [f32; 18] {
    let mut values = [0.; 18];
    let panel = Secure::surface();
    let palette = [panel, Secure::text(), Secure::muted(), Secure::accent(), Secure::hover()];
    for (slot, colour) in values.as_chunks_mut::<3>().0.iter_mut().zip(palette) {
        let blend = |fg: f32, bg: f32| fg * colour.a + bg * (1. - colour.a);
        slot.copy_from_slice(&[blend(colour.r, panel.r), blend(colour.g, panel.g), blend(colour.b, panel.b)]);
    }
    values[15] = Theme::radius_panel();
    values[16] = TEXT;
    values[17] = TEXT_SMALL;
    values
}

#[cfg(test)]
mod tests {
    use super::confirm_twice;

    #[test]
    fn counts_get_thousands_separators() {
        assert_eq!(super::thousands(0), "0");
        assert_eq!(super::thousands(999), "999");
        assert_eq!(super::thousands(1000), "1,000");
        assert_eq!(super::thousands(502_431), "502,431");
        assert_eq!(super::thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn clear_confirmation_is_bound_to_one_profile() {
        let mut armed = None;
        assert!(!confirm_twice(&mut armed, (false, 1)));
        assert!(!confirm_twice(&mut armed, (false, 2)), "a different profile re-arms instead of clearing");
        assert!(confirm_twice(&mut armed, (false, 2)));
        assert_eq!(armed, None);
    }
}

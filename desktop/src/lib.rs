// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn's desktop shell on Rune. `cargo run` opens the window; `-- --snap out.png --scene <name>`
//! renders a scene headless.

mod agent;
mod assistant;
mod backdrop;
mod design;
mod dev;
mod drag;
mod extensions;
mod filters;
mod find_tabs;
mod folder_sync;
mod grow;
mod hidden;
mod icons;
mod keys;
mod library;
mod load_error;
mod marks_bar;
mod media;
mod menubar;
mod menus;
#[cfg_attr(any(windows, all(target_os = "linux", feature = "chromium-pages")), path = "native_chromium.rs")]
#[cfg_attr(all(target_os = "linux", not(feature = "chromium-pages")), path = "native_webkit/mod.rs")]
mod native;
#[cfg(target_os = "linux")]
mod native_linux;
mod net;
mod outdated;
mod own;
mod page_bar;
mod page_text;
mod palette;
mod passwords;
mod peek;
mod picker;
mod reader;
#[cfg(not(target_os = "macos"))]
mod refused;
mod row_actions;
mod safety;
mod settings;
mod sidebar;
mod spaces;
mod split;
mod state;
mod swipe;
mod switcher;
mod tab_menus;
mod themes;
mod tip;
mod toast;
mod told;
mod tools;
mod translate;
#[cfg(test)]
mod ui_tests;
mod updates;
mod views;
mod web;

use rune::{App, AppSpec, ColorScheme, Keymap, Tx, WindowOptions};
use state::{State, windows};

#[cfg(not(target_os = "macos"))]
const APP_ID: &str = "de.quavon.tarn";

/// What a second start looks for: a running Tarn with the same data, `own` being a folder other
/// than the usual one.
#[cfg(not(target_os = "macos"))]
fn instance_id(own: Option<&std::path::Path>) -> String {
    own.map_or(APP_ID.to_owned(), |dir| {
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
        format!("{APP_ID}.Data{:016x}", engine::agent_socket::fnv(dir.as_os_str().as_encoded_bytes()))
    })
}

/// How many glass sheets a window shows at once: the bars, the switcher's cards and a menu.
const GLASS: usize = 14;

pub fn run() {
    if let Some(why) = browser_core::data_dir_refused() {
        eprintln!("tarn: {why}");
        std::process::exit(2);
    }
    if native::CHROMIUM
        && let Some(code) = engine::osr::subprocess()
    {
        std::process::exit(code);
    }
    #[cfg(target_os = "macos")]
    if let Some(code) = engine::compiler_process() {
        std::process::exit(code);
    }
    #[cfg(target_os = "macos")]
    engine::chromium::register_early_malloc_zone();
    engine::startup::mark("main");
    #[cfg(target_os = "macos")]
    if let Some(why) = own::refused() {
        eprintln!("tarn: {why}");
        std::process::exit(2);
    }
    if inspected(std::env::args_os(), std::env::var_os("RUNE_INSPECT_SOCKET").is_some()) {
        eprintln!("tarn: Rune's inspect socket is not available in Tarn.");
        std::process::exit(2);
    }
    if !cfg!(debug_assertions) && staged(std::env::args_os()) {
        eprintln!("tarn: scenes are for development builds.");
        std::process::exit(2);
    }
    // Before anything is written into the data folder.
    #[cfg(windows)]
    let kept = {
        engine::refresh_browser_registration();
        browser_core::keep_portable_private(engine::restrict_to_user)
    };
    #[cfg(target_os = "linux")]
    let kept = None;
    if let Some(dir) = own::data_dir() {
        browser_core::crash::record_panics(dir);
    }
    if let Some(code) = agent::command_line() {
        std::process::exit(code);
    }
    #[cfg(all(target_os = "linux", not(feature = "chromium-pages")))]
    let pages = tarn_page_display::private_socket().unwrap_or_else(|why| {
        eprintln!("tarn: no display for pages: {why}");
        std::process::exit(1);
    });
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(target_os = "linux")]
        rune::set_app_id(APP_ID);
        rune::url_schemes(["http", "https"]);
        let own = !own::installed() || std::env::var_os("TARN_DATA_DIR").is_some() || browser_core::portable_dir().is_some();
        if !rune::single_instance(&instance_id(own::data_dir().filter(|_| own).as_deref())) {
            return;
        }
        // Before Rune opens a window: GTK takes its connection out of the environment, where Rune
        // would find it first.
        #[cfg(all(target_os = "linux", not(feature = "chromium-pages")))]
        if !native::start(pages) {
            return refused::show("Web pages cannot be shown, as GTK did not start.");
        }
        #[cfg(target_os = "linux")]
        if own::installed() && native_linux::earlier_runs() {
            return refused::show("Another Tarn is still running, perhaps the one from before an update. Quit it, then start Tarn again.");
        }
        // Before a profile opens: only the Tarn that holds the data may, and what is wiped until
        // Chromium starts is noted there.
        if let Err(why) = engine::osr::prepare(&web::data_root()) {
            return refused::show(web::not_started(why));
        }
        #[cfg(all(target_os = "linux", not(feature = "chromium-pages")))]
        native::open(own::data_dir().unwrap_or_else(std::env::temp_dir));
    }
    #[cfg(target_os = "macos")]
    {
        engine::menu::disable_saved_application_state();
        engine::menu::keep_menu_bar_from_crashing();
        engine::give_keyboard_only_from_shell();
    }
    // Elsewhere the shell draws the page itself, so its own glass can blur it.
    browser_core::theme_library::set_system_glass(native::system_glass());
    browser_core::theme_library::set_lake(true);
    browser_core::theme_library::set_lake_without_glass(true);
    #[cfg(target_os = "macos")]
    let kept = match browser_core::container::at_start(engine::bundle_identifier().as_deref(), platform::xpc::sandboxed()) {
        Ok(kept) => kept,
        Err(detail) => return engine::alert(browser_core::container::MOVE_FAILED, &detail),
    };
    engine::startup::reach_screen();
    // Opened before the window, which stands where the last run left it.
    let state = State::launch(kept);
    let place = state.last_place();
    let spec = AppSpec::<State> {
        scenes: &[
            ("window", |_| {}),
            ("tabs", |s| s.demo_tabs()),
            ("tabs-light", |s| {
                s.theme = state::Theme::Light;
                s.demo_tabs();
            }),
            ("tabs-dark", |s| {
                s.theme = state::Theme::Dark;
                s.demo_tabs();
            }),
            ("sidebar", |s| s.demo_sidebar()),
            ("sidebar-spaces", |s| {
                s.demo_sidebar();
                if let Some((_, profile)) = s.model.profile() {
                    s.core.disk.create_space(profile, "Work", "").ok();
                }
                s.model.reload_spaces(&s.core);
                s.sync();
            }),
            ("sidebar-light", |s| {
                s.theme = state::Theme::Light;
                s.demo_sidebar();
            }),
            ("split", |s| {
                s.demo_sidebar();
                s.split_with(s.model.ephemeral_keys().last().copied());
            }),
            ("sidebar-style", |s| {
                s.demo_sidebar();
                if let Some(id) = s.model.groups.first().map(|g| g.id) {
                    s.begin_style(state::sidebar::Subject::Group(id));
                }
            }),
            ("sidebar-rename", |s| {
                s.demo_sidebar();
                if let Some(id) = s.model.folders.first().map(|f| f.id) {
                    s.begin_rename(state::sidebar::Subject::Folder(id));
                }
                s.bar.card = s.model.ephemeral_keys().first().copied();
            }),
            ("sidebar-peek", |s| {
                s.demo_sidebar();
                s.sidebar = false;
                s.bar.peek.opened();
            }),
            ("switcher", |s| {
                s.demo_sidebar();
                s.press_switcher(true);
                if let Some((open, ..)) = &mut s.switcher {
                    open.shown = true;
                }
            }),
            ("command", |s| s.open_command()),
            ("space-new", |s| {
                s.demo_sidebar();
                s.edit_space(keys::Command::NewSpace);
            }),
            ("space-edit", |s| {
                s.demo_sidebar();
                s.edit_space(keys::Command::EditSpace);
                if let Some(e) = &mut s.editor {
                    e.pick_colour("#c2410c");
                    e.draft.schedule.days = 0b011_1110;
                }
            }),
            ("library", |s| {
                s.demo_library();
                s.show_shelf(library::Shelf::Bookmarks);
            }),
            ("downloads", |s| {
                s.demo_library();
                s.show_shelf(library::Shelf::Downloads);
            }),
            ("sidebar-downloads", |s| {
                s.demo_downloads(&[("Invoice 2026-12.pdf", 231_000, "finished"), ("Mountains.jpg", 4_300_000, "finished"), ("talk.mp4", 0, "failed")]);
            }),
            ("sidebar-downloads-none", |s| s.demo_downloads(&[])),
            ("sidebar-downloads-many", |s| {
                s.demo_downloads(&[
                    ("setup-of-a-tool-with-quite-a-long-name-4.2.1.dmg", 188_000_000, "finished-unquarantined"),
                    ("Quarterly report of the whole group, final version.docx", 1_900_000, "finished"),
                    ("photos.zip", 734_000_000, "finished"),
                    ("Mountains.jpg", 4_300_000, "finished"),
                    ("talk.mp4", 0, "failed"),
                    ("notes.txt", 900, "finished"),
                    ("older.txt", 900, "finished"),
                ]);
            }),
            ("sidebar-today", |s| s.demo_calendar(DAY)),
            ("sidebar-today-open", |s| {
                s.demo_calendar(DAY);
                s.toggle_today(&mut rune::Tx::default());
            }),
            ("sidebar-today-one", |s| {
                s.demo_calendar(&[("Planning of the coming quarter with the whole team and guests", 200, 60, "https://meet.example/plan")]);
                s.toggle_today(&mut rune::Tx::default());
            }),
            ("sidebar-today-over", |s| {
                s.demo_calendar(&[]);
                s.toggle_today(&mut rune::Tx::default());
            }),
            ("history", |s| {
                s.demo_library();
                s.show_shelf(library::Shelf::History);
            }),
            ("quick-links", |s| s.demo_quick_links()),
            ("notes", |s| s.demo_entries(library::Shelf::Notes)),
            ("note", |s| {
                s.demo_entries(library::Shelf::Notes);
                s.open_row(0);
            }),
            ("snippets", |s| s.demo_entries(library::Shelf::Snippets)),
            ("easels", |s| s.demo_entries(library::Shelf::Easels)),
            ("easel", |s| {
                s.demo_entries(library::Shelf::Easels);
                s.open_row(0);
            }),
            ("snapshots", |s| s.demo_entries(library::Shelf::Snapshots)),
            ("memory", |s| s.demo_entries(library::Shelf::Memory)),
            ("easel-light", |s| {
                s.theme = state::Theme::Light;
                s.demo_entries(library::Shelf::Easels);
                s.open_row(0);
            }),
            ("notes-light", |s| {
                s.theme = state::Theme::Light;
                s.demo_entries(library::Shelf::Notes);
            }),
            ("quick-links-light", |s| {
                s.theme = state::Theme::Light;
                s.demo_quick_links();
                s.add_quick_link();
            }),
            ("notes-private", |s| {
                s.private_space();
                s.show_shelf(library::Shelf::Notes);
            }),
            ("reader", |s| s.demo_reader()),
            ("peek", |s| {
                s.demo_tabs();
                s.open_peek(s.model.active, "https://en.wikipedia.org/wiki/Cirque", None);
            }),
            ("media", |s| s.demo_media()),
            ("swipe", |s| s.demo_swipe()),
            ("deck", |s| {
                s.demo_tabs();
                s.tools.deck = Some(swipe::Deck::on(1));
            }),
            ("setup", |s| s.begin_setup()),
            ("setup-import", |s| {
                s.begin_setup();
                s.setup_go(browser_core::onboarding::Scene::Bring);
            }),
            ("setup-look", |s| {
                s.begin_setup();
                s.setup_go(browser_core::onboarding::Scene::Look);
            }),
            ("setup-card", |s| {
                s.begin_setup();
                s.setup_go(browser_core::onboarding::Scene::Card);
            }),
            ("setup-shield", |s| {
                s.begin_setup();
                s.setup_go(browser_core::onboarding::Scene::Shield);
            }),
            ("compact", |s| {
                s.demo_tabs();
                s.set_switch(browser_core::prefs::COMPACT, true);
                s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, true);
                s.offer("Tab closed", "Undo", |_, _| {});
            }),
            ("prompt", |s| s.demo_prompt(engine::PromptKind::Camera)),
            ("prompt-location", |s| s.demo_prompt(engine::PromptKind::Location)),
            ("prompt-sign-in", |s| s.demo_prompt(engine::PromptKind::Credentials { realm: "Staging".into(), failed: false })),
            ("prompt-confirm", |s| s.demo_prompt(engine::PromptKind::Confirm)),
            ("prompt-extension", |s| s.demo_prompt(engine::PromptKind::ExtensionAccess { extension: "Vault".into(), key: "a".into() })),
            ("popup-blocked", |s| s.demo_event(engine::Event::PopupBlocked(url::Url::parse("https://ads.example/").ok()))),
            ("site-blocked", |s| {
                if let Ok(url) = url::Url::parse("https://malware.example/") {
                    s.demo_event(engine::Event::Blocked { url, message: String::new(), category: Some(shield::Category::Malware) });
                }
            }),
            ("certificate", |s| {
                if let Ok(url) = url::Url::parse("https://192.168.1.2:8006/") {
                    s.demo_event(engine::Event::CertificateError { url, problem: engine::cert::Problem::Untrusted, chain: Vec::new() });
                }
            }),
            ("outdated", |s| {
                s.demo_tabs();
                s.demo_outdated(28);
            }),
            ("outdated-ask", |s| {
                s.demo_tabs();
                s.demo_outdated(28);
                s.demo_outdated_ask();
            }),
            ("outdated-bar", |s| {
                s.demo_tabs();
                s.demo_outdated(28);
                s.core.continue_chromium(true);
            }),
            ("extension-sign-in", |s| s.demo_sign_in()),
            ("sign-in-waits", |s| {
                s.demo_sign_in();
                if let Some(key) = s.model.ephemeral_keys().first() {
                    s.select_key(*key);
                }
            }),
            ("shield-waits", |s| {
                s.demo_tabs();
                std::mem::forget(engine::hold_for_filter_lists());
                s.held_since = Some(std::time::Instant::now() - browser_core::site::SHIELD_WAIT);
            }),
            ("page-hangs", |s| s.demo_hang()),
            ("site-script-draft", |s| {
                s.demo_tabs();
                s.demo_script();
                s.demo_draft();
            }),
            ("site-script", |s| {
                s.demo_tabs();
                s.demo_script();
            }),
            ("site-card", |s| {
                s.demo_tabs();
                s.safety.site_card = true;
            }),
            ("assistant", |s| s.demo_assistant()),
            ("assistant-off", |s| {
                s.demo_tabs();
                s.show_assistant(true);
            }),
            ("settings-ai", |s| {
                s.demo_assistant();
                s.open_settings(state::Section::Ai);
            }),
            ("agent", |s| s.demo_agent()),
            ("extensions", |s| {
                s.demo_tabs();
                s.demo_extension();
            }),
            ("extension-servers", |s| {
                s.demo_tabs();
                s.demo_extension();
                s.demo_ask();
            }),
            ("settings-extensions", |s| {
                s.demo_extension();
                s.open_settings(state::Section::Extensions);
            }),
            ("extension-consent", |s| s.demo_consent()),
            ("settings-privacy", |s| s.open_settings(state::Section::Privacy)),
            ("settings-themes", |s| s.open_settings(state::Section::Themes)),
            ("settings", |s| s.open_settings(state::Section::General)),
            ("theme-lake", |s| s.demo_look("lake", false)),
            ("theme-lake-light", |s| s.demo_look("lake-light", true)),
            ("theme-prompt", |s| {
                s.demo_look("lake", false);
                s.demo_prompt(engine::PromptKind::Camera);
            }),
            ("backdrop-fog", |s| s.demo_backdrop("", "glow")),
            ("backdrop-waves", |s| {
                s.demo_backdrop("@tarn-backdrop { name: \"Waves\"; } @tarn-layer waves { opacity: 60; } @tarn-layer particles { shape: dot; count: 90; motion: drift; react: avoid; }", "flames");
            }),
            ("json", |s| s.demo_dev("json")),
            ("page-source", |s| s.demo_dev("source")),
            ("measure", |s| s.demo_dev("measure")),
            ("device-size", |s| s.demo_dev("size")),
            ("local-servers", |s| {
                s.demo_dev("json");
                s.model.active = None;
                s.sync();
            }),
        ],
        min_size: Some(windows::MIN_SIZE),
        poll: Some(poll),
        setup: Some(setup),
        on_key: Some(views::number_keys),
        families: (if cfg!(target_os = "macos") { "system-ui" } else { "Inter, system-ui" }, "ui-monospace"),
        ..AppSpec::new("Tarn", place.map_or(windows::SIZE, |(_, size)| size), || unreachable!("`App::init` has the state"), window_view)
    };
    let menu = menubar::items(&state);
    let app = App::new(spec).max_native_materials(GLASS).init(move || state);
    let app = match place {
        Some((at, _)) => app.logical_position(at),
        None => app,
    };
    MENU.set(app.handle()).ok();
    #[cfg(target_os = "linux")]
    let app = app.on_open_args(state::incoming::open_args);
    menu.into_iter()
        .fold(app, App::menu_item)
        // Closing the first window hides it, so the others and downloads go on (`state::windows`).
        .keep_running()
        .turn_scope_with_key(windows::enter, windows::leave)
        .on_focus(windows::focused)
        .on_ime(views::page_ime)
        .on_placement(windows::placed)
        .on_close(windows::closed)
        .on_quit(windows::quitting)
        .on_reopen(windows::reopened)
        .on_open_url(state::incoming::open_url)
        .on_open_files(state::incoming::open_files)
        .color_scheme(ColorScheme::System)
        .titlebar(design::titlebar())
        .font_smoothing(design::FONT_SMOOTHING)
        .window_options(WindowOptions::default().transparent(views::GLASS))
        .keymap(keys::Bindings::default().keymap())
        // The other windows take it from here.
        .tab_visits_controls(true)
        .run();
}

/// Whether this launch asks Rune for its inspect socket, which would let other programs drive Tarn.
fn inspected(mut args: impl Iterator<Item = std::ffi::OsString>, variable: bool) -> bool {
    variable || args.any(|a| a == "--inspect-socket")
}

/// Whether this launch asks for a scene, which puts made-up state over the data it opens.
fn staged(mut args: impl Iterator<Item = std::ffi::OsString>) -> bool {
    args.any(|a| a.to_string_lossy().split('=').next() == Some("--scene"))
}

/// The browser window; in a headless `--snap` scene of Settings, which is a window of its own, that.
fn window_view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    static SETTINGS: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let args: Vec<String> = std::env::args().collect();
        args.iter().any(|a| a == "--snap") && args.iter().any(|a| a.starts_with("settings") || a == "extension-consent")
    });
    if *SETTINGS { settings::view(s, cx) } else { views::view(s, cx) }
}

/// After the first frame: Chromium, except for a `--snap` picture, and the filter lists from the cache and then GitHub.
fn setup(s: &mut State, waker: rune::Waker) {
    engine::chromium::set_google_time_check(browser_core::prefs::CHROMIUM_NETWORK_TIME.on(&s.core.disk));
    if !std::env::args().any(|a| a == "--snap") {
        s.engine.start(waker.clone(), browser_core::settings::passkeys(&s.core.disk));
    }
    #[cfg(any(target_os = "macos", windows))]
    {
        let wake = waker.clone();
        platform::memory::on_pressure(move || wake());
    }
    #[cfg(target_os = "macos")]
    if browser_core::prefs::ORIGINAL_LOGO.on(&s.core.disk) {
        native::show_logo(true);
    }
    native::shortcuts_first(keys::before_page().map(|s| s.title).chain([menubar::UNLOAD]).collect());
    s.start_extensions();
    s.start_updates();
    s.start_sync();
    let dir = own::data_dir().unwrap_or_else(std::env::temp_dir).join("filters");
    let updates = browser_core::onboarding::privacy::FILTER_UPDATES.on(&s.core.disk);
    s.filters = Some(filters::start(dir, updates, move || waker()));
    filters::install_builtin(s);
}

/// A browser window's poll, each frame and whenever something wakes it.
fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    s.restore_windows(tx);
    windows::look_again(tx);
    let changed = s.follow_others() | poll_window(s, tx) | run_asked(s, tx);
    // Pages wake the first window only; its answer here wakes the others.
    changed || s.others_waiting()
}

/// Settings has no pages; it only takes the menu bar's commands meant for it.
pub fn poll_settings(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    install_keymap(s, tx);
    menus::engine_ask::poll(s, tx);
    tx.wake_after_key(Wake::Settings.key(), std::time::Duration::from_secs(2));
    if std::mem::take(&mut s.ext.focus_server) {
        tx.focus("extension-server", true);
    }
    let changed = run_asked(s, tx) | s.outdated_moved() | s.check_default_browser() | s.poll_ai_settings();
    s.poll_shield_card(tx);
    // What Settings waits for wakes the first browser window only.
    if s.checking_updates() || s.tools.card.is_some() {
        tx.wake_after_key(Wake::Tick.key(), std::time::Duration::from_millis(250));
    }
    let said = s.settings_toast.as_ref().is_some_and(|t| !t.drawn());
    let left = s.expire_toast();
    if let Some(left) = left {
        tx.wake_after_key(Wake::Toast.key(), left);
    }
    changed || said || left.is_some_and(|left| left.is_zero())
}

/// A pick in the menu bar, which Rune always hands to the first window: it runs in the window
/// used last.
pub fn menu_command(s: &mut State, c: keys::Command, tx: &mut Tx) {
    use keys::Command as C;
    // With every window closed, a command that needs one gets one.
    if !s.any_open() && !matches!(c, C::NewWindow | C::PrivateWindow | C::BurnerWindow | C::Settings | C::Shortcuts | C::PrivacySettings | C::ManageProfiles) {
        s.open_window(windows::Start::New, tx);
        if c == C::NewTab {
            return;
        }
    }
    let act = move |s: &mut State, tx: &mut Tx| {
        // AppKit gives the menu bar a field's own key first.
        if c == C::UndoClose && views::undoes_typing(s, tx) {
            return tx.send_key(rune::KeyEvent { key: rune::Key::Command('z'), mods: rune::Mods::CMD });
        }
        views::run_command(s, c, tx);
    };
    in_window(s, s.focused.clone(), std::sync::Arc::new(act), tx);
}

/// What a pick in the menu bar does.
pub type Act = std::sync::Arc<dyn Fn(&mut State, &mut Tx) + Send + Sync>;

pub fn in_window(s: &mut State, to: String, act: Act, tx: &mut Tx) {
    if to == tx.window_key().unwrap_or(windows::MAIN) || !(s.parked.contains_key(&to) || to == windows::SETTINGS) {
        return act(s, tx);
    }
    s.asked.push((to, act));
}

fn run_asked(s: &mut State, tx: &mut Tx) -> bool {
    let here = tx.window_key().unwrap_or(windows::MAIN).to_owned();
    let mine: Vec<Act> = s.asked.extract_if(.., |(to, _)| *to == here).map(|(_, c)| c).collect();
    for act in &mine {
        act(s, tx);
    }
    !mine.is_empty()
}

/// Shows the first window again after it was closed.
pub fn show_main() {
    if let Some(h) = MENU.get() {
        h.open();
    }
}

/// What a poll asks for again as long as it lasts. Each has a key, which keeps one timer:
/// `wake_after` would add another at every poll, and each of those wakes the poll that adds the next.
#[derive(Clone, Copy)]
pub enum Wake {
    Settings = 1,
    Tick,
    Next,
    Held,
    Memory,
    Import,
    Toast,
    Chromium,
    MenuBar,
    Extensions,
    ExtensionHolds,
    Backdrop,
    ReadAloud,
    Offline,
    Session,
}

impl Wake {
    pub const fn key(self) -> rune::WakeKey {
        rune::WakeKey::new(self as u64)
    }
}

/// Every frame: pages report what they did, the Shield level reaches new navigations, and each
/// window has the current shortcuts.
fn poll_window(s: &mut State, tx: &mut Tx) -> bool {
    if s.want_settings {
        let section = s.section;
        settings::show(s, section, tx);
    }
    let dark = s.sites_see_dark();
    // The system's glass is light or dark as its window is, whatever this shell draws on it.
    let scheme = s.window_scheme();
    if s.scheme != scheme {
        s.scheme = scheme;
        tx.set_color_scheme(scheme);
    }
    if s.page_dark != dark {
        s.page_dark = dark;
        for page in s.pages.values() {
            page.set_dark(dark);
        }
    }
    let outdated = s.poll_outdated();
    let listed = filters::poll(s);
    let pages = web::poll(s) | s.poll_left(tx);
    let recoloured = std::mem::take(&mut s.themes.edge_moved);
    if recoloured && !s.still() {
        tx.animated();
        tx.color_motion(design::motion::BLEND);
    }
    let back = s.poll_offline(tx);
    let asked = s.poll_safety(tx);
    let (answered, more) = s.poll_assistant(tx);
    let (controlled, tick) = s.poll_agent(tx);
    if let Some(next) = [more, tick, s.poll_live_clips()].into_iter().flatten().min() {
        tx.wake_after_key(Wake::Tick.key(), next);
    }
    if s.history_menu.is_some() {
        menus::show_history(s, tx);
    }
    if s.page_menu.is_some() {
        menus::page_context(s, tx);
    }
    // A page's full screen (a video) is the window's while its tab is the one shown.
    if let Some(on) = s.follow_page_fullscreen() {
        tx.set_full_screen(on);
    }
    let shelf = s.poll_library();
    let dev = s.poll_dev();
    let extended = s.poll_extensions(tx);
    let themes = s.poll_launch_keys(tx.mods().shift) | s.poll_themes() | s.poll_backdrop(tx) | s.poll_lake(tx.scale()) | s.poll_updates() | s.poll_sync();
    if s.themes.keys_due.is_some_and(|polls| polls > 0) {
        tx.wake_after(themes::LAUNCH_KEYS);
    }
    let tooled = s.poll_tools(tx);
    s.poll_schedule();
    s.poll_logins();
    let rest = s.rest_pages();
    let (hung, ping) = s.poll_hang();
    // Held while any modifier is: the switcher waits for the key that opened it to be let go.
    let cards = s.switcher_shown();
    let (switched, watch) = s.poll_switcher(native::modifier_held(tx));
    if s.switcher_shown() != cards {
        tx.animated();
    }
    let (slid, due) = s.poll_sidebar();
    views::reveal_shown(s, tx);
    let asks = s.poll_find_tabs();
    let (said, search) = s.poll_page_text();
    if let Some(next) = [watch, due, asks, search, rest, Some(ping)].into_iter().flatten().min() {
        tx.wake_after_key(Wake::Next.key(), next);
    }
    if let Some(rest) = s.held_since.and_then(|at| browser_core::site::SHIELD_WAIT.checked_sub(at.elapsed())) {
        tx.wake_after_key(Wake::Held.key(), rest);
    }
    if let Some(next) = s.memory_due() {
        tx.wake_after_key(Wake::Memory.key(), next);
    }
    if let Some(next) = s.library.import.due() {
        tx.wake_after_key(Wake::Import.key(), next);
    }
    #[cfg(target_os = "macos")]
    s.warn_of_rules(engine::builtin_rules_failed());
    s.warn_of_missing_lists();
    let toast = s.expire_toast();
    if let Some(left) = toast {
        tx.wake_after_key(Wake::Toast.key(), left);
    }
    s.save_changes();
    // Chromium's message pump and new frames run on the shell's thread: keep polling while it runs.
    if s.engine.running() {
        tx.wake_after_key(Wake::Chromium.key(), engine::osr::beat(native::input_idle()));
    }
    s.poll_page_keys(tx);
    install_keymap(s, tx);
    menubar::poll(s, tx);
    menus::engine_ask::poll(s, tx);
    let shown = outdated || recoloured || answered || tooled || controlled || extended || dev || themes || switched || slid || hung || said;
    shown || back || listed || pages || asked || shelf || toast.is_some_and(|left| left.is_zero())
}

/// The app's handle, for replacing the menu bar when a shortcut changes.
static MENU: std::sync::OnceLock<rune::AppHandle<State>> = std::sync::OnceLock::new();

/// Each window installs the shortcuts once per change. The Settings window gets none, so a
/// shortcut being recorded there reaches the recorder instead of running.
fn install_keymap(s: &mut State, tx: &mut Tx) {
    let window = tx.window_key().unwrap_or(windows::MAIN).to_owned();
    let applied = s.keys_applied.iter().find(|(w, _)| *w == window).map(|(_, v)| *v);
    if applied != Some(s.keys_version) {
        tx.set_keymap(if window == windows::SETTINGS { Keymap::new() } else { s.bindings.keymap() });
        if window != windows::SETTINGS && s.keys_version > 0 {
            menubar::refresh(s);
        }
        s.keys_applied.retain(|(w, _)| *w != window);
        s.keys_applied.push((window, s.keys_version));
    }
}

/// A day for the calendar's pictures: title, start and length in minutes, link.
const DAY: &[(&str, i64, i64, &str)] =
    &[("Weekly call", 12, 45, "https://meet.example/weekly"), ("Design review", 40, 60, ""), ("Dentist", 150, 45, ""), ("Dinner with Noor", 300, 90, "")];

#[cfg(test)]
mod tests {
    #[test]
    fn a_portable_folder_is_limited_before_anything_is_written_into_it() {
        let main = include_str!("lib.rs").split("\npub fn run() {").nth(1).unwrap().split("\n}\n").next().unwrap();
        let limited = main.find("keep_portable_private(").unwrap();
        for writes in ["agent::command_line(", "rune::single_instance(", "engine::osr::prepare(", "record_panics(", "State::launch("] {
            assert!(main.find(writes).is_none_or(|at| at > limited), "{writes}");
        }
    }

    #[test]
    fn the_inspect_socket_and_scenes_are_found_in_every_form() {
        let args = |list: &[&str]| list.iter().map(std::ffi::OsString::from).collect::<Vec<_>>().into_iter();
        assert!(super::inspected(args(&["tarn", "--scene", "tabs", "--inspect-socket", "/tmp/s"]), false));
        assert!(super::inspected(args(&["tarn"]), true));
        assert!(!super::inspected(args(&["tarn", "--snap", "out.png"]), false));
        assert!(super::staged(args(&["tarn", "--scene", "tabs"])) && super::staged(args(&["tarn", "--scene=tabs"])));
        assert!(!super::staged(args(&["tarn", "--snap", "out.png", "https://a.test/?--scene"])));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_second_start_finds_the_tarn_with_the_same_data_and_no_other() {
        let dir = tempfile::tempdir().unwrap().keep();
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        let id = |dir: &std::path::Path| super::instance_id(Some(dir));
        assert_eq!(super::instance_id(None), super::APP_ID);
        assert_eq!(id(&dir), id(&dir.join("inner/..")));
        assert_ne!(id(&dir), id(&dir.join("inner")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

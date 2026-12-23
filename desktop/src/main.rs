//! Tarn's desktop shell on Rune. `cargo run` opens the window; `-- --snap out.png --scene <name>`
//! renders a scene headless.

mod backdrop;
mod agent;
mod assistant;
mod design;
mod dev;
mod drag;
mod extensions;
mod filters;
mod find_tabs;
mod folder_sync;
mod icons;
mod keys;
mod library;
mod media;
mod menus;
mod peek;
mod picker;
mod reader;
mod net;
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
mod toast;
mod tools;
mod translate;
#[cfg(test)]
mod ui_tests;
mod updates;
mod views;
mod web;

use rune::{App, AppSpec, ColorScheme, Keymap, Titlebar, Tx, WindowOptions};
use state::{State, windows};

fn main() {
    if let Some(code) = engine::osr::subprocess() {
        std::process::exit(code);
    }
    if let Some(code) = agent::command_line() {
        std::process::exit(code);
    }
    // Opened before the window, which stands where the last run left it.
    let state = State::launch();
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
                if let Some((open, _)) = &mut s.switcher {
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
                s.tools.deck = Some(1);
            }),
            ("setup", |s| s.begin_setup()),
            ("setup-import", |s| {
                s.begin_setup();
                s.setup = Some(1);
            }),
            ("setup-shield", |s| {
                s.begin_setup();
                s.setup = Some(2);
            }),
            ("compact", |s| {
                s.demo_tabs();
                s.set_switch(browser_core::prefs::COMPACT, true);
                s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, true);
                s.offer("Tab closed", "Undo", |_, _| {});
            }),
            ("prompt", |s| s.demo_prompt(engine::PromptKind::Camera)),
            ("prompt-location", |s| s.demo_prompt(engine::PromptKind::Location)),
            ("prompt-sign-in", |s| s.demo_prompt(engine::PromptKind::Credentials { realm: "Staging".into() })),
            ("prompt-confirm", |s| s.demo_prompt(engine::PromptKind::Confirm)),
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
        families: ("system-ui", "ui-monospace"),
        ..AppSpec::new("Tarn", place.map_or(windows::SIZE, |(_, size)| size), || unreachable!("`App::init` has the state"), window_view)
    };
    let app = App::new(spec).init(move || state);
    let app = match place {
        Some((at, _)) => app.logical_position(at),
        None => app,
    };
    MENU.set(app.handle()).ok();
    keys::Bindings::default()
        .menu(false)
        .into_iter()
        .chain(keys::dock())
        .fold(app, App::menu_item)
        // Closing the first window hides it, so the others and downloads go on (`state::windows`).
        .keep_running()
        .turn_scope_with_key(windows::enter, windows::leave)
        .on_focus(windows::focused)
        .on_placement(windows::placed)
        .on_close(windows::closed)
        .on_quit(windows::quitting)
        .on_reopen(windows::reopened)
        .on_open_url(state::incoming::open_url)
        .on_open_files(state::incoming::open_files)
        .color_scheme(ColorScheme::System)
        .titlebar(Titlebar::new(design::size::HEADER))
        .window_options(WindowOptions::default().transparent(views::GLASS))
        .keymap(keys::Bindings::default().keymap())
        .run();
}

/// The browser window; in a headless `--snap` scene of Settings, which is a window of its own, that.
fn window_view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    static SETTINGS: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let args: Vec<String> = std::env::args().collect();
        args.iter().any(|a| a == "--snap") && args.iter().any(|a| a.starts_with("settings") || a == "extension-consent")
    });
    if *SETTINGS { settings::view(s, cx) } else { views::view(s, cx) }
}

/// After the first frame: Chromium, and the filter lists from the cache and then GitHub.
fn setup(s: &mut State, waker: rune::Waker) {
    s.engine.start(waker.clone(), browser_core::settings::passkeys(&s.core.disk));
    s.start_extensions();
    s.start_updates();
    s.start_sync();
    filters::install_builtin(&s.core);
    let dir = browser_core::data_dir(None).unwrap_or_else(std::env::temp_dir).join("filters");
    let updates = browser_core::onboarding::privacy::FILTER_UPDATES.on(&s.core.disk);
    s.filters = Some(filters::start(dir, updates, move || waker()));
}

/// A browser window's poll, each frame and whenever something wakes it.
pub fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    s.restore_windows(tx);
    let changed = s.follow_others() | run_asked(s, tx) | poll_window(s, tx);
    // Pages wake the first window only; its answer here wakes the others.
    changed || s.others_waiting()
}

/// Settings has no pages; it only takes the menu bar's commands meant for it.
pub fn poll_settings(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    install_keymap(s, tx);
    tx.wake_after(std::time::Duration::from_secs(2));
    run_asked(s, tx) | s.check_default_browser() | s.poll_ai_settings()
}

/// A pick in the menu bar, which Rune always hands to the first window: it runs in the window
/// used last.
pub fn menu_command(s: &mut State, c: keys::Command, tx: &mut Tx) {
    use keys::Command as C;
    // With every window closed, a command that needs one gets one.
    if !s.any_open() && !matches!(c, C::NewWindow | C::PrivateWindow | C::BurnerWindow | C::Settings | C::Shortcuts | C::PrivacySettings) {
        s.open_window(windows::Start::New, tx);
        if c == C::NewTab {
            return;
        }
    }
    let to = s.focused.clone();
    if to == tx.window_key().unwrap_or(windows::MAIN) || !(s.parked.contains_key(&to) || to == windows::SETTINGS) {
        return views::run_command(s, c, tx);
    }
    s.asked.push((to, c));
}

fn run_asked(s: &mut State, tx: &mut Tx) -> bool {
    let here = tx.window_key().unwrap_or(windows::MAIN).to_owned();
    let mine: Vec<keys::Command> = s.asked.extract_if(.., |(to, _)| *to == here).map(|(_, c)| c).collect();
    for c in &mine {
        views::run_command(s, *c, tx);
    }
    !mine.is_empty()
}

/// Shows the first window again after it was closed.
pub fn show_main() {
    if let Some(h) = MENU.get() {
        h.open();
    }
}

/// Every frame: pages report what they did, the Shield level reaches new navigations, and each
/// window has the current shortcuts.
fn poll_window(s: &mut State, tx: &mut Tx) -> bool {
    if s.want_settings {
        let section = s.section;
        settings::show(s, section, tx);
    }
    let dark = s.drawn_dark.get();
    if s.page_dark != dark {
        s.page_dark = dark;
        for page in s.pages.values() {
            page.set_dark(dark);
        }
    }
    let pages = web::poll(s);
    let asked = s.poll_safety(tx);
    let (answered, more) = s.poll_assistant(tx);
    let (controlled, tick) = s.poll_agent(tx);
    for next in [more, tick].into_iter().flatten() {
        tx.wake_after(next);
    }
    let lists: Vec<filters::Msg> = s.filters.as_ref().map(|w| w.messages.try_iter().collect()).unwrap_or_default();
    for msg in lists {
        match msg {
            filters::Msg::Ready(prepared) => {
                filters::install(&s.core, *prepared, web::resync_shield);
                // The same bundle names the themes withdrawn as unsafe.
                s.note_withdrawn();
            }
            filters::Msg::Status(status) => {
                if let Some(w) = &mut s.filters {
                    w.status = status;
                }
            }
        }
    }
    if s.history_menu.is_some() {
        menus::show_history(s, tx);
    }
    if s.page_menu.is_some() {
        menus::page_context(s, tx);
    }
    // A page's full screen (a video) is the window's while its tab is the one shown.
    let fullscreen = s.page_fullscreen.is_some() && s.page_fullscreen == s.model.active;
    if fullscreen != s.fullscreen_applied {
        tx.set_full_screen(fullscreen);
        s.fullscreen_applied = fullscreen;
    }
    let shelf = s.poll_library();
    let dev = s.poll_dev();
    let extended = s.poll_extensions(tx);
    let themes = s.poll_themes() | s.poll_backdrop(tx) | s.poll_updates() | s.poll_sync();
    let tooled = s.poll_tools(tx);
    s.poll_schedule();
    s.rest_pages();
    // Held while any modifier is: the switcher waits for the key that opened it to be let go.
    let (switched, watch) = s.poll_switcher(engine::modifier_held());
    let (slid, due) = s.poll_sidebar();
    let asks = s.poll_find_tabs();
    if let Some(next) = [watch, due, asks].into_iter().flatten().min() {
        tx.wake_after(next);
    }
    if let Some(next) = s.memory_due() {
        tx.wake_after(next);
    }
    let toast = s.expire_toast();
    if let Some(left) = toast {
        tx.wake_after(left);
    }
    s.save_changes();
    // Chromium's message pump and new frames run on the shell's thread: keep polling while it runs.
    if s.engine.running() {
        tx.wake_after(std::time::Duration::from_millis(8));
    }
    install_keymap(s, tx);
    answered || tooled || controlled || extended || dev || themes || switched || slid || pages || asked || shelf || toast.is_some_and(|left| left.is_zero())
}

/// The app's handle, for replacing the menu bar when a shortcut changes.
static MENU: std::sync::OnceLock<rune::AppHandle<State>> = std::sync::OnceLock::new();

/// Puts the menu bar in step with the bindings and with whether a shortcut is being recorded.
pub fn refresh_menu(s: &State) {
    if let Some(h) = MENU.get() {
        let mut items = s.bindings.menu(s.recording.is_some());
        items.extend(menus::more::menu_bar(s));
        items.extend(extensions::menu_bar(s));
        items.extend(keys::dock());
        h.set_menu(items).ok();
    }
}

/// Each window installs the shortcuts once per change. The Settings window gets none, so a
/// shortcut being recorded there reaches the recorder instead of running.
fn install_keymap(s: &mut State, tx: &mut Tx) {
    let window = tx.window_key().unwrap_or(windows::MAIN).to_owned();
    let applied = s.keys_applied.iter().find(|(w, _)| *w == window).map(|(_, v)| *v);
    if applied != Some(s.keys_version) {
        tx.set_keymap(if window == windows::SETTINGS { Keymap::new() } else { s.bindings.keymap() });
        if window != windows::SETTINGS && s.keys_version > 0 {
            refresh_menu(s);
        }
        s.keys_applied.retain(|(w, _)| *w != window);
        s.keys_applied.push((window, s.keys_version));
    }
}

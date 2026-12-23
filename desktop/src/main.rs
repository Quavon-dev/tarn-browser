//! Tarn's desktop shell on Rune. `cargo run` opens the window; `-- --snap out.png --scene <name>`
//! renders a scene headless.

mod design;
mod drag;
mod filters;
mod find_tabs;
mod icons;
mod keys;
mod library;
mod menus;
mod safety;
mod settings;
mod sidebar;
mod split;
mod state;
mod switcher;
mod tab_menus;
mod toast;
mod tools;
#[cfg(test)]
mod ui_tests;
mod views;
mod web;

use rune::{App, AppSpec, ColorScheme, Keymap, Titlebar, Tx, WindowOptions};
use state::State;

fn main() {
    if let Some(code) = engine::osr::subprocess() {
        std::process::exit(code);
    }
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
            ("reader", |s| s.demo_reader()),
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
            ("settings-privacy", |s| s.open_settings(state::Section::Privacy)),
            ("settings", |s| s.open_settings(state::Section::General)),
        ],
        min_size: Some((720.0, 480.0)),
        poll: Some(poll),
        setup: Some(setup),
        on_key: Some(views::number_keys),
        families: ("system-ui", "ui-monospace"),
        ..AppSpec::new("Tarn", (1280.0, 800.0), State::launch, views::view)
    };
    let app = App::new(spec);
    MENU.set(app.handle()).ok();
    keys::Bindings::default()
        .menu(false)
        .into_iter()
        .fold(app, App::menu_item)
        .color_scheme(ColorScheme::System)
        .titlebar(Titlebar::new(design::size::HEADER))
        .window_options(WindowOptions::default().transparent(views::GLASS))
        .keymap(keys::Bindings::default().keymap())
        .run();
}

/// After the first frame: Chromium, and the filter lists from the cache and then GitHub.
fn setup(s: &mut State, waker: rune::Waker) {
    s.engine.start(waker.clone());
    filters::install_builtin(&s.core);
    let dir = browser_core::data_dir(None).unwrap_or_else(std::env::temp_dir).join("filters");
    let updates = browser_core::onboarding::privacy::FILTER_UPDATES.on(&s.core.disk);
    s.filters = Some(filters::start(dir, updates, move || waker()));
}

/// Every frame: pages report what they did, the Shield level reaches new navigations, and each
/// window has the current shortcuts.
fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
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
    let asked = tx.window_key().unwrap_or("main") == "main" && s.poll_safety(tx);
    let lists: Vec<filters::Msg> = s.filters.as_ref().map(|w| w.messages.try_iter().collect()).unwrap_or_default();
    for msg in lists {
        match msg {
            filters::Msg::Ready(prepared) => {
                filters::install(&s.core, *prepared, web::resync_shield);
            }
            filters::Msg::Status(status) => {
                if let Some(w) = &mut s.filters {
                    w.status = status;
                }
            }
        }
    }
    if s.history_menu.is_some() && tx.window_key().unwrap_or("main") == "main" {
        menus::show_history(s, tx);
    }
    if s.page_menu.is_some() {
        menus::page_context(s, tx);
    }
    // A page's full screen (a video) is the window's while its tab is the one shown.
    let fullscreen = s.page_fullscreen.is_some() && s.page_fullscreen == s.model.active;
    if fullscreen != s.fullscreen_applied && tx.window_key().unwrap_or("main") == "main" {
        tx.set_full_screen(fullscreen);
        s.fullscreen_applied = fullscreen;
    }
    let shelf = s.poll_library();
    s.poll_tools(tx);
    s.rest_pages();
    // Held while any modifier is: the switcher waits for the key that opened it to be let go.
    let (switched, watch) = s.poll_switcher(engine::modifier_held());
    let (slid, due) = s.poll_sidebar();
    let asks = s.poll_find_tabs();
    if let Some(next) = [watch, due, asks].into_iter().flatten().min() {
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
    switched || slid || pages || asked || shelf || toast.is_some_and(|left| left.is_zero())
}

/// The app's handle, for replacing the menu bar when a shortcut changes.
static MENU: std::sync::OnceLock<rune::AppHandle<State>> = std::sync::OnceLock::new();

/// Puts the menu bar in step with the bindings and with whether a shortcut is being recorded.
pub fn refresh_menu(s: &State) {
    if let Some(h) = MENU.get() {
        let mut items = s.bindings.menu(s.recording.is_some());
        items.extend(menus::more::menu_bar(s));
        h.set_menu(items).ok();
    }
}

/// Each window installs the shortcuts once per change. The Settings window gets none, so a
/// shortcut being recorded there reaches the recorder instead of running.
fn install_keymap(s: &mut State, tx: &mut Tx) {
    let window = tx.window_key().unwrap_or("main").to_owned();
    let applied = s.keys_applied.iter().find(|(w, _)| *w == window).map(|(_, v)| *v);
    if applied != Some(s.keys_version) {
        tx.set_keymap(if window == "settings" { Keymap::new() } else { s.bindings.keymap() });
        if window == "main" && s.keys_version > 0 {
            refresh_menu(s);
        }
        s.keys_applied.retain(|(w, _)| *w != window);
        s.keys_applied.push((window, s.keys_version));
    }
}

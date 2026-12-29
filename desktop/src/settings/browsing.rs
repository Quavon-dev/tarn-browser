// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The cards of Settings › Tabs, Search and About, and Appearance's rows about the window.

use browser_core::prefs::{self, TileShape, ToolbarDesign};
use browser_core::settings_layout::{self, SiteSection};
use browser_core::{onboarding, settings as core_settings, system_screenshots};

use store::Id;

use super::*;
use crate::safety::segments;
use crate::tip::Tip;

const LIVE_TABS: &[(usize, &str)] = &[(0, "3"), (1, "6"), (2, "10"), (3, "16")];
const SLEEP_AFTER: &[(usize, &str)] = &[(0, "Never"), (1, "10 minutes"), (2, "30 minutes"), (3, "2 hours")];
const ARCHIVE_AFTER: &[(usize, &str)] = &[(0, "Never"), (1, "12 hours"), (2, "1 day"), (3, "7 days")];
const NEW_TAB: &[(bool, &str)] = &[(false, onboarding::NEW_TAB[0].1), (true, onboarding::NEW_TAB[1].1)];
const AFTER_CLOSING: &[(bool, &str)] = &[(false, "The next tab"), (true, "The previous tab")];
const TEAR_OFF: &[(bool, &str)] = &[(true, "Temporary window"), (false, "Full window")];
const TOOLBAR: &[(ToolbarDesign, &str)] =
    &[(ToolbarDesign::Sidebar, "In the sidebar"), (ToolbarDesign::Classic, "Above the page"), (ToolbarDesign::Compact, "Compact")];
const DENSITY: &[(bool, &str)] = &[(false, "Comfortable"), (true, "Compact")];

pub fn tabs(s: &State, p: &Palette) -> Vec<El> {
    let disk = &s.core.disk;
    let mut sleep = vec![setting_row(
        "Sleep unused tabs",
        "A sleeping tab frees its memory and loads again when you open it.",
        pref_switch!(s, p, sleep_tabs).label("Sleep unused tabs"),
        p,
    )];
    sleep.push(setting_row(
        "Close unused tabs after",
        "Tabs neither pinned nor opened for this long move to Bookmarks › Archived Tabs.",
        dropdown("archive-after", ARCHIVE_AFTER, browser_core::closed::archive_after_index(disk), p, State::set_archive_after),
        p,
    ));
    if s.prefs.sleep_tabs {
        sleep.push(setting_row("Tabs kept awake", "", dropdown("live-tabs", LIVE_TABS, s.live_tabs_choice(), p, State::set_live_tabs), p));
        let note = "Off screen this long. A tab that plays media or uses the camera or microphone stays awake.";
        sleep.push(setting_row("Sleep after", note, dropdown("sleep-after", SLEEP_AFTER, s.sleep_after_choice(), p, State::set_sleep_after), p));
    }
    let closes = prefs::CLOSE_SELECTS_PREVIOUS;
    vec![
        group(
            vec![
                setting_row(
                    "New Tab opens",
                    "",
                    dropdown("new-tab-opens", NEW_TAB, s.new_tab_shows_start(), p, |s, v| s.set_switch(prefs::NEW_TAB_START_PAGE, v)),
                    p,
                ),
                setting_row(
                    "After closing a tab, show",
                    "",
                    dropdown("after-closing", AFTER_CLOSING, closes.on(disk), p, |s, v| s.set_switch(prefs::CLOSE_SELECTS_PREVIOUS, v)),
                    p,
                ),
            ],
            p,
        ),
        heading("In the sidebar", p),
        group(looks(s, p), p),
        heading("Unused tabs", p),
        group(sleep, p),
        heading("Gestures, links and video", p),
        group(
            vec![
                core_row(
                    "Swipe with two fingers",
                    "Over the page to go back or forward, over the sidebar to change space, over the address to change tab.",
                    prefs::GESTURES,
                    s,
                    p,
                ),
                setting_row(
                    "A tab dragged out of the window opens",
                    &format!("{} {}", core_settings::TEAR_OFF_NOTE, core_settings::TEAR_OFF_MORE),
                    dropdown("tear-off", TEAR_OFF, prefs::TEAR_OFF_TEMPORARY.on(disk), p, |s, v| s.set_switch(prefs::TEAR_OFF_TEMPORARY, v)),
                    p,
                ),
                setting_row(
                    "Open links from other apps in",
                    prefs::MINI_WINDOW_NOTE.0,
                    segments("app-links", &MINI_WINDOW, prefs::MINI_WINDOW.on(disk), p, |s, on, _| s.set_switch(prefs::MINI_WINDOW, on)),
                    p,
                ),
                core_row(
                    "Picture in Picture when you leave a tab",
                    "A playing video goes on in a small window until you come back.",
                    prefs::AUTO_PICTURE_IN_PICTURE,
                    s,
                    p,
                ),
            ],
            p,
        ),
    ]
}

const MINI_WINDOW: [(bool, &str); 2] = [(true, prefs::MINI_WINDOW_CHOICES[0]), (false, prefs::MINI_WINDOW_CHOICES[1])];

/// How the sidebar's tabs look and answer the pointer.
fn looks(s: &State, p: &Palette) -> Vec<El> {
    let look = |key: &str, title, note, on: bool, which: prefs::Switch| {
        setting_row(title, note, switch(key.into(), on, p, move |s: &mut State| s.set_tab_look(which, !on)), p)
    };
    let b = &s.bar;
    let mut rows =
        vec![look("hover-cards", "Cards on hover", "Rest the pointer on a tab to see its full title and address.", b.hover_cards, prefs::HOVER_CARDS)];
    if b.hover_cards {
        let note = "Cards of open tabs also show the page as it was last on screen. Kept in memory only.";
        rows.push(look("page-previews", "Page previews", note, b.previews, prefs::PAGE_PREVIEWS));
    }
    let shapes = TileShape::ALL.map(|shape| (shape, TileShape::NAMES[shape.index()]));
    let pick = segments("tile-shape", &shapes, b.tiles, p, |s, shape, _| s.set_tab_looks(shape.switches()));
    rows.push(setting_row("Favorites", TileShape::NOTE, pick, p));
    let pick = segments("group-cards", &[(true, "Cards"), (false, "Classic")], b.cards, p, |s, on, _| s.set_tab_look(prefs::SIDEBAR_CARDS, on));
    rows.push(setting_row("Groups and folders", core_settings::GROUPS_NOTE.0, pick, p));
    rows.extend(more(s, "sidebar", "More", "Which lists show, unread dots and pull requests.", p, || shows(s, p)));
    rows
}

/// What else the sidebar shows.
fn shows(s: &State, p: &Palette) -> Vec<El> {
    let look = |key: &str, title, note, on: bool, which: prefs::Switch| {
        setting_row(title, note, switch(key.into(), on, p, move |s: &mut State| s.set_tab_look(which, !on)), p)
    };
    let b = &s.bar;
    let mut rows = vec![core_row("Favorites in every space", core_settings::FAVORITES_NOTE, prefs::FAVORITES_EVERYWHERE, s, p)];
    rows.push(core_row("Chats", "Your latest assistant chats, while the profile's AI is on.", prefs::SIDEBAR_CHATS, s, p));
    rows.push(core_row("Bookmarks", "The profile's bookmarks and folders, folded until you open them.", prefs::SIDEBAR_BOOKMARKS, s, p));
    if platform::calendar::available() {
        use browser_core::calendar::{LABEL, NOTE};
        let on = s.calendar_on();
        rows.push(setting_row(LABEL, NOTE, switch("sidebar-calendar".into(), on, p, move |s: &mut State| s.set_calendar(!on)), p));
    }
    rows.push(look("unread-dots", "Unread dots", "Mark a tab whose title changed since you last looked.", b.unread_dots, prefs::UNREAD_DOTS));
    rows.push(look("dim-sleeping", "Dim sleeping tabs", "", b.dim_sleeping, prefs::DIM_SLEEPING));
    let pulls = prefs::PULL_REQUEST_GROUP;
    let note = &format!("Told by their addresses on {}; nothing is sent.", crate::native::DEVICE);
    rows.push(look("pull-requests", "Group tabs with pull requests", note, pulls.on(&s.core.disk), pulls));
    rows
}

/// What can be taken out of the shown profile, and what empties it.
pub fn profile(p: &Palette) -> Vec<El> {
    vec![
        setting_row(
            "Export data",
            "Spaces, tabs, history, bookmarks and settings of this profile, as JSON in Downloads. No cookies.",
            action_button("export-profile", "Export", p, |s, _| s.export_profile()),
            p,
        ),
        setting_row(
            "Delete everything",
            "Empties the profile and keeps its name and Shield level.",
            action_button("delete-profile-data", "Delete…", p, |s, tx| crate::spaces::confirm_delete_data(s, Some("delete-profile-data"), tx)),
            p,
        ),
        setting_row(
            "Bring data from another browser",
            "Bookmarks, history and cookies, copied on this device.",
            action_button("import-data", "Import…", p, |s, tx| in_front(s, Command::ImportData, tx)),
            p,
        ),
        setting_row(
            "Set up Tarn again",
            "Shows the first questions once more. Your data and settings stay.",
            action_button("set-up-again", "Set Up…", p, |s, tx| in_front(s, Command::SetUp, tx)),
            p,
        ),
    ]
}

/// Every site the profile has something set for, once each; a row leads to Privacy & Shield, where
/// each choice can be taken back.
pub fn sites(s: &State, p: &Palette) -> El {
    let Some((private, id)) = s.model.profile() else { return el() };
    let store = s.core.store(private);
    let hosts = |section, hosts: Vec<String>| hosts.into_iter().map(move |h| (section, h));
    let of = |section, rows: Vec<(String, String)>| rows.into_iter().map(move |(host, _)| (section, host));
    let mut entries: Vec<(SiteSection, String)> = Vec::new();
    entries.extend(store.site_overrides(id).unwrap_or_default().into_iter().map(|(h, _)| (SiteSection::Overrides, h)));
    entries.extend(hosts(SiteSection::Paused, store.paused_sites(id).unwrap_or_default()));
    entries.extend(store.site_zooms(id).unwrap_or_default().into_iter().map(|(h, _)| (SiteSection::Zooms, h)));
    entries.extend(hosts(SiteSection::Muted, store.muted_sites(id).unwrap_or_default()));
    entries.extend(browser_core::permissions::list(store, id).into_iter().map(|a| (SiteSection::Answers, a.site)));
    if !private {
        entries.extend(of(SiteSection::Hidden, store.zapped_elements(id).unwrap_or_default()));
        entries.extend(store.cert_exceptions(id).unwrap_or_default().into_iter().map(|(h, ..)| (SiteSection::Certificates, h)));
        let here = |space: Id| s.model.spaces.iter().any(|sp| !sp.private && sp.space.id == space && sp.space.profile_id == id);
        let rules = store.space_rules().unwrap_or_default().into_iter().filter(|r| here(r.space_id));
        entries.extend(rules.map(|r| (SiteSection::SpaceRules, r.host_pattern)));
    }
    let rows = settings_layout::site_rows(entries);
    if rows.is_empty() {
        return group(vec![value_row(&settings_layout::sites_summary(0), "", el(), p)], p);
    }
    let count = rows.len();
    let line = |key: String, host: &str, detail: String| {
        row()
            .key(key)
            .role("link")
            .label(format!("{host}, {detail}"))
            .focusable(true)
            .w_full()
            .min_h(ROW_H)
            .gap(space::S5)
            .center_y()
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.section = Section::Privacy;
                tx.scroll_center("kept-for-sites");
                tx.instant();
            })
            .child(text(host.to_owned()).font(TITLE).color(p.ink).truncate().grow(1.0).shrink().min_w(0.0))
            .child(text(detail).font(type_::LABEL).color(p.ink_faint))
            .child(glyph("chevron-right", 14.0, p.ink_faint))
    };
    let mut list: Vec<El> = rows
        .into_iter()
        .take(settings_layout::SITES_SHOWN)
        .enumerate()
        .map(|(i, r)| line(format!("profile-site-{i}"), &browser_core::text::bounded_title(&r.host), r.detail))
        .collect();
    if count > settings_layout::SITES_SHOWN {
        list.push(line("profile-sites-all".into(), &settings_layout::all_sites_label(count), String::new()));
    }
    group(list, p)
}

/// Runs a command whose card belongs to the browser window, and brings that window forward.
pub fn in_front(s: &mut State, c: Command, tx: &mut Tx) {
    ask_front(s, tx, move |s, tx| crate::views::run_command(s, c, tx));
}

pub fn ask_front(s: &mut State, tx: &mut Tx, act: impl Fn(&mut State, &mut Tx) + Send + Sync + 'static) {
    s.asked.push((s.at.clone(), std::sync::Arc::new(act)));
    tx.focus_window(s.at.clone());
}

pub fn default_browser(s: &State, p: &Palette) -> El {
    let is = s.default_browser.is_some_and(|(is, _)| is);
    let control = if is {
        text("Tarn").font(TITLE).color(p.ink_faint)
    } else {
        action_button("default-browser", "Set as Default…", p, |s, _| s.become_default_browser())
    };
    setting_row(
        "Links from other apps",
        if is {
            "They open in Tarn."
        } else if cfg!(target_os = "macos") {
            "macOS asks before it changes this."
        } else {
            ""
        },
        control,
        p,
    )
}

pub fn localhost_links(s: &State, p: &Palette) -> El {
    let note = format!(
        "From a terminal, an editor or another app.\nSuch a link may redirect only within {}. Tarn blocks a redirect to another device on your network and offers to open it. Off: Tarn refuses the link. {} Applies to every profile.",
        crate::native::DEVICE,
        core_settings::LOCALHOST_MORE
    );
    core_row("Open localhost links from other apps", &note, prefs::LOCALHOST_FROM_APPS, s, p)
}

pub fn haptics(s: &State, p: &Palette) -> Option<El> {
    let note = "A light tap on the trackpad.\nOn a haptic trackpad: for switches, closed tabs, a dragged tab that snaps into place, Reload, copies and addresses Tarn does not open.";
    cfg!(target_os = "macos").then(|| core_row("Haptics", note, prefs::HAPTICS, s, p))
}

const SHOTS: &str = "On the Downloads and Snapshots pages, newest first.";

pub fn downloads(s: &State, p: &Palette) -> Vec<El> {
    vec![
        core_row(
            "Sort downloads into folders",
            "Images, Videos, Documents, Audio, Archives and Installers, inside Downloads. Other types stay at the top.",
            prefs::SORT_DOWNLOADS,
            s,
            p,
        ),
        core_row(system_screenshots::TITLE, &format!("{SHOTS} {}", system_screenshots::FOLDER_NOTE), system_screenshots::SHOW, s, p),
    ]
}

/// A row that turns one of the core's switches.
fn core_row(title: &str, note: &str, of: prefs::Switch, s: &State, p: &Palette) -> El {
    let on = of.on(&s.core.disk);
    setting_row(title, note, switch(of.key.into(), on, p, move |s: &mut State| s.set_switch(of, !on)), p)
}

pub fn search(s: &State, p: &Palette) -> Vec<El> {
    let shortcuts = core_settings::search_shortcuts(&s.core.disk);
    let flip = switch("search-shortcuts".into(), shortcuts, p, move |s: &mut State| {
        s.core.disk.set_setting(core_settings::SEARCH_SHORTCUTS, if shortcuts { "off" } else { "on" }).ok();
    })
    .label("Search shortcuts");
    vec![group(
        vec![
            setting_row("Search engine", "", dropdown("engine", ENGINE_CHOICES, s.search_engine(), p, |s, v| s.set_search_engine(v)), p),
            setting_row("Search shortcuts", core_settings::SEARCH_SHORTCUTS_NOTE, flip, p),
            setting_row(
                "Suggest from history and bookmarks",
                core_settings::SUGGESTIONS_NOTE,
                pref_switch!(s, p, suggestions).label("Suggest from history and bookmarks"),
                p,
            ),
            core_row(
                "Search the text of visited pages",
                &format!("Keeps up to 4 KB of each page's text on {}. {}", crate::native::DEVICE, core_settings::HISTORY_TEXT_MORE),
                prefs::HISTORY_TEXT,
                s,
                p,
            ),
        ],
        p,
    )]
}

pub fn tips(s: &State, p: &Palette) -> El {
    core_row("Shortcut tips", "After a command runs from the command bar, a message now and then names its shortcut.", prefs::FEATURE_HINTS, s, p)
}

/// Where the address field sits.
fn search_bar(s: &State, p: &Palette) -> El {
    let pick = segments("toolbar-place", TOOLBAR, ToolbarDesign::of(&s.core.disk), p, |s, v, _| s.set_toolbar(v));
    setting_row(
        "Search bar",
        "Where the address field sits.\nIn the sidebar it shows while the sidebar does; tabs on top keep it above the page. Compact is a slimmer bar above the page.",
        pick,
        p,
    )
}

/// How the window is laid out.
pub fn layout(s: &State, p: &Palette) -> Vec<El> {
    let mut rows = vec![
        layout_row(s, p),
        search_bar(s, p),
        core_row("Bookmarks bar", "Your bookmarks and folders in a row above the page. It shows once there is a bookmark.", prefs::BOOKMARKS_BAR, s, p),
        setting_row("Tab rows", "", dropdown("density", DENSITY, prefs::COMPACT.on(&s.core.disk), p, |s, v| s.set_switch(prefs::COMPACT, v)), p),
    ];
    rows.extend(more(s, "layout", "More", "Hide the sidebar or the toolbar.", p, || hidden(s, p)));
    rows
}

fn hidden(s: &State, p: &Palette) -> Vec<El> {
    vec![
        core_row("Hide sidebar automatically", "Rest the pointer at the window's left edge and it slides in over the page.", prefs::AUTO_HIDE_SIDEBAR, s, p),
        core_row(
            "Hide toolbar",
            "It comes back at the window's top edge.\nWith the search bar above the page and the sidebar shown, the bar stays hidden until the pointer reaches the window's top edge or you edit the address.",
            prefs::HIDE_TOOLBAR,
            s,
            p,
        ),
    ]
}

pub fn accents(s: &State, p: &Palette) -> El {
    dots("accent", "Accent colour", s.theme_accent(p.ink.r > 0.5), prefs::accent_choice(&s.core.disk), prefs::set_accent_choice, p)
}

/// The colours glass can take; the first leaves it the theme's.
pub fn glass_tints(s: &State, p: &Palette) -> El {
    dots("glass-tint", "Glass colour", p.backdrop, prefs::glass_tint_choice(&s.core.disk), prefs::set_glass_tint_choice, p)
}

/// The core's accents as dots, the chosen one ringed; the first, `own`, is this shell's own.
fn dots(key: &'static str, label: &str, own: Color, chosen: usize, choose: fn(&store::Store, usize) -> bool, p: &Palette) -> El {
    let (faint, ground) = (p.ink_faint, crate::design::packed(grounds(p).1));
    let names = std::iter::once(("Standard", own)).chain(prefs::ACCENTS.iter().map(|(name, rgb)| (*name, Color::srgb(*rgb))));
    row().key(format!("{key}s")).role("radiogroup").label(label.to_owned()).gap(space::S2).children(names.enumerate().map(move |(i, (name, colour))| {
        let on = i == chosen;
        // A theme's own colour can be the very one it lies on.
        let lost = browser_core::theme::contrast(crate::design::packed(colour), ground) < 1.5;
        let edge = if lost { faint } else { colour };
        el().key(format!("{key}-{name}"))
            .role("radio")
            .label(name)
            .tip(name, None)
            .checked(on)
            .focusable(true)
            .size(24.0, 24.0)
            .radius(12.0)
            .center()
            .border(2.0, if on { edge } else { Color::TRANSPARENT })
            .on_press(move |s: &mut State| {
                choose(&s.core.disk, i);
            })
            .child(el().size(16.0, 16.0).radius(8.0).fill(colour).border(1.0, edge))
    }))
}

fn licences() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    licences_near(exe.parent()?)
}

/// The licence list of the app whose program is in `dir`: on Linux beside a portable Tarn or where the packages install it.
fn licences_near(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let places = if cfg!(target_os = "linux") {
        vec![dir.join("third-party-licenses-linux.txt"), dir.parent()?.join("share/licenses/tarn/third-party-licenses-linux.txt")]
    } else {
        vec![if cfg!(windows) { dir.to_owned() } else { dir.parent()?.join("Resources") }.join("Third-Party-Licenses.txt")]
    };
    places.into_iter().find(|p| p.is_file())
}

pub fn about(s: &State, p: &Palette) -> Vec<El> {
    let open = |key, icon, title: &str, note: &str, go: fn(&mut State)| link_row(key, icon, title, note, "external-link", p, go);
    let mut links = vec![
        open("about-licence", "file-text", browser_core::LICENCE, "Free software you may share and change.", |s| s.new_tab(browser_core::LICENCE_URL)),
        open("about-source", "code", "Source code", "Tarn's full source is public on GitHub.", |s| s.new_tab(browser_core::SOURCE_URL)),
        open("about-privacy", "shield", "Privacy notice", "What Tarn stores and which connections it makes.", |s| s.new_tab(browser_core::PRIVACY_URL)),
        open("about-imprint", "info", "Imprint", "Quavon UG (haftungsbeschränkt), Tarn's publisher.", |s| s.new_tab(browser_core::IMPRINT_URL)),
    ];
    if licences().is_some() {
        links.push(open(
            "about-third-party",
            "file-text",
            "Open-source licences",
            if crate::native::CHROMIUM {
                "Chromium, CEF, Rune, fonts, icons and the Rust crates Tarn is built from."
            } else {
                "Rune, fonts, icons and the Rust crates Tarn is built from."
            },
            |_| {
                if let Some(path) = licences() {
                    crate::native::reveal_in_finder(&path);
                }
            },
        ));
    }
    vec![crate::updates::settings(s, p), group(links, p)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn the_licence_list_is_found_beside_a_portable_tarn_and_where_packages_install_it() {
        for list in ["bin/third-party-licenses-linux.txt", "share/licenses/tarn/third-party-licenses-linux.txt"] {
            let root = tempfile::tempdir().unwrap();
            let (dir, list) = (root.path().join("bin"), root.path().join(list));
            std::fs::create_dir(&dir).unwrap();
            assert_eq!(licences_near(&dir), None);
            std::fs::create_dir_all(list.parent().unwrap()).unwrap();
            std::fs::write(&list, "list").unwrap();
            assert_eq!(licences_near(&dir), Some(list));
        }
    }

    #[test]
    fn a_profiles_sites_are_listed_once_with_what_is_set_and_lead_to_it() {
        let mut s = crate::state::tests::fresh();
        let (private, id) = s.model.profile().unwrap();
        let store = s.core.store(private);
        store.set_site_zoom(id, "a.test", Some(1.5)).unwrap();
        store.set_site_muted(id, "a.test", true).unwrap();
        s.section = Section::Profiles;
        let mut rt = rune::Runtime::new(s, crate::settings::view, (900.0, 4000.0), rune::Env::new(true, 1.0));
        let draw = |rt: &mut rune::Runtime<State>| {
            rt.invalidate();
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
        };
        draw(&mut rt);
        assert!(rt.find("profile-site-1").is_none(), "one row for the site");
        let row = rt.find_by_role("link", "a.test, Zoom · Muted").expect("with both choices");
        let at = (row.rect[0] + row.rect[2] / 2.0, row.rect[1] + row.rect[3] / 2.0);
        rt.pointer_down(at.0, at.1);
        rt.pointer_up(at.0, at.1);
        draw(&mut rt);
        assert_eq!(rt.state.section, Section::Privacy);
        assert!(rt.find("kept-for-sites").is_some());
    }

    #[test]
    fn the_choices_are_the_cores_own() {
        let names = |of: &[(usize, &'static str)]| of.iter().map(|(_, n)| *n).collect::<Vec<_>>();
        assert_eq!(names(LIVE_TABS), core_settings::LIVE_TABS);
        assert_eq!(names(SLEEP_AFTER), core_settings::sleep_after_options());
        assert_eq!(names(ARCHIVE_AFTER), browser_core::closed::ARCHIVE_AFTER.map(|(n, _)| n));
    }
}

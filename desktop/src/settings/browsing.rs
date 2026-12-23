//! The cards of Settings › Tabs, Search and About, and Appearance's own rows.

use browser_core::{onboarding, prefs, settings as core_settings};

use super::*;

const LIVE_TABS: &[(usize, &str)] = &[(0, "3"), (1, "6"), (2, "10"), (3, "16")];
const SLEEP_AFTER: &[(usize, &str)] = &[(0, "Never"), (1, "10 minutes"), (2, "30 minutes"), (3, "2 hours")];
const ARCHIVE_AFTER: &[(usize, &str)] = &[(0, "Never"), (1, "12 hours"), (2, "1 day"), (3, "7 days")];
const NEW_TAB: &[(bool, &str)] = &[(false, onboarding::NEW_TAB[0].1), (true, onboarding::NEW_TAB[1].1)];
const AFTER_CLOSING: &[(bool, &str)] = &[(false, "The next tab"), (true, "The previous tab")];
const TOOLBAR: &[(bool, &str)] = &[(false, "Above the page"), (true, "In the sidebar")];
const DENSITY: &[(bool, &str)] = &[(false, "Comfortable"), (true, "Compact")];

pub fn tabs(s: &State, p: &Palette) -> Vec<El> {
    let disk = &s.core.disk;
    let mut sleep =
        vec![setting_row("Sleep unused tabs", "A sleeping tab frees its memory and loads again when you open it.", pref_switch!(s, p, sleep_tabs), p)];
    if s.prefs.sleep_tabs {
        sleep.push(setting_row("Tabs kept awake", "", dropdown("live-tabs", LIVE_TABS, s.live_tabs_choice(), p, State::set_live_tabs), p));
        let note = "Off screen this long; a tab playing sound stays awake.";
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
        heading("Memory", p),
        group(sleep, p),
        heading("Tidying up", p),
        group(
            vec![setting_row(
                "Close unused tabs after",
                "Tabs neither pinned nor opened for this long move to Bookmarks › Archived Tabs.",
                dropdown("archive-after", ARCHIVE_AFTER, browser_core::closed::archive_after_index(disk), p, State::set_archive_after),
                p,
            )],
            p,
        ),
    ]
}

pub fn search(s: &State, p: &Palette) -> Vec<El> {
    let shortcuts = core_settings::search_shortcuts(&s.core.disk);
    let flip = switch("search-shortcuts".into(), shortcuts, p, move |s: &mut State| {
        s.core.disk.set_setting(core_settings::SEARCH_SHORTCUTS, if shortcuts { "off" } else { "on" }).ok();
    });
    vec![group(
        vec![
            setting_row("Search engine", "", dropdown("engine", ENGINE_CHOICES, s.search_engine(), p, |s, v| s.set_search_engine(v)), p),
            setting_row("Search shortcuts", core_settings::SEARCH_SHORTCUTS_NOTE, flip, p),
            setting_row("Suggest from history and bookmarks", core_settings::SUGGESTIONS_NOTE, pref_switch!(s, p, suggestions), p),
        ],
        p,
    )]
}

pub fn appearance(s: &State, p: &Palette) -> Vec<El> {
    vec![
        setting_row("Accent colour", "", accents(s, p), p),
        setting_row("Tab rows", "", dropdown("density", DENSITY, prefs::COMPACT.on(&s.core.disk), p, |s, v| s.set_switch(prefs::COMPACT, v)), p),
        setting_row(
            "Address field",
            "In the sidebar it shows while the sidebar does; tabs on top keep it above the page.",
            dropdown("toolbar-place", TOOLBAR, s.chosen(prefs::SIDEBAR_TOOLBAR, false), p, |s, v| s.set_switch(prefs::SIDEBAR_TOOLBAR, v)),
            p,
        ),
    ]
}

/// The accents as dots, the chosen one ringed; the first is this shell's own.
fn accents(s: &State, p: &Palette) -> El {
    let chosen = prefs::accent_choice(&s.core.disk);
    let own = crate::design::palette(p.ink.r > 0.5).accent;
    let names = std::iter::once(("Standard", own)).chain(prefs::ACCENTS.iter().map(|(name, rgb)| (*name, Color::srgb(*rgb))));
    row().key("accents").role("radiogroup").label("Accent colour").gap(space::S2).children(names.enumerate().map(|(i, (name, colour))| {
        let on = i == chosen;
        el().key(format!("accent-{name}"))
            .role("radio")
            .label(name)
            .checked(on)
            .focusable(true)
            .size(24.0, 24.0)
            .radius(12.0)
            .center()
            .border(2.0, if on { colour } else { Color::TRANSPARENT })
            .on_press(move |s: &mut State| {
                prefs::set_accent_choice(&s.core.disk, i);
            })
            .child(el().size(16.0, 16.0).radius(8.0).fill(colour))
    }))
}

fn licences() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let near = if cfg!(windows) { exe.parent()?.to_owned() } else { exe.parent()?.parent()?.join("Resources") };
    Some(near.join("Third-Party-Licenses.txt")).filter(|p| p.is_file())
}

pub fn about(p: &Palette) -> Vec<El> {
    let open = |key: &'static str, icon: &'static str, title: &str, go: fn(&mut State)| link_row(key, icon, title, "external-link", p, go);
    let mut links = vec![
        open("about-source", "code", "Source code", |s| s.new_tab(browser_core::SOURCE_URL)),
        open("about-privacy", "shield", "Privacy notice", |s| s.new_tab(browser_core::PRIVACY_URL)),
        open("about-licence", "file-text", "Licence", |s| s.new_tab(browser_core::LICENCE_URL)),
        open("about-imprint", "info", "Imprint", |s| s.new_tab(browser_core::IMPRINT_URL)),
    ];
    if licences().is_some() {
        links.push(open("about-third-party", "file-text", "Open-source licences", |_| {
            if let Some(path) = licences() {
                engine::reveal_in_finder(&path);
            }
        }));
    }
    vec![
        group(
            vec![
                setting_row("Tarn", "", text(browser_core::VERSION).font(TITLE).color(p.ink_faint), p),
                setting_row("Licence", "Free software you may share and change.", text(browser_core::LICENCE).font(TITLE).color(p.ink_faint), p),
            ],
            p,
        ),
        group(links, p),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choices_are_the_cores_own() {
        let names = |of: &[(usize, &'static str)]| of.iter().map(|(_, n)| *n).collect::<Vec<_>>();
        assert_eq!(names(LIVE_TABS), core_settings::LIVE_TABS);
        assert_eq!(names(SLEEP_AFTER), core_settings::sleep_after_options());
        assert_eq!(names(ARCHIVE_AFTER), browser_core::closed::ARCHIVE_AFTER.map(|(n, _)| n));
    }
}

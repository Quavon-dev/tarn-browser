// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How Settings is laid out on every client: six tabs, the panes each shows first, the panes and
//! folded groups it keeps under More, and what search finds.

use crate::settings::words_match;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    Profile,
    Profiles,
    Sync,
    Search,
    Tabs,
    Snippets,
    Notes,
    Appearance,
    Privacy,
    Extensions,
    Ai,
    General,
    Developer,
    Shortcuts,
}

pub struct PaneInfo {
    pub pane: Pane,
    pub name: &'static str,
    pub summary: &'static str,
    pub words: &'static str,
}

pub const PANES: [PaneInfo; 14] = [
    PaneInfo {
        pane: Pane::Profile,
        name: "Profile",
        summary: "Shield level, what it stopped and the default browser.",
        words: "shield level standard strict lockdown card week default browser import",
    },
    PaneInfo {
        pane: Pane::Profiles,
        name: "Profiles",
        summary: "Your profiles and the rules that open sites in a space.",
        words: "profile new edit delete space rules",
    },
    PaneInfo {
        pane: Pane::Sync,
        name: "Sync",
        summary: "Spaces, pinned tabs and bookmarks across your devices.",
        words: "sync devices icloud drive google drive dropbox onedrive syncthing folder passphrase encrypted",
    },
    PaneInfo { pane: Pane::Search, name: "Search", summary: "Search engine and suggestions.", words: "search engine suggestions" },
    PaneInfo {
        pane: Pane::Tabs,
        name: "Tabs",
        summary: "When tabs sleep, close and open.",
        words: "awake sleep sleeping memory new tab start page opening closing close archive gestures swipe trackpad touchpad media picture video drag tear off temporary full window",
    },
    PaneInfo {
        pane: Pane::Snippets,
        name: "Snippets",
        summary: "Short names that expand into longer text.",
        words: "text expansion expand insert type templates signature reply",
    },
    PaneInfo {
        pane: Pane::Notes,
        name: "Notes",
        summary: "Your notes, to search, sort, export and ask about.",
        words: "notes write search sort export markdown ideas assistant",
    },
    PaneInfo {
        pane: Pane::Appearance,
        name: "Appearance",
        summary: "Theme, accent and layout.",
        words: "theme dark light match system accent colour color logo icon mark original layout touch gestures rows design toolbar tabs top",
    },
    PaneInfo { pane: Pane::Privacy, name: "Protection", summary: "Blocking, sites and your data.", words: "privacy history clear export delete data" },
    PaneInfo {
        pane: Pane::Extensions,
        name: "Extensions",
        summary: "Installed extensions and new ones.",
        words: "extension install github file store updates",
    },
    PaneInfo {
        pane: Pane::Ai,
        name: "AI",
        summary: "The assistant and where questions go.",
        words: "assistant claude api key ollama codex model provider connect disconnect ask",
    },
    PaneInfo { pane: Pane::General, name: "General", summary: "Updates and this version.", words: "updates nightly setup first-run version" },
    PaneInfo {
        pane: Pane::Developer,
        name: "Developer",
        summary: "Web inspector, the developer profile and local servers.",
        words: "web inspector devtools inspect developer tools profile local servers localhost",
    },
    PaneInfo { pane: Pane::Shortcuts, name: "Shortcuts", summary: "Keyboard shortcuts, and keys you set yourself.", words: "keyboard keys ctrl tab" },
];

pub struct Tab {
    /// Empty for the first tab, which carries the profile's name.
    pub name: &'static str,
    pub main: &'static [Pane],
    pub more: &'static [Pane],
}

pub const TABS: [Tab; 6] = [
    Tab { name: "", main: &[Pane::Profile], more: &[Pane::Profiles, Pane::Sync] },
    Tab { name: "Browsing", main: &[Pane::Search], more: &[Pane::Tabs, Pane::Snippets, Pane::Notes] },
    Tab { name: "Appearance", main: &[Pane::Appearance], more: &[] },
    Tab { name: "Protection", main: &[Pane::Privacy], more: &[] },
    Tab { name: "Extensions & AI", main: &[Pane::Extensions, Pane::Ai], more: &[] },
    Tab { name: "Advanced", main: &[Pane::General], more: &[Pane::Developer, Pane::Shortcuts] },
];

/// A group a pane keeps folded under one row until it is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fold {
    Week,
    SearchMore,
    Links,
    Downloads,
    Themes,
    Effects,
    Window,
    Motion,
    Blocking,
    Sites,
    Passkeys,
    Connections,
    OfficialExtensions,
    ExtensionAccess,
    Commands,
    Chats,
    AgentControl,
    Engine,
    About,
}

pub struct FoldInfo {
    pub fold: Fold,
    pub pane: Pane,
    pub title: &'static str,
    pub summary: &'static str,
    pub words: &'static str,
}

pub const FOLDS: [FoldInfo; 19] = [
    FoldInfo {
        fold: Fold::Week,
        pane: Pane::Profile,
        title: "Last 7 days",
        summary: "What Shield stopped each day, and the sites it protected most.",
        words: "week chart stopped counted protected sites",
    },
    FoldInfo {
        fold: Fold::SearchMore,
        pane: Pane::Search,
        title: "Shortcuts and page text",
        summary: "Search a site with !g or !yt, and find pages by what they said.",
        words: "search shortcuts bangs history text visited pages",
    },
    FoldInfo {
        fold: Fold::Links,
        pane: Pane::Search,
        title: "Links from other apps",
        summary: "A mini window or a new tab, and localhost links from terminals and editors.",
        words: "links other apps mini window new tab localhost terminal editor",
    },
    FoldInfo {
        fold: Fold::Downloads,
        pane: Pane::Search,
        title: "Downloads",
        summary: "Sort new files into folders inside Downloads.",
        words: "downloads folders sort images videos documents",
    },
    FoldInfo {
        fold: Fold::Themes,
        pane: Pane::Appearance,
        title: "Themes",
        summary: "Pick, add or edit a theme.",
        words: "themes gallery install github file import clipboard paste colours edit official reset website styles effect backdrop",
    },
    FoldInfo {
        fold: Fold::Effects,
        pane: Pane::Appearance,
        title: "Search bar effect and backdrop",
        summary: "The glow around the search field and the scene behind the start page.",
        words: "search bar effect effects backdrop backdrops background start page glow",
    },
    FoldInfo {
        fold: Fold::Window,
        pane: Pane::Appearance,
        title: "Window and sidebar",
        summary: "Density, frame, pinned sites, groups and tab previews.",
        words: "density compact hide sidebar automatically window frame margin edge thickness glass liquid solid style transparency translucent tint blur corners round square pinned sites tiles wide favorites groups folders cards chats bookmarks unread dots sleeping dim hover preview snapshot",
    },
    FoldInfo {
        fold: Fold::Motion,
        pane: Pane::Appearance,
        title: "Motion and tips",
        summary: "Reduce motion, and the toasts that name a shortcut.",
        words: "reduce motion animation haptics vibration tips hints",
    },
    FoldInfo {
        fold: Fold::Blocking,
        pane: Pane::Privacy,
        title: "Blocking",
        summary: "Ads, trackers, cookie banners and dangerous sites.",
        words: "block ads trackers cookie banners youtube pop-ups redirects malware phishing adult shield card",
    },
    FoldInfo {
        fold: Fold::Sites,
        pane: Pane::Privacy,
        title: "Sites",
        summary: "What you set for one site: its Shield level, permissions and more.",
        words: "sites overrides zoom muted sound hidden elements paused camera microphone location permissions answers allow certificates trusted",
    },
    FoldInfo {
        fold: Fold::Passkeys,
        pane: Pane::Privacy,
        title: "Passkeys",
        summary: "Passkey and security-key sign-in on sites.",
        words: "passkeys security keys sign-in webauthn",
    },
    FoldInfo {
        fold: Fold::Connections,
        pane: Pane::Privacy,
        title: "Connections Tarn makes",
        summary: "Requests Tarn makes on its own.",
        words: "connections filter lists updates extension theme downloads site icons requests telemetry",
    },
    FoldInfo {
        fold: Fold::OfficialExtensions,
        pane: Pane::Extensions,
        title: "Official extensions",
        summary: "Reviewed and signed by Tarn, listed here to install.",
        words: "official catalog reviewed signed",
    },
    FoldInfo {
        fold: Fold::ExtensionAccess,
        pane: Pane::Extensions,
        title: "Access",
        summary: "Where extensions run, which sites they may use without asking, and Bitwarden.",
        words: "every site access bitwarden permissions",
    },
    FoldInfo { fold: Fold::Commands, pane: Pane::Ai, title: "Commands", summary: "Prompts you run on a page with one click.", words: "commands prompts" },
    FoldInfo { fold: Fold::Chats, pane: Pane::Ai, title: "Chats", summary: "The assistant chats kept in this profile.", words: "chats history delete" },
    FoldInfo {
        fold: Fold::AgentControl,
        pane: Pane::Ai,
        title: "Agent control",
        summary: "Let an AI agent on this computer browse in Tarn, with your approval.",
        words: "agent control mcp claude code codex connect session",
    },
    FoldInfo {
        fold: Fold::Engine,
        pane: Pane::General,
        title: "Web engine",
        summary: "WebKit or Chromium, and what Chromium may ask Google.",
        words: "web engine chromium webkit google network time",
    },
    FoldInfo {
        fold: Fold::About,
        pane: Pane::General,
        title: "About Tarn",
        summary: "Licence, source code, privacy notice and imprint.",
        words: "about licence source privacy imprint licences",
    },
];

pub fn info(pane: Pane) -> &'static PaneInfo {
    PANES.iter().find(|p| p.pane == pane).unwrap_or(&PANES[0])
}

pub fn fold_info(fold: Fold) -> &'static FoldInfo {
    FOLDS.iter().find(|f| f.fold == fold).unwrap_or(&FOLDS[0])
}

pub fn tab_of(pane: Pane) -> usize {
    TABS.iter().position(|t| t.main.contains(&pane) || t.more.contains(&pane)).unwrap_or(0)
}

/// Whether `pane` is on screen while `current` is: the panes its tab shows first, and `current`.
pub fn visible(current: Pane, pane: Pane) -> bool {
    pane == current || TABS[tab_of(current)].main.contains(&pane)
}

/// The pane a tab opens on.
pub fn first(tab: usize) -> Pane {
    TABS.get(tab).map_or(Pane::Profile, |t| t.main[0])
}

/// Where a search result leads: a pane, and the folded group to open in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub pane: Pane,
    pub fold: Option<Fold>,
}

/// What Settings search for `query` finds, in tab order: each pane whose name or words match,
/// then each folded group whose pane name, title or words match. An empty query finds every pane.
pub fn search(query: &str) -> Vec<Hit> {
    let panes = TABS.iter().flat_map(|t| t.main.iter().chain(t.more));
    let mut hits = Vec::new();
    for &pane in panes {
        let p = info(pane);
        if words_match(query, &format!("{} {}", p.name, p.words)) {
            hits.push(Hit { pane, fold: None });
        }
        if query.trim().is_empty() {
            continue;
        }
        hits.extend(
            FOLDS
                .iter()
                .filter(|f| f.pane == pane && words_match(query, &format!("{} {} {}", p.name, f.title, f.words)))
                .map(|f| Hit { pane, fold: Some(f.fold) }),
        );
    }
    hits
}

pub fn blocking_summary(on: usize, total: usize) -> String {
    format!("{on} of {total} kinds of blocking on.")
}

pub fn sites_summary(settings: usize) -> String {
    match settings {
        0 => "Nothing set for a site yet.".to_owned(),
        1 => "1 setting for a site.".to_owned(),
        n => format!("{n} settings for sites."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pane_and_fold_sits_in_exactly_one_tab() {
        for p in &PANES {
            let tabs = TABS.iter().filter(|t| t.main.contains(&p.pane) || t.more.contains(&p.pane)).count();
            assert_eq!(tabs, 1, "{:?}", p.pane);
        }
        for f in &FOLDS {
            assert!(PANES.iter().any(|p| p.pane == f.pane));
        }
        assert!(TABS.iter().all(|t| !t.main.is_empty()));
    }

    #[test]
    fn search_opens_the_fold_that_holds_a_setting() {
        assert!(search("youtube").contains(&Hit { pane: Pane::Privacy, fold: Some(Fold::Blocking) }));
        assert!(search("backdrop").contains(&Hit { pane: Pane::Appearance, fold: Some(Fold::Effects) }));
        assert!(search("backdrop file").contains(&Hit { pane: Pane::Appearance, fold: Some(Fold::Themes) }));
        assert!(search("AI commands").contains(&Hit { pane: Pane::Ai, fold: Some(Fold::Commands) }));
        assert!(search("extension access").contains(&Hit { pane: Pane::Extensions, fold: Some(Fold::ExtensionAccess) }));
        assert!(search("camera").contains(&Hit { pane: Pane::Privacy, fold: Some(Fold::Sites) }));
        assert_eq!(search("tabs sleep").first(), Some(&Hit { pane: Pane::Tabs, fold: None }));
        assert!(search("zzzz").is_empty());
        assert!(search("COOKIE ban").contains(&Hit { pane: Pane::Privacy, fold: Some(Fold::Blocking) }));
        assert!(search("ock").is_empty(), "words match from their start");
        for (query, fold) in [("liquid", Fold::Window), ("style", Fold::Window), ("pinned sites wide", Fold::Window), ("tint", Fold::Window)] {
            assert!(search(query).contains(&Hit { pane: Pane::Appearance, fold: Some(fold) }), "{query}");
        }
        assert!(search("disconnect").contains(&Hit { pane: Pane::Ai, fold: None }));
        assert!(search("filter list updates").iter().any(|h| h.pane == Pane::Privacy));
        assert!(search("first-run").contains(&Hit { pane: Pane::General, fold: None }));
    }

    #[test]
    fn an_empty_search_lists_every_pane_once_in_tab_order() {
        let all = search("");
        assert_eq!(all.len(), PANES.len());
        assert_eq!(all[0], Hit { pane: Pane::Profile, fold: None });
        assert!(all.iter().all(|h| h.fold.is_none()));
    }

    #[test]
    fn a_tab_shows_its_main_panes_and_the_one_opened_under_more() {
        assert!(visible(Pane::Tabs, Pane::Search));
        assert!(visible(Pane::Tabs, Pane::Tabs));
        assert!(!visible(Pane::Tabs, Pane::Snippets));
        assert!(visible(Pane::Ai, Pane::Extensions));
        assert_eq!(first(5), Pane::General);
    }

    #[test]
    fn summaries_count_what_is_set() {
        assert_eq!(blocking_summary(6, 7), "6 of 7 kinds of blocking on.");
        assert_eq!(sites_summary(1), "1 setting for a site.");
        assert_eq!(sites_summary(0), "Nothing set for a site yet.");
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How Settings is laid out on every client: six tabs, the panes each shows first, the panes and
//! folded groups it keeps under More, what search finds, and the pages outside Settings it leads to.

use crate::palette::Command;
use crate::settings::words_match;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    Profile,
    Sync,
    Search,
    Tabs,
    Appearance,
    Privacy,
    Extensions,
    Ai,
    General,
    Developer,
}

pub struct PaneInfo {
    pub pane: Pane,
    pub name: &'static str,
    pub summary: &'static str,
    pub words: &'static str,
}

pub const PANES: [PaneInfo; 10] = [
    PaneInfo {
        pane: Pane::Profile,
        name: "Profile",
        summary: "Shield level, what it stopped, the default browser, your profiles and the sites you set something for.",
        words: "shield level protection standard strict lockdown card week default browser import profiles new edit delete sites",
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
        pane: Pane::Appearance,
        name: "Appearance",
        summary: "Theme, accent and layout.",
        words: "theme dark light match system accent colour color logo icon mark original layout touch gestures rows design toolbar tabs top start page quick links favorites",
    },
    PaneInfo {
        pane: Pane::Privacy,
        name: "Protection",
        summary: "Blocking, sites and your data.",
        words: if cfg!(target_os = "macos") {
            "privacy history clear export delete data passwords autofill touch id safari import"
        } else {
            "privacy history clear export delete data"
        },
    },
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
        words: "assistant claude openai gpt api key ollama codex model provider connect disconnect ask",
    },
    PaneInfo { pane: Pane::General, name: "General", summary: "Updates and this version.", words: "updates nightly setup first-run version" },
    PaneInfo {
        pane: Pane::Developer,
        name: "Developer",
        summary: "Web inspector, the developer profile and local servers.",
        words: "web inspector devtools inspect developer tools profile local servers localhost",
    },
];

pub struct Tab {
    /// Empty for the first tab, which carries the profile's name.
    pub name: &'static str,
    pub main: &'static [Pane],
    pub more: &'static [Pane],
}

pub const TABS: [Tab; 6] = [
    Tab { name: "", main: &[Pane::Profile], more: &[Pane::Sync] },
    Tab { name: "Browsing", main: &[Pane::Search], more: &[Pane::Tabs] },
    Tab { name: "Appearance", main: &[Pane::Appearance], more: &[] },
    Tab { name: "Protection", main: &[Pane::Privacy], more: &[] },
    Tab { name: "Extensions & AI", main: &[Pane::Extensions, Pane::Ai], more: &[] },
    Tab { name: "Advanced", main: &[Pane::General], more: &[Pane::Developer] },
];

/// A row of the Settings list on iOS and Android, with the colour of its icon's tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub name: &'static str,
    pub glyph: &'static str,
    pub color: u32,
    pub opens: Opens,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    Pane(Pane),
    About,
    Shortcuts,
}

const fn section(name: &'static str, glyph: &'static str, color: u32, opens: Opens) -> Section {
    Section { name, glyph, color, opens }
}

pub const SECTIONS: [Section; 11] = [
    section("General", "gear", 0x8b8f95, Opens::Pane(Pane::General)),
    section("Themes", "palette", 0xff3b63, Opens::Pane(Pane::Appearance)),
    section("Privacy & Shield", "shield", 0x0a84ff, Opens::Pane(Pane::Privacy)),
    section("Tabs", "layout-grid", 0xff9500, Opens::Pane(Pane::Tabs)),
    section("Search", "search", 0x28a745, Opens::Pane(Pane::Search)),
    section("Sync", "refresh-cw", 0x5ac8fa, Opens::Pane(Pane::Sync)),
    section("Extensions", "braces", 0x5e5ce6, Opens::Pane(Pane::Extensions)),
    section("Shortcuts", "command", 0xaf52de, Opens::Shortcuts),
    section("AI", "sparkles", 0xff2d78, Opens::Pane(Pane::Ai)),
    section("Developer", "code", 0x0fa3a3, Opens::Pane(Pane::Developer)),
    section("About Tarn", "info", 0x636366, Opens::About),
];

/// The section that shows `pane`; the profile's settings are part of General.
pub fn section_of(pane: Pane) -> &'static Section {
    let pane = if pane == Pane::Profile { Pane::General } else { pane };
    SECTIONS.iter().find(|s| s.opens == Opens::Pane(pane)).unwrap_or(&SECTIONS[0])
}

/// The pages of the desktop's Settings that the shared texts name, by the section that holds them.
const PATHS: [(&str, &str); 5] = [
    ("Appearance", "Themes"),
    ("Browsing › Tabs", "Tabs"),
    ("Protection › Blocking", "Privacy & Shield"),
    ("Protection › Sites", "Privacy & Shield"),
    ("Extensions & AI", "AI"),
];

/// `text` with the way to a setting as `SECTIONS` names it, for a client that shows those.
pub fn in_sections(text: &str) -> String {
    PATHS.iter().fold(text.to_owned(), |text, (page, section)| text.replace(&format!("Settings › {page}"), &format!("Settings › {section}")))
}

/// A page outside Settings that Settings search still leads to, opened by its palette command.
pub struct ElsewhereInfo {
    pub name: &'static str,
    pub summary: &'static str,
    pub words: &'static str,
    pub command: Command,
}

pub const ELSEWHERE: [ElsewhereInfo; 3] = [
    ElsewhereInfo {
        name: "Notes",
        summary: "In the Library: your notes, to search, sort, export and ask about.",
        words: "notes write search sort export markdown ideas assistant library",
        command: Command::OpenNotes,
    },
    ElsewhereInfo {
        name: "Snippets",
        summary: "In the Library: short names that expand into longer text.",
        words: "snippets text expansion expand insert type templates signature reply library",
        command: Command::OpenSnippets,
    },
    ElsewhereInfo {
        name: "Keyboard Shortcuts",
        summary: "A sheet of its own: every shortcut, and keys you set yourself.",
        words: "shortcuts keyboard keys ctrl tab command bar",
        command: Command::KeyboardShortcuts,
    },
];

/// The pages outside Settings whose name or words match `query`; none for an empty query.
pub fn elsewhere(query: &str) -> Vec<&'static ElsewhereInfo> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    ELSEWHERE.iter().filter(|e| words_match(query, &format!("{} {}", e.name, e.words))).collect()
}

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
        words: "search bar effect effects backdrop backdrops background start page glow lake",
    },
    FoldInfo {
        fold: Fold::Window,
        pane: Pane::Appearance,
        title: "Window and sidebar",
        summary: "Density, frame, pinned sites, groups and tab previews.",
        words: "density compact hide sidebar automatically toolbar address bar top window frame margin edge thickness glass liquid solid style see-through transparency translucent tint blur corners round square pinned sites tiles wide favorites groups folders cards chats bookmarks unread dots sleeping dim hover preview snapshot plus overview shrink left-handed",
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
        words: "sites overrides zoom muted sound hidden elements paused camera microphone location permissions answers allow certificates trusted space rules site scripts javascript boosts",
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

/// The lists Protection › Sites shows, in order, with their headings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SiteSection {
    Overrides,
    Paused,
    Zooms,
    Muted,
    Hidden,
    Answers,
    Certificates,
    SpaceRules,
}

impl SiteSection {
    pub const ALL: [SiteSection; 8] = [
        SiteSection::Overrides,
        SiteSection::Paused,
        SiteSection::Zooms,
        SiteSection::Muted,
        SiteSection::Hidden,
        SiteSection::Answers,
        SiteSection::Certificates,
        SiteSection::SpaceRules,
    ];

    pub fn title(self) -> &'static str {
        match self {
            SiteSection::Overrides => "Shield overrides",
            SiteSection::Paused => "Without ad, tracker and cookie-banner blocking",
            SiteSection::Zooms => "Zoom levels",
            SiteSection::Muted => "Muted",
            SiteSection::Hidden => "Hidden elements",
            SiteSection::Answers => "Camera, microphone, location and pop-ups",
            SiteSection::Certificates => "Trusted Certificates",
            SiteSection::SpaceRules => "Space rules",
        }
    }

    /// What one site's row in the profile tab's Sites list says it has.
    pub fn short(self) -> &'static str {
        match self {
            SiteSection::Overrides => "Shield level",
            SiteSection::Paused => "Blocking off",
            SiteSection::Zooms => "Zoom",
            SiteSection::Muted => "Muted",
            SiteSection::Hidden => "Hidden elements",
            SiteSection::Answers => "Permissions",
            SiteSection::Certificates => "Trusted certificate",
            SiteSection::SpaceRules => "Opens in a space",
        }
    }
}

pub const SPACE_RULES_NOTE: &str = "Sites whose new tabs open in a space you picked with \u{201c}Always open in\u{201d} in their site settings.";

/// How many sites the profile tab lists before a row that leads to Protection › Sites.
pub const SITES_SHOWN: usize = 8;

/// One site with everything set for it, as the profile tab lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteRow {
    pub host: String,
    pub detail: String,
}

/// The site an entry of the Protection › Sites lists belongs to: without case, scheme, port,
/// path, a leading `*.` or `www.`, and the page for a frame's answer (`frame in page`).
fn site_of(entry: &str) -> String {
    let entry = entry.trim().to_ascii_lowercase();
    let page = entry.rsplit(" in ").next().unwrap_or_default();
    let host = page.split_once("://").map_or(page, |(_, rest)| rest).split('/').next().unwrap_or_default();
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let host = host.strip_prefix("*.").unwrap_or(host);
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// Every site with a setting of the profile, once each and sorted by host, from the entries of
/// the Protection › Sites lists.
pub fn site_rows(entries: impl IntoIterator<Item = (SiteSection, String)>) -> Vec<SiteRow> {
    let mut sites: std::collections::BTreeMap<String, Vec<SiteSection>> = std::collections::BTreeMap::new();
    for (section, entry) in entries {
        let host = site_of(&entry);
        if host.is_empty() {
            continue;
        }
        let kinds = sites.entry(host).or_default();
        if !kinds.contains(&section) {
            kinds.push(section);
        }
    }
    sites
        .into_iter()
        .map(|(host, mut kinds)| {
            kinds.sort();
            SiteRow { host, detail: kinds.iter().map(|k| k.short()).collect::<Vec<_>>().join(" · ") }
        })
        .collect()
}

/// The last row of the profile tab's Sites list once it holds more than [`SITES_SHOWN`].
pub fn all_sites_label(count: usize) -> String {
    format!("All {count} sites")
}

pub const ANSWERS_NOTE: &str = "This profile's answers to sites. A site you forget asks again next time; Lockdown sites never ask.";

/// A request Tarn makes on its own, as Protection › Connections Tarn makes lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    FilterUpdates,
    Downloads,
    SiteIcons,
    UpdateChecks,
    Translation,
    Ai,
}

pub struct ConnectionRow {
    pub connection: Connection,
    pub name: &'static str,
    pub detail: String,
}

/// What a client has: `updates` is whether this build can check for updates and whether it does.
pub struct Connections<'a> {
    pub filters: &'a str,
    pub updates: Option<(bool, bool)>,
    pub translation: bool,
}

pub const CONNECTIONS_NOTE: &str = "Pages you open connect wherever they link to; this list covers Tarn itself. GitHub sees your IP address when Tarn checks for filter lists; turning updates off keeps the installed lists.";

pub fn connections(c: &Connections) -> Vec<ConnectionRow> {
    let row = |connection, name, detail: &str| Some(ConnectionRow { connection, name, detail: detail.to_owned() });
    [
        row(Connection::FilterUpdates, "Filter-list updates", &format!("GitHub, once a day. {}", c.filters)),
        row(
            Connection::Downloads,
            "Extension and theme downloads",
            "GitHub, only when you click Install, Check for updates or Show official extensions in Extensions or Appearance settings. GitHub learns your address and the repository.",
        ),
        row(
            Connection::SiteIcons,
            "Site icons",
            "The site you are on, or a server it already loaded from such as its CDN (without cookies), through the tab's web engine with its Shield rules; never under Lockdown.",
        ),
        c.updates.and_then(|updates| {
            row(
                Connection::UpdateChecks,
                "Update checks",
                match updates {
                    (false, _) => "Not set up in this build; Tarn does not check for updates.",
                    (true, true) => "GitHub, once a day. Turn off in General.",
                    (true, false) => "Off; only Check for Updates in the Tarn menu or Check Now in General asks GitHub.",
                },
            )
        }),
        c.translation
            .then(|| {
                row(
                    Connection::Translation,
                    "Translation",
                    "None. Pages are translated on this Mac with the language packs installed in System Settings; Tarn never downloads them.",
                )
            })
            .flatten(),
        row(
            Connection::Ai,
            "AI requests",
            "Anthropic (with your API key or through your Claude Code CLI), OpenAI (with your API key, Tidy Tab Titles and Summarize excepted, or through your Codex CLI), or Ollama on this computer, only when you press Send, Retry, a command, Group with Assistant, Tidy Tab Titles or Summarize (in a link preview) in a profile whose assistant is on in Settings › Extensions & AI; never from a private space, a burner tab or a Lockdown page.",
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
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
        assert!(search("quick links").contains(&Hit { pane: Pane::Appearance, fold: None }));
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
        assert!(!visible(Pane::Search, Pane::Tabs), "a More pane shows once opened");
        assert!(!visible(Pane::Profile, Pane::Sync));
        assert!(visible(Pane::Ai, Pane::Extensions));
        assert_eq!(first(5), Pane::General);
    }

    #[test]
    fn notes_snippets_and_shortcuts_are_found_outside_settings() {
        let place = |query: &str| elsewhere(query).into_iter().map(|e| e.command).collect::<Vec<_>>();
        assert_eq!(place("notes"), [Command::OpenNotes]);
        assert_eq!(place("snippets"), [Command::OpenSnippets]);
        assert_eq!(place("shortcuts"), [Command::KeyboardShortcuts]);
        assert_eq!(place("keys"), [Command::KeyboardShortcuts]);
        assert!(place("").is_empty() && place("youtube").is_empty());
        assert!(search("notes").is_empty() && search("snippets").is_empty(), "they are no longer settings");
        assert!(search("profiles").contains(&Hit { pane: Pane::Profile, fold: None }));
        assert!(search("space rules").contains(&Hit { pane: Pane::Privacy, fold: Some(Fold::Sites) }));
    }

    #[test]
    fn the_profile_tab_lists_each_site_once_with_everything_set_for_it() {
        let rows = site_rows([
            (SiteSection::Zooms, "www.Example.com".to_owned()),
            (SiteSection::Overrides, "example.com".to_owned()),
            (SiteSection::Answers, "news.test".to_owned()),
            (SiteSection::Answers, "news.test".to_owned()),
            (SiteSection::SpaceRules, " ".to_owned()),
            (SiteSection::Answers, "maps.test in example.com".to_owned()),
            (SiteSection::SpaceRules, "*.example.com".to_owned()),
            (SiteSection::Answers, "http://news.test:8080".to_owned()),
            (SiteSection::Certificates, "[::1]".to_owned()),
        ]);
        assert_eq!(
            rows,
            [
                SiteRow { host: "::1".into(), detail: "Trusted certificate".into() },
                SiteRow { host: "example.com".into(), detail: "Shield level · Zoom · Permissions · Opens in a space".into() },
                SiteRow { host: "news.test".into(), detail: "Permissions".into() }
            ]
        );
        assert_eq!(all_sites_label(12), "All 12 sites");
    }

    #[test]
    fn summaries_count_what_is_set() {
        assert_eq!(blocking_summary(6, 7), "6 of 7 kinds of blocking on.");
        assert_eq!(sites_summary(1), "1 setting for a site.");
        assert_eq!(sites_summary(0), "Nothing set for a site yet.");
    }

    #[test]
    fn connections_list_what_the_client_has() {
        let kinds = |c: &Connections| connections(c).into_iter().map(|r| r.connection).collect::<Vec<_>>();
        let linux = Connections { filters: "Up to date.", updates: None, translation: false };
        assert_eq!(kinds(&linux), [Connection::FilterUpdates, Connection::Downloads, Connection::SiteIcons, Connection::Ai]);
        assert_eq!(connections(&linux)[0].detail, "GitHub, once a day. Up to date.");
        let mac = Connections { filters: "", updates: Some((true, false)), translation: true };
        let rows = connections(&mac);
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().any(|r| r.connection == Connection::UpdateChecks && r.detail.starts_with("Off;")));
    }

    #[test]
    fn site_sections_have_one_heading_each() {
        let titles: std::collections::HashSet<_> = SiteSection::ALL.iter().map(|s| s.title()).collect();
        assert_eq!(titles.len(), SiteSection::ALL.len());
        assert_eq!(SiteSection::ALL[0].title(), "Shield overrides");
    }

    #[test]
    fn every_pane_has_one_section_and_every_section_its_own_colour() {
        for p in &PANES {
            let shown = if p.pane == Pane::Profile { Pane::General } else { p.pane };
            assert_eq!(section_of(p.pane).opens, Opens::Pane(shown), "{}", p.name);
            assert_eq!(SECTIONS.iter().filter(|s| s.opens == Opens::Pane(p.pane)).count(), usize::from(p.pane != Pane::Profile), "{}", p.name);
        }
        let colors: std::collections::BTreeSet<u32> = SECTIONS.iter().map(|s| s.color).collect();
        assert_eq!(colors.len(), SECTIONS.len());
    }

    #[test]
    fn a_way_to_a_setting_names_a_section_there_is() {
        for (page, section) in PATHS {
            assert!(SECTIONS.iter().any(|s| s.name == section), "{page}");
        }
        assert_eq!(in_sections(crate::onboarding::Step::Design.note()), "Change it any time in Settings › Themes.");
        assert_eq!(
            in_sections("Allow it in System Settings › Privacy & Security › Calendars."),
            "Allow it in System Settings › Privacy & Security › Calendars."
        );
    }
}

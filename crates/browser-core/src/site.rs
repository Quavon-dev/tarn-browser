// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use engine::nav_policy::{PopupRule, Site};
use engine::request_filter::Shield;
use shield::bundle::{Kind, VerifiedBundle};
use shield::domains::DomainSet;
use shield::matcher::Matcher;
use shield::{Category, ShieldLevel};
use store::{Id, Profile, WebEngine};
use url::Url;

use crate::tabs::TabKey;

/// What stands in the page's place while it waits for the filter lists at the start, after `SHIELD_WAIT`.
pub const SHIELD_WAITS: &str = "Getting Shield ready. Your page opens in a moment.";
pub const SHIELD_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

pub type Overrides = Rc<RefCell<HashMap<String, ShieldLevel>>>;
pub type Hosts = Rc<RefCell<HashSet<String>>>;
/// Pop-up rules by page origin, as stored in the `permissions` table under kind `popups`.
pub type PopupRules = Rc<RefCell<HashMap<String, PopupRule>>>;
pub const POPUPS: &str = "popups";
/// A site's pop-up choices, as labelled.
pub const POPUP_RULES: [(PopupRule, &str); 3] = [(PopupRule::Default, "Default"), (PopupRule::Allow, "Allow"), (PopupRule::Block, "Block")];
pub const DEFAULT_WEB_ENGINE: &str = "default_web_engine";
/// Set once the user has agreed to `GOOGLE_NOTICE`, which comes the first time they choose Chromium.
pub const GOOGLE_NOTICE_SEEN: &str = "chromium_notice_seen";
pub const GOOGLE_NOTICE_TITLE: &str = "Chromium connects to Google";
pub const GOOGLE_NOTICE: &str = "Chromium makes requests of its own to Google: security data (certificate revocation and the root store) and installing and updating Chrome extensions. Google sees your IP address for these requests.";
pub use crate::incoming::LOCALHOST_FROM_APPS;
pub use crate::prompts::{BYPASS_DELAY, stable};

/// The domain-set categories, the setting that switches each and whether it is on by default.
pub const SET_SWITCHES: [(Category, &str, bool); 3] =
    [(Category::Malware, "block_malware", true), (Category::Adult, "block_adult", false), (Category::Popups, "block_popups", true)];

/// A blocking switch as Settings lists it.
pub struct Blocking {
    pub switch: crate::prefs::Switch,
    pub name: &'static str,
    pub note: &'static str,
}

const fn blocking(key: &'static str, default: bool, name: &'static str, note: &'static str) -> Blocking {
    Blocking { switch: crate::prefs::Switch { key, default }, name, note }
}

/// Every blocking switch, in the order Settings shows them; the adult list alone starts off.
pub const BLOCKING: [Blocking; 7] = [
    blocking("block_ads", true, "Ads", "Stops ad requests and hides the gaps they leave."),
    blocking("block_trackers", true, "Trackers", "Stops requests that follow you from site to site."),
    blocking("block_annoyances", true, "Cookie banners", "Hides consent pop-ups; nothing is accepted or refused for you."),
    blocking(shield::groups::YOUTUBE_SETTING, true, "YouTube ads", "If videos stop playing, turn this off."),
    blocking("block_popups", true, "Pop-ups and ad redirects", "Pages open windows only when you click, and never to known pop-up ad sites."),
    blocking(
        "block_malware",
        true,
        "Dangerous sites",
        if cfg!(target_vendor = "apple") {
            "Warns before malware, phishing and scam sites. WebKit also asks Apple's Safe Browsing about hashed addresses."
        } else {
            "Warns before malware, phishing and scam sites."
        },
    ),
    blocking("block_adult", false, "Adult sites", "Stops adult websites, with no way past the warning page."),
];

/// Whether the switch stored under `key`, one of `BLOCKING`, is on.
pub fn blocks(store: &store::Store, key: &str) -> bool {
    BLOCKING.iter().find(|b| b.switch.key == key).is_some_and(|b| b.switch.on(store))
}

/// Whether the switch of a rule-list group is on.
pub fn group_on(store: &store::Store, group: &str) -> bool {
    let key = shield::groups::SETTINGS.iter().find(|(g, _)| *g == group).map_or(shield::groups::YOUTUBE_SETTING, |(_, key)| key);
    blocks(store, key)
}

/// Says once per start that pages go without rule lists.
#[derive(Default)]
pub struct MissingLists {
    said: bool,
}

impl MissingLists {
    /// The notice to show now, if one is due. Lists the user switched off are not missed.
    pub fn notice(&mut self, store: &store::Store, status: &shield::update::Status) -> Option<&'static str> {
        if self.said {
            return None;
        }
        let missing: std::collections::BTreeSet<_> = status.missing_rules().filter(|group| group_on(store, group)).map(missing_list).collect();
        let text = match missing.len() {
            0 => return None,
            1 => missing.into_iter().next()?,
            _ => "Tarn could not prepare some protection lists. Ads and trackers may load until this is fixed.",
        };
        self.said = true;
        Some(text)
    }
}

fn missing_list(group: &str) -> &'static str {
    match group {
        "ads" | "cosmetic" => "Tarn could not prepare the ad list. Ads may show until this is fixed.",
        "trackers" => "Tarn could not prepare the tracker list. Trackers may load until this is fixed.",
        "malware" => "Tarn could not prepare the list of dangerous sites. Harmful content may load until this is fixed.",
        shield::groups::YOUTUBE_GROUP => "Tarn could not prepare the YouTube ad list. Ads may play on YouTube until this is fixed.",
        _ => "Tarn could not prepare the cookie banner list. Cookie banners may show until this is fixed.",
    }
}

/// The categories whose switch is on, read from settings stored as `on` / `off`.
pub fn set_categories(setting: impl Fn(&str) -> Option<String>) -> Vec<Category> {
    SET_SWITCHES.iter().filter(|(_, key, default)| setting(key).map_or(*default, |v| v != "off")).map(|(c, ..)| *c).collect()
}

/// What Clear Site Data says once `count` records of `host` went; `space` is the one it was limited
/// to where the engine cannot reach the profile's other stores.
pub fn cleared_notice(host: &str, count: usize, space: Option<&str>) -> String {
    let place = space.map(|s| format!(" in “{}”, not in spaces with other sign-ins", crate::text::bounded_title(s))).unwrap_or_default();
    if count == 0 { format!("{host} had no stored data{place}.") } else { format!("Cleared stored data for {host}{place}.") }
}

/// A callback for each of `parts` counts; `done` gets their sum with the last one, at once when there are none.
pub fn summed(parts: usize, done: impl FnOnce(usize) + 'static) -> Rc<dyn Fn(usize)> {
    if parts == 0 {
        done(0);
        return Rc::new(|_| {});
    }
    let state = RefCell::new((parts, 0, Some(done)));
    Rc::new(move |count| {
        let mut state = state.borrow_mut();
        state.0 = state.0.saturating_sub(1);
        state.1 += count;
        if state.0 == 0
            && let Some(done) = state.2.take()
        {
            let sum = state.1;
            drop(state);
            done(sum);
        }
    })
}

pub fn warning_heading(category: Category) -> &'static str {
    match category {
        Category::Malware => "Dangerous site blocked",
        Category::Adult => "Adult site blocked",
        _ => "Site blocked",
    }
}

/// Why the warning page stopped the site; `computer` names the device at risk.
pub fn warning_reason(category: Category, computer: &str) -> String {
    match category {
        Category::Malware => format!(
            "This site is on a list of sites that spread malware, phishing or scams. Visiting it may put your passwords, payments or {computer} at risk."
        ),
        Category::Adult => "This site is on a list of adult websites, and adult content blocking is on. Turn it off in Settings to visit such sites.".into(),
        _ => "This site is blocked.".into(),
    }
}

pub fn warning_source(category: Category) -> String {
    format!("Listed in Tarn's {} list. Lists are updated daily.", category.as_str())
}

/// Set installs waiting for the thread that owns the sets, applied in the order they were made
/// however that thread's callbacks run.
#[derive(Default)]
pub struct SetQueue(Mutex<VecDeque<(Sets, Vec<Category>)>>);

impl SetQueue {
    pub const fn new() -> Self {
        SetQueue(Mutex::new(VecDeque::new()))
    }

    pub fn push(&self, sets: Sets, keep: Vec<Category>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push_back((sets, keep));
    }

    pub fn drain_into(&self, live: &mut Sets) {
        loop {
            let next = self.0.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
            let Some((sets, keep)) = next else { break };
            live.install(sets, &keep);
        }
    }
}

/// Domain sets of the switched-on categories; `None` while off or not installed.
#[derive(Default, Clone)]
pub struct Sets {
    pub malware: Option<Arc<DomainSet>>,
    pub adult: Option<Arc<DomainSet>>,
    pub popups: Option<Arc<DomainSet>>,
    /// The bundle the sets were read from; `None` for an install that only drops sets.
    pub version: Option<u64>,
}

impl Sets {
    /// Domain sets of `categories`; a set that fails its own checks is left out.
    pub fn from_bundle(bundle: &VerifiedBundle, categories: &[Category]) -> Self {
        let load = |c: Category| {
            categories.contains(&c).then(|| bundle.of(c.as_str(), Kind::Set).next().and_then(|l| DomainSet::from_bytes(&l.data)).map(Arc::new)).flatten()
        };
        Sets { malware: load(Category::Malware), adult: load(Category::Adult), popups: load(Category::Popups), version: Some(bundle.version) }
    }

    /// The most severe category naming `host`; `excepted` skips only the malware set, so a malware
    /// exception never lifts an adult or pop-up block.
    pub fn lookup(&self, host: &str, excepted: bool) -> Option<Category> {
        [(Category::Malware, &self.malware), (Category::Adult, &self.adult), (Category::Popups, &self.popups)]
            .into_iter()
            .filter(|(c, _)| !(excepted && *c == Category::Malware))
            .find(|(_, set)| set.as_ref().is_some_and(|s| s.contains(host)))
            .map(|(c, _)| c)
    }

    /// Installs the sets that arrived for categories in `keep` and drops the others. Sets read
    /// before a switch changed can therefore neither bring back one the user turned off nor remove
    /// one a later read installed, and sets from an older bundle never replace a newer bundle's.
    pub fn install(&mut self, incoming: Sets, keep: &[Category]) {
        let Sets { malware, adult, popups, version } = incoming;
        let stale = matches!((version, self.version), (Some(new), Some(installed)) if new < installed);
        if !stale && version.is_some() {
            self.version = version;
        }
        for (category, current, new) in
            [(Category::Malware, &mut self.malware, malware), (Category::Adult, &mut self.adult, adult), (Category::Popups, &mut self.popups, popups)]
        {
            if !keep.contains(&category) {
                *current = None;
            } else if !stale && new.is_some() {
                *current = new;
            }
        }
    }
}

/// One profile's per-site blocking choices, shared with its views' `SiteFor` closures.
#[derive(Clone, Default)]
pub struct SiteRules {
    pub paused: Hosts,
    pub popups: PopupRules,
    /// Malware hosts the user chose to visit anyway; in memory, for this session only.
    pub exceptions: Hosts,
}

impl SiteRules {
    pub fn load(store: &store::Store, profile_id: Id) -> Self {
        let paused = store.paused_sites(profile_id).unwrap_or_default().into_iter().collect();
        let popups = store
            .permissions(profile_id)
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, kind, _)| kind == POPUPS)
            .map(|(origin, _, decision)| (origin, if decision == "allow" { PopupRule::Allow } else { PopupRule::Block }))
            .collect();
        SiteRules { paused: Rc::new(RefCell::new(paused)), popups: Rc::new(RefCell::new(popups)), exceptions: Rc::default() }
    }

    pub fn clear(&self) {
        self.paused.borrow_mut().clear();
        self.popups.borrow_mut().clear();
        self.exceptions.borrow_mut().clear();
    }
}

/// The host every blocking choice is keyed by: `example.com.` and `example.com` are one site.
pub fn site_host(url: &Url) -> Option<&str> {
    url.host_str().map(|h| h.trim_end_matches('.')).filter(|h| !h.is_empty())
}

impl SiteRules {
    /// The choices as a web view takes them (the `blocking` prop, `docs/mobile-plan.md` §2).
    pub fn to_json(&self) -> serde_json::Value {
        let sorted = |hosts: &Hosts| {
            let mut list: Vec<String> = hosts.borrow().iter().cloned().collect();
            list.sort();
            list
        };
        let popups: serde_json::Map<String, serde_json::Value> = self
            .popups
            .borrow()
            .iter()
            .filter_map(|(origin, rule)| match rule {
                PopupRule::Allow => Some((origin.clone(), "allow".into())),
                PopupRule::Block => Some((origin.clone(), "block".into())),
                PopupRule::Default => None,
            })
            .collect();
        serde_json::json!({ "paused": sorted(&self.paused), "exceptions": sorted(&self.exceptions), "popups": popups })
    }

    /// Takes the choices of `to_json`; what cannot be read leaves blocking on.
    pub fn set_from_json(&self, value: &serde_json::Value) {
        let hosts = |value: &serde_json::Value| -> HashSet<String> {
            value.as_array().into_iter().flatten().filter_map(|h| h.as_str()).map(|h| h.trim_end_matches('.').to_ascii_lowercase()).collect()
        };
        *self.paused.borrow_mut() = hosts(&value["paused"]);
        *self.exceptions.borrow_mut() = hosts(&value["exceptions"]);
        *self.popups.borrow_mut() = value["popups"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(origin, rule)| match rule.as_str() {
                Some("allow") => Some((origin.clone(), PopupRule::Allow)),
                Some("block") => Some((origin.clone(), PopupRule::Block)),
                _ => None,
            })
            .collect();
    }
}

/// The page origin pop-up rules are stored under, with the same trailing-dot rule as `site_host`.
pub fn popup_origin(url: &Url) -> String {
    let mut plain = url.clone();
    if let Some(host) = site_host(url).map(str::to_owned) {
        plain.set_host(Some(&host)).ok();
    }
    plain.origin().ascii_serialization()
}

pub fn effective_level(profile: &Profile, overrides: &Overrides, url: Option<&Url>) -> ShieldLevel {
    level_in(profile.shield_level, &overrides.borrow(), url)
}

fn level_in(profile: ShieldLevel, overrides: &HashMap<String, ShieldLevel>, url: Option<&Url>) -> ShieldLevel {
    // `example.com.` is the same site as `example.com` and must not escape its override.
    let site = url.and_then(|u| u.host_str()).and_then(|h| overrides.get(h.trim_end_matches('.')).copied());
    ShieldLevel::effective(profile, site)
}

/// The engine for a tab of `profile` showing `url`, Lockdown forces WebKit, then the tab's choice, then `default`.
pub fn web_engine(profile: &Profile, overrides: &Overrides, tab: Option<WebEngine>, default: WebEngine, url: Option<&Url>) -> WebEngine {
    WebEngine::resolve(profile.shield_level, effective_level(profile, overrides, url), tab, None, Some(default))
}

pub fn site(level: ShieldLevel, rules: &SiteRules, sets: &RefCell<Sets>, url: &Url) -> Site {
    verdict(level, &rules.paused.borrow(), &rules.popups.borrow(), &rules.exceptions.borrow(), &sets.borrow(), url)
}

fn verdict(level: ShieldLevel, paused: &HashSet<String>, popups: &HashMap<String, PopupRule>, exceptions: &HashSet<String>, sets: &Sets, url: &Url) -> Site {
    let host = site_host(url).unwrap_or_default();
    let blocked = if host.is_empty() { None } else { sets.lookup(host, exceptions.contains(host)) };
    Site {
        level,
        filtered: host.is_empty() || !paused.contains(host),
        blocked,
        malware: !host.is_empty() && sets.lookup(host, false) == Some(Category::Malware),
        popups: popups.get(&popup_origin(url)).copied().unwrap_or_default(),
    }
}

pub fn site_for(profile: Profile, overrides: Overrides, rules: SiteRules, sets: Rc<RefCell<Sets>>) -> engine::SiteFor {
    Rc::new(move |url: &Url| site(effective_level(&profile, &overrides, Some(url)), &rules, &sets, url))
}

/// A reset discards the saved zoom even in Lockdown, which never records a new one.
pub fn zoom_to_save(zoom: f64, level: ShieldLevel) -> Option<Option<f64>> {
    if (zoom - 1.0).abs() <= 0.001 {
        Some(None)
    } else if level == ShieldLevel::Lockdown {
        None
    } else {
        Some(Some(zoom))
    }
}

/// A copy of the profile's choices for a filter that runs off the main thread; it does not follow
/// later changes, so the shell builds a new one after each.
pub fn shield(profile: &Profile, overrides: &Overrides, rules: &SiteRules, sets: &Sets, matcher: Matcher) -> Shield {
    let level = profile.shield_level;
    let overrides = overrides.borrow().clone();
    let (paused, popups, exceptions) = (rules.paused.borrow().clone(), rules.popups.borrow().clone(), rules.exceptions.borrow().clone());
    let sets = sets.clone();
    let site_for = move |url: &Url| verdict(level_in(level, &overrides, Some(url)), &paused, &popups, &exceptions, &sets, url);
    Shield { site_for: Box::new(site_for), matcher }
}

pub fn saves_mute(muted: bool, level: ShieldLevel) -> bool {
    !muted || level != ShieldLevel::Lockdown
}

/// The host Mute Site acts on: a web page's.
pub fn mute_host(url: &str) -> Option<String> {
    Url::parse(url).ok().filter(|u| matches!(u.scheme(), "http" | "https")).and_then(|u| u.host_str().map(str::to_owned))
}

/// Whether a tab on `host` is muted: saved for its profile, or muted on the tab alone (`unsaved`)
/// at Lockdown, which saves nothing.
pub fn site_muted(host: &str, saved: &[String], unsaved: Option<&str>) -> bool {
    saved.iter().any(|h| h == host) || unsaved == Some(host)
}

/// Mutes or unmutes `host` in the profile, saved when `save` is set, and sets the unsaved mute of
/// each of the profile's open `tabs` on it.
pub fn set_site_muted<'a>(store: &store::Store, profile: Id, host: &str, muted: bool, save: bool, tabs: impl IntoIterator<Item = &'a mut Option<String>>) {
    if save {
        store.set_site_muted(profile, host, muted).ok();
    }
    for unsaved in tabs {
        *unsaved = (muted && !save).then(|| host.to_owned());
    }
}

/// The tabs among `keys` that show `host` in `profile`, on the private side or the regular one.
pub fn tabs_on_host(
    keys: impl IntoIterator<Item = TabKey>,
    private: bool,
    profile: Id,
    host: &str,
    profile_of: impl Fn(TabKey) -> Option<Id>,
    host_of: impl Fn(TabKey) -> Option<String>,
) -> Vec<TabKey> {
    keys.into_iter().filter(|k| k.private == private && profile_of(*k) == Some(profile) && host_of(*k).as_deref() == Some(host)).collect()
}

/// Ends a tab's unsaved mute once it shows a page of another host than the one muted.
pub fn keep_unsaved_mute(unsaved: &mut Option<String>, url: &str) {
    if unsaved.is_some() && *unsaved != mute_host(url) {
        *unsaved = None;
    }
}

/// The page a commit shows, from the address the load was allowed for and the one the engine
/// names. The engine's counts after an upgrade to https; it already names a load that waits.
pub fn committed(allowed: Option<Url>, named: Option<Url>) -> Option<Url> {
    match (allowed, named) {
        (Some(allowed), Some(named)) if allowed.host() != named.host() => Some(allowed),
        (allowed, named) => named.or(allowed),
    }
}

/// Whether the pausable lists, and the YouTube ad script, apply between the page `shown` and the
/// one that loads `next`: the lists while either wants them, the script as the next page wants it.
pub fn filtering(shown: Option<bool>, next: Option<bool>) -> (bool, bool) {
    (next == Some(true) || shown.or(next).unwrap_or(true), next.or(shown).unwrap_or(true))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_commit_shows_the_upgraded_address_but_not_one_that_still_waits() {
        use super::committed;
        use url::Url;
        let url = |u: &str| Url::parse(u).ok();
        assert_eq!(committed(url("http://shop.test/a"), url("https://shop.test/a")), url("https://shop.test/a"));
        assert_eq!(committed(url("https://shop.test/a"), url("https://next.test/")), url("https://shop.test/a"));
        assert_eq!(committed(None, url("https://shop.test/")), url("https://shop.test/"));
        assert_eq!(committed(url("https://shop.test/"), None), url("https://shop.test/"));
    }

    #[test]
    fn a_paused_site_never_takes_blocking_from_another_page() {
        use super::filtering;
        assert_eq!(filtering(None, None), (true, true));
        assert_eq!(filtering(Some(true), Some(false)), (true, false), "the page still shown keeps its lists");
        assert_eq!(filtering(Some(false), Some(true)), (true, true), "the next page has them from its first request");
        assert_eq!(filtering(None, Some(false)), (false, false));
        assert_eq!(filtering(Some(false), None), (false, false));
        assert_eq!(filtering(Some(true), None), (true, true));
    }

    use super::*;
    use store::Store;

    #[test]
    fn the_blocking_switches_cover_every_group_and_domain_set() {
        let store = store::Store::open_in_memory().unwrap();
        for (group, _) in shield::groups::SETTINGS {
            assert!(group_on(&store, group), "{group} starts on");
        }
        for (_, key, default) in SET_SWITCHES {
            assert_eq!(blocks(&store, key), default, "{key}");
        }
        store.set_setting("block_ads", "off").unwrap();
        assert!(!group_on(&store, "ads") && !group_on(&store, "cosmetic") && group_on(&store, "trackers"));
        store.set_setting(shield::groups::YOUTUBE_SETTING, "off").unwrap();
        assert!(!group_on(&store, shield::groups::YOUTUBE_GROUP));
    }

    #[test]
    fn missing_lists_are_said_once_in_one_sentence_and_only_where_their_switch_is_on() {
        let store = store::Store::open_in_memory().unwrap();
        let status = |groups: &[&str]| {
            let mut s = shield::update::Status::default();
            groups.iter().for_each(|group| s.settled(group, Err("refused".into())));
            s
        };
        let said = |groups: &[&str]| MissingLists::default().notice(&store, &status(groups));
        assert_eq!(said(&[]), None);
        assert_eq!(said(&["trackers"]), Some("Tarn could not prepare the tracker list. Trackers may load until this is fixed."));
        assert_eq!(said(&["ads", "cosmetic"]), said(&["ads"]), "one switch, one list to the user");
        assert!(said(&["ads", "malware"]).unwrap().starts_with("Tarn could not prepare some protection lists."));
        let mut once = MissingLists::default();
        assert_eq!(once.notice(&store, &status(&[])), None);
        assert!(once.notice(&store, &status(&["ads"])).is_some());
        assert_eq!(once.notice(&store, &status(&["ads", "trackers"])), None);
        store.set_setting("block_trackers", "off").unwrap();
        assert_eq!(said(&["trackers"]), None);
        assert_eq!(said(&["trackers", "ads"]), said(&["ads"]));
    }

    #[test]
    fn zoom_resets_even_when_lockdown_does_not_save_other_changes() {
        assert_eq!(zoom_to_save(1.0, ShieldLevel::Lockdown), Some(None));
        assert_eq!(zoom_to_save(1.1, ShieldLevel::Lockdown), None);
        assert_eq!(zoom_to_save(1.2, ShieldLevel::Strict), Some(Some(1.2)));
    }

    #[test]
    fn a_site_is_cleared_once_every_store_answered() {
        let sum = Rc::new(RefCell::new(Vec::new()));
        let seen = sum.clone();
        let part = summed(3, move |n| seen.borrow_mut().push(n));
        part(2);
        part(0);
        assert!(sum.borrow().is_empty(), "one store is still at it");
        part(1);
        part(5);
        assert_eq!(*sum.borrow(), [3]);
        let seen = sum.clone();
        summed(0, move |n| seen.borrow_mut().push(n));
        assert_eq!(*sum.borrow(), [3, 0], "no store to wait for");
        assert_eq!(cleared_notice("a.test", 3, None), "Cleared stored data for a.test.");
        assert_eq!(cleared_notice("a.test", 0, None), "a.test had no stored data.");
        assert_eq!(cleared_notice("a.test", 1, Some("Work")), "Cleared stored data for a.test in “Work”, not in spaces with other sign-ins.");
    }

    #[test]
    fn a_site_mute_reaches_the_profiles_tabs_on_its_host() {
        let key = |id, private| TabKey { id, private };
        let (a, b, c, d) = (key(1, false), key(2, false), key(3, true), key(4, false));
        let profile_of = |k: TabKey| Some(if k.id == 4 { 9 } else { 1 });
        let host_of = |k: TabKey| Some(if k.id == 2 { "b.test" } else { "a.test" }.to_owned());
        assert_eq!(tabs_on_host([a, b, c, d], false, 1, "a.test", profile_of, host_of), [a]);
        assert_eq!(tabs_on_host([a, b, c, d], true, 1, "a.test", profile_of, host_of), [c]);
    }

    #[test]
    fn an_unsaved_mute_ends_when_the_tab_leaves_its_host() {
        let mut unsaved = Some("a.test".to_owned());
        keep_unsaved_mute(&mut unsaved, "https://a.test/next");
        assert_eq!(unsaved.as_deref(), Some("a.test"));
        keep_unsaved_mute(&mut unsaved, "https://b.test/");
        assert_eq!(unsaved, None);
        unsaved = Some("a.test".into());
        keep_unsaved_mute(&mut unsaved, "about:blank");
        assert_eq!(unsaved, None);
    }

    fn sets() -> RefCell<Sets> {
        let set = |d: &str| DomainSet::from_bytes(&DomainSet::encode([d])).map(Arc::new);
        RefCell::new(Sets { malware: set("evil.example"), adult: set("adult.example"), popups: set("pop.example"), ..Sets::default() })
    }

    #[test]
    fn only_switched_on_sets_load_from_a_bundle() {
        use shield::bundle::VerifiedList;
        let list = |category: &str, data: Vec<u8>| VerifiedList { name: format!("{category}.x"), category: category.into(), kind: Kind::Set, count: 1, data };
        let set = DomainSet::encode(["evil.example"]);
        let bundle = VerifiedBundle {
            version: 1,
            created: String::new(),
            lists: vec![list("malware", set.clone()), list("adult", set), list("popups", b"not a set".to_vec())],
        };
        let malware = Sets::from_bundle(&bundle, &[Category::Malware]);
        assert!(malware.malware.as_ref().is_some_and(|s| s.contains("evil.example")) && malware.adult.is_none() && malware.popups.is_none());
        let all = Sets::from_bundle(&bundle, &[Category::Malware, Category::Adult, Category::Popups]);
        assert!(all.adult.is_some() && all.popups.is_none(), "a set that fails its checks is left out");
        let site = |u: &str| site(ShieldLevel::Standard, &SiteRules::default(), &RefCell::new(malware.clone()), &Url::parse(u).unwrap());
        let urls = ["https://ok.example/f.zip", "https://evil.example./page"].map(|u| Url::parse(u).ok());
        assert_eq!(engine::downloads::flagged_source(urls, |u| site(u.as_str())).map(|u| u.to_string()), Some("https://evil.example./page".to_owned()));
    }

    #[test]
    fn only_a_lockdown_mute_goes_unsaved() {
        assert!(saves_mute(true, ShieldLevel::Strict) && saves_mute(false, ShieldLevel::Lockdown));
        assert!(!saves_mute(true, ShieldLevel::Lockdown));
    }

    #[test]
    fn a_site_mute_is_saved_or_held_by_its_open_tabs_alone() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "uuid", false).unwrap().id;
        assert_eq!(mute_host("https://a.test/x").as_deref(), Some("a.test"));
        assert_eq!(mute_host("file:///a"), None);
        assert_eq!(mute_host("tarn://settings"), None, "only a web page has a site to mute");
        let mut tabs = [None, Some("old.test".to_owned())];
        set_site_muted(&store, profile, "a.test", true, true, &mut tabs);
        let saved = store.muted_sites(profile).unwrap();
        assert_eq!(saved, ["a.test"]);
        assert_eq!(tabs, [None, None], "a saved mute needs no tab to hold it");
        assert!(site_muted("a.test", &saved, None) && !site_muted("b.test", &saved, None));
        set_site_muted(&store, profile, "b.test", true, false, &mut tabs);
        assert_eq!(store.muted_sites(profile).unwrap(), ["a.test"], "a Lockdown mute is not saved");
        assert_eq!(tabs, [Some("b.test".to_owned()), Some("b.test".to_owned())]);
        assert!(site_muted("b.test", &saved, tabs[0].as_deref()));
        set_site_muted(&store, profile, "a.test", false, true, &mut tabs);
        assert!(store.muted_sites(profile).unwrap().is_empty());
        assert_eq!(tabs, [None, None]);
    }

    #[test]
    fn a_web_view_reads_the_choices_it_is_sent_and_nothing_else() {
        let rules = SiteRules::default();
        rules.paused.borrow_mut().insert("shop.test".into());
        rules.exceptions.borrow_mut().insert("evil.test".into());
        rules.popups.borrow_mut().extend([("https://a.test".to_owned(), PopupRule::Allow), ("https://b.test".to_owned(), PopupRule::Block)]);
        let read = SiteRules::default();
        read.set_from_json(&rules.to_json());
        assert_eq!(
            (&*read.paused.borrow(), &*read.exceptions.borrow(), &*read.popups.borrow()),
            (&*rules.paused.borrow(), &*rules.exceptions.borrow(), &*rules.popups.borrow())
        );
        read.set_from_json(&serde_json::json!({ "paused": "shop.test", "popups": { "https://a.test": "maybe" } }));
        assert!(read.paused.borrow().is_empty() && read.exceptions.borrow().is_empty() && read.popups.borrow().is_empty());
    }

    #[test]
    fn verdict_follows_sets_pause_popups_and_exceptions() {
        let rules = SiteRules::default();
        let sets = sets();
        let url = |u: &str| Url::parse(u).unwrap();
        let s = |u: &str| site(ShieldLevel::Strict, &rules, &sets, &url(u));
        assert_eq!(s("https://www.evil.example/x").blocked, Some(Category::Malware));
        assert_eq!(s("https://adult.example/").blocked, Some(Category::Adult));
        assert_eq!(s("https://pop.example/").blocked, Some(Category::Popups));
        assert_eq!(s("https://fine.example/").blocked, None);
        assert_eq!(s("about:blank").blocked, None);
        assert!(s("about:blank").filtered && s("https://fine.example/").filtered);
        rules.paused.borrow_mut().insert("fine.example".into());
        rules.exceptions.borrow_mut().insert("www.evil.example".into());
        rules.exceptions.borrow_mut().insert("adult.example".into());
        rules.popups.borrow_mut().insert("https://fine.example".into(), PopupRule::Block);
        assert!(!s("https://fine.example/").filtered);
        assert!(!s("https://fine.example./").filtered, "a trailing dot must not escape a pause");
        assert_eq!(s("https://fine.example./").popups, PopupRule::Block, "or a pop-up rule");
        assert_eq!(popup_origin(&url("https://fine.example.:8443/x")), "https://fine.example:8443");
        assert_eq!(s("https://www.evil.example./").blocked, None, "or an exception");
        assert_eq!(s("https://fine.example/").popups, PopupRule::Block);
        assert_eq!(s("http://fine.example/").popups, PopupRule::Default);
        assert_eq!(s("https://www.evil.example/").blocked, None);
        assert!(s("https://www.evil.example/").malware, "an exception still warns before a download");
        assert!(!s("https://adult.example/").malware && !s("about:blank").malware);
        assert_eq!(s("https://evil.example/").blocked, Some(Category::Malware));
        assert_eq!(s("https://adult.example/").blocked, Some(Category::Adult));
        assert_eq!(s("https://fine.example/").level, ShieldLevel::Strict);
    }

    #[test]
    fn sets_load_switched_on_categories_and_install_only_those_still_on() {
        use shield::bundle::VerifiedList;
        let list = |category: &str, data: Vec<u8>| VerifiedList { name: format!("{category}.set"), category: category.into(), kind: Kind::Set, count: 1, data };
        let bundle = VerifiedBundle {
            version: 1,
            created: String::new(),
            lists: vec![
                list("malware", DomainSet::encode(["evil.example"])),
                list("adult", DomainSet::encode(["adult.example"])),
                list("popups", vec![1, 2, 3]),
            ],
        };
        let loaded = Sets::from_bundle(&bundle, &[Category::Malware, Category::Popups]);
        assert!(loaded.malware.is_some() && loaded.adult.is_none(), "a category switched off is not loaded");
        assert!(loaded.popups.is_none(), "a set that fails its checks is left out");
        let mut sets = Sets { adult: Sets::from_bundle(&bundle, &[Category::Adult]).adult, ..Sets::default() };
        sets.install(loaded.clone(), &[Category::Malware, Category::Adult]);
        assert!(sets.malware.is_some() && sets.adult.is_some(), "a read without the adult set keeps the installed one");
        sets.install(loaded, &[Category::Adult]);
        assert!(sets.malware.is_none(), "a set read before its switch went off is dropped");
    }

    #[test]
    fn set_switches_default_malware_and_popups_on() {
        assert_eq!(set_categories(|_| None), [Category::Malware, Category::Popups]);
        let set = |k: &str| match k {
            "block_adult" => Some("on".to_owned()),
            "block_popups" => Some("off".to_owned()),
            _ => None,
        };
        assert_eq!(set_categories(set), [Category::Malware, Category::Adult]);
    }

    #[test]
    fn sets_from_an_older_bundle_never_replace_a_newer_bundles() {
        let set = |host: &str| DomainSet::from_bytes(&DomainSet::encode([host])).map(Arc::new);
        let from = |host: &str, version| Sets { malware: set(host), version: Some(version), ..Sets::default() };
        let keep = [Category::Malware];
        let mut live = Sets::default();
        live.install(from("new.test", 2), &keep);
        live.install(from("old.test", 1), &keep);
        assert_eq!(live.lookup("new.test", false), Some(Category::Malware), "an older read that runs late changes nothing");
        assert_eq!(live.lookup("old.test", false), None);
        let both = Sets { adult: set("adult.test"), ..from("new.test", 2) };
        live.install(both, &[Category::Malware, Category::Adult]);
        assert_eq!(live.lookup("adult.test", false), Some(Category::Adult), "the same bundle read again for a category switched on installs");
        live.install(from("old.test", 1), &[]);
        assert_eq!(live.lookup("new.test", false), None, "a switch turned off still drops the set");
        live.install(from("newer.test", 3), &keep);
        assert_eq!(live.lookup("newer.test", false), Some(Category::Malware));
    }

    #[test]
    fn queued_installs_apply_in_the_order_they_were_made_however_the_drains_run() {
        let set = |host: &str| DomainSet::from_bytes(&DomainSet::encode([host])).map(Arc::new);
        let from = |host: &str, version| Sets { malware: set(host), version: Some(version), ..Sets::default() };
        let queue = SetQueue::new();
        queue.push(Sets::default(), vec![]);
        queue.push(from("old.test", 1), vec![]);
        queue.push(Sets::default(), vec![Category::Malware]);
        queue.push(from("new.test", 2), vec![Category::Malware]);
        queue.push(from("old.test", 1), vec![Category::Malware]);
        let mut live = Sets::default();
        queue.drain_into(&mut live);
        queue.drain_into(&mut live);
        assert_eq!(live.lookup("new.test", false), Some(Category::Malware), "switched back on, the newer set stays");
        assert_eq!(live.lookup("old.test", false), None, "a late older read neither drops nor replaces it");
    }

    #[test]
    fn malware_wins_over_other_categories() {
        let set = || DomainSet::from_bytes(&DomainSet::encode(["both.example"])).map(Arc::new);
        let both = Sets { malware: set(), adult: set(), popups: set(), ..Sets::default() };
        assert_eq!(both.lookup("both.example", false), Some(Category::Malware));
        assert_eq!(both.lookup("both.example", true), Some(Category::Adult), "a malware exception must not lift the adult block");
        assert_eq!(Sets::default().lookup("both.example", false), None);
    }

    #[test]
    fn shield_copies_the_choices_at_the_time() {
        use engine::request_filter::{RequestAction, decide};
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "uuid", false).unwrap();
        let overrides: Overrides = Rc::default();
        overrides.borrow_mut().insert("strict.test".into(), ShieldLevel::Strict);
        let rules = SiteRules::default();
        rules.paused.borrow_mut().insert("paused.test".into());
        let matcher = Matcher::new(&["||ads.example^\n"], &[], &[]);
        let shield = shield(&profile, &overrides, &rules, &sets().borrow(), matcher);
        rules.paused.borrow_mut().clear();
        let url = |u: &str| Url::parse(u).unwrap();
        let ad = url("https://ads.example/a.js");
        assert_eq!(decide(&shield, &ad, "script", Some(&url("https://news.test/")), None, None, false), RequestAction::Cancel);
        assert_ne!(decide(&shield, &ad, "script", Some(&url("https://paused.test/")), None, None, false), RequestAction::Cancel, "a paused site is exempt");
        assert_eq!(
            decide(&shield, &url("https://www.evil.example/x.js"), "script", Some(&url("https://paused.test/")), None, None, false),
            RequestAction::Cancel
        );
        assert_eq!((shield.site_for)(&url("https://strict.test./")).level, ShieldLevel::Strict);
        assert_eq!((shield.site_for)(&url("https://other.test/")).level, ShieldLevel::Standard);
    }

    #[test]
    fn profile_shield_change_applies_to_effective_level() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        store.set_profile_shield_level(p.id, ShieldLevel::Strict).unwrap();
        let profile = store.profile(p.id).unwrap();
        let url = Url::parse("https://a.test/").unwrap();
        let overrides: Overrides = Rc::default();
        assert_eq!(effective_level(&profile, &overrides, Some(&url)), ShieldLevel::Strict);
        overrides.borrow_mut().insert("a.test".into(), ShieldLevel::Standard);
        assert_eq!(effective_level(&profile, &overrides, Some(&url)), ShieldLevel::Standard);
        let dotted = Url::parse("https://a.test./").unwrap();
        assert_eq!(effective_level(&profile, &overrides, Some(&dotted)), ShieldLevel::Standard);
    }

    #[test]
    fn web_engine_follows_lockdown_tab_and_default() {
        use WebEngine::{Chromium, WebKit};
        let store = Store::open_in_memory().unwrap();
        let mut profile = store.create_profile("P", "uuid", false).unwrap();
        let overrides: Overrides = Rc::default();
        overrides.borrow_mut().insert("locked.test".into(), ShieldLevel::Lockdown);
        let cases = [
            (None, WebKit, "https://a.test/", WebKit),
            (Some(Chromium), WebKit, "https://a.test/", Chromium),
            (None, Chromium, "https://a.test/", Chromium),
            (Some(WebKit), Chromium, "https://a.test/", WebKit),
            (None, Chromium, "about:blank", Chromium),
            (Some(Chromium), Chromium, "https://locked.test/", WebKit),
            (None, Chromium, "https://locked.test./x", WebKit),
        ];
        for (tab, default, url, expected) in cases {
            assert_eq!(web_engine(&profile, &overrides, tab, default, Url::parse(url).ok().as_ref()), expected, "{tab:?} {default:?} {url}");
        }
        profile.shield_level = ShieldLevel::Lockdown;
        assert_eq!(web_engine(&profile, &overrides, Some(Chromium), Chromium, Url::parse("https://a.test/").ok().as_ref()), WebKit);
    }
}

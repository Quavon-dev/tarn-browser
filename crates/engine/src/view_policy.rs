// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::nav_policy::{self, Decision, LevelAction, Site, Source};
use shield::ShieldLevel;
use url::Url;

pub const PROMPT_BURST: usize = 5;
pub const POPUP_BURST: usize = 3;
/// Downloads one tab may start per `BURST_WINDOW`; a popup is a tab of its own, and pages open
/// at most `POPUP_BURST` of them per window.
pub const DOWNLOAD_BURST: usize = 10;
pub const MAX_AUTH_ATTEMPTS: u32 = 3;
/// The notice once a server refused `MAX_AUTH_ATTEMPTS` sign-ins.
pub const SIGN_IN_STOPPED: &str = "Tarn stopped asking after three sign-in attempts. Reload the page to try again.";
pub const MAX_TITLE: usize = 1024;
pub const MAX_HOVERED_LINK: usize = 4096;
pub const BURST_WINDOW: Duration = Duration::from_secs(10);
pub const DEFAULT_LEVEL_KEY: &str = "*";
pub const MAX_PROMPTS: usize = 8;
pub const MIN_PAGE_ZOOM: f64 = 0.5;
pub const MAX_PAGE_ZOOM: f64 = 3.0;
/// The selection menu's assistant entries, with the command names the shell sets after them.
pub const ASK_SELECTION: &str = "Ask Assistant about Selection";
pub const ASSISTANT_COMMANDS: &str = "Ask Assistant to";
/// The most commands that menu lists.
pub const MAX_MENU_COMMANDS: usize = 32;
/// The page menu's entry that starts the element picker (`Event::ZapElement`).
pub const ZAP_ELEMENT: &str = "Zap Element\u{2026}";
/// The editable field's menu entry that opens the snippet list (`Event::InsertSnippet`).
pub const INSERT_SNIPPET: &str = "Insert Snippet\u{2026}";

/// The `assistantMenu` prop: the command names, at most `MAX_MENU_COMMANDS`; anything but a list
/// hides the entries.
pub fn menu_commands(value: &serde_json::Value) -> Option<Vec<String>> {
    let names = value.as_array()?.iter().filter_map(serde_json::Value::as_str).take(MAX_MENU_COMMANDS);
    Some(names.map(str::to_owned).collect())
}

/// The address the page reports under the pointer, as the shell shows it; `None` without one.
pub fn hovered_link(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.chars().take(MAX_HOVERED_LINK).collect())
}

/// The narrowest a docked inspector or the page beside it gets, in points.
const DOCK_MIN: f64 = 280.;

/// Splits a page frame `width` wide at `x` for docked DevTools: the page's `(x, width)` and, when
/// `docked`, DevTools' on the left or right, two fifths of the frame and never squeezing either
/// below `DOCK_MIN` while the frame holds both.
pub fn dock(x: f64, width: f64, docked: bool, left: bool) -> ((f64, f64), Option<(f64, f64)>) {
    if !docked {
        return ((x, width), None);
    }
    let tools = (width * 0.4).max(DOCK_MIN.min(width / 2.)).min((width - DOCK_MIN).max(width / 2.));
    let page = width - tools;
    if left { ((x + tools, page), Some((x, tools))) } else { ((x, page), Some((x + page, tools))) }
}

/// Where a DevTools window at `left` goes on its screen, which starts at `x` and is `width` wide: the
/// right side, or from there the left one, as `(x, width)`.
pub fn other_side(x: f64, width: f64, left: f64) -> (f64, f64) {
    let at = |to_left| dock(x, width, true, to_left).1.unwrap_or((x, width));
    let right = at(false);
    if (left - right.0).abs() < 1. { at(true) } else { right }
}

/// The longest side of a snapshot, in CSS pixels, so a page cannot ask for an unbounded bitmap.
pub const SNAPSHOT_MAX_SIDE: f64 = 16384.;

/// The most device pixels one snapshot holds, 256 MiB as RGBA, however long the page.
pub const SNAPSHOT_MAX_PIXELS: f64 = 64. * 1024. * 1024.;

/// `height` cut so `width` × `height` CSS pixels at `scale` device pixels each fit
/// `SNAPSHOT_MAX_PIXELS`; `None` when not one row does. A scale below 1 or not finite counts as 1.
pub fn snapshot_height(width: f64, height: f64, scale: f64) -> Option<f64> {
    let scale = if scale.is_finite() { scale.max(1.) } else { 1. };
    let rows = (SNAPSHOT_MAX_PIXELS / (width * scale * scale)).floor();
    (rows >= 1.).then(|| height.min(rows))
}

/// What `snapshot_rect` captures: a rectangle of the visible page in CSS pixels from its top-left
/// corner, or the whole document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SnapshotArea {
    Rect { x: f64, y: f64, width: f64, height: f64 },
    FullPage,
}

impl SnapshotArea {
    /// A rectangle with a finite, non-negative origin and sides of at least one pixel, cut to
    /// `SNAPSHOT_MAX_SIDE` and its height to `snapshot_height` at `scale`.
    pub fn rect(x: f64, y: f64, width: f64, height: f64, scale: f64) -> Option<Self> {
        let side = |v: f64| (v.is_finite() && v >= 1.).then(|| v.min(SNAPSHOT_MAX_SIDE));
        let origin = |v: f64| (v.is_finite() && v >= 0.).then_some(v.min(SNAPSHOT_MAX_SIDE));
        let width = side(width)?;
        Some(SnapshotArea::Rect { x: origin(x)?, y: origin(y)?, width, height: snapshot_height(width, side(height)?, scale)? })
    }

    /// The area as an engine drawing at `scale` takes it: a rectangle cut again by `rect`.
    pub fn at_scale(self, scale: f64) -> Option<Self> {
        match self {
            SnapshotArea::Rect { x, y, width, height } => SnapshotArea::rect(x, y, width, height, scale),
            SnapshotArea::FullPage => Some(self),
        }
    }
}

pub fn zoom_factor(factor: f64) -> f64 {
    if factor.is_finite() { factor.clamp(MIN_PAGE_ZOOM, MAX_PAGE_ZOOM) } else { 1.0 }
}

/// The first main-frame load of a view: a pop-up whose first load became a download has nothing to
/// show, while one its opener wrote a page into, or that went on to another address, has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FirstLoad {
    #[default]
    Waiting,
    Running,
    Over,
}

impl FirstLoad {
    /// A pop-up opened without an address, or with `about:blank`, has its document already.
    pub fn of_popup(url: Option<&Url>) -> Self {
        if url.is_none_or(|u| u.scheme() == "about") { FirstLoad::Over } else { FirstLoad::Waiting }
    }

    /// The state once a navigation that is no redirect hop starts.
    pub fn started(self, from_shell: bool) -> Self {
        match self {
            FirstLoad::Waiting => FirstLoad::Running,
            FirstLoad::Running if from_shell => FirstLoad::Running,
            FirstLoad::Running | FirstLoad::Over => FirstLoad::Over,
        }
    }
}

#[derive(Default)]
pub struct Burst(VecDeque<Instant>);

impl Burst {
    pub fn admit(&mut self, max: usize, now: Instant) -> bool {
        admit(&mut self.0, max, now)
    }
}

pub fn admit(recent: &mut VecDeque<Instant>, max: usize, now: Instant) -> bool {
    recent.retain(|t| now.duration_since(*t) < BURST_WINDOW);
    let ok = recent.len() < max;
    if ok {
        recent.push_back(now);
    }
    ok
}

/// What the user last did in a page that may still open one pop-up (AGENTS.md hard rule 7, "One
/// pop-up per click"). A key is kept to `POPUP_BURST` as well, since the engine does not say whether
/// it pressed a link or button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopupTurn {
    #[default]
    Spent,
    Click,
    Key,
}

impl PopupTurn {
    /// Enter or Space pressed where no field has the keyboard; the repeat of a held one opens nothing.
    pub fn of_key(repeat: bool) -> Self {
        if repeat { PopupTurn::Spent } else { PopupTurn::Key }
    }

    /// Whether a pop-up may open now, which uses the turn up. `burst_only` is for pages where one
    /// click is not told from the next, sites at Lockdown and an agent's tabs.
    pub fn admit(&mut self, burst_only: bool, recent: &mut VecDeque<Instant>, now: Instant) -> bool {
        match std::mem::take(self) {
            _ if burst_only => admit(recent, POPUP_BURST, now),
            PopupTurn::Spent => false,
            PopupTurn::Click => true,
            PopupTurn::Key => admit(recent, POPUP_BURST, now),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Levels {
    pub default: ShieldLevel,
    pub sites: HashMap<String, ShieldLevel>,
}

impl Levels {
    pub fn parse(value: &serde_json::Value, fallback: ShieldLevel) -> Self {
        let mut levels = Levels { default: fallback, sites: HashMap::new() };
        for (host, level) in value.as_object().into_iter().flatten() {
            let level = level.as_str().and_then(ShieldLevel::parse).unwrap_or(ShieldLevel::Lockdown);
            if host == DEFAULT_LEVEL_KEY {
                levels.default = level;
            } else {
                levels.sites.insert(host.trim_end_matches('.').to_ascii_lowercase(), level);
            }
        }
        levels
    }

    pub fn level(&self, url: &Url) -> ShieldLevel {
        url.host_str().map(|h| h.trim_end_matches('.')).and_then(|h| self.sites.get(h)).copied().unwrap_or(self.default)
    }

    pub fn site(&self, url: &Url) -> Site {
        Site::new(self.level(url))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow { javascript: bool },
    Blocked(&'static str),
    External,
    Upgrade(Url),
    Rebuild,
}

pub struct Navigation<'a> {
    pub url: &'a Url,
    /// Ad, tracker and cookie-banner rules apply to `url`'s site, which the user did not pause.
    pub site_filtered: bool,
    /// The view was built with those rules.
    pub filtered: bool,
    pub from_shell: bool,
    pub user_link: bool,
    pub user_step: bool,
    pub page: Option<&'a Url>,
    pub upgraded: bool,
    pub likely_subframe: bool,
    /// The shell vouches for a `file:` URL: its Open File load (`load_file`), or with `user_step`
    /// the user's Back, Forward or Reload onto a file this view opened that way.
    pub file_open: bool,
}

pub fn navigation(levels: &Levels, view: ShieldLevel, nav: &Navigation) -> Verdict {
    let url = nav.url;
    if nav.likely_subframe && matches!(url.scheme(), "data" | "about") {
        return Verdict::Allow { javascript: view.policy().javascript };
    }
    let source = if nav_policy::file_open(url, nav.file_open && (nav.from_shell || nav.user_step)) {
        Source::FileOpen
    } else if nav.from_shell {
        Source::Typed
    } else {
        Source::Link
    };
    match nav_policy::decide(url, source) {
        Decision::Allow => {}
        Decision::Prompt => return Verdict::External,
        Decision::Block => return Verdict::Blocked("nav_policy"),
    }
    let site = Site { filtered: nav.site_filtered, ..levels.site(url) };
    let page_level = nav.page.map_or(view, |p| levels.level(p));
    let user_started = nav.from_shell || nav.user_step;
    if nav_policy::into_private_network(url, nav.page, user_started, page_level.policy().block_private_network) {
        return Verdict::Blocked("local_network");
    }
    if url.scheme() == "http" && site.level.policy().https_only {
        return match https(url) {
            Some(upgraded) if !nav.upgraded && (user_started || nav.user_link) => Verdict::Upgrade(upgraded),
            _ => Verdict::Blocked("https_only"),
        };
    }
    let view_javascript = view.policy().javascript;
    match nav_policy::level_action(site, view, nav.filtered, nav.from_shell, url) {
        LevelAction::Rebuild => Verdict::Rebuild,
        LevelAction::BlockInsecure => Verdict::Blocked("https_only"),
        LevelAction::Continue { .. } if nav.user_link && needs_stricter_view(levels, view, url) => Verdict::Rebuild,
        LevelAction::Continue { .. } => Verdict::Allow { javascript: view_javascript && site.level.policy().javascript },
    }
}

pub fn needs_stricter_view(levels: &Levels, view: ShieldLevel, url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && view.policy().javascript && !levels.level(url).policy().javascript
}

pub fn javascript_restored(levels: &Levels, view: ShieldLevel, url: &Url, enabled: bool) -> bool {
    matches!(url.scheme(), "http" | "https") && !enabled && view.policy().javascript && levels.level(url).policy().javascript
}

pub fn popup(levels: &Levels, view: ShieldLevel, url: &Url, page: Option<&Url>) -> Verdict {
    match nav_policy::decide(url, Source::Popup) {
        Decision::Allow => {}
        Decision::Prompt => return Verdict::External,
        Decision::Block => return Verdict::Blocked("nav_policy"),
    }
    let page_level = page.map_or(view, |p| levels.level(p));
    if nav_policy::into_private_network(url, page, false, page_level.policy().block_private_network) {
        return Verdict::Blocked("shield");
    }
    Verdict::Allow { javascript: view.policy().javascript }
}

pub fn https(url: &Url) -> Option<Url> {
    let mut upgraded = url.clone();
    let port = upgraded.port();
    upgraded.set_scheme("https").ok()?;
    if port == Some(443) {
        upgraded.set_port(None).ok()?;
    }
    Some(upgraded)
}

/// Whether `host` is the domain `record` or below it.
pub fn site_matches(host: &str, record: &str) -> bool {
    let record = record.to_ascii_lowercase();
    !record.is_empty() && (host == record || host.ends_with(&format!(".{record}")))
}

pub fn origin(url: &Url) -> Option<String> {
    let origin = url.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

pub fn without_credentials(url: &str) -> String {
    let Ok(mut parsed) = Url::parse(url) else { return String::new() };
    if parsed.set_username("").is_err() || parsed.set_password(None).is_err() {
        return String::new();
    }
    parsed.to_string()
}

pub fn same_origin(challenge: &Url, page: Option<&Url>) -> bool {
    page.and_then(origin).is_some_and(|p| origin(challenge).is_some_and(|c| c == p))
}

/// Sign-in requests are shown only for the page's own origin and only for a few failed tries.
/// The HTTPS origin a TLS client certificate request names by host and port; an IPv6 host comes
/// bare or bracketed.
pub fn tls_challenge(host: &str, port: i32) -> Option<Url> {
    let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_owned() };
    Url::parse(&format!("https://{host}:{port}")).ok()
}

pub fn may_ask_credentials(challenge: &Url, page: Option<&Url>, failures: u32) -> bool {
    failures < MAX_AUTH_ATTEMPTS && same_origin(challenge, page)
}

pub fn title(raw: &str) -> String {
    match raw.char_indices().nth(MAX_TITLE) {
        Some((end, _)) => raw[..end].to_owned(),
        None => raw.to_owned(),
    }
}

/// Entries kept on each side of a saved back list.
pub const MAX_SAVED_HISTORY: usize = 50;

/// One page of a tab's back or forward list, read from the engine when the user asks to see the
/// list and never kept: its address and its title as the engine holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryItem {
    pub url: Url,
    pub title: String,
}

/// A tab's back and forward lists, saved for an engine that cannot restore its own (Chromium):
/// `back` oldest first, `forward` nearest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedHistory {
    pub back: Vec<Url>,
    pub current: Url,
    pub forward: Vec<Url>,
}

impl SavedHistory {
    /// Only web pages are kept, the nearest `MAX_SAVED_HISTORY` on each side.
    pub fn new(back: Vec<Url>, current: Url, forward: Vec<Url>) -> Option<Self> {
        let web = |u: &Url| nav_policy::decide(u, Source::Sync) == Decision::Allow && u.as_str() != "about:blank";
        if !web(&current) {
            return None;
        }
        let mut back: Vec<Url> = back.into_iter().filter(web).collect();
        back.drain(..back.len().saturating_sub(MAX_SAVED_HISTORY));
        let forward = forward.into_iter().filter(web).take(MAX_SAVED_HISTORY).collect();
        Some(SavedHistory { back, current, forward })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let list = |urls: &[Url]| urls.iter().map(|u| u.to_string()).collect::<Vec<_>>();
        serde_json::json!({ "tarn-history": 1, "back": list(&self.back), "current": self.current.as_str(), "forward": list(&self.forward) })
            .to_string()
            .into_bytes()
    }

    /// Reads what `to_bytes` wrote; anything else, or a list that is not web pages, is refused.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        if value.get("tarn-history")?.as_u64()? != 1 {
            return None;
        }
        let list = |key: &str| -> Option<Vec<Url>> { value.get(key)?.as_array()?.iter().map(|u| Url::parse(u.as_str()?).ok()).collect() };
        SavedHistory::new(list("back")?, Url::parse(value.get("current")?.as_str()?).ok()?, list("forward")?)
    }
}

/// The back and forward lists of a restored tab past the engine's own, which cannot take them:
/// `back` oldest first, `forward` nearest first. A step loads its page in place of the current one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoredHistory {
    pub back: Vec<Url>,
    pub forward: Vec<Url>,
}

impl RestoredHistory {
    /// The page a step back (`true`) or forward would load.
    pub fn next(&self, back: bool) -> Option<&Url> {
        if back { self.back.last() } else { self.forward.first() }
    }

    /// A step to `next(back)` committed, leaving `left`, which joins the other side.
    pub fn stepped(&mut self, back: bool, left: Url) {
        if back {
            self.back.pop();
            self.forward.insert(0, left);
        } else if !self.forward.is_empty() {
            self.forward.remove(0);
            self.back.push(left);
        }
    }

    /// A new page ends the forward list, as it ends the engine's own.
    pub fn new_page(&mut self) {
        self.forward.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docked_devtools_takes_two_fifths_on_its_side_and_leaves_both_usable() {
        assert_eq!(dock(10., 1000., false, false), ((10., 1000.), None));
        assert_eq!(dock(0., 1000., true, false), ((0., 600.), Some((600., 400.))));
        assert_eq!(dock(0., 1000., true, true), ((400., 600.), Some((0., 400.))));
        assert_eq!(dock(0., 600., true, false), ((0., 320.), Some((320., 280.))));
        assert_eq!(dock(0., 400., true, false), ((0., 200.), Some((200., 200.))));
    }

    #[test]
    fn a_devtools_window_goes_right_first_and_then_changes_sides() {
        assert_eq!(other_side(100., 1000., 120.), (700., 400.));
        assert_eq!(other_side(100., 1000., 700.), (100., 400.));
        assert_eq!(other_side(100., 1000., 100.), (700., 400.));
    }

    #[test]
    fn the_assistant_menu_prop_takes_names_only_from_a_list() {
        use serde_json::json;
        assert_eq!(menu_commands(&serde_json::Value::Null), None);
        assert_eq!(menu_commands(&json!(["Explain", 3, "Fix Spelling"])), Some(vec!["Explain".to_owned(), "Fix Spelling".to_owned()]));
        assert_eq!(menu_commands(&json!(vec!["x"; 40])).map(|m| m.len()), Some(MAX_MENU_COMMANDS));
    }

    #[test]
    fn a_snapshot_holds_at_most_its_pixel_budget_at_the_engines_scale() {
        let rect = |height: f64, scale: f64| SnapshotArea::rect(0., 0., 16384., height, scale);
        assert_eq!(rect(16384., 1.), Some(SnapshotArea::Rect { x: 0., y: 0., width: 16384., height: 4096. }));
        assert_eq!(rect(16384., 2.), Some(SnapshotArea::Rect { x: 0., y: 0., width: 16384., height: 1024. }));
        assert_eq!(rect(300., 2.), Some(SnapshotArea::Rect { x: 0., y: 0., width: 16384., height: 300. }));
        assert_eq!(rect(300., f64::NAN), rect(300., 1.), "an unknown scale counts as 1");
        assert_eq!(SnapshotArea::rect(0., 0., 16384., 10., 1e6), None, "not one row fits");
        assert_eq!(rect(16384., 1.).and_then(|a| a.at_scale(4.)), Some(SnapshotArea::Rect { x: 0., y: 0., width: 16384., height: 256. }));
        assert_eq!(SnapshotArea::FullPage.at_scale(3.), Some(SnapshotArea::FullPage));
    }

    #[test]
    fn a_restored_history_steps_both_ways_and_a_new_page_ends_its_forward_list() {
        let u = |s: &str| Url::parse(&format!("https://{s}.test/")).unwrap();
        let mut h = RestoredHistory { back: vec![u("a")], forward: vec![u("c")] };
        assert_eq!(h.next(true), Some(&u("a")));
        h.stepped(true, u("b"));
        assert_eq!(h, RestoredHistory { back: vec![], forward: vec![u("b"), u("c")] });
        assert_eq!((h.next(true), h.next(false)), (None, Some(&u("b"))));
        h.stepped(false, u("a"));
        assert_eq!(h, RestoredHistory { back: vec![u("a")], forward: vec![u("c")] });
        h.new_page();
        assert_eq!(h, RestoredHistory { back: vec![u("a")], forward: vec![] });
        h.stepped(false, u("x"));
        assert_eq!(h.back, [u("a")], "no forward entry, nothing moves");
    }

    #[test]
    fn a_saved_history_keeps_web_pages_and_reads_back_what_it_wrote() {
        let u = |s: &str| Url::parse(s).unwrap();
        let saved = SavedHistory::new(
            vec![u("https://a.test/"), u("file:///c:/x"), u("about:blank")],
            u("https://b.test/"),
            vec![u("https://c.test/"), u("javascript:alert(1)")],
        )
        .unwrap();
        assert_eq!(saved.back, [u("https://a.test/")]);
        assert_eq!(saved.forward, [u("https://c.test/")]);
        assert_eq!(SavedHistory::from_bytes(&saved.to_bytes()), Some(saved));
        assert_eq!(SavedHistory::new(Vec::new(), u("about:blank"), Vec::new()), None);
        assert_eq!(SavedHistory::from_bytes(b"bplist00"), None, "WebKit's own state is not ours");
        assert_eq!(
            SavedHistory::from_bytes(br#"{"tarn-history":1,"back":["file:///etc/passwd"],"current":"https://a.test/","forward":[]}"#).map(|s| s.back.len()),
            Some(0)
        );
        let long: Vec<Url> = (0..80).map(|i| u(&format!("https://a.test/{i}"))).collect();
        let kept = SavedHistory::new(long.clone(), u("https://b.test/"), long).unwrap();
        assert_eq!((kept.back.len(), kept.back[0].path(), kept.forward.len(), kept.forward[0].path()), (MAX_SAVED_HISTORY, "/30", MAX_SAVED_HISTORY, "/0"));
    }

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn nav(url: &Url) -> Navigation<'_> {
        Navigation {
            url,
            site_filtered: true,
            filtered: true,
            from_shell: false,
            user_link: false,
            user_step: false,
            page: None,
            upgraded: false,
            likely_subframe: false,
            file_open: false,
        }
    }

    fn levels(default: ShieldLevel) -> Levels {
        Levels { default, sites: HashMap::new() }
    }

    #[test]
    fn https_only_upgrades_user_loads_on_any_port_and_blocks_the_rest() {
        let strict = levels(ShieldLevel::Strict);
        let local = u("http://localhost:8765/insecure");
        let typed = Navigation { from_shell: true, ..nav(&local) };
        assert_eq!(navigation(&strict, ShieldLevel::Strict, &typed), Verdict::Upgrade(u("https://localhost:8765/insecure")));
        let public = u("http://example.com/");
        let clicked = Navigation { user_link: true, page: Some(&public), ..nav(&public) };
        assert_eq!(navigation(&strict, ShieldLevel::Strict, &clicked), Verdict::Upgrade(u("https://example.com/")));
        assert_eq!(navigation(&strict, ShieldLevel::Strict, &nav(&public)), Verdict::Blocked("https_only"), "scripted");
        let again = Navigation { upgraded: true, ..typed };
        assert_eq!(navigation(&strict, ShieldLevel::Strict, &again), Verdict::Blocked("https_only"), "no upgrade loop");
        let standard = levels(ShieldLevel::Standard);
        assert_eq!(navigation(&standard, ShieldLevel::Standard, &typed), Verdict::Allow { javascript: true });
    }

    #[test]
    fn a_public_page_cannot_reach_the_local_network() {
        let any = levels(ShieldLevel::Standard);
        let page = u("https://public.test/");
        let target = u("http://192.168.1.1/");
        assert_eq!(navigation(&any, ShieldLevel::Standard, &Navigation { page: Some(&page), ..nav(&target) }), Verdict::Blocked("local_network"));
        let typed = Navigation { from_shell: true, page: Some(&page), ..nav(&target) };
        assert_eq!(navigation(&any, ShieldLevel::Standard, &typed), Verdict::Allow { javascript: true });
        let clicked = Navigation { user_link: true, page: Some(&page), ..nav(&target) };
        assert_eq!(navigation(&any, ShieldLevel::Standard, &clicked), Verdict::Blocked("local_network"), "a page can fake a click");
        let back = Navigation { user_step: true, page: Some(&page), ..nav(&target) };
        assert_eq!(navigation(&any, ShieldLevel::Standard, &back), Verdict::Allow { javascript: true }, "the user's history step");
    }

    #[test]
    fn schemes_follow_nav_policy() {
        let any = levels(ShieldLevel::Standard);
        let page = u("https://public.test/");
        let data = u("data:text/html,x");
        assert_eq!(navigation(&any, ShieldLevel::Standard, &Navigation { page: Some(&page), user_link: true, ..nav(&data) }), Verdict::Blocked("nav_policy"));
        assert_eq!(navigation(&any, ShieldLevel::Standard, &Navigation { likely_subframe: true, ..nav(&data) }), Verdict::Allow { javascript: true });
        assert_eq!(navigation(&any, ShieldLevel::Standard, &nav(&u("mailto:a@example.com"))), Verdict::External);
        assert_eq!(navigation(&any, ShieldLevel::Standard, &nav(&u("file:///etc/passwd"))), Verdict::Blocked("nav_policy"));
        let file = u("file:///Users/u/page.html");
        assert_eq!(navigation(&any, ShieldLevel::Standard, &Navigation { from_shell: true, ..nav(&file) }), Verdict::Blocked("nav_policy"), "a typed file URL");
        assert_eq!(
            navigation(&any, ShieldLevel::Standard, &Navigation { file_open: true, ..nav(&file) }),
            Verdict::Blocked("nav_policy"),
            "only the shell's load"
        );
        assert_eq!(
            navigation(&any, ShieldLevel::Standard, &Navigation { from_shell: true, file_open: true, ..nav(&file) }),
            Verdict::Allow { javascript: true }
        );
        assert_eq!(
            navigation(&any, ShieldLevel::Standard, &Navigation { user_step: true, ..nav(&file) }),
            Verdict::Blocked("nav_policy"),
            "a file this view did not open"
        );
        assert_eq!(
            navigation(&any, ShieldLevel::Standard, &Navigation { user_step: true, file_open: true, ..nav(&file) }),
            Verdict::Allow { javascript: true },
            "Reload"
        );
        let public = u("https://public.test/");
        assert_eq!(popup(&any, ShieldLevel::Standard, &u("https://a.test/"), Some(&public)), Verdict::Allow { javascript: true });
        assert_eq!(popup(&any, ShieldLevel::Standard, &u("javascript:1"), Some(&public)), Verdict::Blocked("nav_policy"));
        assert_eq!(
            popup(&any, ShieldLevel::Standard, &u("http://192.168.1.1/"), Some(&public)),
            Verdict::Blocked("shield"),
            "a popup is never the user's own load"
        );
        let local = u("http://localhost:3000/");
        assert_eq!(popup(&any, ShieldLevel::Standard, &u("http://192.168.1.1/"), Some(&local)), Verdict::Allow { javascript: true });
    }

    #[test]
    fn pausing_a_site_rebuilds_only_the_shells_loads() {
        let any = levels(ShieldLevel::Standard);
        let site = u("https://paused.test/");
        let typed = Navigation { from_shell: true, site_filtered: false, ..nav(&site) };
        assert_eq!(navigation(&any, ShieldLevel::Standard, &typed), Verdict::Rebuild);
        let built = Navigation { filtered: false, ..typed };
        assert_eq!(navigation(&any, ShieldLevel::Standard, &built), Verdict::Allow { javascript: true });
        let link = Navigation { user_link: true, filtered: false, ..nav(&site) };
        assert_eq!(navigation(&any, ShieldLevel::Standard, &link), Verdict::Allow { javascript: true }, "a page's link keeps the view it has");
    }

    #[test]
    fn site_levels_rebuild_shell_loads_and_set_javascript_for_links() {
        let value = serde_json::json!({ "*": "standard", "locked.test": "lockdown", "bad": 3 });
        let levels = Levels::parse(&value, ShieldLevel::Strict);
        assert_eq!(levels.default, ShieldLevel::Standard);
        assert_eq!(levels.level(&u("https://bad/")), ShieldLevel::Lockdown, "an unknown level fails closed");
        assert_eq!(
            Levels::parse(&serde_json::json!({ "a.test": "strict" }), ShieldLevel::Lockdown).level(&u("https://b.test/")),
            ShieldLevel::Lockdown,
            "without \"*\" the view's level is the default"
        );
        let locked = u("https://locked.test./");
        assert_eq!(levels.level(&locked), ShieldLevel::Lockdown);
        let typed = Navigation { from_shell: true, ..nav(&locked) };
        assert_eq!(navigation(&levels, ShieldLevel::Standard, &typed), Verdict::Rebuild);
        let clicked = Navigation { user_link: true, ..nav(&locked) };
        assert_eq!(navigation(&levels, ShieldLevel::Standard, &clicked), Verdict::Rebuild, "a clicked link into Lockdown gets a Lockdown view");
        assert_eq!(
            navigation(&levels, ShieldLevel::Standard, &nav(&locked)),
            Verdict::Allow { javascript: false },
            "a script's navigation turns JavaScript off first"
        );
        assert!(needs_stricter_view(&levels, ShieldLevel::Standard, &locked));
        assert!(!needs_stricter_view(&levels, ShieldLevel::Lockdown, &locked));
        assert!(!needs_stricter_view(&levels, ShieldLevel::Standard, &u("https://open.test/")));
        assert!(!needs_stricter_view(&levels, ShieldLevel::Standard, &u("blob:https://locked.test/1")), "no host to judge");
        assert!(javascript_restored(&levels, ShieldLevel::Standard, &u("https://open.test/"), false));
        assert!(!javascript_restored(&levels, ShieldLevel::Standard, &u("https://open.test/"), true));
        assert!(!javascript_restored(&levels, ShieldLevel::Standard, &locked, false));
    }

    #[test]
    fn zoom_stays_in_range() {
        assert_eq!(zoom_factor(1.25), 1.25);
        assert_eq!(zoom_factor(9.0), MAX_PAGE_ZOOM);
        assert_eq!(zoom_factor(0.1), MIN_PAGE_ZOOM);
        assert_eq!(zoom_factor(f64::NAN), 1.0);
    }

    #[test]
    fn bursts_admit_a_few_per_window() {
        let mut burst = Burst::default();
        let t = Instant::now();
        assert!((0..3).all(|_| burst.admit(3, t)));
        assert!(!burst.admit(3, t));
        assert!(burst.admit(3, t + BURST_WINDOW));
    }

    #[test]
    fn a_click_opens_one_pop_up_and_lockdown_keeps_the_limit() {
        let (mut recent, t) = (VecDeque::new(), Instant::now());
        for _ in 0..5 {
            let mut turn = PopupTurn::Click;
            assert!(turn.admit(false, &mut recent, t));
            assert!(!turn.admit(false, &mut recent, t), "a second one from the same click");
        }
        assert!((0..5).all(|_| !PopupTurn::of_key(true).admit(false, &mut recent, t)), "a held key");
        let keys = (0..5).filter(|_| PopupTurn::of_key(false).admit(false, &mut recent, t)).count();
        assert_eq!(keys, POPUP_BURST, "several presses");
        assert!(!PopupTurn::Click.admit(true, &mut recent, t), "Lockdown counts them all");
        assert!(PopupTurn::Spent.admit(true, &mut recent, t + BURST_WINDOW));
    }

    #[test]
    fn only_a_popups_own_first_load_can_leave_it_empty() {
        let waiting = FirstLoad::of_popup(Some(&u("https://a.test/file.zip")));
        assert_eq!(waiting.started(false), FirstLoad::Running);
        assert_eq!(waiting.started(false).started(true), FirstLoad::Running, "the shell loads it again in a stricter view");
        assert_eq!(waiting.started(false).started(false), FirstLoad::Over, "a link in what the opener wrote");
        for blank in [None, Some(&u("about:blank"))] {
            assert_eq!(FirstLoad::of_popup(blank).started(false), FirstLoad::Over);
        }
    }

    #[test]
    fn credentials_are_asked_only_by_the_page_origin() {
        let page = u("https://a.test/x");
        assert!(same_origin(&u("https://a.test/login"), Some(&page)));
        assert!(!same_origin(&u("https://a.test:8443/"), Some(&page)));
        assert!(!same_origin(&u("https://b.test/"), Some(&page)));
        assert!(!same_origin(&u("https://a.test/"), None));
        assert!(may_ask_credentials(&u("https://a.test:443/"), Some(&page), MAX_AUTH_ATTEMPTS - 1));
        assert!(!may_ask_credentials(&u("https://a.test/"), Some(&page), MAX_AUTH_ATTEMPTS));
        assert!(!may_ask_credentials(&u("http://a.test/"), Some(&page), 0), "the challenge's own scheme counts");
        assert!(!may_ask_credentials(&u("https://ads.test/"), Some(&page), 0));
        assert_eq!(title(&"x".repeat(5000)).len(), MAX_TITLE);
        assert_eq!(without_credentials("https://u:p@a.test/f?x"), "https://a.test/f?x");
        assert_eq!(without_credentials("not a url"), "");
    }

    #[test]
    fn a_certificate_request_names_an_https_origin() {
        let origin = |host, port| tls_challenge(host, port).as_ref().and_then(crate::view_policy::origin);
        assert_eq!(origin("a.test", 443).as_deref(), Some("https://a.test"));
        assert_eq!(origin("a.test", 8443).as_deref(), Some("https://a.test:8443"));
        assert_eq!(origin("::1", 443).as_deref(), Some("https://[::1]"));
        assert_eq!(origin("[::1]", 8443).as_deref(), Some("https://[::1]:8443"));
        assert!(may_ask_credentials(&tls_challenge("a.test", 443).unwrap(), Some(&u("https://a.test/x")), 0));
        assert!(tls_challenge("a test", 443).is_none());
    }

    #[test]
    fn a_hovered_link_is_cut_and_none_when_empty() {
        assert_eq!(hovered_link(""), None);
        assert_eq!(hovered_link("https://a.test/").as_deref(), Some("https://a.test/"));
        assert_eq!(hovered_link(&"ü".repeat(MAX_HOVERED_LINK + 1)).unwrap().chars().count(), MAX_HOVERED_LINK);
    }
}

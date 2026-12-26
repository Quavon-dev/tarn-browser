// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A tab's back and forward lists as a long press on Back or Forward shows them: read from the
//! web view when the user asks, shown once and never stored, in a private space too.

use std::time::{Duration, Instant};

use engine::view_policy::HistoryItem;
use serde_json::{Value, json};
use url::Url;

const SAME_DOCUMENT_VISIT_INTERVAL: Duration = Duration::from_secs(2);
const MAX_SAME_DOCUMENT_URL: usize = 2048;

/// Whether two addresses differ in more than their fragment.
pub fn moved(from: &str, to: &Url) -> bool {
    let bare = |mut url: Url| {
        url.set_fragment(None);
        url
    };
    Url::parse(from).ok().map(bare).as_ref() != Some(&bare(to.clone()))
}

/// Whether two addresses are of one site: the same scheme, host and port.
pub fn same_site(a: &Url, b: &Url) -> bool {
    (a.scheme(), a.host(), a.port_or_known_default()) == (b.scheme(), b.host(), b.port_or_known_default())
}

/// Whether the page at `shown`, the address last committed, is what a tab at `address` names, so
/// the user may use it. A window a page opened empty has neither.
pub fn in_place(shown: Option<&Url>, address: &str) -> bool {
    match (shown, Url::parse(address).ok()) {
        (Some(shown), Some(address)) => same_site(shown, &address),
        (_, address) => address.is_none(),
    }
}

/// The web address a tab waits for while its page still shows another one. A reload is meant for it,
/// but an engine reloads the page it shows.
pub fn awaited(shown: Option<&Url>, address: &str) -> Option<Url> {
    let address = Url::parse(address).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    shown.is_some_and(|shown| *shown != address).then_some(address)
}

/// Whether a title the page at `shown` gives itself names the tab at `address`. While the tab is
/// `leaving` for another address, the page it leaves may still change its own title.
pub fn names_tab(shown: Option<&Url>, leaving: bool, address: &str) -> bool {
    !leaving || shown.is_none_or(|shown| !moved(address, shown))
}

/// The title of a tab at `was` whose page at `now` calls itself `title`; `None` keeps the one it
/// has. Another page never keeps the title of the one before.
pub fn committed_title<'a>(was: &str, now: &Url, title: &'a str) -> Option<&'a str> {
    (!title.is_empty() || moved(was, now)).then_some(title)
}

/// Which addresses a tab's page gives itself without loading (`pushState`) count as visits. Pages
/// rewrite their address constantly (maps, anchors, search as you type): fragment changes, very
/// long addresses and more than one visit per tab and interval do not.
#[derive(Default, Clone)]
pub struct SameDocument(Option<Instant>);

impl SameDocument {
    pub fn visit(&mut self, from: &str, to: &Url, now: Instant) -> bool {
        let due = self.0.is_none_or(|at| now.saturating_duration_since(at) >= SAME_DOCUMENT_VISIT_INTERVAL);
        let visit = due && to.as_str().len() <= MAX_SAME_DOCUMENT_URL && moved(from, to);
        if visit {
            self.0 = Some(now);
        }
        visit
    }
}

/// The most pages a list shows, nearest first.
pub const MAX_SHOWN: usize = 15;
/// How long a desktop button is held before it lists its history instead of stepping.
pub const HOLD: Duration = Duration::from_millis(500);
/// The NSH command that asks a web view for a list, `{back}`, answered by `LIST`.
pub const READ: &str = "readHistory";
/// The NSH event with a list, `{back, entries: [{url, title}]}`, nearest page first.
pub const LIST: &str = "historyList";
/// The NSH command that goes to an entry, `{offset, url}`; the view goes only while the entry
/// `offset` away still holds `url`.
pub const GO: &str = "goToHistory";
pub const BACK_COMMAND: &str = "Show Back History";
pub const FORWARD_COMMAND: &str = "Show Forward History";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Entries from the current page: -1 is the page Back opens, 1 the one Forward opens.
    pub offset: i32,
    pub url: Url,
    pub title: String,
    pub host: String,
}

impl Entry {
    /// One line for a menu that has room for nothing else: the title, and the host after it
    /// where the title is not the host already.
    pub fn menu_title(&self) -> String {
        if self.title == self.host { self.title.clone() } else { format!("{} \u{2014} {}", self.title, self.host) }
    }

    pub fn accessibility_label(&self) -> String {
        if self.title == self.host { self.title.clone() } else { format!("{}, {}", self.title, self.host) }
    }

    /// The `GO` command's arguments.
    pub fn go_args(&self) -> Value {
        json!({ "offset": self.offset, "url": self.url.as_str() })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub back: Vec<Entry>,
    pub forward: Vec<Entry>,
}

impl List {
    pub fn new(back: &[HistoryItem], forward: &[HistoryItem]) -> Self {
        List { back: entries(back, true), forward: entries(forward, false) }
    }

    pub fn one(items: &[HistoryItem], back: bool) -> Self {
        if back { List::new(items, &[]) } else { List::new(&[], items) }
    }

    pub fn is_empty(&self) -> bool {
        self.back.is_empty() && self.forward.is_empty()
    }

    /// Each non-empty side with its heading, Back first.
    pub fn sections(&self) -> Vec<(&'static str, &[Entry])> {
        [("Back", self.back.as_slice()), ("Forward", self.forward.as_slice())].into_iter().filter(|(_, e)| !e.is_empty()).collect()
    }
}

/// A side of the list, nearest first, as the shells show it: at most `MAX_SHOWN` pages, each with
/// its offset, a bounded title (its host where it has none) and its host.
pub fn entries(items: &[HistoryItem], back: bool) -> Vec<Entry> {
    let sign = if back { -1 } else { 1 };
    items
        .iter()
        .take(MAX_SHOWN)
        .zip(1..)
        .map(|(item, n)| {
            let host = crate::command::address(&item.url).0;
            let title = crate::text::bounded_title(&item.title);
            Entry { offset: sign * n, url: item.url.clone(), title: if title.is_empty() { host.clone() } else { title }, host }
        })
        .collect()
}

pub fn heading(back: bool) -> &'static str {
    if back { "Back History" } else { "Forward History" }
}

/// The `LIST` event a component sends for `items`, at most `MAX_SHOWN` of them.
pub fn event(back: bool, items: &[HistoryItem]) -> Value {
    let entries: Vec<Value> = items.iter().take(MAX_SHOWN).map(|i| json!({ "url": i.url.as_str(), "title": i.title })).collect();
    json!({ "back": back, "entries": entries })
}

/// A `LIST` event's side and pages; an entry without a valid address ends the list, so every
/// page keeps its distance from the current one.
pub fn parse(data: &Value) -> Option<(bool, Vec<HistoryItem>)> {
    let back = data.get("back")?.as_bool()?;
    let items = data
        .get("entries")?
        .as_array()?
        .iter()
        .take(MAX_SHOWN)
        .map_while(|e| {
            let url = Url::parse(e.get("url")?.as_str()?).ok()?;
            Some(HistoryItem { url, title: e.get("title").and_then(Value::as_str).unwrap_or_default().to_owned() })
        })
        .collect();
    Some((back, items))
}

/// The `READ` command's side.
pub fn read_args(data: &Value) -> Option<bool> {
    data.get("back")?.as_bool()
}

/// A `GO` command's offset and address: a step of at least one entry and at most `MAX_SHOWN`.
pub fn go_args(data: &Value) -> Option<(i32, Url)> {
    let offset = i32::try_from(data.get("offset")?.as_i64()?).ok().filter(|o| *o != 0 && o.unsigned_abs() as usize <= MAX_SHOWN)?;
    Some((offset, Url::parse(data.get("url")?.as_str()?).ok()?))
}

/// Whether the entry a list showed as `shown` still holds it as `current`, compared as parsed
/// addresses, as every engine compares them.
pub fn still_shown(shown: &str, current: &str) -> bool {
    matches!((Url::parse(shown), Url::parse(current)), (Ok(a), Ok(b)) if a == b)
}

/// The entry at a relative offset in Chromium's Page.getNavigationHistory response.
fn chromium_entry(list: &Value, offset: i32) -> Option<(i32, HistoryItem)> {
    let index = usize::try_from(list.get("currentIndex")?.as_u64()?).ok()?.checked_add_signed(offset as isize)?;
    let item = list.get("entries")?.as_array()?.get(index)?;
    let id = i32::try_from(item.get("id")?.as_i64()?).ok()?;
    let url = Url::parse(item.get("url")?.as_str()?).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let title = item.get("title").and_then(Value::as_str).unwrap_or_default().to_owned();
    Some((id, HistoryItem { url, title }))
}

pub fn chromium_entries(list: &Value, back: bool) -> Vec<Entry> {
    let items: Vec<_> = (1..=MAX_SHOWN as i32).map_while(|n| chromium_entry(list, if back { -n } else { n }).map(|(_, item)| item)).collect();
    entries(&items, back)
}

/// Re-read the list on selection so a navigation while the menu was open cannot retarget it.
pub fn chromium_target(list: &Value, shown: &Entry) -> Option<i32> {
    let (id, item) = chromium_entry(list, shown.offset)?;
    (shown.offset != 0 && item.url == shown.url).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(url: &str, title: &str) -> HistoryItem {
        HistoryItem { url: Url::parse(url).unwrap(), title: title.to_owned() }
    }

    #[test]
    fn a_page_the_tab_leaves_does_not_name_the_next_one() {
        let url = |u: &str| Url::parse(u).unwrap();
        let shown = url("https://a.test/");
        assert!(!names_tab(Some(&shown), true, "https://b.test/"));
        assert!(!names_tab(Some(&shown), true, "https://a.test/next"));
        assert!(names_tab(Some(&shown), true, "https://a.test/#part") && names_tab(Some(&shown), false, "https://a.test/next"));
        assert!(names_tab(None, true, "https://b.test/"), "the tab's first page");
        assert_eq!(committed_title("https://a.test/", &url("https://b.test/"), ""), Some(""));
        assert_eq!(committed_title("https://a.test/", &url("https://a.test/#b"), ""), None);
        assert_eq!(committed_title("https://a.test/", &url("https://b.test/"), "B"), Some("B"));
    }

    #[test]
    fn a_page_is_in_place_only_on_the_site_the_tab_names() {
        let shown = Url::parse("https://a.test/x").unwrap();
        assert!(in_place(Some(&shown), "https://a.test:443/y") && in_place(None, ""));
        assert!(!in_place(Some(&shown), "http://a.test/x") && !in_place(None, "https://a.test/") && !in_place(Some(&shown), "https://b.a.test/x"));
    }

    #[test]
    fn a_reload_is_meant_for_the_address_the_tab_waits_for() {
        let shown = Url::parse("https://a.test/x").unwrap();
        assert_eq!(awaited(Some(&shown), "https://b.test/"), Url::parse("https://b.test/").ok());
        assert!(awaited(Some(&shown), "https://a.test:443/x").is_none(), "the page it shows");
        assert!(awaited(None, "https://b.test/").is_none(), "no page yet");
        assert!(awaited(Some(&shown), "file:///tmp/a.html").is_none() && awaited(Some(&shown), "").is_none());
    }

    #[test]
    fn addresses_a_page_gives_itself_are_visits_within_limits() {
        let (mut page, now) = (SameDocument::default(), Instant::now());
        let url = |path: &str| Url::parse(&format!("https://a.test/{path}")).unwrap();
        assert!(!page.visit("https://a.test/#top", &url("#h1"), now), "a fragment");
        assert!(!page.visit("https://a.test/", &url(&"x".repeat(MAX_SAME_DOCUMENT_URL)), now), "a long address");
        assert!(page.visit("https://a.test/", &url("pushed"), now));
        assert!(!page.visit("https://a.test/pushed", &url("flood"), now + Duration::from_secs(1)));
        assert!(page.visit("https://a.test/flood", &url("later"), now + SAME_DOCUMENT_VISIT_INTERVAL));
        assert!(moved("not an address", &url("")));
    }

    #[test]
    fn chromium_selects_only_the_same_address_at_the_same_offset() {
        let mut list = json!({"currentIndex":1,"entries":[{"id":7,"url":"https://first.test/"},{"id":9,"url":"https://second.test/"},{"id":10,"url":"https://third.test/"}]});
        let back = chromium_entries(&list, true);
        assert_eq!(back.len(), 1);
        assert_eq!(chromium_target(&list, &back[0]), Some(7));
        assert_eq!(chromium_entries(&list, false)[0].offset, 1);
        list["currentIndex"] = json!(2);
        assert_eq!(chromium_target(&list, &back[0]), None);
    }

    #[test]
    fn entries_count_their_steps_from_the_current_page() {
        let back = entries(&[item("https://a.example/", "A"), item("https://b.example/", "B")], true);
        assert_eq!(back.iter().map(|e| e.offset).collect::<Vec<_>>(), [-1, -2]);
        let forward = entries(&[item("https://c.example/", "C")], false);
        assert_eq!(forward[0].offset, 1);
        assert_eq!(forward[0].go_args(), json!({ "offset": 1, "url": "https://c.example/" }));
    }

    #[test]
    fn a_page_without_a_title_shows_its_host_and_titles_are_bounded() {
        let shown = entries(&[item("https://www.news.example/a", "  "), item("https://b.example/", "Line\u{202e}\none")], true);
        assert_eq!((shown[0].title.as_str(), shown[0].host.as_str()), ("news.example", "news.example"));
        assert_eq!(shown[0].menu_title(), "news.example");
        assert_eq!(shown[1].title, "Line one");
        assert_eq!(shown[1].menu_title(), "Line one \u{2014} b.example");
        assert_eq!(shown[1].accessibility_label(), "Line one, b.example");
        let long = "x".repeat(500);
        assert!(entries(&[item("https://b.example/", &long)], true)[0].title.chars().count() <= crate::text::MAX_TITLE_CHARS);
    }

    #[test]
    fn a_list_shows_at_most_its_limit() {
        let many: Vec<HistoryItem> = (0..40).map(|n| item(&format!("https://e{n}.example/"), "")).collect();
        let list = List::one(&many, false);
        assert_eq!(list.forward.len(), MAX_SHOWN);
        assert!(list.back.is_empty());
        assert_eq!(list.sections().len(), 1);
        assert_eq!(event(true, &many)["entries"].as_array().unwrap().len(), MAX_SHOWN);
    }

    #[test]
    fn an_event_round_trips_and_a_bad_entry_ends_its_list() {
        let items = [item("https://a.example/", "A"), item("https://b.example/", "B")];
        assert_eq!(parse(&event(false, &items)), Some((false, items.to_vec())));
        let broken =
            json!({ "back": true, "entries": [{ "url": "https://a.example/", "title": "A" }, { "url": "not a url" }, { "url": "https://c.example/" }] });
        assert_eq!(parse(&broken).unwrap().1.len(), 1);
        assert_eq!(parse(&json!({ "entries": [] })), None);
    }

    #[test]
    fn a_go_command_needs_a_step_within_the_list_and_an_address() {
        assert_eq!(go_args(&json!({ "offset": -2, "url": "https://a.example/" })), Some((-2, Url::parse("https://a.example/").unwrap())));
        assert_eq!(go_args(&json!({ "offset": 0, "url": "https://a.example/" })), None);
        assert_eq!(go_args(&json!({ "offset": 99, "url": "https://a.example/" })), None);
        assert_eq!(go_args(&json!({ "offset": 1 })), None);
        assert_eq!(read_args(&json!({ "back": false })), Some(false));
        assert_eq!((heading(true), heading(false)), ("Back History", "Forward History"));
    }

    #[test]
    fn an_entry_is_still_shown_when_its_parsed_address_matches() {
        let shown = Url::parse("https://a.example/?q=it's").unwrap();
        assert_eq!(shown.as_str(), "https://a.example/?q=it%27s");
        assert!(still_shown(shown.as_str(), "https://a.example/?q=it's"));
        assert!(still_shown("https://A.example/b", "https://a.example/b"));
        assert!(!still_shown("https://a.example/b", "https://a.example/c"));
        assert!(!still_shown("https://a.example/", "not a url"));
    }
}

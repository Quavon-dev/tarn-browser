// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar calendar: today's events read from the operating system's calendar store, off until
//! the user turns it on in a profile, never in a private space (threat model S36). Events stay in
//! memory while shown; Tarn makes no connection of its own for them.

use store::{Id, Store};
use url::Url;

pub mod ical;

pub const LABEL: &str = "Calendar in sidebar";
/// The switch's name on a phone, which shows the calendar on the start page.
pub const START_LABEL: &str = "Calendar on start page";
pub const NOTE: &str = "Shows today's events from your device's calendar in this profile. Tarn reads them only from the system's calendar, after its permission prompt, keeps them only in memory and contacts nobody for them.";
pub const PRIVATE: &str = "The calendar is not shown in a private space.";
pub const DENIED: &str = "Tarn may not read your calendar. Allow it in System Settings › Privacy & Security › Calendars.";
pub const UNAVAILABLE: &str = "This device has no calendar Tarn can read.";
pub const NONE_LEFT: &str = "Nothing else today.";
pub const TITLE: &str = "Today";
const UNTITLED: &str = "Untitled event";
/// How long events read from the system stay before the next read, in seconds.
pub const REFRESH_SECS: i64 = 60;
const MAX_EVENTS: usize = 50;
const MAX_TITLE: usize = 200;
pub(crate) const DAY: i64 = 24 * 60 * 60;

/// An event as the system's calendar store gives it; times are seconds since the epoch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub location: String,
    pub url: String,
    pub notes: String,
}

/// One row of the sidebar's agenda.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub title: String,
    pub time: String,
    pub now: bool,
    pub link: Option<Url>,
}

/// What the system lets Tarn read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The system has not asked the user yet.
    Unasked,
    Granted,
    Denied,
    /// This system has no calendar store Tarn can read.
    Unavailable,
}

/// Today's events read for one profile, kept in memory while the calendar is shown; dropped
/// with it (`Reads::default()`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reads {
    profile: Option<Id>,
    read_at: i64,
    events: Vec<Event>,
    reading: bool,
}

impl Reads {
    /// Whether `profile`'s events should be read now: none read for it yet, or a refresh old.
    pub fn due(&self, profile: Id, now: i64) -> bool {
        !self.reading && (self.profile != Some(profile) || !(self.read_at..self.read_at + REFRESH_SECS).contains(&now))
    }

    pub fn start(&mut self) {
        self.reading = true;
    }

    /// Keeps what a read started with `start` found; a read the calendar was dropped during is ignored.
    pub fn finish(&mut self, profile: Id, now: i64, events: Vec<Event>) {
        if self.reading {
            *self = Self { profile: Some(profile), read_at: now, events, reading: false };
        }
    }

    /// The agenda once `profile`'s events have been read.
    pub fn rows(&self, profile: Id, now: i64, offset: impl Fn(i64) -> i64) -> Option<Vec<Row>> {
        (self.profile == Some(profile)).then(|| agenda(&self.events, now, offset))
    }
}

/// Whether the profile has the calendar on: off until the user turns it on, and never in a
/// private space.
pub fn shown(store: &Store, profile: Id, private: bool) -> bool {
    !private && store.calendar_on(profile).unwrap_or(false)
}

/// Today's local day as `[start, end)` in seconds since the epoch, for a clock `offset(t)` seconds
/// east of UTC at `t`, so a day with a daylight-saving change is 23 or 25 hours long.
pub fn today(now: i64, offset: impl Fn(i64) -> i64) -> (i64, i64) {
    let midnight = (now + offset(now)).div_euclid(DAY) * DAY;
    let at = |local: i64| local - offset(local - offset(now));
    (at(midnight), at(midnight + DAY))
}

/// The rest of today: events not yet over, all-day ones first, then by start, at most
/// `MAX_EVENTS`, with times on a clock `offset(t)` seconds east of UTC at `t`.
pub fn agenda(events: &[Event], now: i64, offset: impl Fn(i64) -> i64) -> Vec<Row> {
    let mut left: Vec<&Event> = events.iter().filter(|e| e.end > now).collect();
    left.sort_by_key(|e| (!e.all_day, e.start));
    left.into_iter()
        .take(MAX_EVENTS)
        .map(|e| Row {
            title: title(&e.title),
            time: if e.all_day { "All day".into() } else { format!("{}–{}", clock(e.start, &offset), clock(e.end, &offset)) },
            now: !e.all_day && e.start <= now,
            link: meeting_link(e),
        })
        .collect()
}

fn title(text: &str) -> String {
    let line: String = text.chars().filter(|c| !store::is_invisible(*c)).map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TITLE).collect();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() { UNTITLED.into() } else { line }
}

fn clock(at: i64, offset: impl Fn(i64) -> i64) -> String {
    let minutes = (at + offset(at)).rem_euclid(DAY) / 60;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The event's own address, else the first https link in its location or notes: an https address
/// with a host, which the shell opens in a new tab as a link, so Shield judges every hop (S10).
pub fn meeting_link(event: &Event) -> Option<Url> {
    let https = |word: &str| {
        Url::parse(word.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')' | '"' | '\'' | ',' | '.')))
            .ok()
            .filter(|u| u.scheme() == "https" && u.has_host())
    };
    https(&event.url).or_else(|| [&event.location, &event.notes].into_iter().flat_map(|text| text.split_whitespace()).find_map(https))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(title: &str, start: i64, end: i64) -> Event {
        Event { title: title.into(), start, end, ..Event::default() }
    }

    #[test]
    fn the_calendar_is_off_until_turned_on_and_never_private() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "u1", false).unwrap().id;
        assert!(!shown(&store, profile, false));
        store.set_calendar(profile, true).unwrap();
        assert!(shown(&store, profile, false));
        assert!(!shown(&store, profile, true), "never in a private space");
        let other = store.create_profile("Q", "u2", false).unwrap().id;
        assert!(!shown(&store, other, false), "only in the profile where it was turned on");
        let private = store.create_profile("Private", "u-p", true).unwrap().id;
        assert!(store.set_calendar(private, true).is_err());
    }

    #[test]
    fn events_are_read_once_a_refresh_and_a_dropped_calendar_ignores_a_late_read() {
        let (a, b) = (Id::from(1), Id::from(2));
        let mut reads = Reads::default();
        assert!(reads.due(a, 100) && reads.rows(a, 100, |_| 0).is_none());
        reads.start();
        assert!(!reads.due(a, 100), "one read at a time");
        reads.finish(a, 100, vec![event("Call", 200, 300)]);
        assert_eq!(reads.rows(a, 150, |_| 0).map(|r| r.len()), Some(1));
        assert!(reads.rows(b, 150, |_| 0).is_none(), "only the profile it was read for");
        assert!(!reads.due(a, 100 + REFRESH_SECS - 1) && reads.due(a, 100 + REFRESH_SECS) && reads.due(b, 101));
        reads.start();
        reads = Reads::default();
        reads.finish(a, 160, vec![event("Late", 200, 300)]);
        assert!(reads.rows(a, 160, |_| 0).is_none(), "a read that ends after the calendar was dropped keeps nothing");
    }

    #[test]
    fn today_follows_the_local_clock() {
        let noon_utc = 20 * DAY + 12 * 3600;
        assert_eq!(today(noon_utc, |_| 0), (20 * DAY, 21 * DAY));
        assert_eq!(today(noon_utc, |_| 13 * 3600), (21 * DAY - 13 * 3600, 22 * DAY - 13 * 3600), "already tomorrow east of +12");
        assert_eq!(today(noon_utc, |_| -13 * 3600), (19 * DAY + 13 * 3600, 20 * DAY + 13 * 3600));
    }

    #[test]
    fn a_daylight_saving_day_keeps_its_own_midnights() {
        let day = 20 * DAY;
        let fall_back = |t: i64| if t < day + 3600 { 7200 } else { 3600 };
        assert_eq!(today(day + 9 * 3600, fall_back), (day - 7200, day + DAY - 3600), "25 hours");
        let spring_forward = |t: i64| if t < day + 3600 { 3600 } else { 7200 };
        assert_eq!(today(day + 9 * 3600, spring_forward), (day - 3600, day + DAY - 7200), "23 hours");
        let rows = agenda(&[event("Early", day - 1800, day + 1800), event("Late", day + 3 * 3600, day + 4 * 3600)], day, fall_back);
        assert_eq!(rows.iter().map(|r| r.time.as_str()).collect::<Vec<_>>(), ["01:30–02:30", "04:00–05:00"]);
    }

    #[test]
    fn the_agenda_lists_what_is_left_of_today_in_order() {
        let day = 20 * DAY;
        let now = day + 10 * 3600;
        let events = [
            event("Later", day + 15 * 3600, day + 16 * 3600),
            event("Done", day + 8 * 3600, day + 9 * 3600),
            event(" Stand\u{202e}up\n ", day + 9 * 3600 + 1800, day + 10 * 3600 + 900),
            Event { all_day: true, ..event("Holiday", day, day + DAY) },
            event("", day + 18 * 3600, day + 19 * 3600),
            event("Team\nsync", day + 20 * 3600, day + 21 * 3600),
        ];
        let rows = agenda(&events, now, |_| 3600);
        assert_eq!(rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Holiday", "Standup", "Later", UNTITLED, "Team sync"]);
        assert_eq!(rows.iter().map(|r| r.time.as_str()).collect::<Vec<_>>(), ["All day", "10:30–11:15", "16:00–17:00", "19:00–20:00", "21:00–22:00"]);
        assert_eq!(rows.iter().map(|r| r.now).collect::<Vec<_>>(), [false, true, false, false, false]);
    }

    #[test]
    fn only_an_https_link_is_offered_to_join() {
        let with = |url: &str, location: &str, notes: &str| Event { url: url.into(), location: location.into(), notes: notes.into(), ..Event::default() };
        assert_eq!(meeting_link(&with("https://meet.test/abc", "", "")).unwrap().as_str(), "https://meet.test/abc");
        assert_eq!(meeting_link(&with("", "Room 4", "Join: <https://call.test/x?pwd=1>.")).unwrap().as_str(), "https://call.test/x?pwd=1");
        for (url, location, notes) in
            [("http://meet.test/", "", ""), ("javascript:alert(1)", "", ""), ("", "file:///etc/passwd", "tel:123"), ("", "", "https:// nothing")]
        {
            assert_eq!(meeting_link(&with(url, location, notes)), None, "{url} {location} {notes}");
        }
    }
}

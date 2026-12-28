// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar calendar: today's events read from the operating system's calendar store, off until
//! the user turns it on in a profile, never in a private space (threat model S36). Events stay in
//! memory while shown; Tarn makes no connection of its own for them.

use store::{Id, Store};
use url::Url;

use crate::assistant::Pill;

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

    /// The agenda's time line once `profile`'s events have been read.
    pub fn time_line(&self, profile: Id, now: i64, offset: impl Fn(i64) -> i64) -> Option<TimeLine> {
        (self.profile == Some(profile)).then(|| time_line(&self.events, now, offset))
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

/// The events of `agenda`, in its order.
pub fn left(events: &[Event], now: i64) -> Vec<&Event> {
    let mut left: Vec<&Event> = events.iter().filter(|e| e.end > now).collect();
    left.sort_by_key(|e| (!e.all_day, e.start));
    left.truncate(MAX_EVENTS);
    left
}

/// What the assistant gets of an event the user attaches: its title, date, times and place. Notes
/// and links stay here, since they often hold a meeting's password.
pub fn as_pill(event: &Event, offset: impl Fn(i64) -> i64) -> Pill {
    let title = title(&event.title);
    let day = crate::shield_card::date((event.start + offset(event.start)) * 1000);
    let time = if event.all_day { "all day".to_owned() } else { format!("{}–{}", clock(event.start, &offset), clock(event.end, &offset)) };
    let link = |word: &str| word.contains("://") || word.contains('/') && word.contains('.');
    let place = line(&event.location.split_whitespace().filter(|word| !link(word)).collect::<Vec<_>>().join(" "));
    let place = if place.is_empty() { String::new() } else { format!("\nWhere: {place}") };
    Pill::Event { text: format!("Title: {title}\nWhen: {day}, {time}{place}"), title }
}

/// The rest of today: events not yet over, all-day ones first, then by start, at most
/// `MAX_EVENTS`, with times on a clock `offset(t)` seconds east of UTC at `t`.
pub fn agenda(events: &[Event], now: i64, offset: impl Fn(i64) -> i64) -> Vec<Row> {
    left(events, now)
        .into_iter()
        .map(|e| Row {
            title: title(&e.title),
            time: if e.all_day { "All day".into() } else { format!("{}–{}", clock(e.start, &offset), clock(e.end, &offset)) },
            now: !e.all_day && e.start <= now,
            link: meeting_link(e),
        })
        .collect()
}

/// How soon an event has to begin to come before the one that runs.
const SOON: i64 = 15 * 60;
const HOUR: i64 = 60 * 60;
/// The fewest hours a time line shows while the day has them.
const SHORTEST: i64 = 4;
/// The most hours it names, and the most events it shows over one another.
const NAMED: i64 = 5;
const LANES: usize = 3;

/// The rest of today as a line, its places shares of its length.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeLine {
    pub now: f32,
    /// The hours named along it, as "14".
    pub hours: Vec<(f32, String)>,
    pub blocks: Vec<Block>,
    pub lanes: usize,
    /// The agenda's row that runs or comes next, and when it does: "now", "in 12 min", "at 14:45".
    pub next: Option<(usize, String)>,
}

/// An event on the line; those at the same time lie in lanes over one another.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The agenda's row it stands for.
    pub row: usize,
    pub from: f32,
    pub to: f32,
    pub lane: usize,
}

/// From this hour, or the one the event that runs began in, to the end of the last event.
fn time_line(events: &[Event], now: i64, offset: impl Fn(i64) -> i64) -> TimeLine {
    let left = left(events, now);
    let timed = || left.iter().enumerate().filter(|(_, e)| !e.all_day);
    let (midnight, end) = today(now, &offset);
    let hour = |at: i64| at - (at + offset(at)).rem_euclid(HOUR);
    let from = hour(timed().map(|(_, e)| e.start).fold(now, i64::min).max(now - 2 * HOUR)).max(midnight);
    let last = timed().map(|(_, e)| e.end.min(end)).fold(from, i64::max);
    let to = hour(last + HOUR - 1).max(from + SHORTEST * HOUR).min(end).max(from + HOUR);
    let place = |at: i64| ((at - from) as f32 / (to - from) as f32).clamp(0.0, 1.0);
    let hours = (to - from) / HOUR;
    let step = [1, 2, 3, 6].into_iter().find(|step| (hours + step - 1) / step <= NAMED).unwrap_or(6);
    let named = (0..hours).step_by(step as usize).map(|h| from + h * HOUR);
    let mut free = [i64::MIN; LANES];
    let blocks: Vec<Block> = timed()
        .map(|(row, e)| {
            let lane = (0..LANES).find(|lane| free[*lane] <= e.start).unwrap_or(LANES - 1);
            free[lane] = free[lane].max(e.end);
            Block { row, from: place(e.start), to: place(e.end), lane }
        })
        .collect();
    let coming = timed().find(|(_, e)| e.start > now);
    let running = timed().rfind(|(_, e)| e.start <= now);
    let next = coming.filter(|(_, e)| running.is_none() || e.start - now <= SOON).or(running).map(|(row, e)| {
        let minutes = (e.start - now + 59).div_euclid(60);
        (
            row,
            if e.start <= now {
                "now".into()
            } else if minutes < 60 {
                format!("in {minutes} min")
            } else {
                format!("at {}", clock(e.start, &offset))
            },
        )
    });
    TimeLine {
        now: place(now),
        hours: named.map(|at| (place(at), clock(at, &offset)[..2].to_owned())).collect(),
        lanes: blocks.iter().map(|b| b.lane + 1).max().unwrap_or(1),
        blocks,
        next,
    }
}

fn line(text: &str) -> String {
    let line: String = text.chars().filter(|c| !store::is_invisible(*c)).map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TITLE).collect();
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn title(text: &str) -> String {
    let line = line(text);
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

    fn read(events: &[Event], now: i64) -> TimeLine {
        time_line(events, now, |_| 3600)
    }

    #[test]
    fn the_next_event_is_the_one_that_runs_unless_another_begins_soon() {
        let at = |hours: f32| 20 * DAY + (hours * 3600.0) as i64;
        let events = [event("Review", at(9.5), at(10.5)), event("Call", at(10.7), at(11.0)), event("Dinner", at(17.75), at(19.0))];
        let next = |hours| read(&events, at(hours)).next;
        assert_eq!(next(9.3), Some((0, "in 12 min".into())));
        assert_eq!(next(10.0), Some((0, "now".into())));
        assert_eq!(next(10.49), Some((1, "in 13 min".into())), "the call begins before the review has long ended");
        assert_eq!(next(11.0), Some((0, "at 18:45".into())), "on the user's clock");
        assert_eq!(next(17.74), Some((0, "in 1 min".into())), "never in 0 minutes");
        assert_eq!(next(19.0), None);
        assert_eq!(read(&[Event { all_day: true, ..event("Holiday", at(0.0), at(24.0)) }], at(9.0)).next, None);
    }

    #[test]
    fn the_time_line_runs_from_this_hour_to_the_last_event() {
        let at = |hours: f32| 20 * DAY + (hours * 3600.0) as i64;
        let holiday = Event { all_day: true, ..event("Holiday", at(0.0), at(24.0)) };
        let line = read(&[event("Call", at(11.0), at(12.0)), event("Late", at(14.0), at(17.5)), holiday], at(10.5));
        assert_eq!((line.now, line.lanes), (0.0625, 1));
        assert_eq!(line.hours, [(0.0, "11".into()), (0.25, "13".into()), (0.5, "15".into()), (0.75, "17".into())]);
        assert_eq!(line.blocks, [Block { row: 1, from: 0.125, to: 0.25, lane: 0 }, Block { row: 2, from: 0.5, to: 0.9375, lane: 0 }]);
        let late = read(&[event("Party", at(22.0), at(26.0))], at(21.5));
        assert_eq!(late.hours.iter().map(|(_, h)| h.as_str()).collect::<Vec<_>>(), ["22", "23"], "the day ends at midnight");
        assert_eq!(late.blocks[0].to, 1.0);
        let long = read(&[event("Trip", at(1.0), at(23.0))], at(12.0));
        assert_eq!((long.blocks[0].from, long.hours[0].1.as_str()), (0.0, "11"), "what began long ago does not stretch it");
        assert!((read(&[], at(22.9)).now - 0.9).abs() < 0.001 && read(&[], at(9.0)).hours.len() == 4);
    }

    #[test]
    fn events_at_the_same_time_lie_over_one_another() {
        let at = |hours: f32| 20 * DAY + (hours * 3600.0) as i64;
        let line =
            read(&[event("A", at(10.0), at(12.0)), event("B", at(11.0), at(13.0)), event("C", at(12.0), at(13.0)), event("D", at(12.0), at(13.0))], at(9.0));
        assert_eq!((line.blocks.iter().map(|b| b.lane).collect::<Vec<_>>(), line.lanes), (vec![0, 1, 0, 2], 3));
    }

    #[test]
    fn an_attached_event_holds_no_notes_and_no_links() {
        let at = 20 * DAY + 10 * 3600;
        let call = Event {
            location: "Room 4 https://call.test/x?pwd=1 zoom.test/j/2?pwd=3".into(),
            url: "https://meet.test/abc".into(),
            notes: "Pin 1234".into(),
            ..event("Re\nview", at, at + 1800)
        };
        assert_eq!(
            as_pill(&call, |_| 3600),
            Pill::Event { title: "Re view".into(), text: "Title: Re view\nWhen: 1970-01-21, 11:00–11:30\nWhere: Room 4".into() }
        );
        let Pill::Event { text, .. } = as_pill(&Event { all_day: true, location: "https://a.test/".into(), ..call }, |_| 0) else { panic!("an event") };
        assert_eq!(text, "Title: Re view\nWhen: 1970-01-21, all day");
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

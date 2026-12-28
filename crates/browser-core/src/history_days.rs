// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The history as its page shows it: a day at a time from the newest on, each in its parts, with
//! the pages of one site read one after another together, and the last seven days as a strip.

use store::{HistoryEntry, Store};

use crate::command::host_of;
use crate::library::DAYS;
use crate::shield_card::weekday;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// The line beside a day, from its evening down to its morning: how much of it each colour runs
/// for, and to which it turns.
pub const SKY: [(f32, u32, u32); 4] = [(34., 0x4f7fcb, 0x8bb4e6), (28., 0x8bb4e6, 0xf3c9a0), (18., 0xf3c9a0, 0xe58f7a), (20., 0xe58f7a, 0x5a4a86)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Evening,
    Afternoon,
    Morning,
}

impl Part {
    fn of(minute: i64) -> Part {
        match minute / 60 {
            ..12 => Part::Morning,
            12..18 => Part::Afternoon,
            _ => Part::Evening,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Part::Evening => "Evening",
            Part::Afternoon => "Afternoon",
            Part::Morning => "Morning",
        }
    }
}

/// Pages of one site read one after another, the newest first: where they are in the history given,
/// each with its local time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stay {
    pub host: String,
    pub pages: Vec<(usize, String)>,
}

impl Stay {
    /// The line under its first page.
    pub fn note(&self) -> String {
        match self.pages.len() {
            1 => self.host.clone(),
            n => format!("{n} pages on {}", self.host),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub start: i64,
    /// "Friday".
    pub name: &'static str,
    /// "25 December", with the year when it is not this one.
    pub date: String,
    pub parts: Vec<(Part, Vec<Stay>)>,
}

impl Day {
    fn new(store: &Store, start: i64, now: i64) -> Day {
        let iso = |at| store.local_date(at).unwrap_or_else(|_| crate::shield_card::date(at));
        let (day, today) = (iso(start), iso(now));
        Day { start, name: weekday(&day).map_or("", |d| DAYS[d]), date: date(&day, &today), parts: Vec::new() }
    }

    pub fn pages(&self) -> usize {
        self.parts.iter().flat_map(|(_, stays)| stays).map(|s| s.pages.len()).sum()
    }

    /// "25 December, 14 pages".
    pub fn note(&self) -> String {
        note(&self.date, self.pages())
    }
}

fn note(date: &str, pages: usize) -> String {
    format!("{date}, {}", crate::space_share::plural(pages, "page"))
}

fn date(iso: &str, today: &str) -> String {
    let mut parts = iso.splitn(3, '-').map(|p| p.parse::<usize>().ok());
    match (parts.next().flatten(), parts.next().flatten(), parts.next().flatten()) {
        (Some(_), Some(month @ 1..=12), Some(day)) if iso.get(..4) == today.get(..4) => format!("{day} {}", MONTHS[month - 1]),
        (Some(year), Some(month @ 1..=12), Some(day)) => format!("{day} {} {year}", MONTHS[month - 1]),
        _ => iso.to_owned(),
    }
}

/// Where the local day of `at` starts and ends.
fn span(store: &Store, at: i64) -> (i64, i64) {
    let start = store.local_day_start(at).unwrap_or(at - at.rem_euclid(DAY));
    (start, store.local_day_start(start + DAY + 12 * HOUR).unwrap_or(start + DAY))
}

/// The local minute of the day; only a day on which the clocks change needs the store for it.
fn minute(store: &Store, at: i64, (start, end): (i64, i64)) -> i64 {
    let asked = || {
        let clock = store.local_clock(at).ok()?;
        let (hours, minutes) = clock.split_once(':')?;
        Some(hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?)
    };
    (end - start != DAY).then(asked).flatten().unwrap_or((at - start) / 60_000)
}

/// The entries `hits` of `history`, both newest first, by day.
pub fn days(store: &Store, history: &[HistoryEntry], hits: impl IntoIterator<Item = usize>, now: i64) -> Vec<Day> {
    let mut days: Vec<Day> = Vec::new();
    let mut on = (0, 0);
    for ix in hits {
        let visit = &history[ix];
        if days.is_empty() || visit.visited_at < on.0 {
            on = span(store, visit.visited_at);
            days.push(Day::new(store, on.0, now));
        }
        let Some(day) = days.last_mut() else { continue };
        let minute = minute(store, visit.visited_at, on);
        let page = (ix, format!("{:02}:{:02}", minute / 60, minute % 60));
        let part = Part::of(minute);
        if day.parts.last().is_none_or(|(last, _)| *last != part) {
            day.parts.push((part, Vec::new()));
        }
        let Some((_, stays)) = day.parts.last_mut() else { continue };
        let host = host_of(&visit.url).map(|h| h.trim_start_matches("www.").to_owned()).unwrap_or_default();
        match stays.last_mut().filter(|s| s.host == host && !host.is_empty()) {
            Some(stay) => stay.pages.push(page),
            None => stays.push(Stay { host, pages: vec![page] }),
        }
    }
    days
}

/// One of the last seven days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeekDay {
    pub start: i64,
    pub name: &'static str,
    pub date: String,
    /// The pages the history's page lists under it.
    pub pages: usize,
}

impl WeekDay {
    pub fn letter(&self) -> &'static str {
        self.name.get(..1).unwrap_or_default()
    }

    /// "25 December, 14 pages".
    pub fn note(&self) -> String {
        note(&self.date, self.pages)
    }

    /// "Friday, 25 December, 14 pages".
    pub fn label(&self) -> String {
        format!("{}, {}", self.name, self.note())
    }
}

/// The last seven days, today the last of them.
pub fn week(store: &Store, history: &[HistoryEntry], now: i64) -> Vec<WeekDay> {
    let mut week = Vec::new();
    let mut on = span(store, now);
    for _ in 0..7 {
        let day = Day::new(store, on.0, now);
        let pages = history.iter().filter(|h| (on.0..on.1).contains(&h.visited_at)).count();
        week.insert(0, WeekDay { start: on.0, name: day.name, date: day.date, pages });
        on = span(store, on.0 - 1);
    }
    week
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_766_664_000_000;

    fn visit(url: &str, at: i64) -> HistoryEntry {
        HistoryEntry { url: url.into(), title: String::new(), visited_at: at, visits: 1, typed: 0 }
    }

    fn at(store: &Store, days_ago: i64, hour: i64, minute: i64) -> i64 {
        let mut start = span(store, NOW).0;
        (0..days_ago).for_each(|_| start = span(store, start - 1).0);
        start + hour * HOUR + minute * 60_000
    }

    #[test]
    fn a_day_runs_from_evening_to_morning_with_a_sites_pages_together() {
        let store = Store::open_in_memory().unwrap();
        let history = [
            visit("https://radio.test/", at(&store, 0, 19, 20)),
            visit("https://www.walks.test/lakes", at(&store, 0, 14, 42)),
            visit("https://walks.test/huts", at(&store, 0, 14, 30)),
            visit("https://pots.test/", at(&store, 0, 13, 5)),
            visit("https://walks.test/map", at(&store, 0, 12, 0)),
            visit("https://walks.test/tides", at(&store, 0, 11, 59)),
            visit("https://radio.test/old", at(&store, 2, 0, 5)),
        ];
        let days = days(&store, &history, 0..history.len(), NOW);
        assert_eq!(days.len(), 2);
        assert_eq!((days[0].pages(), days[1].pages()), (6, 1));
        assert!(days[0].note().ends_with(" December, 6 pages"), "{}", days[0].note());
        assert_eq!(days[0].parts.iter().map(|(p, s)| (p.label(), s.len())).collect::<Vec<_>>(), [("Evening", 1), ("Afternoon", 3), ("Morning", 1)]);
        let walk = &days[0].parts[1].1[0];
        assert_eq!((walk.note().as_str(), walk.pages[0].1.as_str(), walk.pages[1].0), ("2 pages on walks.test", "14:42", 2));
        assert_eq!(days[0].parts[1].1[2].note(), "walks.test", "another site was read in between");
        assert_eq!(days[1].parts[0].1[0].pages[0].1, "00:05");
    }

    #[test]
    fn the_week_ends_today_and_counts_what_each_day_lists() {
        let store = Store::open_in_memory().unwrap();
        let history = [
            visit("https://a.test/", at(&store, 0, 8, 0)),
            visit("https://b.test/", at(&store, 1, 23, 59)),
            visit("https://c.test/", at(&store, 1, 0, 0)),
            visit("https://d.test/", at(&store, 7, 12, 0)),
        ];
        let week = week(&store, &history, NOW);
        assert_eq!(week.iter().map(|d| d.pages).collect::<Vec<_>>(), [0, 0, 0, 0, 0, 2, 1]);
        assert_eq!(week[6].start, span(&store, NOW).0);
        assert!(week.windows(2).all(|d| d[0].start < d[1].start && d[0].name != d[1].name));
        assert!(week[5].label().ends_with(", 2 pages") && week[5].label().starts_with(week[5].name));
        assert_eq!(week[5].letter().len(), 1);
    }

    #[test]
    fn only_another_year_is_named() {
        assert_eq!(date("2026-12-25", "2026-12-26"), "25 December");
        assert_eq!(date("2025-03-02", "2026-12-26"), "2 March 2025");
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dates an `RRULE` gives (RFC 5545 §3.3.10), for the parts calendars write for events that
//! repeat daily or less often. A rule with any other part reads as `None`.

use std::cell::Cell;

use super::{Date, Stamp, civil, days, stamp};

/// The most days scanned from the first occurrence to count a rule's `COUNT`.
const MAX_SCAN: i64 = 20 * 366;
/// The most days scanned for all the rules of one read.
pub(super) const SCAN_BUDGET: i64 = 100 * MAX_SCAN;
/// The most values of one `BY` part; a rule with more reads as `None`.
const MAX_VALUES: usize = 62;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<u32>,
    pub(super) until: Option<Stamp>,
    by_day: Vec<(i64, u32)>,
    by_month_day: Vec<i64>,
    by_month: Vec<u32>,
    week_start: u32,
}

fn weekday(name: &str) -> Option<u32> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|d| d.eq_ignore_ascii_case(name)).and_then(|i| u32::try_from(i).ok())
}

/// Monday is 0; 1970-01-01 was a Thursday.
fn weekday_of(day: i64) -> u32 {
    u32::try_from((day + 3).rem_euclid(7)).unwrap_or(0)
}

fn list<T>(value: &str, item: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    let values: Vec<&str> = value.split(',').collect();
    if values.len() > MAX_VALUES {
        return None;
    }
    values.into_iter().map(|v| item(v.trim())).collect()
}

pub(super) fn parse(value: &str) -> Option<Rule> {
    let mut rule =
        Rule { freq: Freq::Daily, interval: 1, count: None, until: None, by_day: Vec::new(), by_month_day: Vec::new(), by_month: Vec::new(), week_start: 0 };
    let mut freq = None;
    for part in value.trim().split(';').filter(|p| !p.is_empty()) {
        let (key, v) = part.split_once('=')?;
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = Some(match v.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    _ => return None,
                })
            }
            "INTERVAL" => rule.interval = v.trim().parse::<u16>().ok().filter(|n| *n > 0).map(i64::from)?,
            "COUNT" => rule.count = Some(v.trim().parse::<u32>().ok()?),
            "UNTIL" => rule.until = Some(stamp("", v)?),
            "WKST" => rule.week_start = weekday(v.trim())?,
            "BYMONTH" => rule.by_month = list(v, |m| m.parse::<u32>().ok().filter(|m| (1..=12).contains(m)))?,
            "BYMONTHDAY" => rule.by_month_day = list(v, |d| d.parse::<i64>().ok().filter(|d| (1..=31).contains(&d.abs())))?,
            "BYDAY" => {
                rule.by_day = list(v, |d| {
                    let split = d.len().checked_sub(2)?;
                    let (n, day) = (d.get(..split)?, d.get(split..)?);
                    let n = if n.is_empty() { 0 } else { n.parse::<i64>().ok().filter(|n| (1..=53).contains(&n.abs()))? };
                    Some((n, weekday(day)?))
                })?
            }
            _ => return None,
        }
    }
    rule.freq = freq?;
    Some(rule)
}

fn month_length(year: i64, month: u32) -> i64 {
    let next = if month == 12 { Date { year: year + 1, month: 1, day: 1 } } else { Date { year, month: month + 1, day: 1 } };
    days(next) - days(Date { year, month, day: 1 })
}

impl Rule {
    /// Whether the rule, begun on `start`, falls on `date`; `COUNT` and `UNTIL` aside.
    fn falls_on(&self, start: Date, date: Date) -> bool {
        let (d, s) = (days(date), days(start));
        let week = |n: i64| n - i64::from((weekday_of(n) + 7 - self.week_start) % 7);
        let step = match self.freq {
            Freq::Daily => d - s,
            Freq::Weekly => (week(d) - week(s)) / 7,
            Freq::Monthly => (date.year - start.year) * 12 + i64::from(date.month) - i64::from(start.month),
            Freq::Yearly => date.year - start.year,
        };
        let length = month_length(date.year, date.month);
        let day = i64::from(date.day);
        let in_month = |n: i64| n == (day - 1) / 7 + 1 || n == -((length - day) / 7 + 1);
        let year_day = d - days(Date { year: date.year, month: 1, day: 1 });
        let year_length = days(Date { year: date.year + 1, month: 1, day: 1 }) - days(Date { year: date.year, month: 1, day: 1 });
        let in_year = |n: i64| n == year_day / 7 + 1 || n == -((year_length - 1 - year_day) / 7 + 1);
        let nth = |n: i64| match self.freq {
            _ if n == 0 => true,
            Freq::Monthly => in_month(n),
            Freq::Yearly if !self.by_month.is_empty() => in_month(n),
            Freq::Yearly => in_year(n),
            Freq::Daily | Freq::Weekly => true,
        };
        let by_default = match self.freq {
            Freq::Daily => true,
            Freq::Weekly => !self.by_day.is_empty() || weekday_of(d) == weekday_of(s),
            Freq::Monthly => !self.by_day.is_empty() || !self.by_month_day.is_empty() || date.day == start.day,
            Freq::Yearly => {
                !self.by_day.is_empty() || !self.by_month_day.is_empty() || ((!self.by_month.is_empty() || date.month == start.month) && date.day == start.day)
            }
        };
        d >= s
            && step % self.interval == 0
            && (self.by_month.is_empty() || self.by_month.contains(&date.month))
            && (self.by_month_day.is_empty() || self.by_month_day.iter().any(|&n| n == day || n == day - length - 1))
            && (self.by_day.is_empty() || self.by_day.iter().any(|&(n, wd)| wd == weekday_of(d) && nth(n)))
            && by_default
    }

    /// The dates in the days `[from, to]` the rule gives, begun on `start`, which always counts;
    /// `None` when its `COUNT` began too long ago to count, or the scan would overdraw `budget`,
    /// the days left to scan in this read.
    pub(super) fn dates(&self, start: Date, (from, to): (i64, i64), budget: &Cell<i64>) -> Option<Vec<Date>> {
        let first = days(start);
        let scan = if self.count.is_some() { first } else { from.max(first) };
        let cost = (to - scan + 1).max(0);
        if cost > MAX_SCAN || cost > budget.get() {
            return None;
        }
        budget.set(budget.get() - cost);
        let mut seen = 0u32;
        let mut found = Vec::new();
        for n in scan..=to {
            let date = civil(n);
            if n != first && !self.falls_on(start, date) {
                continue;
            }
            seen = seen.saturating_add(1);
            if self.count.is_some_and(|c| seen > c) {
                break;
            }
            if n >= from {
                found.push(date);
            }
        }
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(rule: &str, start: (i64, u32, u32), from: (i64, u32, u32), to: (i64, u32, u32)) -> Vec<(i64, u32, u32)> {
        let date = |(year, month, day)| Date { year, month, day };
        parse(rule)
            .expect(rule)
            .dates(date(start), (days(date(from)), days(date(to))), &Cell::new(SCAN_BUDGET))
            .unwrap_or_default()
            .into_iter()
            .map(|d| (d.year, d.month, d.day))
            .collect()
    }

    #[test]
    fn daily_and_weekly_rules_step_by_their_interval() {
        assert_eq!(on("FREQ=DAILY;INTERVAL=2", (2026, 12, 1), (2026, 12, 6), (2026, 12, 9)), [(2026, 12, 7), (2026, 12, 9)]);
        assert_eq!(on("FREQ=WEEKLY", (2026, 11, 2), (2026, 12, 6), (2026, 12, 9)), [(2026, 12, 7)], "Mondays, from a Monday");
        assert_eq!(
            on("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE", (2026, 11, 30), (2026, 11, 29), (2026, 12, 16)),
            [(2026, 11, 30), (2026, 12, 2), (2026, 12, 14), (2026, 12, 16)]
        );
        assert_eq!(on("FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR", (2026, 12, 1), (2026, 12, 4), (2026, 12, 7)), [(2026, 12, 4), (2026, 12, 7)], "weekdays");
    }

    #[test]
    fn monthly_and_yearly_rules_find_their_days() {
        assert_eq!(on("FREQ=MONTHLY;BYDAY=1MO", (2026, 1, 5), (2026, 12, 1), (2026, 12, 31)), [(2026, 12, 7)]);
        assert_eq!(on("FREQ=MONTHLY;BYDAY=-1FR", (2026, 1, 30), (2026, 12, 1), (2026, 12, 31)), [(2026, 12, 25)]);
        assert_eq!(on("FREQ=MONTHLY;BYMONTHDAY=-1", (2026, 1, 31), (2026, 2, 1), (2026, 3, 31)), [(2026, 2, 28), (2026, 3, 31)]);
        assert_eq!(on("FREQ=MONTHLY", (2026, 1, 31), (2026, 2, 1), (2026, 3, 31)), [(2026, 3, 31)], "a month without the day is skipped");
        assert_eq!(on("FREQ=YEARLY", (2020, 12, 7), (2026, 12, 1), (2026, 12, 31)), [(2026, 12, 7)]);
        assert_eq!(on("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", (2020, 11, 26), (2026, 11, 1), (2026, 11, 30)), [(2026, 11, 26)]);
    }

    #[test]
    fn count_and_until_end_a_rule() {
        assert_eq!(on("FREQ=DAILY;COUNT=3", (2026, 12, 5), (2026, 12, 5), (2026, 12, 9)), [(2026, 12, 5), (2026, 12, 6), (2026, 12, 7)]);
        assert_eq!(on("FREQ=WEEKLY;BYDAY=TU;COUNT=2", (2026, 12, 7), (2026, 12, 7), (2026, 12, 31)), [(2026, 12, 7), (2026, 12, 8)], "the start counts");
        assert_eq!(parse("FREQ=DAILY;UNTIL=20261207T235959Z").and_then(|r| r.until).map(|u| u.date), Some(Date { year: 2026, month: 12, day: 7 }));
    }

    #[test]
    fn parts_it_cannot_follow_give_no_rule() {
        for rule in
            ["FREQ=HOURLY", "FREQ=MONTHLY;BYSETPOS=-1;BYDAY=MO,TU", "FREQ=YEARLY;BYWEEKNO=20", "BYDAY=MO", "FREQ=DAILY;INTERVAL=0", "FREQ=WEEKLY;BYDAY=XX"]
        {
            assert_eq!(parse(rule), None, "{rule}");
        }
        let old = Date { year: 2000, month: 12, day: 7 };
        let budget = Cell::new(SCAN_BUDGET);
        assert_eq!(parse("FREQ=YEARLY;COUNT=100").unwrap().dates(old, (days(old) + 9_496, days(old) + 9_496), &budget), None, "a count too far back to scan");
        let recent = (days(old) + 1_000, days(old) + 1_000);
        assert_eq!(parse("FREQ=YEARLY;COUNT=100").unwrap().dates(old, recent, &Cell::new(1_000)), None, "a read whose budget is spent");
        assert!(parse("FREQ=YEARLY;COUNT=100").unwrap().dates(old, recent, &budget).is_some());
        assert_eq!(budget.get(), SCAN_BUDGET - 1_001);
        assert_eq!(parse(&format!("FREQ=MONTHLY;BYMONTHDAY={}", vec!["31"; 63].join(","))), None, "too many values");
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Today's events from the iCalendar objects a calendar store returns for a day (Evolution Data
//! Server on Linux), bounded in size and count. The store chose the objects that occur in the day;
//! a repeating event occurs at its own wall-clock time on the local date.

use std::borrow::Cow;

use super::{DAY, Event};

/// The longest object and the most objects read; the rest are left out.
pub const MAX_OBJECT: usize = 64 * 1024;
pub const MAX_OBJECTS: usize = 500;
const MAX_TEXT: usize = 2_000;

/// A wall-clock time, in the iCalendar zone `zone` or the local one when `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WallClock<'a> {
    pub zone: Option<&'a str>,
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Date {
    year: i64,
    month: u32,
    day: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Time {
    hour: u32,
    minute: u32,
    second: u32,
    utc: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    date: Date,
    time: Option<Time>,
    zone: Option<String>,
}

#[derive(Default)]
struct Raw {
    uid: String,
    summary: String,
    location: String,
    description: String,
    url: String,
    start: Option<Stamp>,
    end: Option<Stamp>,
    duration: Option<i64>,
    repeats: bool,
    instance: bool,
    recurrence: Option<Stamp>,
    cancelled: bool,
}

/// The events of `objects` that overlap the local day `[from, to)`. `seconds` turns a wall-clock
/// time into seconds since the epoch with the shell's time zone database, `offset` gives the local
/// clock's offset east of UTC. A repeating event, which the calendar store picked because it
/// occurs today, is placed at its own time of day on the date around today that overlaps it,
/// rather than by expanding its rule.
pub fn events(objects: &[String], (from, to): (i64, i64), seconds: impl Fn(&WallClock) -> Option<i64>, offset: impl Fn(i64) -> i64) -> Vec<Event> {
    let raws: Vec<Raw> = objects.iter().take(MAX_OBJECTS).filter(|o| o.len() <= MAX_OBJECT).flat_map(|o| parse(o)).collect();
    let today = (from + offset(from)).div_euclid(DAY);
    let at = |s: &Stamp, date: Date| -> Option<i64> {
        let time = s.time.unwrap_or(Time { hour: 0, minute: 0, second: 0, utc: false });
        if time.utc {
            return Some(days(date) * DAY + i64::from(time.hour * 3600 + time.minute * 60 + time.second));
        }
        let zone = if s.time.is_none() { None } else { s.zone.as_deref() };
        seconds(&WallClock { zone, year: date.year, month: date.month, day: date.day, hour: time.hour, minute: time.minute, second: time.second })
    };
    let overlaps = |begins: i64, ends: i64| if ends > begins { ends > from && begins < to } else { begins >= from && begins < to };
    let moved: Vec<(&str, i64)> = raws.iter().filter_map(|r| Some((r.uid.as_str(), r.recurrence.as_ref().and_then(|s| at(s, s.date))?))).collect();
    raws.iter()
        .filter(|r| !r.cancelled)
        .filter_map(|r| {
            let start = r.start.as_ref()?;
            let first = at(start, start.date)?;
            let length = match (&r.end, r.duration) {
                (Some(end), _) => at(end, end.date)?.saturating_sub(first),
                (None, Some(d)) => d,
                (None, None) if start.time.is_none() => DAY,
                (None, None) => 0,
            }
            .max(0);
            let begins = if r.repeats && !r.instance {
                let kept = |b: &i64| !moved.iter().any(|(uid, at)| !uid.is_empty() && *uid == r.uid && at == b);
                let found: Vec<i64> =
                    (-1..=1).filter_map(|k| at(start, civil(today + k))).filter(|b| overlaps(*b, b.saturating_add(length)) && kept(b)).collect();
                found.iter().find(|b| (from..to).contains(*b)).or(found.first()).copied()?
            } else {
                first
            };
            let ends = begins.saturating_add(length);
            overlaps(begins, ends).then(|| Event {
                title: r.summary.clone(),
                start: begins,
                end: ends.max(begins.saturating_add(1)),
                all_day: start.time.is_none(),
                location: r.location.clone(),
                url: r.url.clone(),
                notes: r.description.clone(),
            })
        })
        .collect()
}

fn parse(object: &str) -> Vec<Raw> {
    let mut found = Vec::new();
    let mut current: Option<Raw> = None;
    let mut nested = 0usize;
    for line in unfold(object) {
        let Some((name, params, value)) = property(&line) else { continue };
        match (name.to_ascii_uppercase().as_str(), value.to_ascii_uppercase().as_str()) {
            ("BEGIN", "VEVENT") if current.is_none() && nested == 0 => current = Some(Raw::default()),
            ("BEGIN", _) => nested += usize::from(current.is_some()),
            ("END", "VEVENT") if nested == 0 => found.extend(current.take()),
            ("END", _) => nested = nested.saturating_sub(1),
            _ if nested > 0 => {}
            (key, _) => {
                if let Some(raw) = current.as_mut() {
                    read(raw, key, params, value);
                }
            }
        }
    }
    found
}

fn read(raw: &mut Raw, key: &str, params: &str, value: &str) {
    match key {
        "UID" => raw.uid = text(value),
        "SUMMARY" => raw.summary = text(value),
        "LOCATION" => raw.location = text(value),
        "DESCRIPTION" => raw.description = text(value),
        "URL" => raw.url = text(value),
        "DTSTART" => raw.start = stamp(params, value),
        "DTEND" => raw.end = stamp(params, value),
        "DURATION" => raw.duration = duration(value),
        "RRULE" | "RDATE" => raw.repeats = true,
        "RECURRENCE-ID" => {
            raw.instance = true;
            raw.recurrence = stamp(params, value);
        }
        "STATUS" => raw.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
        _ => {}
    }
}

/// Lines with their continuations joined; a continuation starts with a space or a tab.
fn unfold(object: &str) -> Vec<Cow<'_, str>> {
    let mut lines: Vec<Cow<str>> = Vec::new();
    for line in object.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => {
                if last.len() + rest.len() <= MAX_OBJECT {
                    last.to_mut().push_str(rest);
                }
            }
            _ => lines.push(Cow::Borrowed(line)),
        }
    }
    lines
}

/// `NAME;PARAM=V;...:VALUE`, where a quoted parameter value may hold `:` and `;`.
fn property(line: &str) -> Option<(&str, &str, &str)> {
    let mut quoted = false;
    let colon = line.char_indices().find_map(|(ix, c)| match c {
        '"' => {
            quoted = !quoted;
            None
        }
        ':' if !quoted => Some(ix),
        _ => None,
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Some((name, params, value))
}

fn param<'a>(params: &'a str, key: &str) -> Option<&'a str> {
    params.split(';').find_map(|p| p.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.trim_matches('"')))
}

fn text(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if out.len() >= MAX_TEXT {
            break;
        }
        out.push(match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('n' | 'N') => '\n',
                Some(other) => other,
                None => break,
            },
            (c, false) => c,
        });
    }
    out
}

fn stamp(params: &str, value: &str) -> Option<Stamp> {
    let value = value.trim();
    let (date, time) = value.split_once(['T', 't']).map_or((value, None), |(d, t)| (d, Some(t)));
    let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u32>().ok()).flatten();
    let date = (date.len() == 8).then_some(date)?;
    let date = Date { year: i64::from(number(&date[..4])?), month: number(&date[4..6])?, day: number(&date[6..8])? };
    if !(1..=12).contains(&date.month) || !(1..=31).contains(&date.day) {
        return None;
    }
    let time = match time {
        None => None,
        Some(t) => {
            let (t, utc) = t.strip_suffix(['Z', 'z']).map_or((t, false), |t| (t, true));
            let t = (t.len() == 6).then_some(t)?;
            let time = Time { hour: number(&t[..2])?, minute: number(&t[2..4])?, second: number(&t[4..6])?, utc };
            Some((time.hour < 24 && time.minute < 60 && time.second <= 60).then_some(time)?)
        }
    };
    let all_day = time.is_none() || param(params, "VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE"));
    Some(Stamp { date, time: if all_day { None } else { time }, zone: param(params, "TZID").map(str::to_owned) })
}

/// `[+-]P[nW][nD][T[nH][nM][nS]]` in seconds.
fn duration(value: &str) -> Option<i64> {
    let value = value.trim();
    let (sign, rest) = match value.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, value.strip_prefix('+').unwrap_or(value)),
    };
    let rest = rest.strip_prefix(['P', 'p'])?;
    let (mut total, mut number, mut digits) = (0i64, 0i64, false);
    for c in rest.chars() {
        let unit = match c.to_ascii_uppercase() {
            'T' => continue,
            'W' => 7 * DAY,
            'D' => DAY,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            d if d.is_ascii_digit() => {
                number = number.checked_mul(10)?.checked_add(i64::from(d.to_digit(10)?))?;
                digits = true;
                continue;
            }
            _ => return None,
        };
        total = total.checked_add(number.checked_mul(unit)?)?;
        number = 0;
    }
    digits.then_some(sign * total)
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days(date: Date) -> i64 {
    let (m, d) = (i64::from(date.month), i64::from(date.day));
    let y = date.year - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil(days: i64) -> Date {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Date { year: yoe + era * 400 + i64::from(month <= 2), month, day }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: i64 = 20_430;

    fn utc(w: &WallClock) -> Option<i64> {
        let shift = match w.zone {
            Some("Europe/Berlin") | None => 3600,
            Some("UTC") => 0,
            Some(_) => return None,
        };
        Some(days(Date { year: w.year, month: w.month, day: w.day }) * DAY + i64::from(w.hour * 3600 + w.minute * 60 + w.second) - shift)
    }

    fn today(objects: &[&str]) -> Vec<(String, i64, i64, bool)> {
        let objects: Vec<String> = objects.iter().map(|o| o.replace('\n', "\r\n")).collect();
        let from = D * DAY - 3600;
        events(&objects, (from, from + DAY), utc, |_| 3600).into_iter().map(|e| (e.title, e.start - from, e.end - from, e.all_day)).collect()
    }

    fn date(days: i64) -> String {
        let d = civil(days);
        format!("{:04}{:02}{:02}", d.year, d.month, d.day)
    }

    #[test]
    fn civil_dates_round_trip() {
        for d in [-800_000, -1, 0, 59, 60, 11_016, D, 2_932_896] {
            assert_eq!(days(civil(d)), d);
        }
        assert_eq!(civil(0), Date { year: 1970, month: 1, day: 1 });
        assert_eq!(civil(11_016), Date { year: 2000, month: 2, day: 29 });
    }

    #[test]
    fn single_all_day_and_zoned_events_land_on_the_local_day() {
        let day = date(D);
        let rows = today(&[
            &format!(
                "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nSUMMARY:Stand\\, up\nDTSTART;TZID=Europe/Berlin:{day}T093000\nDTEND;TZID=Europe/Berlin:{day}T100000\nEND:VEVENT\nEND:VCALENDAR"
            ),
            &format!("BEGIN:VEVENT\nUID:b\nSUMMARY:Holiday\nDTSTART;VALUE=DATE:{day}\nEND:VEVENT"),
            &format!("BEGIN:VEVENT\nUID:c\nSUMMARY:Call\nDTSTART:{day}T120000Z\nDURATION:PT45M\nEND:VEVENT"),
            &format!("BEGIN:VEVENT\nUID:d\nSUMMARY:Yesterday\nDTSTART:{}T100000Z\nDTEND:{}T110000Z\nEND:VEVENT", date(D - 1), date(D - 1)),
            &format!("BEGIN:VEVENT\nUID:e\nSUMMARY:Off\nSTATUS:CANCELLED\nDTSTART:{day}T100000Z\nEND:VEVENT"),
        ]);
        assert_eq!(
            rows,
            [("Stand, up".into(), 9 * 3600 + 1800, 10 * 3600, false), ("Holiday".into(), 0, DAY, true), ("Call".into(), 13 * 3600, 13 * 3600 + 2700, false),]
        );
    }

    #[test]
    fn a_repeating_event_occurs_at_its_time_today_unless_one_occurrence_moved() {
        let first = date(D - 30);
        let rows = today(&[&format!(
            "BEGIN:VEVENT\nUID:r\nSUMMARY:Daily\nDTSTART;TZID=Europe/Berlin:{first}T080000\nDTEND;TZID=Europe/Berlin:{first}T081500\nRRULE:FREQ=DAILY\nBEGIN:VALARM\nSUMMARY:Alarm\nEND:VALARM\nEND:VEVENT"
        )]);
        assert_eq!(rows, [("Daily".into(), 8 * 3600, 8 * 3600 + 900, false)], "the alarm's summary is not the event's");
        let day = date(D);
        let moved = today(&[
            &format!("BEGIN:VEVENT\nUID:r\nSUMMARY:Daily\nDTSTART:{first}T070000Z\nRRULE:FREQ=DAILY\nEND:VEVENT"),
            &format!("BEGIN:VEVENT\nUID:r\nRECURRENCE-ID:{day}T070000Z\nSUMMARY:Daily, later\nDTSTART:{day}T150000Z\nDTEND:{day}T151500Z\nEND:VEVENT"),
        ]);
        assert_eq!(moved, [("Daily, later".into(), 16 * 3600, 16 * 3600 + 900, false)]);
        let yesterday = date(D - 1);
        let moved_in = today(&[
            &format!("BEGIN:VEVENT\nUID:r\nSUMMARY:Daily\nDTSTART:{first}T070000Z\nDURATION:PT15M\nRRULE:FREQ=DAILY\nEND:VEVENT"),
            &format!(
                "BEGIN:VEVENT\nUID:r\nRECURRENCE-ID:{yesterday}T070000Z\nSUMMARY:Yesterday's, today\nDTSTART:{day}T150000Z\nDTEND:{day}T151500Z\nEND:VEVENT"
            ),
        ]);
        assert_eq!(
            moved_in,
            [("Daily".into(), 8 * 3600, 8 * 3600 + 900, false), ("Yesterday's, today".into(), 16 * 3600, 16 * 3600 + 900, false)],
            "an occurrence moved in from another day leaves today's"
        );
        let late = today(&[&format!("BEGIN:VEVENT\nUID:l\nSUMMARY:Late\nDTSTART:{first}T233000Z\nDURATION:PT1H\nRRULE:FREQ=DAILY\nEND:VEVENT")]);
        assert_eq!(late, [("Late".into(), 1800, 1800 + 3600, false)], "an occurrence on the zone's previous date that falls on the local day");
        let spill = today(&[
            &format!("BEGIN:VEVENT\nUID:s\nSUMMARY:Night\nDTSTART:{first}T223000Z\nDURATION:PT2H\nRRULE:FREQ=DAILY\nEND:VEVENT"),
            &format!("BEGIN:VEVENT\nUID:s\nRECURRENCE-ID:{day}T223000Z\nSUMMARY:Night, earlier\nDTSTART:{day}T200000Z\nDURATION:PT1H\nEND:VEVENT"),
        ]);
        assert_eq!(
            spill,
            [("Night".into(), -1800, 5400, false), ("Night, earlier".into(), 21 * 3600, 22 * 3600, false)],
            "last night's occurrence still runs into today when tonight's moved"
        );
    }

    #[test]
    fn folded_lines_escapes_and_quoted_parameters_are_read() {
        let day = date(D);
        let rows =
            today(&[&format!("BEGIN:VEVENT\nSUMMARY:Long\n  title\\nnext\nLOCATION;ALTREP=\"https://a.test/x;y:z\":Room\nDTSTART:{day}T100000Z\nEND:VEVENT")]);
        assert_eq!(rows, [("Long title\nnext".into(), 11 * 3600, 11 * 3600 + 1, false)]);
    }

    #[test]
    fn malformed_and_oversized_objects_are_left_out() {
        let day = date(D);
        let big = format!("BEGIN:VEVENT\nSUMMARY:{}\nDTSTART:{day}T100000Z\nEND:VEVENT", "x".repeat(MAX_OBJECT));
        let rows = today(&[
            &big,
            "BEGIN:VEVENT\nSUMMARY:No start\nEND:VEVENT",
            &format!("BEGIN:VEVENT\nSUMMARY:Bad\nDTSTART:{day}T250000Z\nEND:VEVENT"),
            &format!("BEGIN:VEVENT\nSUMMARY:Zone\nDTSTART;TZID=Mars/Olympus:{day}T100000\nEND:VEVENT"),
            &format!("BEGIN:VEVENT\nSUMMARY:Huge\nDTSTART:{day}T100000Z\nDURATION:P99999999999999999999D\nEND:VEVENT"),
            "END:VEVENT\nBEGIN:VEVENT",
            "",
        ]);
        assert_eq!(rows, [("Huge".into(), 11 * 3600, 11 * 3600 + 1, false)], "a length it cannot read leaves a point in time");
        let long = format!("BEGIN:VEVENT\nSUMMARY:Long\nDTSTART:{day}T100000Z\nDURATION:P{}W\nEND:VEVENT", i64::MAX / (7 * DAY));
        assert_eq!(today(&[&long]).len(), 1, "a length near the limit does not overflow");
        assert_eq!(duration("-PT1H30M"), Some(-5400));
        assert_eq!(duration("P1W2DT3S"), Some(9 * DAY + 3));
        assert_eq!(duration("PT"), None);
    }
}

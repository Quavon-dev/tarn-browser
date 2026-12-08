// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Today's events from the calendar provider, read only, for the sidebar calendar (threat model
//! S36). `READ_CALENDAR` is asked for only when the user turns the calendar on.

use std::time::Duration;

use browser_core::calendar::{Access, Event};

const POLL: Duration = Duration::from_millis(100);

pub fn access() -> Access {
    match crate::host::call_int("calendarAccess") {
        Some(1) => Access::Granted,
        Some(2) => Access::Denied,
        Some(_) => Access::Unasked,
        None => Access::Unavailable,
    }
}

/// Shows the system's prompt and waits for the answer; called off the main thread.
pub fn request(done: Box<dyn FnOnce(bool) + Send>) {
    if crate::host::call_int("askCalendar") != Some(1) {
        return done(false);
    }
    loop {
        match crate::host::call_int("calendarAnswer") {
            Some(0) => std::thread::sleep(POLL),
            answer => return done(answer == Some(1)),
        }
    }
}

pub fn events(from: i64, to: i64) -> Vec<Event> {
    crate::host::call_text("calendarEvents", &[&from.to_string(), &to.to_string()]).map(|json| parse(&json)).unwrap_or_default()
}

pub fn utc_offset(at: i64) -> i64 {
    crate::host::call_string_int("calendarOffset", &at.to_string()).map_or(0, i64::from)
}

/// The rows `Calendars.events` writes: [title, start, end, all day, location, notes].
fn parse(json: &str) -> Vec<Event> {
    let Ok(serde_json::Value::Array(rows)) = serde_json::from_str(json) else { return Vec::new() };
    rows.iter()
        .filter_map(|row| {
            let [title, start, end, all_day, location, notes] = row.as_array()?.as_slice() else { return None };
            Some(Event {
                title: title.as_str()?.to_owned(),
                start: start.as_i64()?,
                end: end.as_i64()?,
                all_day: all_day.as_bool()?,
                location: location.as_str()?.to_owned(),
                url: String::new(),
                notes: notes.as_str()?.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_from_the_provider_become_events_and_malformed_ones_are_left_out() {
        let events = parse(r#"[["Standup",100,200,false,"Room 1","https://meet.example/x"],["Short",1],"no",["Holiday",0,86400,true,"",""]]"#);
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0],
            Event {
                title: "Standup".into(),
                start: 100,
                end: 200,
                all_day: false,
                location: "Room 1".into(),
                url: String::new(),
                notes: "https://meet.example/x".into()
            }
        );
        assert!(events[1].all_day);
        assert!(parse("not json").is_empty());
    }
}

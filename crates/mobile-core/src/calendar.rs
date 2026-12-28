// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Today's events under a phone's quick links or in a tablet's sidebar (threat model S36), read
//! off the shell's thread at most once a refresh while shown and kept only in memory.

use browser_core::calendar::{self, Access, Event, NONE_LEFT, PRIVATE, REFRESH_SECS, Reads, Row, TITLE, UNAVAILABLE, today};
use browser_core::toast::Tone;
use serde_json::{Value, json};
use store::Id;

use crate::clock::Change;
use crate::data::Platform;
use crate::device::Device;
use crate::session::{Out, Session, show};
use crate::shell::Shell;

const DENIED: &str = if cfg!(target_os = "ios") {
    "Tarn may not read your calendar. Allow it in the Settings app, under Tarn."
} else {
    "Tarn may not read your calendar. Allow it in Settings › Apps › Tarn › Permissions."
};
const NOT_SAVED: &str = "The calendar setting could not be saved.";

/// The events read for one profile and the system's last answer.
#[derive(Default)]
pub(crate) struct Calendar {
    reads: Reads,
    access: Option<(i64, Access)>,
}

impl Calendar {
    /// Whether the system is to be asked again what Tarn may read.
    fn asks(&self, at: i64) -> bool {
        self.access.is_none_or(|(read, _)| !(read..read + REFRESH_SECS).contains(&at))
    }

    fn reads(&self, profile: Id, at: i64) -> bool {
        matches!(self.access, Some((_, Access::Granted))) && self.reads.due(profile, at)
    }
}

fn now() -> i64 {
    browser_core::now() / 1000
}

impl<D: Platform> Shell<D> {
    fn calendar_home(&self) -> Option<Id> {
        self.model.profile().filter(|(private, _)| !private && !self.in_burner()).map(|(_, id)| id)
    }

    fn calendar_profile(&self) -> Option<Id> {
        self.calendar_home().filter(|id| calendar::shown(&self.core.disk, *id, false))
    }

    pub(crate) fn calendar_on(&self) -> bool {
        self.calendar_profile().is_some()
    }

    /// Whether the calendar can be turned on here: the device has one and the space is not private.
    pub(crate) fn calendar_offered(&self) -> bool {
        self.calendar_home().is_some() && D::Device::calendar_access() != Access::Unavailable
    }

    /// Turns the calendar on or off in the profile shown; the system asks the user the first time it is on.
    pub(crate) fn set_calendar(&mut self, on: bool) {
        let access = D::Device::calendar_access();
        let saved = match self.calendar_home() {
            None => Err(PRIVATE),
            Some(_) if on && access == Access::Unavailable => Err(UNAVAILABLE),
            Some(id) => self.core.disk.set_calendar(id, on).map_err(|_| NOT_SAVED),
        };
        self.calendar = Calendar::default();
        match saved {
            Err(why) => self.toast_as(Tone::Warning, why.into()),
            Ok(()) if on && access == Access::Unasked => self.ask_calendar(),
            Ok(()) => {}
        }
    }

    fn ask_calendar(&self) {
        self.off_thread(|| {
            D::Device::ask_calendar();
            |s: &mut Self| s.calendar = Calendar::default()
        });
    }

    fn calendar_rows(&self, profile: Id) -> Option<Vec<Row>> {
        self.calendar.reads.rows(profile, now(), D::Device::calendar_offset)
    }

    /// Reads the events again once they are due, and forgets them where the calendar is off.
    fn follow_calendar(&mut self) {
        let Some(profile) = self.calendar_profile() else {
            self.calendar = Calendar::default();
            return;
        };
        let at = now();
        if self.calendar.asks(at) {
            self.calendar.access = Some((at, D::Device::calendar_access()));
        }
        if !self.calendar.reads(profile, at) {
            return;
        }
        self.calendar.reads.start();
        let (from, to) = today(at, D::Device::calendar_offset);
        self.off_thread(move || {
            let found: Vec<Event> = D::Device::calendar_events(from, to);
            move |s: &mut Self| s.calendar.reads.finish(profile, at, found)
        });
    }
}

/// Whether the place the calendar has is on screen: the sidebar, or else a phone's start page.
fn seen<D: Platform>(session: &Session<D>) -> bool {
    let s = &session.shell;
    session.setup.is_none() && if s.sidebar_layout { s.sidebar_docked() } else { crate::state::empty(s) }
}

/// Follows every answer that may have changed what shows.
pub(crate) fn follow<D: Platform>(session: &mut Session<D>) {
    if seen(session) || !session.shell.calendar_on() {
        session.shell.follow_calendar();
    }
}

/// Whether time alone made the events on screen due.
pub(crate) fn due<D: Platform>(session: &Session<D>) -> bool {
    let (calendar, at) = (&session.shell.calendar, now());
    seen(session) && session.shell.calendar_profile().is_some_and(|profile| calendar.asks(at) || calendar.reads(profile, at))
}

pub(crate) fn part<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let shown = |note: Option<&str>, ask: Option<Value>, rows: Vec<Value>| json!({ "shown": true, "title": TITLE, "note": note, "ask": ask, "rows": rows });
    let hidden = json!({ "shown": false });
    let Some(profile) = s.calendar_profile().filter(|_| seen(session)) else { return hidden };
    match s.calendar.access.map(|(_, access)| access) {
        None | Some(Access::Unavailable) => hidden,
        Some(Access::Unasked) => shown(None, Some(json!({ "label": "Allow Calendar Access", "call": { "do": "calendar", "act": "ask" } })), Vec::new()),
        Some(Access::Denied) => shown(Some(DENIED), None, Vec::new()),
        Some(Access::Granted) => match s.calendar_rows(profile) {
            None => shown(None, None, Vec::new()),
            Some(rows) if rows.is_empty() => shown(Some(NONE_LEFT), None, Vec::new()),
            Some(rows) => shown(None, None, rows.into_iter().map(row).collect()),
        },
    }
}

fn row(row: Row) -> Value {
    let join = row
        .link
        .map(|url| json!({ "label": "Join", "spoken": format!("Join {}", row.title), "call": { "do": "calendar", "act": "join", "url": url.as_str() } }));
    json!({ "title": row.title, "time": row.time, "now": row.now, "join": join })
}

pub(crate) fn run<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let s = &session.shell;
    let Some(profile) = s.calendar_profile() else { return Out::default() };
    match call["act"].as_str() {
        Some("ask") => {
            s.ask_calendar();
            Out::of(Change::Nothing)
        }
        Some("join") => {
            let mut links = s.calendar_rows(profile).unwrap_or_default().into_iter().filter_map(|row| row.link);
            let Some(url) = links.find(|url| call["url"] == url.as_str()) else { return Out::default() };
            session
                .done(|s| {
                    s.new_tab(Some(url.as_str()));
                })
                .ask(show("page"))
        }
        _ => Out::default(),
    }
}

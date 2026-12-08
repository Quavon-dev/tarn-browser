// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar calendar on the Native Shell clients (threat model S36): today's events from the
//! system's calendar store, read off the main thread at most once a refresh while shown and kept
//! only in the window's memory.

use std::sync::mpsc;
use std::time::Duration;

use browser_core::calendar::{Access, Event, NONE_LEFT, PRIVATE, REFRESH_SECS, Reads, Row, TITLE, UNAVAILABLE, today};
use nsh_core::prelude::*;
use store::{Id, Store};
use url::Url;

use crate::controls::{icon_button, label, pill, small_label};
use crate::icons;
use crate::theme::Theme;
use crate::toolbar::small;

const POLL: Duration = Duration::from_millis(100);
const NOT_SAVED: &str = "The calendar setting could not be saved.";

/// The client's calendar store.
pub struct Source {
    pub access: fn() -> Access,
    /// Shows the system's prompt; the answer may arrive on any thread.
    pub request: fn(Box<dyn FnOnce(bool) + Send>),
    /// Blocks: called off the main thread.
    pub events: fn(i64, i64) -> Vec<Event>,
    /// Seconds the local clock is east of UTC at a moment.
    pub utc_offset: fn(i64) -> i64,
    /// Where the user allows Tarn again after refusing.
    pub denied: &'static str,
}

/// One window's calendar: the events read for it and the system's last answer.
#[derive(Clone, Copy)]
pub struct Calendar {
    reads: Stored<Reads>,
    access: Signal<Option<(i64, Access)>>,
    tick: Signal<u64>,
}

impl Default for Calendar {
    fn default() -> Self {
        Self::new()
    }
}

fn now() -> i64 {
    browser_core::now() / 1000
}

/// Runs `then` on the main thread with what `work` sends from another thread.
fn on_main<T: Send + 'static>(work: impl FnOnce(mpsc::Sender<T>) + Send + 'static, then: impl FnOnce(T) + 'static) {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || work(tx));
    Owner::detached().run(|| {
        drop(spawn(async move {
            loop {
                timer(POLL).await;
                match rx.try_recv() {
                    Ok(value) => return then(value),
                    Err(mpsc::TryRecvError::Disconnected) => return,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
        }))
    });
}

impl Calendar {
    pub fn new() -> Self {
        Self { reads: stored(Reads::default()), access: signal(None), tick: signal(0) }
    }

    /// Drops the events read and the system's answer, so the calendar draws afresh.
    pub fn forget(self) {
        self.reads.replace(Reads::default());
        self.access.set(None);
        self.tick.update(|t| *t += 1);
    }

    fn access(self, source: &'static Source, at: i64) -> Access {
        match self.access.get_untracked() {
            Some((read, access)) if (read..read + REFRESH_SECS).contains(&at) => access,
            _ => {
                let access = (source.access)();
                self.access.set(Some((at, access)));
                access
            }
        }
    }

    /// Asks the system for access; the calendar draws again with its answer.
    pub fn ask(self, source: &'static Source) {
        let request = source.request;
        on_main(
            move |tx| {
                request(Box::new(move |granted| {
                    tx.send(granted).ok();
                }))
            },
            move |_| self.forget(),
        );
    }

    fn read(self, source: &'static Source, profile: Id, at: i64) {
        self.reads.with(Reads::start);
        let (from, to) = today(at, source.utc_offset);
        let events = source.events;
        on_main(
            move |tx| drop(tx.send(events(from, to))),
            move |found| {
                self.reads.with(|r| r.finish(profile, at, found));
                self.tick.update(|t| *t += 1);
                Owner::detached().run(|| {
                    drop(spawn(async move {
                        timer(Duration::from_secs(REFRESH_SECS as u64)).await;
                        self.tick.update(|t| *t += 1);
                    }))
                });
            },
        );
    }

    /// Turns the calendar on or off in `profile`; `Ok(true)` when the system has not asked the
    /// user yet, so the shell calls `ask` next. The error is the notice to show.
    pub fn set(self, source: &'static Source, store: &Store, profile: Id, private: bool, on: bool) -> Result<bool, &'static str> {
        if private {
            return Err(PRIVATE);
        }
        if on && (source.access)() == Access::Unavailable {
            return Err(UNAVAILABLE);
        }
        store.set_calendar(profile, on).map_err(|_| NOT_SAVED)?;
        self.forget();
        Ok(on && (source.access)() == Access::Unasked)
    }
}

/// Today's events under a "Today" heading while `profile` gives the profile shown with the
/// calendar on; `open` opens a meeting link as a link tab.
pub fn section(source: &'static Source, calendar: Calendar, profile: impl Fn() -> Option<Id> + 'static, open: impl Fn(Url) + Copy + 'static) -> AnyElement {
    dynamic(move || {
        calendar.tick.with(|_| ());
        let Some(profile) = profile() else {
            untracked(|| calendar.reads.replace(Reads::default()));
            return None;
        };
        let at = now();
        let body = match untracked(|| calendar.access(source, at)) {
            Access::Unavailable => return None,
            Access::Unasked => view().px(px(10.)).child(pill("Allow Calendar Access", move || calendar.ask(source))).into_element(),
            Access::Denied => view().px(px(10.)).child(small(source.denied)).into_element(),
            Access::Granted => {
                if untracked(|| calendar.reads.with(|r| r.due(profile, at))) {
                    untracked(|| calendar.read(source, profile, at));
                }
                match untracked(|| calendar.reads.with(|r| r.rows(profile, at, source.utc_offset))) {
                    None => view().into_element(),
                    Some(rows) if rows.is_empty() => view().px(px(10.)).child(small(NONE_LEFT)).into_element(),
                    Some(rows) => {
                        view().flex_col().children(rows.into_iter().map(|row| event_row(row, open).into_element()).collect::<Vec<_>>()).into_element()
                    }
                }
            }
        };
        let header = view().h(px(Theme::tab_row())).pl(px(10.)).items_center().flex_row().child(small_label(TITLE));
        Some(view().flex_col().pb_2().child(header).child(body))
    })
}

fn event_row(row: Row, open: impl Fn(Url) + Copy + 'static) -> View {
    let time = small(row.time).w(px(76.)).flex_none();
    let time = if row.now { time.text_color(Theme::accent) } else { time };
    view()
        .min_h(px(Theme::tab_row()))
        .pl(px(10.))
        .pr_1()
        .flex_row()
        .items_center()
        .gap_2()
        .child(time)
        .child(label(row.title).flex_1().truncate())
        .children(row.link.map(|url| icon_button(icons::icon(icons::ARROW_UP_RIGHT, 14.), "Join", move || open(url.clone()))))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU8, Ordering};

    use super::*;

    static ACCESS: AtomicU8 = AtomicU8::new(0);

    fn access() -> Access {
        [Access::Unasked, Access::Granted, Access::Denied, Access::Unavailable][usize::from(ACCESS.load(Ordering::Relaxed))]
    }

    static SOURCE: Source = Source { access, request: |_| {}, events: |_, _| Vec::new(), utc_offset: |_| 0, denied: "denied" };

    #[test]
    fn the_switch_is_refused_in_a_private_space_or_without_a_store_and_asks_only_an_unasked_system() {
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "u1", false).unwrap().id;
        let calendar = Calendar::new();
        assert_eq!(calendar.set(&SOURCE, &store, profile, true, true), Err(PRIVATE));
        ACCESS.store(3, Ordering::Relaxed);
        assert_eq!(calendar.set(&SOURCE, &store, profile, false, true), Err(UNAVAILABLE));
        assert!(!store.calendar_on(profile).unwrap(), "nothing turned on");
        ACCESS.store(1, Ordering::Relaxed);
        assert_eq!(calendar.set(&SOURCE, &store, profile, false, true), Ok(false), "a granted system is not asked");
        assert!(store.calendar_on(profile).unwrap());
        ACCESS.store(0, Ordering::Relaxed);
        assert_eq!(calendar.set(&SOURCE, &store, profile, false, true), Ok(true), "an unasked system shows its prompt");
        assert_eq!(calendar.set(&SOURCE, &store, profile, false, false), Ok(false), "turning it off asks nothing");
        assert!(!store.calendar_on(profile).unwrap());
    }
}

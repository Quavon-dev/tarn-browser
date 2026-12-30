// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the sidebar shows between the Favorites and the tabs: today's events, the assistant's
//! latest chats and the profile's bookmarks.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use browser_core::bookmarks::{self as marks, Place, SidebarFolders, SidebarRow, sidebar_rows, title_or_host};
use browser_core::calendar::{self, Event, REFRESH_SECS, Reads};
use browser_core::prefs::{SIDEBAR_BOOKMARKS, SIDEBAR_CHATS, Switch};
use browser_core::sidebar::ChatList;
use platform::calendar::{self as system, Access};
use store::Id;

use super::*;
use crate::keys::Command;
use crate::library::Shelf;
use crate::library::view::mark_icon;
use crate::menus::{Entry, Item as MenuItem, command_item};
#[cfg(not(test))]
use crate::state::now;

#[cfg(test)]
thread_local!(static CLOCK: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) });

#[cfg(test)]
fn now() -> i64 {
    CLOCK.get().unwrap_or_else(crate::state::now)
}

/// Sets this test's calendar to nine in the morning.
#[cfg(test)]
pub fn at_nine() {
    CLOCK.set(Some((calendar::today(crate::state::now() / 1000, system::utc_offset).0 + 9 * 3600) * 1000));
}

enum Answer {
    Events(Id, i64, Vec<Event>),
    Access,
}

/// A bookmark's row held by the pointer.
#[derive(Clone, Copy)]
struct HeldMark {
    id: Id,
    of: Option<(bool, Id)>,
    /// Where on the row it was pressed, and the row's size.
    grab: [f32; 2],
    size: [f32; 2],
    /// Where layout has the row's top, which moves as the sidebar scrolls.
    top: f32,
    at: [f32; 2],
    lifted: bool,
    onto: Option<Onto>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Onto {
    /// The section's header: first of all.
    Top,
    Row(Id, Place),
}

pub struct Contents {
    chats: RefCell<ChatList>,
    chats_folded: bool,
    bookmarks_open: bool,
    /// The downloads' list over the footer.
    pub downloads: bool,
    today_open: bool,
    /// The title and time of the event picked on the time line.
    pub event: Option<(String, String)>,
    folders: SidebarFolders,
    held: Option<HeldMark>,
    /// The profile whose calendar shows. Its events stay in memory and go with it.
    profile: Option<Id>,
    reads: Reads,
    access: Option<(i64, Access)>,
    answers: (Sender<Answer>, Receiver<Answer>),
}

impl Default for Contents {
    fn default() -> Self {
        Contents {
            chats: RefCell::default(),
            chats_folded: false,
            bookmarks_open: false,
            downloads: false,
            today_open: false,
            event: None,
            folders: SidebarFolders::default(),
            held: None,
            profile: None,
            reads: Reads::default(),
            access: None,
            answers: channel(),
        }
    }
}

impl Contents {
    fn forget_calendar(&mut self) {
        (self.profile, self.reads, self.access, self.event) = (None, Reads::default(), None, None);
    }
}

impl State {
    /// Turns the calendar on or off in the shown profile; turning it on asks the system for access.
    pub fn set_calendar(&mut self, on: bool) {
        let Some((private, profile)) = self.model.profile() else { return };
        if private {
            return self.show_toast(calendar::PRIVATE);
        }
        if on && !system::available() {
            return self.show_toast(calendar::UNAVAILABLE);
        }
        if self.core.disk.set_calendar(profile, on).is_err() {
            return;
        }
        self.each_window(|s| s.bar.contents.forget_calendar());
        if on {
            self.ask_calendar();
        }
    }

    pub fn calendar_on(&self) -> bool {
        self.model.profile().is_some_and(|(private, profile)| calendar::shown(&self.core.disk, profile, private))
    }

    fn ask_calendar(&self) {
        let (answers, waker) = (self.bar.contents.answers.0.clone(), self.engine.waker.clone());
        system::request(move |_| {
            answers.send(Answer::Access).ok();
            if let Some(wake) = waker {
                wake();
            }
        });
    }

    /// Keeps today's events up to date while the sidebar shows them; true when they changed, and how
    /// long until they do.
    pub fn poll_contents(&mut self) -> (bool, Option<Duration>) {
        let profile = self.model.profile();
        self.bar.contents.folders.shown(profile);
        let mut changed = false;
        while let Ok(answer) = self.bar.contents.answers.1.try_recv() {
            changed = true;
            match answer {
                Answer::Events(profile, at, events) => self.bar.contents.reads.finish(profile, at, events),
                Answer::Access => self.each_window(|s| s.bar.contents.access = None),
            }
        }
        let Some((_, profile)) = profile.filter(|_| self.sidebar_shows() && self.calendar_on()) else {
            changed |= self.bar.contents.profile.is_some();
            self.bar.contents.forget_calendar();
            return (changed, None);
        };
        let at = now() / 1000;
        let c = &mut self.bar.contents;
        changed |= c.profile.replace(profile) != Some(profile);
        if c.access.is_none_or(|(asked, _)| !(asked..asked + REFRESH_SECS).contains(&at)) {
            c.access = Some((at, system::access()));
            changed = true;
        }
        if c.access.is_some_and(|(_, access)| access == Access::Granted) && c.reads.due(profile, at) {
            c.reads.start();
            let (answers, waker) = (c.answers.0.clone(), self.engine.waker.clone());
            std::thread::spawn(move || {
                let (from, to) = calendar::today(at, system::utc_offset);
                let events = system::events(from, to).into_iter().map(event).collect();
                answers.send(Answer::Events(profile, at, events)).ok();
                if let Some(wake) = waker {
                    wake();
                }
            });
        }
        (changed, Some(Duration::from_secs(REFRESH_SECS as u64)))
    }

    pub fn toggle_today(&mut self, tx: &mut Tx) {
        self.bar.contents.today_open ^= true;
        if self.still() {
            tx.instant();
        }
    }

    /// Carries bookmark `id` through the section; whether its row is lifted.
    fn hold_mark(&mut self, id: Id, d: &Drag) -> bool {
        const SLOP: f32 = 4.0;
        let at = d.window_point();
        let of = self.model.profile();
        match d.phase {
            Phase::Down => {
                let grab = [d.start_x, d.start_y];
                self.bar.contents.held = Some(HeldMark { id, of, grab, size: [d.w, d.h], top: at[1] - d.start_y, at, lifted: false, onto: None });
                false
            }
            Phase::Move => {
                let Some(mut held) = self.bar.contents.held.filter(|h| h.id == id) else { return false };
                held.at = at;
                held.lifted |= d.dx.abs() > SLOP || d.dy.abs() > SLOP;
                held.onto = if held.lifted { self.mark_onto(&held) } else { None };
                self.bar.contents.held = Some(held);
                held.lifted
            }
            Phase::Up => {
                let Some(held) = self.bar.contents.held.take().filter(|h| h.id == id) else { return false };
                let (store, rows) = (self.core.store(self.model.private()), self.bookmarks());
                match held.onto.filter(|_| !d.cancelled() && held.of == of) {
                    Some(Onto::Top) => marks::to_top(store, &rows, id),
                    Some(Onto::Row(on, place)) => marks::drop_bookmark(store, &rows, id, on, place),
                    None => false,
                };
                held.lifted
            }
        }
    }

    /// Where a held bookmark would land: on the header or a row, but never inside itself.
    fn mark_onto(&self, held: &HeldMark) -> Option<Onto> {
        let y = held.at[1];
        let all = self.bookmarks();
        let rows = sidebar_rows(&all, self.bar.contents.folders.open());
        let own = rows.iter().position(|r| matches!(r, SidebarRow::Mark { bookmark, .. } if bookmark.id == held.id))?;
        let at = own as f32 + (y - held.top) / (held.size[1] + size::row_gap());
        if (-1.0..0.0).contains(&at) {
            return Some(Onto::Top);
        }
        let over = usize::try_from(at.floor() as i64).ok()?;
        let SidebarRow::Mark { bookmark, .. } = rows.get(over)? else { return None };
        let share = at.fract() * (held.size[1] + size::row_gap()) / held.size[1];
        let place = marks::drop_place(bookmark.url.is_none(), marks::children_below(&rows)[over], share);
        (!marks::subtree(&all, held.id).contains(&bookmark.id)).then_some(Onto::Row(bookmark.id, place))
    }

    fn show_chat(&mut self, id: Id) {
        self.show_assistant(true);
        self.open_chat(id);
    }
}

impl State {
    /// Events for the pictures and tests of the calendar: title, start and length in minutes, link.
    pub fn demo_calendar(&mut self, events: &[(&str, i64, i64, &str)]) {
        let (Some((_, profile)), at) = (self.model.profile(), now() / 1000) else { return };
        self.core.disk.set_calendar(profile, true).ok();
        let c = &mut self.bar.contents;
        (c.profile, c.access) = (Some(profile), Some((at, Access::Granted)));
        c.reads.start();
        let event = |(title, start, long, url): &(&str, i64, i64, &str)| {
            let start = at + start * 60;
            Event { title: (*title).into(), start, end: start + long * 60, url: (*url).into(), ..Event::default() }
        };
        c.reads.finish(profile, at, events.iter().map(event).collect());
    }
}

fn event(e: system::Event) -> Event {
    Event { title: e.title, start: e.start, end: e.end, all_day: e.all_day, location: e.location, url: e.url, notes: e.notes }
}

/// The sections that have something to show, in today's order.
pub fn view(s: &State, p: &Palette) -> Vec<El> {
    [agenda(s, p), chats(s, p), bookmarks(s, p)].into_iter().flatten().collect()
}

fn section(key: &str) -> El {
    col().key(key.to_owned()).gap(size::row_gap())
}

fn name(label: &str, p: &Palette) -> El {
    text(label.to_owned()).font(type_::LABEL).color(p.ink_faint)
}

/// A section's name, which folds it, with its own button at the end.
fn header(key: &'static str, label: &'static str, open: bool, flip: fn(&mut State), menu: fn(&mut State, &mut Tx), p: &Palette) -> El {
    let turn = if open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
    row()
        .key(key)
        .role("button")
        .label(format!("{label}, {}", if open { "shown" } else { "folded" }))
        .focusable(true)
        .hover_group()
        .h(size::row())
        .px(space::S4)
        .gap(space::S2)
        .radius(radius::row())
        .center_y()
        .hover_fill(p.hover)
        .on_press(move |s: &mut State| flip(s))
        .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| menu(s, tx))
        .child(name(label, p))
        .child(glyph("chevron-right", 11.0, p.ink_faint).rotate(turn))
        .child(spacer())
}

pub fn hide_menu(s: &mut State, anchor: &'static str, hide: &'static str, switch: Switch, first: Option<Command>, tx: &mut Tx) {
    let mut entries: Vec<Entry> = first.map(|c| command_item(s, c)).into_iter().collect();
    entries.push(Entry::Item(MenuItem::new("hide", hide).icon("eye-off")));
    entries.push(Entry::Separator);
    entries.push(command_item(s, Command::Settings));
    crate::menus::open(s, tx, anchor, Side::Bottom, Align::Start, 240.0, entries, move |s, id, tx| {
        if id == "hide" { s.set_switch(switch, false) } else { crate::menus::run_item(s, id, tx) }
    });
}

fn agenda(s: &State, p: &Palette) -> Option<El> {
    let c = &s.bar.contents;
    let (profile, (_, access)) = (c.profile?, c.access?);
    let note = |words: &str| text(words.to_owned()).font(type_::LABEL).color(p.ink_muted).px(space::S4).pb(space::S3);
    let out = section("calendar").child(row().h(size::row()).px(space::S4).center_y().child(name(calendar::TITLE, p)));
    Some(match access {
        Access::Unavailable => return None,
        Access::Denied => out.child(note(calendar::DENIED)),
        Access::Unasked => out.child(
            row()
                .key("calendar-allow")
                .role("button")
                .label("Allow Calendar Access")
                .focusable(true)
                .h(size::BUTTON)
                .mx(space::S4)
                .radius(radius::CONTROL)
                .center()
                .fill(p.hover)
                .hover_fill(p.press)
                .on_press(|s: &mut State| s.ask_calendar())
                .child(text("Allow Calendar Access").font(type_::LABEL).color(p.ink)),
        ),
        Access::Granted => {
            let at = now() / 1000;
            let Some((rows, line)) = c.reads.rows(profile, at, system::utc_offset).zip(c.reads.time_line(profile, at, system::utc_offset)) else {
                return Some(out);
            };
            let panel = c.today_open.then(|| today::panel(&rows, &line, today::shown(&rows, c.event.as_ref(), &line), s.still(), p));
            section("calendar").child(today::row(s, &rows, &line, c.today_open, p)).children(panel)
        }
    })
}

fn chats(s: &State, p: &Palette) -> Option<El> {
    if !SIDEBAR_CHATS.on(&s.core.disk) {
        return None;
    }
    let mut list = s.bar.contents.chats.borrow_mut();
    let rows = list.rows(&s.model, &s.core, now())?;
    let open = !s.bar.contents.chats_folded;
    let shown = s.assistant.session.as_ref().filter(|_| s.assistant.open).and_then(|chat| chat.chat());
    let new = row_button("sidebar-new-chat".into(), "New Chat", "square-pen", p).focusable(true).on_press(|s: &mut State| {
        s.show_assistant(true);
        s.new_chat();
    });
    let flip = |s: &mut State| s.bar.contents.chats_folded ^= true;
    let menu = |s: &mut State, tx: &mut Tx| hide_menu(s, "chats-header", "Hide Chats in Sidebar", SIDEBAR_CHATS, None, tx);
    let head = header("chats-header", "Chats", open, flip, menu, p).child(new);
    let rows = rows.iter().filter(|_| open).map(|chat| {
        let (id, on) = (chat.id, shown == Some(chat.id));
        let words = browser_core::text::bounded_title(&chat.title);
        sidebar_row(s, format!("chat-{id}"), words.clone(), glyph("sparkles", 14.0, p.ink_muted), title(words, on, p), on, p)
            .role("button")
            .on_press(move |s: &mut State| s.show_chat(id))
            .child(text(chat.when.clone()).font(type_::LABEL).color(p.ink_faint))
    });
    Some(section("chats").child(head).children(rows))
}

fn bookmarks(s: &State, p: &Palette) -> Option<El> {
    let marks = s.bookmarks();
    if marks.is_empty() || !SIDEBAR_BOOKMARKS.on(&s.core.disk) {
        return None;
    }
    let open = s.bar.contents.bookmarks_open;
    let manage =
        row_button("manage-bookmarks".into(), "Manage Bookmarks", "bookmark", p).focusable(true).on_press(|s: &mut State| s.show_shelf(Shelf::Bookmarks));
    let flip = |s: &mut State| s.bar.contents.bookmarks_open ^= true;
    let menu = |s: &mut State, tx: &mut Tx| {
        hide_menu(s, "bookmarks-header", "Hide Bookmarks in Sidebar", SIDEBAR_BOOKMARKS, Some(Command::ShowBookmarks), tx);
    };
    let onto = s.bar.contents.held.and_then(|h| h.onto);
    let mut head = header("bookmarks-header", "Bookmarks", open, flip, menu, p).child(manage);
    if onto == Some(Onto::Top) {
        head = head.fill(p.press);
    }
    let rows = if open { sidebar_rows(&marks, s.bar.contents.folders.open()) } else { Vec::new() };
    let rows = rows.into_iter().map(|r| match r {
        SidebarRow::Mark { bookmark, depth, open } => {
            let id = bookmark.id;
            let build = |key: String, depth| {
                let (lead, words) = match &bookmark.url {
                    Some(url) => (mark_icon(s, url, "bookmark", p), title_or_host(&bookmark.title, url)),
                    None => (glyph(if open { "folder-open" } else { "folder" }, 15.0, p.ink_muted), bookmark.title.clone()),
                };
                bookmark_row(s, key, browser_core::text::bounded_title(&words), lead, depth, p)
            };
            let lifted = s.bar.contents.held.is_some_and(|h| h.lifted && h.id == id).then(|| build("lifted".into(), 0));
            let row = build(format!("bookmark-{id}"), depth).on_press(move |s: &mut State| match &bookmark.url {
                Some(url) => s.new_tab(url),
                None => s.bar.contents.folders.toggle(id),
            });
            held_mark(s, row, id, p, lifted)
        }
        SidebarRow::More { folder, depth, hidden } => {
            let key = format!("bookmark-more-{}", folder.unwrap_or_default());
            bookmark_row(s, key, format!("{hidden} more in the Library"), glyph("bookmark", 14.0, p.ink_faint), depth, p).on_press(move |s: &mut State| {
                s.show_shelf(Shelf::Bookmarks);
                s.open_folder(folder);
            })
        }
    });
    Some(section("bookmarks").child(head).children(rows))
}

fn bookmark_row(s: &State, key: String, words: String, lead: El, depth: usize, p: &Palette) -> El {
    sidebar_row(s, key, words.clone(), lead, title(words, false, p), false, p).role("button").ml(depth as f32 * INDENT)
}

/// The drag of a bookmark's row: a copy follows the pointer, and a line, or the folder lit up,
/// shows where it lands.
fn held_mark(s: &State, r: El, id: Id, p: &Palette, lifted: Option<El>) -> El {
    let r = r.on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| if s.hold_mark(id, d) { tx.animated() } else { tx.instant() }).on_layout(
        move |s: &mut State, r: [f32; 4]| {
            if let Some(held) = s.bar.contents.held.as_mut().filter(|h| h.id == id) {
                held.top = r[1];
            }
        },
    );
    let Some(held) = s.bar.contents.held.filter(|h| h.lifted) else { return r };
    let ([x, y], [w, h]) = (held.at, held.size);
    if let Some(lifted) = lifted {
        let copy = lifted.a11y_hidden().absolute(x - held.grab[0], y - held.grab[1]).size(w, h).motion(motion::INSTANT);
        return r.opacity(0.4).portal(DRAGGED, design::held(copy, s.drawn_dark.get()));
    }
    let line = |y: f32| el().absolute(space::S4, y).size(w - 2.0 * space::S4, 2.0).radius(1.0).fill(p.accent);
    let gap = size::row_gap() / 2.0 + 1.0;
    match held.onto {
        Some(Onto::Row(on, Place::Into)) if on == id => r.fill(p.press),
        Some(Onto::Row(on, Place::Before)) if on == id => r.child(line(-gap)),
        Some(Onto::Row(on, _)) if on == id => r.child(line(h + gap - 2.0)),
        _ => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn events_go_with_the_calendar_and_a_private_space_never_shows_them() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap().1;
        assert!(!s.calendar_on(), "off until the user turns it on");
        let fill = |s: &mut State| {
            let c = &mut s.bar.contents;
            c.profile = Some(profile);
            c.reads.start();
            c.reads.finish(profile, 0, vec![Event { title: "Call".into(), start: 0, end: i64::MAX, all_day: true, ..Event::default() }]);
        };
        let kept = |s: &State| s.bar.contents.reads.rows(profile, 0, |_| 0).is_some();
        fill(&mut s);
        assert!(kept(&s));
        s.poll_contents();
        assert!(!kept(&s) && s.bar.contents.profile.is_none(), "nothing stays while it is off");
        s.core.disk.set_calendar(profile, true).unwrap();
        s.poll_contents();
        assert!(s.calendar_on() && s.bar.contents.profile == Some(profile));
        fill(&mut s);
        s.private_space();
        assert!(!s.calendar_on());
        s.poll_contents();
        assert!(!kept(&s) && s.bar.contents.profile.is_none());
    }
}

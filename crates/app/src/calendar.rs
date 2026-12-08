// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::calendar::{DENIED, Event, NONE_LEFT, REFRESH_SECS, Row, TITLE, agenda, shown, today};
use browser_core::toast::Tone;
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, actions, div, prelude::FluentBuilder, px,
};
use platform::calendar::Access;
use store::Id;
use ui::controls::{Type, button, icon_button, tab_stop, tooltip};
use ui::icon::Icon;
use ui::text::OneLine;
use ui::theme::{TEXT_SMALL, Theme, type_scale};

use crate::browser::Browser;

actions!(tarn, [ToggleSidebarCalendar]);

/// Events read from the system for one profile, kept in memory while the calendar is shown,
/// with the profile's switch and the system's answer so drawing the sidebar asks neither.
#[derive(Default)]
pub(crate) struct Cache {
    profile: Option<Id>,
    read_at: i64,
    events: Vec<Event>,
    reading: bool,
    shown: Option<(Id, u64, bool)>,
    access: Option<(i64, Access)>,
}

impl Cache {
    fn stale(&self, profile: Id, now: i64) -> bool {
        !self.reading && (self.profile != Some(profile) || !(self.read_at..self.read_at + REFRESH_SECS).contains(&now))
    }

    fn access(&mut self, now: i64) -> Access {
        match self.access {
            Some((at, access)) if (at..at + REFRESH_SECS).contains(&now) => access,
            _ => {
                let access = platform::calendar::access();
                self.access = Some((now, access));
                access
            }
        }
    }

    fn rows(&self, profile: Id, now: i64) -> Option<Vec<Row>> {
        (self.profile == Some(profile)).then(|| agenda(&self.events, now, platform::calendar::utc_offset))
    }
}

fn forget_calendar(b: &mut Browser, cx: &mut Context<Browser>) {
    *b.calendar.borrow_mut() = Cache::default();
    cx.notify();
}

fn from_platform(e: platform::calendar::Event) -> Event {
    Event { title: e.title, start: e.start, end: e.end, all_day: e.all_day, location: e.location, url: e.url, notes: e.notes }
}

impl Browser {
    fn calendar_profile(&self) -> Option<Id> {
        let (private, profile) = self.model.profile()?;
        let rev = self.core.disk.settings_changes();
        let mut cache = self.calendar.borrow_mut();
        let on = match cache.shown {
            Some((p, r, on)) if p == profile && r == rev => on,
            _ => {
                let on = shown(&self.core.disk, profile, private);
                cache.shown = Some((profile, rev, on));
                on
            }
        };
        on.then_some(profile)
    }

    /// Turns the calendar on or off in the current profile; turning it on asks the system for
    /// access when it has not asked yet.
    pub fn set_sidebar_calendar(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some((private, profile)) = self.model.profile() else { return };
        if private {
            return self.show_toast_as(Tone::Info, browser_core::calendar::PRIVATE, None, cx);
        }
        if on && platform::calendar::access() == Access::Unavailable {
            return self.show_toast_as(Tone::Info, browser_core::calendar::UNAVAILABLE, None, cx);
        }
        if self.core.disk.set_calendar(profile, on).is_err() {
            return;
        }
        if on && platform::calendar::access() == Access::Unasked {
            self.ask_calendar(cx);
        }
        forget_calendar(self, cx);
        crate::shared::others(cx, |b, _, cx| forget_calendar(b, cx));
    }

    fn toggle_sidebar_calendar(&mut self, cx: &mut Context<Self>) {
        let on = self.calendar_profile().is_some();
        self.set_sidebar_calendar(!on, cx);
    }

    /// Reads today's events off the main thread, then draws the sidebar again a refresh later so
    /// the agenda follows the clock.
    fn read_calendar(&self, profile: Id, now: i64, cx: &mut Context<Self>) {
        self.calendar.borrow_mut().reading = true;
        let (from, to) = today(now, platform::calendar::utc_offset);
        cx.spawn(async move |this, cx| {
            let events = cx.background_executor().spawn(async move { platform::calendar::events(from, to) }).await;
            let events = events.into_iter().map(from_platform).collect();
            if this
                .update(cx, |b, cx| {
                    let mut cache = b.calendar.borrow_mut();
                    if !cache.reading {
                        return;
                    }
                    (cache.profile, cache.read_at, cache.events, cache.reading, cache.access) = (Some(profile), now, events, false, None);
                    cx.notify();
                })
                .is_err()
            {
                return;
            }
            cx.background_executor().timer(std::time::Duration::from_secs(REFRESH_SECS as u64)).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    fn ask_calendar(&mut self, cx: &mut Context<Self>) {
        let (tx, mut rx) = mpsc::unbounded();
        platform::calendar::request(move |granted| drop(tx.unbounded_send(granted)));
        cx.spawn(async move |this, cx| {
            if rx.next().await.is_some() {
                this.update(cx, |b, cx| {
                    forget_calendar(b, cx);
                    crate::shared::others(cx, |b, _, cx| forget_calendar(b, cx));
                })
                .ok();
            }
        })
        .detach();
    }
}

pub fn listen(root: Div, cx: &mut Context<Browser>) -> Div {
    root.on_action(cx.listener(|b, _: &ToggleSidebarCalendar, _, cx| b.toggle_sidebar_calendar(cx)))
}

/// Today's events at the top of the sidebar, while the profile has the calendar on.
pub fn section(b: &Browser, cx: &mut Context<Browser>) -> Option<Div> {
    let Some(profile) = b.calendar_profile() else {
        let mut cache = b.calendar.borrow_mut();
        *cache = Cache { shown: cache.shown, ..Cache::default() };
        return None;
    };
    let now = browser_core::now() / 1000;
    let header = div().h(px(Theme::tab_row())).pl(px(10.)).flex().items_center().type_style(type_scale::LABEL).text_color(Theme::faint()).child(TITLE);
    let access = b.calendar.borrow_mut().access(now);
    let body = match access {
        Access::Unavailable => return None,
        Access::Unasked => {
            div().px(px(10.)).child(tab_stop(button("calendar-allow", "Allow Calendar Access", false)).on_click(cx.listener(|b, _, _, cx| b.ask_calendar(cx))))
        }
        Access::Denied => div().px(px(10.)).text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(DENIED),
        Access::Granted => {
            if b.calendar.borrow().stale(profile, now) {
                b.read_calendar(profile, now, cx);
            }
            let rows = b.calendar.borrow().rows(profile, now).unwrap_or_default();
            if rows.is_empty() && b.calendar.borrow().profile != Some(profile) {
                div()
            } else if rows.is_empty() {
                div().px(px(10.)).text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(NONE_LEFT)
            } else {
                let rows: Vec<_> = rows.into_iter().enumerate().map(|(ix, row)| event_row(ix, row, cx).into_any_element()).collect();
                div().flex().flex_col().children(rows)
            }
        }
    };
    Some(div().flex().flex_col().pb_2().child(header).child(body))
}

fn event_row(ix: usize, row: Row, cx: &mut Context<Browser>) -> impl IntoElement {
    div()
        .min_h(px(Theme::tab_row()))
        .pl(px(10.))
        .pr_1()
        .flex()
        .items_center()
        .gap_2()
        .child(div().w(px(76.)).flex_none().text_size(px(TEXT_SMALL)).text_color(if row.now { Theme::accent() } else { Theme::muted() }).child(row.time))
        .child(div().flex_1().min_w_0().one_line(SharedString::from(row.title)))
        .when_some(row.link, |d, url| {
            d.child(tab_stop(icon_button(("calendar-join", ix), Icon::ArrowUpRight, true)).tooltip(tooltip("Join", None)).on_click(cx.listener(
                move |b, _, window, cx| {
                    b.open_link_tab(&url, false, window, cx);
                },
            )))
        })
}

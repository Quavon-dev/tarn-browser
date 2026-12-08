// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::time::Duration;

use browser_core::easel::{EMPTY, EMPTY_EASEL, INTRO, KEEP_LIVE, PRIVATE, REFRESH, Refresh, STOP_LIVE, add_note, image_url, moved, set_live};
use nsh_core::prelude::*;
use shield::ShieldLevel;
use store::{EaselItem, EaselItemKind, Id, Store};
use url::Url;

use crate::controls::{Segment, add_button, choices, confirm, empty, field, group, hint, label, row_action, section_with};
use crate::icons;
use crate::theme::{Paint, TEXT_SMALL, Theme};

type Frame = (f32, f32, f32, f32);

/// What the pane keeps while it is open; `pictures` holds each clip's image address once loaded.
#[derive(Clone, Copy)]
struct Pane {
    rev: Signal<u64>,
    note: Signal<String>,
    error: Signal<Option<String>>,
    pictures: Stored<HashMap<Id, Option<String>>>,
    live: LiveClips,
}

impl Pane {
    fn changed(self) {
        self.rev.update(|r| *r += 1);
    }
}

const CANVAS_HEIGHT: f32 = 480.;
const MARGIN: f32 = 24.;

/// What the easels show: the current profile's easels in the disk store.
pub trait Host: Copy + 'static {
    /// The current profile, or none in a private space or burner tab.
    fn profile(self) -> Option<Id>;
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R;
    /// Opens a clip's page in a tab of the current profile, closing the easels.
    fn open(self, url: &str);
    /// The effective Shield level of `url` in the current profile.
    fn level_of(self, url: &Url) -> ShieldLevel;
    /// Drives the hidden view that takes live clips again (S35).
    fn refresh(self, step: RefreshStep);
}

/// What the shell does with the live clips' hidden view of run `run`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefreshStep {
    /// Load `url` in the run's view, made on its first load in the current profile's own data
    /// store with its Shield rules, never shown and with nothing kept in history; the load and its
    /// redirects are judged as a page's, never the user's, and every hop passes
    /// `Refresh::may_load`. Once the page has loaded, take a still of its visible part
    /// (`snapshotRect`) and hand it to `LiveClips::taken`; when the load fails, or after
    /// `browse::PAGE_TIMEOUT_MS` without a still, call `LiveClips::skipped`.
    Load { run: u64, url: Url },
    /// Close the run's view.
    Close { run: u64 },
}

thread_local! {
    static RUNS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The window's live clips: the refresh running now, the easel last refreshed while the easels
/// were open, and the clips taken again since the pane last drew them.
#[derive(Clone, Copy)]
pub struct LiveClips {
    run: Stored<Option<(u64, Refresh)>>,
    seen: Stored<Option<Id>>,
    fresh: Stored<Vec<Id>>,
    done: Signal<u64>,
}

impl Default for LiveClips {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveClips {
    pub fn new() -> Self {
        Self { run: stored(None), seen: stored(None), fresh: stored(Vec::new()), done: signal(0) }
    }

    /// Takes the live clips of the profile's easel `easel` again, in place of a refresh running.
    pub fn refresh<H: Host>(self, host: H, profile: Id, easel: Id) {
        self.stop(host);
        let Some((refresh, url)) = host.with_store(|s| Refresh::start(s, profile, easel, |u| host.level_of(u))) else { return };
        let run = RUNS.get() + 1;
        RUNS.set(run);
        self.run.replace(Some((run, refresh)));
        self.done.update(|d| *d += 1);
        host.refresh(RefreshStep::Load { run, url });
    }

    /// Ends a refresh running and closes its view.
    pub fn stop<H: Host>(self, host: H) {
        if let Some((run, _)) = self.run.replace(None) {
            host.refresh(RefreshStep::Close { run });
            self.done.update(|d| *d += 1);
        }
    }

    /// Takes `png`, the still of run `run`'s view showing `shown`, for the clip it loaded.
    pub fn taken<H: Host>(self, host: H, run: u64, shown: &Url, png: Option<&str>) {
        let next = self.run.with(|r| {
            r.as_mut().filter(|(r, _)| *r == run).map(|(_, refresh)| {
                let item = refresh.item();
                let next = host.with_store(|s| refresh.taken(s, shown, |u| host.level_of(u), png));
                (item, next)
            })
        });
        if let Some((Some(item), _)) = &next {
            self.fresh.with(|f| f.push(*item));
        }
        self.next(host, run, next.map(|(_, n)| n));
    }

    /// Leaves the clip run `run`'s view loads as it was: its page failed or took too long.
    pub fn skipped<H: Host>(self, host: H, run: u64) {
        let next = self.run.with(|r| r.as_mut().filter(|(r, _)| *r == run).map(|(_, refresh)| refresh.skipped()));
        self.next(host, run, next);
    }

    fn next<H: Host>(self, host: H, run: u64, next: Option<Option<Url>>) {
        match next {
            Some(Some(url)) => host.refresh(RefreshStep::Load { run, url }),
            Some(None) => {
                self.run.replace(None);
                host.refresh(RefreshStep::Close { run });
            }
            None => host.refresh(RefreshStep::Close { run }),
        }
        self.done.update(|d| *d += 1);
    }

    /// The clip being taken again now.
    fn refreshing(self, item: Id) -> bool {
        self.done.get();
        self.run.with(|r| r.as_ref().is_some_and(|(_, refresh)| refresh.item() == Some(item)))
    }
}

/// The current profile's easels: a picker, a field to make one, and the chosen easel's canvas of
/// notes and clips, which the user drags by their heads, opens and removes.
/// Opening the pane, and choosing another easel in it, takes the easel's live clips again.
pub fn pane<H: Host>(host: H, live: LiveClips) -> AnyElement {
    live.seen.replace(None);
    let pane = Pane { rev: signal(0), note: signal(String::new()), error: signal(None), pictures: stored(HashMap::new()), live };
    let Pane { rev, error, .. } = pane;
    let chosen: Signal<Option<Id>> = signal(None);
    let title = signal(String::new());
    let changed = move || pane.changed();
    dynamic(move || {
        rev.get();
        pane.live.done.get();
        let Some(profile) = host.profile() else {
            return Some(view().gap_2().child(section_with("Easels", INTRO)).child(group().child(empty(icons::LOCK, PRIVATE, None))));
        };
        let easels = host.with_store(|s| s.easels(profile).unwrap_or_default());
        let open = chosen.get_untracked().filter(|id| easels.iter().any(|e| e.id == *id)).or_else(|| easels.first().map(|e| e.id));
        let create = move || {
            let name = title.get_untracked();
            match host.with_store(|s| s.save_easel(profile, None, &name)) {
                Ok(easel) => {
                    title.set(String::new());
                    error.set(None);
                    chosen.set(Some(easel.id));
                    changed();
                }
                Err(_) => error.set(Some(if name.trim().is_empty() { "Name the easel.".into() } else { "The easel could not be made.".into() })),
            }
        };
        let maker = view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(field("New easel", move || title.get(), move |v| title.set(v.to_owned())).on_submit(move |_: &str| create()).flex_1())
            .child(add_button("New Easel", create));
        let picker = (easels.len() > 1).then(|| {
            let options: Vec<Segment> = easels
                .iter()
                .map(|easel| {
                    let id = easel.id;
                    let pick = move || {
                        chosen.set(Some(id));
                        error.set(None);
                        changed();
                    };
                    (easel.title.clone(), Box::new(move || open == Some(id)) as Box<dyn Fn() -> bool>, Box::new(pick) as Box<dyn Fn()>)
                })
                .collect();
            choices("Easel", options)
        });
        let board = match easels.iter().find(|e| Some(e.id) == open) {
            Some(easel) => board(host, profile, easel.id, easel.title.clone(), pane).into_element(),
            None => group().child(empty(icons::LAYOUT_GRID, EMPTY, None)).into_element(),
        };
        Some(
            view()
                .gap_2()
                .child(section_with("Easels", INTRO))
                .children(picker)
                .child(maker)
                .child(dynamic(move || error.get().map(|e| hint(e).text_color(Theme::accent_text))))
                .child(board),
        )
    })
    .into_element()
}

fn board<H: Host>(host: H, profile: Id, easel: Id, title: String, pane: Pane) -> View {
    let Pane { note, error, .. } = pane;
    let changed = move || pane.changed();
    let items = host.with_store(|s| s.easel_items(profile, easel).unwrap_or_default());
    let fresh = pane.live.fresh.with(std::mem::take);
    pane.pictures.with(|p| p.retain(|id, _| items.iter().any(|i| i.id == *id) && !fresh.contains(id)));
    let live = pane.live;
    if live.seen.with(|s| *s != Some(easel)) {
        live.seen.replace(Some(easel));
        drop(set_timeout(Duration::ZERO, move || live.refresh(host, profile, easel)));
    }
    let refresh = items.iter().any(|i| i.live).then(|| row_action(icons::RELOAD, REFRESH, move || live.refresh(host, profile, easel)));
    let add = move || match host.with_store(|s| add_note(s, profile, easel, &note.get_untracked())) {
        Ok(_) => {
            note.set(String::new());
            error.set(None);
            changed();
        }
        Err(message) => error.set(Some(message)),
    };
    let gone = title.clone();
    let head =
        view().flex_row().items_center().gap_2().child(label(title).font_weight(FontWeight::SEMIBOLD).number_of_lines(1_u32).flex_1()).children(refresh).child(
            row_action(icons::TRASH, format!("Delete {gone}"), move || {
                confirm(format!("Delete {gone}?"), "Its notes and clips are removed from this profile.", "Delete", move || {
                    host.with_store(|s| s.delete_easel(profile, easel).ok());
                    changed();
                })
            }),
        );
    let writer = view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(field("Write a note", move || note.get(), move |v| note.set(v.to_owned())).on_submit(move |_: &str| add()).flex_1())
        .child(add_button("Add Note", add));
    let width = items.iter().map(|i| i.frame.0 + i.frame.2).fold(0., f32::max) + MARGIN;
    let height = items.iter().map(|i| i.frame.1 + i.frame.3).fold(CANVAS_HEIGHT, f32::max) + MARGIN;
    let blank = items.is_empty();
    let drag: Signal<Option<(Id, Frame)>> = signal(None);
    let cards: Vec<AnyElement> = items.into_iter().map(|item| card(host, profile, item, drag, pane)).collect();
    let canvas = view()
        .h(px(CANVAS_HEIGHT))
        .rounded(px(Theme::radius_row()))
        .sunken()
        .overflow_hidden()
        .child(scroll().flex_1().child(scroll().horizontal().child(view().w(px(width)).min_w(relative(1.)).h(px(height)).children(cards))));
    view().gap_2().child(head).child(writer).children(blank.then(|| hint(EMPTY_EASEL))).child(canvas)
}

fn card<H: Host>(host: H, profile: Id, item: EaselItem, drag: Signal<Option<(Id, Frame)>>, pane: Pane) -> AnyElement {
    let changed = move || pane.changed();
    let (id, saved) = (item.id, item.frame);
    let frame = move || drag.with(|d| d.filter(|(dragged, _)| *dragged == id).map_or(saved, |(_, f)| f));
    let name = match item.kind {
        EaselItemKind::Note => "Note".to_owned(),
        EaselItemKind::Clip => browser_core::command::display_host(&item.url),
    };
    let handle = view()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .justify_center()
        .px_1()
        .accessible(true)
        .label(format!("Move {name}"))
        .claim_touches(TouchClaim::on_start())
        .on_responder_grant(move |_: &ResponderEvent| drag.set(Some((id, saved))))
        .on_responder_move(move |e: &ResponderEvent| drag.set(Some((id, moved(saved, (e.gesture.delta.x.0, e.gesture.delta.y.0))))))
        .on_responder_release(move |_: &ResponderEvent| {
            let Some((_, to)) = drag.get_untracked() else { return };
            drag.set(None);
            if to != saved && host.with_store(|s| s.move_easel_item(profile, id, to)).is_ok() {
                changed();
            }
        })
        .on_responder_terminate(move |_: &ResponderEvent| drag.set(None))
        .child(text(name).text_size(px(TEXT_SMALL)).text_color(Theme::muted).number_of_lines(1_u32));
    let url = item.url.clone();
    let live = item.live;
    let toggle = move || match host.with_store(|s| set_live(s, profile, id, !live)) {
        Ok(()) => {
            pane.error.set(None);
            changed();
        }
        Err(message) => pane.error.set(Some(message.to_owned())),
    };
    let head = view()
        .flex_row()
        .items_center()
        .h(px(28.))
        .child(handle)
        .children(
            (item.kind == EaselItemKind::Clip)
                .then(|| row_action(icons::ZAP, if live { STOP_LIVE } else { KEEP_LIVE }, toggle).selected(move || live || pane.live.refreshing(id))),
        )
        .children((item.kind == EaselItemKind::Clip).then(|| row_action(icons::ARROW_UP_RIGHT, "Open Page", move || host.open(&url))))
        .child(row_action(icons::CLOSE, "Remove", move || {
            host.with_store(|s| s.delete_easel_item(profile, id).ok());
            changed();
        }));
    let body = match item.kind {
        EaselItemKind::Clip => {
            let picture = pane.pictures.with(|p| p.entry(id).or_insert_with(|| host.with_store(|s| image_url(s, profile, id))).clone());
            view().flex_1().overflow_hidden().rounded(px(4.)).children(picture.map(|png| image(png).w_full().h_full().object_fit(ResizeMode::Contain)))
        }
        EaselItemKind::Note => view().flex_1().overflow_hidden().px_1().child(text(item.text).text_color(Theme::text()).selectable(true)),
    };
    view()
        .test_id(&format!("easel-item-{id}"))
        .absolute()
        .left(move || px(frame().0))
        .top(move || px(frame().1))
        .w(px(saved.2))
        .h(px(saved.3))
        .p_1()
        .rounded(px(Theme::radius_row()))
        .surface()
        .child(head)
        .child(body)
        .into_element()
}

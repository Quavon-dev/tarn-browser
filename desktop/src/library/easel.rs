// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An easel: notes and clips of pages laid out by hand on one canvas (threat model S35). A clip is
//! a picture of the page on screen, taken only when the user asks.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::easel::{self as core_easel, PendingClip, Refresh};
use browser_core::tabs::TabKey;
use engine::HiddenStep;
use rune::{Color, Drag, El, Key, KeyEvent, NativeView, Phase, Pixels, TextEdit, TextStyle, Tx, col, el, row, spacer, text, text_input};
use store::{EaselItem, EaselItemKind, Id};
use url::Url;

use super::view::{mark_icon, tool};
use super::{Shelf, frame, selected};
use crate::design::{Palette, motion, radius, space, text as type_};
use crate::hidden::Hidden;
use crate::icons::glyph;
use crate::page_bar;
use crate::state::State;
use crate::swipe::page_picture;
use crate::views::prose;
use crate::web::Msg;

/// Room past the furthest item, to drag into.
const ROOM: f32 = 240.0;
const STEP: f32 = 8.0;
/// How far down the canvas begins, so that nothing starts under the bar.
const DROP: f32 = page_bar::UNDER - 20.0;
const CORNER: f32 = 20.0;
const NOTE: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0);
/// The edge around a clip's picture, and the line under it.
const RIM: f32 = 6.0;
const FOOT: f32 = 36.0;

pub struct Canvas {
    id: Id,
    profile: Id,
    items: Vec<EaselItem>,
    pictures: HashMap<Id, Pixels>,
    /// The item being dragged and how far.
    drag: Option<(Id, (f32, f32))>,
    note: TextEdit,
    live: Option<Live>,
    /// Holds a live clip's page in the window, out of sight.
    slot: NativeView,
}

/// One refresh of the easel's live clips, a hidden page at a time; it ends with the easel.
struct Live {
    refresh: Refresh,
    page: u64,
    deadline: Instant,
    committed: bool,
    taking: bool,
    view: Option<Hidden>,
    /// The page to load once the window and the profile's store can hold it.
    waits: Option<Url>,
}

/// What a live clip's hidden page, by its number, reported or looked like.
pub enum LiveClip {
    Event(u64, engine::Event),
    Picture(u64, Url, Option<Vec<u8>>),
}

impl State {
    /// Opens an easel and takes its live clips again.
    pub fn open_easel(&mut self, id: Id) {
        let Some(profile) = self.saved_profile() else { return };
        self.library.easel =
            Some(Canvas { id, profile, items: Vec::new(), pictures: HashMap::new(), drag: None, note: TextEdit::new(""), live: None, slot: NativeView::new() });
        self.read_easel();
        self.refresh_live_clips();
    }

    /// Reads the open easel's items again; a picture is decoded once.
    fn read_easel(&mut self) {
        let Some(c) = &mut self.library.easel else { return };
        let disk = &self.core.disk;
        c.items = disk.easel_items(c.profile, c.id).unwrap_or_default();
        c.pictures.retain(|id, _| c.items.iter().any(|i| i.id == *id));
        for item in c.items.iter().filter(|i| i.kind == EaselItemKind::Clip) {
            if !c.pictures.contains_key(&item.id)
                && let Some((w, h, rgba)) = disk.easel_image(c.profile, item.id).ok().flatten().and_then(|png| rune::image::png_rgba_bytes(&png))
            {
                c.pictures.insert(item.id, Pixels::from_rgba(w, h, rgba));
            }
        }
    }

    /// Whether the open easel has a clip to take again.
    pub fn has_live_clips(&self) -> bool {
        self.library.easel.as_ref().is_some_and(|c| c.items.iter().any(|i| i.live))
    }

    /// Takes the open easel's live clips again, in place of a refresh still under way; with no
    /// easel open it shows them. Only the user starts one (S35).
    pub fn refresh_live_clips(&mut self) {
        let Some(c) = &mut self.library.easel else { return self.show_shelf(Shelf::Easels) };
        c.live = None;
        let (profile, easel) = (c.profile, c.id);
        let Some((refresh, url)) = Refresh::start(&self.core.disk, profile, easel, self.level_in(profile)) else { return };
        let live = Live { refresh, page: 0, deadline: Instant::now(), committed: false, taking: false, view: None, waits: None };
        if let Some(c) = &mut self.library.easel {
            c.live = Some(live);
        }
        self.live_load(url, true);
    }

    pub fn end_live_clips(&mut self) {
        if let Some(c) = &mut self.library.easel {
            c.live = None;
        }
    }

    fn live(&mut self) -> Option<&mut Live> {
        self.library.easel.as_mut()?.live.as_mut()
    }

    fn live_load(&mut self, url: Url, next_clip: bool) {
        let Some(live) = self.live() else { return };
        live.view = None;
        live.page += 1;
        (live.committed, live.taking, live.waits) = (false, false, Some(url));
        if next_clip {
            live.deadline = Instant::now() + Duration::from_millis(browser_core::browse::PAGE_TIMEOUT_MS);
        }
        self.live_open();
    }

    /// Makes the hidden page, or comes back later while something it needs is not there yet.
    fn live_open(&mut self) {
        let Some(c) = &self.library.easel else { return };
        let Some((live, url)) = c.live.as_ref().and_then(|l| Some((l, l.waits.as_ref()?))) else { return };
        if !c.slot.in_window() {
            return;
        }
        let view = self.core.profiles.borrow().get(&(false, c.profile)).map(|rt| {
            if self.hidden_waits(c.profile, rt.data()) {
                return Err(());
            }
            let (page, send) = (live.page, self.engine.sink(TabKey { private: false, id: 0 }, Msg::LiveClip));
            let level_of = self.level_in(c.profile);
            let gate = Rc::new(move |u: &Url| Refresh::may_load(u, &level_of));
            Ok(self.hidden_page(c.profile, rt.data(), &c.slot, url, gate, move |e| send(LiveClip::Event(page, e))))
        });
        let view = match view {
            Some(Err(())) => return,
            Some(Ok(view)) => view,
            None => None,
        };
        let made = view.is_some();
        if let Some(live) = self.live() {
            (live.view, live.waits) = (view, None);
        }
        if !made {
            self.live_skip();
        }
    }

    pub fn live_clip(&mut self, what: LiveClip) {
        let (LiveClip::Event(page, _) | LiveClip::Picture(page, ..)) = &what;
        let page = *page;
        let Some(profile) = self.live().filter(|l| l.page == page).map(|l| l.refresh.profile()) else { return };
        let level_of = self.level_in(profile);
        let send = self.engine.sink(TabKey { private: false, id: 0 }, Msg::LiveClip);
        let disk = &self.core.disk;
        let Some(live) = self.library.easel.as_mut().and_then(|c| c.live.as_mut()) else { return };
        match what {
            LiveClip::Event(_, event) => {
                live.committed |= matches!(event, engine::Event::Committed { .. });
                match event.hidden_step(live.committed) {
                    HiddenStep::Read(url, _) if !live.taking && Refresh::may_load(&url, &level_of) => {
                        live.taking = true;
                        if let Some(view) = &live.view {
                            view.picture(f64::from(2.0 * core_easel::CLIP_WIDTH), move |png| send(LiveClip::Picture(page, url.clone(), png)));
                        }
                    }
                    HiddenStep::Read(..) if !live.taking => self.live_skip(),
                    HiddenStep::Rebuild(url) if Refresh::may_load(&url, &level_of) => self.live_load(url, false),
                    HiddenStep::Rebuild(_) | HiddenStep::Skip => self.live_skip(),
                    HiddenStep::Read(..) | HiddenStep::Keep => {}
                }
            }
            LiveClip::Picture(_, shown, png) if live.taking => {
                let item = live.refresh.item();
                let png = png.map(|bytes| engine::favicon::data_uri(&bytes));
                let next = live.refresh.taken(disk, &shown, level_of, png.as_deref());
                if let Some(c) = &mut self.library.easel {
                    c.pictures.retain(|id, _| Some(*id) != item);
                }
                self.read_easel();
                self.live_next(next);
            }
            LiveClip::Picture(..) => {}
        }
    }

    fn live_skip(&mut self) {
        let next = self.live().and_then(|l| l.refresh.skipped());
        self.live_next(next);
    }

    fn live_next(&mut self, next: Option<Url>) {
        match (next, &mut self.library.easel) {
            (Some(url), _) => self.live_load(url, true),
            (None, Some(c)) => c.live = None,
            (None, None) => {}
        }
    }

    /// Goes on with a refresh under way, passing over a page that takes too long, and ends it once
    /// the window shows another profile; how soon to look again.
    pub fn poll_live_clips(&mut self) -> Option<Duration> {
        let profile = self.saved_profile();
        let c = self.library.easel.as_mut()?;
        if profile != Some(c.profile) {
            c.live = None;
        }
        if Instant::now() >= c.live.as_ref()?.deadline {
            self.live_skip();
        }
        self.live_open();
        self.live().map(|_| Duration::from_millis(100))
    }

    fn set_clip_live(&mut self, id: Id, live: bool) {
        let Some(c) = &self.library.easel else { return };
        match core_easel::set_live(&self.core.disk, c.profile, id, live) {
            Ok(()) => self.read_easel(),
            Err(why) => self.show_toast(why),
        }
    }

    fn add_easel_note(&mut self) {
        let Some(c) = &mut self.library.easel else { return };
        match core_easel::add_note(&self.core.disk, c.profile, c.id, &c.note.text) {
            Ok(_) => c.note = selected(String::new()),
            Err(why) => return self.show_toast(why),
        }
        self.read_easel();
    }

    fn move_easel_item(&mut self, id: Id, by: (f32, f32)) {
        let Some(c) = &mut self.library.easel else { return };
        let Some(item) = c.items.iter_mut().find(|i| i.id == id) else { return };
        let frame = core_easel::moved(item.frame, by);
        if frame != item.frame && self.core.disk.move_easel_item(c.profile, id, frame).is_ok() {
            item.frame = frame;
        }
    }

    fn delete_easel_item(&mut self, id: Id) {
        let Some(c) = &self.library.easel else { return };
        let (profile, easel, disk) = (c.profile, c.id, &self.core.disk);
        let Some(mut item) = c.items.iter().find(|i| i.id == id).cloned() else { return };
        item.image = disk.easel_image(profile, id).ok().flatten();
        let live = std::mem::take(&mut item.live);
        if disk.delete_easel_item(profile, id).is_err() {
            return;
        }
        self.read_easel();
        self.offer("Removed from the easel", "Undo", move |s, _| {
            if let Ok(back) = s.core.disk.add_easel_item(profile, easel, &item)
                && live
            {
                s.core.disk.set_easel_live(profile, back, true).ok();
            }
            s.read_easel();
        });
    }

    /// Clips the visible part of the shown page to the profile's latest easel; never from a private
    /// space, a burner tab or a page at Lockdown.
    pub fn clip_to_easel(&mut self) {
        let Some(key) = self.model.active else { return self.show_toast("Open a page to clip it") };
        let Some((profile, url, level)) = self.clip_of(key) else { return };
        let clip = match PendingClip::ask(key, 0, Some(profile), Some(&url), level) {
            Ok(clip) => clip,
            Err(why) => return self.show_toast(why),
        };
        let send = self.engine.sink(key, |(clip, png)| crate::web::Msg::Clip(clip, png));
        let done = move |png: Option<Vec<u8>>| send((clip.clone(), png));
        let Some(page) = self.pages.get(&key) else { return };
        if let Some(v) = page.osr() {
            v.snapshot_png(done);
        } else if let Some(v) = page.webkit() {
            v.snapshot_png(Some(f64::from(2.0 * core_easel::CLIP_WIDTH)), done);
        }
    }

    fn clip_of(&self, key: TabKey) -> Option<(Id, String, shield::ShieldLevel)> {
        let (_, profile) = self.profile_of(key)?;
        let url = self.model.tab(key)?.url.clone();
        // A level Tarn cannot tell counts as the strictest.
        let level = self.core.level(key.private, profile, url::Url::parse(&url).ok().as_ref()).unwrap_or(shield::ShieldLevel::Lockdown);
        Some((profile, url, level))
    }

    pub fn clip_taken(&mut self, key: TabKey, clip: &PendingClip, png: Option<Vec<u8>>) {
        let now = self.clip_of(key);
        let (profile, url, level) = now.map_or((None, None, shield::ShieldLevel::Lockdown), |(p, u, l)| (Some(p), Some(u), l));
        let png = png.map(|bytes| engine::favicon::data_uri(&bytes));
        match clip.finish(&self.core.disk, profile, url.as_deref(), level, png.as_deref()) {
            Ok(title) => {
                let latest = profile.and_then(|p| self.core.disk.easels(p).ok()?.first().map(|e| e.id));
                self.offer(format!("Clipped to {title}"), "Show", move |s, _| {
                    s.show_shelf(Shelf::Easels);
                    if let Some(id) = latest {
                        s.open_easel(id);
                    }
                });
            }
            Err(why) => self.show_toast(why),
        }
    }
}

/// The paper of a note and the ink on it.
pub fn paper(s: &State) -> [Color; 2] {
    let dark = s.drawn_dark.get();
    core_easel::paper(&s.shown_theme(dark).active.parsed.tokens, !dark).map(Color::srgba)
}

/// The surface of a board and of a clip, which nothing shows through, and its edge.
pub fn card(s: &State) -> [Color; 2] {
    let dark = s.drawn_dark.get();
    let t = &s.shown_theme(dark).active.parsed.tokens;
    let [fill, edge] = browser_core::pages::surface(t, !dark);
    [browser_core::theme::over(fill, t.page | 0xff), edge].map(Color::srgba)
}

fn draw_item(s: &State, c: &Canvas, item: &EaselItem, p: &Palette) -> El {
    let id = item.id;
    let dragged = c.drag.filter(|(d, _)| *d == id).map(|(_, by)| by);
    let (x, y, w, h) = core_easel::moved(item.frame, dragged.unwrap_or_default());
    let host = browser_core::command::history_detail(&item.url).0;
    let note = item.kind == EaselItemKind::Note;
    let ([fill, edge], [paper, ink]) = (card(s), paper(s));
    let mut card = col()
        .key(format!("easel-item-{id}"))
        .role("group")
        .label(if item.kind == EaselItemKind::Note { item.text.clone() } else { format!("Clip of {host}") })
        .focusable(true)
        .hover_group()
        .absolute(x, y + DROP)
        .size(w, h)
        .radius(CORNER)
        .clip_rounded(CORNER)
        .fill(if note { paper } else { fill })
        .border(1.0, edge)
        .shadow(if dragged.is_some() { 14.0 } else { 6.0 }, if dragged.is_some() { 36.0 } else { 20.0 }, p.shadow)
        .motion(motion::INSTANT)
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let by = (d.dx, d.dy);
            let Some(c) = &mut s.library.easel else { return };
            c.drag = (d.phase != Phase::Up).then_some((id, by));
            if d.phase == Phase::Up && !d.cancelled() {
                s.move_easel_item(id, by);
            }
            tx.instant();
        })
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            match ev.key {
                Key::Left => s.move_easel_item(id, (-STEP, 0.0)),
                Key::Right => s.move_easel_item(id, (STEP, 0.0)),
                Key::Up => s.move_easel_item(id, (0.0, -STEP)),
                Key::Down => s.move_easel_item(id, (0.0, STEP)),
                Key::Backspace | Key::Delete => s.delete_easel_item(id),
                _ => return false,
            }
            tx.instant();
            true
        });
    let mut tools = row().pin(None, Some(space::S2), Some(space::S2), None).radius(radius::CONTROL).fill(p.float).group_opacity(0.0, 1.0);
    if item.kind == EaselItemKind::Note {
        card = card.child(col().px(18.0).py(17.0).child(text(item.text.clone()).font(NOTE).color(ink).wrap_anywhere()));
    } else {
        let url = item.url.clone();
        if let Some(px) = c.pictures.get(&id) {
            let (w, h) = (w - 2.0 * RIM, h - RIM - FOOT);
            let picture = page_picture(px, (w, h)).key(format!("easel-picture-{id}"));
            let window = el().key(format!("easel-window-{id}")).size(w, h).radius(CORNER - RIM).clip_rounded(CORNER - RIM).child(picture);
            card = card.child(col().grow(1.0).w_full().min_h(0.0).px(RIM).pt(RIM).child(window));
        } else {
            card = card.child(spacer());
        }
        let mut foot = row().h(FOOT).px(13.0).gap(space::S4).center_y().child(mark_icon(s, &item.url, "globe", p));
        foot = foot.child(text(host).font(type_::LABEL).color(p.ink_muted).truncate().shrink().min_w(0.0));
        if item.live {
            let mark = row().gap(space::S2).center_y().child(glyph("zap", 13.0, p.ink)).child(text("Live").font(type_::LABEL).color(p.ink));
            foot = foot.child(spacer()).child(mark);
        }
        card = card.child(foot);
        let (live, tint) = (item.live, if item.live { p.press } else { Color::TRANSPARENT });
        let word = if live { core_easel::STOP_LIVE } else { core_easel::KEEP_LIVE };
        tools = tools.child(tool(format!("easel-live-{id}"), "zap", word, p, move |s, _| s.set_clip_live(id, !live)).fill(tint));
        tools = tools.child(tool(format!("easel-open-{id}"), "external-link", "Open page", p, move |s, _| s.new_tab(&url)));
    }
    card.child(tools.child(tool(format!("easel-remove-{id}"), "close", "Remove from easel", p, move |s, _| s.delete_easel_item(id))))
}

pub fn page(s: &State, c: &Canvas, p: &Palette) -> El {
    let title = s.library.rows.iter().find_map(|r| match r {
        super::Row::Entry { id, title, .. } if *id == c.id => Some(title.clone()),
        _ => None,
    });
    let b = &page_bar::palette(s);
    let field = prose(s, text_input(&c.note, type_::BODY.lh(18.0)))
        .key("easel-note")
        .label("New note")
        .single_line()
        .grow(1.0)
        .color(b.ink)
        .caret_color(b.accent)
        .placeholder("Write a note", b.ink_muted)
        .on_edit(|s: &mut State| match &mut s.library.easel {
            Some(c) => &mut c.note,
            None => &mut s.library.nowhere,
        })
        .on_input_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let escape = ev.key == Key::Escape;
            if escape {
                s.library.easel = None;
                tx.instant();
            }
            escape
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            s.add_easel_note();
            tx.animated();
        });
    let back = page_bar::action("easel-back", "Back to all easels", vec![page_bar::icon("chevron-left", b), page_bar::words("Easels", b)], b, |s, tx| {
        s.library.easel = None;
        tx.instant();
    });
    let title = title.unwrap_or_else(|| "Easel".into());
    let title = text(title).font(type_::HEADER).color(b.ink).role("heading").truncate().max_w(200.0).shrink().min_w(0.0).mx(space::S4);
    let field = row().w(210.0).shrink().min_w(80.0).h(34.0).px(13.0).mr(space::S2).radius(17.0).fill(b.hover).center_y().child(field);
    let mut items = vec![back, page_bar::line(b), title, page_bar::line(b)];
    items.extend(s.has_live_clips().then(|| page_bar::labelled(s, "easel-refresh", "reload", core_easel::REFRESH, b, |s, _| s.refresh_live_clips())));
    items.push(field);
    items.push(page_bar::done(s, "easel-add", "Add Note", b, |s, tx| {
        s.add_easel_note();
        tx.animated();
    }));
    let out = col().key("easel").grow(1.0).w_full().min_h(0.0).on_layout(|s: &mut State, [_, _, w, _]: [f32; 4]| s.library.room = Some(w));
    let out = out.child(el().key("easel-hidden").absolute(0.0, 0.0).size(1.0, 1.0).a11y_hidden().native_view_under(&c.slot));
    if c.items.is_empty() {
        let empty = frame::empty(s, Shelf::Easels.icon(), core_easel::EMPTY_EASEL, None, p);
        return out.child(col().grow(1.0).center().child(empty)).child(page_bar::bar(s, "Easel", items));
    }
    let far = c.items.iter().fold((0.0f32, 0.0f32), |(w, h), i| (w.max(i.frame.0 + i.frame.2), h.max(i.frame.1 + i.frame.3)));
    let board = el().key("easel-board").size(far.0 + ROOM, far.1 + ROOM + DROP).children(c.items.iter().map(|i| draw_item(s, c, i, p)));
    out.child(el().key("easel-scroll").grow(1.0).w_full().min_h(0.0).scroll_xy().child(board)).child(page_bar::bar(s, "Easel", items))
}

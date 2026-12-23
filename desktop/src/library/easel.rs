//! An easel: notes and clips of pages laid out by hand on one canvas (threat model S35). A clip is
//! a picture of the page on screen, taken only when the user asks.

use std::collections::HashMap;

use browser_core::easel::{self as core_easel, PendingClip};
use browser_core::tabs::TabKey;
use rune::{Drag, El, Key, KeyEvent, Phase, Pixels, TextEdit, Tx, col, el, row, spacer, text, text_input};
use store::{EaselItem, EaselItemKind, Id};

use super::view::{WIDTH, pill, tool};
use super::{Shelf, selected};
use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::state::State;

/// Room past the furthest item, to drag into.
const ROOM: f32 = 240.0;
const STEP: f32 = 8.0;

pub struct Canvas {
    id: Id,
    profile: Id,
    items: Vec<EaselItem>,
    pictures: HashMap<Id, Pixels>,
    /// The item being dragged and how far.
    drag: Option<(Id, (f32, f32))>,
    note: TextEdit,
}

impl State {
    pub fn open_easel(&mut self, id: Id) {
        let Some(profile) = self.saved_profile() else { return };
        self.library.easel = Some(Canvas { id, profile, items: Vec::new(), pictures: HashMap::new(), drag: None, note: TextEdit::new("") });
        self.read_easel();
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

fn draw_item(c: &Canvas, item: &EaselItem, p: &Palette) -> El {
    let id = item.id;
    let dragged = c.drag.filter(|(d, _)| *d == id).map(|(_, by)| by);
    let (x, y, w, h) = core_easel::moved(item.frame, dragged.unwrap_or_default());
    let host = browser_core::command::history_detail(&item.url).0;
    let mut card = col()
        .key(format!("easel-item-{id}"))
        .role("group")
        .label(if item.kind == EaselItemKind::Note { item.text.clone() } else { format!("Clip of {host}") })
        .focusable(true)
        .hover_group()
        .absolute(x, y)
        .size(w, h)
        .radius(radius::CARD)
        .clip_rounded(radius::CARD)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(if dragged.is_some() { 10.0 } else { 2.0 }, if dragged.is_some() { 28.0 } else { 8.0 }, p.shadow)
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
        card = card.child(col().padding(space::S5).child(text(item.text.clone()).font(type_::BODY.lh(19.0)).color(p.ink).wrap()));
    } else {
        let url = item.url.clone();
        if let Some(px) = c.pictures.get(&id) {
            card = card.child(el().w_full().grow(1.0).min_h(0.0).pixels_fit(px, rune::SurfaceFit::Fill));
        }
        tools = tools.child(tool(format!("easel-open-{id}"), "external-link", "Open page", p, move |s, _| s.new_tab(&url)));
    }
    card.child(tools.child(tool(format!("easel-remove-{id}"), "close", "Remove from easel", p, move |s, _| s.delete_easel_item(id))))
}

pub fn page(s: &State, c: &Canvas, p: &Palette) -> El {
    let title = s.library.rows.iter().find_map(|r| match r {
        super::Row::Entry { id, title, .. } if *id == c.id => Some(title.clone()),
        _ => None,
    });
    let back = row()
        .key("easel-back")
        .role("button")
        .label("Back to all easels")
        .focusable(true)
        .h(size::BUTTON)
        .gap(space::S3)
        .center_y()
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.library.easel = None;
            tx.instant();
        })
        .child(glyph("chevron-left", 14.0, p.ink_faint))
        .child(text(title.unwrap_or_else(|| "Easel".into())).font(type_::STRONG).color(p.ink).truncate());
    let field = text_input(&c.note, type_::BODY.lh(18.0))
        .key("easel-note")
        .label("New note")
        .single_line()
        .grow(1.0)
        .color(p.ink)
        .placeholder("Write a note", p.ink_faint)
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
    let bar = row()
        .w_full()
        .max_w(WIDTH)
        .px(space::S6)
        .pb(space::S4)
        .gap(space::S5)
        .center_y()
        .child(back)
        .child(spacer())
        .child(row().w(300.0).h(34.0).px(space::S5).radius(radius::ROW).fill(p.hover).center_y().child(field))
        .child(pill("easel-add", "Add Note", false, p, |s, tx| {
            s.add_easel_note();
            tx.animated();
        }));
    let out = col().key("easel").grow(1.0).w_full().min_h(0.0).items_center().child(bar).child(el().h(1.0).w_full().fill(p.line));
    if c.items.is_empty() {
        return out.child(col().grow(1.0).center().child(text(core_easel::EMPTY_EASEL).font(type_::BODY).color(p.ink_faint)));
    }
    let far = c.items.iter().fold((0.0f32, 0.0f32), |(w, h), i| (w.max(i.frame.0 + i.frame.2), h.max(i.frame.1 + i.frame.3)));
    let board = el().key("easel-board").size(far.0 + ROOM, far.1 + ROOM).children(c.items.iter().map(|i| draw_item(c, i, p)));
    out.child(el().key("easel-scroll").grow(1.0).w_full().min_h(0.0).scroll_xy().child(board))
}

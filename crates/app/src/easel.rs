// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use browser_core::easel::{
    CHANGED, CLIP_WIDTH, EMPTY, EMPTY_EASEL, FAILED, INTRO, KEEP_LIVE, NO_CLIP, PRIVATE, REFRESH, Refresh, STOP_LIVE, add_clip, add_note, clip_url, may_clip,
    moved, set_live,
};
use browser_core::toast::Tone;
use engine::{Event, WebView};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, FontWeight, Image, ImageFormat, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Subscription, Task, Window, actions, div, img,
    prelude::FluentBuilder, px,
};
use store::{EASEL_CANVAS, Easel, EaselItem, EaselItemKind, Id};
use ui::controls::{button, caption, empty_state, group, icon_button, note, tab_stop};
use ui::icon::Icon;
use ui::text::OneLine;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{TEXT, TEXT_SMALL, Theme};
use url::Url;

use crate::browser::hidden::{Step, step};
use crate::browser::{Browser, Msg};

actions!(tarn, [OpenEasels, ClipToEasel, RefreshLiveClips]);

const LIST_WIDTH: f32 = 240.;

struct Drag {
    id: Id,
    from: Point<Pixels>,
    frame: (f32, f32, f32, f32),
}

pub(crate) struct Easels {
    profile: Id,
    list: Vec<Easel>,
    open: Option<Id>,
    items: Vec<EaselItem>,
    images: HashMap<Id, Arc<Image>>,
    drag: Option<Drag>,
    deleting: Option<Id>,
    title: Entity<TextInput>,
    text: Entity<TextInput>,
    error: Option<String>,
    /// The live clips being taken again, which ends with the easels (S35).
    live: Option<Live>,
    _inputs: [Subscription; 2],
}

/// One refresh of an easel's live clips: one page at a time, in a hidden view of the profile's
/// own store.
struct Live {
    refresh: Refresh,
    page: u64,
    generation: u64,
    committed: bool,
    taking: bool,
    view: Option<WebView>,
    _timeout: Task<()>,
}

impl Easels {
    pub(crate) fn has_live(&self) -> bool {
        self.items.iter().any(|i| i.live)
    }
}

pub fn listen(root: gpui::Div, cx: &mut Context<Browser>) -> gpui::Div {
    root.on_action(cx.listener(|b, _: &OpenEasels, w, cx| b.toggle_easels(w, cx)))
        .on_action(cx.listener(|b, _: &ClipToEasel, _, cx| b.clip_to_easel(cx)))
        .on_action(cx.listener(|b, _: &RefreshLiveClips, w, cx| match b.easels {
            Some(_) => b.refresh_live(cx),
            None => b.toggle_easels(w, cx),
        }))
}

impl Browser {
    /// The easels cover the page like the shortcuts sheet; a private space or burner tab has none.
    pub fn toggle_easels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.easels.is_none();
        self.close_command(window, cx);
        if !open {
            return;
        }
        let Some(profile) = self.current_profile().filter(|_| !self.model.private()).map(|p| p.id) else {
            return self.show_toast_as(Tone::Info, PRIVATE, None, cx);
        };
        let title = cx.new(|cx| TextInput::new("New easel", cx).tab_stop());
        let text = cx.new(|cx| TextInput::new("Write a note", cx).tab_stop());
        let submit = |create: bool| {
            move |b: &mut Browser, _: &Entity<TextInput>, event: &TextInputEvent, window: &mut Window, cx: &mut Context<Browser>| match event {
                TextInputEvent::Submit if create => b.create_easel(cx),
                TextInputEvent::Submit => b.add_easel_note(cx),
                TextInputEvent::Cancel => b.close_command(window, cx),
                _ => {}
            }
        };
        let inputs = [cx.subscribe_in(&title, window, submit(true)), cx.subscribe_in(&text, window, submit(false))];
        let first = self.core.disk.easels(profile).ok().and_then(|e| e.first().map(|e| e.id));
        self.easels = Some(Easels {
            profile,
            list: Vec::new(),
            open: None,
            items: Vec::new(),
            images: HashMap::new(),
            drag: None,
            deleting: None,
            title: title.clone(),
            text,
            error: None,
            live: None,
            _inputs: inputs,
        });
        self.open_easel(first, cx);
        self.refresh_live(cx);
        if let Some(view) = self.active_view() {
            view.set_visible(false);
        }
        if let Some(host) = &self.host {
            host.focus();
        }
        window.focus(&title.focus_handle(cx));
        cx.notify();
    }

    fn open_easel(&mut self, id: Option<Id>, cx: &mut Context<Self>) {
        let Some(e) = &mut self.easels else { return };
        e.list = self.core.disk.easels(e.profile).unwrap_or_default();
        e.open = id;
        e.items = id.and_then(|id| self.core.disk.easel_items(e.profile, id).ok()).unwrap_or_default();
        let mut images = std::mem::take(&mut e.images);
        e.images = e
            .items
            .iter()
            .filter(|i| i.kind == EaselItemKind::Clip)
            .filter_map(|i| {
                let image = images.remove(&i.id).or_else(|| {
                    let png = self.core.disk.easel_image(e.profile, i.id).ok().flatten()?;
                    Some(Arc::new(Image::from_bytes(ImageFormat::Png, png)))
                })?;
                Some((i.id, image))
            })
            .collect();
        (e.drag, e.deleting, e.error) = (None, None, None);
        cx.notify();
    }

    fn create_easel(&mut self, cx: &mut Context<Self>) {
        let Some(e) = &mut self.easels else { return };
        let title = e.title.read(cx).text().to_owned();
        match self.core.disk.save_easel(e.profile, None, &title) {
            Ok(easel) => {
                e.title.update(cx, |i, cx| i.set_text("", cx));
                self.open_easel(Some(easel.id), cx);
            }
            Err(_) => e.error = Some(if title.trim().is_empty() { "Name the easel.".into() } else { "The easel could not be made.".into() }),
        }
        cx.notify();
    }

    fn add_easel_note(&mut self, cx: &mut Context<Self>) {
        let Some(e) = &mut self.easels else { return };
        let Some(open) = e.open else { return };
        let text = e.text.read(cx).text().to_owned();
        match add_note(&self.core.disk, e.profile, open, &text) {
            Ok(_) => {
                e.text.update(cx, |i, cx| i.set_text("", cx));
                self.open_easel(Some(open), cx);
            }
            Err(error) => e.error = Some(error),
        }
        cx.notify();
    }

    fn delete_easel(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(e) = &mut self.easels else { return };
        if e.deleting != Some(id) {
            e.deleting = Some(id);
            return cx.notify();
        }
        self.core.disk.delete_easel(e.profile, id).ok();
        let next = self.core.disk.easels(e.profile).ok().and_then(|e| e.first().map(|e| e.id));
        self.open_easel(next, cx);
    }

    fn delete_easel_item(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(e) = &self.easels else { return };
        self.core.disk.delete_easel_item(e.profile, id).ok();
        let open = e.open;
        self.open_easel(open, cx);
    }

    fn drag_easel_item(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(e) = &mut self.easels else { return };
        let Some(drag) = &mut e.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            return self.drop_easel_item(cx);
        }
        let Some(item) = e.items.iter().find(|i| i.id == drag.id) else { return };
        let delta = event.position - drag.from;
        drag.frame = moved(item.frame, (f32::from(delta.x), f32::from(delta.y)));
        cx.notify();
    }

    fn drop_easel_item(&mut self, cx: &mut Context<Self>) {
        let Some(e) = &mut self.easels else { return };
        let Some(drag) = e.drag.take() else { return };
        let unmoved = e.items.iter().any(|i| i.id == drag.id && i.frame == drag.frame);
        if !unmoved
            && self.core.disk.move_easel_item(e.profile, drag.id, drag.frame).is_ok()
            && let Some(item) = e.items.iter_mut().find(|i| i.id == drag.id)
        {
            item.frame = drag.frame;
        }
        cx.notify();
    }

    fn may_clip(&self, key: crate::browser::TabKey, url: &str) -> bool {
        clip_url(url).is_some() && may_clip(key.private, self.level_for_tab(key, url))
    }

    /// A picture of the visible part of the active tab, added to the latest easel of the tab's own
    /// profile; never of a private space, a burner tab or a Lockdown page.
    pub fn clip_to_easel(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        let url = self.tab_url(key).unwrap_or_default();
        let (Some(view), Some(profile)) = (self.views.get(&key).cloned(), self.profile_of(key)) else { return };
        if !self.may_clip(key, &url) {
            return self.show_toast_as(Tone::Info, NO_CLIP, None, cx);
        }
        let (tx, mut rx) = mpsc::unbounded();
        view.snapshot_png(Some(f64::from(2. * CLIP_WIDTH)), move |png| drop(tx.unbounded_send(png)));
        cx.spawn(async move |this, cx| {
            let Some(png) = rx.next().await else { return };
            this.update(cx, |b, cx| {
                if b.profile_of(key) != Some(profile) || b.tab_url(key).as_deref() != Some(url.as_str()) || !b.may_clip(key, &url) {
                    return b.show_toast_as(Tone::Info, CHANGED, None, cx);
                }
                let added = png.ok_or_else(|| FAILED.to_owned()).and_then(|png| add_clip(&b.core.disk, profile, png, &url));
                match added {
                    Ok(title) => {
                        b.show_toast_as(Tone::Success, format!("Clipped to {title}"), None, cx);
                        if let Some(open) = b.easels.as_ref().filter(|e| e.profile == profile).map(|e| e.open) {
                            let open = open.or_else(|| b.core.disk.easels(profile).ok().and_then(|e| e.first().map(|e| e.id)));
                            b.open_easel(open, cx);
                        }
                    }
                    Err(error) => b.show_toast_as(Tone::Info, error, None, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Makes clip `id` live or a plain clip again; an easel keeps at most six live clips.
    fn set_clip_live(&mut self, id: Id, live: bool, cx: &mut Context<Self>) {
        let Some(e) = &mut self.easels else { return };
        match set_live(&self.core.disk, e.profile, id, live) {
            Ok(()) => {
                e.items.iter_mut().filter(|i| i.id == id).for_each(|i| i.live = live);
                e.error = None;
            }
            Err(why) => e.error = Some(why.to_owned()),
        }
        cx.notify();
    }

    /// Takes the open easel's live clips again, one page after another, in place of a refresh
    /// still under way; only when the user opens the easel or asks for it (S35).
    fn refresh_live(&mut self, cx: &mut Context<Self>) {
        let Some((profile, open)) = self.easels.as_mut().and_then(|e| {
            e.live = None;
            Some((e.profile, e.open?))
        }) else {
            return;
        };
        let started = Refresh::start(&self.core.disk, profile, open, self.level_in(profile));
        let (Some(e), Some((refresh, url))) = (self.easels.as_mut(), started) else { return };
        e.live = Some(Live { refresh, page: 0, generation: 0, committed: false, taking: false, view: None, _timeout: Task::ready(()) });
        self.live_load(url, true, cx);
    }

    /// Loads `url` in a new hidden view for its site's level, in place of the one before.
    fn live_load(&mut self, url: Url, new_page: bool, cx: &mut Context<Self>) {
        let Some(mut live) = self.easels.as_mut().and_then(|e| e.live.take()) else { return };
        (live.view, live.committed, live.taking) = (None, false, false);
        if new_page {
            live.page += 1;
            let page = live.page;
            live._timeout = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(browser_core::browse::PAGE_TIMEOUT_MS)).await;
                this.update(cx, |b, cx| b.live_timed_out(page, cx)).ok();
            });
        }
        let profile = live.refresh.profile();
        let level_of = self.level_in(profile);
        let gate = Rc::new(move |u: &Url| Refresh::may_load(u, &level_of));
        if let Some((generation, view)) = self.hidden_view(profile, &url, None, Msg::Live, gate) {
            (live.generation, live.view) = (generation, Some(view));
        }
        let made = live.view.is_some();
        let Some(e) = &mut self.easels else { return };
        e.live = Some(live);
        if !made {
            self.live_skipped(cx);
        }
    }

    fn live_of(&self, generation: u64) -> Option<Id> {
        self.easels.as_ref()?.live.as_ref().filter(|l| l.generation == generation).map(|l| l.refresh.profile())
    }

    pub(crate) fn on_live_event(&mut self, generation: u64, event: Event, cx: &mut Context<Self>) {
        let Some(profile) = self.live_of(generation) else { return };
        let level_of = self.level_in(profile);
        let Some(live) = self.easels.as_mut().and_then(|e| e.live.as_mut()) else { return };
        live.committed |= matches!(event, Event::Committed { .. });
        match step(event, live.committed) {
            Step::Read(url, _) if !live.taking && Refresh::may_load(&url, &level_of) => {
                live.taking = true;
                let events = self.events.clone();
                if let Some(view) = &live.view {
                    view.snapshot_png(Some(f64::from(2. * CLIP_WIDTH)), move |png| drop(events.unbounded_send(Msg::LiveShot(generation, url.clone(), png))));
                }
            }
            Step::Read(..) if !live.taking => self.live_skipped(cx),
            Step::Rebuild(url) if Refresh::may_load(&url, &level_of) => self.live_load(url, false, cx),
            Step::Rebuild(_) | Step::Skip => self.live_skipped(cx),
            Step::Read(..) | Step::Keep => {}
        }
    }

    pub(crate) fn live_shot(&mut self, generation: u64, shown: &Url, png: Option<Vec<u8>>, cx: &mut Context<Self>) {
        let Some(profile) = self.live_of(generation) else { return };
        let level_of = self.level_in(profile);
        let Some(e) = &mut self.easels else { return };
        let Some(live) = e.live.as_mut().filter(|l| l.taking) else { return };
        let item = live.refresh.item();
        let png = png.map(|p| format!("data:image/png;base64,{}", engine::agent_scripts::base64(&p)));
        let next = live.refresh.taken(&self.core.disk, shown, level_of, png.as_deref());
        if let Some(item) = item
            && let Ok(Some(png)) = self.core.disk.easel_image(e.profile, item)
        {
            e.images.insert(item, Arc::new(Image::from_bytes(ImageFormat::Png, png)));
        }
        self.live_next(next, cx);
    }

    fn live_timed_out(&mut self, page: u64, cx: &mut Context<Self>) {
        if self.easels.as_ref().and_then(|e| e.live.as_ref()).is_some_and(|l| l.page == page) {
            self.live_skipped(cx);
        }
    }

    fn live_skipped(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.easels.as_mut().and_then(|e| e.live.as_mut()) else { return };
        let next = live.refresh.skipped();
        self.live_next(next, cx);
    }

    fn live_next(&mut self, next: Option<Url>, cx: &mut Context<Self>) {
        match next {
            Some(url) => self.live_load(url, true, cx),
            None => {
                if let Some(e) = &mut self.easels {
                    e.live = None;
                }
            }
        }
        cx.notify();
    }
}

pub fn render(b: &Browser, window: &mut Window, cx: &mut Context<Browser>) -> Option<gpui::Stateful<gpui::Div>> {
    let e = b.easels.as_ref()?;
    let easels = &e.list;
    let focused = |input: &Entity<TextInput>| input.focus_handle(cx).is_focused(window);
    let list = div()
        .w(px(LIST_WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .gap_2()
        .child(caption("Easels"))
        .child(group().child(crate::settings::editor_row(true, "Name", &e.title, focused(&e.title))))
        .child(tab_stop(button("easel-new", "New Easel", false)).on_click(cx.listener(|b, _, _, cx| b.create_easel(cx))))
        .when(easels.is_empty(), |d| d.child(empty_state(Icon::LayoutGrid, EMPTY)))
        .children(easels.iter().map(|easel| easel_row(easel, e, cx)));
    let board = match easels.iter().find(|easel| Some(easel.id) == e.open) {
        Some(easel) => board(easel, e, window, cx).into_any_element(),
        None => div().flex_1().child(note(INTRO)).into_any_element(),
    };
    Some(
        div()
            .id("easels")
            .flex_1()
            .min_h_0()
            .flex()
            .gap_4()
            .p_4()
            .text_size(px(TEXT))
            .child(list)
            .child(div().flex_1().min_w_0().flex().flex_col().gap_2().child(board).children(e.error.clone().map(crate::settings::warning))),
    )
}

fn easel_row(easel: &Easel, e: &Easels, cx: &mut Context<Browser>) -> AnyElement {
    let (id, open) = (easel.id, e.open == Some(easel.id));
    let deleting = e.deleting == Some(id);
    div()
        .id(("easel", id as u64))
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .h(px(Theme::tab_row()))
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .when(open, |d| d.bg(Theme::lifted()))
        .hover(|d| d.bg(Theme::hover()))
        .child(div().flex_1().min_w_0().when(open, |d| d.font_weight(FontWeight::MEDIUM)).one_line(SharedString::from(easel.title.clone())))
        .when(open, |d| {
            d.child(
                tab_stop(if deleting { button("easel-delete", "Delete", true) } else { icon_button("easel-delete", Icon::Trash, true) })
                    .tooltip(ui::controls::tooltip("Delete Easel", None))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        b.delete_easel(id, cx);
                    })),
            )
        })
        .on_click(cx.listener(move |b, _, _, cx| {
            if b.easels.as_ref().is_some_and(|e| e.open != Some(id)) {
                b.open_easel(Some(id), cx);
                b.refresh_live(cx);
            }
        }))
        .into_any_element()
}

fn board(easel: &Easel, e: &Easels, window: &mut Window, cx: &mut Context<Browser>) -> impl IntoElement {
    let focused = e.text.focus_handle(cx).is_focused(window);
    let items: Vec<AnyElement> = e
        .items
        .iter()
        .map(|item| {
            let frame = e.drag.as_ref().filter(|d| d.id == item.id).map_or(item.frame, |d| d.frame);
            item_card(item, frame, e.images.get(&item.id).cloned(), cx)
        })
        .collect();
    let canvas = div()
        .id("easel-canvas")
        .flex_1()
        .min_h_0()
        .overflow_scroll()
        .rounded(px(Theme::radius_card()))
        .bg(Theme::panel())
        .on_mouse_move(cx.listener(|b, event: &MouseMoveEvent, _, cx| b.drag_easel_item(event, cx)))
        .on_mouse_up(MouseButton::Left, cx.listener(|b, _, _, cx| b.drop_easel_item(cx)))
        .child(div().relative().w(px(EASEL_CANVAS.0)).h(px(EASEL_CANVAS.1)).children(items));
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(TEXT + 4.)).font_weight(FontWeight::SEMIBOLD).child(easel.title.clone()))
        .child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(group().flex_1().child(crate::settings::editor_row(true, "Note", &e.text, focused)))
                .child(tab_stop(button("easel-add-note", "Add Note", false)).on_click(cx.listener(|b, _, _, cx| b.add_easel_note(cx))))
                .when(e.has_live(), |d| d.child(tab_stop(button("easel-refresh", REFRESH, false)).on_click(cx.listener(|b, _, _, cx| b.refresh_live(cx))))),
        )
        .when(e.items.is_empty(), |d| d.child(note(EMPTY_EASEL)))
        .child(canvas)
}

fn item_card(item: &EaselItem, (x, y, w, h): (f32, f32, f32, f32), image: Option<Arc<Image>>, cx: &mut Context<Browser>) -> AnyElement {
    let id = item.id;
    let url = item.url.clone();
    let head = div()
        .flex()
        .items_center()
        .gap_1()
        .h(px(24.))
        .px_1()
        .cursor_grab()
        .text_size(px(TEXT_SMALL))
        .text_color(Theme::muted())
        .child(div().flex_1().min_w_0().one_line(SharedString::from(match item.kind {
            EaselItemKind::Note => String::from("Note"),
            EaselItemKind::Clip => browser_core::command::display_host(&item.url),
        })))
        .when(item.kind == EaselItemKind::Clip, |d| {
            let live = item.live;
            d.child(
                icon_button(("easel-live", id as u64), Icon::Zap, true)
                    .when(live, |d| d.bg(Theme::selected()))
                    .tooltip(ui::controls::tooltip(if live { STOP_LIVE } else { KEEP_LIVE }, None))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |b, _, _, cx| b.set_clip_live(id, !live, cx))),
            )
            .child(
                icon_button(("easel-open", id as u64), Icon::ArrowUpRight, true)
                    .tooltip(ui::controls::tooltip("Open Page", None))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |b, _, window, cx| {
                        b.close_command(window, cx);
                        b.open_url(&url, window, cx);
                    })),
            )
        })
        .child(
            icon_button(("easel-remove", id as u64), Icon::Close, true)
                .tooltip(ui::controls::tooltip("Remove", None))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |b, _, _, cx| b.delete_easel_item(id, cx))),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |b, event: &MouseDownEvent, _, cx| {
                if let Some(e) = &mut b.easels
                    && let Some(item) = e.items.iter().find(|i| i.id == id)
                {
                    e.drag = Some(Drag { id, from: event.position, frame: item.frame });
                    cx.notify();
                }
            }),
        );
    let body = match (item.kind, image) {
        (EaselItemKind::Clip, Some(image)) => div().flex_1().min_h_0().overflow_hidden().rounded(px(4.)).child(img(image).size_full()),
        _ => div().flex_1().min_h_0().overflow_hidden().px_1().child(item.text.clone()),
    };
    div()
        .id(("easel-item", id as u64))
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .flex()
        .flex_col()
        .p_1()
        .rounded(px(Theme::radius_row()))
        .bg(Theme::surface())
        .shadow(Theme::lifted_shadow())
        .child(head)
        .child(body)
        .into_any_element()
}

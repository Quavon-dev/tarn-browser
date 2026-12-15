// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::browser::context::Cmd;
use crate::{
    browser::Browser,
    prefs::Pref,
    sidebar::{DraggedBookmark, bookmark_drag, site_icon},
};
use engine::menu::Item;
use gpui::{Bounds, DragMoveEvent, Entity, Focusable, MouseButton, Pixels, Point, SharedString, Subscription, Window, div, prelude::*, px};
use store::Id;
use ui::{
    controls::{button, field},
    icon::{Icon, icon},
    text::OneLine,
    text_input::{TextInput, TextInputEvent},
    theme::Theme,
};
type Rect = Bounds<Pixels>;
#[derive(Default)]
pub(crate) struct State {
    profile: Option<(bool, Id)>,
    path: Vec<(Id, Rect)>,
    editor: Option<Editor>,
    rects: Vec<Rect>,
    pub clipboard: Option<((bool, Id), Id, bool)>,
    lists: std::collections::HashMap<Id, gpui::ScrollHandle>,
    generation: u64,
    pub strip: gpui::ScrollHandle,
    pub overflow: std::rc::Rc<std::cell::Cell<Rect>>,
    pub anchor: std::rc::Rc<std::cell::Cell<Rect>>,
    context: Option<(Point<Pixels>, Vec<Item<Cmd>>)>,
    pending: Option<(usize, Id)>,
}
struct Editor {
    id: Option<Id>,
    parent: Option<Id>,
    name: Entity<TextInput>,
    url: Option<Entity<TextInput>>,
    _events: Vec<Subscription>,
    error: bool,
    x: f32,
    y: f32,
}
impl State {
    pub fn visible(&self) -> bool {
        self.context.is_some() || self.browsing() || self.editor.is_some()
    }
    pub fn browsing(&self) -> bool {
        !self.path.is_empty()
    }
    pub fn contains_row(&self, id: Id, at: Point<Pixels>) -> bool {
        self.path.iter().enumerate().any(|(i, (parent, _))| *parent == id && self.rects.get(i).is_some_and(|r| r.contains(&at)))
    }
    pub fn outside(&self, p: Point<Pixels>) -> bool {
        self.visible() && !self.rects.iter().any(|r| r.contains(&p)) && !self.path.first().is_some_and(|(_, r)| r.contains(&p))
    }
}
impl Browser {
    pub(crate) fn close_bar(&mut self, cx: &mut Context<Self>) {
        self.bar.context = None;
        self.bar.generation = self.bar.generation.wrapping_add(1);
        self.bar.lists.clear();
        self.bar.path.clear();
        self.bar.editor = None;
        self.bar.pending = None;
        self.bookmark_drop = None;
        cx.notify();
    }
    pub(crate) fn bar_context(&mut self, items: Vec<Item<Cmd>>, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.bar.visible() {
            self.bar_focus(w, cx);
        }
        self.bar.editor = None;
        self.bar.pending = None;
        self.bar.context = Some((w.mouse_position(), items));
        cx.notify();
    }
    fn bar_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.bar.profile = self.model.profile();
        #[cfg(windows)]
        if let Some(host) = &self.host {
            host.focus();
        }
        w.focus(&self.focus);
        #[cfg(windows)]
        let generation = self.bar.generation;
        #[cfg(windows)]
        cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                if !this
                    .update_in(cx, |b, w, cx| {
                        if generation != b.bar.generation || !b.bar.visible() {
                            return false;
                        }
                        if b.menu_open == 0 && (!w.is_window_active() || b.host.as_ref().is_some_and(|h| h.page_has_focus())) {
                            b.close_bar(cx);
                            return false;
                        }
                        if cx.active_drag_is::<DraggedBookmark>() {
                            let at = w.mouse_position();
                            for (id, _) in b.bar.path.iter().rev() {
                                let Some(list) = b.bar.lists.get(id) else { continue };
                                let area = list.bounds();
                                if !area.contains(&at) {
                                    continue;
                                }
                                let dy = if at.y - area.top() < px(14.) {
                                    28.
                                } else if area.bottom() - at.y < px(14.) {
                                    -28.
                                } else {
                                    0.
                                };
                                if dy != 0. {
                                    let mut offset = list.offset();
                                    offset.y = (offset.y + px(dy)).max(-list.max_offset().height).min(px(0.));
                                    if offset != list.offset() {
                                        list.set_offset(offset);
                                        b.bar.pending = None;
                                        b.bookmark_drop = None;
                                        cx.notify();
                                    }
                                }
                                break;
                            }
                        }
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }
    pub fn toggle_bar_folder(&mut self, id: Id, at: Rect, w: &mut Window, cx: &mut Context<Self>) {
        let same = self.bar.path.first().is_some_and(|p| p.0 == id);
        self.close_bar(cx);
        if !same {
            self.bar_focus(w, cx);
            self.bar.path.push((id, at));
        }
    }
    pub fn hover_bar(&mut self, depth: usize, id: Id, folder: bool, at: Rect, w: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(windows) || self.bar.context.is_some() || self.bar.editor.is_some() || depth > self.bar.path.len() {
            return;
        }
        if self.bar.path.get(depth).is_some_and(|p| p.0 == id) {
            self.bar.pending = None;
            return;
        }
        if self.bar.pending == Some((depth, id)) {
            return;
        }
        self.bar.pending = Some((depth, id));
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(180)).await;
            this.update_in(cx, |b, w, cx| {
                if b.bar.pending != Some((depth, id)) {
                    return;
                }
                b.bar.pending = None;
                if !at.contains(&w.mouse_position()) || depth > b.bar.path.len() || (!b.bar.browsing() && !cx.active_drag_is::<DraggedBookmark>()) {
                    return;
                }
                if !b.bar.browsing() {
                    b.bar_focus(w, cx);
                }
                b.bar.path.truncate(depth);
                if folder {
                    b.bar.path.push((id, at));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    pub fn edit_bar(&mut self, id: Option<Id>, parent: Option<Id>, folder: bool, w: &mut Window, cx: &mut Context<Self>) {
        let (name, url) = if let Some(id) = id {
            let Some(m) = self.bookmarks.iter().find(|m| m.id == id) else { return };
            (m.title.clone(), m.url.clone())
        } else if folder {
            ("Nova pasta".into(), None)
        } else {
            let (title, url) = self.bookmark_target(None).unwrap_or_default();
            (title, Some(url))
        };
        let (x, y) = self
            .bar
            .path
            .first()
            .map(|(_, r)| (f32::from(r.left()), f32::from(r.bottom())))
            .unwrap_or((f32::from(w.mouse_position().x), f32::from(self.bar.anchor.get().bottom()).max(48.)));
        self.close_bar(cx);
        self.bar_focus(w, cx);
        let mut events = vec![];
        let mut input = |label, value: String| {
            let entry = cx.new(|cx| {
                let mut t = TextInput::new(label, cx).tab_stop();
                t.set_text(value, cx);
                t.select_all_from_start(cx);
                t
            });
            events.push(cx.subscribe_in(&entry, w, |b, _, ev, _, cx| match ev {
                TextInputEvent::Submit => b.save_bar(cx),
                TextInputEvent::Cancel => b.close_bar(cx),
                _ => {}
            }));
            entry
        };
        let name = input("Nome", name);
        let url = url.map(|s| input("URL", s));
        w.focus(&name.focus_handle(cx));
        self.bar.editor = Some(Editor { id, parent, name, url, _events: events, error: false, x, y });
    }
    fn save_bar(&mut self, cx: &mut Context<Self>) {
        let Some(e) = &self.bar.editor else { return };
        let Some((private, profile)) = self.model.profile().filter(|p| Some(*p) == self.bar.profile) else { return };
        let title = e.name.read(cx).text().trim().to_owned();
        let url = e.url.as_ref().map(|u| u.read(cx).text().trim().to_owned());
        let valid = url.as_ref().is_none_or(|s| {
            url::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "file"))
                || self.bookmarks.iter().any(|m| Some(m.id) == e.id && m.url.as_ref() == Some(s))
        });
        let store = self.store(private);
        if valid
            && (!title.is_empty() || url.is_some())
            && match (e.id, url.as_deref()) {
                (Some(id), Some(s)) => store.edit_bookmark_page(id, &title, s).is_ok(),
                (Some(id), None) => store.rename_bookmark(id, &title).is_ok(),
                (None, url) => store.add_bookmark(profile, e.parent, url, &title, browser_core::now()).is_ok(),
            }
        {
            self.reload_bookmarks(cx);
            self.close_bar(cx);
        } else {
            self.bar.editor.as_mut().unwrap().error = true;
            cx.notify();
        }
    }
}
pub(crate) fn render(b: &mut Browser, w: &mut Window, cx: &mut Context<Browser>) -> Vec<gpui::AnyElement> {
    if b.bar.visible()
        && (b.bar.profile != b.model.profile()
            || (!b.pref(Pref::BookmarkBar) && b.manager.is_none())
            || b.bar.path.iter().any(|(id, _)| *id != 0 && !b.bookmarks.iter().any(|m| m.id == *id)))
    {
        b.close_bar(cx);
    }
    let size = w.viewport_size();
    let (vw, vh) = (f32::from(size.width), f32::from(size.height));
    let mut panels = vec![];
    let mut rects = vec![];
    let mut card = |x: f32, y: f32, width: f32, height: f32| {
        let width = width.min((vw - 8.).max(1.));
        let height = height.min((vh - 8.).max(1.));
        let x = x.min(vw - width - 4.).max(0.);
        let y = y.min(vh - height - 4.).max(0.);
        rects.push(Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(width), px(height))));
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .occlude()
            .bg(if Theme::is_light() { gpui::rgb(0xffffff) } else { gpui::rgb(0x202020) })
            .rounded(px(9.))
            .border_1()
            .border_color(Theme::hairline())
            .flex()
            .flex_col()
            .text_size(px(12.))
    };
    if let Some(e) = &b.bar.editor {
        let mut panel = card(e.x, e.y, 362., if e.url.is_some() { 212. } else { 162. })
            .p_3()
            .gap_2()
            .child(if e.id.is_none() && e.url.is_some() {
                "Adicionar página"
            } else if e.url.is_some() {
                "Editar favorito"
            } else if e.id.is_some() {
                "Renomear pasta"
            } else {
                "Adicionar pasta"
            })
            .child(field(e.name.focus_handle(cx).is_focused(w)).child(e.name.clone()));
        if let Some(url) = &e.url {
            panel = panel.child(field(url.focus_handle(cx).is_focused(w)).child(url.clone()));
        }
        if e.error {
            panel = panel.child(div().text_color(Theme::danger()).child("Confira o nome e o endereço completo."));
        }
        panels.push(
            panel
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(button("cancel-bar", "Cancelar", false).on_click(cx.listener(|b, _, _, cx| b.close_bar(cx))))
                        .child(button("save-bar", "Salvar", true).on_click(cx.listener(|b, _, _, cx| b.save_bar(cx)))),
                )
                .into_any_element(),
        );
    }
    for (depth, &(parent, at)) in b.bar.path.iter().enumerate() {
        let mut children = b.bookmarks.iter().filter(|m| m.parent_id == (parent != 0).then_some(parent)).collect::<Vec<_>>();
        if parent == 0 {
            let strip = &b.bar.strip;
            let first = (0..children.len()).find(|i| strip.bounds_for_item(*i).is_some_and(|r| r.right() > strip.bounds().right()));
            if let Some(i) = first {
                children.drain(..i);
            }
        }
        let width = 350.;
        let x = if depth == 0 {
            f32::from(at.left())
        } else if f32::from(at.right()) + width < vw {
            f32::from(at.right())
        } else {
            f32::from(at.left()) - width
        };
        let y = if depth == 0 { f32::from(at.bottom()) } else { f32::from(at.top()) - 6. };
        let height = (children.len().max(1) as f32 * 28. + 14.).min((vh - f32::from(b.bar.path[0].1.bottom()) - 6.).max(42.));
        let scroll = b.bar.lists.entry(parent).or_default().clone();
        let mut list = div().id(("bookmark-list", parent as u64)).track_scroll(&scroll).flex_1().min_h_0().overflow_y_scroll().on_scroll_wheel(cx.listener(
            move |b, _, _, cx| {
                b.bar.path.truncate(depth + 1);
                b.bar.pending = None;
                cx.notify();
            },
        ));
        if children.is_empty() {
            list = list.child(div().px_3().h(px(28.)).text_color(Theme::muted()).child("(Vazio)"));
        }
        for mark in children {
            let id = mark.id;
            let folder = mark.url.is_none();
            let title = SharedString::from(crate::browser::context::bar_label(mark));
            let leading = match &mark.url {
                Some(s) => site_icon(b, s, 16.),
                None => icon(Icon::Folder, 16., Theme::muted()).into_any_element(),
            };
            let bounds = std::rc::Rc::<std::cell::Cell<Rect>>::default();
            let hover = bounds.clone();
            let row = crate::sidebar::keyboard_row(div().id(("bar-child", id as u64)), move |b, w, cx| b.bar_menu(id, false, w, cx), cx)
                .relative()
                .flex()
                .h(px(28.))
                .px_3()
                .gap_2()
                .items_center()
                .cursor_pointer()
                .hover(|s| s.bg(Theme::hover()))
                .child(crate::address::measure(bounds.clone()))
                .child(leading)
                .child(div().flex_1().min_w_0().one_line(title.clone()))
                .when(folder, |d| d.child("›"))
                .on_hover(cx.listener(move |b, over, w, cx| {
                    if *over {
                        b.hover_bar(depth + 1, id, folder, hover.get(), w, cx);
                    }
                }))
                .on_drag_move(cx.listener(move |b, e: &DragMoveEvent<DraggedBookmark>, w, cx| {
                    if b.bar.contains_row(parent, e.event.position) && e.bounds.contains(&e.event.position) && e.drag(cx).id != id {
                        b.hover_bar(depth + 1, id, folder, e.bounds, w, cx);
                    }
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.bar_menu(id, false, w, cx)))
                .on_click(cx.listener(move |b, _, w, cx| {
                    if folder {
                        b.bar.path.truncate(depth + 1);
                        b.bar.path.push((id, bounds.get()));
                        cx.notify();
                    } else if let Some(url) = b.bookmarks.iter().find(|m| m.id == id).and_then(|m| m.url.clone()) {
                        b.close_bar(cx);
                        b.open_url(&url, w, cx);
                    }
                }));
            list = list.child(bookmark_drag(b, row, id, Some(false), folder, title, cx));
        }
        panels.push(
            card(x, y, width, height)
                .py(px(6.))
                .id(("bookmark-panel", parent as u64))
                .child(list)
                .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.bar_menu(parent, false, w, cx)))
                .on_drop(cx.listener(move |b, d: &DraggedBookmark, _, cx| {
                    if b.model.profile() == d.profile {
                        b.drop_at_end(d.id, (parent != 0).then_some(parent), cx);
                        b.close_bar(cx);
                    }
                }))
                .into_any_element(),
        );
    }
    if let Some((pos, items)) = &b.bar.context {
        let height = items.iter().map(|m| if matches!(m, Item::Separator) { 13. } else { 28. }).sum::<f32>() + 16.;
        let mut menu = div().id("bar-actions").flex_1().min_h_0().overflow_y_scroll();
        for (ix, item) in items.iter().enumerate() {
            let (title, enabled, cmd) = match item {
                Item::Separator => {
                    menu = menu.child(div().h(px(13.)).flex().items_center().child(div().h(px(1.)).w_full().bg(Theme::hairline())));
                    continue;
                }
                Item::Submenu(title, _) => (title.clone(), true, None),
                Item::Action { title, enabled, value, checked, .. } => {
                    (if *checked { format!("✓  {title}") } else { title.clone() }, *enabled, Some(value.clone()))
                }
            };
            let row = div()
                .id(("bar-action", ix))
                .flex()
                .items_center()
                .h(px(28.))
                .px_4()
                .justify_between()
                .child(title)
                .when(cmd.is_none(), |d| d.child("›"))
                .when(!enabled, |d| d.text_color(Theme::muted()))
                .when(enabled, |d| {
                    d.tab_index(0).focus(|s| s.bg(Theme::hover())).hover(|s| s.bg(Theme::hover())).on_click(cx.listener(move |b, _, w, cx| {
                        let Some((_, mut items)) = b.bar.context.take() else { return };
                        if let Some(cmd) = cmd.clone() {
                            b.run(cmd, w, cx);
                        } else if let Item::Submenu(_, moves) = items.remove(ix) {
                            b.show_menu(moves, w, cx);
                        }
                        cx.notify();
                    }))
                });
            menu = menu.child(row);
        }
        panels.push(card(f32::from(pos.x), f32::from(pos.y), 314., height).py(px(7.)).child(menu).into_any_element());
    }
    #[cfg(windows)]
    if !rects.is_empty() || !b.bar.rects.is_empty() {
        let cuts = rects.iter().map(|r| [r.left(), r.top(), r.size.width, r.size.height].map(|p| f32::from(p) as f64)).collect::<Vec<_>>();
        for v in b.views.values() {
            v.set_menu_cutouts(&cuts);
        }
    }
    b.bar.rects = rects;
    panels
}

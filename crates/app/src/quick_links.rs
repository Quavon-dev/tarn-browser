// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::quick_links::{self, Edit, MAX, MenuCommand, MenuItem, QuickLink};
use browser_core::tabs::Opened;
use engine::menu::Item;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, actions, div, hsla, prelude::FluentBuilder, px,
};
use ui::controls::{button, field, tab_stop};
use ui::icon::{Icon, icon};
use ui::motion::{POP, bounce, hover_fill, spring, transition};
use ui::text::OneLine;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{Elevation, TEXT, TEXT_SMALL, TEXT_TITLE, Theme};
use url::Url;

use crate::browser::Browser;
use crate::browser::context::Cmd;
use crate::prefs::Pref;

actions!(tarn, [AddQuickLink, ToggleQuickLinks]);

const TILE: f32 = 46.;
const GLYPH: f32 = 20.;
const CELL: f32 = 72.;

pub fn listen(root: Div, cx: &mut Context<Browser>) -> Div {
    root.on_action(cx.listener(|b, _: &AddQuickLink, w, cx| b.open_link_card(None, w, cx)))
        .on_action(cx.listener(|b, _: &ToggleQuickLinks, _, cx| b.set_pref(Pref::QuickLinks, !b.pref(Pref::QuickLinks), cx)))
}

pub(crate) struct LinkCard {
    ix: Option<usize>,
    owner: (Option<(bool, store::Id)>, usize),
    name: Entity<TextInput>,
    url: Entity<TextInput>,
    error: Option<&'static str>,
    _inputs: [Subscription; 2],
}

impl Browser {
    pub(crate) fn quick_links(&self) -> std::rc::Rc<Vec<QuickLink>> {
        self.core.quick_links(self.model.profile())
    }

    fn quick_links_editable(&self) -> bool {
        self.core.quick_links_editable(self.model.profile())
    }

    fn open_quick_link(&mut self, url: &str, background: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(url) = Url::parse(url) else { return };
        let url = self.clean_user_load(url, cx);
        if background && !self.model.burner_shown() && self.routed_space(&url).is_none() {
            if self.model.open_tab(&self.core, url.as_str(), self.saved.web_engine, Opened::Typed, self.tab_placement).is_some() {
                self.reload_space();
                cx.notify();
            }
            return;
        }
        self.close_command(window, cx);
        if !self.open_routed(&url, window, cx) {
            self.new_tab(&url, window, cx);
        }
    }

    fn quick_link_menu(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let items = quick_links::menu(ix, self.quick_links().len(), self.quick_links_editable())
            .into_iter()
            .map(|item| match item {
                MenuItem::Command(command, label, enabled) => Item::action(label, Cmd::QuickLink(command, ix)).enabled(enabled),
                MenuItem::Separator => Item::Separator,
                MenuItem::Shown(label) => Item::action(label, Cmd::QuickLink(MenuCommand::Hide, ix)).checked(true),
            })
            .collect();
        self.show_menu(items, window, cx);
    }

    pub(crate) fn quick_link_command(&mut self, command: MenuCommand, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        match (command, quick_links::menu_edit(command, ix)) {
            (MenuCommand::OpenInNewTab, _) => {
                if let Some(url) = self.quick_links().get(ix).map(|l| l.url.clone()) {
                    return self.open_quick_link(&url, true, window, cx);
                }
            }
            (MenuCommand::Edit, _) => return self.open_link_card(Some(ix), window, cx),
            (MenuCommand::Hide, _) => self.set_pref(Pref::QuickLinks, false, cx),
            (_, Some(edit)) => {
                if let Err(why) = self.edit_quick_links(edit, cx) {
                    self.show_toast_as(browser_core::toast::Tone::Warning, why, None, cx);
                }
            }
            (_, None) => {}
        }
        self.keep_command_focus(self.command_mode.is_some(), window, cx);
    }

    fn edit_quick_links(&mut self, edit: Edit, cx: &mut Context<Self>) -> Result<(), &'static str> {
        self.core.edit_quick_links(self.model.profile(), edit)?;
        crate::shared::others(cx, |_, _, cx| cx.notify());
        cx.notify();
        Ok(())
    }

    pub(crate) fn open_link_card(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let links = self.quick_links();
        let refused = match ix {
            _ if !self.quick_links_editable() => Some(quick_links::READ_ONLY),
            None if links.len() >= MAX => Some(quick_links::FULL),
            _ => None,
        };
        if let Some(why) = refused {
            return self.show_toast_as(browser_core::toast::Tone::Warning, why, None, cx);
        }
        let link = match ix {
            Some(ix) => match links.get(ix) {
                Some(link) => Some(link.clone()),
                None => return,
            },
            None => None,
        };
        if self.inline_editing() {
            self.close_command(window, cx);
        }
        if self.model.active.is_some() {
            self.start_page(true, window, cx);
        }
        let input = |placeholder: &'static str, text: String, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new(placeholder, cx);
                input.set_text(text, cx);
                input
            })
        };
        let name = input(quick_links::NAME, link.as_ref().map(|l| l.title.clone()).unwrap_or_default(), cx);
        let url = input("example.com", link.map(|l| l.url).unwrap_or_default(), cx);
        let events = |b: &mut Browser, _: &Entity<TextInput>, event: &TextInputEvent, window: &mut Window, cx: &mut Context<Browser>| match event {
            TextInputEvent::Submit => b.save_link_card(window, cx),
            TextInputEvent::Cancel => b.close_link_card(window, cx),
            TextInputEvent::Changed => {
                if let Some(card) = b.quick_link_card.as_mut() {
                    card.error = None;
                    cx.notify();
                }
            }
            _ => {}
        };
        let _inputs = [cx.subscribe_in(&name, window, events), cx.subscribe_in(&url, window, events)];
        window.focus(&gpui::Focusable::focus_handle(name.read(cx), cx));
        let owner = (self.model.profile(), self.model.space_ix);
        self.quick_link_card = Some(LinkCard { ix, owner, name, url, error: None, _inputs });
        cx.notify();
    }

    fn save_link_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.quick_link_card.as_ref() else { return };
        if card.owner != (self.model.profile(), self.model.space_ix) {
            self.close_link_card(window, cx);
            return self.show_toast_as(browser_core::toast::Tone::Warning, quick_links::NOT_SAVED, None, cx);
        }
        let (title, url) = (card.name.read(cx).text().trim().to_owned(), card.url.read(cx).text().trim().to_owned());
        let edit = match card.ix {
            Some(ix) => Edit::Replace { ix, title, url },
            None => Edit::Add { title, url },
        };
        match self.edit_quick_links(edit, cx) {
            Ok(()) => self.close_link_card(window, cx),
            Err(why) => {
                if let Some(card) = self.quick_link_card.as_mut() {
                    card.error = Some(why);
                }
                cx.notify();
            }
        }
    }

    fn close_link_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_link_card.take().is_some() {
            match self.command_mode {
                Some(_) => self.keep_command_focus(true, window, cx),
                None => window.focus(&self.focus),
            }
            cx.notify();
        }
    }

    fn link_card_tab(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.quick_link_card.as_ref() else { return };
        if e.keystroke.key != "tab" {
            return;
        }
        let name = gpui::Focusable::focus_handle(card.name.read(cx), cx);
        let url = gpui::Focusable::focus_handle(card.url.read(cx), cx);
        window.focus(if name.is_focused(window) { &url } else { &name });
        cx.stop_propagation();
    }
}

pub(crate) fn row(b: &Browser, typing: bool, cx: &mut Context<Browser>) -> Option<AnyElement> {
    if !b.pref(Pref::QuickLinks) || (typing && !b.suggestions.is_empty()) {
        return None;
    }
    let links = b.quick_links();
    if links.is_empty() {
        return None;
    }
    let add = b.quick_links_editable() && links.len() < MAX;
    let tiles = links.iter().enumerate().map(|(ix, link)| {
        let url = link.url.clone();
        let middle = link.url.clone();
        crate::sidebar::keyboard_row(
            cell(("quick-link", ix), crate::sidebar::site_icon(b, &link.url, GLYPH), link.label().into()),
            move |b, w, cx| b.quick_link_menu(ix, w, cx),
            cx,
        )
        .tooltip(ui::controls::tooltip(browser_core::text::bounded_url(&link.url), None))
        .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
            cx.stop_propagation();
            b.open_quick_link(&url, e.modifiers().secondary(), w, cx);
        }))
        .on_mouse_up(MouseButton::Middle, cx.listener(move |b, _, w, cx| b.open_quick_link(&middle, true, w, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.quick_link_menu(ix, w, cx)))
        .into_any_element()
    });
    let tiles: Vec<AnyElement> = tiles.collect();
    let add = add.then(|| {
        tab_stop(cell(("quick-link-add", 0usize), icon(Icon::Plus, GLYPH, Theme::muted()).into_any_element(), "Add".into()))
            .rounded(px(Theme::radius_tile()))
            .border_2()
            .border_color(gpui::transparent_black())
            .focus(|s| s.opacity(1.).border_color(Theme::accent_text()))
            .tooltip(ui::controls::tooltip(quick_links::ADD, None))
            .on_click(cx.listener(|b, _, w, cx| {
                cx.stop_propagation();
                b.open_link_card(None, w, cx);
            }))
    });
    let add = add.map(|add| {
        transition("quick-link-add-in", b.quick_links_hovered as u8 as f32, POP, add, |e, t| e.opacity(spring(t)).relative().top(px((1. - bounce(t)) * 6.)))
            .into_any_element()
    });
    Some(
        div()
            .id("quick-links")
            .on_hover(cx.listener(|b, hovered: &bool, _, cx| {
                b.quick_links_hovered = *hovered;
                cx.notify();
            }))
            .w(px(680.))
            .max_w_full()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap_3()
            .children(tiles)
            .children(add)
            .into_any_element(),
    )
}

fn cell(id: impl Into<gpui::ElementId>, glyph: AnyElement, label: SharedString) -> gpui::Stateful<Div> {
    let radius = Theme::radius_tile();
    let ink = if crate::themes::floating_start() { crate::float::start_ink() } else { Theme::muted() };
    let tile = div()
        .size(px(TILE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .relative()
        .rounded(px(radius))
        .map(|d| ui::glass::control(d, radius))
        .when(!Theme::floats(), |d| d.bg(Theme::surface()))
        .border_1()
        .border_color(Theme::surface_edge())
        .child(hover_fill(radius))
        .child(glyph);
    div()
        .id(id)
        .w(px(CELL))
        .rounded(px(radius))
        .flex()
        .flex_col()
        .items_center()
        .gap_1p5()
        .cursor_pointer()
        .child(tile)
        .child(div().w_full().flex().justify_center().text_size(px(TEXT_SMALL)).text_color(ink).child(div().min_w_0().flex_shrink().one_line(label)))
}

pub(crate) fn card(b: &Browser, window: &Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let card = b.quick_link_card.as_ref()?;
    let focused = |input: &Entity<TextInput>| gpui::Focusable::focus_handle(input.read(cx), cx).is_focused(window);
    let (name_focused, url_focused) = (focused(&card.name), focused(&card.url));
    let labelled = |name: &'static str, input: &Entity<TextInput>, focused: bool| {
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().w(px(48.)).flex_none().text_color(Theme::muted()).child(name))
            .child(field(focused).flex_1().min_w_0().py_0p5().child(input.clone()))
    };
    let editing = card.ix.is_some();
    let panel = ui::controls::raised_surface(Theme::radius_card(), Elevation::Modal.offset_blur())
        .w(px(380.))
        .max_w_full()
        .p_5()
        .flex()
        .flex_col()
        .gap_3()
        .text_size(px(TEXT))
        .text_color(Theme::text())
        .on_key_down(cx.listener(|b, e: &KeyDownEvent, w, cx| b.link_card_tab(e, w, cx)))
        .child(div().text_size(px(TEXT_TITLE)).font_weight(FontWeight::SEMIBOLD).child(if editing { quick_links::EDIT } else { quick_links::ADD }))
        .child(labelled(quick_links::NAME, &card.name, name_focused))
        .child(labelled(quick_links::URL, &card.url, url_focused))
        .children(card.error.map(|e| div().text_size(px(TEXT_SMALL)).text_color(Theme::danger()).child(e)))
        .child(
            div()
                .pt_1()
                .flex()
                .justify_end()
                .gap_2()
                .child(tab_stop(button(("quick-link-card", 0usize), "Cancel", false)).on_click(cx.listener(|b, _, w, cx| b.close_link_card(w, cx))))
                .child(
                    tab_stop(button(("quick-link-card", 1usize), if editing { "Save" } else { "Add" }, true))
                        .on_click(cx.listener(|b, _, w, cx| b.save_link_card(w, cx))),
                ),
        );
    Some(
        div()
            .id("quick-link-card")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .bg(hsla(0., 0., 0., 0.3))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(panel)
            .into_any_element(),
    )
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::theme::Selection;
use browser_core::theme_library::{self as library, Offer};
use browser_core::{floating, prefs, site};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, Image, ImageFormat, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Rgba,
    SharedString, Stateful, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px, rgb, rgba,
};
use shield::ShieldLevel;
use ui::controls::{secure_button, segment, segmented, sliding_switch, swatch, tab_stop, tooltip};
use ui::icon::{Icon, icon};
use ui::motion::{hover_fill, hover_fill_with, hover_text};
use ui::text::OneLine;
use ui::theme::{Elevation, Secure, Theme};

use crate::browser::{Browser, CommandMode};
use crate::content::{START_FIELD, sections, suggestion_row};
use crate::site_settings::setting_id;

const TOP: f32 = 120.;
const WIDTH: f32 = 640.;
const ROW: f32 = 42.;
const RADIUS: f32 = 26.;
const CARD_RADIUS: f32 = 22.;
const CARD: f32 = 336.;
const EDGE: f32 = 10.;
const STRIP: f32 = 14.;
const PANEL: f32 = 20.;
const MINIATURE: (f32, f32) = (96., 62.);
/// The share of the start page's height at which its sites begin, and the size of their icons.
const SITES: f32 = 0.7;
const SITE_ICON: f32 = 46.;

/// The card open over the page or the start page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Card {
    Site,
    Themes,
}

/// How long the window keeps its size before the lake GPUI draws, stretched until then, is drawn anew.
const LAKE_SETTLES: std::time::Duration = std::time::Duration::from_millis(80);

/// Draws the lake under the start page, anew when the window's size or the theme changed: below
/// the system's glass, or as the returned image, which GPUI draws first.
pub(crate) fn show_lake(b: &mut Browser, shown: bool, window: &mut Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let host = b.host.as_ref()?;
    let native = Theme::liquid().is_some();
    let (size, scale) = (window.viewport_size(), window.scale_factor());
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    let key = Some(((w * scale) as u32, (h * scale) as u32, Theme::generation()));
    let before = b.lake_drawn.get();
    if shown
        && b.lake_drawn.replace(key) != key
        && let Some(lake) = floating::lake(&Theme::tokens(), Theme::is_light(), w, h, h * SITES + SITE_ICON)
    {
        match native {
            true => host.set_scene(lake.as_bytes()),
            false => draw_lake(lake, key, before.is_some(), window, cx),
        }
    }
    host.show_scene(shown);
    let lake = b.lake.clone().filter(|_| shown && !native)?;
    Some(img(lake).absolute().inset_0().size_full().object_fit(ObjectFit::Fill).into_any_element())
}

fn draw_lake(svg: String, key: Option<(u32, u32, u32)>, again: bool, window: &mut Window, cx: &mut Context<Browser>) {
    let width = key.map_or(0, |k| k.0);
    cx.spawn_in(window, async move |this, cx| {
        if again {
            cx.background_executor().timer(LAKE_SETTLES).await;
        }
        if this.read_with(cx, |b, _| b.lake_drawn.get() != key).unwrap_or(true) {
            return;
        }
        let drawn = cx.background_executor().spawn(async move { crate::content::pixmap_image(crate::shield_card::rasterize(&svg, width, false)?) }).await;
        this.update_in(cx, |b, window, cx| {
            let drawn = drawn.filter(|_| b.lake_drawn.get() == key);
            if let Some(old) = drawn.and_then(|lake| b.lake.replace(lake)) {
                cx.drop_image(old, Some(window));
            }
            cx.notify();
        })
        .ok();
    })
    .detach();
}

impl Browser {
    /// Whether the command bar floats over the page, or over the start page once something is typed or the list was asked for.
    pub(crate) fn command_floats(&self, cx: &gpui::App) -> bool {
        self.command_mode.is_some()
            && if self.inline_editing() {
                self.page_beneath()
            } else {
                crate::themes::floating_start()
                    && self.model.active.is_none()
                    && (self.lists_unasked() || self.start_listed || !self.command.read(cx).text().is_empty())
            }
    }

    /// Whether the start page is over a backdrop GPUI draws.
    pub(crate) fn drawn_start(&self) -> bool {
        crate::themes::floating_start() && !crate::themes::lake() && (self.model.active.is_none() || self.command_mode.is_some() && !self.inline_editing())
    }

    /// Whether the command bar lists rows before anything is typed.
    fn lists_unasked(&self) -> bool {
        matches!(self.command_mode, Some(CommandMode::FindInTabs | CommandMode::Snippets))
    }

    /// Whether `card` has something to float over.
    pub(crate) fn card_fits(&self, card: Card) -> bool {
        match card {
            Card::Site => self.page_beneath(),
            Card::Themes => Theme::floats() && (self.page_beneath() || self.model.active.is_none()),
        }
    }

    /// Closes the card; the page gets the focus and a waiting prompt its guard back with the next frame.
    pub(crate) fn drop_float(&mut self) {
        self.float_left |= self.float.take().is_some();
        self.layout_changed();
    }

    pub(crate) fn settle_float(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.float_left) && !self.covered() && self.command_mode.is_none() {
            self.focus_content(window, cx);
            self.prepare_prompt(window, cx);
        }
    }

    pub(crate) fn toggle_float(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        if self.float == Some(card) {
            return self.close_float(window, cx);
        }
        self.float = Some(card);
        self.layout_changed();
        if let Some(host) = &self.host {
            host.focus();
        }
        window.focus(&self.focus_handle(cx));
        cx.notify();
    }

    pub(crate) fn close_float(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_float();
        if self.command_mode.is_some() {
            window.focus(&self.command.focus_handle(cx));
        }
        self.settle_float(window, cx);
        cx.notify();
    }

    /// Opens the theme picker where a card can float over what the window shows, else Settings.
    pub(crate) fn change_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.inline_editing() {
            self.close_command(window, cx);
        }
        if self.card_fits(Card::Themes) {
            self.float = None;
            return self.toggle_float(Card::Themes, window, cx);
        }
        self.open_settings_pane(crate::settings::SettingsPane::Appearance, window, cx);
    }

    fn save_theme(&mut self, saved: Result<(), String>, cx: &mut Context<Self>) {
        if let Err(e) = saved {
            self.show_toast_as(browser_core::toast::Tone::Warning, e, None, cx);
        }
        cx.defer(crate::themes::changed);
    }
}

/// A card on glass; over a start page drawn above the glass, a solid one.
fn sheet(el: Div, radius: f32) -> Div {
    let shape = el.rounded(px(radius)).occlude();
    ui::glass::sheet(shape, radius, rgba(Theme::floating().card), Theme::ring(), Elevation::Popover.offset_blur())
}

/// The row of tabs below the page, on glass of its own while the page lies beneath.
pub(crate) fn strip(beneath: bool, build: impl FnOnce() -> AnyElement) -> AnyElement {
    if !beneath {
        return build();
    }
    let (gap, radius) = (px(crate::sidebar::inset()), Theme::radius_sheet(STRIP));
    let shape = div().flex_none().mx(gap).mb(gap).rounded(px(radius)).overflow_hidden();
    ui::glass::on_sheet(false, || ui::glass::sheet(shape, radius, rgba(Theme::floating().bar), Theme::ring(), Elevation::Floating.offset_blur()).child(build()))
        .into_any_element()
}

/// Where the panel with the tabs on top and the toolbar ends.
pub(crate) fn panel_bottom() -> f32 {
    crate::sidebar::inset() + crate::tab_strip::chip_size(true).0.max(30.) + crate::toolbar::PANEL_BAR + 8.
}

/// The tabs on top and the toolbar, on one sheet of glass above the page.
pub(crate) fn top_panel(b: &Browser, tabs: AnyElement, bar: AnyElement) -> AnyElement {
    let (gap, radius) = (px(crate::sidebar::inset()), Theme::radius_sheet(PANEL));
    let lights = if b.lights_hidden() { 0. } else { ui::theme::TRAFFIC_LIGHT_INSET - 8. };
    let shape = div().flex_none().mx(gap).mt(gap).rounded(px(radius)).overflow_hidden().flex().flex_col();
    let tabs = div().window_control_area(gpui::WindowControlArea::Drag).pt(px(4.)).pl(px(lights)).map(|d| match ui::controls::window_controls() {
        Some(controls) => d.flex().items_center().child(div().flex_1().min_w_0().child(tabs)).child(controls),
        None => d.child(tabs),
    });
    ui::glass::sheet(shape, radius, rgba(Theme::floating().bar), Theme::ring(), Elevation::Floating.offset_blur())
        .pb(px(4.))
        .child(tabs)
        .child(bar)
        .into_any_element()
}

fn heading(title: &str) -> String {
    title[..1].to_owned() + &title[1..].to_lowercase()
}

fn backdrop(id: &'static str, close: impl Fn(&mut Browser, &mut Window, &mut Context<Browser>) + 'static, cx: &mut Context<Browser>) -> impl IntoElement {
    div().id(id).absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(move |b, _, w, cx| close(b, w, cx)))
}

pub(crate) fn command(b: &Browser, window: &Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    b.command_floats(cx).then(|| ui::glass::on_sheet(false, || command_card(b, window, cx)).into_any_element())
}

fn command_card(b: &Browser, window: &Window, cx: &mut Context<Browser>) -> Div {
    let headers = sections(&b.suggestions);
    let rows = b.suggestions.iter().enumerate().map(|(ix, s)| {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .children(headers[ix].map(|h| {
                div()
                    .mx(px(22.))
                    .mt(px(8.))
                    .mb(px(4.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::muted())
                    .child(heading(h.title()))
            }))
            .child(
                suggestion_row(b, ix, s)
                    .h(px(ROW))
                    .mx(px(8.))
                    .px(px(14.))
                    .gap(px(14.))
                    .text_size(px(14.5))
                    .children((b.actions_page.is_none() && b.row_item(s).is_some()).then(|| {
                        crate::content::more_button(ix, &s.label, ix == b.selected).on_click(cx.listener(move |b, _, _, cx| {
                            cx.stop_propagation();
                            b.open_actions(ix, cx);
                        }))
                    }))
                    .on_click(cx.listener(move |b, _, w, cx| b.submit_command(ix, w, cx))),
            )
    });
    let size = window.viewport_size();
    let left = (b.sidebar_width + 2. * crate::sidebar::inset()) * b.sidebar_shown();
    let width = WIDTH.min(f32::from(size.width) - left - 32.);
    let start = b.model.active.is_none() && !b.lists_unasked();
    let reduce = ui::motion::reduced();
    let card = sheet(div(), Theme::radius_sheet(RADIUS))
        .absolute()
        .top(px(TOP))
        .left(px(left / 2. + (f32::from(size.width) - width) / 2.))
        .w(px(width))
        .max_h(px((f32::from(size.height) - TOP - 24.).min(506.)))
        .flex()
        .flex_col()
        .overflow_hidden()
        .text_color(Theme::text())
        .child(
            div()
                .h(px(62.))
                .flex_none()
                .px(px(22.))
                .flex()
                .items_center()
                .gap(px(14.))
                .text_size(px(20.))
                .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, _, cx| b.suggestion_key(e, cx)))
                .child(icon(Icon::Search, 20., Theme::muted()))
                .child(ui::motion::shake(
                    div().flex_1().min_w_0().overflow_hidden().child(b.command.clone()),
                    ("float-shake", b.rejected),
                    b.rejected == 0 || reduce,
                ))
                .when(b.rejected > 0 && reduce, |d| {
                    d.child(div().flex_none().text_size(px(12.5)).text_color(Theme::danger()).child(browser_core::palette::INVALID_ADDRESS))
                }),
        )
        .when(!b.suggestions.is_empty(), |d| {
            d.child(div().id("float-rows").track_scroll(&b.suggestions_scroll).flex().flex_col().min_h_0().overflow_y_scroll().pb(px(10.)).children(rows))
        });
    let close = move |b: &mut Browser, w: &mut Window, cx: &mut Context<Browser>| match start {
        true => {
            b.start_listed = false;
            b.command.update(cx, |input, cx| input.set_text(String::new(), cx));
            b.update_suggestions(cx);
        }
        false => b.close_command(w, cx),
    };
    div().absolute().inset_0().child(backdrop("float-close", close, cx)).child(card)
}

/// What names on the start page's backdrop are written in.
pub(crate) fn start_ink() -> Rgba {
    match crate::themes::lake() {
        true => rgb(0xffffff),
        false => rgba(Theme::scene().ink(&Theme::tokens())),
    }
}

/// The start page over the lake, or over the backdrop the user or the theme picked instead.
pub(crate) fn start(b: &Browser, window: &Window, floats: bool, servers: Option<Div>, cx: &mut Context<Browser>) -> AnyElement {
    let height = f32::from(window.viewport_size().height);
    let above = if Theme::liquid().is_some() { b.toolbar_strip() } else { crate::toolbar::content_top(b) };
    let at = |share: f32| px(share * height - above);
    let typing = b.command_mode.is_some();
    let field = if typing { b.command.clone().into_any_element() } else { div().child("Search or enter address").into_any_element() };
    let field_at = b.start_backdrop.read(cx).card.clone();
    let ink = start_ink();
    let field_shape = || sheet(div(), Theme::radius_control(START_FIELD));
    // An effect is GPUI's drawing, which would lie over the glass and behind the text.
    let shape = match Theme::search_effect().kind {
        browser_core::effects::Effect::None => field_shape(),
        _ => Theme::without_liquid(field_shape),
    };
    let pill = shape
        .id("start-pill")
        .relative()
        .w_full()
        .h(px(START_FIELD))
        .px(px(22.))
        .flex()
        .items_center()
        .gap(px(14.))
        .text_size(px(17.))
        .text_color(if typing { Theme::text() } else { Theme::muted() })
        .cursor_text()
        .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, _, cx| b.suggestion_key(e, cx)))
        .on_click(cx.listener(|b, _, w, cx| match b.command_mode {
            Some(_) => b.list_start(cx),
            None => b.open_command(CommandMode::NewTab, w, cx),
        }))
        .child(crate::address::measure(field_at))
        .child(icon(Icon::Search, 18., Theme::muted()))
        .child(div().flex_1().min_w_0().overflow_hidden().child(field));
    let pins = browser_core::sidebar::start_favourites(&b.model).into_iter().filter_map(|key| Some((key, b.model.tab(key)?)));
    let tiles = pins.map(|(key, tab)| {
        let title = SharedString::from(crate::tabs::display_title(tab));
        tab_stop(div().id(("start-pin", tab.id as u64)))
            .min_w(px(46.))
            .max_w(px(90.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(7.))
            .cursor_pointer()
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
            .child(div().size(px(SITE_ICON)).rounded(px(13.)).overflow_hidden().child(crate::sidebar::tab_icon(b, &tab.url, SITE_ICON, false)))
            .child(div().max_w_full().one_line(title.clone()))
            .tooltip(tooltip(title, None))
            .on_click(cx.listener(move |b, _, w, cx| b.switch_to(key, w, cx)))
    });
    let line = |top| div().absolute().left_0().right_0().top(top).flex().justify_center();
    let pill = div().relative().w(px(560.)).max_w_full().child(b.search_fx.clone()).child(pill);
    div()
        .flex_1()
        .min_h_0()
        .relative()
        .on_drop(cx.listener(Browser::drop_files))
        .when(!floats, |d| d.child(line(at(floating::SHORE) - px(START_FIELD / 2.)).child(pill)))
        .child(
            line(at(SITES))
                .flex_col()
                .items_center()
                .gap(px(20.))
                .children((!floats).then(|| div().flex().justify_center().gap(px(26.)).children(tiles)))
                .children((!floats).then(|| crate::quick_links::row(b, typing, cx)).flatten())
                .children(servers.filter(|_| !floats)),
        )
        .children(crate::quick_links::card(b, window, cx))
        .child(themes_button(b, cx))
        .into_any_element()
}

/// The start page's way to another theme and Shield level: out of sight until the pointer comes to
/// the corner or the keyboard to a button.
pub(crate) fn themes_button(b: &Browser, cx: &mut Context<Browser>) -> impl IntoElement + use<> {
    let shown = b.start_corner || b.float == Some(Card::Themes);
    let button = |cx: &mut Context<Browser>| {
        let shape = if shown { sheet(div(), 18.) } else { div().rounded(px(18.)) };
        tab_stop(shape.id("themes"))
            .when(!shown, |d| d.opacity(0.).focus(|s| s.opacity(1.).bg(Theme::surface()).shadow(ui::controls::focus_ring())))
            .h(px(36.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .text_color(Theme::text())
            .font_weight(FontWeight::MEDIUM)
            .child(hover_fill(18.))
            .child(icon(Icon::Palette, 16., Theme::text()))
            .child("Themes")
            .on_click(cx.listener(|b, _, w, cx| b.toggle_float(Card::Themes, w, cx)))
    };
    let shield = (Theme::tokens().glass > 0).then(|| {
        let chip = || crate::content::start_shield(b.current_loaded().map(|rt| rt.profile.shield_level).unwrap_or_default(), true);
        shield_corner(if shown && crate::themes::floating_start() { ui::glass::over_page_layer(true, chip) } else { Theme::without_liquid(chip) }, shown, cx)
    });
    let themes = match crate::themes::floating_start() {
        true => ui::glass::on_sheet(false, || button(cx)).into_any_element(),
        false => Theme::without_liquid(|| button(cx)).into_any_element(),
    };
    div()
        .absolute()
        .right_0()
        .bottom_0()
        .pt(px(60.))
        .pl(px(80.))
        .pr(px(22.))
        .pb(px(20.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(crate::address::hover_watch(b, b.start_corner, |b, on| std::mem::replace(&mut b.start_corner, on) != on, cx))
        .children((shown && b.sidebar_shown() < 1.).then(|| ui::glass::over_page_layer(crate::themes::floating_start(), || crate::content::start_space(b, cx))))
        .children(shield)
        .child(themes)
}

fn shield_corner(chip: Stateful<Div>, shown: bool, cx: &mut Context<Browser>) -> impl IntoElement + use<> {
    let at = std::rc::Rc::<std::cell::Cell<_>>::default();
    tab_stop(chip)
        .when(!shown, |d| d.opacity(0.).focus(|s| s.opacity(1.).shadow(ui::controls::focus_ring())))
        .child(crate::address::measure(at.clone()))
        .on_click(cx.listener(move |b, _, w, cx| {
            b.menu_at = Some(at.get());
            b.shield_menu(w, cx);
        }))
}

/// The site card or the theme picker, over a backdrop that closes it.
pub(crate) fn card(b: &Browser, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let start = b.model.active.is_none();
    let card = match b.float? {
        Card::Site if b.page_beneath() => ui::glass::on_sheet(true, || site_card(b, cx).unwrap_or_else(div)).into_any_element(),
        Card::Themes if b.page_beneath() || start && crate::themes::floating_start() => {
            ui::glass::on_sheet(false, || theme_card(b, start, cx)).into_any_element()
        }
        Card::Themes if start && Theme::floats() => Theme::without_liquid(|| theme_card(b, start, cx)).into_any_element(),
        _ => return None,
    };
    Some(div().absolute().inset_0().child(backdrop("card-close", Browser::close_float, cx)).child(card).into_any_element())
}

fn miniature(offer: &Offer, light: bool) -> Div {
    let (w, h) = MINIATURE;
    let Some((tokens, light)) = offer.shown(light) else { return div() };
    let shown = floating::Floating::of(tokens, light, true);
    let edge = if tokens.glass == 0 { rgba(tokens.surface_edge) } else { Rgba { a: 0.3, ..rgb(0xffffff) } };
    let panel = |c: u32| div().rounded(px(5.)).bg(rgba(c)).border_1().border_color(edge);
    let lake =
        floating::lake(tokens, light, 2. * w, 2. * h, 2. * h * SITES).map(|svg| std::sync::Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())));
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .rounded(px(12.))
        .overflow_hidden()
        .bg(rgba(tokens.backdrop.from | 0xff))
        .children(lake.map(|lake| img(lake).absolute().inset_0().size_full().rounded(px(12.))))
        .child(
            panel(shown.bar).absolute().left(px(5.)).top(px(5.)).bottom(px(5.)).w(px(24.)).p(px(4.)).child(div().h(px(3.)).rounded_full().bg(rgba(shown.text))),
        )
        .child(div().absolute().right(px(6.)).bottom(px(6.)).size(px(10.)).rounded_full().bg(rgba(tokens.accent | 0xff)))
}

fn theme_card(b: &Browser, start: bool, cx: &mut Context<Browser>) -> Div {
    let disk = &b.core.disk;
    let selection = Selection::load(disk);
    let themes = library::offers(disk).into_iter().enumerate().map(|(ix, offer)| {
        let chosen = offer.chosen(&selection);
        let name = SharedString::from(offer.name.clone());
        tab_stop(div().id(("theme", ix)))
            .w(px(MINIATURE.0 + 6.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .text_size(px(12.))
            .when(chosen, |d| d.font_weight(FontWeight::SEMIBOLD))
            .child(
                div()
                    .p(px(1.))
                    .rounded(px(15.))
                    .border_2()
                    .border_color(if chosen { Theme::accent_text() } else { rgba(0) })
                    .child(miniature(&offer, Theme::is_light())),
            )
            .child(div().max_w_full().one_line(name))
            .on_click(cx.listener(move |b, _, _, cx| {
                let saved = library::take(&b.core.disk, &offer);
                b.save_theme(saved, cx);
            }))
    });
    let themes: Vec<_> = themes.collect();
    let chosen = prefs::accent_choice(disk);
    let own = b.core.themes.borrow().active.as_ref().map_or(0, |a| a.parsed.tokens.accent >> 8);
    let accents = std::iter::once((prefs::THEME_ACCENT, own)).chain(prefs::ACCENTS).enumerate().map(|(ix, (name, color))| {
        swatch(("accent", ix), rgb(color), ix == chosen, 20.).tooltip(tooltip(name, None)).on_click(cx.listener(move |b, _, _, cx| {
            let saved = prefs::set_accent_choice(&b.core.disk, ix);
            b.save_theme(saved.then_some(()).ok_or_else(|| "The accent could not be saved.".to_owned()), cx);
        }))
    });
    let accents: Vec<_> = accents.collect();
    let more = hover_text(
        "all-appearance",
        tab_stop(div().id("all-appearance")).cursor_pointer().text_size(px(12.5)).child("All appearance settings"),
        Theme::muted(),
        Theme::text(),
    )
    .on_click(cx.listener(|b, _, w, cx| {
        b.drop_float();
        b.open_settings_pane(crate::settings::SettingsPane::Appearance, w, cx);
    }));
    let left = (b.sidebar_width + 2. * crate::sidebar::inset()) * b.sidebar_shown();
    sheet(div(), Theme::radius_sheet(CARD_RADIUS))
        .absolute()
        .map(
            |d| {
                if start { d.right(px(22.)).bottom(px(68.)) } else { d.top(px(if b.top_panel() { panel_bottom() + 8. } else { 52. })).left(px(left.max(EDGE))) }
            },
        )
        .w(px(3. * (MINIATURE.0 + 6.) + 2. * 8. + 2. * 16.))
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .text_color(Theme::text())
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child("Theme"))
        .child(div().id("theme-offers").max_h(px(290.)).overflow_y_scroll().child(div().flex().flex_wrap().gap(px(8.)).children(themes)))
        .child(div().flex().justify_between().px(px(3.)).children(accents))
        .child(div().flex().child(more))
}

fn site_card(b: &Browser, cx: &mut Context<Browser>) -> Option<Div> {
    let (key, url) = b.site()?;
    let host = url.host_str()?.to_owned();
    let excepted = b.cert_excepted(key, &url);
    let secure = !crate::toolbar::site_of(Some(url.clone())).insecure && !excepted;
    // Until a page commits, the address may name one that is not shown.
    let shown =
        b.pages.get(&key).is_some_and(|p| !p.loading && !p.crashed && p.retry.is_none() && p.error.is_none() && p.blocked.is_none() && p.cert.is_none());
    let state = match secure {
        true => shown.then(|| (Icon::Lock, "Secure", Secure::text())),
        false => Some((Icon::TriangleAlert, "Not Secure", Secure::warning())),
    };
    let name = crate::toolbar::host_tail(host.trim_start_matches("www."), crate::toolbar::MAX_HOST);
    let level = b.level_for(url.as_str());
    let (dark, muted) = (b.site_dark(&host), b.tab_muted(key));
    let percent = b.active_view().map_or(100., |v| (v.zoom() * 100.).round());
    let pause_host = crate::blocking::site_host(&url).unwrap_or_default().to_owned();
    let paused = b.site_paused(&pause_host);
    let scope = format!("{}/{:?}/{host}", key.private, b.profile_of(key));
    let marked = b.is_bookmarked(url.as_str());
    let article = b.pages.get(&key).is_some_and(|p| p.article);
    let fill = |id: &'static str, segments: Vec<AnyElement>| segmented(id).w_full().children(segments);
    let levels = [ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown].into_iter().enumerate().map(|(ix, choice)| {
        let host = host.clone();
        tab_stop(segment(("card-level", ix), choice.label(), level == choice))
            .flex_1()
            .justify_center()
            .h(px(28.))
            .on_click(cx.listener(move |b, _, w, cx| b.set_site_shield(&host, Some(choice), w, cx)))
            .into_any_element()
    });
    let levels = levels.collect();
    let origin = crate::blocking::popup_origin(&url);
    let rule = b.site_popups(&origin);
    let popups = site::POPUP_RULES.into_iter().enumerate().map(|(ix, (choice, text))| {
        let origin = origin.clone();
        tab_stop(segment(("card-popups", ix), text, rule == choice)).on_click(cx.listener(move |b, _, _, cx| b.set_site_popups(&origin, choice, cx)))
    });
    let popups: Vec<_> = popups.collect();
    let row = |glyph: Icon, text: &'static str| {
        div().h(px(ROW)).flex().items_center().gap(px(12.)).child(icon(glyph, 16., Secure::text())).child(div().flex_1().child(text))
    };
    let switch = |id: &'static str, on: bool| {
        tab_stop(div().id(id)).flex_none().rounded_full().cursor_pointer().child(sliding_switch(setting_id(id, scope.clone()), on))
    };
    let zoom = |id: &'static str, glyph: Icon, tip: &'static str, action: &'static dyn gpui::Action, factor: f64, cx: &mut Context<Browser>| {
        tab_stop(div().id(id).w(px(28.)).h(px(28.)).flex().items_center().justify_center().cursor_pointer().relative())
            .rounded(px(8.))
            .bg(Secure::control())
            .child(hover_fill_with(8., Secure::hover(), Secure::pressed()))
            .child(icon(glyph, 16., Secure::text()))
            .tooltip(crate::shortcuts::tip(tip, action))
            .on_click(cx.listener(move |b, _, _, cx| b.zoom(Some(factor), cx)))
    };
    let (dark_host, block_host) = (host.clone(), pause_host);
    let (left, top) = crate::question::beside_address(b);
    let close = Browser::drop_float;
    let tiles = [
        tile("card-share", Icon::Share, "Share", true).on_click(cx.listener(move |b, _, w, cx| {
            close(b);
            b.toggle_share_menu(w, cx);
        })),
        tile("card-copy", Icon::Copy, "Copy link", true).on_click(cx.listener(move |b, _, _, cx| {
            close(b);
            b.copy_link(key, false, cx);
        })),
        tile("card-bookmark", if marked { Icon::StarFill } else { Icon::Star }, if marked { "Saved" } else { "Bookmark" }, true).on_click(cx.listener(
            move |b, _, _, cx| {
                if marked {
                    b.unbookmark_tab(None, cx);
                } else {
                    b.bookmark_tab(None, cx);
                }
            },
        )),
        tile("card-reader", Icon::BookOpen, "Reader", article).when(article, |d| {
            d.on_click(cx.listener(move |b, _, w, cx| {
                close(b);
                b.toggle_reader(w, cx);
            }))
        }),
    ];
    let more = hover_text(
        "card-more",
        tab_stop(div().id("card-more")).cursor_pointer().text_size(px(12.5)).child("More site settings"),
        Secure::text(),
        Secure::text(),
    )
    .on_click(cx.listener(move |b, _, w, cx| {
        close(b);
        b.show_site_settings(false, w, cx);
    }));
    let stopped = if paused { "Blocking is off on this site" } else { "trackers and ads stopped here" };
    let radius = Theme::radius_sheet(CARD_RADIUS);
    let shape = div().rounded(px(radius)).occlude();
    let card = ui::glass::site_card(shape, radius, Elevation::Popover.offset_blur())
        .absolute()
        .top(px(top))
        .left(px(left))
        .w(px(CARD))
        .p(px(16.))
        .flex()
        .flex_col()
        .text_color(Secure::text())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .mb(px(14.))
                .font_family(ui::theme::SYSTEM_FONT)
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::sidebar::site_icon(b, url.as_str(), 20.))
                .child(div().flex_1().min_w_0().flex().child(crate::toolbar::tail_first(div(), name, Secure::text())))
                .children(state.map(|(glyph, state, ink)| {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(5.))
                        .text_color(ink)
                        .font_weight(FontWeight::MEDIUM)
                        .when(!secure, |d| d.px(px(8.)).py(px(3.)).rounded(px(Theme::radius_small())).bg(Secure::surface()))
                        .child(icon(glyph, 14., ink))
                        .child(state)
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_size(px(34.))
                        .line_height(px(34.))
                        .font_weight(FontWeight::BOLD)
                        .child(browser_core::shield_card::thousands(b.site_stopped(key, &url).unsigned_abs())),
                )
                .child(
                    switch("card-block", !paused)
                        .tooltip(tooltip("Block ads, trackers and cookie banners", None))
                        .on_click(cx.listener(move |b, _, w, cx| b.set_site_paused(&block_host, !paused, w, cx))),
                ),
        )
        .child(div().mt(px(4.)).child(stopped))
        .when(excepted, |d| {
            d.child(
                row(Icon::KeyRound, "You trusted its certificate")
                    .mt(px(6.))
                    .child(secure_button("card-cert", "Remove", false).on_click(cx.listener(move |b, _, _, cx| b.forget_cert_exception(key, &url, cx)))),
            )
        })
        .child(div().mt(px(14.)).mb(px(8.)).child(fill("card-shield", levels)))
        .child(row(Icon::AppWindow, "Pop-ups").child(segmented("card-popups-track").children(popups)))
        .child(
            row(Icon::ZoomIn, "Zoom")
                .child(zoom("card-zoom-out", Icon::Minus, "Zoom Out", &crate::ZoomOut, 1. / 1.1, cx))
                .child(
                    tab_stop(div().id("card-zoom-reset"))
                        .w(px(44.))
                        .flex()
                        .justify_center()
                        .cursor_pointer()
                        .tooltip(crate::shortcuts::tip("Actual Size", &crate::ZoomReset))
                        .child(format!("{percent}%"))
                        .on_click(cx.listener(|b, _, _, cx| b.zoom(None, cx))),
                )
                .child(zoom("card-zoom-in", Icon::Plus, "Zoom In", &crate::ZoomIn, 1.1, cx)),
        )
        .child(
            row(Icon::Moon, "Dark mode").child(switch("card-dark", dark).on_click(cx.listener(move |b, _, w, cx| b.set_site_dark(&dark_host, !dark, w, cx)))),
        )
        .child(row(Icon::VolumeX, "Mute site").child(switch("card-mute", muted).on_click(cx.listener(move |b, _, _, cx| b.toggle_site_muted(key, cx)))))
        .child(div().mt(px(8.)).flex().gap(px(8.)).children(tiles))
        .child(div().mt(px(12.)).flex().child(more));
    Some(card)
}

fn tile(id: &'static str, glyph: Icon, text: &'static str, enabled: bool) -> Stateful<Div> {
    let radius = Theme::radius_row();
    div()
        .id(id)
        .flex_1()
        .h(px(56.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(radius))
        .bg(Secure::control())
        .text_size(px(12.))
        .relative()
        .map(|d| if enabled { tab_stop(d.cursor_pointer().child(hover_fill_with(radius, Secure::hover(), Secure::pressed()))) } else { d.opacity(0.4) })
        .child(icon(glyph, 17., Secure::text()))
        .child(text)
}

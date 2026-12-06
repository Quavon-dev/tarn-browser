// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use browser_core::find;
use browser_core::gesture::{self as moves, DECK_GAP, DECK_REACH};
use browser_core::haptics::Event;
use browser_core::tabs::TabKey;
use nsh_core::prelude::*;
use tarn_nsh_shared::haptics::play;
use tarn_nsh_shared::motion as m;

use super::super::{Screen, Ui, bars, label, pill, text_field};
use super::{PressStyle, held, light, settle, spring};
use crate::theme::{TEXT, TOUCH_TARGET, Theme};

const WIDTH_SHARE: f32 = 0.76;
const HEIGHT_SHARE: f32 = 0.74;
const RADIUS: f32 = 24.;
const TITLE: f32 = 30.;
const TITLE_ICON: f32 = 18.;
const PLACEHOLDER_ICON: f32 = 44.;
const FLY: Duration = Duration::from_millis(200);
const ZOOM: Duration = Duration::from_millis(260);
const HEAD: f32 = TOUCH_TARGET + 16.;
const SPACE_MAX: f32 = 140.;

#[derive(Clone)]
struct Deck {
    ui: Ui,
    x: AnimatedValue,
    shift: AnimatedValue,
    at: Signal<Option<usize>>,
    closed: Rc<Cell<Option<usize>>>,
    gone: Rc<Cell<Option<TabKey>>>,
    size: (f32, f32),
    card: (f32, f32),
    len: usize,
}

impl Deck {
    fn step(&self) -> f32 {
        self.card.0 + DECK_GAP
    }

    fn rest(&self) -> f32 {
        -(self.at.get_untracked().unwrap_or(0) as f32) * self.step()
    }

    fn input(&self, ix: usize) -> AnimatedNode {
        if self.closed.get().is_some_and(|c| ix >= c) { self.x.add(&self.shift) } else { self.x.add(0.) }
    }

    fn breakpoints(&self, ix: usize) -> Vec<f32> {
        (-DECK_REACH..=2).map(|r| (r as f32 - ix as f32) * self.step()).collect()
    }
}

fn card_size((width, height): (f32, f32)) -> (f32, f32) {
    let w = width * WIDTH_SHARE;
    let h = w * height / width.max(1.);
    let fit = (height * HEIGHT_SHARE / h.max(1.)).min(1.);
    (w * fit, h * fit)
}

pub(in crate::ui) fn deck(ui: Ui) -> impl IntoElement {
    let query = signal(String::new());
    let any = computed(move || ui.read(|s| !s.model.visible_tab_order().is_empty()));
    dynamic(move || {
        if !any.get() {
            return super::start(ui).into_element();
        }
        view().flex_1().child(head(ui, query)).child(cards(ui, query)).into_element()
    })
}

fn head(ui: Ui, query: Signal<String>) -> View {
    let name = move || ui.read(|s| s.model.current_space().map(|c| c.space.name.clone()).unwrap_or_default());
    let shown = move || bars::mode_name(ui).map_or_else(name, str::to_owned);
    let closable = move || query.with(|q| q.trim().is_empty()) && ui.read(|s| !s.model.ephemeral_keys().is_empty());
    let space = held(move || SharedString::from(format!("Spaces: {}", shown())))
        .h(px(TOUCH_TARGET))
        .max_w(px(SPACE_MAX))
        .flex_row()
        .items_center()
        .gap_1()
        .px_3()
        .rounded(px(Theme::radius_control(TOUCH_TARGET)))
        .bg(Theme::control)
        .smooth_press()
        .on_press(move || {
            light();
            ui.show(Screen::Spaces);
        })
        .child(bars::private_label(ui))
        .child(dynamic(move || bars::mode_name(ui).is_none().then(|| label(name()).number_of_lines(1).text_color(Theme::space_label))));
    let search = text_field("Search tabs", "Search Tabs")
        .flex_1()
        .min_w_0()
        .value(move || query.get())
        .on_change(move |v: &str| query.set(v.to_owned()))
        .return_key_type(ReturnKeyType::Search)
        .auto_capitalize(AutoCapitalize::None)
        .auto_correct(false)
        .test_id("deck-search");
    let close_all = dynamic(move || {
        closable().then(|| {
            pill("Close All", move || {
                play(Event::TabClosed);
                ui.act(|s| {
                    let keys = s.model.ephemeral_keys();
                    s.close_many(&keys);
                    Vec::new()
                });
            })
        })
    });
    view().h(px(HEAD)).flex_row().items_center().gap_2().px_3().child(space).child(search).child(close_all)
}

fn cards(ui: Ui, query: Signal<String>) -> impl IntoElement {
    let order = computed(move || {
        let query = query.get();
        let query = query.trim();
        ui.read(|s| s.model.visible_tab_order().into_iter().filter(|k| find::matches(query, &s.tab_title(*k), &s.tab_url(*k))).collect::<Vec<_>>())
    });
    let size = computed(move || {
        let s = ui.area.get().size;
        (s.width.0, (s.height.0 - HEAD).max(1.))
    });
    let (x, shift) = (animated_value(0.), animated_value(0.));
    let at = signal(None::<usize>);
    let closed: Rc<Cell<Option<usize>>> = Rc::default();
    let gone: Rc<Cell<Option<TabKey>>> = Rc::default();
    let shown = Rc::new(RefCell::new(Vec::new()));
    let laid = Rc::new(Cell::new((0., 0.)));
    dynamic(move || {
        let keys = order.get();
        let before = shown.replace(keys.clone());
        if before != keys && !gone.take().is_some_and(|k| moves::closed_only(&before, &keys, k)) {
            at.set(None);
            closed.set(None);
        }
        if keys.is_empty() {
            return view().flex_1().items_center().pt_8().child(label("No tabs match").text_color(Theme::muted)).into_element();
        }
        let size = size.get();
        let deck = Deck { ui, x, shift, at, closed: closed.clone(), gone: gone.clone(), size, card: card_size(size), len: keys.len() };
        let active = untracked(|| ui.read(|s| s.model.active)).and_then(|a| keys.iter().position(|k| *k == a)).unwrap_or(0);
        let resized = laid.replace(size) != size;
        let first = at.get_untracked().is_none() || resized;
        at.set(Some(at.get_untracked().unwrap_or(active).min(keys.len() - 1)));
        if first {
            x.set(deck.rest());
        }
        let cards: Vec<AnyElement> = keys.iter().enumerate().map(|(ix, key)| card(deck.clone(), ix, *key).into_element()).collect();
        swipeable(deck, view().flex_1().relative().overflow_hidden().test_id("deck").children(cards)).into_element()
    })
}

fn swipeable(deck: Deck, area: View) -> View {
    let reduced = m::reduced();
    let area = area.claim_touches(TouchClaim::on_pan(PanActivation::horizontal(px(moves::SLOP), px(moves::SLOP))));
    let area = if reduced { area } else { area.pan_values(Some(&deck.x), None) };
    area.on_pan_end(move |e: &PanEvent| {
        let step = deck.step();
        let from = deck.at.get_untracked().unwrap_or(0);
        let position = match e.value_x.filter(|_| !reduced) {
            Some(value) => -value / step,
            None => from as f32 - e.translation.x.0.signum() * f32::from(e.translation.x.0.abs() > moves::SLOP),
        };
        let target = if e.cancelled { from } else { moves::settle_on(position, -e.velocity_x / step, deck.len) };
        if target != from {
            play(Event::Snap);
        }
        deck.at.set(Some(target));
        if reduced {
            deck.x.set(deck.rest());
        } else {
            drop(deck.x.spring(deck.rest(), spring()));
        }
    })
}

fn card(deck: Deck, ix: usize, key: TabKey) -> View {
    let ui = deck.ui;
    let (cw, ch) = deck.card;
    let (width, height) = deck.size;
    let input = deck.input(ix);
    let inputs = deck.breakpoints(ix);
    let place = |f: fn((f32, f32, f32, f32)) -> f32| -> Vec<f32> { (-DECK_REACH..=2).map(|r| f(moves::placed(r, deck.step()))).collect() };
    let focus_in = [(-0.6 - ix as f32) * deck.step(), -(ix as f32) * deck.step(), (0.6 - ix as f32) * deck.step()];
    let lift = animated_value(0.);
    let grow = animated_value(0.);
    let zoom = width / cw.max(1.);
    let at = deck.at;
    let focused = move || at.get() == Some(ix);
    let title = view()
        .h(px(TITLE))
        .flex_row()
        .items_center()
        .gap_2()
        .px_1()
        .bind_opacity(&input.interpolate(&focus_in, &[0., 1., 0.]))
        .pointer_events(move || if focused() { PointerEvents::Auto } else { PointerEvents::None })
        .accessibility_elements_hidden(move || !focused())
        .child(dynamic(move || {
            let (icon, host) = ui.read(|s| {
                let url = s.tab_url(key);
                let host = browser_core::command::host_of(&url).unwrap_or_default();
                (s.site_icon(&url), host)
            });
            tarn_nsh_shared::controls::site_tile(icon, &host, TITLE_ICON)
        }))
        .child(label(move || ui.read(|s| s.tab_title(key))).number_of_lines(1).flex_1().text_size(px(TEXT)).text_color(Theme::text))
        .child(
            held("Close Tab")
                .w(px(TOUCH_TARGET))
                .h(px(TOUCH_TARGET))
                .my(px((TITLE - TOUCH_TARGET) / 2.))
                .mr(px((TITLE - TOUCH_TARGET) / 2.))
                .items_center()
                .justify_center()
                .rounded_full()
                .on_press({
                    let deck = deck.clone();
                    move || {
                        play(Event::TabClosed);
                        close(deck.clone(), ix, key);
                    }
                })
                .child(view().text_color(Theme::muted).child(tarn_nsh_shared::icons::icon(tarn_nsh_shared::icons::CLOSE, TITLE_ICON))),
        );
    let face = view()
        .w(px(cw))
        .h(px(ch))
        .rounded(px(RADIUS))
        .overflow_hidden()
        .bg(Theme::page)
        .border_1()
        .border_color(Theme::surface_edge)
        .child(face(ui, key))
        .child(view().absolute().inset_0().bg(move || Theme::backdrop().to).bind_opacity(&input.interpolate(&inputs, &place(|p| p.3))));
    let opens = held(move || SharedString::from(ui.read(|s| s.tab_title(key))))
        .on_press({
            let deck = deck.clone();
            move || open(deck.clone(), ix, key, grow)
        })
        .on_long_press(move || {
            play(Event::LongPress);
            ui.listing.set(true);
        })
        .child(face.shadow(Theme::elevation(10., 28.)));
    let body = view()
        .w(px(cw))
        .h(px(ch + TITLE))
        .bind_translate_y(&grow.interpolate(&[0., 1.], &[0., -(zoom - 1.) * TITLE / 2.]))
        .bind_scale(&grow.interpolate(&[0., 1.], &[1., zoom]))
        .child(title)
        .child(opens);
    let lifted = closable(
        deck.clone(),
        ix,
        key,
        lift,
        view().bind_translate_y(&lift).bind_opacity(&lift.interpolate(&[-ch, -ch * 0.3, 0.], &[0., 0.9, 1.])).child(body),
    );
    let behind = move || at.get().is_some_and(|at| ix as i32 - at as i32 <= -DECK_REACH);
    view()
        .absolute()
        .left(px((width - cw) / 2.))
        .top(px((height - ch) / 2. - TITLE))
        .z_index(ix as i32)
        .pointer_events(move || if behind() { PointerEvents::None } else { PointerEvents::Auto })
        .accessibility_elements_hidden(behind)
        .bind_translate_x(&input.interpolate(&inputs, &place(|p| p.0)))
        .bind_scale(&input.interpolate(&inputs, &place(|p| p.1)))
        .bind_opacity(&input.interpolate(&inputs, &place(|p| p.2)))
        .child(lifted)
}

fn face(ui: Ui, key: TabKey) -> impl IntoElement {
    let still = computed(move || super::still(ui, key));
    dynamic(move || match still.get() {
        Some(still) => image(SharedString::from(still)).w_full().h_full().object_top().into_element(),
        None => placeholder(ui, key, false),
    })
}

pub(in crate::ui) fn top_of_face(ui: Ui, key: TabKey) -> impl IntoElement {
    let still = computed(move || super::still(ui, key));
    dynamic(move || match still.get() {
        Some(still) => {
            let (width, height) =
                super::super::capture::active_page(ui).map_or_else(|| (window().width.0, window().height.0), |(_, (w, h))| (w as f32, h as f32));
            image(SharedString::from(still)).w_full().aspect_ratio(width / height).into_element()
        }
        None => placeholder(ui, key, false),
    })
}

pub(super) fn placeholder(ui: Ui, key: TabKey, titled: bool) -> AnyElement {
    if ui.read(|s| s.model.private()) {
        return view().flex_1().bg(Theme::control()).into_element();
    }
    let (url, icon, title) = ui.read(|s| {
        let url = s.tab_url(key);
        let icon = s.site_icon(&url);
        (url, icon, titled.then(|| s.tab_title(key)))
    });
    let tile = if url.is_empty() {
        image(super::super::logo(ui)).w(px(PLACEHOLDER_ICON)).h(px(PLACEHOLDER_ICON)).into_element()
    } else {
        let host = browser_core::command::host_of(&url).unwrap_or_default();
        tarn_nsh_shared::controls::site_tile(icon, &host, PLACEHOLDER_ICON).into_element()
    };
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .child(tile)
        .child(label(title.unwrap_or_else(|| browser_core::command::display_host(&url))).text_color(Theme::muted).number_of_lines(1).px_3())
        .into_element()
}

fn open(deck: Deck, ix: usize, key: TabKey, grow: AnimatedValue) {
    let ui = deck.ui;
    light();
    let show = move || {
        ui.act(|s| {
            s.activate(key);
            Vec::new()
        });
        ui.show(Screen::Browse);
    };
    deck.at.set(Some(ix));
    if m::reduced() {
        return show();
    }
    drop(deck.x.spring(deck.rest(), spring()));
    spawn(async move {
        grow.timing(1., m::ms(ZOOM), Easing::EaseInOut).await;
        show();
    });
}

fn closable(deck: Deck, ix: usize, key: TabKey, lift: AnimatedValue, card: View) -> View {
    let reduced = m::reduced();
    let card = card.claim_touches(TouchClaim::on_pan(PanActivation::vertical(px(moves::SLOP), px(moves::SLOP))));
    let card = if reduced { card } else { card.pan_values(None, Some(&lift)) };
    let height = deck.card.1;
    let screen = deck.size.1;
    card.on_pan_end(move |e: &PanEvent| {
        if e.cancelled || !moves::closes(e.translation.y.0, e.velocity_y, height) {
            return settle(lift);
        }
        play(Event::TabClosed);
        let deck = deck.clone();
        if reduced {
            return close(deck, ix, key);
        }
        spawn(async move {
            lift.timing(-screen, m::ms(FLY), Easing::EaseIn).await;
            close(deck, ix, key);
        });
    })
}

fn close(deck: Deck, ix: usize, key: TabKey) {
    let reduced = m::reduced();
    let from = deck.at.get_untracked().unwrap_or(0);
    deck.at.set(Some(moves::after_close(from, ix, deck.len - 1)));
    deck.closed.set(Some(ix));
    deck.gone.set(Some(key));
    deck.shift.set(if reduced { 0. } else { deck.step() });
    deck.ui.act(|s| {
        s.close_tab(key);
        Vec::new()
    });
    if reduced {
        deck.x.set(deck.rest());
    } else {
        drop(deck.x.spring(deck.rest(), spring()));
        settle(deck.shift);
    }
}

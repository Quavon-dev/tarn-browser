// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::channel::mpsc;
use futures::future::{Either, select};
use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext, Bounds, Context, FontWeight, IntoElement, ObjectFit, ParentElement, Render, RenderImage, SharedString, Styled, StyledImage, Task, Window,
    WindowHandle, div, img, point, px, size,
};
use ui::controls::{POPOVER_INSET, open_popup, popover};
use ui::motion::{EXIT, POPUP_TRAVEL, SETTLE, animate, arrive, rise_in};
use ui::text::OneLine;
use ui::theme::{TEXT, TEXT_SMALL, Theme};

use browser_core::hover::Rest;

use crate::browser::{Browser, TabKey};
use crate::prefs::Pref;
use crate::sidebar::SIDEBAR_MARGIN;

const WIDTH: f32 = 300.;
/// Line heights are set, so the card's height does not hang on the font's own.
const TITLE_LINE: f32 = 20.;
const SMALL_LINE: f32 = 17.;
/// The border, the padding, the title, the gap and the host line.
const HEIGHT: f32 = 2. + 20. + TITLE_LINE + 4. + SMALL_LINE;
const GAP: f32 = 8.;
/// The state line ("Sleeping · Muted") and its gap, added when there is one.
const STATE_LINE: f32 = 4. + SMALL_LINE;
/// Below the snapshot: its margin and the gap to the title.
const SHOT_GAP: f32 = 6. + 4.;
/// The card with a snapshot of the page above the lines: for an awake tab when page previews are
/// on (outside private spaces), or while ⌥ is held, unless tab previews are off.
const PEEK_WIDTH: f32 = 340.;
const SHOT_WIDTH: f32 = PEEK_WIDTH - 24.;
const SHOT_HEIGHT: f32 = SHOT_WIDTH * 10. / 16.;
/// How often a resting pointer checks ⌥, and how old a snapshot gets before ⌥ takes it again.
const POLL: Duration = Duration::from_millis(150);
const REFRESH: Duration = Duration::from_secs(1);
/// Above the pointer, so the card's first line sits level with the hovered row.
const LIFT: f32 = 20.;

#[derive(Default)]
pub struct HoverCard {
    rest: Rest,
    /// Where the card opens, its display, and the window it stays within.
    anchor: Option<(Bounds<gpui::Pixels>, Option<gpui::DisplayId>, Bounds<gpui::Pixels>)>,
    pub(crate) window: Option<WindowHandle<CardWindow>>,
    /// The card still fading out after a dismiss, removed at once when another opens.
    pub(crate) leaving: Option<WindowHandle<CardWindow>>,
    timer: Option<Task<()>>,
    /// Whether the open card shows the page's snapshot.
    live: bool,
    /// The last snapshot, of one tab only, and when the last one was asked for.
    shot: Option<(TabKey, Arc<RenderImage>)>,
    asked: Option<(TabKey, Instant)>,
    waiting: bool,
}

/// A PNG snapshot as the BGRA image GPUI draws, kept out of GPUI's image cache so it can be dropped.
/// With an `aspect`, its centre is cut to that width over height, so it fills a rounded frame
/// exactly: GPUI rounds an image at its own size, not at its frame's.
pub(crate) fn decode(png: &[u8], aspect: Option<f32>) -> Option<Arc<RenderImage>> {
    let mut rgba = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.into_rgba8();
    if let Some(aspect) = aspect {
        let (w, h) = rgba.dimensions();
        let (cw, ch) = if w as f32 > h as f32 * aspect { ((h as f32 * aspect).round() as u32, h) } else { (w, (w as f32 / aspect).round() as u32) };
        rgba = image::imageops::crop_imm(&rgba, (w - cw.min(w)) / 2, (h - ch.min(h)) / 2, cw.min(w), ch.min(h)).to_image();
    }
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(rgba)])))
}

/// The card's lines: title, host and path with the host shortened from the left (S5), and state.
fn lines(b: &Browser, key: TabKey) -> Option<(String, String, String)> {
    let tab = b.model.tab(key)?;
    let url = b.tab_url(key).unwrap_or_else(|| tab.url.clone());
    let (place, state) = browser_core::hover::card_lines(&url, b.sleeping(key), b.tab_muted(key));
    Some((crate::tabs::display_title(tab), place, state))
}

impl Browser {
    /// Starts or ends the wait for a sidebar row's card; the pointer's place is read now, so the card opens beside the row.
    pub fn hover_tab(&mut self, key: TabKey, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let motion = &mut self.motion;
        if hovered && motion.hovered.is_none_or(|(k, ..)| k != key) {
            let from = if motion.near_rest(window.mouse_position()) { 1. } else { motion.grown(key) };
            motion.rested = None;
            if let Some((k, ..)) = motion.hovered {
                motion.leave(k, now, motion.grown(k));
            }
            motion.hovered = Some((key, now, from));
            cx.notify();
        } else if !hovered && motion.hovered.is_some_and(|(k, ..)| k == key) {
            motion.leave(key, now, motion.grown(key));
            cx.notify();
        }
        if !hovered {
            if self.hover_card.rest.leave(key) {
                self.dismiss_hover_card(key, cx);
            }
            return;
        }
        if self.menu_open > 0 || self.renaming.is_some() || cx.has_active_drag() || !self.pref(Pref::HoverCards) {
            return;
        }
        let origin = window.bounds().origin;
        let x = origin.x + px(SIDEBAR_MARGIN + self.sidebar_width + GAP);
        let y = origin.y + window.mouse_position().y - px(LIFT);
        self.hover_card.anchor = Some((Bounds::new(point(x, y), size(px(WIDTH), px(HEIGHT))), window.display(cx).map(|d| d.id()), window.bounds()));
        if self.hover_card.rest.enter(key, Instant::now())
            && let Some(handle) = self.hover_card.window.take()
        {
            self.hover_card.shot = None;
            cx.defer(move |cx| {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
        self.schedule_hover_card(window, cx);
    }

    /// Runs while the pointer rests on a row: opens the card once it is due, at once and with the
    /// page's snapshot while ⌥ is held, and swaps between the two as that changes. ⌥ is read
    /// globally, so the card closes when another app is in front.
    fn schedule_hover_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shell_active(window) {
            match self.hover_card.rest.due(Instant::now()) {
                Some((key, _)) => self.dismiss_hover_card(key, cx),
                None => self.hide_hover_card(cx),
            }
            return;
        }
        let Some((key, wait)) = self.hover_card.rest.due(Instant::now()) else { return };
        let held = engine::option_held();
        // A private tab's page shows only on purpose, so it is not on screen during a share by accident.
        let page = held || self.pref(Pref::PagePreviews) && !key.private;
        let live = page && self.views.get(&key).is_some_and(|v| !v.is_chromium());
        let next = if held || wait.is_zero() { POLL } else { wait.min(POLL) };
        self.hover_card.timer = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(next).await;
            this.update_in(cx, |b, window, cx| b.schedule_hover_card(window, cx)).ok();
        }));
        if let Some(handle) = self.hover_card.window.take_if(|_| self.hover_card.live != live) {
            cx.defer(move |cx| {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
        if !wait.is_zero() && !held || self.menu_open > 0 {
            return;
        }
        if live {
            self.request_shot(key, held, cx);
        }
        if self.hover_card.window.is_some() {
            return;
        }
        let (Some((mut bounds, display, frame)), Some(lines)) = (self.hover_card.anchor, lines(self, key)) else { return };
        if live {
            bounds.size = size(px(PEEK_WIDTH), px(HEIGHT + SHOT_HEIGHT + SHOT_GAP));
        }
        if !lines.2.is_empty() {
            bounds.size.height += px(STATE_LINE);
        }
        bounds.origin.y = bounds.origin.y.min(frame.bottom() - bounds.size.height - px(GAP)).max(frame.top() + px(GAP));
        let bounds = bounds.dilate(px(POPOVER_INSET));
        let shot = self.hover_card.shot.as_ref().filter(|(k, _)| *k == key).map(|(_, image)| image.clone());
        self.hover_card.live = live;
        let reduce = self.pref(Pref::ReduceMotion);
        let browser = cx.entity().downgrade();
        let leaving = self.hover_card.leaving.take();
        let opener = window.window_handle().window_id();
        cx.defer(move |cx| {
            if let Some(old) = leaving {
                old.update(cx, |_, window, _| window.remove_window()).ok();
            }
            let (handle, host) = open_popup(cx, bounds, display, false, [POPOVER_INSET; 4], Theme::radius_panel(), |_, _| CardWindow {
                lines,
                reduce,
                live,
                shot,
                closing: None,
                opened: Instant::now(),
                opener,
            });
            if let Some(host) = host {
                host.ignore_mouse();
            }
            let Some(handle) = handle else { return };
            let kept = browser.update(cx, |b, _| {
                let current =
                    b.hover_card.rest.due(Instant::now()).is_some_and(|(k, _)| k == key) && b.hover_card.window.is_none() && b.hover_card.live == live;
                if current {
                    b.hover_card.window = Some(handle);
                }
                current
            });
            if !kept.unwrap_or(false) {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            }
        });
    }

    /// A scaled-down snapshot of an awake tab: one per rest, taken again each `REFRESH` while ⌥
    /// is held, and tried again after `REFRESH` when one failed. It is kept only while the
    /// pointer rests on the tab.
    fn request_shot(&mut self, key: TabKey, held: bool, cx: &mut Context<Self>) {
        let have = self.hover_card.shot.as_ref().is_some_and(|(k, _)| *k == key);
        let recent = self.hover_card.asked.is_some_and(|(k, at)| k == key && at.elapsed() < REFRESH);
        if self.hover_card.waiting || recent || have && !held {
            return;
        }
        let Some(view) = self.views.get(&key) else { return };
        self.hover_card.asked = Some((key, Instant::now()));
        self.hover_card.waiting = true;
        let (weak, (tx, mut rx)) = (std::rc::Rc::downgrade(view), mpsc::unbounded());
        view.snapshot_png(Some(f64::from(SHOT_WIDTH)), move |png| drop(tx.unbounded_send(png)));
        cx.spawn(async move |this, cx| {
            // A page that never answers, such as one with a hung process, must not hold `waiting` for good.
            let timeout = std::pin::pin!(cx.background_executor().timer(crate::tabs::PROBE_TIMEOUT));
            let png = match select(rx.next(), timeout).await {
                Either::Left((png, _)) => png.flatten(),
                Either::Right(_) => None,
            };
            let image = match png {
                Some(png) => cx.background_spawn(async move { decode(&png, Some(SHOT_WIDTH / SHOT_HEIGHT)) }).await,
                None => None,
            };
            this.update(cx, |b, cx| {
                b.hover_card.waiting = false;
                let Some(image) = image.filter(|_| b.same_view(key, &weak) && b.hover_card.rest.due(Instant::now()).is_some_and(|(k, _)| k == key)) else {
                    return;
                };
                b.hover_card.shot = Some((key, image.clone()));
                if let Some(handle) = b.hover_card.window.filter(|_| b.hover_card.live) {
                    cx.defer(move |cx| {
                        handle.update(cx, |card, window, cx| card.show(image, window, cx)).ok();
                    });
                }
            })
            .ok();
        })
        .detach();
    }

    /// Also drops the snapshot, so none outlives the hover or its (possibly private) tab.
    pub fn hide_hover_card(&mut self, cx: &mut Context<Self>) {
        let waiting = self.hover_card.waiting;
        let card = std::mem::take(&mut self.hover_card);
        self.hover_card.waiting = waiting;
        let windows = [card.window, card.leaving];
        cx.defer(move |cx| {
            for handle in windows.into_iter().flatten() {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            }
        });
    }

    /// The pointer left `key`'s card: it fades out, unless motion is reduced or the tab is
    /// private, whose card and snapshot go at once.
    fn dismiss_hover_card(&mut self, key: TabKey, cx: &mut Context<Self>) {
        let fading = !key.private && !self.pref(Pref::ReduceMotion);
        let Some(handle) = self.hover_card.window.take_if(|_| fading) else { return self.hide_hover_card(cx) };
        self.hide_hover_card(cx);
        self.hover_card.leaving = Some(handle);
        cx.defer(move |cx| {
            drop(handle.update(cx, |card, window, cx| {
                card.closing = Some(arrive((card.opened.elapsed().as_secs_f32() / SETTLE.as_secs_f32()).min(1.)));
                cx.notify();
                crate::peek::remove_after_exit(false, window, cx);
            }))
        });
    }

    /// A row that disappears under the pointer never reports leaving, so a pointer past the sidebar closes the card too.
    pub(crate) fn hover_card_pointer(&mut self, x: f32, cx: &mut Context<Self>) {
        if let Some((key, _)) = self.hover_card.rest.due(Instant::now()).filter(|_| x > SIDEBAR_MARGIN + self.sidebar_width) {
            self.dismiss_hover_card(key, cx);
        }
    }
}

const RISE: f32 = 4.;

pub struct CardWindow {
    lines: (String, String, String),
    reduce: bool,
    live: bool,
    shot: Option<Arc<RenderImage>>,
    /// Where the entrance stood when the card closed: its opacity and how far it was still ahead.
    closing: Option<(f32, f32)>,
    opened: Instant,
    opener: gpui::WindowId,
}

impl CardWindow {
    /// Replaces the snapshot and frees the old one's texture, so a long peek holds one image.
    fn show(&mut self, image: Arc<RenderImage>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.shot.replace(image) {
            cx.drop_image(old, Some(window));
        }
        cx.notify();
    }
}

impl Render for CardWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let under = ui::glass::page_under(self.opener, window.bounds());
        ui::glass::over_page(browser_core::theme::GlassPopup::Large, under, || self.card(window, cx))
    }
}

impl CardWindow {
    fn card(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (title, place, state) = self.lines.clone();
        let card = popover(Theme::radius_panel(), POPOVER_INSET)
            .px_3()
            .py_2p5()
            .flex()
            .flex_col()
            .gap_1()
            .when(self.live, |d| {
                let frame =
                    div().w(px(SHOT_WIDTH)).h(px(SHOT_HEIGHT)).mb_1p5().flex_none().rounded(px(Theme::radius_row())).overflow_hidden().bg(Theme::hover());
                d.child(match self.shot.clone() {
                    Some(shot) => frame.child(img(shot).size_full().rounded(px(Theme::radius_row())).object_fit(ObjectFit::Fill)),
                    None => frame,
                })
            })
            .text_size(px(TEXT))
            .text_color(Theme::text())
            .child(div().flex_none().line_height(px(TITLE_LINE)).font_weight(FontWeight::MEDIUM).one_line(SharedString::from(title)))
            .child(div().line_height(px(SMALL_LINE)).text_size(px(TEXT_SMALL)).text_color(Theme::muted()).one_line(SharedString::from(place)))
            .when(!state.is_empty(), |d| {
                d.child(div().line_height(px(SMALL_LINE)).text_size(px(TEXT_SMALL)).text_color(Theme::faint()).one_line(SharedString::from(state)))
            });
        let card = div().size_full().child(card);
        let Some((shown, ahead)) = self.closing else { return rise_in(card, "hover-card", RISE, self.reduce) };
        animate(card, "hover-card-exit", EXIT, self.reduce, move |e, t| {
            e.opacity(shown * (1. - t)).relative().top(px(ahead * RISE * (1. - t) + t * POPUP_TRAVEL))
        })
    }
}

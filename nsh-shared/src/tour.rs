// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first-run tour on Linux, iOS and Android: five full-screen scenes over a deep stage, as
//! `browser_core::onboarding::tour` words and orders them. A shell hands in what the flow shows
//! and what each control does; wide windows lay the scenes out as the desktop prototype does,
//! a narrow one stacks them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use browser_core::layout::TabPlacement;
use browser_core::onboarding::import_step::Kind;
use browser_core::onboarding::tour::{self, EVERY_DETAIL, Look, LookColours, SAMPLE_LABEL, SKIP, START_FRESH, TourFocus, WORDMARK};
use browser_core::onboarding::{Client, Scene, Source, glide, shield_label, shield_note};
use browser_core::shield_card::{Card, W};
use nsh_core::TransformOrigin;
use nsh_core::prelude::*;
use shield::ShieldLevel;

use crate::controls::{Density, density, tab_stop};
use crate::motion::{Tween, reduced};
use crate::theme::layer;
use crate::tour_art::{self, PAGE, alpha};

/// What the scenes draw of the flow.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub scene: Scene,
    /// `Flow::shown_look` for the system's appearance.
    pub look: Look,
    /// The tab placement chosen, where the client offers one.
    pub tabs: Option<TabPlacement>,
    pub source: Option<Source>,
    /// `Flow::bring_kinds`.
    pub kinds: Vec<Kind>,
    /// `Flow::bring_note`.
    pub note: Option<String>,
    /// What the import brought of each kind, once it finished.
    pub brought: Option<Vec<usize>>,
    pub importing: bool,
    pub shield: ShieldLevel,
    pub error: Option<String>,
}

/// What the scenes' controls do, and what only the shell can draw.
pub struct Hooks {
    /// The scene's primary button, Return on desktop.
    pub next: Box<dyn Fn()>,
    pub skip: Box<dyn Fn()>,
    pub go: Box<dyn Fn(Scene)>,
    pub source: Box<dyn Fn(Source)>,
    pub fresh: Box<dyn Fn()>,
    pub look: Box<dyn Fn(Look)>,
    pub tabs: Box<dyn Fn(TabPlacement)>,
    pub level: Box<dyn Fn(ShieldLevel)>,
    pub every_detail: Box<dyn Fn()>,
    pub logo: Box<dyn Fn(Source, f32) -> AnyElement>,
    /// Tarn's mark as the user picked it.
    pub mark: Box<dyn Fn(f32) -> AnyElement>,
    /// The setup's profile's Shield card.
    pub card: Box<dyn Fn() -> Option<Card>>,
    /// What the Shield scene shows under its levels, such as the question before Lockdown.
    pub below_levels: Option<Box<dyn Fn() -> AnyElement>>,
}

type Read = Memo<Option<Shown>>;

const NARROW: f32 = 700.;
const RISE: [f32; 6] = [0., 120., 240., 380., 550., 750.];

fn look_of(read: Read) -> Look {
    read.with(|s| s.as_ref().map_or(Look::Night, |s| s.look))
}

fn colours(read: Read) -> LookColours {
    look_of(read).colours()
}

fn fg(read: Read) -> Rgba {
    rgb(colours(read).text)
}

fn fg2(read: Read) -> Rgba {
    rgba(colours(read).muted)
}

/// Rises in `ix` steps after the scene opens; Reduce Motion shows it in place.
fn rise(ix: usize) -> Motion {
    if reduced() {
        return motion();
    }
    let spec = MotionSpec::new(KeyframeTiming::new(1000.).easing(Easing::EaseOut).delay(RISE[ix.min(5)]))
        .values(MotionChannel::Opacity, [0., 1.])
        .values(MotionChannel::TranslateY, [14., 0.]);
    motion().entering(spec)
}

fn risen<E: Element>(element: E, ix: usize) -> E {
    element.bind_motion(&rise(ix))
}

fn touch() -> bool {
    density() == Density::Touch
}

fn glass(read: Read) -> View {
    view()
        .bg(move || rgba(colours(read).glass))
        .border_1()
        .border_color(move || rgba(colours(read).line))
        .backdrop_blur(Points(20.))
        .shadow(vec![layer(alpha(0xffffff, 0.08), 1., 0., 0., true), layer(alpha(0, 0.6), 20., 40., -24., false)])
}

fn heading(content: &'static str, narrow: bool, read: Read) -> Text {
    text(content).text_size(px(if narrow { 34. } else { 54. })).font_weight(FontWeight(650)).text_color(move || fg(read)).text_center()
}

fn sub(content: String, narrow: bool, read: Read) -> Text {
    text(content).text_size(px(if narrow { 15. } else { 17. })).text_color(move || fg2(read)).text_center().max_w(px(520.)).mt(px(14.))
}

/// The scene's primary button in the look's button colours, glowing, with ↵ on desktop.
fn cta(label: impl Fn() -> String + 'static, read: Read, press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    let ink = move || colours(read).button[1];
    let shown = text(label).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(move || rgb(ink()));
    tab_stop(nsh_base::button().on_press(press))
        .mt(px(34.))
        .flex_row()
        .items_center()
        .gap(px(10.))
        .h(px(if touch() { 50. } else { 46. }))
        .px(px(24.))
        .rounded_full()
        .bg(move || rgb(colours(read).button[0]))
        .shadow(vec![layer(alpha(0x5aa8f0, 0.6), 10., 30., -10., false), layer(alpha(0, 0.12), -1., 0., 0., true)])
        .child(shown)
        .children((!touch()).then(|| text("↵").text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(move || alpha(ink(), 0.5))))
}

fn ghost(label: &'static str, read: Read, press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    tab_stop(nsh_base::button().accessibility_label(label).on_press(press))
        .mt(px(14.))
        .min_h(px(if touch() { 44. } else { 28. }))
        .px(px(12.))
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(move |s| s.bg(alpha(colours(read).text, 0.06)))
        .child(text(label).text_size(px(13.)).text_color(move || fg2(read)))
}

/// Glass segments, the chosen one lit.
type Segment = (String, Rc<dyn Fn() -> bool>, Rc<dyn Fn()>);
/// A segment group's buttons and what each one's press does, for `segment_arrow`.
type SegmentGroup = Rc<Vec<(ElementRef, Rc<dyn Fn()>)>>;

fn segments(options: Vec<Segment>, read: Read) -> View {
    let narrow_target = touch();
    let group: SegmentGroup = Rc::new(options.iter().map(|(_, _, press)| (element_ref(), press.clone())).collect());
    for (ix, (r, _)) in group.iter().enumerate() {
        let group = group.clone();
        watch(*r, move |within| {
            if within {
                ON_SEGMENT.set(Some((ix, group.clone())));
            } else if ON_SEGMENT.with_borrow(|s| s.as_ref().is_some_and(|(at, _)| *at == ix)) {
                ON_SEGMENT.set(None);
            }
        });
    }
    glass(read).flex_row().p(px(3.)).gap(px(2.)).rounded(px(12.)).mt(px(22.)).children(
        options
            .into_iter()
            .zip(group.iter().map(|(r, _)| *r).collect::<Vec<_>>())
            .map(|((name, on, press), r)| {
                let lit = on.clone();
                let ink = on.clone();
                tab_stop(nsh_base::button().accessibility_label(name.clone()).on_press(move || press()))
                    .element_ref(&r)
                    .selected(move || on())
                    .min_h(px(if narrow_target { 40. } else { 30. }))
                    .px(px(16.))
                    .items_center()
                    .justify_center()
                    .rounded(px(9.))
                    .bg(move || if lit() { alpha(0xffffff, 0.14) } else { alpha(0xffffff, 0.) })
                    .child(text(name).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(move || if ink() { fg(read) } else { fg2(read) }))
                    .into_element()
            })
            .collect::<Vec<_>>(),
    )
}

fn error_line(read: Read) -> AnyElement {
    dynamic(move || read.with(|s| s.as_ref().and_then(|s| s.error.clone())).map(|e| text(e).text_size(px(12.)).text_color(rgb(0xffb4a0)).mt(px(10.))))
}

/// A scene's column: centred, and on a narrow screen scrolling, clear of the brand, Skip and dots.
fn column(narrow: bool, content: View) -> AnyElement {
    let content = content.items_center().px(px(if narrow { 16. } else { 32. }));
    if narrow {
        scroll()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom(px(dots_band()))
            .child(content.min_h(relative(1.)).justify_center().pt(px(72.)).pb(px(20.)))
            .into_element()
    } else {
        view().absolute().inset_0().justify_center().child(content).into_element()
    }
}

/// The opening: the icon where the glide lands, "Tarn" assembling letter by letter, the tagline
/// and Get started. After the glide it stands finished, as the glide left it.
fn hello(read: Read, hooks: &Rc<Hooks>, glided: bool, size: Signal<(f32, f32)>) -> AnyElement {
    let h = hooks.clone();
    let rising = !glided && !reduced();
    let delayed = move |delay: f32, from: f32| {
        if rising {
            let spec = MotionSpec::new(KeyframeTiming::new(1000.).easing(Easing::EaseOut).delay(delay))
                .values(MotionChannel::Opacity, [0., 1.])
                .values(MotionChannel::TranslateY, [from, 0.]);
            motion().entering(spec)
        } else {
            motion()
        }
    };
    let next = hooks.clone();
    dynamic(move || {
        let (w, ht) = size.get();
        if w <= 0. {
            return None;
        }
        let (icon, _) = glide::icon(w, ht, 1.);
        let name = glide::name(w, ht, 1.);
        let tagline = glide::tagline(w, ht, 1.);
        let k = name.size / glide::NAME_SIZE;
        let words: AnyElement = if rising {
            let letters = view().flex_row().absolute().left_0().right_0().top(px(name.top)).justify_center().children(
                WORDMARK
                    .chars()
                    .enumerate()
                    .map(|(ix, ch)| {
                        text(ch.to_string())
                            .text_size(px(name.size))
                            .font_weight(FontWeight::BOLD)
                            .text_color(move || fg(read))
                            .bind_motion(&delayed(ix as f32 * 80., 22.))
                            .into_element()
                    })
                    .collect::<Vec<_>>(),
            );
            let line = view().absolute().left_0().right_0().top(px(tagline.top)).items_center().bind_motion(&delayed(600., 10.));
            view()
                .absolute()
                .inset_0()
                .child(letters.accessible(true).label(WORDMARK))
                .child(line.child(text(Scene::Hello.body()).text_size(px(tagline.size)).text_color(move || fg2(read)).text_center()))
                .into_element()
        } else {
            canvas(move || crate::glide::wordmark(Painter::new(), (w, ht, 1.), fg(read), fg2(read)))
                .absolute()
                .inset_0()
                .accessible(true)
                .label(format!("{WORDMARK}. {}", Scene::Hello.body()))
                .into_element()
        };
        let next = next.clone();
        Some(
            view()
                .absolute()
                .inset_0()
                .accessible(false)
                .child(view().absolute().left(px(icon.x)).top(px(icon.y)).w(px(icon.w)).h(px(icon.w)).bind_motion(&delayed(0., 0.)).child((h.mark)(icon.w)))
                .child(words)
                .child(view().absolute().left_0().right_0().top(px(tagline.top + tagline.size * 1.5)).items_center().bind_motion(&delayed(1000., 10.)).child(
                    cta(|| Scene::Hello.primary().to_owned(), read, move || (next.next)()).accessibility_label(Scene::Hello.primary()).mt(px(34. * k.max(0.6))),
                )),
        )
    })
}

fn bring(read: Read, hooks: &Rc<Hooks>, narrow: bool) -> AnyElement {
    let tile = if narrow { (96., 104., 44.) } else { (112., 120., 56.) };
    let tiles = Source::ALL.into_iter().filter(|s| *s != Source::Fresh && s.here()).map(|source| {
        let h = hooks.clone();
        let picked = move || read.with(|s| s.as_ref().is_some_and(|s| s.source == Some(source)));
        tab_stop(nsh_base::button().accessibility_label(source.label()).on_press(move || (h.source)(source)))
            .selected(picked)
            .w(px(tile.0))
            .h(px(tile.1))
            .rounded(px(20.))
            .items_center()
            .justify_center()
            .gap(px(10.))
            .bg(move || if picked() { alpha(0x78b4ff, 0.12) } else { rgba(colours(read).glass) })
            .border_1()
            .border_color(move || if picked() { alpha(0xa0cdff, 0.6) } else { rgba(colours(read).line) })
            .style_with(move |s| s.shadow(if picked() { vec![layer(alpha(0x5aa8f0, 0.15), 0., 0., 4., false)] } else { Vec::new() }))
            .hover(|s| s.translate_y(px(-3.)))
            .child((hooks.logo)(source, tile.2))
            .child(text(source.label()).text_size(px(12.5)).text_color(move || if picked() { fg(read) } else { fg2(read) }))
            .into_element()
    });
    let sheet = dynamic(move || {
        let (kinds, brought) = read.with(|s| s.as_ref().map(|s| (s.kinds.clone(), s.brought.clone())))?;
        (!kinds.is_empty()).then(|| {
            let cells = kinds.iter().enumerate().map(|(ix, kind)| {
                let count = brought.as_ref().and_then(|b| b.get(ix).copied());
                let number = count.map(|n| {
                    let t = Tween::new(0.);
                    t.to(1., Duration::from_millis(if *kind == Kind::History { 1300 } else { 900 }));
                    text(move || browser_core::shield_card::thousands((n as f32 * t.get()).round() as u64))
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || fg(read))
                });
                view()
                    .flex_1()
                    .px(px(14.))
                    .py(px(12.))
                    .rounded(px(13.))
                    .gap(px(2.))
                    .bg(alpha(0xffffff, 0.05))
                    .children(number)
                    .child(text(kind.label()).text_size(px(11.5)).text_color(move || fg2(read)))
                    .into_element()
            });
            glass(read)
                .flex_row()
                .w(px(520.))
                .max_w(relative(1.))
                .mt(px(18.))
                .p(px(6.))
                .gap(px(4.))
                .rounded(px(18.))
                .bind_motion(&rise(0))
                .children(cells.collect::<Vec<_>>())
        })
    });
    let next = hooks.clone();
    let fresh = hooks.clone();
    let label = move || {
        if read.with(|s| s.as_ref().is_some_and(|s| s.importing)) { "Importing…".to_owned() } else { Scene::Bring.primary().to_owned() }
    };
    column(
        narrow,
        view()
            .child(risen(heading(Scene::Bring.heading(), narrow, read), 1))
            .child(risen(sub(Scene::Bring.body(), narrow, read), 2))
            .child(risen(view().flex_row().flex_wrap().justify_center().gap(px(14.)).mt(px(36.)).children(tiles.collect::<Vec<_>>()), 3))
            .child(sheet)
            .child(dynamic(move || read.with(|s| s.as_ref().and_then(|s| s.note.clone())).map(|n| sub(n, narrow, read).text_size(px(13.)).mt(px(18.)))))
            .child(risen(cta(label, read, move || (next.next)()).accessibility_label(Scene::Bring.primary()), 4))
            .child(risen(ghost(START_FRESH, read, move || (fresh.fresh)()), 5))
            .child(error_line(read)),
    )
}

thread_local! {
    static WITHIN: Cell<bool> = const { Cell::new(false) };
    static ON_LOOK: Cell<Option<usize>> = const { Cell::new(None) };
    static LOOK_CARDS: RefCell<Vec<ElementRef>> = const { RefCell::new(Vec::new()) };
    static ON_SEGMENT: RefCell<Option<(usize, SegmentGroup)>> = const { RefCell::new(None) };
}

/// An arrow key on a focused segment, such as a tab placement or a Shield level, picks and
/// focuses the one it moves to (`browser_core::focus::arrow_choice`); false when no segment has
/// the keyboard.
pub fn segment_arrow(key: &str) -> bool {
    let Some((at, group)) = ON_SEGMENT.with_borrow(Clone::clone) else { return false };
    if let Some((r, press)) = browser_core::focus::arrow_choice(key, at, group.len()).and_then(|to| group.get(to)) {
        press();
        r.focus();
    }
    true
}

/// What has the keyboard in the tour.
pub fn focus() -> TourFocus {
    match ON_LOOK.get() {
        Some(ix) => TourFocus::Look(ix),
        None if WITHIN.get() => TourFocus::Other,
        None => TourFocus::Nothing,
    }
}

/// Gives the keyboard to the look card at `ix` of `Look::ALL` while the looks show.
pub fn focus_look(ix: usize) {
    if let Some(card) = LOOK_CARDS.with_borrow(|cards| cards.get(ix).copied()) {
        card.focus();
    }
}

fn watch(r: ElementRef, within: impl Fn(bool) + 'static) {
    let within = Rc::new(within);
    let out = within.clone();
    r.on_focus_in(move || within(true));
    r.on_focus_out(move || out(false));
}

fn look(read: Read, hooks: &Rc<Hooks>, narrow: bool) -> AnyElement {
    let cards: Vec<ElementRef> = Look::ALL.iter().map(|_| element_ref()).collect();
    for (ix, card) in cards.iter().enumerate() {
        watch(*card, move |within| {
            if within {
                ON_LOOK.set(Some(ix));
            } else if ON_LOOK.get() == Some(ix) {
                ON_LOOK.set(None);
            }
        });
    }
    LOOK_CARDS.set(cards.clone());
    let looks = Look::ALL.into_iter().zip(cards).map(|(l, card)| {
        let h = hooks.clone();
        let picked = move || look_of(read) == l;
        let frame = view()
            .w_full()
            .h(px(if narrow { 96. } else { 176. }))
            .rounded(px(16.))
            .overflow_hidden()
            .border_1()
            .border_color(move || rgba(colours(read).line))
            .style_with(move |s| {
                s.shadow(if picked() {
                    vec![layer(alpha(0xffffff, 0.85), 0., 0., 2., false), layer(alpha(0x5aa8f0, 0.25), 0., 0., 6., false)]
                } else {
                    vec![layer(alpha(0, 0.7), 24., 50., -26., false)]
                })
            })
            .child(tour_art::preview(l));
        tab_stop(nsh_base::button().accessibility_label(l.label()).on_press(move || (h.look)(l)))
            .element_ref(&card)
            .selected(picked)
            .w(px(if narrow { 0. } else { 280. }))
            .when(narrow, |b| b.flex_1())
            .items_center()
            .hover(|s| s.translate_y(px(-4.)))
            .child(frame)
            .child(
                text(l.label()).text_size(px(13.)).font_weight(FontWeight::MEDIUM).mt(px(12.)).text_color(move || if picked() { fg(read) } else { fg2(read) }),
            )
            .into_element()
    });
    let tabs = dynamic({
        let hooks = hooks.clone();
        move || {
            read.with(|s| s.as_ref().and_then(|s| s.tabs)).map(|_| {
                segments(
                    [TabPlacement::Side, TabPlacement::Top]
                        .into_iter()
                        .map(|t| {
                            let h = hooks.clone();
                            let on: Rc<dyn Fn() -> bool> = Rc::new(move || read.with(|s| s.as_ref().and_then(|s| s.tabs)) == Some(t));
                            let press: Rc<dyn Fn()> = Rc::new(move || (h.tabs)(t));
                            (tour::tabs_label(t).to_owned(), on, press)
                        })
                        .collect(),
                    read,
                )
                .bind_motion(&rise(4))
            })
        }
    });
    let next = hooks.clone();
    column(
        narrow,
        view()
            .w_full()
            .child(risen(heading(Scene::Look.heading(), narrow, read), 1))
            .child(risen(sub(Scene::Look.body(), narrow, read), 2))
            .child(risen(
                view()
                    .flex_row()
                    .justify_center()
                    .w_full()
                    .max_w(px(900.))
                    .gap(px(if narrow { 10. } else { 18. }))
                    .mt(px(34.))
                    .children(looks.collect::<Vec<_>>()),
                3,
            ))
            .child(tabs)
            .child(risen(cta(|| Scene::Look.primary().to_owned(), read, move || (next.next)()).accessibility_label(Scene::Look.primary()), 5))
            .child(error_line(read)),
    )
}

fn shield_column(read: Read, hooks: &Rc<Hooks>, narrow: bool, count: Tween) -> View {
    let levels = ShieldLevel::ALL
        .into_iter()
        .map(|l| {
            let h = hooks.clone();
            let on: Rc<dyn Fn() -> bool> = Rc::new(move || read.with(|s| s.as_ref().map(|s| s.shield)) == Some(l));
            let press: Rc<dyn Fn()> = Rc::new(move || (h.level)(l));
            (shield_label(l).to_owned(), on, press)
        })
        .collect();
    let level = move || read.with(|s| s.as_ref().map_or(ShieldLevel::Standard, |s| s.shield));
    let counter = view()
        .flex_row()
        .items_end()
        .gap(px(12.))
        .mt(px(28.))
        .accessible(true)
        .label(move || format!("{} {SAMPLE_LABEL}", tour::sample_stopped(level())))
        .child(text(move || (count.get().round() as u32).to_string()).text_size(px(64.)).font_weight(FontWeight(650)).text_color(move || fg(read)))
        .child(text(SAMPLE_LABEL).text_size(px(14.)).text_color(move || fg2(read)).max_w(px(if narrow { 160. } else { 120. })).pb(px(8.)));
    let next = hooks.clone();
    let below = hooks.below_levels.as_ref().map(|b| b());
    let align = |t: Text| if narrow { t.text_center() } else { t.text_left() };
    view()
        .when(narrow, |v| v.items_center())
        .when(!narrow, |v| v.items_start())
        .child(risen(align(heading(Scene::Shield.heading(), narrow, read)), 1))
        .child(risen(align(sub(Scene::Shield.body(), narrow, read).max_w(px(380.))), 2))
        .child(risen(counter, 3))
        .child(risen(segments(levels, read), 4))
        .child(risen(text(move || shield_note(level())).text_size(px(12.5)).text_color(move || fg2(read)).mt(px(10.)).min_h(px(18.)), 4))
        .children(below.map(|b| view().mt(px(10.)).max_w(px(380.)).child(b)))
        .child(risen(cta(|| Scene::Shield.primary().to_owned(), read, move || (next.next)()).accessibility_label(Scene::Shield.primary()), 5))
        .child(error_line(read))
}

/// The sample page, tilted, with its glowing edge and the streaks; `place` is where the page's
/// left edge, top and scale sit in the parent.
fn sample(gone: Vec<Tween>, (left, top, scale): (f32, f32, f32), started: Signal<bool>, burst: Signal<u32>) -> View {
    let opening = |tilting: bool| {
        if reduced() {
            return motion();
        }
        let spec = MotionSpec::new(KeyframeTiming::new(1400.).easing(Easing::EaseOut).delay(300.)).values(MotionChannel::Opacity, [0., 1.]);
        motion().entering(if tilting { spec.values(MotionChannel::RotateY, [-14., -9.]) } else { spec })
    };
    let page = view()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(PAGE.0))
        .h(px(PAGE.1))
        .scale(scale)
        .transform_origin(TransformOrigin { x: relative(0.), y: relative(0.), z: Points(0.) })
        .perspective(px(1400.))
        .child(tour_art::sample_page(gone).rotate_y(deg(-9.)).rotate_x(deg(2.)).bind_motion(&opening(true)));
    let band = move || (top + 20. * scale, top + (PAGE.1 - 20.) * scale);
    view()
        .absolute()
        .inset_0()
        .children(tour_art::whole_repaint())
        .child(tour_art::streaks(move || left - 12. * scale, band, move || if started.get() { burst.get() } else { 0 }))
        .child(view().absolute().left(px(left - 14. * scale)).top(px(top - 10. * scale)).child(tour_art::shield_edge((PAGE.1 + 20.) * scale)))
        .child(tour_art::page_shadow((left, top, scale)).bind_motion(&opening(false)))
        .child(page)
}

fn shield(read: Read, hooks: &Rc<Hooks>, narrow: bool, size: Signal<(f32, f32)>) -> AnyElement {
    let count = Tween::new(0.);
    let blocked = browser_core::onboarding::tour::SAMPLE_PAGE.iter().filter(|b| matches!(b, tour::Block::Blocked { .. })).count();
    let gone: Vec<Tween> = (0..blocked).map(|_| Tween::new(0.)).collect();
    let started = signal(false);
    let burst = signal(0u32);
    let wait = |ms: u64| if reduced() { Duration::ZERO } else { Duration::from_millis(ms) };
    drop(set_timeout(wait(900), move || started.set(true)));
    for (ix, t) in gone.iter().copied().enumerate() {
        drop(set_timeout(wait(1400 + 350 * ix as u64), move || t.from_to(0., 1., Duration::from_millis(700))));
    }
    effect(move || {
        let level = read.with(|s| s.as_ref().map_or(ShieldLevel::Standard, |s| s.shield));
        if started.get() {
            untracked(|| {
                let from = count.get_untracked();
                count.from_to(from, tour::sample_stopped(level) as f32, Duration::from_millis(1100));
                burst.set(14 + 8 * ShieldLevel::ALL.iter().position(|l| *l == level).unwrap_or(0) as u32);
            });
        }
    });
    let text_column = shield_column(read, hooks, narrow, count);
    if narrow {
        let room = view().relative().w_full().h(px(300.)).mt(px(24.)).child(dynamic(move || {
            let w = size.get().0;
            let scale = ((w - 72.) / PAGE.0).clamp(0.4, 0.8);
            Some(sample(gone.clone(), (48., 10., scale), started, burst))
        }));
        return column(true, view().w_full().child(text_column).child(room));
    }
    dynamic(move || {
        let (w, h) = size.get();
        let k = (w / 1120.).min(h / 700.).clamp(0.5, 1.25);
        let (ox, oy) = ((w - 1120. * k) / 2., (h - 700. * k) / 2.);
        Some(
            view()
                .absolute()
                .inset_0()
                .child(sample(gone.clone(), (ox + 560. * k, oy + 130. * k, k), started, burst))
                .child(view().absolute().left(px(ox + 100. * k)).top_0().bottom_0().w(px(420.)).justify_center().child(text_column.clone())),
        )
    })
}

fn card(read: Read, hooks: &Rc<Hooks>, narrow: bool, client: Client, size: Signal<(f32, f32)>) -> AnyElement {
    let shown = (hooks.card)();
    let scale = if narrow { ((size.get_untracked().0 - 64.) / W as f32).clamp(0.5, 1.1) } else { 1.1 };
    let next = hooks.clone();
    let detail = hooks.clone();
    column(
        narrow,
        view()
            .child(risen(heading(Scene::Card.heading(), narrow, read).max_w(px(640.)), 1))
            .children(shown.map(|c| risen(view().mt(px(34.)).child(tour_art::turning_card(c, scale, !touch())), 2)))
            .child(risen(text(tour::card_hint(client)).text_size(px(12.)).text_color(move || fg2(read)).mt(px(22.)), 3))
            .child(risen(cta(|| Scene::Card.primary().to_owned(), read, move || (next.next)()).accessibility_label(Scene::Card.primary()), 4))
            .child(risen(ghost(EVERY_DETAIL, read, move || (detail.every_detail)()).accessibility_label(format!("{EVERY_DETAIL} ›")), 5))
            .child(error_line(read)),
    )
}

fn dots_band() -> f32 {
    if touch() { 56. } else { 40. }
}

/// The brand, Skip and the progress dots, shown on every scene after the opening.
fn chrome(read: Read, hooks: &Rc<Hooks>) -> View {
    let on = move || read.with(|s| s.as_ref().is_some_and(|s| s.scene.chrome()));
    let at = move || read.with(|s| s.as_ref().map(|s| s.scene));
    let target = if touch() { 44. } else { 20. };
    let dots = Scene::ALL.into_iter().map(|scene| {
        let h = hooks.clone();
        tab_stop(nsh_base::button().accessibility_label(format!("{} of {}", scene.index() + 1, Scene::ALL.len())).on_press(move || (h.go)(scene)))
            .selected(move || at() == Some(scene))
            .h(px(target))
            .min_w(px(if touch() { 28. } else { 12. }))
            .items_center()
            .justify_center()
            .child(
                view()
                    .h(px(6.))
                    .rounded(px(3.))
                    .w(move || px(if at() == Some(scene) { 22. } else { 6. }))
                    .bg(move || if at() == Some(scene) { fg(read) } else { rgba(colours(read).dots) })
                    .follow_transition(Some(crate::motion::layout(Duration::from_millis(500)))),
            )
            .into_element()
    });
    let skip = hooks.clone();
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .opacity(move || if on() { 1f32 } else { 0. })
        .child(
            view()
                .absolute()
                .left(px(28.))
                .top(px(24.))
                .flex_row()
                .items_center()
                .gap(px(9.))
                .child((hooks.mark)(22.))
                .child(text(WORDMARK).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(move || fg(read))),
        )
        .child(
            tab_stop(nsh_base::button().accessibility_label(SKIP).on_press(move || (skip.skip)()))
                .absolute()
                .right(px(16.))
                .top(px(if touch() { 14. } else { 20. }))
                .min_h(px(target.max(28.)))
                .px(px(12.))
                .items_center()
                .justify_center()
                .disabled(move || !on())
                .child(text(SKIP).text_size(px(12.)).text_color(move || fg2(read))),
        )
        .child(view().absolute().left_0().right_0().bottom(px(dots_band() - target)).flex_row().justify_center().gap(px(0.)).children(dots.collect::<Vec<_>>()))
}

/// The tour over the whole parent. `glided`: the opening glide played, so Hello stands finished
/// where it left off.
pub fn tour(read: Read, hooks: Rc<Hooks>, client: Client, glided: bool) -> View {
    let size = signal((0f32, 0f32));
    let scene = computed(move || read.with(|s| s.as_ref().map(|s| s.scene)));
    let narrow = computed(move || size.get().0 > 0. && size.get().0 < NARROW);
    let h = hooks.clone();
    let root = element_ref();
    watch(root, |within| WITHIN.set(within));
    let scenes = dynamic(move || {
        let narrow = narrow.get();
        ON_LOOK.set(None);
        LOOK_CARDS.set(Vec::new());
        Some(match scene.get()? {
            Scene::Hello => hello(read, &h, glided, size),
            Scene::Bring => bring(read, &h, narrow),
            Scene::Look => look(read, &h, narrow),
            Scene::Shield => shield(read, &h, narrow, size),
            Scene::Card => card(read, &h, narrow, client, size),
        })
    });
    let content = view()
        .relative()
        .flex_1()
        .overflow_hidden()
        .element_ref(&root)
        .on_layout(move |b: &Bounds<Points>| {
            let next = (b.size.width.0, b.size.height.0);
            if size.get_untracked() != next {
                size.set(next);
            }
        })
        .child(scenes)
        .child(chrome(read, &hooks));
    view()
        .relative()
        .flex_1()
        .overflow_hidden()
        .child(tour_art::atmosphere(move || look_of(read)))
        .child(view().absolute().inset_0().p_safe_area().child(content))
}

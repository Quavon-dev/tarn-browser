// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Setup's every-detail steps beside the sidebar: the questions on the left and, on the right, a
//! preview drawn from the choices.

use browser_core::command::ENGINES;
use browser_core::frame::{self, MAX, Preset, STEPS};
use browser_core::motion::{arrive, spring};
use browser_core::onboarding::{ANGLES, APPS, Bar, Choices, Client, NEW_TAB, app_brand, archive_label, colour, engine_brand, engine_mark, habits, privacy};
use browser_core::shortcuts::CtrlTab;
use browser_core::theme::Tokens;
use browser_core::theme_library::{self, STYLES};
use rune::{Shadow, ShapeGradient};

use super::preview::preview;
use super::scenes::{elevated, shadow};
use super::*;
use crate::safety::segments;
use crate::tip::Tip;

pub(super) const LIST: f32 = 12.0;
const PAD: f32 = 14.0;
const TRACK: f32 = 22.0;
const KNOB: f32 = 20.0;
const FOOT: f32 = 34.0;
const SIDE: f32 = 40.0;
/// The questions' share of the page, and the least and most of it.
const SHARE: (f32, f32, f32) = (0.48, 380.0, 620.0);
/// The least room the preview needs to say anything.
const STAGE_MIN: f32 = 200.0;
/// How far above the footer the questions fade out as they scroll under it.
const FADE: f32 = 24.0;
/// How long a step takes to fade in, and how far it rises.
const STEP_IN: (f32, f32) = (0.36, 10.0);
const OWN_FRAME: &str = "Standard";
const OWN_FRAME_NOTE: &str = "A page fills the window; split pages keep a little room.";
const SCHEMES: [(bool, &str); 2] = [(false, "Dark"), (true, "Light")];

/// What the pages are drawn with: the active theme's own colours.
pub(super) struct Draw<'a> {
    pub s: &'a State,
    pub setup: &'a Setup,
    pub t: &'a Tokens,
    pub light: bool,
    /// Seconds since the step opened, past everything that moves where nothing may.
    pub age: f32,
}

impl Draw<'_> {
    pub fn ink(&self) -> Color {
        Color::srgba(self.t.text)
    }

    pub fn muted(&self) -> Color {
        Color::srgba(self.t.muted)
    }

    pub fn faint(&self) -> Color {
        Color::srgba(self.t.faint)
    }

    pub fn accent(&self) -> Color {
        Color::srgba(self.t.accent)
    }

    pub fn accent_text(&self) -> Color {
        Color::srgba(self.t.accent_text())
    }

    pub fn words(&self, words: impl Into<String>, size: f32, weight: f32) -> El {
        text(words.into()).font(TextStyle::new(size, weight).lh((size * 1.618).round())).color(self.ink())
    }

    /// `el` with a thin edge and a light along its top, as what can be pressed has.
    pub fn raised(&self, el: El, radius: f32) -> El {
        let lit = Shadow { y: 1.0, color: Color::srgba(self.t.lit), inset: true, ..Shadow::default() };
        el.radius(radius).border(1.0, Color::srgba(self.t.ring)).box_shadow(lit)
    }

    /// The step's own coming in: a fade with a short rise.
    fn step_in(&self, el: El) -> El {
        let t = spring((self.age / STEP_IN.0).min(1.0));
        if t >= 1.0 { el } else { el.opacity(t).opacity_motion(Anim::INSTANT).offset(0.0, (1.0 - t) * STEP_IN.1).offset_motion(Anim::INSTANT) }
    }

    /// What a new choice brings in, `since` seconds ago.
    pub fn pops(&self, el: El, since: f32) -> El {
        let (shown, ahead) = arrive((since / browser_core::motion::SETTLE.as_secs_f32()).min(1.0));
        if shown >= 1.0 { el } else { el.opacity(shown).opacity_motion(Anim::INSTANT).offset(0.0, ahead * 6.0).offset_motion(Anim::INSTANT) }
    }

    fn list(&self, rows: Vec<El>) -> El {
        let list = col().w_full().clip_rounded(LIST).fill(Color::srgba(self.t.panel_row));
        self.raised(list, LIST).children(rows)
    }
}

fn halo(mark: El, radius: f32, d: &Draw) -> El {
    el().size(16.0, 16.0).mt(1.0).child(el().absolute(-3.0, -3.0).size(22.0, 22.0).radius(radius + 3.0).fill(d.accent().alpha(0.2))).child(mark)
}

fn radio_dot(on: bool, d: &Draw) -> El {
    let dot = el().size(16.0, 16.0).radius(8.0);
    if on { halo(dot.border(5.0, d.accent()), 8.0, d) } else { dot.mt(1.0).border(1.5, d.ink().alpha(0.35)) }
}

/// A row of a list with its hairline from `line` on; the chosen one takes a wash of the accent.
fn list_row(row: El, first: bool, line: f32, washed: bool, d: &Draw) -> El {
    let row = row.w_full().items_start().gap(11.0).px(PAD).py(12.0);
    let wash = [(0.0, d.accent().alpha(0.12)), (1.0, d.accent().alpha(0.04))];
    let row = if washed { row.linear_gradient(std::f32::consts::FRAC_PI_2, wash) } else { row.hover_fill(Color::srgba(d.t.hover)) };
    row.children((!first).then(|| el().pin(Some(line), Some(0.0), Some(0.0), None).h(1.0).fill(Color::srgba(d.t.separator)).a11y_hidden()))
}

fn row_words(title: &str, note: &str, on: bool, d: &Draw) -> El {
    let title = d.words(title, 13.0, if on { 600.0 } else { 500.0 });
    let note = (!note.is_empty()).then(|| d.words(note, 12.0, 400.0).color(d.muted()).wrap());
    col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(title).children(note)
}

type Choice<T> = (T, &'static str, &'static str);

/// One of `choices`, below each other, each with what `lead` draws before its words.
fn choices<T: Copy + PartialEq + 'static>(
    key: &'static str,
    label: &'static str,
    choices: Vec<Choice<T>>,
    current: T,
    d: &Draw,
    lead: impl Fn(usize) -> Option<El>,
    set: impl Fn(&mut State, T) + Clone + 'static,
) -> El {
    let values: Vec<T> = choices.iter().map(|c| c.0).collect();
    let len = values.len();
    let rows = choices.into_iter().enumerate().map(|(ix, (value, title, note))| {
        let on = value == current;
        let label = if note.is_empty() { title.to_owned() } else { format!("{title}. {note}") };
        let row = row().key(format!("{key}-{ix}")).role("radio").label(label).checked(on).focusable(true);
        let (values, by_key, set) = (values.clone(), set.clone(), set.clone());
        let row = arrows(row, key, ix, len, move |s, to| by_key(s, values[to])).on_press(move |s: &mut State| set(s, value));
        list_row(row, ix == 0, PAD + 27.0, on, d).child(radio_dot(on, d)).children(lead(ix)).child(row_words(title, note, on, d))
    });
    d.list(rows.collect()).role("radiogroup").label(label)
}

/// A row that turns on by itself, with its switch.
fn on_off(key: String, title: &'static str, note: &'static str, on: bool, first: bool, d: &Draw, flip: impl Fn(&mut State) + 'static) -> El {
    let row = row().key(key).role("switch").label(format!("{title}. {note}")).checked(on).focusable(true).on_press(move |s: &mut State| flip(s));
    let track = if on { d.accent_text() } else { Color::srgba(browser_core::theme::switch_off(d.t, d.light)) };
    let knob = el().absolute(if on { 16.0 } else { 2.0 }, 2.0).size(16.0, 16.0).radius(8.0).fill(Color::WHITE).shadow(1.0, 2.0, Color::BLACK.alpha(0.25));
    let track = el().size(34.0, 20.0).mt(1.0).radius(10.0).fill(track).child(knob);
    list_row(row, first, PAD, false, d).child(row_words(title, note, on, d)).child(track)
}

fn labelled(label: String, control: El, d: &Draw) -> El {
    col().gap(6.0).child(d.words(label, 12.0, 600.0).color(d.muted()).pl(2.0)).child(control)
}

/// A slider `w` wide on a track blended through `stops`, or filled up to its knob without any.
fn bar(which: Bar, label: &'static str, stops: &[u32], w: f32, d: &Draw) -> El {
    let value = d.setup.flow.bar(which).clamp(0.0, 1.0);
    let step = if which == Bar::Thickness { f32::from(STEPS[1] - STEPS[0]) / f32::from(MAX) } else { 0.05 };
    let last = stops.len().saturating_sub(1).max(1) as f32;
    let track = Shape::new();
    let track = if stops.is_empty() {
        let full = track.rounded_rect([0.0, 0.0, w, TRACK], TRACK / 2.0, d.ink().alpha(0.12));
        full.rounded_rect([0.0, 0.0, (value * w).max(TRACK), TRACK], TRACK / 2.0, d.accent())
    } else {
        let stops: Vec<(f32, Color)> = stops.iter().enumerate().map(|(ix, c)| (ix as f32 / last, Color::srgb(*c))).collect();
        track.rounded_rect_gradient([0.0, 0.0, w, TRACK], TRACK / 2.0, ShapeGradient::linear([0.0, 0.0], [w, 0.0], stops))
    };
    let knob = el().absolute(value * w - KNOB / 2.0, (TRACK - KNOB) / 2.0).size(KNOB, KNOB).radius(KNOB / 2.0).fill(Color::WHITE);
    let knob = knob.border(0.5, Color::BLACK.alpha(0.2)).shadow(1.0, 6.0, Color::BLACK.alpha(0.35));
    let edge = el().absolute(0.0, 0.0).size(w, TRACK).radius(TRACK / 2.0).border(1.0, Color::srgba(d.t.ring));
    let well = Shadow { y: 1.0, color: Color::srgba(d.t.well_edge), inset: true, ..Shadow::default() };
    el().key(format!("setup-bar-{}", which as usize))
        .role("slider")
        .label(label)
        .size(w, TRACK)
        .radius(TRACK / 2.0)
        .range_value(f64::from(value * 100.0).round(), 0.0, 100.0)
        .range_step(f64::from(step * 100.0))
        .on_step(move |s: &mut State, by: i32, _: &mut Tx| {
            let from = s.setup_shown().map_or(0.0, |setup| setup.flow.bar(which));
            s.setup_act(|flow, t| flow.set_bar(t, which, from + by as f32 * step));
        })
        .on_drag(move |s: &mut State, at: &mut rune::Drag, tx: &mut Tx| {
            s.setup_act(|flow, t| flow.set_bar(t, which, at.x / at.w.max(1.0)));
            tx.instant();
        })
        .child(el().absolute(0.0, 0.0).size(w, TRACK).shape(track))
        .child(edge.box_shadow(well))
        .child(knob)
}

/// A colour to pick: the chosen one ringed in the accent, apart from it by a sliver of the surface.
fn dot(key: String, label: String, colour: u32, on: bool, size: f32, d: &Draw, act: impl Fn(&mut State) + 'static) -> El {
    let ring = |spread: f32, color: Color| Shadow { spread, color, ..Shadow::default() };
    let dot = el().key(key).role("radio").label(label).checked(on).focusable(true).size(size, size).radius(size / 2.0).fill(Color::srgb(colour));
    let dot = if on {
        dot.box_shadow(ring(4.0, d.accent())).box_shadow(ring(2.0, Color::srgba(d.t.panel)))
    } else {
        dot.box_shadow(ring(1.0, Color::srgba(d.t.ring)))
    };
    dot.on_press(move |s: &mut State| act(s))
}

fn small_way(key: &'static str, label: &'static str, d: &Draw, act: fn(&mut State)) -> El {
    let b = row().key(key).role("button").label(label).focusable(true).h(24.0).px(13.0).center().fill(Color::srgba(d.t.control));
    let b = d.raised(b, d.t.control_radius.min(12.0)).hover_fill(Color::srgba(d.t.hover));
    b.on_press(move |s: &mut State| act(s)).child(d.words(label, 13.0, 500.0))
}

fn colours(room: f32, d: &Draw) -> El {
    let (s, flow) = (d.s, &d.setup.flow);
    let tint = flow.choices.shown_tint();
    let (editing, (hue, shade)) = (flow.editing(), flow.hue_shade());
    let picked = flow.choices.tint.as_ref().map_or(&[][..], |t| &t.colours[..]);
    let current = picked.get(editing).copied();
    let swatches = browser_core::prefs::ACCENTS.iter().enumerate().map(|(ix, &(name, colour))| {
        let pick = move |s: &mut State| s.setup_act(|flow, t| flow.pick_swatch(t, colour));
        dot(format!("setup-swatch-{ix}"), name.to_owned(), colour, current == Some(colour), 24.0, d, pick).tip(name, None)
    });
    let swatches = row().role("radiogroup").label("Colours").flex_wrap().gap(8.0).children(swatches);
    let count = picked.len();
    let more = (count > 0).then(|| {
        let dots = picked.iter().enumerate().map(|(ix, colour)| {
            dot(format!("setup-editing-{ix}"), format!("Edit colour {}", ix + 1), *colour, ix == editing, 20.0, d, move |s| {
                s.setup_act(|flow, _| {
                    flow.edit_colour(ix);
                    Default::default()
                })
            })
        });
        let words = d.words(format!("Colour {} of {count}", editing + 1), 12.0, 400.0).color(d.muted());
        let change = if count == 1 {
            small_way("setup-colour-add", "Add Colour", d, |s| s.setup_act(|flow, t| flow.add_colour(t)))
        } else {
            small_way("setup-colour-remove", "Remove", d, |s| s.setup_act(|flow, t| flow.remove_colour(t)))
        };
        row().w_full().gap(8.0).center_y().child(words).children(dots).child(spacer()).child(change)
    });
    let w = room - 34.0;
    let hues: Vec<u32> = (0..=12).map(|i| colour(i as f32 * 30.0, shade)).collect();
    let shades: Vec<u32> = (0..=4).map(|i| colour(hue, i as f32 / 4.0)).collect();
    let base = picked.first().copied().unwrap_or(0x8c8c8c);
    let p = &s.palette(!d.light);
    let direction = segments("setup-angle", &ANGLES, tint.angle, p, |s, v, _| s.setup_choose(|c| c.tint_mut().angle = v));
    let scheme = segments("setup-scheme", &SCHEMES, tint.light, p, |s, v, _| s.setup_choose(|c| c.tint_mut().light = v));
    let waits = flow.choices.tint.is_some() && s.theme == Theme::System && d.light != tint.light;
    let waits = waits.then(|| {
        let words = format!("Shows while the system is in {} appearance.", if tint.light { "light" } else { "dark" });
        d.words(words, 12.0, 400.0).key("setup-scheme-note").color(d.muted()).wrap()
    });
    let beside = row().flex_wrap().gap(24.0);
    let beside = beside.child(labelled("Direction".into(), direction.label("Direction"), d));
    let editor = d.raised(col().w_full().padding(17.0).gap(16.0).fill(Color::srgba(d.t.panel_row)), d.t.radius[2]);
    let editor = editor
        .children(more)
        .child(labelled("Colour".into(), bar(Bar::Hue, "Colour", &hues, w, d), d))
        .child(labelled("Shade".into(), bar(Bar::Shade, "Shade", &shades, w, d), d))
        .child(labelled(format!("Intensity · {} %", tint.intensity), bar(Bar::Intensity, "Intensity", &[0x3a3a3c, base], w, d), d))
        .child(beside.child(labelled("Appearance".into(), scheme.label("Appearance"), d)))
        .children(waits);
    col().w_full().gap(16.0).child(swatches).child(editor)
}

fn frames(room: f32, d: &Draw) -> El {
    let own = frame::chosen(&d.s.core.disk).is_none();
    let margin = d.setup.flow.choices.margin;
    let shown = std::iter::once((None, OWN_FRAME, OWN_FRAME_NOTE)).chain(Preset::ALL.map(|f| (Some(f), f.label(), f.note())));
    let list = choices("setup-frame", Step::Frame.title(), shown.collect(), (!own).then(|| Preset::of(margin)), d, |_| None, State::setup_frame);
    let thickness = (!own && margin > 0).then(|| labelled(format!("Thickness · {margin} pt"), bar(Bar::Thickness, "Thickness", &[], room, d), d).w_full());
    let liquid = theme_library::system_glass() && theme_library::glass_on(&d.s.core.disk);
    let glass = liquid.then(|| d.words(frame::GLASS_NOTE, 12.0, 400.0).color(d.muted()).wrap());
    col().w_full().gap(20.0).child(list).children(thickness).children(glass)
}

/// What `frame` the summary and the preview name.
pub(super) fn frame_name(d: &Draw) -> String {
    let margin = d.setup.flow.choices.margin;
    if frame::chosen(&d.s.core.disk).is_none() { OWN_FRAME.to_owned() } else { format!("{} · {margin} pt", Preset::of(margin).label()) }
}

fn apps(room: f32, d: &Draw) -> El {
    let tiles = APPS.iter().enumerate().map(|(ix, (name, ..))| {
        let on = d.setup.flow.choices.apps.contains(&ix);
        let tile = col().key(format!("setup-app-{ix}")).role("checkbox").label(*name).checked(on).focusable(true).grow(1.0).w(0.0).h(92.0);
        let tile = tile.center().gap(8.0).px(4.0).on_press(move |s: &mut State| s.setup_choose(|c| c.toggle_app(ix)));
        let tile = if on {
            let light = shadow(4.0, 12.0, -4.0, d.accent().alpha(0.5));
            let wash = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(LIST).a11y_hidden();
            let wash = wash.fill(Color::srgba(d.t.panel_row)).border(1.5, d.accent());
            let over = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(LIST).a11y_hidden().gradient(d.accent().alpha(0.16), d.accent().alpha(0.05));
            tile.radius(LIST).box_shadow(light).child(wash).child(over)
        } else {
            d.raised(tile.fill(Color::srgba(d.t.panel_row)), LIST).hover_fill(Color::srgba(d.t.hover))
        };
        let tick = el().pin(None, Some(6.0), Some(6.0), None).size(16.0, 16.0).radius(8.0).fill(d.accent()).center();
        let tick = tick.child(glyph("check", 10.0, Color::srgba(d.t.on_accent())));
        tile.child(app_tile(d.s, ix, 36.0)).child(d.words(*name, 12.0, 500.0).truncate()).children(on.then_some(tick))
    });
    grid(tiles.collect(), if room < NARROW { 3 } else { 4 }).role("group").label(Step::Apps.title())
}

pub(super) fn app_tile(s: &State, ix: usize, side: f32) -> El {
    let (name, _, colour) = APPS[ix];
    logo(s.setup_app_icon(ix).as_ref(), app_brand(ix), (name.chars().next().unwrap_or_default(), colour), side)
}

pub(super) fn engine_tile(s: &State, ix: usize, side: f32) -> El {
    let icon = ENGINES.get(ix).and_then(|e| s.host_icon(url::Url::parse(e.site()).ok()?.host_str()?));
    logo(icon.as_ref(), engine_brand(ix), engine_mark(ix), side)
}

fn ready(d: &Draw) -> El {
    let (s, flow) = (d.s, &d.setup.flow);
    let own_frame = frame::chosen(&s.core.disk).is_none();
    let rows = flow.choices.summary(&flow.steps, |c| s.setup_offers(c)).into_iter().enumerate().map(|(ix, line)| {
        let (what, value) = line.split_once(": ").unwrap_or((line.as_str(), ""));
        let value = if what == "Frame" && own_frame { OWN_FRAME } else { value };
        let row = row().w_full().min_h(40.0).px(PAD).gap(10.0).center_y().child(glyph("check", 14.0, d.accent_text()));
        let row = row.children((ix > 0).then(|| el().pin(Some(0.0), Some(0.0), Some(0.0), None).h(1.0).fill(Color::srgba(d.t.separator))));
        let value = d.words(value, 13.0, 500.0).truncate().shrink().min_w(0.0);
        row.child(d.words(what, 13.0, 400.0).color(d.muted())).child(spacer()).child(value)
    });
    d.list(rows.collect()).key("setup-summary")
}

/// The switches of one privacy group setup shows, each with its place in `privacy::CHOICES`.
pub(super) fn privacy_rows(s: &State, group: privacy::Group) -> impl Iterator<Item = (usize, &'static privacy::Choice)> {
    privacy::choices(Client::Desktop, group).filter(|(_, choice)| s.setup_offers(choice))
}

fn ask(room: f32, d: &Draw) -> El {
    let (step, c) = (d.setup.flow.step(), &d.setup.flow.choices);
    let pick = |set: fn(&mut Choices, bool)| move |s: &mut State, v: bool| s.setup_choose(|c| set(c, v));
    let title = step.title();
    match step {
        Step::Address => {
            let places =
                vec![(true, "In the sidebar", "Above your tabs, out of the page's way"), (false, "Above the page", "A toolbar across the top of the page")];
            choices("setup-address", title, places, c.address_in_sidebar, d, |_| None, pick(|c, v| c.address_in_sidebar = v))
        }
        Step::NewTab => choices("setup-new-tab", title, NEW_TAB.to_vec(), c.start_page, d, |_| None, pick(|c, v| c.start_page = v)),
        Step::CtrlTab => {
            let modes = CtrlTab::ALL.map(|m| {
                let (label, note) = crate::keys::ctrl_tab_words(m);
                (m, label, note)
            });
            choices("setup-ctrl-tab", title, modes.to_vec(), c.ctrl_tab, d, |_| None, |s, v| s.setup_choose(|c| c.ctrl_tab = v))
        }
        Step::Archive => {
            let after = (0..browser_core::closed::ARCHIVE_AFTER.len()).map(|ix| (ix, archive_label(ix), ""));
            choices("setup-archive", title, after.collect(), c.archive, d, |_| None, |s, v| s.setup_choose(|c| c.archive = v))
        }
        Step::Habits => {
            let rows = habits(Client::Desktop).enumerate().map(|(row, (ix, habit))| {
                on_off(format!("setup-habit-{ix}"), habit.title, habit.note, c.habits[ix], row == 0, d, move |s| s.setup_choose(|c| c.habits[ix] ^= true))
            });
            d.list(rows.collect())
        }
        Step::Colour => colours(room, d),
        Step::Design => choices("setup-design", title, STYLES.to_vec(), c.glass, d, |_| None, pick(|c, v| c.glass = v)),
        Step::Frame => frames(room, d),
        Step::Search => {
            let engines = ENGINES.iter().enumerate().map(|(ix, engine)| (ix, engine.name, ""));
            let lead = |ix| Some(engine_tile(d.s, ix, 22.0));
            choices("setup-search", title, engines.collect(), c.engine, d, lead, |s, v| s.setup_choose(|c| c.engine = v))
        }
        Step::Privacy => {
            let groups = privacy::Group::ALL.into_iter().filter_map(|of| {
                let rows = privacy_rows(d.s, of).enumerate().map(|(row, (ix, choice))| {
                    let flip = move |s: &mut State| s.setup_choose(|c| c.privacy[ix] ^= true);
                    on_off(format!("setup-privacy-{ix}"), choice.name, choice.note, c.privacy[ix], row == 0, d, flip)
                });
                let rows: Vec<El> = rows.collect();
                (!rows.is_empty()).then(|| labelled(of.title().to_owned(), d.list(rows), d).w_full())
            });
            col().w_full().gap(16.0).children(groups)
        }
        Step::Apps => apps(room, d),
        Step::Ready => ready(d),
        Step::Source | Step::Import | Step::Tabs | Step::Shield => el(),
    }
}

/// One segment per step. The segments ripple in from the left as the steps open, and the current
/// step's fills.
fn progress(d: &Draw) -> El {
    let (count, at) = (d.setup.flow.steps.len(), d.setup.flow.at);
    let filled = spring((d.age / STEP_IN.0).min(1.0));
    let segments = (0..count).map(|ix| {
        let lead = ix as f32 / count.max(1) as f32 * 0.55;
        let p = if at == 0 { ((d.age / (2.0 * STEP_IN.0) - lead) / 0.45).clamp(0.0, 1.0) } else { 1.0 };
        let rest = if ix < at { d.accent().alpha(0.55) } else { d.ink().alpha(0.12) };
        let track = row().grow(1.0).w(0.0).h(4.0).radius(2.0).clip_rounded(2.0).fill(rest).opacity(p).offset(0.0, (1.0 - p) * 3.0);
        let fill = (ix == at).then(|| [el().grow(filled).w(0.0).h(4.0).radius(2.0).fill(d.accent()), el().grow(1.0 - filled).w(0.0)]);
        track.opacity_motion(Anim::INSTANT).offset_motion(Anim::INSTANT).children(fill.into_iter().flatten())
    });
    row().key("setup-progress").w_full().gap(4.0).a11y_hidden().children(segments)
}

/// What the next step asks, readable below the current one.
fn up_next(step: Step, d: &Draw) -> El {
    let head = d.words("Up next", 12.0, 600.0).color(d.faint());
    let title = d.words(step.title(), 20.0, 500.0).color(d.muted()).wrap();
    col().key("setup-up-next").pt(40.0).gap(4.0).opacity(0.75).child(head).child(title).child(d.words(step.note(), 12.0, 400.0).color(d.faint()).wrap())
}

fn footer(corner: f32, d: &Draw) -> El {
    let flow = &d.setup.flow;
    let last = flow.last();
    let main = match flow.step() {
        Step::Apps => pin_label(flow.choices.apps.len()),
        _ if last => Scene::Card.primary().to_owned(),
        _ => "Continue".to_owned(),
    };
    let radius = d.t.control_radius.min(FOOT / 2.0);
    let button = |key: &'static str, label: String| row().key(key).role("button").label(label).focusable(true).h(FOOT).center();
    let back = d.raised(button("setup-back", "Back".into()).w(FOOT).fill(Color::srgba(d.t.raised)), FOOT / 2.0);
    let back = back.hover_fill(Color::srgba(d.t.hover)).on_press(State::setup_back).tip("Back", crate::tip::keys(d.s, crate::keys::Command::Back));
    let glow = shadow(4.0, 12.0, -2.0, d.accent().alpha(0.45));
    let sheen = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius).a11y_hidden().gradient(Color::WHITE.alpha(0.14), Color::WHITE.alpha(0.0));
    let next = button("setup-next", main.clone()).px(24.0).radius(radius).fill(d.accent()).hover_fill(Color::srgba(d.t.accent_hover())).box_shadow(glow);
    let next = next.on_press(State::setup_primary).child(sheen).child(d.words(main, 13.0, 500.0).color(Color::srgba(d.t.on_accent())));
    let skip = (!last).then(|| {
        let skip = d.raised(button("setup-skip", "Skip".into()).px(24.0).fill(Color::srgba(d.t.control)), radius).hover_fill(Color::srgba(d.t.hover));
        skip.on_press(State::setup_skip).child(d.words("Skip", 13.0, 500.0))
    });
    let hint = d.words(if cfg!(target_os = "macos") { "Return to continue" } else { "Enter to continue" }, 12.0, 400.0).color(d.muted()).truncate();
    let band = row().key("setup-footer").w_full().px(SIDE).py(14.0).gap(8.0).center_y().fill(d.ink().alpha(0.035)).corners([0.0, 0.0, 0.0, corner]);
    band.child(back.child(glyph("chevron-left", 16.0, d.muted()))).child(next).children(skip).child(spacer()).child(hint.shrink().min_w(0.0))
}

/// A soft light of the accent a little above the middle of a stage `w` by `h`, fading out before
/// its edges.
fn glow(w: f32, h: f32, d: &Draw) -> El {
    let room = (0.42 * h / 0.825).min(w / 2.0 / 0.925);
    let size = 560.0_f32.min(room);
    let light = shadow(0.0, size * 0.25, 0.0, d.accent().alpha(0.55));
    let (cw, ch) = (size * 0.6, size * 0.4);
    let core = el().absolute((w - cw) / 2.0, 0.42 * h - ch / 2.0).size(cw, ch).radius(size * 0.2);
    core.a11y_hidden().box_shadow(light).box_shadow(light).box_shadow(light)
}

/// The page a step shows on, in the `w` by `h` left beside the sidebar.
pub(super) fn page(d: &Draw, w: f32, h: f32) -> El {
    let flow = &d.setup.flow;
    let step = flow.step();
    let corner = crate::design::radius::card();
    let asks = (w * SHARE.0).clamp(SHARE.1, SHARE.2);
    let alone = w - asks < STAGE_MIN;
    let asks = if alone { w } else { asks };
    let room = asks - 2.0 * SIDE;
    let close = row().key("setup-close").role("button").label("Close Setup").focusable(true).size(28.0, 28.0).radius(d.t.radius[1]).center();
    let close = close.hover_fill(Color::srgba(d.t.hover)).on_press(State::setup_close).tip("Close Setup", Some("Esc".into()));
    let at = d.words(format!("Step {} of {}", flow.at + 1, flow.steps.len()), 12.0, 400.0).key("setup-at").color(d.faint());
    let head = row().w_full().center_y().child(at).child(spacer()).child(close.child(glyph("close", 16.0, d.muted())));
    let head = col().w_full().px(SIDE).gap(12.0).child(head).child(progress(d));
    let title = d.words(step.title(), 28.0, 600.0).role("heading").wrap();
    let error = d.setup.error.clone().map(|e| {
        let words = d.words(e, 12.0, 400.0).key("setup-error").role("status").color(d.s.palette(!d.light).warning);
        words.wrap().pt(8.0)
    });
    let content = col().key(format!("setup-step-{}", flow.at)).w_full().px(SIDE).gap(8.0).pb(FADE);
    let content = content.child(title).child(d.words(step.note(), 13.0, 400.0).color(d.muted()).wrap().pb(20.0)).child(ask(room, d)).children(error);
    let content = d.step_in(content.children(flow.steps.get(flow.at + 1).map(|next| up_next(*next, d))));
    let scroll = col().key("setup-body").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(content);
    let ground = Color::srgba(d.t.page);
    let fade = el().pin(Some(0.0), None, Some(0.0), Some(0.0)).h(FADE).inert().a11y_hidden().gradient(ground.alpha(0.0), ground);
    let scroll = col().w_full().grow(1.0).min_h(0.0).child(scroll).child(fade);
    let questions = col().w(asks).h_full().pt(32.0).gap(24.0).child(head).child(col().w_full().grow(1.0).min_h(0.0).child(scroll).child(footer(corner, d)));
    let stage = (!alone).then(|| {
        let (sw, sh) = (w - asks - 24.0, h - 24.0);
        let radius = d.t.radius[5];
        let stage = el().key("setup-stage").absolute(asks + 12.0, 12.0).size(sw, sh).radius(radius).clip_rounded(radius).fill(d.ink().alpha(0.03));
        let shown =
            d.step_in(el().key(format!("setup-preview-{}", flow.at)).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(preview(sw, sh, d)));
        stage.child(glow(sw, sh, d)).child(shown)
    });
    let page = el().key("setup-page").size(w, h).radius(corner).clip_rounded(corner).fill(ground).border(1.0, Color::srgba(d.t.hairline));
    page.child(questions).children(stage)
}

/// Elevation `level` of the theme, as shadows that grow with what floats higher.
pub(super) fn floats(el: El, (y, blur): (f32, f32), d: &Draw) -> El {
    elevated(el, y, blur, d.t.shadow)
}

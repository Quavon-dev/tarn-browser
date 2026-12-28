// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first-run setup as a shell in another language draws it: the tour's scenes, then every
//! detail, each control with the call it makes.

use browser_core::backdrop::Prim;
use browser_core::command::ENGINES;
use browser_core::frame::{self as window_frame, Preset};
use browser_core::layout::TabPlacement;
use browser_core::onboarding::glide::{self, Label};
use browser_core::onboarding::privacy::{self, Group};
use browser_core::onboarding::tour::{self, Block, LookColours};
use browser_core::onboarding::{self, ANGLES, APPS, Bar, Client, DIRECTIONS, Flow, Follow, Look, NEW_TAB, SAMPLE_TABS, Scene, Source, Step, Target, lake};
use browser_core::prefs::ACCENTS;
use browser_core::settings_layout;
use browser_core::shield_card;
use browser_core::shortcuts::{Action, Keyboard, Keystrokes};
use browser_core::theme::{self, Scheme};
use browser_core::theme_library::{STYLES, Tint, YOUR_COLOURS_NAME, style_name};
use serde_json::{Value, json};
use shield::ShieldLevel;

use crate::data::Platform;
use crate::device::Device;
use crate::session::{Out, Session, show};
use crate::settings_pages::card_faces;
use crate::shell::Shell;
use crate::state::{color, icon, with};

const GREY: u32 = 0x8c8c8c;
const PALE: u32 = 0x3a3a3c;
const SLIDER_STEP: f32 = 0.05;
const TABS: [TabPlacement; 2] = [TabPlacement::Side, TabPlacement::Top];
/// The trackers a level sends at the sample page: some, and more with each level above the first.
const STREAKS: (usize, usize) = (14, 8);
/// Under the opening's tagline, the room above its button.
const BUTTON_ROOM: f32 = 34.;
/// The pins the small window shows until some are picked.
const PINS: [usize; 3] = [0, 1, 5];

/// A phone's setup never asks about shortcuts; `Target` only reads what is stored.
struct NoKeys;

impl Keystrokes for NoKeys {
    fn keyboard(&self) -> Keyboard {
        Keyboard::Other
    }

    fn offered(&self, _: Action) -> bool {
        false
    }

    fn written(&self, keys: &str) -> String {
        keys.to_owned()
    }

    fn parse(&self, _: &str) -> Result<String, &'static str> {
        Err("Not a key combination.")
    }

    fn fixed(&self, _: &str) -> bool {
        false
    }

    fn display(&self, keys: &str) -> String {
        keys.to_owned()
    }
}

pub(crate) struct Setup {
    flow: Flow,
    error: Option<String>,
    /// The first launch's glide plays over the tour.
    pub intro: bool,
    /// The glide played, so the first scene stands where it landed.
    glided: bool,
    /// Setup was just opened, and shows whatever is in front.
    fresh: bool,
    /// The shell was told to show it and has not yet said what is in front.
    told: bool,
}

/// Opens setup; never in a private space.
pub(crate) fn open<D: Platform>(s: &Shell<D>) -> Option<Setup> {
    let (profile, space) = s.setup_target()?;
    onboarding::begin(&s.core.disk).ok();
    let target = Target { store: &s.core.disk, keys: &NoKeys, profile, space, now: browser_core::now() };
    Some(Setup { flow: Flow::new(&target, client(s), Vec::new(), false), error: None, intro: false, glided: false, fresh: true, told: false })
}

fn client<D: Platform>(s: &Shell<D>) -> Client {
    if s.sidebar_layout { Client::Tablet } else { Client::Phone }
}

/// Offers what the layout has while setup has not reached its steps yet.
pub(crate) fn arrange<D: Platform>(session: &mut Session<D>) {
    let client = client(&session.shell);
    if let Some(flow) = session.setup.as_mut().map(|setup| &mut setup.flow).filter(|flow| flow.client != client && flow.scene().is_some()) {
        flow.client = client;
        flow.steps = onboarding::steps(client, flow.choices.tabs == TabPlacement::Side);
    }
}

/// The setup a new install starts with, and the glide once.
pub(crate) fn first<D: Platform>(s: &Shell<D>) -> Option<Setup> {
    let mut setup = onboarding::needed(&s.core.disk).then(|| open(s)).flatten()?;
    setup.intro = onboarding::take_intro(&s.core.disk);
    setup.glided = setup.intro;
    if setup.intro {
        std::thread::spawn(glide::warm);
    }
    Some(setup)
}

fn here<D: Platform>(s: &Shell<D>, setup: &Setup) -> bool {
    s.setup_target() == Some((setup.flow.profile, setup.flow.space))
}

/// Leaving setup keeps it pending: it shows again where the start page would. It leaves the
/// screen with the space it was opened in.
pub(crate) fn follow<D: Platform>(session: &mut Session<D>) -> Option<Value> {
    let (shell, field, front) = (&session.shell, session.field.is_some(), session.front.screen.as_str());
    let setup = session.setup.as_mut()?;
    let showing = front == "setup";
    let wanted = here(shell, setup) && (showing || setup.fresh || (front == "page" && !field && shell.active_url().is_empty()));
    if wanted == showing || setup.told {
        return None;
    }
    (setup.told, setup.fresh) = (true, false);
    Some(show(if wanted { "setup" } else { "page" }))
}

/// The shell said what is in front.
pub(crate) fn seen(setup: &mut Setup) {
    setup.told = false;
}

/// Whether there is a setup to show in this space, which a command or a settings row may only have asked to see.
pub(crate) fn ready<D: Platform>(session: &mut Session<D>) -> bool {
    if !session.setup.as_ref().is_some_and(|setup| here(&session.shell, setup)) {
        let Some(setup) = open(&session.shell) else { return false };
        session.setup = Some(Setup { fresh: false, ..setup });
    }
    true
}

fn text<'a>(call: &'a Value, name: &str) -> &'a str {
    call[name].as_str().unwrap_or_default()
}

fn index(call: &Value) -> usize {
    call["ix"].as_u64().and_then(|ix| usize::try_from(ix).ok()).unwrap_or(usize::MAX)
}

pub(crate) fn level(call: &Value) -> Option<ShieldLevel> {
    ShieldLevel::parse(text(call, "level")).filter(|_| text(call, "act") == "level")
}

fn tint(flow: &mut Flow, t: &Target<NoKeys>, change: impl FnOnce(&mut Tint)) -> Follow {
    flow.choose(t, |c| change(c.tint_mut()))
}

fn picked(flow: &mut Flow, t: &Target<NoKeys>, ix: usize) -> Follow {
    let (step, client) = (flow.step(), flow.client);
    flow.choose(t, |c| match step {
        Step::NewTab => c.start_page = NEW_TAB.get(ix).map_or(c.start_page, |choice| choice.0),
        Step::Design => c.glass = STYLES.get(ix).map_or(c.glass, |style| style.0),
        Step::Search if ix < ENGINES.len() => c.engine = ix,
        Step::Apps if ix < APPS.len() => c.toggle_app(ix),
        Step::Privacy if privacy::CHOICES.get(ix).is_some_and(|choice| choice.offered(client)) => c.privacy[ix] = !c.privacy[ix],
        Step::Habits if onboarding::habits(client).any(|(at, _)| at == ix) => c.habits[ix] = !c.habits[ix],
        Step::Frame => c.margin = Preset::ALL.get(ix).map_or(c.margin, |preset| preset.margin()),
        _ => {}
    })
}

fn acted(flow: &mut Flow, t: &Target<NoKeys>, call: &Value) -> Follow {
    let ix = index(call);
    match text(call, "act") {
        "next" => flow.next(t),
        "back" => {
            flow.back(t);
            Follow::default()
        }
        "skip" => flow.skip(t),
        "fresh" => flow.start_fresh(t),
        "detail" => {
            flow.every_detail(t);
            Follow::default()
        }
        "scene" => {
            Scene::ALL.get(ix).into_iter().for_each(|scene| flow.go(t, *scene));
            Follow::default()
        }
        "source" => Source::ALL.get(ix).filter(|s| s.here()).map(|source| flow.pick_source(t, *source)).unwrap_or_default(),
        "look" => Look::ALL.get(ix).map(|look| flow.choose(t, |c| c.pick_look(*look))).unwrap_or_default(),
        "tabs" => TABS.get(ix).map(|tabs| flow.choose(t, |c| c.tabs = *tabs)).unwrap_or_default(),
        "level" => level(call).map(|level| flow.choose(t, |c| c.shield = level)).unwrap_or_default(),
        "pick" => picked(flow, t, ix),
        "swatch" => ACCENTS.get(ix).map(|(_, colour)| flow.pick_swatch(t, *colour)).unwrap_or_default(),
        "colour" => {
            flow.edit_colour(ix);
            Follow::default()
        }
        "addColour" => flow.add_colour(t),
        "removeColour" => flow.remove_colour(t),
        "bar" => {
            let bar = match text(call, "bar") {
                "hue" => Bar::Hue,
                "shade" => Bar::Shade,
                "intensity" => Bar::Intensity,
                "thickness" => Bar::Thickness,
                _ => return Follow::default(),
            };
            flow.set_bar(t, bar, call["value"].as_f64().map_or_else(|| flow.bar(bar), |v| v as f32))
        }
        "angle" => ANGLES.get(ix).map(|(angle, _)| tint(flow, t, |tint| tint.angle = *angle)).unwrap_or_default(),
        "light" => tint(flow, t, |tint| tint.light = call["on"].as_bool().unwrap_or(false)),
        _ => Follow::default(),
    }
}

pub(crate) fn run<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    match text(call, "act") {
        "open" => {
            session.setup = open(&session.shell);
            return Out::of(crate::clock::Change::Data);
        }
        "close" => return close(session),
        "introDone" => {
            session.setup.iter_mut().for_each(|s| s.intro = false);
            return Out::of(crate::clock::Change::Screen);
        }
        "introAt" => return Out { result: intro_at(call), ..Out::default() },
        "preview" => {
            let side = |name: &str| call[name].as_f64().unwrap_or_default() as f32;
            let columns = call["columns"].as_i64().unwrap_or(70).clamp(1, 200) as i32;
            let prims = Look::ALL.get(index(call)).map(|look| lake::preview(*look, side("width"), side("height"), columns)).unwrap_or_default();
            return Out { result: prims.iter().filter_map(line).collect(), ..Out::default() };
        }
        _ => {}
    }
    let Some(setup) = session.setup.as_mut().filter(|setup| here(&session.shell, setup)) else { return Out::default() };
    let shell = &mut session.shell;
    let (profile, space) = (setup.flow.profile, setup.flow.space);
    setup.flow.choices.light = setup.flow.shown_look(session.look.scheme == Scheme::Light) == Look::Daylight;
    let follow = acted(&mut setup.flow, &Target { store: &shell.core.disk, keys: &NoKeys, profile, space, now: browser_core::now() }, call);
    shell.follow_setup(setup.flow.choices.tabs, &setup.flow.choices.apps, &follow, D::Device::brand_tile);
    if follow.privacy.contains(&privacy::BLOCK_DANGEROUS) {
        shell.sets_switched(shell.sets_change());
    }
    if let Some(level) = follow.shield {
        shell.set_default_level(level);
    }
    setup.error = follow.error;
    if follow.finished { ended(session) } else { Out::of(crate::clock::Change::Data) }
}

fn ended<D: Platform>(session: &mut Session<D>) -> Out {
    session.setup = None;
    let out = Out::of(crate::clock::Change::Data);
    if session.front.screen == "setup" { out.ask(show("page")) } else { out }
}

/// Close ends setup without a target too, as in a private space.
pub(crate) fn close<D: Platform>(session: &mut Session<D>) -> Out {
    match onboarding::finish(&session.shell.core.disk) {
        Ok(()) => ended(session),
        Err(e) => {
            session.setup.iter_mut().for_each(|s| s.error = Some(e.clone()));
            Out::of(crate::clock::Change::Screen)
        }
    }
}

fn line(prim: &Prim) -> Option<Value> {
    let Prim::Text { origin, text, size, color: c } = prim else { return None };
    Some(json!({ "x": origin.0, "y": origin.1, "text": text, "size": size, "color": color(*c) }))
}

fn moment(call: &Value) -> f32 {
    (call["seconds"].as_f64().unwrap_or(f64::MAX) as f32 / glide::DURATION.as_secs_f32()).clamp(0., 1.)
}

/// Where the glide's icon and words are at a moment; without one, where they land.
fn intro_at(call: &Value) -> Value {
    let side = |name: &str| call[name].as_f64().unwrap_or_default() as f32;
    let (w, h, t) = (side("width"), side("height"), moment(call));
    let words = |l: Label| json!({ "x": l.centre_x, "top": l.top, "size": l.size, "opacity": l.opacity });
    let (rect, opacity) = glide::icon(w, h, t);
    let (name, tagline) = (glide::name(w, h, t), glide::tagline(w, h, t));
    let button = tagline.top + tagline.size * 1.5 + BUTTON_ROOM * (name.size / glide::NAME_SIZE).max(0.6);
    json!({
        "icon": { "x": rect.x, "y": rect.y, "size": rect.w, "opacity": opacity },
        "name": words(name), "tagline": words(tagline), "button": button, "hint": glide::hint(t), "veil": glide::veil(t),
    })
}

/// The glide's shapes while it plays, for `Session::frame`.
pub(crate) fn intro_frame(setup: &Setup, light: bool, (w, h): (f32, f32), seconds: f32) -> Option<Vec<Prim>> {
    let t = (seconds / glide::DURATION.as_secs_f32()).clamp(0., 1.);
    setup.intro.then(|| glide::frame_in(&setup.flow.shown_look(light).glide_palette(), w, h, t))
}

fn does(act: &str, mut fields: Value) -> Value {
    (fields["do"], fields["act"]) = (json!("setup"), json!(act));
    fields
}

fn button(label: &str, act: &str) -> Value {
    json!({ "label": label, "call": does(act, json!({})) })
}

fn hex(rgb: u32) -> String {
    color(rgb << 8 | 0xff)
}

/// A logo: the site's own icon where Tarn has it, else the brand's glyph, else a letter, on `color`.
fn logo(icon: Value, brand: Option<&str>, (letter, rgb): (char, u32)) -> Value {
    json!({ "icon": icon, "brand": brand, "letter": letter.to_string(), "color": hex(rgb) })
}

fn row(label: &str, note: &str, chosen: bool, logo: Value, call: Value) -> Value {
    json!({ "label": label, "note": note, "chosen": chosen, "logo": logo, "call": call })
}

/// What small text of a look may lie on: its stage, bare or in the middle of a light, and a glass panel on each.
fn grounds(c: &LookColours) -> Vec<u32> {
    let lights = [(c.glow[0], c.lights[0]), (c.glow[1], c.lights[1]), (c.low_glow, c.lights[2]), (c.glow[0], c.lights[2])];
    let lit = lights.map(|(rgb, share)| rgb << 8 | (share * 255.) as u32);
    let bare = c.stage.into_iter().flat_map(|rgb| lit.into_iter().chain([0]).map(move |light| theme::over(light, rgb << 8 | 0xff)));
    bare.flat_map(|ground| [ground, theme::over(c.glass, ground)]).collect()
}

fn look_colors(look: Look) -> Value {
    let c = look.colours();
    let muted = theme::readable(c.muted, &grounds(&c), 4.5).unwrap_or(c.text << 8 | 0xff);
    json!({
        "stage": c.stage.map(hex), "glow": c.glow.map(hex), "lowGlow": hex(c.low_glow), "lights": c.lights, "vignette": color(c.vignette),
        "text": hex(c.text), "muted": color(muted), "line": color(c.line), "glass": color(c.glass), "button": c.button.map(hex), "dots": color(c.dots),
        "window": c.window.map(hex), "side": hex(c.side), "windowText": hex(c.window_text), "stars": look.stars(),
    })
}

fn sample(level: ShieldLevel) -> Value {
    let blocks = tour::SAMPLE_PAGE.iter().map(|block| match block {
        Block::Picture { height } => json!({ "kind": "picture", "height": height }),
        Block::Title(text) => json!({ "kind": "title", "text": text }),
        Block::Paragraph(text) => json!({ "kind": "text", "text": text }),
        Block::Blocked { marker, height } => json!({ "kind": "blocked", "text": marker, "height": height }),
    });
    let stopped = tour::sample_stopped(level);
    json!({
        "host": tour::SAMPLE_HOST, "blocks": blocks.collect::<Vec<_>>(), "picture": tour::SAMPLE_PICTURE.map(|(at, c)| json!({ "at": at, "color": hex(c) })),
        "stopped": stopped, "streaks": STREAKS.0 + STREAKS.1 * ShieldLevel::ALL.iter().position(|l| *l == level).unwrap_or(0), "label": tour::SAMPLE_LABEL, "spoken": format!("{stopped} {}", tour::SAMPLE_LABEL),
    })
}

fn side((base, _, labels): (&str, String, Vec<shield_card::Label>)) -> Value {
    let labels = labels.iter().map(|l| {
        json!({ "x": l.x, "y": l.y, "anchor": l.anchor, "size": l.size, "weight": l.weight, "color": l.fill, "opacity": l.opacity, "rotate": l.rotate, "text": l.text })
    });
    json!({ "color": base, "labels": labels.collect::<Vec<_>>() })
}

fn shield_card<D: Platform>(s: &Shell<D>) -> Value {
    let card = s.setup_target().and_then(|(profile, _)| {
        let name = engine::view_policy::title(&s.core.disk.profile(profile).ok()?.name);
        shield_card::read(&s.core.disk, profile, false, name, browser_core::now())
    });
    card.map_or(
        Value::Null,
        |card| json!({ "front": side(shield_card::front(&card, true)), "back": side(shield_card::back(&card)), "faces": card_faces(&card) }),
    )
}

fn tour_scene<D: Platform>(s: &Shell<D>, setup: &Setup, scene: Scene, look: Look) -> Value {
    let choices = &setup.flow.choices;
    let mut shown = json!({
        "id": format!("{scene:?}").to_ascii_lowercase(), "title": scene.heading(), "text": scene.body(), "colors": look_colors(look),
        "primary": button(scene.primary(), "next"), "secondary": null, "glided": setup.glided, "brand": tour::WORDMARK,
        "skip": scene.chrome().then(|| button(tour::SKIP, "skip")),
        "dots": scene.chrome().then(|| Scene::ALL.iter().enumerate().map(|(ix, s)| json!({
            "label": format!("{} of {}", ix + 1, Scene::ALL.len()), "chosen": *s == scene, "call": does("scene", json!({ "ix": ix })),
        })).collect::<Vec<_>>()),
    });
    match scene {
        Scene::Hello => {}
        Scene::Bring => {
            shown["secondary"] = button(tour::START_FRESH, "fresh");
            shown["sources"] = Source::ALL
                .iter()
                .enumerate()
                .filter(|(_, source)| **source != Source::Fresh && source.here())
                .map(|(ix, source)| {
                    let logo = logo(Value::Null, source.brand(), source.monogram());
                    row(source.label(), "", choices.source == Some(*source), logo, does("source", json!({ "ix": ix })))
                })
                .collect();
        }
        Scene::Look => {
            shown["looks"] = Look::ALL
                .iter()
                .enumerate()
                .map(|(ix, l)| json!({ "label": l.label(), "chosen": *l == look, "colors": look_colors(*l), "call": does("look", json!({ "ix": ix })) }))
                .collect();
            shown["tabs"] = setup.flow.offers_tabs().then(|| tabs(choices.tabs)).into();
        }
        Scene::Shield => {
            shown["levels"] = ShieldLevel::ALL
                .iter()
                .map(
                    |l| json!({ "label": onboarding::shield_label(*l), "chosen": *l == choices.shield, "call": does("level", json!({ "level": l.as_str() })) }),
                )
                .collect();
            shown["note"] = json!(onboarding::shield_note(choices.shield));
            shown["sample"] = sample(choices.shield);
        }
        Scene::Card => {
            shown["secondary"] = button(tour::EVERY_DETAIL, "detail");
            shown["note"] = json!(tour::card_hint(setup.flow.client));
            shown["card"] = shield_card(s);
        }
    }
    shown
}

fn tabs(chosen: TabPlacement) -> Vec<Value> {
    let tabs = TABS.iter().enumerate();
    tabs.map(|(ix, t)| json!({ "label": tour::tabs_label(*t), "chosen": *t == chosen, "call": does("tabs", json!({ "ix": ix })) })).collect()
}

fn slider(label: &str, bar: &str, value: f32, stops: Vec<u32>) -> Value {
    json!({ "label": label, "value": value, "step": SLIDER_STEP, "colors": stops.into_iter().map(hex).collect::<Vec<_>>(), "call": does("bar", json!({ "bar": bar })) })
}

fn colours(flow: &Flow, light: bool) -> Value {
    let tint = flow.choices.tint.as_ref();
    let shades = tint.map(|t| t.colours.clone()).unwrap_or_default();
    let editing = flow.editing();
    let (hue, shade) = flow.hue_shade();
    let shown = tint.cloned().unwrap_or_default();
    let light = tint.map_or(light, |t| t.light);
    let option = |label: &str, chosen: bool, call: Value| json!({ "label": label, "chosen": chosen, "call": call });
    let schemes = [("Dark", false), ("Light", true)].map(|(name, on)| option(name, light == on, does("light", json!({ "on": on }))));
    json!({
        "swatches": ACCENTS.iter().enumerate().map(|(ix, (name, c))| json!({
            "label": name, "color": hex(*c), "chosen": shades.get(editing) == Some(c), "call": does("swatch", json!({ "ix": ix })),
        })).collect::<Vec<_>>(),
        "title": (!shades.is_empty()).then(|| format!("Colour {} of {}", editing + 1, shades.len())),
        "colors": shades.iter().enumerate().map(|(ix, c)| json!({
            "label": format!("Colour {}", ix + 1), "color": hex(*c), "chosen": ix == editing, "call": does("colour", json!({ "ix": ix })),
        })).collect::<Vec<_>>(),
        "change": match shades.len() { 0 => Value::Null, 1 => button("Add Colour", "addColour"), _ => button("Remove", "removeColour") },
        "sliders": [
            slider("Colour", "hue", flow.bar(Bar::Hue), (0..13).map(|ix| onboarding::colour(ix as f32 * 30., shade)).collect()),
            slider("Shade", "shade", flow.bar(Bar::Shade), (0..5).map(|ix| onboarding::colour(hue, ix as f32 / 4.)).collect()),
            slider(&format!("Intensity · {} %", shown.intensity), "intensity", flow.bar(Bar::Intensity), vec![PALE, shades.first().copied().unwrap_or(GREY)]),
        ],
        "directions": { "label": "Direction", "options": ANGLES.iter().enumerate()
            .map(|(ix, (angle, arrow))| with(option(arrow, *angle == shown.angle, does("angle", json!({ "ix": ix }))), json!({ "spoken": DIRECTIONS[ix] }))).collect::<Vec<_>>() },
        "schemes": { "label": "Appearance", "options": schemes },
    })
}

fn pick(ix: usize) -> Value {
    does("pick", json!({ "ix": ix }))
}

fn group(title: &str, style: &str, rows: Vec<Value>) -> Value {
    json!({ "title": title, "style": style, "rows": rows })
}

fn plain(choices: &[(bool, &str, &str)], chosen: bool) -> Vec<Value> {
    choices.iter().enumerate().map(|(ix, (value, title, note))| row(title, note, *value == chosen, Value::Null, pick(ix))).collect()
}

fn groups<D: Platform>(s: &Shell<D>, flow: &Flow) -> Vec<Value> {
    let c = &flow.choices;
    match flow.step() {
        Step::NewTab => vec![group("", "choice", plain(&NEW_TAB, c.start_page))],
        Step::Design => vec![group("", "choice", plain(&STYLES, c.glass))],
        Step::Search => {
            let engines = ENGINES.iter().enumerate().map(|(ix, engine)| {
                let logo = logo(icon(s, engine.site()), onboarding::engine_brand(ix), onboarding::engine_mark(ix));
                row(engine.name, "", ix == c.engine, logo, pick(ix))
            });
            vec![group("", "choice", engines.collect())]
        }
        Step::Privacy => Group::ALL
            .into_iter()
            .map(|g| {
                let rows = privacy::choices(flow.client, g).map(|(ix, choice)| row(choice.name, choice.note, c.privacy[ix], Value::Null, pick(ix)));
                group(g.title(), "switch", rows.collect())
            })
            .filter(|group| group["rows"].as_array().is_some_and(|rows| !rows.is_empty()))
            .collect(),
        Step::Apps => {
            let apps = APPS.iter().enumerate().map(|(ix, (name, ..))| row(name, "", c.apps.contains(&ix), app(s, ix), pick(ix)));
            vec![group("", "tile", apps.collect())]
        }
        Step::Habits => {
            let rows = onboarding::habits(flow.client).map(|(ix, habit)| row(habit.title, habit.note, c.habits[ix], Value::Null, pick(ix)));
            vec![group("", "switch", rows.collect())]
        }
        Step::Frame => {
            let presets = Preset::ALL.into_iter().enumerate();
            let rows = presets.map(|(ix, preset)| row(preset.label(), preset.note(), Preset::of(c.margin) == preset, Value::Null, pick(ix)));
            vec![group("", "choice", rows.collect())]
        }
        Step::Ready => {
            let lines = c.summary(&flow.steps, |choice| choice.offered(flow.client)).into_iter().map(|line| {
                let (what, value) = line.split_once(": ").unwrap_or((&line, ""));
                row(what, value, false, Value::Null, Value::Null)
            });
            vec![group("", "summary", lines.collect())]
        }
        _ => Vec::new(),
    }
}

fn app<D: Platform>(s: &Shell<D>, ix: usize) -> Value {
    let (name, url, rgb) = APPS[ix];
    logo(icon(s, url), onboarding::app_brand(ix), (name.chars().next().unwrap_or('?'), rgb))
}

fn pins<D: Platform>(s: &Shell<D>, flow: &Flow) -> Vec<Value> {
    let picked: Vec<usize> = flow.choices.apps.iter().copied().filter(|ix| *ix < APPS.len()).collect();
    if picked.is_empty() { &PINS[..] } else { &picked }.iter().map(|ix| app(s, *ix)).collect()
}

/// What a step's preview draws: a small window with the choices so far, the search field, a new
/// tab, what is on and off, or the Shield card.
fn stage<D: Platform>(s: &Shell<D>, flow: &Flow) -> Value {
    let c = &flow.choices;
    let checks = |rows: Vec<(&str, bool)>| json!({ "kind": "checks", "title": flow.step().title(), "rows": rows.into_iter().map(|(label, on)| json!({ "label": label, "on": on })).collect::<Vec<_>>() });
    match flow.step() {
        Step::Search => {
            let (ix, engine) = ENGINES.get(c.engine).map_or((0, &ENGINES[0]), |engine| (c.engine, engine));
            let logo = logo(icon(s, engine.site()), onboarding::engine_brand(ix), onboarding::engine_mark(ix));
            json!({ "kind": "search", "text": format!("Search with {}", engine.name), "logo": logo })
        }
        Step::NewTab if c.start_page => json!({ "kind": "start", "pins": pins(s, flow) }),
        Step::NewTab => json!({ "kind": "field", "text": "Search or enter an address" }),
        Step::Habits => checks(onboarding::habits(flow.client).map(|(ix, habit)| (habit.title, c.habits[ix])).collect()),
        Step::Privacy => {
            let rows = Group::ALL.into_iter().flat_map(|g| privacy::choices(flow.client, g));
            checks(rows.map(|(ix, choice)| (choice.name, c.privacy[ix])).collect())
        }
        Step::Ready => json!({ "kind": "card", "title": "Ready when you are" }),
        step => {
            let (active, host) = if step == Step::Apps { (0, "mail.google.com") } else { (1, "docs.google.com") };
            json!({
                "kind": "window", "pins": pins(s, flow), "active": active, "host": host,
                "tabs": SAMPLE_TABS.map(|(name, ix)| json!({ "label": name, "logo": app(s, ix) })),
                "top": c.tabs == TabPlacement::Top, "margin": c.margin, "radius": window_frame::page_radius(c.margin, f32::MAX),
            })
        }
    }
}

fn preview(flow: &Flow) -> String {
    let c = &flow.choices;
    match flow.step() {
        Step::NewTab => onboarding::new_tab_label(c.start_page).to_owned(),
        Step::Search => "Nothing is sent until you search".to_owned(),
        Step::Design => style_name(c.glass).to_owned(),
        Step::Apps if c.apps.is_empty() => "Pick apps to pin".to_owned(),
        Step::Apps => format!("{} pinned · asleep until you open them", c.apps.len()),
        Step::Colour => c.tint.as_ref().map_or("Theme colours", |_| YOUR_COLOURS_NAME).to_owned(),
        Step::Habits => {
            let habits: Vec<bool> = onboarding::habits(flow.client).map(|(ix, _)| c.habits[ix]).collect();
            format!("{} of {} on", habits.iter().filter(|on| **on).count(), habits.len())
        }
        Step::Frame => format!("{} · {} pt", Preset::of(c.margin).label(), c.margin),
        Step::Ready => "Ready when you are".to_owned(),
        _ => String::new(),
    }
}

fn detail<D: Platform>(session: &Session<D>, flow: &Flow, light: bool) -> Value {
    let (s, t) = (&session.shell, &session.look.tokens);
    let (step, count) = (flow.step(), flow.steps.len());
    let primary = match step {
        Step::Apps => onboarding::pin_label(flow.choices.apps.len()),
        _ if flow.last() => "Start Browsing".to_owned(),
        _ => "Continue".to_owned(),
    };
    let margin = flow.choices.margin;
    let thickness = (step == Step::Frame && margin > 0).then(|| {
        let notch = f32::from(window_frame::STEPS[1] - window_frame::STEPS[0]) / f32::from(window_frame::MAX);
        with(
            slider(&format!("Thickness · {margin} pt"), "thickness", flow.bar(Bar::Thickness), Vec::new()),
            json!({ "step": notch, "colors": [color(t.control), color(t.accent)] }),
        )
    });
    let next = flow.steps.get(flow.at + 1).map(|next| json!({ "label": "Up next", "title": next.title(), "note": settings_layout::in_sections(next.note()) }));
    json!({
        "stage": stage(s, flow), "next": next, "thickness": thickness,
        "id": format!("{step:?}").to_ascii_lowercase(), "title": step.title(), "note": settings_layout::in_sections(step.note()), "at": flow.at, "count": count,
        "progress": format!("Step {} of {count}", flow.at + 1), "groups": groups(s, flow), "colour": (step == Step::Colour).then(|| colours(flow, light)),
        "preview": preview(flow), "card": if step == Step::Ready { shield_card(s) } else { Value::Null },
        "primary": button(&primary, "next"), "back": button("Back", "back"), "skip": (!flow.last()).then(|| button("Skip", "skip")),
    })
}

pub(crate) fn part<D: Platform>(session: &Session<D>, setup: &Setup) -> Option<Value> {
    let s = &session.shell;
    if !here(s, setup) {
        return None;
    }
    let look = setup.flow.shown_look(session.look.scheme == Scheme::Light);
    let intro = setup.intro.then(|| {
        let palette = look.glide_palette();
        json!({
            "seconds": glide::DURATION.as_secs_f32(), "name": glide::NAME, "tagline": glide::TAGLINE, "spoken": format!("{}. {}", glide::NAME, glide::TAGLINE), "hint": "Tap to skip", "label": "Skip Intro",
            "nameColor": color(palette.name), "taglineColor": color(palette.tagline), "hintColor": color(palette.hint), "done": does("introDone", json!({})),
        })
    });
    let scene = setup.flow.scene();
    Some(json!({
        "intro": intro, "error": setup.error, "close": button("Close Setup", "close"),
        "scene": scene.map(|scene| tour_scene(s, setup, scene, look)),
        "step": scene.is_none().then(|| detail(session, &setup.flow, look == Look::Daylight)),
    }))
}

#[cfg(test)]
mod tests {
    use browser_core::theme::{contrast, over};

    use super::*;

    #[test]
    fn small_text_reads_wherever_the_lights_of_its_stage_fall() {
        for look in Look::ALL {
            let (c, shown) = (look.colours(), look_colors(look));
            let ink = u32::from_str_radix(&shown["muted"].as_str().unwrap()[1..], 16).unwrap();
            let lights = [(c.glow[0], c.lights[0]), (c.glow[1], c.lights[1]), (c.low_glow, c.lights[2]), (c.glow[0], c.lights[2])];
            for stage in c.stage.map(|rgb| rgb << 8 | 0xff) {
                for ground in lights.map(|(rgb, share)| over(rgb << 8 | (share * 255.) as u32, stage)).into_iter().chain([stage]) {
                    for ground in [ground, over(c.glass, ground)] {
                        assert!(contrast(ink, ground) >= 4.5, "{look:?}: {ink:08x} on {ground:08x}");
                    }
                }
            }
        }
    }
}

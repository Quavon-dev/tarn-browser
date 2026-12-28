// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What setup does: the shared flow decides and writes, this shell applies what it keeps itself.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use browser_core::layout::TabPlacement;
use browser_core::onboarding::import_step::brought;
use browser_core::onboarding::tour::{self, ArrowKey, Bring, Look, Proceed, Scene, TourFocus, arrow_key};
use browser_core::onboarding::{self, APPS, Client, Flow, Follow, Source, TabKeys, Target, privacy};
use browser_core::shortcuts::CtrlTab;
use browser_core::tabs::TabKey;
use browser_core::{frame, prefs, settings};
use import::Browser;
use rune::{Key, KeyEvent, Mods, Pixels, Tx};
use shield::ShieldLevel;
use store::{Id, Store};

use super::scenes::{Tour, quart};
use crate::keys::Bindings;
use crate::menus::more;
use crate::settings::shield_image::raster;
use crate::state::{Layout, State, Theme};

const MARK: &str = include_str!("../../../../crates/ui/brand/mark.svg");
const NO_SPACE: &str = "Setup opens in a space of a normal profile.";
/// Seconds after the last scene shows at which its card turns over, and back.
const TURNS: (f32, f32) = (2.6, 5.6);
/// How long the count of what was stopped takes to its new value, and when it starts on a new scene.
const COUNT: f32 = 1.1;
const COUNT_WAITS: Duration = Duration::from_millis(900);
/// How long a detail step moves after it opened or a choice changed, in seconds.
const STEP_MOVES: f32 = 0.8;
const FRAME: Duration = Duration::from_millis(16);

/// This shell's own shortcuts, as setup reads and changes them.
pub struct Keys(RefCell<Bindings>);

impl TabKeys for Keys {
    fn mode(&self, _: &Store) -> CtrlTab {
        self.0.borrow().ctrl_tab()
    }
    fn set_mode(&self, _: &Store, mode: CtrlTab) -> Result<(), String> {
        self.0.borrow_mut().set_ctrl_tab(mode)
    }
}

/// What a step found of the choices this shell keeps itself, which Skip puts back.
#[derive(Clone, Copy)]
struct Before {
    theme: Theme,
    frame: Option<u8>,
}

/// The icon of an app on this device, as stored and as drawn.
pub struct Installed {
    png: Vec<u8>,
    pub pixels: Pixels,
}

/// The browsers to come from; Brave and Edge, one source, stand apart.
pub type Origin = (Source, Option<Browser>);
pub(super) const FROM: [Origin; 8] = [
    (Source::Arc, None),
    (Source::Dia, None),
    (Source::Chrome, None),
    (Source::Safari, None),
    (Source::Firefox, None),
    (Source::Zen, None),
    (Source::BraveOrEdge, Some(Browser::Brave)),
    (Source::BraveOrEdge, Some(Browser::Edge)),
];

/// The icons of the browsers in `FROM` and then of the apps in `APPS`, read from this device only.
fn installed() -> Vec<Option<Installed>> {
    let icon = |bundles: &[&str]| -> Option<Installed> {
        let png = crate::native::app_icon_png(bundles, 128)?;
        let (w, h, rgba) = rune::image::png_rgba_bytes(&png)?;
        Some(Installed { png, pixels: Pixels::from_rgba(w, h, rgba) })
    };
    let browsers = FROM.into_iter().map(|(source, only)| only.map_or(source.mac_bundles().to_vec(), |browser| vec![browser.mac_bundle()]));
    browsers.chain((0..APPS.len()).map(|ix| onboarding::app_icons(ix).0.to_vec())).map(|bundles| icon(&bundles)).collect()
}

/// The mark of `APPS[ix]`, white on a tile of its colour.
fn brand_png(ix: usize) -> Option<Vec<u8>> {
    let tile = onboarding::app_brand_tile(ix, crate::icons::brand_svg(onboarding::app_brand(ix)?)?)?;
    let (w, h, rgba) = rune::svg_rgba_with_options(tile.as_bytes(), &rune::SvgRasterOptions::new(64)).ok()?;
    rune::encode_png_rgba8(w, h, &rgba).ok()
}

/// Tarn's mark, which the first scene shows, and then what `installed` found.
enum Drawn {
    Mark(Option<Pixels>),
    Icons(Vec<Option<Installed>>),
}

pub struct Setup {
    pub flow: Flow,
    /// Why the last choice was not kept or the import did not start.
    pub error: Option<String>,
    /// What an import brought over, one count for each kind listed.
    counts: Option<(Vec<usize>, Instant)>,
    pub mark: Option<Pixels>,
    icons: Vec<Option<Installed>>,
    drawing: Option<Receiver<Drawn>>,
    /// The scenes' own movement.
    pub(super) tour: Tour,
    /// The room the steps have, once laid out.
    pub(super) room: Option<(f32, f32)>,
    /// Set as setup opens: what had the keyboard is behind it now.
    opened: bool,
    /// When a choice last changed.
    pub(super) chosen: Instant,
    /// When the window was clear of the intro.
    pub(super) clear: Instant,
    /// When the scene or step came up, and what the sample page's count left from.
    pub(super) since: Instant,
    counted: (u32, Instant),
    /// The profile whose question was put, which the next Continue does not put again.
    asked: Option<std::path::PathBuf>,
    /// The tab that gave way to setup.
    resume: Option<TabKey>,
    before: Before,
    /// How the card was turned last by itself; none once it has done so or the user turned it.
    turned: Option<bool>,
}

#[cfg(test)]
impl Setup {
    pub fn come_to_rest(&mut self) {
        let long_ago = Instant::now() - Duration::from_secs(60);
        (self.since, self.clear, self.chosen) = (long_ago, long_ago, long_ago);
    }
}

pub(super) fn placement(layout: Layout) -> TabPlacement {
    match layout {
        Layout::Sidebar => TabPlacement::Side,
        Layout::TopTabs => TabPlacement::Top,
        Layout::Gestures => TabPlacement::Gestures,
    }
}

fn layout(tabs: TabPlacement) -> Layout {
    match tabs {
        TabPlacement::Side => Layout::Sidebar,
        TabPlacement::Top => Layout::TopTabs,
        TabPlacement::Gestures => Layout::Gestures,
    }
}

/// Tab stays on setup.
pub fn setup_tab(_: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Tab || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    if ev.mods.shift {
        tx.focus_previous_in("setup", true);
    } else {
        tx.focus_next_in("setup", true);
    }
    true
}

/// Return after a click goes on; a control reached by key keeps its own.
pub fn stage_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if setup_tab(s, ev, tx) {
        return true;
    }
    if ev.key != Key::Enter || ev.mods != Mods::default() || tx.focus_visible() || s.intro.is_some() {
        return false;
    }
    if !tx.key_repeat() {
        s.setup_primary(tx);
    }
    true
}

impl Setup {
    /// The number the Shield scene shows of what is stopped at `level`.
    pub fn count(&self, level: ShieldLevel, still: bool) -> u32 {
        let (from, to) = (self.counted.0 as f32, tour::sample_stopped(level) as f32);
        let t = if still { 1.0 } else { self.counted.1.elapsed().as_secs_f32() / COUNT };
        (from + (to - from) * quart(t)).round() as u32
    }

    /// How many of the `ix`th kind an import brought over, counted up over `length` seconds; none
    /// before one ended.
    pub fn count_brought(&self, ix: usize, length: f32, still: bool) -> Option<u64> {
        let (counts, at) = self.counts.as_ref()?;
        let t = if still { 1.0 } else { at.elapsed().as_secs_f32() / length };
        Some((counts.get(ix).copied().unwrap_or(0) as f64 * f64::from(quart(t))).round() as u64)
    }

    pub fn browser_icon(&self, from: Origin) -> Option<&Pixels> {
        let at = FROM.iter().position(|f| *f == from)?;
        self.icons.get(at)?.as_ref().map(|i| &i.pixels)
    }

    fn app_icon(&self, ix: usize) -> Option<&Installed> {
        self.icons.get(FROM.len() + ix)?.as_ref()
    }

    fn place(&self) -> (Option<Scene>, usize) {
        (self.flow.scene(), self.flow.at)
    }
}

impl State {
    /// The profile and space setup can write to: never a private one or an agent's.
    fn setup_space(&self) -> Option<(Id, Id)> {
        let space = self.model.current_space().filter(|s| !s.private && self.model.agent_profile.is_none())?;
        Some((space.space.profile_id, space.space.id))
    }

    /// Setup while it shows: on the start page of the space it opened in. Elsewhere it waits.
    pub fn setup_shown(&self) -> Option<&Setup> {
        self.setup.as_ref().filter(|s| self.on_start_page() && self.setup_space() == Some((s.flow.profile, s.flow.space)))
    }

    /// Starts setup when this install has not been through it. A tab a link opened stays in front;
    /// setup waits on the start page.
    pub fn offer_setup(&mut self) {
        if onboarding::needed(&self.core.disk) {
            self.open_setup(None);
            self.play_intro();
        }
    }

    pub fn begin_setup(&mut self) {
        if self.setup_space().is_none() {
            return self.show_toast(NO_SPACE);
        }
        let resume = self.model.active.or(self.setup.as_ref().and_then(|s| s.resume));
        self.close_overlays();
        self.close_shelf();
        self.model.active = None;
        self.sync();
        self.focus_start();
        self.start.focused = false;
        self.open_setup(resume);
    }

    fn open_setup(&mut self, resume: Option<TabKey>) {
        let Some((profile, space)) = self.setup_space() else { return };
        self.drop_level_question();
        self.show_own_choices();
        self.library.import.find();
        let core = self.core.clone();
        let keys = Keys(RefCell::new(self.bindings.clone()));
        let t = Target { store: &core.disk, keys: &keys, profile, space, now: browser_core::now() };
        let begun = onboarding::begin(&core.disk);
        let flow = Flow::new(&t, Client::Desktop, self.library.import.sources.clone(), browser_core::import::available());
        let (send, answer) = channel();
        let wake = self.engine.waker.clone();
        std::thread::spawn(move || {
            let mark = raster(MARK, 3).map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba));
            let hand = |drawn: Drawn| {
                if send.send(drawn).is_ok()
                    && let Some(wake) = &wake
                {
                    wake();
                }
            };
            hand(Drawn::Mark(mark));
            hand(Drawn::Icons(installed()));
        });
        let now = Instant::now();
        self.setup = Some(Setup {
            flow,
            error: begun.err(),
            counts: None,
            mark: None,
            icons: Vec::new(),
            drawing: Some(answer),
            tour: Tour::new(),
            room: None,
            opened: true,
            chosen: now,
            clear: now,
            since: now,
            counted: (0, now),
            asked: None,
            resume,
            before: self.own_choices(),
            turned: None,
        });
    }

    fn own_choices(&self) -> Before {
        Before { theme: self.theme, frame: frame::chosen(&self.core.disk) }
    }

    /// Hands the shared settings the choices this shell keeps in its own, so setup starts from them.
    fn show_own_choices(&self) {
        let disk = &self.core.disk;
        let tabs = placement(self.layout);
        if TabPlacement::load(disk) != tabs {
            tabs.save(disk).ok();
        }
        let start = self.new_tab_shows_start();
        if prefs::NEW_TAB_START_PAGE.on(disk) != start {
            prefs::NEW_TAB_START_PAGE.set(disk, start);
        }
        if settings::suggestions(disk) != self.prefs.suggestions {
            disk.set_setting(settings::SUGGESTIONS, if self.prefs.suggestions { "on" } else { "off" }).ok();
        }
    }

    /// Runs `act` on the flow of the setup that shows, then does what it asks of the shell.
    pub fn setup_act(&mut self, act: impl FnOnce(&mut Flow, &Target<Keys>) -> Follow) {
        let Some((profile, space)) = self.setup_shown().map(|s| (s.flow.profile, s.flow.space)) else { return };
        let Some(mut setup) = self.setup.take() else { return };
        self.drop_level_question();
        let core = self.core.clone();
        let keys = Keys(RefCell::new(self.bindings.clone()));
        let (place, before) = (setup.place(), setup.flow.choices.clone());
        let follow = act(&mut setup.flow, &Target { store: &core.disk, keys: &keys, profile, space, now: browser_core::now() });
        setup.error = follow.error;
        let moved = setup.place() != place;
        if moved {
            let now = Instant::now();
            (setup.since, setup.counted, setup.turned) = (now, (0, now + COUNT_WAITS), Some(false));
            setup.tour.arrive(setup.flow.scene(), self.shield(), self.engine.waker.clone());
        }
        let choices = setup.flow.choices.clone();
        if choices != before {
            setup.chosen = Instant::now();
        }
        let tinted = place.0.is_none() && choices.tint != before.tint;
        self.setup = Some(setup);
        if follow.tabs {
            self.set_layout(layout(choices.tabs));
        }
        if follow.keys {
            self.bindings = keys.0.into_inner();
            self.keys_version += 1;
        }
        for switch in follow.privacy {
            self.follow_privacy(switch);
        }
        if follow.prefs {
            self.set_tab_looks([]);
            self.archive_unused();
        }
        if choices.engine != before.engine {
            self.each_window(|s| s.sync_page_menus());
        }
        if follow.space {
            self.seed_pin_icons();
            self.reread_space();
        }
        if follow.theme {
            if let Some(tint) = choices.tint.as_ref().filter(|_| tinted) {
                self.theme = match self.theme {
                    Theme::System => Theme::System,
                    _ if tint.light => Theme::Light,
                    _ => Theme::Dark,
                };
            }
            self.theme_changed();
        }
        if let Some(level) = follow.shield {
            self.choose_shield(level);
        }
        if moved {
            let before = self.own_choices();
            if let Some(setup) = &mut self.setup {
                setup.before = before;
            }
        }
        if follow.finished {
            self.end_setup();
        }
    }

    /// Applies a privacy switch setup wrote as Settings does.
    fn follow_privacy(&mut self, switch: prefs::Switch) {
        let on = switch.on(&self.core.disk);
        match switch {
            privacy::FILTER_UPDATES => self.set_filter_updates(on),
            privacy::UPDATE_CHECKS => self.check_automatically(on),
            privacy::BLOCK_DANGEROUS => self.set_blocking(switch, on),
            prefs::PAGE_PREVIEWS => self.set_tab_look(switch, on),
            _ if switch.key == settings::SUGGESTIONS => self.prefs.suggestions = on,
            _ => self.set_switch(switch, on),
        }
    }

    pub fn setup_choose(&mut self, change: impl FnOnce(&mut onboarding::Choices)) {
        self.setup_act(|flow, t| flow.choose(t, change));
    }

    fn setup_failed(&self) -> bool {
        self.setup.as_ref().is_some_and(|s| s.error.is_some())
    }

    pub fn setup_look(&mut self, look: Look) {
        // One picked before the user's own theme came in front is no change to setup, so it is written here.
        let own = self.own_theme().is_some();
        self.setup_choose(|c| c.pick_look(look));
        if own && !self.setup_failed() {
            let written = look.write(&self.core.disk, browser_core::now());
            if let Some(setup) = &mut self.setup {
                setup.error = written.err();
            }
            self.theme_changed();
        }
        if !self.setup_failed() {
            self.theme = if look == Look::Daylight { Theme::Light } else { Theme::Dark };
        }
    }

    pub fn setup_layout(&mut self, layout: Layout) {
        self.setup_choose(|c| c.tabs = placement(layout));
    }

    /// The look shown, none under Match system or a theme of the user's.
    pub fn setup_look_shown(&self) -> Option<Look> {
        let picked = self.setup.as_ref()?.flow.choices.look.filter(|_| self.own_theme().is_none());
        match self.theme {
            Theme::System => None,
            Theme::Dark => picked.filter(|l| *l != Look::Daylight),
            Theme::Light => picked.filter(|l| *l == Look::Daylight),
        }
    }

    /// The look the scenes are drawn in.
    pub fn setup_stage_look(&self) -> Look {
        self.setup_look_shown().unwrap_or(if self.drawn_dark.get() { Look::Night } else { Look::Daylight })
    }

    pub fn setup_source(&mut self, (source, only): Origin) {
        self.setup_act(|flow, t| flow.pick_browser(t, source, only));
        self.keep_own_frame();
        self.forget_import();
    }

    pub fn setup_fresh(&mut self) {
        self.setup_act(|flow, t| flow.start_fresh(t));
        self.keep_own_frame();
        self.forget_import();
    }

    /// The frame Tarn comes with is this design's own, not one of the thicknesses to pick.
    fn keep_own_frame(&mut self) {
        if frame::chosen(&self.core.disk) == Some(frame::DEFAULT) {
            self.save_look(|disk| frame::choose(disk, None));
        }
    }

    fn forget_import(&mut self) {
        if let Some(setup) = self.setup.as_mut().filter(|s| s.flow.bring() == Bring::Unasked) {
            (setup.counts, setup.asked) = (None, None);
        }
    }

    pub fn setup_level(&mut self, level: ShieldLevel) {
        let shown = self.shield();
        let still = self.still();
        if let Some(setup) = &mut self.setup {
            setup.counted = (setup.count(shown, still), Instant::now());
            setup.tour.more_streaks(level);
        }
        self.setup_act(|flow, t| {
            flow.sync_shield(t);
            flow.choose(t, |c| c.shield = level)
        });
    }

    pub fn setup_go(&mut self, scene: Scene) {
        self.setup_act(|flow, t| {
            flow.go(t, scene);
            Follow::default()
        });
    }

    pub fn setup_back(&mut self) {
        self.setup_act(|flow, t| {
            flow.back(t);
            Follow::default()
        });
    }

    pub fn setup_details(&mut self) {
        self.setup_act(|flow, t| {
            flow.every_detail(t);
            Follow::default()
        });
    }

    /// Whether setup asks about `choice`: update checks only where Tarn updates itself.
    pub fn setup_offers(&self, choice: &privacy::Choice) -> bool {
        choice.switch != privacy::UPDATE_CHECKS || self.updates.available()
    }

    /// Ends setup and keeps what was chosen.
    pub fn setup_close(&mut self) {
        self.setup_act(|flow, t| flow.close(t));
    }

    /// The icon of `APPS[ix]`: the installed app's, else the one the profile has of its site.
    pub fn setup_app_icon(&self, ix: usize) -> Option<&Pixels> {
        let installed = self.setup.as_ref()?.app_icon(ix).map(|i| &i.pixels);
        installed.or_else(|| self.host_icon(url::Url::parse(APPS[ix].1).ok()?.host_str()?))
    }

    /// Pinned apps show an icon before their first visit. Nothing is fetched; the site's own
    /// takes its place when the tab first loads.
    fn seed_pin_icons(&mut self) {
        let Some(setup) = &self.setup else { return };
        let profile = setup.flow.profile;
        if !self.core.keeps_records(false, profile) {
            return;
        }
        for &ix in &setup.flow.choices.apps {
            let host = url::Url::parse(APPS[ix].1).ok().and_then(|u| u.host_str().map(str::to_owned));
            let png = setup.app_icon(ix).map(|icon| icon.png.clone()).or_else(|| brand_png(ix));
            if let (Some(host), Some(png)) = (host, png) {
                self.core.disk.seed_favicon(profile, &host, &png).ok();
            }
        }
        self.icons.retain(|(p, _), _| *p != (false, profile));
        self.icons_loaded.retain(|p| *p != (false, profile));
    }

    /// The frame around the page; none is this design's own.
    pub fn setup_frame(&mut self, preset: Option<frame::Preset>) {
        self.setup_choose(|c| c.margin = preset.map_or(frame::DEFAULT, frame::Preset::margin));
        let margin = preset.map(frame::Preset::margin);
        if !self.setup_failed() && frame::chosen(&self.core.disk) != margin {
            self.save_look(|disk| frame::choose(disk, margin));
        }
    }

    /// Continue: on the scene that imports it asks first, then moves on.
    pub fn setup_primary(&mut self, tx: &mut Tx) {
        let Some(setup) = self.setup_shown() else { return };
        match setup.flow.proceed() {
            Proceed::Wait => {}
            Proceed::Ask(source) if setup.asked.as_ref() != Some(&source.dir) => self.setup_import(&source, tx),
            Proceed::Ask(_) | Proceed::Next => self.setup_act(|flow, t| flow.next(t)),
        }
    }

    fn setup_import(&mut self, source: &import::Source, tx: &mut Tx) {
        let refused = if self.library.import.running().is_some() {
            Some("An import is already running.")
        } else {
            self.import_refused().map(|_| "Switch to a space of a normal profile to import into it.")
        };
        let at = self.library.import.sources.iter().position(|s| s.dir == source.dir);
        if let Some(setup) = &mut self.setup {
            setup.error = refused.map(str::to_owned);
            if refused.is_none() {
                setup.asked = Some(source.dir.clone());
            }
        }
        if let Some(at) = at.filter(|_| refused.is_none()) {
            more::import(self, at, "setup-next".into(), tx);
        }
    }

    /// The question setup put was answered with an import, which now runs.
    pub fn setup_imports(&mut self) {
        if let Some(setup) = self.setup.as_mut().filter(|s| s.asked.is_some() && s.flow.scene() == Some(Scene::Bring)) {
            setup.error = None;
            setup.flow.set_bring(Bring::Running);
        }
    }

    /// The import setup waits for ended; `report` is none where the profile took nothing.
    pub fn setup_imported(&mut self, report: Option<&browser_core::import::Report>) {
        let Some(setup) = self.setup.as_mut().filter(|s| s.flow.bring() == Bring::Running) else { return };
        setup.flow.import_ended(report.is_some());
        match report {
            Some(report) => setup.counts = Some((brought(&setup.flow.bring_kinds(), report), Instant::now())),
            None => {
                setup.asked = None;
                setup.error = Some("Nothing was imported: this profile can no longer take imported data.".into());
            }
        }
    }

    /// Skip puts the step back as it was, with what this shell keeps itself.
    pub fn setup_skip(&mut self) {
        let Some(before) = self.setup_shown().map(|s| s.before) else { return };
        self.setup_act(|flow, t| flow.skip(t));
        if self.setup_failed() {
            return;
        }
        self.theme = before.theme;
        if frame::chosen(&self.core.disk) != before.frame {
            self.save_look(|disk| frame::choose(disk, before.frame));
        }
        let now = self.own_choices();
        if let Some(setup) = &mut self.setup {
            setup.before = now;
        }
    }

    fn end_setup(&mut self) {
        let resume = self.setup.take().and_then(|s| s.resume).filter(|key| self.model.tab(*key).is_some());
        match resume {
            Some(key) => self.select_key(key),
            None => self.focus_start(),
        }
    }

    /// A tab picked while setup waits is where the user went: the end of setup leaves it at that.
    pub fn forget_setup_resume(&mut self) {
        if let Some(setup) = &mut self.setup {
            setup.resume = None;
            self.drop_level_question();
        }
    }

    /// A key while setup shows and none of its controls has the keyboard, which keep their own.
    pub fn setup_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let covered = self.library.shelf.is_some() || self.top_overlay().is_some() || self.bar.rename.is_some();
        let Some(setup) = self.setup_shown().filter(|_| !covered) else { return false };
        let scene = setup.flow.scene();
        let plain = ev.mods == Mods::default();
        if setup_tab(self, ev, tx) {
            return true;
        }
        if ev.key == Key::Escape && plain {
            if self.drop_level_question() {
                return true;
            }
            if scene.is_some() {
                self.setup_skip();
            } else {
                self.setup_close();
            }
            return true;
        }
        if ev.key == Key::Left && ev.mods == (Mods { alt: true, ..Mods::default() }) {
            self.setup_back();
            return true;
        }
        if !plain || tx.focused().is_some() {
            return false;
        }
        if ev.key == Key::Enter {
            if !tx.key_repeat() {
                self.setup_primary(tx);
            }
            return true;
        }
        let name = match ev.key {
            Key::Left => "left",
            Key::Right => "right",
            _ => return false,
        };
        let look = self.setup_stage_look();
        match scene.and_then(|scene| arrow_key(name, scene, TourFocus::Nothing, look as usize)) {
            Some(ArrowKey::Look(to)) => self.setup_look(Look::ALL[to]),
            Some(ArrowKey::Back) => self.setup_back(),
            None => return false,
        }
        true
    }

    /// Setup's own movement: the pictures arrive, the scenes move, the card turns over once.
    pub fn poll_setup(&mut self, tx: &mut Tx) -> bool {
        let (still, look, own) = (self.still(), self.setup_stage_look(), self.own_theme());
        let Some(scene) = self.setup_shown().map(|s| s.flow.scene()) else { return false };
        let Some(setup) = &mut self.setup else { return false };
        setup.tour.own = own.or(setup.tour.own.take());
        let mut changed = setup.tour.poll(scene, look, still);
        if std::mem::take(&mut setup.opened) {
            tx.blur();
        }
        if let Some(answer) = &setup.drawing {
            match answer.try_recv() {
                Ok(drawn) => {
                    match drawn {
                        Drawn::Mark(mark) => setup.mark = mark,
                        Drawn::Icons(icons) => (setup.icons, setup.drawing) = (icons, None),
                    }
                    changed = true;
                }
                Err(TryRecvError::Disconnected) => setup.drawing = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let since = setup.since.elapsed().as_secs_f32();
        if still || (scene.is_none() && since.min(setup.chosen.elapsed().as_secs_f32()) > STEP_MOVES) {
            return changed;
        }
        if scene == Some(Scene::Card) && setup.turned.is_some() {
            self.turn_setup_card((TURNS.0..TURNS.1).contains(&since), since >= TURNS.1);
        }
        tx.wake_after(FRAME);
        true
    }

    fn turn_setup_card(&mut self, turned: bool, last: bool) {
        let shown = self.shield_card_turned();
        let Some(setup) = &mut self.setup else { return };
        if setup.turned != Some(shown) {
            setup.turned = None;
            return;
        }
        setup.turned = (!last).then_some(turned);
        if shown != turned {
            self.flip_shield_card();
        }
    }
}

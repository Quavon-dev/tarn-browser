// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Developer tools: the inspector, the page's source, the JSON viewer, Measure, a page at a
//! device's size and the servers running on this computer. Off until Settings › General turns them
//! on, except the source, which any page shows. Never at Lockdown, except that a page's size may
//! still be changed there.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};

use browser_core::devtools::{LOCAL_PAGES, PRIVATE, inspectable, offers_inspector};
use browser_core::measure;
use browser_core::prefs::Switch;
use browser_core::tabs::TabKey;
use devkit::json_view::{Kind, MAX_BYTES, Tree};
use devkit::responsive::{Fit, PRESETS, fit};
use devkit::source::{self, Part, Place};
use engine::page_scripts::SOURCE_MAX_CHARS;
use rune::{Color, Cursor, Drag, El, Family, GrowthSpec, Phase, Pixels, ScrollSpec, Side, Span, TextStyle, Tx, col, el, row, spacer, text};
use url::Url;

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::library::view::pill;
use crate::menus::{self, Entry};
use crate::page_bar;
use crate::state::{Section, State};

pub const DEVELOPER: Switch = Switch { key: devkit::SETTING, default: false };
const MONO: TextStyle = TextStyle::new(12.0, 400.0).lh(18.0).family(Family::Mono);
const CODE: TextStyle = TextStyle::new(12.5, 400.0).lh(22.0).family(Family::Mono);
const TINY: TextStyle = TextStyle::new(9.0, 500.0);
const ROW: f32 = 20.0;
/// A minified page is one line; a row of the source holds at most this many characters, and a
/// longer line goes on in rows without a number.
const LINE_MAX: usize = 1000;

/// What a page or a worker answered, for the tab and address it was asked of.
enum Found {
    Source(TabKey, String, String),
    JsonText(TabKey, String, String),
    Json(TabKey, String, Box<Tree>),
    Still(TabKey, String, Option<Vec<u8>>),
    Servers(Vec<u16>),
}

struct Channel(Sender<Found>, Receiver<Found>);

impl Default for Channel {
    fn default() -> Self {
        let (tx, rx) = channel();
        Channel(tx, rx)
    }
}

#[derive(Clone, Default)]
struct Line {
    /// None where the row goes on with the line above.
    number: Option<usize>,
    text: String,
    /// Where in the markup it begins.
    place: Place,
}

struct Source {
    lines: Vec<Line>,
    /// How many characters a row had room for when the lines were made.
    columns: usize,
    text: String,
    cut: bool,
}

/// What Tarn shows in place of a tab's page; the source covers the JSON view under it.
#[derive(Default)]
struct Pane {
    url: String,
    json: Option<Box<Tree>>,
    source: Option<Source>,
}

struct Measure {
    key: TabKey,
    url: String,
    pixels: Pixels,
    page: (f32, f32),
    zoom: f64,
    drag: Option<([f32; 2], [f32; 2])>,
    held: bool,
    pointer: Option<[f32; 2]>,
}

/// What a page was like when it was last looked at.
#[derive(Default)]
struct Seen {
    /// The view and address the inspector was last allowed or refused for.
    inspected: (usize, String),
    loading: bool,
    read: bool,
}

#[derive(Default)]
pub struct Dev {
    panes: HashMap<TabKey, Pane>,
    seen: HashMap<TabKey, Seen>,
    measure: Option<Measure>,
    preset: Option<usize>,
    /// The page drawn at a device's size, whose own zoom comes back after.
    scaled: Option<TabKey>,
    servers: Option<Vec<u16>>,
    probing: Cell<bool>,
    found: Channel,
}

impl Dev {
    /// Judges anew whether each page's inspector may be open, and closes those that may not.
    pub fn look_again(&mut self) {
        self.seen.clear();
    }
}

/// Where the last whole row of `line`'s first `LINE_MAX` characters ends, wrapped at `columns`.
fn whole_rows(line: &[char], columns: usize) -> usize {
    let (mut row, mut word) = (0, 0);
    for (ix, c) in line[..LINE_MAX].iter().enumerate() {
        if *c == ' ' {
            word = ix + 1;
        } else if ix - row >= columns {
            row = if word > row { word } else { ix };
        }
    }
    if row == 0 { LINE_MAX } else { row }
}

fn lines(source: &str, columns: usize) -> Vec<(Option<usize>, String)> {
    let plain = |c: char| {
        if c == '\t' {
            ' '
        } else if c.is_control() || store::is_invisible(c) {
            '\u{FFFD}'
        } else {
            c
        }
    };
    let mut out = Vec::new();
    for (ix, line) in source.lines().enumerate() {
        let line: Vec<char> = line.chars().map(plain).collect();
        let (mut rest, mut number) = (&line[..], Some(ix + 1));
        while rest.len() > LINE_MAX {
            let at = whole_rows(rest, columns);
            out.push((number.take(), rest[..at].iter().collect()));
            rest = &rest[at..];
        }
        out.push((number, rest.iter().collect()));
    }
    out
}

impl State {
    fn dev_send(&self) -> impl Fn(Found) + Clone + use<> {
        let (found, waker) = (self.dev.found.0.clone(), self.engine.waker.clone());
        move |f| {
            found.send(f).ok();
            if let Some(w) = &waker {
                w();
            }
        }
    }

    /// Whether the tab has the developer tools: by the switch or in the Developer profile, never at
    /// Lockdown.
    pub fn tools_on(&self, key: TabKey, local_pages: bool) -> bool {
        let Some(url) = self.model.tab(key).map(|t| &t.url) else { return false };
        let Some(profile) = self.profile_of(key) else { return false };
        let dev = self.core.profiles.borrow().get(&profile).is_some_and(|rt| rt.profile.is_dev);
        let at = self.pages.get(&key).map_or_else(|| Url::parse(url).ok(), |page| page.committed_url());
        let level = self.dev_level(profile, at.as_ref());
        inspectable(DEVELOPER.on(&self.core.disk), dev, local_pages && LOCAL_PAGES.on(&self.core.disk), key.private, level, at.as_ref())
    }

    /// The level at `url`, from the stored choices while the profile is not open yet.
    fn dev_level(&self, (private, id): (bool, store::Id), url: Option<&Url>) -> shield::ShieldLevel {
        let store = self.core.store(private);
        let stored = || {
            let site = url.and_then(browser_core::site::site_host).and_then(|h| store.site_override(id, h).ok().flatten());
            site.or_else(|| store.profile(id).ok().map(|p| p.shield_level))
        };
        self.core.level(private, id, url).or_else(stored).unwrap_or(shield::ShieldLevel::Lockdown)
    }

    /// Whether the inspector is offered on the tab, for the page's menu too.
    pub fn offers_inspector(&self, key: TabKey) -> bool {
        let webkit = self.tab(key).is_some_and(|t| t.engine == store::WebEngine::WebKit);
        offers_inspector(self.inspectable(key), webkit, key.private) && self.core.chromium_continues.get().is_none()
    }

    /// Whether the developer tools may look into the page.
    pub fn inspectable(&self, key: TabKey) -> bool {
        self.tools_on(key, true)
    }

    /// Opens the inspector on the tab, at a point of its page, or closes it when no point is given
    /// and it is open.
    pub fn inspect(&mut self, key: TabKey, at: Option<(f32, f32)>) {
        if !self.inspectable(key) {
            return self.tools_are_off();
        }
        if !self.offers_inspector(key) {
            return self.show_toast(if self.core.chromium_continues.get().is_some() { "Not available while the browser is outdated" } else { PRIVATE });
        }
        let Some(page) = self.pages.get(&key) else { return };
        match (page.osr(), page.webkit(), at) {
            (Some(v), _, Some((x, y))) => v.inspect_at(x, y),
            (Some(v), _, None) => v.toggle_inspector(),
            (_, Some(v), _) => {
                v.set_inspectable(true);
                v.toggle_inspector();
            }
            _ => {}
        }
    }

    /// Moves the shown page's open inspector to the other side; WebKit's is a window of its own.
    #[cfg(target_os = "macos")]
    pub fn move_inspector(&mut self) {
        let Some(key) = self.model.active else { return };
        if !self.inspectable(key) {
            return self.tools_are_off();
        }
        if !self.offers_inspector(key) {
            return self.show_toast(PRIVATE);
        }
        match self.pages.get(&key) {
            Some(page) if page.osr().is_some() => page.osr().iter().for_each(|v| v.move_inspector()),
            Some(_) => self.show_toast("This inspector has a window of its own"),
            None => {}
        }
    }

    fn tools_are_off(&mut self) {
        if DEVELOPER.on(&self.core.disk) {
            return self.show_toast("Not available on this page");
        }
        self.offer("Developer tools are off", "Settings…", |s, tx| crate::settings::show(s, Section::General, tx));
    }

    pub fn set_developer(&mut self, on: bool) {
        self.set_switch(DEVELOPER, on);
        if DEVELOPER.on(&self.core.disk) != on {
            return;
        }
        self.dev.look_again();
        if !on {
            (self.dev.preset, self.dev.measure) = (None, None);
            self.dev.panes.clear();
        }
    }

    pub fn toggle_developer(&mut self) {
        let on = !DEVELOPER.on(&self.core.disk);
        self.set_developer(on);
        if DEVELOPER.on(&self.core.disk) != on {
            return;
        }
        self.show_toast(if on { "Developer tools on" } else { "Developer tools off" });
    }

    /// The shown tab, its address, and whether the pane `of` belongs to it.
    fn dev_at(&self) -> Option<(TabKey, &str)> {
        let key = self.model.active.filter(|_| self.library.shelf.is_none())?;
        Some((key, &self.model.tab(key)?.url))
    }

    fn pane(&self) -> Option<&Pane> {
        let (key, url) = self.dev_at()?;
        self.dev.panes.get(&key).filter(|p| p.url == url)
    }

    pub fn shows_pane(&self) -> bool {
        self.pane().is_some_and(|p| p.source.is_some() || p.json.is_some())
    }

    fn measuring(&self) -> Option<&Measure> {
        let (key, url) = self.dev_at()?;
        self.dev.measure.as_ref().filter(|m| m.key == key && m.url == url)
    }

    /// Whether `cover` shows something.
    pub fn dev_covers(&self) -> bool {
        self.measuring().is_some() || self.shows_pane()
    }

    pub fn shows_source(&self) -> bool {
        self.pane().is_some_and(|p| p.source.is_some())
    }

    pub fn view_source(&mut self) {
        if self.shows_source() {
            self.close_dev();
            return;
        }
        let Some((key, url)) = self.dev_at().map(|(k, u)| (k, u.to_owned())) else { return };
        let (Some(page), Ok(at)) = (self.pages.get(&key), Url::parse(&url)) else { return };
        let send = self.dev_send();
        let done = move |found: String| send(Found::Source(key, url.clone(), found));
        if let Some(v) = page.osr() {
            v.page_source(&at, SOURCE_MAX_CHARS, done);
        } else if let Some(v) = page.webkit() {
            v.page_source(&at, SOURCE_MAX_CHARS, done);
        }
    }

    pub fn toggle_measure(&mut self) {
        if self.dev.measure.take().is_some() {
            return;
        }
        let Some((key, url)) = self.dev_at().map(|(k, u)| (k, u.to_owned())) else { return };
        if !self.inspectable(key) {
            return self.tools_are_off();
        }
        let Some(page) = self.pages.get(&key) else { return };
        let send = self.dev_send();
        let done = move |png: Option<Vec<u8>>| send(Found::Still(key, url.clone(), png));
        if let Some(v) = page.osr() {
            v.snapshot_png(done);
        } else if let Some(v) = page.webkit() {
            v.snapshot_png(None, done);
        }
    }

    fn set_preset(&mut self, preset: Option<usize>) {
        self.dev.preset = preset;
        self.drop_still();
    }

    /// Each device's size in turn, then the page as it is.
    pub fn next_size(&mut self) {
        let Some((key, _)) = self.dev_at() else { return };
        // The size changes nothing a page could not see of a window, so Lockdown keeps it.
        if !DEVELOPER.on(&self.core.disk) && !self.tools_on(key, false) {
            return self.tools_are_off();
        }
        if crate::split::shown(self).is_some() {
            return self.show_toast("Close Split View to see the page at a device's size");
        }
        self.set_preset(devkit::responsive::next(self.dev.preset));
    }

    /// Where the page is drawn while it has a device's size.
    fn sized(&self) -> Option<Fit> {
        let preset = PRESETS.get(self.dev.preset?)?;
        let [_, _, w, h] = self.bar.page;
        let fit = fit(preset, w - 2.0 * space::S6, h - page_bar::UNDER - space::S6);
        (fit.scale > 0.0 && crate::split::shown(self).is_none()).then_some(fit)
    }

    /// Whether the shell sets the shown page's zoom itself, so the user's own zoom waits.
    pub fn responsive(&self) -> bool {
        self.dev.scaled.is_some() && self.dev.scaled == self.model.active
    }

    /// Looks for servers on this computer's usual development ports, once per call.
    pub fn find_servers(&self) {
        if self.dev.probing.replace(true) {
            return;
        }
        let send = self.dev_send();
        std::thread::spawn(move || send(Found::Servers(devkit::localhost::open_dev_ports())));
    }

    /// Closes Measure or the source over the page; whether one was open.
    pub fn close_dev(&mut self) -> bool {
        if self.dev.measure.take().is_some() {
            return true;
        }
        let Some((key, _)) = self.dev_at() else { return false };
        self.dev.panes.get_mut(&key).is_some_and(|p| p.source.take().is_some())
    }

    fn json_mut(&mut self) -> Option<&mut Tree> {
        let key = self.model.active?;
        self.dev.panes.get_mut(&key)?.json.as_deref_mut()
    }

    /// Every frame: answers that came in, whether the inspector may stay on each page, a JSON
    /// document that finished loading, and the zoom of a page at a device's size.
    pub fn poll_dev(&mut self) -> bool {
        let found: Vec<Found> = self.dev.found.1.try_iter().collect();
        let mut changed = !found.is_empty();
        for f in found {
            self.dev_found(f);
        }
        let mut seen = std::mem::take(&mut self.dev.seen);
        seen.retain(|key, _| self.pages.contains_key(key));
        for (key, page) in &self.pages {
            let id = page.osr().map(|v| Rc::as_ptr(&v) as usize).or_else(|| page.webkit().map(|v| Rc::as_ptr(&v) as usize));
            let (Some(id), Some(url)) = (id, self.model.tab(*key).map(|t| t.url.clone())) else { continue };
            let seen = seen.entry(*key).or_default();
            let loading = self.live.get(key).is_some_and(|l| l.loading);
            if loading && !seen.loading {
                seen.read = false;
                changed |= self.dev.panes.remove(key).is_some();
            }
            seen.loading = loading;
            let shown = page.committed_url().map_or_else(|| url.clone(), String::from);
            if (id, &shown) != (seen.inspected.0, &seen.inspected.1) {
                let on = self.offers_inspector(*key);
                if let Some(v) = page.webkit() {
                    v.set_inspectable(on);
                } else if let Some(v) = page.osr().filter(|_| !on) {
                    v.close_inspector();
                }
                seen.inspected = (id, shown);
            }
            if !loading && !seen.read {
                seen.read = true;
                if let Ok(at) = Url::parse(&url)
                    && self.tools_on(*key, false)
                {
                    let (send, key) = (self.dev_send(), *key);
                    let done = move |found: String| {
                        if !found.is_empty() {
                            send(Found::JsonText(key, url.clone(), found));
                        }
                    };
                    if let Some(v) = page.osr() {
                        v.json_text(&at, MAX_BYTES, done);
                    } else if let Some(v) = page.webkit() {
                        v.json_text(&at, MAX_BYTES, done);
                    }
                }
            }
        }
        self.dev.seen = seen;
        self.scale_page();
        if self.dev.servers.is_none() && self.on_start_page() && DEVELOPER.on(&self.core.disk) {
            self.find_servers();
        }
        changed
    }

    fn scale_page(&mut self) {
        let want = self.model.active.zip(self.sized()).filter(|(key, _)| self.pages.contains_key(key));
        if let Some(was) = self.dev.scaled.filter(|was| want.is_none_or(|(key, _)| key != *was)) {
            self.dev.scaled = None;
            let host = self.model.tab(was).and_then(|t| browser_core::site::mute_host(&t.url));
            let own = self.profile_of(was).zip(host).and_then(|((private, id), h)| self.core.store(private).site_zoom(id, &h).ok().flatten());
            if let Some(page) = self.pages.get(&was) {
                page.set_zoom(own.unwrap_or(1.0));
            }
        }
        if let Some((key, fit)) = want {
            let zoom = f64::from(fit.scale).max(crate::web::MIN_ZOOM);
            if let Some(page) = self.pages.get(&key).filter(|page| (page.zoom() - zoom).abs() > 0.002) {
                page.set_zoom(zoom);
            }
            self.dev.scaled = Some(key);
        }
    }

    /// Cuts the source's long lines to the page's width, so that each row but a line's last is full.
    fn fit_source(&mut self) {
        let room = self.library.room.unwrap_or_else(|| self.size().map_or(1000.0, |[w, _]| w)) - 2.0 * sheet_side(self);
        let Some(source) = self.model.active.and_then(|key| self.dev.panes.get_mut(&key)?.source.as_mut()) else { return };
        let numbers = numbers_width(source.text.lines().count().max(1));
        let advance = rune::text::measure("0", &[], CODE, None).0;
        let columns = ((room - 2.0 * space::S6 - numbers - space::S7) / advance).max(1.0) as usize;
        if source.columns != columns {
            (source.columns, source.lines) = (columns, marked(lines(&source.text, columns)));
        }
    }

    fn dev_found(&mut self, found: Found) {
        let shows = |s: &State, key: TabKey, url: &str| s.model.tab(key).is_some_and(|t| t.url == url);
        match found {
            Found::Source(_, _, source) if source.is_empty() => self.show_toast("Tarn can't read this page's source"),
            Found::Source(key, url, source) if shows(self, key, &url) => {
                let cut = source.encode_utf16().count() >= SOURCE_MAX_CHARS;
                let pane = self.dev.panes.entry(key).or_default();
                pane.url = url;
                pane.source = Some(Source { lines: Vec::new(), columns: 0, text: source, cut });
                self.fit_source();
                self.close_overlays();
            }
            Found::JsonText(key, url, found) => {
                let send = self.dev_send();
                std::thread::spawn(move || {
                    if let Ok(tree) = Tree::parse(&found) {
                        send(Found::Json(key, url, Box::new(tree)));
                    }
                });
            }
            Found::Json(key, url, tree) if shows(self, key, &url) => {
                let pane = self.dev.panes.entry(key).or_default();
                pane.url = url;
                pane.json = Some(tree);
            }
            Found::Still(key, url, png) if shows(self, key, &url) => {
                let Some((w, h, rgba)) = png.and_then(|b| rune::image::png_rgba_bytes(&b)) else {
                    return self.show_toast("The page could not be measured");
                };
                let Some(page) = self.pages.get(&key) else { return };
                let shown = if page.slot().is_some() { page.size.get() } else { (self.engine.size.0, self.engine.size.1) };
                let zoom = page.zoom();
                self.close_overlays();
                self.dev.measure = Some(Measure { key, url, pixels: Pixels::from_rgba(w, h, rgba), page: shown, zoom, drag: None, held: false, pointer: None });
            }
            Found::Servers(ports) => {
                self.dev.probing.set(false);
                self.dev.servers = Some(ports);
            }
            _ => {}
        }
    }
}

/// What covers the page: Measure, its source or its JSON document.
pub fn cover(s: &State, p: &Palette) -> Option<El> {
    if let Some(m) = s.measuring() {
        return Some(measuring(s, m, p));
    }
    let pane = s.pane()?;
    match (&pane.source, &pane.json) {
        (Some(source), _) => Some(source_view(s, source, p)),
        (None, Some(tree)) => Some(json_view(s, tree, p)),
        _ => None,
    }
}

/// The lines, each with where in the markup it begins.
fn marked(lines: Vec<(Option<usize>, String)>) -> Vec<Line> {
    let mut next = Place::default();
    let place = |(number, text): (Option<usize>, String)| {
        let place = next;
        source::parts(&text, &mut next);
        Line { number, text, place }
    };
    lines.into_iter().map(place).collect()
}

/// The colours of a tag, an attribute and a value in Tarn's own light and dark themes.
const MARKUP: [[u32; 3]; 2] = [[0x2457c9ff, 0xa3401cff, 0x1f7a4aff], [0x8db4ffff, 0xf0a987ff, 0x83d3a4ff]];

/// `colour` on the sheet, or the ink where it does not read there.
fn readable(colour: u32, p: &Palette) -> Color {
    let reads = browser_core::theme::contrast(colour, crate::design::packed(p.card)) >= 4.5;
    if reads { Color::srgba(colour) } else { p.ink }
}

/// What a sheet keeps free on each side.
fn sheet_side(s: &State) -> f32 {
    if page_bar::roomy(s) { space::S7 + space::S3 } else { space::S5 }
}

/// How wide the column with the numbers up to `last` is.
fn numbers_width(last: usize) -> f32 {
    (last.to_string().len() as f32 * 7.8).max(26.0)
}

/// `rows` on a sheet under the bar with `items`.
fn sheet(s: &State, key: &'static str, label: &'static str, items: Vec<El>, rows: El, note: Option<&str>) -> El {
    let p = &s.palette(s.drawn_dark.get());
    let note = note.map(|n| text(n.to_owned()).font(type_::BODY).color(p.ink_muted).wrap().px(space::S2).pb(space::S5));
    let rows = s.sheet_of_page(rows.w_full().py(space::S6 + space::S1), 20.0);
    let body =
        col().key(format!("{key}-scroll")).grow(1.0).w_full().min_h(0.0).px(sheet_side(s)).pt(page_bar::UNDER).pb(space::S7).scroll(ScrollSpec::default());
    let view = col().key(key).label(label).grow(1.0).w_full().min_h(0.0).on_layout(|s: &mut State, [_, _, w, _]: [f32; 4]| {
        s.library.room = Some(w);
        s.fit_source();
    });
    view.child(body.children(note).child(rows)).child(page_bar::bar(s, label, items))
}

fn copy(s: &State, key: &'static str, p: &Palette, what: impl Fn(&State) -> Option<String> + 'static) -> El {
    page_bar::labelled(s, key, "copy", "Copy", p, move |s, tx| {
        if let Some(words) = what(s) {
            tx.copy(words);
            s.show_toast("Copied");
        }
    })
}

fn source_view(s: &State, source: &Source, p: &Palette) -> El {
    let last = source.lines.iter().rev().find_map(|line| line.number).unwrap_or(1);
    let (ink, numbers) = (*p, numbers_width(last));
    let colours = MARKUP[usize::from(s.drawn_dark.get())].map(|colour| readable(colour, p));
    let rows = col().key("source-rows").pl(space::S6).pr(space::S6).selection_group(true).growth(GrowthSpec::default()).virtual_rows(
        source.lines.len(),
        22.0,
        |_: &State, i| format!("line-{i}").into(),
        move |s: &State, i| {
            let Line { number, text: line, mut place } = s.pane().and_then(|p| p.source.as_ref()?.lines.get(i).cloned()).unwrap_or_default();
            let number = row().w(numbers).justify_end().children(number.map(|n| text(n.to_string()).font(CODE).color(ink.ink_muted)));
            let coloured = source::parts(&line, &mut place).into_iter().filter_map(|(range, part)| {
                let mut span = Span::new(range.start, range.end);
                span.color = Some(match part {
                    Part::Text => return None,
                    Part::Tag => colours[0],
                    Part::Attribute => colours[1],
                    Part::Value => colours[2],
                    Part::Comment => ink.ink_muted,
                });
                Some(span)
            });
            let coloured: Vec<Span> = coloured.collect();
            let words = text(line).font(CODE).color(ink.ink).wrap().spans(coloured).selectable(true).grow(1.0).shrink().min_w(0.0);
            row().w_full().min_h(22.0).gap(space::S7).items_start().child(number).child(words)
        },
    );
    let bar_p = &page_bar::palette(s);
    let items = vec![
        page_bar::title("code", "Page Source", bar_p),
        page_bar::line(bar_p),
        copy(s, "source-copy", bar_p, |s| Some(s.pane()?.source.as_ref()?.text.clone())),
        page_bar::done(s, "source-close", "Done", bar_p, |s, tx| {
            s.close_dev();
            tx.instant();
        }),
    ];
    sheet(s, "page-source", "Page source", items, rows, source.cut.then_some("Only the start of the source is shown."))
}

fn json_view(s: &State, tree: &Tree, p: &Palette) -> El {
    let raw = |raw: bool| {
        move |s: &mut State, tx: &mut Tx| {
            if let Some(tree) = s.json_mut() {
                tree.raw = raw;
            }
            tx.instant();
        }
    };
    let bar_p = &page_bar::palette(s);
    let way = |key: &'static str, label: &'static str, on: bool| {
        let way = page_bar::action(key, label, vec![page_bar::words(label, bar_p)], bar_p, raw(key == "json-raw")).a11y_selected(on);
        if on { way.fill(bar_p.press) } else { way }
    };
    let items = vec![
        page_bar::title("braces", "JSON", bar_p),
        page_bar::line(bar_p),
        way("json-tree", "Tree", !tree.raw),
        way("json-raw", "Text", tree.raw),
        copy(s, "json-copy", bar_p, |s| Some(s.pane()?.json.as_ref()?.pretty.clone())),
        page_bar::done(s, "json-page", "Show Page", bar_p, |s, tx| {
            if let Some(key) = s.model.active {
                s.dev.panes.remove(&key);
            }
            tx.instant();
        }),
    ];
    let rows = if tree.raw {
        col().key("json-text").px(space::S6).child(text(tree.pretty.clone()).font(MONO).color(p.ink).wrap().selectable(true))
    } else {
        let ink = *p;
        col().key("json-rows").px(space::S4).growth(GrowthSpec::default()).virtual_rows(
            tree.rows.len(),
            ROW,
            |_: &State, i| format!("json-{i}").into(),
            move |s: &State, i| s.pane().and_then(|p| p.json.as_ref()?.rows.get(i)).map_or_else(el, |r| json_row(i, r, &ink)),
        )
    };
    sheet(s, "json", "JSON document", items, rows, (tree.truncated() && !tree.raw).then_some("Only the first 2,000 rows are shown."))
}

fn json_row(i: usize, r: &devkit::json_view::Row, p: &Palette) -> El {
    let hue = |hue| crate::views::space_colour(hue, p.ink.r > 0.5);
    let colour = match r.kind {
        Kind::String => hue(145.0),
        Kind::Number | Kind::Bool => hue(55.0),
        Kind::Null | Kind::Array | Kind::Object => p.ink_faint,
    };
    let lead = if r.expandable() { glyph(if r.open { "chevron-down" } else { "chevron-right" }, 11.0, p.ink_faint) } else { el() };
    let mut out = row().key(format!("json-{i}")).w_full().h(ROW).pl(space::S4 + r.depth as f32 * space::S6).pr(space::S4).gap(space::S3).center_y();
    out = out.child(el().size(12.0, 12.0).center().child(lead));
    if !r.label.is_empty() {
        out = out.child(text(format!("{}:", r.label)).font(MONO).color(p.ink));
    }
    out = out.child(text(r.value.clone()).font(MONO).color(colour).truncate().shrink().min_w(0.0));
    if !r.expandable() {
        return out;
    }
    let path = r.path.clone();
    out.role("button").label(format!("{} {}", r.label, r.value)).focusable(true).radius(radius::CONTROL).hover_fill(p.hover).on_press(
        move |s: &mut State, tx: &mut Tx| {
            if let Some(tree) = s.json_mut() {
                tree.toggle(&path);
            }
            tx.instant();
        },
    )
}

/// A still of the page under rulers in its own CSS pixels: the pointer's place, or the box dragged.
fn measuring(s: &State, m: &Measure, p: &Palette) -> El {
    let ((w, h), thick) = (m.page, measure::RULER as f32);
    let point = |v: [f32; 2]| (f64::from(v[0]), f64::from(v[1]));
    let tag = |words: String, x: f32, y: f32| {
        row().absolute(x, y).h(ROW).px(space::S3).radius(radius::CONTROL).center_y().fill(p.accent).child(text(words).font(type_::LABEL).color(p.card))
    };
    let line = |x: f32, y: f32, w: f32, h: f32| el().absolute(x, y).size(w, h).fill(p.accent);
    let mut page = el()
        .key("measure")
        .label(measure::HINT)
        .size(w, h)
        .clip_rounded(0.0)
        .cursor(Cursor::Crosshair)
        .pixels_fit(&m.pixels, rune::SurfaceFit::Fill)
        .on_pointer_move_local(|s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
            if let Some(m) = &mut s.dev.measure {
                m.pointer = Some([e.x, e.y]);
                tx.instant();
            }
        })
        .on_hover_change(|s: &mut State, inside: bool, _: &mut Tx| {
            if let Some(m) = s.dev.measure.as_mut().filter(|_| !inside) {
                m.pointer = None;
            }
        })
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let Some(m) = &mut s.dev.measure else { return };
            let (from, to) = ([d.start_x, d.start_y], [d.start_x + d.dx, d.start_y + d.dy]);
            m.drag = Some((from, to));
            m.held = d.phase != Phase::Up;
            tx.instant();
            let point = |v: [f32; 2]| (f64::from(v[0]) / m.zoom, f64::from(v[1]) / m.zoom);
            if d.phase == Phase::Up && measure::is_click(point(from), point(to)) {
                s.dev.measure = None;
            }
        });
    if let Some((from, to)) = m.drag {
        let size = (f64::from(w), f64::from(h));
        let [x, y, bw, bh] = browser_core::capture::drag_rect(point(from), point(to), size).map(|v| v as f32);
        let below = y + bh + space::S3;
        let at = if below + ROW < h { below } else { (y - ROW - space::S3).max(0.0) };
        page = page.child(el().absolute(x, y).size(bw, bh).fill(p.accent.alpha(0.18)).border(1.0, p.accent)).child(tag(
            measure::label(measure::css_box(point(from), point(to), size, m.zoom)),
            x,
            at,
        ));
    } else if let Some([x, y]) = m.pointer {
        let css = (f64::from(x) / m.zoom, f64::from(y) / m.zoom);
        page = page.child(line(x, 0.0, 1.0, h)).child(line(0.0, y, w, 1.0)).child(tag(
            measure::point_label(css),
            (x + 10.0).min(w - 90.0).max(0.0),
            (y + 10.0).min(h - 32.0).max(0.0),
        ));
    }
    page = page.child(ruler(w, m.zoom, true, p)).child(ruler(h, m.zoom, false, p));
    // The way out steps aside only while a box is being drawn.
    if !m.held {
        let p = &page_bar::palette(s);
        let done = page_bar::done(s, "measure-close", "Done", p, |s, tx| {
            s.close_dev();
            tx.instant();
        });
        let hint = text(measure::HINT).font(type_::BODY).color(p.ink).ml(space::S5).mr(space::S4);
        page = page.child(el().key("measure-hint").pin(Some(0.0), Some(thick), Some(0.0), None).h(page_bar::UNDER).child(page_bar::bar(
            s,
            "Measure",
            vec![hint, done],
        )));
    }
    col().key("measure-area").grow(1.0).w_full().min_h(0.0).fill(p.backdrop).center().child(page)
}

fn ruler(length: f32, zoom: f64, across: bool, p: &Palette) -> El {
    let thick = measure::RULER as f32;
    let bar = el().key(if across { "ruler-top" } else { "ruler-left" }).absolute(0.0, 0.0).clip_rounded(0.0).fill(p.float).border(0.5, p.line).a11y_hidden();
    let mut bar = if across { bar.size(length, thick) } else { bar.size(thick, length) };
    for tick in measure::ticks(f64::from(length), zoom) {
        let (at, long) = (tick.at as f32, thick * if tick.label.is_some() { 0.45 } else { 0.2 });
        let mark = if across { el().absolute(at, thick - long).size(1.0, long) } else { el().absolute(thick - long, at).size(long, 1.0) };
        bar = bar.child(mark.fill(p.ink_faint));
        if let Some(label) = tick.label {
            let (x, y) = if across { (at + 3.0, 2.0) } else { (2.0, at + 2.0) };
            bar = bar.child(el().absolute(x, y).child(text(label).font(TINY).color(p.ink_muted)));
        }
    }
    bar
}

/// The page, at a device's size under the bar that picks it while one is chosen.
pub fn frame(s: &State, page: El, p: &Palette) -> El {
    let Some(fit) = s.sized() else { return page };
    let bar_p = &page_bar::palette(s);
    let sizes = PRESETS.iter().enumerate().map(|(i, preset)| {
        let on = s.dev.preset == Some(i);
        let size = page_bar::action(format!("size-{i}"), preset.name, vec![page_bar::words(preset.name, bar_p)], bar_p, move |s, tx| {
            s.set_preset(Some(i));
            tx.instant();
        });
        if on { size.fill(bar_p.press) } else { size }
    });
    let now = s.dev.preset.and_then(|i| PRESETS.get(i));
    let note = now.map(|n| format!("{:.0} × {:.0}  {:.0}%", n.width, n.height, fit.scale * 100.0)).unwrap_or_default();
    let mut items: Vec<El> = sizes.collect();
    items.push(page_bar::line(bar_p));
    if page_bar::roomy(s) {
        items.push(text(note).font(type_::LABEL).color(bar_p.ink_muted).mx(space::S4));
    }
    items.push(page_bar::done(s, "size-off", "Done", bar_p, |s, tx| {
        s.set_preset(None);
        tx.instant();
    }));
    let bar = el().w_full().h(page_bar::UNDER).child(page_bar::bar(s, "Device Size", items));
    let device = col().size(fit.width, fit.height).radius(radius::row()).clip_rounded(radius::row()).border(1.0, p.card_edge).fill(p.card).child(page);
    let stage = col().grow(1.0).w_full().min_h(0.0).pb(space::S6).center().child(device);
    col().key("device").grow(1.0).w_full().min_h(0.0).fill(p.backdrop).child(bar).child(stage)
}

/// The servers that answered on this computer, each a way to open it.
pub fn servers(s: &State, p: &Palette) -> El {
    let found = s.dev.servers.as_deref();
    let heading = if found.is_none() && !s.dev.probing.get() { "Local servers, not checked yet" } else { devkit::localhost::heading(found) };
    let ports = found.unwrap_or_default().iter().map(|&port| {
        pill(format!("server-{port}"), &format!("localhost:{port}"), false, p, move |s, tx| {
            s.menu = None;
            s.new_tab(&format!("http://localhost:{port}/"));
            tx.instant();
        })
        .fill(p.hover)
    });
    row()
        .key("local-servers")
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(space::S2)
        .px(space::S4)
        .py(space::S2)
        .child(glyph("code", 14.0, p.ink_faint))
        .child(text(heading).font(type_::BODY).color(p.ink_muted).ml(space::S2).mr(space::S2))
        .children(ports)
        .child(pill("servers-refresh", "Refresh", false, p, |s, _| s.find_servers()))
}

/// The servers on the new tab page, while the developer tools are on.
pub fn start_servers(s: &State, p: &Palette) -> Option<El> {
    DEVELOPER.on(&s.core.disk).then(|| servers(s, p))
}

/// The same below each other, in a menu.
fn server_list(s: &State, p: &Palette) -> El {
    let ports = s.dev.servers.as_deref().unwrap_or_default().iter().map(|&port| {
        let words = [glyph("globe", 15.0, p.ink_muted), text(format!("localhost:{port}")).font(type_::BODY).color(p.ink)];
        row()
            .key(format!("server-{port}"))
            .role("button")
            .label(format!("Open localhost:{port}"))
            .focusable(true)
            .w_full()
            .h(size::TAB)
            .px(space::S4)
            .gap(space::S4)
            .radius(radius::row())
            .center_y()
            .hover_fill(p.hover)
            .press_fill(p.press)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.menu = None;
                s.new_tab(&format!("http://localhost:{port}/"));
                tx.instant();
            })
            .children(words)
    });
    let heading = text(devkit::localhost::heading(s.dev.servers.as_deref())).font(type_::HEADER).color(p.ink);
    let again = crate::views::button("servers-refresh", "reload", "Look Again", p).on_press(|s: &mut State| s.find_servers());
    col().w_full().child(row().w_full().h(size::TAB).pl(space::S4).center_y().child(heading).child(spacer()).child(again)).children(ports)
}

pub fn servers_menu(s: &mut State, tx: &mut Tx) {
    s.find_servers();
    let (at, align) = menus::address_or_top(s);
    menus::open(s, tx, at, Side::Bottom, align, 280.0, vec![Entry::View(Rc::new(server_list))], |_, _, _| {});
}

pub fn settings(s: &State, p: &Palette) -> El {
    use crate::native::DEVICE;
    use crate::settings::{group, setting_row, switch};
    let disk = &s.core.disk;
    let (on, local) = (DEVELOPER.on(disk), LOCAL_PAGES.on(disk));
    let profile = disk.profiles().unwrap_or_default().into_iter().find(|p| p.is_dev);
    let profile = match profile {
        Some(of) => text(browser_core::text::bounded_title(&of.name)).font(type_::BODY).color(p.ink_muted),
        None => pill("developer-profile", "Create", false, p, |s, tx| {
            crate::settings::browsing::in_front(s, crate::keys::Command::DeveloperProfile, tx);
        })
        .fill(p.press),
    };
    let rows = [
        (
            "Developer tools",
            format!("The inspector, a viewer for JSON pages, Measure, device sizes and the servers running on {DEVICE}. Never on Lockdown pages."),
            {
                switch("developer-tools".into(), on, p, move |s| {
                    s.set_developer(!on);
                    if !on {
                        s.find_servers();
                    }
                })
                .label("Developer tools")
            },
        ),
        (
            "Inspect local pages",
            format!("The inspector works on pages from {DEVICE}, such as localhost, while the switch above is off. Not in private spaces."),
            {
                switch("local-devtools".into(), local, p, move |s| {
                    s.set_switch(LOCAL_PAGES, !local);
                    s.dev.seen.clear();
                })
                .label("Inspect local pages")
            },
        ),
    ];
    let mut rows: Vec<El> = rows.into_iter().map(|(title, note, control)| setting_row(title, &note, control, p)).collect();
    let note = "The developer tools are always on there, and its caches are cleared after every page load.";
    rows.push(crate::settings::value_row("Developer profile", note, profile, p));
    rows.push(servers(s, p));
    group(rows, p)
}

impl State {
    /// The headless `--snap` scenes' JSON document, source, still and device size.
    pub fn demo_dev(&mut self, scene: &str) {
        self.demo_tabs();
        self.core.set_switch(DEVELOPER, true);
        self.dev.servers = Some(vec![3000, 5173]);
        self.dev.probing.set(true);
        let Some((key, url)) = self.dev_at().map(|(k, u)| (k, u.to_owned())) else { return };
        match scene {
            "json" => {
                let json = r#"{"name":"tarn","private":true,"version":3,"licence":null,"keywords":["browser","lake"],"links":{"home":"https://example.org/"}}"#;
                if let Ok(mut tree) = Tree::parse(json) {
                    tree.toggle(&[0]);
                    let last = tree.rows.last().map(|r| r.path.clone()).unwrap_or_default();
                    tree.toggle(&last);
                    self.dev_found(Found::Json(key, url, Box::new(tree)));
                }
            }
            "source" => {
                let html = "<!doctype html>\n<html lang=\"en\">\n  <head>\n    <title>Tarn (lake)</title>\n  </head>\n".to_owned()
                    + &"    <p>A small mountain lake. ".repeat(30);
                self.dev_found(Found::Source(key, url, html));
            }
            "measure" => {
                let pixels = Pixels::from_rgba(1, 1, vec![255; 4]);
                let drag = Some(([200.0, 160.0], [520.0, 340.0]));
                self.dev.measure = Some(Measure { key, url, pixels, page: (1000.0, 700.0), zoom: 1.0, drag, held: false, pointer: None });
            }
            _ => {
                self.dev.preset = Some(1);
                self.bar.page = [240.0, 43.0, 1035.0, 752.0];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn settings_offer_the_developer_profile_and_list_the_local_servers() {
        let mut s = fresh();
        s.section = Section::General;
        s.dev.servers = Some(vec![5173]);
        let mut rt = rune::Runtime::new(s, crate::settings::view, (900.0, 3000.0), rune::Env::new(true, 1.0));
        let settle = |rt: &mut rune::Runtime<State>| {
            rt.invalidate();
            (0..60).for_each(|_| {
                rt.frame(1.0 / 60.0);
            });
        };
        settle(&mut rt);
        rt.click("more-developer");
        settle(&mut rt);
        assert!(rt.find("server-5173").is_some() && rt.find("servers-refresh").is_some());
        rt.click("developer-profile");
        assert_eq!(rt.state.asked.len(), 1, "made and shown in the browser window");
        rt.state.developer_profile();
        settle(&mut rt);
        assert!(rt.find("developer-profile").is_none(), "there is only one");
    }

    #[test]
    fn the_page_gets_the_keyboard_back_once_measure_or_a_shelf_closes() {
        let (mut s, mut tx) = (fresh(), Tx::default());
        s.new_tab("https://a.test/");
        let (key, url) = s.dev_at().map(|(k, u)| (k, u.to_owned())).unwrap();
        let pixels = Pixels::from_rgba(1, 1, vec![255; 4]);
        s.dev.measure = Some(Measure { key, url, pixels, page: (1.0, 1.0), zoom: 1.0, drag: None, held: false, pointer: None });
        s.poll_page_keys(&mut tx);
        assert!(!s.page_takes_keys());
        assert!(s.close_dev() && s.page_takes_keys());
        s.library.shelf = Some(crate::library::Shelf::Memory);
        s.poll_page_keys(&mut tx);
        assert!(!s.page_takes_keys());
        assert!(s.close_shelf() && s.page_takes_keys());
    }

    #[test]
    fn an_open_inspector_is_judged_anew_once_an_outdated_chromium_goes_on() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.demo_outdated(28);
        s.dev.seen.insert(s.model.active.unwrap(), Seen::default());
        s.core.continue_chromium(true);
        assert!(s.poll_outdated() && s.dev.seen.is_empty());
    }

    #[test]
    fn the_tools_wait_for_their_switch_and_never_reach_lockdown() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        assert!(!s.inspectable(key));
        s.next_size();
        assert_eq!(s.dev.preset, None);
        s.set_developer(true);
        assert!(s.inspectable(key));
        s.next_size();
        assert_eq!(s.dev.preset, Some(0));
        let profile = s.profile_of(key).unwrap();
        s.engine.open_profile(&s.core, profile.0, profile.1);
        s.set_shield(shield::ShieldLevel::Lockdown);
        assert!(!s.inspectable(key));
        s.set_developer(false);
        assert_eq!(s.dev.preset, None);
    }

    #[test]
    fn the_source_covers_the_json_view_and_closing_it_brings_that_back() {
        let mut s = fresh();
        s.demo_dev("json");
        let (key, url) = s.dev_at().map(|(k, u)| (k, u.to_owned())).unwrap();
        s.dev_found(Found::Source(key, url, "<p>".into()));
        assert!(s.pane().is_some_and(|p| p.source.is_some() && p.json.is_some()));
        assert!(s.close_dev() && s.pane().is_some_and(|p| p.source.is_none() && p.json.is_some()));
        assert!(!s.close_dev());
        s.dev_found(Found::Source(key, "https://other.test/".into(), "<p>".into()));
        assert!(s.pane().is_some_and(|p| p.source.is_none()), "an answer for a page that is gone shows nothing");
    }

    #[test]
    fn markup_goes_on_over_the_lines_of_the_source() {
        let parts = |mut line: Line| source::parts(&line.text, &mut line.place).into_iter().map(|(_, part)| part).collect::<Vec<_>>();
        let found: Vec<_> = marked(lines("<!-- a\nb -->\n<p>", 80)).into_iter().map(parts).collect();
        assert_eq!(found, [vec![Part::Comment], vec![Part::Comment], vec![Part::Tag]]);
    }

    #[test]
    fn the_colours_of_the_source_read_on_its_page_or_give_way() {
        for (dark, colours) in [(false, MARKUP[0]), (true, MARKUP[1])] {
            let p = crate::design::palette(dark);
            assert!(colours.iter().all(|c| readable(*c, &p) == Color::srgba(*c)), "dark: {dark}");
            assert!(colours.iter().all(|c| readable(*c, &crate::design::palette(!dark)) == crate::design::palette(!dark).ink), "dark: {dark}");
        }
    }

    #[test]
    fn source_lines_are_cut_and_show_hidden_characters() {
        let long = "x".repeat(LINE_MAX + 1);
        let rows: Vec<_> = lines(&format!("a\n\n{long}\nb"), 90).iter().map(|(number, row)| (*number, row.len())).collect();
        assert_eq!(rows, [(Some(1), 1), (Some(2), 0), (Some(3), 990), (None, 11), (Some(4), 1)]);
        assert_eq!(lines("a\u{202E}b", 80), [(Some(1), "a\u{FFFD}b".to_owned())]);
    }

    #[test]
    fn a_long_line_of_the_source_goes_on_at_a_word_and_keeps_its_number() {
        let long = "one steep part ".repeat(500);
        let rows = lines(&format!("{long}\nend"), 80);
        assert_eq!(rows.iter().filter_map(|r| r.0).collect::<Vec<_>>(), [1, 2]);
        let (end, parts) = rows.split_last().unwrap();
        assert_eq!((end.1.as_str(), parts.iter().map(|r| r.1.as_str()).collect::<String>()), ("end", long));
        assert!(parts.iter().all(|r| r.1.len() <= LINE_MAX && r.1.ends_with(' ')));
    }

    #[test]
    fn the_rows_of_a_long_line_of_the_source_are_full_at_every_width() {
        let words = "The water is cold and clear, with one steep side. ".repeat(100);
        for size in [(1280.0, 800.0), (720.0, 480.0)] {
            let rt = crate::ui_tests::window_of(size, |s| {
                s.demo_tabs();
                let (key, url) = s.dev_at().map(|(k, u)| (k, u.to_owned())).unwrap();
                s.dev_found(Found::Source(key, url, words.clone()));
            });
            let source = rt.state.pane().and_then(|p| p.source.as_ref()).unwrap();
            let [sheet, row] = ["source-rows", "line-0"].map(|key| rt.presented(key).unwrap().0);
            let width = sheet[2] - 2.0 * space::S6 - numbers_width(1) - space::S7;
            let tall = |words: &str| rune::text::measure(words, &[], CODE, Some(width)).1;
            assert!((row[3] - tall(&source.lines[0].text)).abs() < 1.0, "{size:?}: {row:?}");
            assert!(source.lines.len() > 2);
            for next in source.lines.windows(2) {
                let word = next[1].text.split(' ').next().unwrap();
                assert!(tall(&format!("{}{word}", next[0].text)) > tall(next[0].text.trim_end()), "{size:?}: {word}");
            }
        }
    }
}

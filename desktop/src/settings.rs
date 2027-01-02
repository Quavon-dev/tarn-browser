// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Settings window: its own native window sharing the browser's state, so a change here
//! shows in every browser window at once. A searchable sidebar of sections on the glass, and the
//! section's settings in rounded cards beside it, as in macOS System Settings.

pub mod ai;
mod extensions;
mod find;
mod protection;
pub mod shield_face;
pub mod shield_image;
pub mod small;

pub use find::Found;

use browser_core::shortcuts::CtrlTab;
use rune::{
    Align, Color, Cx, El, Mods, PhysicalInput, PhysicalKeyCode, ScrollSpec, SharedWindowSpec, Side, TextStyle, Tx, WindowOptions, col, el, row, spacer, text,
    text_input,
};

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::keys::{self, Command};
use shield::ShieldLevel;
use store::WebEngine;

use crate::state::{Layout, Section, State, Theme};

// System Settings' own sizes: 13-point text, 44-point rows, 32-point sidebar rows.
const TITLE: TextStyle = TextStyle::new(13.0, 400.0);
const STRONG: TextStyle = TextStyle::new(13.0, 600.0);
const NAV: TextStyle = TextStyle::new(13.0, 400.0);
const ROW_H: f32 = 44.0;

/// Opens Settings on `section`, or brings its window forward when it is already open.
pub fn show(s: &mut State, section: Section, tx: &mut Tx) {
    s.section = section;
    s.want_settings = false;
    s.command = None;
    s.address = None;
    if let Some(w) = s.settings_window.as_ref().filter(|w| !w.is_closed()) {
        w.raise();
        return;
    }
    let spec = SharedWindowSpec::new(crate::state::windows::SETTINGS, "Settings", (860.0, 640.0), view)
        .poll(crate::poll_settings)
        .on_focus(crate::state::windows::focused)
        .on_close(|s, _| {
            s.settings_toast = None;
            s.focused.clone_from(&s.front);
        })
        .options(WindowOptions::default().min_size((680.0, 460.0)).transparent(crate::views::GLASS))
        .titlebar(crate::design::settings_titlebar())
        .centered();
    s.settings_window = Some(tx.open_shared_window(spec));
}

macro_rules! pref_switch {
    ($s:expr, $p:expr, $field:ident) => {
        switch(stringify!($field).into(), $s.prefs.$field, $p, |s: &mut State| s.prefs.$field = !s.prefs.$field)
    };
}

// After the macro it uses.
pub mod browsing;
mod profiles;
mod themes;
pub mod welcome;

const THEMES: &[(Theme, &str)] = &[(Theme::System, "System"), (Theme::Light, "Light"), (Theme::Dark, "Dark")];
const ENGINE_CHOICES: &[(usize, &str)] = &[(0, "DuckDuckGo"), (1, "Startpage"), (2, "Brave Search"), (3, "Ecosia"), (4, "Google"), (5, "Bing")];
const LEVELS: &[(ShieldLevel, &str)] = &[(ShieldLevel::Standard, "Standard"), (ShieldLevel::Strict, "Strict"), (ShieldLevel::Lockdown, "Lockdown")];
const WEB_ENGINES: &[(WebEngine, &str)] = &[(WebEngine::WebKit, "WebKit"), (WebEngine::Chromium, "Chromium")];

fn tile(sec: Section, px: f32) -> El {
    let (icon, colour) = sec.icon();
    el().size(px, px).radius(px * 0.27).fill(rune::hex(colour).unwrap_or(Color::BLACK)).center().child(glyph(icon, px * 0.6, Color::WHITE))
}

fn nav(s: &State, dark: bool, p: &Palette, lead: f32) -> El {
    let q = s.settings_query.text.trim().to_lowercase();
    let search = row()
        .key("settings-search-box")
        .h(30.0)
        .px(space::S4)
        .gap(space::S3)
        .radius(radius::row())
        .fill(p.hover)
        .center_y()
        .child(glyph("search", 14.0, p.ink_faint))
        .child(
            text_input(&s.settings_query, NAV.lh(18.0))
                .key("settings-search")
                .label("Search settings")
                .single_line()
                .grow(1.0)
                .color(p.ink)
                .caret_color(p.accent)
                .placeholder("Search", p.ink_faint)
                .on_edit(|s: &mut State| &mut s.settings_query)
                .on_submit(|s: &mut State, tx: &mut Tx| {
                    let q = s.settings_query.text.trim().to_lowercase();
                    let first = s.settings_found.borrow().as_ref().and_then(|all| find::matching(all, &q).next().cloned());
                    if let Some(sec) = Section::ALL.into_iter().find(|sec| matches(*sec, &q)) {
                        s.section = sec;
                    } else if let Some(hit) = first {
                        find::open(s, &hit, tx);
                    }
                    tx.instant();
                }),
        );
    let mut list = col().gap(space::S1).px(space::S5).py(space::S4);
    for sec in Section::ALL.into_iter().filter(|sec| matches(*sec, &q)) {
        let on = sec == s.section;
        let r = row()
            .key(format!("nav-{}", sec.label()))
            .role("tab")
            .a11y_selected(on)
            .label(sec.label())
            .focusable(true)
            .h(32.0)
            .px(space::S3)
            .gap(space::S4)
            .radius(radius::row())
            .center_y()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.section = sec;
                s.settings_shown = None;
                set_recording(s, None);
                tx.instant();
            })
            .child(tile(sec, 20.0))
            .child(text(sec.label()).font(NAV).color(p.ink));
        list = list.child(if on { r.fill(p.press) } else { r.hover_fill(p.hover) });
    }
    if q.is_empty() {
        s.settings_found.take();
    } else {
        list = list.children(find::rows(s, &q, dark, p));
    }
    let nav = col().key("settings-nav").w(220.0).h_full();
    let nav = nav.gradient(p.backdrop, p.backdrop_to);
    let search = row().w_full().px(space::S5).child(search.grow(1.0).min_w(0.0));
    nav.child(row().h(size::HEADER).pl(lead).window_drag())
        .child(search)
        .child(col().key("settings-nav-list").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(list))
}

fn matches(sec: Section, q: &str) -> bool {
    q.is_empty() || sec.label().to_lowercase().contains(q) || sec.keywords().contains(q)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.draws_dark(cx.system_dark());
    let p = &s.palette(dark);
    crate::tip::prepare(s, cx, dark);
    cx.press_on_return();
    let lead = cx.chrome_insets().leading;
    cx.caption_color(p.ink);
    let section = s.section;
    let mut content = col().key(format!("settings-{}", section.label())).w_full().max_w(640.0).px(space::S7).pb(space::S7).gap(space::S4);
    for b in find::marking(s.settings_shown.clone(), || blocks(s, section, dark, p)) {
        content = content.child(b);
    }
    let title = row().key("settings-title").h(size::HEADER).w_full().center().window_drag().child(text(section.label()).font(STRONG).color(p.ink));
    let root = row()
        .key("window")
        .w_full()
        .h_full()
        .fill(grounds(p).0)
        .child(nav(s, dark, p, lead))
        .child(el().w(1.0).h_full().fill(p.line))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .fill(grounds(p).0)
                .child(title)
                .child(col().grow(1.0).w_full().min_h(0.0).items_center().scroll(ScrollSpec::default()).scroll_edge_fade(space::S7).child(content)),
        )
        .children(crate::toast::view(s, s.settings_toast.as_ref()))
        .children(crate::menus::render(s, p, "settings"));
    crate::outdated::over_bar(s, root)
}

fn blocks(s: &State, section: Section, dark: bool, p: &Palette) -> Vec<El> {
    match section {
        Section::General => {
            let mut general: Vec<El> = protection::card(s, p).into_iter().collect();
            general.extend([
                heading("Default browser", p),
                group(vec![browsing::default_browser(s, p), browsing::localhost_links(s, p)], p),
                heading("Downloads", p),
                group(browsing::downloads(s, p), p),
                heading("Motion", p),
                group(
                    std::iter::once(setting_row("Reduce motion", "", pref_switch!(s, p, reduce_motion).label("Reduce motion"), p))
                        .chain(browsing::haptics(s, p))
                        .collect(),
                    p,
                ),
            ]);
            if cfg!(target_os = "macos") {
                general.extend([
                    heading("Web engine", p),
                    group(
                        vec![setting_row(
                            "New tabs open in",
                            if s.chromium_closed() {
                                s.core.chromium_staleness.get().message()
                            } else {
                                "A tab can switch engines from its menu. Private spaces and Lockdown sites always use WebKit."
                            },
                            dropdown("web-engine", WEB_ENGINES, s.default_engine(), p, |s, v| s.set_default_engine(v)),
                            p,
                        )],
                        p,
                    ),
                ]);
            }
            general
                .extend(folded(s, "developer", "Developer", "The inspector, a developer profile and local servers.", p, || vec![crate::dev::settings(s, p)]));
            general
        }
        Section::Privacy => {
            let level = group(
                vec![setting_row(
                    "Shield level",
                    "Strict blocks trackers and upgrades to HTTPS; Lockdown also turns off JavaScript and keeps nothing.",
                    dropdown("shield", LEVELS, s.shield(), p, |s, v| s.choose_shield(v)),
                    p,
                )],
                p,
            );
            let history = group(
                vec![
                    setting_row("Keep history", "", pref_switch!(s, p, keep_history).label("Keep history"), p),
                    setting_row(
                        "Keep Recently Closed after restart",
                        "Save closed web addresses and titles on this device when history is on.",
                        pref_switch!(s, p, keep_closed).label("Keep Recently Closed after restart"),
                        p,
                    ),
                    setting_row(
                        "Clear history",
                        "The last hour, today or everything. Everything also removes site icons, zoom levels, muted sites, protected sites and hidden elements.",
                        action_button("clear-history", "Clear…", p, |s, tx| crate::menus::more::clear_history(s, "clear-history", tx)),
                        p,
                    ),
                ],
                p,
            );
            let passkeys = {
                let on = browser_core::settings::passkeys(&s.core.disk);
                let flip = switch("passkeys".into(), on, p, move |s| {
                    s.core.disk.set_setting(browser_core::settings::PASSKEYS, if on { "off" } else { "on" }).ok();
                });
                setting_row("Passkeys", browser_core::settings::PASSKEYS_NOTE, flip.label("Passkeys"), p)
            };
            let mut privacy = vec![level];
            privacy.extend(protection::blocking(s, p));
            privacy.extend([heading("History", p), history]);
            privacy.extend(protection::sites(s, p));
            privacy.extend([heading("Sign-in", p), group(vec![passkeys], p)]);
            privacy.extend(protection::passwords(s, p));
            privacy.extend(folded(s, "connections", "Connections Tarn makes", "What Tarn asks for on its own, and from whom.", p, || {
                protection::connections(s, p)
            }));
            privacy
        }
        Section::Profiles => profiles::blocks(s, dark, p),
        Section::Tabs => browsing::tabs(s, p),
        Section::Ai => ai::pane(s, p),
        Section::Search => browsing::search(s, p),
        Section::Shortcuts => vec![shortcuts(s, p)],
        Section::Extensions => extensions::blocks(s, dark, p),
        Section::About => browsing::about(s, p),
        Section::Themes => themes::blocks(s, dark, p),
        Section::Sync => crate::folder_sync::settings(s, p),
    }
}

/// Every shortcut, grouped, with its keys. Click the keys and press new ones; Esc keeps the old.
fn shortcuts(s: &State, p: &Palette) -> El {
    let mode = s.bindings.ctrl_tab();
    let pick = crate::safety::segments("ctrl-tab", &CtrlTab::ALL.map(|m| (m, keys::ctrl_tab_words(m).0)), mode, p, |s, v, _| {
        *s.toast_slot() = None;
        set_recording(s, None);
        s.set_ctrl_tab(v);
    });
    let ctrl_tab = setting_row(browser_core::onboarding::CTRL_TAB, keys::ctrl_tab_words(mode).1, pick, p);
    let mut out = col().w_full().gap(space::S5).child(group(vec![ctrl_tab, browsing::tips(s, p)], p));
    let mut groups: Vec<&str> = keys::specs().map(|k| k.group).collect();
    groups.sort_unstable();
    groups.dedup();
    for g in groups {
        let rows = keys::specs().filter(|k| k.group == g).map(|spec| setting_row(spec.title, "", keycap(s, spec.command, p), p).hover_group()).collect();
        out = out.child(heading(g, p)).child(group(rows, p));
    }
    out
}

/// Starts or ends recording, and lets the menu bar step aside while it lasts.
fn set_recording(s: &mut State, recording: Option<Command>) {
    if s.recording != recording {
        s.recording = recording;
        crate::menubar::refresh(s);
    }
}

fn keycap(s: &State, c: Command, p: &Palette) -> El {
    let recording = s.recording == Some(c);
    let id = keys::spec(c).id;
    let current = s.bindings.get(c).map(keys::label);
    let unset = current.is_none() && !recording;
    let shown = if recording { "Press Keys…".to_owned() } else { current.unwrap_or_else(|| "Add".into()) };
    let changed = s.bindings.get(c).unwrap_or_default() != keys::spec(c).default;
    let cap = row()
        .key(format!("keys-{id}"))
        .role("button")
        .label(format!("Change shortcut for {}", keys::spec(c).title))
        .focusable(true)
        .h(26.0)
        .min_w(72.0)
        .px(space::S4)
        .radius(radius::BUTTON)
        .center()
        .fill(if recording { p.accent.alpha(0.15) } else { p.tile })
        .border(1.0, if recording { p.accent } else { Color::TRANSPARENT })
        .hover_fill(p.press)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            *s.toast_slot() = None;
            set_recording(s, if s.recording == Some(c) { None } else { Some(c) });
            tx.instant();
        })
        // Physical keys, ahead of the keymap and (with the menu's `keys_first`) the menu bar, so
        // the chord being recorded never runs what it is bound to.
        .on_physical_input(move |s: &mut State, ev: &PhysicalInput, tx: &mut Tx| {
            if s.recording != Some(c) {
                return false;
            }
            match *ev {
                PhysicalInput::FocusLost => set_recording(s, None),
                PhysicalInput::Key { key, mods, pressed: true, repeat: false, .. } => {
                    if key == PhysicalKeyCode::Escape && mods == Mods::default() {
                        set_recording(s, None);
                    } else if let Some(k) = keys::from_physical(key, mods) {
                        s.bind(c, &k);
                        set_recording(s, None);
                    } else {
                        return true;
                    }
                }
                _ => return true,
            }
            tx.instant();
            true
        })
        .child(text(shown).font(type_::LABEL).color(if recording { p.accent } else { p.ink }));
    let cap = if unset { cap.group_opacity(0.0, 1.0) } else { cap };
    let mut r = row().gap(space::S2).center_y();
    if changed && !recording {
        r = r.child(
            el().key(format!("reset-{id}"))
                .role("button")
                .label("Reset to default")
                .size(22.0, 22.0)
                .radius(radius::CONTROL)
                .center()
                .hover_fill(p.hover)
                .on_press(move |s: &mut State| s.reset_binding(c))
                .child(glyph("reload", 12.0, p.ink_faint)),
        );
    }
    r.child(spacer()).child(cap)
}

pub fn switch(key: String, on: bool, p: &Palette, flip: impl Fn(&mut State) + 'static) -> El {
    switch_in(key, on, if on { p.accent } else { p.press }, Color::WHITE, p, flip)
}

pub fn switch_in(key: String, on: bool, track: Color, knob: Color, p: &Palette, flip: impl Fn(&mut State) + 'static) -> El {
    el().key(key)
        .role("switch")
        .checked(on)
        .focusable(true)
        .size(38.0, 22.0)
        .radius(11.0)
        .fill(track)
        .on_press(move |s: &mut State| {
            s.haptic(browser_core::haptics::Event::Toggle);
            flip(s);
        })
        .child(el().size(18.0, 18.0).radius(9.0).fill(knob).shadow(1.0, 2.0, p.lift).absolute(if on { 18.0 } else { 2.0 }, 2.0))
}

pub fn setting_row(title: &str, note: &str, control: El, p: &Palette) -> El {
    value_row(title, note, if control.label_ref().is_none() { control.label(title.to_owned()) } else { control }, p)
}

/// A row that shows a value, which a screen reader reads as it is.
pub fn value_row(title: &str, note: &str, value: El, p: &Palette) -> El {
    find::note_row(title, note, row().w_full().min_h(ROW_H).py(space::S3).gap(space::S6).center_y().child(words(title, note, p)).child(value), p)
}

fn words(title: &str, note: &str, p: &Palette) -> El {
    let (short, rest) = brief(note);
    let info = rest.map(|rest| info(title, rest, p));
    let title = row().gap(space::S1).center_y().child(text(title.to_owned()).font(TITLE).color(p.ink)).children(info);
    let note = (!short.is_empty()).then(|| text(short.to_owned()).font(type_::NOTE).color(p.ink_faint).wrap());
    col().grow(1.0).shrink().min_w(0.0).gap(space::S1).child(title).children(note)
}

/// What a note shows, and what waits behind its ⓘ: all after a line break, else the whole note once
/// it is longer than a line and more than a sentence.
fn brief(note: &str) -> (&str, Option<&str>) {
    const LINE: usize = 75;
    match (note.split_once('\n'), note.split_once(". ")) {
        (Some((short, rest)), _) => (short, Some(rest)),
        (None, Some((first, _))) if note.chars().count() > LINE => (&note[..=first.len()], Some(note)),
        _ => (note, None),
    }
}

fn info(title: &str, rest: &str, p: &Palette) -> El {
    let (key, rest) = (format!("info-{title}"), rest.to_owned());
    el().key(key.clone())
        .role("button")
        .label(format!("More about {title}"))
        .focusable(true)
        .size(18.0, 18.0)
        .radius(9.0)
        .center()
        .hover_fill(p.hover)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            crate::menus::open(s, tx, key.clone(), Side::Bottom, Align::Start, 340.0, vec![crate::menus::more::words(rest.clone())], |_, _, _| {});
        })
        .child(glyph("info", 12.0, p.ink_faint))
}

/// A note under a card.
pub fn note(about: &str, words: &str, p: &Palette) -> El {
    let (short, rest) = brief(words);
    let short = text(short.to_owned()).font(type_::NOTE.lh(17.0)).color(p.ink_faint).wrap().shrink().min_w(0.0);
    row().w_full().px(space::S2).gap(space::S2).child(short).children(rest.map(|rest| info(about, rest, p)))
}

/// A row that opens what is seldom changed, and those rows once it is open or a search leads into them.
fn more(s: &State, id: &'static str, title: &str, note: &str, p: &Palette, rows: impl FnOnce() -> Vec<El>) -> Vec<El> {
    let kept = s.settings_open.contains(id);
    let (rows, led) = if kept || find::looking() { find::leads(rows) } else { (Vec::new(), false) };
    let open = kept || led;
    let head = row()
        .key(format!("more-{id}"))
        .role("button")
        .label(title.to_owned())
        .expanded(open)
        .focusable(true)
        .w_full()
        .min_h(ROW_H)
        .py(space::S3)
        .gap(space::S6)
        .center_y()
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.settings_shown = None;
            if open {
                s.settings_open.remove(id)
            } else {
                s.settings_open.insert(id)
            };
            tx.instant();
        })
        .child(words(title, note, p))
        .child(glyph(if open { "chevron-up" } else { "chevron-down" }, 14.0, p.ink_faint));
    std::iter::once(head).chain(rows.into_iter().filter(|_| open)).collect()
}

/// `more` as a card of its own, with whole cards below it.
fn folded(s: &State, id: &'static str, title: &str, note: &str, p: &Palette, blocks: impl FnOnce() -> Vec<El>) -> Vec<El> {
    let mut all = more(s, id, title, note, p, blocks);
    all[0] = group(vec![std::mem::replace(&mut all[0], el())], p).mt(space::S5);
    all
}

/// The page of Settings and the cards on it: white on grey in light, a lighter grey on black in dark.
pub fn grounds(p: &Palette) -> (Color, Color) {
    let lifted = Color::srgba(browser_core::theme::over(crate::design::packed(p.hover), crate::design::packed(p.card)));
    if p.ink.r > 0.5 { (p.card, lifted) } else { (lifted, p.card) }
}

/// A rounded card of rows with hairlines between them, as in System Settings.
pub fn group(rows: Vec<El>, p: &Palette) -> El {
    let mut g = col().w_full().px(space::S5).radius(radius::card()).fill(grounds(p).1).border(0.5, p.line);
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        g = g.child(r);
        if i + 1 < n {
            g = g.child(el().h(0.5).w_full().fill(p.line));
        }
    }
    g
}

/// A heading above a card.
pub fn heading(label: &str, p: &Palette) -> El {
    row().px(space::S2).pt(space::S5).child(text(label.to_owned()).font(STRONG).color(p.ink))
}

/// A plain button at a row's end.
fn action_button(key: impl Into<String>, label: &str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(26.0)
        .px(space::S5)
        .radius(radius::BUTTON)
        .center_y()
        .fill(p.press)
        .hover_fill(p.line)
        .on_press(act)
        .child(text(label.to_owned()).font(TITLE).color(p.ink))
}

/// A row that leads somewhere: icon tile, title, chevron.
fn link_row(key: &str, icon: &'static str, title: &str, note: &str, trailing: &'static str, p: &Palette, go: fn(&mut State)) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .min_h(ROW_H)
        .py(space::S3)
        .gap(space::S4)
        .center_y()
        .on_press(move |s: &mut State, tx: &mut Tx| {
            go(s);
            tx.instant();
        })
        .child(el().size(24.0, 24.0).radius(radius::CONTROL).fill(p.press).center().child(glyph(icon, 14.0, p.ink_muted)))
        .child(words(title, note, p))
        .child(glyph(trailing, 14.0, p.ink_faint))
}

/// A pop-up button: the current choice and the up-down mark; a click opens the system menu of
/// choices under it.
fn dropdown<T: Copy + PartialEq + 'static>(key: &'static str, options: &'static [(T, &'static str)], current: T, p: &Palette, set: fn(&mut State, T)) -> El {
    let label = options.iter().find(|(v, _)| *v == current).map_or("", |(_, l)| *l);
    opener(key, label, p, move |s, tx| crate::menus::choice(key, options, current, set, tx, s))
}

/// The value of a row that opens a menu of others.
fn opener(key: &'static str, label: &str, p: &Palette, open: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(24.0)
        .pl(space::S4)
        .pr(space::S2)
        .gap(space::S2)
        .radius(radius::BUTTON)
        .center_y()
        .hover_fill(p.hover)
        .on_press(open)
        .child(text(label.to_owned()).font(TITLE).color(p.ink))
        .child(glyph("chevrons-up-down", 12.0, p.ink_faint))
}

/// The label stands above the pictures where both do not fit in one line.
fn layout_row(s: &State, p: &Palette) -> El {
    let title = text("Tab mode").font(TITLE).color(p.ink).grow(1.0);
    let line = row().w_full().flex_wrap().py(space::S3).gap(space::S6).center_y().child(title).child(layout_picker(s, p).label("Tab mode"));
    find::note_row("Tab mode", "", line, p)
}

/// The window in small in each tab layout, in the theme in use; the chosen one is outlined.
fn layout_picker(s: &State, p: &Palette) -> El {
    const THUMB: (f32, f32) = (132.0, 82.0);
    let (cards, shown) = (s.theme_cards(), s.shown_theme(p.ink.r > 0.5).active.id.clone());
    let card = cards.iter().find(|c| c.id == shown);
    let thumb = |(layout, label): (Layout, &'static str)| {
        let on = layout == s.layout;
        col()
            .key(format!("layout-{label}"))
            .role("radio")
            .label(label)
            .checked(on)
            .focusable(true)
            .gap(space::S3)
            .items_center()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.set_layout(layout);
                tx.instant();
            })
            .child(framed(THUMB, on, p, card.map(|c| small::window(s, c, layout, THUMB))))
            .child(text(label).font(type_::LABEL).color(if on { p.ink } else { p.ink_faint }))
    };
    let all = [(Layout::Sidebar, "Sidebar"), (Layout::TopTabs, "Tabs on top"), (Layout::Gestures, "Gestures")];
    row().shrink().min_w(0.0).flex_wrap().gap(space::S5).py(space::S4).children(all.map(thumb))
}

/// A picture to choose, ringed once it is the one in use.
fn framed((w, h): (f32, f32), on: bool, p: &Palette, picture: Option<El>) -> El {
    let ring = el().absolute(0.0, 0.0).size(w, h).radius(radius::card()).border(if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.line });
    el().size(w, h).radius(radius::card()).clip_rounded(radius::card()).children(picture).child(ring)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_long_note_shows_its_first_sentence_and_keeps_the_rest_behind_the_mark() {
        let long = format!("Short. {}", "and more ".repeat(12));
        assert_eq!(brief("One. Two."), ("One. Two.", None));
        assert_eq!(brief("Own words.\nThe rest."), ("Own words.", Some("The rest.")));
        assert_eq!(brief(&long), ("Short.", Some(long.as_str())));
    }

    #[test]
    fn a_folded_setting_opens_by_its_row_and_for_a_search_that_leads_to_it() {
        let mut s = fresh();
        s.section = Section::Themes;
        let mut rt = rune::Runtime::new(s, view, (900.0, 4000.0), rune::Env::new(true, 1.0));
        let settle = |rt: &mut rune::Runtime<State>| {
            rt.invalidate();
            (0..60).for_each(|_| _ = rt.frame(1.0 / 60.0));
        };
        let there = |rt: &rune::Runtime<State>| rt.find("corners").is_some();
        settle(&mut rt);
        assert!(!there(&rt));
        for open in [true, false] {
            rt.click("more-look");
            settle(&mut rt);
            assert_eq!(there(&rt), open);
        }
        rt.state.settings_query = rune::TextEdit::new("corners");
        settle(&mut rt);
        rt.click("found-0");
        settle(&mut rt);
        assert!(there(&rt));
        rt.click("more-look");
        settle(&mut rt);
        assert!(!there(&rt), "and it closes again");
    }
}

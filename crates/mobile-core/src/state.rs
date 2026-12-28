// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The parts of the state a `Session` hands its shell, in words and colours ready to draw.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use browser_core::cert_error::{CertError, Problem, Step};
use browser_core::command::{ENGINES, address, bounded_host, display_title, host_of, host_tail, search_label};
use browser_core::effects::Effect;
use browser_core::floating::{self, Floating};
use browser_core::https_page::HttpsPage;
use browser_core::prefs::{self, Switch};
use browser_core::prompts::{self, Prompt};
use browser_core::quick_links;
use browser_core::settings_layout::{Opens, Pane, SECTIONS, in_sections};
use browser_core::sidebar::droppable;
use browser_core::site::{POPUP_RULES, warning_heading, warning_reason, warning_source};
use browser_core::space_card::{self, PROFILE_COLORS};
use browser_core::tab_menu::{Command as TabCommand, Item};
use browser_core::tabs::TabKey;
use browser_core::text::{bounded_message, bounded_origin, bounded_title, bounded_url};
use browser_core::theme::{self, Scheme, Selection, Tokens};
use browser_core::theme_library as library;
use engine::tarn_ext::PageKind;
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::TabKind;

use crate::cards;
use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Session, tab_name};
use crate::shell::{FILTER_SWITCHES, Page, Shell, ViewProps};

/// How a view name of an extension's page starts.
pub(crate) const EXTENSION: &str = "extension:";
pub(crate) const FOUND: usize = 4;
const HOST: usize = 21;

/// A wide New Tab button with the address above it is this design's bar. The Native Shell app starts with the address in the bar.
pub(crate) const PLUS_BAR: Switch = Switch { default: true, ..prefs::PLUS_BAR };

pub const SWITCHES: [(Switch, &str); 10] = [
    (prefs::COMPACT, "Compact"),
    (prefs::HAPTICS, "Haptics"),
    (prefs::REDUCE_MOTION, "Reduce motion"),
    (PLUS_BAR, "New Tab button in the bar"),
    (prefs::LEFT_HANDED, "Left-handed bar"),
    (prefs::SHRINK_BAR, "Bar shrinks while scrolling"),
    (prefs::NEW_TAB_START_PAGE, "New tabs open the start page"),
    (prefs::ORIGINAL_LOGO, "Original logo"),
    (browser_core::quick_links::SHOW, browser_core::quick_links::SHOW_LABEL),
    (library::LIQUID_CLEAR, "Clearer glass"),
];

pub(crate) fn color(c: u32) -> String {
    format!("#{c:08x}")
}

fn page_kind(kind: PageKind) -> &'static str {
    match kind {
        PageKind::Background => "background",
        PageKind::Popup => "popup",
        PageKind::Options => "options",
        PageKind::SidePanel => "side panel",
        PageKind::Offscreen => "offscreen",
    }
}

pub(crate) fn page_name(install: &str, kind: PageKind) -> String {
    format!("{EXTENSION}{install}:{}", page_kind(kind))
}

/// An image's name, which changes with what it shows, for `Session::image`.
fn image(kind: &str, what: &str, uri: &str) -> String {
    let mut hash = DefaultHasher::new();
    uri.hash(&mut hash);
    format!("{kind}:{what}#{:08x}", hash.finish() as u32)
}

/// The name of a site's icon, or its initial with the fill and the ink of its tile.
pub(crate) fn icon<D: Platform>(s: &Shell<D>, url: &str) -> Value {
    let Some(host) = host_of(url) else { return Value::Null };
    if let Some(uri) = s.site_icon(url) {
        return json!(image("icon", &host, &uri));
    }
    let Some(letter) = host.trim_start_matches("www.").chars().next().filter(|c| c.is_alphanumeric()) else { return Value::Null };
    let fill = theme::monogram(&host) << 8 | 0xff;
    json!(format!("letter:{}:{}:{}", letter.to_uppercase(), color(fill), color(theme::on_fill(fill, fill))))
}

/// Whether something of Tarn's own stands in the place of what the view holds.
pub(crate) fn warns(p: &Page) -> bool {
    p.stopped() || p.load_failed
}

/// Whether the page in front waits for an answer.
fn waits<D: Platform>(s: &Shell<D>) -> bool {
    s.active_prompt().is_some() || s.external.is_some() || s.active_ask().is_some()
}

fn light(look: &crate::themes::Look) -> bool {
    look.scheme == Scheme::Light
}

pub(crate) fn empty<D: Platform>(s: &Shell<D>) -> bool {
    s.active_url().is_empty()
}

fn page_tone<D: Platform>(session: &Session<D>) -> Option<u32> {
    let s = &session.shell;
    let key = s.model.active.filter(|_| !s.active_page().is_some_and(warns))?;
    let tone = *session.tones.get(&key)?;
    let dark = s.site_dark() && s.site_level() != Some(ShieldLevel::Lockdown);
    Some(if dark { theme::forced_dark(tone) } else { tone })
}

/// Whether what lies beneath the floating chrome is light, where that is not the theme's own ground.
fn beneath<D: Platform>(session: &Session<D>) -> Option<bool> {
    let s = &session.shell;
    if !session.front.page || session.front.screen == "tabs" {
        return None;
    }
    if empty(s) || s.active_page().is_some_and(warns) {
        let ground = theme::reads_light(session.look.scene.ground(&session.look.tokens));
        return (!s.themes.lake && ground == s.themes.dark).then_some(ground);
    }
    page_tone(session).map(theme::reads_light)
}

/// Lets the theme follow the system, or the page it floats over.
pub(crate) fn follow_look<D: Platform>(session: &mut Session<D>) {
    let s = &session.shell;
    let in_front = session.front.page && session.front.screen != "tabs";
    let grounded = empty(s) || s.active_page().is_some_and(warns);
    let tone = if in_front && !grounded { page_tone(session).map(theme::reads_light) } else { None };
    session.shell.follow_appearance(tone.unwrap_or(session.system_light), in_front && grounded);
    if let Some(look) = session.shell.take_look() {
        session.look = look;
        session.pull = None;
    }
    session.pull.take_if(|pull| pull.from != session.shell.model.space_ix);
}

/// Restarts the click guard when another question comes up.
pub(crate) fn note_question<D: Platform>(session: &mut Session<D>, now: Instant) {
    let about = question(session);
    if session.about != about {
        session.asks += 1;
        // A warning's name is its tab's until it is numbered, so the next one there is another question.
        let name = |about: &String| match about.split_once(' ') {
            Some((warning, _)) => format!("{warning}:{}", session.asks),
            None => about.clone(),
        };
        session.asked = about.as_ref().map(|about| (name(about), now));
        session.about = about;
    }
}

/// Counts the notices, so that a new one is told from the one before it and its offer waits anew.
pub(crate) fn note_notice<D: Platform>(session: &mut Session<D>, now: Instant) {
    let text = session.shell.notice.as_ref();
    if session.noticed.as_ref().map(|(text, ..)| text) != text {
        session.notices += 1;
        session.noticed = text.map(|text| (text.clone(), session.notices, now));
    }
}

pub(crate) fn guarded(prompt: &Prompt) -> bool {
    prompt.is_permission() || prompt.kind == "resend form"
}

fn question<D: Platform>(session: &Session<D>) -> Option<String> {
    let s = &session.shell;
    if session.front.page && session.field.is_none() && !session.shared.is_empty() {
        return Some("spaces:file".into());
    }
    if session.field.is_none()
        && let Some(proposal) = &s.chat.proposal
    {
        return Some(format!("proposal:{}", proposal.id));
    }
    let key = s.model.active?;
    if session.front.page && session.field.is_none() {
        if let Some((_, url)) = &s.external {
            return Some(format!("external:{url}"));
        }
        if let Some(prompt) = s.active_prompt() {
            return Some(format!("prompt:{}:{}", tab_name(key), prompt.id));
        }
        if let Some(ask) = s.active_ask() {
            return Some(format!("extension:{}:{}", ask.install_id, ask.host));
        }
        if let Some(ask) = s.servers_ask() {
            return Some(format!("servers:{}:{}", ask.profile, ask.request));
        }
        let page = s.active_page()?;
        if let Some(cert) = &page.cert {
            let shown = cert.error.exception().map(|e| e.fingerprint).unwrap_or_default();
            return Some(format!("cert:{}:{:?} {shown} {}", tab_name(key), cert.step, cert.error.url));
        }
        if let Some(https) = &page.https {
            return Some(format!("https:{} {}", tab_name(key), https.url));
        }
        if let Some((url, _)) = &page.blocked {
            return Some(format!("blocked:{} {url}", tab_name(key)));
        }
    }
    None
}

pub(crate) fn parts<D: Platform>(session: &Session<D>, change: Change, now: Instant) -> Vec<(&'static str, Value)> {
    if change == Change::Chat {
        return if session.shell.chat.open { vec![("answer", crate::assistant::answer(&session.shell))] } else { Vec::new() };
    }
    if change == Change::Colors {
        return vec![("theme", colors(session))];
    }
    let mut parts = vec![
        ("tabs", tabs(session)),
        ("page", page(session, now)),
        ("bar", bar(session)),
        ("start", start(session)),
        ("calendar", crate::calendar::part(session)),
        ("media", crate::media::part(&session.shell)),
        ("suggestions", suggestions(session)),
        ("theme", colors(session)),
        ("prompts", prompts(session)),
        ("json", crate::page_tools::document(&session.shell)),
    ];
    if change == Change::Data {
        parts.extend([("spaces", spaces(session)), ("settings", settings(session))]);
    }
    parts.extend(crate::tablet::parts(session));
    parts.extend(session.settings.as_ref().map(|open| ("settingsPage", crate::settings_pages::page(session, open))));
    parts.extend(crate::assistant::parts(session));
    parts.extend(session.panel.as_ref().map(|open| ("panel", crate::panels::part(session, open))));
    parts.extend(session.setup.as_ref().and_then(|setup| crate::setup_scenes::part(session, setup)).map(|part| ("setup", part)));
    parts
}

pub(crate) fn tab_row<D: Platform>(s: &Shell<D>, key: TabKey) -> Option<Value> {
    let (tab, url) = (s.model.tab(key)?, s.tab_url(key));
    let still = if key.private || s.pages.get(&key).is_some_and(warns) { None } else { s.stills.get(key) };
    Some(json!({
        "id": tab_name(key),
        "title": s.tab_title(key),
        "host": host_of(&url).unwrap_or_default(),
        "icon": icon(s, &url),
        "still": still.map(|png| image("still", &tab_name(key), &png)),
        "kind": match tab.kind { TabKind::Tile => "tile", TabKind::Pinned => "pinned", TabKind::Ephemeral => "tab" },
        "group": tab.group_id,
        "folder": tab.folder_id,
        "loading": s.pages.get(&key).is_some_and(|p| p.loading),
        "unread": marked(s, key),
        "asleep": !s.model.lifecycle.live().any(|k| k == key),
        "muted": s.tab_muted(key),
        "spoken": tab_spoken(s, tab, key),
        "closes": format!("Close {}", s.tab_title(key)),
    }))
}

/// What a tab's row shows, in words: a sentence for each thing.
fn tab_spoken<D: Platform>(s: &Shell<D>, tab: &store::Tab, key: TabKey) -> String {
    let (title, host) = (s.tab_title(key), host_of(&s.tab_url(key)).unwrap_or_default());
    let muted = s.tab_muted(key);
    let playing = !muted && s.player.shown(&[]).is_some_and(|(k, state)| k == key && state.playing);
    let group = tab.group_id.and_then(|id| s.model.groups.iter().find(|g| g.id == id));
    let folder = tab.folder_id.and_then(|id| s.model.folders.iter().find(|f| f.id == id));
    let said = [
        Some(if host.is_empty() || host == title { format!("{title}.") } else { format!("{title}, {host}.") }),
        (tab.kind == TabKind::Tile).then(|| "Favorite.".to_owned()),
        (tab.kind == TabKind::Pinned).then(|| "Pinned.".to_owned()),
        group.map(|g| format!("In the group {}.", g.name)),
        folder.map(|f| format!("In the folder {}.", f.name)),
        s.pages.get(&key).is_some_and(|p| p.loading).then(|| "Loading.".to_owned()),
        marked(s, key).then(|| "Changed since you last saw it.".to_owned()),
        playing.then(|| "Playing.".to_owned()),
        muted.then(|| "Muted.".to_owned()),
        (!s.model.lifecycle.live().any(|k| k == key)).then(|| "Asleep.".to_owned()),
    ];
    said.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Whether the tab carries the dot of a page that changed while it was away.
fn marked<D: Platform>(s: &Shell<D>, key: TabKey) -> bool {
    s.switch_on(prefs::UNREAD_DOTS) && s.model.unread(key)
}

/// What a drag of the tab does, for those who cannot drag.
pub(crate) fn tab_acts<D: Platform>(s: &Shell<D>, key: TabKey) -> Vec<Value> {
    let Some(tab) = s.model.tab(key) else { return Vec::new() };
    let id = tab_name(key);
    let act = |label: &str, mut call: Value| {
        call["tab"] = json!(id);
        json!({ "label": label, "call": call })
    };
    let kind = |kind: &str| json!({ "do": "drop", "kind": kind });
    let beside = s.model.tabs.iter().filter(|t| (t.kind, t.folder_id, t.group_id) == (tab.kind, tab.folder_id, tab.group_id));
    let beside = beside.map(|t| s.model.key(t)).collect::<Vec<_>>();
    let at = beside.iter().position(|k| *k == key);
    let to = |at: Option<usize>, below: bool| at.and_then(|at| beside.get(at)).map(|k| json!({ "do": "drop", "target": tab_name(*k), "below": below }));
    let mut acts = vec![act("Close Tab", json!({ "do": "close" }))];
    if droppable(&s.model, key, TabKind::Tile) {
        let tile = tab.kind == TabKind::Tile;
        acts.push(if tile { act("Remove from Favorites", kind("tab")) } else { act("Add to Favorites", kind("tile")) });
        acts.push(if tab.kind == TabKind::Pinned { act("Unpin Tab", kind("tab")) } else { act("Pin Tab", kind("pinned")) });
    }
    acts.extend(to(at.and_then(|at| at.checked_sub(1)), false).map(|call| act("Move Back", call)));
    acts.extend(to(at.map(|at| at + 1), true).map(|call| act("Move Forward", call)));
    acts
}

fn group_spoken(name: &str, tabs: usize, collapsed: bool) -> String {
    match (tabs, collapsed) {
        (1, false) => format!("Group {name}, 1 tab."),
        (1, true) => format!("Group {name}, 1 tab, collapsed."),
        (_, false) => format!("Group {name}, {tabs} tabs."),
        (_, true) => format!("Group {name}, {tabs} tabs, collapsed."),
    }
}

fn folder_spoken(name: &str, tabs: usize) -> String {
    if tabs == 1 { format!("Folder {name}, 1 tab.") } else { format!("Folder {name}, {tabs} tabs.") }
}

/// How round the corners are, against those of Tarn's own theme.
fn corners(look: &crate::themes::Look) -> f32 {
    let own = Tokens::DARK.radius;
    let usual = if look.glass.is_some() { theme::Corners::default().apply(own) } else { own };
    look.tokens.radius[1] / usual[1]
}

fn floating_colors<D: Platform>(session: &Session<D>) -> Floating {
    floating_in(session, session.look.tokens)
}

fn floating_in<D: Platform>(session: &Session<D>, own: Tokens) -> Floating {
    let light = light(&session.look);
    let glass = if session.look.clear_glass && own.glass > 0 { 100 } else { own.glass };
    Floating::of(&Tokens { glass, ..own }, light, beneath(session).is_none_or(|b| b == light))
}

/// How much of the page Tarn's fill hides at least, of 255, over dark and over light glass of the system.
const HIDES: [u32; 2] = [0xa6, 0x73];

/// The chrome laid over the system's own glass, which evens out the page by itself. `page` is the tone of the page beneath.
fn on_system_glass(f: &Floating, t: &Tokens, light: bool, page: Option<u32>) -> Floating {
    let least = HIDES[usize::from(light)];
    // Light glass brightens a page and takes on its colour, so there the fill darkens as the page does.
    let dim = page.filter(|_| light).map_or(0., |page| (0.55 * (1. - theme::luminance(page))).min(0.18));
    let laid = |fill: u32| {
        let glass = f.over_system_glass(fill, t, floating::measured(light), light);
        let glass = glass & !0xff | (glass & 0xff).max(least);
        let dimmed = |step: u8| theme::toward(glass, f.text, dim * f32::from(step) / 9.) & !0xff | glass & 0xff;
        (1..=9).rev().map(dimmed).find(|fill| fill & 0xff < 0xff && f.reads_on_system_glass(*fill, t, &floating::measured(light))).unwrap_or(glass)
    };
    // The dark card's own colour greys the page.
    Floating { bar: laid(f.bar), card: laid(if light { f.card } else { f.bar }), ..*f }
}

const PAGES: [u32; 2] = [0xffffffff, 0x000000ff];

/// What a floating card may lie on, seen through its fill.
fn grounds(f: &Floating, pages: [u32; 2]) -> [u32; 2] {
    pages.map(|page| theme::over(f.card, page))
}

/// A stored colour as it reads on a floating card.
fn tints(f: Floating) -> impl Fn(u32) -> String {
    let (grounds, text) = (grounds(&f, PAGES), f.text);
    move |rgb| color(theme::readable(rgb << 8 | 0xff, &grounds, 4.5).unwrap_or(text))
}

fn group_color(g: &store::Group) -> u32 {
    space_card::color_rgb(&g.color, &PROFILE_COLORS).unwrap_or_else(|| browser_core::tabs::group_color(g, &PROFILE_COLORS))
}

fn tabs<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let tint = tints(floating_colors(session));
    let tabs = s.sheet_order().into_iter().filter_map(|(key, _)| tab_row(s, key));
    let tiles = s.model.tabs.iter().filter(|t| t.kind == TabKind::Tile).filter_map(|t| tab_row(s, s.model.key(t)));
    let holds = |held: &dyn Fn(&store::Tab) -> bool| s.model.tabs.iter().filter(|t| held(t)).count();
    json!({
        "active": s.model.active.map(tab_name),
        "count": s.tab_count(),
        "tabs": tabs.collect::<Vec<_>>(),
        "tiles": tiles.collect::<Vec<_>>(),
        "groups": s.model.groups.iter().map(|g| json!({ "id": g.id, "name": g.name, "color": g.color, "tint": tint(group_color(g)), "fill": color(group_color(g) << 8 | 0xff), "icon": g.icon, "collapsed": g.collapsed, "spoken": group_spoken(&g.name, holds(&|t| t.group_id == Some(g.id)), g.collapsed) })).collect::<Vec<_>>(),
        "folders": s.model.folders.iter().map(|f| json!({ "id": f.id, "name": f.name, "icon": f.icon, "parent": f.parent_id, "spoken": folder_spoken(&f.name, holds(&|t| t.folder_id == Some(f.id))) })).collect::<Vec<_>>(),
        "view": prefs::TabView::load(&s.core.disk).key(),
        "canReopen": !s.model.private() && !s.recently_closed().is_empty(),
    })
}

fn spaces<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let tint = tints(floating_colors(session));
    let list = s.spaces().into_iter().map(|item| {
        let space = &s.model.spaces[item.ix].space;
        let rgb = space_card::color_rgb(&space.color, &PROFILE_COLORS);
        let label = if item.burner { "Burner".to_owned() } else if item.private { "Private".to_owned() } else { format!("{} \u{2014} {}", item.name, item.profile) };
        json!({
            "ix": item.ix, "name": item.name, "profile": item.profile, "icon": space.icon, "color": space.color, "tint": rgb.map(&tint), "fill": rgb.map(|rgb| color(rgb << 8 | 0xff)),
            "hidden": space.hidden, "private": item.private, "burner": item.burner, "shown": item.ix == s.model.space_ix,
            "spoken": format!("Space {label}"),
            "label": label,
            "opens": crate::settings_pages::space_page(&s.model.spaces[item.ix]),
        })
    });
    let new = s.can_add_space().then(|| json!({ "label": "New Space", "glyph": "plus", "opens": "space:new" }));
    let note = crate::settings_pages::profiles::SHARED;
    json!({ "spaces": list.collect::<Vec<_>>(), "canAdd": s.can_add_space(), "new": new, "note": note, "private": cards::enter_private(s), "leave": cards::leave_private(s), "menu": crate::settings_pages::space_menu(s) })
}

type Mode = (&'static str, &'static str, &'static str);
const PRIVATE: Mode = ("Private", "hand", "Private space: deleted when you close it");

pub(crate) fn mode<D: Platform>(s: &Shell<D>) -> Option<Mode> {
    if s.in_burner() { Some(("Burner", "flame", "Burner tab: nothing is kept after it closes")) } else { s.model.private().then_some(PRIVATE) }
}

fn shield<D: Platform>(s: &Shell<D>, warned: bool, on_glass: bool) -> Value {
    let (level, private, stopped) = (s.site_level(), s.model.private(), s.site_shield_total());
    let raised = matches!(level, Some(ShieldLevel::Strict | ShieldLevel::Lockdown));
    let glyph = match (s.in_burner(), raised) {
        (true, _) => "flame",
        (false, true) => "shield-check",
        (false, false) => "shield",
    };
    // Its own colour does not read on a sidebar's glass.
    let tint = if raised && !private && !(s.sidebar_layout && on_glass) { "shield" } else { "muted" };
    let kind = mode(s).map(|(name, ..)| format!("{name}, ")).unwrap_or_default();
    let count = if stopped > 0 { format!(", {stopped} stopped on this site") } else { String::new() };
    let level = level.map_or("Shield", ShieldLevel::label);
    json!({ "glyph": glyph, "tint": tint, "label": format!("{}Shield: {kind}{level}{count}", if warned { "Not Secure, " } else { "" }) })
}

/// How a screen reader names an address.
pub(crate) fn spoken(host: &str, warned: bool) -> String {
    if warned { format!("Address: Not Secure, {host}") } else { format!("Address: {host}") }
}

/// Whether the page behind the address field is blurred.
fn blurs<D: Platform>(session: &Session<D>) -> bool {
    session.look.glass.is_some() && (session.frosts || !session.look.clear_glass) && !session.opaque
}

/// The floating address field's fill where it may lie on glass that Tarn draws, and on the system's own.
fn address_glass<D: Platform>(session: &Session<D>) -> Option<(u32, u32)> {
    let light = light(&session.look);
    let (bar, inks, secure, blurs) =
        (floating_colors(session).bar, [fixed(&session.look.tokens, light).base.text], session.shell.page_secure(), blurs(session));
    floating::address(bar, light, &inks, secure, blurs).zip(floating::address_on_system_glass(bar, light, &inks, secure, blurs))
}

/// What lies raised in a sidebar or toolbar: the tab in front and the address field, on glass with one fill.
fn raised<D: Platform>(session: &Session<D>) -> [u32; 2] {
    let (t, light, f) = (&session.look.tokens, light(&session.look), floating_colors(session));
    let (own, solid) = (fixed(t, light).base, floating::raised(t, light));
    if session.look.glass.is_none() || f.bar & 0xff == 0xff {
        return solid;
    }
    let pane = floating::tab_pane(drawn_field(light), f.bar, &floating::ANY_PAGE, &[own.text, f.text, f.muted], &[own.hover, own.pressed, own.control]);
    let Some(pane) = pane.filter(|pane| pane & 0xff < 0xff) else { return solid };
    [pane, if session.shell.page_secure() && blurs(session) { pane } else { solid[1] }]
}

fn bar<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let url = url::Url::parse(&s.active_url()).ok();
    let host = url.as_ref().map(|url| address(url).0).unwrap_or_default();
    let warned = s.page_not_secure();
    let page = s.active_page();
    let lockdown = (s.site_level() == Some(ShieldLevel::Lockdown)).then_some("Lockdown");
    let label = std::iter::once(spoken(&host, warned).as_str()).chain(mode(s).map(|(name, ..)| name)).chain(lockdown).collect::<Vec<_>>().join(", ");
    let glass = if s.sidebar_layout { raised(session)[1] & 0xff < 0xff } else { address_glass(session).is_some() };
    json!({
        "host": host,
        "shortHost": host_tail(&host, if warned { HOST - 2 } else { HOST }),
        "label": label,
        "warning": warned.then_some("Not Secure"),
        "glass": glass,
        "mode": mode(s).map(|(name, ..)| name),
        "shield": shield(s, warned, glass),
        "tabs": s.tab_count(),
        "tabsLabel": format!("Tabs, {} open", s.tab_count()),
        "loading": page.is_some_and(|p| p.loading),
        "back": page.is_some_and(|p| p.back),
        "forward": page.is_some_and(|p| p.forward),
        "plus": s.switch_on(PLUS_BAR),
        "leftHanded": s.switch_on(prefs::LEFT_HANDED),
        "shrinks": s.switch_on(prefs::SHRINK_BAR),
        "folded": session.folded,
        "atEnd": session.at_end,
        "tip": crate::tips::part(session),
        "swipes": crate::tips::swiped(session),
        "beside": crate::tips::beside(s),
        "burner": !s.in_burner() && !D::private_process(),
        "share": s.share_url().is_some(),
    })
}

fn page<D: Platform>(session: &Session<D>, now: Instant) -> Value {
    let s = &session.shell;
    let (url, page) = (s.active_url(), s.active_page());
    let hung = s.hung(now) && page.is_none_or(|p| p.error.is_none());
    let level = s.site_level();
    let blocking = !s.site_paused();
    let stopped = s.site_shield_total();
    let site = s.active_host().map(|host| {
        let (choices, line) = cards::level(s, &host);
        json!({
            "host": bounded_host(&host),
            "about": s.site_about(),
            "blocking": blocking,
            "stopped": browser_core::shield_card::thousands(stopped.max(0) as u64),
            "note": if blocking { "trackers and ads stopped here" } else { "Blocking is off on this site" },
            "popups": POPUP_RULES.iter().find(|(rule, _)| *rule == s.site_popups()).map(|(_, name)| *name),
            "popupRules": POPUP_RULES.map(|(_, name)| name),
            "connection": cards::connection(s),
            "choices": choices,
            "line": line,
            "permissions": cards::permissions(s),
            "settings": { "label": "Site Settings\u{2026}", "opens": format!("settings:site:{host}") },
            "clear": { "label": "Clear Site Data\u{2026}", "call": { "do": "siteClear", "about": s.site_about() } },
            "privacy": { "label": "Privacy Settings\u{2026}", "opens": "settings:privacy" },
        })
    });
    json!({
        "tab": s.model.active.map(tab_name),
        "url": url,
        "title": s.model.active.map(|k| s.tab_title(k)),
        "icon": icon(s, &url),
        "empty": url.is_empty(),
        "loading": page.is_some_and(|p| p.loading),
        "secure": s.page_secure(),
        "warning": s.page_not_secure().then_some("Not Secure"),
        "trusted": s.active_cert_excepted().then_some("Not secure \u{2014} you trusted this site's certificate"),
        "error": page.and_then(|p| p.error.as_ref()).map(|e| cards::failed(e)),
        "hung": hung.then(cards::hung),
        "reader": s.offers_reader(),
        "shareable": s.share_url().is_some(),
        "picking": picking(s),
        "held": session.held.as_ref().map(crate::held::Held::shown),
        "size": crate::page_tools::size(s),
        "zoom": page.map_or(1., |p| if p.zoom > 0. { p.zoom } else { 1. }),
        "dark": s.site_dark(),
        "muted": s.model.active.filter(|k| s.can_mute(*k)).map(|k| s.tab_muted(k)),
        "tone": page_tone(session).map(color),
        "level": level.map(ShieldLevel::as_str),
        "levels": levels(),
        "site": site,
        "private": s.model.private(),
        "mode": mode(s).map(named),
        "cover": mode(s).or_else(|| s.transfers.iter().any(|t| t.private).then_some(PRIVATE)).map(named),
        "split": s.shown_split().filter(|_| s.wide && !s.sidebar_layout).map(|split| crate::tablet::panes(s, split)),
    })
}

fn named((name, glyph, note): Mode) -> Value {
    json!({ "name": name, "glyph": glyph, "note": note })
}

/// What to do while the page waits for a tap on one of its elements, and how to stop.
fn picking<D: Platform>(s: &Shell<D>) -> Option<Value> {
    use browser_core::capture::{ELEMENT_HINT_TOUCH, ZAP_HINT_TOUCH};
    let hint = s.picking.map(|_| ZAP_HINT_TOUCH).or(s.capturing.as_ref().map(|_| ELEMENT_HINT_TOUCH))?;
    Some(json!({ "label": hint, "stop": { "label": "Cancel", "call": { "do": "pickCancel" } } }))
}

fn levels() -> Value {
    json!([ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown].map(|l| json!({ "id": l.as_str(), "name": l.label() })))
}

/// The quick links in their order, then the favourites and pinned tabs that show another address.
fn tiles<D: Platform>(s: &Shell<D>) -> Vec<Value> {
    let profile = s.model.profile();
    let links_shown = if s.switch_on(browser_core::quick_links::SHOW) { s.core.quick_links(profile) } else { Default::default() };
    let links = links_shown.iter().enumerate().map(|(ix, link)| {
        json!({
            "label": link.label(), "host": host_of(&link.url).unwrap_or_default(), "icon": icon(s, &link.url), "link": ix,
            "call": { "do": "link", "url": link.url },
        })
    });
    let mut listed: std::collections::HashSet<String> = links_shown.iter().map(|link| link.url.clone()).collect();
    let pins = browser_core::sidebar::all_start_favourites(&s.model).into_iter().filter_map(|key| {
        let url = s.tab_url(key);
        (url.is_empty() || listed.insert(url.clone())).then(|| {
            json!({
                "label": s.tab_title(key), "host": host_of(&url).unwrap_or_default(), "icon": icon(s, &url), "tab": tab_name(key),
                "call": { "do": "activate", "tab": tab_name(key) },
            })
        })
    });
    links.chain(pins).collect()
}

fn start<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let look = &session.look;
    let scene = &look.scene;
    let ground = json!({
        "shown": empty(s),
        "lake": s.themes.lake,
        "backdrop": {
            "layers": scene.layers.len(),
            "ground": color(scene.ground(&look.tokens)),
            "moves": scene.moves() && session.moves(),
            "touches": scene.takes_input(!session.moves()),
            "strength": scene.strength(),
            "every": scene.period().as_millis() as u64,
        },
    });
    if !empty(s) {
        return ground;
    }
    let page = json!({
        "note": mode(s).map(|(name, glyph, note)| json!({ "name": name, "glyph": glyph, "note": note })),
        "tiles": tiles(s),
        "servers": crate::settings_pages::servers(s),
        "canEditLinks": s.core.quick_links_editable(s.model.profile()),
        "ink": color(match s.sidebar_layout {
            _ if s.themes.lake => 0xffffffff,
            true => scene.ink(&look.tokens),
            false => scene.ink_on_wash(&look.tokens),
        }),
    });
    with(ground, page)
}

pub(crate) fn with(mut part: Value, more: Value) -> Value {
    if let (Value::Object(part), Value::Object(more)) = (&mut part, more) {
        part.extend(more);
    }
    part
}

fn row(id: String, icon: Value, glyph: &str, label: String, detail: String) -> Value {
    json!({ "id": id, "icon": icon, "glyph": glyph, "label": label, "detail": detail })
}

fn suggestions<D: Platform>(session: &Session<D>) -> Value {
    let (s, Some(field)) = (&session.shell, &session.field) else { return json!({ "open": false }) };
    let blank = field.text.trim().is_empty();
    let history = |(ix, h): (usize, &store::HistoryEntry)| {
        row(format!("h{ix}"), icon(s, &h.url), "globe", display_title("", &h.title, &h.url), host_of(&h.url).unwrap_or_default())
    };
    let answers = browser_core::palette::answers(&field.text).into_iter().take(1).enumerate();
    let mut at = 0;
    let sections = field.sections.iter().filter(|_| blank).map(|(section, rows)| {
        let rows = rows.iter().map(|entry| {
            use browser_core::palette::Item as I;
            let (glyph, icon) = match &entry.item {
                I::Tab(id) => ("globe", icon(s, &s.tab_url(TabKey { private: s.model.private(), id: *id }))),
                I::Bookmark(url) | I::History(url) => ("globe", icon(s, url)),
                I::Command(_) => ("sparkles", Value::Null),
            };
            at += 1;
            row(format!("s{}", at - 1), icon, glyph, entry.label.clone(), entry.detail.clone())
        });
        let rows = rows.collect::<Vec<_>>();
        json!({ "title": section.title(), "rows": rows })
    });
    let (does, glyph) = s.first_row(&field.text);
    let sections = if s.sidebar_layout { crate::tablet::sections(s, field) } else { sections.collect() };
    json!({
        "open": true,
        "new": field.new,
        "text": field.text,
        "select": [field.select.0, field.select.1],
        "blank": blank,
        "rows": field.rows.iter().take(FOUND).enumerate().map(history).collect::<Vec<_>>(),
        "answers": answers.map(|(ix, a)| row(format!("a{ix}"), Value::Null, "sparkles", a.label, browser_core::palette::ANSWER_DETAIL.into())).collect::<Vec<_>>(),
        "sections": sections,
        "tiles": blank.then(|| tiles(s)),
        "go": (!blank && !(s.sidebar_layout && browser_core::palette::listing(&field.text))).then(|| json!({ "label": field.text.trim(), "does": does, "glyph": glyph })),
        "canEditUrl": field.text.is_empty() && !field.new && !empty(s),
        "rejected": field.rejected,
        "rejectedNote": browser_core::palette::INVALID_ADDRESS,
        "hint": "Search or enter address",
    })
}

/// The white the design lays on glass for what lies raised on it.
fn drawn_field(light: bool) -> u32 {
    if light { 0xffffff6b } else { 0xffffff17 }
}

/// The field on a floating card: the drawn white, thinner where the card's text would not read on it over some page.
fn floating_field(f: &Floating, pages: [u32; 2], light: bool, inks: &[u32]) -> u32 {
    readable_fill(f, pages, drawn_field(light), inks)
}

/// The tiles and rows on a floating card, a shade darker than a light card and lighter than a dark one.
fn floating_tile(f: &Floating, pages: [u32; 2], light: bool) -> u32 {
    readable_fill(f, pages, if light { 0x0000000f } else { 0xffffff17 }, &[f.text])
}

fn readable_fill(f: &Floating, pages: [u32; 2], drawn: u32, inks: &[u32]) -> u32 {
    let reads = |fill: u32| grounds(f, pages).iter().all(|card| inks.iter().all(|ink| theme::contrast(*ink, theme::over(fill, *card)) >= 4.5));
    (0..=drawn & 0xff).rev().map(|alpha| drawn & 0xffffff00 | alpha).find(|fill| reads(*fill)).unwrap_or(0)
}

struct Fixed {
    base: &'static Tokens,
    surface: u32,
    chip: u32,
    warning: u32,
    danger: u32,
    success: u32,
    shield: u32,
}

fn fixed(tokens: &Tokens, light: bool) -> Fixed {
    let pick = |dark: u32, bright: u32| if light { bright } else { dark };
    Fixed {
        base: if light { &Tokens::LIGHT } else { &Tokens::DARK },
        surface: theme::secure_fill(tokens, light, |t| t.surface),
        chip: theme::secure_fill(tokens, light, |t| t.panel_nav),
        warning: pick(theme::WARNING_DARK, theme::WARNING_LIGHT),
        danger: pick(theme::DANGER_DARK, theme::DANGER_LIGHT),
        success: pick(theme::SUCCESS_DARK, theme::SUCCESS_LIGHT),
        shield: pick(theme::SHIELD_RAISED_DARK, theme::SHIELD_RAISED_LIGHT),
    }
}

fn colors<D: Platform>(session: &Session<D>) -> Value {
    let (look, own) = (&session.look, &session.look.tokens);
    // Security surfaces keep the colours of the space shown while a swipe pulls in the next.
    let t = &session.pull.as_ref().map_or(*own, |pull| own.blend(&pull.to, pull.share));
    let light = light(look);
    let beneath = beneath(session);
    let matched = beneath.is_none_or(|b| b == light);
    let (f, kept) = (floating_in(session, *t), floating_colors(session));
    let (glassy, glass) = (on_system_glass(&f, t, light, page_tone(session)), floating::measured(light));
    let fixed = fixed(own, light);
    let [tab, solid] = floating::raised(own, light);
    let (address, system) = address_glass(session).unwrap_or((solid, solid));
    let (ink, soft) = (fixed.base.text, fixed.base.muted);
    let clear = if look.glass.is_some() { floating::wanted(own, matched) } else { 1. };
    let guarded = |fill: u32, inks: &[u32]| {
        let own = (fill & 0xff) as f32 / 255.;
        let wanted = if own < 1. { own.max(clear) } else { clear };
        color(floating::guarded(fill, fixed.surface, wanted, inks, &[fixed.base.control]))
    };
    let gradient = |g: &theme::Gradient| json!({ "angle": g.angle, "from": color(g.from), "to": color(g.to) });
    json!({
        "light": light,
        "over": beneath.map(|b| if b { "light" } else { "dark" }),
        "font": look.font,
        "glass": look.glass.is_some(),
        "clearGlass": look.clear_glass,
        "seeThrough": look.see_through,
        "compact": look.compact,
        "reduceMotion": !session.moves(),
        "haptics": look.haptics,
        "radius": { "small": t.radius[0], "row": t.radius[1], "group": t.radius[2], "tile": t.radius[3], "panel": t.radius[4], "card": t.radius[5], "control": t.control_radius, "share": corners(look) },
        "searchEffect": (look.search_effect.kind != Effect::None)
            .then(|| json!({ "color": color(look.search_effect.color(0).unwrap_or(u32::MAX) | 0xff), "every": (1000. / look.search_effect.kind.fps()) as u64 })),
        "shadow": t.shadow,
        "backdrop": gradient(&t.backdrop),
        "wash": (!session.shell.sidebar_layout).then(|| json!({ "angle": theme::WASH_ANGLE, "colors": t.wash().map(color) })),
        "colors": {
            "surface": color(t.surface), "surfaceEdge": color(t.surface_edge), "page": color(t.page), "panel": color(t.panel), "panelRow": color(t.panel_row),
            "control": color(t.control), "raised": color(t.raised), "group": color(t.group), "pressed": color(t.pressed), "hairline": color(t.hairline),
            "selected": color(t.selected), "well": color(t.well), "ring": color(t.ring), "text": color(t.text), "muted": color(t.muted), "faint": color(t.faint),
            "accent": color(t.accent), "accentText": color(t.accent_text()), "onAccent": color(t.on_accent()),
            "banner": floating::banner(own).map(color),
        },
        "floating": { "bar": color(f.bar), "card": color(f.card), "text": color(f.text), "muted": color(f.muted), "label": color(f.label), "selected": color(f.selected), "raised": color(tab), "lifted": color(raised(session)[0]), "field": color(floating_field(&f, PAGES, light, &[f.text, f.muted])), "tile": color(floating_tile(&f, PAGES, light)) },
        "onGlass": { "address": color(system), "bar": color(glassy.bar), "card": color(glassy.card), "field": color(floating_field(&glassy, glass, light, &[f.text, f.muted])), "tile": color(floating_tile(&glassy, glass, light)) },
        "secure": {
            "surface": color(fixed.surface), "chip": color(fixed.chip), "text": color(ink), "muted": color(soft), "faint": color(fixed.base.faint),
            "control": color(fixed.base.control), "hairline": color(fixed.base.hairline), "pressed": color(fixed.base.pressed), "accent": color(fixed.base.accent),
            "accentText": color(fixed.base.accent_text()), "onAccent": color(theme::ON_ACCENT), "warning": color(fixed.warning), "danger": color(fixed.danger),
            "notSecure": color(if light { theme::NOT_SECURE_LIGHT } else { theme::NOT_SECURE_DARK }),
            "success": color(fixed.success), "shield": color(fixed.shield),
        },
        "panels": {
            "bar": guarded(kept.bar, &[ink, soft]),
            "address": color(address),
            "addressSolid": color(solid),
            "menu": guarded(kept.card, &[ink, soft, fixed.warning]),
            "site": guarded(fixed.surface, &[ink, soft, fixed.warning]),
            "question": guarded(fixed.surface, &[ink, soft, fixed.base.accent_text()]),
            "warning": guarded(fixed.surface, &[ink, soft, fixed.base.accent_text(), fixed.warning, fixed.danger]),
        },
    })
}

/// Whether Settings lists the section here: the assistant only in a saved profile that is not at Lockdown.
pub(crate) fn offered<D: Platform>(s: &Shell<D>, opens: Opens) -> bool {
    match opens {
        Opens::Pane(Pane::Ai) => s.model.profile().is_some_and(|(private, _)| !private) && !s.in_burner() && s.default_level() != ShieldLevel::Lockdown,
        _ => true,
    }
}

fn settings<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let disk = &s.core.disk;
    let selection = Selection::load(disk);
    let accent = prefs::accent_choice(disk);
    let own = s.themes.active.parsed.tokens.accent >> 8;
    let sample = |t: &Tokens| json!([t.backdrop.from, t.surface, t.accent, t.text].map(color));
    let week = s.model.profile().and_then(|(private, id)| {
        let store = s.core.store(private);
        let name = if private { "Private".to_owned() } else { engine::view_policy::title(&store.profile(id).ok()?.name) };
        let card = browser_core::shield_card::read(store, id, private, name, browser_core::now())?;
        let stopped = if private { 0 } else { browser_core::shield_card::day_totals(&card.week).iter().map(|(_, n)| n).sum::<i64>() };
        Some(json!({ "name": card.name, "stopped": browser_core::shield_card::thousands(stopped.max(0) as u64), "note": "trackers and ads stopped this week" }))
    });
    json!({
        "profile": week,
        "sections": SECTIONS.iter().filter(|section| offered(s, section.opens)).map(|section| json!({
            "name": section.name,
            "glyph": if section.glyph == "refresh-cw" { "reload" } else { section.glyph },
            "color": color(section.color << 8 | 0xff),
            "opens": match section.opens { Opens::Pane(pane) => format!("{pane:?}").to_ascii_lowercase(), Opens::About => "about".into(), Opens::Shortcuts => "shortcuts".into() },
        })).collect::<Vec<_>>(),
        "level": s.default_level().as_str(),
        "levels": levels(),
        "levelsNote": s.levels_note(),
        "filters": FILTER_SWITCHES.map(|(key, name, _)| json!({ "key": key, "name": name, "on": s.filter_switch(key) })),
        "filterUpdates": { "key": shield::update::SETTING, "on": s.filter_updates(), "status": s.filter_status(), "note": s.lists_note() },
        "engines": ENGINES.iter().map(|e| e.name).collect::<Vec<_>>(),
        "engine": s.search_engine(),
        "switches": SWITCHES.iter().map(|(switch, name)| json!({ "key": switch.key, "name": name, "on": s.switch_on(*switch) })).collect::<Vec<_>>(),
        "glass": library::glass_on(disk),
        "themes": library::offers(disk).iter().map(|o| json!({
            "name": o.name, "chosen": o.chosen(&selection), "dark": o.dark.as_ref().map(|(_, t)| sample(t)), "light": o.light.as_ref().map(|(_, t)| sample(t)),
        })).collect::<Vec<_>>(),
        "accents": std::iter::once((prefs::THEME_ACCENT, own)).chain(prefs::ACCENTS).enumerate()
            .map(|(ix, (name, c))| json!({ "name": name, "color": color(c << 8 | 0xff), "chosen": ix == accent })).collect::<Vec<_>>(),
        "spaceTheme": s.themes.space.is_some(),
    })
}

fn button(label: &str, main: bool, guarded: bool, mut call: Value, id: &str) -> Value {
    call["id"] = json!(id);
    cards::act(label, main, guarded, call)
}

fn line(style: &str, words: impl Into<String>) -> Value {
    json!({ "style": style, "text": words.into() })
}

struct Card<'a> {
    id: &'a str,
    kind: &'a str,
    glyph: &'a str,
    tint: &'a str,
    title: String,
    site: String,
}

impl Card<'_> {
    fn with(self, alarms: bool, lines: Vec<Value>, fields: Vec<Value>, lasts: bool, buttons: Vec<Value>) -> Value {
        let said = [json!(self.title), json!(self.site)].into_iter().chain(lines.iter().map(|line| line["text"].clone()));
        let spoken = said.filter_map(|text| text.as_str().filter(|text| !text.is_empty()).map(str::to_owned)).collect::<Vec<_>>().join("\n");
        json!({
            "id": self.id, "kind": self.kind, "spoken": spoken, "alarms": alarms, "glyph": self.glyph, "tint": self.tint, "title": self.title, "site": self.site,
            "lines": lines, "fields": fields, "lasts": lasts, "buttons": buttons,
        })
    }
}

fn prompt_card(id: &str, prompt: &Prompt, remembers: bool) -> Value {
    let kind = prompt.kind.as_str();
    let answer = |accept: bool| json!({ "do": "answer", "accept": accept });
    let glyph = if matches!(kind, "alert" | "confirm" | "text") { "info" } else { browser_core::glyphs::glyph(kind) };
    let tint = if kind == "resend form" { "warning" } else { "accent" };
    let mut lines = Vec::new();
    if kind == "credentials" {
        lines.extend(prompt.realm.as_deref().and_then(prompts::realm).map(|text| line("text", text)));
        lines.extend(prompt.insecure.then(|| line("warning", "This connection is not secure: the password would be sent unencrypted.")));
    }
    let said = prompt.message.as_deref().map(bounded_message).filter(|m| !m.is_empty());
    lines.extend(said.map(|m| line("page", m)).or_else(|| prompts::meaning(kind).map(|m| line("text", m))));
    let fields = match kind {
        "text" => vec![json!({ "name": "text", "label": "Answer", "value": prompt.default.as_deref().unwrap_or_default(), "secret": false })],
        "credentials" => vec![
            json!({ "name": "user", "label": "User name", "value": "", "secret": false }),
            json!({ "name": "password", "label": "Password", "value": "", "secret": true }),
        ],
        _ => Vec::new(),
    };
    let wait = guarded(prompt);
    let buttons = match kind {
        "alert" => vec![button("OK", true, false, answer(true), id)],
        "credentials" => vec![button("Cancel", false, false, answer(false), id), button("Sign In", true, false, answer(true), id)],
        "resend form" => vec![button("Send Again", false, true, answer(true), id), button("Cancel", true, false, answer(false), id)],
        _ if wait => vec![button("Don\u{2019}t Allow", false, false, answer(false), id), button("Allow", true, true, answer(true), id)],
        _ => vec![button("Cancel", false, false, answer(false), id), button("OK", true, false, answer(true), id)],
    };
    let card = Card { id, kind, glyph, tint, title: prompts::title(kind).to_owned(), site: prompts::asker(&prompt.origin, prompt.top_origin.as_deref()) };
    card.with(prompts::alarms(kind, prompt.insecure), lines, fields, remembers, buttons)
}

fn cert_card(id: &str, page: &browser_core::cert_error::CertPage, may_continue: bool, device: &str) -> Value {
    let cert = &page.error;
    let (step, revoked) = (page.shown(may_continue), cert.problem == Problem::Revoked);
    let tint = if revoked { "danger" } else { "warning" };
    let to = |step: &str| json!({ "do": "cert", "step": step });
    if step == Step::Confirm {
        let card = Card {
            id,
            kind: "certificate",
            glyph: "key-round",
            tint,
            title: format!("Trust the certificate of {}?", cert.site()),
            site: "In this profile only".into(),
        };
        let lines = vec![line("text", cert.confirm_message()), line("note", "Tarn then asks for your fingerprint, face or screen lock.")];
        let buttons = vec![button("Trust Certificate", false, true, json!({ "do": "trust" }), id), button("Cancel", true, false, to("details"), id)];
        return card.with(true, lines, Vec::new(), false, buttons);
    }
    let open = step == Step::Details;
    let mut lines = vec![line("text", cert.reason(device))];
    lines.extend((!revoked).then(|| line("text", CertError::WARNING)));
    let toggle = if open { button("Hide Details", false, false, to("summary"), id) } else { button("Details", false, false, to("details"), id) };
    let card = Card { id, kind: "certificate", glyph: "triangle-alert", tint, title: cert.heading().to_owned(), site: cert.site() };
    let mut card = card.with(true, lines, Vec::new(), false, vec![toggle, button("Go Back", true, false, json!({ "do": "leave" }), id)]);
    if open {
        let date = |at: i64| browser_core::shield_card::date(at);
        let details = cert.details();
        card["details"] = json!({
            "title": match details.len() {
                0 => "The site sent no certificate Tarn could read.".to_owned(),
                1 => "Certificate".to_owned(),
                n => format!("Certificate chain ({n})"),
            },
            "certificates": details.into_iter().map(|d| json!({
                "copy": { "do": "copyFingerprint", "fingerprint": d.fingerprint },
                "subject": d.subject, "organization": d.organization, "issuer": d.issuer, "names": d.names,
                "valid": format!("{} to {}", date(d.not_before), date(d.not_after)), "fingerprint": d.fingerprint,
            })).collect::<Vec<_>>(),
            "go": may_continue.then(|| button(&cert.continue_label(), false, false, to("confirm"), id)),
        });
    }
    card
}

fn card<D: Platform>(session: &Session<D>, id: &str) -> Option<Value> {
    let s = &session.shell;
    let device = if s.wide { "device" } else { "phone" };
    let (kind, _) = id.split_once(':')?;
    let page = s.active_page();
    Some(match kind {
        "external" => {
            let (_, url) = s.external.as_ref()?;
            let call = |accept: bool| json!({ "do": "external", "accept": accept });
            let glyph = browser_core::glyphs::glyph(kind);
            let card = Card { id, kind, glyph, tint: "accent", title: prompts::title(kind).to_owned(), site: prompts::app_asker(s.external_origin.as_deref()) };
            let buttons = vec![button("Cancel", false, false, call(false), id), button("Open", true, true, call(true), id)];
            card.with(false, vec![line("page", bounded_url(url))], Vec::new(), false, buttons)
        }
        "spaces" => {
            let (profile, name) = browser_core::space_share::target(&s.model, &s.core.disk)?;
            let plan = browser_core::space_share::plan(&s.core.disk, profile, &name, &session.shared);
            let call = |accept: bool, update: bool| json!({ "do": "spaces", "accept": accept, "update": update });
            let mut buttons = vec![button("Cancel", false, false, call(false, false), id)];
            buttons.extend(plan.updates.then(|| button(plan.update, false, false, call(true, true), id)));
            buttons.push(button(plan.add, true, false, call(true, false), id));
            let card = Card { id, kind, glyph: "globe", tint: "accent", title: plan.title, site: String::new() };
            card.with(false, vec![line("text", plan.detail)], Vec::new(), false, buttons)
        }
        "proposal" => {
            let asks = s.proposal_asks()?;
            let call = |accept: bool| json!({ "do": "proposal", "accept": accept });
            let card = Card { id, kind, glyph: "sparkles", tint: "accent", title: asks.title.to_owned(), site: String::new() };
            let buttons = vec![button("Cancel", false, false, call(false), id), button(asks.act, true, false, call(true), id)];
            card.with(false, vec![line("text", asks.detail)], Vec::new(), false, buttons)
        }
        "prompt" => {
            let prompt = s.active_prompt()?;
            prompt_card(id, prompt, s.remembers(prompt))
        }
        "extension" => {
            let ask = s.active_ask()?;
            let call = |accept: bool| json!({ "do": "extension", "accept": accept });
            let title = browser_core::extensions::install::access_title(&bounded_message(&ask.name), &ask.badge);
            let card = Card { id, kind, glyph: "shield", tint: "accent", title, site: prompts::asker(&ask.host, None) };
            let lines = vec![line("text", "\u{201C}This Time\u{201D} lasts an hour or until you close this tab.")];
            let buttons = vec![button("Don\u{2019}t Allow", false, false, call(false), id), button("Allow", true, true, call(true), id)];
            card.with(false, lines, Vec::new(), true, buttons)
        }
        "servers" => {
            let ask = s.servers_ask()?;
            let call = |accept: bool| json!({ "do": "servers", "accept": accept });
            let card = Card { id, kind, glyph: "shield", tint: "accent", title: ask.title.clone(), site: String::new() };
            let buttons = vec![button("Don\u{2019}t Allow", false, false, call(false), id), button("Allow", true, true, call(true), id)];
            card.with(false, vec![line("text", ask.detail.clone())], Vec::new(), false, buttons)
        }
        "cert" => cert_card(id, page?.cert.as_ref()?, s.model.active.is_some_and(|k| s.cert_may_continue(k)), device),
        "https" => {
            let page = page?.https.as_ref()?;
            let mut lines = vec![line("text", page.reason())];
            lines.extend(page.detail().map(|d| line("note", d)));
            lines.extend(page.hint().map(|h| line("note", h)));
            let card = Card { id, kind, glyph: "shield", tint: "warning", title: HttpsPage::HEADING.to_owned(), site: page.site() };
            let (back, https) = (json!({ "do": "leave" }), json!({ "do": "https" }));
            card.with(
                true,
                lines,
                Vec::new(),
                false,
                vec![button(HttpsPage::GO_BACK, false, false, back, id), button(HttpsPage::TRY_HTTPS, true, false, https, id)],
            )
        }
        _ => {
            let (url, category) = page?.blocked.as_ref()?;
            let origin = url::Url::parse(url).map(|u| bounded_origin(&u.origin().ascii_serialization())).unwrap_or_default();
            let malware = *category == shield::Category::Malware;
            let tint = if malware { "danger" } else { "warning" };
            let lines = vec![line("text", in_sections(&warning_reason(*category, device))), line("note", warning_source(*category))];
            let mut buttons = vec![button("Go Back", true, false, json!({ "do": "leave" }), id)];
            if malware {
                buttons.insert(0, button("Visit Anyway", false, true, json!({ "do": "visit" }), id));
            }
            let card = Card { id, kind, glyph: "triangle-alert", tint, title: warning_heading(*category).to_owned(), site: origin };
            card.with(true, lines, Vec::new(), false, buttons)
        }
    })
}

/// The heading of the web view that lies over the page: its site, whose name is checked, before its title.
fn sheet<D: Platform>(s: &Shell<D>) -> Value {
    let spoken = |site: &str, title: &str, insecure: bool| {
        let named = if site.is_empty() { bounded_title(title) } else { site.to_owned() };
        if insecure { format!("Not Secure, {named}") } else { named }
    };
    if let Some((site, title)) = s.peek_heading() {
        let summarise = s.peek_summary_offered().then(
            || json!({ "label": browser_core::assistant::commands::SUMMARIZE, "glyph": "sparkles", "call": { "do": "assistant", "act": "summarisePeek" } }),
        );
        return json!({ "kind": "peek", "site": site, "title": bounded_title(&title), "insecure": s.peek_insecure(), "spoken": spoken(&site, &title, s.peek_insecure()), "summarise": summarise });
    }
    if let Some(auth) = &s.ext.auth {
        let site = url::Url::parse(&auth.url).ok().map(|u| address(&u).0).unwrap_or_default();
        return json!({ "kind": "auth", "site": site, "title": bounded_title(&auth.title), "insecure": s.auth_insecure(), "spoken": spoken(&site, &auth.title, s.auth_insecure()) });
    }
    s.popup().map_or(
        Value::Null,
        |p| json!({ "kind": "extension", "site": "", "title": bounded_title(&p.title), "insecure": false, "spoken": spoken("", &p.title, false) }),
    )
}

fn prompts<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let notice = s.notice.as_ref().map(|text| {
        let act = |label: &str, act: &str| json!({ "label": label, "waits": cards::waits(act == "open"), "call": { "do": "notice", "act": act } });
        let mut actions = Vec::new();
        actions.extend(s.can_open_anyway().then(|| act("Open Anyway", "open")));
        actions.extend(s.can_open_sign_in().then(|| act("Open in New Tab", "open")));
        actions.extend(s.can_open_notification().then(|| act("Open", "open")));
        actions.extend(s.translation_action().map(|name| act(name, "translate")));
        actions.extend(s.can_undo_sort().then(|| act(s.undo_sort_label(), "undo")));
        actions.extend((s.can_undo() || s.can_restore_downloads()).then(|| act("Undo", "undo")));
        json!({
            "id": session.noticed.as_ref().map(|(_, id, _)| id), "text": in_sections(text), "tone": format!("{:?}", s.notice_tone()).to_ascii_lowercase(), "actions": actions,
            "secure": s.can_open_anyway() || s.can_open_sign_in() || s.is_download_notice(), "ms": if session.reads || s.notice_held() { Value::Null } else { json!(5000) },
            "behind": s.notices_behind().into_iter().map(|(text, _)| text).collect::<Vec<_>>(),
        })
    });
    json!({ "card": session.asked.as_ref().and_then(|(id, _)| card(session, id)), "notice": notice, "sheet": sheet(s), "held": cards::held(s), "covered": cards::COVERED, "waiting": cards::WAITING })
}

pub(crate) fn link_row(at: usize, item: &quick_links::MenuItem) -> Value {
    match item {
        quick_links::MenuItem::Command(_, label, enabled) => json!({ "id": at.to_string(), "label": label, "enabled": enabled }),
        quick_links::MenuItem::Shown(label) => json!({ "id": at.to_string(), "label": label, "enabled": true, "checked": true }),
        quick_links::MenuItem::Separator => json!({ "separator": true }),
    }
}

/// A tab's menu, its rows named by their place.
pub(crate) fn menu(items: &[Item]) -> Value {
    fn rows(items: &[Item], at: &str) -> Value {
        let row = |(ix, item): (usize, &Item)| match item {
            Item::Command(TabCommand::ToggleTile, label, enabled, _) => {
                json!({ "id": format!("{at}{ix}"), "label": label.replace("Tiles", "Favorites"), "enabled": enabled })
            }
            Item::Command(_, label, enabled, _) => json!({ "id": format!("{at}{ix}"), "label": label, "enabled": enabled }),
            Item::Submenu(label, items) => json!({ "label": label, "items": rows(items, &format!("{at}{ix}.")) }),
            Item::Separator => json!({ "separator": true }),
        };
        items.iter().enumerate().map(row).collect()
    }
    rows(items, "")
}

pub(crate) fn menu_command(items: &[Item], id: &str) -> Option<TabCommand> {
    let (first, rest) = id.split_once('.').map_or((id, None), |(first, rest)| (first, Some(rest)));
    match (items.get(first.parse::<usize>().ok()?)?, rest) {
        (Item::Command(command, _, true, _), None) => Some(*command),
        (Item::Submenu(_, items), Some(rest)) => menu_command(items, rest),
        _ => None,
    }
}

pub(crate) type Props = Vec<(&'static str, Value)>;

fn view_props<D: Platform>(session: &Session<D>, v: &ViewProps) -> Props {
    let s = &session.shell;
    let accent = session.look.tokens.accent;
    let dark = if s.themes.appearance == crate::themes::Appearance::System { !session.system_light } else { s.themes.dark };
    let load = v.load.as_ref().map(|l| json!({ "url": l.url, "seq": l.seq, "opener": l.opener, "file": l.file, "adopt": l.adopt, "anyway": l.anyway }));
    vec![
        ("tab", json!(v.tab)),
        ("profile", json!(v.profile)),
        ("level", json!(v.level.as_str())),
        ("levels", json!(v.levels)),
        ("lists", json!(v.lists)),
        ("styles", json!(v.styles)),
        ("themeStyles", json!(v.theme_styles)),
        ("siteScripts", v.site_scripts.clone()),
        ("zaps", json!(v.zaps)),
        ("sortDownloads", json!(v.sort_downloads)),
        ("safeBrowsing", json!(v.safe_browsing)),
        ("inspectable", json!(v.inspectable)),
        ("youtube", json!(v.youtube)),
        ("certExceptions", engine::cert::Exception::list_to_json(&v.cert_exceptions)),
        ("siteExceptions", json!(v.site_exceptions)),
        ("blocking", v.blocking.clone()),
        ("dark", json!(dark)),
        ("accent", json!([24, 16, 8, 0].map(|at| (accent >> at & 0xff) as f32 / 255.))),
        ("splitLinks", json!(s.wide)),
        ("assistantMenu", json!(v.assistant)),
        ("extensionMenu", v.extension_menu.clone()),
        ("load", load.unwrap_or_default()),
    ]
}

struct View {
    name: String,
    kind: &'static str,
    born: u64,
    shown: bool,
    props: Props,
}

fn all_views<D: Platform>(session: &Session<D>) -> Vec<View> {
    let s = &session.shell;
    let asked = waits(s);
    let covered = empty(s) || s.active_page().is_some_and(warns);
    // A burner's one page would give way to the search.
    let search = (!s.in_burner()).then(|| search_label(&ENGINES[s.search_engine()]));
    let snippets = !s.snippets().is_empty();
    let mut all: Vec<View> = Vec::new();
    for v in s.views_from(session.props.as_ref()) {
        let active = s.model.active == Some(v.key);
        let share = s.pane_share(v.key).filter(|_| s.wide);
        let pane = share.is_some();
        let inserts = snippets || v.assistant.is_some();
        let mut props = view_props(session, &v);
        props.push(("active", json!((active || pane) && !asked)));
        props.push(("pane", json!(share)));
        props.push(("searchMenu", json!(search)));
        props.push(("lastField", json!(inserts)));
        all.push(View {
            name: v.tab,
            kind: "page",
            born: v.born,
            shown: session.front.page && if active { !covered } else { pane && s.pages.get(&v.key).is_some_and(|p| !warns(p)) },
            props,
        });
    }
    let own = |kind: &'static str, v: ViewProps, heading: Option<(String, String)>, names: [&'static str; 2]| {
        let mut props = view_props(session, &v);
        props.push(("active", json!(true)));
        if let Some((title, site)) = heading {
            props.extend([(names[0], json!(title)), (names[1], json!(site))]);
        }
        View { name: kind.into(), kind, born: v.born, shown: true, props }
    };
    all.extend(s.mini_view().map(|v| {
        let mut mini = own("mini", v, s.mini_heading(), ["miniTitle", "miniSite"]);
        mini.props.push(("miniWarning", json!(s.mini_warning())));
        mini
    }));
    all.extend(s.peek_view().map(|v| own("peek", v, None, ["", ""])));
    if let Some((auth, props)) = s.ext.auth.as_ref().and_then(|a| Some((a, s.profile_props_of(false, a.profile)?))) {
        let props = vec![
            ("tab", json!("signIn")),
            ("profile", json!(props.profile)),
            ("level", json!(props.level.as_str())),
            ("levels", json!(props.levels)),
            ("lists", json!(props.lists)),
            ("safeBrowsing", json!(props.safe_browsing)),
            ("dark", json!(s.themes.dark)),
            ("authRedirect", json!(auth.redirect)),
            ("load", json!({ "url": auth.load.url, "seq": auth.load.seq, "opener": auth.load.opener })),
            ("active", json!(true)),
        ];
        all.push(View { name: "auth".into(), kind: "auth", born: auth.request, shown: true, props });
    }
    all.extend(s.browse_view().into_iter().chain(s.live_view()).map(|hidden| {
        let props = vec![
            ("tab", json!(&hidden.name)),
            ("browse", json!(true)),
            ("profile", json!(hidden.store)),
            ("level", json!(hidden.props.level.as_str())),
            ("levels", json!(hidden.props.levels)),
            ("lists", json!(hidden.props.lists)),
            ("safeBrowsing", json!(hidden.props.safe_browsing)),
            ("dark", json!(s.themes.dark)),
            ("load", hidden.load),
            ("active", json!(true)),
        ];
        View { name: hidden.name, kind: "browse", born: hidden.born, shown: true, props }
    }));
    let lists = json!(shield::groups::switched_on(|k| s.core.disk.setting(k).ok().flatten()));
    all.extend(s.page_views().into_iter().chain(s.popup()).map(|p| {
        let servers = s.page_servers_prop(p.profile, &p.install_id, p.kind);
        let props = vec![
            ("profile", json!(p.store_id)),
            ("kind", json!(page_kind(p.kind))),
            ("world", json!(p.world)),
            ("bootstrap", json!(p.bootstrap)),
            ("level", json!(p.level)),
            ("lists", lists.clone()),
            (crate::extensions::SERVERS, servers),
            ("url", json!(p.url)),
        ];
        let mut born = DefaultHasher::new();
        p.url.hash(&mut born);
        let shown = matches!(p.kind, PageKind::Popup | PageKind::Options | PageKind::SidePanel);
        View { name: page_name(&p.install_id, p.kind), kind: "extension", born: born.finish() & 0xffff_ffff, shown, props }
    }));
    all
}

/// The web views to hold, in order, each with the props that changed since the last call, or
/// `None` when nothing did. `props` are to be set in their order: a view's profile and level come
/// before anything it loads.
pub(crate) fn views<D: Platform>(session: &mut Session<D>) -> Option<Value> {
    let all = all_views(session);
    let mut changed = all.len() != session.views_sent.len();
    let mut sent = std::collections::HashMap::new();
    let list: Vec<Value> = all
        .into_iter()
        .map(|mut view| {
            view.props.push(("shown", json!(view.shown)));
            let before = session.views_sent.get(&view.name).filter(|(born, _)| *born == view.born);
            let fresh: Vec<Value> = view
                .props
                .iter()
                .filter(|(name, value)| !before.is_some_and(|(_, old)| old.iter().any(|(n, v)| n == name && v == value)))
                .map(|(name, value)| json!([name, value]))
                .collect();
            changed |= !fresh.is_empty() || before.is_none();
            let shown = json!({ "view": view.name, "kind": view.kind, "born": view.born, "props": fresh });
            sent.insert(view.name, (view.born, view.props));
            shown
        })
        .collect();
    session.views_sent = sent;
    changed.then(|| json!(list))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_reads_on_the_systems_glass_over_a_page_of_any_tone() {
        for (id, css) in theme::BUILT_IN.iter() {
            let tokens = theme::parse(css, theme::Source::BuiltIn).unwrap().tokens;
            let light = theme::reads_light(tokens.page);
            let f = Floating::of(&tokens, light, true);
            for page in [None, Some(0xffffffff), Some(0xd9c8deff), Some(0x5c497bff), Some(0x000000ff)] {
                let glass = on_system_glass(&f, &tokens, light, page);
                for fill in [glass.bar, glass.card] {
                    assert!(f.reads_on_system_glass(fill, &tokens, &floating::measured(light)), "{id}: {fill:08x} over {page:08x?}");
                    assert!(fill & 0xff >= HIDES[usize::from(light)], "{id}: {fill:08x}");
                }
                if page == Some(0xffffffff) {
                    assert_eq!(glass.card >> 8, if light { f.card } else { f.bar } >> 8, "{id}: a white page keeps the theme's own colour");
                }
            }
        }
    }

    #[test]
    fn a_stored_colour_reads_on_a_floating_card_of_every_theme() {
        for (id, css) in theme::BUILT_IN.iter() {
            let tokens = theme::parse(css, theme::Source::BuiltIn).unwrap().tokens;
            let light = theme::reads_light(tokens.page);
            let f = Floating::of(&tokens, light, true);
            let grounds = grounds(&f, PAGES);
            let tile = floating_tile(&f, PAGES, light);
            assert!(grounds.iter().all(|card| theme::contrast(f.text, theme::over(tile, *card)) >= 4.5), "{id}: text on a tile");
            let tint = tints(f);
            for (name, rgb) in PROFILE_COLORS {
                let shown = u32::from_str_radix(&tint(rgb)[1..], 16).unwrap();
                assert!(grounds.iter().all(|card| theme::contrast(shown, *card) >= 4.5), "{id}: {name}");
            }
        }
    }
}

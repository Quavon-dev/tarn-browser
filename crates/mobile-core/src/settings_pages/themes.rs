// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Themes: the previews, Liquid Glass, the user's own themes and what else changes how Tarn looks.

use std::path::Path;
use std::time::Instant;

use browser_core::effect_file::MAX_EFFECT_BYTES;
use browser_core::extensions::THEME_STORE_URL;
use browser_core::extensions::install::{StoreContext, StoreSheet};
use browser_core::floating::Floating;
use browser_core::layout::Layout;
use browser_core::prefs::{self, ACCENTS, THEME_ACCENT, TabView, TileShape, ToolbarDesign};
use browser_core::settings_layout::Fold;
use browser_core::tabs::TabKey;
use browser_core::theme::{self, Backing, Corners, Scheme, Selection, Source, ThemeRef};
use browser_core::theme_fetch::{self as fetch, Item, Release, StoreOffer};
use browser_core::theme_library::{self as library, BackdropChoice, Card, EffectChoice, EffectRow};
use browser_core::toast::Tone;
use browser_core::{backdrop_file::MAX_BACKDROP_BYTES, frame, quick_links, settings};
use serde_json::{Value, json};
use shield::catalog::Index;
use store::{Id, Store};

use super::rows::{self, act, acts, block, call, choice, item, menu, option, says};
use super::{Ctx, asks, done, fold_row, index, share_file, text};
use crate::clock::Change;
use crate::data::Platform;
use crate::device::Transport;
use crate::picked::Picked;
use crate::session::{Out, Session};
use crate::shell::Shell;
use crate::state::{self, color};
use crate::tablet;

/// Where the rows of the sidebar show.
pub(super) const GITHUB: &str = "github";
const TABLET: &str = if cfg!(target_os = "ios") { "this iPad" } else { "this tablet" };
const STYLES_OFF: &str = "Its website styles stay off until you turn them on below.";

#[derive(Default)]
pub(crate) struct Kept {
    /// The theme whose details show; the one in use until another is pressed.
    focused: Option<ThemeRef>,
    /// The user's own theme whose colours are open.
    colors: Option<Id>,
    pending: Option<fetch::Pending>,
    catalog: Option<Index>,
    /// Whether GitHub is being asked.
    busy: bool,
    /// What the gallery's page asks to install.
    sheet: StoreSheet<StoreOffer>,
}

fn bare(name: &str) -> Value {
    call(name, json!({}))
}

fn cards<D: Platform>(c: &Ctx<D>, cards: &[Card], selection: &Selection) -> Value {
    let card = |card: &Card| {
        let light = card.scheme == Scheme::Light;
        let shown = Floating::of(&card.tokens, light, true);
        let used = [
            (selection.dark == card.id, if selection.match_system { "Dark" } else { "In use" }),
            (selection.match_system && selection.light == card.id, "Light"),
        ];
        let tags: Vec<&str> = used.into_iter().filter_map(|(on, label)| (on && !card.withdrawn).then_some(label)).collect();
        json!({
            "id": card.id.key(),
            "name": card.name,
            "tags": tags.join(" · "),
            "badge": Some(&card.badge).filter(|b| *b != "Built in"),
            "chosen": !tags.is_empty(),
            "light": light,
            "ground": color(card.tokens.backdrop.from | 0xff),
            "bar": color(if library::glass_on(&c.s.core.disk) { shown.bar } else { shown.bar | 0xff }),
            "text": color(shown.text),
            "accent": color(card.tokens.accent | 0xff),
            "edge": color(card.tokens.surface_edge),
            "call": call("theme", json!({ "id": card.id.key() })),
        })
    };
    rows::row("themes", "themes", "Themes", "", json!({ "cards": cards.iter().map(card).collect::<Vec<_>>() }))
}

fn backdrops(store: &Store) -> Vec<(String, BackdropChoice)> {
    let lake = library::lake_offered(store).then(|| ("Lake".to_owned(), BackdropChoice::Lake));
    let own = library::backdrop_rows(store).into_iter().filter(|b| !b.withdrawn).map(|b| (b.name, BackdropChoice::Installed(b.id)));
    lake.into_iter().chain([("From theme".to_owned(), BackdropChoice::Theme), ("None".to_owned(), BackdropChoice::None)]).chain(own).collect()
}

fn effects_offered(store: &Store) -> Vec<(String, EffectChoice)> {
    let own = library::effect_rows(store).into_iter().filter(|e| !e.withdrawn).map(|e| (e.name, EffectChoice::Installed(e.id)));
    [("From theme".to_owned(), EffectChoice::Theme), ("None".to_owned(), EffectChoice::None)].into_iter().chain(own).collect()
}

fn backdrop_options(store: &Store) -> Vec<Value> {
    let now = library::backdrop_choice(store);
    backdrops(store).into_iter().map(|(name, b)| option(&name, b == now, call("backdrop", json!({ "choice": b.key() })))).collect()
}

fn glass<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let on = library::glass_on(&c.s.core.disk);
    vec![
        rows::switch("glass", "Liquid Glass", "Turn it off for solid colours in the whole browser.", on, |on| call("glass", json!({ "on": on }))),
        c.sides(library::LIQUID_CLEAR, "Glass", "Frosted blurs what sits behind. Clear shows more of it.", [("Frosted", false), ("Clear", true)]),
    ]
}

fn look<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let store = &c.s.core.disk;
    let mut out = Vec::new();
    if c.mac() {
        let now = ToolbarDesign::of(store);
        let named = |d| match d {
            ToolbarDesign::Sidebar => "In the sidebar",
            ToolbarDesign::Classic => "Above the page",
            ToolbarDesign::Compact => "Slim bar above",
        };
        let options = ToolbarDesign::ALL.into_iter().enumerate().map(|(ix, d)| option(named(d), d == now, call("toolbar", json!({ "ix": ix })))).collect();
        let (place, more) = settings::DESIGN_NOTE;
        out.push(choice("toolbar", "Search bar", &format!("{place} {more}"), options));
    }
    out.push(menu("backdrop", "Backdrop", "What lies under the glass on the start page.", backdrop_options(store)));
    let (chosen, own) = (prefs::accent_choice(store), c.s.themes.active.parsed.tokens.accent >> 8);
    let accents = std::iter::once((THEME_ACCENT, own)).chain(ACCENTS).enumerate().map(|(ix, (name, rgb))| {
        rows::with(
            option(&format!("{name} accent"), ix == chosen, json!({ "do": "choose", "key": "accent", "ix": ix })),
            json!({ "color": color(rgb << 8 | 0xff) }),
        )
    });
    out.push(rows::row("swatches", "accent", "Accent", "Buttons, selection and focus.", json!({ "options": accents.collect::<Vec<_>>() })));
    let [tarn, original] = prefs::LOGO_CHOICES;
    out.push(c.sides(prefs::ORIGINAL_LOGO, "Logo", prefs::LOGO_NOTE, [(tarn, false), (original, true)]));
    out
}

/// A button that hands over a file of the user's, at most `max` bytes of it.
fn picks(label: &str, act_name: &str, max: usize) -> Value {
    rows::with(act(label, bare(act_name)), json!({ "pick": { "kind": "file", "types": ["*/*"], "max": max } }))
}

fn own<D: Platform>(c: &Ctx<D>, card: Option<&Card>) -> Vec<Value> {
    let kept = &c.s.settings.themes;
    let mut out = vec![acts(
        "file",
        "From a file",
        "Load a theme, backdrop or search bar effect. It is marked Unverified.",
        vec![
            picks("Theme…", "loadTheme", theme::MAX_THEME_BYTES),
            picks("Backdrop…", "loadBackdrop", MAX_BACKDROP_BYTES),
            picks("Effect…", "loadEffect", MAX_EFFECT_BYTES),
        ],
    )];
    out.extend(card.filter(|card| !card.withdrawn).map(|card| {
        let id = json!({ "id": card.id.key() });
        acts(
            "make",
            "Make one here",
            "Change the colours of a copy, then save or share it as a file.",
            vec![act("Edit Colours", call("editColors", id.clone())), act("Save as File…", call("shareTheme", id))],
        )
    }));
    out.push(acts(
        "gallery",
        "Tarn's theme gallery",
        "Themes and backdrops checked by Tarn.",
        vec![act("Open", json!({ "do": "open", "text": THEME_STORE_URL, "new": true }))],
    ));
    let repo =
        rows::with(rows::field("repo", "GitHub repository", c.open.draft(GITHUB, "repo").unwrap_or_default(), "owner/repository"), json!({ "live": true }));
    out.push(rows::form(
        GITHUB,
        "From GitHub",
        "The theme.css file of a repository's release. Tarn asks GitHub only when you press Install.",
        vec![repo],
        vec![rows::with(act(if kept.busy { "Asking…" } else { "Install" }, bare("github")), json!({ "enabled": !kept.busy }))],
    ));
    out.push(acts(
        "clipboard",
        "From the clipboard",
        "Paste a theme you copied.",
        vec![rows::with(act("Paste Theme", bare("pasteTheme")), json!({ "pick": { "kind": "clipboard" } }))],
    ));
    out
}

fn details(card: &Card, busy: bool) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(id) = card.stored.filter(|_| !card.hosts.is_empty()) {
        let trust = if card.unverified { " Turn them on only for a theme you trust." } else { "" };
        let note = library::shown(&format!("Styles for {}.{trust}", card.hosts.join(", ")));
        out.push(rows::switch("pageCss", "Styles for websites", &note, card.page_css, |on| call("pageCss", json!({ "id": id, "on": on }))));
    }
    let readable = card.readable_note();
    out.extend(card.warnings.iter().chain(&readable).enumerate().map(|(ix, line)| says(&format!("note:{ix}"), "muted", &library::shown(line))));
    let mut buttons = vec![act(if card.editable { "Duplicate" } else { "Duplicate and Edit" }, call("duplicateTheme", json!({ "id": card.id.key() })))];
    if let Some(id) = card.stored {
        if card.repo_id.is_some() {
            buttons.push(rows::with(act("Check for Updates", call("updateTheme", json!({ "id": id }))), json!({ "enabled": !busy })));
        }
        buttons.push(rows::with(act("Remove…", call("removeTheme", json!({ "id": id }))), json!({ "danger": true })));
    }
    out.push(acts("details", "", "", buttons));
    out
}

fn colors(store: &Store, id: Id) -> Option<Value> {
    let css = store.theme(id).ok().flatten().filter(|t| t.source == "yours")?.css;
    let parsed = theme::parse(&css, Source::Yours).ok()?;
    let fields = theme::editable_colors(&parsed.tokens).into_iter().map(|(name, rgba)| {
        rows::with(rows::field(name, name, &library::hex(rgba), ""), json!({ "color": color(rgba), "call": call("color", json!({ "id": id, "name": name })) }))
    });
    let row = rows::row("colors", "colors", "", "", json!({ "fields": fields.collect::<Vec<_>>() }));
    Some(block("Colours", "Press Return to apply a colour. Text that would be hard to read is made readable.", vec![row]))
}

fn official<D: Platform>(c: &Ctx<D>) -> Option<Value> {
    if !fetch::catalog_configured() || !fetch::any_official(&c.s.core.disk) {
        return None;
    }
    let kept = &c.s.settings.themes;
    let updates = acts(
        "official",
        "Updates",
        "Tarn asks GitHub for the official list only when you press Check.",
        vec![rows::with(act("Check for Updates", bare("official")), json!({ "enabled": !kept.busy }))],
    );
    let listed = kept.catalog.iter().flat_map(|index| fetch::official_rows(&c.s.core.disk, index)).filter(|r| r.existing.is_some()).map(|r| {
        let update = r.action.map(|name| rows::with(act(name, call("installOfficial", json!({ "id": r.entry.id() }))), json!({ "enabled": !kept.busy })));
        let detail = if update.is_none() { format!("{} · Installed", r.detail) } else { r.detail };
        item(&format!("official:{}", r.entry.id()), &r.name, &detail, update.into_iter().collect())
    });
    Some(block("Official themes", "", std::iter::once(updates).chain(listed).collect()))
}

pub(super) fn page<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let store = &c.s.core.disk;
    let kept = &c.s.settings.themes;
    let selection = Selection::load(store);
    let all = library::cards(store);
    let focused = kept.focused.as_ref().unwrap_or_else(|| selection.active(c.s.themes.light));
    let focused = all.iter().find(|card| card.id == *focused);
    let matched = selection.match_system;
    let note = if matched {
        "Choose a light theme to use it in light mode, a dark one for dark mode."
    } else {
        "Use one theme while the system is light and another while it is dark."
    };
    let offer = kept.sheet.shown().map(|offer| {
        let (title, lines, yes) = fetch::store_sheet(&offer.entry);
        let take = rows::with(bare("takeThemeOffer"), json!({ "confirmed": true }));
        let take = rows::with(act(yes, take), json!({ "main": true, "waits": crate::cards::waits(true) }));
        block(
            "",
            "",
            vec![rows::row("question", "offer", "", "", json!({ "title": title, "lines": lines, "acts": [take, act("Cancel", bare("dropThemeOffer"))] }))],
        )
    });
    let mut blocks: Vec<Value> = offer.into_iter().collect();
    blocks.extend([
        block("", "", glass(c)),
        block("", "", vec![cards(c, &all, &selection)]),
        block("", "", vec![rows::switch("matchSystem", "Match system appearance", note, matched, |on| call("matchSystem", json!({ "on": on })))]),
        block("Look", "", look(c)),
        block("Your own theme", "", own(c, focused)),
    ]);
    blocks.extend(c.s.themes.active.notice.as_ref().map(|notice| block("", "", vec![says("notice", "warning", notice)])));
    blocks.extend(kept.pending.as_ref().map(|p| {
        let go = rows::with(act(if p.existing.is_some() { "Update" } else { "Install" }, bare("confirmTheme")), json!({ "main": true }));
        block(
            "",
            "",
            vec![rows::row("question", "pending", "", "", json!({ "title": p.title(), "lines": p.lines, "acts": [go, act("Cancel", bare("cancelTheme"))] }))],
        )
    }));
    blocks.extend(kept.colors.and_then(|id| colors(store, id)));
    blocks.extend(focused.map(|card| block(&card.name, "", details(card, kept.busy))));
    blocks.extend(c.s.model.current_space().filter(|s| !s.private).and_then(|space| {
        let id = space.space.profile_id;
        let about = format!(
            "In the {} profile, for themes that bring them. Never in private spaces, burner tabs or Lockdown; pages pick up changes as they load.",
            library::shown(&store.profile(id).ok()?.name)
        );
        Some(block(
            "",
            "",
            vec![rows::switch("pages", "Theme styles on websites", &about, library::pages_on(store, id), |on| call("pages", json!({ "id": id, "on": on })))],
        ))
    }));
    blocks.extend(official(c));
    blocks.push(block(
        "",
        "",
        vec![acts("reset", "Reset Appearance", "Tarn's own theme, in dark and light.", vec![act("Reset Appearance", bare("resetLook"))])],
    ));
    blocks.push(block(
        "More",
        "",
        vec![
            rows::with(fold_row(Fold::Effects, "effects", None), json!({ "glyph": "zap" })),
            rows::with(fold_row(Fold::Window, "window", None), json!({ "glyph": "app-window" })),
            rows::with(fold_row(Fold::Motion, "motion", None), json!({ "glyph": "sparkles" })),
        ],
    ));
    blocks.extend(layouts(c));
    blocks
}

/// Gestures or Mac, where the window has the room for both.
fn layouts<D: Platform>(c: &Ctx<D>) -> Option<Value> {
    let (now, offered) = (c.layout(), tablet::offered(c.size));
    if offered.len() < 2 {
        return None;
    }
    let mut note = Vec::new();
    if now == Layout::Gesture {
        note.push("Gestures keeps one slim bar at the bottom: swipe it sideways to switch tabs, up to see every tab, and down to give the page the room.");
    }
    note.push("Mac arranges Tarn like the Mac app, with a sidebar, a toolbar and desktop-sized controls for a pointer and keyboard.");
    let options = offered.into_iter().map(|l| option(l.label(), l == now, call("layout", json!({ "layout": l.key() })))).collect();
    Some(block("Layout", &note.join(" "), vec![choice("layout", "Layout", "", options)]))
}

fn installed(kind: &str, noun: &str, rows: Vec<EffectRow>, used: impl Fn(Id) -> bool) -> Vec<Value> {
    rows.into_iter()
        .map(|e| {
            let used = !e.withdrawn && used(e.id);
            let detail = if used { format!("{} · In use", e.badge) } else { e.badge };
            let take = (!e.withdrawn && !used).then(|| act("Use", call(kind, json!({ "choice": format!("{kind}:{}", e.id) }))));
            let remove = rows::with(act("Remove…", call("removeLook", json!({ "kind": kind, "id": e.id }))), json!({ "danger": true }));
            item(&format!("{noun}:{}", e.id), &e.name, &detail, take.into_iter().chain([remove]).collect())
        })
        .collect()
}

pub(super) fn effects<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let store = &c.s.core.disk;
    let (effect, backdrop) = (library::effect_choice(store), library::backdrop_choice(store));
    let options = effects_offered(store).into_iter().map(|(name, e)| option(&name, e == effect, call("effect", json!({ "choice": e.key() })))).collect();
    let mut first = vec![menu("effect", "Search Bar Effect", "Around the search field on the start page, or one of your effects below.", options)];
    first.extend(library::effect_notice(store).map(|n| says("effectNotice", "warning", &n)));
    first.extend(installed("effect", "effect", library::effect_rows(store), |id| effect == EffectChoice::Installed(id)));
    let about = "Behind the start page, or one of your backdrops below. A backdrop that reacts to the pointer sees it there only.";
    let mut second = vec![menu("backdrop", "Backdrop", about, backdrop_options(store))];
    second.extend(library::backdrop_notice(store).map(|n| says("backdropNotice", "warning", &n)));
    second.extend(installed("backdrop", "backdrop", library::backdrop_rows(store), |id| backdrop == BackdropChoice::Installed(id)));
    vec![block("", "", first), block("", "", second)]
}

pub(super) fn window<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let store = &s.core.disk;
    let mut lead = vec![c.switch(quick_links::SHOW, quick_links::SHOW_LABEL, quick_links::SHOW_NOTE)];
    let profile = s.model.profile();
    if s.switch_on(quick_links::SHOW) && profile.is_some_and(|(private, _)| !private) && s.core.quick_links(profile).len() < quick_links::MAX {
        lead.push(rows::runs("quickLink", &format!("{}…", quick_links::ADD), "", "plus", bare("quickLink")));
    }
    if c.mac() {
        let top = s.tabs_on_top();
        let sides = [("Sidebar", false), ("Top", true)].map(|(name, on)| option(name, on == top, call("tabsOnTop", json!({ "on": on }))));
        lead.push(choice("tabsOnTop", "Tabs", "In the sidebar, or in a strip across the top with the sidebar hidden.", sides.into()));
        let margin = crate::tablet::margin(store);
        let set = |margin: u8| call("frame", json!({ "margin": margin }));
        let presets = frame::Preset::ALL.map(|p| option(p.label(), frame::Preset::of(margin) == p, set(p.margin())));
        lead.push(choice("frame", "Frame", &format!("The room between the page and the window. {}.", frame::GLASS_NOTE), presets.into()));
        if margin > 0 {
            let steps = frame::STEPS.map(|m| option(&format!("{m} pt"), frame::snap(margin) == m, set(m)));
            lead.push(choice("thickness", "Thickness", "How wide the frame is.", steps.into()));
        }
    }
    let glass = library::glass_on(store);
    if glass && crate::device::BACKING != Backing::Opaque {
        let reached = library::look(store, &s.themes.active, false, crate::device::BACKING).transparency;
        let note = library::see_through_note(library::SEE_THROUGH.on(store), reached, false);
        lead.push(c.sides(library::SEE_THROUGH, "See-through window", note, [("Off", false), ("On", true)]));
    }
    let now = if glass { library::glass_settings(store).corners } else { library::classic_corners(store) };
    let corners = Corners::ALL.map(|c| option(c.label(), c == now, call("corners", json!({ "name": c.name() }))));
    lead.push(choice("corners", "Corners", "Panels, cards and tiles. Theme keeps the theme's own.", corners.into()));
    vec![block("", "", lead), block("", "", sidebar(c))]
}

fn sidebar<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let mut out = Vec::new();
    if c.phone() {
        let now = TabView::load(&s.core.disk);
        let views = TabView::ALL.into_iter().map(|view| option(view.name(), view == now, call("tabView", json!({ "view": view.key() }))));
        out.extend([
            c.sides(
                state::PLUS_BAR,
                "Address bar",
                "The page's address in the bar, or a wide New Tab button with the address above it.",
                [("Address", false), ("Big plus", true)],
            ),
            choice("tabView", "Tab overview", TabView::NOTE, views.collect()),
            c.switch(prefs::SHRINK_BAR, "Shrink the bar", "While you read on, only the address stays in view."),
            c.switch(prefs::LEFT_HANDED, "Left-handed bar", "The menu moves to the left, the tabs button to the right."),
        ]);
    }
    out.extend([
        c.switch(prefs::PULL_REQUEST_GROUP, "Group pull requests", "Pull and merge request tabs you open from now on gather under the pinned tabs."),
        c.switch(prefs::FAVORITES_EVERYWHERE, "Favorites in every space", settings::FAVORITES_NOTE),
    ]);
    if !c.mac() {
        return out;
    }
    let shape = TileShape::new(s.switch_on(prefs::SMALL_TILES), s.switch_on(prefs::WIDE_TILES));
    let shapes = TileShape::NAMES.iter().enumerate().map(|(ix, name)| option(name, ix == shape.index(), call("tiles", json!({ "ix": ix }))));
    let (cards, pictured) = (s.switch_on(prefs::HOVER_CARDS), s.switch_on(prefs::PAGE_PREVIEWS));
    let previews = [("Page", true, true), ("Title", true, false), ("Off", false, false)]
        .map(|(name, on, page)| option(name, cards == on && (!cards || pictured == page), call("previews", json!({ "on": on, "page": page }))));
    let two = |note: (&str, &str)| format!("{} {}", note.0, note.1);
    out.extend([
        choice("tiles", "Pinned sites", TileShape::NOTE, shapes.collect()),
        c.sides(prefs::SIDEBAR_CARDS, "Groups and folders", &two(settings::GROUPS_NOTE), [("Cards", true), ("Classic", false)]),
        c.switch(prefs::SIDEBAR_CHATS, "Chats", "Your latest assistant chats under the pinned sites, while the profile's AI is on."),
        c.switch(prefs::SIDEBAR_BOOKMARKS, "Bookmarks", "The profile's bookmarks and folders, folded until you open them."),
        c.switch(prefs::UNREAD_DOTS, "Mark changed tabs", &two(settings::UNREAD_NOTE)),
        c.switch(prefs::DIM_SLEEPING, "Dim sleeping tabs", "Grey out the icons of tabs that sleep to save memory, with a moon beside them."),
        choice("previews", "Tab previews", &two(settings::PREVIEWS_NOTE).replace("this computer", TABLET), previews.into()),
        c.switch(
            prefs::AUTO_HIDE_SIDEBAR,
            "Hide sidebar automatically",
            "The sidebar hides and slides in over the page while the pointer rests at the left edge; the sidebar button shows it too.",
        ),
        c.switch(prefs::COMPACT, "Compact density", prefs::COMPACT_NOTE),
    ]);
    out
}

pub(super) fn motion<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let out = vec![
        c.switch(
            prefs::REDUCE_MOTION,
            "Reduce motion",
            "Pop-ups, cards, tabs and the sidebar appear without animation, and the search bar effect and the backdrop hold still. Always on while Reduce Motion is on in the system settings.",
        ),
        c.switch(
            prefs::HAPTICS,
            "Haptics",
            "A tap under your finger for toggles, closed tabs, copies and addresses Tarn does not open. Also off while the system turns haptics off.",
        ),
        c.switch(prefs::FEATURE_HINTS, "Shortcut tips", browser_core::hints::NOTE),
    ];
    vec![block("", "", out)]
}

pub(super) fn question<D: Platform>(s: &Shell<D>, act: &str, args: &Value) -> Option<Value> {
    let store = &s.core.disk;
    if act == "takeThemeOffer" {
        let (title, lines, yes) = fetch::store_sheet(&s.settings.themes.sheet.shown()?.entry);
        return Some(rows::with(asks(title, &lines.join("\n"), yes), json!({ "danger": false, "secure": true })));
    }
    let (noun, name) = match (act, text(args, "kind")) {
        ("removeTheme", _) => ("theme", library::cards(store).into_iter().find(|c| c.stored.is_some() && c.stored == args["id"].as_i64())?.name),
        ("removeLook", "effect") => ("effect", library::effect_rows(store).into_iter().find(|e| args["id"] == e.id)?.name),
        ("removeLook", _) => ("backdrop", library::backdrop_rows(store).into_iter().find(|e| args["id"] == e.id)?.name),
        _ => return None,
    };
    Some(asks(format!("Remove the {noun} “{}”?", browser_core::text::bounded_title(&name)), "Its file is deleted.", "Remove"))
}

/// The CSS of a file the shell copied for this call.
fn read<D: Platform>(args: &Value, max: usize) -> Result<String, String> {
    let bytes = Picked::new::<D>(Path::new(text(args, "path")))?.read(max as u64)?;
    library::read_bytes(text(args, "name"), bytes)
}

fn add<D: Platform>(s: &mut Shell<D>, page: &str, css: Result<String, String>) {
    let added = css.and_then(|css| library::add(&s.core.disk, &css, browser_core::now()));
    let added = added.map(|id| s.settings.themes.focused = Some(ThemeRef::Stored(id)));
    s.settings.report(page, added, &format!("Added. {STYLES_OFF}"));
}

fn duplicate<D: Platform>(s: &mut Shell<D>, page: &str, id: &ThemeRef) {
    let copied = library::duplicate(&s.core.disk, id, browser_core::now()).map(|copy| {
        s.settings.themes.focused = Some(ThemeRef::Stored(copy));
        s.settings.themes.colors = Some(copy);
    });
    s.settings.report(page, copied, "Copied. Edit its colours below.");
}

/// Marks GitHub as asked; false while it is already, or while downloads are off.
fn begin<D: Platform>(s: &mut Shell<D>, page: &str) -> bool {
    if s.settings.themes.busy {
        return false;
    }
    if !fetch::downloads_on(&s.core.disk) {
        s.settings.say(page, Tone::Warning, "Theme and extension downloads are off.");
        return false;
    }
    s.settings.themes.busy = true;
    s.settings.say(page, Tone::Info, "Asking GitHub…");
    true
}

/// Uses a theme that was just installed; an update keeps the choice.
fn installed_theme<D: Platform>(s: &mut Shell<D>, page: &str, saved: Result<(Id, Option<Scheme>), String>, done: &str) {
    let used = saved.and_then(|(id, scheme)| match scheme {
        Some(scheme) => {
            s.settings.themes.focused = Some(ThemeRef::Stored(id));
            library::select(&s.core.disk, ThemeRef::Stored(id), scheme).map(|()| done)
        }
        None => Ok("Updated."),
    });
    match used {
        Ok(done) => s.settings.say(page, Tone::Info, done),
        Err(why) => s.settings.say(page, Tone::Warning, why),
    }
    changed(s);
}

/// A removed theme's spaces are back on Default, and a later theme may take its id.
fn changed<D: Platform>(s: &mut Shell<D>) {
    s.model.reload_spaces(&s.core);
    s.apply_theme();
}

fn ask_github<D: Platform>(s: &mut Shell<D>, page: &str, named: Option<String>, existing: Option<(Id, u64)>) {
    if !begin(s, page) {
        return;
    }
    s.settings.themes.pending = None;
    let page = page.to_owned();
    s.off_thread(move || {
        let net = Transport::<D::Device>::default();
        let release = named.as_deref().map(Release::Named).or(existing.map(|(_, repo)| Release::Newest(repo)));
        let found = release.ok_or_else(|| "Enter a repository.".to_owned()).and_then(|release| fetch::fetch_theme(&net, release));
        move |s: &mut Shell<D>| {
            s.settings.themes.busy = false;
            s.settings.message = None;
            match fetch::pending(&s.core.disk, found, existing.map(|(id, _)| id)) {
                Ok(pending) => s.settings.themes.pending = Some(pending),
                Err((warning, why)) => s.settings.say(&page, if warning { Tone::Warning } else { Tone::Info }, why),
            }
        }
    });
}

fn now_secs() -> u64 {
    (browser_core::now() / 1000) as u64
}

fn store_context<D: Platform>(s: &Shell<D>, tab: TabKey) -> StoreContext {
    let kept = s.model.profile().is_some_and(|(private, _)| !private) && !s.in_burner();
    StoreContext {
        allowed: kept && s.store_link_allowed(tab, THEME_STORE_URL),
        configured: fetch::catalog_configured(),
        downloads: fetch::downloads_on(&s.core.disk),
        busy: s.settings.themes.busy,
    }
}

pub(super) fn store_link<D: Platform>(s: &mut Shell<D>, tab: TabKey, id: &str, now: Instant) -> Result<(), String> {
    if fetch::catalog_configured() && s.settings.themes.catalog.is_none() {
        s.settings.themes.catalog = fetch::cached_catalog(&s.themes.catalog_dir);
    }
    let offer = fetch::store_step(&s.core.disk, id, store_context(s, tab), s.settings.themes.catalog.as_ref(), now_secs())?;
    s.settings.themes.sheet.show(tab, offer, now);
    Ok(())
}

/// Installs what the gallery's card named, or fetches the list first and asks again with its entry.
fn take_offer<D: Platform>(s: &mut Shell<D>, page: &str, now: Instant) {
    let Some(token) = s.settings.themes.sheet.shown().map(|o| o.token.clone()) else { return };
    let Some(offer) = s.settings.themes.sheet.take(&token, now) else { return };
    match fetch::store_confirm(&s.core.disk, &offer.entry, store_context(s, offer.tab), s.settings.themes.catalog.as_ref(), now_secs()) {
        Ok(StoreOffer::Listed(entry)) => {
            let existing = fetch::installed_official(&s.core.disk, &entry);
            install(s, page, entry, existing);
        }
        Ok(StoreOffer::Unlisted(id)) => ask_official(s, page, Some((offer.tab, id))),
        Err(why) => s.settings.say(page, Tone::Warning, why),
    }
}

/// Fetches the official list; `awaiting` is what the gallery asked for before there was one.
fn ask_official<D: Platform>(s: &mut Shell<D>, page: &str, awaiting: Option<(TabKey, String)>) {
    if !begin(s, page) {
        return;
    }
    let (page, dir, last) = (page.to_owned(), s.themes.catalog_dir.clone(), fetch::last_catalog(&s.core.disk));
    s.off_thread(move || {
        let found = fetch::fetch_catalog(&Transport::<D::Device>::default(), &dir, last, now_secs());
        move |s: &mut Shell<D>| {
            s.settings.themes.busy = false;
            let listed = found.map(|index| {
                let grew = fetch::catalog_fetched(&s.core.disk, &index);
                s.settings.themes.catalog = Some(index);
                if grew {
                    changed(s);
                }
            });
            let offered = listed.and_then(|()| awaiting.map_or(Ok(()), |(tab, id)| store_link(s, tab, &id, Instant::now())));
            s.settings.report(&page, offered, "");
        }
    });
}

fn install_official<D: Platform>(s: &mut Shell<D>, page: &str, id: &str) {
    let rows = s.settings.themes.catalog.iter().flat_map(|index| fetch::official_rows(&s.core.disk, index));
    let Some((entry, existing)) = rows.filter(|r| r.action.is_some()).find(|r| r.entry.id() == id).map(|r| (r.entry, r.existing)) else { return };
    install(s, page, entry, existing);
}

fn install<D: Platform>(s: &mut Shell<D>, page: &str, entry: Item, existing: Option<Id>) {
    if !begin(s, page) {
        return;
    }
    let page = page.to_owned();
    s.off_thread(move || {
        let file = fetch::fetch_official(&Transport::<D::Device>::default(), &entry);
        move |s: &mut Shell<D>| {
            s.settings.themes.busy = false;
            let saved = fetch::save_official(&s.core.disk, &entry, existing, file, browser_core::now());
            if existing.is_none() && matches!(entry, Item::Effect(_) | Item::Backdrop(_)) {
                s.settings.report(&page, saved.map(drop), "Installed.");
                return changed(s);
            }
            installed_theme(s, &page, saved, "Installed.");
        }
    });
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, page: &str, name: &str, args: &Value, now: Instant) -> Option<Out> {
    let (on, ix, id) = (args["on"] == true, index(args, "ix"), args["id"].as_i64());
    let theme = || ThemeRef::parse(text(args, "id"));
    if name == "layout" {
        let layout = tablet::offered(session.size).into_iter().find(|l| l.key() == text(args, "layout"))?;
        let out = session.act(|s| s.set_layout(layout));
        session.arrange();
        return Some(out);
    }
    if name == "quickLink" {
        return Some(Out::of(Change::Screen).ask(json!({ "do": "show", "screen": "quickLink" })));
    }
    if name == "shareTheme" {
        let id = theme()?;
        let card = library::cards(&session.shell.core.disk).into_iter().find(|c| c.id == id)?;
        let name: String = card.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
        let css = library::exportable(&session.shell.core.disk, &id);
        return Some(share_file(session, page, &format!("{}.css", name.trim()), css, "The theme could not be saved as a file."));
    }
    let github = session.settings.as_ref().and_then(|open| open.draft(GITHUB, "repo")).unwrap_or_default().trim().to_owned();
    let known = std::cell::Cell::new(true);
    let out = done(session, |s| {
        let quietly = |s: &mut Shell<D>, result: Result<(), String>| s.settings.report(page, result, "");
        let store = &s.core.disk;
        match name {
            "glass" => {
                let set = library::set_glass_on(store, on);
                quietly(s, set);
            }
            "matchSystem" => {
                let set = library::set_match_system(store, on);
                quietly(s, set);
            }
            "backdrop" => {
                let Some((_, choice)) = backdrops(store).into_iter().find(|(_, b)| b.key() == text(args, "choice")) else { return };
                let set = library::set_backdrop_choice(store, choice);
                quietly(s, set);
            }
            "effect" => {
                let Some((_, choice)) = effects_offered(store).into_iter().find(|(_, e)| e.key() == text(args, "choice")) else { return };
                let set = library::set_effect_choice(store, choice);
                quietly(s, set);
            }
            "toolbar" => {
                let Some(design) = ToolbarDesign::ALL.get(ix) else { return };
                design.switches().into_iter().for_each(|(switch, on)| s.set_choice(switch, on));
            }
            "tabView" => {
                let Some(view) = TabView::ALL.into_iter().find(|view| view.key() == text(args, "view")) else { return };
                let set = view.save(store).then_some(()).ok_or_else(|| prefs::not_saved(prefs::TAB_CARDS.key));
                quietly(s, set);
            }
            "tiles" => TileShape::from_index(ix).switches().into_iter().for_each(|(switch, on)| s.set_choice(switch, on)),
            "previews" => {
                s.set_switch(prefs::HOVER_CARDS, on);
                s.set_switch(prefs::PAGE_PREVIEWS, args["page"] == true);
            }
            "tabsOnTop" => {
                if s.tabs_on_top() != on {
                    s.toggle_tabs_on_top();
                }
            }
            "frame" => {
                let set = args["margin"].as_u64().and_then(|m| u8::try_from(m).ok()).map_or(Ok(()), |m| frame::set_margin(store, m));
                quietly(s, set);
            }
            "corners" => {
                let Some(corners) = Corners::parse(text(args, "name")) else { return };
                let set = if library::glass_on(store) { library::set_corners(store, corners) } else { library::set_classic_corners(store, corners) };
                quietly(s, set);
            }
            "theme" => {
                let Some(card) = theme().and_then(|id| library::cards(store).into_iter().find(|c| c.id == id)) else { return };
                let set = if card.withdrawn {
                    Err("This theme was withdrawn as unsafe and cannot be used. Remove it below.".to_owned())
                } else {
                    library::select(store, card.id.clone(), card.scheme)
                };
                s.settings.themes.focused = Some(card.id);
                quietly(s, set);
            }
            "editColors" => {
                let Some(card) = theme().and_then(|id| library::cards(store).into_iter().find(|c| c.id == id)) else { return };
                match card.stored.filter(|_| card.editable) {
                    Some(own) => {
                        let shown = &mut s.settings.themes.colors;
                        *shown = if *shown == Some(own) { None } else { Some(own) };
                    }
                    None => duplicate(s, page, &card.id),
                }
            }
            "duplicateTheme" => {
                if let Some(id) = theme() {
                    duplicate(s, page, &id);
                }
            }
            "color" => {
                let set = id.map_or(Ok(()), |id| theme::set_color(store, id, text(args, "name"), text(args, "text"), browser_core::now()));
                quietly(s, set);
            }
            "pageCss" => {
                let set = id.map_or(Ok(()), |id| library::set_page_css(store, id, on));
                quietly(s, set);
            }
            "pages" => {
                let set = id.map_or(Ok(()), |id| library::set_pages(store, id, on));
                quietly(s, set);
            }
            "removeTheme" => {
                let Some(id) = id else { return };
                let removed = library::remove(store, id);
                let kept = &mut s.settings.themes;
                kept.focused = None;
                kept.colors = kept.colors.filter(|c| *c != id);
                kept.pending = kept.pending.take().filter(|p| p.existing != Some(id));
                s.settings.report(page, removed, "Removed.");
            }
            "removeLook" => {
                let Some(id) = id else { return };
                let removed = if text(args, "kind") == "effect" { library::remove_effect(store, id) } else { library::remove_backdrop(store, id) };
                s.settings.report(page, removed, "Removed.");
            }
            "loadTheme" => add(s, page, read::<D>(args, theme::MAX_THEME_BYTES)),
            "loadBackdrop" => {
                let added = read::<D>(args, MAX_BACKDROP_BYTES).and_then(|css| library::add_backdrop(store, &css, browser_core::now()));
                s.settings.report(page, added.map(drop), "Added and chosen.");
            }
            "loadEffect" => {
                let added = read::<D>(args, MAX_EFFECT_BYTES).and_then(|css| library::add_effect(store, &css, browser_core::now()));
                s.settings.report(page, added.map(drop), "Added and chosen.");
            }
            "pasteTheme" => {
                let css = text(args, "text");
                add(s, page, if css.trim().is_empty() { Err("The clipboard holds no text.".to_owned()) } else { Ok(css.to_owned()) });
            }
            "github" => ask_github(s, page, Some(github), None),
            "updateTheme" => {
                let repo = library::cards(store).into_iter().find(|c| id.is_some() && c.stored == id).and_then(|c| c.repo_id);
                ask_github(s, page, None, id.zip(repo));
            }
            "confirmTheme" => {
                let Some(pending) = s.settings.themes.pending.take() else { return };
                let saved = fetch::confirm(&s.core.disk, &pending, browser_core::now());
                installed_theme(s, page, saved, &format!("Installed. {STYLES_OFF}"));
            }
            "cancelTheme" => s.settings.themes.pending = None,
            "official" => ask_official(s, page, None),
            "takeThemeOffer" => take_offer(s, page, now),
            "dropThemeOffer" => s.settings.themes.sheet.clear(),
            "installOfficial" => install_official(s, page, text(args, "id")),
            "resetLook" => {
                let reset = library::reset(store);
                s.settings.report(page, reset, "Appearance reset to Tarn.");
            }
            _ => return known.set(false),
        }
        changed(s);
    });
    known.get().then_some(out)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use browser_core::extensions::install::STORE_CONFIRM_DELAY;

    use super::*;
    use crate::data::Memory;

    #[test]
    fn an_offer_of_the_gallery_is_taken_only_once_confirmed_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::<Memory>::open(dir.path(), Arc::new(|| {}));
        session.call(r#"{"do": "settingsPage", "id": "appearance"}"#);
        let tab = session.shell.model.active.unwrap();
        let now = Instant::now();
        session.shell.settings.themes.sheet.show(tab, StoreOffer::Unlisted("fjord".into()), now);
        let first = |session: &mut Session<Memory>| session.all()["parts"]["settingsPage"]["blocks"][0]["rows"][0].clone();
        assert_eq!((&first(&mut session)["title"], &first(&mut session)["acts"][0]["label"]), (&json!("Install an official theme?"), &json!("Continue")));
        let offered = |session: &Session<Memory>| session.shell.settings.themes.sheet.shown().is_some();
        let take = |session: &mut Session<Memory>, more: Value, at| session.call_at(&rows::with(bare("takeThemeOffer"), more), at);
        let late = now + STORE_CONFIRM_DELAY + Duration::from_secs(1);
        assert_eq!(take(&mut session, json!({}), late)["result"]["confirm"]["title"], "Install an official theme?");
        assert!(offered(&session));
        take(&mut session, json!({ "confirmed": true }), now);
        assert!(offered(&session), "a press meant for what was there before takes nothing");
        session.shell.core.disk.set_setting(fetch::DOWNLOADS_SETTING, "off").unwrap();
        take(&mut session, json!({ "confirmed": true }), late);
        assert!(!offered(&session));
        assert!(!session.shell.settings.themes.busy, "downloads went off while the card stood: nothing is fetched");
        assert_eq!(session.shell.settings.message.as_ref().map(|m| m.text.as_str()), Some(fetch::STORE_DOWNLOADS_OFF));
    }
}

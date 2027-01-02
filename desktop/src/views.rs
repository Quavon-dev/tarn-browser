// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window: the sidebar (or a tab row) on the backdrop, one content card with the toolbar and
//! page, and floats (command bar, menus) above both.

use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::command::Connection;
use browser_core::tabs::TabKey;
use rune::{
    Align, Color, Cursor, Cx, Drag, El, Key, KeyEvent, Phase, ScrollSpec, Side, SpringPair, TextEdit, Transition, Tx, col, el, oklch, row, spacer, text,
    text_input,
};

use crate::design::{self, Palette, motion, radius, size, space, text as type_};
use crate::drag::{Held, STRIP_GAP, STRIP_TILE_GAP, Target, Zone};
use crate::icons::glyph;
use crate::keys::{self, Command};
use crate::menus::pop;
use crate::picker::Aim;
use crate::sidebar::{self, DRAGGED};
use crate::state::windows::Start;
use crate::state::{Layout, Overlay, Pick, Section, State, Tab, shield_label};
use crate::tip::{self, Tip};
use crate::tools::Shot;
use crate::web::{Drawn, View};

/// The window is see-through on macOS, so its glass and the pages under it show.
pub const GLASS: bool = cfg!(target_os = "macos");

pub fn space_colour(hue: f32, dark: bool) -> Color {
    let (lightness, chroma) = if dark { (0.72, 0.11) } else { (0.62, 0.12) };
    oklch(lightness, if hue == crate::state::GREY { 0.0 } else { chroma }, hue)
}

/// A space's colour: the one the user typed or picked by name, else the accent.
pub fn space_ink(sp: &crate::state::Space, p: &Palette, dark: bool) -> Color {
    sp.rgb.map(Color::srgb).or_else(|| Some(space_colour(sp.hue?, dark))).unwrap_or(p.accent)
}

pub fn key_id(k: TabKey) -> String {
    format!("{}{}", if k.private { "p" } else { "d" }, k.id)
}

fn initial_fill(hue: u32, dark: bool) -> rune::Color {
    if dark { oklch(0.4, 0.05, hue as f32) } else { oklch(0.88, 0.04, hue as f32) }
}

/// The palette's own ink, unless the icon stands where that is made for another ground.
fn initial_ink(fill: rune::Color, p: &Palette) -> rune::Color {
    let reads = browser_core::theme::contrast(design::packed(p.ink_muted), design::packed(fill)) >= 4.5;
    if reads { p.ink_muted } else { sidebar::letter_ink(fill) }
}

/// The site's icon, or until it has one, its initial on a tint of its host.
pub fn favicon(t: &Tab, px: f32, p: &Palette, dark: bool) -> El {
    if t.failed {
        return el().size(px, px).center().child(glyph("triangle-alert", px * 0.9, p.ink_muted));
    }
    if let Some(icon) = &t.icon {
        return el().size(px, px).radius(px * 0.2).pixels_fit(icon, rune::SurfaceFit::Fit);
    }
    if t.loading && t.title.is_empty() {
        return el().size(px, px).center().child(glyph("reload", px * 0.8, p.ink_faint));
    }
    let hue = t.host.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    match t.host.trim_start_matches("www.").chars().find(|c| c.is_alphanumeric()) {
        Some(initial) => letter_icon(initial, hue, px, p, dark),
        None => el().size(px, px).center().child(glyph("globe", px * 0.85, p.ink_faint)),
    }
}

/// `initial` on a tint of `hue`, in degrees, for a site without an icon.
pub fn letter_icon(initial: char, hue: u32, px: f32, p: &Palette, dark: bool) -> El {
    let fill = initial_fill(hue, dark);
    let ink = initial_ink(fill, p);
    el().size(px, px)
        .radius(px * 0.25)
        .fill(fill)
        .center()
        .child(text(initial.to_uppercase().to_string()).font(rune::TextStyle::new(px * 0.6, 600.0)).color(ink))
}

/// A field for sentences, whose misspelled words the system's checker marks; WebKit's pages have
/// that on the Mac, where Tarn's own fields go without. Never at Lockdown.
pub fn prose(s: &State, field: El) -> El {
    field.spellcheck(spells(cfg!(target_os = "macos"), s.shield()))
}

fn spells(mac: bool, level: shield::ShieldLevel) -> bool {
    !mac && level != shield::ShieldLevel::Lockdown
}

pub fn button(key: impl Into<String>, name: &'static str, label: &'static str, p: &Palette) -> El {
    button_with(key, label, p).child(glyph(name, size::ICON, p.ink_muted))
}

/// The same without its icon, for one that draws its own.
pub fn button_with(key: impl Into<String>, label: impl Into<String>, p: &Palette) -> El {
    let label = label.into();
    el().key(key.into())
        .role("button")
        .label(label.clone())
        .tip(label, None)
        .focusable(true)
        .size(size::BUTTON, size::BUTTON)
        .radius(radius::CONTROL)
        .center()
        .hover_fill(p.hover)
        .press_fill(p.press)
}

pub fn is_dark(s: &State, cx: &Cx<State>) -> bool {
    let own = s.draws_dark(cx.system_dark()) || s.shows_night();
    s.paper().map_or(own, |paper| paper == crate::reader::Paper::Dark)
}

/// Whether the page alone fills the window. While an agent uses this window its bar stays in
/// sight (S22).
pub fn alone(s: &State) -> bool {
    s.page_fullscreen.is_some_and(|key| s.model.active == Some(key) && !s.owns_full_screen(key)) && s.agent_banner().is_none()
}

/// The page that lies under the whole window, the sidebar and the bar included: the shown tab's,
/// alone, in the engine whose view can go below what this shell draws.
pub fn page_beneath(s: &State) -> Option<TabKey> {
    lone_page(s).filter(|key| !s.awaits_page(*key) && s.pages[key].slot().is_some() && matches!(s.pages[key].view, View::WebKit { .. }))
}

pub const COVERED: Duration = Duration::from_millis(100);

/// How long a page stays under what covers it; the reader's paper and a private space's ground fade in over it.
fn covers_in(s: &State) -> Duration {
    if s.reading() || dims(s) { 2 * COVERED } else { COVERED }
}

/// Whether the page that leaves is of a space that is not private and what comes is, or the reverse.
fn dims(s: &State) -> bool {
    !s.still() && s.page_leaves.get().is_some_and(|(key, _)| key.private != s.model.private())
}

/// A private space's ground comes over the page it was opened from and goes with what stands on it.
fn ground_fades(s: &State, dims: bool) -> Transition {
    if s.still() || s.reading() || !(dims || s.model.private()) {
        return crate::reader::fades(s, true);
    }
    let (comes, spring) = if dims { (Transition::opacity(), motion::POP_IN) } else { (Transition::none(), motion::INSTANT) };
    Transition::asymmetric(comes, Transition::opacity()).springs(rune::SpringPair::new(spring, motion::PANEL))
}

/// The page that lay under the window, until what covers it is on screen: the system takes its views
/// away some frames before it shows what this shell draws, which would leave a hole.
fn page_leaving(s: &State, covered: bool) -> Option<El> {
    let (key, _) = s.page_leaves.get().filter(|(_, covered)| covered.is_none_or(|at| at.elapsed() < covers_in(s)))?;
    let drawn = s.model.active == Some(key) || crate::split::shown(s).is_some_and(|split| split.shares().iter().any(|(k, _)| *k == key));
    let slot = s.pages.get(&key)?.slot().filter(|_| covered || !drawn)?;
    Some(
        el().key(format!("page-bed-{}", key_id(key)))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .transition(Transition::none())
            .native_view_under(slot),
    )
}

/// Whether the page that left is covered for long enough to go.
pub fn poll_leaving(s: &State, tx: &mut Tx) -> bool {
    let Some((_, Some(at))) = s.page_leaves.get() else { return false };
    if let Some(left) = covers_in(s).checked_sub(at.elapsed()).filter(|left| !left.is_zero()) {
        tx.wake_after(left);
        return false;
    }
    s.page_leaves.set(None);
    true
}

/// How long a page keeps its width while the sidebar or the assistant slides in over it.
pub const DOCKS: Duration = Duration::from_millis(250);

/// Whether they have slid in, so that the page makes room for it.
pub fn poll_docking(s: &State, tx: &mut Tx) -> bool {
    let (docked, Some(at)) = s.docks.get() else { return false };
    if let Some(left) = DOCKS.checked_sub(at.elapsed()).filter(|left| !left.is_zero()) {
        tx.wake_after(left);
        return false;
    }
    s.docks.set((docked, None));
    true
}

/// The shown tab's page where nothing but the sidebar and the bar lies around it.
fn lone_page(s: &State) -> Option<TabKey> {
    s.model.active.filter(|key| s.pages.contains_key(key) && shown_alone(s))
}

/// Whether all the window shows of a page is why it did not load.
pub fn error_alone(s: &State) -> bool {
    shown_alone(s) && s.mini.is_none() && s.shows_load_error()
}

fn shown_alone(s: &State) -> bool {
    !alone(s) && crate::split::shown(s).is_none() && !s.responsive() && crate::split::frame(s).is_none()
}

/// Whether the shown tab's page starts at the window's top edge, under the window's own buttons.
fn page_on_top(s: &State) -> bool {
    s.mini.is_none()
        && !s.on_start_page()
        && (toolbar_in_sidebar(s) || s.toolbar_hidden())
        && shown_alone(s)
        && !s.page_replaced()
        && s.agent_banner().is_none()
        && s.panel_name().is_none()
        && !s.marks_bar.get()
}

/// Where something `wide` in the middle of the page's top starts: `gap` from the edge, or below the
/// window's own buttons where the two would meet.
pub fn below_buttons(s: &State, gap: f32, wide: f32) -> f32 {
    let buttons = 2.0 * s.buttons.get();
    if buttons > 0.0 && page_on_top(s) && s.page_room() < wide + buttons { size::HEADER } else { gap }
}

/// What lies under a mini window's bar, whose glass it is chosen for: the page, or the fixed ground.
pub fn mini_ground(s: &State, reduced: bool) -> El {
    let bed = page_beneath(s);
    s.choose_sheet(reduced, bed.is_some());
    let stage = el().key("stage").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    if let Some((key, slot)) = bed.and_then(|key| Some((key, s.pages.get(&key)?.slot()?))) {
        s.page_leaves.set(Some((key, None)));
        return stage.child(page_view(s, key, "page-bed", |at| at.native_view_under(slot))).children(page_wait(s, key));
    }
    let ground = el().key("page-ground").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().fill(s.secure_ground());
    stage.children(page_leaving(s, false)).child(ground.on_layout_tx(page_covered)).children(page_echo(s))
}

/// The ground lies over the page that left, which goes once that is on screen.
fn page_covered(s: &mut State, _: [f32; 4], tx: &mut Tx) {
    s.page_leaves.set(s.page_leaves.get().map(|(key, _)| (key, Some(Instant::now()))));
    tx.wake_after(covers_in(s));
}

/// A page drawn offscreen goes on under the sidebar and the bar (`web::Page::echo`), for their glass
/// to blur; a view beneath them does so itself.
fn page_echo(s: &State) -> Option<El> {
    let page = &s.pages[&lone_page(s).filter(|key| s.page_usable(*key))?];
    let part = |pixels: &rune::Pixels, (left, top): (f32, f32)| {
        let (w, h) = pixels.size();
        let (w, h) = (w as f32 / page.scale, h as f32 / page.scale);
        (w > 0.0).then(|| el().absolute(left, top).size(w, h).fill(Color::WHITE).child(el().w_full().h_full().pixels_fit(pixels, rune::SurfaceFit::Fill)))
    };
    let (x, y) = page.within.get()?;
    let (w, h) = page.pixels.as_ref().map_or((0, 0), rune::Pixels::size);
    let (after, below) = (x + w as f32 / page.scale, y + h as f32 / page.scale);
    let parts = page.echo.iter().zip([(0.0, 0.0), (after, 0.0), (x, 0.0), (x, below)]).filter_map(|(pixels, at)| part(pixels, at));
    let cover = el().key("page-echo").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).clip_rounded(0.0).a11y_hidden();
    Some(cover.children(parts))
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let taken = cx.chrome_insets();
    window(s, cx, (taken.leading, taken.trailing))
}

/// The browser window, clear of what its own buttons take at the left and at the right.
pub fn window(s: &State, cx: &mut Cx<State>, (lead, trail): (f32, f32)) -> El {
    engine::startup::mark("first window render");
    if let Some(drawn) = engine::startup::frames_traced().then(|| s.drawn_at.replace(Some(Instant::now()))).flatten() {
        engine::startup::frame("interval", drawn.elapsed());
    }
    let _span = engine::startup::span("render");
    let dark = is_dark(s, cx);
    cx.press_on_return();
    if s.page_takes_keys() || s.setup_shown().is_some() || s.library.shelf == Some(crate::library::Shelf::Import) {
        cx.no_focus_rescue();
    }
    s.drawn_dark.set(dark);
    s.drawn_private.set(s.model.private());
    s.heard.set(cx.a11y_active());
    crate::tip::prepare(s, cx, dark);
    s.backdrop.focused.set(cx.window_focused());
    s.backdrop.system_still.set(cx.system_reduced_motion());
    size::set_compact(browser_core::prefs::COMPACT.on(&s.core.disk));
    s.choose_corners(dark);
    // The assistant lies under the window's buttons instead of the page, except below the top bar.
    let beyond = if s.assistant.open && s.layout != Layout::TopTabs { 0.0 } else { trail };
    s.buttons.set(beyond);
    s.marks_bar.set(crate::marks_bar::shows(s));
    s.drawn_size.set(Some(cx.window_size().into()));
    let cover = crate::tools::cover(s, &s.palette(dark));
    let covered = cover.is_some();
    let (ground, scenery) = crate::backdrop::ground(s, &s.palette(dark));
    let bed = page_beneath(s).filter(|_| !covered);
    if let Some(key) = bed {
        s.page_leaves.set(Some((key, None)));
    }
    let split = !covered && crate::split::over_page(s);
    // The page still lies under the paper or the ground that fades in over it.
    let dims = dims(s);
    let papered = bed.is_none() && (dims || s.reading() && !s.still() && s.page_leaves.get().is_some());
    s.choose_sheet(cx.system_reduced_transparency(), bed.is_some() || split || papered);
    s.themes.asked.set((cx.system_reduced_transparency(), cx.system_increased_contrast()));
    let p = s.palette(dark);
    cx.caption_color(match s.layout {
        Layout::TopTabs => p.ink,
        _ if !s.on_start_page() => s.sheet_palette(size::FIELD, dark).ink,
        Layout::Sidebar => s.sheet_palette(s.sidebar_width, dark).ink,
        Layout::Gestures => p.ink,
    });
    let instant = s.resizing || s.prefs.reduce_motion;
    let (docked, was) = ([s.docked(), s.assistant.open], s.docks.get().0);
    if docked != was {
        let arrives = docked.iter().zip(was).any(|(now, was)| *now && !was);
        s.docks.set((docked, (arrives && !instant).then(Instant::now)));
    }
    let setup = crate::settings::welcome::scenes::view(s, cx.window_size(), (lead, trail)).filter(|_| !covered);
    if let Some((_, ink)) = &setup {
        cx.caption_color(*ink);
    }
    let body = match s.layout {
        _ if setup.is_some() => col().key("behind-setup").w_full().h_full().min_h(0.0),
        // A page in full screen (a video) fills the window with nothing around it.
        _ if alone(s) => col().w_full().h_full().min_h(0.0).fill(Color::BLACK).children(s.active_tab().map(|t| tab_page(s, t, &p))),
        layout => {
            let top = layout == Layout::TopTabs;
            let beside = s.docked();
            let content = col()
                .key("content")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .motion(if instant { motion::INSTANT } else { motion::PANEL })
                .pl(if beside { s.sidebar_width + size::INSET } else { 0.0 })
                .pr(s.beside_page())
                .pt(if top { size::TOP_BAR + 2.0 * size::INSET } else { 0.0 })
                .child(card(s, cx, &p, dark, (if beside { 0.0 } else { lead }, if top { 0.0 } else { beyond }), cover))
                .children((layout == Layout::Gestures).then(|| crate::swipe::bar(s, dark)));
            let mut stage = el().key("stage").grow(1.0).h_full().min_w(0.0).min_h(0.0);
            stage = match bed.and_then(|key| Some((key, s.pages.get(&key)?.slot()?))) {
                // Under everything the shell draws, so the sidebar and the bar are glass over it.
                Some((key, slot)) => stage
                    .child(page_view(s, key, "page-bed", |at| at.native_view_under(slot)))
                    .children(crate::safety::slim_blurs(s))
                    .children(page_wait(s, key)),
                None => stage
                    .children(page_leaving(s, covered))
                    .children(crate::safety::slim_blurs(s))
                    .child(
                        el().key("page-ground")
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .a11y_hidden()
                            .gradient(ground[0], ground[1])
                            .transition(ground_fades(s, dims))
                            .on_layout_tx(page_covered),
                    )
                    .children(crate::backdrop::lake(s))
                    .children(crate::backdrop::view(s, true))
                    .children(scenery)
                    .children(page_echo(s).filter(|_| !covered))
                    .children(crate::swipe::deck_ground(s)),
            };
            stage = stage.child(content);
            stage = match layout {
                Layout::Sidebar => {
                    let _span = engine::startup::span(engine::startup::SIDEBAR_FRAME);
                    stage.children(crate::sidebar::sheet(s, dark, lead))
                }
                Layout::TopTabs => stage.child(top_bar(s, dark, (lead, beyond))),
                Layout::Gestures => stage,
            };
            stage.w_full().children(crate::assistant::sheet(s, dark, trail))
        }
    };
    let mut root = col().key("window").w_full().h_full().overlay_target(DRAGGED).gradient(p.backdrop, p.backdrop_to);
    root = root.child(body.mount_whole());
    if !cfg!(target_os = "macos") {
        root = root.on_button(|s: &mut State, button: rune::PointerButton, _: &mut Tx| {
            let step = matches!(button, rune::PointerButton::Back | rune::PointerButton::Forward);
            if step {
                s.step_history(button == rune::PointerButton::Back);
            }
            step
        });
    }
    // Over the window it gives way to, which is there at once.
    root = root.children(setup.map(|(stage, _)| {
        let leaves = Transition::asymmetric(Transition::none(), Transition::opacity().combined(Transition::scale(1.05)));
        let leaves = if s.still() { Transition::none() } else { leaves.springs(SpringPair::new(motion::PANEL, motion::LEAVE)) };
        el().key("first-start").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).transition(leaves).child(stage)
    }));
    root = root.children(crate::sidebar::floats(s, &p, dark)).child(crate::switcher::view(s, dark));
    root = root.children(crate::grow::view(s, cx, dark));
    if let Some(edit) = &s.address {
        root = root.child(address_suggestions(s, edit, &p, dark));
    }
    let high = cx.window_size().1 - crate::outdated::taken(s);
    root = root
        .children(crate::library::quick_links::card(s, dark))
        .children(crate::reader::card(s, dark))
        .children(crate::extensions::popup(s, &p, high))
        .children(crate::extensions::ask(s));
    root = root.children(crate::safety::site_card(s, cx, dark).into_iter().flatten()).children(crate::spaces::card(s, dark, high));
    root = root.children(crate::menus::render(s, &p, &s.at)).children(crate::settings::welcome::intro::view(s, cx.window_size()));
    actions(crate::outdated::over_bar(s, root))
}

/// Lets the shortcuts run in the window `root` is of.
pub fn actions(root: El) -> El {
    keys::specs().fold(root, |root, spec| {
        let c = spec.command;
        let kept = keys::before_page().any(|k| k.command == c);
        root.on_action_id(spec.id, move |s: &mut State, tx: &mut Tx| {
            if c == Command::UndoClose && undoes_typing(s, tx) {
                return false;
            }
            if !kept && !cfg!(target_os = "macos") && s.model.active.is_some_and(|key| page_focused(key, tx) && usable(s, key).is_some()) {
                s.page_first = Some(c);
                return false;
            }
            run_command(s, c, tx);
            true
        })
    })
}

/// What a shortcut does; the keys for each live in `keys::Bindings` and can be changed. A menu that
/// was open makes room for it.
pub fn run_command(s: &mut State, c: Command, tx: &mut Tx) {
    let open = s.menu.as_ref().map(|m| m.anchor.clone());
    perform(s, c, tx);
    if open.is_some_and(|anchor| crate::menus::hangs_from(s, &anchor)) {
        s.menu = None;
        s.lands(tx);
    }
}

fn perform(s: &mut State, c: Command, tx: &mut Tx) {
    if crate::state::windows::mini::command(s, c, tx) {
        return;
    }
    match c {
        Command::Themes => return crate::settings::show(s, Section::Themes, tx),
        Command::SyncSettings => return crate::settings::show(s, Section::Sync, tx),
        Command::AddTheme => s.add_file(crate::themes::library::Kind::Theme, tx),
        Command::SpaceTheme => crate::themes::library::space_menu(s, tx),
        Command::NextBackdrop | Command::NextEffect | Command::LiquidGlass | Command::GlassStyle => s.step_look(c),
        Command::CheckForUpdates => s.check_for_updates(),
        Command::RestartToUpdate => s.restart_to_update(tx),
        Command::SyncNow => s.sync_now(),
        Command::BookmarkPage | Command::SaveForLater => {
            if let Some(key) = s.model.active {
                if c == Command::BookmarkPage { s.toggle_bookmark(key) } else { s.save_for_later(key) }
            }
        }
        Command::BookmarkAll => s.bookmark_all(),
        Command::SetUp => s.begin_setup(),
        Command::ShowBookmarks
        | Command::ShowHistory
        | Command::ShowDownloads
        | Command::ImportData
        | Command::ShowNotes
        | Command::ShowSnippets
        | Command::ShowEasels
        | Command::ShowSnapshots
        | Command::ShowMemory => {
            if let Some(shelf) = crate::menus::more::shelf(c) {
                s.toggle_shelf(shelf);
            }
        }
        Command::ImportBookmarks => s.pick_bookmark_file(tx),
        Command::ExportBookmarks => s.export_bookmarks(tx),
        Command::NewNote => s.new_entry(crate::library::Shelf::Notes),
        Command::NewSnippet => s.new_entry(crate::library::Shelf::Snippets),
        Command::NewEasel => s.new_entry(crate::library::Shelf::Easels),
        Command::SaveSnapshot => s.new_entry(crate::library::Shelf::Snapshots),
        Command::ClipToEasel => s.clip_to_easel(),
        Command::ShowArchived => s.show_archived(),
        Command::AddQuickLink => s.add_quick_link(),
        Command::ToggleQuickLinks => s.toggle_quick_links(),
        Command::ClearHistory => crate::menus::more::clear_history(s, "page-menu", tx),
        Command::Inspector => {
            if let Some(key) = s.model.active {
                s.inspect(key, None);
            }
        }
        #[cfg(target_os = "macos")]
        Command::MoveInspector => s.move_inspector(),
        Command::ViewSource => s.view_source(),
        Command::Measure => s.toggle_measure(),
        Command::DeviceSize => s.next_size(),
        Command::LocalServers => crate::dev::servers_menu(s, tx),
        Command::DeveloperTools => s.toggle_developer(),
        Command::Assistant => s.toggle_assistant(),
        Command::AskPage => s.ask_page(None),
        Command::AskVoice => {
            s.show_assistant(true);
            tx.focus_when_shown("assistant-voice", true);
        }
        Command::NewChat => {
            s.show_assistant(true);
            s.new_chat();
        }
        Command::GroupWithAssistant => s.group_with_assistant(),
        Command::TidyTitles => s.tidy_titles(),
        Command::AiSettings => return crate::settings::show(s, Section::Ai, tx),
        Command::StopAgent => s.stop_agent(tx),
        Command::StopOutdated => s.stop_outdated(),
        Command::Reader => s.toggle_reader(),
        Command::PictureInPicture => s.picture_in_picture(),
        Command::Screenshot => s.capture(Shot::Visible),
        Command::ScreenshotArea => s.capture(Shot::Area),
        Command::ScreenshotFull => s.capture(Shot::FullPage),
        Command::SavePdf => s.capture(Shot::Pdf),
        Command::OpenFile => s.open_file(tx),
        Command::Extensions => return crate::settings::show(s, Section::Extensions, tx),
        Command::InstallExtension => s.choose_package(false, tx),
        Command::CloseSidePanel => drop(s.close_panel()),
        Command::Share => crate::menus::more::share(s, tx),
        Command::ZapElement => s.pick(Aim::Hide),
        Command::ScreenshotElement => s.pick(Aim::Capture),
        Command::InsertSnippet => crate::menus::insert_snippet(s, "page-menu", tx),
        #[cfg(target_os = "macos")]
        Command::FillPassword => s.fill_password(),
        Command::ReadAloud => s.read_aloud(),
        Command::TranslatePage => s.translate_page(),
        Command::KeepPeek => s.grow_peek(tx),
        Command::OpenInTarn => crate::state::windows::mini::keep(s, tx),
        Command::PlayPause => s.press_media(browser_core::media::Control::PlayPause),
        Command::ShowPlaying => s.show_playing(),
        Command::AllTabs => s.toggle_deck(tx),
        Command::SwipeGestures => s.flip(browser_core::prefs::GESTURES, "Swipe gestures"),
        Command::AutoPictureInPicture => s.flip(browser_core::prefs::AUTO_PICTURE_IN_PICTURE, "Picture in Picture when leaving a tab"),
        Command::QrCode => crate::menus::more::qr_code(s, tx),
        Command::NewTab => s.new_tab_key(),
        Command::EditAddress => s.edit_address(),
        Command::CommandBar => s.open_command(),
        // ⌘W closes the window it is pressed in, as in every Mac app: Settings, or else a tab.
        Command::CloseTab if tx.window_key() == Some("settings") => tx.close_window(),
        // ⌘W in a DevTools window closes that.
        Command::CloseTab if engine::osr::close_key_inspector() => {}
        Command::CloseTab => return s.close_shown(tx),
        Command::UndoClose => {
            if tx.window_key() != Some("settings") && !undo_in_page(s, tx) {
                s.undo_step();
            }
        }
        Command::DeleteSpace if s.closes(s.space()) => s.close_private(s.space(), tx),
        Command::NewSpace | Command::EditSpace | Command::DeleteSpace | Command::NewProfile | Command::EditProfile | Command::DeleteProfile => s.edit_space(c),
        Command::SeparateSignIns => crate::spaces::switch_separate(s, tx),
        Command::NewWindow => s.open_window(Start::New, tx),
        #[cfg(target_os = "macos")]
        Command::NewChromiumWindow => s.new_chromium_window(tx),
        Command::ZoomWindow => tx.toggle_maximized(),
        #[cfg(target_os = "macos")]
        Command::BringAllToFront => crate::native::bring_all_to_front(),
        Command::PrivateWindow => s.open_window(Start::Private, tx),
        Command::BurnerWindow => s.open_window(Start::Burner, tx),
        Command::CloseWindow => tx.close_window(),
        #[cfg(not(target_os = "macos"))]
        Command::Quit => tx.request_quit(),
        Command::TabToWindow => {
            if let Some(key) = s.model.active {
                s.tear_off(key, None, tx);
            }
        }
        Command::NextRegion | Command::PreviousRegion => step_region(s, c == Command::PreviousRegion, tx),
        Command::ShareSpace | Command::ShareSpaces => {
            let ix = (c == Command::ShareSpace).then(|| s.space());
            s.share_space(ix, tx);
        }
        Command::ImportSpace => s.import_space(tx),
        Command::DeveloperProfile => s.developer_profile(),
        Command::ExportProfile => s.export_profile(),
        Command::DeleteProfileData => crate::spaces::confirm_delete_data(s, None, tx),
        Command::DefaultBrowser => s.become_default_browser(),
        Command::LiveFolder => s.ask_live_source(None),
        Command::LiveSource | Command::StopLive => {
            if let Some((folder, true)) = browser_core::live_folder::active_folder(&s.model) {
                if c == Command::LiveSource { s.open_live_source(folder) } else { s.stop_live(folder) }
            }
        }
        Command::RefreshClips => s.refresh_live_clips(),
        Command::ToastAction => s.press_toast(tx),
        Command::TabsOnTop => s.toggle_layout(Layout::TopTabs),
        Command::GesturesBar => s.toggle_layout(Layout::Gestures),
        Command::SidebarChats => s.flip(browser_core::prefs::SIDEBAR_CHATS, "Chats in the sidebar"),
        Command::SidebarBookmarks => s.flip(browser_core::prefs::SIDEBAR_BOOKMARKS, "Bookmarks in the sidebar"),
        Command::BookmarksBar => s.flip(browser_core::prefs::BOOKMARKS_BAR, "Bookmarks bar"),
        Command::ShowLibrary => s.toggle_library(),
        Command::ReadingList => s.show_reading_list(),
        Command::DuplicateTab => {
            if let Some(key) = s.model.active {
                s.duplicate(key);
            }
        }
        Command::HideSpace => s.toggle_space_hidden(s.space()),
        Command::BackHistory | Command::ForwardHistory => crate::menus::page_history(s, c == Command::BackHistory, tx),
        Command::ClearSite => crate::menus::clear_site(s, tx),
        Command::SiteSettings => s.toggle_site_card(tx),
        Command::ManageProfiles => return crate::settings::show(s, Section::Profiles, tx),
        Command::PrivacySettings => return crate::settings::show(s, Section::Privacy, tx),
        Command::PauseSite => s.toggle_pause(),
        Command::DarkSite => s.toggle_site_dark(),
        Command::EditSiteScript => s.edit_site_script(tx),
        Command::MuteSite => s.mute_site(),
        Command::SiteDefault => s.site_shield(None),
        Command::SiteStandard => s.site_shield(Some(shield::ShieldLevel::Standard)),
        Command::SiteStrict => s.site_shield(Some(shield::ShieldLevel::Strict)),
        Command::SiteLockdown => s.site_shield(Some(shield::ShieldLevel::Lockdown)),
        Command::Recent => crate::menus::recent(s, tx),
        Command::CloseAll => s.clear_tabs(),
        Command::CloseDuplicates => s.close_duplicates(),
        Command::RenameTab => {
            if let Some(key) = s.model.active {
                s.begin_rename(crate::state::sidebar::Subject::Tab(key));
            }
        }
        Command::NewFolder => s.new_folder(None),
        Command::NewGroup => s.new_group(None),
        Command::CleanUp => {
            s.clean_up();
            return;
        }
        Command::RecentTab | Command::RecentTabBack => s.press_switcher(c == Command::RecentTab),
        Command::FindInTabs => s.open_find_in_tabs(),
        Command::ToggleSplit => return s.toggle_split(),
        Command::SwapPanes => return s.swap_panes(),
        Command::NextPane | Command::PreviousPane => s.step_pane(c == Command::NextPane),
        Command::HoverCards => s.set_tab_look(browser_core::prefs::HOVER_CARDS, !s.bar.hover_cards),
        Command::FavoritesEverywhere => s.flip(browser_core::prefs::FAVORITES_EVERYWHERE, "Favorites in every space"),
        Command::AutoHideSidebar => return s.flip(browser_core::prefs::AUTO_HIDE_SIDEBAR, "Auto-hide for the sidebar"),
        Command::SidebarCalendar => s.set_calendar(!s.calendar_on()),
        Command::HideToolbar => s.flip(browser_core::prefs::HIDE_TOOLBAR, "Auto-hide for the toolbar"),
        Command::CompactToolbar | Command::SidebarToolbar => {
            use browser_core::prefs::ToolbarDesign;
            let to = if c == Command::CompactToolbar { ToolbarDesign::Compact } else { ToolbarDesign::Sidebar };
            s.set_toolbar(if ToolbarDesign::of(&s.core.disk) == to { ToolbarDesign::Classic } else { to });
        }
        Command::FullScreen => s.toggle_full_screen(tx),
        Command::UnreadDots => s.set_tab_look(browser_core::prefs::UNREAD_DOTS, !s.bar.unread_dots),
        Command::DimSleeping => s.set_tab_look(browser_core::prefs::DIM_SLEEPING, !s.bar.dim_sleeping),
        Command::AddToGroup
        | Command::CloseOthers
        | Command::CloseBelow
        | Command::RotateSplit
        | Command::LeaveSplit
        | Command::ResetTitle
        | Command::SleepOthers
        | Command::MoveToSpace
        | Command::ReturnPinned
        | Command::SetPinned
        | Command::CopyLink
        | Command::CopyClean
        | Command::CopyTitle
        | Command::CopyMarkdown => {
            if let Some(key) = s.model.active {
                tab_command(s, key, c, tx);
            }
        }
        Command::Stop => stop_page(s),
        Command::ReloadOrigin => {
            if let Some(key) = s.model.active {
                s.reload_with(key, crate::web::Page::reload_from_origin);
            }
        }
        Command::FindNext | Command::FindPrevious => {
            if s.find.is_none() || s.page_replaced() {
                open_find(s)
            } else {
                find_step(s, c == Command::FindNext, true)
            }
        }
        Command::Shortcuts => return crate::settings::show(s, Section::Shortcuts, tx),
        Command::ReopenTab => s.reopen_tab(),
        Command::NextTab => s.step_tab(true),
        Command::PreviousTab => s.step_tab(false),
        Command::ToggleSidebar => {
            if s.layout == Layout::Sidebar {
                s.sidebar = !s.sidebar;
            } else {
                s.set_layout(Layout::Sidebar);
            }
            return;
        }
        Command::NextSpace => s.step_space(1),
        Command::PreviousSpace => s.step_space(-1),
        Command::Back if s.setup_shown().is_some() && s.library.shelf.is_none() => s.setup_back(),
        Command::Back => s.go_back(),
        Command::Forward => s.with_page(|v| v.forward()),
        Command::Reload => s.reload_page(),
        Command::Find => open_find(s),
        Command::ZoomIn => zoom(s, Some(1.1)),
        Command::ZoomOut => zoom(s, Some(1.0 / 1.1)),
        Command::ZoomReset => zoom(s, None),
        Command::PinTab => {
            if let Some(k) = s.model.active {
                s.toggle_pin(k);
            }
        }
        Command::MuteTab => {
            if let Some(k) = s.model.active {
                s.toggle_mute(k);
            }
        }
        Command::BurnerTab => s.open_burner(),
        Command::PrivateSpace => s.private_space(),
        Command::ClosePrivateSpace => {
            if let Some(ix) = s.model.private_to_close() {
                s.close_private(ix, tx);
            }
        }
        Command::Print => s.with_page(|v| v.print()),
        Command::Settings => {
            let section = s.section;
            return crate::settings::show(s, section, tx);
        }
    }
    s.lands(tx);
}

pub fn tab_command(s: &mut State, key: TabKey, c: Command, tx: &mut Tx) {
    let Some(t) = s.tab(key) else { return };
    match c {
        Command::AddToGroup => crate::tab_menus::add_to_group(s, key, tx),
        Command::CloseOthers => s.close_others(key),
        Command::CloseBelow => s.close_batch(s.model.tabs_below(key)),
        Command::RotateSplit => s.rotate_split(key),
        Command::LeaveSplit => s.leave_split(key),
        Command::ResetTitle => s.rename_tab(key, ""),
        Command::SleepOthers => s.sleep_others(key),
        Command::MoveToSpace => crate::menus::move_to_space(s, key, tx),
        Command::ReturnPinned | Command::SetPinned => s.pinned_url(key, c == Command::SetPinned),
        Command::CopyLink | Command::CopyClean => s.copy_link(key, c == Command::CopyClean, tx),
        Command::CopyMarkdown | Command::CopyTitle => {
            let link = c == Command::CopyMarkdown;
            tx.copy(if link { browser_core::text::markdown_link(&t.title, &t.url) } else { browser_core::text::bounded_title(&t.title) });
            s.show_toast(if link { "Link copied" } else { "Title copied" });
        }
        _ => {}
    }
}

fn zoom(s: &mut State, by: Option<f64>) {
    if s.responsive() {
        return s.show_toast("Zoom is off while Responsive Size is on");
    }
    let mut shown = None;
    s.with_page(|p| {
        p.set_zoom(by.map_or(1.0, |f| p.zoom() * f));
        shown = Some(p.zoom());
    });
    if let Some(z) = shown {
        s.remember_zoom(z);
        s.show_toast(format!("Zoom {}%", (z * 100.0).round()));
    }
}

pub fn focus_page(s: &State, key: TabKey, tx: &mut Tx) {
    let Some(page) = s.pages.get(&key) else { return };
    match (&page.view, page.hosted()) {
        _ if page.drawn().is_some() => tx.focus(format!("page-{}", key_id(key)), false),
        (View::ChromiumNative { .. }, _) => tx.focus(format!("chromium-view-{}", key_id(key)), false),
        (_, Some(view)) => view.focus(),
        _ => {}
    }
}

/// F6: the keyboard goes from the page to the address, to the sidebar and round again.
fn step_region(s: &mut State, back: bool, tx: &mut Tx) {
    use browser_core::focus::{Region, next_region};
    let from = if tx.focus_within("sidebar") {
        Region::Sidebar
    } else if s.address.is_some() || (s.on_start_page() && s.start.focused) {
        Region::Address
    } else {
        Region::Page
    };
    let shown = s.model.active.filter(|k| s.library.shelf.is_none() && s.pages.contains_key(k));
    let next = next_region(from, back, shown.is_some(), s.docked());
    if next == Region::Address {
        return s.edit_address();
    }
    s.address = None;
    s.start.focused = false;
    s.leave_page_keys();
    match (next, shown) {
        (Region::Page, Some(_)) => s.want_page_keys(),
        _ => match s.active_tab() {
            Some(t) => tx.focus(format!("{}-{}", if t.kind == store::TabKind::Tile { "tile" } else { "tab" }, key_id(t.key)), true),
            None => tx.focus("new-tab", true),
        },
    }
}

fn open_find(s: &mut State) {
    if s.on_start_page() || s.library.shelf.is_some() {
        return;
    }
    if s.shows_pane() {
        return s.show_toast("Find does not search the JSON and source views.");
    }
    while s.close_tools() {}
    let text = s.find.as_ref().map(|e| e.text.clone()).unwrap_or_default();
    let mut edit = TextEdit::new(text.clone());
    edit.set_selection(0, text.len());
    edit.focused = true;
    s.find = Some(edit);
}

pub fn find_step(s: &mut State, forward: bool, next: bool) {
    let Some(q) = s.find.as_ref().map(|e| e.text.clone()) else { return };
    let Some(key) = s.model.active else { return };
    if q.is_empty() {
        s.with_page(|p| p.clear_find());
        s.find_count = None;
        return;
    }
    if let Some(page) = s.pages.get(&key) {
        page.find(&s.engine, key, &q, forward, next);
    }
}

/// Whether `ev` is Ctrl or Alt with a digit alone, which no page gets.
fn numbered(ev: &KeyEvent) -> bool {
    let digit = match &ev.key {
        Key::Command(c) => ('1'..='9').contains(c),
        Key::Text(t) => matches!(t.as_bytes(), [b'1'..=b'9']),
        _ => false,
    };
    digit && !ev.mods.shift && ev.mods.cmd != ev.mods.alt
}

/// Tab stays in the card in front: past its last field it would end up in the page, where Esc
/// closes nothing.
pub fn tab_in_card(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let card = match s.top_overlay() {
        Some(Overlay::Space) => "space-card",
        Some(Overlay::Style) => "style-picker",
        Some(Overlay::SiteCard) => "site-card",
        Some(Overlay::QuickLink) => "link-card",
        _ => return false,
    };
    if ev.key != Key::Tab || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    if ev.mods.shift {
        tx.focus_previous_in(card, true)
    } else {
        tx.focus_next_in(card, true)
    }
    true
}

/// ⌘1–9 picks a tab and ⌃1–9 a space; Esc closes what floats. These are fixed, not rebindable.
pub fn number_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.end_intro() || tab_in_card(s, ev, tx) || s.setup_key(ev, tx) {
        return true;
    }
    if ev.key == Key::Escape {
        return match s.top_overlay() {
            Some(Overlay::Command) => {
                s.leave_command();
                true
            }
            Some(card @ (Overlay::Space | Overlay::Style | Overlay::QuickLink)) => {
                s.leave_card(card);
                true
            }
            Some(overlay) => {
                s.close_overlay(overlay);
                true
            }
            None if s.leave_cert_question() || s.close_dev() || s.close_tools() || s.close_shelf() => true,
            None if stops_loading(s, ev, cfg!(target_os = "linux")) => {
                stop_page(s);
                true
            }
            None => false,
        };
    }
    if opens_menu(ev) && s.mini.is_none() && !alone(s) {
        crate::menus::app::show(s, crate::menus::app::ANCHOR, tx);
        return true;
    }
    let digit = match &ev.key {
        Key::Command(c) => c.to_digit(10),
        Key::Text(t) => t.chars().next().and_then(|c| c.to_digit(10)),
        _ => None,
    }
    .filter(|d| *d >= 1);
    let Some(d) = digit else { return false };
    if !ev.mods.cmd && if cfg!(target_os = "macos") { ev.mods.ctrl } else { ev.mods.alt } {
        s.switch_space(d as usize - 1);
    } else if ev.mods.cmd {
        s.select_slot(d as usize);
    } else {
        return false;
    }
    s.menu = None;
    s.lands(tx);
    true
}

/// After running a pick that may have asked for Settings.
fn after_pick(s: &mut State, tx: &mut Tx) {
    if let Some(text) = s.pending_copy.take() {
        tx.copy(text);
    }
    if let Some(c) = s.pending_command.take() {
        run_command(s, c, tx);
        return s.offer_hint(c, browser_core::now());
    }
    if s.want_settings {
        let section = s.section;
        crate::settings::show(s, section, tx);
    } else {
        s.lands(tx);
    }
}

/// One of the tabs on top, or a Favorite as a bare icon before them: what the row and the copy the
/// pointer lifts share.
fn top_tab(s: &State, t: &Tab, id: String, raised: bool, p: &Palette, dark: bool) -> El {
    let on = s.model.active == Some(t.key);
    let pane = s.tab_pane(on && raised, p);
    let tab = row().key(id).role("tab").a11y_selected(on).label(t.title.clone()).h(size::TAB).radius(radius::row()).center_y().child(pane);
    if t.kind == store::TabKind::Tile || s.drag.is_some_and(|d| d.holds(t.key) && d.as_tile()) {
        let bell = sidebar::waiting(t, p).map(|bell| bell.pin(None, Some(2.0), Some(2.0), None));
        return tab.tip(&t.title, None).w(size::TAB).center().child(favicon(t, size::FAVICON, p, dark)).children(bell);
    }
    // The strip has no room for a group's own row, so its tabs wear its colour.
    let group = s.group_of(t.key).map(|g| {
        let line = el().w_full().max_w(48.0).h(2.0).radius(1.0).fill(space_colour(crate::state::group_hue(g), dark));
        row().key("group-line").pin(Some(0.0), None, Some(0.0), Some(1.0)).center().inert().a11y_hidden().child(line)
    });
    tab.px(space::S4)
        .gap(space::S4)
        .children(group)
        .child(favicon(t, size::FAVICON, p, dark))
        .child(
            text(t.title.clone())
                .font(if on { type_::STRONG } else { type_::BODY })
                .color(p.ink)
                .truncate_fade()
                .tip_cut(&t.title)
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        )
        .children(sidebar::waiting(t, p))
        // Room for the cross that shows under the pointer.
        .children((s.bar.over_tab == Some(t.key)).then(|| el().w(space::S4).shrink()))
}

/// The tabs on top: Favorites as bare icons, then a tab each in equal shares of
/// the row, up to `size::TOP_TAB`. They are dragged as the sidebar's are.
fn tab_row(s: &State, p: &Palette, dark: bool, (lead, trail): (f32, f32)) -> El {
    let sp = s.current();
    let held = s.top_width();
    let (least, most) = (held.unwrap_or(size::TOP_TAB_MIN), held.unwrap_or(size::TOP_TAB));
    let lifted = s.drag.filter(|d| d.lifted);
    let item = |t: &Tab, zone: Zone, index: usize, joined: bool| {
        let key = t.key;
        let kid = key_id(key);
        let id = format!("top-tab-{kid}");
        let anchor = id.clone();
        let tab = sidebar::drag_tab(top_tab(s, t, id, !joined, p, dark), key, zone, index, 0)
            .focusable(true)
            .on_middle_press(move |s: &mut State, tx: &mut Tx| s.close_here(key, tx))
            .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| crate::tab_menus::tab(s, key, anchor.clone(), tx));
        let tab = if zone == Zone::Tiles {
            tab
        } else {
            let ends = t.kind == store::TabKind::Ephemeral;
            let (label, icon) = if ends { ("Close tab", "close") } else { ("Put tab to sleep", "minus") };
            let close = el()
                .key(format!("top-close-{kid}"))
                .role("button")
                .label(label)
                .tip(label, tip::keys(s, Command::CloseTab).filter(|_| ends))
                .size(18.0, 18.0)
                .radius(radius::CONTROL)
                .center()
                .group_opacity(0.0, 1.0)
                .hover_fill(p.press)
                .on_press(move |s: &mut State, tx: &mut Tx| s.close_here(key, tx))
                .child(glyph(icon, 11.0, p.ink_faint));
            let tab = tab.on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| s.over_top_tab(key, inside));
            tab.grow(1.0).w(least).min_w(least).max_w(most).hover_group().child(close.pin(None, Some(6.0), Some(6.0), None))
        };
        let tab = if s.model.active == Some(key) && !joined { tab } else { tab.hover_fill(p.hover) };
        sidebar::drag_pose(s, sidebar::track(tab, key), Held::Tab(key), zone, index, || top_tab(s, t, "lifted".into(), false, p, dark))
    };
    let gap = |key: &str| design::drop_target(el().key(key.to_owned()).h(size::TAB).radius(radius::row()), p);
    let mut tiles: Vec<El> = sp.tiles.iter().enumerate().map(|(i, t)| item(t, Zone::Tiles, i, false)).collect();
    if let Some(Target::Tile(at)) = lifted.and_then(|d| d.target).filter(|_| !tiles.is_empty()) {
        let ix = at.before.and_then(|k| sp.tiles.iter().position(|t| t.key == k)).unwrap_or(tiles.len());
        tiles.insert(ix, gap("top-tile-drop").w(size::TAB).transition(Transition::scale(0.9)));
    }
    let entries = s.top_entries();
    let n = entries.iter().map(Vec::len).sum::<usize>() as f32;
    let span = |n: f32, w: f32| (n * (w + STRIP_GAP) - STRIP_GAP).max(0.0);
    let (mut tabs, mut firsts, mut index) = (Vec::new(), Vec::new(), 0);
    for keys in &entries {
        firsts.push(index);
        let joined = keys.len() > 1;
        let cells = keys.iter().zip(index..).filter_map(|(key, i)| Some(item(s.tab(*key)?, Zone::Tabs, i, joined)));
        if joined {
            let (panes, on) = (keys.len() as f32, s.model.active.is_some_and(|a| keys.contains(&a)));
            let pair = row().key(format!("top-split-{}", key_id(keys[0]))).h(size::TAB).radius(radius::row()).gap(STRIP_GAP).center_y();
            let pair = pair.grow(panes).w(span(panes, least)).min_w(span(panes, least)).max_w(span(panes, most));
            let pair = if on { pair } else { s.lens(pair, false, p) };
            tabs.push(pair.child(s.tab_pane(on, p)).children(cells));
        } else {
            tabs.extend(cells);
        }
        index += keys.len();
    }
    if let Some(ix) = lifted.and_then(|d| d.strip_gap()) {
        let at = firsts.iter().filter(|first| **first < ix).count();
        tabs.insert(at, gap("top-tab-drop").grow(1.0).w(least).min_w(least).max_w(most));
    }
    let zone = |zone: Zone, key: &'static str, label: &str| {
        lifted.map(|d| sidebar::drop_zone(key, label, size::TAB, d.aims_at(zone), p).on_layout(sidebar::zone_rect(zone)))
    };
    let pin = if sp.pinned.is_empty() { zone(Zone::Pinned, "pinned-drop", "Pin") } else { None };
    let lane = row().key("top-tabs").grow(1.0).w(span(n, least)).gap(STRIP_GAP).on_layout(sidebar::zone_rect(Zone::Tabs)).children(tabs);
    // Favorites and the zone after them, which the tabs share their row with; without Favorites there is only a zone, before it.
    let (before, icons, wide) = if tiles.is_empty() {
        (zone(Zone::Tiles, "tiles-drop", "Add to Favorites").into_iter().chain(pin).collect::<Vec<_>>(), Vec::new(), 0.0)
    } else {
        let wide = tiles.len() as f32 * (size::TAB + STRIP_TILE_GAP) - STRIP_TILE_GAP + space::S4;
        let wide = if pin.is_some() { wide + PIN_ZONE + space::S4 } else { wide };
        let tiles = row().key("top-tiles").gap(STRIP_TILE_GAP).on_layout(sidebar::zone_rect(Zone::Tiles)).children(tiles);
        (Vec::new(), std::iter::once(tiles).chain(pin.map(|pin| pin.w(PIN_ZONE))).collect(), wide)
    };
    // Favorites stay in sight beside the tabs that scroll, unless they would take the row from them.
    let stay = wide <= 2.0 * size::TOP_TAB_MIN;
    let (before, icons, most) = if stay { ([before, icons].concat(), Vec::new(), span(n, most)) } else { (before, icons, wide + span(n, most)) };
    // Scrolls once its tabs are at their narrowest, with room around them for the shown one's shadow.
    let strip = col()
        .key(TOP_TABS)
        .h(TOP_ROW + 2.0 * space::S3)
        .my(-space::S3)
        .mx(-space::S2)
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(most.min(size::TAB))
        .max_w(most + 2.0 * space::S2)
        .scroll_x()
        .scroll_x_wheel(true)
        .scroll_edge_fade(space::S5)
        .child(row().w_full().h_full().px(space::S2).gap(space::S4).center_y().children(icons).child(lane));
    let r = row().key("tab-row").h(TOP_ROW).pl(lead).pr(trail).gap(space::S4).center_y().window_drag();
    let r = r.on_hover_change(|s: &mut State, inside: bool, tx: &mut Tx| {
        if !inside {
            s.leave_top(tx);
        }
    });
    r.children(before)
        .child(strip)
        .child(button("top-new", "plus", "New tab", p).tip("New Tab", tip::keys(s, Command::NewTab)).on_press(|s: &mut State| s.new_tab_key()))
}

/// The width of the zone to pin the first tab, between Favorites and the tabs on top.
const PIN_ZONE: f32 = 48.0;

/// The part of the tabs on top that scrolls.
const TOP_TABS: &str = "top-tabs-scroll";

/// Scrolls the shown tab into sight once it, its split, the layout or the window's size changes.
pub fn reveal_shown(s: &mut State, tx: &mut Tx) {
    let together = crate::split::shown(s).map_or(1, |split| split.panes().len());
    let shown = s.model.active.map(|key| (key, s.layout, (s.sidebar, s.bar.contents.downloads), s.size(), together));
    if std::mem::replace(&mut s.revealed, shown) == shown {
        return;
    }
    let Some((key, ..)) = shown else { return };
    if s.layout == Layout::TopTabs {
        tx.scroll_into_view_in(TOP_TABS, format!("top-tab-{}", key_id(key)));
    } else {
        tx.scroll_into_view_in(sidebar::LISTS, format!("tab-{}", key_id(key)));
    }
}

/// A row of the bar over the page with the tabs on top.
const TOP_ROW: f32 = (size::TOP_BAR - 2.0 * space::S3) / 2.0;

/// The tabs on top as one sheet over the page: the tabs, then the address between the page's
/// buttons and the downloads, the profile and the spaces.
pub(crate) fn top_bar(s: &State, dark: bool, (lead, trail): (f32, f32)) -> El {
    let p = &s.sheet_palette(size::TOP_BAR, dark);
    let sheet = el().key("top-bar").pin(Some(size::INSET), Some(size::INSET), Some(size::INSET), None).h(size::TOP_BAR);
    let lead = if lead > 0.0 { lead - size::INSET } else { 0.0 };
    let trail = (trail - size::INSET - space::S5).max(0.0);
    // Keyed, as the glass before it has more or fewer panes from page to page.
    let rows = col()
        .key("top-rows")
        .w_full()
        .pt(size::HEADER / 2.0 - size::INSET - TOP_ROW / 2.0)
        .px(space::S5)
        .child(tab_row(s, p, dark, (lead, trail)))
        .child(toolbar(s, dark, (0.0, 0.0)));
    s.glass(Some("top-bar"), sheet, size::TOP_BAR, radius::float(), dark).child(rows)
}

/// Tells the hidden bar where the pointer is. The top edge also reports a leave when the bar takes its place.
fn watch_toolbar(r: El) -> El {
    r.on_hover_change(|s: &mut State, inside: bool, tx: &mut Tx| s.over_toolbar(inside || tx.is_hovered("toolbar") || tx.is_hovered(crate::marks_bar::KEY)))
}

fn card(s: &State, cx: &Cx<State>, p: &Palette, dark: bool, (lead, trail): (f32, f32), cover: Option<El>) -> El {
    let (hides, hidden) = (s.toolbar_hides(), s.toolbar_hidden());
    let on_top = cover.is_none() && page_on_top(s);
    let content = engine::startup::span("content");
    let body = match cover {
        Some(cover) => match crate::backdrop::view(s, false) {
            Some(standing) => col().key("backed").grow(1.0).w_full().min_h(0.0).child(standing).child(cover),
            None => cover,
        },
        None if s.on_start_page() => start_page(s, p, dark),
        None => match crate::backdrop::view(s, false).filter(|_| error_alone(s)) {
            Some(standing) => col().key("backed").grow(1.0).w_full().min_h(0.0).child(standing).child(crate::split::view(s, p)),
            None => crate::split::view(s, p),
        },
    };
    drop(content);
    let bare = s.layout == Layout::TopTabs || toolbar_in_sidebar(s) || hidden;
    // Alone at the card's top the bookmarks take the line of the window's own buttons.
    let beside_buttons = bare && trail > 0.0 && s.marks_bar.get() && s.agent_banner().is_none();
    let marks = crate::marks_bar::view(s, dark, bare, if beside_buttons { trail } else { 0.0 });
    col()
        .key("card")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // What hangs from the toolbar hangs from the card's top edge while another sheet has it.
        .child(if bare {
            el().key("toolbar").w_full().h(if trail > 0.0 && !on_top && !beside_buttons { size::HEADER } else { 0.0 }).window_drag()
        } else {
            let bar = toolbar(s, dark, (lead, trail));
            if hides { watch_toolbar(bar) } else { bar }
        })
        .children(crate::agent::bar(s))
        .children(marks.map(|bar| if hides { watch_toolbar(bar) } else { bar }))
        .child(crate::extensions::beside(s, p, body))
        // Only a disc, or one pill for three buttons, under the window's own: enough to read them by.
        .children((trail > 0.0 && !s.on_start_page()).then(|| {
            let ((right, left), high) = if cfg!(target_os = "linux") { ((12.0, 5.0), 24.0) } else { ((size::INSET, size::INSET), size::FIELD) };
            let under = el().key("window-buttons").pin(None, Some((size::HEADER - high) / 2.0), Some(right), None).size(trail - left - right, high);
            s.glass(Some("window-buttons"), under, high, high / 2.0, dark)
        }))
        .children((on_top && trail > 0.0).then(|| el().key("page-drag").pin(Some(0.0), Some(0.0), Some(trail), None).h(space::S6).a11y_hidden().window_drag()))
        .children(hidden.then(|| {
            let edge = el().key("toolbar-edge").pin(Some(0.0), Some(0.0), Some(trail), None).h(browser_core::hover::EDGE_WIDTH).a11y_hidden();
            watch_toolbar(edge.on_pointer_move_local(|s: &mut State, _: rune::PointerEvent, _: &mut Tx| s.over_toolbar(true)))
        }))
        // Read while there is no peek too, as the first read of a place finds nothing.
        .children(crate::peek::view(s, cx.window_layout("card"), p, dark))
        .children(crate::toast::view(s, s.toast.as_ref()))
}

/// The site alone, where a full address has no room. One that does not fit loses its start, as its
/// end is what names the site.
pub fn host_text(host: &str, strong: bool, p: &Palette) -> El {
    let font = if strong { type_::STRONG } else { type_::BODY };
    let host_ = text(host).font(font).color(p.ink);
    let host_ = if browser_core::command::cuts_start(host) { host_.truncate_head() } else { host_.truncate() };
    host_.shrink().min_w(0.0)
}

/// The mark of a page's connection: its icon, that one's colour and what it says. Only a page that
/// is not secure gets the yellow and the shield with an exclamation mark.
pub fn connection_mark(connection: Connection, p: &Palette) -> (&'static str, Color, &'static str) {
    match connection {
        Connection::Secure => ("lock", p.ink, "Connection is secure"),
        Connection::NotSecure => ("shield-alert", p.not_secure, "Not Secure"),
        Connection::Unknown => ("globe", p.ink_muted, "Site settings"),
    }
}

/// The address: a click edits it in place, as ⌘L does.
fn address_button(p: &Palette) -> El {
    row()
        .key("address")
        .role("button")
        .label("Edit address")
        .focusable(true)
        .h(size::BUTTON)
        .shrink()
        .min_w(0.0)
        .ml(space::S3)
        .px(space::S4)
        .gap(space::S3)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.hover)
        .on_press(|s: &mut State| s.edit_address())
}

/// The way to every command where the system has no menu bar.
pub fn app_menu_button(s: &State, p: &Palette) -> Option<El> {
    crate::menus::app::needed().then(|| {
        let open = crate::menus::hangs_from(s, crate::menus::app::ANCHOR);
        button(crate::menus::app::ANCHOR, "menu", "Menu", p)
            .tip("Menu", Some(keys::label("f10")))
            .has_popup(rune::HasPopup::Menu)
            .expanded(open)
            .on_press(|s: &mut State, tx: &mut Tx| crate::menus::app::show(s, crate::menus::app::ANCHOR, tx))
    })
}

/// F10 alone, which opens the app's menu.
fn opens_menu(ev: &KeyEvent) -> bool {
    crate::menus::app::needed() && ev.key == Key::Function(10) && ev.mods == rune::Mods::NONE
}

/// Whether Esc stops the page shown from loading, as on Linux before.
fn stops_loading(s: &State, ev: &KeyEvent, linux: bool) -> bool {
    linux && ev.key == Key::Escape && ev.mods == rune::Mods::NONE && s.active_tab().is_some_and(|t| t.loading)
}

/// Back, forward where the `whole` row fits, and reload (stop while loading) for the shown tab.
pub fn nav_buttons(s: &State, r: El, whole: bool, p: &Palette) -> El {
    let (back, forward, loading) = s.active_tab().map_or((false, false, false), |t| (t.back, t.forward, t.loading));
    r.child(
        button("back", "chevron-left", "Back", p)
            .tip("Back", tip::keys(s, Command::Back))
            .disabled(!back)
            .opacity(if back { 1.0 } else { 0.35 })
            .on_long_press(|s: &mut State, _, tx: &mut Tx| crate::menus::page_history(s, true, tx))
            .long_press_delay(browser_core::page_history::HOLD)
            .on_press(State::go_back),
    )
    .children(whole.then(|| {
        button("forward", "chevron-right", "Forward", p)
            .tip("Forward", tip::keys(s, Command::Forward))
            .disabled(!forward)
            .opacity(if forward { 1.0 } else { 0.35 })
            .on_long_press(|s: &mut State, _, tx: &mut Tx| crate::menus::page_history(s, false, tx))
            .long_press_delay(browser_core::page_history::HOLD)
            .on_press(|s: &mut State| s.with_page(|v| v.forward()))
    }))
    .child(if loading {
        button("stop", "close", "Stop", p).tip("Stop", tip::keys(s, Command::Stop)).on_press(stop_page)
    } else {
        button("reload", "reload", "Reload", p).tip("Reload", tip::keys(s, Command::Reload)).on_press(|s: &mut State| s.reload_page())
    })
}

/// Whether the address sits in the sidebar, which holds only while the sidebar is docked: the page's origin is always on screen.
pub fn toolbar_in_sidebar(s: &State) -> bool {
    s.docked() && browser_core::prefs::SIDEBAR_TOOLBAR.on(&s.core.disk)
}

/// Back, forward and reload, then the page's full address, then Shield and the page menu.
pub fn toolbar(s: &State, dark: bool, (lead, trail): (f32, f32)) -> El {
    let _span = engine::startup::span("toolbar");
    let (aside, top) = (toolbar_in_sidebar(s), s.layout == Layout::TopTabs);
    let slim = !aside && !top && browser_core::prefs::ToolbarDesign::of(&s.core.disk) == browser_core::prefs::ToolbarDesign::Compact;
    // A shelf of the library is Tarn's own page, so no site's address stands over it.
    let tab = s.active_tab().filter(|_| s.library.shelf.is_none());
    let mut bar = row()
        .key(if aside {
            "sidebar-toolbar"
        } else if top {
            "top-toolbar"
        } else {
            "toolbar"
        })
        .h(if aside {
            size::FIELD
        } else if top {
            TOP_ROW
        } else if slim && s.docked() && trail == 0.0 {
            // The window's own buttons are not in it, whose line the full height keeps.
            size::SLIM_BAR
        } else {
            size::HEADER
        })
        .pl(if top { 0.0 } else { lead + space::S4 })
        .pr(if top { 0.0 } else { trail + space::S4 })
        .gap(space::S4)
        .center_y()
        .window_drag()
        .on_wheel(|s: &mut State, w: rune::WheelEvent, tx: &mut Tx| s.toolbar_wheel(&w, tx))
        .on_secondary_press_local(|s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
            s.bar.menu_at = (e.x, e.y);
            crate::menus::shared::toolbar(s, tx);
        })
        .child(crate::menus::shared::pointer(s, "toolbar-pointer"));
    let under = if aside { Some(s.sidebar_width) } else { top.then_some(size::TOP_BAR) };
    let sheet = s.sheet_palette(under.unwrap_or(size::FIELD), dark);
    // With the sidebar shown, back, forward and reload sit in its header instead, as in Arc.
    if top {
        let nav = row()
            .key("toolbar-nav")
            .center_y()
            .children(app_menu_button(s, &sheet))
            .child(button("show-sidebar", "sidebar", "Tabs in the sidebar", &sheet).on_press(|s: &mut State| s.set_layout(Layout::Sidebar)));
        let private = sidebar::private_mark(s, "Private", &sheet).map(|mark| mark.key("private-mark"));
        bar = bar.child(row().grow(1.0).flex_basis(0.0).gap(space::S4).center_y().child(nav_buttons(s, nav, true, &sheet)).children(private));
    } else if !s.docked() {
        let mut nav = s.glass(Some("toolbar-nav"), row().key("toolbar-nav").h(size::FIELD).px(space::S2).center_y(), size::FIELD, radius::CONTROL, dark);
        if s.bar.peek.open {
            nav = nav.group_opacity(0.0, 0.0).inert().a11y_hidden();
        }
        nav = nav.children(app_menu_button(s, &sheet)).child(
            button("show-sidebar", "sidebar", "Show sidebar", &sheet)
                .tip("Show Sidebar", tip::keys(s, Command::ToggleSidebar))
                .on_press(|s: &mut State| s.set_layout(Layout::Sidebar)),
        );
        // With the sidebar hidden nothing else says that the space is private.
        let private = sidebar::private_mark(s, "Private", &sheet).map(|mark| mark.key("private-mark"));
        bar = bar.child(nav_buttons(s, nav, true, &sheet).children(private));
    }
    let field =
        row().key("field").h(if top || slim { size::TAB } else { size::FIELD }).grow(1.0).min_w(0.0).pl(space::S2).pr(space::S2).gap(space::S1).center_y();
    let field = field.on_layout(|s: &mut State, r: [f32; 4]| s.ext_here.field = r[2]);
    let field = if tab.is_some() && s.address.is_none() {
        field.on_secondary_press(|s: &mut State, _, tx: &mut Tx| crate::menus::shared::address(s, tx))
    } else {
        field
    };
    let connection = tab.map(|t| t.connection);
    let (field, own) = match connection {
        Some(connection) => s.address_look("field", field, connection, under, dark),
        None if under.is_some() || !s.liquid() => (s.lens(field.radius(radius::CONTROL), true, &sheet), sheet),
        None => (s.glass(Some("field"), field, size::FIELD, radius::CONTROL, dark), sheet),
    };
    let p = &own;
    let insecure = connection == Some(Connection::NotSecure);
    let place = match tab {
        Some(t) => {
            let host = if t.url.starts_with("file:") { "Local file".to_owned() } else { browser_core::command::history_detail(&t.url).0 };
            let (icon, ink, label) = connection_mark(t.connection, p);
            let lock = el()
                .key("lock")
                .role("button")
                .label(format!("{label} — {host}"))
                .focusable(true)
                .size(size::BUTTON, size::BUTTON)
                .radius(radius::CONTROL)
                .center()
                .hover_fill(p.hover)
                .on_press(|s: &mut State, tx: &mut Tx| s.toggle_site_card(tx))
                .child(glyph(icon, size::ICON, ink));
            let lock = if s.safety.site_card { lock.help("") } else { lock.tip("Site Settings", tip::keys(s, Command::SiteSettings)) };
            let row_ = row().key("address-row").shrink().min_w(0.0).center_y().child(lock);
            // Above the page the host sits in the middle, whatever buttons follow it.
            let after = usize::from(!insecure)
                + usize::from(crate::reader::offered(s))
                + usize::from(s.shown_site_muted())
                + crate::extensions::button_count(s)
                + usize::from(crate::split::shown(s).is_some());
            let words = Palette { ink: if insecure { p.not_secure } else { p.ink }, ..own };
            match &s.address {
                Some(edit) => row_.grow(1.0).max_w(720.0).child(address_field(edit, (!aside).then(|| favicon(t, size::FAVICON, p, dark)), p)),
                None => {
                    let host = address_button(p)
                        .ml(0.0)
                        .px(space::S2)
                        .label(if insecure { format!("Edit address, Not Secure — {host}") } else { "Edit address".into() })
                        .child(host_text(&host, insecure, &words));
                    if aside {
                        row_.child(host)
                    } else {
                        row_.grow(1.0).child(el().w(after as f32 * (size::BUTTON + space::S1)).shrink()).child(spacer()).child(host).child(spacer())
                    }
                }
            }
        }
        None => {
            let (icon, name, ink) = s.library.shelf.map_or(("search", "New Tab", p.ink_faint), |shelf| (shelf.icon(), shelf.label(), p.ink));
            match &s.address {
                Some(edit) => row().key("address-row").grow(1.0).min_w(0.0).max_w(720.0).center_y().child(address_field(
                    edit,
                    Some(glyph("search", 14.0, p.ink_faint)),
                    p,
                )),
                None => address_button(p).grow(1.0).child(glyph(icon, 14.0, ink).key(format!("address-{icon}"))).child(text(name).font(type_::BODY).color(ink)),
            }
        }
    };
    let blocked = tab.map_or(0, |t| t.blocked);
    let level = s.shield();
    let shield_icon = if level == shield::ShieldLevel::Standard { "shield" } else { "shield-check" };
    let mut shield = row()
        .key("shield")
        .role("button")
        .label(format!("Shield {}, {blocked} blocked", shield_label(level)))
        .tip(
            match blocked {
                0 => format!("Shield: {}", shield_label(level)),
                n => format!("Shield: {} · {n} stopped on this site", shield_label(level)),
            },
            None,
        )
        .description("")
        .h(size::BUTTON)
        .px(space::S3)
        .gap(space::S2)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.hover)
        .on_press(|s: &mut State, tx: &mut Tx| crate::menus::shield(s, tx))
        .child(glyph(shield_icon, size::ICON, if level == shield::ShieldLevel::Lockdown { p.danger } else { p.ink }));
    if blocked > 0 {
        shield = shield.child(text(blocked.to_string()).font(type_::LABEL).color(p.ink_faint));
    }
    let page_zoom = tab.and_then(|t| s.pages.get(&t.key)).map_or(1.0, |pg| pg.zoom());
    let mut end = row().gap(space::S1).center_y();
    if (page_zoom - 1.0).abs() > 0.01 && !s.responsive() {
        end = end.child(
            row()
                .key("zoom")
                .role("button")
                .label("Reset zoom")
                .tip("Reset Zoom", tip::keys(s, Command::ZoomReset))
                .h(22.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .center_y()
                .fill(p.hover)
                .hover_fill(p.press)
                .on_press(|s: &mut State| zoom(s, None))
                .child(text(format!("{}%", (page_zoom * 100.0).round())).font(type_::LABEL).color(p.ink_muted)),
        );
    }
    let field = field
        .child(place)
        .children(((aside || tab.is_none()) && s.address.is_none()).then(spacer))
        .child(end)
        .children((!insecure && s.library.shelf.is_none()).then_some(shield))
        .children(tab.and_then(|_| crate::reader::toolbar_button(s, p)))
        .children(tab.filter(|_| s.shown_site_muted()).map(|_| {
            let muted = button("site-muted", "volume-x", "Unmute Site", p).tip("Unmute Site", tip::keys(s, Command::MuteSite));
            muted.on_press(|s: &mut State| s.mute_site())
        }))
        .child(crate::extensions::buttons(s, p))
        .children(tab.and_then(|_| crate::split::toolbar_button(s, p)))
        .child(button("page-menu", "ellipsis", "Page menu", p).on_press(|s: &mut State, tx: &mut Tx| crate::menus::page(s, tx)));
    if top {
        let end = row().key("top-space").grow(1.0).flex_basis(0.0).gap(space::S1).center_y().child(spacer());
        let end = end.child(crate::sidebar::downloads_button(s, &sheet)).child(crate::sidebar::profile_button(s, &sheet));
        let mark = crate::sidebar::separate_mark(s, &sheet);
        let beside = s.size().map_or(0.0, |[w, _]| (w - size::TOP_FIELD) / 2.0 - 2.0 * size::BUTTON - space::S5);
        let beside = beside - if mark.is_some() { 14.0 + space::S1 } else { 0.0 };
        let room = beside.clamp(size::TOP_SPACES.0, size::TOP_SPACES.1);
        let end = end.children(mark).child(crate::sidebar::space_marks(s, &sheet, dark, room));
        return bar.child(field.max_w(size::TOP_FIELD).flex_basis(size::TOP_FIELD)).child(end);
    }
    if aside { bar.child(field) } else { bar.child(row().grow(1.0).min_w(0.0).justify_center().child(field.max_w(size::FIELD_MAX))) }
}

const RESULT_HEAD: f32 = 28.0;
/// The tallest a list of results gets before it scrolls.
const LIST: f32 = 400.0;
/// Where the start page's title begins without a backdrop.
const START_TOP: f32 = 160.0;
/// What the note says of a private space, and of a burner.
const PRIVATE_NOTE: [&str; 2] =
    ["Closing deletes history, logins and bookmarks from here.", "Downloaded files stay. Websites and your network can still see you."];
const BURNER_NOTE: [&str; 1] = ["Everything here is deleted when you close or leave it."];
/// The command bar's list as it opens: two sections of four rows. What follows is scrolled to.
const EMPTY_LIST: f32 = 2.0 * RESULT_HEAD + 8.0 * size::RESULT + space::S3 + space::S4;

/// Whether the command bar lists its sections, since nothing is typed.
fn browsing(s: &State, query: &str) -> bool {
    query.trim().is_empty() && s.command.is_some() && s.find_tabs.is_none() && s.shown_actions(query).is_none()
}

/// The rows found for `query`, or the actions of one of them under its name.
fn result_rows(s: &State, query: &str, results: &[Pick], corner: f32, p: &Palette, dark: bool) -> El {
    let mut list = col().key("results").w_full();
    let actions = s.shown_actions(query);
    if let Some(actions) = actions {
        let head = row()
            .key("actions-back")
            .role("button")
            .label(format!("Back from the actions for {}", actions.title))
            .h(RESULT_HEAD)
            .px(space::S5)
            .gap(space::S2)
            .center_y()
            .on_press(|s: &mut State| _ = s.leave_actions())
            .child(glyph("chevron-left", 12.0, p.ink_quiet))
            .child(text(actions.title.clone()).font(type_::LABEL).color(p.ink_quiet).truncate().shrink().min_w(0.0));
        list = list.child(head);
    }
    let sections: Vec<_> = if browsing(s, query) { s.empty_rows().into_iter().map(|(section, _)| section).collect() } else { Vec::new() };
    let favourite = |pick: &Pick| matches!(pick, Pick::Tab(k) if s.current().tiles.iter().any(|t| t.key == *k));
    for (i, pick) in results.iter().enumerate() {
        let (on, tile) = (i == s.picked, favourite(pick));
        if let Some(section) = sections.get(i).filter(|section| i == 0 || **section != sections[i - 1]) {
            let word = browser_core::type_scale::sentence_case(section.title());
            list = list.child(row().key(format!("head-{i}")).h(RESULT_HEAD).px(space::S5).center_y().child(text(word).font(type_::LABEL).color(p.ink_quiet)));
        }
        let (lead, title, detail, hint) = match pick {
            Pick::Tab(k) => match s.tab(*k) {
                Some(tab) => (
                    favicon(tab, size::FAVICON, p, dark),
                    tab.title.clone(),
                    if tile { String::new() } else { tab.host.clone() },
                    if tile { "Open" } else { "Switch to Tab" }.to_owned(),
                ),
                None => continue,
            },
            Pick::Text(k, _, found) => match s.tab(*k) {
                Some(tab) => (favicon(tab, size::FAVICON, p, dark), found.clone(), tab.title.clone(), "Find in Tab".to_owned()),
                None => continue,
            },
            Pick::Visit(url, title) => {
                let (host, _) = browser_core::command::history_detail(url);
                let title = if title.is_empty() { url.clone() } else { title.clone() };
                (glyph(if s.is_bookmarked(url) { "bookmark" } else { "history" }, 14.0, p.ink_faint), title, host, String::new())
            }
            Pick::Extension(_, title) => (glyph("braces", 14.0, p.ink_faint), title.clone(), String::new(), "Extension".to_owned()),
            Pick::Action(a) => (
                glyph("chevron-right", 14.0, p.ink_faint),
                a.title.clone(),
                String::new(),
                match a.id {
                    crate::state::ActionId::Command(c) => s.bindings.get(c).map(keys::label).unwrap_or_default(),
                    _ => String::new(),
                },
            ),
            Pick::Act(_, _, label) => (glyph("chevron-right", 14.0, p.ink_faint), label.clone(), String::new(), String::new()),
            Pick::Answer(a) => (glyph("copy", 14.0, p.ink_faint), a.label.clone(), String::new(), browser_core::palette::ANSWER_DETAIL.to_owned()),
            Pick::Elsewhere { title, space, .. } => {
                (glyph("app-window", 14.0, p.ink_faint), title.clone(), String::new(), browser_core::tabs::switch_detail(Some(space)))
            }
            Pick::Go(q) => {
                let (icon, title, hint) = s.typed_row(q);
                (glyph(icon, 14.0, p.ink_faint), title, String::new(), hint)
            }
        };
        let more = (on && actions.is_none() && s.find_tabs.is_none()).then(|| s.actions_of(pick)).flatten().map(|(name, _)| {
            el().key("row-actions")
                .role("button")
                .label(format!("Actions for {name}"))
                .tip(format!("Actions for {name}"), Some("\u{2192}".into()))
                .size(24.0, 24.0)
                .radius(radius::CONTROL)
                .center()
                .hover_fill(p.hover)
                .on_press(move |s: &mut State| _ = s.open_actions(i))
                .child(glyph("ellipsis", 14.0, p.ink_muted))
        });
        let pick = pick.clone();
        let in_address = s.address.is_some() && s.command.is_none();
        let soft = if on { p.ink } else { p.ink_quiet };
        let chosen = p.accent.alpha(0.14);
        let mut r = row()
            .key(format!("pick-{i}"))
            .role("option")
            .label(title.clone())
            .h(size::RESULT)
            .px(space::S5)
            .gap(space::S5)
            .radius(corner)
            .center_y()
            .fill(if on { chosen } else { Color::TRANSPARENT })
            .hover_fill(if on { chosen } else { p.hover })
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if in_address {
                    s.pick_address(pick.clone())
                } else {
                    s.run(pick.clone())
                }
                after_pick(s, tx);
            })
            .child(el().size(size::SEARCH_ICON, size::SEARCH_ICON).center().child(lead))
            .child(text(title).font(if on { type_::STRONG } else { type_::BODY }).color(p.ink).truncate().shrink().min_w(0.0));
        if !detail.is_empty() {
            r = r.child(text(detail).font(type_::BODY).color(soft).truncate().shrink().min_w(0.0));
        }
        list = list.child(r.child(spacer()).child(text(hint).font(type_::NOTE).color(soft)).children(more));
    }
    list
}

fn pick_keys(s: &mut State, ev: &KeyEvent, edit: &TextEdit, tx: &mut Tx) -> bool {
    let n = s.results(&edit.text).len();
    let at_end = edit.anchor == edit.focus && edit.focus == edit.text.len();
    match ev.key {
        Key::Escape => return s.leave_actions(),
        Key::Right if at_end && ev.mods == rune::Mods::default() => return s.open_actions(s.picked),
        Key::Down if n > 0 => s.picked = if s.picked >= n { 0 } else { (s.picked + 1) % n },
        Key::Up if n > 0 => s.picked = if s.picked >= n { n - 1 } else { (s.picked + n - 1) % n },
        _ => return false,
    }
    // The first row brings its heading along.
    tx.scroll_into_view(if s.picked == 0 && browsing(s, &edit.text) { "head-0".to_owned() } else { format!("pick-{}", s.picked) });
    true
}

pub fn osr_mods(m: rune::Mods) -> engine::osr::Mods {
    // Off the Mac Rune says Ctrl twice: as itself and as the key shortcuts start with.
    engine::osr::Mods { shift: m.shift, ctrl: m.ctrl, alt: m.alt, cmd: m.logo }
}

pub fn osr_key(k: &Key) -> Option<engine::osr::Key> {
    use engine::osr::Key as K;
    Some(match k {
        Key::Text(t) => K::Text(t.clone()),
        Key::Enter => K::Enter,
        Key::Backspace => K::Backspace,
        Key::Delete => K::Delete,
        Key::Tab => K::Tab,
        Key::Escape => K::Escape,
        Key::Left => K::Left,
        Key::Right => K::Right,
        Key::Up => K::Up,
        Key::Down => K::Down,
        Key::Home => K::Home,
        Key::End => K::End,
        Key::PageUp => K::PageUp,
        Key::PageDown => K::PageDown,
        _ => return None,
    })
}

/// Whether the page itself has the keyboard, not a question or notice shown over it.
fn page_focused(key: TabKey, tx: &Tx) -> bool {
    tx.focused() == Some(&*format!("page-{}", key_id(key)))
}

/// Whether the tab's page has the keyboard, whichever engine shows it.
pub fn page_has_keys(s: &State, key: TabKey, tx: &Tx) -> bool {
    let Some(page) = s.pages.get(&key) else { return false };
    match &page.view {
        _ if page.drawn().is_some() => page_focused(key, tx),
        View::Chromium(_) => false,
        View::ChromiumNative { .. } => tx.focused() == Some(&*format!("chromium-view-{}", key_id(key))),
        View::WebKit { .. } => page.webkit().is_some_and(|v| v.focused()),
    }
}

/// Whether Undo's own key is for the text field that has the keyboard. In the new tab page's, which
/// always has it, only once something was typed.
pub fn undoes_typing(s: &State, tx: &Tx) -> bool {
    let own_key = s.bindings.get(Command::UndoClose) == Some(keys::spec(Command::UndoClose).default);
    own_key && tx.text_focused() && (tx.focused() != Some("start-field") || s.start.history_len().0 > 0)
}

/// Undoes typing in the page that has the keyboard; false when none of its fields has it.
fn undo_in_page(s: &State, tx: &Tx) -> bool {
    let page = s.page_in_front().filter(|k| page_has_keys(s, *k, tx)).and_then(|k| s.pages.get(&k));
    page.is_some_and(|p| p.undo_typing())
}

/// What an input method composes for the page that has the keyboard.
pub fn page_ime(s: &mut State, ime: &rune::Ime, tx: &mut Tx) -> bool {
    let page = s.model.active.filter(|k| page_focused(*k, tx)).and_then(|k| usable(s, k));
    let page = page.or_else(|| crate::extensions::focused(s, tx));
    let Some(page) = page.filter(|v| v.typing()) else { return false };
    match ime {
        rune::Ime::Preedit(text, cursor, _) => page.compose(text, *cursor),
        rune::Ime::Commit(text) => page.commit_text(text),
        _ => return false,
    }
    true
}

pub fn rune_cursor(c: engine::osr::Cursor) -> Cursor {
    use engine::osr::Cursor as C;
    match c {
        C::Pointer => Cursor::Default,
        C::Hand => Cursor::Pointer,
        C::Text => Cursor::Text,
        C::Wait | C::Progress => Cursor::Default,
        C::Crosshair => Cursor::Default,
        C::Move => Cursor::Move,
        C::NotAllowed => Cursor::NotAllowed,
        C::ResizeColumn => Cursor::ResizeColumn,
        C::ResizeRow => Cursor::ResizeRow,
        C::Grab => Cursor::Grab,
        C::Grabbing => Cursor::Grabbing,
        C::Help => Cursor::Default,
    }
}

fn drawn(s: &State, key: TabKey) -> Option<Rc<dyn Drawn>> {
    s.pages.get(&key).and_then(|p| p.drawn())
}

/// The page to hand the user's input to.
fn usable(s: &State, key: TabKey) -> Option<Rc<dyn Drawn>> {
    drawn(s, key).filter(|_| s.page_usable(key))
}

/// Tells a page the shell draws where it lies. A layout is reported once and then when it moves, so each
/// page of the tab has an element of its own for it.
fn laid_out(s: &State, key: TabKey, tell: impl Fn(&mut State, [f32; 4], &mut Tx) + 'static) -> El {
    let nth = s.pages.get(&key).map_or(0, |pg| pg.nth);
    el().key(format!("page-at-{nth}")).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().on_layout_tx(tell)
}

/// A page the shell draws: its newest frame is like any other image, so anything can draw over it.
/// Pointer, wheel and keys go to the page while it may be used; its size follows the card.
fn drawn_page(s: &State, key: TabKey, page: El, p: &Palette) -> El {
    let shown = s.pages.get(&key).filter(|_| s.page_usable(key));
    let seen = s.pages.get(&key).filter(|_| !s.page_covered(key));
    let mut page = page.focusable(true).fill(p.card).cursor(rune_cursor(shown.map_or(Default::default(), |pg| pg.cursor)));
    // The frame keeps its own size while the window resizes, until the page paints the new one.
    if let Some((px, scale)) = seen.and_then(|pg| pg.pixels.as_ref().map(|px| (px, pg.scale))) {
        let (w, h) = px.size();
        page = page.fill(s.pages.get(&key).and_then(|pg| pg.colour()).map_or(p.card, Color::srgba));
        // A page without a ground of its own lies on white, which would shine through as the frame fades in.
        let frame = el().absolute(0.0, 0.0).size(w as f32 / scale, h as f32 / scale).fill(Color::WHITE).pixels_fit(px, rune::SurfaceFit::Fill);
        page = page.child(frame.transition(Transition::none()));
    }
    for menu in shown.into_iter().flat_map(|pg| &pg.menus) {
        page = page.child(el().absolute(menu.at.0, menu.at.1).size(menu.size.0, menu.size.1).pixels_fit(&menu.picture, rune::SurfaceFit::Fill));
    }
    if let Some([x, y, w, h]) = shown.and_then(|pg| pg.drawn()).and_then(|v| v.ime_caret()) {
        page = page.child(el().absolute(x, y).size(w, h).ime_cursor());
    }
    page = page.children(shown.and_then(|pg| pg.told.over(&key_id(key), move |s| s.pages.get(&key).filter(|_| s.page_usable(key))?.osr())));
    if let Some((px, scale, (x, y))) = shown.and_then(|pg| pg.carried.as_ref()) {
        let ((w, h), at) = (px.size(), s.page_pointer);
        page = page.child(el().absolute(at.0 - x, at.1 - y).size(w as f32 / scale, h as f32 / scale).pixels_fit(px, rune::SurfaceFit::Fill));
    }
    page.child(laid_out(s, key, move |s, r, tx| {
        let scale = tx.scale();
        s.engine.size = (r[2], r[3], scale);
        if let Some(page) = s.pages.get(&key) {
            page.within.set(Some((r[0], r[1])));
            page.size.set((r[2], r[3]));
        }
        if let Some(v) = drawn(s, key) {
            v.resize(r[2], r[3], scale);
        }
    }))
    .on_pointer_move_local(move |s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
        s.page_pointer = (e.x, e.y);
        if let Some(v) = usable(s, key) {
            v.mouse_move(e.x, e.y, osr_mods(tx.mods()), false);
        }
    })
    .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
        if !inside && let Some(v) = drawn(s, key) {
            v.mouse_move(-1.0, -1.0, engine::osr::Mods::default(), true);
        }
        if !inside && let Some(page) = s.pages.get_mut(&key) {
            page.hover_link = None;
        }
    })
    .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
        // A button that went down in the page also goes up there.
        let v = if matches!(d.phase, Phase::Up) { drawn(s, key) } else { usable(s, key) };
        let Some(v) = v else { return };
        let (x, y) = (d.start_x + d.dx, d.start_y + d.dy);
        let mods = osr_mods(tx.mods());
        match d.phase {
            Phase::Down => {
                s.close_overlays();
                v.set_focus(true);
                v.mouse_button(x, y, engine::osr::Button::Left, false, d.clicks, mods);
            }
            Phase::Move => {
                let (w, h) = s.pages.get(&key).map_or((0.0, 0.0), |p| p.size.get());
                let outside = !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y);
                match outside.then(|| v.drag_out()).flatten() {
                    Some(item) => tx.handoff_drag_out(item),
                    None => v.mouse_move(x, y, mods, false),
                }
                s.page_pointer = (x, y);
            }
            Phase::Up => v.mouse_button(x, y, engine::osr::Button::Left, true, d.clicks, mods),
        }
    })
    .on_drop_files(move |s: &mut State, files, tx: &mut Tx| match (usable(s, key), tx.drop_point()) {
        (Some(v), Some(at)) if v.drop_files(files, (at.x, at.y), osr_mods(tx.mods())) => {}
        _ => s.drop_files(files),
    })
    .on_drop_text(move |s: &mut State, text, tx: &mut Tx| {
        if let (Some(v), Some(at)) = (usable(s, key), tx.drop_point()) {
            v.drop_text(text, (at.x, at.y));
        }
    })
    .on_secondary_press_local(move |s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
        if let Some(v) = usable(s, key) {
            let mods = osr_mods(tx.mods());
            v.mouse_button(e.x, e.y, engine::osr::Button::Right, false, 1, mods);
            v.mouse_button(e.x, e.y, engine::osr::Button::Right, true, 1, mods);
        }
    })
    .on_button(move |s: &mut State, b: rune::PointerButton, tx: &mut Tx| {
        // A middle click on a link opens it in a new tab, through Chromium's pop-up path.
        if b != rune::PointerButton::Middle {
            return false;
        }
        let Some(v) = usable(s, key) else { return false };
        let ((x, y), mods) = (s.page_pointer, osr_mods(tx.mods()));
        v.mouse_button(x, y, engine::osr::Button::Middle, false, 1, mods);
        v.mouse_button(x, y, engine::osr::Button::Middle, true, 1, mods);
        true
    })
    .on_wheel(move |s: &mut State, w: rune::WheelEvent, _: &mut Tx| {
        if let Some(v) = usable(s, key) {
            v.wheel(&w);
        }
        s.page_wheel(key, &w);
        true
    })
    .on_focus_change(move |s: &mut State, focused: bool, _: &mut Tx| {
        if let Some(v) = drawn(s, key) {
            v.set_focus(focused);
        }
    })
    .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        let command = s.page_first.take();
        if ev.key == Key::Escape && s.peeks(key) {
            return s.close_peek();
        }
        if ev.key == Key::Escape && s.mini.is_some() {
            s.leave_mini();
            return true;
        }
        let Some(v) = usable(s, key).filter(|_| page_focused(key, tx)) else { return false };
        if !cfg!(target_os = "macos") {
            return page_key(s, key, &*v, command, ev, tx);
        }
        give_key(&*v, ev, tx)
    })
}

/// Gives a page a key press or an editing command; false for one that is the shell's.
pub fn give_key(v: &dyn Drawn, ev: &KeyEvent, tx: &Tx) -> bool {
    if ev.mods.cmd {
        return match ev.key {
            Key::Command(c) if (if ev.mods.shift { "vz" } else { "cvxaz" }).contains(c.to_ascii_lowercase()) => {
                v.edit(if ev.mods.shift { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() });
                true
            }
            _ => false,
        };
    }
    let steps_tabs = ev.mods.ctrl && matches!(ev.key, Key::Tab | Key::PageUp | Key::PageDown);
    let goes_back = !cfg!(target_os = "macos") && ev.mods.alt && matches!(ev.key, Key::Left | Key::Right);
    if steps_tabs || goes_back {
        return false;
    }
    match osr_key(&ev.key) {
        Some(k) => {
            v.key(&k, osr_mods(ev.mods), tx.key_repeat());
            true
        }
        None => false,
    }
}

/// Gives an offscreen page a key press, and Tarn what the page leaves alone of it (`KeyLeft`):
/// `command`, or an editing command.
fn page_key(s: &mut State, key: TabKey, v: &dyn Drawn, command: Option<Command>, ev: &KeyEvent, tx: &mut Tx) -> bool {
    use crate::web::KeyUse;
    if (numbered(ev) || opens_menu(ev)) && !v.composing() {
        return false;
    }
    let command = command.or(stops_loading(s, ev, cfg!(target_os = "linux")).then_some(Command::Stop));
    let edit = match ev.key {
        Key::Command(c) if ev.mods.cmd && !ev.mods.alt => {
            let c = if ev.mods.shift { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
            "cvxazVZ".contains(c).then_some(KeyUse::Edit(c))
        }
        _ => None,
    };
    let command = command.map(KeyUse::Command);
    let then = if v.typing() { edit.or(command) } else { command.or(edit) };
    let press = match ev.key {
        Key::Command(c) => Some(engine::osr::Key::Shortcut(c)),
        ref k => osr_key(k),
    };
    let mods = osr_mods(ev.mods);
    if let Some(press) = press.filter(|p| then.is_none() || p.code() != 0) {
        if let Some(page) = s.pages.get_mut(&key) {
            page.keys_sent.retain(|(code, m, _)| (*code, *m) != (press.code(), mods));
            page.keys_sent.extend(then.map(|then| (press.code(), mods, then)));
        }
        v.key(&press, mods, tx.key_repeat());
        return true;
    }
    match then {
        Some(KeyUse::Command(c)) => run_command(s, c, tx),
        Some(KeyUse::Edit(c)) => v.edit(c),
        None => return false,
    }
    true
}

fn stop_page(s: &mut State) {
    if let Some(key) = s.model.active {
        crate::web::stop(s, key);
    }
}

/// Whether the user's input reaches the page's native view: while it is the page the address names
/// and no menu is open, whose guard cannot cover a view the system asks before this shell.
fn takes_input(s: &State, key: TabKey) -> bool {
    s.page_usable(key) && !crate::menus::guards(s, &s.at)
}

/// Where the page's native view shows, which `hosts` puts there. Each tab has its own, as Rune enters a view that takes
/// another's place at the page's first field.
pub fn page_view(s: &State, key: TabKey, name: &'static str, hosts: impl FnOnce(El) -> El) -> El {
    let at = hosts(el().key(format!("{name}-{}", key_id(key))).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))).transition(Transition::none());
    if takes_input(s, key) { at } else { at.inert() }
}

/// The page colour, over a page that is not there yet or no longer the one the address names.
pub fn page_wait(s: &State, key: TabKey) -> Option<El> {
    let card = s.palette(s.drawn_dark.get()).card;
    s.page_covered(key).then(|| el().key("page-wait").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(card))
}

/// A WebKit page: Rune leaves a clear hole and WebKit's own view shows through it from beneath,
/// so the shell draws over it like over anything else.
fn webkit_page(s: &State, key: TabKey, page: El) -> El {
    let Some(slot) = s.pages.get(&key).and_then(|p| p.slot()) else { return page };
    let flush = crate::split::is_flush(s, key);
    let peeks = crate::peek::runs_under(s, key);
    let beneath = page_beneath(s) == Some(key) || flush || peeks;
    let page = match (beneath, takes_input(s, key)) {
        (true, _) => page,
        // On the page itself, whose corners the view takes.
        (false, true) => page.native_view_under(slot),
        (false, false) => page.child(page_view(s, key, "page-view", |at| at.native_view_under(slot))),
    };
    let page = page.children((!beneath || flush).then(|| page_wait(s, key)).flatten());
    let docks = s.docks.get().1.is_some();
    // A layout is reported once and then when it moves, and the page's slot changes without that.
    let at = el().key(format!("page-at-{beneath}-{flush}-{peeks}-{docks}")).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden();
    page.child(at.on_layout_tx(move |s: &mut State, r: [f32; 4], tx: &mut Tx| {
        let Some(pg) = s.pages.get(&key) else { return };
        let covers = |(x, _): (f32, f32)| x == 0.0 && r[0] > 0.0 || x + pg.size.get().0 > r[0] + r[2];
        if docks && beneath && pg.within.get().is_some_and(covers) {
            tx.wake_after(DOCKS);
            return;
        }
        pg.size.set((r[2], r[3]));
        let [x, y] = match (flush, peeks) {
            (true, _) => crate::split::bed(s),
            (_, true) => [r[0], r[1] - crate::peek::UNDER],
            _ => [0.0; 2],
        };
        pg.within.set(beneath.then_some((r[0] - x, r[1] - y)));
        pg.sheet.set(size::INSET - x);
        if let Some(v) = pg.webkit() {
            pg.place(&v);
        }
    }))
}

/// A Chromium page in its own view, above Rune's canvas. The view sits in a child of its own so
/// that what floats over the page (find bar, link, toast, menus) is drawn after it and Rune cuts
/// those out of it; input goes to Chromium directly.
fn chromium_native_page(s: &State, key: TabKey, page: El) -> El {
    let Some(slot) = s.pages.get(&key).and_then(|p| p.slot()) else { return page };
    // A click in the page gives it the keyboard; what floats over it closes, as in the shell.
    let host = page_view(s, key, "chromium-view", |at| {
        at.native_view(slot).on_focus_change(move |s: &mut State, focused: bool, _: &mut Tx| {
            if focused {
                if !s.peeks(key) {
                    s.leave_peek();
                    s.focus_pane(key);
                }
                s.close_overlays();
            }
        })
    });
    let at = laid_out(s, key, move |s, r, tx| {
        s.engine.size = (r[2], r[3], tx.scale());
        if let Some(pg) = s.pages.get(&key) {
            pg.size.set((r[2], r[3]));
        }
    });
    page.fill(Color::WHITE).child(host).child(at).children(page_wait(s, key))
}

/// The page, with what floats over it: find, the link under the pointer, a load error, a toast.
pub fn tab_page(s: &State, t: &Tab, p: &Palette) -> El {
    let key = t.key;
    let front = s.model.active == Some(key) && s.mini.is_none();
    let accessible = s.pages.get(&key).filter(|_| s.page_usable(key)).map_or("", |pg| &pg.accessible);
    let base = col().key(format!("page-{}", key_id(key))).grow(1.0).w_full().min_h(0.0).clip_rounded(0.0).label("Page").a11y_embedded(accessible);
    let lone_error = front && error_alone(s);
    let mut page = match s.pages.get(&key).map(|pg| &pg.view) {
        _ if lone_error => base,
        Some(View::Chromium(_)) => drawn_page(s, key, base, p),
        Some(View::ChromiumNative { .. }) => chromium_native_page(s, key, base),
        Some(View::WebKit { .. }) if crate::native::DRAWN => drawn_page(s, key, base, p),
        Some(View::WebKit { .. }) => webkit_page(s, key, base),
        None => base.fill(p.card),
    };
    if s.waits_for_shield(key) {
        let words = text(browser_core::site::SHIELD_WAITS).role("status").font(type_::BODY).color(p.ink_muted).wrap();
        page = page.child(col().key("shield-waits").absolute(0.0, 0.0).w_full().h_full().px(space::S6).fill(p.card).center().child(words));
    }
    page = page.children(crate::load_error::view(s, key, p));
    if let Some((x, y)) = s.pages.get(&key).map(|pg| pg.menu_at) {
        page = page.child(el().key(crate::menus::page_anchor(key)).absolute(x, y).size(1.0, 1.0));
    }
    if let Some(link) = s.pages.get(&key).filter(|_| !s.stands_in(key)).and_then(|pg| pg.hover_link.as_ref()) {
        let p = &s.secure_palette();
        page = page.child(
            row()
                .key("status")
                .pin(None, None, None, Some(space::S3))
                .ml(space::S3)
                .max_w(560.0)
                .h(24.0)
                .px(space::S4)
                .radius(radius::CONTROL)
                .center_y()
                .fill(p.float)
                .border(0.5, p.line)
                .shadow(2.0, 8.0, p.shadow)
                .child(text(link.clone()).font(type_::LABEL).color(p.ink_muted).truncate()),
        );
    }
    if !front {
        return page;
    }
    page = page.children(crate::safety::layers(s)).children(crate::picker::hint(s)).children(sidebar::rename_bar(s)).children(crate::swipe::arrow(s, key, p));
    if let Some(edit) = &s.find {
        page = page.child(find_bar(s, edit));
    }
    page
}

fn find_bar(s: &State, edit: &TextEdit) -> El {
    const HEIGHT: f32 = 42.0;
    let dark = s.drawn_dark.get();
    let p = &s.sheet_palette(HEIGHT, dark);
    let none = !edit.text.is_empty() && matches!(s.find_count, Some((0, _)));
    let count = match s.find_count {
        Some((0, _)) if !edit.text.is_empty() => "No matches".to_owned(),
        Some((n, Some(c))) if c > 0 => format!("{c} of {n}"),
        Some((n, _)) if n > 0 => format!("{n} matches"),
        _ => String::new(),
    };
    let field = text_input(edit, type_::BODY.lh(18.0))
        .key("find-field")
        .label("Find in page")
        .single_line()
        .w(200.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("Find in page", p.ink_faint)
        .on_edit(|s: &mut State| s.find.get_or_insert_with(|| TextEdit::new("")))
        .on_input_change(|s: &mut State, _| find_step(s, true, false))
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape {
                s.close_overlays();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            let back = tx.mods().shift;
            find_step(s, !back, true);
        });
    let step = |key: &'static str, icon: &'static str, label: &'static str| {
        button_with(key, label, p).child(glyph(icon, size::ICON, p.ink)).opacity(if none { 0.4 } else { 1.0 })
    };
    let bar = row()
        .key("find-bar")
        .pin(None, Some(below_buttons(s, space::S4 + space::S1, f32::INFINITY)), Some(space::S4 + space::S1), None)
        .h(HEIGHT)
        .pl(space::S6)
        .pr(space::S3)
        .gap(space::S2)
        .center_y();
    s.glass(Some("find-bar"), bar, HEIGHT, HEIGHT / 2.0, dark)
        .transition(crate::menus::sheet_pop(s, Side::Bottom, Align::End))
        .child(glyph("search", 15.0, p.ink_muted))
        .child(field.ml(space::S2))
        .child(text(count).font(type_::LABEL).color(p.ink_muted).mx(space::S2))
        .child(crate::page_bar::line(p))
        .child(
            step("find-prev", "chevron-up", "Previous match")
                .tip("Previous Match", tip::keys(s, Command::FindPrevious))
                .on_press(|s: &mut State| find_step(s, false, true)),
        )
        .child(
            step("find-next", "chevron-down", "Next match")
                .tip("Next Match", tip::keys(s, Command::FindNext))
                .on_press(|s: &mut State| find_step(s, true, true)),
        )
        .child(button("find-close", "close", "Close find", p).tip("Close Find", Some("Esc".into())).on_press(|s: &mut State| {
            s.close_overlays();
        }))
}

/// The new tab page: its own search field takes the typing.
fn start_page(s: &State, own: &Palette, dark: bool) -> El {
    let (glass, p) = s.search_glass(col().key("start-glass"), dark);
    let p = &p;
    let field = text_input(&s.start, type_::FIELD.lh(22.0))
        .key("start-field")
        .label("Search or enter address")
        .single_line()
        .grow(1.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("Search or enter address", p.ink_quiet)
        .on_edit(|s: &mut State| &mut s.start)
        .on_input_change(|s: &mut State, _| {
            s.expand_snippet(|s| Some(&mut s.start));
            s.complete_search(|s| Some(&mut s.start));
            s.start_open = true;
        })
        .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| s.start_open = focused)
        .on_input_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let edit = s.start.clone();
            pick_keys(s, ev, &edit, tx)
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            let q = s.start.text.clone();
            if let Some(pick) = s.results(&q).get(s.picked).cloned().filter(|_| !q.trim().is_empty()) {
                s.run(pick);
                after_pick(s, tx);
            }
        });
    let mut panel = col()
        .key("start-panel")
        .child(row().h(size::SEARCH).px(20.0).gap(space::S5).center_y().child(glyph("search", size::SEARCH_ICON, p.ink)).child(field))
        .on_any_press(|s: &mut State, _: rune::PointerButton, e: rune::PointerEvent, tx: &mut Tx| {
            if e.x < 0.0 || e.y < 0.0 || e.x > e.w || e.y > e.h {
                s.start_open = false;
                tx.blur();
            }
        });
    let results = if s.start_open && !s.start.text.trim().is_empty() { s.results(&s.start.text) } else { Vec::new() };
    let floats = s.shows_lake() || s.has_backdrop();
    let mut tall = size::SEARCH;
    let below_title = START_TOP + type_::HERO.size + s.search_rise() + space::S6;
    if !results.is_empty() {
        let head = if s.shown_actions(&s.start.text).is_some() { RESULT_HEAD } else { 0.0 };
        let above = if floats { radius::float() } else { below_title };
        let [_, _, _, h] = s.backdrop.page.get();
        let room = if h > 0.0 { (h - above - size::SEARCH - 1.0 - radius::float()).max(2.0 * size::RESULT) } else { LIST };
        let list = (results.len() as f32 * size::RESULT + 2.0 * space::S4 + head).min(LIST).min(room);
        tall += 1.0 + list;
        let rows = col().key("start-results").padding(space::S4).max_h(list).scroll(ScrollSpec::default()).scroll_edge_fade(space::S7);
        panel = panel.child(el().h(1.0).fill(p.line)).child(rows.scroll_margin(space::S7).child(result_rows(
            s,
            &s.start.text,
            &results,
            radius::inside(radius::SEARCH, space::S4),
            p,
            dark,
        )));
    }
    let panel = if s.liquid() {
        glass.child(panel.clip_rounded(radius::SEARCH))
    } else {
        panel.radius(radius::SEARCH).fill(if floats { p.float } else { p.selected }).border(1.0, p.card_edge).shadow(1.0, 4.0, p.lift)
    };
    let top = if floats { crate::backdrop::search_top(s, tall) } else { START_TOP };
    let below = if floats { top } else { below_title } + tall + space::S6;
    let note: &[&str] = if s.model.burner_shown() { &BURNER_NOTE } else { &PRIVATE_NOTE };
    let note_tall = 18.0 + 20.0 * note.len() as f32;
    let note_fits = results.is_empty() || below + note_tall + radius::float() <= s.backdrop.page.get()[3];
    let mut page = col()
        .key("start")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .items_center()
        .pt(top)
        .px(radius::float())
        .motion(if s.prefs.reduce_motion { motion::INSTANT } else { motion::PANEL })
        .gap(space::S6)
        .on_layout(|s: &mut State, r: [f32; 4]| s.backdrop.page.set(r))
        .on_drop_files(|s: &mut State, files, _| s.drop_files(files))
        .children(crate::backdrop::view(s, false));
    if !floats {
        let title = if s.current().private { &s.current().name } else { "Where to?" };
        page = page.child(text(title).font(type_::HERO).color(p.ink).pb(s.search_rise()));
    }
    page = page.child(crate::backdrop::around(s, own, panel, true).w_full().max_w(size::FIELD_MAX));
    let [ink, tile, hover, press] = [1.0, 0.22, 0.16, 0.24].map(|a| Color::WHITE.alpha(a));
    let water = Palette { ink, ink_muted: ink, ink_faint: ink, tile, hover, press, ..*p };
    let p = if s.shows_lake() { &water } else { own };
    if results.is_empty() {
        let roomy = s.backdrop.page.get()[3] >= below + 3.0 * space::S6 + crate::library::quick_links::TILE;
        page = page.children(roomy.then(|| el().h(space::S6))).children(crate::library::quick_links::view(s, p));
    }
    if s.current().private && note_fits {
        let c = &s.chip_palette();
        let lines = note.iter().enumerate().map(|(i, line)| {
            let (font, ink) = if i == 0 { (type_::STRONG, c.ink) } else { (type_::BODY, c.ink_muted) };
            text(*line).font(font.lh(20.0)).color(ink).wrap()
        });
        let pill = row().key("private-note").min_h(note_tall).px(17.0).py(space::S3).gap(11.0).center_y().radius(19.0).fill(c.float).border(0.5, c.card_edge);
        let words = col().shrink().min_w(0.0).children(lines);
        page = page.child(pill.children(sidebar::private_icon(s).map(|(icon, _)| glyph(icon, 16.0, c.ink))).child(words));
    }
    let sheet = s.sheet_palette(size::FIELD, dark);
    page.children(crate::dev::start_servers(s, if s.has_backdrop() { &sheet } else { p }).map(|servers| {
        let on = if s.has_backdrop() { s.glass(None, col().key("servers-glass"), size::FIELD, radius::float(), dark).child(servers) } else { servers };
        on.w_full().max_w(size::FIELD_MAX)
    }))
}

/// Closes what it is mounted in on a press outside it, without taking the press.
pub fn outside(close: fn(&mut State)) -> El {
    el().key("outside").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().on_any_press(move |s: &mut State, _, pt, tx: &mut Tx| {
        if pt.x < 0.0 || pt.y < 0.0 || pt.x > pt.w || pt.y > pt.h {
            close(s);
            tx.instant();
        }
    })
}

/// The address while editing: the toolbar's own field, its text all selected when editing
/// starts. Return opens what it holds, Esc puts the page's address back, and leaving the field
/// (clicking the page, another control) does the same.
fn address_field(edit: &TextEdit, icon: Option<El>, p: &Palette) -> El {
    let field = text_input(edit, type_::BODY.lh(18.0))
        .key("address-field")
        .label("Address")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("Search or enter address", p.ink_faint)
        .on_edit(|s: &mut State| s.address.get_or_insert_with(|| TextEdit::new("")))
        .on_input_change(|s: &mut State, _| {
            s.expand_snippet(|s| s.address.as_mut());
            s.complete_address();
        })
        .on_input_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let edit = s.address.clone().unwrap_or_default();
            let taken = pick_keys(s, ev, &edit, tx);
            if ev.key == Key::Escape && !taken {
                s.address = None;
            }
            taken || ev.key == Key::Escape
        })
        .on_focus_change(|s: &mut State, focused: bool, tx: &mut Tx| {
            if focused || tx.focus_within("address-suggestions") {
                return;
            }
            // A press on a row takes the keyboard before the click is whole.
            if tx.is_hovered("address-suggestions") {
                tx.focus("address-field", false);
            } else {
                s.address = None;
            }
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            s.submit_address();
            after_pick(s, tx);
        });
    // The same box as the address it replaces, so nothing in the bar moves when editing starts.
    row()
        .key("address-edit")
        .h(size::BUTTON)
        .grow(1.0)
        .min_w(0.0)
        .px(space::S4)
        .gap(space::S3)
        .radius(radius::CONTROL)
        .center_y()
        .fill(p.hover)
        .children(icon)
        .child(field)
        // A press anywhere else ends editing, even on content that takes no focus.
        .on_any_press(|s: &mut State, _: rune::PointerButton, e: rune::PointerEvent, tx: &mut Tx| {
            let inside = |r: [f32; 4]| e.window_x >= r[0] && e.window_x <= r[0] + r[2] && e.window_y >= r[1] && e.window_y <= r[1] + r[3];
            let on_field = e.x >= 0.0 && e.y >= 0.0 && e.x <= e.w && e.y <= e.h;
            if !on_field && !s.suggestions_at.is_some_and(inside) {
                s.address = None;
                s.suggestions_at = None;
                tx.blur();
            }
        })
}

/// What the typed address would open, under the field; only once something is typed.
fn address_suggestions(s: &State, edit: &TextEdit, p: &Palette, dark: bool) -> El {
    let typed = s.active_tab().is_none_or(|t| t.url != edit.text) && !edit.text.trim().is_empty();
    if !typed {
        return el();
    }
    let results = s.results(&edit.text);
    col()
        .key("address-suggestions")
        .role("listbox")
        .w(620.0)
        .radius(radius::float())
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(8.0, 28.0, p.shadow)
        .padding(space::S2)
        .anchored("address-row", Side::Bottom, Align::Start, space::S2)
        .anchored_round()
        .transition(pop(Side::Bottom, Align::Start))
        .on_layout(|s: &mut State, r: [f32; 4]| s.suggestions_at = Some(r))
        .child(result_rows(s, &edit.text, &results, radius::inside(radius::float(), space::S2), p, dark))
}

pub fn command_content(s: &State, edit: &TextEdit, dark: bool) -> El {
    let mut p = s.sheet_palette(size::FIELD, dark);
    if s.liquid() && !dark {
        // The light glass only grows lighter under it, so quiet words read there as they do beside it.
        p.press = Color::WHITE.alpha(0.62);
        p.ink_muted = p.ink_quiet;
    }
    let p = &p;
    let prompt = s.prompt.map(|(c, _)| keys::spec(c).title);
    let results = if prompt.is_some() { Vec::new() } else { s.results(&edit.text) };
    let hint = match s.prompt {
        Some(_) if s.draft.is_some() => "Name",
        Some((Command::LiveFolder, _)) => browser_core::live_folder::PROMPT,
        Some(_) => "",
        None if s.find_tabs.is_some() => "Find in the tabs of this space",
        None => "Search, enter address, or type > for commands",
    };
    let field = text_input(edit, type_::FIELD.lh(22.0))
        .key("command-field")
        .label(prompt.unwrap_or("Search or enter address"))
        .single_line()
        .grow(1.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder(hint, p.ink_quiet)
        .on_edit(|s: &mut State| s.command.get_or_insert_with(|| TextEdit::new("")))
        .on_input_change(|s: &mut State, _| {
            s.expand_snippet(|s| s.command.as_mut());
            s.search_tabs();
            s.complete_search(|s| s.command.as_mut());
        })
        .on_input_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                if !s.leave_actions() {
                    s.leave_command();
                }
                return true;
            }
            if s.prompt.is_some() {
                return false;
            }
            let edit = s.command.clone().unwrap_or_default();
            pick_keys(s, ev, &edit, tx)
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            let Some(q) = s.command.as_ref().map(|e| e.text.clone()) else { return };
            if s.prompt.is_some() {
                return s.submit_prompt(&q);
            }
            if let Some(pick) = s.results(&q).get(s.picked).cloned() {
                s.run(pick);
                after_pick(s, tx);
            }
        });
    let mut panel = col().child(
        row()
            .h(size::SEARCH)
            .px(size::INSET + space::S5)
            .gap(space::S5)
            .center_y()
            .child(match prompt {
                Some(title) => text(title).font(type_::LABEL).color(p.ink_quiet),
                None => glyph("search", size::SEARCH_ICON, p.ink_quiet),
            })
            .child(field),
    );
    if let Some((c, _)) = s.prompt {
        if let Some(d) = &s.draft {
            let (name, goes) = match c {
                Command::DeleteProfile => (&d.profile_name, "this profile, its spaces, tabs, history, cookies and site data"),
                _ => (&d.name, "this space and its tabs"),
            };
            let stays = if c == Command::DeleteProfile { " Website data another profile shares stays for that profile." } else { "" };
            let space = s.model.spaces.iter().find(|x| c == Command::DeleteSpace && !x.private && Some(x.space.id) == d.editing);
            let own = space.map_or("", |x| browser_core::space_card::delete_note(&x.space));
            panel = panel.child(text(format!("Type “{name}” to delete {goes}.{stays}{own}")).font(type_::BODY).color(p.ink).wrap().mx(space::S6));
        }
        panel = panel.child(
            row()
                .h(42.0)
                .px(space::S6)
                .gap(space::S4)
                .center_y()
                .child(spacer())
                .child(text("Cancel").key("prompt-cancel").font(type_::BODY).color(p.ink_faint).on_press(State::leave_command))
                .child(
                    text(if matches!(c, Command::DeleteProfile | Command::DeleteSpace) { "Delete" } else { "Save" })
                        .key("prompt-save")
                        .font(type_::BODY)
                        .color(p.ink)
                        .on_press(|s: &mut State| {
                            if let Some(edit) = &s.command {
                                s.submit_prompt(&edit.text.clone())
                            }
                        }),
                ),
        );
    }
    if !results.is_empty() {
        panel = panel.child(el().h(1.0).fill(p.line)).child(
            col()
                .max_h(if browsing(s, &edit.text) { EMPTY_LIST } else { LIST })
                .scroll(ScrollSpec::default())
                .scroll_edge_fade(space::S7)
                .scroll_margin(space::S7)
                .px(space::S4)
                .pt(space::S3)
                .pb(space::S4)
                .child(result_rows(s, &edit.text, &results, radius::inside(radius::float(), space::S4), p, dark)),
        );
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dark_pages_first_frame_shows_at_once_and_nothing_white_around_it() {
        let mut s = crate::state::tests::fresh();
        s.demo_sidebar();
        let key = s.model.active.unwrap();
        s.model.tab_mut(key).unwrap().url.clear();
        s.pages.insert(key, crate::web::tests_chromium_page());
        let shown = |s: &State, _: &mut rune::Cx<State>| drawn_page(s, s.model.active.unwrap(), el().key("page").size(200.0, 100.0), &design::palette(true));
        let mut rt = rune::Runtime::new(s, shown, (200.0, 100.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(move |s, tx| {
            let page = s.pages.get_mut(&key).unwrap();
            (page.pixels, page.edge) = (Some(rune::Pixels::from_rgba(1, 1, vec![0, 0, 0, 255])), Some(0x000000ff));
            tx.animated();
        });
        rt.frame(1.0 / 60.0);
        let all = rt.elements();
        let page = all.iter().position(|e| e.key.as_deref() == Some("page")).unwrap();
        assert_ne!(all[page].fill, Color::WHITE);
        let frame = all.iter().find(|e| e.parent == Some(page) && e.fill == Color::WHITE).unwrap();
        assert_eq!(frame.opacity, 1.0);
    }

    #[test]
    fn a_sites_initial_reads_on_its_tint_wherever_the_icon_stands() {
        for (hue, dark, around) in (0..360).step_by(5).flat_map(|hue| [(hue, true, true), (hue, true, false), (hue, false, true), (hue, false, false)]) {
            let fill = initial_fill(hue, dark);
            let ink = initial_ink(fill, &design::palette(around));
            assert!(browser_core::theme::contrast(design::packed(ink), design::packed(fill)) >= 4.5, "{hue} {dark} {around}");
        }
    }

    #[test]
    fn misspelled_words_are_marked_off_the_mac_only_and_never_at_lockdown() {
        use shield::ShieldLevel::{Lockdown, Standard, Strict};
        assert_eq!([Standard, Strict, Lockdown].map(|level| spells(false, level)), [true, true, false]);
        assert_eq!([Standard, Strict, Lockdown].map(|level| spells(true, level)), [false; 3]);
    }

    #[test]
    fn no_field_for_a_secret_is_read_by_the_spelling_checker() {
        for (name, source) in [("safety", include_str!("safety.rs")), ("folder_sync", include_str!("folder_sync.rs"))] {
            assert!(source.contains(".secure()") && !source.contains("prose(") && !source.contains("spellcheck("), "{name}");
        }
        let ai = include_str!("settings/ai.rs");
        assert!(ai.contains("field.secure()"));
        assert_eq!(ai.matches("prose(").count(), 1, "only the text of a command");
        assert!(ai.contains("prose(s, text_input(&s.ai.template,") && !ai.contains("spellcheck("));
    }

    #[test]
    fn only_a_digit_with_ctrl_or_alt_alone_is_kept_from_a_page() {
        let press = |key, cmd, alt, shift| numbered(&KeyEvent { key, mods: rune::Mods { cmd, alt, shift, ..Default::default() } });
        assert!(press(Key::Command('1'), true, false, false) && press(Key::Text("9".into()), false, true, false));
        assert!(!press(Key::Command('0'), true, false, false) && !press(Key::Text("1".into()), false, false, false));
        assert!(!press(Key::Command('1'), true, true, false) && !press(Key::Command('1'), true, false, true) && !press(Key::Command('f'), true, false, false));
    }
}

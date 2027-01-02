// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar: Favorites tiles, the pinned tabs with their folders, the other tabs with their
//! groups, and the footer. Also what hangs off its rows: the icon picker, a tab's hover card.

pub mod contents;
mod downloads;
mod today;

use std::f32::consts::{FRAC_PI_2, TAU};

use browser_core::icon::Icon;
use browser_core::library::Ring;
use browser_core::prefs::TileShape;
use browser_core::sidebar_lines::{Item, Line};
use browser_core::space_share::plural;
use browser_core::tabs::TabKey;
use browser_core::theme;
use rune::{
    Align, Color, Cursor, Drag, Edge, El, Key, KeyEvent, LineCap, Path, Phase, ScrollSpec, Shape, Side, SpringPair, TextStyle, Transition, Tx, Vec2, col, el,
    row, spacer, text, text_input,
};
use store::TabKind;

use crate::design::{self, Palette, motion, radius, size, space, text as type_};
use crate::drag::{Held, INDENT, Spot, TILE_GAP, TabDrag, Target, Zone, tile_grid};
use crate::icons::glyph;
use crate::keys::Command;
use crate::menus::sheet_pop;
use crate::page_bar;
use crate::state::sidebar::Subject;
use crate::state::{Overlay, State, Tab, group_hue};
use crate::tip::{self, Tip};
use crate::views::{button, button_with, favicon, key_id, nav_buttons, space_colour, space_ink};

/// The window's layer the lifted tab is drawn in, above the sidebar's lists and their clips.
pub const DRAGGED: &str = "dragged-tab";

/// The sidebar's right edge: drag to resize. It follows the pointer without a spring.
fn resize_handle(s: &State) -> El {
    el().key("sidebar-resize")
        .role("separator")
        .label("Resize sidebar")
        .absolute(size::INSET + s.sidebar_width - size::RESIZE_HANDLE / 2.0, 0.0)
        .w(size::RESIZE_HANDLE)
        .h_full()
        .cursor(Cursor::ResizeColumn)
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
            if d.phase == Phase::Down {
                d.data = s.sidebar_width;
            }
            s.resizing = d.phase != Phase::Up;
            s.resize_sidebar(d.data, d.dx);
            tx.instant();
        })
}

/// What a row of the sidebar shows between its icon and its end: a title that fades out rather
/// than ending in an ellipsis, a little stronger for the row shown.
fn title(label: String, on: bool, p: &Palette) -> El {
    text(label).font(if on { type_::STRONG } else { type_::BODY }).color(p.ink).truncate_fade_width(2.5).grow(1.0).min_w(0.0)
}

/// A sidebar row: a pane of its own when selected, a faint fill on hover otherwise.
fn sidebar_row(s: &State, key: String, label: String, lead: El, body: El, on: bool, p: &Palette) -> El {
    let r = row()
        .key(key)
        .label(label)
        .focusable(true)
        .h(size::row())
        .px(space::S4)
        .gap(10.0)
        .radius(radius::row())
        .center_y()
        .child(s.tab_pane(on, p))
        .child(el().size(size::FAVICON, size::FAVICON).center().child(lead))
        .child(body);
    if on { r } else { r.hover_fill(p.hover).press_fill(p.press) }
}

/// New tabs grow in from their favicon's side; closed ones fade where they were while the rows
/// below close the gap.
fn row_enter() -> Transition {
    Transition::scale_anchor(0.97, Vec2::new(0.0, 0.5))
}

/// A panel opens in the sidebar towards `edge` while what is beside it makes room, and folds back.
fn grown(edge: Edge, still: bool) -> Transition {
    if still {
        return Transition::none();
    }
    Transition::reveal(edge).combined(Transition::opacity()).springs(SpringPair::new(motion::PANEL, motion::PANEL)).hold_layout()
}

/// A small control at a row's end, seen while the pointer is on the row. Its tip goes above, as the
/// tab's card opens beside the row and down.
fn row_button(key: String, label: &'static str, icon: &'static str, p: &Palette) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .tip(label, None)
        .help_above()
        .size(20.0, 20.0)
        .radius(radius::CONTROL)
        .center()
        .group_opacity(0.0, 1.0)
        .hover_fill(p.press)
        .child(glyph(icon, 12.0, p.ink_faint))
}

/// The name of a folder, group or tab being typed in its row: Return or leaving the field saves
/// it, Esc keeps the old one.
fn name_field(s: &State, subject: Subject, p: &Palette) -> Option<El> {
    let (_, edit) = s.bar.rename.as_ref().filter(|(at, _)| *at == subject)?;
    let field = text_input(edit, type_::BODY.lh(18.0))
        .key("row-name")
        .label("Name")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("Name", p.ink_faint)
        .on_edit(move |s: &mut State| &mut s.bar.rename.get_or_insert_with(|| (subject, rune::TextEdit::new(""))).1)
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let cancel = ev.key == Key::Escape;
            if cancel {
                s.bar.rename = None;
            }
            cancel
        })
        .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| {
            if !focused {
                s.end_rename();
            }
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.end_rename());
    Some(field)
}

/// The name being typed, over the page in the layouts without a sidebar to type it in.
pub fn rename_bar(s: &State) -> Option<El> {
    let (subject, _) = s.bar.rename.as_ref().filter(|_| s.layout != crate::state::Layout::Sidebar)?;
    let p = &page_bar::palette(s);
    let label = match subject {
        Subject::Folder(_) => "Folder Name",
        Subject::Group(_) => "Group Name",
        Subject::Tab(_) => "Tab Name",
        Subject::Space(_) => "Space Name",
    };
    let field = row().w(220.0).pl(space::S5).gap(space::S4).center_y().child(page_bar::icon("pencil", p)).child(name_field(s, *subject, p)?);
    let done = page_bar::done(s, "rename-done", "Done", p, |s, _| s.end_rename());
    Some(el().key("rename-bar").pin(Some(0.0), Some(0.0), Some(0.0), None).h(page_bar::UNDER).child(page_bar::bar(s, label, vec![field, done])))
}

/// The press on a tab or tile: a click shows it, a second one on a pinned tab names it; a drag
/// carries it through the sidebar's lists or onto the page, and the rows it passes step aside.
pub fn drag_tab(r: El, key: TabKey, zone: Zone, index: usize, depth: usize) -> El {
    r.on_press(move |s: &mut State, tx: &mut Tx| {
        s.select_key(key);
        tx.instant();
    })
    .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
        let at = d.window_point();
        match d.phase {
            Phase::Down => s.begin_drag(TabDrag::new(key, zone, index, depth, at, at[1] - d.start_y).with_box(at[0] - d.start_x, [d.w, d.h])),
            Phase::Move => {
                s.drag_to(Held::Tab(key), at);
                tx.animated();
            }
            Phase::Up => {
                let Some(dr) = s.drag.take().filter(|dr| dr.holds(key)) else { return };
                if dr.lifted {
                    if !d.cancelled() {
                        s.drop_drag(dr, tx);
                    }
                    return tx.animated();
                }
                if d.clicks == 2 && zone == Zone::Pinned {
                    s.begin_rename(Subject::Tab(key));
                }
            }
        }
    })
}

/// The press on a folder's header: a click folds it, a second one names it, a drag carries it with
/// all it holds to another place among the pinned ones.
fn drag_folder(id: store::Id, index: usize, depth: usize) -> impl Fn(&mut State, &mut Drag, &mut Tx) + 'static {
    move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
        let at = d.window_point();
        match d.phase {
            Phase::Down => {
                let tail = s.bar.pinned.get(index + 1..).unwrap_or_default();
                let span = 1 + tail.iter().take_while(|l| l.depth > depth).count();
                s.begin_drag(TabDrag::folder(id, index, depth, span, at, at[1] - d.start_y).with_box(at[0] - d.start_x, [d.w, d.h]));
            }
            Phase::Move => {
                s.drag_to(Held::Folder(id), at);
                tx.animated();
            }
            Phase::Up => {
                let Some(dr) = s.drag.take().filter(|dr| dr.held == Held::Folder(id)) else { return };
                if dr.lifted {
                    if !d.cancelled() {
                        s.drop_drag(dr, tx);
                    }
                    return tx.animated();
                }
                if d.clicks == 2 {
                    s.begin_rename(Subject::Folder(id));
                }
            }
        }
    }
}

/// The part of the sidebar that scrolls.
pub const LISTS: &str = "sidebar-lists";

/// While a row is lifted: a copy of it (`lifted`) follows the pointer above everything in the
/// window, the others step aside on springs. The row itself stays in its list, unseen, and holds
/// the drag; let go, it slides from where the copy was to its new place.
pub fn drag_pose(s: &State, r: El, held: Held, zone: Zone, index: usize, lifted: impl FnOnce() -> El) -> El {
    let Some(d) = s.drag.filter(|d| d.lifted) else { return r };
    if d.held != held {
        let r = if d.carries(zone, index) { r.opacity(0.0) } else { r };
        return match (zone, d.across) {
            (Zone::Tiles, _) => r,
            (_, Some(_)) => r.offset(d.shift(zone, index), 0.0),
            _ => r.offset(0.0, step(s, &d, zone, index)),
        };
    }
    let (dx, dy) = d.lift_offset();
    let ([x, y], [w, h]) = d.drawn();
    let copy = lifted().key("lifted").a11y_hidden().absolute(x, y).size(w, h).motion(motion::INSTANT);
    let copy = design::held(copy, s.drawn_dark.get());
    r.offset(dx, dy).offset_motion(rune::Anim::INSTANT).opacity(0.0).motion(motion::INSTANT).portal(DRAGGED, copy)
}

fn step(s: &State, d: &TabDrag, zone: Zone, index: usize) -> f32 {
    d.shift(zone, index) + if zone == Zone::Tabs { d.makes_way(s.bar.pinned.is_empty()) } else { 0.0 }
}

/// Follows where layout puts a tab: drop zones that appear before the dragged one must not pull it
/// from under the pointer.
pub fn track(r: El, key: TabKey) -> El {
    r.on_layout(move |s: &mut State, r: [f32; 4]| {
        if let Some(d) = s.drag.as_mut().filter(|d| d.holds(key)) {
            (d.x, d.top) = (r[0], r[1]);
        }
    })
}

/// What every tab's row and tile shares: its place while dragged, its menu and its hover card.
fn tab_events(r: El, key: TabKey, anchor: String) -> El {
    track(r, key)
        // A row that slides under a pointer at rest is not one the user points at.
        .on_pointer_move_local(move |s: &mut State, _: rune::PointerEvent, tx: &mut Tx| {
            if !s.rest_on(key) {
                tx.live_only();
            }
        })
        .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
            if !inside {
                s.rest_off(key);
            }
        })
        .on_middle_press(move |s: &mut State, tx: &mut Tx| s.close_here(key, tx))
        .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| crate::tab_menus::tab(s, key, anchor.clone(), tx))
}

/// Whether the tab is on screen beside the shown one.
fn beside(s: &State, key: TabKey) -> bool {
    crate::split::shown(s).is_some_and(|split| split.panes().contains(&key))
}

/// A tab's row: a click shows it, a drag moves it, a right click opens its menu, the cross closes
/// it (a pinned tab's puts it to sleep instead).
fn tab_item(s: &State, t: &Tab, zone: Zone, index: usize, depth: usize, p: &Palette, dark: bool) -> El {
    let key = t.key;
    let kid = key_id(key);
    let on = s.model.active == Some(key);
    let field = name_field(s, Subject::Tab(key), p);
    let naming = field.is_some();
    let id = format!("tab-{kid}");
    let lead = favicon(t, size::FAVICON, p, dark).opacity(if t.sleeping && s.bar.dim_sleeping { 0.45 } else { 1.0 });
    let ink = Palette { ink: if t.sleeping && s.bar.dim_sleeping { p.ink_faint } else { p.ink }, ..*p };
    let body = field.unwrap_or_else(|| {
        let title = title(t.title.clone(), on, &ink);
        if s.bar.hover_cards { title } else { title.tip_cut(&t.title) }
    });
    let mut r = sidebar_row(s, id.clone(), t.title.clone(), lead, body, on, p)
        .role("tab")
        .a11y_selected(on)
        .hover_group()
        .ml(depth as f32 * INDENT)
        .transition(row_enter());
    if !on && beside(s, key) {
        r = r.fill(p.tile);
    }
    r = tab_events(r, key, id);
    if naming {
        return r;
    }
    r = drag_tab(r, key, zone, index, depth);
    if t.unread && s.bar.unread_dots {
        r = r.child(el().key(format!("unread-{kid}")).label("Changed since you last looked").size(6.0, 6.0).radius(3.0).fill(p.accent).group_opacity(1.0, 0.0));
    }
    if t.heavy {
        let label = "Awake in the background and using memory. Put Tab to Sleep frees it.";
        r = r.child(el().key(format!("heavy-{kid}")).label(label).size(7.0, 7.0).radius(3.5).border(1.5, p.ink_faint).group_opacity(1.0, 0.0));
    }
    r = r.children(waiting(t, p).map(|bell| bell.group_opacity(1.0, 0.0)));
    // A tab playing sound shows a speaker that mutes it, left of where the close button appears.
    if t.playing || t.muted {
        r = r.child(
            row_button(
                format!("mute-{kid}"),
                if t.muted { "Unmute site" } else { "Mute site" },
                if t.muted { "volume-x" } else { "volume-2" },
                &Palette { ink_faint: if t.muted { p.ink_faint } else { p.ink_muted }, ..*p },
            )
            .group_opacity(1.0, 1.0)
            .mr(22.0)
            .on_press(move |s: &mut State| s.mute_site_of(key)),
        );
    }
    let (label, icon) = if t.kind == TabKind::Ephemeral { ("Close tab", "close") } else { ("Put tab to sleep", "minus") };
    if t.kind == TabKind::Ephemeral || !t.sleeping {
        r = r.child(
            row_button(format!("close-{kid}"), label, icon, p)
                .tip(label, tip::keys(s, Command::CloseTab).filter(|_| t.kind == TabKind::Ephemeral))
                .pin(None, Some((size::row() - 20.0) / 2.0), Some(space::S3), None)
                .on_press(move |s: &mut State, tx: &mut Tx| s.close_here(key, tx)),
        );
    }
    drag_pose(s, r, Held::Tab(key), zone, index, || {
        sidebar_row(s, "lifted".into(), t.title.clone(), favicon(t, size::FAVICON, p, dark), title(t.title.clone(), true, p), false, p)
    })
}

/// The bell of a tab out of sight that asks something; it says nothing of what.
pub fn waiting(t: &Tab, p: &Palette) -> Option<El> {
    t.waiting.then(|| el().key(format!("waiting-{}", key_id(t.key))).label("Waiting for your answer").child(glyph("bell", 12.0, p.accent)))
}

/// Tabs shown side by side share one row, a cell each; the cell's cross takes its tab out.
fn split_item(s: &State, keys: &[TabKey], zone: Zone, index: usize, depth: usize, p: &Palette, dark: bool) -> El {
    let on = s.model.active.is_some_and(|a| keys.contains(&a));
    let mut r = row().key(format!("split-{}", keys.first().map(|k| key_id(*k)).unwrap_or_default())).h(size::row()).ml(depth as f32 * INDENT);
    r = r.radius(radius::row()).padding(space::S1).gap(space::S1).center_y().transition(row_enter());
    r = if on { r } else { s.lens(r, false, p) }.child(s.tab_pane(on, p));
    for t in keys.iter().filter_map(|k| s.tab(*k)) {
        let key = t.key;
        let kid = key_id(key);
        let shown = s.model.active == Some(key);
        let id = format!("tab-{kid}");
        let cell = row()
            .key(id.clone())
            .role("tab")
            .a11y_selected(shown)
            .label(t.title.clone())
            .focusable(true)
            .hover_group()
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .h_full()
            .px(space::S3)
            .gap(space::S3)
            .radius(radius::row())
            .center_y()
            .hover_fill(p.hover)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.select_key(key);
                tx.instant();
            })
            .child(favicon(t, size::FAVICON, p, dark))
            .child(title(t.title.clone(), shown, p))
            .children(waiting(t, p).map(|bell| bell.group_opacity(1.0, 0.0)))
            .child(
                row_button(format!("unsplit-{kid}"), "Remove from Split View", "close", p)
                    .tip("Remove from Split View", tip::keys(s, Command::LeaveSplit))
                    .pin(None, Some((size::row() - 2.0 * space::S1 - 20.0) / 2.0), Some(space::S2), None)
                    .on_press(move |s: &mut State| s.leave_split(key)),
            );
        r = r.child(tab_events(cell, key, id));
    }
    stepped_aside(s, r, zone, index)
}

/// A row that is not dragged itself: it makes way, or goes along inside the dragged folder.
fn stepped_aside(s: &State, r: El, zone: Zone, index: usize) -> El {
    match s.drag.filter(|d| d.lifted) {
        Some(d) if d.carries(zone, index) => r.opacity(0.0).offset(0.0, step(s, &d, zone, index)),
        Some(d) => r.offset(0.0, step(s, &d, zone, index)),
        None => r,
    }
}

/// The icon of a folder or group: the user's own, else the folder glyph or a dot of its colour.
fn mark(s: &State, subject: Subject, ink: Color) -> El {
    let icon = s.icon_of(subject).unwrap_or_default();
    match (browser_core::icon::parse(&icon), subject) {
        (Some(Icon::Symbol(name)), _) => glyph(name, 14.0, ink),
        (Some(Icon::Emoji(emoji)), _) => text(emoji.to_owned()).font(TextStyle::new(13.0, 400.0)),
        (None, Subject::Group(_)) => el().size(10.0, 10.0).radius(5.0).fill(ink),
        (None, _) => glyph("folder-open", 15.0, ink),
    }
}

/// The icons of the first sites in a closed folder or group.
fn first_sites(s: &State, subject: Subject, p: &Palette) -> El {
    use browser_core::sidebar::{folder_summary, group_summary};
    let urls = match subject {
        Subject::Folder(id) => folder_summary(&s.model, &s.model.folder_contents(id).1).0,
        Subject::Group(id) => group_summary(&s.model, id).0,
        Subject::Tab(_) | Subject::Space(_) => Vec::new(),
    };
    row().gap(space::S2).children(urls.iter().map(|url| crate::library::view::mark_icon(s, url, "globe", p)))
}

/// The header of a folder or group: a click folds it, a second names it, and a tab let go over it
/// goes in.
fn header_item(s: &State, line: &Line, subject: Subject, zone: Zone, index: usize, p: &Palette, dark: bool) -> El {
    let (id, name, count, ink) = match subject {
        Subject::Folder(id) => {
            let name = s.model.folders.iter().find(|f| f.id == id).map(|f| f.name.clone()).unwrap_or_default();
            (format!("folder-{id}"), name, s.model.folder_contents(id).0.len(), p.ink_muted)
        }
        Subject::Group(id) => {
            let Some(g) = s.model.groups.iter().find(|g| g.id == id) else { return el() };
            let count = s.model.tabs.iter().filter(|t| t.group_id == Some(id)).count();
            (format!("group-{id}"), g.name.clone(), count, space_colour(group_hue(g), dark))
        }
        Subject::Tab(_) | Subject::Space(_) => return el(),
    };
    let entered = s.drag.is_some_and(|d| d.enters(zone, index));
    let field = name_field(s, subject, p);
    let naming = field.is_some();
    let body = field.unwrap_or_else(|| text(name.clone()).font(type_::HEADER).color(p.ink).truncate_fade_width(2.5).shrink().min_w(0.0));
    let mut r = sidebar_row(s, id.clone(), format!("{name}, {}", plural(count, "tab")), mark(s, subject, ink), body, false, p)
        .role("button")
        .hover_group()
        .ml(line.depth as f32 * INDENT)
        .transition(row_enter());
    if entered {
        r = design::drop_target(r, p);
    }
    let anchor = id.clone();
    r = r.on_secondary_press(move |s: &mut State, _, tx: &mut Tx| match subject {
        Subject::Folder(id) => crate::tab_menus::folder(s, id, anchor.clone(), tx),
        Subject::Group(id) => crate::tab_menus::group(s, id, anchor.clone(), tx),
        Subject::Tab(_) | Subject::Space(_) => {}
    });
    if !naming {
        if !line.open && count > 0 {
            if s.bar.cards {
                r = r.fill(p.hover).child(first_sites(s, subject, p));
            }
            r = r.child(text(count.to_string()).font(type_::LABEL).color(p.ink_faint));
        }
        let turn = if line.open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
        r = r.child(spacer()).child(
            el().size(16.0, 16.0).center().group_opacity(if line.open { 0.0 } else { 0.6 }, 1.0).child(glyph("chevron-right", 12.0, p.ink_faint).rotate(turn)),
        );
        r = match subject {
            Subject::Folder(id) => {
                r.on_press(move |s: &mut State| s.toggle_folder(id)).on_drag(drag_folder(id, index, line.depth)).on_layout(move |s: &mut State, r: [f32; 4]| {
                    if let Some(d) = s.drag.as_mut().filter(|d| d.held == Held::Folder(id)) {
                        d.top = r[1];
                    }
                })
            }
            Subject::Group(id) => r.on_double_press(move |s: &mut State| s.begin_rename(subject)).on_press(move |s: &mut State| s.toggle_group(id)),
            Subject::Tab(_) | Subject::Space(_) => r,
        };
    }
    let Subject::Folder(id) = subject else { return stepped_aside(s, r, zone, index) };
    drag_pose(s, r, Held::Folder(id), zone, index, || {
        let words = text(name.clone()).font(type_::HEADER).color(p.ink).truncate_fade_width(2.5).shrink().min_w(0.0);
        sidebar_row(s, "lifted".into(), name.clone(), mark(s, subject, ink), words, false, p)
    })
}

fn list(s: &State, key: &str, zone: Zone, lines: &[Line], p: &Palette, dark: bool) -> El {
    let mut list = col().key(key.to_owned()).gap(size::row_gap()).on_layout(zone_rect(zone));
    for (i, line) in lines.iter().enumerate() {
        list = list.child(match &line.item {
            Item::Tab(k) => s.tab(*k).map_or_else(el, |t| tab_item(s, t, zone, i, line.depth, p, dark)),
            Item::Split(keys) => split_item(s, keys, zone, i, line.depth, p, dark),
            Item::Folder(id) => header_item(s, line, Subject::Folder(*id), zone, i, p, dark),
            Item::Group(id) => header_item(s, line, Subject::Group(*id), zone, i, p, dark),
        });
    }
    list
}

/// A Favorite: its icon on a tile at the top of the sidebar.
fn tile_item(s: &State, t: &Tab, index: usize, high: f32, p: &Palette, dark: bool) -> El {
    let (key, icon) = (t.key, if s.bar.tiles == TileShape::Wide { 18.0 } else { s.bar.tiles.glyph() });
    let id = format!("tile-{}", key_id(key));
    let on = s.model.active == Some(key);
    let pane = s.tab_pane(on, p);
    let tile = el()
        .key(id.clone())
        .role("button")
        .a11y_selected(on)
        .label(t.title.clone())
        .focusable(true)
        .grow(1.0)
        .flex_basis(0.0)
        .h(high)
        .radius(radius::row())
        .center()
        .transition(Transition::scale(0.9))
        .hover_group_pointer()
        .child(if on { pane.group_fill(p.press) } else { pane })
        .child(favicon(t, icon, p, dark))
        .children(waiting(t, p).map(|bell| bell.pin(None, Some(4.0), Some(4.0), None)));
    let tile = if s.bar.hover_cards { tile } else { tile.tip(&t.title, None) };
    let tile = drag_tab(tab_events(tile, key, id), key, Zone::Tiles, index, 0);
    let tile = if on { tile } else { s.lens(tile, false, p).hover_fill(p.press) };
    drag_pose(s, tile, Held::Tab(key), Zone::Tiles, index, || el().radius(radius::row()).center().child(favicon(t, icon, p, dark)))
}

/// Where a dragged tab can go that holds nothing yet: shown only while one is lifted.
pub fn drop_zone(key: &str, label: &str, h: f32, aimed: bool, p: &Palette) -> El {
    let zone = row().key(key.to_owned()).h(h).px(space::S4).radius(radius::row()).center().transition(Transition::opacity());
    let zone = if aimed { design::drop_target(zone, p) } else { zone.border(1.0, p.line) };
    zone.child(text(label.to_owned()).font(type_::LABEL).color(if aimed { p.ink } else { p.ink_faint }))
}

pub fn zone_rect(zone: Zone) -> impl Fn(&mut State, [f32; 4]) + 'static {
    move |s: &mut State, r: [f32; 4]| match s.zones.iter_mut().find(|(z, _)| *z == zone) {
        Some(slot) => slot.1 = r,
        None => s.zones.push((zone, r)),
    }
}

/// Over the footer while a tab is lifted: the spots to bookmark it or move it to the space used last.
fn drop_spots(s: &State, p: &Palette) -> Option<El> {
    let d = s.drag.filter(|d| d.lifted && d.spots != [None; 2])?;
    let spots = d.spots.into_iter().enumerate().filter_map(|(i, spot)| {
        let spot = spot?;
        let (icon, label) = match spot {
            Spot::Bookmark => ("bookmark", "Bookmark".to_owned()),
            Spot::Space(id) => ("arrow-up-right", format!("Move to {}", s.model.spaces.iter().find(|o| !o.private && o.space.id == id)?.space.name)),
        };
        let aimed = d.target == Some(Target::Spot(spot));
        let ink = if aimed { p.ink } else { p.ink_quiet };
        let at = col().key(format!("spot-{i}")).label(label.clone()).grow(1.0).flex_basis(0.0).min_w(0.0).h(SPOT).px(space::S3).gap(space::S2).center();
        let at = if aimed { design::drop_target(at, p).scale(if s.still() { 1.0 } else { 1.03 }) } else { at.border(1.5, p.ink_faint.alpha(0.5)) };
        let words = text(label).font(type_::LABEL.lh(14.0)).color(ink).wrap().max_lines(2).align(Align::Center).max_w_full();
        Some(
            at.border_dash(5.0, 4.0)
                .radius(radius::row())
                .on_layout(move |s: &mut State, r: [f32; 4]| s.bar.spots[i] = r)
                .child(glyph(icon, 15.0, ink))
                .child(words),
        )
    });
    Some(row().key("drop-spots").mx(space::S4).mb(space::S2).gap(space::S3).transition(grown(Edge::Top, s.still())).children(spots))
}

const SPOT: f32 = 58.0;

/// Favorites in rows of equal tiles, with a gap where a lifted tab would become one.
fn tiles(s: &State, p: &Palette, dark: bool) -> Option<El> {
    let lifted = s.drag.filter(|d| d.lifted);
    let shown = &s.current().tiles;
    let area = col().key("tiles").mx(space::S4).gap(TILE_GAP).on_layout(zone_rect(Zone::Tiles));
    if shown.is_empty() {
        return lifted.map(|d| area.child(drop_zone("tiles-drop", "Drop to add to Favorites", size::TILE, d.aims_at(Zone::Tiles), p)));
    }
    let drop = lifted.and_then(|d| if let Some(Target::Tile(at)) = d.target { Some(at) } else { None });
    let (columns, high) = tile_grid(s.sidebar_width - 2.0 * space::S4, shown.len() + usize::from(drop.is_some()), s.bar.tiles);
    let mut cells: Vec<El> = shown.iter().enumerate().map(|(i, t)| tile_item(s, t, i, high, p, dark)).collect();
    if let Some(at) = drop {
        let ix = at.before.and_then(|k| shown.iter().position(|t| t.key == k)).unwrap_or(cells.len());
        let gap = el().key("tile-drop").grow(1.0).flex_basis(0.0).h(high).radius(radius::row()).transition(Transition::scale(0.9));
        cells.insert(ix, design::drop_target(gap, p));
    }
    let mut area = area;
    let mut cells = cells.into_iter().peekable();
    let mut n = 0;
    while cells.peek().is_some() {
        area = area.child(row().key(format!("tiles-{n}")).gap(TILE_GAP).children(cells.by_ref().take(columns)));
        n += 1;
    }
    Some(area)
}

/// A quiet word at the end of the divider that does something to the tabs below it.
fn divider_button(key: &'static str, label: &'static str, word: &'static str, p: &Palette) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .tip(label, None)
        .focusable(true)
        .px(space::S2)
        .h(18.0)
        .radius(radius::CONTROL)
        .center()
        .group_opacity(0.0, 1.0)
        .hover_fill(p.hover)
        .child(text(word).font(type_::LABEL).color(p.ink_faint))
}

/// How the header's `count` buttons fit into `room`: the gap between them, the one after the last,
/// and how many go. First the gaps close, then Forward goes and then the sidebar's own button, which
/// keys and menus have too; Reload always stays whole.
fn header_fit(room: f32, count: usize) -> (f32, f32, usize) {
    const GAP: f32 = 3.0;
    let buttons = |n: usize| n as f32 * size::BUTTON;
    if buttons(count) + GAP * count as f32 + space::S4 <= room {
        return (GAP, space::S4, 0);
    }
    (0.0, space::S2, (0..2).find(|gone| buttons(count - gone) + space::S2 <= room).unwrap_or(2))
}

pub fn sidebar(s: &State, p: &Palette, dark: bool, lead: f32) -> El {
    let sp = s.current();
    let lifted = s.drag.filter(|d| d.lifted);
    let peeking = s.bar.peek.open;
    let menu = crate::views::app_menu_button(s, p);
    let (gap, end, dropped) = header_fit(s.sidebar_width - lead.max(space::S4), if menu.is_some() { 5 } else { 4 });
    let header = row().key("sidebar-header").h(size::HEADER - 2.0 * size::INSET).pl(lead.max(space::S4)).pr(end).center_y().gap(gap).window_drag();
    let toggle = button("hide-sidebar", "sidebar", if peeking { "Keep sidebar open" } else { "Hide sidebar" }, p)
        .tip(if peeking { "Keep Sidebar Open" } else { "Hide Sidebar" }, tip::keys(s, Command::ToggleSidebar));
    let toggle = (dropped < 2).then(|| toggle.on_press(|s: &mut State| s.sidebar = !s.sidebar));
    let header = header.children(menu).child(spacer()).children(toggle);
    let mut side = col().key("sidebar").w(s.sidebar_width).h_full().min_h(0.0).child(nav_buttons(s, header, dropped == 0, p));
    side = side
        .on_secondary_press_local(|s: &mut State, e: rune::PointerEvent, tx: &mut Tx| {
            s.bar.menu_at = (e.x, e.y);
            crate::menus::shared::sidebar(s, tx);
        })
        .on_drop_files(|s: &mut State, files, _| s.drop_files(files))
        .child(crate::menus::shared::pointer(s, "sidebar-pointer"));
    if crate::views::toolbar_in_sidebar(s) {
        // The start page has its own search field, so its bar would only repeat it.
        let bare = s.on_start_page() && s.library.shelf.is_none() && s.extension_buttons().is_empty();
        side = side.child(if bare { el().key("page-menu").w_full().h(0.0) } else { crate::views::toolbar(s, dark, (0.0, 0.0)).mb(space::S4) });
    }
    // With no Favorites yet their drop zone covers the space's name, so that no list moves.
    let tiles = tiles(s, p, dark);
    let (tiles, first) = if sp.tiles.is_empty() { (None, tiles) } else { (tiles, None) };
    side = side.children(tiles);

    let heading =
        row().key("space-heading").hover_group().pl(space::S4 + 7.0).pr(space::S4 + space::S3).pt(space::S5).pb(space::S2).center_y().on_secondary_press(
            |s: &mut State, _, tx: &mut Tx| {
                crate::menus::shared::space(s, s.space(), ("space-heading".into(), Side::Bottom, Align::Start), tx);
            },
        );
    let naming = s.model.current_space().and_then(|sp| name_field(s, Subject::Space(sp.space.id), p));
    let heading = match naming {
        Some(field) => heading.child(field),
        None => {
            let marked = if sp.name == "Private" { sp.name.clone() } else { format!("{} · Private", sp.name) };
            let name = || text(sp.name.clone()).font(type_::LABEL).color(p.ink_quiet).truncate().shrink().min_w(0.0);
            heading.child(private_mark(s, &marked, p).map_or_else(name, |mark| mark.key("private-name").ml(-7.0)))
        }
        .children(separate_mark(s, p).map(|mark| mark.ml(7.0)))
        .child(spacer()),
    };
    let heading = heading.child(
        row_button("list-menu".into(), "Folders, groups and tidying", "ellipsis", p)
            .focusable(true)
            .on_press(|s: &mut State, tx: &mut Tx| crate::tab_menus::list(s, "list-menu", tx)),
    );
    let covered = first.is_some();
    let heading = col()
        .key("space-top")
        .w_full()
        .child(if covered { heading.opacity(0.0) } else { heading })
        .children(first.map(|zone| col().key("tiles-first").absolute(0.0, 0.0).w_full().child(zone)));

    // Pinned: kept when closed (they sleep instead), above a divider.
    let mut body = col().key(format!("lists-{}", s.space())).px(space::S4).gap(size::row_gap());
    body = body.children(contents::view(s, p));
    let mut pinned = list(s, "pinned", Zone::Pinned, &s.bar.pinned, p, dark);
    if s.bar.pinned.is_empty()
        && let Some(d) = lifted
    {
        pinned = pinned.child(drop_zone("pinned-drop", "Drop to pin", size::row() + size::row_gap(), d.aims_at(Zone::Pinned), p));
    }
    body = body.child(pinned);
    let aside = lifted.map_or(0.0, |d| d.makes_way(s.bar.pinned.is_empty()));
    if !s.bar.pinned.is_empty() || !s.bar.tabs.is_empty() || lifted.is_some() {
        let line = || el().h(1.0).grow(1.0).fill(p.line);
        let mut tools = row().w_full().px(space::S3).gap(space::S2).center_y().child(line().group_opacity(0.0, 1.0));
        if s.cleanable() {
            tools = tools.child(divider_button("tidy-tabs", "Sort the tabs into groups", "Tidy", p).on_press(|s: &mut State| s.clean_up()));
        }
        if !sp.tabs.is_empty() {
            tools = tools.child(divider_button("clear-tabs", "Close all unpinned tabs", "Clear", p).on_press(|s: &mut State| s.clear_tabs()));
        }
        let rest = row().absolute(0.0, 0.0).w_full().h_full().px(space::S3).center_y().group_opacity(1.0, 0.0).child(line());
        let divider = row().key("divider").hover_group().h(20.0).center_y().child(rest).child(tools);
        body = body.child(divider.offset(0.0, aside));
    }

    // New Tab above the tabs, where the eye looks for it whatever the list's length.
    let start = s.on_start_page() && s.library.shelf.is_none();
    let new_tab = sidebar_row(s, "new-tab".into(), "New Tab".into(), glyph("plus", 14.0, p.ink_faint), title("New Tab".into(), start, p), start, p);
    // The zone to pin the first tab takes its line, so that the tabs below stay where they are.
    if lifted.is_none() || !s.bar.pinned.is_empty() {
        body = body.child(new_tab.role("button").on_press(|s: &mut State| s.new_tab_key()).offset(0.0, aside));
    }
    body = body.child(list(s, "tabs", Zone::Tabs, &s.bar.tabs, p, dark));
    let body = body.pb(space::S4).offset(s.tools.swipe.shift, 0.0).offset_motion(motion::PANEL);
    side.child(heading)
        .child(
            col().key(LISTS).grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).on_wheel(|s: &mut State, w, tx: &mut Tx| s.sidebar_wheel(&w, tx)).child(body),
        )
        .children(crate::media::card(s, p, dark))
        .children(crate::agent::pill(s))
        .children(s.ready_version().map(|version| update_row(&version, p)))
        .children(downloads::panel(s, p))
        .children(drop_spots(s, p))
        .child(footer(s, p, dark))
}

/// The label of a private space or burner tab, with the button that closes it.
pub fn private_mark(s: &State, name: &str, p: &Palette) -> Option<El> {
    let (icon, means) = private_icon(s)?;
    let burner = s.model.burner_shown();
    let name = if burner { "Burner" } else { name };
    let mark = row().role("status").label(means).tip(means, None).h(24.0).pl(space::S4).gap(6.0).center_y().shrink().min_w(0.0).radius(12.0).fill(p.press);
    let mark = mark.child(glyph(icon, 14.0, p.ink)).child(text(name.to_owned()).font(type_::STRONG).color(p.ink).truncate().shrink().min_w(0.0));
    if s.model.confined.is_some() {
        return Some(mark.pr(space::S4));
    }
    let label = if burner { "Close Burner Tab" } else { "Close Private Space" };
    let close =
        el().key("close-private").role("button").label(label).tip(label, None).focusable(true).size(20.0, 20.0).radius(10.0).center().hover_fill(p.hover);
    Some(mark.pr(2.0).child(close.child(glyph("close", 11.0, p.ink)).on_press(|s: &mut State, tx: &mut Tx| s.close_private(s.space(), tx))))
}

/// The icon of a private space or burner tab, and what it means.
pub fn private_icon(s: &State) -> Option<(&'static str, &'static str)> {
    let private = s.model.current_space()?.private;
    private.then(|| {
        if s.model.burner_shown() { ("flame", "Burner tab: nothing is kept after it closes") } else { ("eye-off", "Private space: kept in memory only") }
    })
}

/// The mark of a space that keeps sign-ins of its own.
pub fn separate_mark(s: &State, p: &Palette) -> Option<El> {
    use browser_core::space_card::SEPARATE_MARK;
    s.model.current_space()?.space.data_store_uuid.as_ref()?;
    Some(el().key("space-separate").role("image").label(SEPARATE_MARK).tip(SEPARATE_MARK, None).child(glyph("key-round", 14.0, p.ink_quiet)))
}

/// A mark for each space, the shown one a pill, and its name with an arrow, which opens the menu of all of
/// them. Where they do not fit in `room` points, the name goes first and then the marks farthest from the
/// shown one.
pub fn space_marks(s: &State, p: &Palette, dark: bool, room: f32) -> El {
    let shown = s.space();
    let own = |i: usize| {
        let (sp, model) = (&s.spaces[i], &s.model.spaces[i].space);
        match crate::state::spaces::ICONS.iter().find(|icon| **icon == model.icon) {
            _ if sp.private => Some(if s.model.burner == Some(model.id) { "flame" } else { "eye-off" }),
            icon => icon.copied(),
        }
    };
    let wide = |i: usize| if own(i).is_some() { MARK_HEIGHT } else { DOT + MARK_GAP + (PILL - DOT) * f32::from(i == shown) };
    let room = room - NAME_GAP - ARROW;
    let mut marks: std::collections::VecDeque<usize> = (0..s.spaces.len()).filter(|i| s.model.space_shown(*i)).collect();
    while marks.len() > 1 && marks.iter().map(|i| wide(*i)).sum::<f32>() > room {
        let (first, last) = (marks[0], marks[marks.len() - 1]);
        if shown.abs_diff(first) > shown.abs_diff(last) {
            marks.pop_front()
        } else {
            marks.pop_back()
        };
    }
    let left = room - marks.iter().map(|i| wide(*i)).sum::<f32>() - space::S2;
    let mut line = row().center_y();
    for i in marks {
        let (sp, share) = (&s.spaces[i], s.space_share(i));
        let ink = if sp.rgb.is_some() || sp.hue.is_some() { s.mark_ink(space_ink(sp, p, dark), dark) } else { p.ink_muted };
        let mark = match own(i) {
            Some(icon) => {
                let ink = if ink == p.ink_muted { p.ink } else { ink };
                let side = (MARK_HEIGHT - PILL * share) / 2.0;
                let line = el().key(format!("space-line-{i}")).absolute(side, MARK_HEIGHT - LINE).size(PILL * share, LINE).radius(LINE / 2.0).fill(ink);
                el().size(MARK_HEIGHT, MARK_HEIGHT)
                    .child(el().size(MARK_HEIGHT, MARK_HEIGHT).center().child(glyph(icon, 14.0, design::mixed(p.ink_faint, ink, share))))
                    .children((share > 0.0).then(|| line.motion(motion::INSTANT)))
            }
            None => el().size(DOT + (PILL - DOT) * share, DOT).radius(DOT / 2.0).fill(ink).motion(motion::INSTANT),
        };
        let width = if own(i).is_some() { MARK_HEIGHT } else { DOT + MARK_GAP + (PILL - DOT) * share };
        let label = if i == shown { format!("{} spaces", sp.name) } else { format!("Switch to {}", sp.name) };
        let key = format!("space-dot-{i}");
        line = line.child(
            space_button(key, label, i, p)
                .size(width, MARK_HEIGHT)
                .motion(motion::INSTANT)
                .center()
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if s.space() == i {
                        crate::menus::shared::space(s, i, (format!("space-dot-{i}"), Side::Top, Align::Center), tx);
                    } else {
                        s.switch_space(i);
                        s.lands(tx);
                    }
                })
                .child(mark),
        );
    }
    let Some(sp) = s.spaces.get(shown) else { return line };
    let whole = rune::text::measure(&sp.name, &[], type_::BODY, None).0;
    let name =
        (left >= whole.min(NAME_LEAST)).then(|| text(sp.name.clone()).font(type_::BODY).color(p.ink).truncate_fade_width(NAME_FADE).min_w(0.0).max_w(left));
    line.child(
        space_button("shown-space".into(), format!("All spaces, {} is shown", sp.name), shown, p)
            .ml(NAME_GAP)
            .h(MARK_HEIGHT)
            .px(space::S2)
            .gap(space::S2)
            .on_press(move |s: &mut State, tx: &mut Tx| crate::menus::shared::space(s, shown, ("shown-space".into(), Side::Top, Align::Center), tx))
            .children(name)
            .child(glyph("chevron-up", 14.0, p.ink_muted)),
    )
}

/// The marks' measures: a dot, the shown space's pill, the room between two and what a click hits.
const DOT: f32 = 6.0;
const PILL: f32 = 16.0;
const MARK_GAP: f32 = 6.0;
const MARK_HEIGHT: f32 = 22.0;
/// The pill under the shown space's icon.
const LINE: f32 = 2.5;
/// Between the marks and the button after them, which is an arrow and, where at least `NAME_LEAST` points of
/// it show, the name. One that is cut fades over `NAME_FADE` em.
const NAME_GAP: f32 = 8.0;
const ARROW: f32 = 2.0 * space::S2 + 14.0;
const NAME_FADE: f32 = 2.5;
const NAME_LEAST: f32 = 36.0 + NAME_FADE * type_::BODY.size;

fn space_button(key: String, label: String, i: usize, p: &Palette) -> El {
    let anchor = key.clone();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .tip(label, None)
        .focusable(true)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.hover)
        .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| crate::menus::shared::space(s, i, (anchor.clone(), Side::Top, Align::Center), tx))
}

/// The profile shown, where there are several to tell apart.
fn told_apart(s: &State) -> Option<store::Profile> {
    let (private, id) = s.model.profile()?;
    (s.core.disk.profiles().ok()?.len() > 1).then(|| s.core.store(private).profile(id).ok())?
}

/// Black or white, whichever reads on `fill`.
pub fn letter_ink(fill: Color) -> Color {
    let reads = |ink: Color| theme::contrast(design::packed(ink), design::packed(fill));
    if reads(Color::WHITE) >= 4.5 { Color::WHITE } else { Color::BLACK }
}

/// The profile menu's button: a person, or with several profiles the shown one's letter in its
/// colour.
pub fn profile_button(s: &State, p: &Palette) -> El {
    let Some(shown) = told_apart(s) else {
        return button("profile-button", "person", "Profile and settings", p).on_press(crate::menus::profile);
    };
    let fill = crate::spaces::shade(&shown.color, &shown.name, s.drawn_dark.get());
    let initial = shown.name.chars().next().unwrap_or('P').to_uppercase().to_string();
    let letter = text(initial).font(rune::TextStyle::new(11.0, 600.0)).color(letter_ink(fill));
    el().key("profile-button")
        .role("button")
        .label(format!("Profile and settings: {}", shown.name))
        .tip(format!("Profile and settings: {}", shown.name), None)
        .focusable(true)
        .size(size::BUTTON, size::BUTTON)
        .radius(radius::CONTROL)
        .center()
        .hover_fill(p.hover)
        .on_press(crate::menus::profile)
        .child(el().size(size::AVATAR, size::AVATAR).radius(size::AVATAR / 2.0).fill(fill).center().child(letter))
}

/// The downloads' button: a ring fills around its arrow while downloads run, and a check mark takes
/// the arrow's place for a moment once the last one is saved.
pub fn downloads_button(s: &State, p: &Palette) -> El {
    let open = s.sidebar_shows() && s.bar.contents.downloads;
    let ring = s.download_ring();
    let label = match ring {
        None => "Downloads".to_owned(),
        Some(Ring::Saved) => "Downloads, saved".to_owned(),
        Some(_) => format!("Downloads, {} running", s.transfers().filter(|t| !t.paused).count()),
    };
    let springs = SpringPair::new(motion::POP_IN, motion::EXIT);
    let layer = |key: &'static str| el().key(key).absolute(0.0, 0.0).size(size::BUTTON, size::BUTTON).transition(Transition::opacity().springs(springs));
    let line = |shape: Shape, points: &[[f32; 2]]| shape.stroke_with(points, false, 1.6, LineCap::Round, p.ink_muted);
    let mark = match ring {
        None => layer("downloads-idle").center().child(glyph("circle-arrow-down", size::ICON, p.ink_muted)),
        Some(Ring::Saved) => {
            let check = line(Shape::new(), &[[9.8, 14.4], [12.7, 17.3], [18.3, 11.3]]);
            layer("downloads-check").shape(check).transition(Transition::scale(0.7).springs(springs))
        }
        Some(_) => {
            let shaft = line(Shape::new(), &[[14.0, 9.0], [14.0, 18.0]]);
            layer("downloads-arrow").shape(line(shaft, &[[10.6, 14.7], [14.0, 18.1], [17.4, 14.7]]))
        }
    };
    let ring = ring.map(|ring| {
        let (share, track) = match ring {
            Ring::Share(share) => (share.max(0.02), p.press),
            Ring::Unknown => (0.0, p.accent.alpha(0.45)),
            Ring::Saved => (1.0, p.press),
        };
        let accent = p.accent;
        let arc = |share: f32| Path::arc([size::BUTTON / 2.0; 2], 11.0, -FRAC_PI_2, TAU * share - FRAC_PI_2);
        let mix = |from: &f32, to: &f32, t: f32| from + (to - from) * t;
        let draw = move |share: f32, shape: Shape| {
            let shape = shape.stroke_path(&arc(1.0), 2.0, LineCap::Butt, track);
            if share > 0.0 { shape.stroke_path(&arc(share.min(1.0)), 2.0, LineCap::Round, accent) } else { shape }
        };
        let ring = layer("downloads-ring");
        if s.still() {
            ring.shape(draw(share, Shape::new()))
        } else {
            ring.shape_between_morph([], share, motion::PANEL, mix, move |_, drawn, shape| draw(drawn.copied().unwrap_or(share), shape))
        }
    });
    button_with("downloads-button", &label, p)
        .tip(&label, tip::keys(s, Command::ShowDownloads))
        .expanded(open)
        .fill(if open { p.press } else { Color::TRANSPARENT })
        .on_press(State::press_downloads)
        .children(ring)
        .child(mark)
}

fn update_row(version: &str, p: &Palette) -> El {
    let restart = crate::library::view::pill("update-restart", "Restart", true, p, State::restart_to_update).label("Restart to Update");
    row()
        .key("update-row")
        .role("group")
        .label(format!("Tarn {version} is ready to install"))
        .tip(format!("Tarn {version} is ready to install"), None)
        .mx(space::S4)
        .mb(space::S2)
        .padding(space::S3)
        .pl(space::S5)
        .gap(space::S4)
        .radius(radius::row())
        .fill(p.tile)
        .center_y()
        .child(glyph("circle-arrow-down", size::ICON, p.ink_muted))
        .child(text("Update ready").font(type_::BODY).color(p.ink).truncate().grow(1.0).min_w(0.0))
        .child(restart)
}

/// Downloads on the left, the spaces in the middle, the profile menu on the right.
fn footer(s: &State, p: &Palette, dark: bool) -> El {
    row()
        .key("footer")
        .h(size::FOOTER)
        .px(space::S4)
        .center_y()
        .child(downloads_button(s, p))
        .child(spacer())
        .child(space_marks(s, p, dark, s.sidebar_width - 2.0 * (space::S4 + size::BUTTON + space::S1)))
        .child(spacer())
        .child(profile_button(s, p))
}

/// Where a menu of the sidebar's address or of a space in its footer hangs, in line with the sidebar's
/// rows, and how wide it is.
pub fn menu_place(s: &State, anchor: &str) -> Option<(&'static str, f32)> {
    let shown = s.layout == crate::state::Layout::Sidebar && (s.sidebar || s.bar.peek.open);
    let at = match anchor {
        "field" if crate::views::toolbar_in_sidebar(s) => "field",
        "shown-space" => "footer",
        dot if dot.starts_with("space-dot-") => "footer",
        _ => return None,
    };
    shown.then(|| (at, (s.sidebar_width - 2.0 * space::S4).clamp(200.0, 280.0)))
}

/// The sidebar as a sheet over the window. While it is hidden, a strip at the window's edge slides
/// it in over the page as long as the pointer rests there, and it goes once the pointer has left.
pub fn sheet(s: &State, dark: bool, lead: f32) -> Vec<El> {
    let (docked, peeks) = (s.sidebar, s.bar.peek.open);
    if !docked && !peeks {
        let edge = el()
            .key("peek-edge")
            .absolute(0.0, size::HEADER)
            .w(size::INSET)
            .h_full()
            .a11y_hidden()
            .on_pointer_move_local(|s: &mut State, e: rune::PointerEvent, _: &mut Tx| {
                s.bar.peek.moved(e.window_x.max(0.0), e.window_y, false, 0.0, 0.0..f32::INFINITY, std::time::Instant::now());
            })
            .on_hover_change(|s: &mut State, inside: bool, _: &mut Tx| {
                // The strip also reports a leave when the slid-in sidebar takes its place.
                if !inside && !s.bar.peek.open {
                    s.bar.peek.closed();
                }
            });
        return vec![edge];
    }
    let springs = if s.prefs.reduce_motion { (motion::INSTANT, motion::INSTANT) } else { (motion::PANEL, motion::PANEL) };
    let away = Transition::offset(-(s.sidebar_width + 2.0 * size::INSET), 0.0).springs(rune::SpringPair::new(springs.0, springs.1));
    let place = |key: &'static str| {
        let place = el().key(key).pin(Some(size::INSET), Some(if docked { size::INSET } else { 0.0 }), None, Some(size::INSET)).w(s.sidebar_width);
        if docked { place.transition(away) } else { place }
    };
    let shadow = s.sheet_shadow(place("sidebar-shadow"), radius::float(), dark).a11y_hidden().inert();
    // What a private space lists never shows through what another one does, or the reverse.
    let comes = if s.still() {
        Transition::none()
    } else {
        Transition::asymmetric(Transition::opacity(), Transition::none()).springs(rune::SpringPair::new(motion::POP_IN, motion::INSTANT))
    };
    let lists = col().key(if s.model.private() { "private-lists" } else { "open-lists" }).w_full().h_full().transition(comes);
    let lists = lists.child(sidebar(s, &s.sidebar_palette(docked, dark), dark, lead - size::INSET));
    let sheet = place(if docked { "sidebar-rail" } else { "peek" });
    let sheet = s.glass(None, sheet, s.sidebar_width, radius::float(), dark).child(lists);
    if !docked {
        // The strip beside it that slid it in counts as on it.
        let reach = el()
            .key("peek-reach")
            .pin(Some(0.0), Some(size::INSET), None, Some(0.0))
            .w(s.sidebar_width + size::INSET)
            .transition(away)
            .on_hover_change(|s: &mut State, inside: bool, _: &mut Tx| s.bar.peek.card(inside, std::time::Instant::now()))
            .child(shadow)
            .child(sheet);
        return vec![reach];
    }
    vec![shadow, sheet, resize_handle(s)]
}

/// What hangs off the sidebar's rows, drawn above the page.
pub fn floats(s: &State, p: &Palette, dark: bool) -> Vec<El> {
    style_picker(s, dark).into_iter().chain(hover_card(s, dark)).chain(tear_hint(s, p)).collect()
}

/// Says what letting go outside the window does, at the edge the tab was dragged over.
fn tear_hint(s: &State, p: &Palette) -> Option<El> {
    let d = s.drag.filter(|d| d.target == Some(Target::Window))?;
    let (label, [w, h]) = (s.tear_off_label(d.tab()?)?, s.size()?);
    let [x, y] = d.at;
    let hint = row().h(size::BUTTON + 2.0).px(space::S5).gap(space::S3).radius(15.0).center_y().fill(p.float).border(1.0, p.accent).shadow(6.0, 18.0, p.shadow);
    let hint = hint.child(glyph("app-window", 14.0, p.accent)).child(text(label).font(type_::LABEL).color(p.ink));
    let at = (x.clamp(space::S4, (w - 250.0).max(space::S4)), y.clamp(space::S4, (h - 40.0).max(space::S4)));
    Some(hint.key("tear-hint").role("status").a11y_hidden().absolute(at.0, at.1).motion(motion::INSTANT).transition(Transition::scale(0.96)))
}

/// A tab's title in full, where it is and what it is doing, beside the row the pointer rests on.
fn hover_card(s: &State, dark: bool) -> Option<El> {
    const WIDTH: f32 = 300.0;
    let p = &s.sheet_palette(WIDTH, dark);
    let t = s.tab(s.bar.card?)?;
    let (place, state) = browser_core::hover::card_lines(&t.url, t.sleeping, t.muted);
    let anchor = format!("{}-{}", if t.kind == TabKind::Tile { "tile" } else { "tab" }, key_id(t.key));
    let card = col().key("hover-card").role("tooltip").max_w(WIDTH);
    let mut card = s
        .glass(Some("hover-card"), card, WIDTH, radius::float(), dark)
        .px(space::S5)
        .py(space::S4)
        .gap(space::S1)
        .anchored(anchor, Side::Right, Align::Start, space::BESIDE)
        .anchored_in("window")
        .transition(sheet_pop(s, Side::Right, Align::Start))
        .children(s.bar.shot.as_ref().map(|shot| {
            let (w, h) = shot.size();
            let width = crate::state::live::SHOT_WIDTH;
            let tall = (width * h as f32 / w.max(1) as f32).min(width * 0.7);
            el().key("hover-shot").size(width, tall).mb(space::S2).radius(radius::row()).border(1.0, p.line).pixels_fit(shot, rune::SurfaceFit::Fill)
        }))
        .child(text(t.title.clone()).font(type_::STRONG).color(p.ink).wrap())
        .children((place != t.title).then(|| text(place).font(type_::LABEL).color(p.ink_muted).truncate()));
    if !state.is_empty() {
        card = card.child(text(state).font(type_::LABEL).color(p.ink_faint));
    }
    Some(card)
}

/// The colour (a group's) and icon of a folder or group: a dot, a symbol, or one emoji typed.
fn style_picker(s: &State, dark: bool) -> Option<El> {
    const WIDTH: f32 = 240.0;
    let p = &s.sheet_palette(WIDTH, dark);
    let (subject, edit) = s.bar.style.as_ref()?;
    let subject = *subject;
    let icon = s.icon_of(subject)?;
    let panel = col().key("style-picker").role("dialog").label("Colour and icon");
    let mut panel = s
        .glass(Some("style-picker"), panel, WIDTH, radius::float(), dark)
        .padding(space::S5)
        .gap(space::S4)
        .directional_focus()
        .on_key_preview(crate::views::tab_in_card)
        .on_escape(|s: &mut State, _: &mut Tx| s.leave_card(Overlay::Style))
        .child(crate::views::outside(|s| s.leave_card(Overlay::Style)));
    let anchor = match subject {
        Subject::Group(id) => {
            let current = s.model.groups.iter().find(|g| g.id == id)?.color.clone();
            panel = panel.child(crate::spaces::colour_dots("group-colour", &current, false, (7, size::BUTTON, space::S1), p, dark, move |s, name| {
                s.set_group_colour(id, name)
            }));
            format!("group-{id}")
        }
        Subject::Folder(id) => format!("folder-{id}"),
        Subject::Tab(_) | Subject::Space(_) => return None,
    };
    for names in browser_core::icon::SYMBOLS.chunks(7) {
        let mut line = row().gap(space::S1);
        for &name in names {
            let chosen = icon == name;
            line = line.child(button(format!("symbol-{name}"), name, name, p).help("").fill(if chosen { p.press } else { Color::TRANSPARENT }).on_press(
                move |s: &mut State| {
                    s.set_icon_of(subject, if chosen { "" } else { name });
                },
            ));
        }
        panel = panel.child(line);
    }
    let field = text_input(edit, type_::BODY.lh(18.0))
        .key("emoji-field")
        .label("Emoji")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("Or type one emoji", p.ink_faint)
        .on_edit(move |s: &mut State| &mut s.bar.style.get_or_insert_with(|| (subject, rune::TextEdit::new(""))).1)
        .on_submit(move |s: &mut State, _: &mut Tx| {
            let typed = s.bar.style.as_ref().map(|(_, e)| e.text.clone()).unwrap_or_default();
            if s.set_icon_of(subject, &typed) {
                s.leave_card(Overlay::Style);
            } else {
                s.warn("Use one emoji or a symbol from the list");
            }
        });
    let emoji = row().h(size::BUTTON).px(space::S4).radius(radius::CONTROL).fill(p.hover).center_y().child(field);
    Some(panel.child(emoji).anchored(anchor, Side::Right, Align::Start, space::BESIDE).anchored_in("window").anchored_round().transition(sheet_pop(
        s,
        Side::Right,
        Align::Start,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_profile_has_its_letter_only_beside_others() {
        let s = fresh();
        assert!(told_apart(&s).is_none());
        s.core.disk.create_profile("Work", "9e0fb2a4-0000-4000-8000-000000000001", false).unwrap();
        assert!(told_apart(&s).is_some());
        for hue in (0..360).step_by(15) {
            let fill = space_colour(hue as f32, hue % 2 == 0);
            assert!(theme::contrast(design::packed(letter_ink(fill)), design::packed(fill)) >= 4.5, "{hue}");
        }
    }

    #[test]
    fn graphite_is_grey_and_reads_like_the_other_named_colours() {
        for (name, _) in browser_core::space_card::PROFILE_COLORS {
            assert!(crate::state::spaces::COLOURS.contains(&name), "{name}");
        }
        for dark in [false, true] {
            let named = |name| design::packed(space_colour(crate::state::colour_hue(name, "Work"), dark));
            let [r, g, b, _] = named("graphite").to_be_bytes();
            assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1, "{r} {g} {b}");
            let all = browser_core::space_card::PROFILE_COLORS.map(|(name, _)| named(name));
            assert!(all.iter().all(|&c| theme::contrast(c, named("graphite")) < 1.15));
            assert_eq!(std::collections::HashSet::from(all).len(), all.len());
        }
    }

    #[test]
    fn a_downloaded_update_offers_the_restart() {
        let view = |_: &State, _: &mut rune::Cx<State>| update_row("9.9.9", &design::palette(true));
        let mut rt = rune::Runtime::new(fresh(), view, (260.0, 60.0), rune::Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(rt.find("update-row").is_some());
        rt.click("update-restart");
        assert!(rt.state.toast.is_some(), "a build without an updater says so");
    }

    #[test]
    fn a_spaces_dot_is_the_accent_until_the_user_gives_it_a_colour() {
        let mut s = fresh();
        let p = design::palette(true);
        assert_eq!(space_ink(s.current(), &p, true), p.accent);
        let space = s.model.spaces[s.space()].space.clone();
        for (colour, shown) in [("teal", space_colour(182.0, true)), ("#ff8800", Color::srgb(0xff8800))] {
            s.core.disk.update_space(space.id, &space.name, colour, "").unwrap();
            s.model.reload_spaces(&s.core);
            s.sync();
            assert_eq!(space_ink(s.current(), &p, true), shown, "{colour}");
        }
    }
}

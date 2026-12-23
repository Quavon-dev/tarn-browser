//! The sidebar: Favorites tiles, the pinned tabs with their folders, the other tabs with their
//! groups, and the footer. Also what hangs off its rows: the icon picker, a tab's hover card.

use browser_core::icon::Icon;
use browser_core::sidebar_lines::{Item, Line};
use browser_core::tabs::TabKey;
use rune::{
    Align, Color, Cursor, Drag, El, Key, KeyEvent, Phase, ScrollSpec, Side, TextStyle, Transition, Tx, Vec2, col, el, oklch, row, spacer, text, text_input,
};
use store::TabKind;

use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::drag::{Held, INDENT, TILE_GAP, TabDrag, Target, Zone, tile_columns};
use crate::icons::glyph;
use crate::menus::pop;
use crate::state::sidebar::Subject;
use crate::state::{State, Tab, colour_hue};
use crate::views::{button, favicon, key_id, nav_buttons, space_colour, space_ink};

/// The window's layer the lifted tab is drawn in, above the sidebar's lists and their clips.
pub const DRAGGED: &str = "dragged-tab";

/// The sidebar's right edge: drag to resize. It follows the pointer without a spring.
pub fn resize_handle(s: &State) -> El {
    el().key("sidebar-resize")
        .role("separator")
        .label("Resize sidebar")
        .absolute(s.sidebar_width - size::RESIZE_HANDLE / 2.0, 0.0)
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
/// than ending in an ellipsis, quieter for the rows not shown, as Aside.
fn title(label: String, on: bool, p: &Palette) -> El {
    text(label).font(type_::BODY).color(if on { p.ink } else { p.ink_muted }).truncate_fade_width(2.5).grow(1.0).min_w(0.0)
}

/// A sidebar row: lifted onto a white pill when selected, a faint fill on hover otherwise.
fn sidebar_row(key: String, label: String, lead: El, body: El, on: bool, p: &Palette) -> El {
    let r = row()
        .key(key)
        .label(label)
        .focusable(true)
        .h(size::row())
        .px(space::S4)
        .gap(10.0)
        .radius(radius::TAB)
        .center_y()
        .child(el().size(size::FAVICON, size::FAVICON).center().child(lead))
        .child(body);
    if on { selected_pill(r, p) } else { r.hover_fill(p.hover).press_fill(p.press) }
}

/// The shown tab: a pill with its own hairline edge, as Aside draws it, lifted by a soft shadow
/// on light glass.
fn selected_pill(r: El, p: &Palette) -> El {
    if p.ink.r < 0.5 {
        r.fill(p.selected).shadow(1.0, 4.0, p.lift).border(1.0, oklch(0.89, 0.0, 0.0))
    } else {
        r.fill(p.selected).border(1.0, rune::oklcha(1.0, 0.0, 0.0, 0.08))
    }
}

/// New tabs grow in from their favicon's side; closed ones fade where they were while the rows
/// below close the gap.
fn row_enter() -> Transition {
    Transition::scale_anchor(0.97, Vec2::new(0.0, 0.5))
}

/// A small control at a row's end, seen while the pointer is on the row.
fn row_button(key: String, label: &'static str, icon: &'static str, p: &Palette) -> El {
    el().key(key).role("button").label(label).size(20.0, 20.0).radius(radius::CONTROL).center().group_opacity(0.0, 1.0).hover_fill(p.press).child(glyph(
        icon,
        12.0,
        p.ink_faint,
    ))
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

/// The press on a tab or tile: a click shows it, a second one on a pinned tab names it; a drag
/// carries it through the sidebar's lists or onto the page, and the rows it passes step aside.
fn drag_tab(key: TabKey, zone: Zone, index: usize, depth: usize) -> impl Fn(&mut State, &mut Drag, &mut Tx) + 'static {
    move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
        let at = d.window_point();
        match d.phase {
            Phase::Down => s.drag = Some(TabDrag::new(key, zone, index, depth, at, at[1] - d.start_y).with_box(at[0] - d.start_x, [d.w, d.h])),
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
                    return s.begin_rename(Subject::Tab(key));
                }
                s.select_key(key);
                tx.instant();
            }
        }
    }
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
                s.drag = Some(TabDrag::folder(id, index, depth, span, at, at[1] - d.start_y).with_box(at[0] - d.start_x, [d.w, d.h]));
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
                s.toggle_folder(id);
                if d.clicks == 2 {
                    s.begin_rename(Subject::Folder(id));
                }
            }
        }
    }
}

/// While a row is lifted: a copy of it (`lifted`) follows the pointer above everything in the
/// window, the others step aside on springs. The row itself stays in its list, unseen, and holds
/// the drag; let go, it slides from where the copy was to its new place.
fn drag_pose(s: &State, r: El, held: Held, zone: Zone, index: usize, p: &Palette, lifted: impl FnOnce() -> El) -> El {
    let Some(d) = s.drag.filter(|d| d.lifted) else { return r };
    if d.held != held {
        let r = if d.carries(zone, index) { r.opacity(0.0) } else { r };
        return if zone == Zone::Tiles { r } else { r.offset(0.0, d.shift(zone, index)) };
    }
    let (dx, dy) = d.lift_offset();
    let [x, y] = d.drawn_at();
    let copy = lifted().key("lifted").a11y_hidden().absolute(x, y).size(d.size[0], d.size[1]).fill(p.float).shadow(6.0, 18.0, p.shadow).motion(motion::INSTANT);
    r.offset(dx, dy).offset_motion(rune::Anim::INSTANT).opacity(0.0).motion(motion::INSTANT).portal(DRAGGED, copy)
}

/// What every tab's row and tile shares: its place while dragged, its menu and its hover card.
fn tab_events(r: El, key: TabKey, anchor: String) -> El {
    r.on_layout(move |s: &mut State, r: [f32; 4]| {
        // Drop zones that appear above the dragged row must not pull it from under the pointer.
        if let Some(d) = s.drag.as_mut().filter(|d| d.holds(key)) {
            d.top = r[1];
        }
    })
    .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| s.rest_on(key, inside))
    .on_middle_press(move |s: &mut State| s.close_tab(key))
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
    let ink = Palette { ink_muted: if t.sleeping && s.bar.dim_sleeping { p.ink_faint } else { p.ink_muted }, ..*p };
    let body = field.unwrap_or_else(|| title(t.title.clone(), on, &ink));
    let mut r = sidebar_row(id.clone(), t.title.clone(), lead, body, on, p).role("tab").hover_group().ml(depth as f32 * INDENT).transition(row_enter());
    if !on && beside(s, key) {
        r = r.fill(p.tile);
    }
    r = tab_events(r, key, id);
    if naming {
        return r;
    }
    r = r.on_drag(drag_tab(key, zone, index, depth));
    if t.unread && s.bar.unread_dots {
        r = r.child(el().key(format!("unread-{kid}")).label("Changed since you last looked").size(6.0, 6.0).radius(3.0).fill(p.accent).group_opacity(1.0, 0.0));
    }
    // A tab playing sound shows a speaker that mutes it, left of where the close button appears.
    if t.playing || t.muted {
        r = r.child(
            row_button(
                format!("mute-{kid}"),
                if t.muted { "Unmute tab" } else { "Mute tab" },
                if t.muted { "volume-x" } else { "volume-2" },
                &Palette { ink_faint: if t.muted { p.ink_faint } else { p.ink_muted }, ..*p },
            )
            .group_opacity(1.0, 1.0)
            .mr(22.0)
            .on_press(move |s: &mut State| s.toggle_mute(key)),
        );
    }
    let (label, icon) = if t.kind == TabKind::Ephemeral { ("Close tab", "close") } else { ("Put tab to sleep", "minus") };
    if t.kind == TabKind::Ephemeral || !t.sleeping {
        r = r.child(
            row_button(format!("close-{kid}"), label, icon, p)
                .pin(None, Some((size::row() - 20.0) / 2.0), Some(space::S3), None)
                .on_press(move |s: &mut State| s.close_tab(key)),
        );
    }
    drag_pose(s, r, Held::Tab(key), zone, index, p, || {
        sidebar_row("lifted".into(), t.title.clone(), favicon(t, size::FAVICON, p, dark), title(t.title.clone(), on, p), on, p)
    })
}

/// Tabs shown side by side share one row, a cell each; the cell's cross takes its tab out.
fn split_item(s: &State, keys: &[TabKey], zone: Zone, index: usize, depth: usize, p: &Palette, dark: bool) -> El {
    let on = s.model.active.is_some_and(|a| keys.contains(&a));
    let mut r = row().key(format!("split-{}", keys.first().map(|k| key_id(*k)).unwrap_or_default())).h(size::row()).ml(depth as f32 * INDENT);
    r = r.radius(radius::TAB).padding(space::S1).gap(space::S1).center_y().transition(row_enter());
    r = if on { selected_pill(r, p) } else { r.fill(p.tile) };
    for t in keys.iter().filter_map(|k| s.tab(*k)) {
        let key = t.key;
        let kid = key_id(key);
        let shown = s.model.active == Some(key);
        let id = format!("tab-{kid}");
        let cell = row()
            .key(id.clone())
            .role("tab")
            .label(t.title.clone())
            .focusable(true)
            .hover_group()
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .h_full()
            .px(space::S3)
            .gap(space::S3)
            .radius(radius::ROW)
            .center_y()
            .hover_fill(p.hover)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.select_key(key);
                tx.instant();
            })
            .child(favicon(t, size::FAVICON, p, dark))
            .child(title(t.title.clone(), shown, p))
            .child(
                row_button(format!("unsplit-{kid}"), "Remove from Split View", "close", p)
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
        Some(d) if d.carries(zone, index) => r.opacity(0.0).offset(0.0, d.shift(zone, index)),
        Some(d) => r.offset(0.0, d.shift(zone, index)),
        None => r,
    }
}

/// The icon of a folder or group: the user's own, else the folder glyph or a dot of its colour.
fn mark(s: &State, subject: Subject, open: bool, ink: Color) -> El {
    let icon = s.icon_of(subject).unwrap_or_default();
    match (browser_core::icon::parse(&icon), subject) {
        (Some(Icon::Symbol(name)), _) => glyph(name, 14.0, ink),
        (Some(Icon::Emoji(emoji)), _) => text(emoji.to_owned()).font(TextStyle::new(13.0, 400.0)),
        (None, Subject::Group(_)) => el().size(10.0, 10.0).radius(5.0).fill(ink),
        (None, _) => glyph(if open { "folder-open" } else { "folder" }, 15.0, ink),
    }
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
            (format!("group-{id}"), g.name.clone(), count, space_colour(colour_hue(&g.color, &g.name), dark))
        }
        Subject::Tab(_) => return el(),
    };
    let entered = s.drag.is_some_and(|d| d.enters(zone, index));
    let field = name_field(s, subject, p);
    let naming = field.is_some();
    let body = field.unwrap_or_else(|| text(name.clone()).font(type_::HEADER).color(p.ink_muted).truncate_fade_width(2.5).shrink().min_w(0.0));
    let mut r = sidebar_row(id.clone(), format!("{name}, {count} tabs"), mark(s, subject, line.open, ink), body, false, p)
        .role("button")
        .hover_group()
        .ml(line.depth as f32 * INDENT)
        .transition(row_enter());
    if entered {
        r = r.fill(p.accent.alpha(0.14)).border(1.0, p.accent);
    }
    let anchor = id.clone();
    r = r.on_secondary_press(move |s: &mut State, _, tx: &mut Tx| match subject {
        Subject::Folder(id) => crate::tab_menus::folder(s, id, anchor.clone(), tx),
        Subject::Group(id) => crate::tab_menus::group(s, id, anchor.clone(), tx),
        Subject::Tab(_) => {}
    });
    if !naming {
        if !line.open && count > 0 {
            r = r.child(text(count.to_string()).font(type_::LABEL).color(p.ink_faint));
        }
        let turn = if line.open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
        r = r.child(spacer()).child(
            el().size(16.0, 16.0).center().group_opacity(if line.open { 0.0 } else { 0.6 }, 1.0).child(glyph("chevron-right", 12.0, p.ink_faint).rotate(turn)),
        );
        r = match subject {
            Subject::Folder(id) => r.on_drag(drag_folder(id, index, line.depth)).on_layout(move |s: &mut State, r: [f32; 4]| {
                if let Some(d) = s.drag.as_mut().filter(|d| d.held == Held::Folder(id)) {
                    d.top = r[1];
                }
            }),
            Subject::Group(id) => r.on_double_press(move |s: &mut State| s.begin_rename(subject)).on_press(move |s: &mut State| s.toggle_group(id)),
            Subject::Tab(_) => r,
        };
    }
    let Subject::Folder(id) = subject else { return stepped_aside(s, r, zone, index) };
    drag_pose(s, r, Held::Folder(id), zone, index, p, || {
        let words = text(name.clone()).font(type_::HEADER).color(p.ink).truncate_fade_width(2.5).shrink().min_w(0.0);
        sidebar_row("lifted".into(), name.clone(), mark(s, subject, false, ink), words, false, p)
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

/// A Favorite: its icon on a tile at the top of the sidebar, in every space of the profile.
fn tile_item(s: &State, t: &Tab, index: usize, p: &Palette, dark: bool) -> El {
    let key = t.key;
    let id = format!("tile-{}", key_id(key));
    let tile = el()
        .key(id.clone())
        .role("button")
        .label(t.title.clone())
        .focusable(true)
        .grow(1.0)
        .flex_basis(0.0)
        .h(size::TILE)
        .radius(radius::TAB)
        .center()
        .transition(Transition::scale(0.9))
        .on_drag(drag_tab(key, Zone::Tiles, index, 0))
        .child(favicon(t, 18.0, p, dark));
    let tile = tab_events(tile, key, id);
    let tile = if s.model.active == Some(key) { selected_pill(tile, p) } else { tile.fill(p.tile).hover_fill(p.press) };
    drag_pose(s, tile, Held::Tab(key), Zone::Tiles, index, p, || el().radius(radius::TAB).center().child(favicon(t, 18.0, p, dark)))
}

/// Where a dragged tab can go that holds nothing yet: shown only while one is lifted.
fn drop_zone(key: &str, label: &str, h: f32, aimed: bool, p: &Palette) -> El {
    row()
        .key(key.to_owned())
        .h(h)
        .px(space::S4)
        .radius(radius::TAB)
        .center()
        .border(1.0, if aimed { p.accent } else { p.line })
        .fill(if aimed { p.accent.alpha(0.1) } else { Color::TRANSPARENT })
        .transition(Transition::opacity())
        .child(text(label.to_owned()).font(type_::LABEL).color(if aimed { p.accent } else { p.ink_faint }))
}

fn zone_rect(zone: Zone) -> impl Fn(&mut State, [f32; 4]) + 'static {
    move |s: &mut State, r: [f32; 4]| match s.zones.iter_mut().find(|(z, _)| *z == zone) {
        Some(slot) => slot.1 = r,
        None => s.zones.push((zone, r)),
    }
}

/// Favorites in rows of equal tiles, with a gap where a lifted tab would become one.
fn tiles(s: &State, p: &Palette, dark: bool) -> Option<El> {
    let lifted = s.drag.filter(|d| d.lifted);
    let shown = &s.current().tiles;
    let area = col().key("tiles").mx(space::S4).gap(TILE_GAP).on_layout(zone_rect(Zone::Tiles));
    if shown.is_empty() {
        return lifted.map(|d| area.child(drop_zone("tiles-drop", "Drop to add to Favorites", size::TILE, d.aims_at(Zone::Tiles), p)));
    }
    let mut cells: Vec<El> = shown.iter().enumerate().map(|(i, t)| tile_item(s, t, i, p, dark)).collect();
    if let Some(Target::Tile(at)) = lifted.and_then(|d| d.target) {
        let ix = at.before.and_then(|k| shown.iter().position(|t| t.key == k)).unwrap_or(cells.len());
        let gap = el().key("tile-drop").grow(1.0).flex_basis(0.0).h(size::TILE).radius(radius::TAB).border(1.0, p.accent).fill(p.accent.alpha(0.1));
        cells.insert(ix, gap.transition(Transition::scale(0.9)));
    }
    let columns = tile_columns(s.sidebar_width - 2.0 * space::S4, cells.len());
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
        .focusable(true)
        .px(space::S2)
        .h(18.0)
        .radius(radius::CONTROL)
        .center()
        .hover_fill(p.hover)
        .child(text(word).font(type_::LABEL).color(p.ink_faint))
}

pub fn sidebar(s: &State, p: &Palette, dark: bool, lead: f32) -> El {
    let sp = s.current();
    let lifted = s.drag.filter(|d| d.lifted);
    let peeking = s.bar.peek.open;
    let header = row().key("sidebar-header").h(size::HEADER).pl(lead.max(space::S4)).pr(space::S4).center_y().gap(space::S1).window_drag();
    let toggle = button("hide-sidebar", "sidebar", if peeking { "Keep sidebar open" } else { "Hide sidebar" }, p);
    let header = header.child(toggle.on_press(|s: &mut State| s.sidebar = !s.sidebar)).child(spacer());
    let mut side = col().key("sidebar").w(s.sidebar_width).h_full().min_h(0.0).child(nav_buttons(s, header, p));
    if crate::views::toolbar_in_sidebar(s) {
        side = side.child(crate::views::toolbar(s, p, dark, 0.0));
    }
    if let Some(tiles) = tiles(s, p, dark) {
        side = side.child(tiles);
    }

    let name = if sp.private { format!("{} · Private", sp.name) } else { sp.name.clone() };
    let heading = row()
        .key("space-heading")
        .hover_group()
        .pl(space::S4 + 7.0)
        .pr(space::S4 + space::S3)
        .pt(space::S5)
        .pb(space::S2)
        .center_y()
        .on_secondary_press(|s: &mut State, _, tx: &mut Tx| crate::tab_menus::list(s, "list-menu", tx))
        .child(text(name).font(type_::LABEL).color(p.ink_faint).truncate().shrink().min_w(0.0))
        .child(spacer())
        .child(
            row_button("list-menu".into(), "Folders, groups and tidying", "ellipsis", p)
                .focusable(true)
                .on_press(|s: &mut State, tx: &mut Tx| crate::tab_menus::list(s, "list-menu", tx)),
        );

    // Pinned: kept when closed (they sleep instead), above a divider.
    let mut body = col().key(format!("lists-{}", s.space())).px(space::S4).gap(size::row_gap());
    let mut pinned = list(s, "pinned", Zone::Pinned, &s.bar.pinned, p, dark);
    if s.bar.pinned.is_empty()
        && let Some(d) = lifted
    {
        pinned = pinned.child(drop_zone("pinned-drop", "Drop to pin", size::row(), d.aims_at(Zone::Pinned), p));
    }
    body = body.child(pinned);
    if !s.bar.pinned.is_empty() || !s.bar.tabs.is_empty() || lifted.is_some() {
        let mut divider = row().key("divider").h(20.0).px(space::S3).gap(space::S2).center_y().child(el().h(1.0).grow(1.0).fill(p.line));
        if s.cleanable() {
            divider = divider.child(divider_button("tidy-tabs", "Sort the tabs into groups", "Tidy", p).on_press(|s: &mut State| s.clean_up()));
        }
        if !sp.tabs.is_empty() {
            divider = divider.child(divider_button("clear-tabs", "Close all unpinned tabs", "Clear", p).on_press(|s: &mut State| s.clear_tabs()));
        }
        body = body.child(divider);
    }

    // New Tab above the tabs, where the eye looks for it whatever the list's length.
    let new_tab = sidebar_row("new-tab".into(), "New Tab".into(), glyph("plus", 14.0, p.ink_faint), title("New Tab".into(), false, p), false, p);
    body = body.child(new_tab.role("button").on_press(|s: &mut State| s.new_tab_key()));
    body = body.child(list(s, "tabs", Zone::Tabs, &s.bar.tabs, p, dark));
    let body = body.pb(space::S4).offset(s.tools.swipe.shift, 0.0).offset_motion(motion::PANEL);
    side.child(heading)
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).on_wheel(|s: &mut State, w, tx: &mut Tx| s.sidebar_wheel(&w, tx)).child(body))
        .children(crate::media::card(s, p, dark))
        .child(footer(s, p, dark))
}

/// Downloads on the left, the spaces in the middle, the profile menu on the right.
fn footer(s: &State, p: &Palette, dark: bool) -> El {
    let mut dots = row().gap(space::S1).center_y();
    for (i, sp) in s.spaces.iter().enumerate() {
        if !s.model.space_shown(i) {
            continue;
        }
        let on = i == s.space();
        let c = space_ink(sp, dark);
        let mark = if sp.private {
            let burner = s.model.burner == Some(s.model.spaces[i].space.id);
            glyph(if burner { "flame" } else { "eye-off" }, 12.0, if on { p.ink } else { p.ink_faint })
        } else if let Some(icon) = crate::state::spaces::ICONS.iter().find(|icon| **icon == s.model.spaces[i].space.icon) {
            glyph(icon, 14.0, if on { c } else { p.ink_faint })
        } else if on {
            el().size(8.0, 8.0).radius(4.0).fill(c)
        } else {
            el().size(8.0, 8.0).radius(4.0).border(1.5, p.ink_faint)
        };
        dots = dots.child(
            el().key(format!("space-dot-{i}"))
                .role("button")
                .label(if on { format!("{} spaces", sp.name) } else { format!("Switch to {}", sp.name) })
                .focusable(true)
                .size(22.0, 22.0)
                .radius(radius::CONTROL)
                .center()
                .hover_fill(p.hover)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if s.space() == i {
                        crate::menus::spaces(s, tx);
                    } else {
                        s.switch_space(i);
                        tx.instant();
                    }
                })
                .child(mark),
        );
    }
    let profile = s.model.profile().and_then(|(private, id)| s.core.store(private).profile(id).ok()).map(|p| p.name).unwrap_or_else(|| "Personal".into());
    let initial = profile.chars().next().unwrap_or('P').to_string();
    let avatar = el()
        .key("profile-button")
        .role("button")
        .label("Profile and settings")
        .focusable(true)
        .size(size::BUTTON, size::BUTTON)
        .radius(radius::CONTROL)
        .center()
        .hover_fill(p.hover)
        .on_press(|s: &mut State, tx: &mut Tx| crate::menus::profile(s, tx))
        .child(el().size(20.0, 20.0).radius(10.0).fill(p.accent).center().child(text(initial).font(rune::TextStyle::new(11.0, 600.0)).color(p.card)));
    let saving = s.transfers().any(|t| !t.paused);
    let mut downloads =
        button("downloads-button", "circle-arrow-down", "Downloads", p).on_press(|s: &mut State, tx: &mut Tx| crate::menus::more::downloads(s, tx));
    if let Some(share) = s.saved_share() {
        // How much is saved, under the button's icon.
        let done = el().key("saved-share").grow(share.max(0.05)).h(2.0).radius(1.0).fill(p.accent).motion(motion::PANEL);
        downloads = downloads.child(row().absolute(6.0, 23.0).w(16.0).h(2.0).radius(1.0).fill(p.press).child(done).child(el().grow(1.0 - share)));
    } else if saving {
        downloads = downloads.child(el().absolute(19.0, 5.0).size(6.0, 6.0).radius(3.0).fill(p.accent));
    }
    row().key("footer").h(size::FOOTER).px(space::S4).center_y().child(downloads).child(spacer()).child(dots).child(spacer()).child(avatar)
}

/// The hidden sidebar: a strip at the window's edge slides it in over the page while the pointer
/// rests there, and it goes once the pointer has left it.
pub fn peek(s: &State, p: &Palette, dark: bool, lead: f32, glass: bool) -> El {
    if !s.bar.peek.open {
        return el()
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
    }
    let card = el()
        .key("peek")
        .absolute(space::S2, space::S2)
        .w(s.sidebar_width)
        .pin(Some(space::S2), Some(space::S2), None, Some(space::S2))
        .radius(radius::FLOAT)
        .clip_rounded(radius::FLOAT)
        .border(1.0, p.line)
        .shadow(12.0, 40.0, p.shadow)
        .transition(Transition::offset(-24.0, 0.0).combined(Transition::opacity()).springs(rune::SpringPair::new(motion::PANEL, motion::EXIT)))
        .on_hover_change(|s: &mut State, inside: bool, _: &mut Tx| s.bar.peek.card(inside, std::time::Instant::now()));
    s.grounded(card, p, dark, glass).child(sidebar(s, p, dark, lead))
}

/// What hangs off the sidebar's rows, drawn above the page.
pub fn floats(s: &State, p: &Palette, dark: bool) -> Vec<El> {
    style_picker(s, p, dark).into_iter().chain(hover_card(s, p)).chain(tear_hint(s, p)).collect()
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
fn hover_card(s: &State, p: &Palette) -> Option<El> {
    let t = s.tab(s.bar.card?)?;
    let (place, state) = browser_core::hover::card_lines(&t.url, t.sleeping, t.muted);
    let anchor = format!("{}-{}", if t.kind == TabKind::Tile { "tile" } else { "tab" }, key_id(t.key));
    let mut card = col()
        .key("hover-card")
        .role("tooltip")
        .max_w(300.0)
        .px(space::S5)
        .py(space::S4)
        .gap(space::S1)
        .radius(radius::FLOAT)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(8.0, 24.0, p.shadow)
        .anchored(anchor, Side::Right, Align::Start, space::S4)
        .transition(pop(Side::Right, Align::Start))
        .children(s.bar.shot.as_ref().map(|shot| {
            let (w, h) = shot.size();
            let width = crate::state::live::SHOT_WIDTH;
            let tall = (width * h as f32 / w.max(1) as f32).min(width * 0.7);
            el().key("hover-shot").size(width, tall).mb(space::S2).radius(radius::CONTROL).border(1.0, p.line).pixels_fit(shot, rune::SurfaceFit::Fill)
        }))
        .child(text(t.title.clone()).font(type_::STRONG).color(p.ink).wrap())
        .child(text(place).font(type_::LABEL).color(p.ink_muted).truncate());
    if !state.is_empty() {
        card = card.child(text(state).font(type_::LABEL).color(p.ink_faint));
    }
    Some(card)
}

/// The colour (a group's) and icon of a folder or group: a dot, a symbol, or one emoji typed.
fn style_picker(s: &State, p: &Palette, dark: bool) -> Option<El> {
    let (subject, edit) = s.bar.style.as_ref()?;
    let subject = *subject;
    let icon = s.icon_of(subject)?;
    let mut panel = col()
        .key("style-picker")
        .role("dialog")
        .label("Colour and icon")
        .padding(space::S5)
        .gap(space::S4)
        .radius(radius::FLOAT)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(10.0, 32.0, p.shadow)
        .on_escape(|s: &mut State, _: &mut Tx| s.bar.style = None)
        .child(crate::views::outside(|s| s.bar.style = None));
    let anchor = match subject {
        Subject::Group(id) => {
            let current = s.model.groups.iter().find(|g| g.id == id)?.color.clone();
            let mut colours = row().gap(space::S2);
            for &name in crate::state::spaces::COLOURS {
                let dot = el().size(14.0, 14.0).radius(7.0).fill(space_colour(colour_hue(name, name), dark));
                colours = colours.child(
                    el().key(format!("group-colour-{name}"))
                        .role("button")
                        .label(name)
                        .focusable(true)
                        .size(24.0, 24.0)
                        .radius(12.0)
                        .center()
                        .hover_fill(p.hover)
                        .border(1.5, if current == name { p.ink_muted } else { Color::TRANSPARENT })
                        .on_press(move |s: &mut State| s.set_group_colour(id, name))
                        .child(dot),
                );
            }
            panel = panel.child(colours);
            format!("group-{id}")
        }
        Subject::Folder(id) => format!("folder-{id}"),
        Subject::Tab(_) => return None,
    };
    for names in browser_core::icon::SYMBOLS.chunks(7) {
        let mut line = row().gap(space::S1);
        for &name in names {
            let chosen = icon == name;
            line = line.child(button(format!("symbol-{name}"), name, name, p).fill(if chosen { p.press } else { Color::TRANSPARENT }).on_press(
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
        .placeholder("Or type one emoji", p.ink_faint)
        .on_edit(move |s: &mut State| &mut s.bar.style.get_or_insert_with(|| (subject, rune::TextEdit::new(""))).1)
        .on_submit(move |s: &mut State, _: &mut Tx| {
            let typed = s.bar.style.as_ref().map(|(_, e)| e.text.clone()).unwrap_or_default();
            if s.set_icon_of(subject, &typed) {
                s.bar.style = None;
            } else {
                s.show_toast("Use one emoji or a symbol from the list");
            }
        });
    let emoji = row().h(size::BUTTON).px(space::S4).radius(radius::CONTROL).fill(p.hover).center_y().child(field);
    Some(panel.child(emoji).anchored(anchor, Side::Right, Align::Start, space::S4).anchored_round().transition(pop(Side::Right, Align::Start)))
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A shelf of the library, in the card in place of the page: its shelves and a search field on
//! top, one list below. Esc, the cross and picking any tab put the page back.

use browser_core::tabs::TabKey;
use rune::{Color, El, GrowthSpec, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, row, text, text_input};

use super::editor::{self, Kind};
use super::{Row, Shelf, Transfer, browsers, downloads, easel, entries, frame, hands, history, map, marks, notebook, snippets, wall};
use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::menus::{more, shared::opens_here};
use crate::settings::setting_row;
use crate::state::State;
use crate::tip::Tip;

pub const WIDTH: f32 = 760.0;
pub const ROW: f32 = 52.0;
pub const TILE: f32 = 32.0;
/// Where the line between two rows begins.
const WORDS: f32 = 55.0;
pub const NAME: TextStyle = TextStyle::new(13.5, 500.0);

/// A quiet square button of a row; `on` keeps it in sight without the pointer.
pub fn tool(key: String, icon: &'static str, label: &'static str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .tip(label, None)
        .focusable(true)
        .size(24.0, 24.0)
        .radius(radius::CONTROL)
        .center()
        .hover_fill(p.press)
        .on_press(act)
        .child(glyph(icon, 14.0, p.ink_faint))
}

/// `tool` as large as the rows of a page have it.
pub fn row_tool(key: String, icon: &'static str, label: &'static str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    tool(key, icon, label, p, act).size(28.0, 28.0).radius(14.0)
}

pub fn pill(key: impl Into<String>, label: &str, on: bool, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(size::BUTTON)
        .px(space::S5)
        .radius(radius::CONTROL)
        .center_y()
        .fill(if on { p.press } else { Color::TRANSPARENT })
        .hover_fill(if on { p.press } else { p.hover })
        .on_press(act)
        .child(text(label.to_owned()).font(type_::BODY).color(if on { p.ink } else { p.ink_muted }))
}

/// The field a page is searched with; ↑ and ↓ pick a row, Return opens it.
pub(super) fn search(s: &State, shelf: Shelf, p: &Palette) -> El {
    let field = text_input(&s.library.query, type_::BODY.lh(18.0))
        .key("shelf-search")
        .label("Search")
        .single_line()
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder(format!("Search {}", if shelf == Shelf::Memory { "tabs".into() } else { shelf.label().to_lowercase() }), p.ink_muted)
        .on_edit(|s: &mut State| &mut s.library.query)
        .on_input_change(|s: &mut State, _| {
            s.library.picked = None;
            if !s.library.query.text.trim().is_empty() {
                s.library.day = None;
            }
            s.refresh_library();
        })
        .on_input_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            match ev.key {
                Key::Down | Key::Up => {
                    s.step_row(ev.key == Key::Down);
                    if let Some(i) = s.library.picked {
                        tx.scroll_into_view(row_key(s, i));
                    }
                }
                _ => return false,
            }
            true
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            if let Some(i) = s.library.picked {
                s.open_row(i);
            }
            tx.instant();
        });
    frame::search(s, field, p)
}

impl State {
    /// Whether the shown shelf has nothing at all, rather than nothing a search finds.
    pub fn shelf_is_bare(&self) -> bool {
        matches!(&self.library.rows[..], [Row::Note(_)]) && self.library.query.text.trim().is_empty() && self.library.day.is_none()
    }
}

/// The buttons beside a page's title.
pub(super) fn acts(s: &State, shelf: Shelf, p: &Palette) -> Vec<El> {
    let (private, bare) = (s.model.private(), s.shelf_is_bare());
    let make = |label: &'static str| {
        (!private).then(|| {
            frame::main_button(s, "new-entry", Some("plus"), label, move |s, tx| {
                s.new_entry(shelf);
                tx.instant();
            })
        })
    };
    let mut acts: Vec<El> = Vec::new();
    match shelf {
        Shelf::Bookmarks => {
            acts.push(frame::button(s, "new-mark-folder", Some("folder-plus"), "New Folder", p, |s, _| s.new_mark_folder()));
            acts.extend((!private).then(|| frame::round_button(s, "marks-more", "ellipsis", "Import or export", p, more::bookmark_files)));
        }
        Shelf::History | Shelf::Downloads | Shelf::Memory if bare => {}
        Shelf::History => acts.push(frame::button(s, "clear-visits", Some("trash"), "Clear…", p, |s, tx| more::clear_history(s, "clear-visits", tx))),
        Shelf::Downloads => acts.push(frame::button(s, "clear-downloads", None, "Clear List", p, |s, _| s.clear_downloads())),
        Shelf::Notes => {
            if !private && !bare {
                let sort = browser_core::notes::Sort::load(&s.core.disk).name();
                acts.push(frame::button(s, "sort-notes", None, sort, p, |s, _| s.flip_note_sort()).label(format!("Sorted by {sort}")));
                acts.push(frame::button(s, "export-notes", None, "Export…", p, |s, tx| s.export_notes(tx)));
            }
            acts.extend(make("New Note"));
        }
        Shelf::Snippets => acts.extend(make("New Snippet")),
        Shelf::Easels => acts.extend(make("New Easel")),
        Shelf::Snapshots => acts.extend(make("Save This Space")),
        Shelf::Memory => acts.push(frame::button(s, "sleep-idle", Some("moon"), "Sleep Other Tabs", p, |s, tx| {
            let shown = s.model.active;
            s.sleep(s.pages.keys().copied().filter(|k| Some(*k) != shown && s.model.tab(*k).is_some()).collect());
            tx.instant();
        })),
        Shelf::Import => {}
    }
    acts
}

/// The way back from an open bookmark folder, and its name.
fn open_folder(s: &State, p: &Palette) -> Option<(El, String)> {
    let marks = s.bookmarks();
    let folder = s.library.folder.and_then(|id| marks.iter().find(|b| b.id == id)).filter(|_| s.library.shelf == Some(Shelf::Bookmarks))?;
    let up = folder.parent_id;
    let above = up.and_then(|up| marks.iter().find(|b| b.id == up)).map_or_else(|| Shelf::Bookmarks.label().to_owned(), |b| b.title.clone());
    let back = frame::back("folder-up", above, "Back to the folder above", p, move |s, tx| {
        s.open_folder(up);
        tx.instant();
    });
    Some((back, folder.title.clone()))
}

/// The line under a page's title.
fn sub(s: &State, shelf: Shelf) -> Option<String> {
    match shelf {
        Shelf::Downloads => Some(downloads::summary(s)),
        Shelf::History => Some("Nothing visited yet".into()),
        Shelf::Bookmarks => Some(browser_core::bookmarks::summary(&s.bookmarks(), s.library.folder)),
        Shelf::Notes if s.shelf_is_bare() && !s.model.private() => Some("Kept in this profile on this device".into()),
        Shelf::Snippets if !s.model.private() => browser_core::snippets::NOTE.split_inclusive(". ").next().map(|says| says.trim_end().to_owned()),
        _ => shelf.intro(s.model.private()).map(str::to_owned),
    }
}

/// Whether names of snippets are expanded in the address field, under the snippets.
fn expansion(s: &State, p: &Palette) -> El {
    let row = setting_row(snippets::EXPAND, browser_core::snippets::EXPAND_NOTE, snippets::expand_switch(s, p), p);
    s.sheet_of_page(col().w_full().px(space::S6), 20.0).mt(space::S5).child(row)
}

pub fn row_key(s: &State, i: usize) -> String {
    let Some(item) = s.library.rows.get(i) else { return format!("gone-{i}") };
    match item {
        Row::Heading(day) => format!("day-{day}"),
        Row::Folder { id, .. } => format!("mark-{id}"),
        Row::Page { mark, .. } => format!("mark-{mark}"),
        Row::Day { start, .. } => format!("day-{start}"),
        Row::Part(start, words) => format!("day-{start}-{words}"),
        Row::Visit { url, .. } => format!("visit-{url}"),
        Row::Transfer(serial) => format!("transfer-{serial}"),
        Row::Download { row, .. } => format!("download-{}", row.id),
        Row::Shot(shot, _) => format!("shot-{}", shot.name),
        Row::Source(ix) => format!("source-{ix}"),
        Row::Entry { id, .. } => format!("entry-{id}"),
        Row::Tab { key, .. } => format!("cost-{}", crate::views::key_id(*key)),
        Row::Note(_) => "note".into(),
    }
}

/// The site's stored icon, else the sign for what the row is.
pub fn mark_icon(s: &State, url: &str, fallback: &'static str, p: &Palette) -> El {
    let host = browser_core::command::host_of(url).unwrap_or_default();
    let icon = s.model.profile().and_then(|pr| s.icons.get(&(pr, host.trim_start_matches("www.").to_owned())).or_else(|| s.icons.get(&(pr, host.clone()))));
    match icon {
        Some(px) => el().size(size::FAVICON, size::FAVICON).radius(3.0).pixels_fit(px, rune::SurfaceFit::Fit),
        None => el().size(size::FAVICON, size::FAVICON).center().child(glyph(fallback, 14.0, p.ink_faint)),
    }
}

/// A row's sign on a quiet tile.
pub fn glyph_tile(icon: &'static str, side: f32, p: &Palette) -> El {
    el().size(side, side).radius(side * 0.3).fill(p.hover).center().child(glyph(icon, side / 2.0, p.ink_muted))
}

/// A site as a tile: its stored icon, else its letter on a colour of its own.
pub fn site_tile(s: &State, url: &str, fallback: &'static str, side: f32, p: &Palette) -> El {
    let host = browser_core::command::host_of(url).unwrap_or_default();
    let tile = el().size(side, side).radius(side * 0.3).center();
    if let Some(px) = s.host_icon(&host) {
        let inner = (side * 0.62).round();
        return tile.fill(Color::WHITE).border(0.5, p.line).child(el().size(inner, inner).radius(3.0).pixels_fit(px, rune::SurfaceFit::Fit));
    }
    match browser_core::pages::letter_tile(&host) {
        Some((letter, fill)) => {
            let letter = text(letter.to_string()).font(TextStyle::new(side * 0.44, 700.0)).color(Color::WHITE);
            tile.fill(Color::srgba(fill << 8 | 0xff)).child(letter)
        }
        None => glyph_tile(fallback, side, p),
    }
}

/// A row of a page's list: a tile, a title over a quiet line, and buttons shown under the pointer
/// and with the keyboard in the row.
pub fn line(key: String, lead: El, title: String, (detail, ink): (String, Color), on: bool, p: &Palette, tools: Vec<El>) -> El {
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text(title.clone()).font(NAME.lh(18.0)).color(p.ink).truncate())
        .children((!detail.is_empty()).then(|| text(detail).font(type_::NOTE.lh(16.0)).color(ink).truncate()));
    let r = row()
        .key(format!("{key}-row"))
        .role("listitem")
        .label(title)
        .focusable(true)
        .hover_group()
        .w_full()
        .h(ROW)
        .pl(10.0)
        .pr(space::S5)
        .gap(13.0)
        .radius(15.0)
        .center_y()
        .fill(if on { p.press } else { Color::TRANSPARENT })
        .hover_fill(p.hover)
        .child(lead)
        .child(words);
    if tools.is_empty() { r } else { r.child(row().center_y().gap(space::S1).group_opacity(0.0, 1.0).children(tools)) }
}

/// Words at the end of a row that make room for its buttons under the pointer and with the keyboard
/// in the row.
pub fn unless_used(words: String, tools: Vec<El>, p: &Palette) -> El {
    let words = text(words).font(type_::NOTE).color(p.ink_muted);
    let words = row().pin(None, Some(0.0), Some(0.0), Some(0.0)).center_y().group_opacity(1.0, 0.0).child(words);
    row().h(28.0).min_w(112.0).center_y().justify_end().gap(space::S1).child(words).children(tools.into_iter().map(|t| t.group_opacity(0.0, 1.0)))
}

/// The rows `range` of the page in one pane, only those in sight built.
pub fn listed(s: &State, key: impl Into<String>, range: std::ops::Range<usize>, p: &Palette) -> El {
    let (from, ink) = (range.start, *p);
    let rows = col().key(key.into()).w_full().growth(GrowthSpec::default()).virtual_rows(
        range.len(),
        ROW,
        move |s: &State, i| row_key(s, from + i).into(),
        // The list gives what it draws the row's own key, which would take the one a menu hangs from.
        move |s: &State, i| {
            let at = from + i;
            let line = (i > 0).then(|| el().pin(Some(WORDS), Some(0.0), Some(space::S5), None).h(0.5).fill(ink.line));
            col().w_full().children(line).child(draw_row(s, at, &ink))
        },
    );
    s.sheet_of_page(col().w_full().padding(frame::PAD).child(rows), 20.0)
}

pub fn draw_row(s: &State, i: usize, p: &Palette) -> El {
    let Some(item) = s.library.rows.get(i) else { return el() };
    let on = s.library.picked == Some(i);
    let key = row_key(s, i);
    let open = {
        let key = key.clone();
        move |s: &mut State, tx: &mut Tx| {
            // Rows above may have come or gone since this one was drawn.
            if let Some(i) = (0..s.library.rows.len()).find(|i| row_key(s, *i) == key) {
                s.open_row(i);
            }
            tx.instant();
        }
    };
    match item {
        Row::Heading(_) | Row::Day { .. } | Row::Note(_) => el(),
        Row::Part(_, words) => history::part(s, words, p),
        Row::Visit { .. } => history::visit(s, key, item, on, p, open),
        Row::Folder { id, .. } | Row::Page { mark: id, .. } | Row::Entry { id, .. } if s.library.renaming.as_ref().is_some_and(|(r, _)| r == id) => {
            rename_field(s, p)
        }
        Row::Folder { .. } => marks::card(s, i, on, p),
        Row::Page { url, title, detail, mark: id } => {
            let id = *id;
            let more_at = format!("{key}-row");
            let body = |tools| line(key.clone(), site_tile(s, url, "bookmark", TILE, p), title.clone(), (detail.clone(), p.ink_muted), on, p, tools);
            let options = row_tool(format!("{key}-more"), "ellipsis", "Bookmark options", p, move |s, tx| more::bookmark(s, id, more_at.clone(), tx));
            marks::drag_pose(s, body(vec![options]), id, i, p, || body(vec![]))
        }
        Row::Entry { id, title, detail, icon } => {
            let (id, anchor) = (*id, format!("{key}-row"));
            let more_at = anchor.clone();
            let tools = vec![row_tool(format!("{key}-more"), "ellipsis", "Options", p, move |s, tx| entries::menu(s, id, more_at.clone(), tx))];
            let r = line(key, glyph_tile(icon, TILE, p), title.clone(), (detail.clone(), p.ink_muted), on, p, tools).on_press(open);
            opens_here(s, r, &anchor, move |s, at, tx| entries::menu(s, id, at, tx))
        }
        Row::Transfer(serial) => s.transfers().find(|t| t.serial == *serial).map_or_else(el, |t| downloads::running(s, t, p)),
        Row::Download { .. } => downloads::saved(s, item, on, p).on_press(open),
        Row::Shot(shot, when) => line(key, downloads::file_tile(&shot.name), shot.name.clone(), (when.clone(), p.ink_muted), on, p, vec![]).on_press(open),
        Row::Tab { .. } | Row::Source(_) => el(),
    }
}

/// The page's rows from `from` on, those under each heading in a pane of their own.
pub fn sections(s: &State, from: usize, p: &Palette) -> Vec<El> {
    let rows = &s.library.rows;
    let mut out = Vec::new();
    let mut at = from;
    while at < rows.len() {
        let mut key = "shelf-rows".to_owned();
        if let Row::Heading(words) = rows[at] {
            out.push(frame::label(words, None, p));
            key = format!("shelf-rows-{words}");
            at += 1;
        }
        let end = (at..rows.len()).find(|i| matches!(rows[*i], Row::Heading(_))).unwrap_or(rows.len());
        out.push(listed(s, key, at..end, p));
        at = end;
    }
    out
}

/// Opens the menu of a page's row from its button or a second click.
pub(super) fn page_menu(anchor: String, url: &str, title: &str, tab: Option<TabKey>) -> impl Fn(&mut State, &mut Tx) + Clone + 'static {
    let (url, title) = (url.to_owned(), title.to_owned());
    move |s, tx| more::page(s, &url, &title, tab, anchor.clone(), tx)
}

pub(super) fn rename_field(s: &State, p: &Palette) -> El {
    let Some((_, edit)) = &s.library.renaming else { return el() };
    let field = text_input(edit, type_::BODY.lh(18.0))
        .key("mark-name")
        .label("Name")
        .single_line()
        .grow(1.0)
        .color(p.ink)
        .caret_color(p.accent)
        .on_edit(|s: &mut State| &mut s.library.renaming.get_or_insert_with(|| (0, TextEdit::new(""))).1)
        .on_input_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                s.leave_mark_rename(false, tx);
                return true;
            }
            false
        })
        .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| {
            if !focused {
                s.end_mark_rename();
            }
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.leave_mark_rename(true, tx));
    row().w_full().h(ROW).px(space::S5).gap(space::S5).radius(15.0).center_y().border(1.0, p.accent).child(glyph("pencil", 14.0, p.accent)).child(field)
}

/// Two lines beside a file's icon, and buttons at the end: a download in the shelf and its popover.
fn file_row(key: String, icon: &'static str, name: String, (note, warns): (String, bool), bar: Option<El>, p: &Palette, tools: Vec<El>) -> El {
    let mut words = col().grow(1.0).shrink().min_w(0.0).gap(space::S1).child(text(name.clone()).font(type_::BODY).color(p.ink).truncate());
    words = words.children(bar).child(text(note).font(type_::LABEL).color(if warns { p.danger } else { p.ink_faint }).truncate());
    row()
        .key(key)
        .role("listitem")
        .label(name)
        .w_full()
        .min_h(52.0)
        .pl(space::S4)
        .pr(space::S3)
        .gap(space::S5)
        .radius(radius::row())
        .center_y()
        .hover_fill(p.hover)
        .child(el().size(30.0, 30.0).radius(radius::row()).fill(p.hover).center().child(glyph(icon, size::ICON, p.ink_muted)))
        .child(words)
        .children(tools)
}

fn transfer(t: &Transfer, p: &Palette) -> El {
    let serial = t.serial;
    let bar = downloads::bar(t, "saved", 3.0, p);
    let (icon, label) = if t.paused { ("play", "Resume") } else { ("pause", "Pause") };
    let hold = crate::native::PAUSES.then(|| tool(format!("pause-{serial}"), icon, label, p, move |s, _| s.pause_or_resume(serial)));
    let cancel = tool(format!("cancel-{serial}"), "close", "Cancel download", p, move |s, _| s.cancel_transfer(serial));
    let tools = hold.into_iter().chain([cancel]).collect();
    let note = browser_core::library::transfer_note(t.done, t.total, t.paused);
    file_row(format!("transfer-{serial}-row"), "file-down", t.name(), (note, false), bar, p, tools)
}

fn download(item: &Row, p: &Palette) -> El {
    let Row::Download { row, name, note, warns, missing, .. } = item else { return el() };
    let (id, path) = (row.id, std::path::PathBuf::from(&row.path));
    let mut tools = Vec::new();
    if !missing {
        tools.push(tool(format!("reveal-{id}"), "folder-open", crate::native::SHOW_FILE, p, move |_, _| crate::native::reveal_in_finder(&path)));
    }
    if browser_core::library::retry(row).is_some() {
        let failed = row.clone();
        tools.push(tool(format!("retry-{id}"), "reload", "Try Again", p, move |s, _| s.retry_download(&failed)));
    }
    tools.push(tool(format!("forget-{id}"), "close", "Remove from list", p, move |s, _| s.remove_download(id)));
    let icon = crate::icons::known(browser_core::glyphs::file_glyph(name)).unwrap_or("file");
    let r = file_row(format!("download-{id}-row"), icon, name.clone(), (note.clone(), *warns), None, p, tools);
    let r = if *missing { r } else { r.focusable(true) };
    let r = if downloads::gone(item) { r.opacity(0.6) } else { r };
    downloads::drags_out(r, row)
}

pub fn view(s: &State, shelf: Shelf, p: &Palette) -> El {
    if s.shows_notebook() {
        return notebook::page(s, p);
    }
    // What is being written takes the shelf's place, and its own buttons leave it.
    if let Some(e) = s.library.editing.as_ref().filter(|e| e.kind != Kind::Link) {
        return frame::shell(s, shelf, frame::below_bar(editor::page(s, e, p)));
    }
    if let Some(canvas) = s.library.easel.as_ref() {
        return easel::page(s, canvas, p);
    }
    if shelf == Shelf::Easels {
        return wall::page(s, p);
    }
    if shelf == Shelf::Snapshots {
        return hands::page(s, p);
    }
    if shelf == Shelf::History && !s.shelf_is_bare() {
        return history::page(s, p);
    }
    if shelf == Shelf::Memory {
        return map::page(s, p);
    }
    if shelf == Shelf::Import {
        return browsers::page(s, p);
    }
    let (back, title) = open_folder(s, p).map_or_else(|| (None, shelf.label().to_owned()), |(back, title)| (Some(back), title));
    let mut beside = acts(s, shelf, p);
    beside.insert(0, search(s, shelf, p));
    let mut content = vec![frame::head(s, &title, sub(s, shelf), back, beside, p)];
    if let [Row::Note(note)] = &s.library.rows[..] {
        let (title, says) = note.split_once(". ").map_or((note.trim_end_matches('.'), None), |(title, says)| (title, Some(says)));
        let says = says.or_else(|| shelf.intro(false).filter(|_| shelf == Shelf::Notes && s.shelf_is_bare() && !s.model.private()));
        let icon = match shelf {
            _ if !s.library.query.text.trim().is_empty() => "search",
            Shelf::Bookmarks => marks::icon(s),
            _ => shelf.icon(),
        };
        content.push(frame::empty(s, icon, title, says, p));
    } else if shelf == Shelf::Snippets {
        content.push(snippets::cards(s, p));
    } else if shelf == Shelf::Bookmarks {
        content.extend(marks::content(s, p));
    } else {
        let running = s.library.rows.iter().take_while(|r| matches!(r, Row::Transfer(_))).count();
        if running > 0 {
            content.push(col().w_full().gap(14.0).children((0..running).map(|i| draw_row(s, i, p))));
        }
        content.extend(sections(s, running, p));
    }
    if shelf == Shelf::Snippets && !s.model.private() {
        content.push(expansion(s, p));
    }
    frame::page(s, shelf, frame::WIDTH, content)
}

/// The Downloads button's popover: what is running, live, over the newest that ended.
pub fn downloads_popover(s: &State, p: &Palette) -> El {
    const SHOWN: usize = 6;
    let mut list = col().w_full().children(s.transfers().map(|t| transfer(t, p)));
    let saved = s.saved_downloads();
    list = list.children(saved.iter().take(SHOWN).map(|d| {
        let item = super::download_row(d, String::new());
        let path = std::path::PathBuf::from(&d.path);
        let missing = matches!(item, Row::Download { missing: true, .. });
        let r = download(&item, p);
        if missing { r } else { r.on_press(move |_: &mut State| crate::native::reveal_in_finder(&path)) }
    }));
    if saved.is_empty() && s.transfers().next().is_none() {
        list = list.child(row().w_full().h(64.0).center().child(text("No downloads yet").font(type_::BODY).color(p.ink_faint)));
    }
    list
}

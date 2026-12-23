//! A shelf of the library, in the card in place of the page: its shelves and a search field on
//! top, one list below. Esc, the cross and picking any tab put the page back.

use rune::{Color, El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, spacer, text, text_input};

use super::{Row, Shelf, Transfer};
use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::menus::more;
use crate::state::State;

const WIDTH: f32 = 760.0;
const ROW: f32 = 44.0;

/// A quiet square button of a row; `on` keeps it in sight without the pointer.
fn tool(key: String, icon: &'static str, label: &'static str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    el().key(key).role("button").label(label).focusable(true).size(24.0, 24.0).radius(radius::CONTROL).center().hover_fill(p.press).on_press(act).child(glyph(
        icon,
        14.0,
        p.ink_faint,
    ))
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

fn header(s: &State, shelf: Shelf, p: &Palette) -> El {
    let mut top = row().h(40.0).gap(space::S1).center_y();
    for each in Shelf::ALL {
        top = top.child(pill(format!("shelf-{}", each.label()), each.label(), each == shelf, p, move |s, tx| {
            s.show_shelf(each);
            tx.instant();
        }));
    }
    top = top.child(spacer());
    top = match shelf {
        Shelf::Bookmarks => top.child(pill("new-mark-folder", "New Folder", false, p, |s, _| s.new_mark_folder())),
        Shelf::History => top.child(pill("clear-visits", "Clear…", false, p, |s, tx| more::clear_history(s, "clear-visits", tx))),
        Shelf::Downloads => top.child(pill("clear-downloads", "Clear List", false, p, |s, _| s.clear_downloads())),
        Shelf::Import => top,
    };
    top = top.child(tool("shelf-close".into(), "close", "Close library", p, |s, tx| {
        s.close_shelf();
        tx.instant();
    }));
    let field = text_input(&s.library.query, type_::BODY.lh(18.0))
        .key("shelf-search")
        .label("Search")
        .single_line()
        .grow(1.0)
        .color(p.ink)
        .placeholder(format!("Search {}", shelf.label().to_lowercase()), p.ink_faint)
        .on_edit(|s: &mut State| &mut s.library.query)
        .on_input_change(|s: &mut State, _| {
            s.library.picked = None;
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
    let search = row().h(34.0).px(space::S5).gap(space::S4).radius(radius::ROW).fill(p.hover).center_y().child(glyph("search", 14.0, p.ink_faint)).child(field);
    let mut out = col().w_full().max_w(WIDTH).px(space::S6).pt(space::S5).pb(space::S4).gap(space::S4).child(top);
    if shelf != Shelf::Import {
        out = out.child(search);
    }
    let marks = s.bookmarks();
    if let Some(folder) = s.library.folder.and_then(|id| marks.iter().find(|b| b.id == id)).filter(|_| shelf == Shelf::Bookmarks) {
        let up = folder.parent_id;
        out = out.child(
            row()
                .key("folder-up")
                .role("button")
                .label("Back to the folder above")
                .focusable(true)
                .h(size::BUTTON)
                .gap(space::S3)
                .center_y()
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.open_folder(up);
                    tx.instant();
                })
                .child(glyph("chevron-left", 14.0, p.ink_faint))
                .child(text(folder.title.clone()).font(TextStyle::new(13.0, 600.0)).color(p.ink)),
        );
    }
    out
}

fn row_key(s: &State, i: usize) -> String {
    let Some(item) = s.library.rows.get(i) else { return format!("gone-{i}") };
    match item {
        Row::Heading(day) => format!("day-{day}"),
        Row::Folder { id, .. } => format!("mark-{id}"),
        Row::Page { mark: Some(id), .. } => format!("mark-{id}"),
        Row::Page { url, .. } => format!("visit-{url}"),
        Row::Transfer(serial) => format!("transfer-{serial}"),
        Row::Download { row, .. } => format!("download-{}", row.id),
        Row::Source(ix) => format!("source-{ix}"),
        Row::Note(_) => "note".into(),
    }
}

/// The site's stored icon, else the sign for what the row is.
fn mark_icon(s: &State, url: &str, fallback: &'static str, p: &Palette) -> El {
    let host = browser_core::command::host_of(url).unwrap_or_default();
    let icon = s.model.profile().and_then(|pr| s.icons.get(&(pr, host.trim_start_matches("www.").to_owned())).or_else(|| s.icons.get(&(pr, host.clone()))));
    match icon {
        Some(px) => el().size(size::FAVICON, size::FAVICON).radius(3.0).pixels_fit(px, rune::SurfaceFit::Fit),
        None => el().size(size::FAVICON, size::FAVICON).center().child(glyph(fallback, 14.0, p.ink_faint)),
    }
}

/// A row with an icon, a title, a quiet line beside it and buttons shown under the pointer.
fn line(key: String, lead: El, title: String, detail: String, on: bool, p: &Palette, tools: Vec<El>) -> El {
    let mut r = row()
        .key(format!("{key}-row"))
        .role("listitem")
        .label(title.clone())
        .focusable(true)
        .hover_group()
        .w_full()
        .h(ROW - 6.0)
        .pl(space::S5)
        .pr(space::S3)
        .gap(space::S5)
        .radius(radius::ROW)
        .center_y()
        .fill(if on { p.press } else { Color::TRANSPARENT })
        .hover_fill(p.hover)
        .child(lead)
        .child(text(title).font(type_::BODY).color(p.ink).truncate().shrink().min_w(0.0))
        .child(spacer())
        .child(text(detail).font(type_::LABEL).color(p.ink_faint).truncate().max_w(240.0));
    if !tools.is_empty() {
        r = r.child(row().center_y().group_opacity(0.0, 1.0).children(tools));
    }
    r
}

fn draw_row(s: &State, i: usize, p: &Palette) -> El {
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
        Row::Heading(day) => row().h(34.0).px(space::S5).pt(space::S5).child(text(*day).font(type_::LABEL).color(p.ink_faint)),
        Row::Note(note) => row().w_full().h(120.0).center().child(text(note.clone()).font(type_::BODY).color(p.ink_faint)),
        Row::Folder { id, .. } | Row::Page { mark: Some(id), .. } if s.library.renaming.as_ref().is_some_and(|(r, _)| r == id) => rename_field(s, p),
        Row::Folder { id, title, count } => {
            let (id, anchor) = (*id, format!("{key}-row"));
            let more_at = anchor.clone();
            let tools = vec![tool(format!("{key}-more"), "ellipsis", "Folder options", p, move |s, tx| more::bookmark(s, id, more_at.clone(), tx))];
            let detail = if *count == 1 { "1 item".into() } else { format!("{count} items") };
            line(key, glyph("folder", size::ICON, p.ink_muted), title.clone(), detail, on, p, tools)
                .on_press(open)
                .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| more::bookmark(s, id, anchor.clone(), tx))
        }
        Row::Page { url, title, detail, mark: Some(id) } => {
            let (id, anchor) = (*id, format!("{key}-row"));
            let more_at = anchor.clone();
            let tools = vec![tool(format!("{key}-more"), "ellipsis", "Bookmark options", p, move |s, tx| more::bookmark(s, id, more_at.clone(), tx))];
            line(key, mark_icon(s, url, "bookmark", p), title.clone(), detail.clone(), on, p, tools)
                .on_press(open)
                .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| more::bookmark(s, id, anchor.clone(), tx))
        }
        Row::Page { url, title, detail, mark: None } => {
            let gone = url.clone();
            let tools = vec![tool(format!("{key}-remove"), "close", "Remove from history", p, move |s, tx| {
                s.remove_visit(&gone);
                s.refresh_library();
                tx.instant();
            })];
            line(key, mark_icon(s, url, "globe", p), title.clone(), detail.clone(), on, p, tools).on_press(open)
        }
        Row::Transfer(serial) => match s.transfers().find(|t| t.serial == *serial) {
            Some(t) => transfer(t, p),
            None => el(),
        },
        Row::Download { .. } => download(item, on, p).on_press(open),
        Row::Source(ix) => source(s, *ix, on, p),
    }
}

/// A browser found on this device; a click says what it brings and asks.
pub fn source(s: &State, ix: usize, on: bool, p: &Palette) -> El {
    let Some(source) = s.library.import.sources.get(ix) else { return el() };
    let key = format!("source-{ix}");
    let anchor = format!("{key}-row");
    line(key, glyph("globe", size::ICON, p.ink_muted), source.browser.name().to_owned(), browser_core::text::bounded_title(&source.label), on, p, vec![])
        .on_press(move |s: &mut State, tx: &mut Tx| more::import(s, ix, anchor.clone(), tx))
}

fn rename_field(s: &State, p: &Palette) -> El {
    let Some((_, edit)) = &s.library.renaming else { return el() };
    let field = text_input(edit, type_::BODY.lh(18.0))
        .key("mark-name")
        .label("Name")
        .single_line()
        .grow(1.0)
        .color(p.ink)
        .on_edit(|s: &mut State| &mut s.library.renaming.get_or_insert_with(|| (0, TextEdit::new(""))).1)
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape {
                s.library.renaming = None;
                return true;
            }
            false
        })
        .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| {
            if !focused {
                s.end_mark_rename();
            }
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.end_mark_rename());
    row()
        .w_full()
        .h(ROW - 6.0)
        .px(space::S5)
        .gap(space::S5)
        .radius(radius::ROW)
        .center_y()
        .border(1.0, p.accent)
        .child(glyph("pencil", 14.0, p.accent))
        .child(field)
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
        .radius(radius::ROW)
        .center_y()
        .hover_fill(p.hover)
        .child(el().size(30.0, 30.0).radius(radius::ROW).fill(p.hover).center().child(glyph(icon, size::ICON, p.ink_muted)))
        .child(words)
        .children(tools)
}

pub fn transfer(t: &Transfer, p: &Palette) -> El {
    let serial = t.serial;
    let name = t.path.file_name().map(|n| browser_core::text::bounded_title(&n.to_string_lossy())).unwrap_or_default();
    let share = t.total.filter(|n| *n > 0).map(|n| (t.done as f32 / n as f32).clamp(0.0, 1.0));
    let bar = share.map(|share| {
        let saved = el().key(format!("saved-{serial}")).grow(share).h(3.0).radius(1.5).fill(if t.paused { p.ink_faint } else { p.accent });
        row().w_full().h(3.0).radius(1.5).fill(p.press).child(saved.motion(motion::PANEL)).child(el().grow(1.0 - share))
    });
    let tools = vec![
        tool(format!("pause-{serial}"), if t.paused { "play" } else { "pause" }, if t.paused { "Resume" } else { "Pause" }, p, move |s, _| {
            s.pause_or_resume(serial)
        }),
        tool(format!("cancel-{serial}"), "close", "Cancel download", p, move |s, _| s.cancel_transfer(serial)),
    ];
    let note = browser_core::library::transfer_note(t.done, t.total, t.paused);
    file_row(format!("transfer-{serial}-row"), "file-down", name, (note, false), bar, p, tools)
}

pub fn download(item: &Row, on: bool, p: &Palette) -> El {
    let Row::Download { row, name, note, warns, missing } = item else { return el() };
    let (id, path) = (row.id, std::path::PathBuf::from(&row.path));
    let mut tools = Vec::new();
    if !missing {
        tools.push(tool(format!("reveal-{id}"), "folder-open", "Show in Finder", p, move |_, _| engine::reveal_in_finder(&path)));
    }
    tools.push(tool(format!("forget-{id}"), "close", "Remove from list", p, move |s, _| s.remove_download(id)));
    let icon = crate::icons::known(browser_core::glyphs::file_glyph(name)).unwrap_or("file");
    let r = file_row(format!("download-{id}-row"), icon, name.clone(), (note.clone(), *warns), None, p, tools);
    let r = if *missing { r.opacity(0.6) } else { r.focusable(true) };
    if on { r.fill(p.press) } else { r }
}

pub fn view(s: &State, shelf: Shelf, p: &Palette) -> El {
    let ink = *p;
    let list = col().key("shelf-rows").w_full().max_w(WIDTH).px(space::S6).growth(GrowthSpec::default()).virtual_rows(
        s.library.rows.len(),
        ROW,
        |s: &State, i| row_key(s, i).into(),
        move |s: &State, i| draw_row(s, i, &ink),
    );
    let mut page = col().key("library").grow(1.0).w_full().min_h(0.0).items_center().fill(p.card).child(header(s, shelf, p));
    if shelf == Shelf::Import {
        let says = match s.library.import.running() {
            Some(name) => Some(format!("Importing from {name}… You can keep browsing meanwhile.")),
            None => s.import_refused().map(str::to_owned).or_else(|| s.library.import.note.clone()),
        };
        let says = says.unwrap_or_else(|| "Choose a browser to bring its data into this profile. Everything is copied on this device and sent nowhere.".into());
        page = page.child(col().w_full().max_w(WIDTH).px(space::S6 + space::S5).pb(space::S4).child(text(says).font(type_::BODY).color(p.ink_muted).wrap()));
    }
    page.child(
        col().key(format!("shelf-list-{}", shelf.label())).grow(1.0).w_full().min_h(0.0).items_center().pb(space::S6).scroll(ScrollSpec::default()).child(list),
    )
}

/// The Downloads button's popover: what is running, live, over the newest that ended.
pub fn downloads_popover(s: &State, p: &Palette) -> El {
    const SHOWN: usize = 6;
    let mut list = col().w_full().children(s.transfers().map(|t| transfer(t, p)));
    let saved = s.saved_downloads();
    list = list.children(saved.iter().take(SHOWN).map(|d| {
        let item = super::download_row(d);
        let path = std::path::PathBuf::from(&d.path);
        let missing = matches!(item, Row::Download { missing: true, .. });
        let r = download(&item, false, p);
        if missing { r } else { r.on_press(move |_: &mut State| engine::reveal_in_finder(&path)) }
    }));
    if saved.is_empty() && s.transfers().next().is_none() {
        list = list.child(row().w_full().h(64.0).center().child(text("No downloads yet").font(type_::BODY).color(p.ink_faint)));
    }
    list
}

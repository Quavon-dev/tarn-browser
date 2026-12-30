// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The library's and the page tools' menus, and the questions they ask before something is lost.

use browser_core::bookmarks::{Place, step, step_among_alike};
use browser_core::library::HistoryRange;

use super::*;
use crate::library::Shelf;
use crate::library::view::downloads_popover;

/// Text a menu shows above its choices, wrapped.
pub fn words(message: String) -> Entry {
    Entry::View(Rc::new(move |_, p| col().px(space::S4).py(space::S3).child(text(message.clone()).font(type_::LABEL).color(p.ink_muted).wrap())))
}

/// What a menu asks before something is lost, and what that means.
pub fn question(asks: impl Into<String>, means: impl Into<String>) -> Entry {
    let (asks, means) = (asks.into(), means.into());
    Entry::View(Rc::new(move |_, p| {
        let asks = text(asks.clone()).font(type_::HEADER).color(p.ink).wrap();
        col().px(space::S4).py(space::S4).gap(space::S2).child(asks).child(text(means.clone()).font(type_::BODY).color(p.ink_muted).wrap())
    }))
}

pub fn danger(item: Item) -> Entry {
    Entry::Item(Item { destructive: true, ..item })
}

pub fn cancel() -> Entry {
    Entry::Item(Item::new("cancel", "Cancel"))
}

pub fn downloads(s: &mut State, tx: &mut Tx) {
    let entries = vec![
        Entry::Header("Downloads".into()),
        Entry::View(Rc::new(downloads_popover)),
        Entry::Separator,
        command_item(s, Command::ShowDownloads),
        Entry::Item(Item::new("folder", "Open Downloads Folder").icon("folder-open")),
    ];
    open(s, tx, "downloads-button", Side::Top, Align::Start, 340.0, entries, |s, picked, tx| match picked {
        "folder" => open_downloads_folder(),
        id => run_item(s, id, tx),
    });
}

pub fn open_downloads_folder() {
    if let Some(dir) = engine::downloads::default_folder() {
        crate::native::reveal_in_finder(&dir);
    }
}

/// Asks how far back to clear, from the button `anchor` in whichever window it was pressed.
pub fn clear_history(s: &mut State, anchor: &str, tx: &mut Tx) {
    let Some(name) = s.model.profile().and_then(|(private, id)| s.core.store(private).profile(id).ok()).map(|p| p.name) else { return };
    let mut entries = vec![question("Clear browsing history?", format!("Pages you visited in the profile “{name}” are forgotten. This cannot be undone."))];
    entries.extend(
        HistoryRange::ALL
            .iter()
            .enumerate()
            .map(|(i, r)| danger(Item::new(i.to_string(), r.label()).icon(if *r == HistoryRange::All { "trash" } else { "history" }))),
    );
    entries.extend([Entry::Separator, cancel()]);
    open(s, tx, anchor, Side::Bottom, Align::End, 300.0, entries, |s, picked, _| {
        if let Some(range) = picked.parse::<usize>().ok().and_then(|i| HistoryRange::ALL.get(i)) {
            s.clear_history(*range);
        }
    });
}

/// The place one step on for a bookmark.
pub type Step = fn(&[store::Bookmark], store::Id, bool) -> Option<(store::Id, Place)>;

pub fn bookmark(s: &mut State, id: store::Id, anchor: String, tx: &mut Tx) {
    let marks = s.bookmarks();
    let Some(mark) = marks.iter().find(|b| b.id == id).cloned() else { return };
    let in_bar = anchor == crate::marks_bar::key(id);
    let ordered = in_bar || s.library.shelf.is_none() || s.library.query.text.trim().is_empty();
    let by: Step = if in_bar { step } else { step_among_alike };
    let moves = |up| ordered && by(&marks, id, up).is_some();
    let mut entries = Vec::new();
    if mark.url.is_some() {
        entries.extend([
            Entry::Item(Item::new("open", "Open in New Tab").icon("plus")),
            Entry::Item(Item::new("copy", "Copy Link").icon("link")),
            Entry::Separator,
        ]);
    }
    entries.extend([
        Entry::Item(Item::new("rename", "Rename").icon("pencil")),
        Entry::Item(Item::new("move", "Move to Folder…").icon("folder")),
        Entry::Item(Item::new("up", "Move Up").icon("arrow-up").enabled(moves(true))),
        Entry::Item(Item::new("down", "Move Down").icon("arrow-down").enabled(moves(false))),
        Entry::Item(Item::new("folder", "New Folder").icon("folder-plus")),
        Entry::Separator,
        danger(Item::new("delete", "Delete").icon("trash")),
    ]);
    let row = anchor.clone();
    open(s, tx, anchor, Side::Bottom, Align::End, 220.0, entries, move |s, picked, tx| match picked {
        "open" => s.new_tab(mark.url.as_deref().unwrap_or_default()),
        "copy" => tx.copy(mark.url.clone().unwrap_or_default()),
        "rename" => {
            s.show_mark(id);
            s.rename_mark(id);
        }
        "move" => move_bookmark(s, id, row.clone(), tx),
        "folder" => {
            s.show_shelf(Shelf::Bookmarks);
            s.open_folder(mark.parent_id);
            s.new_mark_folder();
        }
        "up" | "down" => s.step_mark(id, picked == "up", by),
        "delete" => delete_bookmark(s, id, row.clone(), tx),
        _ => {}
    });
}

/// Bringing bookmarks in from a file and saving them as one.
pub fn bookmark_files(s: &mut State, tx: &mut Tx) {
    let known = s.palette_state();
    let ways = [(Command::ImportBookmarks, "file-down"), (Command::ExportBookmarks, "share")];
    let entries = ways.into_iter().filter(|(c, _)| s.runs(*c, &known)).map(|(c, icon)| with_icon(s, c, icon)).collect();
    open(s, tx, "marks-more", Side::Bottom, Align::End, 260.0, entries, run_item);
}

/// The menu of a page in History, or of an open tab in Memory.
pub fn page(s: &mut State, url: &str, title: &str, tab: Option<TabKey>, anchor: String, tx: &mut Tx) {
    let Some(profile) = s.model.profile() else { return };
    let mark = if s.is_bookmarked(url) { "Remove Bookmark" } else { "Bookmark" };
    let mut entries = Vec::new();
    if tab.is_some() {
        entries.push(Entry::Item(Item::new("open", "Open").icon("app-window")));
    }
    entries.extend([
        Entry::Item(Item::new("new-tab", "Open in New Tab").icon("plus")),
        Entry::Item(Item::new("copy", "Copy Link").icon("link")),
        Entry::Item(Item::new("bookmark", mark).icon("bookmark")),
    ]);
    if tab.is_none() {
        entries.extend([Entry::Separator, danger(Item::new("remove", "Remove from History").icon("trash"))]);
    }
    let (url, title) = (url.to_owned(), title.to_owned());
    open(s, tx, anchor, Side::Bottom, Align::End, 220.0, entries, move |s, picked, tx| {
        match picked {
            "open" => tab.into_iter().for_each(|key| s.select_key(key)),
            "new-tab" => s.new_tab(&url),
            "copy" => s.copy_url(url.clone(), tx),
            "bookmark" => s.flip_bookmark(profile, &url, &title),
            "remove" => {
                s.remove_visit(&url);
                s.refresh_library();
            }
            _ => {}
        }
        tx.instant();
    });
}

/// The menu of a download in the shelf.
pub fn download(s: &mut State, id: store::Id, anchor: String, tx: &mut Tx) {
    let Some(d) = s.saved_downloads().into_iter().find(|d| d.id == id) else { return };
    let mut entries = Vec::new();
    if std::path::Path::new(&d.path).is_file() {
        entries.push(Entry::Item(Item::new("show", crate::native::SHOW_FILE).icon("folder-open")));
    }
    if browser_core::library::retry(&d).is_some() {
        entries.push(Entry::Item(Item::new("retry", "Try Again").icon("reload")));
    }
    if !d.url.is_empty() {
        entries.push(Entry::Item(Item::new("copy", "Copy Download Link").icon("link")));
    }
    if !entries.is_empty() {
        entries.push(Entry::Separator);
    }
    entries.push(danger(Item::new("remove", "Remove from List").icon("trash")));
    open(s, tx, anchor, Side::Bottom, Align::End, 220.0, entries, move |s, picked, tx| match picked {
        "show" => crate::native::reveal_in_finder(std::path::Path::new(&d.path)),
        "retry" => s.retry_download(&d),
        "copy" => s.copy_url(d.url.clone(), tx),
        "remove" => s.remove_download(id),
        _ => {}
    });
}

fn move_bookmark(s: &mut State, id: store::Id, anchor: String, tx: &mut Tx) {
    let marks = s.bookmarks();
    let parent = marks.iter().find(|b| b.id == id).and_then(|b| b.parent_id);
    let mut entries = vec![Entry::Header("Move to".into()), Entry::Item(Item::new("top", "Bookmarks").checked(parent.is_none()))];
    entries.extend(browser_core::bookmarks::move_targets(&marks, id).into_iter().map(|f| {
        let title = browser_core::text::bounded_title(&f.title);
        Entry::Item(Item::new(f.id.to_string(), title).icon("folder").checked(parent == Some(f.id)))
    }));
    open(s, tx, anchor, Side::Bottom, Align::End, 240.0, entries, move |s, picked, _| match picked.parse() {
        Ok(folder) => s.move_mark(id, Some(folder)),
        Err(_) => s.move_mark(id, None),
    });
}

/// A folder with something in it is asked about, since Undo only brings back single bookmarks.
fn delete_bookmark(s: &mut State, id: store::Id, anchor: String, tx: &mut Tx) {
    let marks = s.bookmarks();
    let inside = browser_core::bookmarks::subtree(&marks, id).len() - 1;
    if inside == 0 {
        return s.delete_bookmark(id);
    }
    let title = marks.iter().find(|b| b.id == id).map(|b| browser_core::text::bounded_title(&b.title)).unwrap_or_default();
    let entries = vec![words(format!("Delete “{title}” and the {inside} inside it? This cannot be undone.")), danger(Item::new("delete", "Delete")), cancel()];
    open(s, tx, anchor, Side::Bottom, Align::End, 260.0, entries, move |s, picked, _| {
        if picked == "delete" {
            s.delete_bookmark(id);
        }
    });
}

/// Says what an import brings and what macOS will ask, before anything is read.
pub fn import(s: &mut State, ix: usize, anchor: String, tx: &mut Tx) {
    if s.library.import.running().is_some() || s.import_refused().is_some() {
        return;
    }
    let Some(source) = s.library.import.sources.get(ix) else { return };
    let profile = s.model.profile().and_then(|(_, id)| s.core.disk.profile(id).ok()).map(|p| p.name).unwrap_or_default();
    let ask = browser_core::import::confirm(source, &profile, crate::native::DEVICE);
    let mut entries = vec![Entry::Header(ask.message), words(ask.detail)];
    if ask.cookies {
        entries.extend([Entry::Item(Item::new("all", "Import All")), Entry::Item(Item::new("some", "History and Bookmarks Only"))]);
    } else {
        entries.push(Entry::Item(Item::new("all", "Import")));
    }
    entries.push(cancel());
    let asked = anchor == "setup-next";
    open(s, tx, anchor, Side::Bottom, Align::Center, 420.0, entries, move |s, picked, _| {
        if matches!(picked, "all" | "some") {
            s.start_import(ix, picked == "all");
            if asked && s.library.import.running().is_some() {
                s.setup_imports();
            }
        }
    });
    // It deletes nothing, so Return goes on with it.
    tx.focus_when_shown_in("menu-setup-next", "item-2", true);
}

/// The page tools of the page menu.
pub fn page_items(s: &State) -> Vec<Entry> {
    let marked = s.active_tab().is_some_and(|t| s.is_bookmarked(&t.url));
    let bookmark = Item::new(keys::spec(Command::BookmarkPage).id, if marked { "Remove Bookmark" } else { "Bookmark Page" });
    let mut items = vec![Entry::Separator, Entry::Item(bookmark.icon("bookmark").keys(s.bindings.get(Command::BookmarkPage)))];
    let tools =
        [(Command::Reader, "book-open"), (Command::PictureInPicture, "picture-in-picture-2"), (Command::TranslatePage, "globe"), (Command::Share, "share")];
    items.extend(tools.map(|(c, icon)| with_icon(s, c, icon)));
    let tools = [(Command::Screenshot, "camera"), (Command::ScreenshotArea, "app-window"), (Command::ZapElement, "eye-off")];
    items.push(Entry::Item(Item::new("tools", "Page Tools").icon("camera").submenu(tools.map(|(c, icon)| with_icon(s, c, icon)).into(), run_item)));
    items
}

fn with_icon(s: &State, c: Command, icon: &'static str) -> Entry {
    let spec = keys::spec(c);
    Entry::Item(Item::new(spec.id, spec.title).icon(icon).keys(s.bindings.get(c)))
}

/// Everything that takes the page elsewhere: its link, a code to scan, the system's share sheet, a
/// PDF or paper.
pub fn share(s: &mut State, tx: &mut Tx) {
    let Some(t) = s.active_tab() else { return s.show_toast("Open a page to share it") };
    let web = crate::tools::web_link(&t.url);
    let entries = vec![
        Entry::Header(t.title.clone()),
        Entry::Item(Item::new("copy", "Copy Link").icon("link").keys(s.bindings.get(Command::CopyLink))),
        with_icon(s, Command::CopyClean, "sparkles"),
        Entry::Item(Item::new(keys::spec(Command::QrCode).id, "Show QR Code").icon("qr-code").enabled(web)),
        Entry::Item(Item::new("sheet", "Share With…").icon("share").enabled(web)),
        Entry::Separator,
        with_icon(s, Command::SavePdf, "file-down"),
        with_icon(s, Command::Print, "printer"),
    ];
    open(s, tx, "page-menu", Side::Bottom, Align::End, 260.0, entries, |s, picked, tx| match picked {
        "copy" => {
            if let Some(url) = s.active_tab().map(|t| t.url.clone()) {
                tx.copy(url);
                s.show_toast("Link copied");
            }
        }
        "sheet" => s.share_page(tx),
        id => run_item(s, id, tx),
    });
}

/// The page's address as a code another device can scan, made on this one.
pub fn qr_code(s: &mut State, tx: &mut Tx) {
    const CODE: f32 = 204.0;
    /// CoreImage leaves one light module around the code; scanners want four.
    const QUIET: usize = 3;
    let Some(url) = s.active_tab().map(|t| t.url.clone()).filter(|u| crate::tools::web_link(u)) else {
        return s.show_toast("Only web pages have a QR code");
    };
    let Some(code) = crate::native::qr_code(&url) else { return s.show_toast("No QR code for this link") };
    let side = code.len() + 2 * QUIET;
    let mut rgba = vec![255u8; side * side * 4];
    for (y, row) in code.iter().enumerate() {
        for (x, _) in row.iter().enumerate().filter(|(_, dark)| **dark) {
            let at = ((y + QUIET) * side + x + QUIET) * 4;
            rgba[at..at + 3].fill(0);
        }
    }
    // Whole pixels per module keep the edges sharp.
    let zoom = (CODE * 2.0 / side as f32).ceil() as usize;
    let big: Vec<u8> = (0..side * zoom)
        .flat_map(|y| (0..side * zoom).flat_map(move |x| (0..4).map(move |c| ((y / zoom) * side + x / zoom) * 4 + c)))
        .map(|i| rgba[i])
        .collect();
    let pixels = rune::Pixels::from_rgba((side * zoom) as u32, (side * zoom) as u32, big);
    let host = browser_core::command::history_detail(&url).0;
    let view = move |_: &State, p: &Palette| {
        col()
            .w_full()
            .items_center()
            .gap(space::S4)
            .py(space::S4)
            .child(el().size(CODE, CODE).radius(radius::row()).pixels_fit(&pixels, rune::SurfaceFit::Fit))
            .child(text(host.clone()).font(type_::LABEL).color(p.ink_muted).truncate())
    };
    let entries = vec![Entry::View(Rc::new(view)), Entry::Item(Item::new("copy", "Copy Link").icon("link"))];
    open(s, tx, "page-menu", Side::Bottom, Align::End, 236.0, entries, move |_, picked, tx| {
        if picked == "copy" {
            tx.copy(url.clone());
        }
    });
}

pub fn shelf(c: Command) -> Option<Shelf> {
    Some(match c {
        Command::ShowBookmarks => Shelf::Bookmarks,
        Command::ShowHistory => Shelf::History,
        Command::ShowDownloads => Shelf::Downloads,
        Command::ImportData => Shelf::Import,
        _ => return Shelf::of(c),
    })
}

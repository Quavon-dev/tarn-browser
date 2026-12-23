//! The library's and the page tools' menus, and the questions they ask before something is lost.

use browser_core::library::HistoryRange;

use super::*;
use crate::library::Shelf;
use crate::library::view::downloads_popover;

/// Text a menu shows above its choices, wrapped.
pub fn words(message: String) -> Entry {
    Entry::View(Rc::new(move |_, p| col().px(space::S4).py(space::S3).child(text(message.clone()).font(type_::LABEL).color(p.ink_muted).wrap())))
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
        "folder" => {
            if let Some(dir) = engine::downloads::default_folder() {
                engine::reveal_in_finder(&dir);
            }
        }
        id => run_item(s, id, tx),
    });
}

/// Asks how far back to clear, from the button `anchor` in whichever window it was pressed.
pub fn clear_history(s: &mut State, anchor: &str, tx: &mut Tx) {
    let Some(name) = s.model.profile().and_then(|(private, id)| s.core.store(private).profile(id).ok()).map(|p| p.name) else { return };
    let mut entries = vec![words(format!("Clear the browsing history of “{name}”? This cannot be undone."))];
    entries.extend(HistoryRange::ALL.iter().enumerate().map(|(i, r)| danger(Item::new(i.to_string(), r.label()))));
    entries.extend([Entry::Separator, cancel()]);
    open(s, tx, anchor, Side::Bottom, Align::End, 260.0, entries, |s, picked, _| {
        if let Some(range) = picked.parse::<usize>().ok().and_then(|i| HistoryRange::ALL.get(i)) {
            s.clear_history(*range);
        }
    });
}

pub fn bookmark(s: &mut State, id: store::Id, anchor: String, tx: &mut Tx) {
    let marks = s.bookmarks();
    let Some(mark) = marks.iter().find(|b| b.id == id).cloned() else { return };
    let ordered = s.library.query.text.trim().is_empty();
    let step = |up| ordered && browser_core::bookmarks::step(&marks, id, up).is_some();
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
        Entry::Item(Item::new("up", "Move Up").enabled(step(true))),
        Entry::Item(Item::new("down", "Move Down").enabled(step(false))),
        Entry::Separator,
        danger(Item::new("delete", "Delete").icon("trash")),
    ]);
    let row = anchor.clone();
    open(s, tx, anchor, Side::Bottom, Align::End, 220.0, entries, move |s, picked, tx| match picked {
        "open" => s.new_tab(mark.url.as_deref().unwrap_or_default()),
        "copy" => tx.copy(mark.url.clone().unwrap_or_default()),
        "rename" => s.rename_mark(id),
        "move" => move_bookmark(s, id, row.clone(), tx),
        "up" | "down" => s.step_mark(id, picked == "up"),
        "delete" => delete_bookmark(s, id, row.clone(), tx),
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
    let ask = browser_core::import::confirm(source, &profile, "this Mac");
    let mut entries = vec![Entry::Header(ask.message), words(ask.detail)];
    if ask.cookies {
        entries.push(Entry::Item(Item::new("all", "Import All")));
    }
    entries.extend([Entry::Item(Item::new("some", "History and Bookmarks Only")), cancel()]);
    open(s, tx, anchor, Side::Bottom, Align::Center, 420.0, entries, move |s, picked, _| match picked {
        "all" => s.start_import(ix, true),
        "some" => s.start_import(ix, false),
        _ => {}
    });
}

/// The page tools of the page menu.
pub fn page_items(s: &State) -> Vec<Entry> {
    let marked = s.active_tab().is_some_and(|t| s.is_bookmarked(&t.url));
    let bookmark = Item::new(keys::spec(Command::BookmarkPage).id, if marked { "Remove Bookmark" } else { "Bookmark Page" });
    let mut items = vec![Entry::Separator, Entry::Item(bookmark.icon("bookmark").keys(s.bindings.get(Command::BookmarkPage)))];
    let tools = [
        (Command::Reader, "book-open"),
        (Command::PictureInPicture, "picture-in-picture-2"),
        (Command::Screenshot, "camera"),
        (Command::ScreenshotArea, "app-window"),
        (Command::ZapElement, "eye-off"),
        (Command::TranslatePage, "globe"),
        (Command::Share, "share"),
    ];
    items.extend(tools.map(|(c, icon)| with_icon(s, c, icon)));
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
        Entry::Item(Item::new("copy", "Copy Link").icon("link")),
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
    let Some(code) = engine::share::qr_code(&url) else { return s.show_toast("No QR code for this link") };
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
            .child(el().size(CODE, CODE).radius(radius::ROW).pixels_fit(&pixels, rune::SurfaceFit::Fit))
            .child(text(host.clone()).font(type_::LABEL).color(p.ink_muted).truncate())
    };
    let entries = vec![Entry::View(Rc::new(view)), Entry::Item(Item::new("copy", "Copy Link").icon("link"))];
    open(s, tx, "page-menu", Side::Bottom, Align::End, 236.0, entries, move |_, picked, tx| {
        if picked == "copy" {
            tx.copy(url.clone());
        }
    });
}

/// The menu bar's bookmarks and recent pages; a folder is a menu of its own.
pub fn menu_bar(s: &State) -> Vec<rune::MenuItem<State>> {
    use rune::MenuItem;
    fn page(id: String, title: &str, url: &str) -> MenuItem<State> {
        let url = url.to_owned();
        MenuItem::with_action(browser_core::text::bounded_title(title), move |s: &mut State, _| s.new_tab(&url)).id(id)
    }
    fn folder(marks: &[store::Bookmark], parent: Option<store::Id>, depth: usize) -> Vec<MenuItem<State>> {
        const LISTED: usize = 50;
        let inside = marks.iter().filter(|b| b.parent_id == parent).take(LISTED);
        inside
            .filter_map(|b| match &b.url {
                Some(url) => Some(page(format!("mark-{}", b.id), &browser_core::bookmarks::title_or_host(&b.title, url), url)),
                None if depth < 4 => {
                    Some(MenuItem::submenu(browser_core::text::bounded_title(&b.title), folder(marks, Some(b.id), depth + 1)).id(format!("mark-{}", b.id)))
                }
                None => None,
            })
            .collect()
    }
    let marks = folder(&s.bookmarks(), None, 0);
    let recent: Vec<_> = s.recent_pages().iter().enumerate().map(|(i, (title, url))| page(format!("recent-{i}"), title, url)).collect();
    let mut items = Vec::new();
    for (menu, list) in [("Bookmarks", marks), ("History", recent)] {
        if !list.is_empty() {
            items.push(MenuItem::separator().id(format!("{menu}-list")).menu(menu));
            items.extend(list.into_iter().map(|i| i.menu(menu)));
        }
    }
    items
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

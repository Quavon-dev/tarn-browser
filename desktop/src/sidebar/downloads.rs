// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The downloads in the sidebar: what is running, live, over the newest that ended, in a panel that
//! grows up from the footer's button. Where no sidebar shows, the button opens them as a menu.

use browser_core::library::{retry, transfer_note};

use super::*;
use crate::library::view::{glyph_tile, tool};
use crate::library::{Row, Transfer, download_row, downloads as page};
use crate::menus::{more, shared::opens_here};
use crate::state::Layout;

const SHOWN: usize = 6;
/// The most of the window's height the panel takes before its list scrolls, what a short window
/// keeps for the rest of the sidebar, and what of the panel is not list.
const SHARE: f32 = 0.48;
const LEAVES: f32 = 340.0;
const REST: f32 = 44.0;
const TILE: f32 = 28.0;
const TOOL: f32 = 22.0;

impl State {
    /// Whether the sidebar is on screen, docked or slid in.
    pub fn sidebar_shows(&self) -> bool {
        self.layout == Layout::Sidebar && (self.sidebar || self.bar.peek.open)
    }

    pub fn press_downloads(&mut self, tx: &mut Tx) {
        if !self.sidebar_shows() {
            return more::downloads(self, tx);
        }
        self.bar.contents.downloads ^= true;
        if self.still() {
            tx.instant();
        }
    }
}

pub fn panel(s: &State, p: &Palette) -> Option<El> {
    if !s.bar.contents.downloads {
        return None;
    }
    let saved = s.saved_downloads();
    let high = s.size().map_or(800.0, |[_, h]| h);
    let mut list = col().key("sidebar-downloads-list").role("list").w_full().gap(space::S1).max_h(((high * SHARE).min(high - LEAVES) - REST).round());
    list = list.scroll(ScrollSpec::default()).children(s.transfers().map(|t| running(t, p))).children(saved.iter().take(SHOWN).map(|d| ended(s, d, p)));
    if saved.is_empty() && s.transfers().next().is_none() {
        list = list.child(row().w_full().h(52.0).center().child(text("No downloads yet").font(type_::BODY).color(p.ink_quiet)));
    }
    let all = row()
        .key("downloads-all")
        .role("button")
        .label("Show Downloads")
        .focusable(true)
        .grow(1.0)
        .h(size::BUTTON - 2.0)
        .px(space::S3)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.press)
        .child(text("Show Downloads").font(type_::LABEL).color(p.ink));
    let foot = row()
        .w_full()
        .gap(space::S1)
        .center_y()
        .child(all.on_press(|s: &mut State, tx: &mut Tx| crate::views::run_command(s, Command::ShowDownloads, tx)))
        .child(button("downloads-folder", "folder-open", "Open Downloads Folder", p).on_press(|_: &mut State| more::open_downloads_folder()));
    Some(
        col()
            .key("sidebar-downloads")
            .role("group")
            .label("Downloads")
            .mx(space::S4)
            .mt(space::S2)
            .mb(space::S2)
            .padding(space::S2)
            .gap(space::S1)
            .radius(radius::row())
            .fill(p.tile)
            .transition(grown(Edge::Top, s.still()))
            .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                let closes = ev.key == Key::Escape;
                if closes {
                    s.press_downloads(tx);
                    tx.focus("downloads-button", true);
                }
                closes
            })
            .child(list)
            .child(foot),
    )
}

fn file(key: String, name: &str, lead: El, words: El, p: &Palette) -> El {
    row()
        .key(key)
        .role("listitem")
        .label(name.to_owned())
        .hover_group()
        .w_full()
        .min_h(44.0)
        .px(space::S3)
        .py(space::S2)
        .gap(space::S4)
        .radius(radius::inside(radius::row(), space::S2))
        .center_y()
        .hover_fill(p.hover)
        .child(lead)
        .child(words.grow(1.0).shrink().min_w(0.0))
}

fn title_of(name: &str, p: &Palette) -> El {
    text(name.to_owned()).font(type_::STRONG.lh(17.0)).color(p.ink).truncate_middle().tip_cut(name)
}

fn sign(name: &str, p: &Palette) -> El {
    glyph_tile(crate::icons::known(browser_core::glyphs::file_glyph(name)).unwrap_or("file"), TILE, p)
}

fn running(t: &Transfer, p: &Palette) -> El {
    let (serial, name) = (t.serial, t.name());
    let (icon, label) = if t.paused { ("play", "Resume") } else { ("pause", "Pause") };
    let hold = crate::native::PAUSES.then(|| tool(format!("pause-{serial}"), icon, label, p, move |s, _| s.pause_or_resume(serial)).size(TOOL, TOOL));
    let cancel = tool(format!("cancel-{serial}"), "close", "Cancel download", p, move |s, _| s.cancel_transfer(serial)).size(TOOL, TOOL);
    let head = row().w_full().center_y().child(title_of(&name, p).grow(1.0).shrink().min_w(0.0)).children(hold).child(cancel);
    let note = text(transfer_note(t.done, t.total, t.paused)).font(type_::NOTE.lh(15.0)).color(p.ink_quiet).truncate();
    let words = col().gap(3.0).child(head).children(page::bar(t, "sidebar-saved", 3.0, p)).child(note);
    file(format!("transfer-{serial}-row"), &name, sign(&name, p), words, p)
}

/// A download that ended. One Tarn warns of stands on the opaque fill and in the fixed colours of
/// security surfaces, its words in full below its name and button.
fn ended(s: &State, d: &store::Download, p: &Palette) -> El {
    let item = download_row(d, String::new());
    let Row::Download { name, note, warns, missing, .. } = &item else { return el() };
    let (id, again, secure) = (d.id, retry(d).is_some(), s.secure_palette());
    let guarded = *warns && !again;
    let p = if guarded { &secure } else { p };
    let note = text(note.clone()).font(type_::NOTE.lh(15.0)).color(if *warns { p.danger } else { p.ink_quiet });
    let forget = tool(format!("forget-{id}"), "close", "Remove from list", p, move |s, _| s.remove_download(id));
    let lead =
        el().child(sign(name, p)).child(forget.size(18.0, 18.0).absolute(-6.0, -6.0).fill(secure.float).border(0.5, secure.card_edge).group_opacity(0.0, 1.0));
    let path = std::path::PathBuf::from(&d.path);
    let show = move |_: &mut State, _: &mut Tx| crate::native::reveal_in_finder(&path);
    let shows = !missing && !again;
    let act = if again {
        let failed = d.clone();
        Some(tool(format!("retry-{id}"), "reload", "Try Again", p, move |s, _| s.retry_download(&failed)))
    } else {
        shows.then(|| tool(format!("reveal-{id}"), "folder-open", crate::native::SHOW_FILE, p, show.clone()))
    };
    let act = act.map(|act| act.size(TOOL, TOOL));
    let key = format!("download-{id}-row");
    let title = title_of(name, p);
    let r = if guarded {
        let head = row().w_full().gap(space::S2).center_y().child(title.grow(1.0).shrink().min_w(0.0)).children(act);
        file(key.clone(), name, lead, col().gap(space::S1).child(head).child(note.wrap()), p).fill(secure.float)
    } else {
        file(key.clone(), name, lead, col().child(title).child(note.truncate()), p).children(act)
    };
    let r = opens_here(s, if shows { r.on_press(show) } else { r }, &key, move |s, at, tx| more::download(s, id, at, tx));
    page::drags_out(if page::gone(&item) { r.opacity(0.6) } else { r }, d)
}

impl State {
    /// Downloads in the open panel, for the headless `--snap` scenes.
    pub fn demo_downloads(&mut self, files: &[(&str, u64, &str)]) {
        self.demo_library();
        self.bar.contents.downloads = true;
        self.clear_downloads();
        self.toast = None;
        if files.is_empty() {
            return self.library.transfers.clear();
        }
        let (Some(dir), Some((private, profile))) = (crate::own::data_dir(), self.model.profile()) else { return };
        for (i, (name, size, state)) in files.iter().enumerate() {
            let path = dir.join(name);
            std::fs::File::create(&path).and_then(|f| f.set_len(*size)).ok();
            let at = crate::state::now() - 60_000 * i as i64;
            self.core.store(private).add_download(profile, "https://files.example/x", &path.to_string_lossy(), state, at).ok();
        }
    }
}

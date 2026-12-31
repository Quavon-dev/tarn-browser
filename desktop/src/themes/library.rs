// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user does with themes, search bar effects and backdrops: choosing, adding, editing and
//! removing them. A theme is fetched only after a click, through `net::Net` (threat model S29).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};

use browser_core::extensions::install::{StoreContext, StoreSheet, StoreToken};
use browser_core::tabs::TabKey;
use browser_core::theme::{self, Origin, Scheme, Source, ThemeRef};
use browser_core::theme_fetch::{self as fetch, Download, Item, Pending, Release, StoreOffer};
use browser_core::theme_library::{self as library, Card};
use rune::{FileDialogOptions, TextEdit, Tx};
use shield::catalog::Index;
use store::Id;

use crate::settings::small::Behind;
use crate::state::{Section, State, Theme, now};

/// What is being asked of GitHub, so only its own button says so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Asking {
    Catalog,
    Theme(Id),
    Install,
}

enum Answer {
    Github(Result<Download, String>, Option<Id>),
    Catalog(Result<Index, String>),
    Official(Box<Item>, Option<Id>, Result<(String, String), String>),
}

/// What a file from the user holds.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Theme,
    Effect,
    Backdrop,
}

/// A theme, the size of its picture and the backdrop drawn for it.
type Picture = ((ThemeRef, u32, u32), Behind);

#[derive(Default)]
pub struct Pane {
    pub cards: RefCell<Option<Rc<Vec<Card>>>>,
    pub pictures: RefCell<Vec<Picture>>,
    pub repo: TextEdit,
    pub asking: Option<Asking>,
    answers: Option<Receiver<Answer>>,
    /// A theme from GitHub, waiting for the user to confirm it.
    pub pending: Option<Pending>,
    /// The card whose details show; the theme in use until one is clicked.
    pub focused: Option<ThemeRef>,
    /// The theme open in the colour editor, and a field per colour.
    pub editing: Option<Id>,
    pub colours: Vec<(&'static str, TextEdit)>,
    /// Why the colour typed last was refused, and in which field.
    pub colour_error: Option<(usize, String)>,
    spare: TextEdit,
    /// The user's theme open in a text editor, its file and when that last changed.
    watch: Option<(Id, PathBuf, Option<SystemTime>)>,
    watched: Option<Instant>,
    /// The last result, and whether it is an error.
    pub message: Option<(bool, String)>,
    /// An Install in Tarn link from the theme gallery, waiting for the user to confirm it.
    pub offer: StoreSheet<StoreOffer>,
    awaiting: Option<(TabKey, String)>,
}

impl Pane {
    pub fn colour(&mut self, ix: usize) -> &mut TextEdit {
        if ix < self.colours.len() { &mut self.colours[ix].1 } else { &mut self.spare }
    }
}

const WATCH_EVERY: Duration = Duration::from_secs(1);

fn data_dir() -> PathBuf {
    crate::own::data_dir().unwrap_or_else(std::env::temp_dir)
}

pub fn catalog() -> Option<Index> {
    fetch::catalog_configured().then(|| fetch::cached_catalog(&data_dir().join("catalog-themes"))).flatten()
}

/// Makes `dir`, readable by the user only.
fn private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn open_in_text_editor(path: &Path) -> std::io::Result<()> {
    let mut editor = if cfg!(target_os = "macos") {
        let mut open = std::process::Command::new("/usr/bin/open");
        open.arg("-t");
        open
    } else if cfg!(windows) {
        std::process::Command::new("notepad.exe")
    } else {
        std::process::Command::new("xdg-open")
    };
    editor.arg(path).spawn().map(drop)
}

impl State {
    /// Reads withdrawals again and learns the themes' state at launch; Shift held then starts this
    /// run in Tarn's own theme.
    pub fn load_themes(&mut self) {
        self.themes.safe = crate::native::shift_held();
        self.themes.keys_due = cfg!(target_os = "linux").then_some(0);
        let disk = &self.core.disk;
        fetch::merge_cached_catalog(disk, &data_dir().join("catalog-themes"));
        library::remember_withdrawn_repos(disk);
        self.theme_changed();
    }

    /// Starts this run in Tarn's own theme when `shift` is held as the first window has the keyboard;
    /// pages that loaded with the theme's website styles load again without them.
    pub fn poll_launch_keys(&mut self, shift: bool) -> bool {
        let Some(left) = self.themes.keys_due.filter(|left| *left > 0) else { return false };
        self.themes.keys_due = (!shift && left > 1).then_some(left - 1);
        if shift {
            self.themes.safe = true;
            self.theme_changed();
            self.pages.values().for_each(|page| page.reload());
        }
        shift
    }

    /// Takes the withdrawn themes of the filter bundle that was just installed.
    pub fn note_withdrawn(&mut self, withdrawn: &shield::revocations::Revocations) {
        if library::merge_revocations(&self.core.disk, withdrawn) {
            self.theme_changed();
        }
    }

    pub fn theme_cards(&self) -> Rc<Vec<Card>> {
        self.themes.pane.cards.borrow_mut().get_or_insert_with(|| Rc::new(library::cards(&self.core.disk))).clone()
    }

    /// What lies behind the drawing of a theme's window, `w` by `h`.
    pub fn theme_picture(&self, c: &Card, w: f32, h: f32) -> Behind {
        let key = (c.id.clone(), w as u32, h as u32);
        if let Some((_, picture)) = self.themes.pane.pictures.borrow().iter().find(|(k, _)| *k == key) {
            return picture.clone();
        }
        let picture = crate::settings::small::behind(self, c, w, h);
        self.themes.pane.pictures.borrow_mut().push((key, picture.clone()));
        picture
    }

    fn report(&mut self, result: Result<(), String>, done: &str) {
        self.themes.pane.message = match result {
            Ok(()) => (!done.is_empty()).then(|| (false, done.to_owned())),
            Err(e) => Some((true, e)),
        };
        self.theme_changed();
    }

    /// Saves one of the look's choices; only a failure is worth a word.
    pub fn save_look(&mut self, save: impl FnOnce(&store::Store) -> Result<(), String>) {
        let saved = save(&self.core.disk);
        self.report(saved, "");
    }

    /// Uses `id` in the appearance it is made for, and shows that appearance when the user fixed
    /// the other one.
    pub fn choose_theme(&mut self, id: ThemeRef, scheme: Scheme) {
        let saved = library::choose(&self.core.disk, id.clone(), scheme);
        self.themes.pane.focused = Some(id);
        let fits = if scheme == Scheme::Dark { Theme::Dark } else { Theme::Light };
        let waits = self.theme == Theme::System && (scheme == Scheme::Dark) != self.drawn_dark.get();
        if self.theme != Theme::System {
            self.theme = fits;
        }
        let when = if scheme == Scheme::Dark { "Shows while the system is in dark appearance." } else { "Shows while the system is in light appearance." };
        self.report(saved, if waits { when } else { "" });
    }

    pub fn add_css(&mut self, kind: Kind, css: Result<String, String>) {
        let disk = &self.core.disk;
        let added = css.and_then(|css| match kind {
            // The core puts a new theme in the slot of its appearance only once the two are apart.
            Kind::Theme => theme::held(&css).and_then(|()| library::set_match_system(disk, true)).and_then(|()| library::add(disk, &css, now())).map(Some),
            Kind::Effect => library::add_effect(disk, &css, now()).map(|_| None),
            Kind::Backdrop => library::add_backdrop(disk, &css, now()).map(|_| None),
        });
        match added {
            Ok(Some(id)) => {
                let light = disk.theme(id).ok().flatten().is_some_and(|t| t.scheme == "light");
                self.choose_theme(ThemeRef::Stored(id), if light { Scheme::Light } else { Scheme::Dark });
                self.themes.pane.message = Some((false, "Added. Its website styles stay off until you turn them on.".into()));
            }
            Ok(None) => self.report(Ok(()), "Added."),
            Err(e) => self.report(Err(e), ""),
        }
    }

    pub fn add_file(&mut self, kind: Kind, tx: &mut Tx) {
        let title = match kind {
            Kind::Theme => "Add Theme",
            Kind::Effect => "Add Search Bar Effect",
            Kind::Backdrop => "Add Backdrop",
        };
        let options = FileDialogOptions { title: title.into(), filters: vec![("CSS".into(), vec!["css".into()])], ..Default::default() };
        tx.open_file(options, move |s: &mut State, picked, _| {
            if let Some(path) = s.picked_file(picked) {
                s.add_css(kind, library::read_file(&path));
                s.open_settings(Section::Themes);
            }
        });
    }

    pub fn paste_theme(&mut self, tx: &mut Tx) {
        tx.read_clipboard(|s: &mut State, held, _| {
            let css = Some(held.text().to_owned()).filter(|t| !t.trim().is_empty()).ok_or_else(|| "The clipboard holds no text.".to_owned());
            s.add_css(Kind::Theme, css);
        });
    }

    pub fn save_theme(&mut self, id: ThemeRef, name: &str, tx: &mut Tx) {
        let css = match library::exportable(&self.core.disk, &id) {
            Ok(css) => css,
            Err(e) => return self.report(Err(e), ""),
        };
        let name: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
        let options = FileDialogOptions { title: "Save Theme".into(), file_name: Some(format!("{}.css", name.trim())), ..Default::default() };
        tx.save_file(options, move |s: &mut State, picked, _| {
            let Some(path) = s.picked_file(picked) else { return };
            s.report(std::fs::write(&path, &css).map_err(|e| format!("The theme could not be saved: {e}")), "Saved.");
        });
    }

    pub fn duplicate_theme(&mut self, id: &ThemeRef) {
        match library::duplicate(&self.core.disk, id, now()) {
            Ok(copy) => {
                let light = self.core.disk.theme(copy).ok().flatten().is_some_and(|t| t.scheme == "light");
                self.choose_theme(ThemeRef::Stored(copy), if light { Scheme::Light } else { Scheme::Dark });
                self.edit_colours(copy);
                self.themes.pane.message = Some((false, "Copied. Edit its colours below, or its CSS in a text editor.".into()));
            }
            Err(e) => self.report(Err(e), ""),
        }
    }

    /// The colours of one of the user's own themes, as stored.
    pub fn own_colours(&self, id: Id) -> Vec<(&'static str, u32)> {
        let parsed = self.core.disk.theme(id).ok().flatten().and_then(|row| theme::parse(&row.css, Source::Yours).ok());
        parsed.map(|p| theme::editable_colors(&p.tokens)).unwrap_or_default()
    }

    pub fn edit_colours(&mut self, id: Id) {
        if self.themes.pane.editing != Some(id) {
            self.settings_open.retain(|open| !theme::COLOR_GROUPS.iter().any(|(title, _)| title == open));
            self.settings_open.insert(theme::COLOR_GROUPS[0].0);
        }
        self.themes.pane.colours = self.own_colours(id).into_iter().map(|(name, colour)| (name, TextEdit::new(library::hex(colour)))).collect();
        self.themes.pane.editing = Some(id);
        self.themes.pane.colour_error = None;
    }

    /// Saves the colour typed in field `ix`; the field then shows what the theme holds.
    pub fn save_colour(&mut self, ix: usize) {
        let (Some(id), Some((name, edit))) = (self.themes.pane.editing, self.themes.pane.colours.get(ix)) else { return };
        let (name, typed) = (*name, edit.text.trim().to_owned());
        let stored = self.own_colours(id).into_iter().find(|(n, _)| *n == name).map(|(_, c)| library::hex(c));
        if stored.is_some_and(|c| c.eq_ignore_ascii_case(&typed)) {
            self.themes.pane.colour_error.take_if(|(at, _)| *at == ix);
            return;
        }
        match theme::set_color(&self.core.disk, id, name, &typed, now()) {
            Ok(()) => {
                self.edit_colours(id);
                self.report(Ok(()), "");
            }
            Err(why) => self.themes.pane.colour_error = Some((ix, why)),
        }
    }

    /// Opens the theme's CSS in the system's text editor and shows what is saved there.
    pub fn edit_css(&mut self, id: Id) {
        let Some(row) = self.core.disk.theme(id).ok().flatten() else { return };
        let dir = data_dir().join("Themes");
        let path = dir.join(format!("{id}.css"));
        if let Err(e) = private_dir(&dir).and_then(|()| std::fs::write(&path, &row.css)).and_then(|()| open_in_text_editor(&path)) {
            self.themes.pane.message = Some((true, format!("The theme could not be opened in a text editor: {e}")));
            return;
        }
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        self.themes.pane.watch = Some((id, path, changed));
        self.themes.pane.message = Some((false, "What you save in the text editor shows here at once.".into()));
    }

    fn reload_css(&mut self) {
        let Some((id, path, seen)) = self.themes.pane.watch.clone() else { return };
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if changed == seen {
            return;
        }
        self.themes.pane.watch = Some((id, path.clone(), changed));
        let saved = library::read_file(&path).and_then(|css| theme::save(&self.core.disk, id, "yours", &css, Origin::default(), now()).map(drop));
        if self.themes.pane.editing == Some(id) {
            self.edit_colours(id);
        }
        self.report(saved, "Reloaded from the text editor.");
    }

    pub fn remove_theme(&mut self, id: Id) {
        let pane = &mut self.themes.pane;
        pane.watch.take_if(|(w, ..)| *w == id);
        pane.editing.take_if(|e| *e == id);
        pane.focused = None;
        let removed = library::remove(&self.core.disk, id);
        std::fs::remove_file(data_dir().join("Themes").join(format!("{id}.css"))).ok();
        // Spaces that showed it are back on Default.
        self.each_window(|s| {
            s.model.reload_spaces(&s.core);
            s.sync();
        });
        self.report(removed, "Removed.");
    }

    pub fn reset_look(&mut self) {
        let reset = library::reset(&self.core.disk);
        browser_core::prefs::set_accent_choice(&self.core.disk, 0);
        library::set_backdrop_choice(&self.core.disk, library::BackdropChoice::Theme).ok();
        library::set_effect_choice(&self.core.disk, library::EffectChoice::Theme).ok();
        library::set_liquid_clear(&self.core.disk, false).ok();
        self.theme = Theme::System;
        self.themes.pane.focused = None;
        self.report(reset, "Tarn looks as it did when new.");
    }

    fn may_download(&mut self) -> bool {
        let on = fetch::downloads_on(&self.core.disk);
        if !on {
            self.themes.pane.message = Some((true, "Theme and extension downloads are off in Privacy & Shield › Connections Tarn makes.".into()));
        }
        on && self.themes.pane.asking.is_none()
    }

    /// Runs `work` on a thread of its own; `poll_themes` takes its answer.
    fn ask_github(&mut self, asking: Asking, work: impl FnOnce(&crate::net::Net) -> Answer + Send + 'static) {
        let (send, answers) = channel();
        let wake = self.engine.waker.clone();
        self.themes.pane.asking = Some(asking);
        self.themes.pane.answers = Some(answers);
        self.themes.pane.message = Some((false, "Asking GitHub…".into()));
        std::thread::spawn(move || {
            send.send(work(&crate::net::Net::new())).ok();
            if let Some(wake) = wake {
                wake();
            }
        });
    }

    /// Asks for the theme of the repository typed in the field.
    pub fn fetch_repo(&mut self) {
        let named = self.themes.pane.repo.text.trim().to_owned();
        if named.is_empty() {
            self.themes.pane.message = Some((true, "Enter a repository.".into()));
        } else if self.may_download() {
            self.themes.pane.pending = None;
            self.ask_github(Asking::Install, move |net| Answer::Github(fetch::fetch_theme(net, Release::Named(&named)), None));
        }
    }

    pub fn check_theme(&mut self, id: Id, repo: u64) {
        if self.may_download() {
            self.themes.pane.pending = None;
            self.ask_github(Asking::Theme(id), move |net| Answer::Github(fetch::fetch_theme(net, Release::Newest(repo)), Some(id)));
        }
    }

    pub fn fetch_theme_catalog(&mut self) {
        if !self.may_download() {
            return;
        }
        let (last, at) = (fetch::last_catalog(&self.core.disk), (now() / 1000) as u64);
        self.ask_github(Asking::Catalog, move |net| Answer::Catalog(fetch::fetch_catalog(net, &data_dir().join("catalog-themes"), last, at)));
    }

    pub fn install_theme_item(&mut self, item: Item, existing: Option<Id>) {
        if self.may_download() {
            self.ask_github(Asking::Install, move |net| {
                let css = fetch::fetch_official(net, &item);
                Answer::Official(Box::new(item), existing, css)
            });
        }
    }

    pub fn confirm_pending(&mut self) {
        let Some(p) = self.themes.pane.pending.take() else { return };
        let done = if p.existing.is_some() { "Updated." } else { "Installed. Its website styles stay off until you turn them on." };
        self.installed(fetch::confirm(&self.core.disk, &p, now()), done);
    }

    /// Uses a theme that is new, the one that comes with its scheme, and says `done`.
    fn installed(&mut self, result: Result<(Id, Option<Scheme>), String>, done: &str) {
        match result {
            Ok((id, Some(scheme))) => {
                self.choose_theme(ThemeRef::Stored(id), scheme);
                self.themes.pane.message = Some((false, done.to_owned()));
            }
            Ok(_) => self.report(Ok(()), done),
            Err(e) => self.report(Err(e), ""),
        }
    }

    fn answered(&mut self, answer: Answer) {
        let waiting = self.themes.pane.awaiting.take();
        match answer {
            Answer::Github(result, existing) => match fetch::pending(&self.core.disk, result, existing) {
                Ok(pending) => (self.themes.pane.pending, self.themes.pane.message) = (Some(pending), None),
                Err(message) => self.themes.pane.message = Some(message),
            },
            Answer::Catalog(Ok(index)) => {
                if fetch::catalog_fetched(&self.core.disk, &index) {
                    self.theme_changed();
                }
                self.themes.pane.message = None;
                if let Some((tab, id)) = waiting
                    && let Err(why) = self.show_offer(tab, &id)
                {
                    self.themes.pane.message = Some((true, why));
                }
            }
            Answer::Catalog(Err(e)) => self.themes.pane.message = Some((true, e)),
            Answer::Official(item, existing, css) => {
                let saved = fetch::save_official(&self.core.disk, &item, existing, css, now());
                self.installed(saved, if existing.is_some() { "Updated." } else { "Installed." });
            }
        }
    }

    /// What themes wait for: GitHub's answer, a save in the text editor, and the appearance the
    /// website styles belong to. True when something to draw changed.
    pub fn poll_themes(&mut self) -> bool {
        self.follow_theme();
        let answer = self.themes.pane.answers.as_ref().and_then(|a| a.try_recv().ok());
        let answered = answer.is_some();
        if let Some(answer) = answer {
            (self.themes.pane.asking, self.themes.pane.answers) = (None, None);
            self.answered(answer);
        }
        if !self.settings_open() {
            self.themes.pane.watch = None;
        } else if self.themes.pane.watch.is_some() && self.themes.pane.watched.is_none_or(|at| at.elapsed() >= WATCH_EVERY) {
            self.themes.pane.watched = Some(Instant::now());
            self.reload_css();
        }
        answered
    }

    fn offer_context(&self, tab: TabKey) -> StoreContext {
        let page = self.pages.get(&tab).and_then(|p| p.url());
        let profile = self.profile_of(tab).filter(|p| self.model.profile() == Some(*p));
        let allowed = profile.is_some_and(|(private, id)| self.core.store_link_allowed(private, id, page.as_ref(), engine::tarn_ext::THEME_STORE_URL));
        StoreContext {
            allowed,
            configured: fetch::catalog_configured(),
            downloads: fetch::downloads_on(&self.core.disk),
            busy: self.themes.pane.asking.is_some(),
        }
    }

    fn show_offer(&mut self, tab: TabKey, id: &str) -> Result<(), String> {
        let offer = fetch::store_step(&self.core.disk, id, self.offer_context(tab), catalog().as_ref(), (now() / 1000) as u64)?;
        self.themes.pane.offer.show(tab, offer, Instant::now());
        self.came_forward();
        Ok(())
    }

    /// Install in Tarn on themes.tarnbrowser.com: asks in Settings, and makes no request itself.
    pub fn offer_theme(&mut self, tab: TabKey, id: &str) {
        match self.show_offer(tab, id) {
            Ok(()) => self.open_settings(Section::Themes),
            Err(why) => self.hold_warning(why),
        }
    }

    pub fn theme_offer_guarded(&self) -> bool {
        self.themes.pane.offer.shown().is_some_and(|o| self.waits(o.shown))
    }

    /// The button takes a click only once the sheet stood for a moment, and everything is checked
    /// again then.
    pub fn confirm_offer(&mut self, token: &StoreToken) {
        if self.theme_offer_guarded() {
            return;
        }
        let Some(offer) = self.themes.pane.offer.take(token, Instant::now()) else { return };
        let context = self.offer_context(offer.tab);
        match fetch::store_confirm(&self.core.disk, &offer.entry, context, catalog().as_ref(), (now() / 1000) as u64) {
            Ok(StoreOffer::Listed(item)) => {
                let existing = fetch::installed_official(&self.core.disk, &item);
                self.install_theme_item(item, existing);
            }
            Ok(StoreOffer::Unlisted(id)) => {
                self.fetch_theme_catalog();
                if self.themes.pane.asking.is_some() {
                    self.themes.pane.awaiting = Some((offer.tab, id));
                }
            }
            Err(why) => self.themes.pane.message = Some((true, why)),
        }
    }
}

/// The themes the space in front can show in place of the one chosen in Settings.
pub fn space_menu(s: &mut State, tx: &mut Tx) {
    use crate::menus::{Entry, Item, open};
    let Some(space) = s.model.current_space().filter(|sp| !sp.private).cloned() else {
        return s.show_toast("A private space keeps the theme chosen in Settings");
    };
    let pick = library::space_pick(Some(&space));
    let choices = library::space_choices(&s.core.disk);
    let mut entries = vec![Entry::Header(format!("Theme of {}", space.space.name))];
    entries.extend(choices.iter().enumerate().map(|(i, (id, name))| Entry::Item(Item::new(i.to_string(), name.clone()).checked(*id == pick))));
    let (anchor, side, align) = crate::spaces::anchor(s);
    open(s, tx, anchor, side, align, 240.0, entries, move |s, picked, _| {
        let Some((id, _)) = picked.parse::<usize>().ok().and_then(|i| choices.get(i)) else { return };
        if s.core.disk.set_space_theme(space.space.id, id.as_ref().map(ThemeRef::key).as_deref()).is_err() {
            return s.hold_warning("The theme could not be saved");
        }
        s.each_window(|s| {
            s.model.reload_spaces(&s.core);
            s.sync();
        });
    });
}

impl State {
    /// The palette's steps through backdrops, effects and the glass.
    pub fn step_look(&mut self, c: crate::keys::Command) {
        use crate::keys::Command;
        let disk = &self.core.disk;
        let name = |rows: Vec<library::EffectRow>, id: Id| rows.into_iter().find(|r| r.id == id).map_or_else(|| "Installed".to_owned(), |r| r.name);
        let done = match c {
            Command::NextBackdrop => library::next_backdrop(disk).map(|b| match b {
                library::BackdropChoice::Lake => "Backdrop: Lake".to_owned(),
                library::BackdropChoice::Theme => "Backdrop: From theme".to_owned(),
                library::BackdropChoice::None => "Backdrop: None".to_owned(),
                library::BackdropChoice::Installed(id) => format!("Backdrop: {}", name(library::backdrop_rows(disk), id)),
            }),
            Command::NextEffect => library::next_effect(disk).map(|e| match e {
                library::EffectChoice::Theme => "Search bar effect: From theme".to_owned(),
                library::EffectChoice::None => "Search bar effect: None".to_owned(),
                library::EffectChoice::Installed(id) => format!("Search bar effect: {}", name(library::effect_rows(disk), id)),
            }),
            Command::LiquidGlass => {
                let on = !library::glass_on(disk);
                library::set_glass_on(disk, on).map(|()| if on { "Liquid Glass on" } else { "Liquid Glass off" }.to_owned())
            }
            _ => {
                let clear = !library::LIQUID_CLEAR.on(disk);
                library::set_liquid_clear(disk, clear).map(|()| if clear { "Clear glass" } else { "Frosted glass" }.to_owned())
            }
        };
        self.theme_changed();
        match done {
            Ok(said) => self.show_toast(said),
            Err(why) => self.warn(why),
        }
    }
}

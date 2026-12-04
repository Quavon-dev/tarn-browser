// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use browser_core::theme::{self, Origin, Scheme, Selection, Source, ThemeRef};
use browser_core::theme_fetch::{self as fetch, Pending, Release};
use browser_core::theme_library::{self as library, BackdropChoice, Card, EffectChoice, hex, read_file as read_theme_file};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px, rgba,
};
use store::Id;
use ui::controls::{Depth, button, field, group, note, radio, row, section, secure_button, swatch, switch_row, tab_stop, wide_row};
use ui::motion::hover_fill;
use ui::text::bounded_title;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{Secure, TEXT_SMALL, Theme};

use ui::controls::text_block;
use ui::text::OneLine;

use super::{SettingsWindow, label};

type Add = fn(&store::Store, &str, i64) -> Result<Id, String>;

/// A list of installable files of one kind, as Settings › Appearance shows effects and backdrops.
struct Installable<C> {
    key: &'static str,
    title: &'static str,
    noun: &'static str,
    theme: (C, &'static str),
    none: (C, &'static str),
    installed: fn(Id) -> C,
    chosen: C,
    rows: Vec<library::EffectRow>,
    notice: Option<String>,
    note: &'static str,
    choose: fn(&store::Store, C) -> Result<(), String>,
    remove: fn(&store::Store, Id) -> Result<(), String>,
}

/// The colour editor's theme, one field per colour, and their subscriptions.
type ColorEditor = (Id, Vec<(&'static str, Entity<TextInput>)>, Vec<Subscription>);
/// Cards cached for a pane revision and theme generation.
type Cards = ((u32, u32), Rc<Vec<Card>>);

/// Which Check for Updates is running, so only its button spins.
#[derive(Clone, Copy, PartialEq)]
enum Check {
    Catalog,
    Theme(Id),
}

pub(super) struct Pane {
    /// The official theme index, fetched or cached; `None` while this build has no catalog key.
    catalog: Option<shield::catalog::Index>,
    repo: Entity<TextInput>,
    busy: bool,
    checking: Option<Check>,
    pending: Option<Pending>,
    focused: Option<ThemeRef>,
    colors: Option<ColorEditor>,
    /// The user's theme open in a text editor, its file and the time it was last read.
    watch: Option<(Id, PathBuf, Option<SystemTime>)>,
    message: Option<(bool, String)>,
    awaiting: Option<(crate::browser::TabKey, String)>,
    revision: u32,
    cards: RefCell<Option<Cards>>,
    clearness_track: Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    _repo_submit: Subscription,
}

impl Pane {
    pub(super) fn drop_awaiting(&mut self) {
        self.awaiting = None;
    }

    pub(super) fn new(cx: &mut Context<SettingsWindow>) -> Pane {
        let repo = cx.new(|cx| TextInput::new("owner/repository or a github.com address", cx).tab_stop());
        let repo_submit = cx.subscribe(&repo, |this: &mut SettingsWindow, repo, event, cx| {
            if matches!(event, TextInputEvent::Submit) {
                let input = repo.read(cx).text().trim().to_owned();
                this.fetch_github(Some(input), None, cx);
            }
        });
        Pane {
            catalog: crate::themes::catalog_configured().then(crate::themes::cached_catalog).flatten(),
            repo,
            clearness_track: Rc::default(),
            busy: false,
            checking: None,
            pending: None,
            focused: None,
            colors: None,
            watch: None,
            message: None,
            awaiting: None,
            revision: 0,
            cards: RefCell::default(),
            _repo_submit: repo_submit,
        }
    }
}

/// Where a theme came from, in the fixed security palette and the system font, so no theme can
/// make "Unverified" look like "Official" (threat model S29).
fn badge_line(text: String) -> gpui::Div {
    div().text_size(px(TEXT_SMALL)).text_color(Secure::muted()).font_family(ui::theme::SYSTEM_FONT).one_line(text)
}

#[cfg(target_os = "macos")]
fn open_in_text_editor(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("/usr/bin/open").arg("-t").arg(path).spawn().map(drop)
}

#[cfg(windows)]
fn open_in_text_editor(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("notepad.exe").arg(path).spawn().map(drop)
}

/// Creates `dir` readable by the user only.
fn private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn themes_dir() -> PathBuf {
    crate::browser::data_dir().join("Themes")
}

impl SettingsWindow {
    fn cards(&self, cx: &Context<Self>) -> Rc<Vec<Card>> {
        let key = (self.appearance.revision, Theme::generation());
        if let Some((k, cards)) = self.appearance.cards.borrow().as_ref()
            && *k == key
        {
            return cards.clone();
        }
        let cards = library::cards(&crate::shared::core(cx).disk);
        let cards = Rc::new(cards);
        *self.appearance.cards.borrow_mut() = Some((key, cards.clone()));
        cards
    }

    /// Applies the stored choice everywhere after a theme or selection changed.
    fn theme_changed(&mut self, cx: &mut Context<Self>) {
        self.appearance.revision += 1;
        crate::themes::changed(cx);
        cx.notify();
    }

    fn report(&mut self, result: Result<(), String>, done: &str, cx: &mut Context<Self>) {
        self.appearance.message = Some(match result {
            Ok(()) => (false, done.to_owned()),
            Err(e) => (true, e),
        });
        self.theme_changed(cx);
    }

    fn select_theme(&mut self, id: ThemeRef, scheme: Scheme, cx: &mut Context<Self>) {
        let core = crate::shared::core(cx);
        let mut selection = Selection::load(&core.disk);
        if selection.match_system && scheme == Scheme::Light {
            selection.light = id.clone();
        } else {
            selection.dark = id.clone();
        }
        self.appearance.focused = Some(id);
        self.appearance.message = None;
        let saved = selection.save(&core.disk).map_err(|e| e.to_string());
        self.report(saved, "", cx);
        self.appearance.message = None;
    }

    fn add_theme(&mut self, css: Result<String, String>, cx: &mut Context<Self>) {
        let core = crate::shared::core(cx);
        let added = css.and_then(|css| library::add(&core.disk, &css, browser_core::now()));
        match added {
            Ok(id) => {
                let scheme = core.disk.theme(id).ok().flatten().map_or(Scheme::Dark, |t| if t.scheme == "light" { Scheme::Light } else { Scheme::Dark });
                self.select_theme(ThemeRef::Stored(id), scheme, cx);
                self.appearance.message = Some((false, "Added. Its website styles stay off until you turn them on below.".to_owned()));
            }
            Err(e) => self.report(Err(e), "", cx),
        }
    }

    /// Asks GitHub for a theme, off the main thread, after a click; the answer waits for
    /// confirmation in `Pending`.
    fn fetch_github(&mut self, named: Option<String>, existing: Option<(Id, u64)>, cx: &mut Context<Self>) {
        if self.appearance.busy || !self.downloads_allowed(cx) {
            return;
        }
        self.set_busy(true, cx);
        self.appearance.checking = existing.map(|(id, _)| Check::Theme(id));
        self.appearance.pending = None;
        self.appearance.message = Some((false, "Asking GitHub\u{2026}".to_owned()));
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let net = crate::ext_sources::Net::new();
            match (&named, existing) {
                (Some(input), _) => fetch::fetch_theme(&net, Release::Named(input)),
                (None, Some((_, repo_id))) => fetch::fetch_theme(&net, Release::Newest(repo_id)),
                (None, None) => Err("Enter a repository.".to_owned()),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.fetched(result, existing.map(|(id, _)| id), cx)).ok();
        })
        .detach();
    }

    fn fetched(&mut self, result: Result<fetch::Download, String>, existing: Option<Id>, cx: &mut Context<Self>) {
        self.set_busy(false, cx);
        let core = crate::shared::core(cx);
        match fetch::pending(&core.disk, result, existing) {
            Ok(pending) => {
                self.appearance.pending = Some(pending);
                self.appearance.message = None;
            }
            Err(message) => self.appearance.message = Some(message),
        }
        cx.notify();
    }

    fn downloads_allowed(&mut self, cx: &mut Context<Self>) -> bool {
        let core = crate::shared::core(cx);
        let on = fetch::downloads_on(&core.disk);
        if !on {
            self.appearance.message = Some((true, "Theme and extension downloads are off in Protection › Connections Tarn makes.".to_owned()));
            cx.notify();
        }
        on
    }

    fn fetch_official_catalog(&mut self, cx: &mut Context<Self>) {
        if self.appearance.busy || !self.downloads_allowed(cx) {
            return;
        }
        let core = crate::shared::core(cx);
        let last = fetch::last_catalog(&core.disk);
        let now = (browser_core::now() / 1000) as u64;
        self.set_busy(true, cx);
        self.appearance.checking = Some(Check::Catalog);
        self.appearance.message = Some((false, "Asking GitHub\u{2026}".to_owned()));
        cx.notify();
        let task =
            cx.background_executor().spawn(async move { fetch::fetch_catalog(&crate::ext_sources::Net::new(), &crate::themes::catalog_dir(), last, now) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.set_busy(false, cx);
                let core = crate::shared::core(cx);
                let awaiting = this.appearance.awaiting.take();
                match result {
                    Ok(index) => {
                        let grew = fetch::catalog_fetched(&core.disk, &index);
                        this.appearance.catalog = Some(index);
                        this.appearance.message = None;
                        if grew {
                            this.theme_changed(cx);
                        }
                        if let Some((tab, id)) = awaiting
                            && let Some(Err(why)) = this.browser.upgrade().map(|b| b.update(cx, |b, _| b.show_theme_offer(tab, &id)))
                        {
                            this.appearance.message = Some((true, why));
                        }
                    }
                    Err(e) => this.appearance.message = Some((true, e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn install_official(&mut self, entry: fetch::Item, existing: Option<Id>, cx: &mut Context<Self>) {
        if self.appearance.busy || !self.downloads_allowed(cx) {
            return;
        }
        self.set_busy(true, cx);
        cx.notify();
        let fetched = entry.clone();
        let task = cx.background_executor().spawn(async move { fetch::fetch_official(&crate::ext_sources::Net::new(), &fetched) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.set_busy(false, cx);
                let core = crate::shared::core(cx);
                match fetch::save_official(&core.disk, &entry, existing, result, browser_core::now()) {
                    Ok((id, Some(scheme))) => {
                        this.select_theme(ThemeRef::Stored(id), scheme, cx);
                        this.appearance.message = Some((false, "Installed.".to_owned()));
                    }
                    Ok(_) => this.report(Ok(()), if existing.is_some() { "Updated." } else { "Installed." }, cx),
                    Err(e) => this.report(Err(e), "", cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.appearance.busy = busy;
        self.appearance.checking = None;
        crate::shared::core(cx).themes.borrow_mut().store_busy = busy;
    }

    fn confirm_theme_offer(&mut self, token: &browser_core::extensions::install::StoreToken, cx: &mut Context<Self>) {
        if self.appearance.busy {
            self.appearance.message = Some((true, fetch::STORE_BUSY.to_owned()));
            return cx.notify();
        }
        let Some(result) = self.browser.upgrade().and_then(|b| b.update(cx, |b, _| b.take_theme_offer(token))) else { return };
        match result {
            Ok((_, fetch::StoreOffer::Listed(entry))) => {
                let existing = fetch::installed_official(&crate::shared::core(cx).disk, &entry);
                self.install_official(entry, existing, cx);
            }
            Ok((tab, fetch::StoreOffer::Unlisted(id))) => {
                self.appearance.awaiting = Some((tab, id));
                self.fetch_official_catalog(cx);
                if !self.appearance.busy {
                    self.appearance.awaiting = None;
                }
            }
            Err(why) => {
                self.appearance.message = Some((true, why));
                cx.notify();
            }
        }
    }

    pub(super) fn store_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (token, title, lines, label) = self.browser.upgrade()?.read(cx).theme_store_sheet()?;
        let mut card = ui::controls::secure_surface(Theme::radius_group())
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title));
        for line in lines {
            card = card.child(div().text_size(px(TEXT_SMALL)).text_color(Secure::muted()).child(SharedString::from(line)));
        }
        card = card.child(
            div()
                .flex()
                .gap_2()
                .child(secure_button("theme-store-confirm", label, true).on_click(cx.listener(move |this, _, _, cx| this.confirm_theme_offer(&token, cx))))
                .child(
                    secure_button("theme-store-cancel", "Cancel", false)
                        .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.cancel_theme_offer(cx)))),
                ),
        );
        Some(div().child(section("Confirm")).child(card).into_any_element())
    }

    /// The last check ended without an error.
    fn checked_well(&self) -> bool {
        !self.appearance.message.as_ref().is_some_and(|(error, _)| *error)
    }

    fn official_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::themes::catalog_configured() {
            return None;
        }
        let core = crate::shared::core(cx);
        let rows: Vec<_> = self
            .appearance
            .catalog
            .as_ref()
            .map(|c| fetch::official_rows(&core.disk, c))
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.existing.is_some())
            .collect();
        let official_installed = fetch::any_official(&core.disk);
        if rows.is_empty() && !official_installed {
            return None;
        }
        let mut list = group();
        if official_installed {
            list = list.child(
                row(true).child(text_block("Updates", "Tarn asks GitHub for the official list only when you click.")).child(
                    ui::controls::progress_button(
                        "theme-catalog",
                        "Check for Updates",
                        false,
                        self.appearance.checking == Some(Check::Catalog),
                        self.checked_well(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.fetch_official_catalog(cx))),
                ),
            );
        }
        for (ix, official) in rows.into_iter().enumerate() {
            let (entry, existing) = (official.entry, official.existing);
            list = list.child(
                row(ix == 0 && !official_installed).child(text_block(official.name, official.detail)).child(match official.action {
                    Some(label) => button(("theme-official", ix), label, false)
                        .on_click(cx.listener(move |this, _, _, cx| this.install_official(entry.clone(), existing, cx)))
                        .into_any_element(),
                    None => div().text_color(Theme::muted()).child("Installed").into_any_element(),
                }),
            );
        }
        Some(div().child(section("Official themes")).child(list).into_any_element())
    }

    fn confirm_pending(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.appearance.pending.take() else { return };
        let core = crate::shared::core(cx);
        match fetch::confirm(&core.disk, &p, browser_core::now()) {
            Ok((id, Some(scheme))) => {
                self.select_theme(ThemeRef::Stored(id), scheme, cx);
                self.appearance.message = Some((false, "Installed. Its website styles stay off until you turn them on below.".to_owned()));
            }
            Ok(_) => self.report(Ok(()), "Updated.", cx),
            Err(e) => self.report(Err(e), "", cx),
        }
    }

    fn pending_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.appearance.pending.as_ref()?;
        let title = p.title();
        let mut card = ui::controls::secure_surface(Theme::radius_group())
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title));
        for line in &p.lines {
            card = card.child(div().text_size(px(TEXT_SMALL)).text_color(Secure::muted()).child(SharedString::from(line.clone())));
        }
        card = card.child(
            div()
                .flex()
                .gap_2()
                .child(
                    secure_button("theme-confirm", if p.existing.is_some() { "Update" } else { "Install" }, true)
                        .on_click(cx.listener(|this, _, _, cx| this.confirm_pending(cx))),
                )
                .child(secure_button("theme-cancel", "Cancel", false).on_click(cx.listener(|this, _, _, cx| {
                    this.appearance.pending = None;
                    cx.notify();
                }))),
        );
        Some(div().pt_3().child(card).into_any_element())
    }

    fn duplicate_theme(&mut self, id: ThemeRef, window: &mut Window, cx: &mut Context<Self>) {
        let core = crate::shared::core(cx);
        match library::duplicate(&core.disk, &id, browser_core::now()) {
            Ok(copy) => {
                self.appearance.focused = Some(ThemeRef::Stored(copy));
                self.edit_colors(copy, window, cx);
                self.report(Ok(()), "Copied. Edit its colours below or its CSS in a text editor.", cx);
            }
            Err(e) => self.report(Err(e), "", cx),
        }
    }

    fn edit_colors(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let core = crate::shared::core(cx);
        let Some(row) = core.disk.theme(id).ok().flatten() else { return };
        let Ok(parsed) = theme::parse(&row.css, Source::Yours) else { return };
        let mut inputs = Vec::new();
        let mut subscriptions = Vec::new();
        for (name, color) in theme::editable_colors(&parsed.tokens) {
            let input = cx.new(|cx| {
                let mut input = TextInput::new("#rrggbb", cx).tab_stop();
                input.set_text(hex(color), cx);
                input
            });
            subscriptions.push(cx.subscribe(&input, move |this: &mut SettingsWindow, input, event, cx| {
                if matches!(event, TextInputEvent::Submit) {
                    this.save_color(id, name, &input, cx);
                }
            }));
            let typed = input.clone();
            subscriptions.push(cx.on_blur(&input.focus_handle(cx), window, move |this, _, cx| this.save_color(id, name, &typed, cx)));
            inputs.push((name, input));
        }
        self.appearance.colors = Some((id, inputs, subscriptions));
        cx.notify();
    }

    fn save_color(&mut self, id: Id, name: &'static str, input: &Entity<TextInput>, cx: &mut Context<Self>) {
        let value = input.read(cx).text().trim().to_owned();
        let core = crate::shared::core(cx);
        let stored = core
            .disk
            .theme(id)
            .ok()
            .flatten()
            .and_then(|t| theme::parse(&t.css, Source::Yours).ok())
            .and_then(|p| theme::editable_colors(&p.tokens).into_iter().find(|(n, _)| *n == name).map(|(_, c)| hex(c)));
        if stored.is_some_and(|c| c.eq_ignore_ascii_case(&value)) {
            return;
        }
        let saved = theme::set_color(&core.disk, id, name, &value, browser_core::now());
        self.report(saved, "", cx);
        self.appearance.message = self.appearance.message.take().filter(|(error, _)| *error);
    }

    fn edit_in_text_editor(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let core = crate::shared::core(cx);
        let Some(row) = core.disk.theme(id).ok().flatten() else { return };
        let dir = themes_dir();
        let path = dir.join(format!("{id}.css"));
        let written = private_dir(&dir).and_then(|()| std::fs::write(&path, &row.css)).and_then(|()| open_in_text_editor(&path));
        if let Err(e) = written {
            self.appearance.message = Some((true, format!("The theme could not be opened in a text editor: {e}")));
            return cx.notify();
        }
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let watching = self.appearance.watch.is_some();
        self.appearance.watch = Some((id, path, modified));
        self.appearance.message = Some((false, "Saved changes in the text editor show here while Settings is open.".to_owned()));
        cx.notify();
        if watching {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                match this.update_in(cx, |this, window, cx| this.reload_theme_file(window, cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        })
        .detach();
    }

    /// Reads the watched file again when it changed; false once nothing is watched.
    fn reload_theme_file(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((id, path, seen)) = self.appearance.watch.clone() else { return false };
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if modified == seen {
            return true;
        }
        self.appearance.watch = Some((id, path.clone(), modified));
        let core = crate::shared::core(cx);
        let saved = read_theme_file(&path).and_then(|css| theme::save(&core.disk, id, "yours", &css, Origin::default(), browser_core::now()).map(drop));
        if self.appearance.colors.as_ref().is_some_and(|(c, _, _)| *c == id) {
            self.edit_colors(id, window, cx);
        }
        self.report(saved, "Reloaded from the text editor.", cx);
        true
    }

    fn save_theme_file(&mut self, id: ThemeRef, name: String, cx: &mut Context<Self>) {
        let core = crate::shared::core(cx);
        let Some(css) = theme::css_of(&core.disk, &id) else { return };
        let dir = engine::downloads::default_folder().unwrap_or_default();
        let file_name: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
        let path = cx.prompt_for_new_path(&dir, Some(&format!("{}.css", file_name.trim())));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else { return };
            let written = std::fs::write(&path, css).map_err(|e| format!("The theme could not be saved: {e}"));
            this.update(cx, |this, cx| {
                this.appearance.message = Some(match written {
                    Ok(()) => (false, "Saved.".to_owned()),
                    Err(e) => (true, e),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn import_theme_file(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let css =
                if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")) { read_theme_file(&path) } else { Err("Choose a .css file.".to_owned()) };
            this.update(cx, |this, cx| this.add_theme(css, cx)).ok();
        })
        .detach();
    }

    fn remove_theme(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.appearance.watch.as_ref().is_some_and(|(w, _, _)| *w == id) {
            self.appearance.watch = None;
        }
        if self.appearance.colors.as_ref().is_some_and(|(c, _, _)| *c == id) {
            self.appearance.colors = None;
        }
        self.appearance.focused = None;
        let core = crate::shared::core(cx);
        let removed = library::remove(&core.disk, id);
        if removed.is_ok() {
            // Spaces that showed it are back on Default; a later theme may take its id.
            crate::shared::each(cx, |b, _, _| b.reload_spaces());
            let mut themes = core.themes.borrow_mut();
            themes.space = themes.space.take().filter(|t| *t != browser_core::theme::ThemeRef::Stored(id));
        }
        std::fs::remove_file(themes_dir().join(format!("{id}.css"))).ok();
        self.report(removed, "Removed.", cx);
    }

    fn set_page_css(&mut self, id: Id, on: bool, cx: &mut Context<Self>) {
        let saved = library::set_page_css(&crate::shared::core(cx).disk, id, on);
        self.report(saved, "", cx);
        self.appearance.message = self.appearance.message.take().filter(|(error, _)| *error);
    }

    fn reset_appearance(&mut self, cx: &mut Context<Self>) {
        let core = crate::shared::core(cx);
        let saved = library::reset(&core.disk);
        self.with_browser(cx, |b, _, cx| b.set_choice(crate::prefs::Choice::Accent, 0, cx));
        self.appearance.focused = None;
        self.report(saved, "Appearance reset to Tarn.", cx);
    }

    pub(super) fn design_rows(&self, first: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let core = crate::shared::core(cx);
        let on = library::glass_on(&core.disk);
        let glass = library::glass_settings(&core.disk);
        let (reached, safe) = (core.themes.borrow().reached, core.themes.borrow().safe);
        let mut rows = vec![
            wide_row(
                first,
                text_block(
                    "Style",
                    if cfg!(target_os = "macos") {
                        "Glass is translucent over your desktop, with softer panels."
                    } else {
                        "Glass gives rounder, softer panels."
                    },
                ),
                Self::picks("design", on, [("Solid", false), ("Glass", true)], library::set_glass_on, cx),
            )
            .into_any_element(),
        ];
        rows.extend(self.liquid_rows(cx));
        let picked = if on { glass.corners } else { library::classic_corners(&core.disk) };
        let corners = browser_core::theme::Corners::ALL.map(|c| (c.label(), c));
        let corners = wide_row(
            false,
            text_block("Corners", "Panels, cards and tiles. Theme keeps the theme's own."),
            Self::picks("corners", picked, corners, if on { library::set_corners } else { library::set_classic_corners }, cx),
        )
        .into_any_element();
        if !on || !cfg!(target_os = "macos") {
            rows.push(corners);
            rows.extend(Self::frame_rows(&core.disk, cx));
            return rows;
        }
        let steps = library::TRANSPARENCY_STEPS.map(|v| (format!("{v} %"), v));
        rows.push(
            wide_row(
                false,
                text_block("Transparency", library::transparency_note(glass.transparency, reached, safe)),
                Self::picks("transparency", glass.transparency, steps, library::set_transparency, cx),
            )
            .into_any_element(),
        );
        let blur = glass.blur;
        rows.push(
            switch_row("glass-blur", false, text_block("Blur behind the window", "Off shows the desktop sharp behind the window."), blur)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let saved = library::set_blur(&crate::shared::core(cx).disk, !blur);
                    this.report(saved, "", cx);
                    this.appearance.message = this.appearance.message.take().filter(|(error, _)| *error);
                }))
                .into_any_element(),
        );
        rows.push(corners);
        rows.extend(Self::frame_rows(&core.disk, cx));
        rows
    }

    fn liquid_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let disk = &crate::shared::core(cx).disk;
        let on = library::LIQUID_GLASS.on(disk);
        let native = crate::themes::liquid_available();
        let detail =
            if native { "Buttons, the address field and tabs use the system's Liquid Glass." } else { "Buttons, the address field and tabs look like glass." };
        let mut rows = vec![
            switch_row("liquid-glass", false, text_block("Liquid Glass", detail), on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let saved = library::LIQUID_GLASS.set(&crate::shared::core(cx).disk, !on);
                    this.report(if saved { Ok(()) } else { Err("The setting could not be saved.".to_owned()) }, "", cx);
                    this.appearance.message = this.appearance.message.take().filter(|(error, _)| *error);
                }))
                .into_any_element(),
        ];
        if on && native {
            let clear = library::LIQUID_CLEAR.on(disk);
            rows.push(
                wide_row(
                    false,
                    text_block("Glass", "Frosted blurs what sits behind; clear lets it show, as in the system's own setting."),
                    Self::picks("liquid-glass-style", clear, [("Frosted", false), ("Clear", true)], library::set_liquid_clear, cx),
                )
                .into_any_element(),
            );
        }
        if on {
            let value = library::liquid_clearness(disk);
            rows.push(
                wide_row(
                    false,
                    text_block("Tint", format!("{} %: how strongly the theme's colours tint the glass.", 100 - value)),
                    self.clearness_slider(value, cx),
                )
                .into_any_element(),
            );
        }
        rows
    }

    /// Only the glass's tint changes, so the theme is not loaded again.
    fn set_clearness(&mut self, value: u8, cx: &mut Context<Self>) {
        let disk = &crate::shared::core(cx).disk;
        if library::liquid_clearness(disk) == value {
            return;
        }
        match library::set_liquid_clearness(disk, value) {
            Ok(()) => {
                crate::themes::apply_glass(disk);
            }
            Err(e) => self.appearance.message = Some((true, e)),
        }
        cx.refresh_windows();
    }

    /// Shown as the tint, which rises to the right; stored as the clearness, its reverse.
    fn clearness_slider(&self, value: u8, cx: &mut Context<Self>) -> impl IntoElement {
        let track = self.appearance.clearness_track.clone();
        let at = move |x: gpui::Pixels| {
            let b = track.get();
            let t = if b.size.width > gpui::px(0.) { f32::from(x - b.origin.x) / f32::from(b.size.width) } else { 0. };
            100 - (t.clamp(0., 1.) * 20.).round() as u8 * 5
        };
        let tint = f32::from(100 - value) / 100.;
        let measure = self.appearance.clearness_track.clone();
        tab_stop(div().id("liquid-clearness"))
            .relative()
            .w(px(220.))
            .h(px(24.))
            .cursor_pointer()
            .child(div().absolute().left_0().right_0().top(px(10.)).h(px(4.)).rounded_full().bg(Theme::hairline()))
            .child(div().absolute().left_0().top(px(10.)).h(px(4.)).w(gpui::relative(tint)).rounded_full().bg(Theme::accent()))
            .child(gpui::canvas(move |b, _, _| measure.set(b), |_, _, _, _| {}).absolute().inset_0())
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(gpui::relative(tint))
                    .ml(px(-10.))
                    .size(px(20.))
                    .rounded_full()
                    .bg(gpui::white())
                    .shadow(ui::theme::Elevation::Popover.shadow()),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener({
                    let at = at.clone();
                    move |this, e: &gpui::MouseDownEvent, _, cx| this.set_clearness(at(e.position.x), cx)
                }),
            )
            .on_drag(ClearnessDrag, |d, _, _, cx| cx.new(|_| d.clone()))
            .on_drag_move(cx.listener(move |this, e: &gpui::DragMoveEvent<ClearnessDrag>, _, cx| this.set_clearness(at(e.event.position.x), cx)))
            .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                let next = match e.keystroke.key.as_str() {
                    "left" | "down" => (value + 5).min(100),
                    "right" | "up" => value.saturating_sub(5),
                    _ => return,
                };
                this.set_clearness(next, cx);
                cx.stop_propagation();
            }))
    }

    fn frame_rows(disk: &store::Store, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use browser_core::frame::{self, Preset};
        let margin = frame::margin(disk);
        let presets = Preset::ALL.map(|p| (p.label(), p.margin()));
        let mut rows = vec![
            wide_row(false, text_block("Frame", Preset::of(margin).note()), Self::picks("frame", Preset::of(margin).margin(), presets, frame::set_margin, cx))
                .into_any_element(),
        ];
        if margin > 0 {
            let steps = frame::STEPS.map(|m| (format!("{m} pt"), m));
            rows.push(
                wide_row(
                    false,
                    text_block("Thickness", "The room between the page and the window."),
                    Self::picks("frame-thickness", frame::snap(margin), steps, frame::set_margin, cx),
                )
                .into_any_element(),
            );
        }
        rows
    }

    fn picks<T: Copy + PartialEq + 'static, const N: usize>(
        key: &'static str,
        current: T,
        choices: [(impl Into<SharedString>, T); N],
        set: fn(&store::Store, T) -> Result<(), String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let choices = choices.map(|(label, value)| (label.into(), value));
        let pick = move |this: &mut Self, value: T, cx: &mut Context<Self>| {
            let saved = set(&crate::shared::core(cx).disk, value);
            this.report(saved, "", cx);
            this.appearance.message = this.appearance.message.take().filter(|(error, _)| *error);
        };
        Self::choices(key, choices.to_vec(), current, pick, cx)
    }

    fn add_installable(&mut self, css: Result<String, String>, add: Add, cx: &mut Context<Self>) {
        let disk = &crate::shared::core(cx).disk;
        let added = css.and_then(|css| add(disk, &css, browser_core::now()).map(drop));
        self.report(added, "Added.", cx);
    }

    fn import_installable(&mut self, add: Add, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let css = read_theme_file(&path);
            this.update(cx, |this, cx| this.add_installable(css, add, cx)).ok();
        })
        .detach();
    }

    fn search_effect_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let core = crate::shared::core(cx);
        let section = Installable {
            key: "search-effect",
            title: "Search Bar Effect",
            noun: "effect",
            theme: (EffectChoice::Theme, "The theme's own effect, if it has one."),
            none: (EffectChoice::None, "No effect around the search field."),
            installed: EffectChoice::Installed,
            chosen: library::effect_choice(&core.disk),
            rows: library::effect_rows(&core.disk),
            notice: core.themes.borrow().effect_notice.clone(),
            note: "On the start page and in the command bar.",
            choose: library::set_effect_choice,
            remove: library::remove_effect,
        };
        self.installable_section(section, cx)
    }

    fn backdrop_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let core = crate::shared::core(cx);
        let section = Installable {
            key: "backdrop",
            title: "Backdrop",
            noun: "backdrop",
            theme: (BackdropChoice::Theme, "The theme's own backdrop, or its fog."),
            none: (BackdropChoice::None, "Nothing behind the start card."),
            installed: BackdropChoice::Installed,
            chosen: library::backdrop_choice(&core.disk),
            rows: library::backdrop_rows(&core.disk),
            notice: core.themes.borrow().backdrop_notice.clone(),
            note: "Behind the start page. A backdrop that reacts to the pointer sees it there only.",
            choose: library::set_backdrop_choice,
            remove: library::remove_backdrop,
        };
        self.installable_section(section, cx)
    }

    fn installable_section<C: Copy + PartialEq + 'static>(&self, s: Installable<C>, cx: &mut Context<Self>) -> AnyElement {
        let mut choices = vec![(s.theme.0, text_block("From theme", s.theme.1)), (s.none.0, text_block("None", s.none.1))];
        let mut removable = vec![None, None];
        let mut usable = vec![true, true];
        for item in s.rows {
            let body = div().flex_1().min_w_0().flex().flex_col().child(div().one_line(item.name.clone())).child(badge_line(item.badge));
            choices.push(((s.installed)(item.id), body));
            removable.push(Some((item.id, format!("Remove the {} \u{201C}{}\u{201D}?", s.noun, item.name))));
            usable.push(!item.withdrawn);
        }
        let (choose, remove) = (s.choose, s.remove);
        let mut list = group();
        for (ix, (((choice, body), removal), usable)) in choices.into_iter().zip(removable).zip(usable).enumerate() {
            let mut item = row(ix == 0).id(("choice", ix)).child(radio(usable && choice == s.chosen)).child(body);
            if usable {
                item = tab_stop(item.cursor_pointer().child(hover_fill(0.)).on_click(cx.listener(move |this, _, _, cx| {
                    let saved = choose(&crate::shared::core(cx).disk, choice);
                    this.report(saved, "", cx);
                    this.appearance.message = this.appearance.message.take().filter(|(error, _)| *error);
                })));
            }
            if let Some((id, question)) = removal {
                item = item.child(button(("remove", ix), "Remove\u{2026}", false).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.ask(&question, None, &["Remove"], window, cx, move |this, _, cx| {
                        let removed = remove(&crate::shared::core(cx).disk, id);
                        this.report(removed, "Removed.", cx);
                    });
                })));
            }
            list = list.child(item);
        }
        div()
            .id(s.key)
            .child(section(s.title))
            .child(list)
            .when_some(s.notice, |d, notice| d.child(div().pt_2().text_color(Secure::warning()).child(notice)))
            .child(note(s.note))
            .into_any_element()
    }

    pub(super) fn theme_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let core = crate::shared::core(cx);
        let selection = Selection::load(&core.disk);
        let cards = self.cards(cx);
        let match_system = selection.match_system;
        let system = if cfg!(windows) { "Windows" } else { "macOS" };
        let mut rows = vec![
            switch_row("theme-match-system", true, text_block("Match system", format!("Follow {system}'s light and dark appearance.")), match_system)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let core = crate::shared::core(cx);
                    let saved = browser_core::theme_library::set_match_system(&core.disk, !match_system);
                    this.report(saved, "", cx);
                    this.appearance.message = None;
                }))
                .into_any_element(),
        ];
        let slots = [
            ("theme-dark", "Dark theme", "Shown in dark appearance.", Scheme::Dark, selection.dark.clone()),
            ("theme-light", "Light theme", "Shown in light appearance.", Scheme::Light, selection.light.clone()),
        ];
        for (id, title, detail, scheme, current) in slots.into_iter().filter(|_| match_system) {
            let choices: Vec<(ThemeRef, String)> = cards.iter().filter(|c| c.scheme == scheme).map(|c| (c.id.clone(), bounded_title(&c.name))).collect();
            let shown = choices.iter().find(|(c, _)| *c == current).map_or_else(|| "Custom".to_owned(), |(_, name)| name.clone());
            let menu: Vec<(ThemeRef, String, Scheme)> =
                cards.iter().filter(|c| !c.withdrawn && c.scheme == scheme).map(|c| (c.id.clone(), bounded_title(&c.name), c.scheme)).collect();
            rows.push(
                row(false)
                    .child(text_block(title, detail))
                    .child(ui::controls::select_button(id, shown).on_click(cx.listener(move |_, _, window, cx| {
                        let Some(host) = engine::Host::from_window(window) else { return };
                        let items =
                            menu.iter().enumerate().map(|(ix, (id, name, _))| engine::menu::Item::action(name.clone(), ix).checked(*id == current)).collect();
                        let menu = menu.clone();
                        cx.spawn_in(window, async move |this, cx| {
                            let Some(ix) = ui::menu::show(&host, items, None, false, cx).await else { return };
                            let Some((id, _, scheme)) = menu.get(ix).cloned() else { return };
                            this.update(cx, |this, cx| this.select_theme(id, scheme, cx)).ok();
                        })
                        .detach();
                    })))
                    .into_any_element(),
            );
        }
        rows
    }

    fn theme_card(&self, card: &Card, selection: &Selection, focused: bool, ix: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let in_use: Vec<&str> = [
            (selection.dark == card.id, if selection.match_system { "Dark" } else { "In use" }),
            (selection.match_system && selection.light == card.id, "Light"),
        ]
        .into_iter()
        .filter_map(|(on, label)| (on && !card.withdrawn).then_some(label))
        .collect();
        let (id, scheme, withdrawn) = (card.id.clone(), card.scheme, card.withdrawn);
        let [sidebar, surface, accent, text] = card.swatches;
        tab_stop(div().id(("theme-card", ix)))
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded(px(Theme::radius_group()))
            .bg(Theme::panel_row())
            .raised(Theme::radius_group())
            .when(focused, |d| d.border_color(Theme::accent()))
            .cursor_pointer()
            .relative()
            .child(hover_fill(Theme::radius_group()))
            .child(
                div().h(px(46.)).flex().rounded(px(Theme::radius_row())).overflow_hidden().child(div().w(px(36.)).h_full().bg(rgba(sidebar))).child(
                    div()
                        .flex_1()
                        .h_full()
                        .bg(rgba(surface))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .child(div().w(px(22.)).h(px(10.)).rounded_full().bg(rgba(accent)))
                        .child(div().w(px(30.)).h(px(4.)).rounded_full().bg(rgba(text))),
                ),
            )
            .child(div().one_line(card.name.clone()))
            .child(badge_line(if in_use.is_empty() { card.badge.clone() } else { format!("{} · {}", in_use.join(", "), card.badge) }))
            .on_click(cx.listener(move |this, _, _, cx| {
                if withdrawn {
                    this.appearance.focused = Some(id.clone());
                    this.appearance.message = Some((true, "This theme was withdrawn as unsafe and cannot be used. Remove it below.".to_owned()));
                    cx.notify();
                } else {
                    this.select_theme(id.clone(), scheme, cx);
                }
            }))
    }

    fn theme_details(&self, card: &Card, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut details =
            group().child(row(true).child(div().flex_1().min_w_0().flex().flex_col().child(card.name.clone()).child(badge_line(card.badge.clone()))));
        if !card.adjusted.is_empty() {
            details = details.child(row(false).child(label(format!("Made readable: {} (its contrast was too low).", card.adjusted.join(", ")))));
        }
        for warning in card.warnings.iter().take(5) {
            details = details.child(row(false).child(div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(bounded_title(warning))));
        }
        if card.warnings.len() > 5 {
            details = details.child(row(false).child(label(format!("{} more notes", card.warnings.len() - 5))));
        }
        if let (Some(id), false) = (card.stored, card.hosts.is_empty()) {
            let on = card.page_css;
            let detail = format!(
                "{}{}",
                if card.unverified { "Nobody reviewed these styles; they may only change colours and fonts. " } else { "" },
                bounded_title(&format!("Sites: {}", card.hosts.join(", ")))
            );
            details = details.child(
                switch_row("theme-page-css", false, text_block("Styles for websites", detail), on)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_page_css(id, !on, cx))),
            );
        }
        let (id, name) = (card.id.clone(), card.name.clone());
        let duplicate_id = id.clone();
        let mut actions = div().flex().flex_wrap().gap_2().when(!card.withdrawn, |d| {
            d.child(
                button("theme-duplicate", if card.editable { "Duplicate" } else { "Duplicate and Edit" }, false)
                    .on_click(cx.listener(move |this, _, window, cx| this.duplicate_theme(duplicate_id.clone(), window, cx))),
            )
        });
        if let (Some(stored), true) = (card.stored, card.editable) {
            actions = actions
                .child(button("theme-colors", "Edit Colours", false).on_click(cx.listener(move |this, _, window, cx| this.edit_colors(stored, window, cx))))
                .child(
                    button("theme-editor", "Edit in Text Editor", false)
                        .on_click(cx.listener(move |this, _, window, cx| this.edit_in_text_editor(stored, window, cx))),
                );
        }
        if let (Some(stored), Some(repo_id)) = (card.stored, card.repo_id) {
            let busy = self.appearance.checking == Some(Check::Theme(stored));
            actions = actions.child(
                ui::controls::progress_button(SharedString::from(format!("theme-update-{stored}")), "Check for Updates", false, busy, self.checked_well())
                    .on_click(cx.listener(move |this, _, _, cx| this.fetch_github(None, Some((stored, repo_id)), cx))),
            );
        }
        if !card.withdrawn {
            actions = actions.child(
                button("theme-save", "Save as File\u{2026}", false)
                    .on_click(cx.listener(move |this, _, _, cx| this.save_theme_file(id.clone(), name.clone(), cx))),
            );
        }
        if let Some(stored) = card.stored {
            let question = format!("Remove the theme \u{201C}{}\u{201D}?", bounded_title(&card.name));
            actions = actions.child(button("theme-remove", "Remove\u{2026}", false).on_click(cx.listener(move |this, _, window, cx| {
                this.ask(&question, None, &["Remove"], window, cx, move |this, _, cx| this.remove_theme(stored, cx));
            })));
        }
        details.child(row(false).child(actions))
    }

    fn color_editor(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, inputs, _) = self.appearance.colors.as_ref()?;
        if self.appearance.focused != Some(ThemeRef::Stored(*id)) {
            return None;
        }
        let core = crate::shared::core(cx);
        let tokens = core.disk.theme(*id).ok().flatten().and_then(|t| theme::parse(&t.css, Source::Yours).ok())?.tokens;
        let colors = theme::editable_colors(&tokens);
        let mut editor = group();
        for (ix, ((name, input), (_, color))) in inputs.iter().zip(colors).enumerate() {
            editor = editor.child(
                row(ix == 0)
                    .child(swatch(("theme-color", ix), rgba(color), false, 16.))
                    .child(label(name.replace('-', " ")))
                    .child(field(input.focus_handle(cx).is_focused(window)).w(px(120.)).py_0p5().child(input.clone())),
            );
        }
        Some(
            div()
                .child(section("Colours"))
                .child(editor)
                .child(note(if cfg!(windows) {
                    "A colour applies on Enter or when you leave its field. Text that would be hard to read is made readable."
                } else {
                    "A colour applies on Return or when you leave its field. Text that would be hard to read is made readable."
                }))
                .into_any_element(),
        )
    }

    pub(super) fn effect_sections(&self, cx: &mut Context<Self>) -> AnyElement {
        div().child(self.search_effect_section(cx)).child(self.backdrop_section(cx)).into_any_element()
    }

    pub(super) fn appearance_message(&self) -> Option<gpui::Div> {
        let (error, message) = self.appearance.message.clone().filter(|(_, m)| !m.is_empty())?;
        Some(div().pt_2().text_color(if error { Secure::warning() } else { Theme::muted() }).child(SharedString::from(message)))
    }

    pub(super) fn theme_sections(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let core = crate::shared::core(cx);
        let selection = Selection::load(&core.disk);
        let cards = self.cards(cx);
        let (safe, notice) = {
            let state = core.themes.borrow();
            (state.safe, state.active.as_ref().and_then(|a| a.notice.clone()))
        };
        let focused_id = self.appearance.focused.clone().unwrap_or_else(|| selection.active(crate::themes::system_light(cx)).clone());
        let focused = cards.iter().find(|c| c.id == focused_id);
        let gallery = div()
            .grid()
            .grid_cols(4)
            .gap_2()
            .children(cards.iter().enumerate().map(|(ix, card)| self.theme_card(card, &selection, card.id == focused_id, ix, cx)));
        let match_system = selection.match_system;
        let mut page = div().child(div().pt_3().child(gallery)).child(note(if match_system {
            "Click a light theme to use it in light mode, a dark one for dark mode."
        } else {
            "Click a theme to use it."
        }));
        let profile = self.browser.upgrade().and_then(|b| {
            let b = b.read(cx);
            let private = b.model.current_space().is_some_and(|s| s.private);
            b.current_profile().filter(|_| !private)
        });
        if let Some(profile) = profile {
            let on = crate::themes::pages_on(&core, profile.id);
            let id = profile.id;
            page = page.child(
                div().pt_3().child(
                    group().child(
                        switch_row(
                            "theme-pages-profile",
                            true,
                            text_block(
                                "Theme styles on websites",
                                format!("In the {} profile, for themes that bring them. Never in private spaces, burner tabs or Lockdown; pages pick up changes as they load.", bounded_title(&profile.name)),
                            ),
                            on,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                                let core = crate::shared::core(cx);
                                let saved = core.disk.set_setting(&browser_core::theme::pages_setting(id), if on { "off" } else { "on" }).map_err(|e| e.to_string());
                                this.report(saved, "", cx);
                                this.appearance.message = this.appearance.message.take().filter(|(error, _)| *error);
                            })),
                    ),
                ),
            );
        }
        if safe {
            page = page.child(
                div()
                    .pt_2()
                    .text_color(Secure::warning())
                    .child("Safe mode: Tarn started with its own theme because Shift was held. Quit and reopen to use yours."),
            );
        }
        if let Some(notice) = notice {
            page = page.child(div().pt_2().text_color(Secure::warning()).child(notice));
        }
        page = page.children(self.appearance_message());
        if let Some(card) = focused {
            page = page.child(div().pt_3().child(self.theme_details(card, cx)));
        }
        if let Some(pending) = self.pending_card(cx) {
            page = page.child(pending);
        }
        if let Some(editor) = self.color_editor(window, cx) {
            page = page.child(editor);
        }
        let repo = self.appearance.repo.clone();
        let busy = self.appearance.busy;
        if let Some(official) = self.official_section(cx) {
            page = page.child(official);
        }
        page.child(section("Add"))
            .child(
                group()
                    .child(self.link_row(
                        true,
                        "theme-store",
                        "Tarn's theme gallery",
                        "Themes, search bar effects and backdrops at themes.tarnbrowser.com, reviewed and signed by Tarn. Press Install there.",
                        engine::tarn_ext::THEME_STORE_URL,
                        cx,
                    ))
                    .child(
                        row(false)
                            .child(text_block("From GitHub", "The theme.css file of a repository's release. Tarn asks GitHub only when you click Install."))
                            .child(field(repo.focus_handle(cx).is_focused(window)).w(px(240.)).py_0p5().child(repo.clone()))
                            .child(button("theme-github", if busy { "Asking\u{2026}" } else { "Install" }, false).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let input = repo.read(cx).text().trim().to_owned();
                                    this.fetch_github(Some(input), None, cx);
                                },
                            ))),
                    )
                    .child(
                        row(false).child(text_block("From a file", "A theme, effect or backdrop .css from someone else, marked Unverified.")).child(
                            div()
                                .flex()
                                .gap_2()
                                .child(button("theme-import", "Theme\u{2026}", false).on_click(cx.listener(|this, _, _, cx| this.import_theme_file(cx))))
                                .child(
                                    button("effect-import", "Effect\u{2026}", false)
                                        .on_click(cx.listener(|this, _, _, cx| this.import_installable(library::add_effect, cx))),
                                )
                                .child(
                                    button("backdrop-import", "Backdrop\u{2026}", false)
                                        .on_click(cx.listener(|this, _, _, cx| this.import_installable(library::add_backdrop, cx))),
                                ),
                        ),
                    )
                    .child(row(false).child(text_block("From the clipboard", "Paste a theme you copied.")).child(
                        button("theme-paste", "Paste Theme", false).on_click(cx.listener(|this, _, _, cx| {
                            let css = cx
                                .read_from_clipboard()
                                .and_then(|c| c.text())
                                .filter(|t| !t.trim().is_empty())
                                .ok_or_else(|| "The clipboard holds no text.".to_owned());
                            this.add_theme(css, cx);
                        })),
                    )),
            )
            .child(
                div()
                    .pt_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(secure_button("theme-reset", "Reset Appearance", false).on_click(cx.listener(|this, _, _, cx| this.reset_appearance(cx))))
                    .child(
                        div()
                            .text_size(px(TEXT_SMALL))
                            .text_color(Secure::muted())
                            .font_family(ui::theme::SYSTEM_FONT)
                            .child("Tarn's own theme and accent. Holding Shift while Tarn opens also uses it, for that run."),
                    ),
            )
            .into_any_element()
    }
}

#[derive(Clone)]
struct ClearnessDrag;

impl gpui::Render for ClearnessDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

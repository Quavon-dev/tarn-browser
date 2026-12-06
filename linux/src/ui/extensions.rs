// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::extensions::StoreLink;
use std::path::PathBuf;
use std::rc::Rc;
use tarn_nsh_shared::motion::Smooth;

use browser_core::Core;
use browser_core::prompts::Prompt;
use browser_core::tabs::TabKey;
use engine::tarn_ext::PageKind;
use futures_util::StreamExt;
use nsh_core::JsonValue;
use nsh_core::prelude::*;
use tarn_nsh_shared::controls::{secure_button, secure_surface};
use tarn_nsh_shared::extensions::CommandRow;

use super::{Panel, Ui, WINDOWS, act, read};
use crate::browser::Notice;
use crate::controls::{body, card, icon_button, pill, small};
use crate::data::Data;
use crate::extensions::{self, Note, popup};
use crate::icons;
use crate::theme::{Secure, Theme};
use store::{Id, Store};

const TICK: std::time::Duration = std::time::Duration::from_secs(5);
const OPTIONS_NEEDS_WINDOW: &str = "Open a window of this profile to see the extension's options.";
const PANEL_NEEDS_WINDOW: &str = "Open a window of this profile to see the extension's side panel.";
const POPUP_WIDTH: f32 = 360.;
const POPUP_HEIGHT: f32 = 480.;

pub(super) fn route(core: Rc<Core<Data>>) {
    let mut notes = extensions::init(core);
    drop(set_interval(TICK, extensions::tick));
    drop(spawn(async move {
        while let Some(note) = notes.next().await {
            let windows = WINDOWS.with_borrow(Vec::clone);
            if let Note::PageClosed(page) = note {
                windows.iter().filter(|ui| ui.ext_popup.get_untracked().is_some_and(|(_, _, p, _)| p == page)).for_each(|ui| ui.ext_popup.set(None));
                windows.iter().filter(|ui| ui.ext_side.get_untracked().is_some_and(|(_, _, p)| p == page)).for_each(|ui| ui.ext_side.set(None));
                continue;
            }
            if let Note::OpenOptions { profile, install } | Note::OpenSidePanel { profile, install } = &note {
                let side = matches!(note, Note::OpenSidePanel { .. });
                let shown = windows.iter().find(|ui| read(**ui, |b| b.shows_profile(*profile)) == Some(true));
                match shown {
                    Some(ui) if side => {
                        windows
                            .iter()
                            .filter(|w| w.ext_side.get_untracked().is_some_and(|(p, i, _)| p == *profile && i == *install))
                            .for_each(|w| w.ext_side.set(None));
                        show_side(*ui, *profile, install);
                    }
                    Some(ui) => show_popup(*ui, Some((*profile, install.clone(), PageKind::Options))),
                    None => {
                        if let Some(ui) = windows.first() {
                            let text = if side { PANEL_NEEDS_WINDOW } else { OPTIONS_NEEDS_WINDOW };
                            act(*ui, |b| b.notice = Some(Notice::Message(text.to_owned())));
                        }
                    }
                }
                continue;
            }
            if let Note::AskServers { profile, request, title, detail } = note {
                match windows.iter().find(|ui| read(**ui, |b| b.shows_profile(profile)) == Some(true)) {
                    Some(ui) => ask_servers(*ui, profile, request, title, detail),
                    None => extensions::servers_failed(profile, request),
                }
                continue;
            }
            let mut handled = false;
            for ui in windows {
                act(ui, |b| handled = handled || b.on_extension_note(&note));
                if handled && note != Note::Changed {
                    break;
                }
            }
            match (handled, &note) {
                (false, Note::AuthFlow { profile, request, .. }) => extensions::auth_failed(*profile, *request),
                (false, Note::Download { asked, .. }) => extensions::download_failed(*asked),
                _ => {}
            }
        }
    }));
}

/// Asks whether an install's own pages may reach the servers `title` and `detail` name; Escape
/// and Don't Allow answer no.
fn ask_servers(ui: Ui, profile: Id, request: u64, title: String, detail: String) {
    let options = nsh_base::alert_dialog().title(title).description(detail).cancel("deny", "Don\u{2019}t Allow").action("allow", "Allow").close_on_escape(true);
    tarn_nsh_shared::confirm::ask_in(Some(ui.confirmations), options, true, move |answer| {
        extensions::servers_answered(profile, request, answer.as_deref() == Some("allow"));
    });
}

fn badge_color(color: Option<[u8; 4]>) -> Rgba {
    color.map_or_else(Theme::accent, |[r, g, b, a]| Rgba { r: f32::from(r) / 255., g: f32::from(g) / 255., b: f32::from(b) / 255., a: f32::from(a) / 255. })
}

pub(super) fn buttons(ui: Ui) -> AnyElement {
    dynamic(move || {
        ui.rev.get();
        let buttons = untracked(|| read(ui, |b| b.extension_buttons())).unwrap_or_default();
        let row = view().flex_row().items_center().gap(px(2.));
        Some(row.children(buttons.into_iter().map(|(profile, button)| {
            let install = button.install_id.clone();
            let letter = button.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            let label = if button.state.title.is_empty() { button.name.clone() } else { button.state.title.clone() };
            let press = move || {
                let mut open = false;
                act(ui, |b| open = b.click_extension(profile, &install));
                let shown = popup_shown(ui.ext_popup.get_untracked().as_ref(), &install);
                show_popup(ui, (open && !shown).then(|| (profile, install.clone(), PageKind::Popup)));
            };
            let badge = (!button.state.badge_text.is_empty()).then(|| {
                view()
                    .absolute()
                    .bottom(px(-2.))
                    .right(px(-4.))
                    .px(px(3.))
                    .rounded(px(4.))
                    .bg(badge_color(button.state.badge_color))
                    .child(text(button.state.badge_text.clone()).text_size(px(9.)).text_color(Theme::text()))
            });
            crate::controls::pressable(label, press)
                .relative()
                .w(px(26.))
                .h(px(26.))
                .items_center()
                .justify_center()
                .rounded(px(Theme::radius_small()))
                .smooth()
                .hover(|s| s.bg(Theme::hover()))
                .child(tarn_nsh_shared::glass::backdrop(Theme::radius_small(), Theme::surface))
                .child(match &button.icon {
                    Some(path) => image(path.clone()).w(px(16.)).h(px(16.)).into_element(),
                    None => tarn_nsh_shared::controls::site_tile(None, &letter.to_lowercase(), 16.).into_element(),
                })
                .children(badge)
                .into_element()
        })))
    })
}

/// Whether `install`'s popup, not its options page, is the page on screen.
fn popup_shown(shown: Option<&(Id, String, u64, PageKind)>, install: &str) -> bool {
    shown.is_some_and(|(_, i, _, kind)| i == install && *kind == PageKind::Popup)
}

/// Closes the popup on screen and opens `next`'s page, if any.
pub(super) fn show_popup(ui: Ui, next: Option<(Id, String, PageKind)>) {
    let open_options = |shown: &(Id, String, u64, PageKind), n: &(Id, String, PageKind)| shown.3 != PageKind::Popup && n.2 == shown.3 && shown.1 == n.1;
    if let (Some(shown), Some(n)) = (ui.ext_popup.get_untracked(), &next)
        && open_options(&shown, n)
    {
        return;
    }
    if let Some((profile, install, page, _)) = ui.ext_popup.get_untracked() {
        extensions::popup_closed(profile, &install, page);
    }
    ui.ext_popup.set(next.and_then(|(profile, install, kind)| Some((profile, install.clone(), extensions::open_page(profile, &install, kind)?, kind))));
}

pub(super) fn popup_panel(ui: Ui) -> AnyElement {
    dynamic(move || {
        let (_, _, page, _) = ui.ext_popup.get()?;
        let close = move || show_popup(ui, None);
        let page = native(popup::NAME).prop("page", JsonValue::from(page)).w(px(POPUP_WIDTH)).h(px(POPUP_HEIGHT));
        Some(view().flex_row().justify_end().mb_2().child(
            card().flex_col().gap_2().p_2().shadow(Theme::elevation(4., 14.)).child(page).child(view().flex_row().justify_end().child(pill("Close", close))),
        ))
    })
}

/// Docks the install's side panel beside this window's sidebar, in place of the one it showed.
fn show_side(ui: Ui, profile: Id, install: &str) {
    close_side(ui);
    ui.ext_side.set(extensions::open_page(profile, install, PageKind::SidePanel).map(|page| (profile, install.to_owned(), page)));
}

pub(super) fn close_side(ui: Ui) {
    if let Some((profile, install, page)) = ui.ext_side.get_untracked() {
        ui.ext_side.set(None);
        extensions::popup_closed(profile, &install, page);
    }
}

/// The docked side panel beside the sidebar, with the extension's name, a close button and its
/// page; hidden while the window shows another profile or a private space.
pub(super) fn side_pane(ui: Ui) -> AnyElement {
    dynamic(move || {
        let (profile, install, page) = ui.ext_side.get()?;
        ui.snap.with(|_| ());
        if untracked(|| read(ui, |b| b.shows_profile(profile))) != Some(true) {
            return None;
        }
        let name = extensions::asking(profile, &install).map(|a| a.name).unwrap_or_default();
        let header = view().flex_row().items_center().gap_2().child(body(name).font_weight(FontWeight::SEMIBOLD).flex_1().truncate()).child(icon_button(
            icons::CLOSE,
            "Close Side Panel",
            move || close_side(ui),
        ));
        let page = native(popup::NAME).prop("page", JsonValue::from(page)).flex_1();
        Some(card().flex_col().flex_none().w(px(browser_core::layout::SIDE_PANEL_WIDTH)).gap_2().p_2().child(header).child(page))
    })
}

pub(super) fn site_prompt(ui: Ui, prompt: &Prompt) -> View {
    let id = prompt.id;
    let name = prompt.message.clone().unwrap_or_default();
    let badge = prompt.realm.clone().unwrap_or_default();
    let reply = move |accept: bool| {
        let remember = ui.remember.get_untracked();
        ui.remember.set(false);
        act(ui, |b| b.answer_site_prompt(id, accept, remember));
    };
    let remember = ui.remember.get();
    let toggle = crate::controls::switch(remember, "Remember for this site", move || ui.remember.update(|r| *r = !*r));
    secure_surface(Theme::radius_panel())
        .flex_col()
        .gap_2()
        .px_4()
        .py_3()
        .mb_2()
        .shadow(Theme::elevation(4., 14.))
        .role(AccessibilityRole::Alert)
        .child(
            body(format!("The extension \u{201C}{name}\u{201D} ({badge}) wants to read and change {}", prompt.origin))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Secure::text()),
        )
        .child(small("Without Remember, Allow lasts an hour or until the tab closes.").text_color(Secure::muted()))
        .child(toggle)
        .child(view().flex_row().items_center().gap_2().child(secure_button("Allow", move || reply(true), true)).child(secure_button(
            "Deny",
            move || reply(false),
            false,
        )))
}

#[derive(Clone, Copy)]
struct Installs(Ui);

impl tarn_nsh_shared::extensions::Host for Installs {
    type Transport = crate::fetch::Soup;
    fn transport() -> crate::fetch::Soup {
        crate::fetch::Soup::new()
    }
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R {
        f(&super::core().disk)
    }
    fn profile(self) -> Option<(Id, String)> {
        read(self.0, |b| {
            let space = b.model.current_space()?;
            let id = space.space.profile_id;
            let level = b.core.disk.profile(id).ok()?.shield_level;
            browser_core::extensions::may_use(space.private, b.model.burner_shown(), level).then_some(())?;
            Some((id, b.core.profiles.borrow().get(&(false, id))?.own_store.clone()))
        })
        .flatten()
    }
    fn root(self) -> PathBuf {
        crate::data::root().join("extensions")
    }
    fn catalog_dir(self) -> PathBuf {
        crate::data::root().join("catalog-extensions")
    }
    fn new_id(self) -> String {
        uuid::Uuid::new_v4().simple().to_string()
    }
    fn ui_locales(self) -> Vec<String> {
        extensions::ui_locales()
    }
    fn forget_answers(self, profile: Id, install_id: &str) -> Result<(), String> {
        extensions::forget_answers(profile, install_id)
    }
    fn installed(self, profile: Id, install_id: &str, update: bool) {
        extensions::expect(profile, install_id, update);
    }
    fn has_options(self, profile: Id, install_id: &str) -> bool {
        extensions::has_options(profile, install_id)
    }
    fn open_options(self, profile: Id, install_id: &str) {
        show_popup(self.0, Some((profile, install_id.to_owned(), PageKind::Options)));
    }
    fn changed(self, profile: Option<Id>) {
        if let Some(id) = profile {
            extensions::reload(id);
        }
        act(self.0, |_| {});
    }
    fn notice(self) -> Option<String> {
        None
    }
    fn store_link_allowed(self, tab: TabKey, store_url: &str) -> bool {
        read(self.0, |b| b.store_link_allowed(tab, store_url)) == Some(true)
    }
    fn commands(self, profile: Id) -> Vec<(String, String, browser_core::tarn_ext::manifest::Command)> {
        crate::extensions::commands(profile)
    }
    fn server_grants(self, profile: Id, install_id: &str) -> Option<(Vec<String>, bool)> {
        extensions::server_grants(profile, install_id)
    }
    fn set_server(self, profile: Id, install_id: &str, server: &str, grant: bool) -> Result<(), String> {
        extensions::set_server(profile, install_id, server, grant)?;
        act(self.0, |_| {});
        Ok(())
    }
    fn open_link(self, url: &str) {
        self.0.panel.set(Panel::None);
        act(self.0, |b| {
            b.new_tab(url);
        });
    }
}

pub(super) fn store_link(ui: Ui, key: TabKey, payload: &str) {
    if read(ui, |b| b.core.admit_store_link(std::time::Instant::now())) != Some(true) {
        return;
    }
    let id = match StoreLink::parse(payload) {
        Some(StoreLink::Extension(id)) => id,
        Some(StoreLink::Theme(id)) => return super::appearance::store_link(ui, key, &id),
        None => return,
    };
    match tarn_nsh_shared::extensions::store_link(Installs(ui), key, &id) {
        Ok(()) => {
            ui.settings_pane.set(tarn_nsh_shared::panes::Pane::Extensions);
            ui.panel.set(Panel::Settings);
            act(ui, |_| {});
        }
        Err(why) => act(ui, |b| b.notice = Some(Notice::Message(why))),
    }
}

pub(super) fn command_rows(ui: Ui) -> Vec<(String, CommandRow)> {
    tarn_nsh_shared::extensions::command_rows(Installs(ui))
}

pub(super) fn run_row(ui: Ui, row: CommandRow) {
    use tarn_nsh_shared::extensions::Host;
    match row {
        CommandRow::Options(profile, install) => Installs(ui).open_options(profile, &install),
        CommandRow::Command(profile, install, name) if name == "_execute_action" => {
            let mut open = false;
            act(ui, |b| open = b.click_extension(profile, &install));
            show_popup(ui, open.then(|| (profile, install.clone(), PageKind::Popup)));
        }
        CommandRow::Command(profile, install, name) => act(ui, |b| b.extension_command(profile, &install, &name)),
        CommandRow::Install => {
            ui.settings_pane.set(tarn_nsh_shared::panes::Pane::Extensions);
            ui.panel.set(Panel::Settings);
            act(ui, |_| {});
            tarn_nsh_shared::extensions::choose_file(Installs(ui));
        }
        CommandRow::Server(_, install) => {
            ui.settings_pane.set(tarn_nsh_shared::panes::Pane::Extensions);
            ui.panel.set(Panel::Settings);
            act(ui, |_| {});
            tarn_nsh_shared::extensions::add_server_for(Installs(ui), &install);
        }
    }
}

pub(super) fn pane(ui: Ui) -> AnyElement {
    tarn_nsh_shared::extensions::extensions(Installs(ui), ui.settings_folds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_options_page_is_not_the_popup() {
        let options = (1, "a".to_owned(), 5, PageKind::Options);
        let popup = (1, "a".to_owned(), 6, PageKind::Popup);
        assert!(!popup_shown(Some(&options), "a"), "the toolbar button opens the popup over it");
        assert!(popup_shown(Some(&popup), "a") && !popup_shown(Some(&popup), "b") && !popup_shown(None, "a"));
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Saved logins in WebKit pages on the Mac (`docs/local-passwords.md`): which pages get their profile's
//! vault, the Fill Password command and what Settings opens. The engine's picker does the rest.

use browser_core::passwords::{self, AUTOFILL, Tab};
use browser_core::tabs::TabKey;
use shield::ShieldLevel;
use store::WebEngine;

use crate::design::{packed, radius, text};
use crate::native::WebView;
use crate::state::State;

/// Whether pages here can offer saved logins at all.
pub const AVAILABLE: bool = cfg!(target_os = "macos");

/// Hands a page the vault it may offer logins from, or none, and closes its picker.
pub type GiveVault = fn(TabKey, Option<&WebView>, Option<&str>, &[f32; 18]);

#[cfg(target_os = "macos")]
mod keychain {
    use super::{TabKey, WebView};
    pub use engine::passwords::{import, manage, theme};

    pub fn give(_: TabKey, view: Option<&WebView>, vault: Option<&str>, look: &[f32; 18]) {
        if let Some(view) = view {
            view.set_passwords(vault, look);
        }
    }

    pub fn open(view: &WebView) {
        view.open_passwords();
    }
}

#[cfg(not(target_os = "macos"))]
mod keychain {
    use super::{TabKey, WebView};

    pub fn import(_: &str, _: impl Fn(&str) -> bool + 'static) {}
    pub fn manage(_: &str, _: impl Fn(&str) -> bool + 'static) {}
    pub fn theme(_: &[f32; 18]) {}
    pub fn give(_: TabKey, _: Option<&WebView>, _: Option<&str>, _: &[f32; 18]) {}
}

pub use keychain::give;

impl State {
    /// Whether the tab may offer logins: never in a link preview, a sign-in page or a mini window either,
    /// whose pages are no tabs yet.
    fn offers_logins(&self, key: TabKey, level: Option<ShieldLevel>) -> bool {
        let agent = self.model.agent_profile.is_some() || self.agent_gate(key).is_some();
        let tab = Tab { enabled: AUTOFILL.on(&self.core.disk), private: key.private, agent, level };
        AVAILABLE && !self.peeks(key) && self.mini.is_none() && tab.offers_logins()
    }

    fn login_vault(&self, key: TabKey) -> Option<String> {
        let (_, profile) = self.profile_of(key).filter(|_| self.offers_logins(key, None))?;
        passwords::vault(&self.core.disk, profile, true)
    }

    pub fn give_logins_to(&self, key: TabKey, view: Option<&WebView>) {
        (self.give_vault)(key, view, self.login_vault(key).as_deref(), &self.login_look());
    }

    pub fn give_logins(&self, key: TabKey) {
        if let Some(page) = self.pages.get(&key).filter(|p| p.engine() == WebEngine::WebKit) {
            self.give_logins_to(key, page.webkit().as_deref());
        }
    }

    pub fn give_all_logins(&self) {
        self.pages.keys().for_each(|key| self.give_logins(*key));
    }

    fn login_page_shows(&self, key: TabKey) -> bool {
        !self.page_replaced() && self.tools.deck.is_none() && !self.stands_in(key)
    }

    /// Whether Fill Password has a page to act on: the one in front, in the pane used last.
    pub fn fills_passwords(&self) -> bool {
        let Some(key) = self.page_in_front().filter(|k| self.model.active == Some(*k) && self.login_page_shows(*k)) else { return false };
        let Some(tab) = self.model.tab(key).filter(|_| self.pages.get(&key).is_some_and(|p| p.engine() == WebEngine::WebKit)) else { return false };
        let dev = || self.profile_of(key).is_none_or(|(_, id)| self.core.disk.profile(id).is_ok_and(|p| p.is_dev));
        self.offers_logins(key, None) && self.offers_logins(key, Some(self.stored_level(key, &tab.url))) && !dev()
    }

    /// Opens the picker at the field that has the caret, once the page has the keyboard back.
    #[cfg(target_os = "macos")]
    pub fn fill_password(&mut self) {
        let view = self.model.active.filter(|_| self.fills_passwords()).and_then(|key| self.pages.get(&key)?.webkit());
        if let Some(view) = view {
            self.want_page_keys();
            keychain::open(&view);
        }
    }

    /// Lists the profile's saved logins, or asks for an export to import into them.
    pub fn manage_logins(&self, profile: (bool, store::Id), import: bool) {
        if self.model.profile() != Some(profile) || self.core.manages_logins(profile.0, profile.1).is_none() {
            return;
        }
        let Some(vault) = self.core.managed_vault(profile.1, import) else { return };
        let core = self.core.clone();
        let takes = move |vault: &str| core.takes_logins(vault);
        if import { keychain::import(&vault, takes) } else { keychain::manage(&vault, takes) }
    }

    /// The picker's colours, those of every question, which are opaque (S29).
    fn login_look(&self) -> [f32; 18] {
        let p = self.secure_palette();
        let colours = [p.float, p.ink, p.ink_muted, p.accent, p.hover];
        let colours = colours.map(|c| packed(c).to_be_bytes().map(|part| f32::from(part) / 255.0));
        passwords::picker_look(colours, [radius::float(), text::BODY.size, text::NOTE.size])
    }

    /// Closes the picker of a page that left the screen, and has every page's follow the window in front.
    pub fn poll_logins(&mut self) {
        let shown = self.on_screen().into_iter().filter(|key| self.login_page_shows(*key)).collect();
        let before = std::mem::replace(&mut self.logins_shown, shown);
        before.iter().filter(|key| !self.logins_shown.contains(key)).for_each(|key| self.give_logins(*key));
        if AVAILABLE && self.at == self.focused {
            let look = self.login_look();
            if self.picker_look.replace(look) != look && AUTOFILL.on(&self.core.disk) {
                keychain::theme(&look);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use browser_core::tabs::TabKey;
    use rune::{Env, Runtime, Tx};
    use shield::ShieldLevel;

    use super::{AUTOFILL, AVAILABLE};
    use crate::state::{Section, State, tests::fresh};

    const SITE: &str = "https://a.test/login";

    thread_local!(static GIVEN: RefCell<Vec<(TabKey, Option<String>)>> = const { RefCell::new(Vec::new()) });

    fn switched(on: bool) -> State {
        let mut s = fresh();
        s.give_vault = |key, _, vault, _| GIVEN.with_borrow_mut(|given| given.push((key, vault.map(str::to_owned))));
        AUTOFILL.set(&s.core.disk, on);
        s
    }

    fn open(s: &mut State) -> TabKey {
        s.new_tab(SITE);
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        key
    }

    /// What the page is given now.
    fn given(s: &State, key: TabKey) -> Option<String> {
        GIVEN.take();
        s.give_logins(key);
        last(key).expect("a WebKit page is always told")
    }

    /// What the page was given last, if it was told anything.
    fn last(key: TabKey) -> Option<Option<String>> {
        GIVEN.take().into_iter().rev().find(|(k, _)| *k == key).map(|(_, vault)| vault)
    }

    fn vault(s: &State, key: TabKey) -> Option<String> {
        browser_core::passwords::vault(&s.core.disk, s.profile_of(key).unwrap().1, false)
    }

    #[test]
    fn a_page_gets_its_profiles_vault_only_once_switched_on_and_only_where_the_engine_has_a_picker() {
        let mut s = switched(AUTOFILL.default);
        let key = open(&mut s);
        assert!(given(&s, key).is_none() && !s.fills_passwords() && vault(&s, key).is_none(), "off by default");
        s.set_switch(AUTOFILL, true);
        assert_eq!(last(key).unwrap().is_some(), AVAILABLE, "an open page follows the switch");
        assert_eq!((given(&s, key), s.fills_passwords()), (vault(&s, key), AVAILABLE));
        s.set_switch(AUTOFILL, false);
        assert_eq!(last(key), Some(None));
        assert!(!s.fills_passwords());
    }

    #[test]
    fn private_burner_and_agent_pages_get_none() {
        for enter in [State::private_space as fn(&mut State), State::open_burner, |s| s.model.agent_profile = s.model.profile().map(|(_, id)| id)] {
            let mut s = switched(true);
            enter(&mut s);
            let key = open(&mut s);
            assert!(given(&s, key).is_none() && !s.fills_passwords());
        }
    }

    #[test]
    fn a_page_at_lockdown_has_no_fill_password() {
        let mut s = switched(true);
        let key = open(&mut s);
        let profile = s.profile_of(key).unwrap().1;
        s.core.disk.set_site_override(profile, "a.test", Some(ShieldLevel::Lockdown)).unwrap();
        assert!(!s.fills_passwords(), "a site");
        s.core.disk.set_site_override(profile, "a.test", None).unwrap();
        assert_eq!(s.fills_passwords(), AVAILABLE);
        s.core.disk.set_profile_shield_level(profile, ShieldLevel::Lockdown).unwrap();
        assert!(!s.fills_passwords(), "a profile");
    }

    #[test]
    fn a_chromium_page_and_the_developer_profile_offer_no_fill_password() {
        let mut s = switched(true);
        let key = open(&mut s);
        s.pages.insert(key, crate::web::tests_chromium_page());
        GIVEN.take();
        s.give_logins(key);
        assert!(last(key).is_none() && !s.fills_passwords());
        s.developer_profile();
        let key = open(&mut s);
        assert!(given(&s, key).is_none() && !s.fills_passwords());
    }

    #[test]
    fn a_link_preview_gets_its_vault_once_it_is_a_tab() {
        let mut s = switched(true);
        let opener = open(&mut s);
        s.open_peek(Some(opener), "https://b.test/", None);
        let peek = s.tools.peek.as_ref().unwrap().key;
        s.pages.insert(peek, crate::web::tests_page());
        assert!(given(&s, peek).is_none() && !s.fills_passwords(), "nor does the page under it take the command");
        s.keep_peek(false);
        assert_eq!(last(peek).unwrap().is_some(), AVAILABLE);
        assert_eq!(s.fills_passwords(), AVAILABLE);
    }

    #[test]
    fn a_mini_window_gets_its_vault_once_it_is_a_tab() {
        let mut s = switched(true);
        s.new_tab("https://a.test/");
        assert!(s.open_mini("https://b.test/", false, &mut Tx::default()));
        let (window, tab) = (s.mini_window().unwrap().to_owned(), s.mini_tab().unwrap());
        s.show(&window);
        s.pages.insert(tab, crate::web::tests_page());
        assert!(given(&s, tab).is_none() && !s.fills_passwords());
        s.keep_mini(&mut Tx::default());
        assert_eq!(last(tab).unwrap().is_some(), AVAILABLE);
    }

    #[test]
    fn the_switch_reaches_the_pages_of_every_window() {
        let mut s = switched(false);
        let first = open(&mut s);
        s.open_window(crate::state::windows::Start::New, &mut Tx::default());
        let other = s.front.clone();
        s.show(&other);
        let second = open(&mut s);
        GIVEN.take();
        s.set_switch(AUTOFILL, true);
        let told = GIVEN.take();
        for key in [first, second] {
            assert_eq!(told.iter().filter(|(k, v)| *k == key && v.is_some() == AVAILABLE).count(), 1);
        }
    }

    #[test]
    fn in_split_view_the_command_goes_to_the_pane_used_last() {
        let mut s = switched(true);
        let (webkit, chromium) = (open(&mut s), open(&mut s));
        s.pages.insert(chromium, crate::web::tests_chromium_page());
        assert!(s.splits.join(webkit, chromium));
        s.focus_pane(chromium);
        assert!(!s.fills_passwords());
        s.focus_pane(webkit);
        assert_eq!(s.fills_passwords(), AVAILABLE);
        s.library.shelf = Some(crate::library::Shelf::History);
        assert!(!s.fills_passwords(), "a library page is in its place");
    }

    #[test]
    fn a_space_with_its_own_sign_ins_keeps_its_profiles_logins_and_another_profile_has_others() {
        let mut s = switched(true);
        let key = open(&mut s);
        let home = given(&s, key);
        s.core.disk.set_space_store(s.model.current_space().unwrap().space.id, "own-store").unwrap();
        assert_eq!(given(&s, key), home);
        crate::state::tests::new_profile(&mut s, "Work");
        let work = open(&mut s);
        assert_eq!(given(&s, work) == home, !AVAILABLE);
    }

    #[test]
    fn a_page_that_leaves_the_screen_closes_its_picker() {
        let mut s = switched(true);
        let (first, second) = (open(&mut s), open(&mut s));
        s.select_key(first);
        s.poll_logins();
        GIVEN.take();
        s.poll_logins();
        assert!(GIVEN.take().is_empty(), "nothing while it stays");
        s.select_key(second);
        s.poll_logins();
        assert!(last(first).is_some());
        let covers: [fn(&mut State, bool); 2] = [
            |s, on| {
                let key = s.model.active.unwrap();
                s.live_mut(key).failed = on.then(|| "It failed.".into());
            },
            |s, on| s.tools.deck = on.then(Default::default),
        ];
        for cover in covers {
            s.poll_logins();
            GIVEN.take();
            cover(&mut s, true);
            s.poll_logins();
            assert!(last(second).is_some() && !s.fills_passwords());
            cover(&mut s, false);
            assert_eq!(s.fills_passwords(), AVAILABLE);
        }
    }

    #[test]
    fn the_pickers_colours_stay_opaque_and_follow_the_scheme() {
        let s = switched(true);
        let look = |dark| {
            s.drawn_dark.set(dark);
            s.login_look()
        };
        let (light, dark) = (look(false), look(true));
        assert!(light[..3] != dark[..3] && light.iter().chain(&dark).all(|v| v.is_finite()));
        assert_eq!(light[16..], [13., 12.]);
        let mut themed = switched(true);
        let css = "@tarn-theme { name: \"Rust\"; scheme: dark; }\n:root { --tarn-page: #402510; --tarn-surface: #503018; --tarn-text: #ffd9a0; --tarn-accent: #ff8a50; }";
        themed.add_css(crate::themes::library::Kind::Theme, Ok(css.into()));
        themed.theme = crate::state::Theme::Dark;
        themed.drawn_dark.set(true);
        assert_ne!(themed.palette(true).ink, s.palette(true).ink, "the theme is in use");
        assert_eq!(themed.login_look()[3..], dark[3..], "no theme reaches what is drawn on the picker");
    }

    fn settings(s: State) -> Vec<String> {
        let mut s = s;
        s.section = Section::Privacy;
        let mut rt = Runtime::new(s, crate::settings::view, (900.0, 3000.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        rt.accessibility_tree().nodes.iter().filter_map(|(_, n)| n.label().map(|l| l.to_string())).collect()
    }

    #[test]
    fn settings_shows_the_switch_and_the_logins_of_a_saved_profile_only() {
        let has = |labels: &[String], label: &str| labels.iter().any(|l| l == label);
        let off = settings(switched(false));
        assert_eq!((has(&off, "AutoFill passwords"), has(&off, "Manage…")), (AVAILABLE, false));
        let on = settings(switched(true));
        assert_eq!((has(&on, "Manage…"), has(&on, "Import from Safari…")), (AVAILABLE, AVAILABLE));
        let mut s = switched(true);
        s.core.disk.set_profile_shield_level(s.model.profile().unwrap().1, ShieldLevel::Lockdown).unwrap();
        let locked = settings(s);
        assert_eq!((has(&locked, "Manage…"), has(&locked, "Import from Safari…")), (AVAILABLE, false));
        s = switched(true);
        s.private_space();
        assert!(!has(&settings(s), "Manage…"));
    }
}

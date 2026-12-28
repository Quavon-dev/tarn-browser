// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user's own style sheet for a site, written in the site card and kept per profile; a private
//! space keeps it in memory only.

use browser_core::settings::save_site_css;
use rune::{TextEdit, Tx};

use super::*;

pub struct Styles {
    pub text: TextEdit,
    /// Private or not, and the profile and host whose style sheet is being edited.
    pub editing: Option<(bool, Id, String)>,
    pub error: Option<String>,
}

impl Default for Styles {
    fn default() -> Self {
        Styles { text: TextEdit::new(""), editing: None, error: None }
    }
}

impl State {
    pub fn site_css(&self) -> String {
        let Some((key, profile, host)) = self.current_site() else { return String::new() };
        self.core.store(key.private).site_css_for(profile, &host).unwrap_or_default()
    }

    pub fn edits_site_css(&self) -> bool {
        let site = self.current_site().map(|(key, profile, host)| (key.private, profile, host));
        site.is_some() && self.safety.styles.editing == site
    }

    pub fn edit_site_css(&mut self, tx: &mut Tx) {
        let Some((key, profile, host)) = self.current_site() else { return };
        let text = TextEdit::new(self.site_css());
        self.safety.styles = Styles { text, editing: Some((key.private, profile, host)), error: None };
        tx.focus_when_shown("site-css", false);
    }

    /// Saves what was typed for the site the card shows; its open pages load again with it.
    pub fn save_site_css(&mut self) {
        if !self.edits_site_css() {
            return;
        }
        let Some((private, profile, host)) = self.safety.styles.editing.clone() else { return };
        if let Err(why) = save_site_css(self.core.store(private), profile, &host, &self.safety.styles.text.text) {
            self.safety.styles.error = Some(why);
            return;
        }
        self.safety.styles = Styles::default();
        if let Some(rt) = self.core.profiles.borrow().get(&(private, profile)) {
            crate::web::apply_styles(&self.core, private, profile, rt);
        }
        self.rebuild_site(private, profile, &host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_sites_css_is_kept_for_that_site_and_profile_only() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.edit_site_css(&mut Tx::default());
        s.safety.styles.text = TextEdit::new("p { color: red }");
        s.new_tab("https://b.test/");
        s.save_site_css();
        assert_eq!(s.site_css(), "", "typed for another site");
        s.edit_site_css(&mut Tx::default());
        s.safety.styles.text = TextEdit::new("p { color: red }");
        s.save_site_css();
        assert_eq!((s.site_css(), s.safety.styles.editing.is_none()), ("p { color: red }".to_owned(), true));
        s.edit_site_css(&mut Tx::default());
        s.safety.styles.text = TextEdit::new("x".repeat(store::MAX_SITE_CSS + 1));
        s.save_site_css();
        assert!(s.safety.styles.error.is_some() && s.edits_site_css(), "what was typed stays to be shortened");
        assert_eq!(s.core.disk.site_css(s.model.profile().unwrap().1).unwrap(), [("b.test".to_owned(), "p { color: red }".to_owned())]);
    }

    #[test]
    fn css_written_in_a_private_space_never_reaches_the_disk() {
        let mut s = fresh();
        s.private_space();
        s.new_tab("https://a.test/");
        s.edit_site_css(&mut Tx::default());
        s.safety.styles.text = TextEdit::new("p{}");
        s.save_site_css();
        assert_eq!(s.site_css(), "p{}");
        assert!(s.core.disk.profiles().unwrap().iter().all(|p| s.core.disk.site_css(p.id).unwrap().is_empty()));
    }
}

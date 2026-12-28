// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user's own script for a site (threat model S34): written in the site card, kept per profile,
//! and run only once both the setting and that script are on.

use std::time::Instant;

use browser_core::settings::{self, SITE_SCRIPTS, enabled_site_script_hosts, runnable_site_scripts, site_scripts};
use rune::{TextEdit, Tx};
use store::SiteScript;

use super::*;

pub struct Scripts {
    pub text: TextEdit,
    /// The profile and host whose script is being edited.
    pub editing: Option<(Id, String)>,
    /// The host whose script the next click turns on, once the user read what it can do.
    pub armed: Option<(String, Instant)>,
    pub error: Option<String>,
}

impl Default for Scripts {
    fn default() -> Self {
        Scripts { text: TextEdit::new(""), editing: None, armed: None, error: None }
    }
}

impl State {
    /// The current site's profile, host and script; none in a private space, where none ever runs.
    pub fn site_script(&self) -> Option<(Id, String, Option<SiteScript>)> {
        let (key, profile, host) = self.current_site().filter(|(key, ..)| !key.private)?;
        let host = host.trim_end_matches('.').to_owned();
        let script = self.core.store(key.private).site_script_for(profile, &host).ok().flatten();
        Some((profile, host, script))
    }

    /// Opens the site card with the site's script ready to edit.
    pub fn edit_site_script(&mut self, tx: &mut Tx) {
        let Some((profile, host, script)) = self.site_script() else {
            return self.show_toast("Site scripts are for a site's own page, outside private spaces");
        };
        if !self.safety.site_card {
            self.toggle_site_card(tx);
        }
        if self.unsaved_script().is_none() {
            let text = TextEdit::new(script.map(|s| s.js).unwrap_or_default());
            self.safety.scripts = Scripts { text, editing: Some((profile, host)), ..Default::default() };
        }
        tx.focus_when_shown("site-script", false);
    }

    /// The host of the script being edited, while what was typed is not what is stored.
    pub fn unsaved_script(&self) -> Option<&str> {
        let (profile, host) = self.safety.scripts.editing.as_ref()?;
        let stored = self.core.disk.site_script_for(*profile, host).ok().flatten().map(|s| s.js).unwrap_or_default();
        (self.safety.scripts.text.text != stored).then_some(host)
    }

    /// Saves what was typed for the site it was opened for, whichever page is shown by now.
    pub fn save_site_script(&mut self) {
        let Some((profile, host)) = self.safety.scripts.editing.clone() else { return };
        let js = self.safety.scripts.text.text.clone();
        match settings::save_site_script(&self.core.disk, profile, &host, &js) {
            Ok(changes) => {
                self.safety.scripts = Scripts::default();
                if changes {
                    self.scripts_changed(profile, &[host], js.trim().is_empty());
                }
            }
            Err(why) => self.safety.scripts.error = Some(why),
        }
    }

    /// Turns the site's script off, or on with a second click after the card says what it can do.
    pub fn toggle_site_script(&mut self) {
        let Some((profile, host, Some(script))) = self.site_script() else { return };
        let on = !script.enabled;
        let mut armed = self.safety.scripts.armed.take();
        if on && !settings::second_click(&mut armed, host.clone(), |since| !self.waits(since)) {
            self.safety.scripts.armed = armed;
            return;
        }
        self.enable_site_script(profile, &host, on);
    }

    /// The site card asks for the second click that turns the site's script on.
    pub fn asks_in_site_card(&self) -> bool {
        let armed = self.safety.scripts.armed.as_ref();
        armed.is_some_and(|(host, _)| self.site_script().is_some_and(|(_, shown, _)| shown == *host))
    }

    pub fn enable_site_script(&mut self, profile: Id, host: &str, on: bool) {
        if self.core.disk.set_site_script_enabled(profile, host, on).is_ok() {
            self.scripts_changed(profile, &[host.to_owned()], !on);
        }
    }

    /// The setting every site script needs.
    pub fn set_site_scripts(&mut self, on: bool) {
        if self.core.disk.set_setting(SITE_SCRIPTS, if on { "on" } else { "off" }).is_err() {
            return;
        }
        let hosts = enabled_site_script_hosts(&self.core.disk);
        let profiles: Vec<Id> = self.core.profiles.borrow().keys().filter(|(private, _)| !private).map(|(_, id)| *id).collect();
        for profile in profiles {
            self.load_scripted(profile, &hosts, !on);
        }
    }

    pub fn demo_script(&mut self) {
        let Some((profile, host, _)) = self.site_script() else { return };
        let js = "document.body.style.fontSize = '18px'";
        self.core.disk.set_site_script(profile, &host, js).ok();
        self.safety.site_card = true;
        self.safety.scripts = Scripts { text: TextEdit::new(js), editing: Some((profile, host.clone())), armed: Some((host, Instant::now())), error: None };
    }

    /// The script stays unsaved while the card is another site's.
    pub fn demo_draft(&mut self) {
        self.safety.scripts.text = TextEdit::new("document.title = 'Mine'");
        self.safety.scripts.armed = None;
        if let Some((_, host)) = &mut self.safety.scripts.editing {
            *host = "news.example".into();
        }
    }

    fn scripts_changed(&mut self, profile: Id, hosts: &[String], stopped: bool) {
        if site_scripts(&self.core.disk) {
            self.load_scripted(profile, hosts, stopped);
        }
    }

    /// Loads the open pages of `hosts` again with the scripts that run now. A Chromium page keeps
    /// the scripts it was made with wherever it goes, so when one `stopped` all of them are made again.
    fn load_scripted(&mut self, profile: Id, hosts: &[String], stopped: bool) {
        let scripts = runnable_site_scripts(&self.core.disk, &self.core.disk, profile, false);
        if let Some(rt) = self.core.profiles.borrow().get(&(false, profile)) {
            for data in rt.stores() {
                data.set_site_scripts(&scripts);
            }
        }
        for host in hosts {
            self.rebuild_site(false, profile, host);
        }
        if stopped {
            self.each_window(|s| {
                let chromium = |k: &TabKey| s.profile_of(*k) == Some((false, profile)) && s.pages[k].engine() == WebEngine::Chromium;
                for key in s.pages.keys().copied().filter(chromium).collect::<Vec<_>>() {
                    s.drop_page(key);
                }
                s.sync();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn runs(s: &State) -> Vec<(String, String)> {
        let (_, profile) = s.model.profile().unwrap();
        runnable_site_scripts(&s.core.disk, &s.core.disk, profile, false)
    }

    #[test]
    fn a_site_script_runs_only_with_the_setting_and_after_a_second_click() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.edit_site_script(&mut Tx::default());
        assert!(s.safety.site_card && s.site_script().unwrap().2.is_none());
        s.safety.scripts.text = TextEdit::new("document.title = 'mine'");
        s.save_site_script();
        let enabled = |s: &State| s.site_script().unwrap().2.unwrap().enabled;
        assert!(!enabled(&s) && s.safety.scripts.editing.is_none(), "a new one is off");
        s.toggle_site_script();
        s.toggle_site_script();
        assert!(!enabled(&s), "a double click does not count as reading the warning");
        s.safety.scripts.armed = Some(("b.test".into(), Instant::now() - browser_core::prompts::BYPASS_DELAY));
        s.toggle_site_script();
        assert!(!enabled(&s), "nor does one for another site");
        s.safety.scripts.armed = Some(("a.test".into(), Instant::now() - browser_core::prompts::BYPASS_DELAY));
        s.toggle_site_script();
        assert!(enabled(&s) && runs(&s).is_empty(), "the setting is off by default");
        s.set_site_scripts(true);
        assert_eq!(runs(&s), [("a.test".to_owned(), "document.title = 'mine'".to_owned())]);
        s.toggle_site_script();
        assert!(!enabled(&s) && runs(&s).is_empty(), "off takes one click");
    }

    #[test]
    fn a_script_is_saved_only_for_the_site_it_was_opened_for() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.edit_site_script(&mut Tx::default());
        s.safety.scripts.text = TextEdit::new("1");
        s.new_tab("https://b.test/");
        s.edit_site_script(&mut Tx::default());
        s.close_site_card();
        s.toggle_site_card(&mut Tx::default());
        assert_eq!((s.unsaved_script(), &*s.safety.scripts.text.text), (Some("a.test"), "1"), "text typed for one site waits for an answer");
        s.save_site_script();
        assert!(s.site_script().unwrap().2.is_none());
        let profile = s.model.profile().unwrap().1;
        assert_eq!(s.core.disk.site_script_for(profile, "a.test").unwrap().unwrap().js, "1");
        s.edit_site_script(&mut Tx::default());
        s.safety.scripts.text = TextEdit::new("x".repeat(store::MAX_SITE_SCRIPT + 1));
        s.save_site_script();
        assert!(s.safety.scripts.error.is_some() && s.site_script().unwrap().2.is_none());
    }
}

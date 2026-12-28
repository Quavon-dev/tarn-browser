// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use browser_core::site;

impl State {
    pub fn current_site(&self) -> Option<(TabKey, Id, String)> {
        let t = self.model.active_tab()?;
        let key = self.model.active?;
        Some((key, self.profile_of(key)?.1, site::mute_host(&t.url)?))
    }

    /// An address the user opens, without the tracking parameters its Shield level strips; what
    /// was taken out counts on the Shield card. Links from pages are left alone.
    pub fn clean(&self, url: &str) -> String {
        url::Url::parse(url).map_or_else(|_| url.to_owned(), |u| self.core.clean_counted_url(self.model.profile(), u).into())
    }

    /// The space a rule (“Always open in”) sends new tabs of `url` to.
    pub fn routed_space(&self, url: &str) -> Option<usize> {
        let rules = self.core.disk.space_rules().unwrap_or_default();
        let to = url::Url::parse(url).ok().and_then(|u| browser_core::routing::route(&rules, &u, self.model.private()));
        to.and_then(|id| self.model.spaces.iter().position(|s| !s.private && s.space.id == id))
    }

    /// Shows the space a rule sends new tabs of `url` to. True when it did.
    pub fn follow_route(&mut self, url: &str) -> bool {
        let ix = self.routed_space(url).filter(|ix| *ix != self.model.space_ix);
        if let Some(ix) = ix {
            self.switch_space(ix);
        }
        ix.is_some()
    }

    fn matching_pages(&self, key: TabKey, profile: Id, host: &str) -> Vec<TabKey> {
        site::tabs_on_host(
            self.pages.keys().copied(),
            key.private,
            profile,
            host,
            |k| self.profile_of(k).map(|p| p.1),
            |k| {
                if let Some(t) = self.model.tab(k) {
                    return site::mute_host(&t.url);
                }
                site::mute_host(&self.core.store(k.private).tab(k.id).ok()?.url)
            },
        )
    }

    pub(super) fn apply_sites(&mut self) {
        let Some((private, profile)) = self.model.profile() else { return };
        for tab in &self.model.tabs {
            let key = self.model.key(tab);
            let Some(page) = self.pages.get(&key) else { continue };
            if page.osr().is_none() && page.webkit().is_none() {
                continue;
            }
            let live = self.live.entry(key).or_default();
            if live.applied_url.as_deref() == Some(&tab.url) {
                continue;
            }
            let previous = live.applied_url.replace(tab.url.clone()).and_then(|url| site::mute_host(&url));
            let host = site::mute_host(&tab.url);
            if previous.is_some() && previous == host {
                continue;
            }
            site::keep_unsaved_mute(&mut live.unsaved_mute, &tab.url);
            let store = self.core.store(private);
            let zoom = host.as_ref().and_then(|h| store.site_zoom(profile, h).ok().flatten());
            page.set_zoom(zoom.unwrap_or(1.0));
            let muted = host.is_some_and(|h| site::site_muted(&h, &store.muted_sites(profile).unwrap_or_default(), live.unsaved_mute.as_deref()));
            page.set_muted(muted);
        }
    }

    pub fn remember_zoom(&self, zoom: f64) {
        let Some((key, profile, host)) = self.current_site() else { return };
        let Some(t) = self.model.tab(key) else { return };
        let Some(saved) = site::zoom_to_save(zoom, self.model.level_for(&self.core, key, &t.url)) else { return };
        if self.core.store(key.private).set_site_zoom(profile, &host, saved).is_ok() {
            for k in self.matching_pages(key, profile, &host) {
                if k != key {
                    self.pages[&k].set_zoom(zoom);
                }
            }
        }
    }

    pub fn mute_site(&mut self) {
        if let Some(key) = self.model.active {
            self.mute_site_of(key);
        }
    }

    /// Whether the tab's site is muted, also while it sleeps; `None` without a site.
    pub fn site_muted(&self, key: TabKey) -> Option<bool> {
        let host = site::mute_host(&self.model.tab(key)?.url)?;
        if let Some(page) = self.pages.get(&key) {
            return Some(page.is_muted());
        }
        let sites = self.core.store(key.private).muted_sites(self.profile_of(key)?.1).unwrap_or_default();
        Some(site::site_muted(&host, &sites, self.live.get(&key).and_then(|l| l.unsaved_mute.as_deref())))
    }

    /// Whether the shown tab's site is muted.
    pub fn shown_site_muted(&self) -> bool {
        self.model.active.and_then(|key| self.site_muted(key)) == Some(true)
    }

    /// Mutes or unmutes the tab's site in its profile, for its open tabs and later visits; Lockdown
    /// saves nothing.
    pub fn mute_site_of(&mut self, key: TabKey) {
        let (Some(muted), Some((_, profile)), Some(t)) = (self.site_muted(key).map(|m| !m), self.profile_of(key), self.model.tab(key)) else { return };
        let (Some(host), save) = (site::mute_host(&t.url), site::saves_mute(muted, self.model.level_for(&self.core, key, &t.url))) else { return };
        let keys = self.matching_pages(key, profile, &host);
        let tabs = self.live.iter_mut().filter(|(k, _)| keys.contains(k)).map(|(_, l)| &mut l.unsaved_mute);
        site::set_site_muted(self.core.store(key.private), profile, &host, muted, save, tabs);
        for k in keys {
            self.pages[&k].set_muted(muted);
        }
        let host = browser_core::command::host_tail(host.trim_start_matches("www."), 40);
        self.show_toast(format!("{} {host}", if muted { "Muted" } else { "Unmuted" }));
        self.sync();
    }

    /// Whether ad, tracker and cookie-banner blocking is off for `host` in the current profile.
    pub fn site_paused(&self, host: &str) -> bool {
        self.model.profile().is_some_and(|p| self.core.profiles.borrow().get(&p).is_some_and(|rt| rt.rules.paused.borrow().contains(host)))
    }

    /// Turns that blocking off or on for `host`; its open pages load again. Malware rules stay on.
    pub fn pause_site(&mut self, host: &str, paused: bool) {
        let Some((private, profile)) = self.model.profile() else { return };
        if self.core.store(private).set_site_paused(profile, host, paused).is_err() {
            return;
        }
        if let Some(rt) = self.core.profiles.borrow().get(&(private, profile)) {
            let mut hosts = rt.rules.paused.borrow_mut();
            if paused {
                hosts.insert(host.to_owned())
            } else {
                hosts.remove(host)
            };
        }
        crate::web::resync_shield(&self.core);
        self.rebuild_site(private, profile, host);
    }

    pub fn toggle_pause(&mut self) {
        let Some(host) = self.current_site().map(|(.., h)| h.trim_end_matches('.').to_owned()) else { return };
        let paused = !self.site_paused(&host);
        self.pause_site(&host, paused);
        self.show_toast(if paused { format!("Blocking is off for {host}") } else { format!("Blocking is on for {host}") });
    }

    /// Makes the open pages of `host` again with its new settings.
    pub(super) fn rebuild_site(&mut self, private: bool, profile: Id, host: &str) {
        self.each_window(|s| {
            for key in s.matching_pages(TabKey { private, id: 0 }, profile, host) {
                s.drop_page(key);
            }
            s.sync();
        });
    }

    /// Asks the current site's pages for a dark appearance, or stops asking.
    pub fn site_dark(&mut self, dark: bool) {
        let Some((key, profile, host)) = self.current_site() else { return };
        if self.core.store(key.private).set_site_dark(profile, &host, dark).is_err() {
            return;
        }
        if let Some(rt) = self.core.profiles.borrow().get(&(key.private, profile)) {
            crate::web::apply_styles(&self.core, key.private, profile, rt);
        }
        self.rebuild_site(key.private, profile, &host);
    }

    pub fn toggle_site_dark(&mut self) {
        if let Some((key, profile, host)) = self.current_site() {
            let dark = self.core.store(key.private).site_is_dark(profile, &host).unwrap_or(false);
            self.site_dark(!dark);
        }
    }

    /// Sends new tabs of `host` to a space, or wherever they are opened with `None`.
    pub fn route_site(&mut self, host: &str, space: Option<Id>) {
        let disk = &self.core.disk;
        match space {
            Some(id) => {
                if disk.set_space_rule(host, id).is_err() {
                    self.warn("Tarn could not save this rule");
                }
            }
            None => {
                for rule in disk.space_rules().unwrap_or_default().into_iter().filter(|r| r.host_pattern == host) {
                    disk.delete_space_rule(rule.id).ok();
                }
            }
        }
    }

    /// The selectors of the elements hidden on `host`; a private space keeps none.
    pub fn hidden_elements(&self, host: &str) -> Vec<String> {
        let Some((false, profile)) = self.model.profile() else { return Vec::new() };
        self.core.disk.zapped_elements(profile).unwrap_or_default().into_iter().filter(|(h, _)| h == host).map(|(_, s)| s).collect()
    }

    /// Shows an element hidden on `host` again, or all of them.
    pub fn unhide(&mut self, host: &str, selector: Option<&str>) {
        let Some((false, profile)) = self.model.profile() else { return };
        if self.core.disk.unzap_element(profile, host, selector).is_ok() {
            self.restyle(profile);
        }
    }

    /// Puts the profile's hidden elements and site styles into its open pages.
    pub fn restyle(&mut self, profile: Id) {
        crate::web::apply_hidden(&self.core, profile);
        self.each_window(|s| {
            for (key, page) in &s.pages {
                if let Some(v) = page.osr().filter(|_| s.profile_of(*key) == Some((false, profile))) {
                    crate::web::style(&s.core, (false, profile), &v);
                }
            }
        });
    }

    /// Takes away a site's own Shield level from Settings; the profile's pages are made again.
    pub fn remove_override(&mut self, host: &str) {
        let Some((private, profile)) = self.model.profile() else { return };
        self.override_site(private, profile, host, None);
    }

    /// Forgets a saved zoom, or every one of the profile's; open pages of the site follow.
    pub fn forget_zoom(&mut self, host: Option<&str>) {
        let Some((private, profile)) = self.model.profile() else { return };
        let store = self.core.store(private);
        let hosts = match host {
            Some(host) => vec![host.to_owned()],
            None => store.site_zooms(profile).unwrap_or_default().into_iter().map(|(h, _)| h).collect(),
        };
        for host in &hosts {
            store.set_site_zoom(profile, host, None).ok();
            for key in self.matching_pages(TabKey { private, id: 0 }, profile, host) {
                self.pages[&key].set_zoom(1.0);
            }
        }
    }

    pub fn unmute_site(&mut self, host: &str) {
        let Some((private, profile)) = self.model.profile() else { return };
        let keys = self.matching_pages(TabKey { private, id: 0 }, profile, host);
        let tabs = self.live.iter_mut().filter(|(k, _)| keys.contains(k)).map(|(_, l)| &mut l.unsaved_mute);
        site::set_site_muted(self.core.store(private), profile, host, false, true, tabs);
        for key in keys {
            self.pages[&key].set_muted(false);
        }
        self.sync();
    }

    pub fn site_shield(&mut self, level: Option<ShieldLevel>) {
        let Some((key, profile, host)) = self.current_site() else { return };
        self.override_site(key.private, profile, &host, level);
    }

    fn override_site(&mut self, private: bool, profile: Id, host: &str, level: Option<ShieldLevel>) {
        let key = TabKey { private, id: 0 };
        if self.model.shield_fixed(private, profile) {
            return self.show_toast("An agent's window stays at Strict");
        }
        if self.core.set_site_override(key.private, profile, host.trim_end_matches('.'), level).is_err() {
            return;
        }
        crate::web::resync_profile(&self.core, (private, profile));
        if level == Some(ShieldLevel::Lockdown) {
            crate::web::seats(&self.core, (private, profile)).iter().for_each(|seat| engine::osr::clear_site(seat, host, true, || {}));
        }
        self.drop_pages_of((private, profile));
        self.save_recent();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sleeping_tabs_site_can_be_muted_for_later_visits() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.new_tab("https://a.test/other");
        let other = s.model.active.unwrap();
        s.pages.clear();
        assert_eq!(s.site_muted(key), Some(false));
        s.mute_site_of(key);
        assert_eq!((s.site_muted(key), s.site_muted(other)), (Some(true), Some(true)));
        assert!([key, other].iter().all(|k| s.tab(*k).unwrap().muted), "a sleeping tab shows its speaker too");
        s.pages.clear();
        s.mute_site_of(other);
        assert_eq!(s.site_muted(key), Some(false));
        assert!([key, other].iter().all(|k| !s.tab(*k).unwrap().muted));
    }
}

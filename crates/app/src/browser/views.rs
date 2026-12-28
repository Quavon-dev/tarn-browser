// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[cfg(feature = "chromium")]
static CHROMIUM_FAILURE_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Where a view keeps its website data: private or not, the profile and the store of the space, when
/// it keeps its own (`Space::data_store_uuid`).
pub(crate) type Home<'a> = (bool, Id, Option<&'a str>);

impl Browser {
    pub(crate) fn store(&self, private: bool) -> &Store {
        self.core.store(private)
    }

    pub fn page(&self, key: TabKey) -> PageState {
        self.pages.get(&key).cloned().unwrap_or_default()
    }

    pub fn loading(&self, key: TabKey) -> bool {
        self.pages.get(&key).is_some_and(|p| p.loading)
    }

    /// Books the redraw of the spinners' next step while a spinner of this space turns.
    pub(crate) fn keep_spinning(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reloading = self.reload_spin.is_some_and(|(_, at)| at.elapsed() < crate::toolbar::SPIN);
        if self.spinning || self.still() || !reloading && !self.model.tabs.iter().any(|t| self.loading(self.model.key(t))) {
            return;
        }
        self.spinning = true;
        spin_step(window, cx.entity().downgrade(), Instant::now());
    }

    /// Whether spinners stand still: motion is reduced or Tarn is in the background.
    pub(crate) fn still(&self) -> bool {
        !engine::app_active() || self.pref(crate::prefs::Pref::ReduceMotion)
    }

    pub(crate) fn reload_spaces(&mut self) {
        self.model.reload_spaces(&self.core);
    }

    pub(crate) fn reload_space(&mut self) {
        let old = self.model.reload_space(&self.core);
        self.space_shown(&old);
    }

    /// Catches the shell up with the current space's lists: its profile's site icons, the tabs
    /// that fade in and its bookmarks.
    pub(crate) fn space_shown(&mut self, old: &[Tab]) {
        self.note_new_tabs(old);
        let profile = self.model.profile();
        if let Some((private, profile_id)) = profile {
            self.load_favicons(private, profile_id);
        }
        if profile != self.bookmarks_of {
            self.bookmarks_of = profile;
            self.bookmark_folders_open.shown(profile);
            self.set_bookmarks(profile.map(|(private, id)| self.store(private).bookmarks(id).unwrap_or_default()).unwrap_or_default());
        }
    }

    /// A space's tabs, folders and groups as stored, with its profile's site icons loaded.
    pub(crate) fn space_lists(&mut self, ix: usize) -> browser_core::tabs::Lists {
        if let Some(space) = self.model.spaces.get(ix) {
            self.load_favicons(space.private, space.space.profile_id);
        }
        self.model.space_lists(&self.core, ix)
    }

    /// Stored icons are small 64 px PNGs, so a profile's set is read once and kept in memory.
    pub(super) fn load_favicons(&mut self, private: bool, profile_id: Id) {
        let store = self.core.store(private);
        self.favicons.load(&(private, profile_id), || {
            let icons = store.favicons(profile_id).unwrap_or_default();
            let icons = icons.into_iter().map(|(host, png)| (host, Arc::new(Image::from_bytes(ImageFormat::Png, png)))).collect();
            (icons, store.stale_favicons(profile_id, now() - favicon::MAX_AGE).unwrap_or_default())
        });
        self.favicon_memo.take();
    }

    pub(super) fn runtime(&mut self, private: bool, profile_id: Id) -> Option<Ref<'_, ProfileRuntime>> {
        let downloads = || -> Rc<dyn Fn(Event)> {
            let events = self.core.downloads.clone();
            Rc::new(move |event| drop(events.unbounded_send((private, profile_id, event))))
        };
        if self.core.open_profile(private, profile_id, downloads)? {
            self.prepare_stores(private, profile_id);
        }
        self.loaded(private, profile_id)
    }

    /// Gives every store of an open profile its Shield lists, scripts and other settings.
    fn prepare_stores(&self, private: bool, profile_id: Id) {
        let profiles = self.core.profiles.borrow();
        for data in profiles[&(private, profile_id)].stores() {
            self.core.apply_blocking_to(data);
            data.set_sort_downloads(self.pref(crate::prefs::Pref::SortDownloads));
        }
        drop(profiles);
        self.core.apply_extensions(private, profile_id);
        if !private {
            crate::tarn_ext::opened(&self.core, profile_id);
        }
        self.apply_site_styles(private, profile_id);
        crate::site_settings::apply_site_scripts(&self.core, private, profile_id);
        if !private {
            self.apply_cert_exceptions(profile_id);
        }
        crate::zaps::apply(&self.core, private, profile_id);
        // Chromium refuses a profile's requests until its Shield choices arrive.
        #[cfg(windows)]
        self.core.sync_shield();
    }

    /// Gives a saved space a store of its own or takes the one it names away; every window's pages of it
    /// load again.
    pub(crate) fn set_space_isolated(&mut self, space: &SpaceRef, on: bool, cx: &mut Context<Self>) {
        let profile = space.space.profile_id;
        if let Err(e) = self.core.set_space_isolated(space, on) {
            self.warning = Some(format!("The space's website data could not be changed ({e})."));
        } else if on {
            self.prepare_opened_stores(profile);
        }
        self.reload_spaces();
        Self::sync_other_windows(cx);
        cx.notify();
    }

    /// Prepares the stores of a saved profile again after a space of it got its own.
    pub(crate) fn prepare_opened_stores(&mut self, profile: Id) {
        if self.loaded(false, profile).is_some() {
            self.prepare_stores(false, profile);
        }
    }

    /// The store of the space the tab is stored in, when it keeps its own.
    pub(crate) fn space_store(&self, key: TabKey) -> Option<String> {
        self.model.stored_space(&self.core, key)?.space.data_store_uuid.clone()
    }

    /// The runtime of a profile already opened; the borrow ends with the returned guard.
    pub(crate) fn loaded(&self, private: bool, profile_id: Id) -> Option<Ref<'_, ProfileRuntime>> {
        Ref::filter_map(self.core.profiles.borrow(), |p| p.get(&(private, profile_id))).ok()
    }

    pub fn set_filter_updates(&mut self, on: bool, cx: &mut Context<Self>) {
        match self.core.disk.set_setting(filters::SETTING, if on { "on" } else { "off" }) {
            Ok(()) => {
                self.core.filters.borrow_mut().updates = on;
                if self.warning.as_deref().is_some_and(|w| w.starts_with(FILTER_SETTING_WARNING)) {
                    self.warning = None;
                }
            }
            Err(e) => self.warning = Some(format!("{FILTER_SETTING_WARNING} ({e}).")),
        }
        cx.notify();
    }

    pub(super) fn current_runtime(&mut self) -> Option<Ref<'_, ProfileRuntime>> {
        let space = self.model.current_space()?;
        let (private, profile_id) = (space.private, space.space.profile_id);
        self.runtime(private, profile_id)
    }

    pub fn level_for(&self, url: &str) -> ShieldLevel {
        let Some((private, profile_id)) = self.model.profile() else { return ShieldLevel::default() };
        self.core.level(private, profile_id, Url::parse(url).ok().as_ref()).unwrap_or_default()
    }

    pub fn has_override(&self, host: &str) -> bool {
        self.model.profile().is_some_and(|(private, profile_id)| self.core.has_override(private, profile_id, host))
    }

    /// Events are tagged with the view that sent them, so a replaced view's late events are dropped.
    pub(crate) fn sink(&mut self, key: TabKey) -> Rc<dyn Fn(Event)> {
        self.next_generation += 1;
        let generation = self.next_generation;
        self.view_generation.insert(key, generation);
        let events = self.events.clone();
        Rc::new(move |event| {
            events.unbounded_send(Msg::Tab(key, generation, event)).ok();
        })
    }

    /// Events of the link peek's view, tagged so a closed peek's late events are dropped.
    pub(crate) fn peek_sink(&mut self) -> (u64, Rc<dyn Fn(Event)>) {
        self.next_generation += 1;
        let (generation, events) = (self.next_generation, self.events.clone());
        (generation, Rc::new(move |event| drop(events.unbounded_send(Msg::Peek(generation, event)))))
    }

    /// The profile `key`'s view belongs to, also for a tab of a space the window does not show.
    #[cfg(feature = "chromium")]
    fn view_profile(&self, key: TabKey) -> Option<(bool, Id)> {
        self.profile_of(key).map(|profile| (key.private, profile)).or_else(|| self.model.profile())
    }

    #[cfg(feature = "chromium")]
    pub(crate) fn web_engine_for(&mut self, key: TabKey, url: &str) -> WebEngine {
        if self.space_store(key).is_some() {
            return WebEngine::WebKit;
        }
        let tab = self.model.tab(key).cloned().or_else(|| self.store(key.private).tab(key.id).ok()).and_then(|t| t.web_engine);
        let Some((private, profile_id)) = self.view_profile(key).filter(|_| self.model.agent_profile.is_none()) else { return WebEngine::WebKit };
        self.web_engine_in(private, profile_id, tab, Url::parse(url).ok().as_ref())
    }

    /// The engine a tab of the profile asking for `tab` and showing `url` gets.
    #[cfg(feature = "chromium")]
    pub(crate) fn web_engine_in(&mut self, private: bool, profile_id: Id, tab: Option<WebEngine>, url: Option<&Url>) -> WebEngine {
        self.runtime(private, profile_id);
        self.core.web_engine(private, profile_id, tab, url).unwrap_or(WebEngine::WebKit)
    }

    /// A web view of the store of `home` with the Shield rules for `url`; none while that store is
    /// not open.
    pub(crate) fn web_view(&mut self, host: &Host, home: Home, url: &str, sink: Rc<dyn Fn(Event)>) -> Option<WebView> {
        self.make_view(host, home, url, None, sink)
    }

    /// As `web_view`; `hidden` makes a view without extensions or the inspector, in the store it
    /// names or else the profile's own.
    pub(super) fn make_view(
        &mut self,
        host: &Host,
        (private, profile_id, store): Home,
        url: &str,
        hidden: Option<Option<&DataStore>>,
        sink: Rc<dyn Fn(Event)>,
    ) -> Option<WebView> {
        let (developer, local) = (self.developer, self.pref(crate::prefs::Pref::LocalDevtools));
        let sets = self.core.sets.clone();
        let extensions = self.model.agent_profile.is_none() && hidden.is_none();
        let rt = self.runtime(private, profile_id)?;
        let site_for = browser_core::site::site_for(rt.profile.clone(), rt.overrides.clone(), rt.rules.clone(), sets);
        let site = Url::parse(url).map_or(nav_policy::Site::new(rt.profile.shield_level), |u| site_for(&u));
        // Nothing is committed yet; a page that only its address makes inspectable is judged once it commits.
        let inspectable = hidden.is_none() && browser_core::devtools::inspectable(developer, rt.profile.is_dev, local, private, site.level, None);
        let features = engine::Features { filtered: site.filtered, extensions };
        let data = match hidden.flatten() {
            Some(data) => data,
            None => rt.data_of(store)?,
        };
        Some(WebView::new(host, data, site.level, features, inspectable, site_for, sink))
    }

    #[cfg_attr(not(feature = "chromium"), allow(unused_variables))]
    pub(crate) fn create_view(&mut self, key: TabKey, url: &str, cx: &mut Context<Self>) -> Option<Rc<WebView>> {
        let host = self.host.clone()?;
        let sink = self.sink(key);
        let space = self.model.stored_space(&self.core, key)?;
        let (private, profile_id, store) = (space.private, space.space.profile_id, space.space.data_store_uuid.clone());
        if self.core.awaits_extensions(private, profile_id) {
            return None;
        }
        #[cfg(feature = "chromium")]
        let wants_chromium = !private && self.web_engine_for(key, url) == WebEngine::Chromium;
        #[cfg(feature = "chromium")]
        if wants_chromium && !self.chromium_current(key, cx) {
            return None;
        }
        #[cfg(feature = "chromium")]
        let developer = self.developer;
        #[cfg(feature = "chromium")]
        let chromium = wants_chromium
            .then(|| self.runtime(private, profile_id))
            .flatten()
            .and_then(|rt| WebView::chromium(&host, rt.data(), &data_dir().join("Chromium"), &rt.own_store, developer || rt.profile.is_dev, sink.clone()));
        #[cfg(feature = "chromium")]
        if wants_chromium && chromium.is_none() && engine::chromium::failed() && !CHROMIUM_FAILURE_SHOWN.swap(true, std::sync::atomic::Ordering::Relaxed) {
            self.notify_ahead(key, "Chromium could not start, so this tab is open in WebKit.".to_owned());
        }
        #[cfg(not(feature = "chromium"))]
        let chromium = None;
        #[cfg(feature = "chromium")]
        if chromium.is_some() {
            if self.core.chromium_profile.get() != Some(profile_id) {
                crate::shared::count_chromium_blocks(&self.core);
            }
            let owner_changed = self.core.chromium_profile.replace(Some(profile_id)) != Some(profile_id);
            self.core.sync_shield();
            if owner_changed {
                crate::tarn_ext::chromium_owner_changed(&self.core, profile_id);
            }
            let ageing = browser_core::staleness::Staleness::Ageing;
            if self.core.chromium_staleness.get() == ageing && self.pages.get(&key).is_none_or(|p| p.notice.is_none()) {
                self.notify_ahead(key, ageing.message().to_owned());
            }
        }
        let view = Rc::new(match chromium {
            Some(view) => view,
            None => self.web_view(&host, (private, profile_id, store.as_deref()), url, sink)?,
        });
        view.set_corner_radius(page_corner());
        view.set_dark(crate::themes::pages_dark());
        self.view_prefs(key, &view, cx);
        crate::agent::gate_view(key, &view, cx);
        self.views.insert(key, view.clone());
        self.pages.entry(key).or_default().store = store;
        self.sync_inspectable(key);
        self.attach_tarn(key);
        Some(view)
    }

    /// Typed and incoming URLs are user-initiated, so stripping tracking parameters here keeps
    /// the request's context; links from pages are left alone.
    pub fn clean_user_url(&self, url: Url) -> Url {
        self.core.clean_user_url(self.model.profile(), url)
    }

    /// `clean_user_url` for a load the user starts now; removed parameters count on the current
    /// profile's Shield card.
    pub(crate) fn clean_user_load(&mut self, url: Url, cx: &mut Context<Self>) -> Url {
        let clean = self.clean_user_url(url.clone());
        if let Some((private, profile_id)) = self.model.current_space().map(|s| (s.private, s.space.profile_id)) {
            self.count_shield(private, profile_id, Counter::TrackingParams, shield::url_clean::removed_params(&url, &clean), clean.host_str(), cx);
        }
        clean
    }

    /// Counts one event for the site the tab shows, as the page that caused it.
    pub(super) fn count_on_page(&mut self, key: TabKey, counter: Counter, cx: &mut Context<Self>) {
        let host = self.tab_url(key).and_then(|u| Url::parse(&u).ok()).and_then(|u| page_host(&u));
        if let Some(profile_id) = self.profile_of(key) {
            self.count_shield(key.private, profile_id, counter, 1, host.as_deref(), cx);
        }
    }

    /// Adds to a Shield card counter and repaints every window, so an open card follows.
    pub(crate) fn count_shield(&mut self, private: bool, profile_id: Id, counter: Counter, n: i64, host: Option<&str>, cx: &mut Context<Self>) {
        if n <= 0 || self.store(private).count(profile_id, counter, n, host).is_err() {
            return;
        }
        crate::shield_card::touch();
        crate::shared::others(cx, |_, _, cx| cx.notify());
        cx.notify();
    }

    /// Shows how a download ended over the active tab: a passing toast in the window in front, or a
    /// warning in every window, held until dismissed (S11) and, while the window shows another
    /// profile's space, waiting for that profile's space.
    pub(crate) fn notify_download(
        &mut self,
        private: bool,
        profile_id: Id,
        result: &Result<(std::path::PathBuf, bool), String>,
        front: bool,
        cx: &mut Context<Self>,
    ) {
        let here = self.model.profile() == Some((private, profile_id));
        let mark = if cfg!(windows) { "the mark of the web" } else { "macOS quarantine" };
        let (tone, text) = match result {
            Ok((path, quarantined)) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                browser_core::toast::finished(&name, *quarantined, mark)
            }
            Err(message) => browser_core::toast::download("", Err(&ui::text::bounded_title(message)), mark),
        };
        if tone == browser_core::toast::Tone::Warning {
            self.hold_toast(text, self.model.active.filter(|_| here), (private, profile_id), cx);
        } else if here && front {
            let reveal = result.as_ref().ok().map(|(path, _)| crate::toast::Action::Reveal(path.clone()));
            self.show_tab_toast(tone, text, reveal, (private, profile_id), cx);
        }
    }

    /// Tells the window in front that a download started saving.
    pub(crate) fn notify_download_started(&mut self, owner: (bool, Id), path: &std::path::Path, front: bool, cx: &mut Context<Self>) {
        if front && self.model.profile() == Some(owner) {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let (tone, text) = browser_core::toast::started(&name);
            self.show_tab_toast(tone, text, None, owner, cx);
        }
    }

    pub fn active_view(&self) -> Option<Rc<WebView>> {
        self.views.get(&self.model.active?).cloned()
    }

    pub fn activate(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        // A sync round may have moved a tab since this window last read its lists.
        let moved: Vec<TabKey> = self.views.keys().copied().filter(|k| self.left_store(*k)).collect();
        if !moved.is_empty() {
            moved.into_iter().for_each(|k| self.hibernate(k, cx));
            self.reload_space();
            if self.model.tab(key).is_none() && self.model.lost_active(&self.core) {
                return self.pick_active(window, cx);
            }
        }
        if self.model.tab(key).is_none() {
            return;
        }
        self.leave_setup();
        let switched = self.model.active != Some(key);
        let _span = switched.then(|| engine::startup::span(engine::startup::TAB_SWITCH)).flatten();
        if switched {
            let now = Instant::now();
            let leaving: Vec<TabKey> = self.views.keys().copied().filter(|k| self.model.active == Some(*k) || self.in_split(*k)).collect();
            leaving.into_iter().for_each(|k| self.back_forward.shown(k, now));
            self.leave_page_fullscreen(window);
            if let Some(profile) = self.profile_of(key).filter(|_| !key.private) {
                self.core.tarn.borrow().send(crate::tarn_ext::Msg::TabsChanged(profile));
            }
        }
        let mut fading = false;
        if switched
            && let Some((outgoing, _)) = self.page_fade.take()
            && !self.views.get(&key).is_some_and(|v| Rc::ptr_eq(v, &outgoing))
        {
            outgoing.set_visible(false);
        }
        let partners = self.split_partners(key, cx);
        if let Some(prev) = self.model.active.filter(|p| *p != key && !partners.contains(p)).and_then(|p| self.views.get(&p)).cloned() {
            fading = partners.is_empty() && !self.pref(crate::prefs::Pref::ReduceMotion) && !self.overlay_open() && self.active_dev_page().is_none();
            if fading {
                self.page_fade = Some((prev, Instant::now()));
            } else {
                prev.set_visible(false);
            }
        }
        let left = Instant::now();
        self.seen.extend(self.model.active.into_iter().chain([key]).map(|k| (k, left)));
        self.typed_in.remove(&key);
        let typed_in = &self.typed_in;
        let evicted = self.model.lifecycle.activate_with_sparing(&partners, key, |t| typed_in.contains(&t));
        for evicted in evicted {
            if evicted == key || partners.contains(&evicted) {
                // The split's panes stay awake above the live-tab limit.
                self.model.lifecycle.keep(evicted);
            } else {
                self.sleep_unless_playing(evicted, cx);
            }
        }
        // A view taken over from another window keeps its page; only a new one loads it.
        let loads = self.sleeping(key) && self.adopt_view(key, cx).is_none();
        if switched && self.find_open {
            if let Some(prev) = self.model.active.and_then(|p| self.views.get(&p)) {
                prev.clear_find();
            }
            self.find_count = None;
            self.find_miss = Default::default();
            self.find_typing = None;
            self.find_after_load = None;
        }
        let view = self.wake(key, cx);
        if self.model.active != Some(key) {
            self.float = None;
        }
        self.model.active = Some(key);
        if switched && self.find_open && self.active_dev_page().is_none() && !self.reader_shown() {
            if loads || self.pages.get(&key).is_some_and(|p| p.loading) {
                self.find_after_load = Some(key);
            } else {
                self.find(false, cx);
            }
        }
        if let Some(view) = view {
            if fading {
                view.raise();
                view.set_alpha(0.);
            } else if switched {
                view.set_alpha(1.);
            }
            view.set_visible(!self.overlay_open());
        }
        if !partners.is_empty() {
            // A page still fading out would show between the panes.
            if let Some((outgoing, _)) = self.page_fade.take() {
                outgoing.set_visible(false);
            }
            for pane in &partners {
                if let Some(view) = self.wake(*pane, cx) {
                    view.set_alpha(1.);
                    view.set_visible(!self.overlay_open());
                }
            }
        }
        self.model.touch(&self.core, key, now());
        if !self.covered() {
            self.focus_content(window, cx);
        }
        if switched {
            self.layout_changed();
            if self.active_prompt().is_some() {
                self.prepare_prompt(window, cx);
            }
        }
        cx.notify();
    }

    /// The tab's view: this window's, else one taken over from another window, else a new one
    /// that restores the tab's saved state or loads its page.
    pub(super) fn wake(&mut self, key: TabKey, cx: &mut Context<Self>) -> Option<Rc<WebView>> {
        if let Some(view) = self.views.get(&key).cloned().or_else(|| self.adopt_view(key, cx)) {
            return Some(view);
        }
        let tab = self.model.tab(key).cloned()?;
        self.create_view(key, &tab.url, cx).inspect(|view| {
            let saved = browser_core::tabs::kept_page_state(&self.core, key, self.level_for(&tab.url));
            // Windows saves Tarn's own format; anything else loads the tab's page instead.
            let ours = |state: &&[u8]| !cfg!(windows) || engine::view_policy::SavedHistory::from_bytes(state).is_some();
            let url = Url::parse(&tab.url).ok();
            // A restored history is never an Open File (S6), so an opened file loads afresh.
            let opened = url.as_ref().is_some_and(|u| self.opened_file(key, u));
            match saved.as_deref().filter(|state| !opened && !view.is_chromium() && ours(state)) {
                Some(state) => view.restore_interaction_state(state, url.as_ref()),
                None => {
                    if let Some(url) = url {
                        self.load_tab_url(key, view, url);
                    }
                }
            }
        })
    }

    pub(super) fn opened_file(&self, key: TabKey, url: &Url) -> bool {
        self.pages.get(&key).and_then(|p| p.opened_file.as_ref()) == Some(url)
    }

    pub(super) fn load_tab_url(&self, key: TabKey, view: &WebView, url: Url) {
        let opened = self.opened_file(key, &url);
        if let Some(message) = nav_policy::tab_refused(&url, opened) {
            let Some(generation) = self.view_generation.get(&key) else { return };
            self.events.unbounded_send(Msg::Tab(key, *generation, Event::Blocked { message, url, category: None })).ok();
            return;
        }
        match self.link_loads.get(&key) {
            _ if opened => view.load_file(&url),
            Some(from) => view.load_link(&url, from.as_ref()),
            None => view.load(&url),
        }
    }

    /// Keeps the page state for the tab's next view, unless its space uses another store by now.
    pub(super) fn save_state(&self, key: TabKey) {
        let Some(view) = self.views.get(&key) else { return };
        let url = view.url().map(String::from).unwrap_or_default();
        let state = || (!self.left_store(key)).then(|| view.interaction_state()).flatten();
        browser_core::tabs::keep_page_state(&self.core, key, self.level_for_tab(key, &url), state);
    }

    /// Whether `key` still shows the view a request was sent to; tab ids are reused after a close.
    pub(crate) fn same_view(&self, key: TabKey, asked: &std::rc::Weak<WebView>) -> bool {
        asked.upgrade().is_some_and(|v| self.views.get(&key).is_some_and(|live| Rc::ptr_eq(live, &v)))
    }

    /// Drops this window's view of `key`, and the fade still showing it.
    pub(super) fn take_view(&mut self, key: TabKey) -> Option<Rc<WebView>> {
        self.typed_in.remove(&key);
        self.forget_media(key);
        let view = self.views.remove(&key)?;
        if self.page_fade.as_ref().is_some_and(|(fading, _)| Rc::ptr_eq(fading, &view)) {
            self.page_fade = None;
        }
        Some(view)
    }

    pub(crate) fn hibernate(&mut self, key: TabKey, cx: &mut Context<Self>) {
        self.save_state(key);
        if let Some(view) = self.take_view(key) {
            crate::memory::end_stray_process(view, cx);
        }
        self.dev_pages.remove(&key);
        self.drop_reader(key);
        self.view_generation.remove(&key);
        self.drop_prompts(key, cx);
        self.model.lifecycle.remove(key);
        if let Some(page) = self.pages.get_mut(&key) {
            page.loading = false;
            page.retry = None;
        }
        if self.model.active == Some(key) {
            self.model.active = None;
        }
    }

    pub(crate) fn save_all(&self) {
        for key in self.views.keys() {
            self.save_state(*key);
        }
    }

    pub fn new_tab(&mut self, url: &Url, window: &mut Window, cx: &mut Context<Self>) {
        self.new_tab_in(url, None, Opened::Typed, window, cx);
    }

    /// A new tab whose `tabs.web_engine` is `web_engine`, as for a copy or a pop-up of a tab,
    /// placed as `opened` says.
    pub(crate) fn new_tab_in(&mut self, url: &Url, web_engine: Option<WebEngine>, opened: Opened, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.burner_shown()
            && let Some(key) = self.model.tabs.first().map(|t| self.model.key(t))
        {
            self.activate(key, window, cx);
            return self.navigate(url, window, cx);
        }
        let Some(key) = self.model.open_tab(&self.core, url.as_str(), web_engine.or(self.saved.web_engine), opened, self.tab_placement) else { return };
        self.reload_space();
        self.activate(key, window, cx);
    }

    pub fn navigate(&mut self, url: &Url, window: &mut Window, cx: &mut Context<Self>) {
        match self.model.active {
            Some(key) => self.navigate_tab(key, url, window, cx),
            None => self.new_tab(url, window, cx),
        }
    }

    /// Loads `url` in tab `key`; only the tab in front comes to the front when it had no view.
    pub(crate) fn navigate_tab(&mut self, key: TabKey, url: &Url, window: &mut Window, cx: &mut Context<Self>) {
        self.link_loads.remove(&key);
        let page = self.pages.entry(key).or_default();
        page.retry = Some(url.clone());
        page.loads += 1;
        page.upgrade.clear();
        match self.views.get(&key).cloned() {
            Some(view) if view.is_chromium() && self.level_for(url.as_str()) == ShieldLevel::Lockdown => self.rebuild_view(key, url, cx),
            Some(view) => view.load(url),
            None => {
                self.store(key.private).update_tab_page(key.id, url.as_str(), "").ok();
                self.store(key.private).set_interaction_state(key.id, None).ok();
                self.reload_space();
                if self.model.active == Some(key) {
                    self.activate(key, window, cx);
                }
            }
        }
    }

    /// Loads `url` in `key` as a link from the tab's page, for a navigation the user did not start
    /// (an extension's), so nothing that trusts the user's own loads applies to it.
    pub(crate) fn link_tab(&mut self, key: TabKey, url: &Url, window: &mut Window, cx: &mut Context<Self>) {
        let opener = self.views.get(&key).and_then(|v| v.committed_url()).or_else(|| Url::parse("about:blank").ok());
        let page = self.pages.entry(key).or_default();
        page.retry = Some(url.clone());
        page.loads += 1;
        self.link_loads.insert(key, opener.clone());
        match self.views.get(&key).cloned() {
            Some(view) if view.is_chromium() && self.level_for(url.as_str()) == ShieldLevel::Lockdown => self.rebuild_view_for_link(key, url, cx),
            Some(view) => view.load_link(url, opener.as_ref()),
            None => {
                self.store(key.private).update_tab_page(key.id, url.as_str(), "").ok();
                self.store(key.private).set_interaction_state(key.id, None).ok();
                self.reload_space();
                if self.model.active == Some(key) {
                    self.activate(key, window, cx);
                }
            }
        }
    }

    /// Reloads `key` as a link to its own page rather than as the user's Reload; a tab without a
    /// page loads its stored address.
    pub(crate) fn reload_as_link(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let stored = || self.model.tab(key).and_then(|t| Url::parse(&t.url).ok());
        if let Some(url) = self.views.get(&key).and_then(|v| v.committed_url().or_else(|| v.url())).or_else(stored) {
            self.link_tab(key, &url, window, cx);
        }
    }

    pub fn close_tab(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        crate::haptics::play(browser_core::haptics::Event::TabClosed, cx);
        self.close_tabs(vec![key], window, cx);
    }

    /// Unloads a pinned tab, or closes an unpinned one and returns what reopening it needs. The
    /// caller reloads the space and picks the next active tab.
    pub(super) fn close_one(&mut self, key: TabKey, cx: &mut Context<Self>) -> Option<ClosedTab> {
        let listed = self.model.tab(key).cloned();
        let here = listed.is_some();
        let tab = listed.or_else(|| self.store(key.private).tab(key.id).ok())?;
        self.splits.leave(key);
        if tab.kind != TabKind::Ephemeral {
            self.hibernate(key, cx);
            return None;
        }
        let closed = self.closed_tab(&tab, key);
        if here {
            self.tab_leaving(&tab, cx);
        }
        if !key.private {
            self.core.tarn.borrow().send(crate::tarn_ext::Msg::TabClosed(key.id as u64));
        }
        if let Some(view) = self.take_view(key) {
            crate::memory::end_stray_process(view, cx);
        }
        self.link_loads.remove(&key);
        self.dev_pages.remove(&key);
        self.drop_reader(key);
        self.view_generation.remove(&key);
        self.drop_prompts(key, cx);
        self.model.lifecycle.remove(key);
        self.pages.remove(&key);
        self.store(key.private).delete_tab(key.id).ok();
        if self.model.active == Some(key) {
            self.model.active = None;
        }
        Some(closed)
    }

    pub(crate) fn pick_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let adopting = self.adopting;
        match self.model.pick(|k| Some(k) != adopting && crate::shared::live_elsewhere(k, cx)) {
            Some(key) => self.activate(key, window, cx),
            None => {
                if let Some(view) = self.active_view() {
                    view.set_visible(false);
                }
                self.model.active = None;
                cx.notify();
            }
        }
    }

    pub fn move_tab(&mut self, key: TabKey, kind: TabKind, folder: Option<Id>, index: usize, cx: &mut Context<Self>) {
        if self.model.burner_shown() && kind != TabKind::Ephemeral {
            return;
        }
        if self.store(key.private).move_tab(key.id, kind, folder, index).is_ok() {
            self.reload_space();
            cx.notify();
        }
    }

    /// The `n`th visible tab, counted from 1; 9 is the last, as in other browsers.
    pub fn select_tab(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.model.slot(n) {
            self.switch_to(key, window, cx);
        }
    }

    pub fn cycle_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.model.cycled(forward) {
            self.switch_to(key, window, cx);
        }
    }

    /// A tab the user picks; an open address field or launcher closes so the tab shows.
    pub fn switch_to(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_main(window, cx, move |b, window, cx| b.switch_to(key, window, cx)) {
            return;
        }
        if self.command_mode.is_some() {
            self.close_command(window, cx);
        }
        self.activate(key, window, cx);
    }

    pub fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.model.active_tab().map(|t| self.model.key(t)) {
            self.toggle_pin_tab(key, cx);
        }
    }

    pub fn new_folder(&mut self, parent: Option<Id>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.model.new_folder(&self.core, parent) else { return };
        self.reload_space();
        self.begin_rename(crate::groups::RenameTarget::Folder(folder.id), window, cx);
    }

    pub fn move_folder(&mut self, id: Id, parent: Option<Id>, cx: &mut Context<Self>) {
        if self.model.move_folder(&self.core, id, parent) {
            self.reload_space();
            cx.notify();
        }
    }

    pub fn toggle_folder(&mut self, id: Id, cx: &mut Context<Self>) {
        self.model.toggle_folder(id);
        cx.notify();
    }

    pub fn switch_space(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.abandoned || ix >= self.model.spaces.len() || self.in_main(window, cx, move |b, window, cx| b.switch_space(ix, window, cx)) {
            return;
        }
        let _span = (ix != self.model.space_ix).then(|| engine::startup::span(engine::startup::SPACE_SWITCH)).flatten();
        if ix != self.model.space_ix {
            self.leave_setup();
        }
        self.commit_rename(cx);
        self.hide_hover_card(cx);
        self.tab_switcher = None;
        if self.command_mode.is_some() || self.easels.is_some() {
            self.close_command(window, cx);
        }
        if let Some(view) = self.active_view() {
            view.set_visible(false);
        }
        self.motion = Default::default();
        self.floating = Default::default();
        let burning = self.model.burner_shown();
        let Some((from, old)) = self.model.switch_space(&self.core, ix) else { return };
        self.motion.forget_pointer();
        if from != ix {
            self.space_switched_at = Some(now());
        }
        self.current_runtime();
        if self.responsive.is_some() && !self.devtools_on() {
            self.set_responsive(None, cx);
        }
        self.space_shown(&[]);
        self.slide_from(from, old);
        self.pick_active(window, cx);
        if burning && !self.model.burner_shown() {
            self.burn(cx);
        }
        // Deferred: callers that switch in order to open a tab have done so by then.
        cx.defer_in(window, |b, window, cx| {
            if b.model.active.is_none() && b.command_mode.is_none() && window.is_window_active() {
                b.open_command(CommandMode::NewTab, window, cx);
            }
        });
        self.follow_space_theme(window, cx);
        cx.notify();
    }

    /// Shows the theme of this window's space, unless another browser window is in front: the
    /// theme's tokens are shared by every window.
    pub(crate) fn follow_space_theme(&self, window: &Window, cx: &mut App) {
        let front = cx.active_window().and_then(|w| w.downcast::<Browser>());
        if front.is_none_or(|w| w.window_id() == window.window_handle().window_id()) {
            crate::themes::follow_space(browser_core::theme_library::space_pick(self.model.current_space()), cx);
        }
    }

    pub fn open_private_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.model.private_space(&self.core) {
            self.switch_space(ix, window, cx);
        }
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use browser_core::https_page::{Failure, HttpsPage};
use browser_core::page_ops::{Retry, retry};

impl Browser {
    pub(super) fn on_event(&mut self, key: TabKey, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        // A local-network refusal is counted once, as `Event::Protected`.
        match &event {
            Event::Blocked { category: Some(_), .. } => self.count_on_page(key, Counter::ListedStopped, cx),
            Event::PopupBlocked(url) if !url.as_ref().is_some_and(shield::rules::local_target) => self.count_on_page(key, Counter::PopupsBlocked, cx),
            _ => {}
        }
        match event {
            Event::Loading(on) => {
                let page = self.pages.entry(key).or_default();
                page.loading = on;
                page.loads += u64::from(on);
                if !on {
                    self.find_loaded(key, cx);
                }
                if let Some(profile) = self.profile_of(key).filter(|_| !key.private) {
                    self.core.tarn.borrow().send(crate::tarn_ext::Msg::TabsChanged(profile));
                }
            }
            Event::LinkHovered(link) => return self.link_hovered(key, link.as_deref(), cx),
            Event::Scrolled { .. } | Event::EdgeColourChanged(_) => return,
            Event::AssistantSelection(command) => return self.ask_selection(key, command, cx),
            Event::InsertSnippet if self.model.active == Some(key) => return self.insert_snippet(window, cx),
            Event::InsertSnippet | Event::SearchSelection(_) | Event::ZapElement => return,
            Event::PictureInPictureReturn => return self.show_media_tab(key, window, cx),
            Event::Committed { url, title, can_go_back, can_go_forward, error_page } => {
                self.link_hovered(key, None, cx);
                engine::startup::mark("first page commit");
                // A link stays the page's until it shows a page: a view slept or never made loads it as a link again.
                if url.as_str() != "about:blank" {
                    self.link_loads.remove(&key);
                    self.pages.entry(key).or_default().retry = None;
                }
                self.drop_prompts(key, cx);
                if self.find_open && self.model.active == Some(key) {
                    self.find_count = None;
                    self.find_after_load = Some(key);
                }
                self.tarn_committed(key, &url, window, cx);
                self.dev_pages.remove(&key);
                self.sync_inspectable(key);
                let previous = self.store(key.private).tab(key.id).ok().and_then(|t| tab_host(&t.url));
                self.page_changed(key, &url, &title, can_go_back, can_go_forward, true);
                self.pages.entry(key).or_default().dark = self.forced_dark(key, &url);
                if self.model.note_page(&self.core, key, url.as_str()) {
                    self.reload_space();
                }
                self.sync_assistant_menu(key);
                // The blank document a new view starts with is no page.
                if let Some(page) = self.pages.get_mut(&key).filter(|_| url.as_str() != "about:blank") {
                    page.turn_page();
                }
                let left_host = previous.as_deref() != url.host_str();
                if left_host && self.model.active == Some(key) && self.float == Some(crate::float::Card::Site) {
                    self.drop_float();
                }
                self.apply_site_zoom(key, Some(&url), left_host);
                self.apply_site_mute(key, &url, left_host);
                let page = self.pages.entry(key).or_default();
                if !error_page {
                    page.blocked = None;
                }
                page.cert = None;
                page.visit = None;
                (page.local_counted, page.https_counted) = (false, false);
                page.upgrade.clear();
                self.forget_article(key, window, cx);
                let unfiltered = self.views.get(&key).is_some_and(|v| !v.is_chromium() && !v.filtered());
                if unfiltered && !crate::blocking::site_host(&url).is_some_and(|h| self.site_paused_in(key, h)) {
                    let message = "Ad, tracker and cookie-banner blocking is off in this tab since it left a site where you paused it.".to_owned();
                    self.notify_offer(key, message, Some(Offer::Reload));
                }
            }
            Event::Finished { url, title, can_go_back, can_go_forward } => {
                self.page_changed(key, &url, &title, can_go_back, can_go_forward, false);
                let page = self.pages.entry(key).or_default();
                page.crashed = false;
                if let Some((_, offset)) = page.scroll_back.take().filter(|(slept, _)| slept == url.as_str())
                    && let Some(view) = self.views.get(&key)
                {
                    view.scroll_to(offset);
                }
                let typed = suggest::typed_visit(&mut page.typed, url.as_str());
                self.record_visit(key, &url, &title, typed);
                self.request_page_text(key, &url);
                self.request_favicon(key, &url);
                #[cfg(feature = "translation")]
                self.offer_translation(key, &url, cx);
                self.probe_article(key, &url);
                self.save_state(key);
                self.after_load_devtools(key, &url);
                self.read_live_items(key, &url);
                self.find_loaded(key, cx);
            }
            Event::Blocked { url, message, category } => {
                suggest::typed_visit(&mut self.pages.entry(key).or_default().typed, url.as_str());
                match category {
                    Some(category) if category.warns() => self.show_blocked(key, url, category),
                    Some(_) => self.notify_offer(key, message, Some(Offer::Open(url))),
                    // Open Anyway loads it as the user's own navigation, which S10 lets through; the
                    // notice names the address, since the page chose it.
                    None if message == nav_policy::LOCAL_NETWORK_BLOCKED => match nav_policy::open_anyway_notice(&url) {
                        Some(notice) => self.notify_offer(key, notice, Some(Offer::Open(url))),
                        None => self.notify_offer(key, message, None),
                    },
                    // The server's own refusal page is still to come, unless only a part of the page was refused.
                    None if message == engine::view_policy::SIGN_IN_STOPPED && self.loading(key) => self.notify_ahead(key, message),
                    None => self.notify_offer(key, message, None),
                }
            }
            Event::HttpsRefused(url) => {
                suggest::typed_visit(&mut self.pages.entry(key).or_default().typed, url.as_str());
                match HttpsPage::refused(&url, self.level_for_tab(key, url.as_str())) {
                    Some(https) => self.show_blocked_page(key, BlockedPage::Https(https)),
                    None => self.notify_offer(key, nav_policy::HTTPS_ONLY_BLOCKED.to_owned(), None),
                }
            }
            Event::StoreInstall(id) => self.store_link(key, id, window, cx),
            Event::PopupBlocked(url) => {
                let message = nav_policy::popup_blocked_notice(url.as_ref());
                let offer = url.filter(|u| nav_policy::decide(u, Source::Typed) == Decision::Allow).map(Offer::NewTab);
                self.notify_offer(key, message, offer);
            }
            Event::PopupOffered(url) => {
                let message = nav_policy::popup_blocked_notice(Some(&url));
                let offer = (nav_policy::decide(&url, Source::Typed) == Decision::Allow).then_some(Offer::NewTab(url));
                self.notify_offer(key, message, offer);
            }
            Event::WebEngineOutdated => {
                #[cfg(any(feature = "chromium", windows))]
                crate::shared::check_chromium(cx);
                #[cfg(windows)]
                if let Some(message) = self.chromium_closed() {
                    self.notify_offer(key, message.to_owned(), None);
                }
            }
            Event::WebEngineRequired(url) => {
                let host = |u: &Url| ui::text::bounded_origin(u.host_str().unwrap_or_default());
                let target = host(&url);
                let message = match self.views.get(&key).and_then(|v| v.url()).filter(|u| u.host_str().is_some()) {
                    Some(from) => format!("{} asked to open {target}. This site is set to Lockdown and opens in WebKit.", host(&from)),
                    None => format!("{target} is set to Lockdown and opens in WebKit."),
                };
                self.notify_offer(key, message, Some(Offer::WebKit(url)));
            }
            Event::Failed { url, code, message } => {
                // The latches stay: a page can make a load fail at will while it keeps showing, and an
                // undercount after a failed upgrade beats a counter a page can run up.
                let level = url.as_ref().map(|u| self.level_for_tab(key, u.as_str()));
                let page = self.pages.entry(key).or_default();
                page.loading = false;
                page.cert = None;
                if let Some(url) = &url {
                    suggest::typed_visit(&mut page.typed, url.as_str());
                }
                let https = url.clone().zip(level).and_then(|(u, l)| page.upgrade.failed(&u, l, Failure::from_code(code as i64), &message));
                page.upgrade.clear();
                if !IGNORED_LOAD_ERRORS.contains(&code) {
                    match https {
                        Some(https) => self.show_blocked_page(key, BlockedPage::Https(https)),
                        None => (page.error, page.failed) = (Some(message), url),
                    }
                }
                self.find_loaded(key, cx);
            }
            Event::CertificateError { url, problem, chain } => {
                let page = self.pages.entry(key).or_default();
                page.loading = false;
                (page.error, page.blocked) = (None, None);
                suggest::typed_visit(&mut page.typed, url.as_str());
                page.cert = Some(browser_core::cert_error::CertPage::new(browser_core::cert_error::CertError { url, problem, chain }));
                self.find_loaded(key, cx);
            }
            Event::TitleChanged(title) => {
                let unchanged = self.model.tab(key).is_some_and(|t| t.title == title);
                if !unchanged {
                    self.store(key.private).set_tab_title(key.id, &title).ok();
                }
                // WebKit can report an empty title for the outgoing page just before the next one commits.
                if let (false, Some(profile_id), Some((visit, url))) =
                    (title.is_empty(), self.profile_of(key), self.pages.get(&key).and_then(|p| p.visit.clone()))
                {
                    self.store(key.private).retitle_visit(profile_id, visit, &url, &title).ok();
                }
                if unchanged {
                    return;
                }
                let old = self.model.tab(key).map(|t| t.title.clone()).unwrap_or_default();
                self.model.note_title(key, &old, &title, self.loading(key));
                if self.private_matches(key)
                    && let Some(t) = self.model.tabs.iter_mut().find(|t| t.id == key.id)
                {
                    t.title = title;
                }
            }
            Event::UrlChanged { url, can_go_back, can_go_forward } => {
                let page = self.pages.entry(key).or_default();
                page.can_back = can_go_back;
                page.can_forward = can_go_forward;
                if let Ok(tab) = self.store(key.private).tab(key.id)
                    && tab.url != url.as_str()
                    && nav_policy::decide(&url, Source::Link) == Decision::Allow
                {
                    self.store(key.private).update_tab_page(key.id, url.as_str(), &tab.title).ok();
                    if self.private_matches(key)
                        && let Some(t) = self.model.tabs.iter_mut().find(|t| t.id == key.id)
                    {
                        t.url = url.to_string();
                    }
                    // A page that rewrites its own address shows another article, or none; it is asked
                    // again once it has had a moment to render, as no load finishes to tell.
                    if browser_core::page_history::moved(&tab.url, &url) {
                        self.forget_article(key, window, cx);
                        let url = url.clone();
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                            this.update(cx, |b, _| {
                                if b.views.get(&key).and_then(|v| v.url()).as_ref() == Some(&url) {
                                    b.probe_article(key, &url);
                                }
                            })
                            .ok();
                        })
                        .detach();
                    }
                    let page = self.pages.entry(key).or_default();
                    if page.same_document.visit(&tab.url, &url, Instant::now()) {
                        self.record_visit(key, &url, &tab.title, false);
                    } else {
                        page.visit = None;
                    }
                }
            }
            Event::AgentHeld(url) => crate::agent::held_navigation(key, url, cx),
            Event::Prompt(prompt)
                if self.model.agent_profile.is_some() && (prompt.kind.is_permission() || matches!(prompt.kind, PromptKind::ClientCertificate { .. })) =>
            {
                drop(prompt)
            }
            Event::Prompt(prompt) => {
                // A prompt shows with the shell's origin chip, never over a full-screen page.
                if self.model.active == Some(key) {
                    self.leave_page_fullscreen(window);
                }
                self.queue_prompt(key, prompt, window, cx);
            }
            Event::Popup(popup) => self.adopt_popup(key, popup, window, cx),
            Event::ShieldLevelChanged(url) => self.rebuild_view(key, &url, cx),
            Event::RebuildForLink(url) => self.rebuild_view_for_link(key, &url, cx),
            Event::PeekLink(url, from) => {
                if self.model.active == Some(key) && self.model.agent_profile.is_none() && crate::agent::gated(key, cx).is_none() {
                    self.open_link_peek(key, url, from, window, cx);
                }
            }
            // As a pop-up's tab: never in the burner, and its first load is the page's link, so S10 judges every hop.
            // The burner keeps its one tab, which follows the link itself.
            Event::OpenTab { url, .. } if self.model.burner_shown() && self.model.agent_profile.is_none() => self.link_tab(key, &url, window, cx),
            Event::OpenTab { url, from, background, split } => {
                let Some(opener) = self.model.tab(key).filter(|_| !self.model.burner_shown() && self.model.agent_profile.is_none()) else { return cx.notify() };
                let gate = crate::agent::gated(key, cx);
                if gate.as_ref().is_some_and(|gate| !crate::agent::may_open(gate, &url, cx)) {
                    return cx.notify();
                }
                let engine = opener.web_engine.or(self.saved.web_engine);
                let routed = if gate.is_some() { None } else { self.routed_space(&url) };
                if let Some(ix) = routed {
                    self.switch_space(ix, window, cx);
                }
                if let Some(tab) = self.model.open_tab(&self.core, url.as_str(), engine, Opened::Link(key), self.tab_placement) {
                    if gate.is_some() {
                        crate::agent::touch(tab, cx);
                    }
                    self.reload_space();
                    self.link_loads.insert(tab, from.clone());
                    if split && routed.is_none() {
                        self.split_link(key, tab, window, cx);
                    } else if !background || routed.is_some() {
                        self.activate(tab, window, cx);
                    } else if let Some(view) = self.create_view(tab, url.as_str(), cx) {
                        // Loaded now, as a pop-up is: a tab restored later would load its URL as the user's own.
                        view.set_visible(false);
                        view.load_link(&url, from.as_ref());
                    }
                }
            }
            Event::ExternalScheme { url, origin } => {
                let showing = self.pending_external.as_ref().is_some_and(|p| p.tab.is_none_or(|t| t == key));
                if self.model.active == Some(key) && !showing {
                    self.pending_external = Some(PendingExternal { tab: Some(key), origin, url });
                    self.layout_changed();
                }
            }
            event @ (Event::DownloadFinished { .. }
            | Event::DownloadFailed { .. }
            | Event::DownloadCancelled(_)
            | Event::DownloadsActive(_)
            | Event::DownloadProgress { .. }) => {
                if let Some(profile_id) = self.profile_of(key) {
                    self.core.downloads.unbounded_send((key.private, profile_id, event)).ok();
                }
                return;
            }
            Event::Protected(protection, target) => {
                let page = self.pages.entry(key).or_default();
                if protection == engine::Protection::HttpsUpgrade {
                    page.upgrade.record(target.as_deref());
                }
                let (latch, counter) = match protection {
                    engine::Protection::HttpsUpgrade => (&mut page.https_counted, Counter::HttpsUpgrades),
                    engine::Protection::LocalNetwork => (&mut page.local_counted, Counter::LocalBlocked),
                };
                let counter = (!std::mem::replace(latch, true)).then_some(counter);
                // An upgrade is the upgraded site's; a refusal is the page's that tried it, unless the
                // tab shows nothing but the refused address (a link from another app).
                let page = self.tab_url(key).and_then(|u| Url::parse(&u).ok()).filter(|u| !shield::rules::local_target(u));
                let host = target.or_else(|| page.as_ref().and_then(page_host));
                if let (Some(counter), Some(profile_id)) = (counter, self.profile_of(key)) {
                    self.count_shield(key.private, profile_id, counter, 1, host.as_deref(), cx);
                }
            }
            Event::FullScreen(on) => self.set_page_fullscreen(key, on, window),
            Event::ExtensionMessage { world, frame, origin, json } => {
                if let Some(profile) = self.profile_of(key).filter(|_| !key.private) {
                    self.core.tarn.borrow().send(crate::tarn_ext::Msg::Tab { profile, tab: key.id as u64, world, frame, origin, json });
                }
                return;
            }
            Event::ExtensionMenu { install_id, id, ctx } => {
                if let Some(profile) = self.profile_of(key).filter(|_| !key.private) {
                    let menu =
                        move |ctx| crate::tarn_ext::Msg::Menu { profile, install: install_id.clone(), id: id.clone(), ctx: Box::new(ctx), tab: key.id as u64 };
                    let ctx = *ctx;
                    match self.views.get(&key).filter(|_| ctx.selection.is_some()) {
                        Some(view) => {
                            let core = self.core.clone();
                            view.selected_text(move |read, text| {
                                if Url::parse(&read).ok().map(|u| u.origin()) == ctx.page.as_ref().map(Url::origin) {
                                    core.tarn.borrow().send(menu(ctx.clone().with_selection(Some(&text))));
                                }
                            });
                        }
                        None => self.core.tarn.borrow().send(menu(ctx)),
                    }
                }
                return;
            }
            Event::ExtensionScriptDone { world, request, results } => {
                if let Some(profile) = self.profile_of(key).filter(|_| !key.private) {
                    self.core.tarn.borrow().send(crate::tarn_ext::Msg::ScriptDone { profile, world, request, results });
                }
                return;
            }
            Event::ContentProcessTerminated => {
                self.link_hovered(key, None, cx);
                if self.model.active == Some(key) {
                    self.leave_page_fullscreen(window);
                }
                self.drop_prompts(key, cx);
                let page = self.pages.entry(key).or_default();
                if page.crashed {
                    page.loading = false;
                    page.error = Some("The page crashed again and was not reloaded.".into());
                    page.failed = None;
                } else if let Some(view) = self.views.get(&key) {
                    page.crashed = true;
                    view.recover();
                }
            }
            // A tab of another space is not closed from here; it sleeps, and loads again when shown.
            Event::PageColourChanged if self.model.active != Some(key) => return,
            Event::PageColourChanged => {
                let colour = self.page_colour(key);
                if colour.is_some_and(|c| ui::glass::set_page_colour(window.window_handle().window_id(), c)) && !self.page_colour_redraw {
                    self.page_colour_redraw = true;
                    cx.on_next_frame(window, |b, _, cx| {
                        b.page_colour_redraw = false;
                        cx.refresh_windows();
                    });
                }
            }
            Event::OnlyDownloaded => {
                self.close_popup(key, window, cx);
            }
            Event::Closed if self.close_popup(key, window, cx) => {}
            Event::Closed if self.model.tab(key).is_none() => self.hibernate(key, cx),
            Event::Closed => self.close_tab(key, window, cx),
        }
        cx.notify();
    }

    /// The active tab's page alone fills the window, in full screen, while it shows an element
    /// full screen; leaving restores the window as it was. A page in the engine's own full-screen
    /// window leaves the shell's window as it is.
    pub(super) fn set_page_fullscreen(&mut self, key: TabKey, on: bool, window: &mut Window) {
        let Some(view) = self.views.get(&key).cloned() else { return };
        if !on {
            // The shell's controls are on screen again only once the engine's own window closes.
            if view.owns_fullscreen_window() {
                self.layout_changed();
            }
            if self.model.active == Some(key) {
                self.leave_page_fullscreen(window);
            }
            return;
        }
        // Only the active tab's page may cover the shell, as a split pane not yet focused may try.
        if self.model.active != Some(key) {
            return view.exit_fullscreen();
        }
        // Nothing the shell must show may be hidden: a pending prompt keeps the toolbar and its origin.
        let prompt = self.active_prompt().is_some();
        let Some(entered) = self.page_fullscreen.enter(prompt, view.owns_fullscreen_window() || window.is_fullscreen()) else {
            if prompt {
                view.exit_fullscreen();
            }
            return;
        };
        if entered {
            window.toggle_fullscreen();
        }
        if !view.owns_fullscreen_window() {
            view.set_corner_radius(0.);
            view.raise();
        }
        self.layout_changed();
    }

    /// Whether the window may show the full-screen page alone: no prompt, overlay, address field,
    /// find bar or notice of the shell waits to be seen, and the page is still the active one.
    pub(crate) fn page_fullscreen_holds(&self) -> bool {
        browser_core::fullscreen::Shell {
            page: self.active_view().is_some(),
            prompt: self.active_prompt().is_some(),
            overlay: self.covered(),
            address: self.command_mode.is_some(),
            find: self.find_open,
            notice: self.model.active.and_then(|k| self.pages.get(&k)).is_some_and(|p| p.notice.is_some() || p.blocked.is_some() || p.cert.is_some()),
        }
        .lets_page_fill_window()
    }

    /// Gives the window back its sidebar, toolbar and size: when the page leaves full screen, and
    /// when a prompt, another tab or a crash needs the shell. A Chromium page may stay full screen
    /// inside the tab until it is put away; WebKit's own full-screen window is closed even when the
    /// shell never took it as the page's full screen.
    pub(crate) fn leave_page_fullscreen(&mut self, window: &mut Window) {
        let view = self.active_view();
        if let Some(view) = &view {
            view.exit_fullscreen();
        }
        let Some(entered) = self.page_fullscreen.leave() else { return };
        if entered && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        if let Some(view) = view {
            view.set_corner_radius(page_corner());
        }
        self.layout_changed();
    }

    pub(super) fn record_visit(&mut self, key: TabKey, url: &Url, title: &str, typed: bool) {
        if let Some(profile_id) = self.profile_of(key).filter(|_| self.model.agent_profile.is_none())
            && matches!(url.scheme(), "http" | "https")
            && self.core.keeps_records(key.private, profile_id)
        {
            let visit = self.store(key.private).add_history(profile_id, url.as_str(), title, now(), typed).ok().map(|id| (id, url.to_string()));
            self.menu.visited(url.as_str());
            self.pages.entry(key).or_default().visit = visit;
        }
    }

    /// Only after a full load: a same-document visit would read the previous route's text.
    pub(super) fn request_page_text(&mut self, key: TabKey, url: &Url) {
        let visit = self.pages.get(&key).and_then(|p| p.visit.clone()).filter(|(_, u)| u == url.as_str());
        let (Some(profile_id), Some((visit, page)), Some(view)) = (self.profile_of(key), visit, self.views.get(&key)) else { return };
        if key.private || !self.pref(crate::prefs::Pref::HistoryText) || self.level_for_tab(key, url.as_str()) == ShieldLevel::Lockdown {
            return;
        }
        let events = self.events.clone();
        view.page_text(url, store::MAX_HISTORY_TEXT, move |_, text| {
            events.unbounded_send(Msg::PageText(profile_id, visit, page.clone(), text)).ok();
        });
    }

    /// Only the disk store keeps page text, so the private space never does.
    pub(super) fn store_page_text(&mut self, profile_id: Id, visit: Id, url: &str, text: String) {
        if text.is_empty() || !self.pref(crate::prefs::Pref::HistoryText) {
            return;
        }
        self.core.disk.set_history_text(profile_id, visit, url, store::clip_history_text(&text)).ok();
    }

    /// Replaces the tab's view with one built for `url`'s Shield level and rules, then loads it.
    pub(crate) fn rebuild_view(&mut self, key: TabKey, url: &Url, cx: &mut Context<Self>) {
        self.rebuild_view_with(key, url, None, cx);
    }

    /// Rebuilds the tab's view for a page's navigation, which the new view judges as the page's link.
    pub(super) fn rebuild_view_for_link(&mut self, key: TabKey, url: &Url, cx: &mut Context<Self>) {
        let opener = self.link_loads.get(&key).cloned().unwrap_or_else(|| self.views.get(&key).and_then(|v| v.url()));
        self.rebuild_view_loading(key, url, None, Some(opener), cx);
    }

    /// Rebuilds the tab's view, handing `storage` to the new one before its first load.
    pub(crate) fn rebuild_view_with(&mut self, key: TabKey, url: &Url, storage: Option<engine::handover::Storage>, cx: &mut Context<Self>) {
        self.rebuild_view_loading(key, url, storage, None, cx);
    }

    /// With `link`, the URL loads as a link from that page (or from none), not as typed.
    pub(super) fn rebuild_view_loading(
        &mut self,
        key: TabKey,
        url: &Url,
        storage: Option<engine::handover::Storage>,
        link: Option<Option<Url>>,
        cx: &mut Context<Self>,
    ) {
        if self.model.tab(key).is_some() && self.views.contains_key(&key) {
            self.forget_media(key);
            if let Some(view) = self.views.remove(&key) {
                crate::memory::end_stray_process(view, cx);
            }
            // The old view's last events are dropped; the new one says when its load starts.
            let page = self.pages.entry(key).or_default();
            page.loading = false;
            page.retry = link.is_none().then(|| url.clone());
            self.drop_prompts(key, cx);
            let active = self.model.active == Some(key);
            let visible = (active || self.in_split(key)) && !self.overlay_open();
            if let Some(view) = self.create_view(key, url.as_str(), cx) {
                if let Some(storage) = storage {
                    view.hand_over(storage);
                }
                match &link {
                    None if self.pages.get(&key).and_then(|p| p.opened_file.as_ref()) == Some(url) => view.load_file(url),
                    Some(opener) => view.load_link(url, opener.as_ref()),
                    None => view.load(url),
                }
                view.set_visible(visible);
                if visible && active && self.float.is_none() {
                    view.focus();
                }
            }
        }
    }

    pub(super) fn site_paused_in(&self, key: TabKey, host: &str) -> bool {
        self.profile_of(key).and_then(|p| self.loaded(key.private, p)).is_some_and(|rt| rt.rules.paused.borrow().contains(host))
    }

    /// Shield level for `url` under the profile that owns `key`, which may not be the current space's.
    pub fn level_for_tab(&self, key: TabKey, url: &str) -> ShieldLevel {
        self.profile_of(key).and_then(|p| self.core.level(key.private, p, Url::parse(url).ok().as_ref())).unwrap_or(ShieldLevel::Lockdown)
    }

    pub(crate) fn queue_prompt(&mut self, key: TabKey, prompt: Prompt, window: &mut Window, cx: &mut Context<Self>) {
        if !self.views.contains_key(&key) {
            return;
        }
        if let Some(permission) = prompt.kind.permission_key() {
            let page = prompt.top_origin.as_deref().unwrap_or(&prompt.origin);
            let level = self.level_for_tab(key, page).max(self.level_for_tab(key, &prompt.origin));
            if level == ShieldLevel::Lockdown {
                return;
            }
            let origin = permission_origin(&prompt.origin, prompt.top_origin.as_deref());
            let remembered = (level == ShieldLevel::Standard)
                .then(|| self.profile_of(key))
                .flatten()
                .and_then(|p| browser_core::prompts::remembered(permission, |kind| self.store(key.private).permission(p, &origin, kind).ok().flatten()));
            match remembered {
                Some(true) => return prompt.accept("", None),
                Some(false) => return,
                None => {}
            }
        }
        let queue = self.prompts.entry(key).or_default();
        if queue.len() >= MAX_QUEUED_PROMPTS {
            return;
        }
        queue.push_back(prompt);
        if queue.len() == 1 && self.model.active == Some(key) {
            self.prepare_prompt(window, cx);
        }
    }

    /// Discards a tab's prompts (each declines on drop) and its external-app request, and clears what
    /// the user typed into them.
    pub(super) fn drop_prompts(&mut self, key: TabKey, cx: &mut Context<Self>) {
        if self.pending_external.as_ref().is_some_and(|p| p.tab == Some(key)) {
            self.pending_external = None;
        }
        self.signed_in_as.take_if(|(tab, ..)| *tab == key);
        if self.prompts.remove(&key).is_none_or(|q| q.is_empty()) || self.model.active != Some(key) {
            return;
        }
        for input in [&self.prompt_input, &self.auth_user, &self.auth_pass] {
            input.update(cx, |i, cx| i.set_text("", cx));
        }
        self.refocus = true;
        if self.model.active == Some(key)
            && let Some(view) = self.views.get(&key)
        {
            view.focus();
        }
    }

    /// The find, prompt or command field has focus while the bar or card holding it is not drawn.
    pub(crate) fn hidden_field_focused(&self, window: &Window, cx: &App) -> bool {
        let focused = |input: &Entity<TextInput>| input.focus_handle(cx).is_focused(window);
        let card = !self.covered();
        (focused(&self.find_input) && !(card && self.find_open && self.active_dev_page().is_none()))
            || ([&self.prompt_input, &self.auth_user, &self.auth_pass].into_iter().any(focused) && !(card && self.active_prompt().is_some()))
            || (focused(&self.command) && self.command_mode.is_none())
    }

    pub fn active_prompt(&self) -> Option<&Prompt> {
        self.prompts.get(&self.model.active?)?.front()
    }

    pub(crate) fn prepare_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered() {
            return;
        }
        let Some((kind, origin)) = self.active_prompt().map(|p| (p.kind.clone(), p.origin.clone())) else { return };
        self.remember_permission = false;
        self.layout_changed();
        if let Some(host) = &self.host {
            host.focus();
        }
        let focus = match kind {
            PromptKind::Text { default } => {
                self.prompt_input.update(cx, |i, cx| i.set_text(default, cx));
                self.prompt_input.focus_handle(cx)
            }
            PromptKind::Credentials { failed, .. } => {
                let sent = self.signed_in_as.clone().filter(|(tab, to, user)| failed && Some(*tab) == self.model.active && *to == origin && !user.is_empty());
                let focus = if sent.is_some() { &self.auth_pass } else { &self.auth_user }.focus_handle(cx);
                self.auth_user.update(cx, |i, cx| i.set_text(sent.map(|(.., user)| user).unwrap_or_default(), cx));
                self.auth_pass.update(cx, |i, cx| i.set_text("", cx));
                focus
            }
            _ => self.focus.clone(),
        };
        window.focus(&focus);
        cx.notify();
    }

    pub fn answer_prompt(&mut self, accept: bool, silence: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        if accept && self.prompt_guarded() {
            return;
        }
        let Some(prompt) = self.prompts.get_mut(&key).and_then(VecDeque::pop_front) else { return };
        let page = prompt.top_origin.clone().unwrap_or_else(|| prompt.origin.clone());
        if matches!(prompt.kind, PromptKind::ExtensionAccess { .. }) {
            match (self.remember_permission, silence) {
                (true, false) => prompt.remember(accept),
                (false, false) if accept => prompt.accept("", None),
                _ => prompt.decline(),
            }
            return self.after_prompt(window, cx);
        }
        if let Some(permission) = prompt.kind.permission_key()
            && self.remember_permission
            && self.level_for_tab(key, &page).max(self.level_for_tab(key, &prompt.origin)) == ShieldLevel::Standard
            && let Some(profile_id) = self.profile_of(key)
        {
            let decision = if accept { "allow" } else { "deny" };
            self.store(key.private).set_permission(profile_id, &permission_origin(&prompt.origin, prompt.top_origin.as_deref()), permission, decision).ok();
        }
        match (accept, silence) {
            (_, true) => {
                prompt.decline_and_silence_page();
                let queue = self.prompts.get_mut(&key);
                if queue.is_none_or(|q| {
                    q.retain(|p| p.kind == PromptKind::ResendForm);
                    q.is_empty()
                }) {
                    self.drop_prompts(key, cx);
                }
            }
            (true, _) => {
                let text = self.prompt_input.read(cx).text().to_owned();
                let user = self.auth_user.read(cx).text().to_owned();
                let pass = self.auth_pass.read(cx).text().to_owned();
                let credentials = matches!(prompt.kind, PromptKind::Credentials { .. }).then_some((user.as_str(), pass.as_str()));
                if credentials.is_some() {
                    self.signed_in_as = Some((key, prompt.origin.clone(), user.clone()));
                }
                prompt.accept(&text, credentials);
            }
            (false, _) => prompt.decline(),
        }
        self.after_prompt(window, cx);
    }

    pub(crate) fn choose_certificate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        if self.prompt_guarded() {
            return;
        }
        let Some(prompt) = self.prompts.get_mut(&key).and_then(VecDeque::pop_front) else { return };
        prompt.choose(index);
        self.after_prompt(window, cx);
    }

    /// Esc declines the prompt in front, as Cancel or Deny does, without remembering the answer.
    pub(crate) fn dismiss_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remember_permission = false;
        self.answer_prompt(false, false, window, cx);
    }

    /// Enter answers the prompt in front with its main button when its card holds the focus and
    /// `prompts::return_answers` allows its kind: an alert or a confirm. Every other prompt is
    /// answered only through its buttons, behind their click guard.
    pub(crate) fn prompt_key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let simple = self.active_prompt().is_some_and(|p| browser_core::prompts::return_answers(crate::content::kind_name(&p.kind)));
        let plain = !event.keystroke.modifiers.modified();
        if event.keystroke.key == "enter" && !event.is_held && plain && simple && !self.covered() && self.focus.is_focused(window) {
            cx.stop_propagation();
            self.answer_prompt(true, false, window, cx);
        }
    }

    pub(super) fn after_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.prompt_input, &self.auth_user, &self.auth_pass] {
            input.update(cx, |i, cx| i.set_text("", cx));
        }
        if self.active_prompt().is_some() {
            self.prepare_prompt(window, cx);
        } else {
            self.focus_content(window, cx);
            cx.notify();
        }
    }

    /// A permission prompt's Allow and Remember, Keep Anyway on a malware warning, Send Again on a form resend and a certificate choice ignore clicks for a
    /// moment after they appear, so a page cannot time a click to land on them.
    pub(crate) fn prompt_guarded(&self) -> bool {
        self.active_prompt().is_some_and(|p| {
            p.kind.is_permission() || matches!(p.kind, PromptKind::MaliciousDownload { .. } | PromptKind::ResendForm | PromptKind::ClientCertificate { .. })
        }) && !self.layout_stable()
    }

    pub(super) fn on_prompt_input_event(&mut self, input: &Entity<TextInput>, event: &TextInputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextInputEvent::Submit if input == &self.auth_user => {
                let focus = self.auth_pass.focus_handle(cx);
                window.focus(&focus);
            }
            TextInputEvent::Submit => self.answer_prompt(true, false, window, cx),
            TextInputEvent::Cancel => self.answer_prompt(false, false, window, cx),
            _ => {}
        }
    }

    /// Whether a tab out of sight has a question open; only that it has one, never what it asks.
    pub(crate) fn waits_for_answer(&self, key: TabKey) -> bool {
        self.model.active != Some(key) && self.prompts.get(&key).is_some_and(|q| !q.is_empty())
    }

    /// In the reader, finds on the page it was made from, which the reader then gives way to.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_dev_page().is_some() && !self.card_open() {
            return self.show_toast("Find does not search the JSON and source views.", None, cx);
        }
        self.show_find(true, window, cx);
    }

    /// Opens the find bar; `search` runs its kept text again when the bar was closed.
    pub(crate) fn show_find(&mut self, search: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_view().is_none() || self.card_open() || self.active_dev_page().is_some() {
            return;
        }
        if self.float.is_some() {
            self.close_float(window, cx);
        }
        if self.reader_shown() {
            self.toggle_reader(window, cx);
        }
        let reopened = !std::mem::replace(&mut self.find_open, true);
        if reopened {
            self.find_missed = 0;
            self.find_miss = Default::default();
        }
        self.find_count = None;
        let text = self.find_input.read(cx).text().to_owned();
        self.find_input.update(cx, |i, cx| i.set_text(text, cx));
        if reopened && search {
            self.find(false, cx);
        }
        if let Some(host) = &self.host {
            host.focus();
        }
        let focus = self.find_input.focus_handle(cx);
        window.focus(&focus);
        cx.notify();
    }

    /// Gives the keyboard to the find field while its bar is shown, else to the page.
    pub(crate) fn focus_content(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_open && self.active_dev_page().is_none() {
            if let Some(host) = &self.host {
                host.focus();
            }
            window.focus(&self.find_input.focus_handle(cx));
        } else {
            window.focus(&self.focus);
            if let Some(view) = self.active_view() {
                view.focus();
            }
        }
    }

    /// Runs the search `find_after_load` held for `key` once its load has ended, from the top.
    fn find_loaded(&mut self, key: TabKey, cx: &mut Context<Self>) {
        if self.find_after_load.take_if(|k| *k == key).is_some()
            && self.find_open
            && self.active_dev_page().is_none()
            && !self.reader_shown()
            && let Some(view) = self.active_view().filter(|_| self.model.active == Some(key))
        {
            view.clear_find();
            self.find(false, cx);
        }
    }

    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = false;
        self.find_typing = None;
        window.focus(&self.focus);
        if let Some(view) = self.active_view() {
            view.clear_find();
            view.focus();
        }
        cx.notify();
    }

    pub fn find(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let text = self.find_input.read(cx).text().to_owned();
        let (Some(key), Some(view)) = (self.model.active, self.active_view().filter(|_| !text.is_empty())) else { return };
        let events = self.events.clone();
        view.find(&text, backwards, move |found, current| {
            events.unbounded_send(Msg::Found(key, found, current)).ok();
        });
    }

    pub(super) fn on_find_event(&mut self, _: &Entity<TextInput>, event: &TextInputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextInputEvent::Submit | TextInputEvent::Down => {
                self.find_typing = None;
                self.find(false, cx)
            }
            TextInputEvent::Up => {
                self.find_typing = None;
                self.find(true, cx)
            }
            TextInputEvent::Cancel => self.close_find(window, cx),
            TextInputEvent::Changed => {
                self.find_count = None;
                if self.find_input.read(cx).text().is_empty() {
                    self.find_miss = Default::default();
                    self.find_typing = None;
                    if let Some(view) = self.active_view() {
                        view.clear_find();
                    }
                } else {
                    self.find_typing = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(browser_core::find::TYPING_DELAY).await;
                        this.update(cx, |b, cx| {
                            if b.find_open {
                                b.find(false, cx);
                            }
                        })
                        .ok();
                    }));
                }
                cx.notify();
            }
            TextInputEvent::MenuClosed | TextInputEvent::PastEnd => {}
        }
    }

    pub fn print(&mut self) {
        if let Some(view) = self.active_view() {
            view.print();
        }
    }

    pub(super) fn adopt_popup(&mut self, opener: TabKey, popup: Popup, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = self.host.clone() else { return };
        if self.model.tab(opener).is_none() || self.model.burner_shown() || self.model.agent_profile.is_some() {
            return;
        }
        let gate = crate::agent::gated(opener, cx);
        if let Some(gate) = &gate
            && !popup.url.as_ref().is_some_and(|url| crate::agent::may_open(gate, url, cx))
        {
            return;
        }
        // A script's window.open keeps its opener, which sign-in and payment pop-ups need, so only links are routed.
        if gate.is_none() && popup.link && popup.url.clone().is_some_and(|url| self.open_routed(&url, window, cx)) {
            return;
        }
        // The pop-up shares its opener's store, so it may only become a tab of a space that uses it.
        let store = self.page(opener).store;
        let Some(space) = self.model.current_space().filter(|_| self.model.same_store(&self.core, opener)) else { return };
        let (private, space_id) = (space.private, space.space.id);
        let url = popup.url.as_ref().map_or("about:blank".to_owned(), Url::to_string);
        let Ok(tab) = self.store(private).create_tab(space_id, TabKind::Ephemeral, None, &url, "") else {
            return;
        };
        let key = TabKey { private, id: tab.id };
        if gate.is_some() {
            crate::agent::touch(key, cx);
        }
        // On macOS only WebKit views adopt pop-ups, so an opener with an engine of its own ran in WebKit.
        if cfg!(target_os = "macos") {
            self.store(private).set_tab_web_engine(tab.id, self.model.tab(opener).and_then(|t| t.web_engine).map(|_| WebEngine::WebKit)).ok();
        }
        let inspectable = self.developer || self.is_dev_tab(opener);
        let Some(view) = WebView::adopt(popup, &host, inspectable, self.sink(key)) else {
            self.store(private).delete_tab(tab.id).ok();
            return;
        };
        view.set_corner_radius(page_corner());
        view.set_dark(crate::themes::pages_dark());
        self.view_prefs(key, &view, cx);
        crate::agent::gate_view(key, &view, cx);
        self.views.insert(key, Rc::new(view));
        self.pages.entry(key).or_default().store = store;
        self.sync_inspectable(key);
        self.link_loads.insert(key, None);
        self.attach_tarn(key);
        self.model.note_opener(key, opener);
        self.reload_space();
        self.activate(key, window, cx);
    }

    pub(super) fn page_changed(&mut self, key: TabKey, url: &Url, title: &str, back: bool, forward: bool, loading: bool) {
        let page = self.pages.entry(key).or_default();
        page.can_back = back;
        page.can_forward = forward;
        page.loading = loading;
        page.error = None;
        self.store(key.private).update_tab_page(key.id, url.as_str(), title).ok();
        if self.private_matches(key)
            && let Some(t) = self.model.tabs.iter_mut().find(|t| t.id == key.id)
        {
            t.url = url.to_string();
            t.title = title.to_owned();
        }
    }

    pub(super) fn private_matches(&self, key: TabKey) -> bool {
        key.private == self.model.private()
    }

    pub(crate) fn profile_of(&self, key: TabKey) -> Option<Id> {
        self.model.profile_of(&self.core, key)
    }

    pub fn back(&mut self) {
        if let Some(v) = self.active_view() {
            v.back();
        }
    }

    pub fn forward(&mut self) {
        if let Some(v) = self.active_view() {
            v.forward();
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        crate::haptics::play(browser_core::haptics::Event::Refresh, cx);
        let dev = self.model.active.is_some_and(|k| self.is_dev_tab(k));
        self.reload_page(dev, cx);
    }

    pub fn reload_page(&mut self, from_origin: bool, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        if !self.reload_view(key, from_origin) {
            return;
        }
        self.reload_spin = Some((key, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(crate::toolbar::SPIN).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    /// The address a view without a page loads again.
    fn unloaded(&self, key: TabKey) -> Option<Url> {
        self.pages.get(&key).and_then(|p| p.retry.clone()).or_else(|| self.model.tab(key).and_then(|t| Url::parse(&t.url).ok()))
    }

    /// Retry on the error banner: loads the address that failed, not the page the tab still shows.
    pub(crate) fn retry_failed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        let failed = self.pages.get_mut(&key).and_then(|p| p.failed.take());
        self.dismiss_error(cx);
        let reloads = self.views.get(&key).and_then(|v| v.url()).or_else(|| self.unloaded(key));
        // A link the shell loaded for a page stays the page's.
        let asked = self.pages.get(&key).and_then(|p| p.retry.clone());
        match retry(failed, reloads.as_ref(), asked.as_ref(), self.link_loads.contains_key(&key)) {
            Retry::Reload => self.reload(cx),
            Retry::Typed(url) => self.navigate_tab(key, &url, window, cx),
            Retry::Link(url) => self.link_tab(key, &url, window, cx),
        }
    }

    pub(crate) fn reload_view(&self, key: TabKey, from_origin: bool) -> bool {
        let Some(v) = self.views.get(&key) else { return false };
        let loading = self.pages.get(&key).is_some_and(|p| p.loading);
        let unloaded = (v.url().is_none() && !loading).then(|| self.unloaded(key)).flatten();
        if let Some(url) = unloaded {
            self.load_tab_url(key, v, url)
        } else if from_origin {
            v.reload_from_origin()
        } else {
            v.reload()
        }
        true
    }

    pub fn stop_loading(&mut self, cx: &mut Context<Self>) {
        self.reload_spin = None;
        if let Some(view) = self.active_view() {
            view.stop();
        }
        cx.notify();
    }

    pub(super) fn is_dev_tab(&self, key: TabKey) -> bool {
        self.profile_of(key).and_then(|p| self.loaded(key.private, p)).is_some_and(|rt| rt.profile.is_dev)
    }

    pub(super) fn after_load_devtools(&mut self, key: TabKey, url: &Url) {
        let dev = self.is_dev_tab(key);
        if dev && let Some(rt) = self.profile_of(key).and_then(|p| self.loaded(key.private, p)) {
            let store = self.space_store(key);
            rt.data_of(store.as_deref()).into_iter().for_each(DataStore::clear_cache);
            #[cfg(feature = "chromium")]
            if store.is_none() {
                engine::chromium::clear_cache(&data_dir().join("Chromium"), &rt.own_store);
            }
        }
        if !(self.developer || dev) {
            return;
        }
        let Some(view) = self.views.get(&key) else { return };
        let (events, page) = (self.events.clone(), url.clone());
        view.json_text(url, devkit::json_view::MAX_BYTES, move |text| {
            if !text.is_empty() {
                events.unbounded_send(Msg::Json(key, page.clone(), text)).ok();
            }
        });
    }

    /// Reads a live folder's items from the page the user opened at its source (S1, no request).
    fn read_live_items(&self, key: TabKey, url: &Url) {
        let Some(view) = self.views.get(&key).filter(|_| browser_core::live_folder::wanted(&self.model, &self.core, key, url)) else { return };
        let events = self.events.clone();
        view.live_items(url, move |page, text| {
            if !page.is_empty() {
                events.unbounded_send(Msg::LiveItems(key, page, text)).ok();
            }
        });
    }

    pub(super) fn fill_live_folders(&mut self, key: TabKey, page: &str, text: &str, cx: &mut Context<Self>) {
        if browser_core::live_folder::apply(&mut self.model, &self.core, key, page, text).is_some() {
            Self::sync_other_windows(cx);
            cx.notify();
        }
    }

    pub(super) fn show_json(&mut self, key: TabKey, url: Url, text: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let page = cx.background_spawn(async move { DevPage::parse(url, &text) }).await;
            this.update(cx, |b, cx| {
                let current = b.views.get(&key).and_then(|v| v.url());
                if let Ok(page) = page
                    && current.as_ref() == Some(&page.url)
                {
                    match b.dev_pages.get_mut(&key).filter(|p| p.is_source()) {
                        Some(source) => source.cover(page),
                        None => {
                            b.dev_pages.insert(key, page);
                            cx.notify();
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn set_json_raw(&mut self, key: TabKey, raw: bool, cx: &mut Context<Self>) {
        if let Some(page) = self.dev_pages.get_mut(&key) {
            page.set_raw(raw);
            cx.notify();
        }
    }

    pub fn toggle_json_node(&mut self, key: TabKey, path: Vec<usize>, cx: &mut Context<Self>) {
        if let Some(page) = self.dev_pages.get_mut(&key) {
            page.toggle(path);
            cx.notify();
        }
    }

    /// Shows the active tab's source in place of its page, or the page again when it shows.
    pub fn view_source(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        if self.dev_pages.get(&key).is_some_and(DevPage::is_source) {
            return self.close_source(key, cx);
        }
        let Some((view, url)) = self.views.get(&key).and_then(|v| Some((v, v.url()?))) else { return };
        let events = self.events.clone();
        view.page_source(&url.clone(), engine::page_scripts::SOURCE_MAX_CHARS, move |text| {
            events.unbounded_send(Msg::Source(key, url.clone(), text)).ok();
        });
    }

    pub(super) fn show_source(&mut self, key: TabKey, url: Url, text: String, cx: &mut Context<Self>) {
        if text.is_empty() {
            return self.show_toast("Tarn can't read this page's source.", None, cx);
        }
        if self.views.get(&key).and_then(|v| v.url()).as_ref() == Some(&url) {
            let under = self.dev_pages.remove(&key).and_then(|p| if p.is_source() { p.under() } else { Some(p) });
            self.dev_pages.insert(key, DevPage::source(url, text, under));
            cx.notify();
        }
    }

    pub fn close_source(&mut self, key: TabKey, cx: &mut Context<Self>) {
        if self.dev_pages.get(&key).is_some_and(DevPage::is_source) {
            if let Some(under) = self.dev_pages.remove(&key).and_then(DevPage::under) {
                self.dev_pages.insert(key, under);
            }
            cx.notify();
        }
    }

    pub fn active_dev_page(&self) -> Option<(TabKey, &DevPage)> {
        let key = self.model.active?;
        self.dev_pages.get(&key).map(|p| (key, p))
    }

    pub fn current_is_dev(&self) -> bool {
        self.current_loaded().is_some_and(|rt| rt.profile.is_dev)
    }

    pub fn devtools_on(&self) -> bool {
        self.developer || self.current_is_dev()
    }

    pub fn inspector_on(&self) -> bool {
        self.devtools_on() || self.model.active.is_some_and(|key| self.inspectable(key))
    }

    pub(crate) fn inspectable(&self, key: TabKey) -> bool {
        let page = match self.views.get(&key) {
            Some(view) => view.committed_url(),
            None => self.model.tab(key).and_then(|t| Url::parse(&t.url).ok()),
        };
        self.inspectable_in(key.private, self.profile_of(key), page.as_ref())
    }

    /// Whether a view of the profile that has committed `page` may be inspected; any view, a peek or
    /// sign-in window included, is judged again on each page it commits.
    pub(crate) fn inspectable_in(&self, private: bool, profile: Option<Id>, page: Option<&Url>) -> bool {
        let level = profile.and_then(|p| self.core.level(private, p, page)).unwrap_or(ShieldLevel::Lockdown);
        let dev = profile.and_then(|p| self.loaded(private, p)).is_some_and(|rt| rt.profile.is_dev);
        browser_core::devtools::inspectable(self.developer, dev, self.pref(crate::prefs::Pref::LocalDevtools), private, level, page)
    }

    pub(crate) fn sync_inspectable(&self, key: TabKey) {
        if let Some(view) = self.views.get(&key) {
            view.set_inspectable(self.inspectable(key));
        }
    }

    pub(crate) fn sync_all_inspectable(&self) {
        self.views.keys().for_each(|key| self.sync_inspectable(*key));
        self.sync_peek_inspectable();
        self.sync_auth_inspectable();
    }

    /// Every live view is rebuilt so the change reaches it, open inspectors included.
    pub fn set_developer(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.core.disk.set_setting(DEVELOPER_SETTING, if on { "on" } else { "off" }).is_err() {
            return;
        }
        self.apply_developer(on, cx);
        crate::shared::others(cx, |b, _, cx| b.apply_developer(on, cx));
        let profiles: Vec<(bool, Id)> = self.core.profiles.borrow().iter().filter(|(_, rt)| !rt.profile.is_dev).map(|(k, _)| *k).collect();
        for (private, id) in profiles {
            self.restart_profile_views(private, id, None, false, window, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_developer(&mut self, on: bool, cx: &mut Context<Self>) {
        self.developer = on;
        if on {
            self.refresh_local_servers(cx);
        } else if !self.current_is_dev() {
            self.set_responsive(None, cx);
        }
        cx.notify();
    }

    pub fn create_dev_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.core.disk.profiles().unwrap_or_default().into_iter().find(|p| p.is_dev);
        let space = match existing {
            Some(p) => self.core.disk.spaces(p.id).ok().and_then(|s| s.into_iter().next()),
            None => self.core.disk.create_dev_profile(&uuid::Uuid::new_v4().to_string()).ok().map(|(_, space)| space),
        };
        let Some(space) = space else { return };
        self.refresh_local_servers(cx);
        self.reload_spaces();
        let ix = self.model.spaces.iter().position(|s| !s.private && s.space.id == space.id).unwrap_or(0);
        self.switch_space(ix, window, cx);
    }

    pub fn refresh_local_servers(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let ports = cx.background_spawn(async { devkit::localhost::open_dev_ports() }).await;
            this.update(cx, |b, cx| {
                b.local_servers = Some(ports);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn open_local_server(&mut self, port: u16, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(url) = Url::parse(&format!("http://localhost:{port}/")) {
            self.new_tab(&url, window, cx);
        }
    }

    pub fn cycle_responsive(&mut self, cx: &mut Context<Self>) {
        self.set_responsive(devkit::responsive::next(self.responsive), cx);
    }

    pub(super) fn set_responsive(&mut self, preset: Option<usize>, cx: &mut Context<Self>) {
        match (self.responsive.is_some(), preset.is_some()) {
            (false, true) => self.zoom_before_responsive = self.views.iter().map(|(k, v)| (*k, v.zoom())).collect(),
            (true, false) => {
                for (key, view) in &self.views {
                    view.set_zoom(self.zoom_before_responsive.get(key).copied().unwrap_or(1.0));
                }
                self.zoom_before_responsive.clear();
            }
            _ => {}
        }
        self.responsive = preset;
        cx.notify();
    }

    /// The preset applies only while the developer tools that control it are shown.
    pub fn responsive_preset(&self) -> Option<devkit::responsive::Preset> {
        self.responsive.filter(|_| self.devtools_on()).and_then(|i| devkit::responsive::PRESETS.get(i)).copied()
    }

    pub(super) fn responsive_active(&self) -> bool {
        self.responsive_preset().is_some()
    }

    /// The first click asks; a second click on the same tab, host and store clears.
    pub fn clear_site_data(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        let Some(host) = self.active_view().and_then(|v| v.url()).and_then(|u| u.host_str().map(str::to_owned)) else { return };
        let armed = Some((key, host.clone(), self.space_store(key)));
        if self.clear_site_armed.take() != armed {
            self.clear_site_armed = armed;
            self.notify_offer(key, format!("Click Clear Site Data again to remove cookies, storage and caches of {host}."), None);
            cx.notify();
            return;
        }
        self.clear_site(key, host, cx);
    }

    /// Removes every data type of `host` in the stores of the tab's profile, then reloads the tab.
    /// On Windows only in the tab's own store: Chromium clears storage through an open tab of a store.
    pub(crate) fn clear_site(&mut self, key: TabKey, host: String, cx: &mut Context<Self>) {
        let mut kept_certificate = false;
        if let Some(profile_id) = self.profile_of(key).filter(|_| !key.private) {
            if self.core.disk.unzap_element(profile_id, &host, None).is_ok() {
                crate::zaps::apply(&self.core, false, profile_id);
            }
            match self.core.disk.delete_cert_exceptions_of(profile_id, &host) {
                Ok(()) => self.apply_cert_exceptions(profile_id),
                Err(e) => {
                    self.warning = Some(format!("The certificate trusted for {host} could not be removed ({e})."));
                    kept_certificate = true;
                }
            }
        }
        let Some(rt) = self.profile_of(key).and_then(|p| self.loaded(key.private, p)) else { return };
        #[cfg(feature = "chromium")]
        self.clear_chromium_site(&rt.own_store, &host);
        let stores: Vec<_> = if cfg!(windows) { rt.data_of(self.space_store(key).as_deref()).into_iter().collect() } else { rt.stores().collect() };
        let limited = stores.len() < rt.stores().count();
        let space = self.model.stored_space(&self.core, key).filter(|_| limited).map(|s| s.space.name.clone());
        let this = cx.entity().downgrade();
        let async_cx = cx.to_async();
        let cleared = host.clone();
        let done = browser_core::site::summed(stores.len(), move |count| {
            let notice = async move |cx: &mut gpui::AsyncApp| {
                this.update(cx, |b, cx| {
                    let certificate = if kept_certificate { " The certificate trusted for it is still kept." } else { "" };
                    b.notify_ahead(key, browser_core::site::cleared_notice(&host, count, space.as_deref()) + certificate);
                    b.reload_view(key, false);
                    cx.notify();
                })
            };
            async_cx.spawn(notice).detach();
        });
        for data in stores {
            let done = done.clone();
            data.clear_site_data(&cleared, move |count| done(count));
        }
    }
}

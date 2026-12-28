// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use engine::menu::Item;
use engine::nav_policy::PopupRule;
use gpui::{
    AppContext, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, WindowHandle, actions, div, point, prelude::FluentBuilder, px, size,
};
use shield::ShieldLevel;
use store::Id;
use ui::controls::field;
use ui::controls::{
    POPOVER_INSET, button, caption, group, icon_button, open_popup, popover, row, segment, segmented, sliding_switch, switch_row, tab_stop, tooltip,
};
use ui::icon::{Icon, icon};
use ui::motion::{REOPEN_GUARD, popover_motion};
use ui::text::OneLine;
use ui::text::bounded_title;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{Secure, TEXT, TEXT_LABEL, TEXT_SMALL, Theme};
use url::Url;

use browser_core::permissions::{DECISIONS, PermissionRow};

use crate::address::measure;
use crate::browser::{Browser, TabKey};
use crate::peek::remove_after_exit;
use crate::prefs::Pref;
use crate::toolbar::host_tail;
use crate::{ZoomIn, ZoomOut, ZoomReset};

actions!(tarn, [SiteSettings, EditSiteScript]);

const WIDTH: f32 = 340.;
const HEADER: f32 = 60.;
const ROW: f32 = 40.;
const SHIELD: f32 = 92. + SECTION_GAP;
const SECTION_GAP: f32 = 12.;
const FOOTER: f32 = 40.;
const PAD: f32 = 8.;
const GAP: f32 = 4.;
const SCRIPT_FIELD: f32 = 96.;
const SCRIPT_NOTE: f32 = 36.;
const SCRIPT: f32 = ROW + SCRIPT_FIELD + SCRIPT_NOTE;
/// Hands the profile's style sheets to its data store, which never applies them under Lockdown:
/// the theme's first, then each host's forced dark mode and the user's own CSS, which may adjust
/// both.
/// True when the profile's sheets changed.
pub(crate) fn apply_site_styles(core: &crate::shared::AppCore, private: bool, profile_id: store::Id) -> bool {
    let store = core.store(private);
    let mut styles = crate::themes::page_sheets(core, private, profile_id);
    styles.extend(engine::page_scripts::site_styles(store.site_css(profile_id).unwrap_or_default(), store.dark_sites(profile_id).unwrap_or_default()));
    core.profiles.borrow().get(&(private, profile_id)).is_some_and(|rt| rt.stores().filter(|data| data.set_site_styles(&styles)).count() > 0)
}

/// Hands the profile's site scripts that may run to its data store (S34). True when they changed.
pub(crate) fn apply_site_scripts(core: &crate::shared::AppCore, private: bool, profile_id: store::Id) -> bool {
    let scripts = browser_core::settings::runnable_site_scripts(&core.disk, core.store(private), profile_id, private);
    core.profiles.borrow().get(&(private, profile_id)).is_some_and(|rt| rt.stores().filter(|data| data.set_site_scripts(&scripts)).count() > 0)
}

#[derive(Default)]
pub struct SitePopover {
    pub(crate) window: Option<WindowHandle<SiteSettingsWindow>>,
    /// The shield button, as last painted.
    pub(crate) anchor: Rc<Cell<Bounds<Pixels>>>,
    closed: Option<Instant>,
    more: bool,
    draft: Option<(String, String)>,
    /// The card opens with the site script field focused.
    script_focus: bool,
}

fn card_height(permissions: usize, more: Option<(bool, usize)>) -> f32 {
    let list = ROW * (4 + permissions) as f32 + 2.;
    let more = more.map_or(0., |(routable, zaps)| GAP + ROW * (1 + usize::from(routable) + zaps) as f32 + if routable { SCRIPT } else { 0. });
    HEADER + SHIELD + list + more + FOOTER + PAD
}

pub(crate) fn setting_id(name: &'static str, scope: String) -> gpui::ElementId {
    gpui::ElementId::NamedChild(Box::new(name.into()), SharedString::from(scope))
}

impl Browser {
    /// The active tab and the page it shows, when it has a host.
    pub(crate) fn site(&self) -> Option<(TabKey, Url)> {
        let key = self.model.active?;
        let url = Url::parse(&self.tab_url(key)?).ok()?;
        url.host_str()?;
        Some((key, url))
    }

    fn site_permissions(&self, key: TabKey, url: &Url) -> Vec<PermissionRow> {
        let Some(profile_id) = self.profile_of(key) else { return Vec::new() };
        browser_core::permissions::site_rows(self.store(key.private), profile_id, url)
    }

    /// The current profile's remembered permissions, for Settings › Protection › Sites.
    pub fn profile_permissions(&self) -> Vec<browser_core::permissions::SitePermission> {
        let Some((private, profile_id)) = self.model.profile() else { return Vec::new() };
        browser_core::permissions::list(self.store(private), profile_id)
    }

    /// Allows, blocks or (with `None`) forgets a permission of the current profile.
    pub fn set_profile_permission(&mut self, origin: &str, kind: &str, allow: Option<bool>, cx: &mut Context<Self>) {
        let Some((private, profile_id)) = self.model.profile() else { return };
        if self.core.set_permission(private, profile_id, origin, kind, allow).is_ok() && kind == crate::blocking::POPUPS {
            self.core.sync_shield();
        }
        cx.notify();
    }

    pub fn set_site_permission(&mut self, key: TabKey, origin: &str, kind: &str, decision: Option<&str>, cx: &mut Context<Self>) {
        let Some(profile_id) = self.profile_of(key) else { return };
        let store = self.store(key.private);
        match decision {
            Some(decision) => store.set_permission(profile_id, origin, kind, decision),
            None => store.delete_permission(profile_id, origin, kind),
        }
        .ok();
        cx.notify();
    }

    /// Sets or removes the site's Shield override in the current profile and rebuilds its open pages.
    pub fn set_site_shield(&mut self, host: &str, level: Option<ShieldLevel>, window: &mut Window, cx: &mut Context<Self>) {
        let host = host.trim_end_matches('.');
        let Some(space) = self.model.current_space() else { return };
        let (private, profile_id) = (space.private, space.space.profile_id);
        if self.core.set_site_override(private, profile_id, host, level).is_err() {
            return;
        }
        self.core.apply_extensions(private, profile_id);
        apply_site_scripts(&self.core, private, profile_id);
        if !private {
            crate::tarn_ext::apply_rules(&self.core, profile_id);
            crate::tarn_ext::level_changed(&self.core, profile_id, cx);
        }
        // Frames and back/forward-cache pages of the site may live in any Chromium view.
        let in_chromium = |b: &Browser| b.views.iter().any(|(k, v)| v.is_chromium() && k.private == private && b.profile_of(*k) == Some(profile_id));
        let mut chromium = in_chromium(self);
        crate::shared::others(cx, |b, _, _| chromium |= in_chromium(b));
        let restart = (level != Some(ShieldLevel::Lockdown) || !chromium).then_some(host);
        self.restart_profile_views(private, profile_id, restart, false, window, cx);
        #[cfg(feature = "chromium")]
        if level == Some(ShieldLevel::Lockdown)
            && let Some(own_store) = self.loaded(private, profile_id).map(|rt| rt.own_store.clone())
        {
            self.clear_chromium_site(&own_store, host);
        }
    }

    /// The site's own style sheet in the current profile.
    pub fn site_css(&self, host: &str) -> String {
        let Some((private, profile_id)) = self.model.profile() else { return String::new() };
        self.store(private).site_css_for(profile_id, host).unwrap_or_default()
    }

    /// Saves the site's style sheet in the current profile and rebuilds its open pages on that
    /// host, Chromium views included, which take their style sheets when created; Windows restyles
    /// open pages in place instead.
    pub fn set_site_css(&mut self, host: &str, css: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), store::Error> {
        let Some((private, profile_id)) = self.model.profile() else { return Ok(()) };
        self.store(private).set_site_css(profile_id, host, css)?;
        self.apply_site_styles(private, profile_id);
        if !cfg!(windows) {
            self.restart_profile_views(private, profile_id, Some(host), false, window, cx);
        }
        Ok(())
    }

    /// The site's script in the current profile; none in a private space, where scripts never run.
    pub fn site_script(&self, host: &str) -> Option<store::SiteScript> {
        let (false, profile_id) = self.model.profile()? else { return None };
        self.store(false).site_script_for(profile_id, host.trim_end_matches('.')).ok().flatten()
    }

    /// Saves the site's script in the current profile; an edit of a script switched on reaches the
    /// host's open pages, which are rebuilt.
    pub fn set_site_script(&mut self, host: &str, js: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), store::Error> {
        let host = host.trim_end_matches('.');
        let Some((false, profile_id)) = self.model.profile() else { return Ok(()) };
        self.store(false).set_site_script(profile_id, host, js)?;
        if apply_site_scripts(&self.core, false, profile_id) {
            self.site_scripts_changed(profile_id, &[host.to_owned()], js.trim().is_empty(), window, cx);
        }
        cx.notify();
        Ok(())
    }

    pub fn set_site_script_enabled(&mut self, host: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let host = host.trim_end_matches('.');
        let Some((false, profile_id)) = self.model.profile() else { return };
        if self.store(false).set_site_script_enabled(profile_id, host, on).is_ok() && apply_site_scripts(&self.core, false, profile_id) {
            self.site_scripts_changed(profile_id, &[host.to_owned()], !on, window, cx);
        }
        cx.notify();
    }

    /// After a profile's scripts changed, its pages on `hosts` load again in every window. When a script stopped
    /// running, every Chromium view of the profile, which keeps the scripts it was made with, is
    /// made again in every window too.
    pub(crate) fn site_scripts_changed(&mut self, profile_id: Id, hosts: &[String], stopped: bool, window: &mut Window, cx: &mut Context<Self>) {
        for host in hosts {
            self.restart_profile_views(false, profile_id, Some(host), false, window, cx);
            crate::shared::others(cx, |b, window, cx| b.restart_profile_views(false, profile_id, Some(host), false, window, cx));
        }
        if stopped {
            self.restart_views_of(&[(false, profile_id)], true, window, cx);
            crate::shared::others(cx, |b, window, cx| b.restart_views_of(&[(false, profile_id)], true, window, cx));
        }
    }

    /// Opens the site's settings with its script field ready to type in.
    pub fn edit_site_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.private() || self.site().is_none() {
            return;
        }
        let again = self.site_popover.window.take().is_some_and(|handle| {
            handle
                .update(cx, |popover, window, _| {
                    popover.closing = true;
                    window.remove_window();
                })
                .is_ok()
        });
        self.site_popover.more = true;
        self.site_popover.script_focus = true;
        self.show_site_settings(again, window, cx);
    }

    pub fn site_dark(&self, host: &str) -> bool {
        self.model.profile().is_some_and(|(private, profile_id)| self.store(private).site_is_dark(profile_id, host).unwrap_or(false))
    }

    pub(crate) fn forced_dark(&self, key: TabKey, url: &Url) -> bool {
        self.level_for(url.as_str()) != ShieldLevel::Lockdown
            && url.host_str().zip(self.profile_of(key)).is_some_and(|(host, profile)| self.store(key.private).site_is_dark(profile, host).unwrap_or(false))
    }

    /// The colour the page in `key` shows.
    pub(crate) fn page_colour(&self, key: TabKey) -> Option<u32> {
        let colour = self.views.get(&key)?.page_colour()?;
        Some(if self.pages.get(&key).is_some_and(|p| p.dark) { browser_core::theme::forced_dark(colour) } else { colour })
    }

    /// Turns forced dark mode on or off for `host` in the current profile and rebuilds its open pages
    /// (in place on Windows).
    pub fn set_site_dark(&mut self, host: &str, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((private, profile_id)) = self.model.profile() else { return };
        if self.store(private).set_site_dark(profile_id, host, dark).is_ok() {
            self.apply_site_styles(private, profile_id);
            if !cfg!(windows) {
                self.restart_profile_views(private, profile_id, Some(host), false, window, cx);
            }
        }
    }

    pub(crate) fn apply_site_styles(&self, private: bool, profile_id: store::Id) {
        apply_site_styles(&self.core, private, profile_id);
    }

    /// The non-private spaces by id and name, with the one a rule for exactly `host` names.
    pub(crate) fn route_choices(&self, host: &str) -> (Vec<(Id, String)>, Option<Id>) {
        let spaces = self.model.spaces.iter().filter(|s| !s.private).map(|s| (s.space.id, bounded_title(&s.space.name))).collect();
        let rules = self.core.disk.space_rules().unwrap_or_default();
        (spaces, rules.into_iter().find(|r| r.host_pattern == host).map(|r| r.space_id))
    }

    /// The current profile's rules as (id, host pattern, space name) for Settings; none in a private space.
    pub(crate) fn space_rule_rows(&self) -> Vec<(Id, String, String)> {
        let Some((false, profile)) = self.model.profile() else { return Vec::new() };
        let name =
            |id| self.model.spaces.iter().find(|s| !s.private && s.space.id == id && s.space.profile_id == profile).map(|s| bounded_title(&s.space.name));
        self.core.disk.space_rules().unwrap_or_default().into_iter().filter_map(|r| Some((r.id, r.host_pattern, name(r.space_id)?))).collect()
    }

    /// Opens new tabs of `host` in `space_id`, or wherever they are opened when `None`.
    pub fn route_site(&mut self, host: &str, space_id: Option<Id>, cx: &mut Context<Self>) {
        let disk = &self.core.disk;
        match space_id {
            Some(id) if disk.set_space_rule(host, id).is_err() => {
                return self.show_toast_as(browser_core::toast::Tone::Warning, "Tarn could not save this rule", None, cx);
            }
            Some(_) => {}
            None => {
                for rule in disk.space_rules().unwrap_or_default().into_iter().filter(|r| r.host_pattern == host) {
                    disk.delete_space_rule(rule.id).ok();
                }
            }
        }
        cx.notify();
    }

    pub fn delete_space_rule(&mut self, id: Id, cx: &mut Context<Self>) {
        self.core.disk.delete_space_rule(id).ok();
        cx.notify();
    }

    pub fn toggle_site_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page_beneath() && self.site_popover.window.is_none() && self.site().is_some() {
            return self.toggle_float(crate::float::Card::Site, window, cx);
        }
        match self.site_popover.window.take() {
            Some(handle) => {
                cx.defer(move |cx| drop(handle.update(cx, |popover, window, cx| popover.close(true, window, cx))));
                cx.notify();
            }
            // The click that took focus from the popover already closed it; it must not reopen it.
            None if self.site_popover.closed.is_some_and(|t| t.elapsed() < REOPEN_GUARD) => {}
            None => self.show_site_settings(false, window, cx),
        }
    }

    pub(crate) fn site_stopped(&self, key: TabKey, url: &Url) -> i64 {
        let Some(profile_id) = self.profile_of(key) else { return 0 };
        let id = (crate::shield_card::changes(), key.private, profile_id, url.as_str().to_owned());
        if let Some((seen, n)) = self.site_stopped_memo.borrow().as_ref()
            && *seen == id
        {
            return *n;
        }
        let n = self.core.site_stopped(key.private, profile_id, url);
        *self.site_stopped_memo.borrow_mut() = Some((id, n));
        n
    }

    pub(crate) fn show_site_settings(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = window.window_handle().downcast::<Browser>() else { return };
        let Some((key, url)) = self.site() else { return };
        self.commit_rename(cx);
        let rows = self.site_permissions(key, &url).len() + usize::from(self.cert_excepted(key, &url));
        let more = self.site_popover.more.then(|| (!self.model.private(), self.zapped(url.host_str()).len()));
        let anchor = self.site_popover.anchor.get();
        let origin = window.bounds();
        let center = if anchor.size.width > px(0.) { anchor.center().x } else { origin.size.width / 2. };
        let x = (center - px(WIDTH / 2. + POPOVER_INSET)).clamp(px(0.), (origin.size.width - px(WIDTH + 2. * POPOVER_INSET)).max(px(0.)));
        let top = if anchor.size.height > px(0.) { anchor.bottom() + px(GAP) } else { px(ui::theme::TOOLBAR_HEIGHT) };
        // Many hidden elements or permissions scroll inside the card rather than run off the window.
        let room = (origin.size.height - top - px(GAP)).max(px(200.));
        let bounds = Bounds::new(
            point(origin.origin.x + x, origin.origin.y + top),
            size(px(WIDTH + 2. * POPOVER_INSET), px(card_height(rows, more) + POPOVER_INSET).min(room)),
        );
        let display = window.display(cx).map(|d| d.id());
        let browser = cx.entity().downgrade();
        // The new window renders from the browser at once, so it must open after this update ends.
        cx.defer(move |cx| {
            let inset = [0., POPOVER_INSET, POPOVER_INSET, POPOVER_INSET];
            let (handle, _) = open_popup(cx, bounds, display, true, inset, Theme::radius_panel(), |window, cx| {
                SiteSettingsWindow::new(browser.clone(), main, again, window, cx)
            });
            browser
                .update(cx, |b, cx| {
                    b.site_popover.window = handle;
                    cx.notify();
                })
                .ok();
        });
    }
}

pub struct SiteSettingsWindow {
    browser: WeakEntity<Browser>,
    main: WindowHandle<Browser>,
    focus: FocusHandle,
    armed: Option<String>,
    closing: bool,
    css: Entity<TextInput>,
    /// The host the CSS field was filled for.
    css_host: Option<String>,
    /// Why the last save failed.
    css_error: Option<String>,
    script: Entity<TextInput>,
    script_error: Option<String>,
    /// The host whose script the first click of its switch would turn on.
    script_armed: Option<String>,
    /// A native menu is open; it takes activation from the card without closing it.
    holding: bool,
    again: bool,
    route_anchor: Rc<Cell<Bounds<Pixels>>>,
    popups_anchor: Rc<Cell<Bounds<Pixels>>>,
    _subscriptions: Vec<Subscription>,
}

impl SiteSettingsWindow {
    fn new(browser: WeakEntity<Browser>, main: WindowHandle<Browser>, again: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        let mut subscriptions = vec![cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && !this.holding && !this.css.read(cx).menu_open() && !this.script.read(cx).menu_open() {
                this.close(false, window, cx);
            }
        })];
        subscriptions.extend(browser.upgrade().map(|b| {
            cx.observe_in(&b, window, |this, b, window, cx| {
                this.follow_site(&b, window, cx);
                cx.notify();
            })
        }));
        let host = browser.upgrade().and_then(|b| b.read(cx).site()).and_then(|(_, url)| url.host_str().map(str::to_owned));
        let draft = browser.upgrade().and_then(|b| b.update(cx, |b, _| b.site_popover.draft.take()));
        let current = match draft {
            Some((drafted, text)) if again && host.as_ref() == Some(&drafted) => text,
            _ => browser.upgrade().zip(host.as_ref()).map(|(b, host)| b.read(cx).site_css(host)).unwrap_or_default(),
        };
        let css = cx.new(|cx| {
            let mut input = TextInput::new("body { font-size: 18px }", cx);
            input.set_text(current, cx);
            input
        });
        let js = browser.upgrade().zip(host.as_ref()).and_then(|(b, host)| b.read(cx).site_script(host)).map(|s| s.js).unwrap_or_default();
        let script = cx.new(|cx| {
            let mut input = TextInput::new("document.title = 'Hello'", cx).multi_line().tab_stop();
            input.set_text(js, cx);
            input
        });
        if browser.upgrade().is_some_and(|b| b.update(cx, |b, _| std::mem::take(&mut b.site_popover.script_focus))) {
            window.focus(&script.focus_handle(cx));
        }
        subscriptions.push(cx.subscribe_in(&script, window, |this, _, event, window, cx| match event {
            TextInputEvent::Cancel => this.close(true, window, cx),
            TextInputEvent::Changed => this.script_error = None,
            TextInputEvent::MenuClosed if !window.is_window_active() && !this.holding => this.close(false, window, cx),
            _ => {}
        }));
        subscriptions.push(cx.subscribe_in(&css, window, |this, _, event, window, cx| match event {
            TextInputEvent::Submit => this.save_css(cx),
            TextInputEvent::Cancel => this.close(true, window, cx),
            TextInputEvent::Changed => this.css_error = None,
            TextInputEvent::MenuClosed if !window.is_window_active() && !this.holding => this.close(false, window, cx),
            _ => {}
        }));
        SiteSettingsWindow {
            browser,
            main,
            focus,
            armed: None,
            closing: false,
            css,
            css_host: host,
            css_error: None,
            script,
            script_error: None,
            script_armed: None,
            holding: false,
            again,
            route_anchor: Default::default(),
            popups_anchor: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The page may move to another host while the card is open; the CSS field follows it, as
    /// the rest of the card does, so a save never lands on the host the card opened for.
    fn follow_site(&mut self, browser: &gpui::Entity<Browser>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = browser.read(cx).site().and_then(|(_, url)| url.host_str().map(str::to_owned)) else {
            return self.close(true, window, cx);
        };
        if self.css_host.as_deref() == Some(host.as_str()) {
            return;
        }
        let current = browser.read(cx).site_css(&host);
        self.css.update(cx, |input, cx| input.set_text(current, cx));
        let js = browser.read(cx).site_script(&host).map(|s| s.js).unwrap_or_default();
        self.script.update(cx, |input, cx| input.set_text(js, cx));
        self.css_host = Some(host);
        self.css_error = None;
        self.script_error = None;
        self.script_armed = None;
    }

    fn save_script(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.css_host.clone() else { return };
        let js = self.script.read(cx).text().to_owned();
        self.script_error = (js.len() > store::MAX_SITE_SCRIPT).then(|| format!("Script over {} KiB", store::MAX_SITE_SCRIPT / 1024));
        if self.script_error.is_none() {
            self.on_main(cx, move |b, w, cx| {
                if let Err(e) = b.set_site_script(&host, &js, w, cx) {
                    b.warning = Some(format!("Could not save the site's script ({e})."));
                }
            });
        }
        cx.notify();
    }

    /// Turning a script on takes a second click, after the card says what the script can do.
    fn toggle_script(&mut self, host: String, on: bool, cx: &mut Context<Self>) {
        if !on && !crate::settings::confirm_twice(&mut self.script_armed, host.clone()) {
            return cx.notify();
        }
        self.script_armed = None;
        self.on_main(cx, move |b, w, cx| b.set_site_script_enabled(&host, !on, w, cx));
        cx.notify();
    }

    fn script_rows(&self, host: &str, script: Option<store::SiteScript>, setting: bool, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let armed = self.script_armed.as_deref() == Some(host);
        let label = self.script_error.clone().unwrap_or_else(|| "Site script".into());
        let mut head = Self::row(label).text_color(if self.script_error.is_some() { Theme::warning() } else { Theme::text() });
        if let Some(on) = script.as_ref().map(|s| s.enabled) {
            let host = host.to_owned();
            head = head.child(
                tab_stop(
                    div()
                        .id("site-script-on")
                        .flex_none()
                        .rounded_full()
                        .cursor_pointer()
                        .child(sliding_switch(setting_id("site-script-switch", host.clone()), on)),
                )
                .tooltip(tooltip(if on { "Turn off this site's script" } else { "Turn on this site's script" }, None))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_script(host.clone(), on, cx))),
            );
        }
        head = head.child(tab_stop(button("save-script", "Save", false)).on_click(cx.listener(|this, _, _, cx| this.save_script(cx))));
        let note = match &script {
            Some(_) if armed => format!("{} Click again to turn it on.", browser_core::settings::site_script_warning(host)),
            _ => browser_core::settings::site_script_note(setting, script.as_ref(), host),
        };
        let focused = self.script.focus_handle(cx).is_focused(window);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(head)
            .child(
                div()
                    .h(px(SCRIPT_FIELD))
                    .flex_none()
                    .px_3()
                    .child(field(focused).id("site-script-field").size_full().py_0p5().overflow_y_scroll().child(self.script.clone())),
            )
            .child(
                div()
                    .h(px(SCRIPT_NOTE))
                    .flex_none()
                    .px_3()
                    .pt_1()
                    .text_size(px(TEXT_SMALL))
                    .text_color(if armed { Theme::warning() } else { Theme::muted() })
                    .child(note),
            )
    }

    fn save_css(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.css_host.clone() else { return };
        let css = self.css.read(cx).text().to_owned();
        self.css_error = (css.len() > store::MAX_SITE_CSS).then(|| format!("CSS over {} KiB", store::MAX_SITE_CSS / 1024));
        if self.css_error.is_none() {
            self.on_main(cx, move |b, w, cx| {
                if let Err(e) = b.set_site_css(&host, &css, w, cx) {
                    b.warning = Some(format!("Could not save the site's CSS ({e})."));
                }
            });
        }
        cx.notify();
    }

    fn css_row(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let label = self.css_error.clone().unwrap_or_else(|| "Site CSS".into());
        let focused = self.css.focus_handle(cx).is_focused(window);
        Self::row(label)
            .text_color(if self.css_error.is_some() { Theme::warning() } else { Theme::text() })
            .child(field(focused).w(px(150.)).py_0p5().overflow_hidden().child(self.css.clone()))
            .child(tab_stop(button("save-css", "Save", false)).on_click(cx.listener(|this, _, _, cx| this.save_css(cx))))
    }

    fn close(&mut self, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closing, true) {
            return;
        }
        let reduce = self.browser.upgrade().is_some_and(|b| b.read(cx).pref(Pref::ReduceMotion));
        remove_after_exit(reduce, window, cx);
        self.browser
            .update(cx, |b, cx| {
                b.site_popover.window = None;
                b.site_popover.closed = (!refocus).then(Instant::now);
                cx.notify();
            })
            .ok();
        if refocus {
            self.main.update(cx, |_, window, _| window.activate_window()).ok();
        }
        cx.notify();
    }

    /// Runs `f` in the main window, where the browser's actions expect to run.
    fn on_main(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Browser, &mut Window, &mut Context<Browser>) + 'static) {
        let main = self.main;
        cx.defer(move |cx| drop(main.update(cx, f)));
    }

    fn toggle_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.closing = true;
        let draft = self.css_host.clone().map(|host| (host, self.css.read(cx).text().to_owned()));
        window.remove_window();
        self.on_main(cx, move |b, w, cx| {
            b.site_popover.window = None;
            b.site_popover.draft = draft;
            b.site_popover.more = !b.site_popover.more;
            b.show_site_settings(true, w, cx);
        });
    }

    fn header(
        &self,
        favicon: gpui::AnyElement,
        url: &Url,
        host: &str,
        (paused, pause_host): (bool, String),
        (profile, excepted, stopped): (String, bool, i64),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (glyph, color, text) = if excepted {
            (Icon::TriangleAlert, Secure::warning(), "Not secure — you trusted this site's certificate")
        } else if url.scheme() == "https" {
            (Icon::Lock, Secure::success(), "Connection is secure")
        } else {
            (Icon::TriangleAlert, Secure::warning(), "Not secure — this page is not encrypted")
        };
        let block = tab_stop(
            div()
                .id("block-site")
                .flex_none()
                .rounded_full()
                .cursor_pointer()
                .child(sliding_switch(setting_id("block-site-switch", format!("{profile}/{pause_host}")), !paused)),
        )
        .tooltip(tooltip("Block ads, trackers and cookie banners", None))
        .on_click(cx.listener(move |this, _, _, cx| {
            let host = pause_host.clone();
            this.on_main(cx, move |b, w, cx| b.set_site_paused(&host, !paused, w, cx));
        }));
        div()
            .h(px(HEADER))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_2p5()
            .child(favicon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().font_weight(FontWeight::BOLD).one_line(SharedString::from(host.to_owned())))
                    .child(div().flex().items_center().gap_1().text_size(px(TEXT_SMALL)).text_color(color).child(icon(glyph, 11., color)).child(text)),
            )
            .children(browser_core::shield_card::stopped_chip(stopped).map(stopped_chip))
            .child(block)
    }

    fn shield(&self, host: &str, (site, default, stopped): (Option<ShieldLevel>, ShieldLevel, i64), cx: &mut Context<Self>) -> gpui::Div {
        let choices = [
            (None, "Default".to_owned()),
            (Some(ShieldLevel::Standard), "Standard".into()),
            (Some(ShieldLevel::Strict), "Strict".into()),
            (Some(ShieldLevel::Lockdown), "Lockdown".into()),
        ];
        let segments = choices.into_iter().enumerate().map(|(ix, (level, text))| {
            let host = host.to_owned();
            tab_stop(segment(("shield-level", ix), text, site == level)).on_click(cx.listener(move |this, _, _, cx| {
                let host = host.clone();
                this.on_main(cx, move |b, w, cx| b.set_site_shield(&host, level, w, cx));
            }))
        });
        div()
            .h(px(SHIELD))
            .flex_none()
            .px_3()
            .pb(px(SECTION_GAP))
            .flex()
            .flex_col()
            .gap_1p5()
            .child(caption("Shield for this site"))
            .child(segmented("site-shield").children(segments))
            .child(div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(browser_core::shield_card::site_shield_line(site, default, stopped)))
    }

    fn item(first: bool, glyph: Icon, label: impl Into<SharedString>) -> gpui::Div {
        row(first).h(px(ROW)).flex_none().py_0().gap_2p5().child(icon(glyph, 15., Theme::muted())).child(div().flex_1().one_line(label.into()))
    }

    fn switch_item(id: gpui::ElementId, glyph: Icon, label: &'static str, on: bool) -> ui::motion::Hover<gpui::Stateful<gpui::Div>> {
        let body = div().flex_1().min_w_0().flex().items_center().gap_2p5().child(icon(glyph, 15., Theme::muted())).child(div().flex_1().one_line(label));
        switch_row(id, false, body, on).h(px(ROW)).py_0()
    }

    fn row(label: impl Into<SharedString>) -> gpui::Div {
        div().h(px(ROW)).flex_none().px_3().flex().items_center().gap_2().child(div().flex_1().one_line(label.into()))
    }

    fn zoom(&self, percent: f64, cx: &mut Context<Self>) -> gpui::Div {
        let zoom = |id: &'static str, glyph: Icon, tip: &'static str, action: &dyn gpui::Action, factor: Option<f64>| {
            tab_stop(icon_button(id, glyph, true).w(px(24.)).h(px(22.)))
                .tooltip(tooltip(tip, Some(crate::shortcuts::shown(action, cx).into())))
                .on_click(cx.listener(move |this, _, _, cx| this.on_main(cx, move |b, _, cx| b.zoom(factor, cx))))
        };
        let stepper = div()
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(Theme::radius_row()))
            .bg(Theme::control())
            .border_1()
            .border_color(Theme::hairline())
            .child(zoom("zoom-out", Icon::ChevronLeft, "Zoom Out", &crate::ZoomOut, Some(1. / 1.1)))
            .child(div().w(px(44.)).flex().justify_center().text_size(px(TEXT_SMALL)).child(SharedString::from(format!("{percent}%"))))
            .child(zoom("zoom-in", Icon::ChevronRight, "Zoom In", &crate::ZoomIn, Some(1.1)));
        Self::item(false, Icon::ZoomIn, "Zoom")
            .child(stepper)
            .child(tab_stop(button("zoom-reset", "Reset", false)).on_click(cx.listener(|this, _, _, cx| this.on_main(cx, |b, _, cx| b.zoom(None, cx)))))
    }

    fn select<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        choices: Vec<(T, String)>,
        current: T,
        anchor: Rc<Cell<Bounds<Pixels>>>,
        chosen: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let shown = choices.iter().find(|(c, _)| *c == current).map(|(_, text)| text.clone()).unwrap_or_default();
        let chosen = Rc::new(chosen);
        ui::controls::select_button(id, shown).child(measure(anchor.clone())).on_click(cx.listener(move |this, _, window, cx| {
            let Some(menu_host) = engine::Host::from_window(window) else { return };
            let at = anchor.get();
            let at = (at.size.width > px(0.)).then(|| (f32::from(at.origin.x).into(), f32::from(at.bottom()).into()));
            let items = choices.iter().map(|(value, text)| Item::action(text.clone(), *value).checked(*value == current)).collect();
            let chosen = chosen.clone();
            this.holding = true;
            cx.spawn_in(window, async move |this, cx| {
                let value = ui::menu::show(&menu_host, items, at, false, cx).await;
                this.update_in(cx, |this, window, cx| {
                    this.holding = false;
                    if let Some(value) = value {
                        chosen(this, value, cx);
                    }
                    if !window.is_window_active() {
                        this.close(false, window, cx);
                    }
                })
                .ok();
            })
            .detach();
        }))
    }

    fn popups(&self, origin: &str, rule: PopupRule, cx: &mut Context<Self>) -> gpui::Div {
        let origin = origin.to_owned();
        let choices = browser_core::site::POPUP_RULES.iter().map(|(rule, text)| (*rule, (*text).to_owned())).collect();
        let select = self.select(
            "popups",
            choices,
            rule,
            self.popups_anchor.clone(),
            move |this, choice, cx| {
                this.browser.update(cx, |b, cx| b.set_site_popups(&origin, choice, cx)).ok();
            },
            cx,
        );
        Self::item(true, Icon::AppWindow, "Pop-ups").child(select)
    }

    fn route(&self, host: &str, spaces: Vec<(Id, String)>, current: Option<Id>, cx: &mut Context<Self>) -> gpui::Div {
        let host = host.to_owned();
        let mut choices = vec![(None, "Any Space".to_owned())];
        choices.extend(spaces.into_iter().map(|(id, name)| (Some(id), name)));
        let select = self.select(
            "route-site",
            choices,
            current,
            self.route_anchor.clone(),
            move |this, space, cx| {
                this.browser.update(cx, |b, cx| b.route_site(&host, space, cx)).ok();
            },
            cx,
        );
        Self::row("Always open in").child(select)
    }

    fn permission(&self, key: TabKey, ix: usize, row: &PermissionRow, cx: &mut Context<Self>) -> gpui::Div {
        let segments = DECISIONS.into_iter().enumerate().map(|(n, (decision, text))| {
            let (origin, kind) = (row.origin.clone(), row.kind.clone());
            tab_stop(segment(("permission", ix * DECISIONS.len() + n), text, row.decision == decision)).on_click(cx.listener(move |this, _, _, cx| {
                this.browser.update(cx, |b, cx| b.set_site_permission(key, &origin, &kind, Some(decision), cx)).ok();
            }))
        });
        let (origin, kind) = (row.origin.clone(), row.kind.clone());
        let glyph = Icon::named(browser_core::glyphs::glyph(&row.kind)).unwrap_or(Icon::Info);
        Self::item(false, glyph, row.label.clone()).child(segmented(("site-permission", ix)).children(segments)).child(
            tab_stop(icon_button(("permission-remove", ix), Icon::Close, true)).tooltip(tooltip("Remove", None)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.browser.update(cx, |b, cx| b.set_site_permission(key, &origin, &kind, None, cx)).ok();
                },
            )),
        )
    }

    fn footer(&self, more: bool, armed: bool, key: TabKey, host: String, cx: &mut Context<Self>) -> gpui::Div {
        let link = |id: &'static str, text: &'static str, color| {
            let link =
                tab_stop(div().id(id).flex().items_center().gap_1().px_1().rounded(px(Theme::radius_small())).cursor_pointer().text_color(color)).child(text);
            ui::motion::on_pointer(id, link, |d, hovered, _| d.opacity(1. - 0.2 * hovered))
        };
        div()
            .h(px(FOOTER))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(TEXT_SMALL))
            .child(
                link("more-site", "More site settings", Theme::accent_text())
                    .child(icon(if more { Icon::ChevronDown } else { Icon::ChevronRight }, 12., Theme::accent_text()))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_more(window, cx))),
            )
            .child(link("clear-site", if armed { "Click again to clear" } else { "Clear site data…" }, Secure::danger()).on_click(cx.listener(
                move |this, _, _, cx| {
                    if crate::settings::confirm_twice(&mut this.armed, host.clone()) {
                        let host = host.clone();
                        this.browser.update(cx, |b, cx| b.clear_site(key, host, cx)).ok();
                    }
                    cx.notify();
                },
            )))
    }
}

fn stopped_chip(count: String) -> gpui::Div {
    let tint = Secure::success();
    div()
        .h(px(20.))
        .px(px(7.))
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .rounded_full()
        .bg(gpui::Rgba { a: 0.13, ..tint })
        .text_size(px(TEXT_LABEL))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tint)
        .child(icon(Icon::Shield, 11., tint))
        .child(count)
}

impl Render for SiteSettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let under = ui::glass::page_under(self.main.window_id(), window.bounds());
        ui::glass::over_page(browser_core::theme::GlassPopup::Focused, under, || self.card(window, cx))
    }
}

impl SiteSettingsWindow {
    fn card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(browser) = self.browser.upgrade() else { return div().into_any_element() };
        let b = browser.read(cx);
        let reduce = ui::motion::reduced();
        let Some((key, url)) = b.site() else { return div().into_any_element() };
        let host = url.host_str().unwrap_or_default().to_owned();
        let shown = host_tail(host.trim_start_matches("www."), crate::toolbar::MAX_HOST);
        let permissions = b.site_permissions(key, &url);
        let muted = b.tab_muted(key);
        let pause_host = crate::blocking::site_host(&url).unwrap_or_default().to_owned();
        let paused = b.site_paused(&pause_host);
        let origin = crate::blocking::popup_origin(&url);
        let popups = b.site_popups(&origin);
        let dark = b.site_dark(&host);
        let site_level = b.has_override(&host).then(|| b.level_for(url.as_str()));
        let default = b.current_profile().map(|p| p.shield_level).unwrap_or_default();
        let percent = b.active_view().map_or(100., |v| (v.zoom() * 100.).round());
        let storable = host.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'));
        let more = b.site_popover.more;
        let route = (more && !b.model.private() && storable).then(|| b.route_choices(host.trim_end_matches('.')));
        let zapped = if more { b.zapped(Some(&host)) } else { Vec::new() };
        let stopped = b.site_stopped(key, &url);
        let favicon = crate::sidebar::site_icon(b, url.as_str(), 28.);
        let profile = format!("{}/{:?}", key.private, b.profile_of(key));
        let excepted = b.cert_excepted(key, &url);
        let script = (more && !b.model.private()).then(|| (b.site_script(&host), browser_core::settings::site_scripts(&b.core.disk)));
        let header = self.header(favicon, &url, &shown, (paused, pause_host), (profile.clone(), excepted, stopped), cx);
        let permission_rows: Vec<_> = permissions.iter().enumerate().map(|(ix, row)| self.permission(key, ix, row, cx)).collect();
        let armed = self.armed.as_deref() == Some(host.as_str());
        let zap_rows: Vec<_> = zapped
            .into_iter()
            .enumerate()
            .map(|(ix, (host, selector))| {
                Self::row(format!("Hidden: {selector}")).child(tab_stop(button(("unzap", ix), "Undo", false)).on_click(cx.listener(move |this, _, _, cx| {
                    this.browser.update(cx, |b, cx| b.unzap(&host, Some(&selector), cx)).ok();
                })))
            })
            .collect();
        let dark_host = host.clone();
        let typing = self.css.focus_handle(cx).is_focused(window) || self.script.focus_handle(cx).is_focused(window);
        let script_rows = script.map(|(script, setting)| self.script_rows(&host, script, setting, window, cx));

        let list = ui::glass::on_fill(|| {
            group()
                .flex_none()
                .text_color(Theme::text())
                .child(self.popups(&origin, popups, cx))
                .child(Self::switch_item(setting_id("mute-site", format!("{profile}/{}", key.id)), Icon::VolumeX, "Mute this site", muted).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.browser.update(cx, |b, cx| b.toggle_site_muted(key, cx)).ok();
                    }),
                ))
                .child(Self::switch_item(setting_id("dark-site", format!("{profile}/{host}")), Icon::Moon, "Dark mode for this site", dark).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let host = dark_host.clone();
                        this.on_main(cx, move |b, w, cx| b.set_site_dark(&host, !dark, w, cx));
                    }),
                ))
                .child(self.zoom(percent, cx))
                .when(excepted, |d| {
                    let url = url.clone();
                    d.child(Self::item(false, Icon::KeyRound, "Trusted certificate").child(tab_stop(button("forget-cert", "Remove", false)).on_click(
                        cx.listener(move |this, _, _, cx| {
                            let url = url.clone();
                            this.browser.update(cx, |b, cx| b.forget_cert_exception(key, &url, cx)).ok();
                        }),
                    )))
                })
                .children(permission_rows)
        });
        let rows = div()
            .id("site-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(self.shield(&host, (site_level, default, stopped), cx))
            .child(div().px_3().child(list))
            .when(more, |d| {
                d.child(div().h(px(GAP)).flex_none())
                    .child(self.css_row(window, cx))
                    .children(script_rows)
                    .children(zap_rows)
                    .when_some(route, |d, (spaces, current)| d.child(self.route(host.trim_end_matches('.'), spaces, current, cx)))
            });
        let card = popover(Theme::radius_panel(), 0.).flex().flex_col().child(header).child(rows).child(self.footer(more, armed, key, host.clone(), cx));
        let content = div().relative().size_full().text_size(px(TEXT)).text_color(Theme::text()).child(card);
        let content = popover_motion(content, "site", self.closing, reduce || (self.again && !self.closing));
        div()
            .track_focus(&self.focus)
            .key_context("SiteSettings")
            .on_action(cx.listener(|this, _: &SiteSettings, window, cx| this.close(true, window, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.on_main(cx, |b, _, cx| b.zoom(Some(1.1), cx))))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.on_main(cx, |b, _, cx| b.zoom(Some(1. / 1.1), cx))))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| this.on_main(cx, |b, _, cx| b.zoom(None, cx))))
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| match e.keystroke.key.as_str() {
                "escape" => this.close(true, window, cx),
                "tab" if e.keystroke.modifiers.shift => window.focus_prev(),
                "tab" => window.focus_next(),
                "m" if !typing && !e.keystroke.modifiers.modified() => {
                    this.browser.update(cx, |b, cx| b.toggle_site_muted(key, cx)).ok();
                }
                _ => {}
            }))
            .size_full()
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_grows_with_its_permissions_and_more_settings() {
        assert_eq!(card_height(3, None) - card_height(1, None), 2. * ROW);
        assert_eq!(card_height(0, Some((false, 0))) - card_height(0, None), GAP + ROW);
        assert_eq!(card_height(0, Some((true, 0))) - card_height(0, Some((false, 0))), ROW + SCRIPT, "the route row and the site script");
        assert_eq!(card_height(0, Some((false, 2))) - card_height(0, Some((false, 0))), 2. * ROW);
    }
}

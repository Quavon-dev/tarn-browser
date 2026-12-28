// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use browser_core::tarn_ext::router::auth_stops;
use engine::{AuthStep, Event, Host, WebView};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    App, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window,
    WindowHandle, div, prelude::FluentBuilder, px,
};
use store::Id;
use ui::controls::{button, open_movable_popup};
use ui::text::bounded_title;
use ui::theme::{TEXT, Theme};
use url::Url;

use crate::browser::{Browser, page_corner};
use crate::link_peek::{Frame, HEADER, PAD, SHADOW, drag_title, mini_layout};
use crate::prefs::Pref;
use crate::tarn_ext::Msg;

/// An extension's `identity.launchWebAuthFlow` window: the sign-in page in a web view of the
/// profile, which stops at the extension's redirect (`auth_stops`) without loading it.
pub(crate) struct AuthFlow {
    profile: Id,
    request: u64,
    redirect: String,
    window: Option<WindowHandle<AuthWindow>>,
    view: Option<Rc<WebView>>,
    host: Option<Host>,
    page: Frame,
    generation: u64,
    url: Url,
    title: String,
    /// Why the page's last request was refused, shown in place of its title until a page commits.
    notice: Option<String>,
    _escape: Option<engine::menu::EventMonitor>,
}

impl Browser {
    /// Opens the sign-in window centred on this window's screen; false when it cannot.
    pub(crate) fn open_auth_window(&mut self, profile: Id, request: u64, (url, redirect): (Url, String), window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(display) = window.display(cx) else { return false };
        let (bounds, page) = mini_layout(crate::shared::usable_bounds(&*display));
        let display = Some(display.id());
        self.auth = Some(AuthFlow {
            profile,
            request,
            redirect,
            window: None,
            view: None,
            host: None,
            page,
            generation: 0,
            url,
            title: String::new(),
            notice: None,
            _escape: None,
        });
        let browser = cx.entity().downgrade();
        cx.defer(move |cx| {
            let inset = [SHADOW / 2., SHADOW, SHADOW, SHADOW];
            let (handle, popup) =
                open_movable_popup(cx, bounds, display, inset, Theme::radius_panel(), |window, cx| AuthWindow::new(browser.clone(), window, cx));
            let attached = match (handle, popup) {
                (Some(handle), Some(popup)) => browser.update(cx, |b, cx| b.attach_auth(handle, &popup, cx)).unwrap_or(false),
                (handle, _) => {
                    handle.into_iter().for_each(|h| drop(h.update(cx, |_, window, _| window.remove_window())));
                    false
                }
            };
            if !attached {
                browser.update(cx, |b, cx| b.finish_auth(None, cx)).ok();
            } else if let Some(handle) = handle {
                handle.update(cx, |_, window, _| window.activate_window()).ok();
            }
        });
        true
    }

    fn attach_auth(&mut self, handle: WindowHandle<AuthWindow>, popup: &Host, cx: &mut Context<Self>) -> bool {
        let Some(url) = self.auth.as_ref().map(|a| a.url.clone()) else {
            cx.defer(move |cx| drop(handle.update(cx, |_, window, _| window.remove_window())));
            return false;
        };
        let built = self.auth_view(popup, &url, None);
        let Some(auth) = self.auth.as_mut() else { return false };
        auth.window = Some(handle);
        auth.host = Some(popup.clone());
        let (tx, mut rx) = mpsc::unbounded();
        auth._escape = popup.on_escape(move || drop(tx.unbounded_send(())));
        cx.spawn(async move |this, cx| {
            if rx.next().await.is_some() {
                this.update(cx, |b, cx| b.finish_auth(None, cx)).ok();
            }
        })
        .detach();
        let Some((generation, view)) = built else { return false };
        auth.generation = generation;
        auth.view = Some(Rc::new(view));
        cx.notify();
        true
    }

    /// A view of the profile's data store that stops where the flow ends and loads `url` as a link
    /// of `from`: the extension's page, so neither it nor its redirects reach the local network (S10).
    fn auth_view(&mut self, host: &Host, url: &Url, from: Option<&Url>) -> Option<(u64, WebView)> {
        let (profile, redirect, (x, y, w, h)) = self.auth.as_ref().map(|a| (a.profile, a.redirect.clone(), a.page))?;
        let (generation, sink) = self.peek_sink();
        let view = self.web_view(host, (false, profile, None), url.as_str(), sink)?;
        view.set_agent_gate(Some(Rc::new(move |u: &Url| !auth_stops(&redirect, u))));
        view.set_corner_radius(page_corner());
        view.set_dark(crate::themes::pages_dark());
        view.set_passkeys(self.pref(Pref::Passkeys) && self.model.agent_profile.is_none());
        view.set_frame(x, y, w, h);
        view.set_visible(true);
        view.load_link(url, from);
        view.focus();
        Some((generation, view))
    }

    pub(crate) fn sync_auth_inspectable(&self) {
        if let Some(auth) = &self.auth
            && let Some(view) = &auth.view
        {
            view.set_inspectable(self.inspectable_in(false, Some(auth.profile), view.committed_url().as_ref()));
        }
    }

    /// The sign-in view may be inspected only from its own window and at its committed page.
    pub(crate) fn auth_inspector(&self, id: gpui::WindowId) -> Option<Rc<WebView>> {
        let auth = self.auth.as_ref().filter(|a| a.window.is_some_and(|w| w.window_id() == id))?;
        auth.view.as_ref().filter(|view| self.inspectable_in(false, Some(auth.profile), view.committed_url().as_ref())).cloned()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn focused_auth_inspector(&self) -> Option<Option<Rc<WebView>>> {
        let auth = self.auth.as_ref().filter(|a| a.host.as_ref().is_some_and(Host::holds_key))?;
        Some(auth.window.and_then(|w| self.auth_inspector(w.window_id())))
    }

    /// Handles an event of the sign-in window's view; others are dropped.
    pub(crate) fn on_auth_event(&mut self, generation: u64, event: &Event, cx: &mut Context<Self>) {
        if matches!(event, Event::Committed { .. }) && self.auth.as_ref().is_some_and(|a| a.generation == generation) {
            self.sync_auth_inspectable();
        }
        let Some(auth) = self.auth.as_mut().filter(|a| a.generation == generation && a.view.is_some()) else { return };
        if matches!(event, Event::Committed { .. }) {
            auth.notice = None;
        }
        match event.auth_step(|url| auth_stops(&auth.redirect, url)) {
            AuthStep::End(redirect) => self.finish_auth(redirect, cx),
            AuthStep::Notice(message) => auth.notice = Some(message),
            AuthStep::Load(url) if matches!(event, Event::OpenTab { .. } | Event::PeekLink(..)) => {
                auth.view.iter().for_each(|view| view.load_link(&url, None));
            }
            AuthStep::Load(url) => {
                let (host, from) = (auth.host.clone(), auth.url.clone());
                if let Some((generation, view)) = host.and_then(|host| self.auth_view(&host, &url, Some(&from))) {
                    let auth = self.auth.as_mut().expect("checked above");
                    auth.view = Some(Rc::new(view));
                    auth.generation = generation;
                }
            }
            AuthStep::Pass | AuthStep::Ignore => match event {
                Event::Committed { url, title, .. } | Event::Finished { url, title, .. } => {
                    auth.url = url.clone();
                    auth.title = title.clone();
                }
                Event::UrlChanged { url, .. } => auth.url = url.clone(),
                Event::TitleChanged(title) => auth.title = title.clone(),
                _ => {}
            },
        }
        cx.notify();
    }

    /// Closes the sign-in window; the extension hears `redirect`, or that the user did not approve.
    pub(crate) fn finish_auth(&mut self, redirect: Option<Url>, cx: &mut App) {
        let Some(auth) = self.auth.take() else { return };
        if let Some(handle) = auth.window {
            cx.defer(move |cx| drop(handle.update(cx, |_, window, _| window.remove_window())));
        }
        self.core.tarn.borrow().send(Msg::AuthDone { profile: auth.profile, request: auth.request, redirect });
        if let Some(view) = self.active_view() {
            view.focus();
        }
    }

    /// Closes a sign-in window of `profile`, whose data or level is about to change.
    pub(crate) fn close_auth_of(&mut self, profile: Id, cx: &mut App) {
        if self.auth.as_ref().is_some_and(|a| a.profile == profile) {
            self.finish_auth(None, cx);
        }
    }

    /// Closes the sign-in window of `request`, whose install stopped.
    pub(crate) fn end_auth(&mut self, profile: Id, request: u64, cx: &mut App) {
        if self.auth.as_ref().is_some_and(|a| (a.profile, a.request) == (profile, request)) {
            self.finish_auth(None, cx);
        }
    }

    /// The profile and page of the sign-in window, if one is open.
    pub(crate) fn auth_page(&self) -> Option<(Id, Url)> {
        self.auth.as_ref().map(|a| (a.profile, a.url.clone()))
    }

    /// The sign-in window `id` went away without Cancel, as by the system's close.
    fn auth_window_gone(&mut self, id: gpui::WindowId, cx: &mut App) {
        if self.auth.as_ref().is_some_and(|a| a.window.is_some_and(|w| w.window_id() == id)) {
            self.finish_auth(None, cx);
        }
    }
}

pub(crate) struct AuthWindow {
    browser: WeakEntity<Browser>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl AuthWindow {
    fn new(browser: WeakEntity<Browser>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        let (id, owner) = (window.window_handle().window_id(), browser.clone());
        let gone = cx.on_release(move |_, cx| cx.defer(move |cx| drop(owner.update(cx, |b, cx| b.auth_window_gone(id, cx)))));
        #[cfg(target_os = "macos")]
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            cx.refresh_windows();
            cx.on_next_frame(window, |_, _, cx| cx.refresh_windows());
        });
        let subscriptions = browser.upgrade().map(|b| cx.observe(&b, |_, _, cx| cx.notify())).into_iter().chain([gone]).collect::<Vec<_>>();
        #[cfg(target_os = "macos")]
        let subscriptions = subscriptions.into_iter().chain([activation]).collect();
        AuthWindow { browser, focus, _subscriptions: subscriptions }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.browser.update(cx, |b, cx| b.finish_auth(None, cx)).ok();
    }
}

impl Render for AuthWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(browser) = self.browser.upgrade() else { return div().into_any_element() };
        let b = browser.read(cx);
        let Some(auth) = &b.auth else { return div().into_any_element() };
        let inspector = b.auth_inspector(window.window_handle().window_id()).is_some();
        let crate::toolbar::Site { host, insecure, .. } = crate::toolbar::site_of(Some(auth.url.clone()));
        let insecure = insecure || b.cert_excepted_in((false, auth.profile), &auth.url);
        let header = div()
            .h(px(HEADER))
            .flex_none()
            .pl_3()
            .pr_2()
            .flex()
            .items_center()
            .gap_2()
            .child(drag_title(auth.host.clone(), host, insecure, bounded_title(auth.notice.as_ref().unwrap_or(&auth.title))))
            .child(
                button("auth-cancel", "Cancel", true)
                    .tooltip(crate::shortcuts::tip("Cancel", &crate::CloseTab))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            );
        let card = ui::controls::raised_surface(Theme::radius_panel(), (2., SHADOW / 3.))
            .absolute()
            .top(px(SHADOW / 2.))
            .left(px(SHADOW))
            .right(px(SHADOW))
            .bottom(px(SHADOW))
            .flex()
            .flex_col()
            .text_size(px(TEXT))
            .text_color(Theme::text())
            .child(header)
            .child(div().flex_1().mx(px(PAD)).mb(px(PAD)).rounded(px(page_corner() as f32)).bg(Theme::page()));
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::CloseTab, _, cx| this.cancel(cx)))
            .when(inspector, |d| {
                d.on_action(cx.listener(|this, _: &crate::capture::ToggleInspector, window, cx| {
                    let id = window.window_handle().window_id();
                    this.browser
                        .read_with(cx, |b, _| {
                            if let Some(view) = b.auth_inspector(id) {
                                view.toggle_inspector();
                            }
                        })
                        .ok();
                }))
            })
            .child(card)
            .into_any_element()
    }
}

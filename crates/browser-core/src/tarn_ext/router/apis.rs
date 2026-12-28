// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `webNavigation`, `notifications`, `sidePanel`, `cookies`, `downloads` and
//! `identity.launchWebAuthFlow`: each behind its switch, from the install's own pages only. What
//! needs the engine or the platform is an `Out` the shell carries out and answers through the
//! `Router` method named on it.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use engine::cookies::{Cookie, SameSite};
use serde_json::{Map, Value, json};
use url::Url;

use super::{Env, Out, Router, Sender, TabInfo, web_host};
use crate::tarn_ext::manifest::package_path;

pub const MAX_NOTIFICATIONS: usize = 16;
pub const NOTIFY_WINDOW: Duration = Duration::from_secs(60);
pub const MAX_NOTIFY: usize = 10;
pub const MAX_PENDING: usize = 32;
pub const MAX_DOWNLOADS: usize = 64;
/// How long the download manager may take to begin a download before the call fails.
pub const DOWNLOAD_START: Duration = Duration::from_secs(60);
const MAX_NOTIFY_TITLE: usize = 256;
const MAX_NOTIFY_MESSAGE: usize = 1024;
const MAX_COOKIE_BYTES: usize = 4096;
const MAX_FILENAME: usize = 255;
const NOTIFY_KEYS: &[&str] = &["type", "iconUrl", "title", "message", "contextMessage", "priority", "eventTime", "silent", "requireInteraction", "isClickable"];
pub(super) const NO_PRIVATE: &str = "is not available in a private profile.";

/// The `SWITCHED_APIS` permission a call belongs to.
pub(super) fn api_of(call: &str) -> Option<&'static str> {
    let namespace = call.split('.').next()?;
    crate::tarn_ext::manifest::SWITCHED_APIS.iter().copied().find(|api| *api == namespace)
}

fn off(api: &str) -> String {
    format!("The \"{api}\" permission is switched off for this extension in Tarn's settings.")
}

/// What the shell does with the profile's cookie jar for a `cookies` call; it answers with
/// `Router::cookies_read` or `Router::cookie_written`.
#[derive(Clone, Debug, PartialEq)]
pub enum CookieOp {
    Read,
    Write(Cookie),
    Delete(Cookie),
}

#[derive(Clone, Debug)]
pub(super) enum Pending {
    Get { url: Url, name: String },
    GetAll(Map<String, Value>),
    Remove { url: Url, name: String },
    Written(Value),
    Download { url: Url },
    Auth { prefix: String },
    Servers(Vec<String>),
}

pub(super) struct Request {
    pub(super) sender: Sender,
    pub(super) id: Option<u64>,
    pub(super) what: Pending,
    at: Instant,
}

/// A download an install started, as `downloads.search` and `onChanged` show it to that install only.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Download {
    id: u64,
    url: Url,
    state: &'static str,
    filename: String,
}

fn wall_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |d| d.as_millis() as f64)
}

fn text(map: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(crate::theme_fetch::shown(&s.chars().take(max).collect::<String>()))),
        Some(_) => Err(format!("\"{key}\" must be text.")),
    }
}

/// Whether `cookie` is sent with a request to `url`.
fn applies(cookie: &Cookie, url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    let domain_ok = host == cookie.domain || (!cookie.host_only && host.ends_with(&format!(".{}", cookie.domain)));
    let path = url.path();
    let path_ok = path == cookie.path || (path.starts_with(&cookie.path) && (cookie.path.ends_with('/') || path[cookie.path.len()..].starts_with('/')));
    domain_ok && path_ok && (!cookie.secure || url.scheme() == "https")
}

fn cookie_json(c: &Cookie) -> Value {
    let same_site = match c.same_site {
        SameSite::None => "no_restriction",
        SameSite::Lax => "lax",
        SameSite::Strict => "strict",
    };
    let mut out = json!({
        "name": c.name, "value": c.value, "domain": if c.host_only { c.domain.clone() } else { format!(".{}", c.domain) },
        "hostOnly": c.host_only, "path": c.path, "secure": c.secure, "httpOnly": c.http_only, "sameSite": same_site,
        "session": c.expires.is_none(), "storeId": "0",
    });
    if let Some(expires) = c.expires {
        out["expirationDate"] = expires.into();
    }
    out
}

fn cookie_text(s: &str) -> bool {
    !s.chars().any(|c| c.is_control() || c == ';')
}

/// A web address the call names: http or https only.
fn web_url(v: Option<&Value>, call: &str) -> Result<Url, String> {
    let url = v.and_then(Value::as_str).and_then(|u| Url::parse(u).ok()).filter(|u| web_host(u).is_some());
    url.ok_or_else(|| format!("{call}: \"url\" must be an http or https address."))
}

impl Router {
    /// A call of one of `SWITCHED_APIS` from the install's page.
    pub(super) fn api_call(&mut self, sender: &Sender, id: Option<u64>, call: &str, args: &[Value], env: &Env) -> Vec<Out> {
        let install_id = sender.install_id.as_str();
        let Some(api) = api_of(call) else { return self.finish(sender, id, Err(format!("{call} is not available here."))) };
        let Some(installed) = self.installs.get(install_id).filter(|i| i.asked.contains(&api)) else {
            return self.finish(sender, id, Err(format!("{call} is not available here.")));
        };
        if installed.off.contains(&api) {
            let options = json!({"path": installed.side_panel, "enabled": false});
            return self.finish(sender, id, if call == "sidePanel.getOptions" { Ok((options, Vec::new())) } else { Err(off(api)) });
        }
        let arg = |n: usize| args.get(n).cloned().unwrap_or(Value::Null);
        let private = env.store.is_none();
        let done: Result<(Value, Vec<Out>), String> = match call {
            "webNavigation.getFrame" | "webNavigation.getAllFrames" => Ok((self.frames(install_id, call, &arg(0), env), Vec::new())),
            c if c.starts_with("notifications.") && private => Err(format!("notifications {NO_PRIVATE}")),
            "notifications.create" => self.notify(install_id, &arg(0), &arg(1), env.now),
            "notifications.update" => self.renotify(install_id, &arg(0), &arg(1), env.now),
            "notifications.clear" => {
                let key = arg(0).as_str().unwrap_or_default().to_owned();
                let notes = self.notes.entry(install_id.to_owned()).or_default();
                let had = notes.contains(&key);
                notes.retain(|n| *n != key);
                let out = had.then(|| Out::Unnotify { install_id: install_id.to_owned(), id: key });
                Ok((had.into(), out.into_iter().collect()))
            }
            "notifications.getAll" => {
                Ok((self.notes.get(install_id).into_iter().flatten().map(|n| (n.clone(), Value::Bool(true))).collect::<Map<_, _>>().into(), Vec::new()))
            }
            "notifications.getPermissionLevel" => Ok(("granted".into(), Vec::new())),
            "sidePanel.setOptions" => self.panel_options(install_id, &arg(0)).map(|(v, mut out)| {
                if !out.is_empty() {
                    out.extend(self.page_closed(install_id, engine::tarn_ext::PageKind::SidePanel, env));
                }
                (v, out)
            }),
            "sidePanel.getOptions" => {
                Ok((self.installs.get(install_id).map_or(Value::Null, |i| json!({"path": i.side_panel, "enabled": i.panel_enabled})), Vec::new()))
            }
            "sidePanel.setPanelBehavior" => match arg(0).get("openPanelOnActionClick").map(Value::as_bool) {
                Some(Some(on)) => {
                    let woken = self.installs.get_mut(install_id).and_then(|i| {
                        i.panel_on_click = on;
                        i.woken_by_click.take_if(|_| on)
                    });
                    let fresh = woken.is_some_and(|at| env.now.duration_since(at) < super::GESTURE_WINDOW);
                    let opened = fresh.then(|| self.open_panel(install_id, sender.from, env.now));
                    Ok((Value::Null, opened.and_then(Result::ok).map(|(_, out)| out).unwrap_or_default()))
                }
                Some(None) => Err("sidePanel.setPanelBehavior: \"openPanelOnActionClick\" must be true or false.".to_owned()),
                None => Ok((Value::Null, Vec::new())),
            },
            "sidePanel.getPanelBehavior" => {
                Ok((json!({"openPanelOnActionClick": self.installs.get(install_id).is_some_and(|i| i.panel_on_click)}), Vec::new()))
            }
            "sidePanel.open" => self.open_panel(install_id, sender.from, env.now),
            c if c.starts_with("cookies.") && private => Err(format!("cookies {NO_PRIVATE}")),
            "cookies.getAllCookieStores" => Ok((json!([{"id": "0", "tabIds": env.listed().map(|t| t.id).collect::<Vec<_>>()}]), Vec::new())),
            "cookies.get" | "cookies.getAll" | "cookies.set" | "cookies.remove" => return self.cookie_call(sender, id, call, &arg(0), env),
            c if c.starts_with("downloads.") && private => Err(format!("downloads {NO_PRIVATE}")),
            "downloads.download" => return self.download(sender, id, &arg(0), env),
            "downloads.search" => Ok((self.search_downloads(install_id, &arg(0)), Vec::new())),
            c if c.starts_with("offscreen.") => return self.offscreen_call(sender, id, c, &arg(0), env),
            c if c.starts_with("identity.") && private => Err(format!("identity {NO_PRIVATE}")),
            "identity.launchWebAuthFlow" => return self.auth_flow(sender, id, &arg(0), env),
            "identity.getRedirectURL" => Ok((self.redirect_url(install_id, arg(0).as_str()).into(), Vec::new())),
            other => Err(format!("{other} {}", super::extras::UNSUPPORTED)),
        };
        self.finish(sender, id, done)
    }

    fn installed_on(&self, install_id: &str, api: &str) -> bool {
        self.installs.get(install_id).is_some_and(|i| i.asked.contains(&api) && !i.off.contains(&api))
    }

    fn frame_json(tab: &TabInfo) -> Value {
        json!({"frameId": 0, "parentFrameId": -1, "url": tab.url.as_ref().map(Url::as_str), "errorOccurred": false,
               "frameType": "outermost_frame", "documentLifecycle": "active"})
    }

    /// `getFrame` and `getAllFrames`: the main frame of a tab whose host the install holds a grant
    /// for, `null` for any other tab or frame.
    fn frames(&self, install_id: &str, call: &str, details: &Value, env: &Env) -> Value {
        let tab = details.get("tabId").and_then(Value::as_u64).and_then(|t| env.listed().find(|i| i.id == t));
        let Some(tab) = tab.filter(|t| t.url.as_ref().is_some_and(|u| self.granted(install_id, u, env))) else { return Value::Null };
        match call {
            "webNavigation.getFrame" if details.get("frameId").and_then(Value::as_u64).unwrap_or(0) != 0 => Value::Null,
            "webNavigation.getFrame" => Self::frame_json(tab),
            _ => json!([Self::frame_json(tab)]),
        }
    }

    /// The `webNavigation` events of a tab's main frame between two listings, for an install with
    /// the permission switched on and a grant for the tab's host.
    pub(super) fn navigation_events(&self, install_id: &str, old: Option<&TabInfo>, tab: &TabInfo, env: &Env) -> Vec<Value> {
        let Some(url) = tab.url.as_ref().filter(|u| self.installed_on(install_id, "webNavigation") && self.granted(install_id, u, env)) else {
            return Vec::new();
        };
        let details = |extra: Value| {
            let mut d = json!({"tabId": tab.id, "url": url.as_str(), "frameId": 0, "parentFrameId": -1, "timeStamp": wall_ms(),
                               "frameType": "outermost_frame", "documentLifecycle": "active"});
            if let (Value::Object(d), Value::Object(extra)) = (&mut d, extra) {
                d.extend(extra);
            }
            d
        };
        let event = |name: &str, extra: Value| json!({"event": format!("webNavigation.{name}"), "args": [details(extra)]});
        let same_document = old.filter(|o| o.url != tab.url && !o.loading && !tab.loading && !self.committed.contains(&tab.id));
        if let Some(old_url) = same_document.and_then(|o| o.url.as_ref()) {
            let name =
                if old_url[..url::Position::AfterQuery] == url[..url::Position::AfterQuery] { "onReferenceFragmentUpdated" } else { "onHistoryStateUpdated" };
            return vec![event(name, json!({"transitionType": "link", "transitionQualifiers": []}))];
        }
        let started = old.is_none_or(|o| o.url != tab.url || (!o.loading && tab.loading));
        let finished = !tab.loading && (started || old.is_some_and(|o| o.loading));
        let mut out = Vec::new();
        if started {
            out.push(event("onBeforeNavigate", json!({"processId": -1})));
            out.push(event("onCommitted", json!({"transitionType": "link", "transitionQualifiers": []})));
        }
        if finished {
            out.push(event("onDOMContentLoaded", json!({})));
            out.push(event("onCompleted", json!({})));
        }
        out
    }

    fn notify(&mut self, install_id: &str, first: &Value, second: &Value, now: Instant) -> Result<(Value, Vec<Out>), String> {
        let (given, options) = if first.is_object() { (None, first) } else { (first.as_str(), second) };
        let map = options.as_object().ok_or("notifications.create: the options must be an object.")?;
        if let Some(k) = map.keys().find(|k| !NOTIFY_KEYS.contains(&k.as_str())) {
            return Err(format!("notifications.create: \"{k}\" {}", super::extras::UNSUPPORTED));
        }
        if map.get("type").is_some_and(|t| t.as_str() != Some("basic")) {
            return Err(format!("notifications.create: only \"basic\" notifications {}", "are shown by Tarn."));
        }
        let title = text(map, "title", MAX_NOTIFY_TITLE)?.ok_or("notifications.create: \"title\" is missing.")?;
        let message = text(map, "message", MAX_NOTIFY_MESSAGE)?.ok_or("notifications.create: \"message\" is missing.")?;
        self.may_notify(install_id, "notifications.create", now)?;
        let key = match given.filter(|g| !g.is_empty()) {
            Some(g) if g.len() > super::MAX_KEY_BYTES => return Err("notifications.create: the id is longer than 1 KiB.".to_owned()),
            Some(g) => g.to_owned(),
            None => {
                self.next_note += 1;
                format!("tarn-{}", self.next_note)
            }
        };
        let notes = self.notes.entry(install_id.to_owned()).or_default();
        notes.retain(|n| *n != key);
        let mut out = Vec::new();
        if notes.len() >= MAX_NOTIFICATIONS {
            out.push(Out::Unnotify { install_id: install_id.to_owned(), id: notes.remove(0) });
        }
        notes.push(key.clone());
        let source = self.installs.get(install_id).map(|i| i.title.clone()).unwrap_or_default();
        out.push(Out::Notify { install_id: install_id.to_owned(), id: key.clone(), source, title, message });
        Ok((key.into(), out))
    }

    /// At most `MAX_NOTIFY` notifications shown or shown again per `NOTIFY_WINDOW` per install.
    fn may_notify(&mut self, install_id: &str, call: &str, now: Instant) -> Result<(), String> {
        let rate = self.notified.entry(install_id.to_owned()).or_default();
        while rate.front().is_some_and(|t| now.duration_since(*t) >= NOTIFY_WINDOW) {
            rate.pop_front();
        }
        if rate.len() >= MAX_NOTIFY {
            return Err(format!("{call}: too many notifications."));
        }
        rate.push_back(now);
        Ok(())
    }

    fn renotify(&mut self, install_id: &str, id: &Value, options: &Value, now: Instant) -> Result<(Value, Vec<Out>), String> {
        let key = id.as_str().unwrap_or_default();
        if !self.notes.get(install_id).is_some_and(|n| n.iter().any(|n| n == key)) {
            return Ok((false.into(), Vec::new()));
        }
        let map = options.as_object().ok_or("notifications.update: the options must be an object.")?;
        let title = text(map, "title", MAX_NOTIFY_TITLE)?;
        let message = text(map, "message", MAX_NOTIFY_MESSAGE)?;
        let (Some(title), Some(message)) = (title, message) else {
            return Err("notifications.update: Tarn shows a changed notification again, so give \"title\" and \"message\".".to_owned());
        };
        self.may_notify(install_id, "notifications.update", now)?;
        let source = self.installs.get(install_id).map(|i| i.title.clone()).unwrap_or_default();
        Ok((true.into(), vec![Out::Notify { install_id: install_id.to_owned(), id: key.to_owned(), source, title, message }]))
    }

    /// The user clicked (`clicked`) or dismissed one of the install's notifications that the shell
    /// shows: its background hears `onClicked` or `onClosed`.
    pub fn notification_event(&mut self, install_id: &str, id: &str, clicked: bool, env: &Env) -> Vec<Out> {
        let known = self.notes.get(install_id).is_some_and(|n| n.iter().any(|n| n == id));
        if !known || !self.installed_on(install_id, "notifications") || !self.installs.get(install_id).is_some_and(|i| i.background) {
            return Vec::new();
        }
        if !clicked && let Some(notes) = self.notes.get_mut(install_id) {
            notes.retain(|n| n != id);
        }
        let event =
            if clicked { json!({"event": "notifications.onClicked", "args": [id]}) } else { json!({"event": "notifications.onClosed", "args": [id, true]}) };
        self.deliver_to_page(install_id, engine::tarn_ext::PageKind::Background, event.to_string(), env.now)
    }

    fn panel_options(&mut self, install_id: &str, options: &Value) -> Result<(Value, Vec<Out>), String> {
        let map = options.as_object().ok_or("sidePanel.setOptions: the options must be an object.")?;
        if map.get("tabId").is_some_and(|t| !t.is_null()) {
            return Err("sidePanel.setOptions: a side panel is set for the whole extension.".to_owned());
        }
        let installed = self.installs.get_mut(install_id).ok_or("sidePanel.setOptions: the extension is gone.")?;
        let path = match map.get("path") {
            None | Some(Value::Null) => None,
            Some(Value::String(p)) => {
                let (file, tail) = p.split_at(p.find(['?', '#']).unwrap_or(p.len()));
                let file = package_path(file).filter(|f| tail.len() <= 256 && crate::tarn_ext::resources::is_file_inside(&installed.dir, f));
                Some(file.map(|f| format!("{f}{tail}")).ok_or("sidePanel.setOptions: \"path\" must name a file of the package.")?)
            }
            Some(_) => return Err("sidePanel.setOptions: \"path\" must be text.".to_owned()),
        };
        let enabled = match map.get("enabled") {
            None => None,
            Some(v) => Some(v.as_bool().ok_or("sidePanel.setOptions: \"enabled\" must be true or false.")?),
        };
        if path.is_some() {
            installed.side_panel = path;
        }
        let closes = installed.panel_enabled && enabled == Some(false);
        installed.panel_enabled = enabled.unwrap_or(installed.panel_enabled);
        Ok((Value::Null, closes.then(|| Out::CloseSidePanel(install_id.to_owned())).into_iter().collect()))
    }

    /// The package path of the install's side panel, while it has one and it is enabled.
    pub fn side_panel(&self, install_id: &str) -> Option<&str> {
        self.installs.get(install_id).filter(|i| i.panel_enabled && self.installed_on(install_id, "sidePanel"))?.side_panel.as_deref()
    }

    pub(super) fn opens_panel_on_click(&self, install_id: &str) -> bool {
        self.installs.get(install_id).is_some_and(|i| i.panel_on_click) && self.side_panel(install_id).is_some()
    }

    /// Only from the install's popup, or within `GESTURE_WINDOW` of the user clicking its button,
    /// running its command or choosing its menu entry; the gesture is used up.
    fn open_panel(&mut self, install_id: &str, from: super::From, now: Instant) -> Result<(Value, Vec<Out>), String> {
        if self.side_panel(install_id).is_none() {
            return Err("sidePanel.open: the extension has no side panel enabled.".to_owned());
        }
        let gesture = self.gesture.get(install_id).is_some_and(|at| now.duration_since(*at) < super::GESTURE_WINDOW);
        if !gesture && from != super::From::Page(engine::tarn_ext::PageKind::Popup) {
            return Err("sidePanel.open() may only be called in response to a user gesture.".to_owned());
        }
        self.may_navigate(install_id, "sidePanel.open", now)?;
        self.gesture.remove(install_id);
        Ok((Value::Null, vec![Out::OpenSidePanel(install_id.to_owned())]))
    }

    pub(super) fn pend(&mut self, sender: &Sender, id: Option<u64>, what: Pending, at: Instant) -> Result<u64, String> {
        if self.pending.values().filter(|r| r.sender.install_id == sender.install_id).count() >= MAX_PENDING {
            return Err(super::TOO_MANY.to_owned());
        }
        self.next_request += 1;
        self.pending.insert(self.next_request, Request { sender: sender.clone(), id, what, at });
        Ok(self.next_request)
    }

    /// A download or auth window the install asked for may start: within the pop-up rate, with
    /// the ones the shell has not taken yet counted. The rate is spent once the shell takes it
    /// (`spend`).
    fn may_open(&mut self, install_id: &str, call: &str, now: Instant) -> Result<(), String> {
        self.can_navigate(install_id, call, now, self.waiting(install_id))
    }

    /// The install's downloads and auth windows the shell has not taken yet.
    pub(super) fn waiting(&self, install_id: &str) -> usize {
        self.pending.values().filter(|r| r.sender.install_id == install_id && matches!(r.what, Pending::Download { .. } | Pending::Auth { .. })).count()
    }

    /// Downloads the download manager did not begin within `DOWNLOAD_START` fail, so they stop
    /// counting toward the rate.
    pub(super) fn expire_downloads(&mut self, now: Instant) -> Vec<Out> {
        let late: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, r)| matches!(r.what, Pending::Download { .. }) && now.duration_since(r.at) >= DOWNLOAD_START)
            .map(|(id, _)| *id)
            .collect();
        late.into_iter().flat_map(|request| self.request_failed(request, "downloads.download: the download did not start.")).collect()
    }

    /// Kept in order, so the oldest entry still leaves the window first.
    fn spend(&mut self, r: &Request) {
        let opened = self.opened.entry(r.sender.install_id.clone()).or_default();
        let at = opened.back().map_or(r.at, |last| r.at.max(*last));
        opened.push_back(at);
    }

    /// Whether the install may see or change `cookie`: it holds a grant for the cookie's own host,
    /// or for `url`'s host when the cookie is sent to `url`; never for a cookie of a Lockdown host.
    fn may_see(&self, install_id: &str, cookie: &Cookie, url: Option<&Url>, env: &Env) -> bool {
        let Some(own) = Url::parse(&format!("https://{}/", cookie.domain)).ok().filter(|u| !(env.locked)(u)) else { return false };
        self.granted(install_id, &own, env) || url.is_some_and(|u| applies(cookie, u) && self.granted(install_id, u, env))
    }

    fn cookie_call(&mut self, sender: &Sender, id: Option<u64>, call: &str, details: &Value, env: &Env) -> Vec<Out> {
        let install_id = sender.install_id.clone();
        let checked = |this: &Self| -> Result<(Pending, CookieOp), String> {
            let map = details.as_object().ok_or_else(|| format!("{call}: the details must be an object."))?;
            if map.get("storeId").is_some_and(|s| s.as_str() != Some("0")) || map.contains_key("partitionKey") {
                return Err(format!("{call}: only the profile's own cookie store is available."));
            }
            let name = || map.get("name").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| format!("{call}: \"name\" must be text."));
            let url = || {
                let url = web_url(map.get("url"), call)?;
                if this.granted(&install_id, &url, env) { Ok(url) } else { Err(format!("No host permissions for cookies at url: \"{url}\".")) }
            };
            Ok(match call {
                "cookies.get" => (Pending::Get { url: url()?, name: name()? }, CookieOp::Read),
                "cookies.remove" => (Pending::Remove { url: url()?, name: name()? }, CookieOp::Read),
                "cookies.getAll" => {
                    if map.contains_key("url") {
                        url()?;
                    }
                    (Pending::GetAll(map.clone()), CookieOp::Read)
                }
                _ => {
                    let url = url()?;
                    let cookie = new_cookie(&url, map)?;
                    if !cookie.host_only && !this.may_see(&install_id, &cookie, None, env) {
                        return Err(format!("No host permissions for cookies at domain: \"{}\".", cookie.domain));
                    }
                    (Pending::Written(cookie_json(&cookie)), CookieOp::Write(cookie))
                }
            })
        };
        let done = checked(self).and_then(|(what, op)| Ok((self.pend(sender, id, what, env.now)?, op)));
        match done {
            Ok((request, op)) => vec![Out::Cookies { install_id, request, op }],
            Err(e) => self.finish(sender, id, Err(e)),
        }
    }

    /// The shell read the profile's cookie jar for `request`.
    pub fn cookies_read(&mut self, request: u64, jar: &[Cookie], env: &Env) -> Vec<Out> {
        let Some(r) = self.pending.remove(&request) else { return Vec::new() };
        let install_id = r.sender.install_id.as_str();
        let found = |url: &Url, name: &str| {
            let mut matching: Vec<&Cookie> = jar.iter().filter(|c| c.name == name && applies(c, url) && self.may_see(install_id, c, Some(url), env)).collect();
            matching.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
            matching.first().map(|c| (*c).clone())
        };
        let result = match &r.what {
            Pending::Get { url, name } => Ok(found(url, name).map_or(Value::Null, |c| cookie_json(&c))),
            Pending::GetAll(filter) => {
                let url = filter.get("url").and_then(Value::as_str).and_then(|u| Url::parse(u).ok());
                let s = |k: &str| filter.get(k).and_then(Value::as_str);
                let b = |k: &str| filter.get(k).and_then(Value::as_bool);
                let domain = s("domain").map(|d| d.trim_start_matches('.').to_ascii_lowercase());
                let list = jar
                    .iter()
                    .filter(|c| url.as_ref().is_none_or(|u| applies(c, u)))
                    .filter(|c| domain.as_ref().is_none_or(|d| *d == c.domain || c.domain.ends_with(&format!(".{d}"))))
                    .filter(|c| s("name").is_none_or(|n| n == c.name) && s("path").is_none_or(|p| p == c.path))
                    .filter(|c| b("secure").is_none_or(|v| v == c.secure) && b("session").is_none_or(|v| v == c.expires.is_none()))
                    .filter(|c| self.may_see(install_id, c, url.as_ref(), env))
                    .map(cookie_json)
                    .collect();
                Ok(Value::Array(list))
            }
            Pending::Remove { url, name } => match found(url, name) {
                Some(cookie) => {
                    let reply = json!({"url": url.as_str(), "name": name, "storeId": "0"});
                    let install_id = r.sender.install_id.clone();
                    self.pending.insert(request, Request { what: Pending::Written(reply), ..r });
                    return vec![Out::Cookies { install_id, request, op: CookieOp::Delete(cookie) }];
                }
                None => Ok(Value::Null),
            },
            _ => Err("The cookie store answered out of turn.".to_owned()),
        };
        self.finish(&r.sender, r.id, result.map(|v| (v, Vec::new())))
    }

    /// The shell wrote or deleted the cookie of `request`; `Err` names why it could not.
    pub fn cookie_written(&mut self, request: u64, result: Result<(), String>) -> Vec<Out> {
        let Some(r) = self.pending.remove(&request) else { return Vec::new() };
        let result = match (r.what, result) {
            (Pending::Written(reply), Ok(())) => Ok((reply, Vec::new())),
            (_, Err(e)) => Err(e),
            _ => Err("The cookie store answered out of turn.".to_owned()),
        };
        self.finish(&r.sender, r.id, result)
    }

    fn download(&mut self, sender: &Sender, id: Option<u64>, options: &Value, env: &Env) -> Vec<Out> {
        let checked = || -> Result<(Url, Option<String>), String> {
            let map = options.as_object().ok_or("downloads.download: the options must be an object.")?;
            if let Some(k) = map.keys().find(|k| !["url", "filename", "saveAs", "conflictAction"].contains(&k.as_str())) {
                return Err(format!("downloads.download: \"{k}\" {}", super::extras::UNSUPPORTED));
            }
            let url = web_url(map.get("url"), "downloads.download")?;
            if !engine::tarn_ext::opens_as_tab(&url) || (env.locked)(&url) {
                return Err("downloads.download: this address cannot be downloaded.".to_owned());
            }
            let filename = match map.get("filename") {
                None | Some(Value::Null) => None,
                Some(Value::String(f)) => {
                    let stem = f.split('.').next().unwrap_or_default().to_ascii_uppercase();
                    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
                        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
                    let plain = !f.is_empty()
                        && f.len() <= MAX_FILENAME
                        && !f.starts_with('.')
                        && !f.ends_with(['.', ' '])
                        && !reserved
                        && f.chars().all(|c| !c.is_control() && !crate::text::is_bidi(c) && !"/\\:*?\"<>|".contains(c));
                    Some(plain.then(|| f.clone()).ok_or("downloads.download: \"filename\" must be a plain file name.")?)
                }
                Some(_) => return Err("downloads.download: \"filename\" must be text.".to_owned()),
            };
            Ok((url, filename))
        };
        let started = checked()
            .and_then(|(url, filename)| {
                self.may_open(&sender.install_id, "downloads.download", env.now)?;
                Ok((self.pend(sender, id, Pending::Download { url: url.clone() }, env.now)?, url, filename))
            })
            .map(|(request, url, filename)| vec![Out::Download { install_id: sender.install_id.clone(), request, url, filename }]);
        started.unwrap_or_else(|e| self.finish(sender, id, Err(e)))
    }

    /// The shell's download manager took the download of `request` as `download` (its own id),
    /// or refused it.
    pub fn download_started(&mut self, request: u64, result: Result<u64, String>) -> Vec<Out> {
        let Some(r) = self.pending.remove(&request) else { return Vec::new() };
        let Pending::Download { url } = r.what.clone() else { return Vec::new() };
        if result.is_ok() {
            self.spend(&r);
        }
        let result = result.map(|download| {
            let list = self.downloads.entry(r.sender.install_id.clone()).or_default();
            if list.len() >= MAX_DOWNLOADS {
                list.remove(0);
            }
            list.push(Download { id: download, url, state: "in_progress", filename: String::new() });
            (download.into(), Vec::new())
        });
        self.finish(&r.sender, r.id, result)
    }

    /// A download changed state (`in_progress`, `interrupted` or `complete`); only the install
    /// that started it hears `downloads.onChanged`.
    pub fn download_changed(&mut self, download: u64, state: &'static str, filename: Option<&str>) -> Vec<Out> {
        let mut out = Vec::new();
        for (install_id, list) in &mut self.downloads {
            let Some(d) = list.iter_mut().find(|d| d.id == download) else { continue };
            let mut delta = json!({"id": download});
            let before = (d.state, d.filename.clone());
            if d.state != state {
                delta["state"] = json!({"previous": d.state, "current": state});
                d.state = state;
            }
            if let Some(name) = filename.filter(|n| *n != d.filename) {
                delta["filename"] = json!({"previous": d.filename, "current": name});
                d.filename = name.to_owned();
            }
            if before == (d.state, d.filename.clone()) {
                continue;
            }
            let event = json!({"event": "downloads.onChanged", "args": [delta]}).to_string();
            out.push((install_id.clone(), event));
        }
        out.into_iter().flat_map(|(install_id, event)| self.to_ready_pages(&install_id, &event)).collect()
    }

    fn search_downloads(&self, install_id: &str, query: &Value) -> Value {
        let wanted = query.get("id").and_then(Value::as_u64);
        let list = self.downloads.get(install_id).into_iter().flatten().filter(|d| wanted.is_none_or(|w| w == d.id));
        Value::Array(list.map(|d| json!({"id": d.id, "url": d.url.as_str(), "finalUrl": d.url.as_str(), "state": d.state, "filename": d.filename})).collect())
    }

    fn redirect_url(&self, install_id: &str, path: Option<&str>) -> String {
        let origin = self.installs.get(install_id).map(|i| i.origin_id.as_str()).unwrap_or_default();
        format!("https://{origin}.chromiumapp.org/{}", path.unwrap_or_default().trim_start_matches('/'))
    }

    fn auth_flow(&mut self, sender: &Sender, id: Option<u64>, details: &Value, env: &Env) -> Vec<Out> {
        let prefix = self.redirect_url(&sender.install_id, None);
        let checked = || -> Result<Url, String> {
            let url = web_url(details.get("url"), "identity.launchWebAuthFlow")?;
            if url.scheme() != "https" || !engine::tarn_ext::opens_as_tab(&url) || (env.locked)(&url) || auth_stops(&prefix, &url) {
                return Err("identity.launchWebAuthFlow: \"url\" must be an https web address.".to_owned());
            }
            if details.get("interactive").and_then(Value::as_bool) != Some(true) {
                return Err("User interaction required.".to_owned());
            }
            if self.pending.values().any(|r| r.sender.install_id == sender.install_id && matches!(r.what, Pending::Auth { .. })) {
                return Err("identity.launchWebAuthFlow: a sign-in window of this extension is already open.".to_owned());
            }
            Ok(url)
        };
        let started = checked().and_then(|url| {
            self.may_open(&sender.install_id, "identity.launchWebAuthFlow", env.now)?;
            Ok((self.pend(sender, id, Pending::Auth { prefix: prefix.clone() }, env.now)?, url))
        });
        match started {
            Ok((request, url)) => vec![Out::AuthFlow { install_id: sender.install_id.clone(), request, url, redirect: prefix }],
            Err(e) => self.finish(sender, id, Err(e)),
        }
    }

    /// The auth window of `request` reached `redirect` (the address it was about to load, which
    /// the shell does not load), or closed (`None`).
    pub fn auth_flow_done(&mut self, request: u64, redirect: Option<&Url>) -> Vec<Out> {
        let Some(r) = self.pending.remove(&request) else { return Vec::new() };
        let Pending::Auth { prefix } = &r.what else { return Vec::new() };
        self.spend(&r);
        let result = match redirect.filter(|u| auth_redirect(prefix, u)) {
            Some(url) => Ok((url.as_str().into(), Vec::new())),
            None => Err("The user did not approve access.".to_owned()),
        };
        self.finish(&r.sender, r.id, result)
    }

    /// The install's open auth windows close, each answered as not approved.
    pub(super) fn end_auth_flows(&mut self, install_id: &str) -> Vec<Out> {
        let ended: Vec<u64> =
            self.pending.iter().filter(|(_, r)| r.sender.install_id == install_id && matches!(r.what, Pending::Auth { .. })).map(|(id, _)| *id).collect();
        ended.into_iter().flat_map(|request| [self.auth_flow_done(request, None), vec![Out::EndAuthFlow(request)]].concat()).collect()
    }

    /// A request the shell cannot carry out on this client.
    pub fn request_failed(&mut self, request: u64, why: &str) -> Vec<Out> {
        let Some(r) = self.pending.remove(&request) else { return Vec::new() };
        self.finish(&r.sender, r.id, Err(why.to_owned()))
    }

    pub(super) fn forget_requests(&mut self, install_id: &str) {
        self.pending.retain(|_, r| r.sender.install_id != install_id);
        self.notes.remove(install_id);
        self.notified.remove(install_id);
        self.downloads.remove(install_id);
    }
}

/// Whether `url` is the redirect an auth flow waits for: `prefix` exactly, as an https address
/// of the install's own `chromiumapp.org` host.
pub fn auth_redirect(prefix: &str, url: &Url) -> bool {
    let wanted = Url::parse(prefix).ok();
    url.scheme() == "https" && url.port().is_none() && wanted.is_some_and(|w| w.host_str() == url.host_str()) && url.as_str().starts_with(prefix)
}

/// Whether the auth window waiting for `prefix` stops at `url` without loading it: any address on
/// the install's own `chromiumapp.org` host, whatever its scheme or port, so no request reaches
/// it; `auth_flow_done` then answers only what `auth_redirect` accepts.
pub fn auth_stops(prefix: &str, url: &Url) -> bool {
    Url::parse(prefix).ok().is_some_and(|w| w.host_str().is_some_and(|h| url.host_str().is_some_and(|u| u.trim_end_matches('.').eq_ignore_ascii_case(h))))
}

fn new_cookie(url: &Url, map: &Map<String, Value>) -> Result<Cookie, String> {
    let s = |k: &str| match map.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(v)) => Ok(Some(v.clone())),
        Some(_) => Err(format!("cookies.set: \"{k}\" must be text.")),
    };
    let b = |k: &str| match map.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(v)) => Ok(Some(*v)),
        Some(_) => Err(format!("cookies.set: \"{k}\" must be true or false.")),
    };
    let host = url.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    let name = s("name")?.unwrap_or_default();
    let value = s("value")?.unwrap_or_default();
    if name.len() + value.len() > MAX_COOKIE_BYTES || !cookie_text(&name) || !cookie_text(&value) || name.contains('=') {
        return Err("cookies.set: the name or value is not a valid cookie.".to_owned());
    }
    let (domain, host_only) = match s("domain")? {
        Some(d) => {
            let d = d.trim_start_matches('.').trim_end_matches('.').to_ascii_lowercase();
            if !(host == d || host.ends_with(&format!(".{d}"))) {
                return Err(format!("cookies.set: \"domain\" must be the host of \"url\" or a parent of it: {d}."));
            }
            (d, false)
        }
        None => (host, true),
    };
    let path = s("path")?.unwrap_or_else(|| "/".to_owned());
    if !path.starts_with('/') || !cookie_text(&path) {
        return Err("cookies.set: \"path\" must start with /.".to_owned());
    }
    let secure = b("secure")?.unwrap_or(false);
    if secure && url.scheme() != "https" {
        return Err("cookies.set: a secure cookie needs an https \"url\".".to_owned());
    }
    let same_site = match s("sameSite")?.as_deref() {
        None | Some("unspecified" | "lax") => SameSite::Lax,
        Some("strict") => SameSite::Strict,
        Some("no_restriction") if secure => SameSite::None,
        Some("no_restriction") => return Err("cookies.set: \"no_restriction\" needs a secure cookie.".to_owned()),
        Some(_) => return Err("cookies.set: \"sameSite\" is not valid.".to_owned()),
    };
    let expires = match map.get("expirationDate") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_f64().filter(|e| e.is_finite() && *e >= 0.).ok_or("cookies.set: \"expirationDate\" must be seconds since the epoch.")? as i64),
    };
    let http_only = b("httpOnly")?.unwrap_or(false);
    let cookie = Cookie { name, value, domain, host_only, path, secure, http_only, same_site, expires, partitioned: false };
    if !cookie.valid_for(&cookie.site()) {
        return Err("cookies.set: a cookie with this domain, prefix or path cannot be set.".to_owned());
    }
    Ok(cookie)
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `chrome.windows` for an install's own pages: a window is one of its open popup, options or side
//! panel pages, never a window of the browser, so it names no tab and no window of the user's.

use engine::tarn_ext::PageKind;
use serde_json::{Value, json};
use url::Url;

use super::{Env, From, Out, Router, Sender, WINDOW_ID_CURRENT};
use crate::tarn_ext::manifest::package_path;

const WINDOW_NONE: i64 = -1;
const BASE: i64 = 1 << 30;
const OWN: [(PageKind, i64); 3] = [(PageKind::Popup, BASE + 1), (PageKind::Options, BASE + 2), (PageKind::SidePanel, BASE + 3)];
const CREATE_KEYS: &[&str] = &["url", "type", "focused", "state", "width", "height", "left", "top"];
const TYPES: &[&str] = &["normal", "popup", "panel"];

impl Router {
    fn own_windows(&self, install_id: &str, from: From) -> Vec<Value> {
        let open = |kind: PageKind| self.pages.contains_key(&(install_id.to_owned(), kind));
        OWN.iter()
            .filter(|(kind, _)| open(*kind))
            .map(|(kind, id)| json!({"id": id, "type": "popup", "focused": from == From::Page(*kind), "state": "normal", "incognito": false, "alwaysOnTop": false}))
            .collect()
    }

    fn own_window(&self, install_id: &str, from: From, id: &Value) -> Result<(PageKind, Value), String> {
        let wanted = match id.as_i64() {
            Some(WINDOW_ID_CURRENT) => match from {
                From::Page(kind) => OWN.iter().find(|(k, _)| *k == kind).map(|(_, id)| *id),
                From::Tab { .. } => None,
            }
            .ok_or("No current window")?,
            Some(id) => id,
            None => return Err("The window id must be a number.".to_owned()),
        };
        let (kind, _) =
            OWN.iter()
                .find(|(_, id)| *id == wanted)
                .filter(|(kind, _)| self.pages.contains_key(&(install_id.to_owned(), *kind)))
                .ok_or_else(|| if wanted == WINDOW_NONE { "No window with id: -1.".to_owned() } else { format!("No window with id: {wanted}.") })?;
        let window = self.own_windows(install_id, from).into_iter().find(|w| w["id"] == wanted).unwrap_or(Value::Null);
        Ok((*kind, window))
    }

    pub(super) fn windows_call(&mut self, sender: &Sender, id: Option<u64>, call: &str, arg: &Value, env: &Env) -> Vec<Out> {
        let done = self.windows_op(sender, call, arg, env).map_err(|e| format!("{call}: {e}"));
        self.finish(sender, id, done)
    }

    fn windows_op(&mut self, sender: &Sender, call: &str, arg: &Value, env: &Env) -> Result<(Value, Vec<Out>), String> {
        let (install_id, from) = (sender.install_id.as_str(), sender.from);
        let populate = |windows: Vec<Value>, options: &Value| -> Value {
            let with_tabs = options.get("populate").and_then(Value::as_bool) == Some(true);
            windows.into_iter().map(|w| if with_tabs { json!({"tabs": [], "id": w["id"], "type": w["type"], "focused": w["focused"], "state": w["state"], "incognito": false, "alwaysOnTop": false}) } else { w }).collect()
        };
        match call.strip_prefix("windows.").unwrap_or_default() {
            "getAll" => Ok((populate(self.own_windows(install_id, from), arg), Vec::new())),
            "getCurrent" => {
                let (_, window) = self.own_window(install_id, from, &json!(WINDOW_ID_CURRENT))?;
                Ok((populate(vec![window], arg).get(0).cloned().unwrap_or_default(), Vec::new()))
            }
            "getLastFocused" => {
                let windows = self.own_windows(install_id, from);
                let window = windows.iter().find(|w| w["focused"] == true).or(windows.first()).cloned().ok_or("No last-focused window")?;
                Ok((window, Vec::new()))
            }
            "get" => Ok((self.own_window(install_id, from, arg)?.1, Vec::new())),
            "remove" => {
                let (kind, _) = self.own_window(install_id, from, arg)?;
                let mut out = vec![Out::ClosePage(install_id.to_owned(), kind)];
                out.extend(self.page_closed(install_id, kind, env));
                Ok((Value::Null, out))
            }
            "create" => self.create_window(install_id, arg, env),
            other => Err(format!("{other} {}", super::extras::UNSUPPORTED)),
        }
    }

    fn create_window(&mut self, install_id: &str, arg: &Value, env: &Env) -> Result<(Value, Vec<Out>), String> {
        let map = match arg {
            Value::Null => return Err("\"url\" must name the extension's options page.".to_owned()),
            Value::Object(map) => map,
            _ => return Err("the properties must be an object.".to_owned()),
        };
        if let Some(key) = map.keys().find(|k| !CREATE_KEYS.contains(&k.as_str())) {
            return Err(format!("\"{key}\" {}", super::extras::UNSUPPORTED));
        }
        if map.get("type").is_some_and(|t| !t.as_str().is_some_and(|t| TYPES.contains(&t))) {
            return Err("\"type\" must be normal, popup or panel.".to_owned());
        }
        let installed = self.installs.get(install_id).ok_or("the extension is not running")?;
        let options = installed.options_path.clone();
        let base = Url::parse(&crate::tarn_ext::resources::base_url(&installed.origin_id)).map_err(|e| e.to_string())?;
        let url = map
            .get("url")
            .and_then(Value::as_str)
            .and_then(|u| base.join(u).ok())
            .filter(|u| u.scheme() == base.scheme() && u.host() == base.host() && u.query().is_none() && u.fragment().is_none());
        let path = url.and_then(|u| package_path(u.path()));
        if path.is_none() || path != options {
            return Err("only the extension's own options page can be opened as a window.".to_owned());
        }
        self.may_navigate(install_id, "windows.create", env.now)?;
        let window = json!({"id": BASE + 2, "type": "popup", "focused": true, "state": "normal", "incognito": false, "alwaysOnTop": false});
        Ok((window, vec![Out::OpenOptions(install_id.to_owned())]))
    }
}

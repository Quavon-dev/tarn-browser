// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `permissions` for an install's own pages: the servers they may reach (`tarn_ext::servers`).

use std::time::Duration;

use engine::tarn_ext::PageKind;
use serde_json::{Value, json};
use store::Store;

use super::apis::{NO_PRIVATE, Pending};
use super::{Env, From, Out, Router, Sender};
use crate::tarn_ext::servers::{self, EVERY};

const MAX_ORIGINS: usize = 32;
/// After the user refuses, the install's pages may not ask again for this long.
pub const REFUSED_PAUSE: Duration = Duration::from_secs(60);

impl Router {
    pub(super) fn permissions_call(&mut self, sender: &Sender, id: Option<u64>, call: &str, arg: &Value, env: &Env) -> Vec<Out> {
        let Some(store) = env.store else { return self.finish(sender, id, Err(format!("permissions {NO_PRIVATE}"))) };
        let install_id = sender.install_id.as_str();
        let granted = match store.extension_page_origins(self.profile, install_id) {
            Ok(g) => g,
            Err(e) => return self.finish(sender, id, Err(e.to_string())),
        };
        if call == "permissions.getAll" {
            let origins: Vec<String> = granted.iter().map(|g| servers::shown(g)).collect();
            return self.finish(sender, id, Ok((json!({"permissions": [], "origins": origins}), Vec::new())));
        }
        let asked = match self.asked_servers(install_id, call, arg) {
            Ok(asked) => asked,
            Err(e) => return self.finish(sender, id, Err(e)),
        };
        let held = |s: &String| granted.contains(s) || granted.iter().any(|g| g == EVERY);
        let done = match call {
            "permissions.contains" => Ok((asked.iter().all(held).into(), Vec::new())),
            "permissions.remove" => {
                let removed: Vec<&String> = asked.iter().filter(|s| granted.contains(s)).collect();
                let stored = removed.iter().try_for_each(|s| store.set_extension_page_origin(self.profile, install_id, s, false).map(drop));
                let removed: Vec<String> = removed.into_iter().cloned().collect();
                stored
                    .map_err(|e| e.to_string())
                    .map(|()| (!removed.is_empty()).into())
                    .map(|changed| (changed, self.servers_event(install_id, false, &removed)))
            }
            "permissions.request" => {
                let missing: Vec<String> = asked.into_iter().filter(|s| !held(s)).collect();
                if missing.is_empty() {
                    Ok((true.into(), Vec::new()))
                } else {
                    return self.ask_servers(sender, id, missing, env);
                }
            }
            other => Err(format!("{other} {}", super::extras::UNSUPPORTED)),
        };
        self.finish(sender, id, done)
    }

    /// The `origins` of a `permissions` call, in stored form; each must be one the install's
    /// `host_permissions` reach.
    fn asked_servers(&self, install_id: &str, call: &str, arg: &Value) -> Result<Vec<String>, String> {
        let map = arg.as_object().ok_or_else(|| format!("{call}: the argument must be an object."))?;
        if let Some(k) = map.keys().find(|k| !["origins", "permissions"].contains(&k.as_str())) {
            return Err(format!("{call}: \"{k}\" {}", super::extras::UNSUPPORTED));
        }
        match map.get("permissions") {
            None | Some(Value::Null) => {}
            Some(Value::Array(p)) if p.is_empty() => {}
            Some(_) => return Err(format!("{call}: only \"origins\" can be asked for.")),
        }
        let origins = match map.get("origins") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(list)) if list.len() <= MAX_ORIGINS => list.clone(),
            Some(_) => return Err(format!("{call}: \"origins\" must be a list of at most {MAX_ORIGINS} addresses.")),
        };
        let hosts = self.installs.get(install_id).map(|i| i.hosts.as_slice()).unwrap_or_default();
        let mut out = Vec::new();
        for origin in origins {
            let text = origin.as_str().ok_or_else(|| format!("{call}: each origin must be text."))?;
            let stored = servers::requested(text).ok_or_else(|| format!("{call}: \"{text}\" is not a server address."))?;
            if !servers::grantable(hosts, &stored) {
                return Err(format!("{call}: \"{text}\" is not in the extension's host_permissions."));
            }
            if !out.contains(&stored) {
                out.push(stored);
            }
        }
        Ok(out)
    }

    /// Only from the install's popup, or within `GESTURE_WINDOW` of the user clicking its
    /// button; never for a host at Lockdown, and one request at a time.
    fn ask_servers(&mut self, sender: &Sender, id: Option<u64>, servers: Vec<String>, env: &Env) -> Vec<Out> {
        let install_id = sender.install_id.clone();
        let gesture = self.gesture.get(&install_id).is_some_and(|at| env.now.duration_since(*at) < super::GESTURE_WINDOW);
        if !gesture && sender.from != From::Page(PageKind::Popup) {
            return self.finish(sender, id, Err("permissions.request may only be called in response to a user gesture.".to_owned()));
        }
        if self.refused.get(&install_id).is_some_and(|at| env.now.duration_since(*at) < REFUSED_PAUSE) {
            return self.finish(sender, id, Err("permissions.request: the user just refused; ask again later.".to_owned()));
        }
        if servers.iter().filter_map(|s| servers::server(s)).any(|u| (env.locked)(&u)) {
            return self.finish(sender, id, Err("permissions.request: a server at Lockdown cannot be granted.".to_owned()));
        }
        if self.pending.values().any(|r| r.sender.install_id == install_id && matches!(r.what, Pending::Servers(_))) {
            return self.finish(sender, id, Err("permissions.request: another request of this extension is waiting for the user.".to_owned()));
        }
        match self.pend(sender, id, Pending::Servers(servers.clone()), env.now) {
            Ok(request) => {
                self.gesture.remove(&install_id);
                vec![Out::AskServers { install_id, request, servers }]
            }
            Err(e) => self.finish(sender, id, Err(e)),
        }
    }

    /// The install's waiting requests end unanswered, each answered as refused.
    pub(super) fn end_server_requests(&mut self, install_id: &str) -> Vec<Out> {
        let ended: Vec<u64> =
            self.pending.iter().filter(|(_, r)| r.sender.install_id == install_id && matches!(r.what, Pending::Servers(_))).map(|(id, _)| *id).collect();
        ended
            .into_iter()
            .flat_map(|request| {
                let r = self.pending.remove(&request);
                let reply = r.map(|r| self.finish(&r.sender, r.id, Ok((false.into(), Vec::new())))).unwrap_or_default();
                [reply, vec![Out::EndAskServers(request)]].concat()
            })
            .collect()
    }

    /// The user answered an `Out::AskServers` at `now`: on yes its servers are stored as granted.
    pub fn servers_answered(&mut self, request: u64, allow: bool, store: &Store, now: std::time::Instant) -> Vec<Out> {
        if !matches!(self.pending.get(&request).map(|r| &r.what), Some(Pending::Servers(_))) {
            return Vec::new();
        }
        let Some(r) = self.pending.remove(&request) else { return Vec::new() };
        let Pending::Servers(servers) = &r.what else { return Vec::new() };
        let install_id = r.sender.install_id.clone();
        if !allow {
            self.refused.insert(install_id, now);
            return self.finish(&r.sender, r.id, Ok((false.into(), Vec::new())));
        }
        let mut added = Vec::new();
        let stored = servers
            .iter()
            .try_for_each(|s| store.set_extension_page_origin(self.profile, &install_id, s, true).map(|new| added.extend(new.then(|| s.clone()))));
        let done = stored.map_err(|e| e.to_string()).map(|()| (true.into(), self.servers_event(&install_id, true, &added)));
        self.finish(&r.sender, r.id, done)
    }

    /// `permissions.onAdded` or `onRemoved` for `servers` to the install's open pages, after the
    /// shell hears `Out::ServersChanged`.
    pub fn servers_event(&self, install_id: &str, added: bool, servers: &[String]) -> Vec<Out> {
        if servers.is_empty() {
            return Vec::new();
        }
        let name = if added { "permissions.onAdded" } else { "permissions.onRemoved" };
        let origins: Vec<String> = servers.iter().map(|s| servers::shown(s)).collect();
        let json = json!({"event": name, "args": [{"permissions": [], "origins": origins}]}).to_string();
        let mut out = vec![Out::ServersChanged(install_id.to_owned())];
        out.extend(self.to_ready_pages(install_id, &json));
        out
    }
}

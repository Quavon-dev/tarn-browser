// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `chrome.offscreen`: one hidden document of an install, a file of its own package served and
//! isolated like its background page, which can only send and receive the install's messages.

use std::time::Instant;

use engine::tarn_ext::PageKind;
use serde_json::Value;

use super::{Env, From, Out, REPLY_TIMEOUT, Router, Sender};
use url::Url;

use crate::tarn_ext::resources;

const REASONS: &[&str] = &[
    "TESTING",
    "AUDIO_PLAYBACK",
    "IFRAME_SCRIPTING",
    "DOM_SCRAPING",
    "BLOBS",
    "DOM_PARSER",
    "USER_MEDIA",
    "DISPLAY_MEDIA",
    "WEB_RTC",
    "CLIPBOARD",
    "LOCAL_STORAGE",
    "WORKERS",
    "BATTERY_STATUS",
    "MATCH_MEDIA",
    "GEOLOCATION",
];
const MAX_TAIL: usize = 256;
const MAX_JUSTIFICATION: usize = 1024;

/// The document an install asked for. Until the page reports ready, the call that created it waits.
pub(super) struct Doc {
    pub(super) path: String,
    waiting: Option<(From, u64)>,
    deadline: Instant,
}

impl Router {
    /// The package path, with its query and fragment, of the install's offscreen document.
    pub fn offscreen_path(&self, install_id: &str) -> Option<&str> {
        self.offscreen.get(install_id).map(|d| d.path.as_str())
    }

    pub(super) fn offscreen_call(&mut self, sender: &Sender, id: Option<u64>, call: &str, arg: &Value, env: &Env) -> Vec<Out> {
        let install_id = sender.install_id.as_str();
        let done = match call {
            "offscreen.createDocument" => return self.offscreen_create(sender, id, arg, env),
            "offscreen.hasDocument" => Ok((self.offscreen.contains_key(install_id).into(), Vec::new())),
            "offscreen.closeDocument" if !self.offscreen.contains_key(install_id) => Err("No current offscreen document.".to_owned()),
            "offscreen.closeDocument" => {
                let mut out = vec![Out::ClosePage(install_id.to_owned(), PageKind::Offscreen)];
                out.extend(self.page_closed(install_id, PageKind::Offscreen, env));
                Ok((Value::Null, out))
            }
            other => Err(format!("{other} {}", super::extras::UNSUPPORTED)),
        };
        self.finish(sender, id, done)
    }

    fn offscreen_create(&mut self, sender: &Sender, id: Option<u64>, arg: &Value, env: &Env) -> Vec<Out> {
        match self.offscreen_new(&sender.install_id, arg, env) {
            Ok(doc) => {
                let install_id = sender.install_id.clone();
                self.offscreen.insert(install_id.clone(), Doc { waiting: id.map(|id| (sender.from, id)), ..doc });
                vec![Out::StartOffscreen(install_id)]
            }
            Err(e) => self.finish(sender, id, Err(e)),
        }
    }

    fn offscreen_new(&mut self, install_id: &str, arg: &Value, env: &Env) -> Result<Doc, String> {
        let map = arg.as_object().ok_or("offscreen.createDocument: the parameters must be an object.")?;
        if let Some(key) = map.keys().find(|k| !["url", "reasons", "justification"].contains(&k.as_str())) {
            return Err(format!("offscreen.createDocument: \"{key}\" is not a parameter."));
        }
        let reasons = map.get("reasons").and_then(Value::as_array).filter(|r| !r.is_empty() && r.len() <= REASONS.len());
        if !reasons.is_some_and(|r| r.iter().all(|r| r.as_str().is_some_and(|r| REASONS.contains(&r)))) {
            return Err("offscreen.createDocument: \"reasons\" must list known reasons.".to_owned());
        }
        if !map.get("justification").and_then(Value::as_str).is_some_and(|j| !j.trim().is_empty() && j.len() <= MAX_JUSTIFICATION) {
            return Err("offscreen.createDocument: \"justification\" must be text.".to_owned());
        }
        let url = map.get("url").and_then(Value::as_str).ok_or("offscreen.createDocument: \"url\" must name a file of the package.")?;
        let installed = self.installs.get(install_id).ok_or("The extension is not running.")?;
        let base = Url::parse(&resources::base_url(&installed.origin_id)).map_err(|e| e.to_string())?;
        let url = base.join(url).ok().filter(|u| u.scheme() == base.scheme() && u.host() == base.host());
        let path = url.and_then(|u| {
            let tail = format!("{}{}", u.query().map(|q| format!("?{q}")).unwrap_or_default(), u.fragment().map(|f| format!("#{f}")).unwrap_or_default());
            let file = resources::file_of(&u).filter(|f| tail.len() <= MAX_TAIL && resources::is_file_inside(&installed.dir, f))?;
            Some(format!("{file}{tail}"))
        });
        let path = path.ok_or("offscreen.createDocument: \"url\" must name a file of the package.")?;
        if self.offscreen.contains_key(install_id) {
            return Err("Only a single offscreen document may be created.".to_owned());
        }
        self.may_navigate(install_id, "offscreen.createDocument", env.now)?;
        Ok(Doc { path, waiting: None, deadline: env.now + REPLY_TIMEOUT })
    }

    /// The document's page reported ready: the call that created it is answered.
    pub(super) fn offscreen_ready(&mut self, install_id: &str) -> Vec<Out> {
        let Some((from, request)) = self.offscreen.get_mut(install_id).and_then(|d| d.waiting.take()) else { return Vec::new() };
        vec![self.reply(&Sender { install_id: install_id.to_owned(), from, origin: None }, request, Ok(Value::Null))]
    }

    /// The document's page closed, or never started: the install has none, and a call still
    /// waiting for it fails.
    pub(super) fn offscreen_gone(&mut self, install_id: &str) -> Vec<Out> {
        let Some(Doc { waiting: Some((from, request)), .. }) = self.offscreen.remove(install_id) else { return Vec::new() };
        let to = Sender { install_id: install_id.to_owned(), from, origin: None };
        vec![self.reply(&to, request, Err("The offscreen document did not load.".to_owned()))]
    }

    pub(super) fn offscreen_expired(&mut self, env: &Env) -> Vec<Out> {
        let due: Vec<String> = self.offscreen.iter().filter(|(_, d)| d.waiting.is_some() && d.deadline <= env.now).map(|(i, _)| i.clone()).collect();
        let mut out = Vec::new();
        for install_id in due {
            out.push(Out::ClosePage(install_id.clone(), PageKind::Offscreen));
            out.extend(self.page_closed(&install_id, PageKind::Offscreen, env));
        }
        out
    }
}

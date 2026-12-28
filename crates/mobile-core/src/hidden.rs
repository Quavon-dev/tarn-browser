// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The views pages load in out of sight, one page after another: Browse for Me's (S40) and the live
//! clips' (S35). Neither shows, downloads or answers a question with yes.

use browser_core::browse::PAGE_TIMEOUT_MS;
use serde_json::{Value, json};
use store::Id;
use url::Url;

use crate::shell::ProfileProps;

/// The view as the shell holds it.
pub(crate) struct Hidden {
    pub name: String,
    pub born: u64,
    pub store: String,
    pub load: Value,
    pub props: ProfileProps,
}

pub(crate) type Commands = Vec<(&'static str, Value)>;

/// One view's run and the page it reads.
pub(crate) struct Run {
    pub ticket: u64,
    pub profile: Id,
    store: String,
    /// The page each load is judged as a pop-up of.
    pub opener: String,
    /// The page being read, which its timer belongs to, and whether that timer still has to start.
    pub page: u64,
    timed: bool,
    url: String,
    seq: u64,
    asked: Option<u64>,
    pub title: String,
}

/// What a report of the view means for its run.
pub(crate) enum Seen {
    Nothing,
    /// The page stands at this address and may be read.
    Shown(Url),
    /// What was asked of the page came.
    Answered,
    /// The view is made anew and loads this.
    Again(Url),
    Failed,
}

/// The refusal of a question a hidden page asks.
pub(crate) fn refusal(event: &str, data: &Value) -> Option<Commands> {
    (event == "prompt").then(|| data["id"].as_u64().map(|id| ("answer", json!({ "id": id, "accept": false }))).into_iter().collect())
}

impl Run {
    pub fn new(ticket: u64, profile: Id, store: String, opener: String) -> Run {
        Run { ticket, profile, store, opener, page: 0, timed: false, url: String::new(), seq: 0, asked: None, title: String::new() }
    }

    pub fn is(&self, prefix: &str, name: &str) -> bool {
        name.strip_prefix(prefix).and_then(|n| n.parse().ok()) == Some(self.ticket)
    }

    pub fn turn(&mut self) {
        self.page += 1;
        self.timed = false;
    }

    pub fn load(&mut self, url: &Url, seq: u64) {
        (self.url, self.seq, self.asked) = (url.to_string(), seq, None);
        self.title.clear();
    }

    pub fn ask(&mut self, seq: u64) {
        self.asked = Some(seq);
    }

    /// The timer of a page whose load just began, which comes back as `call` with the run and the page.
    pub fn timer(&mut self, mut call: Value) -> Option<Value> {
        if std::mem::replace(&mut self.timed, true) {
            return None;
        }
        (call["run"], call["page"]) = (json!(self.ticket), json!(self.page));
        Some(json!({ "do": "later", "ms": PAGE_TIMEOUT_MS, "call": call }))
    }

    /// Whether `call` is the timer of the page being read.
    pub fn late(&self, call: &Value) -> bool {
        call["run"] == self.ticket && call["page"] == self.page
    }

    pub fn seen(&mut self, event: &str, data: &Value, answers: &[&str]) -> Seen {
        let text = |name: &str| data[name].as_str().unwrap_or_default();
        let waiting = self.asked.is_none();
        match event {
            "title" => {
                text("title").clone_into(&mut self.title);
                Seen::Nothing
            }
            "finished" if waiting => Url::parse(text("url")).map_or(Seen::Nothing, |shown| {
                text("title").clone_into(&mut self.title);
                Seen::Shown(shown)
            }),
            _ if answers.contains(&event) && !waiting && data["seq"].as_u64() == self.asked => Seen::Answered,
            "blocked" if waiting && text("reason") == "rebuild" => Url::parse(text("url")).or_else(|_| Url::parse(&self.url)).map_or(Seen::Failed, Seen::Again),
            "failed" | "crashed" if waiting => Seen::Failed,
            "blocked" if waiting && data["popup"] != true => Seen::Failed,
            _ => Seen::Nothing,
        }
    }

    pub fn view(&self, prefix: &str, props: ProfileProps) -> Hidden {
        Hidden {
            name: format!("{prefix}{}", self.ticket),
            born: self.ticket,
            store: self.store.clone(),
            load: json!({ "url": self.url, "seq": self.seq, "opener": self.opener }),
            props,
        }
    }
}

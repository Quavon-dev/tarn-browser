// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The menu of a link or picture held in a page. The page's view makes the entries and runs the one
//! chosen, so its own checks of what a link may open stay with it; here they become rows to draw.

use browser_core::link_status;
use browser_core::text::bounded_title;
use serde_json::{Value, json};

const MOST: usize = 100;

pub(crate) struct Held {
    pub view: String,
    id: u64,
    at: [f64; 2],
    link: Option<String>,
    acts: Vec<Value>,
}

impl Held {
    pub fn new(view: &str, data: &Value) -> Option<Held> {
        let id = data["id"].as_u64()?;
        let acts = acts(view, id, &data["items"], true);
        let at = ["x", "y"].map(|side| data[side].as_f64().unwrap_or_default());
        (!acts.is_empty()).then(|| Held { view: view.to_owned(), id, at, link: data["link"].as_str().and_then(link_status::text), acts })
    }

    pub fn shown(&self) -> Value {
        let [x, y] = self.at;
        let host = self.link.as_deref().map(|link| link_status::split(link).0);
        json!({ "view": self.view, "x": x, "y": y, "link": self.link, "host": host, "acts": self.acts, "close": { "do": "heldClose" } })
    }

    /// What the view is told to run, if `call` names an entry of this menu.
    pub fn pick(&self, call: &Value) -> Option<Value> {
        let mine = call["view"] == self.view && call["id"] == self.id;
        let at = call["at"].as_u64().filter(|_| mine)?;
        Some(json!({ "do": "command", "view": self.view, "name": "heldPick", "args": { "id": self.id, "at": at } }))
    }
}

fn acts(view: &str, id: u64, items: &Value, nests: bool) -> Vec<Value> {
    let act = |item: &Value| {
        let label = bounded_title(item["label"].as_str()?);
        if item["items"].is_array() {
            return nests.then(|| json!({ "label": label, "acts": acts(view, id, &item["items"], false) }));
        }
        let call = json!({ "do": "heldPick", "view": view, "id": id, "at": item["at"].as_u64()? });
        Some(json!({ "label": label, "enabled": item["enabled"] == true, "on": item["on"].as_bool(), "call": call }))
    };
    items.as_array().into_iter().flatten().take(MOST).filter_map(act).collect()
}

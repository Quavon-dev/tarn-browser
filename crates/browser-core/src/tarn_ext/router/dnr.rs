// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `declarativeNetRequest` for an install's own pages: which static rule files are on, and the
//! dynamic rules (kept in the store) and session rules (kept in memory) it adds. Every rule goes
//! through `shield::dnr`, and the static, dynamic and session rules count against one set of caps.

use std::path::Path;

use serde_json::{Value, json};
use shield::dnr::{MAX_FILE_BYTES, MAX_FILES, MAX_RULES, Rules};
use store::Store;

use super::{Env, Out, Router, Sender};
use crate::tarn_ext::resources::read_inside;

pub(super) struct Dnr {
    rulesets: Vec<(String, String, bool)>,
    enabled: Vec<String>,
    fixed: Rules,
    dynamic: Vec<Value>,
    session: Vec<Value>,
    all: Rules,
    /// The package tree the stored `enabled` list belongs to.
    tree: String,
    /// The stored enabled rulesets, or dynamic rules, could not be read back, so no call may write over them.
    enabled_unread: bool,
    dynamic_unread: bool,
}

impl Dnr {
    pub(super) fn new(rulesets: Vec<(String, String, bool)>, fixed: Rules) -> Self {
        let enabled = rulesets.iter().filter(|r| r.2).map(|r| r.0.clone()).collect();
        Dnr {
            rulesets,
            enabled,
            all: fixed.clone(),
            fixed,
            dynamic: Vec::new(),
            session: Vec::new(),
            tree: String::new(),
            enabled_unread: false,
            dynamic_unread: false,
        }
    }

    fn combined(fixed: &Rules, dynamic: &[Value], session: &[Value]) -> Result<Rules, String> {
        if bytes(dynamic) > MAX_FILE_BYTES || bytes(session) > MAX_FILE_BYTES || bytes(dynamic) + bytes(session) > MAX_FILE_BYTES {
            return Err("the rules are larger than 4 MiB".to_owned());
        }
        let run_time: Vec<Value> = dynamic.iter().chain(session).cloned().collect();
        fixed.merge(&shield::dnr::compile_rules(&run_time)?)
    }

    fn enabled_rules(&self, dir: &Path, ids: &[String]) -> Result<(Vec<String>, Rules), String> {
        let wanted: Vec<&(String, String, bool)> = self.rulesets.iter().filter(|r| ids.contains(&r.0)).collect();
        if wanted.len() > MAX_FILES {
            return Err(format!("at most {MAX_FILES} rulesets may be enabled"));
        }
        let mut files = Vec::new();
        for (id, path, _) in &wanted {
            files.push(read_inside(dir, path, MAX_FILE_BYTES as u64).ok_or_else(|| format!("the ruleset \"{id}\" is missing or larger than 4 MiB"))?);
        }
        let fixed = shield::dnr::compile(&files.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
        Ok((wanted.into_iter().map(|r| r.0.clone()).collect(), fixed))
    }
}

const UNREAD: &str = "the rules this extension stored could not be read, so they are left as they are";

fn bytes(rules: &[Value]) -> usize {
    serde_json::to_string(rules).map_or(usize::MAX, |s| s.len())
}

fn rule_id(rule: &Value) -> Option<i64> {
    rule.get("id").and_then(Value::as_i64)
}

fn id_list<T>(arg: &Value, key: &str, read: impl Fn(&Value) -> Option<T>) -> Result<Vec<T>, String> {
    match arg.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => list.iter().map(|v| read(v).ok_or_else(|| format!("\"{key}\" has an entry of the wrong type"))).collect(),
        Some(_) => Err(format!("\"{key}\" must be a list")),
    }
}

fn only(arg: &Value, allowed: &[&str]) -> Result<(), String> {
    match arg.as_object().and_then(|o| o.keys().find(|k| !allowed.contains(&k.as_str()))) {
        Some(key) => Err(format!("\"{key}\" is not a property of the options")),
        None => Ok(()),
    }
}

impl Router {
    pub(super) fn add_dnr(&mut self, install_id: &str, rulesets: &[(String, String, bool)], fixed: &Rules) {
        self.dnr.insert(install_id.to_owned(), Dnr::new(rulesets.to_vec(), fixed.clone()));
    }

    /// The state the install's `declarativeNetRequest` calls stored, put back at load. The enabled
    /// rulesets come back only for the package tree they were chosen for; a new version starts from
    /// its manifest. Stored dynamic rules are always kept, though they stay out of the list while
    /// they do not fit with the static rules, until a call makes room.
    pub fn load_dnr(&mut self, install_id: &str, store: &Store, tree: &str) {
        let (Some(dir), Some(d)) = (self.installs.get(install_id).map(|i| i.dir.clone()), self.dnr.get_mut(install_id)) else { return };
        d.tree = tree.to_owned();
        let Ok(items) = store.extension_storage(self.profile, &Store::rules_key(install_id)) else {
            (d.enabled_unread, d.dynamic_unread) = (true, true);
            return;
        };
        let parsed = |key: &str| items.iter().find(|(k, _)| k == key).map(|(_, v)| serde_json::from_str::<Value>(v).ok());
        match parsed("enabled") {
            Some(Some(e)) if e["tree"] == tree => {
                let ids: Option<Vec<String>> = e["ids"].as_array().and_then(|a| a.iter().map(|v| v.as_str().map(str::to_owned)).collect());
                match ids.map(|ids| d.enabled_rules(&dir, &ids)) {
                    Some(Ok((enabled, fixed))) => (d.enabled, d.fixed) = (enabled, fixed),
                    _ => d.enabled_unread = true,
                }
            }
            Some(None) => d.enabled_unread = true,
            _ => {}
        }
        match parsed("dynamic") {
            Some(Some(Value::Array(dynamic))) => d.dynamic = dynamic,
            Some(_) => d.dynamic_unread = true,
            None => {}
        }
        d.all = Dnr::combined(&d.fixed, &d.dynamic, &d.session).unwrap_or_else(|_| d.fixed.clone());
    }

    /// The install's static, dynamic and session rules as one set.
    pub fn dnr_rules(&self, install_id: &str) -> Option<Rules> {
        self.dnr.get(install_id).map(|d| d.all.clone())
    }

    pub(super) fn dnr_call(&mut self, sender: &Sender, id: Option<u64>, call: &str, arg: &Value, env: &Env) -> Vec<Out> {
        let done = self.dnr_op(&sender.install_id, call, arg, env).map_err(|e| format!("{call}: {e}"));
        let mut out = self.finish(sender, id, done);
        let reply = out.iter().rposition(|o| matches!(o, Out::Post { .. }));
        if let (Some(at), Some(reply)) = (out.iter().position(|o| matches!(o, Out::RulesChanged(..))), reply) {
            let held = out.remove(reply);
            if let Out::RulesChanged(_, slot) = &mut out[at] {
                *slot = Some(Box::new(held));
            }
        }
        out
    }

    fn dnr_op(&mut self, install_id: &str, call: &str, arg: &Value, env: &Env) -> Result<(Value, Vec<Out>), String> {
        let (profile, key) = (self.profile, Store::rules_key(install_id));
        let dir = self.installs.get(install_id).map(|i| i.dir.clone()).ok_or("the extension is not running")?;
        let d = self.dnr.get_mut(install_id).ok_or("it is not available here")?;
        let keep = |item: &str, value: &Value| -> Result<(), String> {
            let text = value.to_string();
            if text.len() > MAX_FILE_BYTES {
                return Err("the rules are larger than 4 MiB".to_owned());
            }
            env.store.map_or(Ok(()), |s| s.change_extension_storage(profile, &key, &[(item.to_owned(), Some(text))]).map_err(|e| e.to_string()))
        };
        let session = match call.strip_prefix("declarativeNetRequest.").unwrap_or_default() {
            "getEnabledRulesets" => return Ok((json!(d.enabled), Vec::new())),
            "getAvailableStaticRuleCount" => return Ok((MAX_RULES.saturating_sub(d.fixed.len()).into(), Vec::new())),
            "isRegexSupported" => {
                only(arg, &["regex", "isCaseSensitive", "requireCapturing"])?;
                let supported = arg.get("regex").and_then(Value::as_str).ok_or("\"regex\" must be text")?;
                let verdict =
                    if shield::dnr::regex_supported(supported) { json!({"isSupported": true}) } else { json!({"isSupported": false, "reason": "syntaxError"}) };
                return Ok((verdict, Vec::new()));
            }
            "getDynamicRules" | "getSessionRules" => {
                only(arg, &["ruleIds"])?;
                let wanted = id_list(arg, "ruleIds", Value::as_i64)?;
                let kept = if call.ends_with("SessionRules") { &d.session } else { &d.dynamic };
                return Ok((kept.iter().filter(|r| wanted.is_empty() || rule_id(r).is_some_and(|id| wanted.contains(&id))).cloned().collect(), Vec::new()));
            }
            "updateEnabledRulesets" if d.enabled_unread => return Err(UNREAD.to_owned()),
            "updateDynamicRules" if d.dynamic_unread => return Err(UNREAD.to_owned()),
            "updateEnabledRulesets" => {
                only(arg, &["enableRulesetIds", "disableRulesetIds"])?;
                let (enable, disable) = (
                    id_list(arg, "enableRulesetIds", |v| v.as_str().map(str::to_owned))?,
                    id_list(arg, "disableRulesetIds", |v| v.as_str().map(str::to_owned))?,
                );
                if let Some(id) = enable.iter().chain(&disable).find(|id| !d.rulesets.iter().any(|r| r.0 == **id)) {
                    return Err(format!("the ruleset \"{id}\" does not exist"));
                }
                let mut ids: Vec<String> = d.enabled.iter().filter(|id| !disable.contains(id)).cloned().collect();
                ids.extend(enable);
                let (enabled, fixed) = d.enabled_rules(&dir, &ids)?;
                let all = Dnr::combined(&fixed, &d.dynamic, &d.session)?;
                keep("enabled", &json!({"tree": d.tree, "ids": enabled}))?;
                (d.enabled, d.fixed, d.all) = (enabled, fixed, all);
                return Ok((Value::Null, vec![Out::RulesChanged(install_id.to_owned(), None)]));
            }
            "updateDynamicRules" | "updateSessionRules" => call.ends_with("SessionRules"),
            "getMatchedRules" => return Err(format!("it {}", super::extras::UNSUPPORTED)),
            _ => return Err("it is not available here".to_owned()),
        };
        only(arg, &["addRules", "removeRuleIds"])?;
        let remove = id_list(arg, "removeRuleIds", Value::as_i64)?;
        let add = id_list(arg, "addRules", |v| v.is_object().then(|| v.clone()))?;
        let removing_only = add.is_empty();
        let mut next: Vec<Value> =
            if session { &d.session } else { &d.dynamic }.iter().filter(|r| !rule_id(r).is_some_and(|id| remove.contains(&id))).cloned().collect();
        for rule in add {
            if let Some(id) = rule_id(&rule).filter(|id| next.iter().any(|r| rule_id(r) == Some(*id))) {
                return Err(format!("rule with id {id} does not have a unique ID"));
            }
            next.push(rule);
        }
        let all = if session { Dnr::combined(&d.fixed, &d.dynamic, &next) } else { Dnr::combined(&d.fixed, &next, &d.session) };
        let all = match all {
            Ok(all) => all,
            Err(_) if removing_only => d.fixed.clone(),
            Err(e) => return Err(e),
        };
        if session {
            d.session = next;
        } else {
            keep("dynamic", &Value::Array(next.clone()))?;
            d.dynamic = next;
        }
        d.all = all;
        Ok((Value::Null, vec![Out::RulesChanged(install_id.to_owned(), None)]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_and_combined_rules_are_bounded_in_bytes_before_they_are_checked() {
        let pad = |n: usize| vec![json!({"pad": "x".repeat(150_000)}); n];
        let none = Rules::default();
        assert!(Dnr::combined(&none, &[], &pad(30)).unwrap_err().contains("4 MiB"), "a session set over 4 MiB");
        assert!(Dnr::combined(&none, &pad(15), &pad(15)).unwrap_err().contains("4 MiB"), "dynamic and session together");
        assert!(!Dnr::combined(&none, &pad(1), &pad(1)).unwrap_err().contains("4 MiB"), "under it, the rules themselves are checked");
    }
}

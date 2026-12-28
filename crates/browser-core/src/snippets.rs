// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Per-profile text snippets (`store::Snippet`). Typing `;name` in a shell field (address or
//! command bar) puts the snippet there; the page gets one only through the explicit Insert
//! Snippet command, which types it into the focused field with `engine::page_scripts::
//! insert_text_script`. No world of the page listens for keys.

use std::rc::Rc;

use store::{Id, Snippet, Store};

use crate::{Core, WebsiteData};

pub use store::{MAX_SNIPPET, MAX_SNIPPET_NAME, valid_snippet_name as valid_name};

/// What starts a snippet's name in a shell field.
pub const PREFIX: char = ';';

/// What the Snippets page says about snippets, on every client.
pub const NOTE: &str = "Type ;name in the address or command bar to put a snippet there. Insert Snippet\u{2026} types one into the focused field of the page.";
/// The hint under a snippet's name field.
pub const NAME_RULE: &str = "Lowercase letters, digits, - and _, up to 32.";
/// The notice when Insert Snippet found no text field with the focus.
pub const NO_FIELD: &str = "Click a text field on the page first";
pub const NO_FIELD_TOUCH: &str = "Tap a text field on the page first";
/// The notice when Insert Snippet runs on a Lockdown page, where no script of Tarn's runs.
pub const NO_INSERT: &str = "Snippets cannot be typed into a Lockdown page";
pub const NO_ANSWER_INSERT: &str = "Answers cannot be typed into a Lockdown page";
/// The notice when the tab left the page Insert Snippet opened on before a snippet was picked.
pub const PAGE_CHANGED: &str = "The page changed, so the snippet was not typed";
/// What a private space or burner tab shows in place of snippets.
pub const PRIVATE: &str = "Snippets belong to a profile. Edit them outside a private space.";
/// What Insert Snippet lists when the profile has none.
pub const EMPTY: &str = "No snippets yet. Add them in Snippets, in the Library or the command bar.";
/// Settings' switch for `;name` in the address and command bar, on every client.
pub const EXPAND: crate::prefs::Switch = crate::prefs::Switch { key: "snippet_expand", default: true };
pub const EXPAND_NOTE: &str = "Off, ;name stays as you typed it; Insert Snippet\u{2026} still works.";
pub const NO_MATCH: &str = "No snippets match.";

/// `text` with a trailing `;name` replaced by that snippet's body on one line, when `name` is one
/// of `snippets` and the `;` starts the text or follows white space; `None` otherwise.
pub fn expand(text: &str, snippets: &[Snippet]) -> Option<String> {
    let at = text.rfind(PREFIX)?;
    let (before, name) = (&text[..at], &text[at + 1..]);
    if !before.chars().next_back().is_none_or(char::is_whitespace) {
        return None;
    }
    let snippet = snippets.iter().find(|s| s.name == name)?;
    Some(format!("{before}{}", one_line(&snippet.body)))
}

/// Line breaks and tabs as spaces, for a one-line shell field.
pub fn one_line(body: &str) -> String {
    body.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ")
}

/// The snippets Insert Snippet lists for `query`: names starting with it first, then names and
/// bodies containing it, without case.
pub fn matching<'a>(query: &str, snippets: &'a [Snippet]) -> Vec<&'a Snippet> {
    let query = query.trim().trim_start_matches(PREFIX).to_lowercase();
    let mut found: Vec<(bool, &Snippet)> = snippets
        .iter()
        .filter_map(|s| {
            let starts = s.name.starts_with(&query);
            (starts || s.name.contains(&query) || s.body.to_lowercase().contains(&query)).then_some((!starts, s))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    found.into_iter().map(|(_, s)| s).collect()
}

/// Saves a new snippet, or the profile's snippet `id` under a name that may be new; what to tell the
/// user when it cannot. Another snippet's name is refused rather than its text replaced.
pub fn save(store: &Store, profile: Id, id: Option<Id>, name: &str, body: &str) -> Result<Snippet, String> {
    let name = name.trim();
    if !valid_name(name) {
        return Err(NAME_RULE.into());
    }
    if body.trim().is_empty() {
        return Err("Write the text the snippet inserts.".into());
    }
    let all = store.snippets(profile).map_err(|e| e.to_string())?;
    if all.iter().any(|s| s.name == name && Some(s.id) != id) {
        return Err(format!("There is already a snippet named {name}."));
    }
    let saved = store.save_snippet(profile, name, body).map_err(|_| format!("A snippet holds up to {} KB.", MAX_SNIPPET / 1024))?;
    if let Some(old) = id.filter(|old| *old != saved.id) {
        store.delete_snippet(profile, old).ok();
    }
    Ok(saved)
}

/// The first line of `body`, cut for a list row.
pub fn preview(body: &str) -> String {
    crate::text::bounded_title(crate::notes::first_line(body))
}

/// Whether `insert_text_script` typed the text: it answers "1" when a field had the focus.
pub fn inserted(answer: &str) -> bool {
    answer == "1"
}

/// A snippet being added (`was` none) or edited.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub was: Option<(Id, String)>,
    pub name: String,
    pub body: String,
}

impl Draft {
    /// Saves the draft for `profile` among `existing`; the message to show when it cannot.
    pub fn save(&self, store: &Store, profile: Id, existing: &[Snippet]) -> Result<(), String> {
        let name = self.name.trim();
        if !valid_name(name) {
            return Err(NAME_RULE.into());
        }
        if self.body.trim().is_empty() {
            return Err("A snippet needs some text.".into());
        }
        if self.body.len() > MAX_SNIPPET {
            return Err(format!("A snippet holds up to {} KB.", MAX_SNIPPET / 1024));
        }
        let renamed = self.was.as_ref().filter(|(_, old)| old != name);
        if (self.was.is_none() || renamed.is_some()) && existing.iter().any(|s| s.name == name) {
            return Err(format!("A snippet named {name} already exists."));
        }
        store.save_snippet(profile, name, &self.body).map_err(|_| "The snippet could not be saved.".to_owned())?;
        if let Some((id, _)) = renamed {
            store.delete_snippet(profile, *id).ok();
        }
        Ok(())
    }
}

impl<D: WebsiteData> Core<D> {
    /// The snippets of `profile` (private, id), read once until `snippets_changed`, which an
    /// edit, `reset_profile_data` and each shell's profile deletion call; none for a private
    /// space or no profile.
    pub fn snippets(&self, profile: Option<(bool, Id)>) -> Rc<Vec<Snippet>> {
        let Some((false, profile)) = profile else { return Rc::default() };
        let mut cache = self.snippets.borrow_mut();
        match &*cache {
            Some((cached, list)) if *cached == profile => list.clone(),
            _ => {
                let list = Rc::new(self.disk.snippets(profile).unwrap_or_default());
                *cache = Some((profile, list.clone()));
                list
            }
        }
    }

    pub fn snippets_changed(&self) {
        self.snippets.borrow_mut().take();
    }

    /// A shell field's `text` with a trailing `;name` of `profile`'s snippets expanded, while
    /// Settings' `EXPAND` switch is on.
    pub fn expand_snippet(&self, profile: Option<(bool, Id)>, text: &str) -> Option<String> {
        EXPAND.on(&self.disk).then(|| expand(text, &self.snippets(profile))).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_save_checked_and_a_rename_replaces_the_old_name() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let profile = store.create_profile("P", "u1", false).unwrap().id;
        let draft = |was: Option<(Id, String)>, name: &str, body: &str| Draft { was, name: name.into(), body: body.into() };
        assert_eq!(draft(None, ";sig", "x").save(&store, profile, &[]), Err(NAME_RULE.into()));
        assert!(draft(None, "sig", "  ").save(&store, profile, &[]).is_err());
        assert!(draft(None, "sig", &"a".repeat(MAX_SNIPPET + 1)).save(&store, profile, &[]).is_err());
        assert_eq!(draft(None, "sig", "Best, Ada").save(&store, profile, &[]), Ok(()));
        let saved = store.snippets(profile).unwrap();
        assert!(draft(None, "sig", "again").save(&store, profile, &saved).is_err(), "a new snippet does not replace one");
        let id = saved[0].id;
        assert_eq!(draft(Some((id, "sig".into())), "sign", "Best, Ada L").save(&store, profile, &saved), Ok(()));
        let after = store.snippets(profile).unwrap();
        assert_eq!(after.iter().map(|s| (s.name.as_str(), s.body.as_str())).collect::<Vec<_>>(), [("sign", "Best, Ada L")]);
        assert_eq!(draft(Some((after[0].id, "sign".into())), "sign", "Edited").save(&store, profile, &after), Ok(()));
        assert_eq!(store.snippets(profile).unwrap()[0].body, "Edited");
    }

    #[test]
    fn the_cached_snippets_go_with_a_reset_of_the_profiles_data() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0).id;
        core.disk.save_snippet(p, "sig", "Ada").unwrap();
        assert_eq!(core.snippets(Some((false, p))).len(), 1);
        assert!(core.snippets(Some((true, p))).is_empty(), "a private space has none");
        assert!(core.snippets(None).is_empty());
        core.disk.save_snippet(p, "addr", "Reef Road").unwrap();
        assert_eq!(core.snippets(Some((false, p))).len(), 1, "read once until a change is announced");
        core.reset_profile_data(false, p).unwrap();
        assert!(core.snippets(Some((false, p))).is_empty());
    }

    #[test]
    fn expansion_follows_the_settings_switch() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let id = core.disk.profiles().unwrap().remove(0).id;
        let p = Some((false, id));
        core.disk.save_snippet(id, "sig", "Ada").unwrap();
        assert_eq!(core.expand_snippet(p, "hi ;sig").as_deref(), Some("hi Ada"));
        assert!(EXPAND.set(&core.disk, false));
        assert_eq!(core.expand_snippet(p, "hi ;sig"), None);
    }

    #[test]
    fn saving_renames_in_place_and_never_replaces_another_snippet() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u", false).unwrap().id;
        let sig = save(&store, p, None, " sig ", "Ada").unwrap();
        let addr = save(&store, p, None, "addr", "Reef Road").unwrap();
        assert!(save(&store, p, None, "sig", "x").is_err());
        assert!(save(&store, p, Some(addr.id), "sig", "x").is_err());
        assert!(save(&store, p, None, "Bad Name", "x").is_err() && save(&store, p, None, "ok", " ").is_err());
        save(&store, p, Some(sig.id), "sign", "Ada L").unwrap();
        let names: Vec<_> = store.snippets(p).unwrap().into_iter().map(|s| (s.name, s.body)).collect();
        assert_eq!(names, [("addr".into(), "Reef Road".into()), ("sign".into(), "Ada L".to_owned())]);
    }

    fn snippet(name: &str, body: &str) -> Snippet {
        Snippet { id: 0, profile_id: 1, name: name.into(), body: body.into() }
    }

    #[test]
    fn a_trailing_name_after_a_space_expands_on_one_line() {
        let all = [snippet("sig", "Best,\r\nAda\tL"), snippet("gh", "github.com/tarn")];
        assert_eq!(expand(";gh", &all), Some("github.com/tarn".into()));
        assert_eq!(expand("see ;sig", &all), Some("see Best, Ada L".into()));
        assert_eq!(expand("a;gh", &all), None, "inside a word");
        assert_eq!(expand(";g", &all), None, "an unknown name");
        assert_eq!(expand(";gh ", &all), None, "only at the end");
        assert_eq!(expand("plain", &all), None);
        assert_eq!(expand(";", &all), None);
        assert_eq!(expand("é ;gh", &all), Some("é github.com/tarn".into()));
    }

    #[test]
    fn insert_snippet_lists_name_matches_first() {
        let all = [snippet("addr", "1 Reef Road"), snippet("reef", "Coral"), snippet("sig", "Reef team")];
        let names = |q| matching(q, &all).into_iter().map(|s| s.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("ree"), ["reef", "addr", "sig"]);
        assert_eq!(names(";si"), ["sig"]);
        assert_eq!(names(""), ["addr", "reef", "sig"]);
        assert!(names("zzz").is_empty());
        assert_eq!(preview("\n  \nfirst\nsecond"), "first");
        assert!(inserted("1") && !inserted("") && !inserted("true"));
        assert!(valid_name("sig") && !valid_name(";sig"));
    }
}

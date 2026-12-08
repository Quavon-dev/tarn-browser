// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `contextMenus`, `commands` and the content scripts `scripting` registers: the items and
//! scripts an install keeps here, checked as they arrive, and the events the shell raises for them.

use std::path::Path;
use std::time::Instant;

use engine::tarn_ext::{FrameId, MAX_MENU_SELECTION, MAX_MESSAGE_BYTES, MenuContext, MenuEntry, MenuGroup, MenuKind, PageKind, RunAt, RunFrames, ScriptRun};
use serde_json::{Map, Value, json};
use url::Url;

use super::{Env, From, Out, Router, Sender, TabId, TabInfo};
use crate::tarn_ext::manifest::{self, Command, Platform, package_path};
use crate::tarn_ext::patterns::Pattern;
use crate::tarn_ext::resources::read_inside;

pub const MAX_MENU_ITEMS: usize = 64;
pub const MAX_REGISTERED_BYTES: u64 = 8 << 20;
const MAX_PATTERNS: usize = 64;
const MAX_MENU_TITLE: usize = 256;
const CONTEXTS: &[&str] =
    &["all", "page", "frame", "selection", "link", "editable", "image", "video", "audio", "launcher", "browser_action", "page_action", "action"];
const MENU_KEYS: &[&str] = &["id", "parentId", "title", "type", "checked", "contexts", "documentUrlPatterns", "targetUrlPatterns", "enabled", "visible"];
const SCRIPT_KEYS: &[&str] = &["id", "matches", "excludeMatches", "js", "css", "allFrames", "runAt", "world", "persistAcrossSessions", "matchOriginAsFallback"];
pub const UNSUPPORTED: &str = "is not supported by Tarn yet.";
const EXECUTE_KEYS: &[&str] = &["target", "files", "func", "function", "args", "world", "injectImmediately"];
const CSS_KEYS: &[&str] = &["target", "css", "files", "origin"];
const TARGET_KEYS: &[&str] = &["tabId", "frameIds", "allFrames", "documentIds"];
/// How much of the package's scripts `executeScript` reads once to find a `func` in.
const MAX_SEARCHED: u64 = 16 << 20;
const NO_ACCESS: &str = "Cannot access contents of the page. Extension manifest must request permission to access the respective host.";
const FRAME_IDS: &str = "\"frameIds\" must list at most 64 frame ids.";
const MAX_FRAME_IDS: usize = 64;
const NOT_RUN: &str = "The script could not run in the tab's page.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunKind {
    Files,
    Func,
    Css,
}

/// A `scripting.executeScript`, `insertCSS` or `removeCSS` waiting for the engine's answer.
pub(super) struct Run {
    pub(super) install_id: String,
    pub(super) tab: TabId,
    /// Ended by the timeout; it keeps its slot until the engine answers or the tab closes.
    pub(super) replied: bool,
    reply_to: From,
    id: Option<u64>,
    kind: RunKind,
    deadline: Instant,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct MenuItem {
    id: Value,
    parent: Option<Value>,
    title: String,
    kind: MenuKind,
    checked: bool,
    contexts: Vec<String>,
    document: Vec<Pattern>,
    target: Vec<Pattern>,
    enabled: bool,
    visible: bool,
}

/// A content script `scripting.registerContentScripts` added, with its files read.
#[derive(Clone, Debug)]
pub struct Registered {
    pub id: String,
    pub script: manifest::ContentScript,
    pub sources: engine::tarn_ext::Script,
}

fn key(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn list_of(v: Option<&Value>, what: &str) -> Result<Option<Vec<String>>, String> {
    let Some(v) = v else { return Ok(None) };
    let list: Option<Vec<String>> = v.as_array().filter(|a| a.len() <= MAX_PATTERNS).and_then(|a| a.iter().map(|s| s.as_str().map(str::to_owned)).collect());
    list.map(Some).ok_or_else(|| format!("{what} must be a short list of text."))
}

fn patterns(v: Option<&Value>, what: &str) -> Result<Option<Vec<Pattern>>, String> {
    list_of(v, what)?.map(|l| l.iter().map(|p| Pattern::parse(p).map_err(|e| format!("{what}: {e}"))).collect()).transpose()
}

fn object<'a>(v: &'a Value, call: &str, allowed: &[&str]) -> Result<&'a Map<String, Value>, String> {
    let map = v.as_object().ok_or_else(|| format!("{call}: the properties must be an object."))?;
    match map.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) if k == "onclick" => Err(format!("{call}: \"onclick\" is handled by the extension itself; listen to contextMenus.onClicked.")),
        Some(k) => Err(format!("{call}: \"{k}\" {UNSUPPORTED}")),
        None => Ok(map),
    }
}

fn flag(map: &Map<String, Value>, name: &str) -> Result<Option<bool>, String> {
    map.get(name).map(|v| v.as_bool().ok_or_else(|| format!("\"{name}\" must be true or false."))).transpose()
}

impl MenuItem {
    fn new(id: Value, parent: Option<Value>) -> MenuItem {
        MenuItem {
            id,
            parent,
            title: String::new(),
            kind: MenuKind::Normal,
            checked: false,
            contexts: vec!["page".to_owned()],
            document: Vec::new(),
            target: Vec::new(),
            enabled: true,
            visible: true,
        }
    }

    /// The item as `contextMenus.create` properties, which `PageMenu::from_json` checks again.
    fn to_json(&self) -> Value {
        let kind = match self.kind {
            MenuKind::Normal => "normal",
            MenuKind::Checkbox => "checkbox",
            MenuKind::Radio => "radio",
            MenuKind::Separator => "separator",
        };
        let patterns = |list: &[Pattern]| -> Value { list.iter().map(Pattern::as_str).collect() };
        json!({
            "id": self.id, "parentId": self.parent, "title": self.title, "type": kind, "checked": self.checked, "contexts": self.contexts,
            "documentUrlPatterns": patterns(&self.document), "targetUrlPatterns": patterns(&self.target), "enabled": self.enabled, "visible": self.visible,
        })
    }

    /// Applies `props` to the item; the item is unchanged when one of them is invalid.
    fn apply(&mut self, props: &Map<String, Value>) -> Result<(), String> {
        let mut next = self.clone();
        if let Some(kind) = props.get("type") {
            next.kind = match kind.as_str() {
                Some("normal") => MenuKind::Normal,
                Some("checkbox") => MenuKind::Checkbox,
                Some("radio") => MenuKind::Radio,
                Some("separator") => MenuKind::Separator,
                _ => return Err("\"type\" must be normal, checkbox, radio or separator.".to_owned()),
            };
        }
        if let Some(title) = props.get("title") {
            let title = title.as_str().ok_or("\"title\" must be text.")?;
            next.title = crate::theme_fetch::shown(&title.chars().take(MAX_MENU_TITLE).collect::<String>());
        }
        if let Some(contexts) = list_of(props.get("contexts"), "contexts")? {
            if contexts.is_empty() || contexts.iter().any(|c| !CONTEXTS.contains(&c.as_str())) {
                return Err("\"contexts\" names an unknown context.".to_owned());
            }
            next.contexts = contexts;
        }
        if let Some(document) = patterns(props.get("documentUrlPatterns"), "documentUrlPatterns")? {
            next.document = document;
        }
        if let Some(target) = patterns(props.get("targetUrlPatterns"), "targetUrlPatterns")? {
            next.target = target;
        }
        next.checked = flag(props, "checked")?.unwrap_or(next.checked);
        next.enabled = flag(props, "enabled")?.unwrap_or(next.enabled);
        next.visible = flag(props, "visible")?.unwrap_or(next.visible);
        if next.kind != MenuKind::Separator && next.title.trim().is_empty() {
            return Err("A menu item needs a \"title\".".to_owned());
        }
        *self = next;
        Ok(())
    }

    /// Whether the item belongs in a menu opened at `ctx`: one of its contexts applies, and its
    /// patterns match the document and the link or media under the pointer.
    fn fits(&self, ctx: &MenuContext) -> bool {
        let media = ctx.src.as_ref().map(|(_, kind)| *kind);
        let specific = ctx.link.is_some() || ctx.selection.is_some() || ctx.editable || media.is_some();
        let applies = self.contexts.iter().any(|c| match c.as_str() {
            "all" => true,
            "page" => !specific,
            "frame" => ctx.frame.is_some(),
            "selection" => ctx.selection.is_some(),
            "link" => ctx.link.is_some(),
            "editable" => ctx.editable,
            kind @ ("image" | "video" | "audio") => media == Some(kind),
            _ => false,
        });
        let document = ctx.frame.as_ref().or(ctx.page.as_ref());
        let document_ok = self.document.is_empty() || document.is_some_and(|d| self.document.iter().any(|p| p.matches(d)));
        let target = ctx.link.as_ref().or(ctx.src.as_ref().map(|(u, _)| u));
        let target_ok = self.target.is_empty() || target.is_some_and(|t| self.target.iter().any(|p| p.matches(t)));
        self.visible && applies && document_ok && target_ok
    }
}

/// The menu items of the installs that hold a grant for one page (`Router::page_menu`): what an
/// NSH client keeps for a tab as its `extensionMenu` prop, to list where the shell's thread cannot
/// be asked as the menu opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageMenu {
    page: Option<Url>,
    installs: Vec<(String, String, Vec<MenuItem>)>,
}

impl PageMenu {
    /// The entries at `ctx`; none unless the menu opened on the origin the list was made for.
    pub fn entries(&self, ctx: &MenuContext) -> Vec<MenuGroup> {
        let same = ctx.page.as_ref().zip(self.page.as_ref()).is_some_and(|(at, made)| at.origin() == made.origin());
        if !same {
            return Vec::new();
        }
        self.installs
            .iter()
            .filter_map(|(install_id, title, items)| {
                let mut entries = Vec::new();
                walk(items, None, 0, ctx, &mut entries);
                (!entries.is_empty()).then(|| (install_id.clone(), menu_title(title), entries))
            })
            .collect()
    }

    /// `null` for no entries.
    pub fn to_json(&self) -> Value {
        let Some(page) = &self.page else { return Value::Null };
        let installs: Vec<Value> = self
            .installs
            .iter()
            .map(|(id, title, items)| json!({"id": id, "title": title, "items": items.iter().map(MenuItem::to_json).collect::<Vec<_>>()}))
            .collect();
        json!({"page": page.as_str(), "installs": installs})
    }

    /// What `to_json` wrote, each item's properties checked again as `contextMenus.create` checks
    /// them; an id seen before in the install is dropped.
    pub fn from_json(v: &Value) -> PageMenu {
        let Some(page) = v.get("page").and_then(Value::as_str).and_then(|p| Url::parse(p).ok()) else { return PageMenu::default() };
        let installs = v.get("installs").and_then(Value::as_array).into_iter().flatten().take(MAX_MENU_ITEMS);
        let installs = installs.filter_map(|i| {
            let mut seen = std::collections::HashSet::new();
            let items = i.get("items")?.as_array()?.iter().take(MAX_MENU_ITEMS).filter_map(|props| {
                let props = props.as_object()?;
                let id = props.get("id").filter(|id| id.is_string() || id.is_number())?.clone();
                let mut item = MenuItem::new(id, props.get("parentId").filter(|p| !p.is_null()).cloned());
                item.apply(props).ok().filter(|()| seen.insert(key(&item.id))).map(|()| item)
            });
            Some((i.get("id")?.as_str()?.to_owned(), i.get("title")?.as_str()?.to_owned(), items.collect()))
        });
        PageMenu { page: Some(page), installs: installs.collect() }
    }
}

/// A title the shell shows: without control, bidi and invisible characters, and cut short.
fn menu_title(raw: &str) -> String {
    crate::theme_fetch::shown(&raw.chars().filter(|c| !store::is_invisible(*c)).collect::<String>())
}

fn walk(items: &[MenuItem], parent: Option<&Value>, depth: usize, ctx: &MenuContext, out: &mut Vec<MenuEntry>) {
    let selection: String = ctx.selection.as_deref().unwrap_or_default().chars().take(32).collect();
    for item in items.iter().filter(|i| i.parent.as_ref().map(key) == parent.map(key) && i.fits(ctx)) {
        out.push(MenuEntry {
            id: key(&item.id),
            title: menu_title(&item.title.replace("%s", &selection)),
            kind: item.kind,
            checked: item.checked,
            enabled: item.enabled,
            depth,
        });
        walk(items, Some(&item.id), depth + 1, ctx, out);
    }
}

impl Router {
    /// `contextMenus.create`, `update`, `remove` and `removeAll` for the install's items.
    pub(super) fn menu_call(&mut self, install_id: &str, call: &str, first: &Value, second: &Value) -> Result<Value, String> {
        let items = self.menus.entry(install_id.to_owned()).or_default();
        let find = |items: &[MenuItem], id: &Value| items.iter().position(|i| key(&i.id) == key(id));
        match call {
            "contextMenus.create" => {
                let props = object(first, call, MENU_KEYS)?;
                if items.len() >= MAX_MENU_ITEMS {
                    return Err(format!("contextMenus.create: at most {MAX_MENU_ITEMS} items."));
                }
                let id = match props.get("id") {
                    Some(id @ (Value::String(_) | Value::Number(_))) => id.clone(),
                    _ => return Err("contextMenus.create: the item needs an \"id\".".to_owned()),
                };
                if find(items, &id).is_some() {
                    return Err(format!("Cannot create item with duplicate id {}", key(&id)));
                }
                let parent = props.get("parentId").filter(|p| !p.is_null()).cloned();
                if parent.as_ref().is_some_and(|p| find(items, p).is_none()) {
                    return Err("contextMenus.create: the parent item does not exist.".to_owned());
                }
                let mut item = MenuItem::new(id.clone(), parent);
                item.apply(props).map_err(|e| format!("contextMenus.create: {e}"))?;
                items.push(item);
                Ok(id)
            }
            "contextMenus.update" => {
                let props = object(second, call, MENU_KEYS)?;
                let at = find(items, first).ok_or_else(|| format!("Cannot find menu item with id {}", key(first)))?;
                if props.contains_key("id") {
                    return Err("contextMenus.update: an item keeps its id.".to_owned());
                }
                if let Some(parent) = props.get("parentId") {
                    let mut up = Some(parent.clone()).filter(|p| !p.is_null());
                    while let Some(p) = up {
                        if key(&p) == key(first) {
                            return Err("contextMenus.update: an item cannot be its own ancestor.".to_owned());
                        }
                        let parent_at = find(items, &p).ok_or("contextMenus.update: the parent item does not exist.")?;
                        up = items[parent_at].parent.clone();
                    }
                }
                items[at].apply(props).map_err(|e| format!("contextMenus.update: {e}"))?;
                if let Some(parent) = props.get("parentId") {
                    items[at].parent = Some(parent.clone()).filter(|p| !p.is_null());
                }
                Ok(Value::Null)
            }
            "contextMenus.remove" => {
                find(items, first).ok_or_else(|| format!("Cannot find menu item with id {}", key(first)))?;
                let mut gone = vec![key(first)];
                while let Some(child) = items.iter().find(|i| i.parent.as_ref().is_some_and(|p| gone.contains(&key(p))) && !gone.contains(&key(&i.id))) {
                    gone.push(key(&child.id));
                }
                items.retain(|i| !gone.contains(&key(&i.id)));
                Ok(Value::Null)
            }
            "contextMenus.removeAll" => {
                items.clear();
                Ok(Value::Null)
            }
            _ => Err(format!("{call} {UNSUPPORTED}")),
        }
    }

    /// The items of the installs that hold a grant for `page`'s host, for its context menu; none
    /// on a page at Lockdown.
    pub fn page_menu(&self, page: &Url, env: &Env) -> PageMenu {
        let mut installs = Vec::new();
        for (install_id, items) in self.menus.iter().filter(|_| !(env.locked)(page)) {
            let Some(installed) = self.installs.get(install_id).filter(|i| i.context_menus) else { continue };
            if !items.is_empty() && self.granted(install_id, page, env) {
                installs.push((install_id.clone(), installed.name.clone(), items.clone()));
            }
        }
        installs.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        PageMenu { page: (!installs.is_empty()).then(|| page.clone()), installs }
    }

    /// The entries each install adds to a page's context menu at `ctx`: only on a page whose
    /// host the install holds a grant for, in creation order below their parents.
    pub fn menu(&self, ctx: &MenuContext, env: &Env) -> Vec<MenuGroup> {
        ctx.page.as_ref().map(|page| self.page_menu(page, env).entries(ctx)).unwrap_or_default()
    }

    /// Changes whenever an item is created, changed or removed.
    pub fn menu_revision(&self) -> u64 {
        self.menu_rev
    }

    /// The user chose entry `id` of the install's menu in `tab`: a checkbox flips, a radio item
    /// becomes the checked one of its group, and the background hears `contextMenus.onClicked`.
    pub fn menu_clicked(&mut self, install_id: &str, id: &str, ctx: &MenuContext, tab: &TabInfo, env: &Env) -> Vec<Out> {
        let listed = self.menu(ctx, env).into_iter().find(|(i, _, _)| i == install_id).is_some_and(|(_, _, e)| e.iter().any(|e| e.id == id && e.enabled));
        let background = self.installs.get(install_id).is_some_and(|i| i.background);
        let Some(items) = self.menus.get_mut(install_id).filter(|_| listed && background) else { return Vec::new() };
        let Some(at) = items.iter().position(|i| key(&i.id) == id) else { return Vec::new() };
        self.menu_rev += 1;
        let was = items[at].checked;
        match items[at].kind {
            MenuKind::Checkbox => items[at].checked = !was,
            MenuKind::Radio => {
                let parent = items[at].parent.as_ref().map(key);
                for item in items.iter_mut().filter(|i| i.kind == MenuKind::Radio && i.parent.as_ref().map(key) == parent) {
                    item.checked = false;
                }
                items[at].checked = true;
            }
            MenuKind::Normal | MenuKind::Separator => {}
        }
        let item = &items[at];
        let mut info = json!({"menuItemId": item.id, "editable": ctx.editable, "pageUrl": ctx.page.as_ref().map(Url::as_str)});
        let fields = [
            ("parentMenuItemId", item.parent.clone()),
            ("frameUrl", ctx.frame.as_ref().map(|u| Value::from(u.as_str()))),
            ("linkUrl", ctx.link.as_ref().map(|u| Value::from(u.as_str()))),
            ("srcUrl", ctx.src.as_ref().map(|(u, _)| Value::from(u.as_str()))),
            ("mediaType", ctx.src.as_ref().map(|(_, kind)| Value::from(*kind))),
            ("selectionText", ctx.selection.as_ref().map(|s| Value::from(s.chars().take(MAX_MENU_SELECTION).collect::<String>()))),
        ];
        for (name, value) in fields {
            if let Some(value) = value {
                info[name] = value;
            }
        }
        if matches!(item.kind, MenuKind::Checkbox | MenuKind::Radio) {
            info["checked"] = item.checked.into();
            info["wasChecked"] = was.into();
        }
        self.gesture.insert(install_id.to_owned(), env.now);
        let tab = self.tab_json(install_id, tab, env);
        let event = json!({"event": "contextMenus.onClicked", "args": [info, tab]});
        self.deliver_to_page(install_id, PageKind::Background, event.to_string(), env.now)
    }

    /// The install's manifest commands, with localized descriptions.
    pub fn commands(&self, install_id: &str) -> &[Command] {
        self.installs.get(install_id).map_or(&[], |i| i.commands.as_slice())
    }

    pub(super) fn commands_json(&self, install_id: &str) -> Value {
        let platform = manifest::platform();
        let list = self.commands(install_id).iter().map(|c| {
            let shortcut = c.shortcut(platform).map_or_else(String::new, |s| s.label(platform == Platform::Mac));
            json!({"name": c.name, "description": c.description, "shortcut": shortcut})
        });
        Value::Array(list.collect())
    }

    /// The user ran the install's command `name` (by its shortcut or the command bar) with `tab`
    /// in front: its background hears `commands.onCommand`. `_execute_action` is the shell's own
    /// toolbar click.
    pub fn command(&mut self, install_id: &str, name: &str, tab: Option<&TabInfo>, env: &Env) -> Vec<Out> {
        let known = self.commands(install_id).iter().any(|c| c.name == name && c.name != "_execute_action");
        if !known || !self.installs.get(install_id).is_some_and(|i| i.background) {
            return Vec::new();
        }
        self.gesture.insert(install_id.to_owned(), env.now);
        let tab = tab.map_or(Value::Null, |t| self.tab_json(install_id, t, env));
        let event = json!({"event": "commands.onCommand", "args": [name, tab]});
        self.deliver_to_page(install_id, PageKind::Background, event.to_string(), env.now)
    }

    /// The content scripts the install registered, in registration order.
    pub fn registered(&self, install_id: &str) -> &[Registered] {
        self.registered.get(install_id).map_or(&[], Vec::as_slice)
    }

    /// `scripting.*`: registered content scripts change for the next documents; `executeScript`,
    /// `insertCSS` and `removeCSS` run now in a tab's frames.
    pub(super) fn scripting_call(&mut self, sender: &Sender, id: Option<u64>, call: &str, arg: &Value, env: &Env) -> Vec<Out> {
        let install_id = sender.install_id.as_str();
        let done = match call {
            "scripting.executeScript" | "scripting.insertCSS" | "scripting.removeCSS" => return self.inject(sender, id, call, arg, env),
            "scripting.registerContentScripts" => self.register(install_id, arg, false),
            "scripting.updateContentScripts" => self.register(install_id, arg, true),
            "scripting.getRegisteredContentScripts" => {
                let ids = list_of(arg.get("ids"), "ids");
                ids.map(|ids| {
                    let list = self.registered(install_id).iter().filter(|r| ids.as_ref().is_none_or(|ids| ids.contains(&r.id))).map(registered_json);
                    (Value::Array(list.collect()), Vec::new())
                })
            }
            "scripting.unregisterContentScripts" => list_of(arg.get("ids"), "ids").and_then(|ids| {
                let list = self.registered.entry(install_id.to_owned()).or_default();
                if let Some(missing) = ids.iter().flatten().find(|id| !list.iter().any(|r| r.id == **id)) {
                    return Err(format!("Nonexistent script ID '{missing}'"));
                }
                list.retain(|r| ids.as_ref().is_some_and(|ids| !ids.contains(&r.id)));
                Ok((Value::Null, vec![Out::ScriptsChanged(install_id.to_owned())]))
            }),
            other => Err(format!("{other} {UNSUPPORTED}")),
        };
        self.finish(sender, id, done)
    }

    fn register(&mut self, install_id: &str, arg: &Value, update: bool) -> Result<(Value, Vec<Out>), String> {
        let Some(installed) = self.installs.get(install_id) else { return Err("The extension is not running.".to_owned()) };
        let entries = arg.as_array().ok_or("The scripts must be a list.")?;
        let mut list = self.registered(install_id).to_vec();
        for entry in entries {
            let map = object(entry, "scripting", SCRIPT_KEYS)?;
            let id = map
                .get("id")
                .and_then(Value::as_str)
                .filter(|i| !i.is_empty() && !i.starts_with('_'))
                .ok_or("A script needs an \"id\" that does not start with _.")?;
            let at = list.iter().position(|r| r.id == id);
            let base = match (at, update) {
                (Some(_), false) => return Err(format!("Duplicate script ID '{id}'")),
                (None, true) => return Err(format!("Nonexistent script ID '{id}'")),
                (Some(at), true) => Some(list[at].script.clone()),
                (None, false) => None,
            };
            for name in ["persistAcrossSessions", "matchOriginAsFallback"] {
                flag(map, name)?;
            }
            let paths = |name: &str| -> Result<Option<Vec<String>>, String> {
                list_of(map.get(name), name)?
                    .map(|l| l.iter().map(|p| package_path(p).ok_or_else(|| format!("\"{name}\" names an unsafe path."))).collect())
                    .transpose()
            };
            let mut script = base.unwrap_or(manifest::ContentScript {
                matches: Vec::new(),
                exclude: Vec::new(),
                js: Vec::new(),
                css: Vec::new(),
                run_at: RunAt::DocumentIdle,
                all_frames: false,
                main_world: false,
            });
            script.matches = patterns(map.get("matches"), "matches")?.unwrap_or(script.matches);
            script.exclude = patterns(map.get("excludeMatches"), "excludeMatches")?.unwrap_or(script.exclude);
            script.js = paths("js")?.unwrap_or(script.js);
            script.css = paths("css")?.unwrap_or(script.css);
            script.all_frames = flag(map, "allFrames")?.unwrap_or(script.all_frames);
            if let Some(world) = map.get("world") {
                script.main_world = match world.as_str() {
                    Some("ISOLATED") => false,
                    Some("MAIN") => true,
                    _ => return Err("A registered script's \"world\" must be ISOLATED or MAIN.".to_owned()),
                };
            }
            if let Some(run_at) = map.get("runAt") {
                script.run_at = match run_at.as_str() {
                    Some("document_start") => RunAt::DocumentStart,
                    Some("document_end") => RunAt::DocumentEnd,
                    Some("document_idle") => RunAt::DocumentIdle,
                    _ => return Err("\"runAt\" must be document_start, document_end or document_idle.".to_owned()),
                };
            }
            if script.matches.is_empty() || (script.js.is_empty() && script.css.is_empty()) {
                return Err(format!("Script '{id}' needs \"matches\" and \"js\" or \"css\"."));
            }
            let sources = engine::tarn_ext::Script { run_at: script.run_at, all_frames: script.all_frames, js: Vec::new(), css: Vec::new() };
            let registered = Registered { id: id.to_owned(), sources, script };
            match at {
                Some(at) => list[at] = registered,
                None => list.push(registered),
            }
        }
        if list.len() + installed.static_scripts > manifest::MAX_CONTENT_SCRIPTS {
            return Err(format!("An extension has at most {} content scripts.", manifest::MAX_CONTENT_SCRIPTS));
        }
        let mut budget = MAX_REGISTERED_BYTES;
        for r in &mut list {
            let mut read = |path: &String| -> Result<String, String> {
                let bytes = read_inside(&installed.dir, path, budget).ok_or_else(|| format!("Could not load file '{path}'."))?;
                budget -= bytes.len() as u64;
                String::from_utf8(bytes).map_err(|_| format!("'{path}' is not UTF-8."))
            };
            let kept = if r.script.main_world { (&[][..], &[][..]) } else { (r.script.js.as_slice(), r.script.css.as_slice()) };
            let js = kept.0.iter().map(&mut read).collect::<Result<_, _>>()?;
            let css = kept.1.iter().map(&mut read).collect::<Result<_, _>>()?;
            r.sources = engine::tarn_ext::Script { run_at: r.script.run_at, all_frames: r.script.all_frames, js, css };
        }
        self.registered.insert(install_id.to_owned(), list);
        Ok((Value::Null, vec![Out::ScriptsChanged(install_id.to_owned())]))
    }

    fn inject(&mut self, sender: &Sender, id: Option<u64>, call: &str, arg: &Value, env: &Env) -> Vec<Out> {
        let install_id = sender.install_id.clone();
        let made = if self.runs.values().filter(|r| r.install_id == install_id).count() >= super::MAX_DELIVERIES {
            Err(super::TOO_MANY.to_owned())
        } else {
            self.injection(&install_id, call, arg, env)
        };
        let (tab, kind, run) = match made {
            Ok(made) => made,
            Err(e) => return self.finish(sender, id, Err(e)),
        };
        self.next_run += 1;
        let request = self.next_run;
        let run_entry = Run { install_id: install_id.clone(), tab, replied: false, reply_to: sender.from, id, kind, deadline: env.now + super::REPLY_TIMEOUT };
        self.runs.insert(request, run_entry);
        vec![Out::RunScript { install_id, tab, run, request }]
    }

    /// What `executeScript`, `insertCSS` or `removeCSS` runs: only in a tab whose host the install
    /// holds a grant for, in its top frame or the subframes the engine lets the install's world into
    /// (`RunFrames`), files from the package, and a `func` only when its source is part of one of the
    /// package's scripts (extension pages cannot make code from text).
    fn injection(&self, install_id: &str, call: &str, arg: &Value, env: &Env) -> Result<(TabId, RunKind, ScriptRun), String> {
        let installed = self.installs.get(install_id).ok_or("The extension is not running.")?;
        let css_call = call != "scripting.executeScript";
        let map = object(arg, call, if css_call { CSS_KEYS } else { EXECUTE_KEYS })?;
        let target = object(map.get("target").unwrap_or(&Value::Null), call, TARGET_KEYS)?;
        let tab = target.get("tabId").and_then(Value::as_u64).ok_or_else(|| format!("{call}: \"target.tabId\" must name a tab."))?;
        if target.contains_key("documentIds") {
            return Err(format!("{call}: \"documentIds\" {UNSUPPORTED}"));
        }
        flag(map, "injectImmediately")?;
        let frames = match (target.get("frameIds"), flag(target, "allFrames")?.unwrap_or(false)) {
            (None, false) => RunFrames::Top,
            (None, true) => RunFrames::All,
            (Some(_), true) => return Err(format!("{call}: \"allFrames\" and \"frameIds\" cannot both be set.")),
            (Some(ids), false) => {
                let ids = ids.as_array().filter(|a| (1..=MAX_FRAME_IDS).contains(&a.len())).ok_or(FRAME_IDS)?;
                let mut ids = ids.iter().map(|i| i.as_u64().map(FrameId)).collect::<Option<Vec<_>>>().ok_or(FRAME_IDS)?;
                ids.sort_by_key(|f| f.0);
                ids.dedup();
                RunFrames::Only(ids)
            }
        };
        let info = env.listed().find(|t| t.id == tab).ok_or_else(|| format!("No tab with id: {tab}."))?;
        let url = info.url.as_ref().filter(|u| self.granted(install_id, u, env)).ok_or(NO_ACCESS)?;
        let mut budget = MAX_REGISTERED_BYTES;
        let mut read = |path: &String| -> Result<String, String> {
            let path = package_path(path).ok_or("\"files\" names an unsafe path.")?;
            let bytes = read_inside(&installed.dir, &path, budget).ok_or_else(|| format!("Could not load file: '{path}'."))?;
            budget -= bytes.len() as u64;
            String::from_utf8(bytes).map_err(|_| format!("'{path}' is not UTF-8."))
        };
        let files = list_of(map.get("files"), "files")?.filter(|f| !f.is_empty());
        match map.get("world").map(Value::as_str) {
            None | Some(Some("ISOLATED")) => {}
            Some(Some("MAIN")) => return Err(format!("{call}: \"world\": \"MAIN\" {UNSUPPORTED}")),
            Some(_) => return Err("\"world\" must be ISOLATED.".to_owned()),
        }
        let (kind, sources) = if css_call {
            let css = match (map.get("css"), files) {
                (Some(Value::String(css)), None) => css.clone(),
                (None, Some(files)) => files.iter().map(&mut read).collect::<Result<Vec<_>, _>>()?.join("\n"),
                _ => return Err(format!("{call}: exactly one of \"css\" and \"files\" is needed.")),
            };
            if map.get("origin").is_some_and(|o| !matches!(o.as_str(), Some("AUTHOR" | "USER"))) {
                return Err("\"origin\" must be AUTHOR or USER.".to_owned());
            }
            (RunKind::Css, vec![style_script(&css, call == "scripting.insertCSS")])
        } else {
            match (map.get("func").or(map.get("function")), files) {
                (Some(Value::String(func)), None) => {
                    // An argument would let a packaged callable such as `eval` run text from elsewhere.
                    if map.get("args").is_some_and(|a| a.as_array().is_none_or(|a| !a.is_empty())) {
                        return Err(format!("executeScript: \"args\" {UNSUPPORTED}"));
                    }
                    let start = func.trim_start();
                    let shaped = (start.starts_with("function") || start.starts_with('(') || func.contains("=>")) && !func.contains('\0');
                    let text = installed.script_text.get_or_init(|| packaged_scripts(&installed.dir));
                    if !shaped || !text.contains(func.as_str()) {
                        return Err("executeScript: \"func\" must be a function of the extension's own scripts.".to_owned());
                    }
                    let most = MAX_MESSAGE_BYTES;
                    let settled = "v => { if (v && typeof v.then === 'function') throw new Error('Tarn: a promise is not awaited.'); return v; }";
                    (
                        RunKind::Func,
                        vec![format!(
                            "(r => {{ if (r.length > {most}) throw new Error('Tarn: the result is too large.'); return r; }})(JSON.stringify([({settled})(({func})())]))"
                        )],
                    )
                }
                (None, Some(files)) => (RunKind::Files, files.iter().map(|f| read(f).map(|s| s + "\n;void 0;")).collect::<Result<_, _>>()?),
                _ => return Err("executeScript: exactly one of \"func\" and \"files\" is needed.".to_owned()),
            }
        };
        let bootstrap = (!css_call).then(|| installed.bootstrap.clone());
        Ok((tab, kind, ScriptRun { origin: url.origin().ascii_serialization(), bootstrap, sources, frames }))
    }

    /// The engine's answer to `Out::RunScript` `request`, from each frame it reached: the waiting
    /// call ends, with the frames where the run completed, the top frame first.
    pub fn script_done(&mut self, install_id: &str, request: u64, results: Vec<(FrameId, Option<String>)>) -> Vec<Out> {
        if !self.runs.get(&request).is_some_and(|r| r.install_id == install_id) {
            return Vec::new();
        }
        let Some(run) = self.runs.remove(&request).filter(|r| !r.replied) else { return Vec::new() };
        let mut ran: Vec<(FrameId, String)> = results.into_iter().filter_map(|(frame, result)| Some((frame, result?))).collect();
        ran.sort_by_key(|(frame, _)| *frame != FrameId::MAIN);
        let value = match run.kind {
            _ if ran.is_empty() => Err(NOT_RUN.to_owned()),
            _ if ran.iter().map(|(_, text)| text.len()).sum::<usize>() > MAX_MESSAGE_BYTES => Err("The script's result is larger than 1 MiB.".to_owned()),
            RunKind::Css => Ok(Value::Null),
            RunKind::Files => Ok(ran.iter().map(|(frame, _)| json!({"frameId": frame.0, "result": null})).collect()),
            RunKind::Func => Ok(ran
                .iter()
                .map(|(frame, text)| {
                    let result = serde_json::from_str::<Value>(text).ok().and_then(|v| v.get(0).cloned()).unwrap_or(Value::Null);
                    json!({"frameId": frame.0, "result": result})
                })
                .collect()),
        };
        let to = Sender { install_id: install_id.to_owned(), from: run.reply_to, origin: None };
        run.id.map(|id| vec![self.reply(&to, id, value)]).unwrap_or_default()
    }

    /// The runs in a closed tab never get an answer: they end now and free their slots.
    pub(super) fn runs_closed(&mut self, tab: TabId) -> Vec<Out> {
        let gone: Vec<(u64, String)> = self.runs.iter().filter(|(_, r)| r.tab == tab).map(|(k, r)| (*k, r.install_id.clone())).collect();
        let mut out = Vec::new();
        for (request, install_id) in gone {
            out.extend(self.script_done(&install_id, request, Vec::new()));
        }
        out
    }

    pub(super) fn runs_expired(&mut self, now: Instant) -> Vec<Out> {
        let due: Vec<(u64, String)> = self.runs.iter().filter(|(_, r)| !r.replied && r.deadline <= now).map(|(k, r)| (*k, r.install_id.clone())).collect();
        let mut out = Vec::new();
        for (request, install_id) in due {
            let Some(run) = self.runs.get(&request) else { continue };
            let kept = Run {
                install_id: run.install_id.clone(),
                tab: run.tab,
                replied: true,
                reply_to: run.reply_to,
                id: None,
                kind: run.kind,
                deadline: run.deadline,
            };
            out.extend(self.script_done(&install_id, request, Vec::new()));
            self.runs.insert(request, kept);
        }
        out
    }
}

/// Adds `css` to the document as a style element of the install's world, or removes the last one
/// it added with the same text.
fn style_script(css: &str, insert: bool) -> String {
    let body = if insert {
        "const s = document.createElement('style'); s.textContent = css; (document.head || document.documentElement).append(s); kept.set(css, (kept.get(css) || []).concat([s]));"
    } else {
        "const l = kept.get(css); if (l && l.length) l.pop().remove();"
    };
    format!(
        "(() => {{ const css = {}; const kept = globalThis.__tarnExtCss || (globalThis.__tarnExtCss = new Map()); {body} }})();\nvoid 0;",
        engine::handover::js_string(css)
    )
}

/// The package's script files, each closed by a NUL so no `func` spans two of them.
fn packaged_scripts(dir: &Path) -> String {
    let mut files = Vec::new();
    if crate::ext_package::walk(dir, dir, &mut files).is_err() {
        return String::new();
    }
    let mut budget = MAX_SEARCHED;
    let mut text = String::new();
    for f in files.iter().filter(|f| f.ends_with(".js") || f.ends_with(".mjs")) {
        let Some(bytes) = read_inside(dir, f, budget) else { continue };
        budget = budget.saturating_sub(bytes.len() as u64);
        text.push_str(&String::from_utf8_lossy(&bytes));
        text.push('\0');
    }
    text
}

fn registered_json(r: &Registered) -> Value {
    let run_at = match r.script.run_at {
        RunAt::DocumentStart => "document_start",
        RunAt::DocumentEnd => "document_end",
        RunAt::DocumentIdle => "document_idle",
    };
    json!({
        "id": r.id,
        "matches": r.script.matches.iter().map(Pattern::as_str).collect::<Vec<_>>(),
        "excludeMatches": r.script.exclude.iter().map(Pattern::as_str).collect::<Vec<_>>(),
        "js": r.script.js,
        "css": r.script.css,
        "allFrames": r.script.all_frames,
        "runAt": run_at,
        "world": if r.script.main_world { "MAIN" } else { "ISOLATED" },
        "persistAcrossSessions": false,
    })
}

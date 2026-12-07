// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::{Map, Value};

use super::patterns::Pattern;
use engine::tarn_ext::RunAt;

const TOP_KEYS: &[&str] = &[
    "manifest_version",
    "name",
    "version",
    "browser_specific_settings",
    "content_scripts",
    "host_permissions",
    "permissions",
    "optional_permissions",
    "declarative_net_request",
    "action",
    "options_ui",
    "options_page",
    "background",
    "description",
    "author",
    "homepage_url",
    "short_name",
    "icons",
    "default_locale",
    "optional_host_permissions",
    "update_url",
    "key",
    "minimum_chrome_version",
    "offline_enabled",
    "version_name",
    "incognito",
    "commands",
    "side_panel",
    "$schema",
    "content_security_policy",
    "web_accessible_resources",
    "storage",
];
const INERT_TEXT: &[&str] = &["update_url", "key", "minimum_chrome_version", "version_name", "$schema"];
const SCRIPT_KEYS: &[&str] = &["matches", "exclude_matches", "js", "css", "run_at", "all_frames", "world", "match_about_blank", "match_origin_as_fallback"];
const ACTION_KEYS: &[&str] = &["default_popup", "default_icon", "default_title"];
const BACKGROUND_KEYS: &[&str] = &["service_worker", "type", "scripts"];
pub const MAX_CONTENT_SCRIPTS: usize = 64;
pub const MAX_COMMANDS: usize = 16;
const COMMAND_KEYS: &[&str] = &["suggested_key", "description", "global"];
const SUGGESTED_KEYS: &[&str] = &["default", "mac", "windows", "linux", "chromeos"];
const NAMED_KEYS: &[&str] = &["comma", "period", "home", "end", "pageup", "pagedown", "space", "insert", "delete", "up", "down", "left", "right"];
const MEDIA_KEYS: &[&str] = &["medianexttrack", "mediaplaypause", "mediaprevtrack", "mediastop"];
const MAX_LIST: usize = 256;
/// The permissions of the newer APIs: each has its switch and, switched off, its calls fail
/// rather than its namespace going missing.
pub const SWITCHED_APIS: &[&str] = &["webNavigation", "notifications", "sidePanel", "cookies", "downloads", "identity"];
const CSP_KEYS: &[&str] = &["extension_pages", "sandbox"];
const RESOURCE_KEYS: &[&str] = &["resources", "matches", "extension_ids", "use_dynamic_url"];

/// Whether `manifest` asks for Tarn's runtime by name: `manifest_version` 3 and
/// `browser_specific_settings.tarn.runtime` 1.
pub fn is_tarn(manifest: &Value) -> bool {
    is_mv3(manifest) && manifest.pointer("/browser_specific_settings/tarn/runtime").and_then(Value::as_u64) == Some(1)
}

pub fn is_mv3(manifest: &Value) -> bool {
    manifest.get("manifest_version").and_then(Value::as_u64) == Some(3)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContentScript {
    pub matches: Vec<Pattern>,
    pub exclude: Vec<Pattern>,
    pub js: Vec<String>,
    pub css: Vec<String>,
    pub run_at: RunAt,
    pub all_frames: bool,
    /// `world: "MAIN"`: kept, never run (`docs/threat-model.md` S18).
    pub main_world: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Action {
    pub popup: Option<String>,
    pub title: Option<String>,
    pub icons: Vec<(u32, String)>,
}

/// A key combination of a command: `primary` is Command on macOS and Ctrl elsewhere, `control`
/// is Control on macOS only. `key` is a lowercase letter or digit or a name of `NAMED_KEYS`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shortcut {
    pub primary: bool,
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

impl Shortcut {
    /// How the shortcut is written on macOS (`⌥⇧D`) or elsewhere (`Alt+Shift+D`).
    pub fn label(&self, mac: bool) -> String {
        let key = if self.key.len() == 1 { self.key.to_ascii_uppercase() } else { self.key[..1].to_ascii_uppercase() + &self.key[1..] };
        if mac {
            let marks = [(self.control, "\u{2303}"), (self.alt, "\u{2325}"), (self.shift, "\u{21e7}"), (self.primary, "\u{2318}")];
            marks.iter().filter(|(on, _)| *on).map(|(_, m)| *m).collect::<String>() + &key
        } else {
            let names = [(self.primary, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")];
            names.iter().filter(|(on, _)| *on).map(|(_, n)| format!("{n}+")).collect::<String>() + &key
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
    Linux,
}

/// The platform whose suggested keys apply here; iOS takes the Mac's, Android the Linux ones.
pub fn platform() -> Platform {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        Platform::Mac
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

/// A manifest command: `_execute_action` clicks the toolbar button, any other name is
/// `commands.onCommand`. `keys` holds the suggested key per manifest platform name.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub name: String,
    pub description: String,
    keys: Vec<(String, Option<Shortcut>)>,
}

impl Command {
    /// The suggested shortcut on `platform`, its own entry or else `default`; `None` for none or a media key.
    pub fn shortcut(&self, platform: Platform) -> Option<&Shortcut> {
        let name = match platform {
            Platform::Mac => "mac",
            Platform::Windows => "windows",
            Platform::Linux => "linux",
        };
        let entry = self.keys.iter().find(|(k, _)| k == name).or_else(|| self.keys.iter().find(|(k, _)| k == "default"));
        entry.and_then(|(_, s)| s.as_ref())
    }
}

/// A suggested key such as `Ctrl+Shift+Y`, as Chrome takes it: one key after modifiers of which
/// at least one is Ctrl, Alt, Command or MacCtrl. A media key parses as `None`, never bound.
fn shortcut(text: &str, platform: &str) -> Result<Option<Shortcut>, String> {
    let bad = || refuse(format!("the command key \"{text}\" is not valid"));
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let Some(key) = parts.pop().map(str::to_ascii_lowercase) else { return bad() };
    let mut s = Shortcut::default();
    for part in parts {
        match part {
            "Ctrl" | "Command" if !s.primary => s.primary = true,
            "MacCtrl" if platform == "mac" && !s.control => s.control = true,
            "Alt" if !s.alt => s.alt = true,
            "Shift" if !s.shift => s.shift = true,
            _ => return bad(),
        }
    }
    if MEDIA_KEYS.contains(&key.as_str()) {
        return Ok(None);
    }
    let plain = key.len() == 1 && key.bytes().all(|b| b.is_ascii_alphanumeric());
    if !(plain || NAMED_KEYS.contains(&key.as_str())) || !(s.primary || s.control || s.alt) {
        return bad();
    }
    s.key = key;
    Ok(Some(s))
}

fn commands(v: &Value) -> Result<Vec<Command>, String> {
    let Some(map) = v.as_object().filter(|m| m.len() <= MAX_COMMANDS) else {
        return refuse(format!("\"commands\" must be an object of at most {MAX_COMMANDS} commands"));
    };
    let mut out = Vec::new();
    for (name, entry) in map {
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return refuse("a command name must be 1 to 64 characters");
        }
        let entry = object(entry, "commands", COMMAND_KEYS)?;
        if entry.get("global").is_some_and(|g| !g.is_boolean()) {
            return refuse("a command's \"global\" must be true or false");
        }
        let description = entry.get("description").map(|d| string(d, "description")).transpose()?.unwrap_or_default();
        let mut keys = Vec::new();
        if let Some(suggested) = entry.get("suggested_key") {
            let suggested = object(suggested, "commands.suggested_key", SUGGESTED_KEYS)?;
            for (platform, text) in suggested {
                keys.push((platform.clone(), shortcut(&string(text, "suggested_key")?, platform)?));
            }
        }
        out.push(Command { name: name.clone(), description, keys });
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Background {
    pub script: String,
    pub module: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: String,
    pub default_locale: Option<String>,
    pub content_scripts: Vec<ContentScript>,
    pub host_permissions: Vec<Pattern>,
    pub storage: bool,
    pub unlimited_storage: bool,
    pub tabs: bool,
    pub active_tab: bool,
    pub alarms: bool,
    pub scripting: bool,
    pub context_menus: bool,
    /// `fontSettings`: its font list is empty, it grants nothing else.
    pub font_settings: bool,
    pub commands: Vec<Command>,
    /// The permissions of `SWITCHED_APIS` the manifest asks for.
    pub apis: Vec<&'static str>,
    /// `side_panel.default_path`, with the `sidePanel` permission.
    pub side_panel: Option<String>,
    /// Site patterns it lists as optional; nothing in Tarn grants them.
    pub optional_hosts: Vec<String>,
    pub rule_files: Vec<String>,
    /// Every `rule_resources` entry: id, path and whether it starts enabled.
    pub rulesets: Vec<(String, String, bool)>,
    /// The network-rule permission as the manifest names it, which consent and catalog vetting keep.
    pub dnr: Option<&'static str>,
    pub action: Option<Action>,
    pub options: Option<String>,
    pub background: Option<Background>,
    pub icons: Vec<(u32, String)>,
}

fn refuse<T>(why: impl std::fmt::Display) -> Result<T, String> {
    Err(format!("This extension cannot be installed: {why}."))
}

fn unknown<T>(place: &str, key: &str) -> Result<T, String> {
    refuse(format!("{place}\"{key}\" is not supported"))
}

/// A path inside the package: relative, no `.` or `..` part, no characters a URL or file system
/// treats specially.
pub fn package_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim_start_matches("./").trim_start_matches('/');
    let ok = !trimmed.is_empty()
        && trimmed.len() <= 1024
        && trimmed.split('/').all(|part| !part.is_empty() && part != "." && part != ".." && part.len() <= 255)
        && trimmed.bytes().all(|b| b.is_ascii_graphic() && !b"\\:?#%\"<>|*".contains(&b));
    ok.then(|| trimmed.to_owned())
}

fn string(v: &Value, what: &str) -> Result<String, String> {
    v.as_str().map(str::to_owned).map_or_else(|| refuse(format!("\"{what}\" must be text")), Ok)
}

fn strings(v: &Value, what: &str) -> Result<Vec<String>, String> {
    let list: Option<Vec<String>> = v.as_array().filter(|a| a.len() <= MAX_LIST).and_then(|a| a.iter().map(|s| s.as_str().map(str::to_owned)).collect());
    list.map_or_else(|| refuse(format!("\"{what}\" must be a list of text")), Ok)
}

fn paths(v: &Value, what: &str) -> Result<Vec<String>, String> {
    strings(v, what)?.iter().map(|p| package_path(p).map_or_else(|| refuse(format!("\"{what}\" names an unsafe path")), Ok)).collect()
}

fn patterns(v: &Value, what: &str) -> Result<Vec<Pattern>, String> {
    strings(v, what)?.iter().map(|p| Pattern::parse(p).map_err(|e| format!("This extension cannot be installed: {e}."))).collect()
}

fn icons(v: &Value, what: &str) -> Result<Vec<(u32, String)>, String> {
    match v {
        Value::String(s) => Ok(vec![(0, package_path(s).ok_or_else(|| format!("This extension cannot be installed: \"{what}\" names an unsafe path."))?)]),
        Value::Object(map) => {
            let mut out = Vec::new();
            for (size, path) in map.iter().take(MAX_LIST) {
                let size = size.parse::<u32>().ok().filter(|s| *s > 0 && *s <= 1024);
                let path = path.as_str().and_then(package_path);
                match (size, path) {
                    (Some(size), Some(path)) => out.push((size, path)),
                    _ => return refuse(format!("\"{what}\" lists an invalid icon")),
                }
            }
            out.sort();
            Ok(out)
        }
        _ => refuse(format!("\"{what}\" must name icons")),
    }
}

fn object<'a>(v: &'a Value, what: &str, allowed: &[&str]) -> Result<&'a Map<String, Value>, String> {
    let Some(map) = v.as_object() else { return refuse(format!("\"{what}\" must be an object")) };
    if let Some(key) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
        return unknown(&format!("{what}."), key);
    }
    Ok(map)
}

/// The smallest icon at least `size` pixels wide, else the largest one.
pub fn select_icon(icons: &[(u32, String)], size: u32) -> Option<&str> {
    icons.iter().find(|(s, _)| *s >= size).or(icons.last()).map(|(_, p)| p.as_str())
}

/// Reads the subset Tarn runs; any other key, permission or value refuses the package and is named.
/// The `tarn` runtime key is optional: a plain Manifest V3 package parses as strictly as an opted-in one.
pub fn parse(manifest: &Value) -> Result<Manifest, String> {
    if !is_mv3(manifest) {
        return refuse("only Manifest V3 extensions are supported");
    }
    let Some(top) = manifest.as_object() else { return refuse("manifest.json is not an object") };
    if let Some(key) = top.keys().find(|k| !TOP_KEYS.contains(&k.as_str())) {
        return unknown("", key);
    }
    if let Some(settings) = top.get("browser_specific_settings") {
        let Some(settings) = settings.as_object() else { return refuse("\"browser_specific_settings\" must be an object") };
        if let Some(tarn) = settings.get("tarn") {
            let tarn = object(tarn, "browser_specific_settings.tarn", &["runtime"])?;
            if tarn.get("runtime").is_some_and(|r| r.as_u64() != Some(1)) {
                return refuse("\"browser_specific_settings.tarn.runtime\" must be 1");
            }
        }
        if settings.values().any(|v| !v.is_object()) {
            return refuse("every entry of \"browser_specific_settings\" must be an object");
        }
    }
    for key in INERT_TEXT {
        if let Some(v) = top.get(*key) {
            string(v, key)?;
        }
    }
    if top.get("offline_enabled").is_some_and(|v| !v.is_boolean()) {
        return refuse("\"offline_enabled\" must be true or false");
    }
    if top.get("incognito").is_some_and(|v| !matches!(v.as_str(), Some("not_allowed" | "spanning" | "split"))) {
        return refuse("\"incognito\" must be not_allowed, spanning or split");
    }
    let field = |key: &str| top.get(key);
    let text = |key: &str| field(key).map(|v| string(v, key)).transpose();
    let name = text("name")?.filter(|n| !n.trim().is_empty()).ok_or("This extension cannot be installed: it has no \"name\".")?;
    let version = text("version")?
        .filter(|v| !v.is_empty() && v.len() <= 64 && v.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
        .ok_or("This extension cannot be installed: \"version\" must be dotted numbers.")?;
    let (mut storage, mut unlimited_storage, mut tabs, mut active_tab, mut alarms) = (false, false, false, false, false);
    let (mut scripting, mut context_menus, mut font_settings) = (false, false, false);
    let mut dnr: Option<&'static str> = None;
    let mut apis: Vec<&'static str> = Vec::new();
    let optional_apis = field("optional_permissions").map(|v| strings(v, "optional_permissions")).transpose()?.unwrap_or_default();
    let required = field("permissions").map(|v| strings(v, "permissions")).transpose()?.unwrap_or_default();
    for p in required.iter().chain(&optional_apis) {
        match p.as_str() {
            "storage" => storage = true,
            "unlimitedStorage" => unlimited_storage = true,
            "tabs" => tabs = true,
            "activeTab" => active_tab = true,
            "alarms" => alarms = true,
            "scripting" => scripting = true,
            "contextMenus" => context_menus = true,
            "fontSettings" => font_settings = true,
            "offscreen" | "userScripts" => {}
            "declarativeNetRequest" => dnr = Some("declarativeNetRequest"),
            "declarativeNetRequestWithHostAccess" => dnr = dnr.or(Some("declarativeNetRequestWithHostAccess")),
            other => match SWITCHED_APIS.iter().find(|a| **a == other) {
                Some(api) if !apis.contains(api) => apis.push(api),
                Some(_) => {}
                None => return refuse(format!("the permission \"{other}\" is not supported")),
            },
        }
    }
    let optional_hosts: Vec<String> = field("optional_host_permissions")
        .map(|v| patterns(v, "optional_host_permissions"))
        .transpose()?
        .unwrap_or_default()
        .iter()
        .map(|p| p.as_str().to_owned())
        .collect();
    let mut content_scripts = Vec::new();
    if let Some(list) = field("content_scripts") {
        let Some(list) = list.as_array().filter(|l| l.len() <= MAX_CONTENT_SCRIPTS) else { return refuse("\"content_scripts\" must be a short list") };
        for entry in list {
            let entry = object(entry, "content_scripts", SCRIPT_KEYS)?;
            let get = |key: &str| entry.get(key);
            let script = ContentScript {
                matches: get("matches")
                    .map(|v| patterns(v, "matches"))
                    .transpose()?
                    .filter(|m| !m.is_empty())
                    .ok_or("This extension cannot be installed: every content script needs \"matches\".")?,
                exclude: get("exclude_matches").map(|v| patterns(v, "exclude_matches")).transpose()?.unwrap_or_default(),
                js: get("js").map(|v| paths(v, "js")).transpose()?.unwrap_or_default(),
                css: get("css").map(|v| paths(v, "css")).transpose()?.unwrap_or_default(),
                run_at: match get("run_at").map(Value::as_str) {
                    None | Some(Some("document_idle")) => RunAt::DocumentIdle,
                    Some(Some("document_start")) => RunAt::DocumentStart,
                    Some(Some("document_end")) => RunAt::DocumentEnd,
                    Some(_) => return refuse("\"run_at\" must be document_start, document_end or document_idle"),
                },
                all_frames: match get("all_frames") {
                    None => false,
                    Some(Value::Bool(b)) => *b,
                    Some(_) => return refuse("\"all_frames\" must be true or false"),
                },
                main_world: match get("world").map(Value::as_str) {
                    None | Some(Some("ISOLATED")) => false,
                    Some(Some("MAIN")) => true,
                    Some(_) => return refuse("a content script's \"world\" must be ISOLATED or MAIN"),
                },
            };
            if ["match_about_blank", "match_origin_as_fallback"].iter().any(|k| get(k).is_some_and(|v| !v.is_boolean())) {
                return refuse("\"match_about_blank\" and \"match_origin_as_fallback\" must be true or false");
            }
            if script.js.is_empty() && script.css.is_empty() {
                return refuse("a content script names no \"js\" or \"css\"");
            }
            content_scripts.push(script);
        }
    }
    let mut rule_files = Vec::new();
    let mut rulesets = Vec::new();
    if let Some(v) = field("declarative_net_request") {
        let dnr_object = object(v, "declarative_net_request", &["rule_resources"])?;
        if dnr.is_none() {
            return refuse("\"declarative_net_request\" needs the \"declarativeNetRequest\" permission");
        }
        let Some(resources) = dnr_object.get("rule_resources").and_then(Value::as_array) else {
            return refuse("\"declarative_net_request.rule_resources\" must be a list");
        };
        for resource in resources {
            let resource = object(resource, "declarative_net_request.rule_resources", &["id", "enabled", "path"])?;
            let path = resource.get("path").and_then(Value::as_str).and_then(package_path);
            let id = resource.get("id").and_then(Value::as_str);
            let (Some(path), Some(id)) = (path, id) else {
                return refuse("a rule resource needs an \"id\" and a safe \"path\"");
            };
            let enabled = match resource.get("enabled") {
                Some(Value::Bool(on)) => *on,
                _ => return refuse("a rule resource's \"enabled\" must be true or false"),
            };
            if rulesets.iter().any(|(other, _, _)| other == id) {
                return refuse("two rule resources have the same \"id\"");
            }
            if enabled {
                rule_files.push(path.clone());
            }
            rulesets.push((id.to_owned(), path, enabled));
        }
        if rule_files.len() > shield::dnr::MAX_FILES {
            return refuse(format!("at most {} rule files may be enabled", shield::dnr::MAX_FILES));
        }
    }
    let action = field("action")
        .map(|v| -> Result<Action, String> {
            let a = object(v, "action", ACTION_KEYS)?;
            Ok(Action {
                popup: a
                    .get("default_popup")
                    .map(|p| p.as_str().and_then(package_path).ok_or("This extension cannot be installed: \"default_popup\" names an unsafe path."))
                    .transpose()?,
                title: a.get("default_title").map(|t| string(t, "default_title")).transpose()?,
                icons: a.get("default_icon").map(|i| icons(i, "default_icon")).transpose()?.unwrap_or_default(),
            })
        })
        .transpose()?;
    let unsafe_options = "This extension cannot be installed: the options page names an unsafe path.";
    let options = match (field("options_ui"), field("options_page")) {
        (Some(v), _) => {
            let o = object(v, "options_ui", &["page", "open_in_tab"])?;
            if o.get("open_in_tab").is_some_and(|b| !b.is_boolean()) {
                return refuse("\"open_in_tab\" must be true or false");
            }
            Some(o.get("page").and_then(Value::as_str).and_then(package_path).ok_or(unsafe_options)?)
        }
        (None, Some(v)) => Some(v.as_str().and_then(package_path).ok_or(unsafe_options)?),
        (None, None) => None,
    };
    if let Some(v) = field("content_security_policy") {
        for (key, policy) in object(v, "content_security_policy", CSP_KEYS)? {
            string(policy, key)?;
        }
    }
    if let Some(v) = field("web_accessible_resources") {
        let Some(list) = v.as_array().filter(|l| l.len() <= MAX_LIST) else { return refuse("\"web_accessible_resources\" must be a short list") };
        for entry in list {
            let entry = object(entry, "web_accessible_resources", RESOURCE_KEYS)?;
            for key in ["resources", "matches", "extension_ids"] {
                entry.get(key).map(|v| strings(v, key)).transpose()?;
            }
            if entry.get("use_dynamic_url").is_some_and(|v| !v.is_boolean()) {
                return refuse("\"use_dynamic_url\" must be true or false");
            }
        }
    }
    if let Some(v) = field("storage") {
        let managed = object(v, "storage", &["managed_schema"])?.get("managed_schema");
        if managed.is_some_and(|p| p.as_str().and_then(package_path).is_none()) {
            return refuse("\"storage.managed_schema\" names an unsafe path");
        }
    }
    let background = field("background")
        .map(|v| -> Result<Background, String> {
            let b = object(v, "background", BACKGROUND_KEYS)?;
            let script = b.get("service_worker").and_then(Value::as_str).and_then(package_path);
            let script = script.filter(|s| s.bytes().all(|c| c.is_ascii_alphanumeric() || b"._/-".contains(&c)));
            let Some(script) = script else {
                return refuse("\"background.service_worker\" must name a script by a plain path; \"scripts\" alone is not supported");
            };
            if let Some(list) = b.get("scripts") {
                strings(list, "background.scripts")?;
            }
            let module = match b.get("type").map(Value::as_str) {
                None | Some(Some("classic")) => false,
                Some(Some("module")) => true,
                Some(_) => return refuse("\"background.type\" must be classic or module"),
            };
            Ok(Background { script, module })
        })
        .transpose()?;
    let side_panel = match field("side_panel") {
        Some(v) => {
            let panel = object(v, "side_panel", &["default_path"])?;
            if !apis.contains(&"sidePanel") {
                return refuse("\"side_panel\" needs the \"sidePanel\" permission");
            }
            let path = panel.get("default_path").map(|p| p.as_str().and_then(package_path));
            match path {
                None => None,
                Some(Some(path)) => Some(path),
                Some(None) => return refuse("\"side_panel.default_path\" names an unsafe path"),
            }
        }
        None => None,
    };
    Ok(Manifest {
        name,
        version,
        description: text("description")?.unwrap_or_default(),
        default_locale: text("default_locale")?,
        content_scripts,
        host_permissions: field("host_permissions").map(|v| patterns(v, "host_permissions")).transpose()?.unwrap_or_default(),
        storage,
        unlimited_storage,
        tabs,
        active_tab,
        alarms,
        scripting,
        context_menus,
        font_settings,
        commands: field("commands").map(commands).transpose()?.unwrap_or_default(),
        apis,
        side_panel,
        optional_hosts,
        rule_files,
        rulesets,
        dnr,
        action,
        options,
        background,
        icons: field("icons").map(|v| icons(v, "icons")).transpose()?.unwrap_or_default(),
    })
}

impl Manifest {
    /// Every site pattern the extension wants: `host_permissions` and content-script `matches`.
    pub fn wanted(&self) -> Vec<&Pattern> {
        let scripts = self.content_scripts.iter().filter(|c| !c.main_world).flat_map(|c| &c.matches);
        let mut out: Vec<&Pattern> = self.host_permissions.iter().chain(scripts).collect();
        out.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        out.dedup_by(|a, b| a.as_str() == b.as_str());
        out
    }

    pub fn wants_host(&self, host: &str) -> bool {
        self.wanted().iter().any(|p| p.covers_host(host))
    }

    /// The patterns a server grant for the extension's own pages rests on: `host_permissions` only.
    pub fn server_patterns(&self) -> Vec<String> {
        self.host_permissions.iter().map(|p| p.as_str().to_owned()).collect()
    }

    /// What the consent prompt lists and the install row confirms: API permissions, then site patterns.
    /// An optional API permission is granted like the others; optional sites are listed apart in
    /// `optional_hosts` and never granted.
    pub fn consent(&self) -> (Vec<String>, Vec<String>) {
        let apis = [
            (self.storage, "storage"),
            (self.unlimited_storage, "unlimitedStorage"),
            (self.tabs, "tabs"),
            (self.active_tab, "activeTab"),
            (self.alarms, "alarms"),
            (self.dnr.is_some(), self.dnr.unwrap_or_default()),
            (self.scripting, "scripting"),
            (self.context_menus, "contextMenus"),
            (!self.commands.is_empty(), "commands"),
        ];
        let apis = apis.into_iter().filter(|(on, _)| *on).map(|(_, name)| name.to_owned()).chain(self.apis.iter().map(|a| (*a).to_owned())).collect();
        (apis, self.wanted().iter().map(|p| p.as_str().to_owned()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> Value {
        json!({"manifest_version": 3, "name": "X", "version": "1.2", "browser_specific_settings": {"tarn": {"runtime": 1}, "gecko": {"id": "x@y"}}})
    }

    fn with(key: &str, value: Value) -> Value {
        let mut m = base();
        m[key] = value;
        m
    }

    #[test]
    fn detection_needs_mv3_and_the_tarn_key() {
        assert!(is_tarn(&base()));
        assert!(!is_tarn(&json!({"manifest_version": 3, "name": "X"})));
        assert!(!is_tarn(&json!({"manifest_version": 2, "browser_specific_settings": {"tarn": {"runtime": 1}}})));
        assert!(!is_tarn(&json!({"manifest_version": 3, "browser_specific_settings": {"tarn": {"runtime": 2}}})));
        assert!(parse(&json!({"manifest_version": 3, "name": "X", "version": "1"})).is_ok());
        let mv2 = parse(&json!({"manifest_version": 2, "name": "X", "version": "1", "browser_specific_settings": {"tarn": {"runtime": 1}}}));
        assert!(mv2.unwrap_err().contains("Manifest V3"));
        let mut v2 = base();
        v2["browser_specific_settings"]["tarn"]["runtime"] = json!(2);
        assert!(parse(&v2).unwrap_err().contains("runtime"));
    }

    #[test]
    fn refusals_name_the_offending_key() {
        let cases = [
            (with("permissions", json!(["storage", "history"])), "\"history\""),
            (with("optional_permissions", json!(["bookmarks"])), "\"bookmarks\""),
            (with("web_accessible_resources", json!([{"resources": ["a.png"], "matches": ["<all_urls>"], "use_dynamic_url": 1}])), "\"use_dynamic_url\""),
            (with("web_accessible_resources", json!({"resources": []})), "\"web_accessible_resources\""),
            (with("content_security_policy", json!({"extension_pages": "script-src 'self'", "isolated_world": "x"})), "\"isolated_world\""),
            (with("content_security_policy", json!("script-src 'self'")), "\"content_security_policy\""),
            (with("storage", json!({"managed_schema": "../s.json"})), "\"storage.managed_schema\""),
            (with("storage", json!({"sync": true})), "\"sync\""),
            (with("permissions", json!(["storage", "offscreen", "fontSettings", "debugger"])), "\"debugger\""),
            (with("commands", json!({"a": {"suggested_key": {"default": "Shift+Y"}}})), "\"Shift+Y\""),
            (with("commands", json!({"a": {"suggested_key": {"default": "Ctrl+F13"}}})), "\"Ctrl+F13\""),
            (with("commands", json!({"a": {"suggested_key": {"windows": "MacCtrl+Y"}}})), "\"MacCtrl+Y\""),
            (with("commands", json!({"a": {"suggested_key": {"ios": "Ctrl+Y"}}})), "\"ios\""),
            (with("commands", json!({"a": {"onclick": 1}})), "\"onclick\""),
            (with("content_scripts", json!([{"matches": ["<all_urls>"], "js": ["a.js"], "world": "USER_SCRIPT"}])), "\"world\""),
            (with("content_scripts", json!([{"matches": ["file:///*"], "js": ["a.js"]}])), "file:///*"),
            (with("content_scripts", json!([{"matches": ["<all_urls>"], "js": ["../a.js"]}])), "\"js\""),
            (with("action", json!({"default_popup": "p.html", "browser_style": true})), "\"browser_style\""),
            (with("background", json!({"scripts": ["bg.js"]})), "\"scripts\""),
            (with("options_ui", json!({"page": "o.html", "chrome_style": true})), "\"chrome_style\""),
            (with("options_ui", json!({"page": "../o.html"})), "options page"),
            (with("options_page", json!(7)), "options page"),
            (with("declarative_net_request", json!({"rule_resources": []})), "\"declarativeNetRequest\""),
            (with("incognito", json!("sometimes")), "\"incognito\""),
            (with("optional_host_permissions", json!(["file:///*"])), "file:///*"),
        ];
        for (manifest, named) in cases {
            let why = parse(&manifest).unwrap_err();
            assert!(why.starts_with("This extension cannot be installed: ") && why.contains(named), "{named}: {why}");
        }
        let mut odd = base();
        odd["browser_specific_settings"]["tarn"]["extra"] = json!(1);
        assert!(parse(&odd).unwrap_err().contains("\"extra\""));
    }

    #[test]
    fn a_chrome_manifest_without_the_tarn_key_parses() {
        let m = json!({
            "$schema": "https://json.schemastore.org/chrome-manifest.json",
            "manifest_version": 3, "name": "C", "version": "2.0.1", "version_name": "2.0.1 beta", "key": "abc", "update_url": "https://clients2.google.com/service/update2/crx",
            "minimum_chrome_version": "110", "offline_enabled": true, "incognito": "split",
            "browser_specific_settings": {"gecko": {"id": "c@d"}, "safari": {"strict_min_version": "15"}},
            "permissions": ["storage", "unlimitedStorage", "tabs", "activeTab", "alarms", "declarativeNetRequestWithHostAccess"],
            "optional_permissions": ["tabs"], "optional_host_permissions": ["https://*/*"], "host_permissions": ["https://a.test/*"],
            "background": {"service_worker": "bg.js", "scripts": ["bg.js"]},
            "declarative_net_request": {"rule_resources": [{"id": "r", "enabled": true, "path": "r.json"}]},
            "content_scripts": [{"matches": ["https://a.test/*"], "js": ["c.js"], "world": "ISOLATED", "match_about_blank": true, "match_origin_as_fallback": false}]
        });
        let parsed = parse(&m).unwrap();
        assert!(parsed.tabs && parsed.unlimited_storage && parsed.active_tab && parsed.storage && parsed.alarms);
        assert_eq!(parsed.rule_files, ["r.json"]);
        assert!(parsed.consent().0.contains(&"declarativeNetRequestWithHostAccess".to_owned()), "consent keeps the name the manifest used");
        assert_eq!(parsed.optional_hosts, ["https://*/*".to_owned()]);
        assert!(!parsed.wants_host("b.test"), "an optional host is never wanted");
    }

    #[test]
    fn an_optional_api_permission_is_granted_and_an_optional_site_never_is() {
        let m = json!({"manifest_version": 3, "name": "O", "version": "1", "optional_permissions": ["storage", "alarms"], "optional_host_permissions": ["https://a.test/*"]});
        let parsed = parse(&m).unwrap();
        assert!(parsed.storage && parsed.alarms);
        assert_eq!(parsed.consent(), (vec!["storage".to_owned(), "alarms".to_owned()], Vec::<String>::new()));
        assert_eq!(parsed.optional_hosts, ["https://a.test/*".to_owned()]);
        assert!(!parsed.wants_host("a.test"));
    }

    #[test]
    fn keys_that_would_widen_access_are_kept_and_grant_nothing() {
        let mut m = with("content_scripts", json!([{"matches": ["<all_urls>"], "js": ["a.js"], "world": "MAIN"}, {"matches": ["<all_urls>"], "js": ["b.js"]}]));
        m["web_accessible_resources"] =
            json!([{"resources": ["a.png"], "matches": ["<all_urls>"], "use_dynamic_url": true}, {"resources": ["b"], "extension_ids": ["x"]}]);
        m["content_security_policy"] = json!({"extension_pages": "script-src 'self' https://cdn.test; connect-src *", "sandbox": "sandbox"});
        m["storage"] = json!({"managed_schema": "/schema.json"});
        m["permissions"] = json!(["offscreen", "userScripts", "fontSettings"]);
        let parsed = parse(&m).unwrap();
        assert_eq!(parsed.content_scripts.iter().map(|c| c.main_world).collect::<Vec<_>>(), [true, false]);
        assert!(parsed.font_settings);
        assert_eq!(parsed.consent().0, Vec::<String>::new(), "nothing granted, nothing to consent to");
        let main = with("content_scripts", json!([{"matches": ["https://main.test/*"], "js": ["a.js"], "world": "MAIN"}]));
        assert!(!parse(&main).unwrap().wants_host("main.test"), "a MAIN-world script asks for no site");
    }

    #[test]
    fn popular_manifest_shapes_parse_or_refuse_by_the_named_key() {
        let shapes = [
            (
                json!({"manifest_version": 3, "name": "Dark Reader", "version": "4.9.1", "permissions": ["alarms", "storage", "scripting", "fontSettings"],
                       "optional_permissions": ["contextMenus"], "host_permissions": ["<all_urls>"], "background": {"service_worker": "background.js"},
                       "commands": {"toggle": {"suggested_key": {"default": "Alt+Shift+D"}}}}),
                None,
            ),
            (
                json!({"manifest_version": 3, "name": "Vimium", "version": "2.1", "permissions": ["tabs", "bookmarks", "history", "storage", "sessions", "notifications", "scripting", "webNavigation"],
                       "background": {"service_worker": "bg.js"}, "web_accessible_resources": [{"resources": ["x"], "matches": ["<all_urls>"]}]}),
                Some("\"bookmarks\""),
            ),
            (
                json!({"manifest_version": 3, "name": "Refined GitHub", "version": "24.1.1", "permissions": ["storage", "scripting", "alarms"], "host_permissions": ["https://github.com/*"],
                       "content_scripts": [{"matches": ["https://github.com/*"], "js": ["a.js"], "run_at": "document_end"}], "options_ui": {"page": "o.html", "open_in_tab": true}}),
                None,
            ),
            (
                json!({"manifest_version": 3, "name": "Video Speed Controller", "version": "1.0", "permissions": ["storage"], "commands": {"slower": {}},
                       "content_scripts": [{"matches": ["<all_urls>"], "js": ["inject.js"], "all_frames": true, "match_about_blank": true}]}),
                None,
            ),
            (
                json!({"manifest_version": 3, "name": "uBlock Origin Lite", "version": "2024.1", "permissions": ["activeTab", "declarativeNetRequest", "scripting", "storage", "offscreen"],
                       "host_permissions": ["<all_urls>"], "declarative_net_request": {"rule_resources": [{"id": "d", "enabled": true, "path": "d.json"}]}}),
                None,
            ),
        ];
        for (manifest, named) in shapes {
            match (parse(&manifest), named) {
                (Ok(_), None) => {}
                (Err(why), Some(named)) => assert!(why.contains(named), "{named}: {why}"),
                (result, named) => panic!("{named:?}: {result:?}"),
            }
        }
    }

    #[test]
    fn commands_keep_their_suggested_keys_per_platform() {
        let m = with(
            "commands",
            json!({
                "_execute_action": {"suggested_key": {"default": "Ctrl+Shift+Y", "mac": "MacCtrl+Shift+Y"}},
                "toggle": {"suggested_key": {"default": "Alt+Shift+D"}, "description": "__MSG_toggle__", "global": true},
                "next": {"suggested_key": {"linux": "Ctrl+Period", "default": "MediaNextTrack"}},
                "quiet": {}
            }),
        );
        let mut m = m;
        m["permissions"] = json!(["contextMenus", "scripting"]);
        let parsed = parse(&m).unwrap();
        assert!(parsed.context_menus && parsed.scripting);
        assert_eq!(parsed.consent().0, ["scripting", "contextMenus", "commands"]);
        let get = |name: &str| parsed.commands.iter().find(|c| c.name == name).unwrap();
        let action = get("_execute_action");
        assert_eq!(action.shortcut(Platform::Mac).unwrap().label(true), "\u{2303}\u{21e7}Y");
        assert_eq!(action.shortcut(Platform::Windows).unwrap().label(false), "Ctrl+Shift+Y");
        assert_eq!(get("toggle").shortcut(Platform::Mac).unwrap().label(true), "\u{2325}\u{21e7}D");
        assert_eq!(get("toggle").description, "__MSG_toggle__");
        assert_eq!(get("next").shortcut(Platform::Linux).unwrap().label(false), "Ctrl+Period");
        assert!(get("next").shortcut(Platform::Windows).is_none(), "a media key is never bound");
        assert!(get("quiet").shortcut(Platform::Linux).is_none());
        let many: serde_json::Map<String, Value> = (0..=MAX_COMMANDS).map(|i| (format!("c{i}"), json!({}))).collect();
        assert!(parse(&with("commands", Value::Object(many))).is_err());
    }

    #[test]
    fn the_subset_parses_with_defaults() {
        let mut m = with("content_scripts", json!([{"matches": ["*://*.a.test/*"], "js": ["/c.js"], "css": ["./c.css"]}]));
        m["permissions"] = json!(["storage", "declarativeNetRequest", "alarms"]);
        m["host_permissions"] = json!(["https://b.test/*"]);
        m["declarative_net_request"] =
            json!({"rule_resources": [{"id": "r", "enabled": true, "path": "rules.json"}, {"id": "s", "enabled": false, "path": "off.json"}]});
        m["background"] = json!({"service_worker": "bg.js", "type": "module"});
        m["action"] = json!({"default_popup": "popup.html", "default_icon": {"16": "i16.png", "48": "i48.png"}});
        m["description"] = json!("about");
        m["options_ui"] = json!({"page": "/ui/options.html", "open_in_tab": true});
        let parsed = parse(&m).unwrap();
        let script = &parsed.content_scripts[0];
        assert_eq!((script.run_at, script.all_frames), (RunAt::DocumentIdle, false));
        assert_eq!(script.js, ["c.js"]);
        assert_eq!(parsed.rule_files, ["rules.json"]);
        assert_eq!(parsed.options.as_deref(), Some("ui/options.html"));
        assert!(parsed.background.as_ref().unwrap().module && parsed.storage && parsed.alarms && !parsed.active_tab);
        assert!(parsed.wants_host("x.a.test") && parsed.wants_host("b.test") && !parsed.wants_host("c.test"));
        assert_eq!(
            parsed.consent(),
            (
                vec!["storage".to_owned(), "alarms".to_owned(), "declarativeNetRequest".to_owned()],
                vec!["*://*.a.test/*".to_owned(), "https://b.test/*".to_owned()]
            )
        );
        let icons = &parsed.action.as_ref().unwrap().icons;
        assert_eq!(select_icon(icons, 32), Some("i48.png"));
        assert_eq!(select_icon(icons, 16), Some("i16.png"));
        assert_eq!(select_icon(icons, 128), Some("i48.png"));
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A plain Manifest V3 package that uses the `chrome.*` namespace the way Chrome extensions do
//! runs in a real WebKit view, under Tarn's protections. It opens a window, so it runs only when
//! asked: `cargo test -p engine --test chrome_extension_webkit -- --ignored`.

#[cfg(target_os = "macos")]
mod window {
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use engine::extensions::{Enabled, Extension};
    use engine::nav_policy::Site;
    use engine::{DataStore, Event, Host, WebView};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
    use raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
    use serde_json::Value;
    use shield::ShieldLevel;

    struct View(Retained<objc2_app_kit::NSView>);

    impl HasWindowHandle for View {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::from(&*self.0).cast()));
            // SAFETY: the view outlives the borrowed handle.
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    fn spin(seconds: f64, done: &dyn Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        while !done() && Instant::now() < until {
            NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.05));
        }
    }

    fn serve(seen: Arc<Mutex<Vec<String>>>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let seen = seen.clone();
                std::thread::spawn(move || {
                    let mut first = String::new();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    reader.read_line(&mut first).ok();
                    while reader.read_line(&mut String::new()).unwrap_or(0) > 2 {}
                    let path = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
                    seen.lock().unwrap().push(path.clone());
                    let body = if path == "/page" {
                        "<title>PAGE</title><p>page</p><script>document.documentElement.dataset.main = typeof (window.chrome && chrome.runtime && chrome.runtime.id); document.documentElement.dataset.browser = typeof window.browser + ':' + (window.browser && Object.getOwnPropertyNames(window.browser).join()) + ':' + typeof window.chrome</script>"
                    } else if path.starts_with("/steps") {
                        "<title>STEPS</title><script>history.pushState({}, '', '/stepped')</script>"
                    } else {
                        "<title>OTHER</title><p>other</p>"
                    };
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).ok();
                });
            }
        });
        port
    }

    const MANIFEST: &str = r#"{
  "manifest_version": 3, "name": "__MSG_name__", "version": "1.0", "default_locale": "en",
  "permissions": ["storage", "tabs", "alarms", "declarativeNetRequest", "scripting", "contextMenus"],
  "host_permissions": ["<all_urls>"],
  "background": {"service_worker": "bg.js"},
  "action": {"default_popup": "popup.html", "default_title": "T"},
  "options_ui": {"page": "options.html", "open_in_tab": true},
  "content_scripts": [{"matches": ["<all_urls>"], "js": ["content.js"]}],
  "declarative_net_request": {"rule_resources": [{"id": "r", "enabled": true, "path": "rules.json"}]}
}"#;

    const RULES: &str =
        r#"[{"id": 1, "priority": 1, "action": {"type": "block"}, "condition": {"urlFilter": "/blocked-by-dnr", "resourceTypes": ["xmlhttprequest"]}}]"#;

    const MESSAGES: &str = r#"{"name": {"message": "Chrome fixture"}, "greet": {"message": "hello $1"}}"#;

    const CONTENT: &str = r#"
if (location.pathname === "/stepped") chrome.runtime.sendMessage({q: "back"});
document.title += " injected";
const r = {};
const out = document.createElement("pre");
document.body.append(out);
const show = () => { out.textContent = JSON.stringify(r); };
const step = async (name, run) => { try { r[name] = await run(); } catch (e) { r[name] = "ERR:" + e.message; } show(); };
chrome.runtime.onMessage.addListener((m, sender, send) => { if (m.q === "to-content") send({from: "content", sender: sender.id === chrome.runtime.id}); });
chrome.runtime.onConnect.addListener((port) => port.onMessage.addListener((m) => port.postMessage({echo: m, side: "content"})));
chrome.storage.onChanged.addListener((changes, area) => {
  for (const who of ["popup", "options", "alarm"]) if (changes[who]) r[who] = changes[who].newValue;
  r.contentChanged = (r.contentChanged || 0) + 1;
  show();
});
(async () => {
  await step("callbackMessage", () => new Promise((resolve) => chrome.runtime.sendMessage({q: "ping"}, resolve)));
  await step("promiseMessage", () => chrome.runtime.sendMessage({q: "ping"}));
  await step("asyncMessage", () => chrome.runtime.sendMessage({q: "async"}));
  await step("i18n", () => chrome.i18n.getMessage("greet", ["content"]));
  await step("url", () => chrome.runtime.getURL("data.txt"));
  await step("id", () => typeof chrome.runtime.id === "string" && chrome.runtime.id.length > 0);
  await step("manifest", () => chrome.runtime.getManifest().version);
  await step("local", async () => {
    await new Promise((resolve) => chrome.storage.local.set({a: 1}, resolve));
    const viaCallback = await new Promise((resolve) => chrome.storage.local.get("a", resolve));
    const viaPromise = await chrome.storage.local.get({a: 0, missing: "default"});
    return [viaCallback.a, viaPromise.a, viaPromise.missing];
  });
  await step("sync", async () => {
    await chrome.storage.sync.set({s: 2});
    return (await chrome.storage.sync.get("s")).s;
  });
  await step("port", () => new Promise((resolve) => {
    const port = chrome.runtime.connect({name: "c"});
    port.onMessage.addListener((m) => { resolve(m); port.disconnect(); });
    port.postMessage("hi");
  }));
  await step("browser", () => document.documentElement.dataset.browser);
  await step("main", () => document.documentElement.dataset.main);
  await step("dnr", () => fetch("/blocked-by-dnr").then(() => "loaded", () => "blocked"));
  await step("worker", () => chrome.runtime.sendMessage({q: "selftest"}));
  await step("optionsFromWorker", () => chrome.runtime.sendMessage({q: "open-options"}));
  r.done = true;
  show();
})();
"#;

    const BACKGROUND: &str = r#"
let recorded = Promise.resolve();
chrome.runtime.onStartup.addListener(async () => chrome.storage.local.set({started: ((await chrome.storage.local.get("started")).started || 0) + 1}));
chrome.runtime.onInstalled.addListener(async (d) => chrome.storage.local.set({installed: [...((await chrome.storage.local.get("installed")).installed || []), d.reason]}));
chrome.storage.onChanged.addListener((c, area) => {
  if (area === "session") return;
  recorded = recorded.then(async () => {
    const {changes = []} = await chrome.storage.session.get("changes");
    await chrome.storage.session.set({changes: [...changes, area + ":" + Object.keys(c).join()]});
  });
});
chrome.alarms.onAlarm.addListener(async (a) => {
  const {alarmCreated} = await chrome.storage.local.get("alarmCreated");
  await chrome.storage.local.set({alarm: {name: a.name, after: Date.now() - alarmCreated}});
});
chrome.storage.local.get("alarmCreated").then(({alarmCreated}) => {
  if (alarmCreated) return;
  const now = Date.now();
  chrome.storage.local.set({alarmCreated: now});
  chrome.alarms.create("tick", {when: now + 700});
});
async function selftest(tabId) {
  const out = {};
  const tabs = await chrome.tabs.query({});
  out.tabUrls = tabs.map((t) => t.url || null);
  out.toContent = await chrome.tabs.sendMessage(tabId, {q: "to-content"});
  out.packaged = (await (await fetch(chrome.runtime.getURL("data.txt"))).text()).trim();
  out.i18n = chrome.i18n.getMessage("greet", ["worker"]);
  await chrome.storage.sync.set({w: 3});
  out.sync = (await chrome.storage.sync.get("w")).w;
  out.tabPort = await new Promise((resolve) => {
    const port = chrome.tabs.connect(tabId, {name: "w"});
    port.onMessage.addListener((m) => { resolve(m); port.disconnect(); });
    port.postMessage("yo");
  });
  out.dnr = await fetch("http://127.0.0.1:__PORT__/blocked-by-dnr").then(() => "loaded", () => "blocked");
  out.scripting = (await chrome.scripting.executeScript({target: {tabId}, func: () => 40 + 2}))[0].result;
  out.windows = (await chrome.windows.getAll()).length;
  out.menu = await new Promise((resolve) => chrome.contextMenus.create({id: "m", title: "m"}, () => resolve(chrome.runtime.lastError ? String(chrome.runtime.lastError.message) : "created")));
  out.created = await chrome.tabs.create({url: "http://127.0.0.1:__PORT__/created"}).then((t) => Boolean(t), (e) => String(e));
  out.lifecycle = await chrome.storage.local.get(["installed", "started"]);
  await chrome.action.setBadgeText({text: "7"});
  out.badge = await chrome.action.getBadgeText({});
  out.alarms = (await chrome.alarms.getAll()).map((a) => a.name);
  await recorded;
  out.changes = (await chrome.storage.session.get("changes")).changes;
  return out;
}
chrome.runtime.onMessage.addListener((m, sender, send) => {
  if (m.q === "ping") { send({pong: true, tab: Boolean(sender.tab && sender.tab.id), url: sender.url}); return; }
  if (m.q === "back") { chrome.tabs.goBack(sender.tab.id); return; }
  if (m.q === "async") { setTimeout(() => send({late: true}), 100); return true; }
  if (m.q === "selftest") { selftest(sender.tab.id).then(send, (e) => send({error: String(e)})); return true; }
  if (m.q === "open-options") { chrome.runtime.openOptionsPage(); send(true); return; }
  if (m.q === "report") { chrome.storage.local.set({[m.who]: m.data}); }
});
chrome.runtime.onConnect.addListener((port) => port.onMessage.addListener((m) => port.postMessage({echo: m, side: "worker", name: port.name})));
"#;

    const REPORT: &str = r#"
(async () => {
  const data = {};
  data.i18n = chrome.i18n.getMessage("greet", ["page"]);
  data.message = await chrome.runtime.sendMessage({q: "ping"});
  data.stored = (await chrome.storage.local.get("a")).a;
  data.id = typeof chrome.runtime.id;
  data.who = WHO;
  data.at = Date.now();
  AFTER
  chrome.runtime.sendMessage({q: "report", who: WHO, data});
})();
"#;

    fn page_script(who: &str, after: &str) -> String {
        REPORT.replace("WHO", &format!("{who:?}")).replace("AFTER", after)
    }

    fn fixture(port: u16, version: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("manifest.json", &MANIFEST.replace("\"1.0\"", &format!("{version:?}")));
        write("rules.json", RULES);
        write("_locales/en/messages.json", MESSAGES);
        write("bg.js", &BACKGROUND.replace("__PORT__", &port.to_string()));
        write("content.js", CONTENT);
        write("data.txt", "packaged\n");
        write("popup.html", "<p>popup</p><script src=\"popup.js\"></script>");
        write("popup.js", &page_script("popup", "setTimeout(() => chrome.runtime.openOptionsPage(), 2000);"));
        write("options.html", "<p>options</p><script src=\"options.js\"></script>");
        write("options.js", &page_script("options", ""));
        dir
    }

    struct Page {
        view: WebView,
        origin: url::Url,
        last: Rc<RefCell<String>>,
    }

    impl Page {
        fn results(&self) -> Option<Value> {
            let slot = self.last.clone();
            self.view.page_text(&self.origin, 100_000, move |_, text| *slot.borrow_mut() = text);
            let text = self.last.borrow();
            serde_json::from_str(&text[text.find('{')?..]).ok()
        }
    }

    pub fn run() {
        let mtm = MainThreadMarker::new().expect("main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = serve(seen.clone());
        let dir = fixture(port, "1.0");
        let extension = unpacked(&dir);
        assert_eq!(extension.name(), "Chrome fixture", "the manifest name comes from _locales");
        let (apis, _) = extension.api_permissions();

        let uuid = "6A1B2C3D-0000-4000-8000-00000000E716";
        DataStore::wipe_extensions(uuid);
        DataStore::wipe_persistent(uuid);
        spin(3.0, &|| false);
        let data = DataStore::persistent(uuid, uuid, Rc::new(|_| {})).unwrap();
        let enable_at = |extension: &Extension, allowed: &[&str], blocked: &[&str]| {
            let enabled = Enabled {
                extension: extension.clone(),
                all_sites: false,
                confirmed: apis.clone(),
                allowed: allowed.iter().map(|h| h.to_string()).collect(),
                denied: Vec::new(),
                bitwarden: false,
            };
            data.set_extensions(&[enabled], &blocked.iter().map(|h| h.to_string()).collect::<Vec<_>>(), ShieldLevel::Standard);
        };
        let enable = |allowed: &[&str], blocked: &[&str]| enable_at(&extension, allowed, blocked);
        enable(&[], &[]);
        assert_eq!(data.running_extensions(), ["chrome-1"]);
        spin(2.0, &|| false);

        // SAFETY: main-thread creation of a fresh window.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(100., 100.), NSSize::new(800., 600.)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the window is not released on close; this binding owns it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.makeKeyAndOrderFront(None);
        let host = Host::from_window(&View(window.contentView().unwrap())).unwrap();
        let moved: Rc<RefCell<Vec<String>>> = Rc::default();
        let heard = moved.clone();
        let sink = Rc::new(move |e: Event| match e {
            Event::Prompt(p) => p.decline(),
            Event::UrlChanged { url, .. } => heard.borrow_mut().push(url.to_string()),
            _ => {}
        });
        let site_for: engine::SiteFor = Rc::new(|_| Site::new(ShieldLevel::Standard));
        let open = |url: &str| {
            let view =
                WebView::new(&host, &data, ShieldLevel::Standard, engine::Features { filtered: true, extensions: true }, false, site_for.clone(), sink.clone());
            view.set_frame(0., 0., 800., 600.);
            view.load(&url::Url::parse(url).unwrap());
            view
        };

        let other = open(&format!("http://localhost:{port}/other"));
        spin(4.0, &|| false);
        assert_eq!(other.title(), "OTHER", "an ungranted host is not touched");

        enable(&["127.0.0.1"], &[]);
        let address = format!("http://127.0.0.1:{port}/page");
        let granted = Page { view: open(&address), origin: url::Url::parse(&address).unwrap(), last: Rc::default() };
        granted.view.set_visible(true);
        spin(20.0, &|| granted.results().is_some_and(|r| r["done"] == true));
        let r = granted.results().unwrap_or_else(|| panic!("nothing reported; title {:?} text {:?}", granted.view.title(), granted.last.borrow()));
        println!("results: {r:#}");
        assert_eq!(other.title(), "OTHER");
        assert_eq!(granted.view.title(), "PAGE injected", "the content script runs on the granted host");

        let ok = |name: &str, actual: &Value, expected: Value| assert_eq!(*actual, expected, "{name}: {r:#}");
        ok("callback sendMessage", &r["callbackMessage"]["pong"], true.into());
        ok("promise sendMessage", &r["promiseMessage"]["pong"], true.into());
        ok("sender.tab", &r["promiseMessage"]["tab"], true.into());
        ok("async sendResponse", &r["asyncMessage"]["late"], true.into());
        ok("i18n in a content script", &r["i18n"], "hello content".into());
        let url = r["url"].as_str().unwrap_or_default();
        assert!(url.ends_with("/data.txt") && url.contains("://"), "getURL: {url}");
        ok("runtime.id", &r["id"], true.into());
        ok("getManifest", &r["manifest"], "1.0".into());
        ok("storage.local", &r["local"], serde_json::json!([1, 1, "default"]));
        ok("storage.sync", &r["sync"], 2.into());
        ok("runtime.connect", &r["port"]["side"], "worker".into());
        ok("runtime.connect name", &r["port"]["name"], "c".into());
        ok("the page's own world sees no extension api", &r["main"], "undefined".into());
        ok("the page's own world sees only WebKit's browser.runtime", &r["browser"], "object:runtime:undefined".into());
        ok("DNR blocks the page's request", &r["dnr"], "blocked".into());
        let w = &r["worker"];
        ok("tabs.sendMessage", &w["toContent"]["from"], "content".into());
        ok("worker fetch of a packaged file", &w["packaged"], "packaged".into());
        ok("i18n in the worker", &w["i18n"], "hello worker".into());
        ok("storage.sync in the worker", &w["sync"], 3.into());
        ok("tabs.connect", &w["tabPort"]["side"], "content".into());
        ok("DNR blocks the worker's request", &w["dnr"], "blocked".into());
        ok("windows.getAll", &w["windows"], 1.into());
        ok("contextMenus.create", &w["menu"], "created".into());
        ok("tabs.create of a web page from an unpacked extension is refused", &w["created"], false.into());
        ok("runtime.onInstalled fires once on install", &w["lifecycle"]["installed"], serde_json::json!(["install"]));
        ok("runtime.onStartup does not fire on install", &w["lifecycle"]["started"], Value::Null);
        ok("scripting.executeScript", &w["scripting"], 42.into());
        ok("action badge", &w["badge"], "7".into());
        ok("alarms.create and getAll", &w["alarms"], serde_json::json!(["tick"]));
        let changes = w["changes"].to_string();
        assert!(changes.contains("local:a") && changes.contains("sync:s"), "storage.onChanged in the worker: {changes}");
        assert!(r["contentChanged"].as_u64().unwrap_or(0) >= 1, "storage.onChanged in the content script: {r:#}");
        let urls = w["tabUrls"].as_array().unwrap();
        assert!(urls.iter().any(|u| u.as_str().is_some_and(|u| u.ends_with("/page"))), "the granted tab shows its url: {urls:?}");
        assert!(urls.iter().any(Value::is_null), "an ungranted tab shows none: {urls:?}");
        let seen_now = seen.lock().unwrap().clone();
        assert!(!seen_now.iter().any(|p| p == "/blocked-by-dnr"), "the rule stopped both requests before the network: {seen_now:?}");
        assert!(!seen_now.iter().any(|p| p == "/created"), "no tab opened: {seen_now:?}");

        spin(3.0, &|| false);
        assert!(granted.results().unwrap()["options"].is_null(), "the worker alone cannot open the options page of an unpacked extension");
        extension_popup(&data, &extension, &granted);
        spin(45.0, &|| granted.results().is_some_and(|r| r["alarm"]["name"] == "tick"));
        let alarm = granted.results().unwrap()["alarm"].clone();
        assert_eq!(alarm["name"], "tick", "alarms.onAlarm fires: {alarm}");
        assert!(alarm["after"].as_f64().is_some_and(|ms| ms >= 30_000.0), "alarms.onAlarm waits for the 30 second minimum: {alarm}");

        enable(&["127.0.0.1", "localhost"], &["localhost"]);
        other.reload();
        spin(3.0, &|| false);
        assert_eq!(other.title(), "OTHER", "a Lockdown host stays denied even when allowed");

        let newer = fixture(port, "1.1");
        let updated = unpacked(&newer);
        enable_at(&updated, &["127.0.0.1"], &[]);
        let again = Page { view: open(&address), origin: url::Url::parse(&address).unwrap(), last: Rc::default() };
        again.view.set_visible(true);
        spin(20.0, &|| again.results().is_some_and(|r| r["done"] == true));
        let r = again.results().unwrap_or_else(|| panic!("nothing reported after the update; title {:?}", again.view.title()));
        let lifecycle = &r["worker"]["lifecycle"];
        assert_eq!(lifecycle["installed"], serde_json::json!(["install", "update"]), "runtime.onInstalled fires on update: {r:#}");
        assert_eq!(lifecycle["started"], Value::Null, "runtime.onStartup does not fire on update: {r:#}");

        moved.borrow_mut().clear();
        let steps = open(&format!("http://127.0.0.1:{port}/steps"));
        steps.set_visible(true);
        let back = || moved.borrow().last().is_some_and(|url| url.ends_with("/steps")) && moved.borrow().iter().any(|url| url.ends_with("/stepped"));
        spin(20.0, &back);
        assert!(back(), "an extension's Back within a page is reported: {:?}", moved.borrow());

        DataStore::wipe_extensions(uuid);
        DataStore::wipe_persistent(uuid);
        window.close();
        println!("chrome_extension_webkit: ok");
    }

    fn unpacked(dir: &tempfile::TempDir) -> Extension {
        let loaded: Rc<RefCell<Option<Extension>>> = Rc::default();
        let slot = loaded.clone();
        Extension::unpacked(dir.path(), "chrome-1", move |e| *slot.borrow_mut() = Some(e.expect("the plain package loads")));
        spin(10.0, &|| loaded.borrow().is_some());
        loaded.borrow_mut().take().expect("package loaded")
    }

    fn extension_popup(data: &DataStore, extension: &Extension, granted: &Page) {
        data.open_extension_popup(extension, None);
        spin(15.0, &|| granted.results().is_some_and(|r| r["popup"].is_object()));
        let r = granted.results().unwrap();
        println!("popup: {:#}", r["popup"]);
        assert_eq!(r["popup"]["i18n"], "hello page", "popup: {r:#}");
        assert_eq!(r["popup"]["message"]["pong"], true, "popup: {r:#}");
        assert_eq!(r["popup"]["stored"], 1, "popup: {r:#}");
        spin(15.0, &|| granted.results().is_some_and(|r| r["options"].is_object()));
        let r = granted.results().unwrap_or_else(|| panic!("title {:?}", granted.view.title()));
        println!("options: {:#}", r["options"]);
        assert_eq!(r["options"]["i18n"], "hello page", "options: {r:#}");
        let opened = r["options"]["at"].clone();
        data.open_extension_options(extension);
        spin(15.0, &|| granted.results().is_some_and(|r| r["options"]["at"] != opened));
        assert_ne!(granted.results().unwrap()["options"]["at"], opened, "the Options button opens the page without a popup");
    }
}

fn main() {
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("chrome_extension_webkit: skipped (opens a window; pass --ignored)");
    } else if cfg!(target_os = "macos") {
        #[cfg(target_os = "macos")]
        window::run();
    }
}

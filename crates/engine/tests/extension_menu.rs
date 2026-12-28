// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Extension entries in a real WebKit view's page menu: the menu asks `set_extension_menu` with
//! the page and the selected text, shows a submenu per extension with the entries nested and
//! checked as listed, and a choice reaches the shell with the selection left for it to read. It
//! opens a window, so it runs only when asked: `cargo test -p engine --test extension_menu -- --ignored`.

#[cfg(target_os = "macos")]
mod window {
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use engine::nav_policy::Site;
    use engine::tarn_ext::{ExtensionView, MenuContext, MenuEntry, MenuKind};
    use engine::{DataStore, Event, Host, WebView};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSControlStateValueOn, NSMenu, NSMenuItem, NSUserInterfaceItemIdentification, NSView,
        NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSDate, NSObject, NSPoint, NSRect, NSRunLoop, NSSize, NSString};
    use objc2_web_kit::WKWebView;
    use raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
    use shield::ShieldLevel;
    use url::Url;

    struct View(Retained<NSView>);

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

    const PAGE: &str = "<p id=p>green tea</p><script>getSelection().selectAllChildren(document.getElementById('p'))</script>";

    fn serve() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0; 4096];
                if stream.read(&mut buf).unwrap_or(0) == 0 {
                    continue;
                }
                let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", PAGE.len());
                stream.write_all(head.as_bytes()).ok();
                stream.write_all(PAGE.as_bytes()).ok();
            }
        });
        port
    }

    fn web_view(view: &NSView) -> Option<Retained<WKWebView>> {
        view.subviews().iter().find_map(|v| v.clone().downcast::<WKWebView>().ok().or_else(|| web_view(&v)))
    }

    fn entry(id: &str, title: &str, kind: MenuKind, depth: usize) -> MenuEntry {
        MenuEntry { id: id.into(), title: title.into(), kind, checked: kind == MenuKind::Checkbox, enabled: id != "off", depth }
    }

    pub fn run() {
        let mtm = MainThreadMarker::new().expect("main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        // SAFETY: main-thread creation of a fresh window, which this test owns.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(100., 100.), NSSize::new(800., 600.)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.makeKeyAndOrderFront(None);
        let content = window.contentView().unwrap();
        let host = Host::from_window(&View(content.clone())).unwrap();
        let data = DataStore::ephemeral(Rc::new(|_| {})).unwrap();
        let url = Url::parse(&format!("http://127.0.0.1:{}/", serve())).unwrap();
        let events: Rc<RefCell<Vec<Event>>> = Rc::default();
        let sink = {
            let events = events.clone();
            Rc::new(move |e: Event| events.borrow_mut().push(e))
        };
        let site_for: engine::SiteFor = Rc::new(|_| Site::new(ShieldLevel::Standard));
        let view = WebView::new(&host, &data, ShieldLevel::Standard, engine::Features { filtered: true, extensions: false }, false, site_for, sink);
        view.set_frame(0., 0., 800., 600.);
        let asked: Rc<RefCell<Vec<MenuContext>>> = Rc::default();
        let seen = asked.clone();
        view.set_extension_menu(Rc::new(move |ctx: &MenuContext| {
            seen.borrow_mut().push(ctx.clone());
            let entries = vec![
                entry("look", &format!("Look up {}", ctx.selection.clone().unwrap_or_default()), MenuKind::Normal, 0),
                entry("more", "More", MenuKind::Normal, 0),
                entry("dark", "Dark", MenuKind::Checkbox, 1),
                entry("line", "", MenuKind::Separator, 1),
                entry("off", "Off", MenuKind::Normal, 1),
            ];
            vec![("abc".into(), "Helper".into(), entries)]
        }));
        view.load(&url);
        let finished = || events.borrow().iter().any(|e| matches!(e, Event::Finished { .. }));
        spin(10.0, &finished);
        assert!(finished(), "the page loaded");
        spin(0.5, &|| false);

        let wk = web_view(&content).expect("a WebKit view");
        // SAFETY: main-thread reads of the live web view's UI delegate.
        let delegate: Retained<AnyObject> = unsafe { msg_send![&*wk, UIDelegate] };
        let proposed = NSMenu::new(mtm);
        let copy = NSMenuItem::new(mtm);
        copy.setIdentifier(Some(&NSString::from_str("WKMenuItemIdentifierCopy")));
        proposed.addItem(&copy);
        let element = NSObject::new();
        // SAFETY: Tarn's delegate implements the method WebKit calls as a page's menu opens, with these types.
        let menu: Retained<NSMenu> = unsafe { msg_send![&*delegate, _webView: &*wk, contextMenu: &*proposed, forElement: &*element] };

        let ctx = asked.borrow().last().cloned().expect("the menu asked for the extensions' entries");
        assert_eq!(ctx.page.as_ref(), Some(&url));
        assert_eq!(ctx.selection.as_deref(), Some("green tea"), "the selected text, read as the menu opens");
        let group = menu.itemArray().iter().last().expect("the extension's entry");
        assert_eq!(group.title().to_string(), "Helper");
        let entries = group.submenu().expect("a submenu per extension");
        assert_eq!(entries.itemArray().iter().map(|i| i.title().to_string()).collect::<Vec<_>>(), ["Look up green tea", "More"]);
        let more = entries.itemArray().objectAtIndex(1).submenu().expect("children below their parent");
        let below: Vec<_> = more.itemArray().iter().collect();
        assert_eq!((below[0].state(), below[1].isSeparatorItem(), below[2].isEnabled()), (NSControlStateValueOn, true, false));

        events.borrow_mut().clear();
        more.performActionForItemAtIndex(0);
        let chosen = events.borrow().iter().find_map(|e| match e {
            Event::ExtensionMenu { install_id, id, ctx } => Some((install_id.clone(), id.clone(), (**ctx).clone())),
            _ => None,
        });
        assert_eq!(chosen, Some(("abc".to_owned(), "dark".to_owned(), ctx.unread())), "the choice, its selection left for the shell to read");
        let offered = || {
            let (proposed, search) = (NSMenu::new(mtm), NSMenuItem::new(mtm));
            search.setIdentifier(Some(&NSString::from_str("WKMenuItemIdentifierSearchWeb")));
            search.setTitle(&NSString::from_str("Search with Google"));
            proposed.addItem(&search);
            // SAFETY: as above.
            let _: Retained<NSMenu> = unsafe { msg_send![&*delegate, _webView: &*wk, contextMenu: &*proposed, forElement: &*element] };
            (search.title().to_string(), proposed)
        };
        assert_eq!(offered().0, "Search with Google", "until the shell names its own");
        view.set_search_menu(None);
        assert!(!offered().1.itemArray().iter().any(|i| i.title().to_string().starts_with("Search with")), "where the shell offers no search");
        view.set_search_menu(Some("Search with Ecosia".into()));
        let (title, menu) = offered();
        assert_eq!(title, "Search with Ecosia");
        events.borrow_mut().clear();
        menu.performActionForItemAtIndex(0);
        assert!(events.borrow().iter().any(|e| matches!(e, Event::SearchSelection(text) if text == "green tea")), "{:?}", events.borrow());
        view.set_plain_menu();
        let (_, menu) = offered();
        assert_eq!(menu.numberOfItems(), 0, "no entry the shell would drop, the extensions' included");
        drop(view);
        window.close();
        println!("extension_menu: ok");
    }
}

fn main() {
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("extension_menu: skipped (opens a window; pass --ignored)");
    } else if cfg!(target_os = "macos") {
        #[cfg(target_os = "macos")]
        window::run();
    }
}

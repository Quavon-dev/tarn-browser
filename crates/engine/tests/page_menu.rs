// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The entries `set_page_entries` adds to a WebKit view's own menu, in a view no window shows.

#[cfg(target_os = "macos")]
fn main() {
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use engine::nav_policy::Site;
    use engine::{DataStore, Event, Host, WebView};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, msg_send};
    use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem, NSUserInterfaceItemIdentification, NSView};
    use objc2_foundation::{NSDate, NSObject, NSRunLoop, NSString};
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

    fn web_view(view: &NSView) -> Option<Retained<WKWebView>> {
        view.subviews().iter().find_map(|v| v.clone().downcast::<WKWebView>().ok().or_else(|| web_view(&v)))
    }

    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.finishLaunching();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            if stream.read(&mut [0; 4096]).unwrap_or(0) > 0 {
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 8\r\nConnection: close\r\n\r\n<p>tea</").ok();
            }
        }
    });

    let content = NSView::new(mtm);
    let host = Host::from_window(&View(content.clone())).unwrap();
    let data = DataStore::ephemeral(Rc::new(|_| {})).unwrap();
    let events: Rc<RefCell<Vec<Event>>> = Rc::default();
    let sink = {
        let events = events.clone();
        Rc::new(move |e: Event| events.borrow_mut().push(e))
    };
    let site_for: engine::SiteFor = Rc::new(|_| Site::new(ShieldLevel::Standard));
    let view = WebView::new(&host, &data, ShieldLevel::Standard, engine::Features { filtered: true, extensions: false }, false, site_for, sink);
    let shows = |path: &str| {
        let until = Instant::now() + Duration::from_secs(20);
        let here = || events.borrow().iter().any(|e| matches!(e, Event::Finished { url, .. } if url.path() == path));
        while !here() && Instant::now() < until {
            NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.05));
        }
        assert!(here(), "{path} loads: {:?}", events.borrow());
        events.borrow_mut().clear();
    };

    let wk = web_view(&content).expect("a WebKit view");
    // SAFETY: main-thread read of the live web view's UI delegate.
    let delegate: Retained<AnyObject> = unsafe { msg_send![&*wk, UIDelegate] };
    // The menu WebKit proposes with these entries, as the delegate hands it back.
    let offered = |webkits: &[(&str, &str)]| {
        let proposed = NSMenu::new(mtm);
        proposed.setAutoenablesItems(false);
        for (title, id) in webkits {
            let item = NSMenuItem::new(mtm);
            item.setTitle(&NSString::from_str(title));
            item.setIdentifier(Some(&NSString::from_str(&format!("WKMenuItemIdentifier{id}"))));
            proposed.addItem(&item);
        }
        // SAFETY: Tarn's delegate implements the method WebKit calls as a page's menu opens, with these types.
        let menu: Retained<NSMenu> = unsafe { msg_send![&*delegate, _webView: &*wk, contextMenu: &*proposed, forElement: &*NSObject::new()] };
        let said = menu
            .itemArray()
            .iter()
            .map(|i| match (i.isSeparatorItem(), i.isEnabled()) {
                (true, _) => "-".to_owned(),
                (_, true) => i.title().to_string(),
                _ => format!("{} (off)", i.title()),
            })
            .collect::<Vec<_>>();
        (menu, said)
    };

    let ground = [("Reload", "Reload")];
    view.load(&Url::parse(&format!("{site}/one")).unwrap());
    shows("/one");
    assert_eq!(offered(&ground).1, ["Reload"], "nothing of it until the shell asks");
    view.set_page_entries(true);
    assert_eq!(offered(&ground).1, ["Back (off)", "Forward (off)", "Reload", "-", "Zap Element\u{2026}"]);
    assert_eq!(offered(&[("Copy", "Copy")]).1, ["Copy", "-", "Zap Element\u{2026}"], "over a selection as WebKit has it");
    // SAFETY: main-thread call on the live web view; `set_inspectable` refuses a store that is not permanent.
    unsafe { wk.setInspectable(true) };
    let (menu, said) = offered(&[("Reload", "Reload"), ("Inspect Element", "InspectElement")]);
    assert_eq!(said, ["Back (off)", "Forward (off)", "Reload", "Zap Element\u{2026}", "Inspect Element"]);
    events.borrow_mut().clear();
    menu.performActionForItemAtIndex(3);
    assert!(matches!(events.borrow()[..], [Event::ZapElement]), "{:?}", events.borrow());

    view.load(&Url::parse(&format!("{site}/two")).unwrap());
    shows("/two");
    assert_eq!(offered(&[("Back", "GoBack"), ("Reload", "Reload")]).1[..3], ["Back", "Forward (off)", "Reload"], "WebKit's own entry stays");
    let (menu, said) = offered(&ground);
    assert_eq!(said[..3], ["Back", "Forward (off)", "Reload"]);
    menu.performActionForItemAtIndex(0);
    shows("/one");
    assert_eq!(offered(&ground).1[..3], ["Back (off)", "Forward", "Reload"]);
    view.set_page_entries(false);
    assert_eq!(offered(&ground).1, ["Reload"]);
    println!("page_menu: ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}

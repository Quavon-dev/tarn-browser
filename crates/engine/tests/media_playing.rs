// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Media in a real WebKit view: a page plays while one of its elements does, also with another
//! element paused, and stops once all are. The UI delegate answers the call WebKit makes for the
//! Picture in Picture window's button back to the tab; the test makes that call itself, with no video
//! in Picture in Picture. It opens a window and plays a quiet tone, so it runs only when asked:
//! `cargo test -p engine --test media_playing -- --ignored`.

#[cfg(target_os = "macos")]
mod window {
    use std::cell::{Cell, RefCell};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use engine::nav_policy::Site;
    use engine::{DataStore, Event, Host, WebView};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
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

    /// A minute of a quiet tone in two elements.
    const PAGE: &str = "<audio id=a></audio><audio id=b></audio><script>\
        const rate = 8000, n = rate * 60, d = new DataView(new ArrayBuffer(44 + n * 2));\
        const s = (at, t) => [...t].forEach((c, i) => d.setUint8(at + i, c.charCodeAt(0)));\
        s(0, 'RIFF'); d.setUint32(4, 36 + n * 2, true); s(8, 'WAVEfmt '); d.setUint32(16, 16, true); d.setUint16(20, 1, true); d.setUint16(22, 1, true);\
        d.setUint32(24, rate, true); d.setUint32(28, rate * 2, true); d.setUint16(32, 2, true); d.setUint16(34, 16, true); s(36, 'data'); d.setUint32(40, n * 2, true);\
        for (let i = 0; i < n; i++) d.setInt16(44 + i * 2, 200 * Math.sin(i / 5), true);\
        a.src = b.src = URL.createObjectURL(new Blob([d], { type: 'audio/wav' }));\
        </script>";

    fn serve() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0; 4096];
                if stream.read(&mut buf).unwrap_or(0) == 0 {
                    continue;
                }
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}", PAGE.len()).ok();
            }
        });
        port
    }

    fn web_view(view: &NSView) -> Option<Retained<WKWebView>> {
        view.subviews().iter().find_map(|v| v.clone().downcast::<WKWebView>().ok().or_else(|| web_view(&v)))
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
                NSRect::new(NSPoint::new(100., 100.), NSSize::new(400., 300.)),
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
        let (loaded, returned) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let sink = {
            let (loaded, returned) = (loaded.clone(), returned.clone());
            Rc::new(move |e: Event| match e {
                Event::Finished { .. } => loaded.set(true),
                Event::PictureInPictureReturn => returned.set(returned.get() + 1),
                _ => {}
            })
        };
        let site_for: engine::SiteFor = Rc::new(|_| Site::new(ShieldLevel::Standard));
        let view = WebView::new(&host, &data, ShieldLevel::Standard, engine::Features { filtered: true, extensions: false }, false, site_for, sink);
        view.set_frame(0., 0., 400., 300.);
        view.load(&Url::parse(&format!("http://127.0.0.1:{}/", serve())).unwrap());
        spin(10., &|| loaded.get());

        let run = |script: &str| {
            let answer = Rc::new(RefCell::new(None));
            let slot = answer.clone();
            view.agent(script, move |a| *slot.borrow_mut() = Some(a));
            spin(10., &|| answer.borrow().is_some());
            assert_eq!(answer.take().as_deref(), Some("done"), "{script}");
            spin(0.5, &|| false);
        };
        let playing = || {
            let answer = Rc::new(Cell::new(None));
            let slot = answer.clone();
            view.media_playing(move |on| slot.set(Some(on)));
            spin(10., &|| answer.get().is_some());
            answer.get().expect("WebKit answers")
        };
        run("const [a, b] = document.querySelectorAll('audio'); const both = [a.play(), b.play()]; await Promise.all(both); return 'done';");
        assert!(playing(), "both play");
        run("document.querySelector('#a').pause(); return 'done';");
        assert!(playing(), "one plays while the other is paused");
        run("document.querySelector('#b').pause(); return 'done';");
        assert!(!playing(), "both are paused");

        let wk = web_view(&content).unwrap();
        // SAFETY: main-thread calls on a live web view and its delegate, as WebKit makes them.
        unsafe {
            let delegate = wk.UIDelegate().unwrap();
            let () = msg_send![&*delegate, _webViewFullscreenMayReturnToInline: &*wk];
        }
        assert_eq!(returned.get(), 1);
        drop(view);
        window.close();
        println!("media_playing: ok");
    }
}

fn main() {
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("media_playing: skipped (opens a window; pass --ignored)");
    } else if cfg!(target_os = "macos") {
        #[cfg(target_os = "macos")]
        window::run();
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a page and a mouse ask a real WebKit view for: ⌘-, ⇧- and middle-clicks on a link, a
//! blocked address, a page's own Print and a sign-in. It opens a window, so it runs only when
//! asked: `cargo test -p engine --test page_actions -- --ignored`.

#[cfg(target_os = "macos")]
mod window {
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
    use std::time::{Duration, Instant};

    use engine::nav_policy::Site;
    use engine::{DataStore, Event, FilterLists, Host, PromptKind, WebView};
    use objc2::rc::{Retained, Weak, autoreleasepool};
    use objc2::runtime::{AnyObject, Imp, NSObject, NSObjectProtocol, Sel};
    use objc2::{ClassType, DefinedClass, Encoding, MainThreadMarker, MainThreadOnly, RefEncode, define_class, msg_send, sel};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem, NSView,
        NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSNotFound, NSPoint, NSRange, NSRect, NSRunLoop, NSSize, NSString};
    use objc2_web_kit::WKWebView;
    use raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
    use shield::{Category, ShieldLevel};
    use url::Url;

    struct View(Retained<NSView>);

    fn web_view(from: &NSView) -> Option<Retained<WKWebView>> {
        from.subviews().to_vec().into_iter().rev().find_map(|v| v.downcast::<WKWebView>().or_else(|v| web_view(&v).ok_or(v)).ok())
    }

    /// WebKit slows pages down whose window lies under others, as these may.
    fn keep_awake(from: &NSView) {
        for view in from.subviews() {
            match view.downcast::<WKWebView>() {
                // SAFETY: the view answers to this WebKit method, which takes a BOOL.
                Ok(page) => unsafe { msg_send![&*page, _setWindowOcclusionDetectionEnabled: false] },
                Err(view) => keep_awake(&view),
            }
        }
    }

    static DROPS: AtomicU8 = AtomicU8::new(0);
    static LOADS: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
    static LOAD: Mutex<Option<Imp>> = Mutex::new(None);
    type Load = unsafe extern "C-unwind" fn(&WKWebView, Sel, *mut AnyObject) -> *mut AnyObject;

    /// The next loads never begin in their view, and nobody says so, as when WebKit drops one.
    struct Dropping;

    impl Dropping {
        fn new(drops: u8) -> Self {
            unsafe extern "C-unwind" fn load(page: &WKWebView, cmd: Sel, request: *mut AnyObject) -> *mut AnyObject {
                let real = LOAD.lock().unwrap().unwrap();
                LOADS.lock().unwrap().push(Instant::now());
                // SAFETY: WebKit's own `loadRequest:`, called with what the caller gave, on this view or one like it.
                unsafe {
                    let real = std::mem::transmute::<Imp, Load>(real);
                    if DROPS.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_err() {
                        return real(page, cmd, request);
                    }
                    let aside = WKWebView::initWithFrame_configuration(WKWebView::alloc(page.mtm()), NSRect::ZERO, &page.configuration());
                    let navigation = real(&aside, cmd, request);
                    aside.stopLoading();
                    navigation
                }
            }
            DROPS.store(drops, Ordering::Relaxed);
            LOADS.lock().unwrap().clear();
            let method = WKWebView::class().instance_method(sel!(loadRequest:)).unwrap();
            let mut real = LOAD.lock().unwrap();
            // SAFETY: `load` has the method's signature and calls the implementation it replaces.
            *real = Some(unsafe { method.set_implementation(std::mem::transmute::<Load, Imp>(load)) });
            Dropping
        }
    }

    impl Drop for Dropping {
        fn drop(&mut self) {
            let method = WKWebView::class().instance_method(sel!(loadRequest:)).unwrap();
            // SAFETY: WebKit's own implementation goes back in its place.
            unsafe { method.set_implementation(LOAD.lock().unwrap().take().unwrap()) };
        }
    }

    impl HasWindowHandle for View {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::from(&*self.0).cast()));
            // SAFETY: the view outlives the borrowed handle.
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    define_class!(
        // SAFETY: `NSObject` has no subclassing requirements.
        /// What the shell's own menu item on ⌘Z does.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "TarnTestUndoTab"]
        #[ivars = (Rc<WebView>, Cell<u32>)]
        struct UndoTab;

        impl UndoTab {
            #[unsafe(method(undoTab:))]
            fn undo_tab(&self, _: Option<&AnyObject>) {
                let (view, tabs) = self.ivars();
                if !view.undo_typing() {
                    tabs.set(tabs.get() + 1);
                }
            }
        }
    );

    define_class!(
        // SAFETY: `NSView` allows subclassing, and neither override has to reach it.
        /// A shell's view around the page, which takes `cancelOperation:` itself.
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[name = "TarnTestShellView"]
        #[ivars = Cell<u32>]
        struct ShellView;

        impl ShellView {
            #[unsafe(method(cancelOperation:))]
            fn cancel_operation(&self, _: Option<&AnyObject>) {}

            #[unsafe(method(keyDown:))]
            fn key_down(&self, _: &NSEvent) {
                self.ivars().set(self.ivars().get() + 1);
            }
        }
    );

    define_class!(
        // SAFETY: `NSApplication` allows subclassing, and the override passes on what it does not deliver.
        /// AppKit gives a key press to the key window and drops it without one, as while another app is in
        /// front. This one then gives it to the window the press names, as if that were the key window.
        #[unsafe(super(NSApplication))]
        #[thread_kind = MainThreadOnly]
        #[name = "TarnTestApplication"]
        struct TestApplication;

        impl TestApplication {
            #[unsafe(method(sendEvent:))]
            fn send_event(&self, event: &NSEvent) {
                let plain = event.r#type() == NSEventType::KeyDown && !event.modifierFlags().contains(NSEventModifierFlags::Command);
                let window = event.window(self.mtm()).filter(|_| plain && self.keyWindow().is_none());
                match window.and_then(|w| w.firstResponder()) {
                    Some(focused) => focused.keyDown(event),
                    // SAFETY: the superclass's own method with the caller's argument.
                    None => unsafe { msg_send![super(self), sendEvent: event] },
                }
            }
        }
    );

    #[repr(C)]
    struct CGEvent([u8; 0]);

    // SAFETY: the encoding of a pointer to CoreGraphics' opaque `__CGEvent`.
    unsafe impl RefEncode for CGEvent {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSetIntegerValueField(event: *mut c_void, field: u32, value: i64);
    }

    /// AppKit makes mouse events without a button number; the event behind them carries it.
    fn middle_button(event: &NSEvent) -> Retained<NSEvent> {
        const BUTTON_NUMBER: u32 = 3;
        // SAFETY: `CGEvent` returns the live event's own CGEventRef or null, checked before use, and
        // `eventWithCGEvent:` makes an autoreleased event from it.
        unsafe {
            let raw: *mut CGEvent = objc2::msg_send![event, CGEvent];
            assert!(!raw.is_null());
            CGEventSetIntegerValueField(raw.cast(), BUTTON_NUMBER, 2);
            objc2::msg_send![objc2::class!(NSEvent), eventWithCGEvent: raw]
        }
    }

    fn titled_now(events: &RefCell<Vec<Event>>, start: &str) -> bool {
        events.borrow().iter().any(|e| matches!(e, Event::TitleChanged(t) if t.starts_with(start)))
    }

    fn spin(seconds: f64, done: &dyn Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        while !done() && Instant::now() < until {
            // As the app's own event loop does, so that a view the shell dropped goes.
            autoreleasepool(|_| NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.05)));
        }
    }

    /// A link filling the page's top half and one that asks for a new window in its bottom half.
    const PAGE: &str = "<style>body{margin:0}a{display:block;height:300px}</style><a href=/next>a</a><a href=/blank target=_blank>b</a>";
    const PRINTS: &str = "<title>before</title><script>onload = () => setTimeout(() => { print(); document.title = 'printed'; }, 100)</script>";
    const PRINTS_AGAIN: &str = "<title>before</title><body style='height:600px' onclick='print()'><script>onload = () => setTimeout(() => { print(); print(); document.title = 'printed'; }, 100)</script>";
    const SYNTHETIC: &str = "<a href=/next>a</a><script>onload = () => setTimeout(() => document.querySelector('a').dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, metaKey: true })), 100)</script>";
    const OPENS_FILE: &str = "<body style='height:600px' onclick=\"window.open('/file')\">";
    const WRITES: &str =
        "<body style='height:600px' onclick=\"window.open('/slow').document.write('<a style=display:block;height:600px download href=/file>a</a>')\">";
    const SENDS_ON: &str = "<body style='height:600px' onclick=\"window.open('').location = '/file'\">";
    const WRITES_AND_SENDS_ON: &str =
        "<body style='height:600px' onclick=\"let w = window.open(''); w.document.write('<p>your file</p>'); w.location = '/file'\">";
    const FILE: &str = "200 OK\r\nContent-Disposition: attachment; filename=\"a.txt\"";
    const LONG_FILE: &str = "HTTP/1.1 200 OK\r\nContent-Disposition: attachment; filename=\"long.bin\"\r\nContent-Type: application/octet-stream\r\nContent-Length: 100000000\r\nAccept-Ranges: bytes\r\nETag: \"1\"\r\n\r\n";
    const SHORT_FILE: &str = "HTTP/1.1 200 OK\r\nContent-Disposition: attachment; filename=\"short.bin\"\r\nContent-Type: application/octet-stream\r\nContent-Length: 409600\r\n\r\n";
    const BLOCKED: &str = "<title>blocked</title><script>onload = () => setTimeout(() => { location.href = 'webkit:x'; }, 100)</script>";

    const PUSHES: &str =
        "<title>pushes</title><script>onload = () => setTimeout(() => { history.pushState({}, '', '/pushed'); document.title = 'pushed'; }, 100)</script>";

    const TYPES: &str = "<textarea></textarea><script>oninput = e => document.title = e.inputType; onload = () => setTimeout(() => { document.querySelector('textarea').focus(); document.execCommand('insertText', false, 'a'); }, 100)</script>";

    const COUNTS_CLICKS: &str = "<title>none</title><body style='margin:0'><a href=/next style='display:block;height:600px'>a</a><script>let n = 0; onclick = () => document.title = 'click ' + ++n</script>";
    const COUNTS: &str =
        "<title>none</title><script>let n = 0; onkeydown = e => { if (e.key == 'k') { document.title = 'k' + ++n; if (n == 2) e.preventDefault(); } }</script>";

    const FOCUSES: &str = "<title>ready</title><textarea autofocus></textarea>";
    const REFOCUSES: &str = "<title>none</title><textarea></textarea><script>const t = document.querySelector('textarea'); setInterval(() => { t.blur(); t.focus(); document.title = 'has:' + t.value; }, 100)</script>";

    const RESTLESS: &str = "<title>restless</title><script>setInterval(() => { location = '/slow'; }, 50)</script>";

    /// What a page can do, again and again, while another load is pending.
    const WAYS: [(&str, &str); 10] = [
        ("location", "location = '/slow'"),
        ("same-host", "location = '/late?own'"),
        ("hash", "location.hash = ++n"),
        ("form", "document.forms[0].submit()"),
        ("link", "document.links[0].click()"),
        ("back", "history.back()"),
        ("reload", "location.reload()"),
        ("open", "open('/slow', '_self')"),
        ("stop", "stop()"),
        ("all", "location = '/slow'; stop()"),
    ];

    /// `name` is one of the ways; with "-card" after it the page's own requests carry that name.
    fn busy(name: &str) -> String {
        let (way, slow, late) = match name.strip_suffix("-card") {
            Some(way) => (way, format!("/slow-{name}"), format!("/late-{name}")),
            None => (name, "/slow".into(), "/late".into()),
        };
        let every = if way == "all" { 1 } else { 50 };
        let act = WAYS.iter().find(|(name, _)| *name == way).unwrap().1;
        format!(
            "<title>busy</title><form action=/slow></form><a href=/slow>a</a><script>let n = 0; onload = () => setInterval(() => {{ {act} }}, {every})</script>"
        )
        .replace("/slow", &slow)
        .replace("/late", &late)
    }

    /// Stops its loads as often as it can.
    const STOPS: &str = "<title>busy</title><script>const c = new MessageChannel; c.port1.onmessage = () => { stop(); c.port2.postMessage(0); }; onload = () => c.port2.postMessage(0)</script>";

    /// Ends by itself so that a failed run leaves no busy process behind.
    const HANGS: &str =
        "<title>hangs</title><script>onload = () => setTimeout(() => { const until = Date.now() + 60000; while (Date.now() < until); }, 500)</script>";

    /// Answers with the cookies it was sent, and asks for a picture that a rule list blocks.
    fn typed_page(request: &str) -> String {
        let cookie = request.lines().find_map(|l| l.strip_prefix("Cookie: ")).unwrap_or("-");
        format!("<title>typed {cookie}</title><img src=/by-rule.png><script>document.title += ' ' + window.marked</script>")
    }

    static ASKED_BY_RULE: AtomicBool = AtomicBool::new(false);
    /// Every request so far, as its method and path.
    static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// The view behind each request, as its user agent names it, and when the request came.
    static ASKED_BY: Mutex<Vec<(String, String, Instant)>> = Mutex::new(Vec::new());

    /// The requests that get no answer, whose connections stay open here.
    static UNANSWERED: Mutex<Vec<(String, String, TcpStream)>> = Mutex::new(Vec::new());
    /// The store each view was made with, in the order of their user agents.
    static STORES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Tells what the server saw last once the test fails: WebKit opens at most six connections to one host.
    fn tell_requests() {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            before(info);
            let open = |stream: &TcpStream| {
                stream.set_nonblocking(true).is_ok() && matches!(stream.peek(&mut [0]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
            };
            let held = UNANSWERED.lock().unwrap_or_else(|e| e.into_inner());
            let held: Vec<_> = held.iter().filter(|(.., stream)| open(stream)).map(|(by, asks, _)| format!("{asks} by {by}")).collect();
            let asked = ASKED_BY.lock().unwrap_or_else(|e| e.into_inner());
            let last: Vec<_> = asked.iter().rev().take(12).map(|(by, asks, at)| format!("{asks} by {by}, {:.1?} ago", at.elapsed())).collect();
            let stores = STORES.lock().unwrap_or_else(|e| e.into_inner());
            println!("open without an answer: {held:#?}\nlast asked: {last:#?}\nlast view: view-{} in {:?}", stores.len(), stores.last());
        }));
    }

    fn asked(request: &str) -> usize {
        ASKED.lock().unwrap().iter().filter(|r| *r == request).count()
    }

    fn serve() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // WebKit also opens connections it sends nothing on yet, so none may hold up another.
        let answer = |mut stream: TcpStream| {
            let mut buf = [0; 4096];
            let read = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..read]);
            let path = request.split(' ').nth(1).unwrap_or_default();
            let asks = request.split(' ').take(2).collect::<Vec<_>>().join(" ");
            let by = request.lines().find_map(|l| l.strip_prefix("User-Agent: ")).unwrap_or("-").to_string();
            ASKED_BY.lock().unwrap().push((by.clone(), asks.clone(), Instant::now()));
            ASKED.lock().unwrap().push(asks.clone());
            if path.starts_with("/slow") {
                return UNANSWERED.lock().unwrap().push((by, asks, stream));
            }
            if path == "/long-file" {
                stream.write_all(LONG_FILE.as_bytes()).ok();
                while stream.write_all(&[7; 4096]).is_ok() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                return;
            }
            if path == "/short-file" {
                stream.write_all(SHORT_FILE.as_bytes()).ok();
                for _ in 0..100 {
                    stream.write_all(&[7; 4096]).ok();
                    std::thread::sleep(Duration::from_millis(30));
                }
                return;
            }
            if path.starts_with("/late") {
                std::thread::sleep(Duration::from_millis(1500));
            }
            if path == "/late-and-cut" {
                return;
            }
            ASKED_BY_RULE.fetch_or(path == "/by-rule.png", Ordering::Relaxed);
            let made = path.strip_prefix("/busy-").map(busy).or_else(|| path.starts_with("/late?typed").then(|| typed_page(&request)));
            let seat = path.strip_prefix("/seat-").map(|seat| format!("200 OK\r\nSet-Cookie: seat={seat}"));
            let (status, body) = match path {
                _ if made.is_some() => ("200 OK", made.as_deref().unwrap()),
                _ if seat.is_some() => (seat.as_deref().unwrap(), PAGE),
                "/moves" => ("302 Found\r\nLocation: /late?typed", ""),
                "/moves-to-file" => ("302 Found\r\nLocation: /file", ""),
                "/moves-to-app" => ("302 Found\r\nLocation: mailto:a@a.test", ""),
                "/nothing" => ("204 No Content", ""),
                "/reset" => ("205 Reset Content", ""),
                "/goes-on" => ("200 OK", "<title>goes on</title><script>onload = () => setInterval(() => { location = '/blank' }, 1500)</script>"),
                "/posts" => {
                    ("200 OK", "<form method=post action=/blank></form><script>onload = () => setTimeout(() => document.forms[0].submit(), 100)</script>")
                }
                "/asks" => ("200 OK", "<form method=post action=/busy-location></form><script>onload = () => document.forms[0].submit()</script>"),
                "/print" => ("200 OK", PRINTS),
                "/prints-again" => ("200 OK", PRINTS_AGAIN),
                "/synthetic" => ("200 OK", SYNTHETIC),
                "/opens-file" => ("200 OK", OPENS_FILE),
                "/writes" => ("200 OK", WRITES),
                "/sends-on" => ("200 OK", SENDS_ON),
                "/writes-and-sends-on" => ("200 OK", WRITES_AND_SENDS_ON),
                "/file" => (FILE, "file"),
                "/blocked" => ("200 OK", BLOCKED),
                "/pushes" => ("200 OK", PUSHES),
                "/types" => ("200 OK", TYPES),
                "/counts" => ("200 OK", COUNTS),
                "/counts-clicks" => ("200 OK", COUNTS_CLICKS),
                "/focuses" => ("200 OK", FOCUSES),
                "/refocuses" => ("200 OK", REFOCUSES),
                "/restless" => ("200 OK", RESTLESS),
                "/stops" => ("200 OK", STOPS),
                "/hangs" => ("200 OK", HANGS),
                "/login" => ("401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"Desk\"", "<title>refused</title>"),
                _ => ("200 OK", PAGE),
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).ok();
            stream.write_all(body.as_bytes()).ok();
        };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || answer(stream));
            }
        });
        port
    }

    pub fn run() {
        tell_requests();
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: the test has started no other thread yet.
        unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
        let mtm = MainThreadMarker::new().expect("main thread");
        // SAFETY: the first use of the class method makes the app an instance of the class it is sent to.
        let app: Retained<TestApplication> = unsafe { msg_send![TestApplication::class(), sharedApplication] };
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
        let host = Host::from_window(&View(window.contentView().unwrap())).unwrap();
        let saved: Rc<RefCell<Vec<Event>>> = Rc::default();
        let data = {
            let saved = saved.clone();
            DataStore::ephemeral(Rc::new(move |e| saved.borrow_mut().push(e))).unwrap()
        };
        let root = Url::parse(&format!("http://127.0.0.1:{}/", serve())).unwrap();
        let events: Rc<RefCell<Vec<Event>>> = Rc::default();
        let times: Rc<RefCell<Vec<(Instant, String)>>> = Rc::default();
        let open_in = |window: &NSWindow, host: &Host, path: &str| {
            events.borrow_mut().clear();
            let sink = {
                let (events, times) = (events.clone(), times.clone());
                Rc::new(move |e: Event| {
                    if matches!(e, Event::OpenTab { .. } | Event::PopupBlocked(_) | Event::TitleChanged(_)) {
                        times.borrow_mut().push((Instant::now(), format!("{e:?}")));
                    }
                    events.borrow_mut().push(e);
                })
            };
            let site_for: engine::SiteFor = Rc::new(|_| Site::new(ShieldLevel::Standard));
            let view = WebView::new(host, &data, ShieldLevel::Standard, engine::Features { filtered: true, extensions: false }, false, site_for, sink);
            view.set_frame(0., 0., 800., 600.);
            view.set_visible(true);
            keep_awake(&window.contentView().unwrap());
            view.load(&root.join(path).unwrap());
            view
        };
        let open = |path: &str| open_in(&window, &host, path);
        let seen = |wanted: &dyn Fn(&Event) -> bool| {
            spin(10., &|| events.borrow().iter().any(wanted));
            events.borrow().iter().any(wanted)
        };
        let finished = |e: &Event| matches!(e, Event::Finished { .. });
        let mouse_down = |y: f64, flags| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                NSEventType::LeftMouseDown,
                NSPoint::new(400., y),
                flags,
                0.,
                window.windowNumber(),
                None,
                0,
                1,
                1.,
            )
            .unwrap()
        };
        let click = |y: f64, middle: bool, flags: NSEventModifierFlags| {
            let kinds = if middle { [NSEventType::OtherMouseDown, NSEventType::OtherMouseUp] } else { [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] };
            for (kind, pressure) in kinds.into_iter().zip([1., 0.]) {
                let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                    kind,
                    NSPoint::new(400., y),
                    flags,
                    0.,
                    window.windowNumber(),
                    None,
                    0,
                    1,
                    pressure,
                )
                .unwrap();
                let event = if middle { middle_button(&event) } else { event };
                // Straight to the page: the window keeps clicks from a page while its app is not in front.
                let page = window.contentView().and_then(|v| v.hitTest(event.locationInWindow())).expect("the page's view");
                match (middle, pressure == 1.) {
                    (false, true) => page.mouseDown(&event),
                    (false, false) => page.mouseUp(&event),
                    (true, true) => page.otherMouseDown(&event),
                    (true, false) => page.otherMouseUp(&event),
                }
            }
        };

        let at_first = |e: &Event| matches!(e, Event::UrlChanged { url, can_go_back: false, .. } if url.path() == "/pushes");
        let pushed = || {
            let view = open("pushes");
            assert!(seen(&|e| matches!(e, Event::TitleChanged(t) if t == "pushed")));
            assert!(!events.borrow().iter().any(at_first));
            view
        };
        let view = pushed();
        let page = web_view(&window.contentView().unwrap()).expect("the page's own view");
        // SAFETY: main-thread call on the live web view.
        unsafe { page.goBack() };
        assert!(seen(&at_first), "a step the shell did not ask for, such as a swipe or an extension's: {:?}", events.borrow());
        drop((page, view));
        let view = pushed();
        view.back();
        assert!(seen(&at_first), "Back within the page names where it went: {:?}", events.borrow());
        let state = view.interaction_state().unwrap();
        assert!(state.windows(7).any(|w| w == b"/pushes"), "the addresses of a Back list can be found in what is stored");
        drop(view);
        for (state, path) in [(&state[..], "pushes"), (&state[..], "elsewhere"), (&b"bplist00\xde\xad"[..], "pushed")] {
            let address = root.join(path).unwrap();
            let view = open("");
            assert!(seen(&finished));
            events.borrow_mut().clear();
            view.restore_interaction_state(state, Some(&address));
            assert!(seen(&|e| matches!(e, Event::Finished { url, .. } if *url == address)), "{path}: {:?}", events.borrow());
            drop(view);
        }

        let view = open("types");
        let page = web_view(&window.contentView().unwrap()).expect("the page's own view");
        let titled = |title: &str| assert!(seen(&|e| matches!(e, Event::TitleChanged(t) if t == title)), "{title}: {:?}", events.borrow());
        titled("insertText");
        for (action, title) in [(sel!(undo:), "historyUndo"), (sel!(redo:), "historyRedo")] {
            assert!(page.respondsToSelector(action), "a view around the page would take it");
            // SAFETY: main-thread menu action on the live web view.
            assert!(unsafe { page.tryToPerform_with(action, None) });
            titled(title);
        }

        let view = Rc::new(view);
        let shell = UndoTab::alloc(mtm).set_ivars((view.clone(), Cell::new(0)));
        // SAFETY: the superclass's designated initializer.
        let shell: Retained<UndoTab> = unsafe { msg_send![super(shell), init] };
        let app = NSApplication::sharedApplication(mtm);
        let (bar, edit, z) = (NSMenu::new(mtm), NSMenu::new(mtm), NSString::from_str("z"));
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&edit));
        bar.addItem(&holder);
        let command = NSEventModifierFlags::Command;
        let items: [(&AnyObject, _, _); 2] = [(&shell, sel!(undoTab:), command), (&page, sel!(redo:), command | NSEventModifierFlags::Shift)];
        for (target, action, keys) in items {
            // SAFETY: main-thread items; the targets outlive the menu bar and take the sender.
            let item = unsafe { edit.addItemWithTitle_action_keyEquivalent(&z, Some(action), &z) };
            // SAFETY: as above.
            unsafe { item.setTarget(Some(target)) };
            item.setKeyEquivalentModifierMask(keys);
        }
        let before = app.mainMenu();
        app.setMainMenu(Some(&bar));
        let key = |code: u16, keys: NSEventModifierFlags| {
            let typed = NSString::from_str(if keys.contains(NSEventModifierFlags::Shift) { "Z" } else { "z" });
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                NSEventType::KeyDown,
                NSPoint::ZERO,
                keys,
                0.,
                window.windowNumber(),
                None,
                &typed,
                &typed,
                false,
                code,
            )
            .unwrap()
        };
        // The menu bar goes by the key's place, which the keyboard layout decides.
        let types_z = |code: &u16| key(*code, command).charactersByApplyingModifiers(command).is_some_and(|c| c.to_string() == "z");
        let code = [6, 16, 13, 44].into_iter().find(types_z).expect("the key that types z on a QWERTY, QWERTZ, AZERTY or Dvorak keyboard");
        let press = |keys: NSEventModifierFlags| page.keyDown(&key(code, keys));
        assert!(window.makeFirstResponder(Some(&page)));
        for (keys, title) in [(command, "historyUndo"), (command | NSEventModifierFlags::Shift, "historyRedo")] {
            events.borrow_mut().clear();
            press(keys);
            titled(title);
        }
        assert_eq!(shell.ivars().1.get(), 0, "⌘Z in a field is the text's");
        events.borrow_mut().clear();
        // SAFETY: main-thread call on the live web view, without a completion handler.
        unsafe {
            page.evaluateJavaScript_completionHandler(
                &NSString::from_str("oninput = () => document.title = document.activeElement.value.includes('\\x1b') ? 'escape' : 'text'"),
                None,
            )
        };
        let nowhere = NSRange::new(NSNotFound as usize, 0);
        for typed in ["\u{1b}", "b"] {
            // SAFETY: main-thread text input on the live web view, with a string and no range to replace.
            let _: () = unsafe { msg_send![&*page, insertText: &*NSString::from_str(typed), replacementRange: nowhere] };
        }
        titled("text");
        events.borrow_mut().clear();
        // SAFETY: as above.
        unsafe { page.evaluateJavaScript_completionHandler(&NSString::from_str("document.activeElement.blur(); document.title = 'left'"), None) };
        titled("left");
        press(command);
        spin(10., &|| shell.ivars().1.get() > 0);
        assert_eq!(shell.ivars().1.get(), 1, "outside a field it is the shell's");
        app.setMainMenu(before.as_deref());

        let around = ShellView::alloc(mtm).set_ivars(Cell::new(0));
        // SAFETY: the superclass's designated initializer.
        let around: Retained<ShellView> = unsafe { msg_send![super(around), init] };
        // SAFETY: main thread; `around` outlives the page, which is dropped first.
        unsafe { page.setNextResponder(Some(&around)) };
        let escape = NSString::from_str("\u{1b}");
        let escape = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::ZERO,
            NSEventModifierFlags::Shift,
            0.,
            window.windowNumber(),
            None,
            &escape,
            &escape,
            false,
            53,
        );
        // Through the queue, which makes it the app's current event as a press on the keyboard is.
        app.postEvent_atStart(&escape.unwrap(), true);
        // SAFETY: the run loop mode is AppKit's own constant.
        let escape = app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::KeyDown, None, unsafe { NSDefaultRunLoopMode }, true);
        app.sendEvent(&escape.expect("the press just queued"));
        spin(10., &|| around.ivars().get() > 0);
        assert_eq!(around.ivars().get(), 1, "⇧Esc the page leaves alone is the shell's");
        drop((shell, page, view));

        // Windows of their own: a page from above may still be in the first one.
        let fresh = |x: f64| {
            let (frame, style) = (NSRect::new(NSPoint::new(x, 100.), NSSize::new(800., 600.)), NSWindowStyleMask::Titled);
            // SAFETY: main-thread creation of a fresh window, which this test owns.
            let window = unsafe {
                let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), frame, style, NSBackingStoreType::Buffered, false);
                window.setReleasedWhenClosed(false);
                window
            };
            window.orderFront(None);
            window
        };
        let [front, other] = [fresh(200.), fresh(300.)];
        let titles: Rc<RefCell<Vec<(usize, String)>>> = Rc::default();
        let pages = [&front, &other].into_iter().enumerate().map(|(at, window)| {
            let host = Host::from_window(&View(window.contentView().unwrap())).unwrap();
            let (loaded, titles) = (Rc::new(Cell::new(false)), titles.clone());
            let sink = {
                let loaded = loaded.clone();
                Rc::new(move |e: Event| match e {
                    Event::TitleChanged(title) if title.starts_with('k') => titles.borrow_mut().push((at, title)),
                    Event::Finished { .. } => loaded.set(true),
                    _ => {}
                })
            };
            let site_for: engine::SiteFor = Rc::new(|_| Site::new(ShieldLevel::Standard));
            let view = WebView::new(&host, &data, ShieldLevel::Standard, engine::Features { filtered: true, extensions: false }, false, site_for, sink);
            view.set_frame(0., 0., 800., 600.);
            view.set_visible(true);
            keep_awake(&window.contentView().unwrap());
            view.load(&root.join("counts").unwrap());
            spin(10., &|| loaded.get());
            assert!(loaded.get());
            assert!(window.makeFirstResponder(web_view(&window.contentView().unwrap()).as_deref().map(|v| &***v)));
            view
        });
        let pages: Vec<_> = pages.collect();
        let k = NSString::from_str("k");
        for (time, title) in [(1., "k1"), (2., "k2")] {
            let press =
                NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                    NSEventType::KeyDown,
                    NSPoint::ZERO,
                    NSEventModifierFlags::Command,
                    time,
                    front.windowNumber(),
                    None,
                    &k,
                    &k,
                    false,
                    40,
                )
                .unwrap();
            titles.borrow_mut().clear();
            assert!(!other.performKeyEquivalent(&press), "another window's press");
            assert!(front.performKeyEquivalent(&press), "the page has it first");
            spin(10., &|| !titles.borrow().is_empty());
            assert!(![&other, &front].into_iter().any(|w| w.performKeyEquivalent(&press)), "a press the page has answered");
            front.firstResponder().unwrap().keyDown(&press);
            spin(1., &|| false);
            assert_eq!(*titles.borrow(), [(0, title.to_owned())], "once, whether the page leaves it alone or takes it as the second");
        }
        drop(pages);
        front.close();
        other.close();

        engine::give_keyboard_only_from_shell();
        for (path, title) in [("focuses", "ready"), ("refocuses", "has:")] {
            let front = fresh(200.);
            let shell = front.contentView().unwrap();
            let shell_has = || front.firstResponder().is_some_and(|r| *r == **shell);
            assert!(front.makeFirstResponder(Some(&shell)));
            let view = open_in(&front, &Host::from_window(&View(shell.clone())).unwrap(), path);
            let page = web_view(&shell).expect("the page's own view");
            assert!(seen(&finished));
            titled(title);
            spin(1., &|| !shell_has());
            assert!(shell_has() && !view.focused(), "{path}: the shell keeps the keyboard");
            view.focus();
            assert!(view.focused(), "{path}: the shell gives it");
            if path == "refocuses" {
                let typed = || events.borrow().iter().any(|e| matches!(e, Event::TitleChanged(t) if t.starts_with("has:a")));
                for _ in 0..10 {
                    if !typed() {
                        // SAFETY: main-thread text input on the live web view, with a string and no range to replace.
                        let _: () = unsafe { msg_send![&*page, insertText: &*NSString::from_str("a"), replacementRange: nowhere] };
                        spin(1., &typed);
                    }
                }
                assert!(typed(), "{:?}", events.borrow());
            }
            assert!(front.makeFirstResponder(Some(&shell)));
            spin(1., &|| !shell_has());
            assert!(shell_has() && !view.focused(), "{path}: the shell has taken it back");
            if path == "refocuses" {
                // SAFETY: the page's view answers to this WebKit method, which takes a BOOL.
                let _: () = unsafe { msg_send![&*page, _setShouldSuppressFirstResponderChanges: false] };
                spin(5., &|| view.focused());
                assert!(view.focused(), "the page asks for it all the time");
            }
            drop((page, view));
            front.close();
        }

        let none = NSEventModifierFlags::empty();
        let (command, shift) = (NSEventModifierFlags::Command, NSEventModifierFlags::Shift);
        let clicks = [(false, command, true), (true, none, true), (false, command | shift, false)];
        for (y, path) in [(450., "next"), (150., "blank")] {
            for (middle, flags, behind) in clicks {
                let view = open("");
                assert!(seen(&finished), "the page loaded");
                spin(0.5, &|| false);
                events.borrow_mut().clear();
                click(y, middle, flags);
                let target = root.join(path).unwrap();
                let opened = seen(&|e| matches!(e, Event::OpenTab { url, background, split: false, .. } if *url == target && *background == behind));
                assert!(opened, "{path} middle: {middle}, {flags:?}: {:?}", events.borrow());
                assert!(!events.borrow().iter().any(|e| matches!(e, Event::Committed { .. } | Event::Popup(_))), "the page stays");
                drop(view);
            }
        }
        let view = open("");
        assert!(seen(&finished));
        spin(0.5, &|| false);
        click(450., false, shift);
        assert!(seen(&|e| matches!(e, Event::PeekLink(..))), "{:?}", events.borrow());
        drop(view);

        let view = open("counts-clicks");
        assert!(seen(&finished));
        spin(0.5, &|| false);
        events.borrow_mut().clear();
        times.borrow_mut().clear();
        let began = Instant::now();
        for sent in 1..=5 {
            times.borrow_mut().push((Instant::now(), format!("sent {sent}")));
            click(450., false, command);
            spin(0.3, &|| false);
        }
        spin(10., &|| events.borrow().iter().any(|e| matches!(e, Event::PopupBlocked(_))));
        let timed = || times.borrow().iter().map(|(at, what)| format!("{} ms {what}", (*at - began).as_millis())).collect::<Vec<_>>();
        let count = |wanted: &dyn Fn(&Event) -> bool| events.borrow().iter().filter(|e| wanted(e)).count();
        assert_eq!((count(&|e| matches!(e, Event::OpenTab { .. })), count(&|e| matches!(e, Event::PopupBlocked(_)))), (3, 1), "{:#?}", timed());
        drop(view);

        let view = open("synthetic");
        let next = root.join("next").unwrap();
        assert!(seen(&|e| matches!(e, Event::Committed { url, .. } if *url == next)), "a script's click goes on in the page: {:?}", events.borrow());
        assert_eq!(count(&|e| matches!(e, Event::OpenTab { .. })), 0);
        drop(view);

        for (path, leaves_nothing) in [("opens-file", true), ("writes", false), ("sends-on", true), ("writes-and-sends-on", false)] {
            saved.borrow_mut().clear();
            let view = open(path);
            assert!(seen(&finished));
            spin(0.5, &|| false);
            click(450., false, none);
            assert!(seen(&|e| matches!(e, Event::Popup(_))), "{path}: {:?}", events.borrow());
            let at = events.borrow().iter().position(|e| matches!(e, Event::Popup(_))).unwrap();
            let Event::Popup(popup) = events.borrow_mut().remove(at) else { unreachable!() };
            let shown: Rc<RefCell<Vec<Event>>> = Rc::default();
            let sink = {
                let shown = shown.clone();
                Rc::new(move |e: Event| shown.borrow_mut().push(e))
            };
            let popup = WebView::adopt(popup, &host, false, sink).unwrap();
            if path == "writes" {
                popup.set_frame(0., 0., 800., 600.);
                popup.set_visible(true);
                for _ in 0..10 {
                    spin(1., &|| !saved.borrow().is_empty());
                    if saved.borrow().is_empty() {
                        click(450., false, none);
                    }
                }
            }
            spin(10., &|| saved.borrow().iter().any(|e| matches!(e, Event::DownloadFinished { .. })));
            assert!(saved.borrow().iter().any(|e| matches!(e, Event::DownloadFinished { .. })), "{path}: {:?} {:?}", saved.borrow(), shown.borrow());
            let closes = || shown.borrow().iter().any(|e| matches!(e, Event::OnlyDownloaded));
            spin(2., &closes);
            assert_eq!(closes(), leaves_nothing, "{path}");
            drop((popup, view));
        }

        saved.borrow_mut().clear();
        let view = open("long-file");
        let progress = || saved.borrow().iter().find_map(|e| if let Event::DownloadProgress { id, path, .. } = e { Some((*id, path.clone())) } else { None });
        spin(10., &|| progress().is_some_and(|(_, path)| path.exists()));
        let (id, path) = progress().expect("the download runs");
        assert!(path.exists());
        data.cancel_download(id);
        assert!(!path.exists(), "its part is gone before WebKit answers");
        std::fs::write(&path, "mine").unwrap();
        spin(10., &|| saved.borrow().iter().any(|e| matches!(e, Event::DownloadCancelled(_))));
        spin(1., &|| false);
        let ends: Vec<_> =
            saved.borrow().iter().filter(|e| !matches!(e, Event::DownloadProgress { .. } | Event::DownloadsActive(_))).map(|e| format!("{e:?}")).collect();
        assert_eq!(ends, [format!("{:?}", Event::DownloadCancelled(id))]);
        let mine = |path: &std::path::Path| std::fs::read_to_string(path).is_ok_and(|t| t == "mine");
        assert!(mine(&path), "a file put there meanwhile stays");
        std::fs::remove_file(&path).unwrap();

        saved.borrow_mut().clear();
        view.load(&root.join("long-file").unwrap());
        spin(10., &|| progress().is_some_and(|(_, path)| path.exists()));
        let (first, _) = progress().expect("the download runs");
        data.cancel_download(first);
        view.load(&root.join("long-file").unwrap());
        let again = || {
            saved
                .borrow()
                .iter()
                .find_map(|e| if let Event::DownloadProgress { id, path, .. } = e { (*id != first).then(|| (*id, path.clone())) } else { None })
        };
        spin(10., &|| again().is_some_and(|(_, path)| path.exists()));
        let (second, path) = again().expect("the same file downloads again");
        spin(1., &|| false);
        assert!(saved.borrow().iter().any(|e| matches!(e, Event::DownloadCancelled(id) if *id == first)));
        assert!(path.exists(), "the cancelled one takes nothing of it along");
        let aside = path.with_extension("aside");
        std::fs::rename(&path, &aside).unwrap();
        std::fs::write(&path, "mine").unwrap();
        data.cancel_download(second);
        spin(10., &|| saved.borrow().iter().any(|e| matches!(e, Event::DownloadCancelled(id) if *id == second)));
        assert!(mine(&path) && aside.exists(), "a cancel takes neither the user's file nor the part they moved");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(&aside).unwrap();

        let xattr = |args: &[&str], path: &std::path::Path| std::process::Command::new("/usr/bin/xattr").args(args).arg(path).status().unwrap().success();
        let failed = |id: u64| saved.borrow().iter().any(|e| matches!(e, Event::DownloadFailed { id: Some(failed), .. } if *failed == id));
        for (then, how) in [
            ("resumed", "anew"),
            ("resumed", "in place"),
            ("resumed", "before the pause"),
            ("resumed", "after a pause without the part"),
            ("cancelled", "in place"),
            ("quit", "anew"),
            ("quit", "in place"),
            ("quit", ""),
            ("cancelled, then quit", "anew"),
            ("cancelled, then quit", "by WebKit"),
        ] {
            saved.borrow_mut().clear();
            view.load(&root.join("long-file").unwrap());
            spin(10., &|| progress().is_some_and(|(_, path)| path.exists()));
            let (id, path) = progress().expect("the download runs");
            if then == "cancelled, then quit" {
                data.cancel_download(id);
                assert!(!path.exists());
            } else {
                if matches!(how, "before the pause" | "after a pause without the part") {
                    spin(1., &|| false);
                    std::fs::remove_file(&path).unwrap();
                }
                if how == "before the pause" {
                    std::fs::write(&path, "mine").unwrap();
                }
                data.pause_download(id);
                spin(2., &|| false);
                assert_eq!(path.exists(), how != "after a pause without the part", "a paused one keeps its part");
            }
            if matches!(how, "anew" | "by WebKit") {
                std::fs::remove_file(&path).ok();
            }
            if !matches!(how, "" | "before the pause") {
                std::fs::write(&path, "mine").unwrap();
            }
            if how == "by WebKit" {
                assert!(xattr(&["-w", "com.apple.quarantine", "0087;0;com.apple.WebKit.Networking;"], &path));
            }
            match then {
                "resumed" => {
                    data.resume_download(id);
                    spin(2., &|| false);
                    assert!(failed(id), "{how}: {:?}", saved.borrow());
                }
                "cancelled" => data.cancel_download(id),
                _ => data.quit_downloads(),
            }
            spin(1., &|| false);
            let stays = !how.is_empty();
            assert_eq!((mine(&path), path.exists()), (stays, stays), "{then}, written {how}");
            std::fs::remove_file(&path).ok();
        }

        for marked in [true, false] {
            saved.borrow_mut().clear();
            view.load(&root.join("long-file").unwrap());
            spin(10., &|| progress().is_some_and(|(_, path)| path.exists()));
            let (id, path) = progress().expect("the download runs");
            if !marked {
                assert!(xattr(&["-d", "com.apple.quarantine"], &path));
            }
            for _ in 0..2 {
                data.pause_download(id);
                spin(2., &|| false);
                // As a server may do late.
                std::fs::File::options().append(true).open(&path).unwrap().set_modified(std::time::SystemTime::now() + Duration::from_secs(60)).unwrap();
                data.resume_download(id);
                data.resume_download(id);
                spin(2., &|| false);
            }
            let runs = saved.borrow().iter().rev().find_map(|e| if let Event::DownloadProgress { paused, .. } = e { Some(!paused) } else { None });
            assert!(!failed(id) && runs == Some(true), "marked {marked}: {:?}", saved.borrow());
            data.cancel_download(id);
            spin(1., &|| false);
            assert!(!marked || !path.exists(), "a part it went on writing goes with the cancel");
            std::fs::remove_file(&path).ok();
        }

        saved.borrow_mut().clear();
        view.load(&root.join("long-file").unwrap());
        spin(10., &|| progress().is_some_and(|(_, path)| path.exists()));
        let (id, path) = progress().expect("the download runs");
        data.pause_download(id);
        spin(2., &|| false);
        std::fs::remove_file(&path).unwrap();
        data.resume_download(id);
        spin(3., &|| false);
        data.cancel_download(id);
        spin(2., &|| false);
        assert!(!path.exists(), "a part made anew after a pause goes with the cancel too: {:?}", saved.borrow());

        saved.borrow_mut().clear();
        view.load(&root.join("short-file").unwrap());
        spin(10., &|| progress().is_some_and(|(_, path)| path.exists()));
        let (id, path) = progress().expect("the download runs");
        // It ends meanwhile, which this thread hears of only after the cancel.
        std::thread::sleep(Duration::from_secs(5));
        data.cancel_download(id);
        spin(10., &|| saved.borrow().iter().any(|e| matches!(e, Event::DownloadCancelled(_) | Event::DownloadFinished { .. })));
        spin(1., &|| false);
        assert!(saved.borrow().iter().any(|e| matches!(e, Event::DownloadCancelled(_))), "{:?}", saved.borrow());
        assert!(
            !saved.borrow().iter().any(|e| matches!(e, Event::DownloadFinished { .. })) && !path.exists(),
            "a cancelled file is not saved: {:?}",
            saved.borrow()
        );
        drop(view);

        for (file, then) in [("long-file", "cancelled"), ("long-file", "paused"), ("short-file", "runs on")] {
            let told: Rc<RefCell<Vec<Event>>> = Rc::default();
            let sink = {
                let told = told.clone();
                Rc::new(move |e: Event| told.borrow_mut().push(e))
            };
            let private = DataStore::ephemeral(sink).unwrap();
            let site_for: engine::SiteFor = Rc::new(|_| Site::new(ShieldLevel::Standard));
            let features = engine::Features { filtered: true, extensions: false };
            let view = WebView::new(&host, &private, ShieldLevel::Standard, features, false, site_for, Rc::new(|_| {}));
            view.load(&root.join(file).unwrap());
            let progress =
                || told.borrow().iter().find_map(|e| if let Event::DownloadProgress { id, path, .. } = e { Some((*id, path.clone())) } else { None });
            spin(10., &|| progress().is_some_and(|(_, path)| path.exists()));
            let (id, path) = progress().expect("the private download runs");
            let marked = || std::process::Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(&path).output().unwrap().status.success();
            assert!(path.exists() && marked(), "WebKit marks the part as it starts, should Tarn end before it");
            match then {
                "cancelled" => private.cancel_download(id),
                "paused" => {
                    private.pause_download(id);
                    spin(2., &|| false);
                    assert!(path.exists(), "it can go on: {:?}", told.borrow());
                }
                _ => {}
            }
            autoreleasepool(|_| drop((view, private)));
            if then != "runs on" {
                spin(10., &|| !path.exists());
                spin(1., &|| false);
                assert!(!path.exists(), "a download {then} as its store goes leaves no part");
                continue;
            }
            let finished = || told.borrow().iter().any(|e| matches!(e, Event::DownloadFinished { quarantined: true, .. }));
            spin(15., &finished);
            assert!(finished() && marked(), "a download goes on without its store and is marked: {:?}", told.borrow());
            std::fs::remove_file(&path).unwrap();
        }

        let view = open("restless");
        assert!(seen(&finished));
        spin(0.5, &|| false);
        events.borrow_mut().clear();
        let closed = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).unwrap().port();
        let typed = Url::parse(&format!("http://127.0.0.1:{closed}/typed")).unwrap();
        view.load(&typed);
        let failed = |e: &Event| matches!(e, Event::Failed { url: Some(url), .. } if *url == typed);
        assert!(seen(&failed), "the page starts no load over the user's: {:?}", events.borrow());
        assert!(!events.borrow().iter().any(|e| matches!(e, Event::Failed { code: -999, .. })), "nor does its own speak for it: {:?}", events.borrow());
        drop(view);

        let rules = r#"[{"trigger":{"url-filter":"by-rule"},"action":{"type":"block"}}]"#;
        let lists: Rc<RefCell<Option<FilterLists>>> = Rc::default();
        let slot = lists.clone();
        FilterLists::compile("page-actions.test", "1", vec![rules.into()], move |r| *slot.borrow_mut() = Some(r.expect("rules compile")));
        spin(10., &|| lists.borrow().is_some());
        let uuid = "6A1B2C3D-0000-4000-8000-00000000E715";
        let stores = [
            ("normal", DataStore::persistent(uuid, uuid, Rc::new(|_| {})).unwrap(), ShieldLevel::Standard),
            ("private", DataStore::ephemeral(Rc::new(|_| {})).unwrap(), ShieldLevel::Standard),
            ("lockdown", DataStore::ephemeral(Rc::new(|_| {})).unwrap(), ShieldLevel::Lockdown),
        ];
        for (_, data, _) in &stores {
            data.set_rule_lists("page-actions.test", lists.borrow().as_ref(), false);
            data.set_page_script(Some("window.marked = 'marked'"));
        }
        let kept_back: Rc<RefCell<Option<Url>>> = Rc::default();
        let views = Cell::new(0);
        let lost: RefCell<Vec<String>> = RefCell::default();
        let refused = Rc::new(Cell::new(false));
        let made = |(store, data, level): &(&str, DataStore, ShieldLevel), leaves: bool| {
            events.borrow_mut().clear();
            STORES.lock().unwrap().push(store.to_string());
            let (level, sink) = (*level, events.clone());
            let refused = refused.clone();
            let site_for: engine::SiteFor = Rc::new(move |_| Site { blocked: refused.get().then_some(Category::Malware), ..Site::new(level) });
            let sink = Rc::new(move |e: Event| sink.borrow_mut().push(e));
            let view = autoreleasepool(|_| {
                let view = WebView::new(&host, data, level, engine::Features { filtered: true, extensions: false }, false, site_for, sink);
                view.set_frame(0., 0., 800., 600.);
                view.set_visible(true);
                keep_awake(&window.contentView().unwrap());
                views.set(views.get() + 1);
                let page = web_view(&window.contentView().unwrap()).unwrap();
                // SAFETY: main-thread call on a live web view.
                unsafe { page.setCustomUserAgent(Some(&NSString::from_str(&format!("view-{}", views.get())))) };
                view
            });
            if leaves {
                let kept_back = kept_back.clone();
                view.on_kept_back(move |url| drop(kept_back.replace(Some(url))));
            }
            view
        };
        let tab = |store: &(&str, DataStore, ShieldLevel), leaves: bool| {
            let view = made(store, leaves);
            autoreleasepool(|_| view.load(&root.join(&format!("seat-{}", store.0)).unwrap()));
            assert!(seen(&finished), "{}: {:?}, last asked: {:?}", store.0, events.borrow(), ASKED.lock().unwrap().iter().rev().take(4).collect::<Vec<_>>());
            view
        };
        // Does what the shell does until `done`: the view, how often it was made anew and the requests at the last time.
        let arrive = |mut view: WebView, store: &(&str, DataStore, ShieldLevel), done: &dyn Fn() -> bool| {
            let (mut moves, mut before) = (0, ASKED.lock().unwrap().len());
            loop {
                spin(15., &|| kept_back.borrow().is_some() || done());
                let Some(url) = kept_back.take() else { return (view, moves, before) };
                assert!(view.kept_back(&url));
                let (next, old) = autoreleasepool(|_| {
                    let old = Weak::from_retained(&web_view(&window.contentView().unwrap()).unwrap());
                    let history = view.interaction_state();
                    assert!(history.is_some());
                    drop(view);
                    let next = made(store, true);
                    before = ASKED.lock().unwrap().len();
                    next.load_apart(&url, history.as_deref(), None);
                    (next, old)
                });
                view = next;
                moves += 1;
                spin(5., &|| autoreleasepool(|_| old.load().is_none()));
                if old.load().is_some() {
                    lost.borrow_mut().push("the page before is not gone, with its scripts, its sound and its camera".into());
                }
            }
        };
        let list = |forward: bool| -> Vec<String> {
            let page = web_view(&window.contentView().unwrap()).unwrap();
            // SAFETY: main-thread reads of a live web view's list.
            let items = unsafe { if forward { page.backForwardList().forwardList() } else { page.backForwardList().backList() } };
            // SAFETY: as above.
            items.iter().map(|item| unsafe { item.URL() }.path().unwrap().to_string()).collect()
        };
        let go = |view: &WebView, path: &str| {
            spin(0.3, &|| false);
            events.borrow_mut().clear();
            let url = if path.contains(':') { Url::parse(path).unwrap() } else { root.join(path).unwrap() };
            autoreleasepool(|_| view.load(&url));
            url
        };
        let titled = |wanted: &str| seen(&|e| matches!(e, Event::TitleChanged(t) if t == wanted));
        let committed = |path: &str| seen(&|e| matches!(e, Event::Committed { url, .. } if url.path() == path));
        let quiet = || {
            !events
                .borrow()
                .iter()
                .any(|e| matches!(e, Event::Failed { .. } | Event::Blocked { .. } | Event::PopupBlocked(_) | Event::ContentProcessTerminated))
        };

        let dead = Url::parse(&format!("http://127.0.0.1:{closed}/typed")).unwrap();
        for (way, _) in WAYS {
            autoreleasepool(|_| {
                let name = format!("{way}-card");
                let sent = || ASKED.lock().unwrap().iter().filter(|r| r.contains(&name)).cloned().collect::<Vec<_>>();
                let mut tries = 0;
                let view = loop {
                    let from = sent().len();
                    let view = tab(&stores[0], true);
                    go(&view, &format!("blank-{name}"));
                    assert!(seen(&finished));
                    go(&view, &format!("busy-{name}"));
                    assert!(titled("busy"));
                    if matches!(way, "location" | "same-host" | "form" | "link" | "reload" | "open") {
                        spin(10., &|| sent().len() > from + 2);
                        assert!(sent().len() > from + 2, "{way}: the page asks before the card: {:?}", sent());
                    }
                    go(&view, dead.as_str());
                    let (view, moves, _) = arrive(view, &stores[0], &|| events.borrow().iter().any(|e| e.covers()));
                    // Only a page that stayed in its view can go on without the card.
                    if way != "reload" || moves == 0 {
                        break view;
                    }
                    tries += 1;
                    assert!(tries < 5, "{way}: the page never stays in its view");
                };
                assert!(events.borrow().iter().any(|e| e.covers()), "{way}: {:?}", events.borrow());
                events.borrow_mut().clear();
                let (back, before) = (list(false), sent().len());
                spin(1.5, &|| false);
                // A load that is let go on says so.
                let quiet = events.borrow().iter().all(|e| matches!(e, Event::Loading(false)) || way == "hash" && matches!(e, Event::UrlChanged { .. }));
                if !quiet || way != "hash" && list(false) != back {
                    lost.borrow_mut().push(format!("{way}: the page goes on under the card: {:?} {:?}", list(false), events.borrow()));
                }
                if sent().len() != before {
                    lost.borrow_mut().push(format!("{way}: the server is asked under the card: {:?}", &sent()[before..]));
                }
                let moved = || events.borrow().iter().any(|e| matches!(e, Event::Committed { .. }));
                view.cover(false);
                if way == "reload" {
                    spin(5., &moved);
                    assert!(moved() && sent().len() > before, "without the card the page goes on: {:?}", events.borrow());
                }
            });
        }
        assert!(lost.borrow().is_empty(), "{:#?}", lost.borrow());

        let elsewhere = format!("http://localhost:{}/late?typed", root.port().unwrap());
        for (way, _) in WAYS {
            for (typed, title) in [("late?typed", "typed seat=normal marked"), ("moves", "typed seat=normal marked"), (elsewhere.as_str(), "typed - marked")] {
                autoreleasepool(|_| {
                    let (view, before) = autoreleasepool(|_| {
                        let view = tab(&stores[0], true);
                        go(&view, &format!("busy-{way}"));
                        assert!(titled("busy"));
                        spin(0.3, &|| false);
                        let before = view.url().unwrap();
                        go(&view, typed);
                        (view, before)
                    });
                    let arrived = || titled_now(&events, title);
                    let ended = || arrived() || events.borrow().iter().any(|e| matches!(e, Event::Failed { .. }));
                    let (view, moves, count) = arrive(view, &stores[0], &ended);
                    if !arrived() || !quiet() || moves > 1 {
                        let last = events.borrow().iter().rev().find(|e| matches!(e, Event::Failed { .. } | Event::Committed { .. })).map(|e| format!("{e:?}"));
                        lost.borrow_mut().push(format!("{way}, {typed}: {last:?}"));
                        return;
                    }
                    spin(0.3, &|| false);
                    let old = format!("GET {}", before.path());
                    if moves > 0 && (ASKED.lock().unwrap()[count..].contains(&old) || titled_now(&events, "busy")) {
                        lost.borrow_mut().push(format!("{way}, {typed}: the page before is loaded again"));
                    }
                    let sent = ASKED.lock().unwrap()[count..].iter().filter(|r| r.contains("/late?typed")).count();
                    if moves > 0 && sent != 1 {
                        let by = ASKED_BY.lock().unwrap();
                        let from = count.saturating_sub(4);
                        let times: Vec<_> = by[from..].iter().map(|(v, r, at)| format!("{v} {r} +{} ms", (*at - by[from].2).as_millis())).collect();
                        lost.borrow_mut().push(format!("{way}, {typed}: asked for {sent} times, the new view is view-{}: {times:?}", views.get()));
                    }
                    if list(false).last().map(String::as_str) != Some(before.path()) || !list(true).is_empty() {
                        lost.borrow_mut().push(format!("{way}, {typed}: Back list {:?}, forward {:?}", list(false), list(true)));
                    }
                    events.borrow_mut().clear();
                    view.back();
                    if !committed(before.path()) {
                        lost.borrow_mut().push(format!("{way}, {typed}: Back does not lead to the page"));
                    } else if way != "hash" && list(true) != ["/late"] {
                        lost.borrow_mut().push(format!("{way}, {typed}: forward after Back {:?}", list(true)));
                    }
                });
            }
        }

        assert!(lost.borrow().is_empty(), "{:#?}", lost.borrow());

        let cancel = || {
            autoreleasepool(|_| {
                let page = web_view(&window.contentView().unwrap()).unwrap();
                // SAFETY: main-thread call on a live web view.
                unsafe { page.stopLoading() };
            });
        };
        let starts = || events.borrow().iter().filter(|e| matches!(e, Event::Loading(true))).count();
        for (first, typed, blocked) in
            [(false, "late-and-cut", false), (true, "late-and-cut", false), (false, "late?typed-blocked", true), (true, "late?typed-blocked", true)]
        {
            autoreleasepool(|_| {
                let case = format!("{typed}, first page of the tab {first}");
                let view = autoreleasepool(|_| {
                    let view = if first { made(&stores[0], true) } else { tab(&stores[0], true) };
                    go(&view, "blank-before");
                    assert!(seen(&finished), "{case}: {:?}", events.borrow());
                    view
                });
                let (before, listed) = (view.committed_url().unwrap(), autoreleasepool(|_| list(false)));
                let url = go(&view, typed);
                for count in 1..=2 {
                    spin(10., &|| starts() == count);
                    cancel();
                }
                spin(10., &|| kept_back.borrow().is_some());
                refused.set(blocked);
                let (view, moves, _) = arrive(view, &stores[0], &|| events.borrow().iter().any(|e| e.covers()));
                refused.set(false);
                assert_eq!(moves, 1, "{case}");
                let card = |e: &Event| match e {
                    Event::Blocked { url: named, .. } => blocked && *named == url,
                    Event::Failed { url: Some(named), .. } => !blocked && *named == url && e.covers(),
                    _ => false,
                };
                assert!(events.borrow().iter().any(card), "{case}: {:?}", events.borrow());
                assert!(view.committed_url().is_none(), "{case}: a new view, so no page under the card");
                assert_eq!(list(false), listed, "{case}: the Back list");
                let sent = asked("GET /blank-before");
                view.cover(true);
                events.borrow_mut().clear();
                view.load(&before);
                assert!(seen(&|e| matches!(e, Event::Finished { url, .. } if *url == before)), "{case}: Back shows the page before: {:?}", events.borrow());
                view.cover(false);
                spin(0.5, &|| false);
                assert_eq!(asked("GET /blank-before"), sent + 1, "{case}");
                assert!(kept_back.borrow().is_none() && list(false).starts_with(&listed), "{case}: {:?}", list(false));
            });
        }
        for store in &stores {
            let (name, lockdown) = (store.0, store.2 == ShieldLevel::Lockdown);
            let title = format!("typed seat={name}{}", if lockdown { "" } else { " marked" });
            let view = tab(store, true);
            go(&view, "asks");
            assert!(lockdown || titled("busy"), "{name}: {:?}", events.borrow());
            spin(0.3, &|| false);
            let sent = asked("POST /busy-location");
            go(&view, "moves");
            let (view, moves, _) = arrive(view, store, &|| titled_now(&events, &title));
            assert!(titled_now(&events, &title) && quiet(), "{name}: {:?}", events.borrow());
            assert_eq!(moves, usize::from(!lockdown), "{name}");
            spin(0.5, &|| false);
            assert!(!ASKED_BY_RULE.load(Ordering::Relaxed), "{name}: its rules in the new view");
            assert!(!titled_now(&events, "busy"), "{name}: nothing of the page before");
            assert_eq!(list(false).len(), 2, "{name}: {:?}", list(false));
            view.back();
            spin(1.5, &|| false);
            assert_eq!(asked("POST /busy-location"), sent, "{name}: the form is not sent again");
            drop(view);

            let view = tab(store, true);
            let url = go(&view, "late?typed-kept-back");
            for count in 1..=2 {
                spin(10., &|| starts() == count);
                cancel();
            }
            spin(10., &|| kept_back.borrow().is_some());
            let (view, moves, _) = arrive(view, store, &|| starts() == 1);
            assert_eq!(moves, 1, "{name}");
            for count in 1..=4 {
                spin(10., &|| starts() == count);
                assert_eq!(starts(), count, "{name}: {:?}", events.borrow());
                cancel();
            }
            assert!(seen(&|e| matches!(e, Event::Failed { url: Some(failed), .. } if *failed == url)), "{name}: {:?}", events.borrow());
            assert!(kept_back.borrow().is_none() && !view.kept_back(&url), "{name}: no second view");
            drop(view);

            let view = tab(store, false);
            go(&view, "late?typed");
            spin(10., &|| starts() == 1);
            cancel();
            assert!(titled(&title), "{name}: its cookies, its script: {:?}", events.borrow());
            assert!(quiet(), "{name}: {:?}", events.borrow());
            spin(0.5, &|| false);
            assert!(!ASKED_BY_RULE.load(Ordering::Relaxed), "{name}: its rules");

            let typed = go(&view, "late?typed-again");
            for count in 1..=3 {
                spin(10., &|| starts() == count);
                cancel();
            }
            assert!(!events.borrow().iter().any(|e| matches!(e, Event::Failed { .. })), "{name}: it starts again");
            let other = go(&view, "late?typed-other");
            for count in 1..=6 {
                spin(10., &|| starts() == count);
                assert_eq!(starts(), count, "{name}: another address counts anew: {:?}", events.borrow());
                cancel();
            }
            assert!(seen(&|e| matches!(e, Event::Failed { url: Some(url), code: -1, .. } if *url == other)), "{name}: then it failed: {:?}", events.borrow());
            spin(1., &|| false);
            assert_eq!(starts(), 6);
            assert_ne!(typed, other);
            drop(view);
            assert!(lost.borrow().is_empty(), "{name}: {:#?}", lost.borrow());
        }

        let view = tab(&stores[0], true);
        go(&view, "");
        assert!(seen(&finished));
        go(&view, "late?typed");
        spin(10., &|| starts() == 1);
        view.stop();
        spin(2.5, &|| false);
        assert_eq!(starts(), 1, "Stop ends it");
        go(&view, "late?typed");
        spin(10., &|| starts() == 1);
        view.back();
        assert!(committed("/seat-normal"), "Back goes back: {:?}", events.borrow());
        spin(2.5, &|| false);
        assert!(!titled_now(&events, "typed"), "and the address does not come after it");
        go(&view, "");
        assert!(seen(&finished));
        go(&view, "late?typed");
        spin(10., &|| starts() == 1);
        click(450., false, none);
        assert!(committed("/next"), "a click in the page goes where it leads: {:?}", events.borrow());
        spin(2.5, &|| false);
        assert!(!titled_now(&events, "typed"), "in place of the address");

        go(&view, "");
        assert!(seen(&finished));
        go(&view, "late?typed");
        assert!(committed("/late"));
        for (step, leads) in [(WebView::reload as fn(&WebView), "/late"), (WebView::back, "/"), (WebView::forward, "/late")] {
            events.borrow_mut().clear();
            step(&view);
            assert!(committed(leads), "a step of the user's goes on: {:?}", events.borrow());
        }

        // Both desktop shells leave these two unsaid.
        let no_error = || events.borrow().iter().all(|e| !matches!(e, Event::Failed { code, .. } if !matches!(code, -999 | 102)));
        go(&view, "restless");
        spin(2., &|| false);
        assert!(no_error(), "a page that replaces its own load: {:?}", events.borrow());
        go(&view, "");
        let (view, _, _) = arrive(view, &stores[0], &|| events.borrow().iter().any(finished));
        assert!(seen(&finished), "an address opens over it: {:?}", events.borrow());
        for end in ["stop", "other"] {
            go(&view, "");
            assert!(seen(&finished));
            go(&view, "slow?ended");
            spin(10., &|| starts() == 1);
            match end {
                "stop" => view.stop(),
                _ => view.load(&root.join("blank").unwrap()),
            }
            spin(2., &|| false);
            assert!(no_error() && starts() == if end == "stop" { 1 } else { 2 }, "{end}: {:?}", events.borrow());
            assert!(end == "stop" || committed("/blank"), "the second address opens: {:?}", events.borrow());
        }
        for path in ["file", "moves-to-file", "moves-to-app", "nothing", "reset"] {
            go(&view, "");
            assert!(seen(&finished));
            let request = format!("GET /{path}");
            let before = asked(&request);
            go(&view, path);
            spin(2., &|| false);
            assert_eq!(asked(&request), before + 1, "{path} is asked for once: {:?}", events.borrow());
            assert!(no_error(), "{path}: {:?}", events.borrow());
        }

        for host in ["127.0.0.1", "localhost"] {
            go(&view, "");
            assert!(seen(&finished));
            let path = format!("slow?typed-{host}");
            go(&view, &format!("http://{host}:{}/{path}", root.port().unwrap()));
            spin(6., &|| false);
            assert_eq!(asked(&format!("GET /{path}")), 1, "a server that takes long is asked once");
            view.stop();
        }
        drop(view);

        for (n, store) in stores.iter().enumerate() {
            // Dropped twice, the first repeat goes as silently as the user's load, and the shell makes a new view. The
            // third time the load in that view does.
            for (drops, waits) in [(1, 0.5), (2, 1.), (3, 2.)] {
                let view = made(store, true);
                let dropping = Dropping::new(drops);
                let url = root.join(&format!("late?typed-silent-{n}")).unwrap();
                autoreleasepool(|_| view.load(&url));
                assert_eq!(starts(), 0);
                let (view, moves, _) = arrive(view, store, &|| titled_now(&events, "typed"));
                assert!(titled_now(&events, "typed"), "a load that never began in a view without a page: {:?}", events.borrow());
                assert_eq!((DROPS.load(Ordering::Relaxed), moves > 0), (0, drops > 1), "a second one opens in a new view");
                let asked = LOADS.lock().unwrap();
                let (dropped, next) = (asked[usize::from(drops) - 1], asked[usize::from(drops)]);
                assert!(next - dropped >= Duration::from_secs_f64(waits), "{drops}: looked after {:?}", next - dropped);
                drop((dropping, view));
            }
        }

        let dropped = |leaves: bool, name: &str| {
            let view = tab(&stores[0], leaves);
            go(&view, "stops");
            assert!(titled("busy"));
            let url = go(&view, &format!("http://localhost:{}/late?typed-{name}", root.port().unwrap()));
            (view, url, format!("GET /late?typed-{name}"))
        };
        let failed = |url: &Url| events.borrow().iter().any(|e| matches!(e, Event::Failed { url: Some(failed), code: -1, .. } if failed == url));
        let (view, _, request) = dropped(true, "dropped");
        let (view, moves, _) = arrive(view, &stores[0], &|| titled_now(&events, "typed"));
        assert!(titled_now(&events, "typed") && moves <= 1 && asked(&request) == 1, "{:?}", events.borrow());
        drop(view);
        let (view, url, request) = dropped(false, "kept");
        spin(30., &|| failed(&url) || titled_now(&events, "typed"));
        assert!(failed(&url) || titled_now(&events, "typed"), "never silence: {:?}", events.borrow());
        assert!(asked(&request) <= 1);
        drop(view);
        for end in ["stop", "back", "reload", "origin", "instead", "close"] {
            let (view, url, request) = dropped(false, end);
            spin(0.2, &|| false);
            let view = match end {
                "stop" => Some(view).inspect(WebView::stop),
                "back" => Some(view).inspect(WebView::back),
                "reload" => Some(view).inspect(WebView::reload),
                "origin" => Some(view).inspect(WebView::reload_from_origin),
                "instead" => {
                    view.load(&root.join("slow?typed-instead").unwrap());
                    Some(view)
                }
                _ => {
                    autoreleasepool(|_| drop(view));
                    None
                }
            };
            let sent = asked(&request);
            spin(6., &|| false);
            assert!(asked(&request) == sent && !titled_now(&events, "typed") && !failed(&url), "{end}: {:?}", events.borrow());
            drop(view);
        }
        let (view, url, request) = dropped(false, "refused");
        spin(0.2, &|| false);
        let began = starts();
        refused.set(true);
        let blocked = |url: &Url| events.borrow().iter().any(|e| matches!(e, Event::Blocked { url: named, .. } if named == url));
        spin(6., &|| blocked(&url));
        assert!(began > 0 || blocked(&url) && asked(&request) == 0, "each try is checked again: {:?}", events.borrow());
        refused.set(false);
        drop(view);

        for store in &stores {
            let view = tab(store, true);
            let pid = view.process_id().unwrap().to_string();
            let signal = |name: &str| std::process::Command::new("/bin/kill").args([name, &pid]).status().unwrap().success();
            let answered = Rc::new(Cell::new(false));
            let ask = || {
                let answers = answered.clone();
                answered.set(false);
                view.ping(move || answers.set(true));
            };
            ask();
            spin(10., &|| answered.get());
            assert!(answered.get(), "{}: a page that is well answers", store.0);
            let stopped = signal("-STOP");
            ask();
            spin(2., &|| answered.get());
            let early = answered.get();
            assert!(signal("-CONT") && stopped);
            assert!(!early, "{}: a page whose process stands still does not", store.0);
            spin(10., &|| answered.get());
            assert!(answered.get(), "{}: it answers once it goes on", store.0);
            go(&view, "slow?ping");
            spin(10., &|| events.borrow().iter().any(|e| matches!(e, Event::Loading(true))));
            ask();
            spin(10., &|| answered.get());
            assert!(answered.get(), "{}: one that waits for a slow server answers", store.0);
            autoreleasepool(|_| drop(view));
        }

        for host in ["127.0.0.1", "localhost"] {
            let view = tab(&stores[0], true);
            go(&view, "hangs");
            assert!(titled("hangs"));
            spin(1.5, &|| false);
            let path = format!("late?typed-hangs-{host}");
            let url = go(&view, &format!("http://{host}:{}/{path}", root.port().unwrap()));
            let answered = Rc::new(Cell::new(false));
            let answers = answered.clone();
            view.ping(move || answers.set(true));
            spin(9., &|| titled_now(&events, "typed") || kept_back.borrow().is_some());
            let (opened, sent) = (titled_now(&events, "typed"), asked(&format!("GET /{path}")));
            assert!(opened || !answered.get(), "a page that hangs does not answer, so the shell asks the user");
            kept_back.take();
            autoreleasepool(|_| drop(view));
            if !opened {
                let view = made(&stores[0], true);
                autoreleasepool(|_| view.load(&url));
                spin(10., &|| titled_now(&events, "typed"));
                assert!(titled_now(&events, "typed"), "{host}: {:?}", events.borrow());
                drop(view);
            }
            assert!(asked(&format!("GET /{path}")) <= sent + 1);
        }

        for cards in [false, true] {
            let view = tab(&stores[0], cards);
            go(&view, "goes-on");
            assert!(titled("goes on"));
            view.load(&dead);
            assert!(seen(&|e| matches!(e, Event::Failed { .. })));
            if cards {
                spin(2., &|| false);
                assert!(
                    !events.borrow().iter().any(|e| matches!(e, Event::Committed { url, .. } if url.path() == "/blank")),
                    "not under the card: {:?}",
                    events.borrow()
                );
                view.cover(false);
            }
            assert!(committed("/blank"), "after the address failed the page goes where it likes, once no card is over it: {:?}", events.borrow());
            go(&view, "posts");
            assert!(committed("/blank"), "and sends its forms: {:?}", events.borrow());
        }
        let done = Rc::new(Cell::new(false));
        let removed = done.clone();
        stores[0].1.remove_all_data(move || removed.set(true));
        spin(10., &|| done.get());

        let view = open("blocked");
        assert!(seen(&|e| matches!(e, Event::Blocked { message, .. } if message.contains("“webkit:”"))), "{:?}", events.borrow());
        drop(view);

        let view = open("print");
        spin(10., &|| window.attachedSheet().is_some());
        let sheet = window.attachedSheet().expect("the page's Print opens the print sheet");
        let printed = |e: &Event| matches!(e, Event::TitleChanged(t) if t == "printed");
        assert!(!events.borrow().iter().any(printed), "print() waits for the sheet");
        window.endSheet_returnCode(&sheet, 0);
        assert!(seen(&printed), "print() returns once the sheet closes");
        drop(view);

        let view = open("prints-again");
        spin(10., &|| window.attachedSheet().is_some());
        window.endSheet_returnCode(&window.attachedSheet().expect("the print sheet"), 0);
        assert!(seen(&printed), "no second sheet after Cancel");
        assert!(window.attachedSheet().is_none());
        app.sendEvent(&mouse_down(450., none));
        click(450., false, none);
        spin(10., &|| window.attachedSheet().is_some());
        window.endSheet_returnCode(&window.attachedSheet().expect("a click lets the page print again"), 0);
        view.set_agent_gate(Some(Rc::new(|_| true)));
        app.sendEvent(&mouse_down(450., none));
        click(450., false, none);
        spin(1., &|| window.attachedSheet().is_some());
        assert!(window.attachedSheet().is_none(), "an agent's page prints nothing");
        drop(view);

        let view = open("login");
        let mut fails = Vec::new();
        for _ in 0..3 {
            assert!(seen(&|e| matches!(e, Event::Prompt(_))), "{:?}", events.borrow());
            let at = events.borrow().iter().position(|e| matches!(e, Event::Prompt(_))).unwrap();
            let Event::Prompt(prompt) = events.borrow_mut().remove(at) else { unreachable!() };
            if let PromptKind::Credentials { failed, .. } = &prompt.kind {
                fails.push(*failed);
            }
            prompt.accept("", Some(("ann", "wrong")));
        }
        assert_eq!(fails, [false, true, true]);
        assert!(seen(&|e| matches!(e, Event::Blocked { message, .. } if message == engine::view_policy::SIGN_IN_STOPPED)));
        assert!(seen(&|e| matches!(e, Event::TitleChanged(t) if t == "refused")), "the server's own page shows");
        drop(view);

        let view = open("login");
        assert!(seen(&|e| matches!(e, Event::Prompt(_))));
        events.borrow_mut().retain(|e| !matches!(e, Event::Prompt(_)));
        assert!(seen(&|e| matches!(e, Event::TitleChanged(t) if t == "refused")), "Cancel shows the server's own page");
        drop(view);
        window.close();
        println!("page_actions: ok");
    }
}

fn main() {
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("page_actions: skipped (opens a window; pass --ignored)");
    } else if cfg!(target_os = "macos") {
        #[cfg(target_os = "macos")]
        window::run();
    }
}

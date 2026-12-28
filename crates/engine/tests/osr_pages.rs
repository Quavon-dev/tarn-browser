// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Offscreen Chromium pages against a server on this machine: storage handed over from another
//! engine reaches only the first page of its own origin, and what the filter lists hide is hidden.
//! A key press the page keeps never comes back. An extension's own page keeps to its origin and reads
//! no server of this network, and workers run while an extension does. A screen reader is told a page
//! with the frames in it and presses what it finds there. What is dragged in a page or dropped on it
//! reaches the page, or the shell where the page leaves dropped files alone.
//!
//! Chromium starts only where its sandbox works, and on macOS only from an app bundle, so this
//! runs on Linux when asked: `cargo test -p engine --features chromium --test osr_pages -- --ignored`.

#[cfg(target_os = "linux")]
mod pages {
    use std::cell::{Cell, RefCell};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use engine::Event;
    use engine::handover::Storage;
    use engine::nav_policy::Site;
    use engine::osr::{self, Button, By, ExtensionPage, Key, Mode, Mods, Opening, OsrEvent, OsrView, Readiness, Rules, Seat};
    use engine::request_filter::Shield;
    use engine::tarn_ext::{ExtensionView, PageSpec, Resource, RunAt, Script, World, WorldScripts, bootstrap};
    use serde_json::{Value, json};
    use shield::ShieldLevel;
    use url::Url;

    const REPORT: &str = "<script>
        const read = (get) => { try { return get() ?? 'nothing' } catch { return 'nothing' } };
        const got = read(() => localStorage.k) + '-' + read(() => sessionStorage.s);
        if (top === window) fetch('/got?' + got); else parent.postMessage(got, '*');
    </script>";

    /// Says how its ad shows to its first script, once it is hidden, and how many sheets it has then.
    const AD: &str = "<div class=ad>ad</div><script>
        const shows = () => getComputedStyle(document.querySelector('.ad:last-of-type')).display;
        fetch('/first?' + shows());
        const wait = setInterval(() => {
            if (document.readyState !== 'complete' || shows() !== 'none') return;
            clearInterval(wait);
            setTimeout(() => fetch('/hidden?' + document.adoptedStyleSheets.length + document.querySelectorAll('style').length), 300);
        }, 5);
    </script>";
    /// Puts its own sheet in the place of all others, then another ad on the page.
    const OWN_SHEET: &str = "<body><script>
        document.adoptedStyleSheets = [new CSSStyleSheet()];
        document.body.insertAdjacentHTML('beforeend', '<div class=ad>ad</div>');
        requestAnimationFrame(() => fetch('/own?' + getComputedStyle(document.querySelector('.ad')).display));
    </script>";

    /// Changes the page more than is watched, then puts its own sheet in the place of all others and
    /// changes nothing more.
    const QUIET_SHEET: &str = "<body><div class=ad>ad</div><script>
        const shows = () => getComputedStyle(document.querySelector('.ad')).display;
        onload = () => {
            for (let i = 0; i < 2000; i++) document.body.append(document.createElement('i'));
            setTimeout(() => {
                document.adoptedStyleSheets = [new CSSStyleSheet()];
                const own = shows();
                setTimeout(() => fetch('/quiet?' + own + shows()), 1500);
            }, 100);
        };
    </script>";

    const ORIGIN: &str = "abcdefghijklmnopabcdefghijklmnop";
    /// The script of an extension's page, which does what its address or a message names.
    const OWN_PAGE: &str = "const at = new URLSearchParams(location.search), server = at.get('server');
        const read = (url) => fetch(url).then((r) => r.text()).catch(() => 'refused');
        const heard = (from) => new Promise((done) => { from.onmessage = (e) => done(e.data); from.onerror = () => done('no worker') });
        const tasks = {
            read: async () => {
                const worker = new Worker('worker.js'), answer = heard(worker);
                worker.postMessage(server + '/vault?worker');
                return [await read(server + '/vault?page'), await answer].join();
            },
            files: async () => ((await read('inner.js')).includes('postMessage') ? 'read' : 'refused'),
            frames: async () => {
                const inner = heard(window);
                for (const src of ['inner.html', server + '/framed-by-page']) document.body.append(Object.assign(document.createElement('iframe'), { src }));
                return await inner;
            },
            asks: async () => { alert('x'); return String(confirm('x')) + (await Notification.requestPermission()); },
            leaves: async () => { location.href = server + '/left'; open('https://example.com/unasked'); await new Promise((done) => setTimeout(done, 700)); return 'stayed'; },
            link: async () => {
                document.body.append(Object.assign(document.createElement('a'), { href: at.get('to'), target: at.get('target') ?? '', style: 'position:fixed;inset:0' }));
                return 'ready';
            },
            closes: async () => { close(); return 'asked'; },
            works: async () => { document.head.append(Object.assign(document.createElement('script'), { src: 'workers.js' })); return 'started'; },
        };
        const run = async (task) => chrome.runtime.sendMessage(task + ':' + await tasks[task]());
        chrome.runtime.onMessage.addListener((task) => { run(task) });
        run(at.get('do'));";

    /// Starts one worker of every kind; each says that it ran.
    const WORKERS: &str = "const kept = [new Worker('worker.js?dedicated'), new SharedWorker('worker.js?shared')];
        new OfflineAudioContext(1, 128, 44100).audioWorklet.addModule('worklet.js').then(() => fetch('/ran?worklet'));
        navigator.serviceWorker?.register('worker.js?service').catch(() => fetch('/ran?no-service'));
        setTimeout(() => { kept.push(new Worker('worker.js?dedicated-later')); }, 1500);";
    const WORKER: &str = "fetch('/ran' + location.search);
        if (location.search === '?dedicated') new Worker('worker.js?nested');
        onmessage = (e) => fetch(e.data).then((r) => r.text()).catch(() => 'refused').then((got) => postMessage(got))";
    const KINDS: [&str; 6] = ["dedicated", "dedicated-later", "nested", "service", "shared", "worklet"];

    /// Tries to show and to read an extension's page.
    const INTRUDER: &str = "<iframe src='tarn-extension://abcdefghijklmnopabcdefghijklmnop/ext.html?do=read'></iframe><script>
        const own = 'tarn-extension://abcdefghijklmnopabcdefghijklmnop/ext.html?do=read';
        fetch(own).then(() => 'read', () => 'refused').then((got) => { fetch('/intruded?' + got); location.href = own; setTimeout(() => fetch('/still-here'), 500); });
    </script>";

    /// Something of every kind a screen reader is told.
    const TOLD: &str = "<script>onmessage = (e) => fetch('/pressed?' + e.data)</script><main><h2>Rivers</h2><p>Long and <a href='#x'>short ones</a>.</p>
        <button onclick=\"fetch('/pressed?go')\">Go</button><input type=checkbox checked aria-label=Rain>
        <input aria-label=Name value=Elbe required><input type=password aria-label=Secret value=hunter2>
        <ul><li>One<li>Two</ul><table><tr><th>City<tr><td>Ulm</table><div aria-hidden=true>unseen</div>
        <iframe src='http://127.0.0.1:PORT/told-inner' title=Other width=200 height=60></iframe>
        <div style='height:3000px'></div><button id=far onclick=\"fetch('/pressed?far-' + event.isTrusted)\">Far</button></main>";

    /// A box to drag onto a field that takes it, beside one that does not.
    const DRAG: &str = "<style>div { position: fixed; left: 0; width: 100px; height: 100px }</style>
        <div id=box draggable=true style='top: 0; background: teal'>box</div><div id=takes style='top: 200px'></div><script>
        const takes = document.querySelector('#takes'), box = document.querySelector('#box');
        box.ondragstart = (e) => e.dataTransfer.setData('text/plain', 'carried');
        box.ondragend = (e) => fetch('/ended?' + e.dataTransfer.dropEffect);
        takes.ondragover = (e) => e.preventDefault();
        takes.ondrop = async (e) => {
            e.preventDefault();
            const texts = await Promise.all([...e.dataTransfer.files].map(async (f) => f.name + '-' + await f.text()));
            fetch('/dropped?' + [e.dataTransfer.getData('text/plain'), ...texts].join());
        };
        </script>";

    fn answer(path: &str, port: u16) -> (String, String) {
        let page = |body: &str| (String::new(), format!("<!doctype html><title>t</title>{body}"));
        match path {
            "/store" => page("<script>localStorage.k = 'v'; sessionStorage.s = '1'; fetch('/stored')</script>"),
            "/clear" => page("<script>localStorage.clear(); sessionStorage.clear(); fetch('/cleared')</script>"),
            "/report" => page(REPORT),
            "/framed" => page(&format!("<script>onmessage = (e) => fetch('/got?' + e.data)</script><iframe src='http://localhost:{port}/report'></iframe>")),
            "/away" => (format!("Location: http://127.0.0.1:{port}/report\r\n"), String::new()),
            "/ad" => page(AD),
            "/strict" => ("Content-Security-Policy: style-src 'self'; report-uri /refused\r\n".to_owned(), page(AD).1),
            "/sheet" => page(OWN_SHEET),
            "/still" => page(QUIET_SHEET),
            "/busy" => page("<script>fetch('/works').then(() => { const end = Date.now() + 1500; while (Date.now() < end); })</script>"),
            "/keep" | "/leave" => page(
                "<script>onkeydown = (e) => { if (location.pathname === '/keep') e.preventDefault(); fetch('/key?' + e.code) }; onload = () => fetch('/keys')</script>",
            ),
            "/spin" => page("<script>fetch('/spins').then(() => { for (;;); })</script>"),
            "/intruder" => page(INTRUDER),
            "/told" => page(&TOLD.replace("PORT", &port.to_string())),
            "/told-inner" => page("<button onclick=\"parent.postMessage('inner', '*')\">Inner</button>"),
            "/drag" => page(DRAG),
            "/pops" => page("<script>fetch('/popped?' + (window.open('/unasked') ? 'window' : 'none'))</script>"),
            "/pops-clicked" => page(
                "<button style='position: fixed; inset: 0; width: 100%' onclick=\"window.open('/first-pop'); window.open('/second-pop')\">two</button><script>onload = () => fetch('/pops-ready')</script>",
            ),
            "/workers" => page("<script src='workers.js'></script>"),
            "/workers.js" => (String::new(), WORKERS.to_owned()),
            "/worklet.js" => (String::new(), String::new()),
            _ if path.starts_with("/worker.js") => (String::new(), WORKER.to_owned()),
            _ if path.starts_with("/vault") => (String::new(), "vault".to_owned()),
            _ => (String::new(), String::new()),
        }
    }

    /// Serves the pages above and keeps what was asked for, as host and path.
    fn serve(listener: TcpListener, port: u16, log: Arc<Mutex<Vec<String>>>) {
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let log = log.clone();
                std::thread::spawn(move || {
                    let mut request = [0; 8192];
                    let read = stream.read(&mut request).unwrap_or(0);
                    let request = String::from_utf8_lossy(&request[..read]).into_owned();
                    let path = request.split_whitespace().nth(1).unwrap_or_default().to_owned();
                    let host = request.lines().find_map(|l| l.strip_prefix("Host: ")).and_then(|h| h.split(':').next()).unwrap_or_default().to_owned();
                    log.lock().unwrap().push(format!("{host}{path}"));
                    let (headers, body) = answer(&path, port);
                    let status = if headers.starts_with("Location") { "302 Found" } else { "200 OK" };
                    let kind = if path.split('?').next().is_some_and(|p| p.ends_with(".js")) { "javascript" } else { "html" };
                    let head =
                        format!("HTTP/1.1 {status}\r\nContent-Type: text/{kind}\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n", body.len());
                    stream.write_all((head + &body).as_bytes()).ok();
                });
            }
        });
    }

    struct Bench {
        port: u16,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl Bench {
        fn until(&self, what: &str, done: impl Fn() -> bool) {
            let end = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < end, "{what}: {:?}", self.seen.lock().unwrap());
                osr::pump();
                std::thread::sleep(Duration::from_millis(4));
            }
        }

        /// The next request that starts with `prefix`, which is then forgotten.
        fn next(&self, prefix: &str) -> String {
            let at = || self.seen.lock().unwrap().iter().position(|s| s.starts_with(prefix));
            self.until(prefix, || at().is_some());
            let ix = at().unwrap();
            self.seen.lock().unwrap().remove(ix)
        }

        fn local(&self) -> String {
            format!("http://127.0.0.1:{}", self.port)
        }

        fn seat(&self) -> Seat {
            let seat = Seat::in_memory();
            let matcher = shield::matcher::Matcher::new(&["##.ad\n"], &[], &[]);
            osr::set_shield(&seat, Shield { site_for: Box::new(|_| Site::new(ShieldLevel::Standard)), matcher }, Default::default());
            self.until("the store opens", || osr::readiness(&seat) == Readiness::Ready);
            seat
        }

        fn open(&self, seat: &Seat, url: &str) -> OsrView {
            self.open_heard(seat, url, |_| {})
        }

        fn open_heard(&self, seat: &Seat, url: &str, heard: impl Fn(OsrEvent) + 'static) -> OsrView {
            let opening = Opening {
                seat: seat.clone(),
                url,
                by: By::User,
                size: (800., 600.),
                ext: None,
                rules: Rules::default(),
                sink: Rc::new(heard),
                downloads: Rc::new(|_| {}),
            };
            OsrView::new(opening, 1.).expect("a page")
        }

        fn url(&self, path: &str) -> String {
            format!("http://localhost:{}{path}", self.port)
        }

        /// What a page of this origin stored, as read from it.
        fn stored(&self) -> Storage {
            let page = self.open(&self.seat(), &self.url("/store"));
            self.next("localhost/stored");
            let got = Rc::new(RefCell::new(None));
            let into = got.clone();
            page.read_storage(move |storage| drop(into.replace(Some(storage))));
            self.until("the storage is read", || got.borrow().is_some());
            let storage = got.take().unwrap().expect("storage");
            assert_eq!(storage.origin(), format!("http://localhost:{}", self.port));
            storage
        }
    }

    fn storage_goes_to_the_first_page_of_its_origin(bench: &Bench) {
        const NOTHING: &str = "/got?nothing-nothing";
        let first = |url: &str| {
            let storage = bench.stored();
            let page = bench.open(&bench.seat(), url);
            page.hand_over(storage);
            page
        };
        let page = first(&bench.url("/report"));
        assert_eq!(bench.next("localhost/got"), "localhost/got?v-1");
        page.load(&bench.url("/clear"));
        bench.next("localhost/cleared");
        page.load(&bench.url("/report"));
        assert_eq!(bench.next("localhost/got"), format!("localhost{NOTHING}"), "only once");

        let page = first(&bench.url("/away"));
        assert_eq!(bench.next("127.0.0.1/got"), format!("127.0.0.1{NOTHING}"), "a redirect to another origin");
        page.load(&bench.url("/report"));
        assert_eq!(bench.next("localhost/got"), format!("localhost{NOTHING}"), "the first page has gone by");

        let page = first(&format!("http://127.0.0.1:{}/framed", bench.port));
        assert_eq!(bench.next("127.0.0.1/got"), format!("127.0.0.1{NOTHING}"), "a frame");
        drop(page);

        let nobody = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let page = first(&format!("http://localhost:{nobody}/"));
        bench.until("the load fails", || page.url().is_some_and(|u| u.port() == Some(nobody)));
        page.load(&bench.url("/report"));
        assert_eq!(bench.next("localhost/got"), format!("localhost{NOTHING}"), "the first load failed");
    }

    fn listed_elements_are_hidden_from_the_first_script_on(bench: &Bench) {
        let page = bench.open(&bench.seat(), &bench.url("/clear"));
        for path in ["/ad", "/strict", "/ad"] {
            page.load(&bench.url(path));
            assert_eq!(bench.next("localhost/first"), "localhost/first?none", "{path}");
            assert_eq!(bench.next("localhost/hidden"), "localhost/hidden?10", "one sheet, no element: {path}");
        }
        page.load(&bench.url("/sheet"));
        assert_eq!(bench.next("localhost/own"), "localhost/own?none");
        page.load(&bench.url("/still"));
        assert_eq!(bench.next("localhost/quiet"), "localhost/quiet?blocknone", "back without a change of the page");
        assert!(!bench.seen.lock().unwrap().iter().any(|s| s.contains("/refused")), "the site's policy has nothing to report");

        for host in ["localhost", "127.0.0.1"] {
            page.load(&bench.url("/busy"));
            bench.next("localhost/works");
            page.load(&format!("http://{host}:{}/ad", bench.port));
            assert_eq!(bench.next(&format!("{host}/hidden")), format!("{host}/hidden?10"), "after a page that kept Chromium waiting");
        }
    }

    fn a_page_that_goes_answers_once(bench: &Bench) {
        let page = bench.open(&bench.seat(), &bench.url("/spin"));
        bench.next("localhost/spins");
        let answers = Rc::new(Cell::new((0, false)));
        let into = answers.clone();
        page.read_storage(move |storage| into.set((into.get().0 + 1, storage.is_some())));
        let end = Instant::now() + Duration::from_millis(500);
        bench.until("the page is stuck", || Instant::now() > end);
        assert_eq!(answers.get(), (0, false));
        drop(page);
        bench.until("the page closed", || answers.get().0 > 0);
        let end = Instant::now() + Duration::from_millis(500);
        bench.until("nothing more", || Instant::now() > end);
        assert_eq!(answers.get(), (1, false));
    }

    /// The process of every page of this test: Chromium forks them from its sandboxed zygote, whose
    /// command line they keep.
    fn renderers() -> Vec<String> {
        let read = |pid: &str, file: &str| String::from_utf8_lossy(&std::fs::read(format!("/proc/{pid}/{file}")).unwrap_or_default()).into_owned();
        let parent = |pid: &str| read(pid, "status").lines().find_map(|l| l.strip_prefix("PPid:").map(|p| p.trim().to_owned())).unwrap_or_default();
        let zygote = |pid: &str| read(pid, "cmdline").contains("--type=zygote");
        let pids = std::fs::read_dir("/proc").unwrap().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.parse::<u32>().is_ok());
        let ours = std::process::id().to_string();
        pids.filter(|pid| {
            let up = [parent(pid), parent(&parent(pid))];
            zygote(pid) && up.iter().all(|p| zygote(p)) && parent(&up[1]) == ours
        })
        .collect()
    }

    fn a_page_whose_process_ends_early_loads_or_says_so(bench: &Bench) {
        for wait in [0, 2, 5, 10, 20, 40] {
            let seat = bench.seat();
            let before = renderers();
            let (loaded, ended) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
            let (into_loaded, into_ended) = (loaded.clone(), ended.clone());
            let _page = bench.open_heard(&seat, &bench.url("/ad"), move |event| match event {
                OsrEvent::Loading { loading: false, .. } => into_loaded.set(true),
                OsrEvent::Engine(engine::Event::ContentProcessTerminated) => into_ended.set(true),
                _ => {}
            });
            bench.until("a process starts", || renderers().iter().any(|pid| !before.contains(pid)));
            std::thread::sleep(Duration::from_millis(wait));
            for pid in renderers() {
                std::process::Command::new("kill").args(["-9", &pid]).status().unwrap();
            }
            bench.until("the page loads or says that it ended", || loaded.get() || ended.get());
            println!("process ended {wait} ms after it started: page loaded {}, page says so {}", loaded.get(), ended.get());
        }
    }

    fn a_page_keeps_a_key_press_or_leaves_it(bench: &Bench) {
        for (path, leaves) in [("/keep", false), ("/leave", true)] {
            let left = Rc::new(RefCell::new(Vec::new()));
            let into = left.clone();
            let heard = move |e| {
                if let OsrEvent::KeyLeft(code, mods) = e {
                    into.borrow_mut().push((code, mods));
                }
            };
            let page = bench.open_heard(&bench.seat(), &bench.url(path), heard);
            bench.next("localhost/keys");
            page.set_focus(true);
            let ctrl = Mods { ctrl: true, ..Mods::default() };
            for (key, mods) in [
                (Key::Shortcut('f'), ctrl),
                (Key::Shortcut('s'), Mods { shift: true, ..ctrl }),
                (Key::Right, Mods { alt: true, ..ctrl }),
                (Key::Escape, Mods::default()),
                (Key::Escape, Mods { shift: true, ..Mods::default() }),
            ] {
                page.key(&key, mods, false);
                bench.next("localhost/key?");
                if leaves {
                    bench.until("the key comes back", || !left.borrow().is_empty());
                }
                let end = Instant::now() + Duration::from_millis(300);
                bench.until("nothing more", || Instant::now() > end);
                let expected: Vec<_> = leaves.then_some((key.code(), mods)).into_iter().collect();
                assert_eq!(left.take(), expected, "{path}");
            }
        }
    }

    /// An extension's own page and what the shell hears of it.
    struct Own {
        page: ExtensionPage,
        said: Rc<RefCell<Vec<String>>>,
        tabs: Rc<RefCell<Vec<String>>>,
        closed: Rc<Cell<u32>>,
    }

    impl Bench {
        /// The kinds of worker that said they ran within ten seconds.
        fn ran(&self, asked: impl Fn() -> Vec<String>) -> Vec<String> {
            let end = Instant::now() + Duration::from_secs(10);
            let ran = || {
                let mut ran: Vec<String> = asked().iter().filter_map(|s| s.split_once("/ran?").map(|(_, kind)| kind.to_owned())).collect();
                ran.sort();
                ran
            };
            self.until("time passes", || ran().len() >= KINDS.len() || Instant::now() > end);
            ran()
        }

        /// The page with its files, whose requests `served` keeps.
        fn own(&self, seat: &Seat, level: ShieldLevel, served: &Arc<Mutex<Vec<String>>>) -> Option<Own> {
            let served = served.clone();
            let resources = Arc::new(move |url: &Url| {
                served.lock().unwrap().push(url.to_string());
                let (mime, body) = match url.path() {
                    "/ext.html" => ("text/html", "<!doctype html><body style='margin:0;width:320px;height:210px'><script src=ext.js></script>"),
                    "/ext.js" => ("text/javascript", OWN_PAGE),
                    "/worker.js" => ("text/javascript", WORKER),
                    "/workers.js" => ("text/javascript", WORKERS),
                    "/worklet.js" => ("text/javascript", ""),
                    "/inner.html" => ("text/html", "<!doctype html><script src=inner.js></script>"),
                    "/inner.js" => ("text/javascript", "parent.postMessage(location.pathname + typeof globalThis.chrome?.runtime, '*')"),
                    _ => return Resource { status: 404, mime: "text/plain", csp: None, body: Vec::new() },
                };
                Resource { status: 200, mime, csp: Some("script-src 'self'; object-src 'none'"), body: body.into() }
            });
            let config = json!({"id": ORIGIN, "base": format!("tarn-extension://{ORIGIN}/"), "manifest": "{}", "messages": {}, "locale": "en", "storage": true, "page": true});
            let world = World::for_install("0a1b2c").unwrap();
            let spec = PageSpec {
                world: world.clone(),
                origin: ORIGIN.to_owned(),
                bootstrap: bootstrap(&config),
                resources,
                inspectable: false,
                rules: None,
                cors: Vec::new(),
            };
            let (said, tabs, closed) = (Rc::<RefCell<Vec<String>>>::default(), Rc::<RefCell<Vec<String>>>::default(), Rc::<Cell<u32>>::default());
            let (into_said, into_tabs, into_closed) = (said.clone(), tabs.clone(), closed.clone());
            let sink = move |event| match event {
                Event::ExtensionMessage { world: from, json, .. } => {
                    assert_eq!(from, world);
                    let message: Value = serde_json::from_str(&json).unwrap();
                    into_said.borrow_mut().extend(message["args"][0].as_str().map(str::to_owned));
                }
                Event::OpenTab { url, .. } => into_tabs.borrow_mut().push(url.to_string()),
                _ => panic!("nothing else is told"),
            };
            let page = ExtensionPage::new(seat.clone(), level, spec, Rc::new(sink), Rc::new(move || into_closed.set(into_closed.get() + 1)))?;
            Some(Own { page, said, tabs, closed })
        }

        fn does(&self, own: &Own, what: &str) -> String {
            own.page.load(&Url::parse(&format!("tarn-extension://{ORIGIN}/ext.html?do={what}&server={}", self.local())).unwrap());
            self.says(own)
        }

        fn says(&self, own: &Own) -> String {
            self.until("the page answers", || !own.said.borrow().is_empty());
            own.said.borrow_mut().remove(0)
        }

        fn wait(&self, ms: u64) {
            let end = Instant::now() + Duration::from_millis(ms);
            self.until("time passes", || Instant::now() > end);
        }

        fn asked(&self, what: &str) -> bool {
            self.seen.lock().unwrap().iter().any(|s| s.ends_with(what))
        }
    }

    fn an_extensions_page_keeps_to_its_origin(bench: &Bench) {
        let (seat, served) = (bench.seat(), Arc::default());
        assert!(bench.own(&seat, ShieldLevel::Lockdown, &served).is_none(), "no page at Lockdown");
        let own = bench.own(&seat, ShieldLevel::Standard, &served).expect("a page");
        assert_eq!(bench.does(&own, "frames"), "frames:/inner.htmlundefined", "a frame has no bridge");
        assert_eq!(bench.does(&own, "asks"), "asks:falsedenied", "its questions are declined");
        assert_eq!(bench.does(&own, "leaves"), "leaves:stayed");
        own.page.load(&Url::parse(&bench.url("/loaded-by-shell")).unwrap());
        bench.wait(500);
        for path in ["/framed-by-page", "/left", "/loaded-by-shell"] {
            assert!(!bench.asked(path), "no web page loads in it: {path}");
        }
        assert!(own.tabs.borrow().is_empty(), "nothing opens without a click: {:?}", own.tabs);

        own.page.show(true, true);
        bench.until("the popup fits its page", || own.page.popup_size() == (320., 210.));
        for (to, target, opens) in [
            ("https://example.com/a", "", true),
            ("https://example.com/b", "_blank", true),
            ("http://127.0.0.1:1/", "", false),
            ("http://192.168.1.1/", "_blank", false),
            ("file:///etc/hosts", "", false),
        ] {
            assert_eq!(bench.does(&own, &format!("link&to={to}&target={target}")), "link:ready");
            bench.wait(300);
            for up in [false, true] {
                own.page.view().mouse_button(50., 50., Button::Left, up, 1, Mods::default());
            }
            bench.wait(700);
            assert_eq!(own.tabs.take(), if opens { vec![to.to_owned()] } else { Vec::new() }, "{to} {target}");
            assert_eq!(own.page.view().url().map(|u| u.scheme().to_owned()).as_deref(), Some("tarn-extension"), "{to}");
        }

        served.lock().unwrap().clear();
        let web = bench.open(&seat, &bench.url("/intruder"));
        assert_eq!(bench.next("localhost/intruded"), "localhost/intruded?refused");
        bench.next("localhost/still-here");
        assert!(served.lock().unwrap().is_empty(), "a tab gets none of its files: {served:?}");
        drop(web);

        bench.does(&own, "closes");
        bench.until("the page says that it closed", || own.closed.get() > 0);
    }

    fn an_extensions_page_reads_its_files_and_no_server_of_this_network(bench: &Bench) {
        let (seat, served) = (bench.seat(), Arc::default());
        let own = bench.own(&seat, ShieldLevel::Standard, &served).expect("a page");
        assert_eq!(bench.does(&own, "files"), "files:read");
        let named = format!("http://ip6-loopback:{}", bench.port);
        for (server, how) in [(bench.local(), "by its address"), (named, "by a name that leads to a local address")] {
            assert_eq!(bench.does(&own, &format!("read&server={server}")), "read:refused,refused", "{how}");
            assert!(!bench.asked("/vault?page") && !bench.asked("/vault?worker"), "{how}");
        }
        for pid in renderers() {
            std::process::Command::new("kill").args(["-9", &pid]).status().unwrap();
        }
        bench.until("the page says that its process ended", || own.closed.get() > 0);
    }

    fn workers_run_while_an_extension_does(bench: &Bench) {
        let seat = bench.seat();
        let world = World::for_install("0a1b2c").unwrap();
        let script = Script { run_at: RunAt::DocumentStart, all_frames: true, js: vec!["0".to_owned()], css: Vec::new() };
        let page = bench.open(&seat, &bench.url("/blank"));
        page.add_extension_scripts(Rc::new(WorldScripts { world: world.clone(), bootstrap: "0".to_owned(), scripts: vec![script] }));
        let ran = || {
            bench.seen.lock().unwrap().clear();
            page.load(&bench.url("/workers"));
            bench.ran(|| bench.seen.lock().unwrap().clone())
        };
        assert_eq!(ran(), KINDS, "on a page an extension runs in");
        page.remove_extension_scripts(&world);
        let after = ran();
        assert!(KINDS.iter().all(|kind| *kind == "service" || after.iter().any(|ran| ran == kind)), "after the extension stopped: {after:?}");

        let served = Arc::<Mutex<Vec<String>>>::default();
        let own = bench.own(&seat, ShieldLevel::Standard, &served).expect("a page");
        assert_eq!(bench.does(&own, "works"), "works:started");
        let ran = bench.ran(|| served.lock().unwrap().clone());
        for kind in ["dedicated", "dedicated-later", "worklet"] {
            assert!(ran.iter().any(|ran| ran == kind), "{kind} on an extension's page: {ran:?}");
        }
    }

    fn a_screen_reader_is_told_the_page_and_presses_in_it(bench: &Bench) {
        use engine::page_tree::Item;
        fn all(items: &[Item]) -> Vec<&Item> {
            items.iter().flat_map(|i| std::iter::once(i).chain(all(&i.children))).collect()
        }
        let page = bench.open(&bench.seat(), &bench.url("/told"));
        page.resize(800., 600., 2.);
        page.tell(true);
        let told = RefCell::new(Vec::new());
        let has = |name: &str| {
            if let Some((items, _)) = page.take_told() {
                told.replace(items);
            }
            all(&told.borrow()).iter().any(|i| i.name == name)
        };
        bench.until("the frame is told", || has("Inner") && has("Far"));
        let kinds: Vec<_> = all(&told.borrow()).iter().map(|i| (i.role, i.name.clone())).collect();
        for (role, name) in
            [("heading", "Rivers"), ("link", "short ones"), ("checkbox", "Rain"), ("textbox", "Name"), ("columnheader", "City"), ("cell", "Ulm")]
        {
            assert!(kinds.contains(&(role, name.to_owned())), "{role} {name} in {kinds:?}");
        }
        let text = format!("{:?}", told.borrow());
        assert!(!text.contains("unseen") && !text.contains("hunter2") && text.contains("•••••••"), "{text}");
        let id = |name: &str| all(&told.borrow()).iter().find(|i| i.name == name).and_then(|i| i.id).unwrap();
        for (name, said) in [("Go", "go"), ("Inner", "inner"), ("Far", "far-true")] {
            page.press_told(id(name));
            assert_eq!(bench.next("localhost/pressed"), format!("localhost/pressed?{said}"));
        }
        bench.until("the scroll is told", || {
            has("Far");
            all(&told.borrow()).iter().any(|i| i.name == "Far" && (0. ..600.).contains(&i.place[1]) && i.place[3] < 40.)
        });
        page.set_zoom(1.5);
        page.press_told(id("Go"));
        assert_eq!(bench.next("localhost/pressed"), "localhost/pressed?go", "zoomed in");
    }

    fn a_pop_up_is_refused_with_a_notice_unless_a_click_asked_for_it(bench: &Bench) {
        let open = |path: &str| {
            let told = Rc::new(RefCell::new(Vec::new()));
            let into = told.clone();
            let page = bench.open_heard(&bench.seat(), &bench.url(path), move |e| match e {
                OsrEvent::Engine(Event::PopupBlocked(Some(url))) => into.borrow_mut().push(format!("refused {}", url.path())),
                OsrEvent::Engine(Event::OpenTab { url, .. }) => into.borrow_mut().push(format!("opened {}", url.path())),
                _ => {}
            });
            (page, told)
        };
        let (_page, told) = open("/pops");
        assert_eq!(bench.next("localhost/popped"), "localhost/popped?none");
        bench.until("the refusal is told", || !told.borrow().is_empty());
        assert_eq!(*told.borrow(), ["refused /unasked"]);
        let (page, told) = open("/pops-clicked");
        bench.next("localhost/pops-ready");
        bench.wait(300);
        for up in [false, true] {
            page.mouse_button(50., 50., Button::Left, up, 1, Mods::default());
        }
        bench.until("both are answered", || told.borrow().len() > 1);
        assert_eq!(*told.borrow(), ["opened /first-pop", "refused /second-pop"]);
        assert!(!["/unasked", "/first-pop", "/second-pop"].iter().any(|p| bench.asked(p)), "the engine opened none itself");
    }

    fn a_page_gets_what_is_dragged_over_it(bench: &Bench) {
        let heard = Rc::<RefCell<Vec<OsrEvent>>>::default();
        let into = heard.clone();
        let page = bench.open_heard(&bench.seat(), &bench.url("/drag"), move |e| into.borrow_mut().push(e));
        // Chromium drops a click on a page it has yet to paint.
        bench.until("the box is painted", || page.take_frame().is_some_and(|f| f.rgba[(50 * f.width as usize + 50) * 4..][..3] == [0, 128, 128]));
        let settle = || {
            for _ in 0..50 {
                osr::pump();
                std::thread::sleep(Duration::from_millis(4));
            }
        };
        let carries = |on: bool| heard.borrow().iter().any(|e| matches!(e, OsrEvent::Carries(c) if c.is_some() == on));
        let drag_to = |x: f32, y: f32| {
            heard.borrow_mut().clear();
            page.mouse_move(50., 50., Mods::default(), false);
            page.mouse_button(50., 50., Button::Left, false, 1, Mods::default());
            settle();
            for step in 1..=5 {
                page.mouse_move(50., 50. + 4. * step as f32, Mods::default(), false);
            }
            bench.until("the drag starts", || carries(true));
            page.mouse_move(x, y, Mods::default(), false);
            settle();
        };
        drag_to(50., 250.);
        page.mouse_button(50., 250., Button::Left, true, 1, Mods::default());
        assert_eq!(bench.next("localhost/dropped"), "localhost/dropped?carried");
        assert!(bench.next("localhost/ended") != "localhost/ended?none");
        assert!(carries(false));
        for (x, y, how) in [(400., 400., "where nothing takes it"), (-20., 250., "outside of the page")] {
            drag_to(x, y);
            page.mouse_button(x, y, Button::Left, true, 1, Mods::default());
            assert_eq!(bench.next("localhost/ended"), "localhost/ended?none", "{how}");
        }
        drag_to(50., 250.);
        page.key(&Key::Escape, Mods::default(), false);
        page.mouse_button(50., 250., Button::Left, true, 1, Mods::default());
        assert_eq!(bench.next("localhost/ended"), "localhost/ended?none", "Escape");
        assert!(!bench.seen.lock().unwrap().iter().any(|s| s.contains("/dropped")));

        let folder = tempfile::tempdir().unwrap();
        let files = ["one.txt", "two ü.txt"].map(|name| folder.path().join(name));
        for file in &files {
            std::fs::write(file, "inside").unwrap();
        }
        let utf8 = ["LC_ALL", "LC_CTYPE", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).is_some_and(|v| v.contains("UTF-8"));
        let (taken, names) = if utf8 { (&files[..], "one.txt-inside,two%20%C3%BC.txt-inside") } else { (&files[..1], "one.txt-inside") };
        page.drop_files(taken, 50., 250., Mods::default());
        assert_eq!(bench.next("localhost/dropped"), format!("localhost/dropped?,{names}"));
        assert!(!heard.borrow().iter().any(|e| matches!(e, OsrEvent::FilesLeft(_))));
        page.drop_files(&files, 400., 400., Mods::default());
        bench.until("the files come back", || heard.borrow().iter().any(|e| matches!(e, OsrEvent::FilesLeft(left) if *left == files)));
        settle();
        assert_eq!(heard.borrow().iter().filter(|e| matches!(e, OsrEvent::FilesLeft(_))).count(), 1);
        assert!(!heard.borrow().iter().any(|e| matches!(e, OsrEvent::Engine(Event::Blocked { .. } | Event::OpenTab { .. } | Event::PopupBlocked(_)))));
    }

    pub fn run() {
        let root = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, seen) = (listener.local_addr().unwrap().port(), Arc::<Mutex<Vec<String>>>::default());
        serve(TcpListener::bind(("::1", port)).unwrap(), port, seen.clone());
        serve(listener, port, seen.clone());
        engine::chromium::close_in(3_600_000, i64::MAX);
        osr::start(root.path(), Mode::Offscreen, false, Arc::new(|| {})).expect("Chromium");
        let bench = Bench { port, seen };
        storage_goes_to_the_first_page_of_its_origin(&bench);
        println!("storage_goes_to_the_first_page_of_its_origin: ok");
        listed_elements_are_hidden_from_the_first_script_on(&bench);
        println!("listed_elements_are_hidden_from_the_first_script_on: ok");
        a_page_whose_process_ends_early_loads_or_says_so(&bench);
        println!("a_page_whose_process_ends_early_loads_or_says_so: ok");
        a_page_that_goes_answers_once(&bench);
        println!("a_page_that_goes_answers_once: ok");
        a_page_keeps_a_key_press_or_leaves_it(&bench);
        println!("a_page_keeps_a_key_press_or_leaves_it: ok");
        an_extensions_page_keeps_to_its_origin(&bench);
        println!("an_extensions_page_keeps_to_its_origin: ok");
        workers_run_while_an_extension_does(&bench);
        println!("workers_run_while_an_extension_does: ok");
        an_extensions_page_reads_its_files_and_no_server_of_this_network(&bench);
        println!("an_extensions_page_reads_its_files_and_no_server_of_this_network: ok");
        a_screen_reader_is_told_the_page_and_presses_in_it(&bench);
        println!("a_screen_reader_is_told_the_page_and_presses_in_it: ok");
        a_pop_up_is_refused_with_a_notice_unless_a_click_asked_for_it(&bench);
        println!("a_pop_up_is_refused_with_a_notice_unless_a_click_asked_for_it: ok");
        a_page_gets_what_is_dragged_over_it(&bench);
        println!("a_page_gets_what_is_dragged_over_it: ok");
        osr::shutdown();
    }
}

#[cfg(target_os = "linux")]
fn main() {
    if let Some(code) = engine::osr::subprocess() {
        std::process::exit(code);
    }
    if std::env::args().any(|a| a == "--ignored") {
        pages::run();
    } else {
        println!("skipped: starts Chromium; run with -- --ignored");
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

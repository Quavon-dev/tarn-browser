// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::future::Future;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::pin::Pin;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use super::*;
use nsh_base::alert_dialog;

const PAGE: &str = "<title>waiting</title><script>setTimeout(() => { document.title = confirm('Sure?') ? 'yes' : 'no' }, 300)</script>";

const XTEST: &str = "
import ctypes, sys, time
x = ctypes.CDLL('libX11.so.6')
xtest = ctypes.CDLL('libXtst.so.6')
x.XOpenDisplay.restype = ctypes.c_void_p
x.XStringToKeysym.restype = x.XDefaultRootWindow.restype = ctypes.c_ulong
x.XKeysymToKeycode.restype = ctypes.c_ubyte
display = ctypes.c_void_p(x.XOpenDisplay(None))
if sys.argv[1] == 'focus':
    xtest.XTestFakeMotionEvent(display, -1, 700, 500, 0)
    x.XSync(display, 0)
    root, child = ctypes.c_ulong(x.XDefaultRootWindow(display)), ctypes.c_ulong()
    other, number = ctypes.c_ulong(), ctypes.c_int()
    for _ in range(100):
        x.XQueryPointer(display, root, ctypes.byref(other), ctypes.byref(child), *[ctypes.byref(number)] * 5)
        if child.value:
            break
        time.sleep(0.1)
    x.XSetInputFocus(display, child, 2, 0)
else:
    codes = [x.XKeysymToKeycode(display, ctypes.c_ulong(x.XStringToKeysym(name.encode()))) for name in sys.argv[1].split('+')]
    for code, down in [(c, 1) for c in codes] + [(c, 0) for c in reversed(codes)]:
        xtest.XTestFakeKeyEvent(display, code, down, 0)
x.XSync(display, 0)
";

const FOCUSED_NAME: &str = "
import ctypes
a = ctypes.CDLL('libatspi.so.0')
a.atspi_get_desktop.restype = a.atspi_accessible_get_child_at_index.restype = a.atspi_accessible_get_state_set.restype = ctypes.c_void_p
a.atspi_accessible_get_name.restype = ctypes.c_char_p
a.atspi_accessible_get_child_count.argtypes = a.atspi_accessible_get_name.argtypes = [ctypes.c_void_p] * 2
a.atspi_accessible_get_state_set.argtypes = [ctypes.c_void_p]
a.atspi_accessible_get_child_at_index.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p]
a.atspi_state_set_contains.argtypes = [ctypes.c_void_p, ctypes.c_int]
def walk(node):
    for i in range(a.atspi_accessible_get_child_count(node, None)):
        child = a.atspi_accessible_get_child_at_index(node, i, None)
        if child:
            walk(child)
    if a.atspi_state_set_contains(a.atspi_accessible_get_state_set(node), 12):
        print((a.atspi_accessible_get_name(node, None) or b'').decode())
        raise SystemExit
a.atspi_set_timeout(500, 500)
walk(a.atspi_get_desktop(0))
";

thread_local! {
    pub(super) static CARD: std::cell::Cell<Option<ElementRef>> = const { std::cell::Cell::new(None) };
}

type Scenario = fn(Ui) -> Pin<Box<dyn Future<Output = ()>>>;

static SCENARIO: OnceLock<Scenario> = OnceLock::new();
static PASSED: Mutex<bool> = Mutex::new(false);

fn run(scenario: Scenario) {
    SCENARIO.set(scenario).expect("one scenario a process");
    let (done, result) = std::sync::mpsc::channel();
    // It never exits: WebKitGTK's run loop cleanup at thread exit can deadlock on a closing page.
    std::thread::spawn(move || {
        let ended = std::panic::catch_unwind(|| {
            nsh_platform_linux::run_app(nsh_platform_linux::AppSource::Rust(nsh_platform_linux::Root::of::<App>()), crate::app_options());
        });
        done.send(ended.is_ok()).unwrap();
        loop {
            std::thread::park();
        }
    });
    assert!(result.recv().unwrap() && *PASSED.lock().unwrap(), "the scenario finished");
}

pub(super) fn start() {
    let Some(&scenario) = SCENARIO.get() else { return };
    tarn_nsh_shared::controls::set_density(tarn_nsh_shared::controls::Density::Desktop);
    browser_core::onboarding::finish(&core().disk).expect("setup finished");
    drop(spawn(async move {
        until("a window", || WINDOWS.with_borrow(|w| !w.is_empty())).await;
        pause(1500).await;
        let ui = WINDOWS.with_borrow(|w| w[0]);
        xtest("focus").await;
        pause(2000).await;
        scenario(ui).await;
        *PASSED.lock().unwrap() = true;
        quit();
    }));
}

async fn pause(ms: u64) {
    blocking(move || std::thread::sleep(Duration::from_millis(ms))).await.unwrap();
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..200 {
        if done() {
            return;
        }
        pause(50).await;
    }
    fail(&format!("timed out waiting for {what}"));
}

fn fail(why: &str) -> ! {
    eprintln!("FAILED: {why}");
    std::process::exit(1)
}

fn check(ok: bool, what: &str) {
    if !ok {
        fail(what);
    }
}

async fn xtest(what: &'static str) {
    let status = blocking(move || Command::new("python3").args(["-c", XTEST, what]).status()).await.unwrap();
    check(status.is_ok_and(|s| s.success()), "the X server took the input");
}

async fn press(key: &'static str) {
    pause(1500).await;
    xtest(key).await;
    pause(400).await;
}

async fn focused() -> String {
    let out = blocking(|| Command::new("python3").args(["-c", FOCUSED_NAME]).output()).await.unwrap().expect("python3 ran");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

async fn tab_to(key: &'static str, name: &str) {
    let mut seen = Vec::new();
    for _ in 0..40 {
        press(key).await;
        seen.push(focused().await);
        if seen.last().is_some_and(|at| at == name) {
            return;
        }
    }
    fail(&format!("{key} never reached {name}: {seen:?}"));
}

async fn shift_tab(times: usize) {
    for _ in 0..times {
        press("Shift_L+Tab").await;
    }
}

fn row(ui: Ui) -> ElementRef {
    let other = read(ui, |b| b.deck_order().into_iter().find(|k| Some(*k) != b.model.active)).flatten().expect("a background tab");
    let id = ui.snap.with_untracked(|s| s.rows.iter().find(|r| r.kind == RowKind::Tab(other)).map(|r| r.id())).expect("its row");
    ROW_REFS.with_borrow(|refs| refs.get(&(ui.window, id)).map(|(_, r)| *r)).expect("a sidebar row")
}

async fn focus_row(ui: Ui) {
    row(ui).focus();
    pause(400).await;
}

fn deck_scenario(ui: Ui) -> Pin<Box<dyn Future<Output = ()>>> {
    Box::pin(async move {
        for _ in 0..2 {
            act(ui, |b| {
                b.new_tab("about:blank");
            });
            pause(500).await;
        }
        for key in ["Return", "space"] {
            let first = read(ui, |b| b.deck_order()).unwrap()[0];
            act(ui, |b| b.activate(first));
            let order = read(ui, |b| b.deck_order()).unwrap();
            act(ui, Browser::toggle_deck);
            pause(600).await;
            press("Right").await;
            until("Right on the second card", || read(ui, |b| b.deck.map(|d| d.selected)) == Some(Some(1))).await;
            press("Tab").await;
            press(key).await;
            until(&format!("{key} to open the selected tab"), || {
                read(ui, |b| (b.deck.is_none(), b.model.active, b.deck_order().len())) == Some((true, Some(order[1]), 3))
            })
            .await;
        }
    })
}

fn confirmation_scenario(ui: Ui) -> Pin<Box<dyn Future<Output = ()>>> {
    Box::pin(async move {
        let answers = Arc::new(Mutex::new(Vec::new()));
        let ask = |secure: bool| {
            let answers = answers.clone();
            let options = alert_dialog().title("Delete it?").cancel("cancel", "Keep It").action("confirm", "Delete It").close_on_escape(true);
            tarn_nsh_shared::confirm::ask_in(Some(ui.confirmations), options, secure, move |id| answers.lock().unwrap().push(id.map(|id| id.to_string())));
        };
        let given = || answers.lock().unwrap().clone();
        act(ui, |b| {
            b.new_tab("about:blank");
        });
        pause(900).await;
        let shown = read(ui, |b| b.model.active);
        let confirm = Some("confirm".to_owned());
        let cancel = Some("cancel".to_owned());

        focus_row(ui).await;
        ask(false);
        pause(900).await;
        press("Return").await;
        until("Return to answer the main button", || given() == [confirm.clone()]).await;
        pause(900).await;
        check(given().len() == 1, "no second confirmation was queued");
        check(read(ui, |b| b.model.active) == shown, "the focused row behind was not pressed");

        focus_row(ui).await;
        ask(false);
        pause(900).await;
        row(ui).blur();
        pause(400).await;
        shift_tab(2).await;
        press("Return").await;
        until("Return on a focused Cancel to cancel", || given() == [confirm.clone(), cancel.clone()]).await;

        focus_row(ui).await;
        ask(true);
        pause(900).await;
        press("Return").await;
        check(given().len() == 2, &format!("Return never answers a secure confirmation from outside it: {:?}", given()));
        press("Escape").await;
    })
}

fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}", PAGE.len());
        }
    });
    url
}

fn page_dialog_scenario(ui: Ui) -> Pin<Box<dyn Future<Output = ()>>> {
    Box::pin(async move {
        let url = serve();
        let asked = move || ui.snap.with_untracked(|s| s.prompt.is_some());
        let title = move || read(ui, |b| b.active_page().map(|p| p.title.clone())).flatten().unwrap_or_default();
        let load = || {
            act(ui, |b| {
                b.new_tab(&url);
            })
        };

        load();
        until("the page's question", asked).await;
        let shown = read(ui, |b| b.model.active);
        focus_row(ui).await;
        press("Return").await;
        until("yes", move || title() == "yes").await;
        check(read(ui, |b| b.model.active) == shown, "the focused row behind was not pressed");

        for round in ["focused", "after the downloads panel came and went", "reached from the address field"] {
            load();
            until(round, asked).await;
            pause(900).await;
            if round == "reached from the address field" {
                press("Control_L+l").await;
                tab_to("Shift_L+Tab", "Cancel").await;
            } else {
                CARD.get().expect("the question's card").focus_past(None, false);
                pause(400).await;
                tab_to("Tab", "Cancel").await;
            }
            if round == "after the downloads panel came and went" {
                press("Control_L+j").await;
                until("the downloads panel", || ui.panel.get_untracked() == Panel::Downloads).await;
                press("Control_L+j").await;
                until("no panel", || ui.panel.get_untracked() == Panel::None).await;
            }
            pause(900).await;
            check(focused().await == "Cancel", &format!("Cancel {round} has the focus"));
            press("Return").await;
            until(&format!("Cancel {round} to answer no"), move || title() == "no").await;
        }

        load();
        until("the last question", asked).await;
        focus_page(ui);
        press("Return").await;
        check(asked(), "a key pressed for the page answers nothing");
    })
}

fn confirmation_over_a_page_dialog_scenario(ui: Ui) -> Pin<Box<dyn Future<Output = ()>>> {
    Box::pin(async move {
        let url = serve();
        let asked = move || ui.snap.with_untracked(|s| s.prompt.is_some());
        let title = move || read(ui, |b| b.active_page().map(|p| p.title.clone())).flatten().unwrap_or_default();
        let answers = Arc::new(Mutex::new(0));
        act(ui, |b| {
            b.new_tab(&url);
        });
        until("the page's question", asked).await;

        for (round, secure, key) in [(1, false, "Return"), (2, true, "Return"), (3, false, "Escape"), (4, true, "Escape")] {
            let closed = answers.clone();
            let options = alert_dialog().title("Delete it?").cancel("cancel", "Keep It").action("confirm", "Delete It").close_on_escape(true);
            tarn_nsh_shared::confirm::ask_in(Some(ui.confirmations), options, secure, move |_| *closed.lock().unwrap() += 1);
            pause(900).await;
            tab_to("Shift_L+Tab", "Keep It").await;
            press(key).await;
            until(&format!("{key} to close confirmation {round}"), || *answers.lock().unwrap() == round).await;
            pause(900).await;
            check(asked(), &format!("{key} on confirmation {round} left the page's question"));
        }

        press("Return").await;
        until("Return to answer the page's question again", move || title() == "yes").await;
    })
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_confirmation_keeps_return_and_escape_from_the_pages_dialog() {
    run(confirmation_over_a_page_dialog_scenario);
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn return_and_space_open_the_decks_selected_tab() {
    run(deck_scenario);
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn return_answers_a_confirmation_and_cancels_on_a_focused_cancel() {
    run(confirmation_scenario);
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn return_answers_a_pages_dialog_but_not_from_the_page() {
    run(page_dialog_scenario);
}

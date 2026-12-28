// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use nsh_core::geometry::{Points, Size};
use nsh_core::{EventKind, EventPayload, MountItem, NodeId};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{Headless, Screen};
use serde_json::json;

const WAIT: std::time::Duration = std::time::Duration::from_secs(5);

fn open(app: &mut Headless, url: &str) {
    app.press_key("mod+t").unwrap();
    app.wait_for("id:palette-field").unwrap();
    app.type_text("id:palette-field", url).unwrap();
    app.submit("id:palette-field").unwrap();
    app.wait_for_gone("id:palette-field", WAIT).unwrap();
    app.wait_for(&format!("label:{url}")).unwrap();
}

fn hidden(screen: &Screen, view: NodeId) -> bool {
    screen.layout_nodes().iter().find(|n| n.id == view).is_none_or(|n| n.hidden || n.bounds.size.width == Points(0.))
}

#[test]
fn a_pane_whose_load_failed_hides_its_page_whichever_pane_is_in_front() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: this binary has one test, and it sets the variable before the engine starts.
    unsafe { std::env::set_var("TARN_DATA_DIR", dir.path()) };
    let mut config = EngineConfig::new(Root::of::<tarn_mobile::App>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    let views: Arc<Mutex<BTreeMap<String, NodeId>>> = Arc::default();
    let seen = views.clone();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let MountItem::ComponentProps { id, props } = item
                && let Some(url) = props.iter().find(|(name, _)| &**name == "load").and_then(|(_, load)| load.as_ref()?["url"].as_str())
            {
                seen.lock().unwrap().insert(url.to_owned(), *id);
            }
        }
    });
    app.wait_for("label:Get Started").unwrap();
    if app.screen().matches("label:Skip Intro").unwrap() {
        app.press("label:Skip Intro").unwrap();
    }
    app.press("label:Get Started").unwrap();
    app.wait_for("label:Skip").unwrap();
    app.press("label:Skip").unwrap();
    app.set_viewport(Size::new(Points(1376.), Points(1032.))).unwrap();
    app.wait_for("label:Menu").unwrap();
    app.press("label:Menu").unwrap();
    app.press("label:More").unwrap();
    app.wait_for("label:Settings").unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Appearance").unwrap();
    app.wait_for("label:Mac").unwrap();
    app.press("label:Mac").unwrap();
    app.wait_for("label:Close Settings").unwrap();
    app.press("label:Close Settings").unwrap();
    app.wait_for_gone("label:Close Settings", WAIT).unwrap();
    open(&mut app, "example.com");
    open(&mut app, "example.org");
    app.long_press("label:example.com").unwrap();
    app.press("label:Open in Split View").unwrap();
    app.wait_for("id:pane >> nth=1").unwrap();

    let view = |url: &str| views.lock().unwrap()[url];
    let pages = [view("https://example.com/"), view("https://example.org/")];
    assert!(pages.iter().all(|page| !hidden(app.screen(), *page)), "both panes show their page");
    for (at, url) in ["https://example.com/", "https://example.org/"].into_iter().enumerate() {
        let data = json!({ "url": url, "message": "The site cannot be reached", "errorPage": true });
        app.engine().control().dispatch_event(pages[at], EventKind::NativeEvent, EventPayload::Native { name: "failed".into(), data });
        app.wait_until("the page behind the failed address hides", WAIT, |screen| hidden(screen, pages[at])).unwrap();
        assert_eq!(hidden(app.screen(), pages[1 - at]), at == 1, "the other pane keeps its page");
    }
}

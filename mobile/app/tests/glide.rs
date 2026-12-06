// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use browser_core::onboarding::glide::DURATION;
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

const LEFT: Duration = Duration::from_secs(4);

#[component]
fn Intro() -> impl IntoElement {
    let playing = signal(None::<Instant>);
    view()
        .size_full()
        .child(tarn_nsh_shared::controls::pressable("Play", move || playing.set(Some(Instant::now() + LEFT - DURATION))).child(text("Play")))
        .child(dynamic(move || playing.get().map(|start| tarn_nsh_shared::glide::glide(start, "Skip", move || playing.set(None)).test_id("glide"))))
}

#[test]
fn the_glide_ends_once_when_its_last_tick_comes_late() {
    let panics = std::sync::Arc::new(AtomicUsize::new(0));
    let (count, report) = (panics.clone(), std::panic::take_hook());
    std::panic::set_hook(Box::new(move |info| {
        count.fetch_add(1, Ordering::SeqCst);
        report(info);
    }));
    let mut config = EngineConfig::new(Root::of::<Intro>());
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("label:Play").unwrap();
    let pressed = Instant::now();
    app.press("label:Play").unwrap();
    std::thread::sleep((pressed + LEFT + Duration::from_millis(100)).saturating_duration_since(Instant::now()));
    app.fast_forward(Duration::from_millis(200)).unwrap();
    app.wait_for_gone("id:glide", Duration::from_secs(1)).unwrap();
    assert_eq!(panics.load(Ordering::SeqCst), 0, "the glide's ticker writes nothing once its view is gone");
}

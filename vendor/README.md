# Vendored crates

## gpui 0.2.2

`vendor/gpui` is [gpui 0.2.2](https://crates.io/crates/gpui/0.2.2) from crates.io (Zed Industries,
Apache-2.0, `vendor/gpui/LICENSE-APACHE`), used through `[patch.crates-io]` in the root
`Cargo.toml`. The examples, tests and the `[[example]]` and `[[test]]` entries are left out; every
other file is as published, apart from the changes below.

Upstream, a macOS window's display link wakes the app on every display refresh while the window is
visible, even when nothing changes: about 60 wakeups a second and measurable CPU at idle. The patch:

- suspends the display link after four requests in a row drew nothing (`IDLE_STEPS_BEFORE_PAUSE`
  in `src/platform/mac/window.rs`), with its own `stop`, and resumes it with `start`: the link is
  never dropped and rebuilt for a pause, since dropping one leaks it on purpose;
- resumes it through `PlatformWindow::frame_waker` (`src/platform.rs`), which the window's
  invalidator calls when a view is invalidated, the window is marked dirty or a next-frame callback
  is added (`src/window.rs`); each such call holds the link for another four requests;
- draws a frame wanted 16 ms or more after the last drawn one (`IMMEDIATE_FRAME_AFTER`), as after
  a key press in an idle window, on the next main-queue turn instead of at the next display
  refresh; frames wanted sooner, as while loading or animating, still come once per refresh.

Other platforms keep upstream behaviour: `frame_waker` returns `None` there.

Upstream also presents the current scene on every refresh for a second after any input, to keep the
display from lowering its refresh rate: a single key press, such as a tab switch, cost about 350 ms
of GPU time. `src/window.rs` now does that only after high-rate input, 60 window-changing events a
second over 100 ms such as scrolling or dragging, with `InputRateTracker` taken from Zed's later
GPUI (Apache-2.0); this applies on every platform. A frame the window could not draw, as while a
modal run loop holds the app, keeps the paused frame loop stepping until it can.

When a window becomes key, upstream draws a frame at once, before the window is ordered front, to
keep native window tabs from flickering. Tarn has no native window tabs (it sets no tabbing
identifier, so GPUI turns automatic window tabbing off), and that early frame could wait up to a
second for a drawable, holding the main thread and with it Chromium's work, as when a link from
another app brings the window forward. `window_did_change_key_status` in
`src/platform/mac/window.rs` now draws it only for a window in a native tab group.

Renovate leaves gpui alone (`renovate.json`): a new pin would no longer match the patched version,
and Cargo would fall back to the published crate with only a warning.

To update gpui, copy the new release's files over `vendor/gpui` without examples and tests, apply
the changes again (`diff -ru` against the published crate shows them), and compare idle wakeups
(Activity Monitor's Idle Wake Ups for Tarn with one tab at rest) and the tab-switch time
(`TARN_FRAME_TRACE=1`) before and after. A release that already pauses its frame loop while idle
and presents only after high-rate input replaces the vendored copy.

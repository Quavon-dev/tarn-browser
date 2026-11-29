# Vendored crates

## gpui 0.2.2

`vendor/gpui` is [gpui 0.2.2](https://crates.io/crates/gpui/0.2.2) from crates.io (Zed Industries,
Apache-2.0, `vendor/gpui/LICENSE-APACHE`), used through `[patch.crates-io]` in the root
`Cargo.toml`. The examples, tests and the `[[example]]` and `[[test]]` entries are left out; every
other file is as published, apart from the change below.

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

To update gpui, copy the new release's files over `vendor/gpui` without examples and tests, apply
the change again (`diff -ru` against the published crate shows it), and check idle wakeups and the
tab-switch time with `scripts/bench.sh` before and after.

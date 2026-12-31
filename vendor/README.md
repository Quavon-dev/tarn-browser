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

Upstream has no place for a native view beneath its own drawing. `src/platform/mac/window.rs` keeps a
page layer under the Metal view, `Window::show_page_layer` (`src/window.rs`) names the area it shows
in, and clicks there reach the native view wherever no glass covers it. Tarn's web views lie in it, so
a page scrolls beneath the floating glass. `Window::paint_beneath` draws into that layer, below the
native views, with a second Metal layer that shares the window's renderer: the start page's backdrop
lies there, so the glass shows it. `src/platform.rs` also draws an SVG `Image` with its red
and blue in the right order, as upstream does for the other formats.

Upstream offers the file paths of any drag to the window's drop targets, also of a drag that started
in the app. A web page chooses what its own drag carries, so it could name a local file for Tarn to
open (`docs/threat-model.md` S6). `is_own_drag` in `src/platform/mac/window.rs` refuses those.

Renovate leaves gpui alone (`renovate.json`): a new pin would no longer match the patched version,
and Cargo would fall back to the published crate with only a warning.

To update gpui, copy the new release's files over `vendor/gpui` without examples and tests, apply
the changes again (`diff -ru` against the published crate shows them), and compare idle wakeups
(Activity Monitor's Idle Wake Ups for Tarn with one tab at rest) and the tab-switch time
(`TARN_FRAME_TRACE=1`) before and after. A release that already pauses its frame loop while idle
and presents only after high-rate input replaces the vendored copy.

## Rune

`vendor/rune` is [Rune](https://github.com/anomalyco/rune) (MIT, `vendor/rune/LICENSE`) at the commit
`vendor/rune/REVISION` names, without its instruction files for tools, apart from the changes below.

`crates/rune-window/src/unix/x11/xim/mod.rs`: Xlib marks the keys an input method hands back and drops
one filtered key for each mark. Upstream takes them from the queue without `XFilterEvent`, so the mark
stays and Xlib swallows the next real key: while composing on X11, letters got lost. Every event of
that connection now goes through the filter, and a key counts only when it passed.

`crates/rune/src/system_material` and `crates/rune/src/native_view/macos/mod.rs`: a host that shows only
glass lies above the native views placed under the canvas, so the glass shows the page.

`crates/rune/src/native_menu/standard_macos.rs` and `crates/rune/src/shortcuts`: a click on Undo, Copy or
another standard menu item presses the key that types its letter on the current keyboard layout. Upstream
presses the key of a US keyboard, so on a German one Undo arrived as ⌘Y.

`crates/rune/src/el/tx/press.rs`, `runtime/frame/latch.rs` and `runtime/input`: `Tx::handoff_drag_out` also
hands on a press an `El::on_drag` element holds. A web view drawn as an image starts its drags itself, and
upstream lets only an in-app drag leave the window.

`crates/rune-a11y` and `El::a11y_embedded` in `crates/rune`: on Linux an element can have an accessible object
of another program as its first child, and that program is told so (AT-SPI `Socket.Embedded`). WebKitGTK's
web process publishes its page on the accessibility bus itself; without this a screen reader finds the
page's place in Tarn's window empty.

`crates/rune-justify` is left out, as its files name no source for the code they port. `rune-text` did its
total-fit line breaks with it; `El::justify_total_fit` now does what `El::justify` does.

The packed WebAssembly and fonts of `rune-kit-core`'s `math` feature (`assets/math/*.deflate`) are left out:
Tarn does not use the feature, and it does not build here. So are Rune's own lockfiles, except the shader
tool's: Tarn builds Rune with `desktop/Cargo.lock`, and theirs name old crates no build here uses. A test in
`runtime/selection/link_rect_tests.rs` writes its invisible character as an escape.

To update Rune, copy the new commit's files over `vendor/rune`, write that commit into `REVISION` and
apply the changes again unless the new commit has them. No automated test covers the X11 one: on Linux
under X11 with an input method on, type ten letters in quick succession into the address field and
into a field of a page; all ten arrive.

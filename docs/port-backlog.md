# Port backlog

Features some clients have and the others still need (`AGENTS.md`, "Partial ports").
Newest entry first. Delete an entry once every client is ticked.

## Template

```markdown
### <Feature name> (<YYYY-MM-DD>, <commit>)

What it does: <one or two sentences, from the user's point of view>.
Shared API: <crate::module::fn / type the clients call>.
Reference: <files of the clients that have it, e.g. crates/app/...>.

- [ ] macOS — <only if it started on another client>
- [ ] Windows — <what is missing, e.g. CEF hook for X>
- [ ] Linux — <linux/src/... to change>
- [ ] iOS — <mobile/app/... or mobile/ios/...>
- [ ] Android — <mobile/app/... or mobile/android/...>
```

## Open

### Every site in Protection › Sites on iOS and Android (2026-12-06)

What it does: Protection › Sites lists every site the profile set something for (its own Shield
level, blocking paused, zoom, muted, hidden elements, answers, trusted certificates and the space
rules), each removable, and the profile tab's Sites list names each of them once.
Shared API: `browser_core::settings_layout::{site_rows, SiteSection}`, through
`tarn_nsh_shared::panes::sites`.
Reference: `crates/app/src/settings/privacy.rs`, `crates/app/src/settings/profile_card.rs` (`sites`),
`linux/src/ui/settings.rs` (`sites`, `rules`).

- [ ] iOS — Protection › Sites and the profile tab's Sites list in `mobile/app/src/ui/panels.rs`
  have answers and trusted certificates only; the site Shield levels (`shell.rs`, `site_level`) and
  the space rules (`features.rs`) still need their lists
- [ ] Android — as iOS

### Glass group cards, find bar, start card and top-strip tab (2026-12-05)

What it does: with the Glass style on, the group cards, the find bar, the start page's search card
and the selected tab in the top strip are Liquid Glass, as on macOS.
Shared API: `tarn_nsh_shared::glass::{behind, backdrop, Liquid}`.
Reference: `crates/app/src/sidebar.rs` (group card, `ui::glass::tinted`), `crates/app/src/content.rs`
(`find_bar`, the start card), `crates/app/src/tab_strip.rs` (`tab_track`); the Linux top strip and
sidebar list through `tarn_nsh_shared::motion::Track`.

- [x] macOS
- [x] Windows
- [ ] Linux — group cards in `linux/src/ui/groups.rs`, the find bar and the start card in
  `linux/src/ui.rs`
- [ ] iOS — the Mac layout's selected top-strip chip in `mobile/app/src/ui/mac/sidebar.rs`, the find
  bar and the start card
- [ ] Android — as iOS

### Arrow keys in first-run setup (2026-12-05)

What it does: in first-run setup the arrow keys move between the looks, the tab placements and the
Shield levels and pick the one they land on, and Tab stays inside setup instead of reaching the
browser behind it.
Shared API: `browser_core::focus::arrow_choice`, and `browser_core::onboarding::tour::arrow_key`
for Left and Right on the looks.
Reference: `crates/app/src/onboarding.rs` (`arrow_keys`, `setup_tab`), `crates/app/src/onboarding/tour.rs`.

- [ ] Linux — the looks have it (`tour_arrow` in `linux/src/ui/onboarding.rs`); the tab placements
  and Shield levels still need it; check that Tab cannot leave the tour

### Text on Liquid Glass over the page with Chromium (2026-12-05)

What it does: on macOS 26, the text and icons of cards on Liquid Glass over the page (toasts, the
command bar, the tab hover card, tooltips, and the downloads, share, QR code and site pop-ups) turn
dark while the glass under them turns light over a bright page, and light over a dark one; their
warning and status colours stay readable on it.
Shared API: `browser_core::theme::glass_ink`, through `ui::glass::{set_page, page_under,
over_page}`.
Reference: `crates/engine/src/webview.rs` (`page_colour`), `crates/engine/src/delegates.rs`
(`PageColourChanged`), `crates/app/src/lib.rs` (`render_root`).

- [ ] macOS with the Chromium engine: `engine::WebView::page_colour` and `Event::PageColourChanged`,
  the page's background colour without a script on the page; until then the cards keep the theme's text

### Gliding highlights on iPad and phone tabs (2026-12-04)

What it does: the selected tab's highlight glides to the newly selected tab, its leading edge
first, and a hover highlight follows the pointer from tab to tab, as in the desktop sidebars.
Reduce Motion moves them at once.
Shared API: `browser_core::motion::{Span, Glide}`, through `tarn_nsh_shared::motion::Track`
(`Track::row`, `Track::around`).
Reference: `crates/app/src/sidebar.rs`, `crates/app/src/tab_strip.rs`, `linux/src/ui.rs`
(`sidebar_rows`, `tab_strip`).

- [ ] iOS — the iPad sidebar's tab rows and the phone tab switcher in `mobile/app/src/ui`
- [ ] Android — as iOS

### Progress on the other Check for Updates buttons (2026-12-04)

What it does: Check for Updates under Extensions and Check Now for Tarn's own updates turn into a
spinner while they check and into a check mark once the check worked, like Sync Now.
Shared API: `browser_core::motion::Progress`, through `ui::controls::progress_button`.
Reference: `crates/app/src/settings/appearance.rs` (`Check`, `checked_well`).

- [ ] macOS — Extensions needs a busy and result state for one check across the catalog fetch and
  the queued updates (`crates/app/src/extensions.rs`, `check_extension_updates`); Check Now needs
  Sparkle to report when a check it was asked for ends, which `platform::updater::Report` lacks on
  macOS
- [ ] Windows — Extensions as macOS; Check Now can follow `Report::{UpToDate, CheckFailed,
  UpdateReady}`

### Stacked notifications (2026-12-04)

What it does: when several notifications are waiting, they stack with the newest in front and the
older ones peeking above it, smaller and dimmer; pointing at the stack spreads it and holds every
notification until the pointer leaves. Reduce Motion shows the stack without moving it.
Shared API: `browser_core::motion::{stacked, STACK_SHOWN}`; the queue of held notifications still
lives in the macOS shell and moves into `browser-core` with the first NSH port.
Reference: `crates/app/src/toast.rs`.

- [ ] Linux — `linux/src` holds a single toast; needs the shared queue and the stack drawing
- [ ] iOS — `mobile/app/src/ui`, the same queue and stack
- [ ] Android — as iOS

### Page swipe follows the Touchpad gestures switch (2026-12-05)

What it does: turning off Settings › Browsing › Tabs › Touchpad gestures also stops the two-finger
swipe over the page from going back and forward, not only the swipe between spaces.
Shared API: `browser_core::prefs::GESTURES`.
Reference: `crates/app/src/browser/context.rs` (`view.set_gestures`), `crates/engine/src/webview.rs`
(`set_gestures`).

- [x] macOS
- [x] Windows
- [ ] Linux — `linux/src/webview/mod.rs` turns `enable-back-forward-navigation-gestures` on whenever
  the view is mapped; pass the switch to the component and keep it off while the switch is off
- [x] iOS — touch clients have no Touchpad gestures switch; the edge swipe is how they go back
- [x] Android — as iOS

### Page translation (2026-12-05)

What it does: on a page whose declared language is none of the user's, a notice offers to translate
it on the device, never under Lockdown; nothing about the page leaves the device.
Shared API: `engine::translation::{offer, language, Step, MAX_NODES, MAX_CHARS, BATCH}`.
Reference: `crates/app/src/translate.rs`, `crates/engine/src/translation.rs` and
`translation.swift` (Apple's Translation framework, installed language packs only).

- [x] macOS
- [x] Windows — a documented gap, `docs/windows-plan.md`
- [x] Linux — a documented gap, `docs/nsh-plan.md`
- [ ] iOS — Apple's Translation framework with installed language packs only, as on macOS; the
  notice and the `Step` scripts in `mobile/app`
- [ ] Android — `android.view.translation.TranslationManager` on-device translators (API 31 and
  later, where the device has a translation service) in `mobile/android`; no model download, which
  would be a new connection; the shared notice as iOS

### Page snapshots in the recent-tab switcher (2026-12-05)

What it does: Ctrl+Tab's switcher shows a small picture of each recent tab's page, not only its
site icon and title.
Shared API: `browser_core::switcher::Switcher`; the web view operation `snapshot`
(`docs/shared-core.md` §1).
Reference: `crates/app/src/switcher.rs` (`snapshot_png`).

- [x] macOS
- [x] Windows
- [ ] Linux — `tarn_nsh_shared::switcher::Card` carries no picture; ask each card's view for a
  `snapshot` as `linux/src/ui/switcher.rs` opens the strip and show it on the card
- [ ] iOS — the same `nsh-shared` strip, where `mobile/app` shows it for a hardware keyboard
- [ ] Android — as iOS

### Pause and resume Read Aloud (2026-12-05)

What it does: Read Aloud in Reader pauses and resumes where it stopped, instead of only stopping.
Shared API: none; each client's speech service.
Reference: `crates/app/src/reader.rs` (`paused`, `speech.pause`, `speech.resume`).

- [x] macOS
- [x] Windows
- [ ] Linux — `linux/src/speech.rs` runs `spd-say`, which can only be stopped; speech-dispatcher's
  own protocol (SSIP) has `PAUSE` and `RESUME`
- [ ] iOS — `AVSpeechSynthesizer.pauseSpeaking` and `continueSpeaking` behind `mobile/app/src/platform.rs`
  (`speak`, `stop_speaking`)
- [ ] Android — `TextToSpeech` has no pause: remember the last spoken offset
  (`UtteranceProgressListener.onRangeStart`) and speak again from there

### Shield card tilt (2026-12-05)

What it does: the Shield card in Settings leans towards the pointer and its near ridges rise off
its face as it turns over.
Shared API: `ui::tilt::{frame, Pose}` projects the card pixel by pixel into an RGBA frame, so any
shell that shows an image can draw it; it sits in `crates/ui`, which the NSH clients do not build.
Reference: `crates/app/src/shield_card.rs` (`frame`).

- [x] macOS
- [x] Windows
- [ ] Linux — move `tilt` into a crate the NSH clients build, then show its frames in place of the
  flat card in `linux/src/ui/settings.rs` (`shield_card`) while the pointer is over it
- [ ] iOS — the same frames in `mobile/app`, following a drag on the card
- [ ] Android — as iOS

### Saving a PDF shown in the page (2026-12-05)

What it does: a PDF opened as the page shows in the browser's viewer, and the viewer's save button
saves the document on screen into Downloads with no new request, under the per-tab download limit.
Shared API: `engine::downloads::pdf_name`.
Reference: `crates/engine/src/delegates.rs` (`save_shown_pdf`).

- [x] macOS
- [ ] Windows — not checked against Chromium's PDF viewer
- [ ] Linux — `linux/src/webview/mod.rs` (`decide_response`) shows a PDF inline when WebKitGTK says
  it can (its PDF.js viewer, a build option of the distribution's WebKitGTK) and downloads it
  otherwise; check on each packaged distribution that it shows, and that its save button reaches
  `download-started` as a main-frame download, then record it in `docs/nsh-plan.md`
- [ ] iOS — WKWebView shows the PDF; nothing saves the document it shows
- [x] Android — a documented gap, `docs/mobile-plan.md`

### Startup and frame trace (2026-12-05)

What it does: for developers, `TARN_STARTUP_TRACE=1` prints when each startup step first finished
and `TARN_FRAME_TRACE=1` how long frames, tab and space switches and palette queries took, so a
change to startup or rendering can be compared before and after (`README.md`, "Startup timing").
Shared API: `engine::startup::{mark, frame, span, frame_set, frames_traced}`.
Reference: `crates/app/src/lib.rs`, `crates/app/src/filters.rs`, `crates/app/src/browser/events.rs`.

- [x] macOS
- [x] Windows
- [ ] Linux — call `engine::startup` at the same steps in `linux/src` (`main`, store open, first
  window, rules attached, first page commit) and around the shell's switches
- [ ] iOS — the same marks in `mobile/app`, read from the Xcode console
- [ ] Android — the same marks in `mobile/app`, read from `logcat`

### Certificate exceptions on Linux (2026-12-05)

What it does: the certificate error page offers, under its details and after a second confirmation,
to continue to the site, for one host, port and certificate in one profile, as hard rule 7's
certificate exception describes (threat model S7).
Shared API: `browser_core::cert_error::{CertPage, Exception, exceptions}`,
`store::Store::cert_exceptions`.
Reference: `crates/app/src/blocking.rs`, `mobile/app/src/cert.rs`, `mobile/app/src/ui/cert.rs`.

- [x] macOS
- [x] Windows
- [ ] Linux — `NetworkSession::allow_tls_certificate_for_host` (pinned `webkit6` 0.6.1) takes the
  exact certificate and holds for one network session, and Tarn already keeps one per profile and a
  separate one for the private space, so profile scope and never in a private space are possible.
  Still missing: it names no port, so an exception would hold on every port of the host, and it
  cannot be withdrawn, so a removed exception holds until the profile's session is replaced or
  Tarn quits. Both must be answered before the way through ships (`docs/nsh-plan.md` §4)
- [x] iOS
- [x] Android

### Links that arrive before the first window (2026-12-05)

What it does: a link opened from another app while Tarn is still starting opens once its first
window shows, instead of being lost.
Shared API: `browser_core::incoming::admit_links`.
Reference: `crates/app/src/browser.rs` (`open_urls`).

- [x] macOS
- [x] Windows
- [ ] Linux — NSH 0.5's `command-line` handler (nsh-platform-linux `app.rs`) keeps only links of
  the app's own `schemes` while no window is shown and emits no `SecondInstance` for them; Tarn
  claims no schemes, since NSH would then make itself the default browser with `xdg-mime`. Needs an
  NSH change upstream (queue every argument for the first window) or Tarn's own handler
- [ ] iOS — not checked for a link that arrives during launch
- [ ] Android — as iOS

### The space swipe follows the fingers (2026-12-05)

What it does: a two-finger swipe over the sidebar moves the space list with the fingers and springs
back or on to the next space when they lift, instead of switching once a step is reached.
Shared API: `browser_core::gesture::{SLOP, SWITCH_SHARE}`.
Reference: `crates/app/src/gestures.rs` (`follow`).

- [x] macOS
- [x] Windows
- [ ] Linux — `linux/src/browser/swipe.rs` ends a gesture after 200 ms without scrolling, because
  NSH 0.5 drops GDK's scroll-stop event before `on_wheel` (`nsh-platform-linux` `input.rs` passes
  `WheelInput::Stop` only to its own scroll views); needs that event in `WheelEvent` upstream, then
  the list offset following the deltas
- [x] iOS — touch clients swipe with their own gestures layout
- [x] Android — as iOS

### Inline completion wherever the caret is (2026-12-05)

What it does: the address field completes to a visited page after any typed character, a paste
included, not only after one character typed at the end.
Shared API: `browser_core::suggest::edit`.
Reference: `crates/app/src/address.rs`.

- [x] macOS
- [x] Windows
- [ ] Linux — NSH inputs report the new text but not the caret or the kind of edit, so
  `linux/src/ui.rs` completes only when one character was added at the end; needs the caret from
  NSH (GTK's editable has it) upstream
- [ ] iOS — check what `mobile/app`'s address field completes
- [ ] Android — as iOS

### Pop-ups animate out (2026-12-05)

What it does: panels, suggestions, popovers and tooltips fade and sink away when they close, as
they rise into place when they open.
Shared API: `tarn_nsh_shared::motion::EXIT`, `browser_core::motion`.
Reference: `crates/app/src/browser.rs` (`overlay_exit`); `mobile/app/src/ui/panels.rs` animates a
sheet out with `EXIT` before it removes it.

- [x] macOS
- [x] Windows
- [ ] Linux — NSH removes a view at once, so keep each pop-up in `linux/src/ui` mounted for `EXIT`
  while it animates out, as `mobile/app/src/ui/panels.rs` does
- [ ] iOS — sheets do; check the other pop-ups in `mobile/app/src/ui`
- [ ] Android — as iOS

### A tab keeps its live page when it moves to another window (2026-12-05)

What it does: showing a tab in another window, Open in Tab of a link peek and Open in Tarn of the
mini window move the live page with its back history and state, instead of loading it again.
Shared API: none; the shell moves the native view.
Reference: `crates/app/src/tear_off.rs`, `crates/app/src/link_peek.rs` (`link_peek_to_tab`).

- [x] macOS
- [x] Windows
- [ ] Linux — an NSH native component cannot hand its `WebKitWebView` to another, so
  `linux/src/ui.rs` (`open_window`), `linux/src/browser/link_peek.rs` and the mini window load the
  page again; GTK 4 can reparent the widget, so this needs a way in NSH or `linux/src/webview` to
  give one component's view to another
- [ ] iOS — one window and no live peek (`docs/mobile-plan.md`); not checked whether Open in Tarn of
  the iPad mini window (`mobile/ios/src/mini_window.rs`) keeps the page
- [ ] Android — not checked whether Open in Tarn of the mini window keeps the page

### Drag bookmarks in the sidebar (2026-12-05)

What it does: a sidebar bookmark or folder can be dragged above or below another, into a folder
or onto the Bookmarks header to move it to the top of the list; the Library's bookmark menu has
Move Up and Move Down.
Shared API: `browser_core::bookmarks::{children_below, drop_place, drop_bookmark, step, to_top, Place}`, `store::Store::place_bookmark`.
Reference: `crates/app/src/sidebar.rs` (`bookmark_drag`, `DraggedBookmark`), `crates/app/src/library/actions.rs` (`step_item`).

- [x] macOS
- [x] Windows — shared code, not yet built or run on Windows
- [ ] Linux — drag and drop on the bookmark rows of `linux/src/ui/chrome.rs` (`bookmarks`), and
  Move Up and Move Down in the bookmark menu of `linux/src/ui/library.rs`
- [ ] iOS — after "Bookmarks in the sidebar" reaches it: a long-press drag on the section's rows,
  and Move Up and Move Down in a bookmark's menu
- [ ] Android — as iOS

### Switching to an empty space puts the cursor in its start field (2026-12-04)

What it does: switching to a space with no tabs, such as a new private space, opens the start
page's field with the cursor in it, so the user can type an address straight away.
Shared API: none; the shell opens its New Tab command once the switch leaves no active tab.
Reference: `crates/app/src/browser/views.rs` (the deferred `open_command(CommandMode::NewTab, ..)`
after a space switch).

- [x] Windows
- [x] macOS — shared code, not yet built or run on a Mac
- [ ] Linux — `linux/src/browser/spaces.rs` (`switch_space_by_user`): focus the start page's field
  when the space has no tab
- [ ] iOS — `mobile/app/src/shell.rs` (`switch_space`): open the address field, or decide that a
  touch client leaves the keyboard closed and tick it with the reason
- [ ] Android — as iOS

### Library search narrows the Library's own rows (2026-12-04)

What it does: typing in the Library's search also narrows its History, Bookmarks, Downloads,
Snapshots and Memory rows to those whose name matches, so "mem" and Return opens Memory.
Shared API: none; each Library filters its rows by the query it already has.
Reference: `crates/app/src/library/entries.rs` (`entries`, the `pages` list).

- [x] Windows
- [x] macOS — shared code, not yet built or run on a Mac
- [ ] Linux — the panel links in `linux/src/ui/library.rs` stay listed whatever the search says
- [ ] iOS — `mobile/app/src/ui/panels.rs`, if its Library lists these pages beside a search
- [ ] Android — as iOS

### A new profile's first space takes the profile's name (2026-12-04)

What it does: a profile made in the profile editor starts with one space named after the profile
instead of "Home", so the space switcher no longer lists several spaces called "Home".
Shared API: `store::Store::create_profile` with the space names.
Reference: `crates/app/src/profiles.rs` (the `None` arm that creates the profile).

- [x] Windows
- [x] macOS — shared code, not yet built or run on a Mac
- [ ] Linux — `linux/src/ui/profiles.rs` fills the new profile's space field with "Home", and
  `linux/src/browser/profiles.rs` creates `["Home", "", ""]`
- [ ] iOS — `mobile/app` has no profile editor yet; name the first space after the profile when it gets one
- [ ] Android — as iOS

### View Page Source (2026-12-04)

What it does: View Page Source in the command bar and the View menu shows the active tab's markup
in place of the page, read from the document the tab holds, until the user closes it or leaves
the page; nothing at Lockdown. Tarn still refuses `view-source:` addresses.
Shared API: `palette::Command::ViewSource`, `engine::page_scripts::page_source_script` (the web
view operation `page_source`, `docs/shared-core.md` §1).
Reference: `crates/app/src/devtools.rs` (`render_source`), `crates/app/src/browser/events.rs`
(`view_source`).

- [x] Windows
- [x] macOS — shared code and the WebKit `page_source`, not yet built or run on a Mac
- [ ] Linux — the operation in `linux/src/webview` and the command in `linux/src/ui/tools.rs`
  (`command_for` returns `None` today)
- [ ] iOS — the operation in the WKWebView component and the command in `OFFERED`
  (`mobile/app/src/ui/mac/toolbar.rs`)
- [ ] Android — as iOS, in `TarnWebView`'s page world

### An extension popup takes its page's size (2026-12-04)

What it does: an extension's popup is as wide and tall as its page asks for, within Chrome's
limits (25 to 800 points wide, 25 to 600 high), instead of a fixed 360 by 480 points.
Shared API: `engine::page_scripts::{POPUP_SIZE_SCRIPT, popup_size}`, run in the popup's page once
it has loaded.
Reference: `crates/engine/src/tarn_page_windows.rs` (`fit_popup`).

- [x] Windows
- [ ] macOS — `crates/engine/src/tarn_webkit.rs` sets the popover's `contentSize` to `POPUP_SIZE`
- [ ] Linux — `linux/src/ui/extensions.rs` (`POPUP_WIDTH`, `POPUP_HEIGHT`)
- [ ] iOS — the popup screen (`show_popup`) in `mobile/app/src/extensions.rs`
- [ ] Android — as iOS

### A peeked page's dialogs (2026-12-04)

What it does: when the page in a link peek calls `alert`, `confirm` or `prompt`, it moves into a
tab, as Open in Tab does, and the dialog shows there with the tab's prompt card and origin chip,
instead of being dropped (`alert`) or answered Cancel (`confirm`, `prompt`). In a mini window or
over a burner tab the dialog is still declined, so a page never raises a window or replaces a tab.
Shared API: `engine::Event::Prompt` with `PromptKind::{Alert, Confirm, Text}`.
Reference: `crates/app/src/link_peek.rs` (`on_peek_event`, `move_link_peek_to_tab`).

- [x] Windows
- [x] macOS — shared code, not yet built or run on a Mac
- [ ] Linux — `linux/src/browser/link_peek.rs` declines them (`on_peek_event`, "prompt"); Open in
  Tab loads the page again, so the dialog would need a card in the peek itself
  (`linux/src/ui/link_peek.rs`)
- [x] iOS — no link peek
- [x] Android — no link peek

### A page that closes its window closes its tab (2026-12-04)

What it does: when a page calls `window.close()` and the engine allows it (a window a script
opened, such as a sign-in pop-up that is done, or a tab with one page in its history), its tab
closes, instead of staying open on a blank view (Chromium) or on the page (WebKit).
Shared API: `engine::Event::Closed`.
Reference: `crates/engine/src/chromium/view.rs` (`on_before_close`, `Tab::released`),
`crates/engine/src/delegates.rs` (`webViewDidClose:`), `crates/app/src/browser/events.rs`.

- [x] Windows
- [x] macOS — the WebKit `webViewDidClose:` delegate and the shared Chromium path are written but
  not yet built or run on a Mac
- [ ] Linux — WebKitGTK's `close` signal in `linux/src/webview`, an NSH `closed` event closing the tab
- [ ] iOS — `webViewDidClose:` in `mobile/ios`
- [ ] Android — `WebChromeClient.onCloseWindow` in `TarnWebView`

### Bookmarks in the sidebar and a Library that stays open (2026-12-03)

What it does: the sidebar lists the profile's bookmarks under a folded Bookmarks header, folders
open in place and a page opens in a tab; Ctrl-click or Ctrl-Enter in the Library opens an item and
keeps the Library open.
Shared API: `browser_core::bookmarks::{sidebar_rows, SidebarRow}`, `browser_core::prefs::SIDEBAR_BOOKMARKS`,
`palette::Command::SidebarBookmarks`, `store::Store::bookmarks_signature`.
Reference: `crates/app/src/sidebar.rs` (`bookmarks`), `crates/app/src/library.rs` (`open_and_stay`),
`linux/src/ui/chrome.rs` (`bookmarks`), `linux/src/browser/sidebar.rs` (`sidebar_bookmarks`).

- [x] macOS
- [x] Windows
- [ ] Linux — sidebar done; the Library panel (`linux/src/ui/library.rs`, `mark_row`) still closes on
  every open and needs a modifier-aware row press
- [ ] iOS — after the open "Bookmarks manager" entry: the section in `mobile/app/src/ui/mac/sidebar.rs`
  and `Command::SidebarBookmarks` in `OFFERED`
- [ ] Android — the same in `mobile/app`

### Page menu with the page on top (2026-12-04)

What it does: the page menu starts with the site, its Shield level and a star that saves it, then
Share, Copy Link, Reader and Find as big buttons and the tab actions as one row; Capture and the
less used items sit one step deeper, under Capture and More. On wide windows it is a card under or
above the menu button.
Shared API: none beyond what the old menu called; the structure is in `mobile/app/src/ui/menu.rs`.
Reference: `mobile/app/src/ui/menu.rs`, `mobile/app/tests/page_menu.rs`.

- [ ] Linux — its own page menu in `linux/src/ui/panels.rs` and `linux/src/ui/tools.rs`
- [x] iOS
- [x] Android

### Haptics on desktop trackpads (2026-12-03)

What it does: a haptic trackpad answers a toggle, a closed tab, Reload, a copy or a rejected
address with a tap, as iOS and Android do; Settings › Appearance › Haptics switches it off.
Shared API: `browser_core::haptics` (events and their kind), `browser_core::prefs::HAPTICS`.
Reference: `nsh-shared/src/haptics.rs`, the `play` call sites in `mobile/app/src/ui`.

- [ ] macOS — `NSHapticFeedbackManager` through `crates/platform`, and the Haptics row in
  `crates/app/src/settings.rs`
- [ ] Windows — haptic touchpads through `Windows.Devices.Haptics`, with the same row
- [x] iOS
- [x] Android

### Shield card fades in (2026-12-03)

What it does: the Shield card in Settings fades in when it first appears instead of showing at
once; Reduce Motion keeps it still.
Shared API: `tarn_nsh_shared::motion::fading`.
Reference: `crates/app/src/settings/profile_card.rs`, `mobile/app/src/ui/sheets.rs`.

- [x] macOS
- [x] Windows — same code in `crates/app`
- [ ] Linux — `linux/src/ui/settings.rs` (`shield_card`): every `act` rebuilds the pane (`ui.rev` in
  `linux/src/ui/panels.rs`), so a fade bound to the card replays on each flip; bind it to the pane
  opening instead
- [x] iOS
- [x] Android

### Capture selection fade-in (2026-12-03)

What it does: the selection a user drags out to capture or measure part of a page fades in instead
of appearing at once; Reduce Motion keeps it still.
Shared API: `tarn_nsh_shared::motion::presence` or `fade_in`, on the outline and size label in
`nsh-shared/src/page_overlay.rs` (they are rebuilt on every drag move, so the fade has to be bound
to the selection appearing, not to each rebuild).
Reference: `crates/app/src/capture_overlay.rs`.

- [x] macOS
- [x] Windows — same code in `crates/app`
- [ ] Linux — `nsh-shared/src/page_overlay.rs`
- [ ] iOS — same shared overlay
- [ ] Android — same shared overlay

### Check mark that confirms Copy Link and Bookmark (2026-12-03)

What it does: after Copy Link in the share menu, or bookmarking the shown tab from its button or
shortcut, the button's glyph turns into a check mark for a moment and then turns back; with Reduce
Motion the check mark appears without rising in.
Shared API: `browser_core::motion::CONFIRM` (how long the check mark stays).
Reference: `crates/app/src/share.rs` (`copied`), `crates/app/src/toolbar.rs` (`bookmark_button`),
`crates/app/src/library/browser_api.rs` (`bookmark_tab`, `bookmarked_at`).

- [x] macOS
- [x] Windows — same code in `crates/app`
- [ ] Linux — the Copy Link rows in `linux/src/ui/panels.rs` and `linux/src/ui/tools.rs`, and the
  Bookmark control there
- [ ] iOS — the Copy Link row in `mobile/app/src/ui/mac/popovers.rs` and the Bookmark control (the
  touch share sheet already shows it)
- [ ] Android — as iOS
### Extension servers (2026-12-03)

What it does: an extension's own pages read across origins from, and reach on the user's network, the
servers the user granted that extension, through `permissions.request` or Settings › Extensions.
Shared API: `browser_core::tarn_ext::servers` (`Servers::rules`, `cors_patterns`, `question`) and
`Runtime::{page_servers, server_grants, set_server, servers_answered}`.
Reference: `crates/engine/src/tarn_webkit.rs` (`ExtensionPage::set_servers`), `crates/app/src/tarn_ext.rs`
(`refresh_servers`, `ask_servers`), `crates/app/src/settings/extensions.rs` (`extension_servers`).

- [x] macOS
- [ ] Windows — CEF: `cef_add_cross_origin_whitelist_entry` per granted server for the page's origin,
  removed on revoke, and the install's rules (`Servers::rules`) for the page's requests in
  `crates/engine/src/chromium`; then drop the `cfg(windows)` refusals in `crates/app/src/tarn_ext.rs`
  and show the Settings list
- [x] Linux
- [x] iOS
- [x] Android — private network only; cross-origin reads are a gap (`docs/mobile-plan.md`)

### Original logo as the iOS home-screen icon (2026-12-04)

What it does: Settings › Appearance › Logo › Original also puts the original icon on the home
screen, as it already does in the Dock, the Windows taskbar and on Android.
Shared API: `browser_core::prefs::ORIGINAL_LOGO`; `mobile/app/src/platform.rs` `set_app_icon`.
Reference: Android's launcher aliases in `mobile/android/host/src/main/AndroidManifest.xml`, switched
from `mobile/android/rust/src/system.rs`.

- [ ] iOS — the bundle must declare the alternate icon (`CFBundleAlternateIcons`, from
  `mobile/app/assets/brand/icon-original.png`); NSH's packager 0.5.0 refuses `CFBundleIcons` in
  `ios.infoPlist`, so it needs packager support or a step after packaging; then call
  `UIApplication.setAlternateIconName` from `mobile/ios/src/system.rs` and from `set_app_icon`

### Liquid Glass start page (2026-12-03)

What it does: with the Glass style on, the start page's search card is glass and the logo is drawn as
light contours on a glass tile (`GLASS_MARK_IMAGE`, the brand mark without its tile). With
Settings › Appearance › Logo › Original the start page shows the original logo as it is, since it
has no separate tile to leave out.
Shared API: `browser_core::theme_library::{glass_on, LIQUID_CLEAR}`.
Reference: `crates/app/src/content.rs` (`start_mark`, `contours`, the start card).

- [x] macOS
- [ ] iOS — the start card and logo in `mobile/app` through `tarn_nsh_shared::glass`
- [ ] Windows — the start card in drawn glass (`ui::glass::floating`), as the other controls already are
- [ ] Linux — the same through `tarn_nsh_shared::glass`
- [ ] Android — the same through `tarn_nsh_shared::glass`

### Chrome extension APIs no client has yet (2026-12-03)

What it does: extensions that need them install and work: content scripts and `executeScript` in
subframes, `chrome.offscreen`, the `permissions` and `windows` permissions, and a background that
runs as a worker rather than a page. Each is a new surface and goes through `docs/threat-model.md`
S18 first, on every client; `world: "MAIN"` scripts and uBlock Origin Lite's rules stay as S18
records them.
Shared API: `browser_core::tarn_ext::manifest` (the subset) and `browser_core::tarn_ext::router` (the
`chrome.*` calls), `engine::tarn_ext` for engine hooks.
Reference: none yet; the top-frame `run_extension_script` (`docs/shared-core.md` §1) is the pattern.

- [ ] macOS — WebKit and Chromium hooks in `crates/engine`
- [ ] Windows — Chromium hooks in `crates/engine`
- [ ] Linux — `linux/src/webview`
- [ ] iOS — `mobile/ios`
- [ ] Android — `mobile/android`

### Mini window for links from other apps (2026-12-02)

What it does: a single link from another app opens in a small floating window with the page, its
site and title; Open in Tarn moves it with its history into a tab of the space it would open in,
and close dismisses it. Settings › Browsing › Links from other apps › Open links from other apps in: Mini Window (default) or
New Tab.
Shared API: `browser_core::prefs::{MINI_WINDOW, MINI_WINDOW_CHOICES}`,
`browser_core::incoming::in_mini_window`, `browser_core::palette::Command::OpenInTarn` with
`State::mini_window`.
Reference: `crates/app/src/link_peek.rs` (`open_mini_window`, `link_peek_to_tab`),
`crates/app/src/browser.rs` (`open_urls`), `crates/app/src/settings.rs` (`general`).

- [x] macOS
- [x] Windows
- [x] Linux
- [ ] iOS — iPad only (phones: gap in `docs/mobile-plan.md`): the mini window's scene and the
  routing are built (`mobile/ios/src/mini_window.rs`, `Shell::open_app_links`), and the setting
  shows once links arrive (`platform::RECEIVES_LINKS`); still
  missing is receiving `http(s)` links at all, which iOS hands only to a browser holding Apple's
  default-browser entitlement (`com.apple.developer.web-browser`) and which NSH's link handler
  passes on only for schemes an app claims, then handing them to `platform::take_links`; and a
  second scene, which needs `UIApplicationSupportsMultipleScenes` in the scene manifest NSH writes
  (`nsh.json` may not set `UIApplicationSceneManifest`)
- [x] Android

### Warning page, Visit Anyway and the adult and pop-up switches for listed sites (2026-12-01)

What it does: a site on the malware or adult list gets a full warning page in place of the tab's
page (malware with Visit Anyway, remembered until quit), and Settings › Protection switches adult
content and pop-up sites on and off. iOS and Android stop such loads now with a notice and use the
default categories (malware and pop-ups on, adult off).
Shared API: `browser_core::site::{warning_heading, warning_reason, warning_source, SET_SWITCHES,
SiteRules}` (`exceptions` for Visit Anyway), `engine::nav_policy::gate`.
Reference: `linux/src/browser/blocking.rs` (`on_listed`), `linux/src/ui/blocking.rs`,
`crates/app/src/blocking.rs`.

- [x] macOS
- [x] Windows
- [x] Linux
- [ ] iOS — a warning screen in `mobile/app/src/ui` from `Shell::listed`, exceptions in the component's
  `filter_lists::site` (`SiteRules`), and the two switches beside `FILTER_SWITCHES`
- [ ] Android — the same shell code, and exceptions passed to `policy::listed`

### Gestures layout (2026-12-01)

What it does: a full-screen layout for touch: one bar with the stacked tabs, a New Tab pill and the
menu; swipes on it change tabs, open a deck of tab cards or tuck the bar away, and a card dragged up
out of the deck closes its tab, with haptics and Reduce Motion fades.
Shared API: `browser_core::layout::Layout::Gesture`, `browser_core::gesture` (swipe and deck decisions,
`Stills` for in-memory previews).
Reference: `mobile/app/src/ui/gesture/`.

- [x] iOS
- [x] Android — same code in `mobile/app`; built, not yet run on an emulator
- [ ] Linux — a touchscreen layout in `linux/src/ui.rs` behind the same setting, if Linux tablets are
  to get it; NSH pans and haptics are the same calls
- [ ] macOS — no touchscreen; decide whether trackpad swipes on a compact bar are wanted
- [ ] Windows — as macOS, for touchscreen PCs

### A WebKit page process started ahead (2026-11-30)

What it does: a new tab, for example a link from another app, does not wait for WebKit to start a
page process: one is kept started ahead, as Safari does, for about 5 to 10 MB.
Shared API: none; each WebKit client sets it where it creates its web views.
Reference: `crates/engine/src/webview.rs` (`share_process_pool`), used by every macOS web view
configuration.

- [x] Windows — Chromium starts its renderers itself
- [ ] Linux — check whether WebKitGTK can prewarm a web process for `linux/src/webview/session.rs`
- [ ] iOS — give the configurations in `mobile/ios/src/component.rs`, `extpage.rs` and
  `transfers.rs` the same prewarming `WKProcessPool`
- [ ] Android — check whether Android WebView can keep a renderer started ahead

### Built-in rules prepared at start and reused across runs (2026-11-29)

What it does: the first page after a start appears sooner, because the built-in rule list
(local-network block, HTTPS upgrade) is prepared as the app starts and a list compiled in an earlier
run is reused while its rules are unchanged, instead of being compiled for every launch.
Shared API: `shield::rules::builtin_id` (the store identifier, with a hash of the rules).
Reference: `crates/engine/src/data_store.rs` (`prepare_builtin_rules`, `start_builtin_list`),
called from `main` in `crates/app/src/lib.rs`.

- [x] Windows — Chromium compiles no built-in list
- [ ] Linux — `linux/src/webview/filters.rs` already shares one list per process (`BUILTIN`), but
  compiles `tarn-builtin-<level>` with `save_future` at each start; look it up with `load_future`
  under `builtin_id` first
- [ ] iOS — `mobile/ios/src/component.rs` and `mobile/ios/src/extpage.rs` compile `tarn.builtin.<level>`
  each time; look it up under `builtin_id` first and start it at launch
- [x] Android — its rules are parsed in memory (`mobile/android/rust/src/policy.rs`), nothing is compiled
### Hung-page pings only while the computer is in use (2026-11-29)

What it does: the shell sends its every-two-seconds ping to the shown page only while the user used
keyboard, pointer or touch within the last 30 seconds, so an idle Tarn stops waking the page's
process; a page that stops answering while in use still gets the hung-page card.
Shared API: `engine::lifecycle::Hang::ping_while_used`, given the time since the last input.
Reference: `crates/app/src/tabs.rs` (`ping_page`), `engine::input_idle` (macOS and Windows).

- [ ] Linux — call `ping_while_used` in `linux/src/browser/tab_actions.rs` with the session's idle time
- [ ] iOS — gate the ping in `mobile/app/src/shell.rs` on the time since the last touch
- [ ] Android — as iOS

### Icons for apps pinned in first-run setup (2026-11-29)

What it does: apps pinned in setup show the installed app's icon or the brand logo before their
first visit, without fetching anything; the site's own icon replaces it on the first visit.
Shared API: `store::Store::seed_favicon`, `browser_core::onboarding::{app_brand, app_icons}`.
Reference: `crates/app/src/onboarding.rs` (`seed_pin_icons`, `brand_png`).

- [x] Windows — same code in `crates/app` (brand logos; no installed icons yet)
- [ ] Linux — `linux/src/ui/onboarding.rs` needs to render the brand glyph to PNG and call `seed_favicon`
- [ ] iOS — `mobile/app/src/ui/onboarding.rs`, the same
- [ ] Android — the same

### Installed browser icons in first-run setup on Windows (2026-11-29)

What it does: the "Where are you coming from?" tiles show the icon of each browser installed on
the device instead of a letter.
Shared API: `browser_core::onboarding::Source::mac_bundles`; Windows needs its own app ids.
Reference: `crates/app/src/onboarding.rs` (`installed_icons`), `engine::app_icon_png` (macOS).

- [ ] Windows — `engine::app_icon_png` in `crates/engine/src/host_windows.rs` returns `None`; it
  needs the browsers' registered executables (`StartMenuInternet`) and their icons
### Install an extension from a folder (2026-11-29)

What it does: Settings › Extensions & AI installs an unpacked extension folder through the same consent as a
.zip or .crx file.
Shared API: `browser_core::extensions::Install::File` with a directory, packed by
`browser_core::ext_package::zip_folder`.
Reference: `crates/app/src/settings/extensions.rs` (macOS and Windows).

- [ ] Linux — a folder choice beside the file choice in `nsh-shared/src/extensions.rs`; the dialog returns bytes today
- [ ] iOS — as Linux, through the platform's folder picker
- [ ] Android — as Linux, through the platform's folder picker

### Custom space colour (2026-11-28)

What it does: the New Space and Edit Space card offers a Custom swatch after the palette; picking it
shows a field for a hex colour such as `#3a7bd5`, saved as the space's colour.
Shared API: `browser_core::space_card::custom_color` (parses what the user typed),
`browser_core::space_card::color_rgb` (resolves a stored name or `#rrggbb`; both `Theme::profile_color`
use it, so every client already draws a custom colour).
Reference: `crates/app/src/spaces.rs` (`SpaceCard::color`, `CUSTOM`, `Field::Custom`).

- [x] Windows — same code in `crates/app`
- [ ] Linux — the space cards in `linux/src/ui/library.rs` (`swatches`, `new_space_panel`, `space_panel`) need the swatch and a hex field
- [ ] iOS, Android — the space sheet in `mobile/app/src/ui/sheets.rs` needs the swatch and a hex field

### Toolbar in the sidebar and auto-hide on tablets (2026-11-28)

What it does: Settings › Appearance › Layout › Design puts the address field at the top of the
sidebar (Sidebar), in a bar above the page (Classic) or in a slimmer bar (Compact); the sidebar
toggle, Back, Forward and Reload stay at the top of the shown sidebar in all three. Hide sidebar
automatically slides the hidden sidebar in at the window's edge.
Shared API: `browser_core::prefs::{SIDEBAR_TOOLBAR, COMPACT_TOOLBAR}`.
Reference: `crates/app/src/sidebar.rs` (`content`), `crates/app/src/toolbar.rs` (`sidebar_address`,
`history`), `linux/src/ui/chrome.rs`.

- [x] Windows — same code in `crates/app`
- [x] Linux
- [ ] iOS, Android — the tablet Mac layout keeps the address in the toolbar and offers no Design
  choice: the sidebar header needs room for Split View, Share and the extensions the toolbar holds,
  and the address field must raise the on-screen keyboard under a field at the top; the Mac layout
  also has no automatic hiding of the sidebar yet

### Tab previews setting (2026-11-28)

What it does: resting the pointer on a tab shows a snapshot of its page without holding Alt (not
for private-space tabs), and Settings › Appearance › Sidebar › Tab previews picks Page, Title or Off.
Shared API: `browser_core::prefs::{HOVER_CARDS, PAGE_PREVIEWS}`.
Reference: `crates/app/src/hover_card.rs` (`schedule_hover_card`, `request_shot`), `crates/app/src/settings.rs`.

- [x] Windows — same code in `crates/app`
- [x] Linux
- [ ] iOS, Android — the Mac layout shows no tab hover card yet, though a trackpad or mouse hovers
  rows there (`on_mouse_enter` in `mobile/app/src/ui/mac/sidebar.rs`); a finger has no hover, so the
  Touch layout and phones need none

### Sidebar row windowing (2026-11-28, fb7e0b29)

What it does: with hundreds of loose tabs the sidebar builds only the rows near the visible part of
the list and stands in spacers of their exact height for the rest, so scrolling stays smooth.
Shared API: `browser_core::sidebar::spans`, which turns row heights, the near range and a keep rule into rows
and spacers; the keep rule (the first, last, active, animating, renamed, dragged and keyboard-focused rows)
lives in `crates/app/src/sidebar.rs`.
Reference: `crates/app/src/sidebar.rs`.

- [x] Windows — same code in `crates/app`
- [ ] Linux — NSH's `virtual_list` needs rows that do not capture their tab, so it can build a row on demand,
  and a keyboard order that tolerates rows that are not built (`linux/src/ui.rs` `sidebar_rows`)
- [ ] iOS — the tab list in `mobile/app/src/ui/mac/sidebar.rs` builds every row; the same two changes
- [ ] Android — the same

### End a stuck page process on Windows and with Chromium on macOS (2026-11-28, 35d20ac2)

What it does: a page process that keeps running a loop after its tab closed or slept is ended after
ten seconds, so it stops using a processor core.
Shared API: `engine::lifecycle::{stuck, STUCK_WAIT}`.
Reference: `crates/app/src/memory.rs` (`end_stray_process`), `crates/platform/src/memory.rs`
(`started`, `executable`, `kill`) on macOS.

- [ ] Windows — `end_stray_process` is a no-op: not verified whether CEF ends a looping renderer once its
  browser closes. If it does not, apply the macOS rule to the renderer (Chromium's `--type=renderer` process of
  `tarn.exe`) and add `started`, `executable` and `kill` for Windows to `platform::memory`
- [ ] macOS with Chromium — the same question for the Chromium renderer helper; `should_end` ends only
  `com.apple.WebKit.WebContent`
- [x] Linux — a documented gap, `docs/nsh-plan.md`
- [x] iOS — a documented gap, `docs/mobile-plan.md`
- [x] Android — a documented gap, `docs/mobile-plan.md`

### Delete a profile's last space (2026-11-26)

What it does: deleting a profile's last space deletes the profile with it, after a confirmation
that says so; only the last space of the last profile stays.
Shared API: `browser_core::tabs::Model::can_delete_space`, `Model::profile_deleted_with`.
Reference: `crates/app/src/browser/context.rs` (`confirm_delete_space`), `linux/src/ui/profiles.rs` (`delete_row`).

- [x] Windows — same code in `crates/app`
- [x] Linux
- [ ] iOS — the Edit Space sheet (`mobile/app/src/ui/sheets.rs`) deletes other spaces only; the
  shell has no profile deletion that also clears the profile's `WKWebsiteDataStore`
- [ ] Android — the same sheet; profile deletion must also clear the profile's WebView data

### Inspector commands and docked Chromium DevTools (2026-11-26)

What it does: Show or Hide Inspector and Move Inspector to Other Side in the command palette; in a
Chromium tab DevTools docks beside the page.
Shared API: `browser_core::palette::Command::{ToggleInspector, MoveInspector}`,
`engine::WebView::{toggle_inspector, move_inspector}`, `engine::view_policy::dock`.
Reference: `crates/engine/src/chromium/view.rs` (`TarnBrowserViewDelegate`, `relayout`).

- [ ] Windows — DevTools still opens in a window of its own (`on_before_dev_tools_popup`); docking
  needs the inspector browser as a second child window placed by `relayout`
- [ ] Linux — `linux/src/ui/tools.rs` offers neither command; WebKitGTK's inspector can be shown
  through `webkit_web_view_get_inspector`
- iOS and Android have no web inspector in the app.

### Agent setup as code with Copy (2026-11-26)

What it does: Settings › Extensions & AI lists the command for Claude Code and the config for Codex as code,
each with a Copy button.
Shared API: `browser_core::agent::setup_steps`.
Reference: `crates/app/src/settings/ai.rs` (`agent_control`), `ui::controls::code_block`.

- [x] Windows — same code in `crates/app`
- [ ] Linux — `linux/src/ui/agent.rs` still shows `agent::setup` as one note
- iOS and Android have no agent control.

### Share in the address field (2026-11-26)

What it does: Share sits in the address field beside the bookmark star instead of the toolbar;
with a pointer both show while it is over the field or a button has keyboard focus, and the star
stays shown for a bookmarked page.
Shared API: none; layout only.
Reference: `crates/app/src/toolbar.rs` (`share_button`, `on_hover`), `linux/src/ui.rs` (`share_chip`).

- [x] Windows — same code in `crates/app`
- [ ] Linux — Share sits in the address field (`share_chip`); the bookmark star is still missing there
- [ ] iOS — the desktop-style toolbar in `mobile/app/src/ui/mac/toolbar.rs` (iPad with a pointer)
  still shows Share as its own button
- [ ] Android — the same toolbar on tablets with a pointer

### Give AI full access (2026-11-26)

What it does: one switch at the top of Settings › Extensions & AI turns on, or off, agent control and the
profile's assistant; the profile and tabs modes keep their own switches. Every question Tarn asks
an agent stays.
Shared API: `browser_core::agent::{FULL_ACCESS, DETAIL_FULL_ACCESS}`, the existing
`agent::SETTING*` settings and `Store::set_profile_ai`.
Reference: `crates/app/src/settings/ai.rs` (`full_access`).

- [x] Windows — same code in `crates/app`
- [ ] Linux — `linux/src/ui/agent.rs` `settings` with the assistant switch of
  `tarn_nsh_shared::assistant::settings_pane`, which must then redraw
- [ ] iOS — after agent control reaches mobile; until then the switch would be the assistant's alone
- [ ] Android — same as iOS

### Find bar follows the tab (2026-11-25)

What it does: with the find bar open, switching tabs removes the marks from the tab left and
searches the bar's text in the new one, after its page has loaded when it was asleep.
Shared API: the clients' existing `find` / `clear_find` (`clearFind`) operations.
Reference: `crates/app/src/browser/views.rs` (`activate`) and the `find_after_load` handling in
`crates/app/src/browser/events.rs`.

- [ ] Linux — `linux/src/ui.rs` already clears the old tab and searches the new one on a switch;
  still missing: searching again once a tab that was asleep, or that navigated, has loaded (the
  `find_after_load` of macOS).
- [ ] iOS — `mobile/app/src/ui/panels.rs` (`find`): the same when the active tab changes while the
  find panel shows.
- [ ] Android — as iOS, shared `mobile/app` code.

### See-through window for the Glass design (2026-11-25)

What it does: with Settings › Appearance › Window › Style on Glass and See-through window on
(`browser_core::theme_library::SEE_THROUGH`, off by default), the window lets the desktop show
through behind the sidebar and toolbar, as far as text stays readable.
Shared API: `browser_core::theme_library::look` with the `Backing` the window can have.
Reference: `crates/app/src/themes.rs` (`window_background`), `linux/src/browser/themes.rs`.

- [ ] Windows — `crates/app/src/themes.rs` asks for `Backing::Opaque` off macOS; GPUI can give
  acrylic (`Blurred`), which needs trying over CEF views before the See-through window row, kept to
  macOS in `crates/app/src/settings/appearance.rs` (`design_rows`), shows there.
- [ ] Android — `mobile/app/src/themes.rs` asks for `Backing::Opaque`; the activity could show the
  wallpaper behind the chrome (`FLAG_SHOW_WALLPAPER`, blurred with `setBackgroundBlurRadius` on
  API 31+), with `mobile/android` passing `Backing::Clear` or `Blurred` up.

### Picture in Picture on tab switch (2026-11-24)

What it does: a video playing with sound moves into Picture in Picture when its tab leaves the
screen, and back into the page when the tab returns; on by default, a switch in Settings › Browsing › Tabs.
Shared API: `browser_core::prefs::AUTO_PICTURE_IN_PICTURE`, `browser_core::media::AutoPip`,
`engine::page_scripts::picture_in_picture_script(PipMode)`.
Reference: `crates/app/src/mini_player.rs` (`settle_screen`, called on every render from
`crates/app/src/content.rs`), which hands the tabs on screen to `AutoPip::screen`. Linux and
Android are gaps (`docs/nsh-plan.md`, `docs/mobile-plan.md`).

- [ ] iOS — a `pictureInPicture` command on the `tarn.webview` component in `mobile/ios` running
  the script for `Enter`/`Exit` (WKWebView with `allowsPictureInPictureMediaPlayback`), called by
  `mobile/app` when a tab leaves or returns to the screen, and the Settings switch.

### Ask before sending a form again (2026-11-24)

What it does: the user's own Back, Forward or Reload to a page a form was sent for, no longer kept, asks
"would get your form again" with Send Again or Cancel instead of sending the form (an order, a
message) silently; a page's `history.back()` never sends it and shows `nav_policy::RESEND_STOPPED`.
Shared API: `engine::PromptKind::ResendForm`, `browser_core::prompts::RESEND_ASK` and
`meaning("resend form")`.
Reference: `crates/engine/src/delegates.rs` (`ask_to_resend`), `crates/app/src/content.rs`,
`mobile/ios/src/handler.rs`, `mobile/app/src/ui/prompt.rs`. Windows (Chromium) shows its own
resubmission page; Android's WebView never sends the form again.

- [ ] Linux — hold the `NavigationType::FormResubmitted` decision in `linux/src/webview/mod.rs`
  (`allow_navigation`) behind a `resend form` prompt in `linux/src/browser`.

### Agent control in the user's profile or tabs (2026-11-24)

What it does: two more opt-in settings in Settings › Extensions & AI let the user approve an agent to open its
own tabs in their front window's profile (Use My Logins) or to work in their open tabs outside
private spaces (Use My Tabs); per-site approval, no extensions, passkeys or history in the agent's
window, a bar with Stop on every tab the agent controls (threat model S22, S31).
Shared API: `browser_core::agent::{Mode, SETTING_PROFILE, SETTING_TABS, DETAIL_PROFILE,
DETAIL_TABS, web_site}`, `control::Ctx::{profile_on, profile, tabs_on, yours}`, `control::Effect::Switch`,
`control::Choice::{Profile, Tabs}`, `tabs::Model::open_agent_in`, `engine::Features`.
Reference: `crates/app/src/agent.rs`, `crates/app/src/settings/ai.rs`.

- [ ] Windows — `crates/app/src/agent.rs` `SIGNED_IN` keeps both modes off: a CEF view cannot
  turn passkeys off (`engine::WebView::set_passkeys` does nothing there), so WebAuthn must be
  refused per view before the modes can be offered. The same holds for Chromium tabs on macOS,
  which Use My Tabs refuses and an agent's window never uses.
- [ ] Linux — the two switches in Settings › Extensions & AI, `Ctx::{profile_on, profile, tabs_on, yours}` from the front window's
  profile and the user's windows in `linux/src/ui/agent.rs`, `Effect::Switch` (today it ends the
  session), a per-tab gate and the bar in every window, no extensions or history in the agent's
  window.
- [ ] iOS — after the Agent control entry below.
- [ ] Android — after the Agent control entry below.

### Agent control (2026-11-24)

What it does: an AI agent on the same device browses for the user in a throwaway window of its
own over a local MCP socket, off by default, with the user approving the agent, each site and each
click on a page holding a filled password or payment field (threat model S31).
Shared API: `browser_core::agent::{mcp, control}` (`mcp::serve`, `control::Controller`),
`engine::agent_socket`, `engine::agent_scripts`, `tabs::Model::open_agent` and `burn_agent`.
Reference: `crates/app/src/agent.rs`, `linux/src/ui/agent.rs`.

- [x] Linux — `linux/src/ui/agent.rs`; the gate holds clicks and form submissions only (see
  `docs/nsh-plan.md`).
- [ ] iOS — no local process can reach an app's socket while it is in the background; needs a
  design (for example an agent inside the app) before any port.
- [ ] Android — a socket in the app's private storage is out of reach of other apps; needs an
  agent on the device that can reach it, then the `agent` command and gate in `TarnWebView`.

### Insert an assistant answer into the page (2026-11-24)

What it does: the chat's Insert into Page types the last answer into the page's focused field, as
Insert Snippet does, refused under Lockdown.
Shared API: `browser_core::assistant::Session::last_answer`, then each client's Insert Snippet path
(`page_scripts::insert_text_script`, `snippets::inserted`).
Reference: `crates/app/src/assistant.rs` (`insert_last_answer`), `crates/app/src/snippets.rs`.

- [ ] Linux — a bubble action in `nsh-shared/src/assistant.rs` through a new `Host` method that
  `linux/src/browser/snippets.rs` answers with its Insert Snippet request.
- [ ] iOS — the same `Host` method answered by `mobile/app/src/snippets.rs`.
- [ ] Android — as iOS; the insert script runs in the page's world there (threat model S1).

### Portable download (2026-11-24)

What it does: a download that runs without installing and keeps all its data in a `Data` folder
beside the executable, with a command-line install for the regular build.
Shared API: `browser_core::portable_dir` (a `tarn-portable` file beside the executable), used by
`browser_core::data_dir`; Windows only so far.
Reference: `.github/workflows/release.yml` (`windows` job, portable zip; `assets` job,
`install.ps1`), `crates/platform/src/updater/windows.rs` (portable updater), `packaging/homebrew/`.

- [ ] Linux — turn `portable_dir` on for Linux, refusing a folder the user does not own or others
  can write (a marker in `/tmp` would take a victim's profile); key `single_instance`
  (`linux/src/main.rs`) on the data folder as Windows does; and build a release archive (AppImage or
  tarball with `tarn-portable`) in `linux/packaging/build-all.sh`, which needs WebKitGTK 6 from the
  distribution or bundles it.

### Client certificate picker (2026-11-23)

What it does: when the page's own site asks for a TLS client certificate, a tab-modal prompt lists
the certificates the user has that the server accepts and sends only the one they pick; Cancel
sends none and the page loads as it would without one. Other sites never get to ask.
Shared API: `engine::PromptKind::ClientCertificate { names }`, `engine::Prompt::choose(index)`;
NSH clients use the `"certificate"` kind with `browser_core::prompts::{Prompt::ask, meaning}` and
`browser_core::glyphs::glyph`, and `view_policy::may_ask_credentials` for the origin check.
Reference: `crates/engine/src/delegates.rs` (`auth_challenge`, `keychain_identities`),
`crates/engine/src/chromium/view.rs` (`on_select_client_certificate`, `ask_certificate`),
`crates/app/src/content.rs` (`prompt_card`), `crates/app/src/browser/events.rs`
(`choose_certificate`).

- [x] Windows — same code in `crates/app` and the Chromium engine
- [ ] Linux — WebKitGTK raises `AuthenticationScheme::ClientCertificateRequested`, which
  `authenticate` in `linux/src/webview/mod.rs` cancels; GTK has no system certificate store, so
  answering it needs a way to pick a certificate file and `Credential::for_certificate`
- [ ] iOS — `challenge` in `mobile/ios/src/handler.rs` takes the default handling; an app cannot
  read the system's identities, so this needs certificates imported into Tarn's own keychain
- [ ] Android — `onReceivedClientCertRequest` in `TarnWebView` with
  `KeyChain.choosePrivateKeyAlias`, behind the same origin check

### Insert Snippet in the page's context menu (2026-11-22)

What it does: right-clicking (long-pressing) a text field on a page offers Insert Snippet…, which
opens the same snippet list as the command bar; macOS and Windows also take multi-line snippet text
on the Library's Snippets page, as the NSH pane does.
Shared API: `palette::Command::InsertSnippet`, `browser_core::snippets`; web view operation
`insert_text` / component `insertText`.
Reference: `crates/app/src/snippets.rs`, `linux/src/browser/snippets.rs`,
`nsh-shared/src/snippets.rs`.

- [ ] macOS — an entry in WebKit's editable-field menu (`crates/engine/src/delegates.rs`,
  `context_menu`) and Chromium's, sent to the shell as an engine event; a multi-line field for the
  text in `crates/app/src/library/snippets.rs` (`ui::TextInput` is one line)
- [ ] Windows — the same in `crates/app` and the Chromium menu
- [ ] Linux — WebKitGTK's `context-menu` signal for editable targets in `linux/src/webview`
- [ ] iOS — the edit menu of a focused field in `mobile/ios`
- [ ] Android — the text selection action mode in `TarnWebView`

### Measure (2026-11-22)

What it does: a developer tool that shows rulers and a box the user drags over a still of the page,
labelled with its size and position in CSS pixels, with guides at the pointer; a click or a second
use closes it; offered only with the developer tools on.
Shared API: `browser_core::measure::{ticks, css_box, label, is_click, point_label, HINT}`, `palette::Command::Measure`
with `palette::State::developer`; `tarn_nsh_shared::page_overlay` (`Purpose::Measure`).
Reference: `crates/app/src/capture_overlay.rs`, `linux/src/ui/capture.rs`.

- [x] Windows — same code in `crates/app`
- [x] Linux
- [ ] iOS — needs the Settings › Advanced › Developer pane first (entry below); then a two-tap distance on the
  shared overlay in `mobile/app`, with `State::developer` from `devkit::SETTING`
- [ ] Android — same as iOS

### Springy previews, chevrons and the floating sidebar (2026-11-21)

What it does: link previews, hover cards, the Library's page turn, the floating sidebar and folder
chevrons spring into place instead of easing in flat, most with a small overshoot. Pop-ups, toasts,
cards and switches already do on every client.
Shared API: `browser_core::motion::{SETTLE, POPUP_TRAVEL, arrive}`; `tarn_nsh_shared::motion::popup_in`.
Reference: `crates/app/src/link_peek.rs`, `crates/app/src/hover_card.rs`, `crates/app/src/sidebar.rs`
(`floating`, `chevron`).

- [x] Windows — same code in `crates/app`
- [ ] Linux — `linux/src/ui/link_peek.rs` and `linux/src/ui/peek.rs` fade in through `presence`;
  `tarn_nsh_shared::motion::chevron` turns with `smooth()`; spring them as `popup_in` does
- [ ] iOS — the same shared NSH change reaches `mobile/app`
- [ ] Android — same as iOS

### Download notices float over the page (2026-11-20)

What it does: a finished or failed download (and a saved screenshot or PDF) shows a toast over the
page instead of a banner that moves it, only while the tab that was in front is active; a finished
download's toast disappears after 5 seconds, a warning stays until dismissed and nothing replaces it.
Toasts about downloads keep the security colours (S29).
Shared API: `browser_core::toast::download`.
Reference: `crates/app/src/browser/views.rs` (`notify_download`), `crates/app/src/toast.rs` (`show_tab_toast`,
`secure_card`).

- [x] Windows — same code in `crates/app`
- [ ] Linux — `linux/src/browser/pages.rs` (`on_download`) shows no notice for a finished download; add a
  tab toast with `browser_core::toast::download`
- [ ] iOS — `mobile/app` `download_notices` / `notice`: an overlay bound to the tab, 5 s unless it warns
- [ ] Android — the same in `mobile/app`

### Passkeys and security keys switch (2026-11-20)

What it does: Settings › Protection › Passkeys and security keys (on by default) turns WebAuthn sign-in
on or off for pages; off, `PublicKeyCredential` is gone from pages once they reload.
Shared API: `browser_core::settings::{PASSKEYS, PASSKEYS_NOTE, passkeys}`; `engine::WebView::set_passkeys`.
Reference: `crates/app/src/browser/context.rs` (`view_prefs`), `crates/app/src/settings/privacy.rs` (Sign-in and links),
`crates/engine/src/webview.rs` (`set_passkeys`).

- [ ] Windows and macOS Chromium tabs — CEF has no per-view WebAuthn switch; Chromium's
  `--disable-blink-features=WebAuth` at CEF start (`crates/engine/src/chromium`), so the switch would
  take effect after a restart; then show the row on Windows (hidden today) and drop "in WebKit tabs"
  from `PASSKEYS_NOTE`
- [ ] Linux — the switch in `linux/src/ui/settings.rs`; WebKitGTK's WebAuthn setting in `linux/src/webview`
- [ ] iOS — the switch in `mobile/app`; the same `_WKFeature` flags on the `WKWebView` in `mobile/ios`
- [ ] Android — the switch in `mobile/app`; `WebSettingsCompat.setWebAuthenticationSupport` in `TarnWebView`

### New Private Window and New Burner Window from the Dock (2026-11-19)

What it does: the app icon's menu (Dock on macOS, jump list on Windows) opens a new window straight
into the private space or a burner tab.
Shared API: none beyond the existing private space and burner (`browser_core::tabs::Model::{private_space, open_burner}`).
Reference: `crates/app/src/lib.rs` (`set_dock_menu`), `crates/app/src/shared.rs` (`new_window_then`).

- [x] Windows — same code in `crates/app` (jump list)
- [ ] Linux — `Actions=` entries in the `.desktop` file that start Tarn with a private or burner window
- [ ] iOS — Home Screen quick actions (`UIApplicationShortcutItem`)
- [ ] Android — launcher shortcuts (`ShortcutManager` / `shortcuts.xml`) for `PrivateActivity` and a burner tab

### Settings › Advanced › Developer (2026-11-17)

What it does: a switch for the developer tools (Web Inspector through Inspect Element, the JSON viewer,
responsive sizes, local servers) and the Developer profile; the Web Inspector never opens on Lockdown
pages.
Shared API: `devkit::SETTING`, `Store::create_dev_profile`, `Profile::is_dev`;
`tarn_nsh_shared::panes::Pane::Developer`.
macOS reference: `crates/app/src/settings/privacy.rs` (`developer`); Linux: `linux/src/browser/devtools.rs`,
`linux/src/ui/settings.rs`.

- [x] Windows — same code in `crates/app`
- [x] Linux — `linux/src/browser/devtools.rs`, `linux/src/ui/settings.rs`
- [ ] iOS — the pane in `mobile/app` (the Mac layout's Settings window skips `Pane::Developer` today) and
  `WKWebView.isInspectable` in `mobile/ios` behind the switch, off under Lockdown
- [ ] Android — the same pane and `WebView.setWebContentsDebuggingEnabled` in `TarnWebView`, which
  turns it off today, behind the switch

### Save Page as PDF and Print… in the share menu (2026-11-17)

What it does: the share menu saves the page as a PDF (listed in Downloads) and opens the print
dialog.
Shared API: `browser_core::text::capture_name` (the PDF's file name); web view operations `pdf`
and `print` (`docs/shared-core.md` §1).
macOS reference: `crates/app/src/share.rs`, `crates/app/src/capture.rs`, `crates/app/src/browser/events.rs` (`print`).

- [x] Windows
- [x] Linux
- [ ] iOS — `print` and `pdf` in `mobile/ios` (`UIPrintInteractionController`, `WKWebView.createPDF`)
  and the two entries in the share sheet of `mobile/app`
- [ ] Android — `print` and `pdf` in `TarnWebView` (`PrintManager` with `createPrintDocumentAdapter`)
  and the two entries in `mobile/app`

### Bookmarks manager (2026-11-17)

What it does: Bookmark Tab… and Bookmark All Tabs, and a manager with recent bookmarks, folders,
search, rename, move, delete and New Folder.
Shared API: `browser_core::bookmarks::{bookmark, unbookmark, bookmark_all, new_folder, move_targets, subtree, recent, search,
save_for_later, reading_list_pages, title_or_host}`;
`store::Store::{rename_bookmark, move_bookmark, delete_bookmark}`.
macOS reference: `crates/app/src/library.rs` (`Page::Bookmarks`), `crates/app/src/library/actions.rs` (`row_menu`), `crates/app/src/menubar.rs` (Bookmarks menu).

- [x] Windows — same code in `crates/app`
- [x] Linux — `linux/src/ui/library.rs` (`bookmarks_panel`), `linux/src/browser/bookmarks.rs`
- [ ] iOS — `mobile/app` has only the Reading List, with its own copy of Save for Later that saves a page twice
  (`mobile/app/src/features.rs`); move it onto `bookmarks::save_for_later`, then Bookmark Tab, Bookmark All Tabs and a
  bookmarks sheet
- [ ] Android — same as iOS

### Tab actions and Mute Site (2026-11-17)

What it does: Mute Site (saved per profile, a Lockdown mute lasts while the tab stays on the host;
a mark on the tab and a Muted sites list in Settings › Protection), Rename Tab and Reset Title,
Return to Pinned URL and Set Pinned URL to Current Page, Duplicate Tab, Close All, Other and Below,
Sleep Tab, Other and All Inactive Tabs, reopening a chosen recently closed tab, Delete Folder,
the sidebar menu, and closing a pinned tab unloads it.
Shared API: `browser_core::site::saves_mute`, `Store::{muted_sites, set_site_muted}`,
`browser_core::tabs::{custom_title, Model::return_url, Model::bookmark_all,
Model::folder_contents}`, `ClosedTabs::{recent, take}`; web view `set_muted` (NSH: `muted` prop).
macOS reference: `crates/app/src/browser/context.rs` (`tab_menu`, `sidebar_menu`, `folder_menu`),
`crates/app/src/tabs.rs`; Linux: `linux/src/browser/tab_actions.rs`, `linux/src/ui/panels.rs`.

- [x] Windows — same code in `crates/app`
- [x] Linux — `linux/src/browser/tab_actions.rs`, the Tab, Sidebar, Folder and History panels
- [ ] iOS — the `muted` prop in `mobile/ios` (`WKWebView` media muting) and the tab actions in the
  tab sheet of `mobile/app/src/ui/panels.rs`; the Mac layout's tab menu already has Return to
  Pinned URL and Set Pinned URL to Current Page
- [ ] Android — the `muted` prop in `TarnWebView` and the same tab actions in `mobile/app`

### Tab, accent and motion settings (2026-11-17)

What it does: "New tab opens" (command card or start page), "After closing a tab" (next or
previous), Touchpad gestures, the accent colour and Reduce motion, stored under the macOS keys.
Shared API: `browser_core::prefs` (`NEW_TAB_START_PAGE`, `CLOSE_SELECTS_PREVIOUS`, `GESTURES`,
`REDUCE_MOTION`, `accent_choice`, `accented`); `tarn_nsh_shared::motion::{set_reduced, reduced}`;
the Accent row in `tarn_nsh_shared::appearance` shows where `Host::accent` is true, the Reduce
motion row where `Host::motion` is.
macOS reference: `crates/app/src/settings.rs` (`appearance`, `tabs`), `crates/app/src/prefs.rs`.

- [x] Windows — same code in `crates/app`
- [x] Linux — `linux/src/ui/settings.rs`, `linux/src/ui.rs` (`new_tab`, `go`), `linux/src/browser/themes.rs`
- [ ] iOS — Reduce motion is done (`motion` in `ui/appearance.rs`, `motion::set_reduced` in
  `themes.rs`). Still open in `mobile/app`: `accent` in `ui/appearance.rs` and `prefs::accented`
  in `themes.rs`, `CLOSE_SELECTS_PREVIOUS` in `features.rs` (`close_neighbour`); new-tab and
  gesture rows where they apply
- [ ] Android — same as iOS

### Profile editor and space card (2026-11-17)

What it does: Create and Edit Profile (name, colour, first space, Shield level, search engine,
shared data), Delete Profile with its website data retired, the profile switcher with colour dots
and Manage Profiles, the Settings › your profile › Profiles list with the Developer badge, Delete Space…, the
space context menu (Rename, Edit Space, New Space, Delete), and switching to space 1–9 by key.
Shared API: `browser_core::profiles::{create, delete, deletable, profile_name, retired_stores,
set_retired}`; `browser_core::space_card::SpaceDraft` for the New/Edit Space card;
`Model::can_delete_space`, `Model::space_to_delete`.
macOS reference: `crates/app/src/profiles.rs`, `crates/app/src/spaces.rs`,
`crates/app/src/browser/context.rs` (`space_menu`, `delete_space`), `crates/app/src/menubar.rs`.

- [x] Windows — same code in `crates/app`
- [x] Linux — `linux/src/ui/profiles.rs`, `linux/src/browser/profiles.rs`
- [ ] iOS — `mobile/app` has the New/Edit Space sheets and creates profiles, but cannot edit or delete profiles and has no Delete Space; the store retirement needs the `WKWebsiteDataStore` removal macOS uses
- [ ] Android — same as iOS, retiring the profile's WebView data folder

### Group and folder icons (2026-11-17)

What it does: a tab group or folder can show one of 20 symbols or one emoji in place of its letter
or folder glyph ("Change Icon…" in its menu); Clean Up gives each group it makes its category's icon.
Shared API: `browser_core::icon::{SYMBOLS, parse, set_group, set_folder}`, `Group::icon`,
`Folder::icon`; Clean Up through `browser_core::cleanup::apply`.
macOS reference: `crates/app/src/sidebar.rs` (`chosen_icon`, `icon_picker`, `group_avatar`),
`crates/app/src/groups.rs` (`begin_icon`, `set_icon`), `crates/app/src/browser/context.rs` (`Cmd::ChangeIcon`).

- [x] Windows — same code in `crates/app`; no Emoji & Symbols button, since GPUI cannot open the Windows emoji panel
- [x] Linux — `linux/src/ui.rs` `folder_icon`, `linux/src/ui/panels.rs` `icon_choice`, `linux/src/ui/groups.rs` `badge` and the group panel
- [ ] iOS — the tablet Mac layout shows folder and group icons and has Change Icon… with the 20 symbols and an
  emoji field (`mobile/app/src/ui/mac/sidebar.rs`, `tarn_nsh_shared::sidebar::{chosen_icon, group_avatar}`); the phone and
  Touch layouts have no folders or tab groups yet
- [ ] Android — same as iOS

### Clean Up (2026-11-16, reworked 2026-11-17)

What it does: Tidy, on the rule above the loose tabs, sorts the space's loose tabs into tab groups by what each page
is (on this device: a known site decides, else host labels, path and title words), into the user's own
group when that group already holds two or more tabs of the same host and no other group does,
orders category groups and keeps tabs of one host together; Undo Sort in its toast puts the layout
back. It also archives tabs unused for longer than Settings › Browsing › Tabs allows.
Shared API: `browser_core::cleanup::{plan, apply, undo, category}`. `apply` and `undo` each run one
`Store::apply_layout` transaction; `plan` and `category` take no `Store`. Archiving goes through
`Model::archive_unused`.
macOS reference: `crates/app/src/browser/context.rs` (`clean_up_tabs`, `undo_sort`), `crates/app/src/toast.rs`
(`Action::UndoSort`), `crates/app/src/sidebar.rs` (`tidy`).

- [x] Windows — same code in `crates/app`
- [x] Linux — `linux/src/ui/chrome.rs` (`tidy`), `linux/src/ui/groups.rs` (group card and panel), `linux/src/browser/groups.rs` (`clean_up_tabs`, `undo_sort`, `ToastAction::UndoSort`), Settings › Browsing › Tabs in `linux/src/ui/settings.rs`
- [ ] iOS — the tablet Mac layout sorts by category with Undo Sort in its toast
  (`mobile/app/src/ui/mac/sidebar.rs`, `browser_core::sidebar::{clean_up, undo_sort}`); archiving unused tabs and the
  phone and Touch layouts are still missing
- [ ] Android — same as iOS

### Tile grid (2026-11-16)

What it does: the tiles above the pinned tabs arrange themselves: one row while they fit, then as
few rows as fit, filled evenly (six tiles in a 256 pt sidebar make 3 × 2); Add to Tiles and
Remove from Tiles in a tab's menu.
Shared API: `browser_core::tabs::tile_columns`, `browser_core::tabs::Model::tile_toggle`.
macOS reference: `crates/app/src/sidebar.rs` (`tiles`), `crates/app/src/browser/context.rs` (`Cmd::ToggleTile`).

- [x] Windows — same code in `crates/app`
- [x] Linux — `linux/src/ui.rs` (`tiles`), `linux/src/ui/panels.rs` (This Tab panel)
- [ ] iOS — the tablet Mac layout has pinned tabs and the tile grid with Add to Tiles and Remove from Tiles
  (`mobile/app/src/ui/mac/sidebar.rs`); the phone and Touch layouts' tab sheet in `mobile/app/src/ui/panels.rs`
  still shows every tab as a card
- [ ] Android — same as iOS

### YouTube ad script and Netflix visibility script (2026-11-15)

What it does: on YouTube the ad placements are stripped from the page's own data before the
player reads them (Settings › Protection, block YouTube ads); on Netflix the page always reports
itself visible, so playback does not pause when the window loses focus.
Shared API: `browser_core` `youtube_script` (the script the app builds), `engine::page_scripts::ALWAYS_VISIBLE`;
both run at document start in the page world, the YouTube one only where blocking is not paused
and never under Lockdown.
macOS reference: `crates/engine/src/data_store.rs` (`install_scripts`); Windows:
`crates/engine/src/chromium/view.rs` (`page_script_for`, `rescript`); Linux, whose web view loads
the bundle itself: `linux/src/webview/scripts.rs` (`apply_page_scripts`) with the script from
`filters::youtube_script` in `linux/src/webview/filters.rs` (`shield::youtube::script` of the
config `shield::groups::load` returns), switched by the `youtube` view prop.

- [x] Windows — Chromium `Page.addScriptToEvaluateOnNewDocument`
- [x] Linux — document-start page-world user script through WebKitGTK's user content manager in `linux/src/webview`
- [ ] iOS — page-world `WKUserScript` in `mobile/ios`
- [ ] Android — `WebViewCompat.addDocumentStartJavaScript` in `TarnWebView` (page world)

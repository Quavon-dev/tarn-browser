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

### Arrow keys in first-run setup (2026-12-05)

What it does: in first-run setup the arrow keys move between the looks, the tab placements and the
Shield levels and pick the one they land on, and Tab stays inside setup instead of reaching the
browser behind it.
Shared API: `browser_core::focus::arrow_choice`, and `browser_core::onboarding::tour::arrow_key`
for Left and Right on the looks.
Reference: `crates/app/src/onboarding.rs` (`arrow_keys`, `setup_tab`), `crates/app/src/onboarding/tour.rs`.

- [ ] Linux — the arrow keys move and pick (`nsh-shared/src/tour.rs`); keeping Tab inside setup needs NSH: nsh-base 0.5 has no inert or focus-scope prop, and `key_focus::is_stop` in `nsh-platform-linux` checks only a view's own `can_target` and visibility

### Stacked notifications (2026-12-04)

What it does: when several notifications are waiting, they stack with the newest in front and the
older ones peeking above it, smaller and dimmer; pointing at the stack spreads it and holds every
notification until the pointer leaves. Reduce Motion shows the stack without moving it.
Shared API: `browser_core::motion::{stacked, STACK_SHOWN}`, `browser_core::toast::behind` (which
notices stack); the queue of held notifications still lives in each shell (`crates/app/src/toast.rs`,
`linux/src/browser.rs` `toasts_waiting`, mobile `download_notices`) and belongs in `browser-core`.
Reference: `crates/app/src/toast.rs`, `linux/src/browser.rs`.

- [x] Linux
- [ ] iOS — only download notices stack (`notices_behind`); the other notices still replace one another
- [ ] Android — as iOS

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

### Saving a PDF shown in the page (2026-12-05)

What it does: a PDF opened as the page shows in the browser's viewer, and the viewer's save button
saves the document on screen into Downloads with no new request, under the per-tab download limit.
Shared API: `engine::downloads::pdf_name`.
Reference: `crates/engine/src/delegates.rs` (`save_shown_pdf`).

- [x] macOS
- [ ] Windows — not checked against Chromium's PDF viewer
- [ ] Linux — checked on Fedora 43 (WebKitGTK 2.54) and recorded in `docs/nsh-plan.md`; Debian, Ubuntu and Arch packages not yet checked; saved files are named `document.pdf`, not by `pdf_name`
- [x] iOS — a documented gap, `docs/mobile-plan.md`
- [x] Android — a documented gap, `docs/mobile-plan.md`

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
- [x] iOS — no change needed: iOS receives no web links
- [x] Android — no change needed: `Host.LINKS` holds links until the shell is active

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
- [x] Linux — Move Up and Move Down in the Library's Move to Folder editor
- [ ] iOS — pointer drag and Move Up and Move Down are done; a touch long-press drag needs NSH: nsh 0.5 `PanActivation` has no long-press start
- [ ] Android — as iOS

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
- [ ] Linux — the sidebar bookmarks exist; keeping the Library open on Ctrl-click needs NSH: nsh-base 0.5 `Button` drops the modifier keys of a press
- [x] iOS
- [x] Android — same code in `mobile/app`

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

- [x] macOS — `platform::haptics`, Haptics row in Appearance › Motion
- [ ] Windows — haptic touchpads through `Windows.Devices.Haptics`, with the same row
- [x] iOS
- [x] Android

### Check mark that confirms Copy Link and Bookmark (2026-12-03)

What it does: after Copy Link in the share menu, or bookmarking the shown tab from its button or
shortcut, the button's glyph turns into a check mark for a moment and then turns back; with Reduce
Motion the check mark appears without rising in.
Shared API: `browser_core::motion::CONFIRM` (how long the check mark stays).
Reference: `crates/app/src/share.rs` (`copied`), `crates/app/src/toolbar.rs` (`bookmark_button`),
`crates/app/src/library/browser_api.rs` (`bookmark_tab`, `bookmarked_at`).

- [x] macOS
- [x] Windows — same code in `crates/app`
- [x] Linux
- [ ] iOS — Copy Link in the tablet share menu is done; the Bookmark controls added since (Bookmark Tab) have no check mark yet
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

- [x] Linux
- [ ] iOS — NSH's file dialogs fail on iOS and Android, so this needs a folder-pick hook in the shared extensions pane and a copy of the folder tree, with the same validation
- [ ] Android — as iOS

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

### Sidebar row windowing (2026-11-28, fb7e0b29)

What it does: with hundreds of loose tabs the sidebar builds only the rows near the visible part of
the list and stands in spacers of their exact height for the rest, so scrolling stays smooth.
Shared API: `browser_core::sidebar::spans`, which turns row heights, the near range and a keep rule into rows
and spacers; the keep rule (the first, last, active, animating, renamed, dragged and keyboard-focused rows)
lives in `crates/app/src/sidebar.rs`.
Reference: `crates/app/src/sidebar.rs`.

- [x] Windows — same code in `crates/app`
- [ ] Linux — nsh-core 0.5 has `virtual_list` and scroll positions (`on_scroll`, `ScrollState`), so `browser_core::sidebar::spans` with spacers fits; still needed: measured heights for group and folder cards, a keep rule for leaving rows and keyboard order (`ROW_REFS`) for rows not built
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

### Inspector commands and docked Chromium DevTools (2026-11-26)

What it does: Show or Hide Inspector and Move Inspector to Other Side in the command palette; in a
Chromium tab DevTools docks beside the page.
Shared API: `browser_core::palette::Command::{ToggleInspector, MoveInspector}`,
`engine::WebView::{toggle_inspector, move_inspector}`, `engine::view_policy::dock`.
Reference: `crates/engine/src/chromium/view.rs` (`TarnBrowserViewDelegate`, `relayout`).

- [ ] Windows — DevTools still opens in a window of its own (`on_before_dev_tools_popup`); docking
  needs the inspector browser as a second child window placed by `relayout`
- [x] Linux — Show or Hide Inspector; Move Inspector to Other Side is a documented gap, `docs/nsh-plan.md`
- iOS and Android have no web inspector in the app.

### See-through window for the Glass design (2026-11-25)

What it does: with Settings › Appearance › Window › Style on Glass and See-through window on
(`browser_core::theme_library::SEE_THROUGH`, off by default), the window lets the desktop show
through behind the sidebar and toolbar, as far as text stays readable.
Shared API: `browser_core::theme_library::look` with the `Backing` the window can have.
Reference: `crates/app/src/themes.rs` (`window_background`), `linux/src/browser/themes.rs`.

- [ ] Windows — `crates/app/src/themes.rs` asks for `Backing::Opaque` off macOS; GPUI can give
  acrylic (`Blurred`), which needs trying over CEF views before the See-through window row, kept to
  macOS in `crates/app/src/settings/appearance.rs` (`design_rows`), shows there.
- [x] Android — without blur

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
- [x] iOS — a documented gap, `docs/mobile-plan.md`
- [x] Android — a documented gap, `docs/mobile-plan.md`

### Portable download (2026-11-24)

What it does: a download that runs without installing and keeps all its data in a `Data` folder
beside the executable, with a command-line install for the regular build.
Shared API: `browser_core::portable_dir` (a `tarn-portable` file beside the executable), used by
`browser_core::data_dir`; Windows only so far.
Reference: `.github/workflows/release.yml` (`windows` job, portable zip; `assets` job,
`install.ps1`), `crates/platform/src/updater/windows.rs` (portable updater), `packaging/homebrew/`.

- [ ] Linux — `portable_dir` is on for Linux and refuses a folder the user does not own or others can write; `single_instance` is keyed on the data folder; still missing: the release archive in `linux/packaging/build-all.sh` and how WebKitGTK 6 is bundled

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
- [ ] Linux — WebKitGTK's `AuthenticationRequest` gives no list of accepted issuers (webkit6 0.6.1), and keeping key files per profile would store private keys in Tarn's data folder; a file picked for each request stores nothing but needs a maintainers' decision
- [ ] iOS — an iOS app can use only certificates in its own keychain, so this needs a way to import one into Tarn first
- [ ] Android — `onReceivedClientCertRequest` with `KeyChain.choosePrivateKeyAlias`, only for the
  page's own site; `ClientCertRequest.proceed` makes WebView keep the choice for that host and port
  across the app, so per-profile and private-space behaviour needs `WebView.clearClientCertPreferences`,
  checked on a device

### Insert Snippet in the page's context menu (2026-11-22)

What it does: right-clicking (long-pressing) a text field on a page offers Insert Snippet…, which
opens the same snippet list as the command bar; macOS and Windows also take multi-line snippet text
on the Library's Snippets page, as the NSH pane does.
Shared API: `palette::Command::InsertSnippet`, `browser_core::snippets`; web view operation
`insert_text` / component `insertText`.
Reference: `crates/app/src/snippets.rs`, `linux/src/browser/snippets.rs`,
`nsh-shared/src/snippets.rs`.

- [ ] macOS — the menu entry is done for WebKit and Chromium (engine event `InsertSnippet`); a multi-line field for the text in `crates/app/src/library/snippets.rs` is still missing
- [ ] Windows — as macOS; type-checked, not run on Windows
- [x] Linux
- [x] iOS — shown when WebKit offers Cut, Paste or Select
- [x] Android

### New Private Window and New Burner Window from the Dock (2026-11-19)

What it does: the app icon's menu (Dock on macOS, jump list on Windows) opens a new window straight
into the private space or a burner tab.
Shared API: none beyond the existing private space and burner (`browser_core::tabs::Model::{private_space, open_burner}`).
Reference: `crates/app/src/lib.rs` (`set_dock_menu`), `crates/app/src/shared.rs` (`new_window_then`).

- [x] Windows — same code in `crates/app` (jump list)
- [x] Linux — desktop entry actions
- [ ] iOS — NSH 0.5's `SceneDelegate` handles no Home Screen quick action (`windowScene:performActionForShortcutItem:completionHandler:`, `UISceneConnectionOptions.shortcutItem`); needs an NSH change
- [x] Android — launcher shortcuts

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
- [ ] iOS — Mute Site is done (page script; not on Lockdown pages, a documented gap); the other tab actions in the phone and Touch tab sheet are still missing
- [ ] Android — as iOS

### Group and folder icons (2026-11-17)

What it does: a tab group or folder can show one of 20 symbols or one emoji in place of its letter
or folder glyph ("Change Icon…" in its menu); Clean Up gives each group it makes its category's icon.
Shared API: `browser_core::icon::{SYMBOLS, parse, set_group, set_folder}`, `Group::icon`,
`Folder::icon`; Clean Up through `browser_core::cleanup::apply`.
macOS reference: `crates/app/src/sidebar.rs` (`chosen_icon`, `icon_picker`, `group_avatar`),
`crates/app/src/groups.rs` (`begin_icon`, `set_icon`), `crates/app/src/browser/context.rs` (`Cmd::ChangeIcon`).

- [x] Windows — same code in `crates/app`; no Emoji & Symbols button, since GPUI cannot open the Windows emoji panel
- [x] Linux — `linux/src/ui.rs` `folder_icon`, `linux/src/ui/panels.rs` `icon_choice`, `linux/src/ui/groups.rs` `badge` and the group panel
- [ ] iOS — the tablet layout has them; the phone and Touch layouts have no folders or tab groups yet
- [ ] Android — as iOS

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
- [ ] iOS — archiving unused tabs and its setting are done; the phone and Touch layouts are still missing
- [ ] Android — as iOS

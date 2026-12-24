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

### Bookmarks bar (2026-12-24)

What it does: an optional bar above the page with the profile's top-level bookmarks and folders,
with context menus and drag and drop. Off by default.
Shared API: `browser_core::prefs::BOOKMARK_BAR`, `browser_core::bookmarks::{bar_items, bar_hidden,
opening, Doomed, Clip, save, accepts_url, drop_bookmark}`.
Reference: `crates/app/src/sidebar.rs` (`bookmark_bar`, `bookmark_drag`), `crates/app/src/bar.rs`,
`crates/app/src/browser/context.rs` (`bar_menu`), `linux/src/ui/chrome.rs` (`bookmark_bar`).

- [x] macOS
- [x] Windows
- [ ] Linux — the bar shows and opens; context menus, drag and drop, editing in place and the count of hidden items are missing in `linux/src/ui/chrome.rs`
- [ ] iOS — `mobile/app/src/ui`; offer `Action::ToggleBookmarkBar` in `mobile/app/src/ui/mac/input.rs` on the iPad Mac layout
- [ ] Android — the same in `mobile/app/src/ui`

### Bookmark manager (2026-12-24)

What it does: a manager for folders and bookmarks with search, multi-select, sort, bulk move and
delete, and "Move Imported Toolbar to Top".
Shared API: `browser_core::bookmarks::{listed, folder_rows, shown_url, opening, Doomed, move_many,
drop_many, sort_folder, imported_toolbars, restore_toolbar}`.
Reference: `crates/app/src/manager.rs`, `crates/app/src/bar.rs` (`ask_delete`, `open_marks`).

- [x] macOS
- [x] Windows
- [ ] Linux — the Library has folders, search, rename, delete and move one at a time; multi-select, sort, bulk move and delete and the imported toolbar are missing in `linux/src/ui/library.rs`
- [ ] iOS — the same is missing in `mobile/app/src/ui/bookmarks.rs`, which renames, moves and deletes one at a time
- [ ] Android — the same in `mobile/app/src/ui/bookmarks.rs`

### Bookmarks HTML import and export (2026-12-24)

What it does: bookmarks come in from, and go out to, the HTML file other browsers read and write.
Shared API: `browser_core::bookmark_html::{read, save, Export}`,
`browser_core::Core::{import_target, import_html, export_bookmarks}`.
Reference: `crates/app/src/manager.rs` (`import_html`, `export_html`).

- [x] macOS
- [x] Windows
- [ ] Linux — file choosers in `linux/src/ui/library.rs`
- [ ] iOS — the document picker, from `mobile/app/src/ui/bookmarks.rs`
- [ ] Android — the Storage Access Framework, from `mobile/app/src/ui/bookmarks.rs`

### Hide Toolbar (2026-12-10)

What it does: with the address field above the page and the sidebar shown, the bar above the page
stays hidden and comes back while the pointer is at the window's top edge or the address field is
open. Off by default.
Shared API: `browser_core::prefs::HIDE_TOOLBAR`, `browser_core::hover::top_bar`,
`browser_core::palette::Command::HideToolbar`.
Reference: `crates/app/src/toolbar.rs` (`toolbar_hides`, `toolbar_hidden`), `crates/app/src/peek.rs` (`toolbar_pointer`).

- [x] macOS
- [x] Windows
- [ ] Linux — fold the bar in `linux/src/ui` while the switch is on and offer the palette command in `linux/src/ui/tools.rs`
- [ ] iOS — the iPad Mac layout's toolbar in `mobile/app/src/ui/mac/toolbar.rs`, with a pointer at the top edge
- [ ] Android — the same in `mobile/app/src/ui/mac/toolbar.rs`

### Dragging a finished download out of the downloads list (2026-12-07)

What it does: a finished download whose file is still there can be dragged from the downloads list
to Finder, Explorer or another app, which gets a copy; the file stays where it is.
Shared API: `browser_core::library::draggable` (which rows), `platform::file_drag::drag_file`
(the drag itself, from the native window `engine::native_window` returns).
Reference: `crates/app/src/downloads.rs` (`row`), `crates/platform/src/file_drag.rs`.

- [x] macOS
- [ ] Windows — `platform::file_drag::drag_file` returns `false`; it needs an OLE drag source (`DoDragDrop` with an `IDataObject` of the file's shell item and an `IDropSource`), which `windows-sys` in `crates/platform` does not wrap
- [ ] Linux — NSH 0.5.0 has file drop events but no drag source and no handle to a view's GTK widget, so a `gtk::DragSource` has nothing to attach to; the downloads list is `linux/src/ui/panels.rs`
- [ ] iOS — a `UIDragInteraction` on the downloads row in `mobile/ios`, handing the file's `NSItemProvider`; NSH 0.5.0 has no drag source
- [ ] Android — `View.startDragAndDrop` with a `ClipData` of the file's content URI in `mobile/android/host`; NSH 0.5.0 has no drag source

### Arrow keys in first-run setup (2026-12-05)

What it does: in first-run setup the arrow keys move between the looks, the tab placements and the
Shield levels and pick the one they land on, and Tab stays inside setup instead of reaching the
browser behind it.
Shared API: `browser_core::focus::arrow_choice`, and `browser_core::onboarding::tour::arrow_key`
for Left and Right on the looks.
Reference: `crates/app/src/onboarding.rs` (`arrow_keys`, `setup_tab`), `crates/app/src/onboarding/tour.rs`.

- [ ] Linux — the arrow keys move and pick (`nsh-shared/src/tour.rs`); keeping Tab inside setup needs NSH: nsh-base 0.5 has no inert or focus-scope prop, and `key_focus::is_stop` in `nsh-platform-linux` checks only a view's own `can_target` and visibility

### Saving a PDF shown in the page (2026-12-05)

What it does: a PDF opened as the page shows in the browser's viewer, and the viewer's save button
saves the document on screen into Downloads with no new request, under the per-tab download limit.
Shared API: `engine::downloads::pdf_name`.
Reference: `crates/engine/src/delegates.rs` (`save_shown_pdf`).

- [x] macOS
- [ ] Windows — not checked against Chromium's PDF viewer
- [x] Linux — saves and names the file on Fedora 43, Debian 13, Ubuntu 26.04 and Arch, recorded in `docs/nsh-plan.md`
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
- [ ] iOS — completes only after a character typed at the end, as Linux: NSH's `onChangeText` carries no caret or edit kind, and `onPaste` has side effects on iOS and arrives late on Linux; needs the caret or edit kind with `onChangeText` in NSH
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
- [ ] iOS — Open in Tarn of the mini window moves its live page; Open in Tab of a link peek (`mobile/app/src/link_peek.rs`, `peek_to_tab`) loads the page again, so a peeked page's dialog is declined instead of moving to a tab with it; the `TarnWebView` inner could be re-keyed to the new tab's component
- [ ] Android — Open in Tarn of the mini window adopts its live page and history; Open in Tab of a link peek loads the page again, as on iOS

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

### Haptics on desktop trackpads (2026-12-03)

What it does: a haptic trackpad answers a toggle, a closed tab, Reload, a copy or a rejected
address with a tap, as iOS and Android do; Settings › Appearance › Haptics switches it off.
Shared API: `browser_core::haptics` (events and their kind), `browser_core::prefs::HAPTICS`.
Reference: `nsh-shared/src/haptics.rs`, the `play` call sites in `mobile/app/src/ui`.

- [x] macOS — `platform::haptics`, Haptics row in Appearance › Motion
- [ ] Windows — haptic touchpads through `Windows.Devices.Haptics`, with the same row
- [x] iOS
- [x] Android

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

### A worker background for extensions (2026-12-03)

What it does: an extension whose manifest asks for a background service worker gets one, rather than
a hidden page. Everything else S18 lists for extensions, subframe scripts included, is done (Linux
runs scripts in the top frame only, `docs/nsh-plan.md`).
Shared API: `browser_core::tarn_ext::manifest` (the background), `engine::tarn_ext`.
Reference: the hidden-page background every client runs today.

- [ ] macOS
- [ ] Windows
- [ ] Linux
- [ ] iOS
- [ ] Android

The worker background stays open on every client for a reason S18 turns on: Shield and an install's
rule lists do not see a service worker's requests on Android (`docs/mobile-plan.md`, "WebSocket and
service-worker requests are not seen") and on Windows they follow the first opener's profile
(`docs/windows-plan.md`), so a worker would reach the network outside the install's rules. It runs as
a hidden page of the install until an engine can bring a worker's requests under the same rules.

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

### Ask by voice (2026-12-07)

What it does: holding the assistant's microphone button records a question, recognised on the
device only and put into the question field; nothing is sent until Send, never in a private space,
a burner tab or on a Lockdown page (threat model S41).
Shared API: `browser_core::voice::Voice`, `engine::listen::{listen, stop, Heard}`; NSH clients
`assistant::Host::{listens, listen, stop_listening}`.
Reference: `crates/app/src/assistant.rs`, `crates/engine/src/listen.rs`, `mobile/ios/src/system.rs`.

- [x] macOS
- [ ] Windows — an offline recogniser (SAPI dictation) behind `engine::listen`
- [x] Linux — a documented gap, `docs/nsh-plan.md` §6
- [x] iOS
- [ ] Android — `createOnDeviceSpeechRecognizer` (API 31+) needs the `RECORD_AUDIO` permission, which
  Tarn does not hold; it would also let pages the user allows use the microphone, so a maintainer
  decides first (hard rule 7)

### Installed browser icons in first-run setup on Windows (2026-11-29)

What it does: the "Where are you coming from?" tiles show the icon of each browser installed on
the device instead of a letter.
Shared API: `browser_core::onboarding::Source::mac_bundles`; Windows needs its own app ids.
Reference: `crates/app/src/onboarding.rs` (`installed_icons`), `engine::app_icon_png` (macOS).

- [ ] Windows — `engine::app_icon_png` in `crates/engine/src/host_windows.rs` returns `None`; it
  needs the browsers' registered executables (`StartMenuInternet`) and their icons

### End a stuck page process on Windows and with Chromium on macOS (2026-11-28, 35d20ac2)

What it does: a page process that keeps running a loop after its tab closed or slept is ended after
ten seconds, so it stops using a processor core.
Shared API: `engine::lifecycle::{stuck, STUCK_WAIT}`.
Reference: `crates/app/src/memory.rs` (`end_stray_process`), `crates/platform/src/memory.rs`
(`started`, `executable`, `kill`) on macOS.

- [ ] Windows — `end_stray_process` is a no-op: not verified whether CEF ends a looping renderer once its
  browser closes. If it does not, apply the macOS rule to the renderer (Chromium's `--type=renderer` process of
  `tarn.exe`) and add `started`, `executable` and `kill` for Windows to `platform::memory`
- [x] macOS with Chromium — CEF ends a looping renderer within about two seconds of its tab closing,
  also with another Chromium tab open; Tarn's check also ends `tarn Helper (Renderer)` as a fallback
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
private spaces (Use My Tabs); per-site approval (or Allow All for one session), no extensions, passkeys or history in the agent's
window, a bar with Stop on every tab the agent controls (threat model S22, S31).
Shared API: `browser_core::agent::{Mode, SETTING_PROFILE, SETTING_TABS, DETAIL_PROFILE,
DETAIL_TABS, web_site}`, `control::Ctx::{profile_on, profile, tabs_on, yours}`, `control::Effect::Switch`,
`control::Choice::{Profile, Tabs}`, `tabs::Model::open_agent_in`, `engine::Features`.
Reference: `crates/app/src/agent.rs`, `crates/app/src/settings/ai.rs`.

- [ ] Windows — `crates/app/src/agent.rs` `SIGNED_IN` keeps both modes off: a CEF view cannot
  turn passkeys off (`engine::WebView::set_passkeys` does nothing there), so WebAuthn must be
  refused per view before the modes can be offered. The same holds for Chromium tabs on macOS,
  which Use My Tabs refuses and an agent's window never uses.
- [x] Linux — `linux/src/ui/agent.rs`; a tab the agent used opens no pop-ups, Ctrl-click tabs or link peeks
- [x] iOS — a documented gap, `docs/mobile-plan.md`
- [x] Android — a documented gap, `docs/mobile-plan.md`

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
- [x] Android — the system `KeyChain` picker, a pick kept per saved profile, host and port until
  Tarn quits, asked each time in private and burner tabs

### New Private Window and New Burner Window from the Dock (2026-11-19)

What it does: the app icon's menu (Dock on macOS, jump list on Windows) opens a new window straight
into the private space or a burner tab.
Shared API: none beyond the existing private space and burner (`browser_core::tabs::Model::{private_space, open_burner}`).
Reference: `crates/app/src/lib.rs` (`set_dock_menu`), `crates/app/src/shared.rs` (`new_window_then`).

- [x] Windows — same code in `crates/app` (jump list)
- [x] Linux — desktop entry actions
- [ ] iOS — NSH 0.5's `SceneDelegate` handles no Home Screen quick action (`windowScene:performActionForShortcutItem:completionHandler:`, `UISceneConnectionOptions.shortcutItem`); needs an NSH change
- [x] Android — launcher shortcuts


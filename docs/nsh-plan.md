# Linux and mobile on Native Shell (NSH)

Status: Android has left this plan for a native Kotlin shell (`docs/mobile-plan.md` §1); what is said about it here records how it began. P0 embedding checks done for items 1–3. P2 (Linux app) built, checked in Docker only (see P2). Still open: a real Linux desktop and HiDPI, an iOS device, IME, screen readers and the tab-list performance. GPUI stays the shell on macOS and Windows. Linux, iOS and
Android get one shared shell built on [Native Shell](https://nsh.dev/) (`longbridge/nsh`, Apache-2.0,
pre-1.0). Each platform uses the system web engine, so the vendor or the distribution patches it,
never us. This plan covers Linux and mobile only; macOS and Windows are out of scope except for the
shared core in §3. Issue #2 (Linux) resumes under this plan.

## 1. Why NSH

| Need | How NSH meets it |
|---|---|
| One UI codebase for Linux, iOS and Android, in Rust | NSH renders with the platform's own widgets: GTK 4 on Linux, UIKit on iOS, Android views. Layout runs in Rust (Taffy). Rust apps include no JavaScript engine. |
| The system web engine inside the shell | Web views are native widgets in the NSH tree. On Linux this lets WebKitGTK sit beside the shell UI, which GPUI could not do (issue #2 tests). |
| Native text input, IME and accessibility | "Text input, selection, input methods and accessibility come from the system." |
| Footprint | NSH's own hello world is 12–16 MB with about 14–19 MB of memory at rest. The P0 builds came out larger: a 35 MB Linux binary, a 48 MB iOS app and a 46 MB APK (of which `libnsh.so` is 39 MB). Tarn's current GPUI binary is 10.8 MB. Reducing this means trimming NSH features (P1). |

Accepted costs:
- **Pre-1.0:** the API changes between releases. NSH is pinned to an exact version and moved forward deliberately.
- **No drawing over the page:** web views are drawn "above everything NSH draws", so overlays hide or shrink the page, as on macOS today.
- **Thin built-in web view:** NSH's `WebView` is too thin for Tarn, so Tarn ships its own web-view component (§4).

## 2. Constraints that do not change

- **iOS:** browsers must use WebKit (`WKWebView`), except under BrowserEngineKit in the EU, which is out of scope.
- **Android:** the system WebView, updated by Google through the Play Store. No bundled Chromium or Gecko.
- **Linux:** the distribution's **WebKitGTK 6.0** (GTK 4 API), patched on Fedora, Debian, Ubuntu and Arch (checked 2026-11-13). Shipped only as distribution packages (`.deb`, `.rpm`, AUR); no Flatpak or AppImage, so we never ship WebKit ourselves.
- **Threat model:** every mitigation in `docs/threat-model.md` must hold on each new platform, or the gap is listed in §9.

## 3. Architecture

```
crates/
  store, shield, sync, devkit, ai   unchanged, shared by every shell
  engine-core     (new) platform-neutral engine logic: nav_policy, content_rules, downloads,
                  lifecycle, events, prompt_kind, burst, scripts
  browser-core    (new) the browser model without UI: profiles, spaces, tabs, folders, groups,
                  history, Shield levels and overrides, filter lists, downloads list, prompts
                  queue, commands. Exposes state plus actions; no GPUI and no NSH types.
  engine          macOS and Windows backends (GPUI hosts), depends on engine-core
  app             GPUI shell for macOS and Windows, moved onto browser-core step by step
  nsh-app   (new) NSH shell: phone, tablet and Linux desktop layouts over browser-core
  nsh-webview (new) Tarn's web-view component for NSH, one backend per platform (§4)
```

- **`engine-core`:** `content_rules` (the platform-neutral evaluator of WebKit content-blocker JSON,
  used on Android) is in `crates/engine`. Bursts, page scripts and the prompt model are shared through
  `engine::view_policy`, `engine::page_scripts` and `browser_core::prompts`.
- **`browser-core`:** the interface, the rule for new code and the timing are in `docs/shared-core.md`.
  - **Interface:** shells reach the web view through one contract, the method set of
    `engine::WebView` plus `engine::Event`, and `tarn.webview` follows it.
  - **Timing:** `browser-core` holds the app-level state that used to live in the per-window
    `Browser`; it was not a separate extraction from `crates/app`.
- **NSH integration:**
  - `nsh-app` uses NSH's Rust API, not TSX, so no QuickJS.
  - Heavy work (store, sync, filter-list conversion) stays off NSH's engine thread, because NSH
    warns that heavy synchronous work blocks the host UI thread.

## 4. Tarn web-view component (`nsh-webview`)

One NSH native component, registered by the host, with the same contract as `engine::WebView` today:
- **Commands:** load, back and forward, reload, stop, zoom, find, mute, snapshot, print or PDF.
- **Events:** the `engine::Event` set.
- **Shell scripts:** run in an isolated script world.

All three backends call the same `nav_policy::decide` and `level_action`.

| | iOS | Android | Linux |
|---|---|---|---|
| **View** | `WKWebView` (Swift wrapper or objc2). Most of `crates/engine`'s macOS WebKit code carries over; AppKit parts are replaced by UIKit. | `android.webkit.WebView` in a Kotlin component, called from Rust over JNI | `WebKitWebView` (WebKitGTK 6.0) as a GTK 4 widget |
| **Profiles** | `WKWebsiteDataStore(forIdentifier:)` per profile (iOS 17+) | `androidx.webkit` `ProfileStore`, one profile per Tarn profile (needs the multi-profile feature; to verify) | One `WebKitNetworkSession` per profile, with its own data and cache directories |
| **Private space** | `nonPersistent()` data store | A separate `:private` process with its own WebView data folder (`ProcessGlobalConfig.setDirectoryBasePaths`, a new random folder per session). The folder is deleted when the private space closes and swept at every launch (see §9) | An ephemeral `WebKitNetworkSession`, which keeps nothing on disk |
| **Shield** | `WKContentRuleList`, unchanged | `shouldInterceptRequest` with `engine-core::content_rules`, which needs a literal prefilter first (§6) | `WebKitUserContentFilterStore`, which takes the same JSON as on macOS |
| **Navigation policy** | `WKNavigationDelegate` (shared code) | `shouldOverrideUrlLoading` and `onCreateWindow` | `decide-policy` signal |
| **Dialogs and permissions** | `WKUIDelegate` | `WebChromeClient` (`onJsAlert`, `onPermissionRequest`, …) | `script-dialog` and `permission-request` signals |
| **HTTP sign-in and TLS** | delegate challenge, default trust | `onReceivedHttpAuthRequest`; `onReceivedSslError` always cancels | `authenticate` signal; TLS errors always fail; the certificate error page shows the certificate |
| **Downloads** | `WKDownload` into the app container, shared through the Files app | `DownloadManager` or a stream to app storage | `download-started`; name sanitising and quarantine attribute (`user.xdg.origin.url`) |
| **Extensions** | `WKWebExtensionController` if available on iOS (to verify); otherwise none | None | Tarn's extension runtime (`browser_core::tarn_ext`, see below), which runs Chrome Manifest V3 packages within its supported subset |

### Tarn extensions on Linux

Linux runs Chrome Manifest V3 extensions within the subset `tarn_ext::manifest` accepts (the
`browser_specific_settings.tarn.runtime: 1` key is optional) on the shared runtime in
`browser_core::tarn_ext`; the shell only carries out its decisions. WebKitGTK has no extension
system of its own, so every package goes to the runtime and one outside the subset is refused when
added, with the key named.

- **Install, consent, enable, every-site, remove:** Settings › Extensions & AI, the shared pane
  `tarn_nsh_shared::extensions` (file, GitHub repository, official catalog). A changed install
  reloads the profile's runtime (`linux/webkit/src/extensions`).
- **Content scripts and CSS:** `webkit_user_script_new_for_world` and
  `webkit_user_style_sheet_new_for_world` in the world `tarn-ext-<install id>`. WebKitGTK user
  content is pattern based: a view holds each frame's document at its response decision
  (`decide-policy`, response, the final address after redirects) until the core's gate has
  answered, and gives each approved script an allow-list of exactly that document's address,
  query included, which a later answer for the same address takes away again. Nothing the gate
  did not return is injected, a main-frame load clears the earlier answers and drops the documents
  still held for the page before (a late answer for them allows nothing), a view that goes while
  it waits ignores the held document, and a document whose question cannot reach the shell loads
  with nothing allowed at its address. The site prompt is raised for the main frame only.
- **Threads:** NSH runs the shell on its `nsh-engine` thread and WebKitGTK on the GTK main
  thread. The runtime lives on the shell thread (`linux/webkit/src/extensions`); it hands owned copies
  to the GTK thread through the default main context (`glib::MainContext::spawn`): each
  persistent store's worlds and rule lists, replies, and extension pages to make, post to or
  close. The views send frame questions and page messages back over a channel the shell thread
  drains; a tab's messages arrive as the view's `extensionMessage` event. Tested with the runtime
  on its own thread in `linux/webkit/src/ext_display_tests.rs`.
- **Messages:** a script message handler registered for that world only
  (`webkit_user_content_manager_register_script_message_handler(name, world)`), so the page's
  main world cannot post; replies are evaluated in the same world.
- **Extension pages:** `tarn-extension://` registered on the web context
  (`webkit_web_context_register_uri_scheme`, secure and display-isolated). The handler serves the
  core's `Resources` with their CSP only to the extension's own page views; any other requester,
  web pages included, gets 403. Background pages are hidden views in the profile's network session
  with its Shield rules, started on demand and stopped after 30 s idle; the popup is shown under
  the toolbar. Page views may only navigate within their own origin.
- **Network rules:** each install's rule list compiles through `WebKitUserContentFilterStore`
  into the tab's content manager, for the hosts it holds a grant for.
- **Context menu:** the shell keeps each tab's `Runtime::page_menu` as the view's `extensionMenu`
  prop and redraws it when an install's items change; the `context-menu` signal lists
  `PageMenu::entries` after WebKit's entries, a submenu per extension. Gap: WebKitGTK's hit test
  names no frame and does not tell audio from video, so `frame` items never show and audio counts
  as video; it reads no selection as the menu opens, so `%s` in a title stays empty and the text is
  read in Tarn's world once an entry is chosen.
- **Commands:** command bar rows, and each suggested key bound after Tarn's own keys unless Tarn
  or the desktop uses it (`shortcuts::extension_key`).
- **Not in private spaces, burner tabs or Lockdown.** Files are hash-checked before every load; a
  changed install is turned off and its site grants are dropped.

Gaps, with their reason:

- **Certificate exceptions.** Linux shows the certificate error page and its certificate viewer but
  offers no way through yet (`docs/port-backlog.md`). WebKitGTK (pinned `webkit6` 0.6.1) accepts the
  exact certificate for a host in one network session (`NetworkSession::allow_tls_certificate_for_host`),
  and Tarn keeps one session per profile and a separate one for the private space, so profile scope
  and never in a private space are possible. The gap is the rest of hard rule 7's exception: the call
  names no port, so an exception would hold on every port of the host, and nothing withdraws it, so a
  removed exception holds until the profile's session is replaced or Tarn quits.

- **Store links in frames.** WebKitGTK's navigation policy decision names no frame: the pinned
  `webkit6` 0.6.1 `NavigationAction` has only `frame_name`, the target name a page may give, and
  no main-frame flag. So the user's own click (with a gesture) on an install link inside a frame
  also opens the consent for that catalog id, from either store. Frames a page loads and script navigations without
  a gesture never do (`linux/webkit/src/display_tests.rs`), and the consent still shows only
  Tarn's verified catalog entry and waits for the user.

- **Messaging from subframes.** WebKitGTK gives the UI process no frame for a script message:
  in WebKitGTK 2.54.2 (Fedora 43, checked 2026-11-16) and the pinned `webkit6` 0.6.1,
  `script-message-received` carries only the value and `script-message-with-reply-received` adds
  only a `WebKitScriptMessageReply` (a return value or an error), and `WebKit-6.0.gir` has no
  `WebKitFrame`. `WebKitFrame` and per-frame script worlds exist only in
  `WebKitWebProcessExtension-6.0`, a shared library loaded into the web process, which needs
  bindings `webkit6` 0.6.1 does not have; `webkit_web_view_evaluate_javascript` reaches only the
  main frame. A frame named in the message body would make the body the sender's identity,
  which the contract forbids (`docs/shared-core.md` §1). So the shim's transport is set up only
  in the top frame: content scripts with `all_frames` run (JS and CSS) in a subframe only when
  the gate grants that frame's own host, but their `chrome.runtime` and `chrome.storage` calls
  reject with "The message could not be sent." and `tabs.sendMessage` reaches only the main
  frame (`linux/webkit/src/ext_display_tests.rs`, cross-site frame test). For the same reason
  `scripting.executeScript`, `insertCSS` and `removeCSS` run only in the top frame: a call that
  names only subframes runs nothing and fails, and `allFrames` reaches the top frame alone. The world's message
  handler itself is registered for the whole view, so the main frame's transport makes a random
  token per document, posts it first and prefixes every message with it; the shell takes the
  first token after each main-frame commit and drops any message without it, so a subframe's
  world posting through `window.webkit.messageHandlers` is not heard. A page the back/forward
  cache restores (a commit with no response of its own) keeps the tokens its document drew,
  remembered under the history item it left from (also one it made with `pushState` or a
  fragment) while the item is in the list. Messaging from subframes
  needs a web-process extension.
- **An opened file's subresources.** macOS WebKit, Chromium, iOS and Android let a page opened with
  Open File load `file:` subresources only from its own folder (`nav_policy::file_subresource_allowed`,
  WebKit's read-access grant). WebKitGTK's UI process sees only navigations, not subresource
  requests (`send-request` exists only in `WebKitWebProcessExtension-6.0`, which the pinned
  `webkit6` 0.6.1 cannot load), so on Linux such a page may load other local files the web
  process's sandbox lets it read as images or styles. Scripts still cannot read them (file pages
  have no file access from file URLs), and a page's own navigation to a `file:` URL is blocked.
- **`document_idle`** runs at document end: WebKitGTK user scripts have only start and end.

## 5. Platform pieces outside the web view

| | iOS | Android | Linux |
|---|---|---|---|
| **Secrets** (API token, sync key) | Keychain | Android Keystore | Secret Service (libsecret) |
| **Data directory** | App container | App-private storage | `$XDG_DATA_HOME/tarn`, mode `0700` |
| **Default browser** | `com.apple.developer.web-browser` entitlement | `ROLE_BROWSER` via `RoleManager` | `.desktop` file, set through GIO as the XDG default (`mimeapps.list`) for http, https and HTML; Settings › your profile offers Make Default when the installed `de.quavon.tarn.desktop` is not the default. Gap: not in the Flatpak, whose sandbox keeps its own `mimeapps.list` and no portal sets the default browser |
| **App icon choice** (Settings › Appearance › Logo) | `setAlternateIconName`; not built yet, as NSH's packager cannot declare the alternate icon (`docs/port-backlog.md`) | A launcher `activity-alias` per icon, switched with `PackageManager` once the user leaves Tarn; launchers built on Launcher3 (Pixel, AOSP) remove a home-screen shortcut to the entry that goes, so the user places Tarn there again | The window icon through GTK, where the desktop shows one (X11, KDE Plasma). Gap: the launcher, and GNOME on Wayland, take the icon from the installed `de.quavon.tarn.desktop`, which is system-wide, so a per-user choice cannot change it |
| **Updates** | App Store | Play Store, plus a signed APK on GitHub | Distribution packages; engine updates come from the distribution |
| **Nightly channel** | Gap: the App Store installs only what Apple reviewed; nightlies go to TestFlight's external `Nightly` group | Gap: the Play Store decides which build installs; nightlies go to its open testing track | Gap: the package manager installs from the repositories the user added; `linux-repo.yml` publishes releases only |
| **System share** (share menu More…) | `UIActivityViewController` | `ACTION_SEND` chooser | Gap: Linux desktops have no system share sheet: xdg-desktop-portal has no share portal, and neither GTK 4 nor NSH has a share API, so the share menu leaves More… out |
| **Haptics** (Settings › Appearance › Haptics, on by default) | UIKit feedback generators through NSH's `haptic` | The view's haptic feedback through NSH's `haptic` | Gap: Linux desktops have no haptic engine for the screen or pointer, and NSH's `haptic` does nothing there, so Settings shows no Haptics switch |
| **Claude Code and Codex CLI bridge** | Gap: an app cannot start a program the user installed (`docs/mobile-plan.md`) | Gap: as on iOS | `/usr/bin/tarn-cli-bridge` beside `tarn` in the deb, rpm and Arch packages, started as a child with pipes. Gap: not in the Flatpak, whose sandbox cannot start a program outside it |
| **Sync** (M9) | Built: a folder picked in Files, kept through a security-scoped bookmark, key in the Keychain | Built: a Storage Access Framework tree with a persisted grant, key in the Keystore. Gap: a documents provider that cannot rename gets the file overwritten in place instead of replaced whole (threat model S19) | Built: folder dialog, `browser_core::sync`, key in the Secret Service |

## 6. Phases

Each phase ends with an exit check, run on real devices where the platform needs one.

**P0: embedding checks, 2 weeks.**
1. **Linux:**
   - an NSH window with a `WebKitWebView` (WebKitGTK 6.0) next to NSH widgets: typing, focus moving between page and shell, resizing, HiDPI;
   - in Docker and on one real Wayland and one X11 desktop;
   - check that NSH works with WebKitGTK 6.0, since its docs mention 4.1.
2. **iOS:** a custom NSH component wrapping `WKWebView` with a content rule list and a navigation delegate, in the simulator and on a device.
3. **Android:** a custom component wrapping `WebView`, with `shouldInterceptRequest` calling `content_rules`, and `ProfileStore` with two profiles.
4. **Text input and accessibility:** Japanese IME and dead keys in the address field on all three; VoiceOver and TalkBack reach the tab list.
5. **Real UI:** the tab list and address bar in NSH on phone and Linux. Measure frame time while scrolling 500 tabs, plus cold start and memory.

**P1: shared core.** `browser-core` (`docs/shared-core.md` §3), plus what only the NSH shells need.
- Add the literal prefilter and a benchmark to `content_rules`, or use the planned
  `shield::matcher`, for Android.
- Exit: the existing tests pass, one macOS window behaves as before, and
  `browser-core` has its own tests for tab, space and profile behaviour.

**P2: Linux app.**
- `nsh-app` desktop layout:
  - sidebar with spaces, tabs and folders;
  - address field and command bar;
  - Shield levels and site overrides;
  - private space;
  - settings, history and downloads.
- Packages: `.deb`, `.rpm` and AUR that depend on the distribution's `webkitgtk-6.0`.
- CI: a Linux job builds `nsh-app` and runs the tests.
- Exit: the acceptance checks from #2 pass on current Fedora, Debian 13, Ubuntu 26.04 and Arch.

*Status:* built in `linux/` (crate `tarn-linux`, its own workspace;
`linux/README.md`). Exit checks ran in Docker under Xvfb only (`linux/evidence/README.md`); every
check passed there except the camera prompt (no device) and the AT-SPI role of the NSH address
field (NSH gap, see P0). Not verified: a real Wayland or X11 desktop, HiDPI, a composed IME, a
screen reader (Orca has not been run against Tarn; only the AT-SPI tree was read), window position on restore (GTK 4 leaves it to the window manager), and the
filter-list download against the published feed (the daily update uses `shield::update`, as on macOS;
tests use a test-signed bundle and no network).
- **Web view:** `tarn.webview` implements contract v2 for WebKitGTK 6.0, with three Linux additions
  documented in `linux/README.md`: `levels["*"]` carries the profile's level, a `lists` prop, and
  `download` events with `url` and `quarantined`. HTTPS-only is checked at navigation time on any
  port. WebKitGTK does not say whether a navigation targets the main frame, so JavaScript is never
  switched per navigation: a clicked link into a site with JavaScript off gets a rebuilt view, and
  each main-frame commit is checked again. Dialogs and permission requests from a cross-origin
  frame show the top page's origin, because WebKitGTK gives no frame origin.
- **Packages:** `.deb` (Debian 13, Ubuntu 26.04), `.rpm` (Fedora 43) and an AUR `PKGBUILD`, each
  depending on the distribution's WebKitGTK 6.0 (`linux/packaging/`). Each was built in a clean
  container of its distribution and installed and started in another (Debian 13, Ubuntu 26.04
  and Fedora 43 on arm64, Arch on emulated x86_64; `linux/evidence/README.md`). Not built:
  amd64 `.deb`/`.rpm`. The `PKGBUILD` checksum is `SKIP` until the `v0.1.0` tag exists.
- **Portable download:** `tarn-<version>-linux-<arch>.tar.gz` (`build-all.sh portable`, built in
  Debian 13 so its glibc floor is the oldest of the supported distributions) holds `tarn`,
  `tarn-cli-bridge`, the `tarn-portable` marker and the licences. Unpacked into a folder the user
  owns and others cannot write, it keeps all its data in `Data` there (`browser_core::portable_dir`).
  It does not bundle WebKitGTK 6.0: it runs on the distribution's, as the packages do. A bundled
  engine would get its security fixes only with Tarn's releases instead of the distribution's
  updates, and WebKitGTK starts its web and network processes from paths fixed when it was built,
  so a copy inside the folder would need its own patched build. A system without WebKitGTK 6.0
  installs it from its package manager (`libwebkitgtk-6.0-4`, `webkitgtk6.0`, `webkitgtk-6.0`).
- **CI:** job `webkit-linux` in `.github/workflows/ci.yml` runs in a `fedora:43` container
  (pinned by digest) on `ubuntu-24.04`: `cargo clippy --all-targets` and `cargo test` on `tarn-webkit` (`linux/webkit`, which the Rune shell uses; the shell in `linux/src` is checked by hand), then
  the WebKitGTK display tests under Xvfb (`linux/scripts/display-tests.sh`, which `test-display.sh` now
  runs inside Docker). Verified locally in the same container on arm64. The display test passes, then WebKitGTK
  crashes at process exit: libtest runs the test off the main thread, and WebKitGTK disposes its
  default context from an exit handler on the main thread (`WebProcessCache::clear` in
  `~WebProcessPool`). This happened before the change too (the old script exited 133); the script now
  requires a passing test result and then accepts only a crash at exit (status 133 or 134,
  SIGTRAP or SIGABRT).
- **Shared code:** moved, behaviour-neutral for macOS: the
  web-view policy into `engine::view_policy`, the filter-bundle conversion and debug key into
  `shield::groups`, address-bar parsing helpers into `browser_core::command`, the prompt model and
  crash-reload throttle into `browser_core::prompts`, and the theme, icons and generic controls into
  `nsh-shared/` (crate `tarn-nsh-shared`, also used by the mobile app). What stays per shell is in
  `linux/README.md` ("Shared code").
- **Smoke pass after the move:** Docker, Fedora 43, Xvfb, no window manager; evidence in
  `linux/evidence/polish/`.

  | Check | Result | Evidence |
  |---|---|---|
  | Browsing | Pass | `browse.*`, `start.png` |
  | Tabs (a `target=_blank` link opens a tab) | Pass | `tabs-popup-external.*` |
  | External scheme (`external` carries `origin`) | Pass | `external-mailto.*` |
  | Profiles | Host tests only (`browser::tests`) | |
  | Private space: no Personal cookie, marker nowhere on disk | Pass | `cookie-personal.*`, `private-space.*`, `private-disk.txt` |
  | Shield: private network from `public.test` | Pass: no `/pixel` request | `private-network.*` |
  | Shield: HTTPS-only at Strict, typed `localhost:8765` | Pass: upgraded, TLS attempted, no plain request | `settings-strict.png`, `https-only-typed-port.*` |
  | Prompts: alert, confirm, location | Pass (taken before the review fix that removed Always Allow on Linux, see `docs/mobile-plan.md` §2 `topOrigin`) | `prompt-*.png`, `prompts.txt` |
  | Downloads (`url`, `quarantined: true`) | Pass | `download.*` |
  | Find, zoom 125 % | Pass: 5 matches | `find.png`, `zoom-125.png`, `find-zoom.txt` |
  | AT-SPI tree | Pass for names: every button, segment and switch is named; switches are checkable (`check box`) | `atspi-tree.txt`, `settings.png` |

*Design:* the Linux app follows the macOS app (`crates/ui/src/theme.rs`): the built-in theme's
slate backdrop gradient, an inset sidebar card with its gradient, a faint cool edge and elevation shadow, a Safari-style address capsule that shows the host at rest (`Not Secure — host`
in amber for http, long hosts cut at the start), a Spotlight-style start card with the brand mark over
the theme's backdrop, the drifting ASCII fog by default (`tarn_nsh_shared::backdrop`, a canvas redrawn every `browser_core::backdrop::Scene::period` that holds its frame after `browser_core::effects::IDLE`
without input, one still frame under the desktop's reduced motion), an accent edge on the active tab row, an accent-tinted New Tab
pill, a tab close button that slides in on hover (`ElementRef::animate_layout`), flat surface cards for prompts, banners and the find bar, and System Settings-style panels. Its tokens are
mirrored by name in `nsh-shared/src/theme.rs`, shared with the mobile app (a test checks them against the GPUI source) and the
icons and brand mark are `crates/ui`'s own files. Deviations:
- The web view is drawn above NSH, so suggestions, prompts, banners and the find bar take layout
  space above the page instead of floating over it, and settings, history and downloads
  replace the page instead of opening their own window or popover.
- The address field shows the host centred at rest as a label; editing happens in the command palette, a card centred
  in the page area. The web view is drawn above NSH, so while the palette is open the page is hidden (its views count as
  hidden, as under a panel, so WebKitGTK repaints them afterwards) and the palette sits over a 35 % black dim of the
  backdrop instead of the page.
- The find pill shows the number of matches, not "3 of 17": WebKitGTK's find controller reports a count only.
- The address field's inline completion (`suggest::edit`) runs only when one character was typed at the end of what was typed before (the first key replaces the address selected on focus), since NSH inputs report the new text but not the caret or the kind of edit, so a paste never completes yet (`docs/port-backlog.md`); Enter on the completed text opens the visited page it completes to.
- Motion uses `tarn_nsh_shared::motion` (POP, FADE, EXIT, SLIDE, SETTLE as on macOS): pop-ups, the palette, prompts,
  toasts and the find pill rise into place with a small overshoot while they fade in without one; state glyphs pop in;
  tab rows grow and shrink, the sidebar and space switches move as layout animations; switch knobs spring to their side. All of it lands at once under the desktop's reduced motion or Settings › Appearance › Reduce motion
  (`tarn_nsh_shared::motion::reduced`; NSH's own transitions follow only the desktop's). Pop-ups do not animate out yet (NSH removes a
  view at once unless the shell keeps it while it moves, `docs/port-backlog.md`) and a space switch does not slide its list sideways; the start-page backdrop, the tab close button and the reload and tab-row spinners (`tarn_nsh_shared::motion`, turned on the UI thread) move. The backdrop and spinners stand still while the window is not the active one (`lifecycle()`), as on macOS.
- Pop-ups (panels, suggestions, popovers, tooltips) are views and NSH overlays inside the main window, and menus are
  GTK popovers of it, so none floats over another app's window when Tarn is behind it (checked with a second GTK
  window over an open panel: `linux/evidence/backlog-popup-*.png`). There is no window level to manage.
- WebKitGTK does not say which frame asks for a permission, so Always is offered, and a saved
  answer applied, only while the page has no frames; on a page with frames every request asks with
  Allow and Don't Allow for this time (`docs/mobile-plan.md` §2, `topOrigin`).
- Window controls are the desktop's: the window manager's title bar and buttons (openbox in the
  tests). Without a window manager a window has no title bar under X11, as NSH sets none of its own.
- New Window (Ctrl+N, or "New Window" in the command bar) opens another browser window in the same
  process (`open_window`). As on macOS the windows share one `Rc<Core>` (store, profiles, the private
  session, data stores) and each keeps its own tab model, space, pages, panels, notices and toasts
  (`linux/src/ui.rs`: one `Browser` and `Ui` per window). A tab is live in one window at a time: a new
  window never opens on a tab another shows, and showing it in a second window puts it to sleep in the
  first (the page reloads there; macOS moves the live view with its state, which needs a way to hand
  a component's WebKit view to another, `docs/port-backlog.md`). A window reloads its
  spaces and tabs when it gains the focus. Download events reach every window and are recorded once.
  Closing a window burns its burner tab and deletes its saved row; closing the last one quits and
  keeps its row. Each window's row keeps its space, tab and size and reopens at launch; the
  window opened first at launch also keeps its placement (`linux.window_placement`) until it is
  closed. GTK 4 sets no window
  position, so a new window does not open offset from the front one as on macOS. Evidence:
  `linux/evidence/backlog2-new-window.png`.
- Import Browser Data follows macOS (History panel › Import, Settings › your profile › Import, the
  command bar's "Import Browser Data…" in place of the Bookmarks menu): history, bookmarks and
  cookies from Chrome, Edge, Brave, Chromium and Firefox profiles in the native, Flatpak and
  (Chromium, Firefox) Snap and XDG folders, plus Firefox profiles that `profiles.ini` names
  elsewhere, through `browser_core::import` and `crates/import`. Chromium `v10` cookies use the
  fallback key; `v11` cookies use the browser's Safe Storage secret from the default Secret
  Service collection (Edge stores Chromium's), read with `oo7`. Without a Secret Service or that
  item, or when the unlock prompt is dismissed, `v11` cookies are skipped and counted. Cookies are
  written into the profile's WebKitGTK jar after `cookies::admit_imported`, and each one must
  round-trip through libsoup with every attribute (`linux/webkit/src/session.rs`). Not supported:
  KWallet without its Secret Service interface, as `oo7` speaks only the Secret Service API; a
  profile that keeps its key there imports only its `v10` cookies.
- Tab sleeping follows macOS: a tab sleeps beyond the live-tab limit (ten by default), or after
  30 minutes (by default) off screen (five minutes while `MemAvailable` in `/proc/meminfo` is under a
  tenth of `MemTotal`, none at all under a twentieth, and ten minutes while GIO's power profile
  monitor reports power saver; the counterpart of the macOS kernel pressure level and
  low-power mode, with GIO's memory monitor running the sweep at once on a critical warning); pinned tabs and tiles skip the idle timer, and a
  tab playing audio or using the camera or microphone stays awake (WebKitGTK `is-playing-audio` and
  capture states). Sleeping rows' titles are greyed (`Theme::asleep`); their site tiles dim, with a
  moon, with Settings › Appearance › Design › Dim sleeping tabs. Gap: WebKitGTK
  has no playback-state query like WebKit's `requestMediaPlaybackState`, so silent or muted video
  does not keep a tab awake. Once a minute the awake background tabs whose web processes together
  hold more than `engine::lifecycle::BACKGROUND_BUDGET` (split between windows) sleep, heaviest
  first, as on macOS (`Browser::sleep_over_budget` in `linux/src/memory.rs`); a playing tab, one
  used in the last ten minutes (pinned: 30 minutes) or one in the split stays awake. "Tabs kept awake"
  and "Sleep background tabs after" are in Settings › Browsing › Tabs, as on macOS, with the macOS options
  and defaults from `browser_core::settings`; Never stops idle sleeping and the memory budget,
  short of memory too. Before a background tab sleeps its page reports whether the user typed into a
  form field and where it is scrolled (`engine::page_scripts::PAGE_KEEP`, in the isolated world,
  never under Lockdown): typed input keeps the tab awake against the idle timer, the live-tab limit
  (at most four tabs beyond it) and the budget, though Sleep Tab still sleeps it, and the scroll offset returns when the page
  loads again. A page that does not answer within five seconds (two for Sleep Tab) sleeps.
  Evidence: `linux/evidence/parity-sleeping-tabs.png`.
- A background tab off screen for a minute or two drops the processes WebKit keeps for its earlier
  pages on macOS and iOS (`engine::lifecycle::BackForwardTrim`). Gap: WebKitGTK has no call to drop
  one view's back/forward cache, so a Linux tab keeps them until it sleeps: `webkit6` 0.6.1 offers
  `Settings::enable_page_cache`, which decides whether pages are cached at all, and
  `WebContext::set_cache_model`, which is process-wide; neither is documented to release what a view
  already holds.
- A web process stuck in a loop after its view went away because its tab slept or closed is not ended
  as on macOS (`engine::lifecycle::stuck`). Gap: WebKitGTK has no API for the process id of a view's
  web process; the shell only guesses which new `WebKitWebProcess` below it belongs to which view
  (`claim_process`), which is good enough to measure a tab's memory and CPU but not to end a process,
  as a wrong guess would kill the page of another tab or a link peek.
- Picture in Picture (macOS command and `⌘⌃P`, and its automatic move when a tab with playing video
  leaves the screen) has no Linux counterpart. Gap: WebKitGTK has no Picture-in-Picture; WebKit's
  video presentation mode exists only on its Cocoa ports, and the pinned `webkit6` 0.6.1 has no API
  for it.
- Ctrl+Tab and Ctrl+Shift+Tab show the recent-tab switcher strip with site icons and titles in
  place of snapshots, or step down the tab list when the Keyboard Shortcuts sheet's Ctrl+Tab choice says so.
  NSH 0.11 reports a key release only to the focused view and its ancestors, so the shell asks GDK whether Ctrl is still held and switches
  once it is not (`linux/src/ui/switcher.rs`); Return or a click switches, Esc cancels.
- A two-finger horizontal swipe over the sidebar moves the space list with the fingers and, when
  they lift, lands on the previous or next space or springs back, never towards one that does not
  exist (`browser_core::sidebar::WheelPan` over the `Pan` macOS uses; `linux/src/browser/swipe.rs`, through NSH
  `on_wheel` point deltas; mouse wheel lines are ignored). NSH 0.11 does not pass GDK's scroll-stop
  event to `on_wheel`, so a gesture ends after 200 ms without scrolling. The direction follows the
  content, so it matches the fingers with natural scrolling on. Settings › Browsing › Tabs › Touchpad gestures turns it off
  (`browser_core::prefs::GESTURES`, on by default as on macOS).
- Settings › Browsing › Tabs also has "New tab opens" and "After closing a tab" from `browser_core::prefs`,
  with the macOS defaults.
  Command card opens the palette for a new tab: Enter opens what was typed in a new tab
  (`Browser::navigate_in`), Esc leaves the page as it was. Start page opens a blank tab with the
  start card at once, where macOS shows the start page and makes the tab on Enter.
- Settings › Appearance has the accent picker (the theme's own accent, then `browser_core::prefs::ACCENTS`,
  stored by name as on macOS and applied over the theme's tokens with `prefs::accented`).
- A two-finger horizontal swipe over the page goes back or forward, drawn by WebKitGTK
  (`enable-back-forward-navigation-gestures`, as WebKit's own swipe on macOS). As on macOS such a
  step is the page's, not the user's history step, for the navigation policy. Settings › Browsing › Tabs ›
  Touchpad gestures turns off the space swipe but not yet this page swipe (`docs/port-backlog.md`).
- Take Screenshot (Ctrl+Alt+Shift+S, rebindable, or "Take Screenshot" in the command bar; macOS
  ⌘⌥S, whose Ctrl+Alt+S is Swap split panes on Linux) saves the visible page as a new PNG in
  Downloads under the page's title (`browser_core::capture`), copies it to the clipboard, lists it
  in the tab's own profile store (none for a burner, in memory for the private space) and shows
  "Screenshot saved" with Show in Folder, through the component's `screenshot` command
  (`webkit_web_view_get_snapshot`, `docs/shared-core.md` §1).
- A PDF opened as the page shows in WebKitGTK's PDF.js viewer where the distribution's WebKitGTK
  is built with it, and downloads otherwise (`decide_response`). The packages of Fedora 43 (WebKitGTK
  2.54), Debian 13 (2.54.3), Ubuntu 26.04 (2.52.6) and Arch (2.54.4, emulated x86_64) all show it in
  the viewer and save it under its name (display test
  `a_pdf_shown_in_the_page_saves_from_the_viewer_under_its_name_with_no_new_request`, checked
  2026-12-07). The viewer's save button hands WebKit the
  document it already holds as a `blob:` download, so it saves into Downloads with no new request,
  under the per-tab download limit. As on macOS only a PDF shown as the page itself is saved, not one
  the viewer shows in a frame (S11).
- A page's element full screen (a video) fills the window alone: the sidebar, toolbar, error bar,
  toast and window padding hide and a split shows only the active pane; a prompt, notice, panel,
  the find bar, the command palette, Reader or another tab brings the shell back, as on macOS
  (`browser_core::fullscreen`). WebKitGTK puts the window in full screen itself (`enter-fullscreen`)
  and takes it out on `leave-fullscreen`, so the shell then restores the window's mode from before
  (maximized stays maximized) or keeps a window that was already in full screen there. F11 is NSH's
  own window full-screen key (NSH reserves it, as macOS ⌃⌘F and Windows F11 are the system's);
  "Enter or Exit Full Screen" in the command bar does the same and first gives a full-screen page's
  shell back.
  Limits: WebKitGTK takes the window out of full screen whenever a page leaves element full screen,
  so a page that leaves it after the shell was given back (the command, a prompt) also ends a window full
  screen the user had chosen; and when the window manager ends full screen during a page's full
  screen, the shell stays hidden until the page leaves it or Esc. A screenshot whose tab closes
  before WebKit returns the image is saved but not listed, and shows no toast.
- The sidebar with the toolbar in it follows macOS (`linux/src/ui/chrome.rs`); its menus are the
  Linux panels, the footer's opening upwards from the bottom of the page area. It shows no card for
  an update waiting for Restart: Tarn has no updater on Linux, where updates come from the
  distribution's packages (§5, Updates).
- Gap: no Picture in Picture. WebKitGTK has no Picture-in-Picture API; WebKit's video presentation
  modes exist only in its Cocoa ports, so Linux has no Picture in Picture command (macOS ⌘⌃P).
- Gap: no protected media (DRM). WebKitGTK comes with no commercial content decryption module:
  FairPlay exists only in Apple's ports, and as far as checked WebKitGTK has no interface to load
  Google's desktop Widevine module (its encrypted-media support targets set-top-box CDM frameworks);
  the download `AGENTS.md` hard rule 8 allows covers Chromium on macOS and Windows only. So services
  that need Widevine or FairPlay, such as Netflix, Disney+, Apple TV+ and Spotify's web player, have
  nothing to decrypt with on Linux.
- Not a gap but a design decision: Linux uses only the distribution's WebKitGTK, never a bundled
  Chromium, so the macOS features of the Chromium engine (a site or tab opened in Chromium, the
  default web engine choice, Chromium's update gate) do not exist there.
- A blocked pop-up's notice offers "Open in New Tab" for an http(s) address, as on macOS: the
  button opens it once as the user's own load, in the opener's space; the page alone cannot, nor
  can it replace a notice that already offers an action (`browser::tests`). Evidence:
  `linux/evidence/parity-popup-offer.png`, `parity-popup-opened.png`.
- Malware, adult and pop-up ad domain sets stop navigations as on macOS (`nav_policy::gate` in the
  `decide-policy` handler, `browser_core::site` for the warning page, Visit Anyway and the per-site
  choices; threat model S25). Gaps, both from WebKitGTK's API: a navigation action does not say which
  frame it targets (no `isMainFrame`), so only the shell's loads, history steps, clicks and redirects of
  those count as main-frame navigations and get the warning page or the pop-up ad notice; a page's own
  script navigation to a listed host is cancelled without either. Nor can a frame's own request for
  another app (`mailto:`, `zoommtg:`) be told from the page's, so it asks without the click the other
  clients need, within the limit on questions (threat model S6). And `create` does not say which frame
  opened a window, so a site's pop-up rule "Allow" counts as "Default" (macOS lifts it for the main
  frame only); "Block" works as on macOS. WebKitGTK has no fraudulent-website check to go with the
  malware switch.
- Screenshots: `linux/evidence/design-*.png`.

*macOS features:* built on the shared APIs, with `tarn.webview` contract v3 (scripts in the WebKit world `tarn`,
nothing under Lockdown, answers checked in Rust); details and deviations in `linux/README.md`
("Features from the macOS app"). Verified in Docker under Xvfb: host tests, three display tests (v3
scripts, styles and zaps; nothing under Lockdown; no private or burner data on disk) and screenshots
`linux/evidence/feature-*.png`. Deviations: no download pause/resume (gap: WebKitGTK's `WebKitDownload` offers only `cancel`, with no
resume data and no way to continue the same transfer; fetching the URL again would be a new download,
not a resume), Read Aloud only
with `spd-say`, the Shield card (the Mac's deep-water card from `browser_core::shield_card`, words drawn as native
text over its SVG since NSH's SVG renderer draws no text) flips and takes a New Design but does not tilt yet, and Share card saves its front as a PNG through the save dialog (the
desktop's image loaders draw the SVG); Settings replaces the page and uses the shared layout of
`browser_core::settings_layout`: six tabs (your profile, Browsing, Appearance, Protection,
Extensions & AI, Advanced), each with its panes under More and one search over all of them, without
the Mac's cross-fade;
the History, Downloads, Reading List and Archived Tabs panels replace the page, so they do not grow in, though moving
between Library pages slides them in from the side as on macOS; memory per tab only where the web
process can be told apart; the Ctrl+Tab switcher shows no page
snapshots and the startup and frame trace is not wired yet. Those not built yet are in
`docs/port-backlog.md`. Gap: no page translation. Linux desktops have no on-device translation
service and WebKitGTK has none, and fetching a translation model would be a new connection
(`AGENTS.md` hard rule 8), so Linux offers no Translate notice. Gap: no web process started ahead for a new tab. WebKitGTK 6
(2.54) has no API to prewarm a web process; WebKit's prewarming of the macOS client is not exposed by
`WebKitWebContext` or `WebKitNetworkSession`, so a new tab waits for its process to start. Gap: no
Move Inspector to Other Side in the command palette. The inspector's own toolbar docks it to the left,
right or bottom of the page or opens it in a window of its own, but WebKitGTK's `WebKitWebInspector`
can only attach or detach it and has no call that picks the side; Show or Hide Inspector is offered. Gap: no
Passkeys and security keys switch. WebKitGTK 2.54 exposes no WebAuthn to pages
(`PublicKeyCredential` and `navigator.credentials` are undefined) and lists no feature that turns
it on, so pages cannot sign in with passkeys and the switch would have nothing to turn on.

**P3: iOS app.**
- Phone and tablet layouts: tab switcher, bottom toolbar, sheets for settings and Shield.
- Data store per profile, private space, Shield, downloads into Files, and the default-browser entitlement.
- CI: simulator build and tests on the macOS runner.
- Exit: TestFlight build that passes the egress and isolation tests.

**P4: Android app.**
- Same layouts as iOS, plus the Android-specific pieces in §4 and §5.
- CI: emulator tests.
- Exit: internal-test build on Play.

**P5: sync and parity.**
- M9 sync between desktop and mobile (built on every client through `browser_core::sync`, §5), extensions on iOS if `WKWebExtensionController` allows it, and Bitwarden through the system AutoFill providers on mobile.

### Themes and search bar effects on Linux

Settings › Appearance is `tarn_nsh_shared::appearance` on `browser_core::theme_library`. "Edit in Text
Editor" writes the theme to `$XDG_DATA_HOME/tarn/themes/<id>.css` (folder `0700`) and opens it with the
desktop's default application for the file (`xdg-open` through NSH), which is a text editor on common
desktops but is the desktop's choice; saved changes are read back every second while Settings is open, as on
macOS. Shift at launch is read from GDK's keyboard modifier state (checked under Xvfb with xdotool). Website
sheets run in the `tarn` world before the user's CSS (display test). GitHub themes, update checks and the
official catalog go through `browser_core::github` over libsoup (`linux/src/fetch.rs`); the theme's
`--tarn-font` is the window's font, security UI keeps the system font. Checked under Xvfb against a fake
GitHub (loopback TLS server, a test CA trusted only in the container, the GitHub hosts mapped in its
`/etc/hosts`): `linux/evidence/themes-github-*.png`.

Search bar effect cost (release build, Docker, Xvfb, Mesa llvmpipe, 1280×820 window, start page, 30 s
from `/proc`): fog alone 102 % of one core (main thread 5 %, llvmpipe 96 %); Flames with the fog 289–306 %
(main thread 21–22 %, llvmpipe 264–281 %). The cost is GTK's GL renderer redrawing the whole window on
every frame in software: it falls with the window size (900×560: llvmpipe 147 %) and not with the size of
the effect (a canvas clipped to the flames' band changed nothing, so it was not kept); with
`GSK_RENDERER=cairo` the same page costs 63 %. Tarn's own work per frame is the main thread's share; on a
desktop with a GPU the rest is GPU work. macOS: under 1 %. Evidence: `linux/evidence/themes-*.png`.
These figures were measured with particles drawn as solid dots; since 2026-11-21 each is a soft
glow (a radial gradient here, a blurred shadow on macOS and Windows), and Glow runs at 24 fps with
a light running around the card instead of a ring pulsing at 8 fps; not yet measured again.

The Glass design (Settings › Appearance › Design, or Glass Design in the command bar) with its See-through
window switch on (off by default) asks the core for `Backing::Clear` while GDK reports a composited display and `Backing::Opaque` otherwise; with Clear the
windows get NSH's `transparent` attribute and the theme's backdrop lets the desktop through, at the
transparency the core keeps readable. Without a compositor only the rounder corners and softer edges
apply, and Settings offers no See-through window. Gap: no blur behind the window, because GTK 4 and NSH have no
API to ask for one; a compositor set to blur translucent windows on its own may still do it.
GTK 4 has no glass material like macOS 26's, so Liquid Glass is drawn by Tarn (`browser_core::theme::drawn_glass`):
a tinted fill with a sheen and light rims, without blur or refraction; Frosted and Clear are not offered.
It reaches the buttons, segmented controls and pop-ups of `tarn_nsh_shared`, the toolbar and sidebar
buttons, the pinned tiles, the selected tab and every address field, whose glass is tinted with the
fixed `Secure` fill and keeps its own edge (`tarn_nsh_shared::glass::secure`, S29); the start page's card,
the find bar and the group cards are not glass on Linux yet (`docs/port-backlog.md`).
Gap: text on a card over the page does not follow the system's glass (`browser_core::theme::glass_ink`),
because there is no system glass: Tarn's drawn glass over the page keeps the theme's text readable itself.

### Agent control on Linux

`linux/src/ui/agent.rs` runs `browser_core::agent::control` over `engine::agent_socket::Server` (threat
model S31), with the same switch, bar, throwaway window and setup text as macOS; `tarn --mcp` and the `tarn`
commands (`agent::cli`) are handled in `main` before NSH starts (in the Flatpak, `flatpak run
--command=tarn de.quavon.tarn --mcp`, or `help` and the other commands in place of `--mcp`). The component
takes `agent {seq, body}` and the `agentSites` prop and reports `agentAnswer` and `agentHeld`; page text is
read through `agent` (the `readText` command stops at the history limit). Gap: WebKitGTK does not say which
frame a navigation targets, so only one the existing gate counts as the main frame's (a click WebKit reports
as a user gesture, the agent's included, or a redirect of the tab's load) is held and asked about; any other
page-started navigation to a site without a grant (a frame's load, a script's navigation) is cancelled
without asking, so allowing it cannot load a frame's target into the whole tab. A gesture click on a link
inside a frame still counts as the main frame's, as it does for the existing gate. Screenshots are the `snapshot`, at most 1280 px wide (640 px for a `small` one), matched to the agent's request by
its seq. Checked by display tests (an agent script answers; a refused navigation does not load; only a known
main-frame one is reported) and by `browser::tests` (the agent window refuses pop-ups, Ctrl-click tabs,
peeks, tear-off and permission prompts, and burns its profile on close); the window, bar and switch are not
run against an agent. Let agents use your profile and Let agents use your tabs work as on macOS: Use My Logins
opens the agent's window in a temporary space of the front window's profile (`Browser::new_agent`), whose
views run no extension (the `extensions` prop) and whose visits are not recorded; Use My Tabs gates each tab
of the user's the agent used (`Browser::agent_tabs`, its `agentSites`), shows the bar in every window of the
user's and never reaches a private space's tab. Unlike macOS, a tab the agent used opens no pop-ups,
Ctrl-click tabs or link peeks, so no new tab leaves the gate. Passkeys need no switch (WebKitGTK exposes no
WebAuthn, checked by a display test), and Linux keeps no saved passwords or autofill. Checked by
`browser::feature_tests` and that display test; the switches and the bar in the user's windows are not run
against an agent.

### The Rune desktop shell on Linux

`desktop/` shows pages through the same WebKitGTK view as this app: `linux/webkit` (`tarn-webkit`) holds
the view, its policy and its sessions, and both shells pass it the same props and commands. Rune draws
its own window and has no place for a GTK widget, so GTK runs on a thread of its own against a Wayland
display inside Tarn (`desktop/display`): one GTK window per page, whose finished pictures Rune draws and
whose input Rune forwards (threat model S44). The page therefore looks the same on X11 and Wayland.

- WebKitGTK is the default build and the one to ship; it neither builds nor links Chromium. The
  `chromium-pages` feature shows pages in Chromium instead, for development only; CI does not build it.
- Gap: the certificate error page offers no way through, only Go Back and the certificate's details. The
  view stops at every certificate error, for the reason given for this app under "Certificate
  exceptions": WebKitGTK's call names no port and cannot be withdrawn, so an exception would hold on
  every port of the host and outlast its removal.
- A page's right-click menu and drop-down lists are GTK's own, drawn over the page.
- Gap: a download cannot be paused, for the reason given for this app above, so only Cancel is offered.
- Printing goes through the desktop's print portal, since GTK's dialog would open on the display inside
  Tarn: the page is written as a PDF to a file that is removed as soon as it is open. Without a portal
  Tarn says so and names Save Page as PDF. A page that has changed since it was to be printed is not
  printed. Such files stand only in a folder of this run in `XDG_RUNTIME_DIR`, open to the user alone,
  which goes when Tarn quits or, after a crash, at the next start; without that folder there is neither
  printing nor a page as PDF.
- A page's file field opens the shell's own file dialog, the desktop's portal or else `zenity`, with Tarn's
  window as the portal's parent; GTK's would open on the display inside Tarn. Without either Tarn says so, and
  files can still be dragged onto the field. Gap: WebKitGTK leaves out the file endings a page accepts and
  names only the MIME types, so the dialog also offers all files.
- Gap: a colour field asks for a colour code (`#3366CC`) in the card of a page's own question, without a
  palette: the shell has no colour picker, its theme editor takes codes too, and there is no portal for
  picking from a palette. An extension's own page has no such card, so its colour fields only get a notice.
- An extension's own page cannot print: there is no dialog and the page goes on.
- The Web Inspector stays docked in the page: a window of its own would open on the display inside Tarn. A
  page smaller than WebKitGTK needs for docking gets a notice instead.
- Gap: a file dropped on a page's own drop area does not reach the page's script, since WebKitGTK gives
  scripts no file from a drag. Upload fields take dropped files; elsewhere Tarn says that the page
  cannot read them.
- Gap: on X11, text or a link dragged from another app does not reach a page, since Rune takes only files
  there; on Wayland it does.
- Agent control works as in this app, in all three modes, with the gap named above for navigations whose
  frame WebKitGTK does not name. A tab the agent used may open pop-ups, which take its gate and count
  against the limit by time; one no tab shows yet ends with the session. When a site is taken back, the
  agent is answered only once GTK's thread follows the shorter list, for which Tarn waits at most 0.2
  seconds, and the page's load on its way there stops. Gap: a frame's load that WebKit had already let
  through goes on, since WebKitGTK names no frame's load and cannot take back a decision.
- Extensions run their scripts and rules and answer the messages of those scripts. Every document asks the
  shell before a script runs in it, as in this app. Their own pages (popup, options and background) are
  views of `linux/webkit` with nothing but the extension's own channel; none is made in a private space, a
  burner tab or at Lockdown, and a web page reaches none. Their entries stand in a page's menu under the
  extension's name. Gap: an extension's sign-in window ends by itself when a redirect or a click leads back
  to the extension. When a script does, WebKitGTK does not say whether the page or a frame navigates: the
  load is stopped, and the user ends the window with Cancel.
- Gap: a window a script opens (`window.open`) keeps the scripts, styles and rules of the page that opened
  it for as long as it stands, since WebKitGTK gives both one set and ignores the window's own. It starts
  under its opener's Shield level and rules; another level gives it a view of its own. An extension's
  script runs there only at its opener's own address, and its messages go nowhere; a later change of a site's
  style or of the lists reaches it only through a new tab. A link to `_blank` opens an ordinary tab, which has
  no opener, also where the link asks for one (`rel=opener`).
- A page's web process publishes its tree on the user's accessibility bus itself, as in every WebKitGTK
  browser. Tarn's window names that tree as the child of the page in sight, so a screen reader goes from the
  window into the page. A page Tarn covers has none there. Gap: WebKitGTK gives positions from the page's
  corner, not from the window's or the screen's, so a reader's highlight stands too far up and left, and
  asking what lies under a point of the page answers with the page as a whole. GTK also
  lists its own windows, one for each page, as a second program named Tarn. An extension's own page is found
  only there.
- Known limit: this app and the one in `linux/` keep each other from opening the same data through the session
  bus, so both can run without one, or when `linux/` starts before this app has its name there; a portable
  `linux/` started from the same folder does not notice this app either. Two at once can overwrite each other's
  tabs and settings. The bus names no data, so a Flatpak Tarn, with data of its own, stops a packaged one too.
- Not built yet: a tab's back and forward list after a restart.
- Checked in Docker with software drawing only. Open: a real Linux desktop, a real Wayland session,
  WebKitGTK's own sandbox (off in the container), speed on a graphics chip and a screen reader itself (Orca
  has not been run; only the tree on the accessibility bus was read, and a link pressed through it).

### Voice question on Linux

Gap (threat model S41): Linux has no on-device speech recogniser to call. Neither the desktops nor
WebKitGTK offer one through a system API or portal, and Speech Dispatcher, which `crates/engine/src/speech_linux.rs`
uses for Read Aloud, only speaks. Bringing one would mean shipping a recognition engine and its model
with Tarn, a new dependency of several hundred megabytes. So the assistant shows no microphone button
on Linux (`tarn_nsh_shared::assistant::Host::listens` stays false) and Ask by Voice is not in the
command bar.

### Sidebar calendar in the Flatpak

Gap (threat model S36): the Flatpak build has no calendar. Evolution Data Server's calendars need its
`Sources5` registry, which also lists mail and address-book accounts, and its backend helpers, whose bus
names (`Subprocess.Backend.*`) cover address books too; a Flatpak `--talk-name` cannot narrow either to
calendars, and it would be granted at install with the calendar switch off. So the manifest grants
none, the bus proxy hides EDS, `linux/src/calendar.rs` reports no store and Settings shows no switch.
The deb, rpm, Arch and portable builds read the calendar.

## 7. Testing

- **Shared tests:**
  - `browser-core` and `engine-core` keep the platform-neutral tests (nav policy table, content rules, download names);
  - they run on macOS, Linux and in CI for every platform.
- **Same scenarios on every platform:** each `nsh-webview` backend runs the macOS delegate scenarios against a local test server:
  - popups without a user gesture;
  - floods of dialogs;
  - HTTP sign-in;
  - a TLS error page;
  - private-network blocking, including disguised hosts;
  - a reload after a content-process crash.
- **Egress test:** Linux records with a proxy; mobile uses a test device behind a recording proxy.
- **Performance budgets:**
  - measured per platform: cold start, memory with 10 open tabs, frame time while scrolling the tab list, time for Shield to check a request (Android);
  - limits are set after the first measurement.

## 8. Effort (rough, one developer)

| Phase | Weeks |
|---|---|
| P0 embedding checks | 2 |
| P1 shared core | 3–4 |
| P2 Linux | 4–6 |
| P3 iOS | 5–7 |
| P4 Android | 5–7 |
| P5 sync and parity | open |

## 9. Risks and open decisions

- **NSH maturity:** pre-1.0, one company (Longbridge). Pin exact versions; keep the shell thin over `browser-core`, so switching to Whisker or GPUI-mobile means rewriting views, not logic.
- **Android Shield cost:** every request crosses into Rust on WebView's I/O thread. The filter lists run in `shield::matcher` (adblock-rust's token-indexed engine, the one Chromium uses on the desktop), not in `content_rules`, so they need no literal prefilter; their cost per request has not been measured on a device.
- **Android private space:** Android offers the private space with the separate-process
  design in §4. Data is on disk while the space is open, and after a crash, force-stop or WebView update until the next launch. This deviates from the "never touches disk" rule; `docs/threat-model.md` ("Android private space", S8)
  states the deviation. It rests on:
  - the separate process and the folder deleted on close and swept at launch;
  - `FLAG_SECURE` or `setRecentsScreenshotEnabled(false)` on the private activity;
  - `IME_FLAG_NO_PERSONALIZED_LEARNING` on its text fields;
  - a decision on WebView's origin-visit file (`AwOriginVisitLoggerPrefs.xml`, reversible hashes,
    also written by normal mode), whose deletion was not tested;
  - handling of Android restarting a private session by itself after its process is killed.

  The private space shows a short note that data is stored temporarily while it is open.
- **Linux:** settled in P0. NSH's Linux backend uses WebKitGTK 6.0 (GTK 4), and P0 embedded it.
- **HTTPS-only with WebKit:** on Linux, `make-https` did not upgrade a plain-HTTP load on a
  non-default port (`localhost:8765`). If confirmed, macOS and iOS share it, and HTTPS-only needs a
  navigation-time check in addition to the content rule.
- **`javascript:` links:** no engine asks the app about them; a plain `WKWebView` on macOS behaves the same. They are not treated as a navigation; Lockdown stops them because JavaScript is off.
- **NSH gaps found in P0, to raise upstream:**
  - accessibility of text inputs and labels;
  - GStreamer always required on Linux;
  - iOS 15 as the packaged minimum while profiles need iOS 17 (an app raises it with `ios.infoPlist.MinimumOSVersion` in `nsh.json`; `mobile/app` sets 17.0);
  - no supported way to combine a Rust app with host components on Android;
  - Rust 1.97 or newer required.
- **Design:** native widgets limit how closely mobile and Linux can follow the custom GPUI look. A shared design language (colours, icons, spacing) is defined in P2 and P3; matching the desktop pixel for pixel is not a goal.
- **App Store review:** browser apps need a privacy manifest and the browser entitlement request; plan time for review.

# Tarn for Linux

The Linux desktop app (plan `docs/nsh-plan.md` P2): a Native Shell (NSH 0.11.0) shell in Rust over
`browser-core`, with Tarn's own `tarn.webview` component on the distribution's WebKitGTK 6.0. It is
its own Cargo workspace, so NSH stays out of the root workspace and `Cargo.lock`.

## Which package to download

A release with Linux files lists one per distribution; a release that only updates the Chromium
engine has none, so take the newest [release](https://github.com/Quavon-dev/tarn-browser/releases)
that lists them. All of them are for x86_64 (amd64) only, and each needs the distribution's
WebKitGTK 6.0.

| Distribution | File |
|---|---|
| Debian 13 | `tarn_<version>_debian13_amd64.deb` |
| Ubuntu 26.04 | `tarn_<version>_ubuntu26.04_amd64.deb` |
| Fedora 43 | `tarn-<version>-1.fc43.x86_64.rpm` |
| Arch Linux | `tarn-<version>-1-x86_64.pkg.tar.zst` |
| Portable, unpack and run | `tarn-<version>-linux-x86_64.tar.gz` (releases after 0.2.0 and the Nightly) |

Check a download against the release's `SHA256SUMS` in the folder that holds both, naming the
file you downloaded exactly; it should print that file with `OK`:
`awk '$2 == "./tarn_<version>_debian13_amd64.deb"' SHA256SUMS | sha256sum --check`. Without a
matching line it fails.

## Layout

| Path | What |
|---|---|
| `webkit/` | The crate `tarn-webkit`: the web view (contract v3, `docs/mobile-plan.md` §2) without a UI toolkit, so more than one shell can hold it. `lib.rs` the view (its navigation verdicts, bursts and origins are `engine::view_policy`), `scripts.rs` the v3 script runs, site styles and zaps, `session.rs` one `NetworkSession` per profile store, ephemeral and burner ones, downloads, `filters.rs` Shield rules through `UserContentFilterStore` (groups from `shield::groups`) |
| `webkit/src/data.rs` | `browser_core::WebsiteData` for Linux: a profile's store key (`<uuid>` or `private:<session>`); website data lives in `$XDG_DATA_HOME/tarn/webkit/<uuid>/{data,cache}` |
| `webkit/src/extensions/`, `webkit/src/host.rs` | The extension runtime; what the crate needs of the shell it runs in |
| `src/webview/`, `src/data.rs`, `src/extensions/` | `tarn.webview` as an NSH component over `tarn-webkit`, and the extension popup |
| `src/browser.rs`, `src/snapshot.rs` | The window's state over `browser_core::{Core, tabs::Model}` and the view model the UI renders; no NSH or GTK types, host-tested |
| `src/ui.rs`, `src/ui/panels.rs` | The NSH desktop layout |
| `src/controls.rs` | The desktop's text styles, rows and panels over `tarn_nsh_shared::controls` (desktop density); theme and icons are `tarn_nsh_shared::{theme, icons}` (`../nsh-shared`) |
| `src/input.rs` | The search-engine setting and history suggestions (with full-text matches); parsing is `browser_core::command` |
| `src/browser/blocking.rs` | Warning page, Visit Anyway, paused sites, pop-up rules, site permissions and Clear site data |
| `src/browser/{pages,site,spaces,tools,library}.rs` | Reader, page text, Find in Tabs, Shield counters, downloads; site CSS, dark mode, zaps; schedules, burner tab, routing, snapshots, space commands; copy link, QR code, Reading List; Library search |
| `src/shortcuts.rs`, `src/memory.rs` | Rebindable shortcuts (`keymap.tarn::<Action>` settings, NSH keystroke text); per-tab memory and CPU from `/proc` |
| `src/ui/{tools,library,settings}.rs` | Toasts, reader, command rows, QR code; Library search, space, memory and Reading List panels; Settings |
| `packaging/` | `.deb`, `.rpm`, AUR `PKGBUILD`, Flatpak, portable folder, desktop entry; `build.sh` builds this app or `../desktop` (`../scripts/shipped-apps.sh`) |
| `scripts/` | Container build, Xvfb environment, test server, scenarios, display tests |
| `evidence/` | Exit-check results (P2) |

## Contract v2 on Linux

Linux's additions (`levels["*"]`, `lists`, `download.url`/`quarantined`, `external.origin`) are part of
contract v2 (`docs/mobile-plan.md` §2), which also lists what stays different. Linux-specific behaviour:
- JavaScript follows the view's level. A page's navigation into a site with JavaScript off turns it
  off before the request; a clicked link there gets a rebuilt view; each main-frame commit whose
  site needs JavaScript off while the view has it on is stopped and rebuilt (`blocked {reason:
  "rebuild"}`). A frame of such a site turns JavaScript off for the rest of its page; the next
  main-frame commit to a site with JavaScript on turns it back on and reloads that page; a form
  submission turns it back on before its request, so a POST is never sent twice.
- HTTPS-only is checked at navigation time: a plain-HTTP main-frame load to an HTTPS-only site is
  upgraded when the user started it (typed, a clicked link, a history step) on any port, and blocked
  otherwise; an upgrade that comes back to HTTP is blocked (`blocked {reason: "https_only"}`).
- WebKitGTK does not say whether a navigation targets the main frame. `data:` and `about:`
  navigations without a user gesture are treated as frames and allowed; all others get the
  main-frame checks.
- `zoom` scales the whole page (desktop behaviour); `download` files get `user.xdg.origin.url`.
- `download` events go to the app by download id (`session::route`), not through the view, so a
  download keeps running and reporting after its tab closes, is evicted or its burner is burned (as on macOS).
- `print` opens the GTK print dialog; `pdf {path}` prints the page to that absolute path through
  WebKitGTK's print operation (GTK's file printer) and reports the file on the same route as a
  finished `download`, so it is listed like one.
- `screenshot {seq, name}` saves the visible page as a new PNG in Downloads and answers `screenshot
  {seq, path}` or `{seq, message}`; `fullscreen {on, windowFullScreen}` reports WebKitGTK's
  `enter-fullscreen` and `leave-fullscreen` (`docs/shared-core.md` §1).

## Features from the macOS app

Same store schema and setting keys as macOS (`block_annoyances`, `history_text`, `sort_downloads`,
`keymap.tarn::<Action>`):
- tabs: Mute Site (`muted` prop, WebKitGTK `is-muted`; saved per profile, a Lockdown mute lasts
  while the tab stays on the host; a speaker mark on the tab row, the site panel's switch and the
  Muted sites list in Settings › Protection), Rename Tab and Reset Title, Return to Pinned URL and Set
  Pinned URL to Current Page, Duplicate Tab, Close All Tabs (`Ctrl+Shift+K`), Close Other Tabs and
  Close Tabs Below, Sleep Tab, Sleep Other Tabs and Sleep All Inactive Tabs (Memory panel), closing
  a pinned tab unloads it (Unload Tab), reopening a chosen tab from Recently Closed in the History
  panel, Delete Folder, and a sidebar menu on a right click of the sidebar (New Tab, Reopen Closed
  Tab, New Folder, Bookmark All Tabs, Hide Tabs, New Profile, Edit Profile, Close All Tabs, Close
  Duplicate Tabs);
- tabs: close duplicate tabs, toasts with Undo, copy link and clean link (tracking parameters counted),
  QR code (`engine::qr`, drawn by `tarn_nsh_shared::qr`), all three in the toolbar's share menu with Save
  Page as PDF (through the save dialog, listed in Downloads) and Print… (Linux has no system share
  sheet, so the menu has no More…; `docs/nsh-plan.md` §5), burner tab (its own ephemeral `NetworkSession` per `burner:<32 hex>` id, released when
  burned), Reading List (the `Reading List` bookmark folder);
- bookmarks (`browser_core::bookmarks`): Bookmark Tab… (`Ctrl+Shift+D`, Tab panel, command rows)
  opens the Bookmarks panel on the new bookmark's name, Bookmark All Tabs (New Tab row, command rows)
  files every tab into a dated folder; the Bookmarks panel (`Ctrl+Alt+B`, Manage Bookmarks, and
  from History and the Reading List) lists recent bookmarks and the folder tree, searches titles and
  addresses, and renames, moves, deletes and adds folders, in place of the macOS Bookmarks menu and
  Library › Bookmarks;
- tab groups: a card per group with its colour, collapse and close, New Tab Group in the New Tab row
  (`Ctrl+Alt+G`), Add to Group and Remove from Group in the tab panel, rename, colour, Ungroup and
  Close Group in the group's panel, a dropped tab joins the group it lands in; Clean Up in the New
  Tab row (`browser_core::cleanup`); Settings › Browsing › Tabs closes unused tabs into the `Archived Tabs`
  bookmark folder (`Model::archive_unused`, every 10 minutes and on launch), listed in the
  Archived Tabs panel next to the Reading List and as a folder in the Bookmarks panel;
- spaces: schedules by weekday and hour with the one-hour manual hold, snapshots (save, restore in a
  new or this space, rename, delete), "Always open in" rules, switch to and move tabs between spaces from
  the command rows of the address field; the New Space and Edit Space card (name, colour, icon, and
  for a new space its profile or a new one), Delete Space…, a right click on a space button for
  Rename, Edit, New and Delete, and `Alt+1` … `Alt+9` for spaces 1–9 (macOS's ⌃1 … ⌃9, as on Windows);
- profiles (`browser_core::profiles`): Create Profile (name, colour, first space, Shield level, search
  engine, shared data) and Edit Profile, the switcher with colour dots, New Profile… and Manage
  Profiles… in the Space panel, and the profiles list on Settings › your profile with Edit…, Delete… (asks once
  more) and the Developer badge. Deleting retires the profile's own store like macOS: its
  `NetworkSession` is released, the folder is listed in `retired_stores` and removed three seconds
  later or at the next launch;
- site panel: dark mode and site CSS (`styles` prop), Zap Element (`pick`, `zaps` prop), hidden
  elements with Show Again;
- reader view (`readArticle`) with text size and width; Read Aloud through speech-dispatcher's
  `spd-say`, shown only when it is on `PATH` (Read Aloud, Pause and Resume from the last word
  heard, through SSML marks, and Stop);
- full-text history (`readText`, off by default) feeding address suggestions; Find in Tabs
  (`Ctrl+Shift+F`, `findText`);
- site icons (`readIconLinks`, `fetchIcon`): fetched inside the tab after each https load, kept per profile
  by `engine::favicon::Tracker`, stored with `Store::set_favicon` and drawn wherever a site's letter
  tile was (tiles, tab rows, split panes, history, bookmarks, suggestions, site and share popovers);
- blocking (threat model S25): the malware, adult and pop-up ad domain sets of the installed bundle stop
  navigations in the component (`blocking` prop, `blocked` `listed`), with the warning page (Go Back,
  Visit Anyway for malware after 700 ms, remembered until quit), Privacy switches and the list of sites
  without ad, tracker and cookie-banner blocking; the site panel adds that per-site switch (`filtered`
  prop), the pop-up rule, the site's permission rows (Allow, Ask, Deny, Remove) and Clear site data
  (click twice; WebKitGTK's `WebsiteDataManager` records of the host and below). Gaps in
  `docs/nsh-plan.md` (no main-frame flag on WebKitGTK navigation actions);
- Shield: cookie-banner lists switch, Block YouTube ads (the YouTube page script and ad-slot rules,
  `youtube` prop), the Netflix visibility script in every view but Lockdown's, the Shield card (front and stamps side, no 3D tilt in NSH)
  with the last seven days and the sites protected most; counters from `shielded` events;
- downloads: `id`, progress (percentage next to the downloads button, sizes in the panel), cancel,
  sorting into Downloads subfolders, Remove from List and Copy Download Link; a download whose request, response or page host is on the
  installed malware set (Block malware sites on) is `flagged` and waits, unsaved, for Keep or Delete
  in the Downloads panel (`downloadKeep`); no pause or resume (WebKitGTK cannot);
- Library (the sidebar's Library button): one search over open tabs, bookmarks, history and
  downloads (`browser_core::library`), links to History, Reading List, Downloads, Snapshots,
  Memory, Notes and Snippets; history rows open (an open tab of that address first), Open in New Tab and Copy Link;
- keyboard shortcuts rebound in the Keyboard Shortcuts sheet (Ctrl+/; typed as `Ctrl+Shift+Y`; Linux has its own action list),
  with the macOS rows Close all tabs (`Ctrl+Shift+K`), Select last tab (`Ctrl+9`), Copy link as
  Markdown (`Ctrl+Alt+C`), Close window (`Ctrl+Shift+W`), Reload without cache (`Ctrl+Shift+R`) and
  Keyboard shortcuts (`Ctrl+/`, a sheet of every key, also a command); `Ctrl+Page Down` and
  `Ctrl+Page Up` step through tabs and Esc stops a loading page;
  `Alt+1`…`Alt+9` switch to space 1–9 (macOS `⌃1`…`⌃9`);
- links from other apps (`browser_core::incoming`, as macOS `open_urls`): the URLs `tarn` is started
  with, and those of a later launch once the window is open (`docs/nsh-plan.md` has the gap), which NSH's single instance hands the running Tarn over D-Bus
  (GApplication `command-line`; not while `TARN_DATA_DIR` is set, so a throwaway profile never
  hands its links to the running Tarn), open as new tabs in the focused window that shows no burner tab,
  or a single one in a mini window while Settings › Browsing › Links from other apps › Open links from other apps in says Mini
  Window (the default): Ctrl+O or Open in Tarn loads it in a tab of the space it would open in, Esc or
  Ctrl+W closes it;
  only what `nav_policy` allows from another app, at most 10 in 10 s, each loaded as a page's link
  (S10) unless it is a loopback link and Settings › Browsing › Links from other apps › Open localhost links from other apps
  is on (the default). A desktop launch cannot be told from a terminal one, so every argument counts
  as another app's link;
- address field: open tabs as "Switch to Tab" rows under a Tabs header (also tabs of the profile's
  other spaces that show the typed page), then History; a right click on the address opens Copy
  Link, Copy Clean Link, Paste and Go and Site Settings…; the command list adds Settings, New Space,
  Edit Space, Private Space, Toggle Sidebar, Close All Tabs, Show Downloads, Duplicate Tab, Show
  History, Sleep Other Tabs, Site Settings, Copy Link as Markdown, Copy Title and Keyboard Shortcuts;
- desktop input: Up and Down pick a suggestion row of the address field or the start card and Enter
  runs it; a right click (or Shift+F10) on a tab or tile opens the Tab panel for that tab; `Ctrl+G` and
  `Ctrl+Shift+G` step through the find bar's matches (fixed keys); icon buttons have tooltips, placed
  beside the toolbar's buttons because one below them would be hidden behind the web view; Clear
  History, Clear Website Data and a snapshot's Delete ask once more before they run;
- split view (`browser_core::split`, session only): two to four panes with headers, dividers that
  drag and even out on a double click, drops on a sidebar row's middle, a pane header or a page;
  a click in a pane's page focuses it through `pressed` (a Linux addition the component emits from
  a click it does not claim), as WebKitGTK keeps the page's pointer events from the shell;
- layout (Settings › Appearance › Layout for `compact_toolbar`, Settings › Appearance › Window and sidebar for `auto_hide_sidebar`): the compact
  toolbar puts Shield, host and page title into one slim field; with the sidebar hidden, resting the
  pointer at the window's left edge slides it in over the page (`browser_core::hover::Hover`) and it
  closes once the pointer has left it;
- tab hover card: resting on a sidebar row shows title, host and path and "Sleeping"
  (`browser_core::hover::{Rest, card_lines}`; Linux has no tab mute); holding Alt shows the larger
  card with a snapshot of an awake tab (`snapshot` command, answered by a `snapshot` event with a PNG
  `data:` URI at most 752 px wide, kept only while the card shows);
- link peek: a Shift-click on a link (`peek {url}`, a Linux event for `PeekLink`, under the pop-up
  rules: user gesture, pop-up rate, `view_policy::popup` with the private-network check) opens the
  link in a card over the page, in a web view with the opener's profile, data store and Shield
  rules (S9); Esc, the backdrop or Close closes it, switching tabs too; its dialogs are declined;
  Open in Tab opens the peeked address in a new tab of the current space when that space has the
  opener's profile, moving the live page with its back history into the tab unless the tab's
  Shield settings differ from the peek's, when it loads the page again;
- memory panel and heavy-tab marks: WebKitGTK gives no process id, so the component reports
  `process {pid}` (a Linux addition) when exactly one new `WebKitWebProcess` below the app appears
  between a load's start and its commit; tabs it cannot tell apart are "Not measured";
- Take Screenshot (Ctrl+Alt+Shift+S or the command bar), a page's full screen that hides the shell,
  window full screen on F11, and back and forward by a two-finger swipe over the page
  (`docs/nsh-plan.md`, P2).

Not ported: Picture in Picture and on-device translation (WebKitGTK has neither, `docs/nsh-plan.md`);
the startup trace is not built yet (`docs/port-backlog.md`).

## Build and test (Docker; no Linux desktop is needed)

```sh
docker build -t tarn-linux-fedora -f linux/docker/fedora.Dockerfile linux/docker
linux/scripts/cargo.sh test --locked            # host tests (Fedora 43 container)
linux/scripts/cargo.sh clippy --all-targets --locked -- -D warnings
linux/scripts/cargo.sh build                    # debug binary in the volume tarn-linux-p2-target
linux/scripts/test-display.sh                   # WebKitGTK tests under Xvfb (ephemeral store); runs scripts/display-tests.sh in the container
linux/scripts/env.sh && linux/scripts/app.sh    # Xvfb + test server + the app; WM=openbox for a WM
linux/scripts/scenario.sh <name> <address> [x y]...   # drives it, writes evidence/<name>.{txt,png}
linux/scripts/mem-at-rest.sh [runs] [binary]    # PSS, process count and idle CPU of a blank window and ten tabs (medians)
linux/packaging/build-all.sh deb-debian|deb-ubuntu|rpm|arch
```

CI (job `webkit-linux` in `.github/workflows/ci.yml`) runs clippy, the host tests and `scripts/display-tests.sh` for `webkit/` in a
`fedora:43` container. GTK runs on one thread per process, so the script runs each display test in a process
of its own. WebKitGTK crashes at process exit after the display test has passed (it disposes its
default context on the main thread, libtest ran the test on another); the script then accepts only exit status 133 or 134
(SIGTRAP or SIGABRT) after a passing test result.

Test-only settings, never in the app or packages: `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1`
(bubblewrap does not run in Docker), `LIBGL_ALWAYS_SOFTWARE=1`, `TARN_TEST_FILTER_KEY` (debug
builds only) and the test certificate `scripts/trust-test-cert.sh` adds to the container's trust
store.

## Shared code

Moved out of this crate, with the macOS app using the same code where it had a copy:
- `nsh-shared/` (crate `tarn-nsh-shared`): theme tokens with the test against
  `crates/ui/src/theme.rs`, the Lucide icons and brand mark, and the generic controls (pill,
  segmented control, switch row, icon button, group, surface card), shared with the mobile app;
- `engine::view_policy`: site levels, navigation and popup verdicts, bursts, the zoom range
  (`engine::delegates` uses its bursts and title cut);
- `shield::groups`: the bundle-to-rule-list conversion and the debug signing key (`crates/app` uses it);
- `browser_core::site`: domain sets from the bundle and their install, the set switches, the warning
  page's words and its click guard; `browser_core::permissions::permission_rows` for the site panel
  (`crates/app` uses them);
- `shield::update`: the daily filter-list update (when it is due, the download and its checks, the
  Settings status line); `src/filter_updates.rs` only schedules it and fetches through `src/fetch.rs`;
- `browser_core::command`: input parsing, `engine_key`, the address label (`display_host`, the text of
  the macOS label `address`); `browser_core::prompts`: the prompt model and what may be remembered (the mobile shell
  uses both). A crashed page reloads once and stays until a page finishes loading, as on macOS.

Still per shell: `src/browser.rs` and the mobile `Shell` keep their own page, tab and event handling
(different effect models and store-id schemes; merging them is a larger change), and the panels,
which differ between the desktop layout and the mobile sheets.

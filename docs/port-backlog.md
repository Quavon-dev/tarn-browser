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

### Bookmark files (2026-12-29)

What it does: bookmarks come in from an HTML file, as every browser saves one, into the folder
"Imported from Bookmark File", and all bookmarks of a profile go out to one.
Shared API: `browser_core::bookmark_html::{read, html, write, summary, EXTENSIONS, EXPORT_NAME}`,
`Core::import_bookmark_file`; ask `Core::import_target` before the picker opens as well.
Reference: `desktop/src/library/import.rs` (`pick_bookmark_file`, `export_bookmarks`),
`desktop/src/menus/more.rs` (`bookmark_files`).

- [x] macOS, Windows, Linux — the Rune desktop shell
- [ ] iOS — `mobile/ios/Tarn`: both in the bookmarks' menu, through the system's document picker
- [ ] Android — as iOS, in `mobile/android/host`; `write` needs a path, so save `html` through the picked document

### Bookmarks bar (2026-12-29)

What it does: the profile's top-level bookmarks and folders in a row above the page, off by default;
a folder opens as a menu with Open All in New Tabs. It takes no room without bookmarks.
Shared API: `browser_core::prefs::BOOKMARKS_BAR`, `browser_core::bookmarks::open_all` (what opens and
what is asked first).
Reference: `desktop/src/marks_bar.rs`.

- [x] macOS, Windows, Linux — the Rune desktop shell
- [ ] iOS — `mobile/ios/Tarn`: on the iPad, under the bar with the address; an iPhone has no room for a
  row, so there only Open All in New Tabs in a folder's menu
- [ ] Android — as iOS, in `mobile/android/host`, the row on tablets

### A mark on a space with its own sign-ins (2026-12-28)

What it does: a key beside the space's name shows that it keeps cookies and site data of its own.
Shared API: `browser_core::space_card::SEPARATE_MARK`; `Space::data_store_uuid` says which space.
Reference: `desktop/src/sidebar.rs` (`separate_mark`), `crates/app/src/sidebar.rs`, `linux/src/ui.rs`.

- [x] macOS, Windows, Linux
- [ ] iOS — `crates/mobile-core/src/state.rs` and `mobile/ios/Tarn`; the list in Settings says it in words
- [ ] Android — as iOS, in `mobile/android/host`

### Downloads, today and drop spots in the sidebar (2026-12-26)

What it does: the downloads open inside the sidebar over their button. The calendar is one row that
names the next event and when it comes; opened, it shows the rest of the day as a line of time with
the picked or next event and Join below. While a tab is dragged, spots at the sidebar's foot bookmark
it, which keeps it open, or move it to the space used last; both can be undone.
Shared API: `browser_core::calendar::{Reads::time_line, TimeLine}`,
`browser_core::tabs::Model::last_target`, `browser_core::undo::Away`.
Reference: `desktop/src/sidebar/downloads.rs`, `desktop/src/sidebar/today.rs`,
`desktop/src/sidebar.rs` (`drop_spots`), `desktop/src/drag.rs` (`Spot`).

- [x] macOS, Windows, Linux — the Rune desktop shell
- [ ] iOS — `mobile/app`: the calendar's rows and a tab held in the list; downloads as a sheet stay
- [ ] Android — as iOS

### Slim notices on glass (2026-12-27)

What it does: the one-line bars for a refused pop-up, a page that does not answer and a link that
opens another app are glass over a secure page (`AGENTS.md`, "Slim notices on glass"). Every other
notice and question stays opaque.
Shared API: `browser_core::floating::slim_notice_pane`, which is `site_card_pane` on a secure page and
the opaque fill on every other; it takes the same `SiteCard` and list of colours.
Reference: `desktop/src/themes.rs` (`slim_look`, `surface`), `desktop/src/state/safety.rs` (`Slim`,
`poll_slim`), `desktop/src/safety.rs` (`bar`). Opaque while a bar moves, changes its size or a button
on it still waits, as a waiting button is drawn at half strength.

- [x] macOS, Windows, Linux — the Rune desktop shell
- [ ] iOS — `mobile/app`: after the site card on glass below, whose blur it needs
- [ ] Android — as iOS

### Site card on glass (2026-12-26)

What it does: the card the shield opens is glass over the page (`AGENTS.md`, "Site card on glass").
Shared API: `browser_core::floating::{SiteCard, SITE_GLASS, site_card_pane}`; the client lists every
colour it draws on the card with the fills under it, and says whether it blurs the whole page there.
Reference: `desktop/src/themes.rs` (`SiteLook`, `site_look`, `site_surface`), `desktop/src/safety.rs`.
The light scheme's green stays below 4.5:1 even on white: a card that draws it stays opaque. The blur
is 130 points wide: at half of that a letter as tall as the card can still be read.

- [x] macOS, Windows, Linux — the Rune desktop shell
- [ ] iOS — `mobile/app/src/ui/mac/popovers.rs`; the native app's site card in `mobile/ios/Tarn`
- [ ] Android — `mobile/android/host/src/main/kotlin/dev/tarn/android/cards/SiteCard.kt`

### The question about a page that does not respond, at Lockdown (2026-12-26)

What it does: a page at Lockdown that stopped responding brings the same question as any other page.
Nothing runs in the page's own world for it.
Shared API: `engine::lifecycle::Hang`; only the client's answer to its ping changes.
Reference: `crates/engine/src/webview.rs` (`ping`), `crates/engine/src/chromium/view.rs` (`ping`),
`crates/engine/src/osr.rs` (`ping`).

- [x] macOS, Windows, the Rune desktop shell
- [ ] Linux — `linux/webkit/src/scripts.rs`: `"ping"` goes through `run`, which answers at once at Lockdown
- [ ] iOS — `mobile/ios/src/scripts.rs`: as Linux
- [ ] Android — `TarnWebView.java`: as Linux; the WebView runs no script at Lockdown, so it needs a way without one

### The library's new pages (2026-12-25)

What it does: the pages of the library lie on grounds of their own (a pale mountain, warm paper for
notes, a dotted board for easels) under a floating bar that names each page, with a large title and
an empty state. A theme derives the grounds from its own colours; High Contrast keeps one colour.
Bookmark folders are cards with the icons of what is inside, over the pages; a site without an icon
gets its letter on a colour of its own. Downloads lie under their day, each file on the colour of its
kind; a running one says about how long it still takes. The history runs day by day, evening first,
with a site's pages read in a row together; the last seven days stand over it, and one picked shows
alone until All Days. An open note lies on paper beside the list of notes, warm in Tarn's own themes, and
stays there once it is saved; where there is no room for both, a way back leads to the list.
A snippet's name stands on a key beside its text.
Shared API: `browser_core::pages::{Ground, ground, surface, letter_tile, notebook, key_cap}`,
`browser_core::bookmarks::{inside, summary, step_among_alike}`,
`browser_core::library::{when, time_left}`, `browser_core::glyphs::file_colour`,
`browser_core::history_days::{days, week, SKY}`.
Reference: `desktop/src/library/frame.rs`, `desktop/src/library/marks.rs`, `desktop/src/library/downloads.rs`,
`desktop/src/library/history.rs`, `desktop/src/library/notebook.rs`,
`desktop/src/library/snippets.rs`, `desktop/src/library/view.rs`, `desktop/src/backdrop.rs` (`ground`).

- [x] macOS, Windows, Linux — the Rune desktop shell
- [ ] iOS — `mobile/app`: the library's pages, laid out for touch
- [ ] Android — as iOS

### Colours of two spaces blend while swiping, and a download ring (2026-12-25)

What it does: swiping between two spaces with themes of their own mixes their colours, following the
fingers; a private space never takes part. A ring around the downloads' button fills while downloads
run, stays empty while a size is unknown, and ends in a check mark for a moment once the last one is
saved. With Reduce Motion the colours change once the fingers let go and the ring does not animate.
Shared API: `browser_core::theme::Tokens::blend`, `browser_core::library::{ring, Ring, SAVED_FOR}`.
Reference: `desktop/src/swipe.rs` (`pull_space`, `let_go_space`), `desktop/src/themes.rs` (`tokens`),
`desktop/src/sidebar.rs` (`downloads_button`).

- [x] macOS, Windows, Linux — the Rune desktop shell
- [ ] iOS — `mobile/app`: the swipe between spaces, the downloads' button
- [x] Android — `crates/mobile-core/src/state.rs` (`blend`), `crates/mobile-core/src/scripts.rs` (`ring`)

### A calendar event with a question (2026-12-25)

What it does: with Attach calendar events on (its own switch, off by default), the chat lists what is
left of today's events, and the one the user picks goes with the question: title, date, times and
place, without links or notes. Such a chat is never saved.
Shared API: `browser_core::ai_features::AiFeature::Calendar`, `browser_core::calendar::as_pill`.
Reference: `desktop/src/state/assistant.rs` (`choose_event`, `attach_event`), `desktop/src/assistant.rs` (`event_menu`).

- [ ] macOS — `crates/app/src/assistant.rs`; the Rune desktop shell has it
- [ ] Linux — `nsh-shared/src/assistant.rs` with the client's `nsh_shared::calendar::Source`; the Rune desktop shell needs a reader of its own
- [ ] iOS — the same, in `mobile/app`
- [ ] Android — the same, in `crates/mobile-core/src/assistant.rs`

### One pop-up per click (2026-12-24)

What it does: each click opens one pop-up, however quickly the user clicks, in place of 3 in 10
seconds; a second one from the same click, or one without a click, shows the blocked pop-up notice.
Shared API: `engine::view_policy::PopupTurn`.
Reference: `crates/engine/src/osr.rs` (`open_link`, `mouse_button`, `key`).

- [ ] macOS — WebKit and Chromium's own views, which get the clicks themselves; offscreen Chromium pages have it
- [ ] Windows — `crates/engine/src/chromium/view.rs`; the Rune desktop shell has it, not tried on a Windows machine
- [x] Linux — `linux/webkit/src/lib.rs` (`turns`), for both shells; WebKitGTK does not tell a link the user opens with a modifier or the middle button from a script's, so it uses the click up
- [ ] iOS — `mobile/ios/src/handler.rs`
- [ ] Android — `TarnWebView.java`

### A page's request for your location (2026-12-23)

What it does: a page that asks where you are gets Tarn's own question, as for the camera, and an
answer kept for the site only at Standard. Before, every page was refused.
Shared API: `engine::PromptKind::Location`, `engine::Event::Prompt`,
`browser_core::permissions::standing` with the kind `location`.
Reference: `crates/engine/src/chromium/location.rs`, `crates/engine/src/osr.rs` (`Permissions`),
`crates/engine/src/delegates.rs` (`location_permission`), `desktop/src/safety.rs`.

- [x] macOS — WebKit asks from macOS 27, where `WKUIDelegate` has the call; Chromium on every version
- [x] Windows — `crates/engine/src/chromium/view.rs`; not tried on a Windows machine
- [x] Linux — `linux/webkit/src/lib.rs` (`permission`). The Rune desktop shell asks too; only its Chromium development build refuses every page, since Chromium's only source on Linux is Google's service, which stays off
- [ ] iOS — `webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:` (iOS 27) in `mobile/ios`, and `NSLocationWhenInUseUsageDescription` in `mobile/app/nsh.json`
- [x] Android — `TarnWebView.java` (`onGeolocationPermissionsShowPrompt`)

### Cancel button while picking an element (2026-12-23)

What it does: while Zap Element or Capture Element waits for a click, the line over the page has a
Cancel button besides Esc.
Shared API: `engine::page_scripts::STOP_PICKING`, `engine::WebView::stop_picking`.
Reference: `desktop/src/picker.rs`.

- [x] macOS
- [ ] Windows — `view_windows.rs` has `stop_picking`; `crates/app/src/zaps.rs` shows no line to put the button on
- [ ] Linux — run the script from `linux/webkit` and add the button in `linux/src/ui/tools.rs`
- [ ] iOS — run the script in `mobile/ios` and add the button in `mobile/app/src/ui/panels.rs`
- [ ] Android — the same through `TarnWebView`

### Search for selected text (2026-12-25)

What it does: the menu of text selected on a page has "Search with" the user's search engine, which searches for its first
200 characters in a new tab of the same space, always as a search and never as an address or a bang. Not at Lockdown or in a
burner tab.
Shared API: `browser_core::command::{search_label, selection_search}`; on mobile the view's `searchMenu` prop and
`searchSelection` event, which `mobile_core`'s `Shell::search_selection` answers.
Reference: `mobile/ios/src/handler.rs` (`search_element`), `mobile/ios/src/scripts.rs` (`search_selection`).

- [ ] macOS — the page's menu in `crates/app`, for WebKit and Chromium; the Rune desktop shell has it
- [ ] Windows — the same as macOS on Chromium
- [ ] Linux — the `context-menu` of `linux/webkit`; the Rune desktop shell has it
- [ ] iOS — the native app has it and does not ship yet ("iOS's native app"); `CHANGELOG.md` names it with the first
  client that ships it
- [x] Android — the text selection action mode of `PageView`

### The "Not Secure" mark from the page's commit on (2026-12-24)

What it does: the address is marked as not secure from the commit of a page over plain HTTP or under a certificate
the user trusted on, also while it still loads. A certificate warning, a page that could not be loaded and one that has not
committed yet show only the host, without mark or lock; the card says what is wrong.
Shared API: `browser_core::command::Connection`, which the Rune desktop shell uses; `browser_core::command::address` says whether an address is plain.
Reference: `crates/mobile-core/src/shell.rs` (`loaded`, `not_secure`).

- [ ] macOS — `crates/app/src/toolbar.rs` (`address_text`) judges the address alone
- [ ] Windows — the same as macOS
- [ ] Linux — `linux/src/ui.rs` and `linux/src/ui/chrome.rs` judge the address alone (`display_host`, `address`)
- [x] iOS
- [x] Android

### Split views after a restart (2026-12-25)

What it does: the split views of every space, with their dividers, come back after a restart. One with a private tab is
never kept.
Shared API: `browser_core::split::Splits::kept` and `restored`.
Reference: `crates/mobile-core/src/shell.rs` (`restore_splits`, `keep_splits`).

- [ ] macOS — `Browser::splits` in `crates/app/src/browser.rs`; a split belongs to one window
- [ ] Windows — the same as macOS
- [ ] Linux — `linux/src/browser.rs`
- [ ] iOS — the native app has it and does not ship yet ("iOS's native app")
- [x] Android

### A download address on the local network typed into a new tab (2026-12-25)

What is missing: the address of a file on a local server, typed into a new tab, is refused as a download, as no page
of that server has opened yet. Letting it through touches a protection (threat model S10, S11), so it stays as it is until a
maintainer decides.

- [ ] Android

### Service workers and Add to Home Screen on iOS (2026-12-24)

What it does: a page may keep a service worker and be added to the home screen. WKWebView allows both only with Apple's
default-browser entitlement (`docs/mobile-plan.md`, "iOS as the default browser").
Shared API: none yet.
Reference: none yet.

- [ ] iOS — after Apple has approved the entitlement

### An extension's menu entries after a restart (2026-12-24)

What it does: entries an extension adds with `contextMenus.create` are there again after Tarn restarts. An extension creates
them once, when it is installed, so today they are missing from the page menu until its background page adds them again.
Shared API: to add in `browser_core::tarn_ext`: the router keeps `menus` in memory only; store them per profile and install,
and drop them with the extension.
Reference: none yet.

- [ ] macOS
- [ ] Windows
- [ ] Linux
- [ ] iOS
- [ ] Android

### iOS's native app (2026-12-24)

What it does: the iPhone's and iPad's screens are drawn in Swift and SwiftUI instead of NSH, over the same commands and parts as
Android's. It is built with `mobile/ios/Tarn.xcodeproj` and does not ship yet; releases still package `mobile/app`. As on Android, closing the private space
or a burner tab there stops its downloads, the private space after asking; in `mobile/app` they go on.
Shared API: `mobile_core::session::Session`, `mobile/ios/Tarn/Core/tarn.h`.
Reference: `mobile/android/host/src/main/kotlin/dev/tarn/android` (the same screens in Kotlin), `mobile/app/src/ui`.

- [ ] iOS — to do: the switch of CI and releases to the Xcode project

### Floating glass chrome and the lake start page (2026-12-23)

What it does: the bar, menu, site card, tab overview and search float over the page as glass in the
theme's colours, a theme is picked from the page menu, and the start page can draw a mountain lake in
the theme's colours (Settings › Appearance › Backdrop). Address bar style, tab cards, shrinking and a left-handed bar are switches in
Settings › Appearance. On desktop the start page's Themes and Shield buttons show when the pointer
or the keyboard comes to its bottom right corner.
Shared API: `browser_core::floating`, `browser_core::theme_library::{offers, take, set_lake, backdrop_tone, facing}`, `backdrop::Scene::ink`,
`browser_core::prefs::{PLUS_BAR, TAB_CARDS, SHRINK_BAR, LEFT_HANDED}`, `browser_core::sidebar::start_favourites`,
`Theme::floating` in `nsh-shared`.
Reference: `crates/app/src/float.rs`, `mobile/app/src/ui/phone.rs`, `mobile/app/src/ui/gesture/bar.rs`, `mobile/ios/src/webkit.rs` (`set_covered`).

- [x] macOS — on macOS 26 over WebKit pages; Chromium tabs and earlier systems keep the page beside the sidebar
- [x] Windows — beside the page, see-through over the start page (`docs/windows-plan.md` §8)
- [ ] Linux — the same shapes, solid, in `linux/src/ui`
- [ ] iOS — iPhone has it; the iPad's sidebar, toolbar and start page have it in the native app only, which does
  not ship yet
- [x] Android — `mobile/android/host/src/main/kotlin/dev/tarn/android/glass`, on phones and tablets

### Clear Site Data in the site card (2026-12-24)

What it does: "Clear Site Data…" in the site card asks, then deletes the cookies, storage and caches of the site of the page, the
elements hidden there and the certificates trusted for it, and loads the page again.
Shared API: `mobile_core`'s `Shell::clear_site`, the web view command `clearSite` and event `siteCleared` (`docs/mobile-plan.md` §2).
Reference: `crates/app/src/browser/events.rs` (`clear_site`), `TarnWebView.clearSite`.

- [x] macOS
- [x] Windows
- [ ] Linux — `linux/src/browser` and the site card
- [ ] iOS — `clearSite` in `mobile/ios/src/component.rs` (`WKWebsiteDataStore`, as `engine::DataStore::clear_site_data`) and the row in `mobile/app/src/ui/panels.rs`
- [x] Android

### Trying a failed download again (2026-12-23)

What it does: a download that failed keeps its address, and Try Again in the downloads list loads it
once more through the tab's normal download checks. Only a plain GET of a web address, never a form.
Shared API: `engine::downloads::retry_url`, `browser_core::library::retry`.
Reference: `crates/app/src/downloads.rs` (`retry_download`), `linux/src/browser/pages.rs` (`retry_download`).

- [x] macOS
- [x] Windows
- [x] Linux
- [ ] iOS — `crates/mobile-core/src/scripts.rs` (`download`) keeps the file name where the desktop clients keep the address; send the address and method with `failed` from `mobile/ios/src/transfers.rs` and add the button in `mobile/app/src/ui/panels.rs`
- [ ] Android — the same, with the address from `Downloads.java`

### Opening a pop-up over the limit once (2026-12-23)

What it does: the notice for a pop-up refused over the limit of 3 in 10 seconds offers to open it once.
Shared API: `engine::nav_policy::popup_blocked_notice`, `engine::view_policy::POPUP_BURST`.
Reference: `crates/app/src/browser/events.rs` (`Event::PopupBlocked`), `linux/src/browser.rs` (`blocked`).

- [x] macOS
- [x] Windows
- [x] Linux
- [ ] iOS — the notice shows without the offer; set `open_offer` for the reason `popup_limit` in `crates/mobile-core/src/events.rs`
- [ ] Android — the same; `onCreateWindow` does not know the address yet, so the pop-up's address has to be caught without opening it

### Closing a pop-up tab that only downloaded a file (2026-12-23)

What it does: a tab a page opened whose first load became a download closes and the opener comes back,
instead of a blank tab staying in front.
A pop-up opened empty and then sent to the file (`window.open('')`) closes too on macOS with WebKit,
except at Lockdown; the other engines keep it open.
Shared API: `engine::Event::OnlyDownloaded`, `browser_core::tabs::Model::after_popup`.
Reference: `crates/engine/src/delegates.rs` (`became_download`), `crates/app/src/browser/context.rs` (`close_popup`).

- [ ] macOS — done on WebKit; Chromium tabs keep the blank tab, because a CEF download may not outlive its browser: hide the browser until the download ends, then send the event from `crates/engine/src/chromium/downloads.rs`
- [ ] Windows — the same as macOS on Chromium
- [x] Linux
- [x] iOS
- [x] Android

### Everyday page fixes (2026-12-23)

What it does: Retry loads the address that failed; a notice goes with its page; a tab that waits for an
answer has a badge; camera and microphone can be denied for good; a refused sign-in says so and
keeps the user name; a refused address scheme is named; a page's Print button prints; a dropped file
opens.
Shared API: `browser_core::page_ops::retry`, `browser_core::prompts::{remembered, WRONG_SIGN_IN}`,
`engine::view_policy::SIGN_IN_STOPPED`, `engine::nav_policy::{link_open, scheme_blocked_notice}`.
Reference: `crates/app/src/browser/events.rs` (`retry_failed`, `queue_prompt`), `crates/app/src/browser.rs`
(`PageState::turn_page`, `drop_files`), `crates/app/src/sidebar.rs` (`waiting_badge`),
`crates/app/src/content.rs` (`question`), `crates/engine/src/delegates.rs` (`print_frame`).

- [x] macOS
- [ ] Windows — built from the same code, not run there: check the sign-in and scheme notices. `Browser::drop_files` does nothing there until a drag from a Chromium page (a `DownloadURL` drag too) is refused as `is_own_drag` does in `vendor/gpui/src/platform/mac/window.rs`
- [ ] Linux — `linux/src/ui.rs` (Retry, sign-in text, badge), `linux/src/browser.rs` (notices, remembered answers), `linux/webkit/src/lib.rs` (`authenticate`: wrong-password state and stop notice; blocked schemes; WebKitGTK's `print` signal; `link_open` in place of its own click test); a file drop target. The Rune desktop shell has the Print button and the file drop
- [ ] iOS — `mobile/app/src/ui/bars.rs` (Retry), `nsh-shared/src/question.rs` (sign-in text), the tab list's badge; `mobile/ios/src/handler.rs` (wrong-password state, stop notice, `RejectProtectionSpace`), `mobile/ios/src/component.rs` (scheme notice)
- [ ] Android — Retry and the remembered answers are done; still missing: a page's own Print button, the badge of a waiting tab (`crates/mobile-core/src/state.rs`), the wrong-password text and the stop notice (`TarnWebView.onReceivedHttpAuthRequest` counts the attempts), the notice for a refused scheme (`mobile/android/rust/src/policy.rs`) and a drop target for files

### Chromium and Safari extensions in a space with its own sign-ins (2026-12-24)

What it does: a space can keep its own cookies and site data. On macOS its tabs always open in
WebKit and run no Safari extensions, and on every client an extension's `cookies` calls and its own
pages see the profile's cookies, not the space's.
Shared API: `browser_core::ProfileRuntime::data_of` and `stores`, `Model::space_of`.
Reference: `crates/engine/src/chromium` (Windows: one Chromium profile per store), `crates/app/src/browser/views.rs`.

- [ ] macOS — one Chromium profile per store in place of the only one, with its cookie bridge; Safari extensions loaded into each store of the profile
- [ ] Windows — `cookies` calls answered from the store of the tab they concern
- [ ] Linux — the same in `linux/webkit/src/extensions/mod.rs` (`cookies`)
- [ ] iOS — the same in `crates/mobile-core/src/extensions.rs`
- [ ] Android — the same in `crates/mobile-core/src/extensions.rs`

### Local password suggestions (2026-12-20)

What it does: click a login field, or run Fill Password from the command palette, and approve a
saved login, or add one. Settings offers a per-profile import from Safari. Off by default. See
`docs/local-passwords.md`.
Shared API: `browser_core::passwords` (vaults), `engine::logins` (origins, usernames and the export
reader), `browser_core::palette::Command::FillPassword` with `State::passwords`.
Reference: `crates/app/src/settings/privacy.rs`, `crates/app/src/passwords.rs`,
`crates/engine/src/passwords.swift`; in the Rune shell `desktop/src/passwords.rs` and
`desktop/src/settings/protection.rs`.

- [x] macOS WebKit, in today's app and the Rune shell
- [ ] macOS Chromium and Windows — CEF integration and secure account storage
- [ ] Linux — integrate WebKitGTK and the system secret service
- [ ] iOS — native credential picker and storage
- [ ] Android — native credential picker and storage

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
- [ ] Android — the tablet's toolbar in `mobile/android/host/src/main/kotlin/dev/tarn/android/tablet/Toolbar.kt`, with a pointer at the top edge

### Dragging a finished download out of the downloads list (2026-12-07)

What it does: a finished download whose file is still there can be dragged from the downloads list
to Finder, Explorer or another app, which gets a copy; the file stays where it is.
Shared API: `browser_core::library::draggable` (which rows), `platform::file_drag::drag_file`
(the drag itself, from the native window `engine::native_window` returns).
Reference: `crates/app/src/downloads.rs` (`row`), `crates/platform/src/file_drag.rs`.

- [x] macOS
- [ ] Windows — `platform::file_drag::drag_file` returns `false`; it needs an OLE drag source (`DoDragDrop` with an `IDataObject` of the file's shell item and an `IDropSource`), which `windows-sys` in `crates/platform` does not wrap
- [ ] Linux — NSH 0.11.0 has file drop events and drags inside the app, but no drag out of it and no handle to a view's GTK widget, so a `gtk::DragSource` has nothing to attach to; the downloads list is `linux/src/ui/panels.rs`
- [ ] iOS — a `UIDragInteraction` on the downloads row in `mobile/ios`, handing the file's `NSItemProvider`; NSH 0.11.0 has no drag out of the app
- [ ] Android — `View.startDragAndDrop` with a `ClipData` of the file's content URI in `mobile/android/host`; NSH 0.11.0 has no drag out of the app

### Arrow keys in first-run setup (2026-12-05)

What it does: in first-run setup the arrow keys move between the looks, the tab placements and the
Shield levels and pick the one they land on, and Tab stays inside setup instead of reaching the
browser behind it.
Shared API: `browser_core::focus::arrow_choice`, and `browser_core::onboarding::tour::arrow_key`
for Left and Right on the looks.
Reference: `crates/app/src/onboarding.rs` (`arrow_keys`, `setup_tab`), `crates/app/src/onboarding/tour.rs`.

- [ ] Linux — the arrow keys move and pick (`nsh-shared/src/tour.rs`); keeping Tab inside setup needs NSH: nsh-base 0.11 has no inert or focus-scope prop, and `key_focus::is_stop` in `nsh-platform-linux` checks only a view's own `can_target` and visibility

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
Reference: `crates/app/src/blocking.rs`, `crates/mobile-core/src/cert.rs`, `mobile/app/src/ui/cert.rs`.

- [x] macOS
- [x] Windows — in the Rune desktop shell too, with the same Windows Hello or password check; neither
  shell's check has run on a Windows PC yet
- [ ] Linux — `NetworkSession::allow_tls_certificate_for_host` (pinned `webkit6` 0.6.1) takes the
  exact certificate and holds for one network session, and Tarn already keeps one per profile and a
  separate one for the private space, so profile scope and never in a private space are possible.
  Still missing: it names no port, so an exception would hold on every port of the host, and it
  cannot be withdrawn, so a removed exception holds until the profile's session is replaced or
  Tarn quits. Both must be answered before the way through ships (`docs/nsh-plan.md` §4)
- [x] iOS
- [x] Android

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
- [ ] Android — completes only after a character typed at the end: `type` hands `Session` the text without the caret, which Compose knows (`phone/Field.kt`)

### A tab keeps its live page when it moves to another window (2026-12-05)

What it does: showing a tab in another window, Open in Tab of a link peek and Open in Tarn of the
mini window move the live page with its back history and state, instead of loading it again.
Shared API: none; the shell moves the native view.
Reference: `crates/app/src/tear_off.rs`, `crates/app/src/link_peek.rs` (`link_peek_to_tab`).

- [x] macOS
- [x] Windows
- [ ] Linux — an NSH native component cannot hand its `WebKitWebView` to another, so
  `linux/src/ui.rs` (`open_window`), `linux/src/browser/link_peek.rs` and the mini window load the
  page again; GTK 4 can reparent the widget, so this needs a way in NSH or `linux/webkit` to
  give one component's view to another
- [ ] iOS — Open in Tarn of the mini window moves its live page; Open in Tab of a link peek (`crates/mobile-core/src/link_peek.rs`, `peek_to_tab`) loads the page again, so a peeked page's dialog is declined instead of moving to a tab with it; the `TarnWebView` inner could be re-keyed to the new tab's component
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
- [ ] iOS — pointer drag and Move Up and Move Down are done; a touch long-press drag, of bookmarks as of tab rows and tiles, is not built yet: NSH 0.11's `drag_value` starts one by finger after a long press
- [x] Android — the tablet's sidebar, by touch and pointer

### Haptics on desktop trackpads (2026-12-03)

What it does: a haptic trackpad answers a toggle, a closed tab, Reload, a copy or a rejected
address with a tap, as iOS and Android do; Settings › Appearance › Haptics switches it off.
Shared API: `browser_core::haptics` (events and their kind), `browser_core::prefs::HAPTICS`.
Reference: `nsh-shared/src/haptics.rs`, the `play` call sites in `mobile/app/src/ui`.
The Rune desktop shell also taps once when a dragged tab or folder snaps into the Favorites, a
folder, a group or a split (`browser_core::sidebar_lines::Snap`).

- [x] macOS — `platform::haptics`, Haptics row in Appearance › Motion
- [ ] Windows — haptic touchpads through `Windows.Devices.Haptics`, with the same row
- [x] iOS — the tap of a dragged tab is open
- [x] Android — as iOS

### Extension servers (2026-12-03)

What it does: an extension's own pages read across origins from, and reach on the user's network, the
servers the user granted that extension, through `permissions.request` or Settings › Extensions.
Shared API: `browser_core::tarn_ext::servers` (`Servers::rules`, `cors_patterns`, `question`) and
`Runtime::{page_servers, server_grants, set_server, servers_answered}`.
Reference: `crates/engine/src/tarn_webkit.rs` (`ExtensionPage::set_servers`), `crates/app/src/tarn_ext.rs`
(`refresh_servers`, `ask_servers`), `crates/app/src/settings/extensions.rs` (`extension_servers`).

- [x] macOS
- [ ] Windows — a gap until CEF can let one origin read one server (`docs/windows-plan.md` §8); then
  drop the `cfg(windows)` refusals in `crates/app/src/tarn_ext.rs` and `native::PAGE_SERVERS` in
  `desktop/`, and show the Settings list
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
  `mobile/app/assets/brand/icon-original.png`); NSH's packager 0.11.0 refuses `CFBundleIcons` in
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
- [ ] iOS — iPad only (phones: gap in `docs/mobile-plan.md`): the native app opens the window for
  a link it is handed (`appLink`, `mobile/ios/src/mini_window.rs`). iOS hands `http(s)` links only
  to a browser holding Apple's default-browser entitlement (`com.apple.developer.web-browser`);
  once Tarn holds it, set `mobile_core::device::RECEIVES_LINKS` for iOS so the setting shows.
  Before that, move its title clear of the window controls iPadOS 26 draws over that corner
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

- [ ] macOS — the Rune desktop shell opens DevTools in a window of its own, which Move Inspector to
  Other Side puts at the screen's edge (`OsrView::move_inspector`)
- [ ] Windows — DevTools still opens in a window of its own (`on_before_dev_tools_popup`); docking
  needs the inspector browser as a second child window placed by `relayout`; the Rune desktop shell
  has no Move Inspector there either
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
NSH clients use the `"certificate"` kind with `browser_core::prompts::{title, meaning}` and
`browser_core::glyphs::glyph`, and `view_policy::may_ask_credentials` for the origin check.
Reference: `crates/engine/src/delegates.rs` (`auth_challenge`, `keychain_identities`),
`crates/engine/src/chromium/view.rs` (`on_select_client_certificate`, `ask_certificate`),
`crates/app/src/content.rs` (`question`), `crates/app/src/browser/events.rs`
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
- [ ] iOS — NSH 0.11's `SceneDelegate` handles no Home Screen quick action (`windowScene:performActionForShortcutItem:completionHandler:`, `UISceneConnectionOptions.shortcutItem`); needs an NSH change
- [x] Android — launcher shortcuts


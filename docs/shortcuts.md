# Shortcuts

The macOS defaults (Windows and Linux use <kbd>Ctrl</kbd> where macOS uses <kbd>⌘</kbd>). Most can
be changed in the Keyboard Shortcuts sheet (⌘/), on Android in Settings › Shortcuts; tab and space
numbers, Esc, Undo/Redo and ⌘Q stay fixed. On Linux, Reader is <kbd>Ctrl+Alt+E</kbd>, since
<kbd>Ctrl+Alt+R</kbd> rotates the split layout. On Windows and Linux, Show or Hide Inspector
is <kbd>Ctrl+Shift+I</kbd>, the key other browsers there use.

| | |
|---|---|
| <kbd>⌘T</kbd> / <kbd>⌘L</kbd> | New tab / edit the current address |
| <kbd>⌘W</kbd> / <kbd>⇧⌘T</kbd> | Close tab / reopen closed tab |
| <kbd>⌘1</kbd> … <kbd>⌘9</kbd> · <kbd>⌃⇥</kbd> | Select a tab · most recently used tab (hold ⌃ to pick) |
| <kbd>⌃1</kbd> … <kbd>⌃9</kbd> | Switch space |
| <kbd>⌃⌘N</kbd> | Split View |
| <kbd>⇧</kbd>-click a link | Link peek |
| <kbd>⌥⌘R</kbd> | Reader |
| <kbd>⌘S</kbd> | Show or hide the sidebar |
| <kbd>⇧⌘N</kbd> | Private space |
| <kbd>⌘/</kbd> | All shortcuts |

## Full shortcut list

| Keys | Action |
|---|---|
| ⌘N | New window |
| ⌘T | New tab: the start page, with the cursor in its search; with Settings › New tab opens › Command card, the command palette over a shown page, otherwise the command card |
| ⌘L | Edit the current tab's address in the command palette |
| → | In the command palette, with the cursor at the end: the highlighted row's actions (Esc goes back) |
| ⌘W | Close tab (pinned tabs and tiles are unloaded, not removed) |
| ⇧⌘T | Reopen closed tab |
| ⇧⌘K | Close all tabs |
| ⌘1 … ⌘8 / ⌘9 | Select tab 1–8 / the last tab (in sidebar order) |
| ⌃⇥ / ⌃⇧⇥ | Recent-tab switcher: hold ⌃, press ⇥ to step through tabs, most recently used first; the Keyboard Shortcuts sheet's ⌃Tab choice can make it step down the tab list instead |
| ⌃⇟ / ⌃⇞ | Next / previous tab (wraps around) |
| ⇧⌘C | Copy link of the current tab |
| ⌥⇧⌘C | Copy link as Markdown, `[title](url)` (Copy Title is in the Tabs menu) |
| ⌃⌘N | Open or close Split View: the current tab beside the space's last used tab outside a split, or a copy of it |
| ⌃⌘] / ⌃⌘[ | Focus the next / previous split pane |
| ⌃⌘S | Swap the focused split pane with the next one |
| ⌃⌘R | Rotate the split layout: side by side or stacked |
| ⌃⌘W | Remove the current tab from Split View |
| ⌥⌘S | Screenshot of the visible page to Downloads and the clipboard (Save Page as PDF is in the File menu) |
| ⌃⌘P | Picture in Picture for the page's largest playing video |
| ⌥⌘I | Show or hide Web Inspector (DevTools in Chromium tabs) when the page allows inspection |
| ⌘/ | Keyboard shortcut cheat sheet |
| ⌘D | Pin or unpin the current tab |
| ⌥⌘G | New tab group (with the current tab) |
| ⇧⌘D | Bookmark the current tab |
| ⇧⌘A | Library: open tabs, history and bookmarks |
| ⇧⌘J | Recent downloads |
| ⌥⌘B / ⌘Y | Manage bookmarks / show history (open the library) |
| ⌥⌘R | Reader |
| ⌥⇧⌘N | Burner tab |
| ⌘M | Minimize the window |
| ⌃⌘F | Enter or exit full screen |
| ⌘H / ⌥⌘H | Hide Tarn / hide other apps (Show All is in the Tarn menu) |
| ⌘[ / ⌘] | Back / forward |
| ⌘R | Reload (the arrow spins while the page loads) |
| ⇧⌘R | Reload without cache |
| ⌘F / ⌘G / ⇧⌘G | Find in page / next / previous |
| ⇧⌘F | Find in tabs |
| ⌘P | Print |
| ⌘S | Show or hide the sidebar |
| ⌥⇧⌘T | Tabs on top: a strip of tabs above the page in place of the sidebar, and back |
| ⌘, | Settings window (Shield level, site overrides, history); ⌘W or Esc closes it |
| ⌘= / ⌘- / ⌘0 | Zoom in / out / reset |
| ⌃1 … ⌃9 | Switch space |
| ⇧⌘S | New space: pick a profile or create a new, fully separate one; name, colour and icon |
| ⇧⌘N | Private space (memory only) |
| ⌘Z / ⇧⌘Z | Undo / redo |
| ⇧-click a link | Open it in a peek over the page; Open in Tab (⌘O) keeps its history, Esc, ⌘W or a click outside closes it |
| ⌘O in a mini window | Open in Tarn: the link from another app moves with its history into a tab; Esc or ⌘W closes it |

Trackpad (Settings › Browsing › Tabs › Trackpad gestures): swipe left or right over the sidebar to switch
spaces; swipe over the address field to step through tabs; swipe right over the toolbar to show the
sidebar. The mouse's back and forward buttons always navigate.

A video playing with sound moves into Picture in Picture when you switch to another tab, and back
into its page when you return (Settings › Browsing › Tabs › Picture in Picture when switching tabs; macOS
WebKit tabs and Windows).


## How tabs, spaces and the address field behave

**Address field and command bar**

- An address already open in the profile offers Switch to Tab first (other spaces show their name).
- An action name ("settings", "new space") or a leading `>` lists app actions with their shortcuts.
- Typing the start of an address you have typed or bookmarked before, or have open, completes it in
  place (the added part selected: type on to replace it, Backspace drops it, → keeps it).
- Arrows or Tab / ⇧Tab move the selection, Enter runs it, Esc or a click elsewhere closes the field.

**Site settings and space rules**

- The Shield badge in the address field opens Site Settings for the page: Shield level for the
  site, zoom, mute, the permissions remembered for it, Clear Site Data… and whether the connection
  is encrypted; the profile-wide level is set in Settings.
- Its "Always open in" picks a space for the host: new tabs of it (links from other apps, ⌘-clicks,
  links that open a new window and addresses typed into a new tab) then open there, while a
  script's pop-up (which keeps its opener) and links followed inside a tab stay put. Settings ›
  Protection › Sites lists and removes them; the private space neither sends tabs elsewhere nor
  receives them.
- Mute Site (Tabs menu, a tab's menu or the toolbar's menu) silences a host in the profile; an
  unmute button shows in the address field while the page is muted.

**Tabs, pinned tabs and spaces**

- ⌘-click (Ctrl on Windows) or a middle-click on a link opens it in a background tab, ⌘⇧-click in a
  tab in front, ⇧-click in a peek over the page.
- On macOS, files dropped on the sidebar or the start page open as with Open File….
- Drag tabs between the tile grid, the pinned section, folders and the tab list.
- A pinned tab or tile remembers the page it was pinned on. A pinned tab's row shows × while it is
  there and − once it shows another page; − takes it back (Return to &lt;host&gt; in the tab's menu
  and the Tabs menu, next to Set Pinned URL to Current Page).
- A folder's Make Live Folder… takes a feed or a GitHub pull request or issue list; whenever you
  open that page, the folder fills with its 25 newest items, marked until you open them. Tarn reads
  the page you opened and makes no request of its own.
- Settings › Appearance › Group pull requests (off by default) gathers tabs opened on a pull or
  merge request in a Pull Requests group under the pinned tabs, above Tidy.
- Rename… (or a double-click on the row) gives a tab its own title until Reset Title.
- Resting the pointer on a tab row shows its full title, address and state.
- Right-click a space (its name or icon) and choose Edit Space… to change its name, colour and icon.
- The Dock menu (the jump list on Windows) opens a New Private Window or a New Burner Window.

**Sleeping tabs and memory**

- Tabs without a live page are dimmed; Sleep Tab and Sleep Other Tabs unload them on demand.
- Library › Memory (or Show Memory Use in the command bar) lists the space's tabs by the memory and
  CPU of their web content process, with Sleep per tab and Sleep All Inactive Tabs; the sidebar's
  heavy-tab dot ranks by the same figures. Chromium tabs count by their renderer process.
- Once awake background tabs hold more than 1 GB together, the heaviest of those unused for ten
  minutes sleep, pinned tabs only after 30 minutes unused (tabs playing media stay awake; off when
  sleeping is Never).
- On macOS and iOS, a WebKit tab off screen for a minute or two drops the processes WebKit keeps
  for its earlier pages: the page you left, what you typed into it and its history stay, and Back
  loads the earlier page again (also when sleeping is Never).
- Back, Forward or Reload to a page a form was sent for that is no longer kept asks before sending
  the form again; a page's own `history.back()` or a swipe never sends it and leaves a notice
  instead (macOS and iOS; Chromium tabs show their own page for it).
- On every client, a background tab whose page has form input you typed stays awake until you
  sleep it yourself, up to four beyond the live-tab limit (a page can use this to keep its own tab awake, as with media), and a tab that
  slept scrolls back to where you left it; neither applies under Lockdown, where no script of
  Tarn's runs on the page.


## Search shortcuts

With Settings › Browsing › Search shortcuts on (it is off at first), a `!key` before or after your
words searches that site instead of your search engine: `!yt cats` or `cats !yt`. A shortcut on its
own opens the site. Common ones: `!g` Google, `!b` Bing, `!ddg` DuckDuckGo, `!yt` YouTube, `!w`
Wikipedia, `!wa` Wolfram|Alpha, `!gh` GitHub, `!so` Stack Overflow, `!mdn` MDN, `!crates`
crates.io, `!npm` npm, `!r` Reddit, `!a` Amazon, `!gm` Google Maps, `!gt` Google Translate. The
full list is `BANGS` in `crates/browser-core/src/command.rs`.

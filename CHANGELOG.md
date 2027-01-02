# Changelog

All notable changes to Tarn are documented in this file. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and Tarn follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- On Windows the new desktop app can go on when its Chromium is too old and no newer Tarn is out yet.
  The message that pages are closed offers Continue Anyway, asks a second time and says what the risk
  is: known security holes that a website could use to take over the computer. It lasts 24 hours, for
  at most two weeks, and a bar in every window says so and ends it with one click. Private spaces,
  burner tabs, agents and sites at Lockdown stay closed.
- The Rune desktop preview fills saved passwords in WebKit tabs on the Mac, as Tarn does today. Turn on
  AutoFill passwords in Settings › Privacy & Shield, then click a login field or use Fill Password in
  the command palette or the Edit menu. Each fill asks for Touch ID or your login password.
- The small windows and bars of the Rune desktop preview share one look of floating glass: find on page,
  device sizes, local servers and the hints for picking on a page. A new space asks for its name first
  and keeps colour, icon and theme one click away, and the question before an extension is installed
  is set out line by line. Editing an address starts at the site's name.
  With tabs on top, New Tab Group takes the open tab, a group's tabs wear its colour, and tabs and
  groups can be renamed there too. The card of a tab pointed at and the icons for a folder or group are
  glass as well, and the message that an update is ready no longer looks like a warning.
- A page that does not load in the Rune desktop preview says in plain words whether the site was not found,
  you are offline, the site does not answer or the connection is not secure, and what to do about it.
  Return tries again, and a page that failed while you were offline loads once you are back online.
- The private space in the Rune desktop preview has a clear label with a ✕, in every layout. Closing it, there,
  from the menu or with Close Private Space, clears everything in it at once and takes you back to where
  you were; it asks first only while a download runs. It fades in and out, says in two lines what it does
  and does not hide. The start page of a burner tab looks the same under its own name.
- The reader in the Rune desktop preview keeps the bullets, numbers, quotes and code of an article, names
  its author and date once, and fades in and out. Its bar slides away as you read down and comes back
  on the way up; one Aa button holds the text size, the width and the paper: White, Sepia, Dark or
  Tarn's own, which the sidebar takes on too.
- A link preview in the Rune desktop preview grows out of the link you clicked and goes back to it, over a
  softly dimmed page. It has one floating bar of glass, and Open as Tab lets it grow into the tab.
  An extension's sign-in page that cannot open says so, and why, with Cancel right below.
- The first start of the Rune desktop preview opens with a longer flight over the lake: two lights draw
  the mark on the peak and its glyphs fly into the icon. The lake stays behind every step of setup.
- The assistant in the Rune desktop preview floats beside the page as a second sidebar of the same glass.
  It can be turned on right there, its commands say in plain words what they do, long questions no
  longer run out of their bubble, and saved chats are grouped by day.
- Settings › Appearance in the Rune desktop preview shows every theme and tab layout as a small Tarn
  window with the theme's own backdrop. The theme store, adding a theme and editing one are right
  under the themes, and the colour editor names what each colour is for. High Contrast draws a clear
  outline around the open tab and the address field.
- The look step of setup in the Rune desktop preview shows one live window as Tarn will look, with your
  tabs on the side or on top, and has a button to the theme store.
- Settings in the Rune desktop preview open with your Shield card. Explanations are one line, with the rest
  behind an ⓘ, and what you seldom change waits under More. Themes, tab layout and colours are together
  under Appearance.
- In the Rune desktop preview the downloads open inside the sidebar, growing up from their button, with
  progress, pause and cancel, and a button that shows a finished file in its folder. With tabs on top
  or the sidebar hidden they open as a menu.
- The calendar in the Rune desktop preview is one row, Today, that says what comes next and when. A
  click opens the rest of your day as a line of time, with the next event and Join below it.
- While you drag a tab in the sidebar of the Rune desktop preview, two spots appear at its foot: one
  bookmarks the page and keeps the tab open, the other moves the tab to the space you used last.
  Both can be undone.
- A WebKit page's right-click menu in the Rune desktop preview has Zap Element…, and always shows Back
  and Forward beside Reload, greyed out while there is nowhere to go.
- Questions of a site in the Rune desktop preview say what it wants in one line, without "https://", and
  Allow Once is the button that stands out. Stop Asking shows from a site's second question on. Blocked
  pop-ups, pages that hang and links to other apps are one slim line with a cross, and warnings about a
  site stand in the middle of the window.
- The bottom of the sidebar in the Rune desktop preview shows your spaces as small marks, the shown one
  as a pill, with its name beside them. The name opens the menu of all spaces.
- The Rune desktop preview shows All Tabs as large pictures of your pages over the blurred page you
  came from. Private pages, pages at Lockdown and sleeping tabs show their icon, as does every tab
  with Page previews off. The pictures are never stored.
- In the Rune desktop preview the reader looks like a page of a book, with how long the article takes
  to read, and a page's source shows its tags, attributes and values in colour. The buttons of both
  float over the page.
- The Rune desktop preview imports bookmarks from an HTML file, as every browser saves one, and exports all
  bookmarks of a profile to one. Both are in the Bookmarks menu, the command palette and on the Bookmarks
  page. What comes in goes into a folder of its own, "Imported from Bookmark File".
- The Rune desktop preview has a bookmarks bar above the page, off until you turn it on in
  Settings › Appearance, the View menu, the command palette or with ⇧⌘B (Ctrl+Shift+B). Folders open as
  menus with Open All in New Tabs, and what does not fit is in a menu at the bar's end.
- The first launch of the Rune desktop preview is the one Tarn's other desktop apps have: an intro and
  five scenes over the whole window, and "Set up every detail" goes through twelve steps beside a live
  preview.
- A private space in the Rune desktop preview is always dark, its start page too. Sites still see
  the appearance you chose.
- Easels in the Rune desktop preview hang on a wall, three in a row, the one you used last first, each with a
  small picture of its notes and clips. An open easel is a dotted board across the page.
- Snapshots in the Rune desktop preview look like hands of cards with the icons of their sites. The
  system's screenshots, while you list them, run below as a film strip.
- Memory in the Rune desktop preview is a map of the open pages in the colours of their sites: the
  larger a tile, the more memory the page uses. Tabs that use none are listed below.
- Import in the Rune desktop preview is one card over the lake: pick a browser, read what it brings
  and choose.
- The Rune desktop preview restores the last saved space and tab. You can undo closing a group of
  tabs, edit spaces and profiles, set Shield and zoom per site, and open Keyboard Shortcuts with
  ⌘/. Keeping Recently Closed across restarts is optional in Privacy settings.
- The Rune desktop preview has a library of bookmarks with folders, history and downloads, which can
  be paused, resumed and cancelled; import from other browsers; a reader, Picture in Picture,
  screenshots of the page or a part of it, Save Page as PDF, Open File, a share menu with a QR code;
  settings for sleeping and archiving tabs, the accent colour, row height and where the address
  field sits; and setup on first launch, which can bring over what your browser has and asks for the
  look, the tabs, the Shield level and the search engine. Search shortcuts such as !g are now off
  until you turn them on, as in Tarn's other apps.
- The Rune desktop preview opens several windows (⌘N), private and burner windows among them, and a
  tab dragged out of the sidebar gets a window of its own; Chromium tabs work in every profile, each
  with its own cookies; spaces have a colour of your own, a theme and a schedule, and can be shared as
  a file; a profile can be exported, emptied or deleted; links from other apps open in Tarn, which can
  be set as the default browser; F6 moves the keyboard between the page, the address and the sidebar;
  folders are dragged, can be live, and tab cards show the page.
- The Rune desktop preview's library also holds notes, snippets, easels, snapshots of a space and what
  each tab costs in memory; bookmarks are reordered by dragging, and the start page has quick links.
- The Rune desktop preview gets page tools: Zap Element, also on Chromium pages, with Undo; a link
  peek (⇧-click), a player in the sidebar for what plays in another tab, with the chat of a Meet
  call; Capture Element; Read Aloud and a wide column in the Reader; translation on the Mac itself;
  Save Image, Insert Snippet and Inspect in a Chromium page's menu; two-finger swipes over pages, the
  sidebar and the address; and Show All Tabs (⇧⌘\).
- The Rune desktop preview has the assistant, off until you turn it on for a profile: ask about the
  page, other tabs or a selection, with saved chats, your own commands, Ask by Voice, Browse for Me,
  Group with Assistant and Tidy Tab Titles. Agent control is there too, off until you turn it on.
- The Rune desktop preview's assistant can summarise a link preview (Summarise in its bar) and, on the
  Mac, take one of today's calendar events with your question: its title, date, times and place,
  without links or notes. Each has its own switch in Settings › AI, off until you turn it on.
- The Rune desktop preview runs extensions in WebKit and Chromium tabs, with their toolbar buttons,
  side panels, options, network rules and site questions. Their `cookies` calls cover both engines.
  On Windows an extension's own pages cannot be allowed to read other servers yet.
  A sign-in an extension asks for opens over the page. `downloads` needs a WebKit tab in front;
  the extension that started a download hears how it goes on.
- The Rune desktop preview takes Tarn's themes, start page backdrops and search bar effects, with
  Frosted or Clear glass; a theme's fonts are not used yet.
- The Rune desktop preview's Settings › Appearance sets how see-through glass is and a colour for the
  glass alone, the corners, the frame around a page and, on the Mac, the original logo as the app's
  icon. Text stays readable at every step, and the design stays as it is until you change one.
- The Rune desktop preview on macOS 26 shows WebKit pages from edge to edge, with the sidebar and
  the bar as Liquid Glass over their edges: a page's own content starts beside the open sidebar and
  below the bar, and a sidebar that slides in lies over it without moving it. What shows around the
  open sidebar goes on in the colours of the page's own edge. The address field, the
  bar with the tabs on top and the command bar blur the page under them, so its colours come through
  but none of its text. The Liquid Glass switch in Settings › Appearance and in the command palette
  replaces Transparent Window and is on by default; off, before macOS 26 and with Reduce
  Transparency, the same surfaces are solid. Its colours and corners are now those of Tarn's theme.
- When the Rune desktop preview stops on an internal error, it keeps where in its code that happened
  in `last-panic.txt` in its data folder, as today's app does. Nothing is sent, and a message that
  could hold a page address is left out.
- The Rune desktop preview's address field looks like the open tab: glass over a page, as
  see-through as its text stays readable on, and the same colour without the see-through where glass
  is off, the page is not secure or has no site of its own. Beside such a page, the open tab
  in the sidebar takes the field's colour and follows it smoothly as the page changes. A page that
  is not secure has a yellow shield with an exclamation mark and a yellow address; a click on the
  shield says why and shows how much was blocked on the site. Above the page the field shows only
  the site's name, and the page menu says which engine the page runs in.
- The site card of the Rune desktop preview, which the shield opens, is glass over the page. It hides as
  much of the page as its text, icons and warnings need to stay readable over any colour, and blurs it so
  widely that not even letters as tall as the card can be made out. It is opaque while it opens, moves
  or changes its size, where glass is off, where the system asks for less transparency or more
  contrast, and while it asks for the second click that turns a site's script on. The question before
  it clears a site's data has the fixed look of Tarn's other security questions.
- The slim bars of the Rune desktop preview for a refused pop-up, a page that does not respond and a
  link to another app are glass over a secure page, as the site card is. They are opaque on every
  other page, while they move or a button on them still waits, and wherever the site card would be.
  Every other message and question keeps its solid look.
- In the Rune desktop preview's split view, a pane you are not using says why Tarn stopped its page,
  where it was blank before. Click it for the full warning and its buttons.
- On the Rune desktop preview's library pages the address field shows the page's own icon and no
  shield; the shield is back with the website. The bar over these pages has a paler fill and marks
  the open one with a clear pill, and the page menu offers the Shield level without an open tab too.
- In the Rune desktop preview no page can keep the shortcuts that leave it: New Tab, Edit Address,
  Close Tab, New Window, Private Space, Close Window and Quit, with the keys you gave them, and a
  digit for a tab or a space. While you compose text with an input method the page still gets them. Every
  other shortcut works again once you have clicked into a page that does not use it.
- The Rune desktop preview's start page has a glass search field over the theme's backdrop, the
  mountain drawn in ASCII in Tarn's own themes. The mountain lake is a choice in Settings › Appearance. The search
  bar sits in the sidebar until you move it above the page.
- The Rune desktop preview's command bar is glass over the page and lists open tabs and favourites
  apart. The site settings open beside the sidebar, Tidy and Clear show when you point at their line,
  and Settings › Appearance has Frosted or Clear glass and where the search bar sits.
- The Rune desktop preview has tabs on top as one glass sheet with the address, downloads, profile and
  spaces. In a split view the left page runs on under the sidebar, and pointing at a page not in use
  shows its site. A tab you drag is a tilted piece of glass, and the place it will land lights up.
  Tabs on top are dragged as in the sidebar: to a new place, onto Favorites and back, and onto the
  page for a split view; over Favorites the tab shrinks to its icon. Space shows the tab, or folds
  the folder, that has the keyboard.
  The start page's Add tile shows when you point at its place or reach it with the keyboard.
- The Rune desktop preview's glass keeps small text readable over a page of any colour: that text is a
  little lighter, and the bar on top and small glass cards hide slightly more of a bright page.
- In the Rune desktop preview on Windows and Linux a screen reader reads the page, the frames in it
  included, and presses its links and buttons.
- The Rune desktop preview says when a page stops answering, and offers to wait or to reload it in a
  new view. A WebKit page that keeps computing after its tab was closed is ended after ten
  seconds; a Chromium page is not yet.
  Its Reload waits a moment like other guarded buttons, and the question says that typed text is lost.
- The Rune desktop preview says which command has a shortcut you press for another one, and leaves
  both as they were.
- The Rune desktop preview lets you choose what ⌃Tab does in Settings › Shortcuts: the switcher of
  recent tabs, as before, or one step down the tab list.
- The Rune desktop preview has Favorites in Every Space as a switch in Settings › Tabs, off until you
  turn it on, as in Tarn's other apps.
- The Rune desktop preview can hide the sidebar automatically (Settings › Appearance); it slides in when
  the pointer rests at the window's left edge.
- The Rune desktop preview goes full screen with a command and its shortcut, a window that already was stays so when a video ends, and shortcut tips name the keys of commands run from the command bar.
- The Rune desktop preview can hide the bar above the page until the pointer reaches the window's top edge, and has a compact bar.
- The Rune desktop preview's sidebar can show the assistant's latest chats, the profile's bookmarks and, once you turn it on for a profile, today's events from this Mac's calendars. Favorites can be small, square or wide tiles, and a closed folder or group shows the icons of its first sites.
- In the Rune desktop preview, a tab dragged to a window of its own or shown in another window keeps its live page, with its history and what you typed, instead of loading again.
- The Rune desktop preview's search bar offers commands while you type plain words, also by other
  words such as "incognito" or "devtools", and leaves out what cannot run now. It answers sums, unit
  conversions and emoji (`:rocket`), goes to another space, moves the tab there and finds open tabs of
  other spaces.
- The Rune desktop preview has the last commands of today's app: Tabs on Top, Chats and Bookmarks in
  Sidebar, Show Library, Reading List, Duplicate Tab (below the tab, in its group), Copy Link, Open
  Live Source, Stop Live Folder and Notification Action. An easel's clips can stay live: Refresh Live
  Clips takes their pictures again.
- The Rune desktop preview has the Gestures layout: a bar under the page shows the open tab, swipes sideways to the next one, and opens every tab as cards with a swipe up or its button. Settings and the Gestures Bar command turn it on; Show Sidebar brings the sidebar back from any layout.
- The Rune desktop preview's menu bar greys what cannot run, checks what is on and names entries as things stand; it lists spaces, recent bookmarks and folders, closed tabs and profiles, and opens a Chromium window. Chromium says what it asks Google for before you first choose it.
- The Rune desktop preview has the shortcuts of today's app again: ⌘D pins, ⇧⌘D bookmarks, ⇧⌘A opens the library, ⇧⌘C copies the link, ⌃⇟, ⌥⌘→ and ⇧⌘] step to the next tab. Zap Element is now ⌥⌘K, Ask About This Page ⌥⌘A, and ⌥⌘↓ and ⌥⌘↑ switch spaces.
- The Rune desktop preview has the right-click menus of today's app: the sidebar's own, each space's on its dot, the toolbar's and the address's with Paste and Go. A link opens in Split View from the page's menu, and a space is renamed in place.
- In the Rune desktop preview a link from another app opens in a small window of its own instead of
  over the page: Open in Tarn (⌘O) moves the page with its history into a tab of the space it belongs
  to, Esc or ⌘W closes it. Settings › Browsing chooses between that window, the default, and a tab.
- New tabs of the Rune desktop preview on the Mac open in WebKit until you choose Chromium, as in Tarn's
  other desktop app. A choice you made stays.
- The search bar of the Rune desktop preview says which engine it searches with for a single word or a
  sum, instead of "Open".
- The Rune desktop preview moves a bookmark or folder dragged in the sidebar: above or below another, into a folder, or to the top of the list on the Bookmarks header.
- The Rune desktop preview has a Profiles page in Settings, also under Manage Profiles… in the Window menu, the profile menu and the command bar: every profile with Edit and Delete, New Profile, and the shown profile's data and sites.
- In the Rune desktop preview, a tab moved to a window of its own is there again at the next launch,
  as is a new window that has not opened a page yet. If Tarn stops before such a window is saved,
  its tabs open in a window again instead of being deleted. Each window comes back with its own tab,
  also beside an empty window.
- In the Rune desktop preview, a typed address whose part after "?" differs from the open tab's opens
  that page; Switch to Tab is the row below it.
- The Rune desktop preview's lake no longer stays light in a dark window after the start.
- The Rune desktop preview keeps the lake on the start page when Liquid Glass is off, with a solid
  sidebar and search field. Show All Tabs no longer leaves the lake showing beside it.
- The Rune desktop preview has site scripts, JavaScript of your own for one site. Settings › Privacy &
  Shield turns them on, off until then; you write one in the site's card, where it starts off too.
- The Rune desktop preview syncs a profile through a folder you pick, off until you turn it on, and
  checks for updates in Settings › About. Settings › Privacy has the passkey switch and lists every
  connection Tarn makes itself; Chromium's time check with Google can be turned on there and is off
  until you do.
- The Rune desktop preview gets developer tools, off until you turn them on in Settings › General: the
  inspector, View Page Source, a JSON viewer, Measure, device sizes and the servers running on this
  computer. On macOS, Move Inspector to Other Side puts Chromium's inspector window at the right or
  the left edge of the screen.
- The Rune desktop preview on Linux shows pages with WebKitGTK, as Tarn's Linux app does, in place of
  Chromium. Extensions work there, with their popups, options and menu entries. A screen
  reader finds what its pages show and can press their links. A certificate error has no way past it. Sign-in
  windows can answer the page that opened them, pages print through the system's print dialog, and links
  and pictures can be dragged out of a page.
- On Linux each click in a page opens one pop-up, however quickly you click; a second one, or one you
  did not click for, shows the blocked pop-up notice.
- In the Rune desktop preview, Clear Site Data also forgets the certificates trusted for the site.
- The Rune desktop preview opens one pop-up for each click in its offscreen Chromium pages, however
  quickly you click; a second one, or one you did not click for, shows the blocked pop-up notice.
- The Rune desktop preview's offscreen Chromium pages take input methods (Chinese, Japanese, Korean and
  others) in text fields. A password field, a field in another site's frame and every field at Lockdown
  get plain keys, so no input method reads along there.
- The Rune desktop preview presses the focused button with Return as with Space, also in a page's
  question, whose answers Tab now reaches; holding Return down answers nothing. A link no page may
  open, such as a `file:` address, gives a notice in place of an empty tab.
- The Rune desktop preview sorts downloads into folders by type, in both engines, once you turn that on
  in Settings › General. A second switch there, also off at first, lists the system's screenshots
  under the downloads in the library, never in a private space.
- The Rune desktop preview shares the Shield card as an image on macOS and saves it to Downloads
  everywhere. The image is drawn on your device; a private space's card cannot be shared.
- The Rune desktop preview on Linux and Windows quits with Ctrl+Q and when its last window closes.
- macOS, Windows: a page that asks for your location gets Tarn's question in place of a refusal. In
  Chromium tabs the location comes only from the system's location service, never from Google. On the Mac
  this now works in the installed app too; macOS asks once on top, and tabs in WebKit need macOS 27.
- Android: a new interface, drawn with Android's own controls. On phones the bar, page menu, site card,
  tab overview and search float over the page as glass in your theme's colours; tablets have the
  sidebar, a command card and Settings in two columns, and Layout chooses between the sidebar and the
  phone's bar. A wide New Tab button with the address above it is now the usual bar. Your tabs, profiles
  and settings stay.
- Android: with the Glass style, the address field is as see-through as the bar around it while the page is
  secure. On a page that is not secure it is opaque, with a yellow shield and address in place of the words
  "Not Secure", which the site card says when you tap the shield. A split's pages, link previews and the
  mini window carry the same shield.
  On tablets it has the same background as the open tab, also with the Solid style.
- Android: TalkBack reads a question in full with the site that asks, and goes back to where it was when a
  question, menu or list closes. Messages stay until you dismiss them, results are read out, and each tab
  offers closing, pinning, favourites and moving as actions. Find in Page opens on its field and the tab
  overview on the open tab, and the address comes before the other controls.
- Android: split views on tablets come back after a restart, except those with a private tab.
- Android: Summarize in a link preview hands its page to the assistant, once you switch it on in Settings ›
  Extensions & AI, and Open File in the page menu shows a file from the phone in a new tab.
- Android: the address shows that a tapped link or a sent form loads.
- Android: a page's selected text can be searched with your search engine, in a new tab.
- Android: the first start opens with the tour again, and every detail step shows what your choice looks like.
- Android: the start page's backdrop runs on under the search bar, without a blur around it.
- Android: the colours of two spaces with themes of their own blend while you swipe between them, a ring around
  Downloads fills while files arrive and ends in a check mark, and a dragged tab taps lightly when it snaps in.
  A private space never blends; with less motion the colours change once you let go.
- iOS and Android: with eight downloads from known malware sites waiting for your answer, a page's further ones
  are cancelled with a notice.
- iOS: Tarn's icon follows the look you choose for the Home Screen: light, dark, clear or tinted.
- iPhone: with the Glass style, the address bar, menu, site card, tabs and search float over the page
  as Liquid Glass in your theme's colours, light or dark with the page beneath.
- iPhone: Settings › Appearance › Backdrop offers a mountain lake in your theme's colours for the
  start page.
- iOS and Android: on phones your accent colour glows softly over the start page's backdrop and behind the tab overview.
- iOS and Android: on phones the row for what you typed in the address field says whether Go opens an address or searches.
- iPhone: Theme in the page menu changes theme and accent on the spot, and Settings › Appearance has
  switches for a larger bar with its own New Tab button, wide tab cards, a bar that stays full size
  and a left-handed bar.
- iPhone: with VoiceOver, a question is read in full with the site that asks and a waiting answer says that it
  waits. Messages stay until you dismiss them, tabs and favourites can be moved without dragging, and the number
  of results and a closed tab are said. With more contrast in iOS Settings, the glass turns solid.
- iOS and Android: the site card can pause ad and tracker blocking on one site and block its pop-ups; on iOS it can also allow them.
- macOS 26: with the Glass style, the sidebar, address field and search float over WebKit pages as
  Liquid Glass in your theme's colours, light or dark with the page, whose edge continues beneath them.
- macOS 26: tabs on top share one glass panel with the toolbar, and each page of a split view
  carries its address on a small floating pill.
- macOS 26: a site card with blocking, level, pop-ups, zoom, dark mode and mute opens from the Shield
  in the address field, and the start page shows your favourites, or your pinned tabs while you have
  none. Settings › Appearance › Backdrop offers a mountain lake in your theme's colours.
- macOS: Themes, which the start page shows when the pointer comes to its bottom right corner, and
  Change Theme in the command palette change theme and accent on the spot.
- Themes can set `--tarn-glass`, how much of the page shows through the floating glass.
- A theme that sets only a few colours now looks of one piece: the sidebar, address field, panels and
  the lake take their colours from the ones it sets.
- macOS 26: installed backdrops fill the whole window behind the floating sidebar and search field, and
  site names take a colour that reads on them. The glass shows and blurs them and turns dark over a dark one, also
  with a light theme. The Aurora effect glows in the theme's colour.
- Windows: with the Glass style, now the default there, the sidebar, tabs on top, gestures bar, search
  and cards float as rounded glass, and the start page shows its backdrop, or the
  mountain lake where you choose it, behind them. Beside a web page the glass is not see-through.
- iPhone: Back, Forward and Reload or Stop are in the page menu, Close All with Undo in the tab
  overview, a Burner Tab under a long press on New Tab, and a thin line shows a page loading. The
  start page shows all your favourites, and an empty address field lists your open tabs and frequent sites.
  Over a dark backdrop the bars, menu and address list turn dark, also with a light theme.
- On macOS, Windows and Linux, ⌥⌘I (Ctrl+Shift+I on Windows and Linux) shows or hides Web Inspector
  where the current page allows inspection. On macOS and Windows, the command also appears in
  View › Show or Hide Inspector. Change the binding in the Keyboard Shortcuts sheet
  (⌘/ on macOS, Ctrl+/ on Windows and Linux).
- macOS, Windows: Hide Toolbar, in the View menu, the command palette and Settings › Appearance,
  hides the bar above the page in the classic layout while the sidebar is shown. It comes back
  while the pointer is at the window's top edge or the address field is open (#246).
- Keep this space's sign-ins separate, a switch in Edit Space and New Space, and on desktop in the
  command palette, gives a space cookies and site data of its own, so two spaces of one profile can
  use different accounts of the same site. History, bookmarks and settings stay with the profile. It
  is off by default; switching it off asks first and deletes what the space kept. On macOS such a
  space opens pages in WebKit and runs no Safari extensions (#267).
- Agent control: Allow All in the agent's bar, after a second confirmation, lets the agent use every
  site, submit forms, act where password or payment fields hold values and upload files without
  asking, until the session ends or you press Ask Again. Private and Lockdown pages stay out of
  reach and it still never types passwords.
- macOS: Password AutoFill in WebKit tabs. Turn on AutoFill passwords in Settings › Protection to
  choose a saved login at a field or with Fill Password in the command palette, create a password
  or import a Safari export. Logins stay in this Mac's Keychain, and each fill asks for Touch ID or
  your login password.
- Agents get `fill_form` to fill several fields in one call, `hover`, which sends hover events for
  menus a page's scripts open (menus shown only by CSS `:hover` stay closed), and key presses with
  modifiers and more keys (`Shift+Tab`, `Control+Enter`, Home, End, Space, Delete, single
  characters); `tarn fill`, `tarn hover` and `tarn key` do the same from a shell.
- Agent control hides keys, tokens, one-time and recovery codes, card numbers, private keys and
  secret address parameters it recognises on a page: the agent sees `[secret N]` instead, in
  snapshots, page text, tab titles and addresses, and gets no screenshot while the page shows one.
  The new `paste` tool (`tarn paste`) puts such a secret into a one-line text field without the agent ever
  reading it, after you agree in a question that names both sites, also under Allow All.
- Agents need fewer calls and less text: a click, typing, scrolling or opening a page waits until
  the page settles and answers with what changed, up to 8 KiB. `wait_for` with `changes`
  (`tarn wait --changes`) returns at the page's next change, so an agent can follow a live page,
  and `screenshot` takes `small` (640 pixels wide) and `changes`, which sends no picture when the
  page looks as it did.
- macOS, Windows, Linux: a toast says when a download starts.
- macOS, Windows, Linux: Try Again on a failed download in the downloads list, and Chromium downloads
  say why they stopped.
- iOS, Android: Share on a finished download hands the file to another app, except in a private space.
- Every question and warning (permissions, sign-in, page messages, opening another app, extension
  access, unsafe certificates, malware, HTTPS only) is one clear card, beside the address on a
  computer and above the bar on a phone.
- This Time or Always on a site's camera, microphone or location question holds for Don't Allow too;
  Site Settings lists the answer and changes it back. An answer for camera and microphone together
  now covers each of them alone.
- macOS, Windows: a bell on a background tab that waits for your answer, without saying what the
  page asks.
- macOS: files dropped on the start page or the sidebar open as Open File does, at most ten at once.
- The Rune desktop preview takes over the shortcuts, tab layout, sidebar width, Reduce Motion and
  suggestion setting you chose in Tarn's earlier app the first time it opens your data, and leaves
  the earlier settings as they were.
- The Rune desktop preview can find a visited page by what it said, once you turn on Search the
  text of visited pages in Settings › Search; a tab dragged out opens in a temporary or a full
  window, links to localhost from other apps can be refused, and on the Mac a haptic trackpad taps
  for switches, closed tabs, Reload and copies, and once when a dragged tab snaps into the
  Favorites, a folder, a group or a split.
- The Rune desktop preview's Settings search also finds single settings and shortcuts, and opens
  the page with the row marked.
- On desktop, Settings › General lists every site the profile has something set for, once each,
  and has Import and Set Up Again beside them.
- On desktop, the site card has an editor for your own CSS for a site.
- On desktop, the Shield card in Settings is drawn again: it leans under the pointer, turns over
  and takes another design.
- On desktop, pages in History and Memory and entries in Downloads have a menu, a finished
  download can be dragged out as a file, and a failed one can be tried again.
- The new desktop app shows a Reader button in the bar on pages that have an article, its reader
  can save the page for later, and it has today's six text sizes.
- The new desktop app can add a note to the assistant's chat from its menu and, on the Mac,
  summarises a page when two fingers pinch it together. The assistant shows struck-out text and
  the keys of its command menu.
- Clips on an easel in the new desktop app show which site they came from.
- The new desktop app has the "Give AI full access" switch in Settings › AI and asks before it
  deletes a command.
- Extensions in the new desktop app: an update says what it newly asks for, and one that does not
  start gives way to the version before it. Settings › Extensions links to Tarn's extension store
  and says when the official list is old, the command bar has Add Server for an extension that
  connects to one, and its toolbar button says when it cannot run on the page or a request was
  denied.
- The Rune desktop preview opens files you drop on the sidebar or the start page.
- A new profile in the Rune desktop preview can start with its own Shield level and search engine,
  and can share logins, cookies and site data with another profile. The card says why a name
  cannot be used.
- In the Rune desktop preview a bell marks a tab out of sight that waits for your answer, and a
  small ring the background tabs that use the most memory. Muting a site names it.
- In the new desktop app, the sidebar says "Agent at work" while an agent controls the window, and
  "Agent needs you" in every window while it waits for your answer.
- In the redesigned desktop app, the search bar offers more for the highlighted row again: → or
  its button lists what can be done with a tab, a page or a command (close, copy its link, move it
  to another space, open it in a new tab, remove it from history), and Esc goes back to the rows.
- In the redesigned desktop app, a mark beside Back and Forward shows that a space is private or a
  tab a burner while the sidebar is hidden.
- In the redesigned desktop app, the empty command bar goes on below open tabs and Favorites with
  frequent pages, commands for this page and quick actions; the arrow keys scroll the list along.
- Tarn has a new app icon on macOS and Windows. On macOS 26 it is drawn in layers of glass and follows
  the light, dark, clear and tinted icon styles. The original icon is still a choice in Settings.
- In the redesigned desktop app, history, bookmarks, downloads, snippets, import and the
  library's empty pages lie on the backdrop you chose for the start page, or on a plain ground when you
  chose none.
- In the redesigned desktop app, everything that asks for a file or folder opens the system's panel
  on macOS: Open File, sharing and importing a space, exporting notes, themes and extensions.
- In the redesigned desktop app, history, bookmarks, notes and the other pages of the library have a
  new look: a floating bar of glass with a sign and a name for each page, a large title, and a ground
  of its own for every page.
- In the redesigned desktop app, bookmark folders are cards that show the icons of what is inside,
  over the pages in two lists; a folder or page is dragged to a new place in either.
- In the redesigned desktop app, the downloads page lists files by day with a colour for each kind, and
  a running download says about how long it still takes.
- In the redesigned desktop app, the history runs a day at a time from evening to morning, with the
  pages of one site together; a strip of the last seven days shows how much was read and picks a day.
- In the redesigned desktop app, notes are a notebook: the open note lies on paper beside the list, and
  a narrow window shows one of the two.
- In the redesigned desktop app, snippets are cards that show the text each one types, over a key with
  its short name. The import page shows the icon of each browser on your Mac.
- In the redesigned desktop app on Windows and Linux, you can drag things inside a page and drop
  files into it; files the page does not take open in Tarn.
- The small window for a link from another app has one floating glass bar in the Rune desktop preview,
  with the site's address in the middle and Open in Tarn as a filled button. The page runs on under
  it. The link preview has the same bar. A link of its page that asks for a new window opens as a tab
  in Tarn, and the small window says so.
- Android phones: a small ring in the address shows that a page is loading, and TalkBack says so.
- Android: holding a picture offers Open Image in New Tab, and a right click with a mouse opens the
  menu of the link or picture beneath it.
- Android tablets: holding or right-clicking Back or Forward shows the tab's page history.
- Android tablets: the command card offers Clip to Easel.
- iPad: the command card offers Clip to Easel and Capture Element.
- Android tablets: swiping across the sidebar switches spaces.
- Android tablets: a bookmark in the sidebar moves by dragging it or with Move Up and Move Down in its menu.
- Android tablets: a folder can be made live from the address of a feed, a repository or an issue list, refreshed by
  opening its source, and stopped again. Folders and groups have Change Icon….
- Android tablets: the command card runs the commands of your extensions and more of Tarn's own, among them Close
  Duplicate Tabs, Take Screenshot, Zap Element and the glass design. Hold or right-click a row, or press the right arrow
  key, for its other actions.
- Android tablets: resting the pointer on a tab shows its card, and at the window's edge a hidden sidebar slides in
  while Hide sidebar automatically is on. A tab that plays sound and the downloads under way show in the sidebar.
- Android: easels use the whole window, with a button wherever more of the board lies out of sight;
  Refresh Live Clips and the delete commands are in the easel's "…" menu.
- Android: a site without an icon shows its initial on a colour of its own, the same as on desktop.
- iOS: Insert into Page and Insert Snippet write into the text field you just left when the keyboard is away.

### Fixed

- When Tarn's Chromium is too old to run, the message no longer asks you to update while no update is
  available. It says that Chromium tabs open again once a Tarn update brings a newer one (#310).
- Letters in the Rune desktop preview on Windows and Linux are no longer drawn too tall for their width,
  which made the whole app look squeezed. The landscape of the first start reaches the right edge.
- The Rune desktop preview no longer freezes for seconds at the start, when you switch tabs or open a page
  with a long history.
- The Rune desktop preview says so when the system's file dialog is missing or does not work, as on a
  Linux desktop without one. Open File, sharing or importing a space, themes, notes, extensions and
  the sync folder did nothing before.
- The Rune desktop preview opens its window and starts the first page sooner, and no longer stutters
  right after the start while the menu bar loads the icons of your bookmarks and history.
- On macOS (WebKit tabs) and Linux, Block YouTube ads no longer hides YouTube's playback warning, which
  left the page dimmed with nothing to click.
- On Windows the installer asks you to quit Tarn while it still runs, and changes nothing. Before, it could
  remove most of the program and then stop. Uninstalling also removes Tarn's empty file type entry. An
  update no longer stops because an AI agent is still connected to Tarn.
- In the Rune desktop preview on Linux, a window a page opened stops when you close its tab. It ran on
  in the background.
- On Linux, closing a private tab, a private space or a burner tab also ends the processes of its pages
  within seconds, instead of keeping them for a few minutes.
- On macOS a page no longer runs on after you close Tarn's only window.
- A download in the Rune desktop preview on Windows goes on when you close its tab or change the Shield
  level. Turning on Lockdown still stops it; Tarn now says so and lists it as failed.
- On Linux the warning about a download from the malware list no longer calls your computer a Mac.
- In the Rune desktop preview on Linux, New Private Window and New Burner Window in the launcher's menu
  open one, and windows carry Tarn's name for the desktop, not Rune's. It asks you to quit another Tarn
  that still runs, as after an update, and About leads to the open-source licences.
- The Rune desktop preview on Linux no longer offers to pause a download, which did nothing: WebKitGTK
  cannot pause one. Cancel stays.
- A download in the Rune desktop preview on Windows that loses its connection is listed once as failed,
  with Try Again. It no longer leaves a second entry that stays in progress.
- In the Rune desktop preview on Windows, a space with sign-ins of its own opens pages again right after
  you leave Lockdown. It needed a restart of Tarn.
- The Rune desktop preview on Windows says so when the cookies and site data of a space could not be
  deleted, and tries again at the next start.
- In the Rune desktop preview, what a Lockdown session kept in memory goes when you leave Lockdown, or
  when you quit if a download of it still runs.
- In the Rune desktop preview, Try Again on a failed download uses the sign-ins of the space it came
  from. Where it cannot, it says why and does not use another space's.
- In the Rune desktop preview, a profile that shares its cookies and site data with another one at
  Lockdown no longer loses them at every start. Sharing ends when you choose Lockdown, the question
  names the profile that loses the shared data too, and that one goes on with data of its own.
- In the Rune desktop preview on macOS and Linux, Lockdown also deletes the cookies and site data a
  profile shared with one you have deleted since, once no other profile uses them.
- In the Rune desktop preview, an extension's download no longer uses the sign-ins of a space that
  keeps its own.
- On macOS, preparing new filter lists can no longer hang for good and hold up later updates.
- Short events late in the evening no longer run over the edge of Today in the Rune desktop preview.
- The Rune desktop preview no longer stands still for about half a second while WebKit takes in new
  filter lists: a short process of Tarn's own prepares them.
- On Windows, Read Aloud starts without freezing the window and says when the PC cannot speak.
- In the Rune desktop preview, an extension's question about servers keeps Tarn's own colours under every
  theme and ends a page's full screen, and a card over a page stays glass while other windows are open.
- In the Rune desktop preview, Install and Allow in an extension's question no longer stay grey until
  something else in the window changes.
- In the Rune desktop preview on Windows, a shutdown that is called off no longer leaves Tarn without its
  tabs and unable to open a page. A window you closed in the meantime stays closed.
- Closing the first window of the Rune desktop preview while another one is open no longer loads its tab again
  out of sight, where it kept running and using the network.
- In the Rune desktop preview on Windows and Linux, a dark page no longer flashes grey as it first shows, and
  quick switching with Ctrl+Tab no longer stutters.
- In the Rune desktop preview, a slow swipe over the address switches tabs too.
- In the Rune desktop preview, a two-finger swipe over the sidebar that starts slowly or a little slanted
  switches spaces too.
- In the Rune desktop preview on Windows, a page no longer stays tiny in its top left corner after you
  switch tabs with Ctrl+Tab.
- In the Rune desktop preview, a closing link preview keeps its page's colour in place of a black or
  white box, and the quick links end inside the smallest window.
- In the Rune desktop preview, the window's own buttons no longer cover the buttons of a question in a
  new, small window that was never moved.
- On Windows and Linux the sidebar of the Rune desktop preview keeps the page's colour after you reload
  a page that did not respond.
- The Rune desktop preview on Windows uses far less of the processor while nothing moves and about a
  third less on a moving page.
- In the narrowest sidebar of the Rune desktop preview Reload is no longer cut off or missing. Beside the
  window's buttons, Forward makes room for it there.
- In the redesigned desktop app, closing Tarn while it prepares newer filter lists no longer makes the
  next start wait for them. It goes on where it stopped and downloads nothing twice.
- The redesigned desktop app says so when a filter list could not be prepared, once per start, and
  Settings names the list until it works.
- Taking back a server you allowed an extension, or raising the Shield level so far that it may no
  longer reach it, also closes that extension's open pages.
- On Linux Find in Page marks only the text you search for; the marks of the letters typed before it
  stayed. A page that cannot load says why in plain words in the Rune desktop preview.
- On Linux an extension's scripts also run on pages whose address has a query, such as a search. They
  ran only on addresses without one.
- On Linux an AI agent finds the elements of a page it has just read. On pages Tarn adds no style to,
  it was told that they were gone.
- In the Rune desktop preview, running downloads leave the list with their profile: when it or its data
  is deleted, and when its private space or Tarn's last window closes, which also stops private
  downloads.
- An address you type on macOS opens even while the page on screen is still loading. If it cannot open,
  the tab says so and keeps the address.
- In Chromium tabs of the Rune desktop preview, the page under a warning card can no longer replace the
  address you go to from there while that address still loads.
- In the Rune desktop preview, Esc in a menu you opened with the keyboard goes back to the button it
  came from.
- In the redesigned desktop app, all buttons of an extension's question about a site are inside its card.
  Always Allow stuck out at the side.
- In the Rune desktop preview, the tab and the address field name the site of a link that a warning card
  stopped, and the page's own address again after Go Back.
- Show or Hide Inspector opens Web Inspector for normal WebKit pages on macOS, in a window of its own.
  Nothing happened before. It stays closed in private windows.
- Menus and the command bar of the Rune desktop preview on macOS no longer wait for the system's
  calendar service. The window stood still while that service was slow to answer.
- Cancelling a running download on macOS stops it and removes what was saved of it so far. It stayed in
  the list as running.
- Pasting or adding text that holds no theme no longer adds one called "Untitled"; Tarn says that
  there is none.
- In the redesigned desktop app on Windows, text typed into a page arrives in its fields, and a page
  is told the right keys on a keyboard that is not a US one. The fields stayed empty.
- On Windows and Linux the strip around the Rune desktop preview's sidebar has the colour of the page's
  edge, not a mirror image of the page.
- Workers and audio worklets of a page run again in Chromium tabs while an extension runs on it. The
  page waited for them for ever.
- On macOS with two windows open, a shortcut the page leaves to Tarn, such as ⌘K, works when each
  window has a page. The two pages handed the key back and forth without end.
- In the Rune desktop preview, a tab group without a picked colour keeps its colour when renamed, and
  groups, spaces and profiles offer every colour of today's app: Graphite, which is grey, Indigo and
  Vermilion, and No Colour for a space or profile. A new profile gets the colour you pick for it.
- In the redesigned desktop app on Windows and Linux, a click beside an open menu only closes the menu.
  It also followed a link under the pointer.
- In the redesigned desktop app, an extension that needs your yes for a site asks for it again. The
  question vanished before it showed, so the extension never ran there.
- On Windows and Linux, a page in the redesigned desktop app starts at the top of the window, with the
  window's buttons on a small sheet of glass over it, in place of a band above every page.
- On Windows and Linux, the redesigned desktop app writes its own text in Inter, which it brings along.
- On Windows and Linux, pages in the redesigned desktop app have thin scroll bars that show while you
  scroll. A page's own scroll bars stay as they are.
- In the redesigned desktop app on Windows and Linux, Esc leaves a video's full screen at once. Before,
  you had to click the video first.
- In the redesigned desktop app, the selected tab no longer turns dark grey while a page has drawn nothing
  yet, nor takes the colour of a page the library or the reader covers.
- In the Rune desktop preview, screen readers say which tab and which page of Settings is selected.
- In the Rune desktop preview, an address typed in a WebKit tab opens when its site has another Shield
  level or paused blocking, instead of the tab staying where it was.
- In the Rune desktop preview, a localhost link from another app loads in the mini window too while
  Open localhost links from other apps is on. In every window such a link may redirect within this
  computer; a redirect to another device on the network is blocked, and Tarn offers to open it.
- In the Rune desktop preview, Reload while a typed address is still loading loads that address again,
  not the page it replaces.
- In the Rune desktop preview, the sidebar and the tabs on top scroll to the tab that is selected, and
  the button for a new tab stays in reach however many tabs and Favorites there are.
- In the Rune desktop preview, Tab into Space Name selects the suggested name, so typing replaces it.
- In the Rune desktop preview, a page loaded again keeps its name in History, and a page left for a site
  with other page rules is not listed again.
- In the Rune desktop preview, the search bar over a page of the library no longer shows the zoom, Reader
  and Split View buttons of the page behind it.
- In the Rune desktop preview, a file opened in a burner tab shows in that tab, which stays its only one.
- In the Rune desktop preview, a drag on its edge resizes an extension's side panel.
- In the Rune desktop preview, muting from a tab's menu or its speaker mutes the site for later visits
  too, also of a sleeping tab, and Reload Without Cache loads an address still loading again.
- In the Rune desktop preview on Windows and Linux, notes, the assistant's question and Tarn's other
  fields for prose mark misspelled words, with the system's own checker or the installed Hunspell word
  lists. Nothing is downloaded and the text stays on the device.
- In the Rune desktop preview on Linux with Wayland, a two-finger swipe needs as much finger travel as on
  a Mac to go back or forward or to change the tab or space, and there and on Windows a swipe over a
  page that the system calls off goes nowhere.
- In the Rune desktop preview on Linux, a page's or an extension's upload button opens your system's file
  dialog in front of Tarn's window. Before, it could open where nobody saw it and block every page. A
  colour field asks for a colour code. An extension's page that prints no longer stops Tarn.
- The Rune desktop preview on Linux puts background tabs to sleep after ten minutes in the power saver
  profile, as Tarn's Linux app does.
- In the Rune desktop preview on Linux, Web Inspector stays docked in the page, and Tarn says so when the
  window is too small for it. Its own window opened where nobody saw it.
- In the Rune desktop preview on Linux, the Reader reads aloud with the installed voices, through
  Speech Dispatcher's `spd-say`.
- The first click on an extension's button after a start opens its side panel, where the extension asks
  for that. Only the second did.
- In the Rune desktop preview, a two-finger swipe the system calls off no longer changes the space or
  opens the tab cards.
- In the Rune desktop preview, a sleeping tab of a muted site shows the crossed-out speaker too.
- On macOS, Undo and Redo in the Rune desktop preview's Edit menu work in a page's text fields; they
  went to the browser instead.
- On macOS with a keyboard that is not laid out like a US one, a click on Undo in the Rune desktop preview's
  Edit menu undoes. On a German keyboard it pressed ⌘Y instead.
- An extension's popup in the Rune desktop preview opens under its button instead of in the window's
  top left corner. Extensions that find no room beside the address, as in a narrow sidebar, are
  listed behind an arrow there.
- Tabs on top in the Rune desktop preview show more of their titles when there are many: a tab makes
  room for its close button only under the pointer, and the row scrolls before titles get too short.
- In the Rune desktop preview, Make Live Folder says which addresses it takes.
- In the Rune desktop preview, an address typed into the command bar counts its removed tracking
  parameters once it is opened, and only then. It counted them, and kept its site, while being typed.
- The Rune desktop preview's command bar and menu bar offer Move Inspector to Other Side only on pages
  whose inspector may open.
- On macOS, ⌘Z in a page's text field in the Rune desktop preview undoes typing. It brought back a
  closed tab instead.
- The Rune desktop preview's toolbar shows a crossed-out speaker while the page's site is muted, which
  unmutes it. With the tabs on top nothing showed it.
- In the Rune desktop preview, a link opened in a background tab loads at once, and so does every address
  Tarn is started with. They waited until their tab was shown.
- In the Rune desktop preview, the strip behind a search bar above the page takes the page's colour over the
  whole width. It showed the top of the page mirrored when the page had loaded in a tab that was not shown, and
  so did the edge around the sidebar.
- In the Rune desktop preview, hiding the sidebar in dark no longer shows a black area at the window's right
  edge for a moment.
- On macOS, ⇧Esc opens and closes the assistant in the Rune desktop preview while a page has the
  keyboard.
- In the Rune desktop preview, closing a split view keeps the shown tab's row in sight at the end of a
  full sidebar.
- On macOS, ⇧Esc in a page's text field opens the assistant without typing an invisible character into
  the field.
- In the Rune desktop preview on Windows and Linux, a menu button beside Back, or F10, opens every command
  as one menu, and Tarn says why it refuses a shortcut the system keeps for itself, such as Alt+F4.
- In the Rune desktop preview on Linux, Esc stops a page that is loading, and Settings › AI names the
  keyring your API key is kept in.
- In the Rune desktop preview, a failed download is as readable as the others, and a saved file that can
  run code says so in the list.
- In the Rune desktop preview, the popup of an extension that runs in WebKit tabs only opens under its
  toolbar button.
- In the Rune desktop preview, the Bookmarks menu says Manage Bookmarks, the name the command bar finds.
- In the Rune desktop preview, Tabs › Spaces shows the shortcut of each of the first nine spaces.
- In the Rune desktop preview, the New Profile card stays clear of the window buttons in a low window.
- macOS: Download Linked File and Download Image in a WebKit page's right-click menu save the file.
  They did nothing before.
- The Rune desktop preview loads its first pages only once the filter lists are ready, so none loads
  with less protection than its Shield level promises. After two seconds the page's place says so.
- Offscreen Chromium pages of the Rune desktop preview hide what your filter lists hide before the
  page's first script runs, not just after it. Chromium pages also hide it where a site's own policy
  refuses added styles.
- In the Rune desktop preview, pages that change their address without loading are in history.
- An address given to the Rune desktop preview at launch opens once, not twice.
  The same address opened later by another app opens again.
- macOS: moving the data of an earlier sandboxed Tarn goes on at the next start when it was cut short,
  two starts at once no longer split it, and when it fails halfway Tarn says where the data is.
- In the Rune desktop preview, a page that waited for its extensions opens without a click.
- In the Rune desktop preview, an extension's sign-in stays open while you look at another tab, for
  instance to fetch a code. A bar names the site it is on, also from another space, and brings it back
  or cancels it. Esc goes to the page meanwhile, and Lockdown ends the sign-in.
- Esc in the Rune desktop preview closes one thing at a time, the topmost first: a menu, then the
  site's card or an extension's question under it, and a sign-in or link peek last.
- In the Rune desktop preview, a site script you are writing waits while the tab goes to another site.
  The site's card says that it is not saved and offers to save or discard it.
- In the Rune desktop preview, a WebKit tab that was closed, slept or was open at quit comes back with
  its way back and forward. A form's page asks before it is sent again. Clearing history also clears
  what is stored of it, and the closed tabs of every window; removing one address clears it where that
  address is in it.
- macOS: Back and Forward inside a page that changes its address without loading update the address,
  the title in the sidebar and the two buttons, also after a swipe or an extension's step.
- The Rune desktop preview keeps the site's card inside a small window, where it scrolls, and screen
  readers hear why a button waits, what a warning in the site's card says and what each extension
  switch is for.
- The error of a page you left no longer shows over the next one in the Rune desktop preview, a
  certificate warning included, and a tab whose question about sound or camera is open is not put to
  sleep.
- The Rune desktop preview imports a long history from another browser without pausing between parts.
- The Rune desktop preview says which extensions do not run in a Chromium tab, in the extension list
  and in the site's card, which offers to reopen the page in WebKit.
- While a new address loads in the Rune desktop preview, the page before it no longer takes clicks or
  keys under that address, and a slow load covers it. A load that is stopped, is a download or brings
  no page gives the tab its address and title back.
  What a page said before you went on no longer ends the next page's load or brings back the old address.
- In the Rune desktop preview, a page that is still on its way no longer gets the title of the page
  before it, neither in its tab nor in history.
- A tab in the Rune desktop preview whose kind of address Tarn does not open, such as `data:`, says so
  instead of staying empty.
- The Rune desktop preview says so when it cannot open your profile's data, instead of just looking
  empty.
- macOS, Windows: Tarn refuses to start when `TARN_DATA_DIR` is set but empty, instead of keeping its
  data in the folder it was started from.
- On a macOS version whose glass Tarn has not measured, the address field, the sidebar and the bars
  hide more of the page, so they stay readable over any page.
- The Rune desktop preview keeps a background tab awake while it holds text you typed, instead of
  putting it to sleep and losing the text.
- Text typed in a page's web components or in frames of its own site now keeps a background tab awake
  too, on every client. The Rune desktop preview keeps at most four such tabs awake beyond your limit,
  and a tab that wakes, also after Sleep Tab, is scrolled back to where it was.
- The Rune desktop preview keeps a burner to its one tab when a page opens a pop-up, no longer opens
  pop-ups while Enter or Space is held down, and says when it refuses a pop-up for its address.
- The Rune desktop preview on Linux and Windows no longer opens data another running Tarn uses or a
  drive cannot lock, and says why.
- Chromium pages of the Rune desktop preview ask for a site's icon once per load or change of
  address, only over https, from the site or a server it already uses, and never under Lockdown or a certificate exception.
- The Rune desktop preview on Linux and Windows keeps the cookies of a page you just loaded when the
  session ends before Tarn could quit.
- The Rune desktop preview puts background tabs to sleep sooner while the computer is short of memory
  or saves power, and the heaviest ones once background tabs together use too much memory, as Tarn's
  other desktop app does. Tabs playing sound stay awake.
- In the Rune desktop preview, a background tab stays awake while it plays any media, muted media
  included, uses the camera or microphone, or an agent works in it. One that loads without end now
  goes to sleep.
- iOS and Android: while a certificate warning, the page for a site without HTTPS or a malware warning shows,
  the address names the site that did not open instead of the page before it. Its "Not Secure" mark shows
  as soon as the page is there, not before it or when it could not open.
- iOS, Android: a site that offers only plain HTTP now shows a card that says why Tarn does not open it,
  in place of a bare load error.
- iOS and Android: when another app opens an address on your local network, Tarn's question about it stays until
  you answer it instead of leaving an empty page after a few seconds.
- iOS and Android: the message that a page could not be loaded goes away once Retry loads it.
- iOS and Android: once you dismiss that message, the address names the page on screen.
- iOS: when you stop a site that has a Shield level of its own, or it only starts a download, the page before comes
  back instead of an empty one.
- iOS: an address you type opens even when the page before stops working or starts a download at that moment, and
  that page's open questions go with it.
- iOS: when you stop a page that loads again after it stopped working, a card with Retry shows instead of an empty page.
- iOS and Android: a download or a stopped load no longer changes the address of the page on screen.
- Android: the address names the page on screen after quick steps from page to page.
- Android: a page that just fits the screen moves up when you pull on past its end, so its last line and a footer
  come clear of the buttons, and no page leaves a gap above the keyboard.
- iOS and Android: Go Back on a certificate warning keeps a pinned tab or a favourite instead of closing it.
- Android: Go Back brings the page before back when a site with another Shield level could not be opened;
  its tab no longer closes.
- Android: with a screen reader, a message that stays no longer covers an open menu, and the frame around a held
  link's address covers its whole row.
- Android: a file from the phone that Tarn cannot show is said to be that, not a failed download.
- Android: a page that could not be loaded is no longer listed in History.
- Android: a site's Dark mode, style, scripts and hidden elements also work when its address has a port.
- Android: the Touch layout is gone. Gestures and, on tablets, Mac stay; who had Touch gets Gestures.
- Android: when a page cannot be loaded, Android's own error page no longer shows behind Tarn's
  message, and the tab keeps the site's name.
- Names are written one way in every client: Colour, QR Code, Get Started. The Reading List has an
  icon of its own instead of the one for Bookmarks.
- iOS and Android: the bars and the status bar turn dark over a page that is dark only through its colour
  scheme.
- Android: Clear Browsing Data empties what websites stored at once, also while a page is open, and no
  longer deletes at the next start what they stored since.
- Android: Tarn no longer closes when a profile leaves Lockdown.
- Android: closing the private space stops its downloads, after asking while one still runs. Closing a burner
  tab stops that tab's downloads.
- iOS: a download that goes on after its private space or burner tab closed is no longer listed in a later private space.
- iOS: a new window is judged by the frame that opens it, through redirects too.
- Android: a page on your own network that you open and stop just as it starts is no longer reported as blocked.
- Android: closing a burner tab deletes what its sites stored at once, no longer only at the next start, and
  the list of recent apps shows no picture of Tarn while a burner tab is open in front.
- Android: a copy of a file you picked or opened no longer stays in Tarn's cache when Tarn is stopped while it reads it.
- iOS and Android: after Go Back on a certificate warning the address bar names the page that is still
  shown, with its "Not Secure" mark, not the address that failed.
- Links to other apps (mail, Zoom, Teams) inside a page's frame ask to open the app after your click
  instead of doing nothing (macOS, Windows, Android).
- A download a frame inside the page starts (macOS, Linux, iOS), or one over the limit of 10 in
  10 seconds (Linux), is still refused but now says so.
- The fourth pop-up in 10 seconds is still refused but now shows the blocked pop-up notice.
- A pop-up that closes itself, such as a sign-in window, returns to the tab that opened it, without a
  "Tab closed" notice.
- A new tab that only downloaded a file closes and returns to the page that opened it, instead of
  staying blank (macOS with WebKit, Linux, iOS, Android).
- Android tablets: the mini window for links from other apps says when its page is not secure.
- Android: a download from a pop-up on the same host as the page that opened it is sent that host's
  cookies, so signed-in downloads work, and the finished notice no longer names a Files folder other
  apps cannot see.
- macOS: a page's own Print button opens the print dialog.
- macOS: ⌘-click and middle-click open a link in a background tab and ⌘⇧-click opens it in front,
  instead of leaving the page. The page menu says "in New Tab" for images, video and audio, too.
- macOS, Windows: Retry loads the address that failed instead of the page still shown.
- macOS, Windows: a notice about a page goes away when the tab moves to the next page, and Esc puts
  a notice or an error away.
- macOS, Windows: a refused sign-in says "Wrong user name or password." and keeps the user name; after the
  third attempt Tarn says why it stopped. On macOS, cancelling shows the site's own page instead of
  nothing.
- macOS, Windows: a link, pop-up or saved tab with an address Tarn does not open says so instead of
  doing nothing.
- macOS, Windows: Find in the JSON and source views says it does not search them instead of opening
  a field that finds nothing.
- The new desktop app draws the clear edges High Contrast promises around the sidebar, the command
  bar, the site card, questions and notices.
- A notice in the new desktop app shows only in the window it belongs to: what you do in a browser
  window no longer shows in Settings, and what Settings has to say shows there.
- The Rune desktop preview's search bar works while a Library page is open: ⌘L or a click opens
  the field, and opening an address leaves the Library.
- Right-clicking selected text in the Rune desktop preview offers "Search with" and the search
  engine you chose, also in private windows, in place of macOS's own search with Google. The
  search opens in a new tab of the same space; burner tabs and pages at Lockdown
  do not offer it. An extension's sign-in page shows no entries that would do nothing there, and
  macOS's search is gone from the windows extensions open.
- The Rune desktop preview gives the page the keyboard back, so the space bar and the arrow keys
  scroll it: after you open an address, close the command bar or the find bar, or pick a tab. A
  click in the page also closes an open menu or card.
- The command bar and the new tab page of the Rune desktop preview complete an address you visited
  while you type it, as the address field does.
- Insert Snippet in the Rune desktop preview, and Insert for an answer of the assistant, type into
  the field the page has its caret in.
- In the Rune desktop preview "Insert Snippet…" in a page's right-click menu opens your snippets.
- The Rune desktop preview loads a crashed page again once by itself. A tab a page opened that
  only started a download, or that closes itself, goes away and leads back to the page that opened
  it.
- The Rune desktop preview takes the back and forward buttons of a mouse over any page. An address
  you type completes next time even if its site redirects it, such as to "www.".
- The Rune desktop preview warns when its built-in protections could not load, gives unused memory
  back when you leave it, and keeps no cached pages in the Developer profile.
- The Rune desktop preview says when ad and tracker blocking is still off in a tab that left a
  site where you paused it, and turns it on with one click.
- Find and zoom in the Rune desktop preview say why they do nothing over the JSON and source views
  and at a device size.
- The Rune desktop preview says when Chromium could not start and a tab opened in WebKit instead.
- In the Rune desktop preview, the notice that Tarn stopped asking after three sign-in attempts,
  or that Chromium could not start, stays on the page it is about.
- Deleting everything in a profile of the Rune desktop preview stops its extensions before what
  they stored is removed, and starts them again afterwards.
- Cards of the Rune desktop preview, such as Edit Space and a group's Colour and Icon, keep the
  keyboard while they are open: Tab no longer leaves them for the page, Esc closes them from every
  field, and the arrow keys reach their colours and icons. A page that had the keyboard before gets
  it back.
- An address you type on macOS loads again if its load does not begin, and Tarn says so if it did not
  load.
- Cancelling a download on macOS leaves a file alone that you put in its place, and one you wrote to
  while the download was paused. A paused download stops instead of writing over such a file.
- On macOS, and on Chromium pages elsewhere, Tarn asks about a page at Lockdown that no longer
  responds, as on every other page.
- In the Rune desktop preview, downloads that go on after their profile or its data was deleted are
  finished properly when you quit: what is left of them is marked as downloaded or removed.
- In the Rune desktop preview, Go Back on a warning page leads to the page you came from when that page
  had already gone.
- In the Rune desktop preview, Go Back on a warning over a Chromium page leads to the page as you left
  it.
- In the Rune desktop preview, a page no longer shows dark for a moment when its tab gets a new page.
- In the Rune desktop preview, leaving a burner space or closing its window stops the downloads that still run in it.
- In the Rune desktop preview, a Chromium download that leaves the list also stops: when its profile goes to
  Lockdown, when its data is deleted, and when the profile whose data it shares goes to Lockdown. Lockdown
  lists it as failed, so you can start it again. A closed page kept for its downloads goes once they end.
- In the Rune desktop preview, a download that still runs when you quit is listed as failed, so you can start it again.
- In the Rune desktop preview, a link you open from a small window goes to the space its site always opens in.

### Changed

- Nightly builds on macOS, Windows, Linux, iPhone and iPad now carry the new Tarn apps, with your
  spaces, tabs, bookmarks and settings. They arrive as a normal update on the Nightly channel, on
  iPhone and iPad through TestFlight. On Linux and for a portable Tarn on Windows you install the
  nightly yourself. Releases stay as they are.
- On the Mac, the new desktop app deletes what sites stored in Chromium tabs of the app before it,
  such as drafts and offline data, and sites opened in Chromium tabs ask you to sign in again. WebKit
  tabs keep both. If you go back from a nightly to a release, what they stored stays in
  `~/Library/Application Support/Tarn/Chromium-OSR`, where the released app cannot delete it: quit
  Tarn and delete that folder yourself.
- Linux, iOS and Android: Tarn is built on Native Shell 0.11.0, up from 0.5.0.

### Security

- Linux: the libraries Tarn uses to talk to the desktop over D-Bus, zbus 5.19.3 and zvariant 5.15.2, fix
  two flaws through which a crafted message could cut Tarn off from D-Bus, use up its memory or make
  it crash (RUSTSEC-2026-0740, RUSTSEC-2026-0741), and a deadlock that could stop a D-Bus service from
  answering (RUSTSEC-2026-0752).
- macOS, Windows: Chromium tabs no longer send Google the address, name and hash of files you
  download or a description of the form fields on a page, and no longer ask Google whether you are
  online when a page fails to load. Google already refused the first two, as Tarn has no Google API
  key, so no protection is lost: Tarn's block lists and download warnings work as before.

### Fixed

- On the Mac, Delete Everything in a profile of the Rune desktop preview that shares its cookies and site
  data with another also deletes them in Chromium tabs, for both, as it did in WebKit tabs.
- A video playing with sound moves into Picture in Picture when you switch tabs also while the page
  holds another, paused video, on macOS and iOS; on macOS also on YouTube after a preview played in
  a list, and such a tab no longer goes to sleep while it plays (#244).
- In WebKit tabs on macOS, Picture in Picture's Back to Tab button shows the video's tab, with Tarn
  in front, also when you are on another tab, and only that button shows it (#244).
- On Windows and in Chromium tabs on macOS, the tab of a video that returns from Picture in Picture
  shows also while another tab plays media or the video is muted. There and on iOS it shows at most
  once a minute and without bringing Tarn in front (#244).
- A page that plays other media beside its video in Picture in Picture no longer switches you to its
  tab while the video stays there or when you close its window, and the sidebar's controls act on
  that video unless it is muted (#244).
- Linux: the first page after a restart loads sooner, because Tarn keeps the compiled filter lists
  instead of compiling them at every start.
- macOS, Windows: confirming a question about deleting a profile acts only on that profile, also when
  another window deleted it and made a new one meanwhile.
- macOS: Bitwarden's Safari extension no longer keeps WebKit busy while Tarn does not recognise it
  as Bitwarden's own or Bitwarden integration is off (#259).
- macOS: Tarn recognises Bitwarden's Safari extension from the Mac App Store, so with Bitwarden
  integration on it can copy to the clipboard and unlock with Touch ID through the Bitwarden app.
  Other Mac App Store extensions keep the identifier they have in Safari, so their websites can
  reach them (#259).
- iOS: deleting a profile deletes its website data store, at a later launch where a page or a
  download still uses it.
- A file opened with Open File still shows after you move its tab to another space.
- Linux: a tab you move to another space before opening it again keeps its address, and one you
  close then keeps its title under Reopen Closed Tab.
- A tab moved to another space by sync or in another window no longer stays in the split view it
  left, and on iOS and Android another tab takes its place on screen.
- Browse for Me reads the results of a search instead of the search engine's own promotions and adverts.
- Android: an assistant command or an extension's entry chosen on selected text gets that text.
- Android: a live clip taken again shows its page instead of a black picture.
- The mini player's back and forward buttons show that they skip 15 seconds instead of plain arrows.

## [0.3.0] - 2026-12-08

### Added

- Extensions can run scripts and style sheets in a page's frames (`frameIds`, `allFrames`) where you
  granted that frame's site; on Linux only in the top frame.
- Importing from Arc brings its open tabs into their spaces, its Favorites as tiles in every
  imported space and its Air Traffic Control rules as space rules; a site you already route keeps
  its rule.
- macOS and Windows get the Gestures layout: tabs behind a bar under the page, swipe on it to change
  tabs, swipe up on a Mac trackpad or press its button for a deck of tab cards the keyboard drives.
  Turn it on in Settings › Layout › Tabs, the View menu or the command palette.
  Linux gets the same bar and tab deck, in Settings › Appearance › Tabs and the command palette.
- Easels on every client: canvases of notes and page clips, kept on this device per profile.
  Clip to Easel takes the visible part of a page, never in a private space, a burner tab or at
  Lockdown. Open them from the History menu or the command palette on macOS and Windows, the
  Library or the palette on Linux, where Clip to Easel sits under the page menu's Capture, and the
  page menu, Capture or the tablet palette on iOS and Android.
- A calendar of today's events on macOS, Linux (not in the Flatpak), iOS and Android: turn it on per profile and Tarn
  shows your device's calendars in the sidebar, or on a phone's start page under the quick links,
  after the system asks where it does. Nothing leaves the device, events stay in memory and never
  show in a private space; a meeting link opens in a new tab.
- Ask by Voice on macOS and iOS: hold the assistant's microphone button to speak your question; it
  is recognised on your device only and put into the question field, and nothing is sent until you
  press Send. Never in a private space, a burner tab or on a Lockdown page.
- Pinch to summarise on macOS and Linux: pinch a page on the trackpad while it is zoomed all the way
  out to open the assistant with the page attached and Summarize ready to send, with AI on; nothing
  is sent until you press Send.
- Easels: mark a clip Keep Live and Tarn takes it again from its page whenever you open the easel or
  choose Refresh Live Clips, in the page's own profile and Shield rules; never on its own, never on
  your home network or at Lockdown.
- On an iPad, Open in Tarn moves the page from the mini window into the tab with its history, instead
  of loading it again.
- Linux: a portable download, `tarn-<version>-linux-x86_64.tar.gz`, runs from its folder and keeps
  its data there; it uses the system's WebKitGTK 6.0.
- iOS and Android get Developer Mode behind the Web Inspector switch, as on desktop: JSON pages open
  as a collapsible tree with a Raw view, and servers on common dev ports (3000, 5173, 8080 and others)
  are listed in Settings › Developer and on the start page. Never at Lockdown.
- On iPad and Android tablets with a hardware keyboard, shortcuts can be changed in Settings › Keyboard
  Shortcuts, with the same conflict rules as desktop; undo, copy, paste, select all, find and Escape
  stay with the system.
- With Developer Mode on, iOS and Android get Responsive Size in the page menu, and on tablets in the
  toolbar. It shows the page at phone, tablet and laptop widths, scaled to fit, and the last step
  returns it to its own size.
- Site scripts on every client: your own JavaScript for a site, run in an isolated world of that
  site's pages only. Off until you turn on Settings › Protection › Sites › Site scripts, each new
  or imported script starts switched off, and none runs in a private space or a burner tab.
- A Google Meet call in the mini-player shows its chat underneath, where you can type a line, on
  macOS, Windows, Linux and iOS; never in a private space, a burner tab or at Lockdown.
- The assistant can take matching entries from your history (Add Matching History, at most 50, each
  shown before you send) and rename your pinned tabs (Tidy Tab Titles, sending only their hosts and
  titles, undoable), on every client. Each is its own switch in Settings › Extensions & AI, off
  until you turn it on, and history is never added with CLI all access.
- The assistant can answer through the OpenAI API with your own key, on every client. It is off
  until you choose it in Settings › Extensions & AI, the key stays in your system's secret store,
  and OpenAI is asked to store nothing, with its tools and web search off. Tidy Tab Titles,
  link-preview Summarise and Browse for Me are not offered with it.
- Browse for Me on every client, off by default: the assistant searches your search engine, reads
  up to 6 result pages out of sight, without your cookies, site data or history, and answers with
  its sources listed. Turn it on in Settings › Extensions & AI; never in a private space, a burner
  tab or at Lockdown, and never with CLI all access.
- On every client a link preview can be summarised in the assistant: turn on the
  summary in Settings › Extensions & AI, then click Summarise in the open preview; nothing is sent
  before that click, and never for a local file, a home-network page or a private, burner or
  Lockdown page.

- Linux: a two-finger swipe over the sidebar moves the space list with your fingers and lands on
  the next or previous space; Ctrl-click a Library item to open it and keep the Library open; the
  page menu puts the site, its Shield level, a Reading List star, Share, Copy Link, Reader and Find
  on top.
- Android: pages in another language offer to translate on the device (Android 12 and later), with
  installed language packs only; nothing leaves the phone.
- Android: sites that ask for a client certificate show the system's certificate picker; Cancel
  sends none.
- Android: Open in Tarn in the mini window keeps the page and its back history instead of loading
  it again.
- On iPhone and Android phones, pinching in on a page already at its smallest zoom opens the
  assistant with the page attached and /Summarize ready; nothing is sent until you press Send.
- iOS and Android can install an extension from a folder in Settings › Extensions, with the same
  consent as a .zip file, and tab groups on phones show an icon you pick.
- On iPad and Android tablets, Settings › Appearance › Design puts the address field in the
  sidebar, in a bar above the page or in a compact bar, and Hide sidebar automatically keeps the
  sidebar out of the way until you need it.

### Changed

- A private space starts at the Shield level of the profile you open it from. In the Rune desktop
  preview, opening it again from a stricter profile raises it; a level you set in it stays.
- On phones and tablets, + opens the address field over the page instead of an empty tab, unless you chose otherwise. Settings › Tabs still offers both.
- The empty command bar on every client starts with Switch To, your most recent other tabs, and Do,
  what you can do with the page; then come Favorites, Frequent and Quick Actions.
- With tabs in the sidebar, a tab opened from a link or pop-up now opens on top of the unpinned
  tabs, or of its group, like every other new tab, on every client; with tabs on top or the
  gestures bar it still opens after the tab it came from.
- iPad and Android tablets start with the Sidebar design, the address field in the sidebar, as on
  macOS; Settings › Appearance › Design switches back to Classic.
- On Linux a tab dragged to another window, or a link peek or mini window opened as a tab, keeps
  its live page and back history instead of loading it again.
- **The new desktop app's command bar matches the final design.** Its hint, addresses and actions
  are softer than the titles, the field is larger, and its rows sit closer together with more room
  at the edge.
- **The hint in the new desktop app's start page field is softer than what you type.** The glass
  under it hides a little more in light themes, so the hint stays easy to read.
- **The new desktop app's sidebar is calmer.** The profile button is a plain outline until you
  have several profiles, which then show their letter and colour. The dot of the open space takes
  the accent colour unless you gave the space one of its own, the space's name is softer, and the
  bottom row sits lower.
- **The new desktop app's site card has the size and place of the final design,** and the − and +
  of its zoom are as dark as the number between them.
- Buttons in the new desktop app's Settings are rounded rectangles.
- Notes in the new desktop app's Settings are in regular weight.
- The window buttons of the new desktop app's Settings sit a little further from the corner.
- The themes in the new desktop app's Settings show the start page in their colours, four in a
  row.
- In the Rune desktop preview, closing tabs with the mouse is calmer: the next tab slides under
  the pointer within a fifth of a second, and the tabs on top share their row anew only once the
  pointer leaves it, so you can close several without moving your hand. With Reduce Motion they
  move at once.
- In the Rune desktop preview, the command bar grows out of the search bar and goes back into it,
  within a fifth of a second and from wherever it is when you change your mind; you can type from
  the first moment. With Reduce Motion it opens and closes at once.
- In the Rune desktop preview, the colours of two spaces with themes of their own blend while you
  swipe between them in the sidebar, following your fingers. Text stays readable all the way,
  security prompts keep the colours of the space shown, and a private space never blends. With
  Reduce Motion the colours change once you let go.
- In the Rune desktop preview, a ring around the downloads' button fills while downloads run and
  ends in a check mark for a moment once the last one is saved. It stays empty while a site does
  not say how large a file is.
- Submenus in the Rune desktop preview, such as Split View and Add to Group, open beside their
  menu, which stays in sight: rest the pointer on the row, click it or press Return or →, and go
  back with ← or Esc.
- In the new desktop app, the Snippets shelf of the library has the switch that turns off writing
  out `;name` in the address field and the command bar.
- In the new desktop app, the sidebar says when a downloaded update is ready and restarts Tarn
  into it.
- In the redesigned desktop app, buttons say what they do and which keys do the same when the
  pointer rests on them for half a second. A tip goes with a click, a key or a scroll, stays
  inside the window and never shows while a security question waits.

### Fixed

- Picture in Picture's Back to Tab button on macOS, Windows, iOS and Android takes you back to the
  video's tab also when the site's own button put the video there, as on YouTube.
- Tarn 0.2.0 no longer crashes at start on Linux.
- On Windows, Task Manager lists Tarn's processes as Tarn instead of "CEF Bootstrap Application",
  and `tarn.exe` carries Tarn's version.
- An extension's popup and pages open again after you allow it every server in Settings ›
  Extensions.
- On Linux, taking back the servers you allowed an extension holds for its open pages at once,
  unless their Shield level was just changed and its built-in rules are still being prepared; then
  it holds as soon as they are ready.
- Extension rule changes are applied once per burst on every client, stored extension rules that
  failed to load are no longer overwritten, offscreen documents open from their full address and get
  no server grants, and options pages with encoded names open.
- Extensions can send a frame's id back to Tarn on macOS and Windows, so messages to one frame arrive.
- Web Inspector stays off at Lockdown on every client.
- Importing a space file is all or nothing: a file that fails part-way adds no spaces.
- In the Linux tab menu, Copy Link copies the exact address again, next to Copy Clean Link.
- Linux no longer opens a blank window at start while it prepares the built-in content rules.
- A page stuck in a loop under Chromium on macOS no longer keeps its process running after Tarn
  gives up on it.
- iOS: Clip to Easel and Take Screenshot no longer save a white picture when used from the menu.
- On iOS and Android, Peek in a link's long-press menu opens the link in a sheet over the page, in
  the page's profile and Shield. It gets the pop-up limit and the local-network check of Open Link
  in New Tab, also in a burner tab, and the page's own pop-ups stay closed. Open in Tab loads it in
  a new tab, or in the burner tab it came from, and Close or a tap beside the sheet dismisses it.
- Settings › Downloads has a new "Show system screenshots in the Library" switch, off until you turn
  it on: the Library's Downloads page then also lists, newest first, the screenshots the system saved
  (the Desktop or the folder you chose on macOS, Pictures\Screenshots on Windows and Linux), and a
  row shows the file in its folder. Tarn reads only file names and dates there and never opens or
  changes a screenshot. It is not offered in private spaces, on iOS or on Android.
- Settings › Advanced › Developer has a new "Developer tools on local pages" switch, off until you turn it on:
  Web Inspector is then available on pages from localhost, 127.0.0.1 and ::1 in any profile, never in
  a private space or at Lockdown. macOS, Windows, Linux and iOS have it; Android's WebView can only
  be inspected for every page at once, so it keeps to the Developer switch and profile.
- Settings › Appearance has a Favorites in every space switch, off until you turn it on, also in the
  command palette on every client: with it on, each space of a profile shows the profile's favorite
  tiles, once per site. Other profiles and private spaces keep their own.
- A live folder can follow a merge request or issue list on gitlab.com as it already follows a
  GitHub list: open the project's list in a tab and the folder fills with that project's merge
  requests and issues. Tarn still makes no request of its own.
- On macOS, a finished download can be dragged out of the downloads list into Finder or another
  app, which gets a copy; the file stays where it is. A file that was moved or deleted, or that
  Tarn could not mark as downloaded, is not offered. Windows, Linux, iOS and Android follow.
- Share All Spaces… (the space menu and the command palette, on every client) saves every space of
  the current profile that can be shared in one `.tarnspace` file. Import Space… and opening such a
  file add the spaces together, or update the ones an earlier import of the file made, after one
  confirmation. Private spaces are never included, and a Tarn that predates this change reports
  the file as made by a newer Tarn.
- Extensions that ask for the `offscreen` permission can keep one hidden document of their own
  (`chrome.offscreen`) on every client, for work that needs a page. It can only exchange the
  extension's own messages, and Settings › Extensions & AI has a switch for it, on by default.
- Extensions can use `chrome.windows` for their own pages on every client: `getCurrent`, `getAll`,
  `get`, `getLastFocused`, `create` for their options page and `remove` list and close only the
  extension's own open popup, options and side panel pages, never your windows or tabs.
- Settings › Extensions & AI installs a Firefox `.xpi` package like a `.zip` on every client; a
  Manifest V2 one is refused with the same message as any other.
- Extensions that ask for the `declarativeNetRequest` permission can add network rules while they
  run (`chrome.declarativeNetRequest`: dynamic and session rules, and turning their rulesets on or
  off) on every client. The rules follow the same limits and the same per-site grants as an
  extension's packaged rules, and the permission now shows in the install prompt even when the
  extension ships no rules of its own. An extension you installed before keeps that permission, and
  `offscreen`, off until you update or reinstall it and confirm the prompt.

## [0.2.0] - 2026-12-07

### Changed

- On Linux a finished download shows its notice over the page and the notice goes away by itself
  for a harmless file; on iOS and Android a download notice shows only on the tab it came from, in
  Tarn's security colours. On iPad and Android tablets Share sits in the address field, shown only
  for a page that can be shared. Check for Updates and Check Now show their progress on macOS and
  Windows.
- A new tab opens the start page by default on every client, with your theme's backdrop, pinned
  tabs and quick links, and setup picks it for every browser you come from. Settings › New tab
  opens still switches back to going straight to typing; a choice you already made stays.
- On iOS and Android, the tabs button of the Gestures bar is a rounded square that shows the current
  page, with the tab count at its corner and a card edge behind it when more tabs are open, and the
  tab overview shows each tab's page in both layouts. The pictures stay in memory, scaled down, and
  are never taken in a private space or burner tab, where the button and cards are plain grey.
- With the Glass style on, Linux, iOS and Android draw Liquid Glass on the controls that have it on
  macOS: the address field in every layout, the Gestures bar on phones and iPad included, the
  toolbar, sidebar and extension buttons, and on Linux the pinned tiles and the selected tab. The
  address field keeps Tarn's own security colours on its glass. Solid does not change.
- The Glass style no longer makes the window see-through on its own: Settings › Appearance has a
  separate See-through window switch, off until you turn it on, on macOS and Linux. Glass now has at
  most two more rows: Frosted or Clear where the system draws the glass, and that switch. The Tint,
  Transparency and Blur behind the window settings are gone; Tarn uses the tint and transparency
  it already defaulted to, always blurs the desktop where it can, and still holds transparency back
  as far as text needs. Corners and Frame have their own Shape group on macOS and Windows. First-run
  setup calls the plain style Solid, as Settings does.
- New Tab on a tab that shows no page yet keeps that tab and puts the cursor in its address field
  instead of opening a second blank tab, on every client, from the New Tab button, shortcut, menu
  entry and command. A pinned tab, one in Split View and New Tab in Group still get a new tab.
- The start page's search card no longer casts a wide soft shadow around itself, the dimming behind it
  over a backdrop fades out instead of ending in a visible box, and an empty space
  shows only its New tab row in the sidebar, without the "Tabs you open here stay in this space."
  note, on every client.
- On macOS and Windows with Liquid Glass, the logo above the start page search is one clean,
  slightly larger outline without a tile, instead of a doubled traced line on a glass tile.
- Tarn looks more finished on every client. Buttons, tiles and the selected row look raised, with a
  light top edge and a soft shadow, and fields and switches look sunken, without outlines. Text
  follows one tighter scale with headings in sentence case. The command bar is quieter: no boxes
  behind icons, one grey shortcut label, "…" only on the highlighted row, and a footer that says what
  Return and → do. The start page shows your pinned tabs under the search card, and hides them while
  you type. Style › Glass now also turns the controls to glass on every client: the system's Liquid
  Glass on macOS and iOS 26, a see-through glass Tarn draws on Windows, Linux, Android and older
  systems; there is no separate Liquid Glass switch. Settings groups the
  rows of each section on one raised card, as System Settings does, with sunken pickers and the
  selected tab as a raised pill; on iPad and phones the same groups open as a pushed list. The
  Library has a sunken search field, sentence-case sections with space between them, a quiet count
  beside each page (bookmarks, Reading List, downloads in progress, snapshots, memory used) and a
  footer that says what Return does, and what the remove key does on a bookmark, snapshot or
  History row. First-run setup shows its options in one raised group, with radio dots for a pick
  and switches for what Tarn may do, a glowing main button, a quiet footer and its preview on a
  soft accent light, where the Shield step shows a floating card of what Shield does; its tiles,
  swatches, sliders and summary share that look, and the import step plays your old browser's
  saved pages flying into Tarn's sidebar; nothing is read or imported until you choose. On iOS
  and Android, pop-ups, menus and cards grow out of the button that opened them and shrink back
  into it, and a new tab and its address field come up from the bottom; with Reduce Motion
  everything shows in place.
- The site pop-up is more compact: the green count in its header says how much Shield stopped on
  the site, and the line under the Shield level starts with it. Permission prompts show the site in
  bold, a tile tinted in the colour of what is asked, and point at a new request mark in the address
  field. The answer Return gives shows a Return key. Confirmations are drawn by Tarn on Linux, iOS and
  Android too, over a dimmed window. Notifications are pills whose close button is ringed by the time
  left, which stops while the pointer rests on them; on macOS and Windows the close button is new. The assistant floats with raised chips, a sunken composer and a Send
  button that lights up once there is something to send. Certificate and dangerous-site pages have
  a lit card, a tinted warning tile with the site under the heading, and their buttons on a quiet
  band; their colours and the way through stay as they were.
- Tarn's own look is calmer on every client: the Tarn and Tarn Light themes use a neutral slate
  palette with a quieter blue accent, and selected rows, segments and tabs share one neutral
  fill. The previous blue look stays as the built-in Lake and Lake Light themes, with slightly
  deeper panels so security colours stay readable on them, and Settings › Appearance still
  changes the accent and the theme. Themes can set the selection fill with `--tarn-selected`;
  other themes keep selecting in their accent.
- The page menu on iOS and Android is shorter and starts with the page: its site, Shield level and
  a star that saves it to the Reading List, then Share, Copy Link, Reader and Find as big buttons
  and the tab actions as one row. Capture and the less used items sit one step deeper, under
  Capture and More. On iPad and wide windows it opens as a card above the menu button, and in the
  Gestures layout holding the menu button opens Share.
- On iOS and Android, Gestures is the main layout: a new install starts in it, and so does anyone
  who never picked a layout, with one bar at the bottom and swipes between tabs. Anyone who picked
  Touch keeps it, and Settings › Appearance › Layout still switches. A tablet's Mac layout falls
  back to Gestures while the window is too narrow for it.
- On iOS and Android, swiping the Gestures bar sideways moves the page with your finger, and the
  neighbouring tab slides in beside it, showing its last preview or its icon and title until it has
  one; let go short of the switch and both spring back. With Reduce Motion the page cross-fades
  instead of sliding.
- Buttons, segmented controls, choice buttons, chips and toasts are pill-shaped on every client;
  fields, rows, menus and cards keep their rounded corners. A theme can give controls other corners
  with `--tarn-radius-control` (`pill` or `0` to `24px`), and Square corners keep them square.
- Settings are shorter on every client. Six tabs replace the fourteen panes: your profile,
  Browsing, Appearance, Protection, Extensions & AI and Advanced. Each tab shows its main settings
  first; the rest sit in rows that open in place, and Search opens the row that holds what you
  typed. Privacy is now Protection. The profile tab lists your profiles and, once each, every site
  you set something for, leading to its controls under Protection › Sites, where site permissions,
  certificate exceptions and space rules now live. Notes and Snippets move to the Library (the menu
  on iOS and Android), and the shortcut keys are changed in the Keyboard Shortcuts sheet (⌘/ or the
  command bar). Open Notes, Open Snippets and Keyboard Shortcuts are in the command bar, and
  searching Settings for them still finds them. No setting was removed. In the Settings window ⌘1–6
  picks a tab and ⌘F searches (Ctrl on Windows and Linux).
- On macOS, an AI agent's screenshots on a Retina screen are 1280 pixels wide instead of 2560:
  a quarter of the pixels, so they arrive faster and cost the agent less to read.
- An AI agent waiting for a page to load or show some text learns it is there up to 150 ms
  sooner. On macOS, Windows and Linux.
- With Chromium on macOS and Windows, the switch in Settings › Advanced that lets Chromium check the
  time with Google is now called Let Chromium check the time with Google and says that Tarn blocks
  the request while it is off. It is still off by default.
- Pop-ups, the address palette, prompts, toasts, the find bar and switches spring into place on
  Linux, iOS and Android as on macOS and Windows, pop-ups with a small overshoot. Reduce Motion
  turns it off.
- More of Tarn moves instead of snapping: on macOS and Windows an in-window question fades its
  backdrop in and rises into place, and a screenshot or measuring selection fades in under its
  hint; on macOS and Windows the Shield card fades in, as it already did on iOS and Android;
  on every client the find bar shakes when the page has no match. Reduce Motion keeps all of it
  still.
- A new app icon and logo: a bold blue peak over a light lake with a white outline, on a warm
  white tile. It replaces the old mountain-lake picture in the Dock, the taskbar, the start page
  and setup, on every client.
- A new first-launch intro on every client: the view glides low over a lake towards a range of
  ASCII mountains, tilts up and stops; a line of light traces the middle peak, which is Tarn's
  logo, rises onto the new icon with the line "The calm, private browser.", and setup follows. A click, a tap, Return or Esc skips it, and it does
  not play with reduced motion. It replaces the dive into the logo on macOS and Windows and the
  night-sky intro on Linux, iOS and Android.
- Settings › Appearance › Logo switches between the new logo, the default, and the original one, on
  every client: on the start page and in setup, and as the app's icon in the Dock while Tarn runs,
  on Tarn's windows and their taskbar buttons on Windows (a pinned button keeps the installed icon),
  in the Android app list once you leave Tarn (some launchers then remove Tarn's home-screen
  shortcut, which can be placed again), and on Linux windows where the desktop shows a window icon.
  The iOS home-screen icon stays the new one for now, and with Liquid Glass the start page draws the
  original logo without the glass outline.
- The Shield card in Settings › Profile has a new design: deep blue water with Tarn's mark engraved
  in it, the profile's name, its Shield level and three counters on the front, and on the back the
  date it started counting, four stamps (its years, then 100, 1K and 10K stopped, faint until
  reached) and the way to the next one. Change Design moves the mark and the light a little. The
  card looks the same in light and dark themes, and Share Card and Save as Image show the new front.
  On every client.
- Settings on Linux, iOS and Android are grouped more simply. Linux splits Appearance into Layout,
  Window and Sidebar, puts motion and shortcut tips in one section, and moves the filter-list
  update switch into the Shield group. iOS and Android show the two tab memory choices in one card,
  Sort downloads and Set Up Tarn Again together, and the three suggestion and history switches in
  one group. On all three the Glass row is called Style, with shorter notes for it and Corners.
- Liquid Glass (macOS and iOS 26 and later) offers Frosted or Clear glass under Settings ›
  Appearance, as the system's own setting does; the slider beside it is now Tint, how strongly the
  theme's colours tint the glass. On macOS the start page's search card is glass too, and its logo
  becomes an outline of its mountains and lake on glass.
- Pinned sites sit closer together in the sidebar on macOS, Windows, Linux and the iPad's Mac
  layout; on macOS, Windows and Linux the shield in the sidebar's round address field is a circle
  set evenly into it.
- Pinned sites stay at the top of the sidebar while the tabs below them scroll. On macOS, Windows,
  Linux and the iPad's Mac layout.
- Tidy, the assistant's grouping and their Undo move each tab to its new place with an animation
  instead of jumping, on every client; on Linux, iOS and Android a group Tidy makes fades in with
  its tabs. Reduce Motion turns it off.
- The address field and Tarn's security surfaces take the theme's colour for their fill: banners
  such as the agent-control banner, prompts, notifications, the site settings card, blocking and
  certificate pages, download warnings, the link peek's origin, the private and Shield chips and
  theme badges, so under Graphite they are grey instead of Tarn's blue. Their text, warning and
  danger colours, icons, edges, buttons and hover states keep their fixed colours, and a theme
  whose fill would make any of them hard to read keeps Tarn's. On every client.
- Windows gets each automatic Chromium update in the same release as macOS, instead of waiting for
  the next full release.
- Graphite and Ember are official themes now, installed from
  [themes.tarnbrowser.com](https://themes.tarnbrowser.com): Install in Tarn there opens a
  confirmation in Settings › Appearance, built from Tarn's signed copy of the
  [tarn-themes](https://github.com/Quavon-dev/tarn-themes) catalog, and nothing is downloaded
  until you press Install. Settings › Appearance › Browse Themes opens the site, and Check for
  Updates updates the official themes you installed. Tarn, Tarn Light and High Contrast stay
  built in. If you use Graphite or Ember, Tarn installs its official copy from the
  file it already has, with no download, and keeps showing it. On every client.
- Settings are easier to read. Choices with long names, such as when tabs sleep or the search
  engine, open in a menu behind a button with a clearer pop-up arrow; on iOS and Android only a row
  of more choices than fit the width does. On macOS, Windows and Linux a long description keeps one
  short line, and the info mark beside it opens the finer print, by click or keyboard; General
  holds fewer one-row sections. On macOS and Windows rows also have more room and the long Tabs and
  Appearance lists are split into smaller groups. What a setting sends off the device stays in its
  visible line.
- Pinned sites in the sidebar are square tiles, and the open one is a brighter card (with a soft
  shadow in light themes) in place of an accent fill and outline; resting tiles lose their
  outline in dark themes. Settings › Appearance › Pinned sites now picks Square, Wide (the
  earlier shorter tiles) or Compact. On every client with the tile sidebar.

### Added

- Features that macOS already had now reach the other clients:
  - Linux: Liquid Glass group cards, find bar, start card and start page; notices stacked behind
    the one shown; page pictures in the recent-tab switcher; the Shield card fades in and leans
    towards the pointer; panels and the command bar fade out; bookmarks are dragged in the sidebar
    and moved up or down in the Library; a peeked page's alert, confirm and prompt are asked in the
    peek; Pause and Resume for Read Aloud; View Page Source; Show or Hide Inspector; Insert Snippet
    in a text field's menu; Insert into Page in the assistant; Give AI full access; Share and the
    bookmark star in the address field; a check mark after Copy Link and Bookmark; download notices
    float over the page; asking before a form is sent again; Agent setup as code with Copy; a custom
    space colour; brand icons for apps pinned in setup; installing an extension from a folder;
    New Private Window and New Burner Window in the desktop entry; the arrow keys in first-run
    setup; the startup and frame trace; the Library's own rows narrowed by its search; a new
    profile's first space named after it; an extension's pop-up takes its page's size; the find bar
    follows the tab you switch to; the Library's pages turn and the chevrons spring; a PDF saved from
    the viewer is named after the document; and Use My Logins and Use My Tabs for agent control,
    each off until you turn it on, with the same approvals and limits as on macOS.
  - iOS and Android: Settings › Advanced › Developer with Web Inspector; Measure; waiting notices
    stack behind the one shown; a bookmarks manager with Bookmark Tab and Bookmark All Tabs, and
    bookmarks in the tablet sidebar; Edit Profile and a profiles list to switch; deleting a profile
    with its last space; Mute Site; the
    tile grid on phones; Save as PDF and Print… (Print only on Android); View Page Source; Pause and
    Resume for Read Aloud; page pictures in the recent-tab switcher; the warning page with Visit
    Anyway and the adult and pop-up switches for listed sites; Insert Snippet in a text field's
    menu; Insert into Page in the assistant; the accent colour and the after-closing-a-tab choice;
    archiving unused tabs; the YouTube ad script; Liquid Glass on the start page, find bar and
    selected tab; gliding highlights on the iPad sidebar and the phone tab switcher; the Shield card
    leans under a finger; a custom space colour; brand icons for apps pinned in setup; a new
    profile's first space named after it; an extension's pop-up takes its page's size; the find bar
    follows the tab you switch to; a check mark after Copy Link in the iPad share menu; Netflix
    keeps playing while its tab is hidden; and every site with its own settings is listed under
    Protection › Sites; on phones, Tab Actions on each card in the Tabs sheet (rename, duplicate,
    close others, sleep, move to a space) with Close All Tabs, Sleep Inactive Tabs and reopening a
    recently closed tab, and Clean Up's groups shown in the Tabs sheet; Sleep Tab and Sleep Other
    Tabs in the tablet sidebar's tab menu too; and a check mark after Bookmark Tab.
  - iOS: Picture in Picture for a playing video when its tab goes away, and on-device page
    translation with the language packs already installed, in builds with translation.
  - iPad and Android tablets: Tab previews when the pointer rests on a tab.
  - Android: New Private Window and New Burner Window in the app
    icon's shortcuts, and the See-through window switch.
  - macOS: haptic feedback on Force Touch trackpads (Settings › Appearance › Motion), an
    extension's pop-up takes its page's size, and Insert Snippet in a text field's menu; on macOS
    and Windows a snippet's text in the Library can run over several lines.
  - Windows and macOS with Chromium: the Passkeys and security keys switch; on Windows the Liquid
    Glass start page; on macOS with Chromium, text on Liquid Glass follows the page's colour under
    it.
- Themes can set the colour of text and check marks on the accent (`--tarn-on-accent`) and the
  accent's colour on a primary button under the pointer and while pressed (`--tarn-accent-hover`,
  `--tarn-accent-pressed`), on every client. Without them a primary button in the Solid style turns a
  shade lighter under the pointer and a shade darker when pressed, in the accent's own colour; Glass
  keeps its light and dark veil. A colour that would leave the label under 3:1 is replaced, as
  Settings › Appearance notes. Switch knobs stay white.
- A long press on Back or Forward lists the pages that way in the tab, each with its title, site icon
  or initial and site, and picking one goes there, on every client. On macOS, Windows and Linux a
  right-click on the button does the same, and the command palette and the History menu have Show
  Back History and Show Forward History. On iOS and Android the Gestures layout's page pill lists both
  ways on a long press (it no longer copies the link there; Copy is in Share). Screen readers offer
  Back History and Forward History as actions on Back, Forward and the page pill. The list is read from the tab when you ask and is
  not kept, also in a private space.
- On iOS and Android, the Gestures layout's deck of tab cards has a search field that narrows the
  cards to tabs whose title or address match, a Close All button that closes the space's unpinned
  tabs with Undo, and the space's name, marked when private, which opens Spaces to switch.
- On iOS and Android, the Gestures layout's page pill goes Back with a short swipe to the right and
  Forward with one to the left, and the page stays put while it does; a swipe on the rest of the
  bar still switches tabs. VoiceOver and TalkBack offer Back and Forward as actions on the pill.
- On iOS and Android, the Gestures layout's bar follows the page as in Safari: reading on tucks it
  into the small handle with the site's name, and scrolling up a little or reaching the top or the end brings
  it back, as do a new page, another tab, the keyboard, a menu and the deck. Small jitters do
  nothing, and with Reduce Motion the bar fades instead of sliding. Tarn reads the scrolling from
  the system's own scroll view, so the page learns nothing.
- On iOS and Android, the Gestures layout teaches its swipes: once two tabs are open, a short tip by
  the bar says to swipe the address to go back or forward and the bar's ends to switch tabs, and
  after a few pages, to swipe up to see all tabs. Each shows once and fades after a few seconds or
  at a touch, VoiceOver and TalkBack read it out instead, and Settings › Appearance › Shortcut tips
  turns them off.
- Quick links under the start page's search card: up to eight sites you choose, kept per profile
  on this device, shown as tiles you click to open (Ctrl or ⌘-click and middle-click open a
  background tab on desktop). A start page without links shows nothing new. Add one with Add Quick
  Link in the command bar or the Add tile that appears when you point at or Tab to the row, and on
  touch in Settings › Appearance or a tile's long-press sheet. Right-click, ⇧F10 or the Menu key on a
  tile opens it in a new tab, edits, moves or removes it. Settings › Appearance and the command bar
  show or hide the row. A private space shows none and saves nothing. Tarn makes no request for them.
- The sidebar's bottom bar shows your spaces as dots beside the space name, the current one a
  wider pill in the space's colour, lightened or darkened where it would not stand out. Click a dot
  to go to that space; past five spaces (three on Linux and in the Mac layout on tablets, where each
  dot is a full-size target) the rest show as "+N", which opens the space menu, and the current
  space always keeps a dot. With one space only the name shows. The space name there is now set in
  the regular text size instead of bold, to leave the dots room. On macOS, Windows, Linux and in the
  Mac layout on iPad and Android tablets.
- The Tarn and Tarn Light themes' start page shows a snowy peak mirrored in a mountain lake, drawn in ASCII
  behind the start card, with ripples moving on the water. Settings › Appearance › Backdrop switches
  to none or an installed backdrop; the other themes keep the fog. On every client.
- A new first run: after the opening glide, five short scenes ask what most people set once. Bring
  your bookmarks, history and sign-ins over from the browser you used, which is read only once you
  press Continue and then counts up what came over; pick a look (Night, Daylight or Dusk) with
  tabs on the side or on top; see Shield stop trackers on a sample page built into Tarn and pick
  Standard, Strict or Lockdown; then meet your Shield card. From there, Start browsing keeps every
  choice, or Set up every detail opens the full step-by-step setup, whose last step now shows your
  Shield card. Return goes on, ← goes back and Esc skips the rest, keeping what you already picked
  and Tarn's defaults for everything else. A new install follows the system's light or dark
  appearance until you pick a look.
- Pull to reload on iOS and Android: pulling a page down from its very top reloads it, with the
  platform's own spinner in the theme's accent, in every layout. Pulling further down the page
  just scrolls.
- An AI agent controlling Tarn can now click and drag at a point of its latest screenshot
  (`click_at` and `drag`, `tarn click-at` and `tarn drag`), so it can use what a page draws
  without numbered elements, such as a chess board. The same checks as a click apply. On macOS,
  Windows and Linux.
- Drag a bookmark or folder in the sidebar to move it: drop it above or below another to reorder,
  on a folder to file it there, or on the Bookmarks header to bring it to the top of the list.
  From the keyboard, a bookmark's menu in the Library (Shift-F10) has Move Up and Move Down. On
  macOS and Windows.
- On macOS and Windows, View Page Source, in the command bar and the View menu, shows the active
  tab's markup in place of the page until you close it or leave the page. It reads the page as the
  tab holds it, so nothing is requested again, and shows nothing at Lockdown.
- On Android 13 and later, Tarn's launcher icon follows themed icons: with themed icons on, the
  home screen shows the Tarn mark, or the original logo when you picked it, in the system's colours.
- Bookmarks in the sidebar, on by default and folded until you open them: every bookmark and
  folder of the profile, folders opening in place and pages opening in a tab. View › Bookmarks in
  Sidebar, the command palette, the section's menu and Settings › Appearance hide them. A profile
  without bookmarks shows no section. On macOS, Windows and Linux.
- In the Library, Ctrl-click or Ctrl-Enter (Command on macOS) opens a page or tab and keeps the
  Library open, so you can open several bookmarks in a row. On macOS and Windows.
- Settings › Appearance › Reduce motion on iOS and Android, as on macOS, Windows and Linux: pop-ups,
  cards, tabs and the sidebar appear without animation even while the system setting is off.
- Small moments of feedback: the number of things Shield stopped on a site rolls up to its new
  count on every client, and the download progress eases forward instead of jumping, never running
  back. On macOS and Windows, bookmarking the shown tab briefly turns its star into a check mark, as
  Copy Link in the share menu already did. With Reduce Motion the count and progress jump and the
  check mark simply appears.
- Controls move with more care on every client. The selected segment, tab, Settings section and menu
  row glide to their new place, stretching toward it first, and a hover highlight follows the
  pointer from row to row; tabs on iPad and phones do not glide yet. A switch's knob widens while
  you hold it, buttons spring back when released, rows in a group or folder rise one after another
  as it opens, and menus fill in from the top. On every client, Sync Now and the Check for Updates
  buttons for official themes and for a theme from GitHub turn into a spinner while they work and
  then into a check mark; Check for Updates under Extensions and Check Now for Tarn's own updates on
  macOS and Windows do not yet. On macOS and Windows several notifications stack, the newest in
  front; pointing at them spreads the stack and holds them. With Reduce Motion everything appears in
  place.
- Haptics on iOS and Android: a tap under the finger for a switch, a closed tab, Reload, a long
  press, a copied link and an address Tarn does not open, on top of the Gestures layout's own.
  Settings › Appearance › Motion › Haptics turns them off; they also follow the system's setting.
  Nothing leaves the device.
- An extension's own pages (popup, options, background) can reach servers you allow them, such as
  a self-hosted Vaultwarden, also on your own network: the extension asks with
  `permissions.request`, or you add one under the extension in Settings › Extensions (Add Server
  in the command palette on desktop), where each can be removed again. The page can use a server
  as soon as you allow it, so a sign-in right after Allow goes through. Only servers the extension
  lists, one scheme, host and port each, or every server for an extension that lists all sites,
  which asks separately. Never in the private space, at Lockdown or for a site at Lockdown, and
  "Allow extensions on every site" never grants it. On macOS, Linux and iOS; on Android an
  extension page reaches a server on your network you allow it, but cannot read another
  server's responses, which Android's web view does not allow. Windows follows.
- On macOS and Windows the link preview and the small window for links from other apps move when
  you drag their title, and resize from their right edge, bottom edge and bottom-right corner.
- On macOS and Windows an extension's sign-in window moves when you drag its title.
- Settings › Appearance › Style › Glass on macOS 26 and later, where it is the default until you
  pick Solid: buttons, switches, menus, text fields, the address field, the active tab, pinned
  sites, group cards, tooltips, the find bar, the command bar and every pop-up use the system's
  Liquid Glass; pop-ups and the command bar float over the page as glass. The address field's glass
  is tinted with Tarn's own security colours, so a theme cannot make "Not Secure" hard to read.
  Frosted or Clear sets how much of what sits behind shows through. Glass becomes the style for
  every install that never picked one, existing ones included; if you had turned on the earlier
  Liquid Glass switch, you get Glass, and if you had turned it off, your style stays as it was.
- Settings › Appearance › Style › Glass on iOS 26 and later, where it is the default until you pick
  Solid, existing installs that never picked one included: toolbar buttons, pills, segmented
  controls, the selected tab, pinned sites and group cards use the system's Liquid Glass, with the
  same Frosted or Clear choice as on macOS. The address field's glass is tinted with Tarn's own
  security colours.
- Backdrops can hold creatures: animals that Tarn simulates as a flock and draws on the start
  page's cell grid, built from parts and animated by short maths formulas, so anyone can write new
  ones as a file. They can shy away from your pointer or come to a click. On every client.
- The start page's fog is now one backdrop among many. A backdrop is a small file of up to four
  layers (gradients, particles, waves, blobs, grids, the fog's glyphs or tiled sprites) that Tarn
  draws behind the start card and that can react to your pointer there; a theme can carry one.
  Settings › Appearance › Backdrop chooses the theme's, none or an installed one, and Next Backdrop
  in the command palette goes through them. Backdrops install from themes.tarnbrowser.com or a file
  like effects. Nothing changes until you pick one: a theme without a backdrop still draws today's
  fog. On every client.
- Settings › AI › Claude Code CLI and Codex CLI on macOS, Windows and Linux: the assistant and every AI command can
  answer through your own `claude` or `codex` program, signed in as you, instead of an API key.
  Tarn runs it with its tools off in an empty folder, so it can only answer, and Cancel stops it.
  Give the CLI all access, off by default and asked twice before it turns on, lets it use its own
  tools in your home folder without asking; the chat shows "All access" while it is on. Not in the
  Flatpak, whose sandbox cannot start programs outside it; iOS and Android cannot start other programs.
- On Android, Settings › Links from other apps has Open localhost links from other apps, on by
  default as on the desktop. The mini window choice shows only on Android tablets, where other apps
  hand Tarn links.
- Menu entries of extensions on Tarn's runtime (`contextMenus`) show in a page's context menu on
  every client: below Tarn's own entries, in a submenu named after the extension, only on sites the
  extension may use and never in a private space, a burner tab or at Lockdown. Choosing one tells
  the extension the page, the link, image or media under the pointer and the selected text, which
  is read only then and never from a password or card field. On iOS and Android the entries are in
  the long-press menu and the selection menu.
- On Linux, an extension's commands now also run on their suggested keys, unless Tarn already uses
  the key.
- Extensions on Tarn's runtime can ask for `webNavigation`, `notifications`, `sidePanel`,
  `cookies`, `downloads` and `identity` (`launchWebAuthFlow` only), each with its switch in
  Settings › Extensions and listed with its starting state in the install prompt. Notifications
  and the side panel start on; `webNavigation`, `cookies`, `downloads` and `identity` can see
  browsing data or reach the network and start off. Switched off, the extension keeps running and
  its calls fail as without the permission. Navigation events and cookies cover only sites the
  extension may use, never a private space, a burner tab or a Lockdown site, and an extension never
  downloads from a Lockdown site. On every client,
  navigation events work, also for an address that changes without a new page (a fragment or
  `history.pushState`), and notifications show as a toast naming the extension, whose Open
  button or going away unopened reaches the extension. A side panel the extension opens docks
  beside the sidebar of the window on macOS, Windows and Linux, with the extension's name and a
  close button (also Close Side Panel in the command bar; on macOS and Windows its edge drags it
  wider or narrower), and shows as a sheet on iOS and Android; it opens only from the extension's
  popup or right after you click its button, run its command or choose its menu entry. A sign-in
  window opens on every client, as a Tarn window on macOS, Windows and Linux and as a sheet on iOS
  and Android: it shows the page in the extension's profile with its address, and closes, without
  loading it, once the sign-in reaches the extension's own redirect address; Cancel, closing it,
  or turning the extension off, removing or updating it ends the sign-in. One opens at a time,
  never for a Lockdown site. Cookies work on macOS, Windows, Linux and iOS; Android's web view lists no cookies
  with their attributes, so there they are not available. Downloads work on every client, on macOS
  in WebKit and Chromium tabs, through the download manager and its checks.
- Protected video and music (DRM) on Android: a site that plays Widevine-protected streams now
  asks first ("wants to play protected content") instead of being refused, since the site may
  receive an identifier for the device. The answer is kept per site. A private space, a burner tab
  and a Lockdown site are never asked and get no identifier. On macOS (WebKit tabs) and iOS,
  FairPlay works as in Safari; Chromium tabs on macOS and Windows, and Linux, have no content
  decryption module.
- The site sheet on iOS and Android lists the site's remembered permissions (camera, microphone,
  location, protected content) with Allow, Ask and Deny, as the desktop site popover does.
- Each space can have its own theme: Edit Space › Theme picks one of your installed themes, or
  Default for the one chosen in Settings. Switching spaces switches the browser's look; website
  styles stay those of the theme chosen in Settings. On every client.
- A link opened from another app (Mail, a chat, Finder) shows in a mini window on macOS, Windows
  and Linux: a small floating Tarn window with the page, its site and title. Open in Tarn (⌘O, Ctrl+O
  on Windows and Linux, or the command bar's Open Mini Window in Tarn) moves the page with its history into a
  tab of the space it belongs to, routing rules included; Esc or ⌘W closes it. Settings › General ›
  Open links from other apps in switches between Mini Window, the default, and New Tab; several
  links at once still open as tabs. It is on by default because it reveals nothing new: the page
  loads in the same space, profile and Shield level, with the same checks, as the tab it would have
  opened in. On Linux, Open in Tarn keeps the live page and its back history. Android can be chosen as the browser for links from other apps now and opens each in a
  new tab, as a link, so Shield checks every step of it. On an Android tablet a single link opens in
  a mini window of its own, in a free-form window where the tablet has them and over Tarn
  otherwise, with Open in Tarn and close, and the same setting in Settings › General; Open in Tarn
  loads the page again in the tab, so its back history stays behind. Android phones open the link
  in a new tab.
- Share Space… saves a space's name, icon, colour, pinned folders and pinned tabs (addresses and
  titles only) as a `.tarnspace` file, and Import Space… adds such a file as a new space of the
  current profile after showing its name and what it holds. Importing a newer file of the same space
  offers Update Existing Space, which takes the file's name, icon and colour and adds and removes
  pinned tabs and folders to match its list, for a space shared by passing the file on or through a
  shared cloud folder. Tarn sends the file nowhere; private spaces cannot be shared. In the space
  menu, the command bar and the File menu on desktop, and the space sheet, spaces list and command
  bar on iOS and Android. On every client, opening a `.tarnspace` file (from Files, the file
  manager or another app) opens it in Tarn, which asks before importing it.
- Live folders: a sidebar folder's menu offers Make Live Folder…, which takes a feed address or a
  GitHub pull request or issue list. Whenever you open that page in a tab, the folder fills with
  its 25 newest items, each with an unread dot until you open it; Open Source to Refresh opens the
  page, Stop Updating keeps the items as ordinary pinned tabs. The three are also in the desktop
  command bar for the folder of the current tab. Tarn reads the page you opened and makes no request
  of its own. Not offered in a private space. On every client.
- Settings › Sync, off by default, on every client: one profile's spaces, folders,
  pinned tabs, tiles, bookmarks and Shield levels sync with your other devices through a folder
  you pick, such as one in iCloud Drive, Google Drive, Dropbox, OneDrive or Syncthing. Tarn makes no
  connection for it: each device writes one file there, encrypted with a key made from your
  passphrase, and the folder's own app carries it. A live folder syncs with its source address and
  fills on each device when you open that page there; its items stay on the device that read them.
  History, cookies, passwords and site data never sync. Start a new sync set or join one, Sync Now
  and Turn Off are in the pane, and on desktop in the command bar. On iOS and Android the folder is
  one you pick in Files or the system folder picker, and Tarn syncs every minute while it is open.
- Tarn extensions may use `chrome.scripting` to register content scripts, `chrome.contextMenus`
  and manifest `commands`. Registered scripts run only on sites you allowed the extension, from the
  next page load. Commands are in the command bar on every client and on their suggested keys on
  macOS, Windows and Linux, where Tarn's own shortcuts always win. Context menu items show in a
  page's menu on every client. Each has its own switch in Settings › Extensions and starts on.
- Tarn extensions may run a script or style sheet in a tab now (`chrome.scripting.executeScript`,
  `insertCSS` and `removeCSS`), only in the top frame of a tab on a site you allowed the extension,
  and only code that comes with the extension (a `func` without arguments), on every client.
  Extensions whose manifest has a page-world content script, `web_accessible_resources`, its own page policy, `storage.managed_schema`
  or the `fontSettings`, `offscreen` or `userScripts` permissions now install on Tarn's runtime;
  those parts are kept and give them nothing (an empty font list, no page-world script). On macOS
  such a package added from now on runs on Tarn's runtime in WebKit and Chromium tabs instead of as
  a WebKit extension. Dark Reader from the Chrome Web Store installs this way and darkens pages
  (checked in macOS WebKit tabs). uBlock Origin Lite does not fit Tarn's runtime: it enables more
  network rule files and rule kinds than the subset allows.
- Settings › Extensions shows a switch for each permission a Tarn extension uses that does
  something (storage, activeTab, alarms, network rules). Each starts on, as the install prompt now
  says; turned off, the extension runs as if it had never asked for it, as Chrome runs an extension
  without that permission. On every client.
- A Chrome Web Store link (chromewebstore.google.com or chrome.google.com/webstore) or a Chrome
  extension id in Settings › Extensions' GitHub field, or an extension id alone in the command bar
  outside a private space, opens the extension's store page in a tab. Tarn asks the store for
  nothing itself; a `.crx` file you download there installs as a file. On every client.
- A `.crx` extension file installs when its CRX3 signatures verify: every proof in its header signs
  the package, one of them by the key its Chrome extension id names. A file the Chrome Web Store
  signed shows "Unverified · Chrome Web Store" with its extension id; it still asks on every site,
  like any file. On every client.
- Search bar effects can be installed like themes. themes.tarnbrowser.com lists themes, effects and
  themes that carry an effect, and Install in Tarn opens the same confirmation as for themes. An
  effect sets one of the built-in animations with up to three colours, its strength and its speed.
  Settings › Appearance › Search Bar Effect chooses the theme's effect, none or an installed one, and
  adds effects from the store or a file; Next Search Bar Effect in the command palette goes through
  them. Glow, Flames, Aurora and Sparkle are official effects now, and if you use one it stays as it
  is, with no download. On every client.
- A pinned tab's row shows × while the tab is on its pinned page (it unloads the tab, as closing a
  pinned tab always has), and − once it has moved to another page; − takes it back to the pinned
  URL. This replaces the ↩ button on macOS and Windows
  and is new on Linux, iOS and Android. On iOS and Android the tab menu now also offers Return to
  Pinned URL and Set Pinned URL to Current Page, and the command bar Return to Pinned URL.
- Settings › Appearance › Group pull requests, off by default: a tab opened on a pull or merge
  request (GitHub, GitLab, Bitbucket, Gitea or Forgejo, on any host) joins a Pull Requests group,
  shown under the pinned tabs and above Tidy; moved out of it, it stays out. On every client.
- iOS and Android block ads, trackers, cookie banners and known malware and pop-up ad sites with
  the same signed filter lists as the desktop clients. Tarn downloads them from GitHub once a day
  while it is open, checks their signature and age on the device, and keeps the last good lists if
  an update fails. Pages wait for the installed lists when the app starts. Settings › Protection shows
  the date of the installed lists and the last update error, and Download filter-list updates (on by
  default) turns the download off. A site on the malware list is stopped with a notice that says why,
  and a download from one waits until you keep it; a redirect to a pop-up ad site offers to open it
  anyway, and a page's window onto one is refused.
- `tarn` commands for AI agents with a shell, on macOS, Windows and Linux: `tarn open`, `go`,
  `search`, `login`, `snap`, `read`, `find`, `links`, `shot`, `click`, `type`, `select`, `key`,
  `scroll`, `wait`, `upload`, `ask`, `do` for several at once, and `stop` (`tarn help` lists them).
  Every action prints only what then changed on the page, an element can be named by its text
  (`tarn click "Sign in"`), and long text comes in pages. The commands continue the session you
  approved, so Tarn asks once per agent, still asks before each new site, and the session ends
  when you press Stop, after 15 minutes without use or with `tarn stop`. Settings › AI lists them
  under Connect an agent. Agent control stays off until you turn it on.
- Agents see an element under the same number in later snapshots of a page, and MCP's `snapshot`
  can answer only what changed since the last one it remembered (`changes`, `remember`);
  `end_session` ends a session.
- Setup asks What may Tarn do? after the Shield step, in Quick start too: one page of the switches
  that decide what leaves the device (update checks, filter-list updates, Safe Browsing), what can
  reach in (extensions on every site, localhost links from other apps, passkeys) and what is kept
  or shown (the Shield card's site list, assistant chats in the sidebar, address-field
  suggestions, tab page previews). Each starts as before and stays a switch in Settings; every
  client shows the ones it has.
- Settings › Protection › Remember which sites Shield protected: off, the Shield card keeps its totals
  but no longer lists sites, the Shield button no longer counts per site, and the list is deleted,
  in the private space too. On every client.
- On iOS and Android, Settings › Protection › Malware now also switches off the web view's Safe
  Browsing check, which sends shortened hashes of the addresses you visit to Apple or Google.
- Gestures, a new layout for iOS and Android (Settings › Appearance › Layout, on phones and
  tablets; Touch stays the default): the page gets the whole screen over a calm gradient in the
  theme's colours, with a slim bar of the stacked tabs, a wide New Tab pill and the menu. Swipe the
  bar sideways to change tabs, up for the tabs as a deck of cards, down to tuck it away. In the
  deck, swipe through the cards, tap one to open it, or drag it up and out of the screen to close
  it; Back to Page or a swipe down on the bar leaves the deck. Haptics accompany each step, and
  Reduce Motion turns the motion into fades. Tab previews in the deck are kept in memory only and
  dropped when a tab closes or the space changes.
- Importing from Arc brings its sidebar too: each space of the chosen Arc profile that has pinned
  tabs arrives with them and their folders, nested as in Arc, and Arc's Favorites join the bookmarks
  under Imported from Arc › Favorites. A space or folder of the same name is reused, so importing
  again adds nothing twice. On macOS and Windows.
- Buttons, icon buttons, segments and list rows shrink a little while held down, on every client;
  Reduce Motion keeps them still and shows the press in their fill.
- The macOS app's binaries build to the same bytes from the same commit with the same Xcode and
  Rust, so a release's can be rebuilt and compared with the published ones (`docs/release.md`, "Reproducible builds").
- Every release and nightly carries `Tarn-<tag>.intoto.jsonl`, SLSA build provenance for the
  files its `SHA256SUMS` lists, so they can be checked with `gh attestation verify --bundle`
  (`SECURITY.md`).

### Removed

- The Ask Google about AI Mode switch. Tarn never used the answer, so Chromium's check whether
  Google Search's AI Mode is available to you, which sent your language and country, is now always
  blocked. On macOS and Windows.

### Fixed

- On Android, "Shield blocked this address." no longer pops up again and again on pages that
  loaded fine: an ad or tracker Shield blocks inside a page is blocked quietly, and the notice shows
  only when the address you open is blocked.
- A style you pick yourself, in Settings › Appearance while first-run setup is open or in setup's
  own style step, stays when you then pick a browser to come from or start fresh, on every client.
  Before, the browser's layout put Solid back.
- Editing a profile that has no colour, such as Personal, no longer selects blue and saves it
  when you only rename the profile: the editor offers No Color and starts on it. On macOS,
  Windows and Linux; iOS and Android do not edit a profile's colour.
- A new tab whose first page was still loading when Tarn quit reopens at that address instead of
  as an empty tab, on every client.
- When a switch such as New tab opens the start page cannot be saved, every client now says so
  ("Tarn could not save this setting.") and keeps showing the value that is stored, instead of
  silently losing the change on restart.
- On Linux, a page you open from the start page, whether from the address field, Paste and Go,
  History, Bookmarks or another panel, or a tab you switch to from it, is no longer covered by
  first-run setup you left unfinished. Setup still shows on the start page.
- On Linux the compact address field shows the Shield, the address and the page title on one line
  again, instead of stacked under the toolbar.
- On macOS and Windows, a window with no tab open takes your typing in its start card when you come
  back to it, as it does when Tarn starts in front.
- On iOS and Android the address field opens the full keyboard with a space bar, so you can type a
  search as well as an address. It used to open the URL keyboard, which on iOS has no space bar.
- On macOS, menus opened from the sidebar that slides in, such as the profile and space menus,
  open right at their button instead of 52 points above it, and with Liquid Glass on a Settings
  card taller than the window keeps its background.
- In Settings on macOS and Windows, what a row opens below it lines up with that row, the Shield
  level picker spans its card, an extension's name no longer breaks one letter per line, and
  pressing a row that opens in place fills the whole row.
- Sync picks up changes from your other devices within seconds on macOS, Windows and Linux, as
  soon as their file in the sync folder changes, instead of up to a minute later; one made while
  sync is being turned on can still take a minute. On iOS and Android it sends your own changes
  within seconds too, and also syncs each time Tarn comes back to the foreground. On macOS,
  Settings › Sync now finds Google Drive's My Drive under the name your system's language gives
  it, when it is the only folder Google Drive shows there; on Windows it also offers iCloud Drive.
- A theme or a picked accent can no longer make the selected, hovered or pressed tab, space or
  settings row hard to read: Tarn also checks its title and the space name there, over the
  sidebar, the window's backdrop and a settings row on its panel, and lightens or darkens them
  until the title reaches 4.5:1 and the space name 3:1, on every client. A picked accent now
  recolours a selection taken from the theme's accent on Linux, iOS and Android too.
- Secondary text, placeholders and the shortcuts and details in menus and pop-ups stay readable on
  a selected, hovered or pressed row and in pop-ups too: Tarn now checks them there at 4.5:1, as it
  does text. The Tarn, Lake and Lake Light themes draw secondary text and placeholders slightly
  brighter (darker in Lake Light) to reach it. On Linux, iOS and Android every text field's
  placeholder now uses the theme's placeholder colour instead of half-transparent text or the
  system grey.
- High Contrast keeps its white outlines around groups, cards, buttons and the start page's search
  card with the Glass style on, on every client.
- In Settings, an open section under More, such as Themes, shows its content right below its
  heading instead of after every other section, on every client.
- On Android, the status bar shows dark icons on light screens and light icons on dark ones, also after the system switches between them.
- On Android, switching between light and dark no longer reloads the open page; the page switches its colours in place.
- On Android, the private space uses the layout, logo and theme you picked, instead of the defaults.
- On iOS and Android, menu tiles grow with large text and wrap their label instead of cutting it off.
- On iOS, Android and Linux, VoiceOver and TalkBack reach each button of a confirmation sheet on
  its own, instead of reading the whole sheet as one button.
- On iOS and Android, the welcome tour no longer promises to bring over bookmarks and history from
  other browsers, which the system keeps out of reach; it says Tarn sets itself up like the one you
  pick.
- On iOS and Android, the page stays in view behind a site's dialog or permission prompt and, on
  an iPad or Android tablet, behind the menu card, instead of going blank.
- On every client, a page waiting for your answer to its own dialog, such as a confirm, no longer
  shows "This page is not responding".
- With Gestures, a tab you leave through New Tab shows a picture of its page in the tab deck, as
  one you swipe away from does.
- On iOS and Android, a finished download of a file that can run code shows the same warning as
  on the desktop clients, with the warning icon, and it stays until you dismiss it; a long notice
  wraps inside its pill instead of running off the screen.
- On iPhone and Android phones the menu's chips wrap onto a second line instead of scrolling
  sideways, so Close Private Space always shows in a private space, and their shadows are no
  longer cut off.
- In light mode, cards drawn before the theme loaded, such as the address field's suggestions on
  iOS, Android and Linux, are light again instead of a dark card with dark text, and with Gestures
  on an iPad or Android tablet the suggestions sit above the address field instead of at the top
  of the screen.
- On iOS and Android, the Gestures start page draws your backdrop, as the Touch layout does. A tap
  on the mark opens the address field, and so does a tap on open space, unless the backdrop reacts to
  taps and Reduce Motion is off: then koi and other creatures there are fed or startled instead. The bar's New Tab pill opens
  the address field too, over an empty tab when Settings › New tab opens is set to Empty tab.
- On macOS and Windows, clicking a pinned tile on the start page no longer feeds or startles the
  backdrop under it.
- On iOS, Android and Linux touchscreens, a backdrop feeds or startles only on a quick one-finger
  tap: a drag or scroll, a long press or a two-finger touch over the start page no longer drops food
  or scatters it, and things that follow or avoid your finger still track it.
- On Linux, iOS and Android, an installed backdrop or a theme's own backdrop is drawn in full, as on
  macOS and Windows, instead of at half strength; today's fog stays at half everywhere.
- In light themes a switch that is off shows a grey track, on every client; it looked switched on.
  On a solid background the track keeps 3:1 contrast with the window, the card and its row,
  hovered, pressed or focused; where a custom theme's colours allow no such track, it takes the
  lighter or darker shade closest to 3:1 that still sets off the knob. Over Liquid Glass the
  contrast depends on what shows through the glass. The Shield card's "Since" date is your local
  date, not the date in UTC.
- While Settings is in front, New Tab, Open Location, Open File, the private space, a burner tab and
  Reopen Closed Tab work from their shortcuts on macOS and Windows, and from the menu bar on macOS,
  in the browser window you used last. On both, first-run setup keeps Tab inside it, and arrow keys
  pick a look, the tab placement and the Shield level. On macOS, Windows and Linux, Left in the
  tour goes back a step only when no control other than a look card has the keyboard, and among
  the looks only from the first; on Linux, Left and Right also pick a look, as on the other desktop
  clients. On macOS, the shortcuts overlay scrolls inside its panel, and with Liquid Glass the Lockdown confirmation in Settings, the start page's
  search card and two stacked notifications no longer show what lies behind them through their
  glass. A tab set to Chromium says once when Chromium cannot start and tabs open in WebKit.
- Linux: on a slow renderer the first launch reaches the tour instead of freezing on the glide.
  iOS and Android share the change: the glide, the moving backdrops and a toast's countdown ring
  wait for each frame before drawing the next.

- The command bar on a blank new tab no longer offers Copy Link, Bookmark Tab, Pin Tab or Show
  Reader, which have no page to act on.

- The Shield card shows its whole mark, above its counters, the same on every client; it was cut
  off at the bottom on iOS, Android, Linux and in the saved image.

- The warning after downloading a file that can run code now says to open it only if you trust the
  site it came from, not just "the site".

- Downloads show a small file's size in bytes or KB instead of "0 MB", the same way on every client,
  and the Linux downloads list shows a row's whole details instead of cutting them off.

- Linux: the Site icons and AI requests rows in Settings › Protection › Connections Tarn makes show
  their whole text instead of cutting it off.

- Linux: in a window narrower than 640 px the sidebar folds away so the page keeps its room, and
  comes back when the window widens again. The sidebar button still opens it.

- Linux: Settings fits a narrow window. Its tabs wrap onto more rows, the search field and the close
  button stay in view, and the Shield card shrinks to fit.

- On Linux, the Keyboard Shortcuts sheet (Ctrl+/) lists every shortcut again; it showed only its
  heading.

- On Linux, Tab moves through the first-run tour's tiles and buttons with a focus ring, and Space
  picks the focused one; before, the keys went to the blank page behind the tour.

- In the first-run tour, picking a browser that Tarn found no profile of, or cannot import from, now
  says that Continue takes only its layout and imports nothing, instead of moving on without a word.
  Where a profile was found, Continue still asks before anything is read.

- A site at Strict or Lockdown that you open over plain HTTP, by typing it, from another app or
  with Try HTTPS, no longer ends on a blank page or an engine error when it does not answer over
  HTTPS. Tarn shows a page that names the site, says its Shield level opens it only over HTTPS,
  and offers Go Back and Try HTTPS. It never opens the insecure address; the site's level still
  changes only in its site settings. Back and Forward onto such an address on macOS, Windows and
  iOS, and a link peek, still show the engine's error.
- On macOS 26 with Liquid Glass, cards over the page stay readable over a bright page: toasts, the
  command bar opened in the address field, the tab hover card, tooltips, and the downloads, share,
  QR code and site pop-ups. The glass turns light there, and their text and icons now turn dark with
  it, and back to light over a dark page, as the system's own controls do, in Frosted and Clear and
  at every clearness. Their warning and status colours, such as the site pop-up's "Not secure", stay
  readable on that glass too. Over a mid-grey page, where those colours would look alike on the
  glass, the card is drawn opaque instead.
- On Linux, a finished download of a file that can run code shows a warning until you dismiss it,
  Settings › Protection › Connections Tarn makes lists every connection with its switch, as on the
  other desktop clients, Ctrl+Shift+A opens the Library and Ctrl+M minimises the window.
- First-run setup offers only browsers that exist for your system: Safari only on macOS and iOS,
  Dia only on macOS, Zen only on computers and Arc everywhere but Linux. On Windows and Linux its
  window previews no longer draw macOS's window buttons.
- On Windows, Ctrl+H shows history and Ctrl+J shows downloads, as in other Windows browsers, also
  while a page has the keyboard, where Ctrl+Y stays the page's Redo; F5 reloads also when the
  sidebar or the address field has the keyboard. Tarn's own keys still work; a custom shortcut
  you had set to Ctrl+H or Ctrl+J goes back to its default.
- On Windows, Chrome's own download bubble no longer opens over the
  page when a download starts; Tarn's download notice and list show it, as in WebKit tabs.
- On macOS, Windows and Linux, a narrow address field no longer cuts "Not Secure — " down to
  "Secure — " for a plain HTTP page: the warning shortens before the host and is never cut from its start.
- Find in page in Chromium tabs selects the first match as you type and shows "1 of 3", as in
  WebKit tabs, instead of only highlighting the matches until you press Enter.
- On Windows, Settings › Extensions no longer speaks of Safari extensions and the Mac App Store
  when none are installed, and says which extensions "Allow extensions on every site" covers there.
- On Windows, Linux, iOS and Android, a page that closes its own window, such as a sign-in pop-up
  once you are signed in, closes its tab instead of leaving it open on a blank page; on Windows a
  link peek, an extension's sign-in window or an extension's pop-up that closes itself closes too.
- On macOS, Windows, Linux and the iPad and Android tablet layouts, switching to a space with no
  tabs, such as a new private space, puts the cursor in its start page's field, so you can type an
  address straight away.
- On Windows, the keyboard shortcuts sheet and tooltips name Page Up, Page Down, the arrow keys,
  Enter, Backspace and Delete in words instead of Mac symbols, and a long list of keys wraps
  inside its column instead of running over the next one.
- On Windows, Alt+Left and Alt+Right go back and forward wherever the keyboard is, not only while
  the page has it, and step one page at a time.
- On Windows, an extension's popup opened from a button in the sidebar opens beside it, whole,
  instead of over the sidebar with its right part hidden behind the page.
- On macOS and Windows, searching the Library also narrows its History, Bookmarks, Downloads,
  Snapshots and Memory rows to those that match, so typing "mem" and Return opens Memory.
- On macOS and Windows, a new profile's first space takes the profile's name instead of "Home", so
  the space switcher no longer lists several spaces called "Home".
- On macOS and Windows, the Reader, Mute and engine buttons in the address field stay where they
  are when the pointer reaches the field; Share and Bookmark appear to their left, so a click
  aimed at Reader no longer lands on Bookmark.
- Reopen Closed Tab puts a tab back where it was in the sidebar instead of
  at the end of the list.
- On Windows, an extension's popup closes when you click Tarn's sidebar or toolbar, and takes the
  size of what it shows instead of a fixed 360 by 480 points. Clicking the extension's button while
  its popup is open closes it instead of opening it again.
- On Windows, the menu you open by right-clicking a page follows Tarn's light or dark theme instead of
  Windows' own setting.
- On Windows, DevTools opens over the right part of Tarn's window instead of in a small window at
  the screen's top left corner.
- An IP address too long for the address field or a split view's header
  loses its end instead of its start.
- Deleting a note, snippet or AI command in Settings asks first, as on
  Linux, iOS and Android, instead of removing it at the first click.
- On macOS and Windows, a page in a link peek that shows an alert, a confirmation or a question moves into
  a tab and asks there, instead of the dialog being dropped or answered Cancel.
- On Windows, a pop-up's page without a background of its own shows on white instead of dark grey
  with unreadable black text.
- Chromium tabs no longer remember what you type into forms to suggest it again, and keep no
  addresses or cards for autofill, as WebKit tabs keep none.
- In Chromium tabs, Print opens the system's print dialog instead of a print preview that never
  finished loading.
- On Windows, an extension's popup opens below its button instead of over it, and closes when you
  click the page, as on macOS, instead of staying open half hidden behind the page.
- On Windows, F12 and Chromium's other DevTools keys open DevTools only while Settings ›
  Developer has developer tools on, and never on a site at Lockdown, as Inspect already did.
- In Chromium tabs, Find on Page scrolls to a match outside the visible part of the page instead
  of only counting it. A site at Lockdown, where no script of Tarn's runs, still only counts it.
- In Settings, Tab and Shift+Tab move between text fields too, so a new snippet's name, a note's
  title and body or the two sync passphrases can be filled in from the keyboard.
- Settings › Sync keeps Join and Start New inside the card, with their description wrapping
  beside them, instead of pushing Start New off its edge.
- In Chromium tabs, a page on your own computer or network whose page process ended, such as
  after a crash, loads again instead of being stopped as a local network address.
- In Chromium tabs, Go Back on the certificate warning returns to the page you came from, or
  closes a tab that has none, instead of leaving Chromium's own warning page in the tab.
- On iOS and Android with a hardware keyboard, the address field you type into stays clear of the
  system's home indicator instead of sitting under it.
- Opening a note or snippet in Settings puts the cursor in its first field, so on iOS and Android the
  editor scrolls into view above the keyboard; a snippet's name and a GitHub repository field no longer
  capitalise or autocorrect what you type. The Sync card lines up its title with its fields on Linux,
  iOS and Android. On iOS and Android, Site CSS is a multi-line field and the Shield sheet's
  hidden-elements line matches the notes around it.
- On iPhone and Android phones, the toolbar's buttons step aside while you type an address, so the
  field sits on the keyboard and more suggestions show. Setup on a phone no longer offers Tighter rows,
  which only changes the sidebar and tab strip of larger screens.
- On iOS and Android, the first-launch intro plays over the whole setup card instead of behind its
  questions (and, on iPad and tablets, its preview).
- The downloads button in the sidebar is the same round button as the profile button again, so its
  hover and open fill match its outline.
- With Liquid Glass on, the toolbar's sidebar button and extension buttons have a hover and pressed
  fill in the same shape as their glass.
- On iOS and Android, settings headings line up with what they head and Extensions has a heading
  like the others, and the banners above the page keep their buttons clear of the edge.
- On iOS and Android, rows that put buttons beside a description (More effects, the official
  extensions and themes, a package file) no longer squeeze the text into one letter per line, Snippets
  and Notes show their name once, the Reading List says when it is empty, and a new tab in the tab
  list shows Tarn's mark instead of an empty square. With large text, the Zoom row, the Share sheet
  and the Shield card stay readable.
- On iOS and Android, "Not Secure" has the warning colour in the gesture layout's folded handle and in
  an extension's sign-in sheet, as in the address bar.
- Setup names the new-tab choices the same way in its preview and summary as where you pick them, and
  its colour step no longer mentions a sidebar on phones. On iOS and Android, Share and the menu use
  the same names for Find in Page and Save to Reading List.
- With tabs on top, a new tab opens at the end of the strip, after the tabs you have, as in other
  browsers, and a strip too full to show every tab scrolls to the tab you switch to. With tabs at
  the side, and on a phone, a new tab still opens at the top of the list.
- On macOS, Windows and Linux, the new-tab box (⌘T, or Ctrl+T) stays open when you click elsewhere,
  instead of closing and leaving you on the tab you were on. Esc, closing the tab or choosing a tab
  closes it.
- On iPad and iPhone, Tarn identifies itself as Safari, as it does on macOS. Google and other
  sites that saw an unknown browser served their outdated pages, most visibly Google Search on iPad.
- On macOS and Windows the address field in the sidebar ends level with the tiles and buttons
  around it, instead of leaving room for extension buttons when there are none.
- On macOS, signing in to an app's Safari extension through its website works: Proton Pass no
  longer stops with "An error occurred while communicating with the extension". Tarn names an app
  extension as Safari does, so the sites it lists can reach it; what it stored moves along.
- Chromium tabs on macOS and Windows no longer open a separate Chrome window with Chrome's toolbar
  by themselves, for example after an extension install: a window Chromium opens on its own is
  closed at once.
- On macOS and Windows, renaming a folder, group, space or tab in the sidebar shows the whole name
  from its start in a field that takes the row's width; clicking, double-clicking or dragging inside
  the field edits the name instead of folding the folder, starting the rename again or moving it.
- On macOS and Windows, the find bar keeps the keyboard when you switch tabs or close the command
  bar or a prompt, so Esc closes it and Return finds the next match; on a new page in the same tab
  it searches again. On macOS, Windows and Linux, switching tabs with the find bar open searches the
  new tab for the same text and clears the marks on the one you left.
- On macOS with Chromium, pressing a modifier key while holding ⌘ or ⌃ in a page, such as
  ⌃ with Fn, Caps Lock or the right ⌘, no longer quits Tarn.
- On Windows, trusting a certificate from its error page now asks you to confirm with Windows Hello
  (face, fingerprint or PIN), or with your Windows password where Windows Hello is not available,
  such as on Windows 10, as Touch ID or your password does on macOS; before, the page's own
  confirmation was all it took. Where Windows asks for the password, an account without one
  cannot confirm.
- On macOS, an arrow, Home, End, Page Up, Page Down or Forward Delete key press in a WebKit tab
  reaches the page once. On pages that leave the key to the browser, such as a YouTube video, it
  used to repeat without end and skip through the whole video.
- Chromium tabs on macOS download files instead of refusing with "Downloads in Chromium tabs are
  not supported yet". Files land in Downloads under a cleaned name, quarantined so Gatekeeper
  checks them, and can be paused, resumed and cancelled from the Downloads list; a file from a
  host on the malware list waits for Keep Anyway, as in WebKit tabs.
- Chromium tabs on macOS and Windows no longer save a download that a frame inside the page,
  such as an ad, requests itself, as WebKit tabs already refused. Because Chromium does not say
  which frame started a download, a file a frame inside the page loaded stays blocked in that tab
  until it closes, with a notice. Two cases still get through in Chromium tabs, where WebKit
  refuses them: a `data:` download, and a frame that sends the whole page to a download.
- Imported bookmark and folder titles lose hidden text-direction and control characters, as
  imported pinned tabs and page titles already did.
- First-run setup no longer reads "From Starting fresh to Tarn" when you pick Starting fresh:
  the card welcomes you to Tarn instead of showing Tarn moving into itself.
- Reader opens articles on iOS 27 again, where folded sections of mobile Wikipedia and similar
  sites left it with "no article to read"; on every client, text folded under a section heading
  now counts towards the article.
- On iOS and Android: the status bar follows a light theme, Match system appearance follows the
  system again, closing a private space returns to the space you came from, and Return in New Space's name field only hides the keyboard. Compact
  density and Shortcut tips show only where they apply, in the Mac layout.
- On iOS, Find no longer leaves its last match selected on the page, at every Shield level; while
  Find is open the page dims around the matches, as in Safari.
- On iOS, Android and Linux: captions and headings in Settings line up and are no longer cut off,
  the theme grid fills its row, and option rows with many choices scroll instead of wrapping.
- Switches stand out in themes with a grey accent on every client.
- On iPhone and Android phones: Reload and Stop are back in the bottom bar; sheets close with a
  swipe down on their handle; the keyboard no longer covers a sheet's fields; the Tabs list shows
  one readable column with each tab's site and host; a private space or burner tab says so in the
  address bar and on the start page; Settings search keeps its results after a change; Extensions
  and QR Code have a way back to where they were opened; Menu rows all have a fitting icon and one
  height; the address bar's text is centred; and Android's Downloads describes
  where files are kept.

### Security

- Chromium 158.0.8127.108 (CEF 158.0.7) with its security fixes, in Chromium tabs on macOS and on
  Windows.

## [0.1.9] - 2026-11-30

### Added

- First-run setup: a new install opens a setup card in the page area, and the window around it
  changes as you pick. It starts with a choice of Quick start (where you come from, search,
  Shield and apps, with layout and keys taken from that browser) or Every detail. It asks where
  you are coming from (Arc, Dia, Chrome, Safari, Firefox, Zen, Brave or Edge, or starting fresh)
  and sets itself up that way, and offers that browser's import where Tarn found it. Every
  detail then asks where tabs go, where the address field sits, what a new tab shows, what ⌃Tab
  does, whether unused tabs move to Archived Tabs, a few small habits, a colour (swatches, or
  one or two colours with shade, intensity and direction, saved as the theme Your Colours),
  Glass or Classic, how much frame the page has, the search engine, the Shield level and which
  apps to pin. Pinned apps stay asleep until opened; setup sends nothing. Browser, search engine
  and app tiles show the app installed on this device, the site icon Tarn already has, or the
  brand's logo (from Simple Icons; the marks belong to their owners). Lockdown asks before it applies. The last step sums up
  what was set. Back, Skip (which leaves a step as it was) and Close Setup on every step; Set Up
  Tarn Again in Settings and the command bar. On macOS, Windows, Linux, iOS and Android; phones
  leave out tabs and frame, touch clients ⌃Tab, the address field, archiving and import.
- The first launch opens with a short intro. On macOS and Windows the view falls into the Tarn
  mark: the mountains part, it dives through the lake and sinks into dark water. On Linux, iOS
  and Android, the mark rises over a night lake and the name is spelled out. A key, a click or a
  tap skips it, and Reduce Motion leaves it out.
- On macOS and Windows, apps pinned in setup show their icon before their first visit, drawn on
  the device.
- Settings › Appearance › Frame: Framed, Thin or Edge to edge, and its thickness. On iPad the
  page now sits in the same 8 pt frame as on the desktop clients by default. Settings ›
  Shortcuts › ⌃Tab: step through tabs as in Chrome, or the recent-tabs switcher.
- Unmodified Chrome Manifest V3 extensions within the subset Tarn supports now install from a
  .zip or .crx file or GitHub (and from a folder on Windows) on Windows, Linux, iPhone, iPad and
  Android, with per-site approval and no store, account or update service; on macOS they run in
  WebKit and Chromium tabs alike, except one added with an earlier version of Tarn, which keeps
  running in WebKit tabs only until you remove it and add it again (its data does not move); one
  that needs more than the subset stays in WebKit tabs.
  Elsewhere, extensions that need `scripting`, `contextMenus`, `commands`, `notifications`, `webNavigation`, `cookies`, `webRequest`, `history`, `bookmarks`,
  `downloads`, `web_accessible_resources`, a page-world content script, a custom content security
  policy or a side panel are refused when you add them, with the offending key named.
- On macOS an unmodified Chrome Manifest V3 extension that needs more than that subset runs in
  WebKit tabs with the common `chrome.*` APIs (messages, storage, tabs, ports, alarms,
  `declarativeNetRequest`, popups, `runtime.onInstalled`), still asking per site; an update keeps an extension on the
  engine it was installed on, so its data stays. Settings › Extensions has an Options button for
  each (also in the command bar, with Install Extension…), and Choose File… takes an extension
  folder (on Windows, Choose Folder…) as well as a .zip or .crx file; a folder holding a link or a
  hard-linked file is refused. In a Chromium tab the toolbar
  says such an extension runs in WebKit tabs.
- The command bar on iPad and Android tablets lists Install Extension… and Extension Options, as
  on Linux.
- A space can take a colour of its own: the space card's Custom swatch takes a hex value such as `#3a7bd5` on macOS and Windows; every client shows it.
- The toolbar can sit in the sidebar, and does by default: Back, Forward, Reload and the address
  field move above the tabs, and the page gets the window's full height. Under the tiles, Chats
  lists the profile's four latest assistant chats with their time (shown only while the profile's
  AI is on, never in a private space); the pen starts a new one, and Settings › Appearance ›
  Design › Chats, View › Chats in Sidebar, the command bar or right-clicking Chats hides them. A
  rule with Tidy sorts loose tabs into groups (right-click for the other ways to organise). Loose
  tabs come before the groups, which show as cards; a closed group takes its colour and shows its
  first sites and how many tabs it holds. Pinned folders show as the same cards, closed ones with
  their sites and count, an empty one with a place to drop tabs; as cards, pinned tabs leave out
  the pin. A tab of the space you are in that retitled itself while you looked elsewhere, such as
  an inbox count, shows a dot until you open it; this is kept in memory only. The tab whose media
  the mini-player follows shows a speaker, a muted tab a crossed-out one, and sleeping tabs keep
  their colour. At the bottom, a card says when an agent controls the window or needs you, and on
  Windows when an update waits for Restart; downloads, the space switcher (which lists your
  spaces) and your profile's menu (Settings, Library, profiles) sit along the bottom edge, and
  their menus open upwards. With tabs on top or the sidebar hidden the toolbar comes back as
  Compact. Settings › Appearance › Design › Design, View › Toolbar in Sidebar or the command bar switch
  back to Classic or Compact. On macOS, Windows and Linux (Linux has no View menu). The Mac layout
  on iPad and Android tablets gets the same sidebar (Chats, Tidy, cards, the dot, the speaker,
  sleeping tabs in colour, and downloads, the space switcher and the profile menu along the bottom
  edge), while Back, Forward, Reload and the address field stay in the toolbar above the page; the
  command bar's Chats in Sidebar hides Chats there too.
- On iPhone, iPad and Android, Settings › Tabs chooses how many tabs stay awake and how long a
  temporary tab off screen waits before it sleeps, and Settings › Search can turn suggestions off,
  as on the desktop. Phones and tablets now sleep background tabs after 30 minutes by default;
  they did not sleep them on a timer before.
- Tarn extensions gain `storage.sync` (kept on this device, never uploaded), `storage.session`
  and `storage.managed`, `runtime.onInstalled`, `runtime.onStartup` and `runtime.getPlatformInfo`,
  long-lived connections through `runtime.connect`, `runtime.onConnect` and `tabs.connect`, tab
  reading with `tabs.get`, `tabs.getCurrent` and the `tabs.onCreated`, `onUpdated`, `onActivated`
  and `onRemoved` events, tab changes with `tabs.update`, `tabs.remove` and `tabs.reload` (only on
  tabs the extension may see), `alarms` (at most 64, none sooner than 30 seconds, kept while Tarn
  runs, until the extension is updated or turned off; the new `alarms` permission is listed when installing), an options page
  (`options_ui` or `options_page`, an Options button in Settings › Extensions and
  `runtime.openOptionsPage`) and `action.setPopup`, `action.setIcon` (checked, not drawn),
  `action.getTitle`, `action.getBadgeText`, `action.getBadgeBackgroundColor`, `action.getPopup`,
  `action.setBadgeTextColor`, `action.enable`, `action.disable` and `action.isEnabled` (reported,
  the button stays clickable), `storage.local.onChanged` and the other areas' `onChanged`,
  `i18n.getAcceptLanguages` and `runtime.setUninstallURL` (accepted; Tarn never opens that
  address), on macOS, Windows,
  Linux, iOS and Android.
- Nightly builds for iPhone, iPad and Android go to TestFlight external testing (the `Nightly`
  group) and to Google Play's open testing track after each night's build.
- Each stable release goes to the App Store and Google Play by itself: it is submitted for Apple's
  and Google's review and reaches everyone once they approve it.

### Changed

- On macOS pages that change many images run faster: the filter lists' element hiding is checked
  when a page or frame loads instead of on every image and script request, and hides the same
  elements. Speedometer rose from 34 to 39.
- On macOS a new tab, such as a link from another app, shows its page about 50 ms sooner: WebKit
  keeps one page process started ahead, as Safari does, for about 5 to 10 MB.
- On macOS Tarn opens its window and restores your tabs about 50 ms sooner: it looks for Safari
  web extensions in the Applications folder in the background instead of before opening the window.
- On macOS the first page after starting Tarn appears sooner: the built-in protections (local-network block, HTTPS upgrade) are prepared as Tarn starts and reused from the last run while they are unchanged, instead of being compiled again for every profile.
- On macOS, Tarn gives memory it no longer needs back to the system at once: just after it starts
  with one page open in WebKit it uses about 190 MB instead of about 770 MB.
- With Chromium on macOS and Windows, Chromium no longer checks the time with Google or asks Google
  whether Search's AI Mode is available to you, which sent your language and country, each time it
  starts. Settings › General turns either back on.
- With Chromium on macOS, Chromium no longer samples its own processes for diagnostics, so in the
  first half minute after a page opens it wakes the Mac about a sixth as often.
- Tarn wakes the Mac far less while it waits and switches tabs faster: on macOS its window stops
  redrawing while nothing changes, and on macOS and Windows the page on screen is no longer pinged
  for hangs while you have not typed, clicked, dragged or scrolled for 30 seconds: one tab at rest
  wakes the Mac about once a second instead of about 135 times. On macOS and Windows a single key
  press no longer keeps the window redrawing for a second, so on macOS a tab switch shows the page
  sooner and costs about a quarter of the graphics power. With Chromium on macOS, a page on screen
  wakes the Mac about a third as often once you have not used it for two seconds.
- Motion in more places, on every client; Reduce Motion keeps all of it instant, and what
  belongs to a private tab still goes at once.
  - Sidebar tabs on Linux and tablets: a new tab sweeps in and lands with a small spring, a
    closed one sweeps off (the tab itself closes at once), the selected tab's highlight swells
    in while the last one fades, new tiles rise in, and a tab's icon springs only when loading
    starts or ends. In the tabs-on-top strip a new tab rises in, a closed one leaves the same
    way and the selected tab's fill eases. On phones the tab cards rise in one after another.
  - The sidebar on Linux and tablets slides without laying the page out on every frame, and a
    toggle midway turns back from where it stands; a new Split View pane grows from its outer
    edge with its page held back until it is nearly full size.
  - Address suggestions and command rows on Linux, iOS and Android rise in one after another
    when the list opens, not while you type.
  - Pop-ups leave as softly as they arrive: the link address at the foot of the page, a tab's
    hover card and a link peek (together with its page) on macOS, Windows and Linux; sheets,
    pop-ups, notices and the Settings window on iOS and Android. The sidebar mini player closes
    up when media ends, and on Linux the floating sidebar and notices fade in.
  - On macOS and Windows, text and controls that changed colour or opacity under the pointer
    now blend, as do the choice tiles in setup; menus on Windows fade in.
- On Windows, the page's native frame is set only when it changes, so a turning spinner or a
  fade no longer lays the page out again.
- The sidebar toggle, Back, Forward and Reload stay at the top of the sidebar whichever Design is
  picked: Classic and Compact move only the address field into the bar above the page. With tabs
  on top, or the sidebar hidden, they sit in that bar as before. On macOS, Windows and Linux.
- A Split View pane's header gives its title and host the whole width; while the pointer is on it,
  they slide aside and Remove from Split View and Close Tab fade in, and slide back when it leaves.
  On macOS, Windows and Linux; touch clients keep the buttons shown.
- Windows: every menu the shell shows (tab, sidebar, page, Library, settings, space, profile and
  text-field menus and the app menu) is drawn in Tarn's theme, with rounded corners, the same
  icons as the rest of the window, keyboard navigation and submenus, instead of the system's
  plain menus.
- Split View moves smoothly: when a split opens, closes, gains or loses a pane, swaps panes or
  turns between side by side and stacked, the panes glide to their new places and a new pane grows
  in instead of appearing at once. Dragging a tab from the sidebar onto a page shows which half it
  will take and splits the page on that side, on macOS, Windows and Linux; on the iPad and Android
  tablets a tab swiped sideways from the sidebar onto the page does the same. On macOS, Windows and
  Linux a split's tabs share one row in the sidebar, as on the iPad and Android tablets. Reduce
  Motion turns the movement off.
- Changes of state move instead of snapping: buttons, rows, tiles and segments fade their hover and press fills in and out, switches slide, a selection blends from one item to the next, a folder's chevron turns back from wherever it is when clicked again, and a closing group blends into its colour, on every client. Tabs open out and fold shut; on macOS and Windows the active tab's highlight grows and shrinks, elsewhere it fades. Reduce Motion turns all of it off.
- Resting the pointer on a tab shows a snapshot of its page above its title when the tab is awake,
  without holding ⌥; the title takes one line and the card no longer cuts off the lines under it.
  Settings › Appearance › Design › Tab previews picks Page, Title or Off. Snapshots stay on the
  computer and are dropped when the pointer leaves. A tab in a private space shows its snapshot
  only while ⌥ (Alt on Linux) is held. Chromium tabs on macOS show the title card. On macOS,
  Windows and Linux.
- Settings › Appearance › Design gathers every layout option in one place. Its first choice, also
  called Design, puts Back, Forward and the address field at the top of the sidebar (Sidebar), in
  a bar above the page (Classic) or in a slimmer bar (Compact); the sidebar itself looks the same
  with all three. Beside it: tabs in the sidebar or on top, the window Solid or Glass, Corners
  (Square, Theme, Round, Rounder, now in Solid too, where Theme keeps the theme's own until you pick
  others), large pinned-site tiles or a compact row, groups and folders as cards or with the classic
  coloured badges, Chats, the dot on changed tabs, dimmed sleeping tabs, tab previews, compact
  density and hiding the sidebar automatically. On macOS, Windows and Linux, and the sidebar
  options in the Mac layout on iPad and Android tablets.
- The assistant opens as a card beside the page, drawn like the sidebar in every theme and in
  Glass: a slimmer header with Saved Chats, New Chat and Close, a rounder question field that holds
  the model picker and a round Send (Stop while it answers) button, and a quieter note on what Send
  carries. On macOS, Windows and Linux, and beside the page in the Mac layout on iPad and Android
  tablets; the question field with the model picker and the round Send also in the assistant sheet
  on iPhone and Android phones.
- Tarn uses less memory and battery. When the system runs critically short of memory, temporary
  tabs off screen sleep at once instead of after five minutes; a memory warning keeps the five
  minutes, and in Low Power Mode, Battery Saver or the power saver profile they sleep after ten
  minutes at most. None of this applies when Sleep after is Never, and pinned tabs, tiles, tabs
  playing media and the tabs on screen stay awake. macOS notices memory pressure as it happens;
  Windows and Linux do so for critical pressure and check for a warning once a minute; iPhone,
  iPad and Android check every five seconds while Tarn is in front. Android now hands freed memory
  back to the system once a minute, as desktop does.
- A blank new tab stops its animation 15 seconds after your last input instead of 60, so an idle
  window uses almost no processor time.
- On macOS and Windows the sidebar builds only the rows near what you can see, so scrolling and
  switching spaces stay smooth with hundreds of tabs.
- On Linux, iPhone, iPad and Android, a background tab with something typed into a form stays
  awake, and a tab that slept scrolls back to where it was when you return, as on macOS and
  Windows.

### Fixed

- On macOS and Windows pages loaded while Tarn starts, such as restored tabs, wait for the filter
  lists, so they no longer load with ads and trackers unblocked; Linux already waited. A page
  opened at start appears about 90 ms later, and after an update that has to prepare the lists
  again, up to about 20 seconds later, once.
- With Chromium on macOS, the filter lists now hide ad placeholders and cookie notices on pages, as
  they do with WebKit and on Windows; before, only their requests were blocked.
- On macOS, typing after Command-T or Command-L while a Chromium tab is in front goes into the
  command bar instead of the page, and back to the page once the command bar closes.
- On macOS, opening a link from another app no longer stalls Tarn for up to a second while its
  window comes to the front; with Chromium the page waited with it.
- Windows: with the address palette open (Ctrl+T or Ctrl+L), a click on its search field or on a
  suggestion no longer closes it; the click picks the suggestion as on macOS.
- Importing a large history from another browser no longer freezes the window until it is
  written: the visits go in a batch at a time, so Tarn stays usable while the import runs, and
  clearing history or switching the profile to Lockdown meanwhile stops the rest. On macOS,
  Windows and Linux.
- Windows: Settings › Developer calls the inspector DevTools and its page-menu item Inspect, as
  Chromium does, instead of Safari's Web Inspector and Inspect Element.
- On macOS and Windows, the address field's Share and Bookmark buttons no longer vanish when
  the pointer moves onto them or onto the Shield chip, and while hidden they take no room, so a
  narrow field in the sidebar still shows the site's name; on Linux, the hidden Share button
  takes no room either. A tab in the tab strip shows its Close button again while the pointer
  is over it.
- On Windows, Tarn no longer crashes seconds after it opens a web page, such as the tabs it
  restores at launch: Chromium's answer when Tarn closes its connections, which it does whenever
  Shield's filter lists load or change, no longer reaches a missing callback.
- On Windows, quitting Tarn no longer ends in a crash report when the system's text input service
  closes its windows after Tarn's own state is gone.
- On macOS, Windows, Linux, iPhone and iPad the network rules of an extension on Tarn's runtime also
  apply to the first pages a profile opens after Tarn starts: those pages wait for the rules, at
  most five seconds, instead of loading without them.
- On iPhone, iPad and Android, Settings › Extensions no longer lets you manage or install
  extensions in a profile at Lockdown, as on macOS and Linux; its notice says why.
- Tarn no longer quits on start on macOS and Windows when a sidebar tab group was left closed.
- On macOS the toolbar's buttons line up with the window's traffic lights, and in full screen the toolbar and sidebar no longer keep an empty gap where the hidden traffic lights would be.
- The space card's colour picker shows which colour is chosen again; "no colour" no longer turns into a dark disc that hides its check.
- An empty space's sidebar shows a short hint under New tab instead of a lone divider and Tidy.
- With tabs on top on macOS and Windows, titles end in an ellipsis instead of a cut letter, keep a readable width, and use the room of the close button until the pointer rests on the tab.
- A web page stuck in a loop no longer keeps a processor core busy after its tab is closed or put
  to sleep: in WebKit tabs on macOS Tarn ends its process after ten seconds. Chromium tabs,
  Windows, Linux, iPhone, iPad and Android are not covered.
- The memory Tarn shows for a tab, and uses to decide which tabs to sleep, no longer counts system
  libraries shared with other processes on Windows and Linux.

## [0.1.8] - 2026-11-27

### Added

- Ctrl+Tab switches to your most recently used tab. Hold Ctrl to see the space's tabs as
  snapshots, most recent first: press Tab or Shift+Tab to move, let go of Ctrl
  or press Return to switch, Esc to stay. Snapshots are taken when the switcher opens and dropped
  when it closes. Next and Previous Tab move to Ctrl+Page Down and Ctrl+Page Up (⌘⇧] and ⌘⇧[
  still work on macOS). Linux shows the same strip with site icons and titles. With a keyboard in
  the iPad and Android Mac layout it shows too, and since the system there does not report letting
  go of Ctrl, a short pause after the last press switches; Return or a click switches at once.
- Agents can upload files: the `upload_file` tool puts a file from your computer into a page's file
  field. Tarn asks you first every time, naming the site, the file, its size and its path; hidden
  files, hidden and app-data folders, network share paths, the system's automounted network folders
  and files over 10 MB are refused, and a file that changed since you allowed it is not sent. On
  macOS, Windows and Linux.
- Settings › AI › Give AI full access turns on agent control and the profile's assistant with one
  switch; turning it off turns both off. Letting agents use your profile or your tabs keeps its own
  switch, and Tarn still asks before each agent, site, upload and sensitive click. Off by default.
  On macOS and Windows.
- A page whose certificate is not valid shows Tarn's own error page instead of a banner: it says
  what is wrong, and Show Certificate lists the server's certificates with their names, dates and
  SHA-256 fingerprint. For a site you know, such as a router, NAS or Proxmox server on your own
  network, Details › Continue lets you trust that exact certificate in this profile after you
  confirm it (with Touch ID or your password on macOS, Face ID, Touch ID or the passcode on iOS,
  your fingerprint, face or screen lock on Android 11 and later, where it must unlock a key in the
  Android Keystore, and the screen lock on Android 9 and 10); the site then opens without asking
  again and shows as not secure. Settings › Permissions lists the trusted certificates and removes them;
  so does the site popover. Never for a revoked certificate, one Tarn cannot classify, in a
  private space or at Lockdown.
  Linux shows the page and the certificate but offers no way through: WebKitGTK can only accept a
  certificate for a host everywhere until Tarn quits.
- Spaces can be hidden: Hide Space in a space's menu takes it out of the space bar and the space
  swipes; the command bar and the Spaces menu still list it, and Show Space brings it back. On
  macOS, Windows and Linux, and in the Edit Space sheet on iOS and Android.
- Settings › Appearance › Tabs puts tabs in the sidebar or on top for every window, as the View
  menu's Tabs on Top does. On macOS, Windows, Linux and the iPad and Android tablet Mac layout.
- With developer tools on, Show or Hide Inspector and Move Inspector to Other Side are in the
  command palette. In a Chromium tab on macOS, DevTools now docks beside the page instead of
  opening a window of its own.

### Changed

- Deleting a profile's last space now deletes the profile with it, after a confirmation that says
  so; only the last space of the last profile stays. On macOS, Windows and Linux; iOS and Android
  delete any other space from the Edit Space sheet.
- Settings › AI shows the commands that connect Claude Code and Codex as code with a Copy button.
- The Library and Memory pop-up is wider than a narrow sidebar, so titles and figures fit.
- The mini player shows the site's icon instead of a music note.
- The macOS window buttons are placed by AppKit's own title bar again, so they light up as soon as
  the pointer reaches them, and macOS releases are built with the macOS 26 SDK for the system's
  current window controls.
- Measure: a second click on its button (or Measure in the command palette) closes it, and so does
  a click on the page; guides and the position in CSS pixels follow the pointer. On macOS, Windows
  and Linux.
- Share moved from the toolbar into the address field, next to the bookmark star; both show while
  the pointer is over the field or the button has keyboard focus, and the star stays shown for a
  bookmarked page. On macOS and Windows; on Linux Share moved the same way (its address field has
  no star).

### Fixed

- Nightly builds: a nightly that fails to publish no longer removes the previous one, which left
  the Nightly channel without a feed and showed "Update Error!". When Check for Updates cannot read
  the Nightly feed, Tarn says so and offers Use Release Builds. Chromium updates arrive with app
  updates, so they reach the Nightly channel again too.
- Switching back to a Chromium tab no longer pulls Tarn in front of another app (a tab's very first
  page still goes through Chromium, which can), a click in its page keeps the window looking
  active, and the sidebar slides in from the window's edge, its tab cards show and the menus stay
  current while a Chromium page has the keyboard. On macOS.
- Tooltips no longer open, nor bring Tarn's window forward, while another app is in front.
- A video Tarn moved into Picture in Picture when you left its tab now brings that tab back, with
  Tarn in front, when you press the Picture in Picture window's button to return. On macOS and
  Windows.
- A window no longer opens taller than a small or scaled screen with its title bar out of reach:
  Tarn shrinks it to fit and keeps its title bar on the screen, clear of the menu bar, Dock and
  taskbar. The Settings window fits the same way. On macOS and Windows.
- A video in full screen in a WebKit tab on macOS fills the screen instead of sitting lower with
  rounded corners: Tarn no longer moves the page while WebKit shows it full screen. A dialog or
  switching tabs ends the video's full screen, and a page without rounded corners is no longer
  clipped, which spares the compositor an off-screen pass.

### Security

- Chromium 158.0.8127.89 (CEF 158.0.6) with its security fixes, in Chromium tabs on macOS and on
  Windows.

## [0.1.7] - 2026-11-25

### Added

- Find in page marks every match and the current one in WebKit tabs on macOS and on iOS, and the find
  bar says which match you are on ("3 of 12"), as Chromium tabs and Android already did; Linux, and
  macOS WebKit tabs at Lockdown, show the number of matches. On macOS and Windows, reopening the
  find bar searches its text again and switching tabs searches the new tab.
- Glass design: Settings › Appearance › Design (or View › Glass Design, or the command palette)
  switches from Classic to Glass, which works with any theme: the window turns translucent over
  your desktop with rounder, softer panels. Transparency, blur behind the window and corner
  roundness are adjustable; transparency is held back as far as needed to keep text readable on a
  light and a dark desktop. Classic stays the default. Translucent with blur on macOS, translucent on
  Linux where the desktop composites windows; rounder, softer panels only on Windows, iOS and
  Android.
- A video playing with sound moves into Picture in Picture when you switch to another tab, and
  back into its page when you return; a window you opened yourself in that tab stays.
  Settings › Tabs turns it off. macOS (WebKit tabs) and Windows.
- Agent control: turn on Settings › AI › Let AI agents control Tarn and add Tarn to Claude Code or
  Codex (`tarn --mcp`), and the agent can browse for you in a window of its own that keeps nothing.
  You allow the agent (look only, or act), each site it uses and each click on a page holding a
  filled password or payment field; it never types passwords. Pause and Stop sit in the bar at the
  top of its window. On macOS, Windows and Linux.
- Agent control in your profile or your tabs: two more switches in Settings › AI, both off by
  default. With Let agents use your profile on, you may approve an agent with Use My Logins: it
  opens its own tabs in your front window's profile, signed in, without extensions, passkeys or
  history. With Let agents use your tabs on, Use My Tabs lets it work in your open tabs outside
  private spaces and in WebKit tabs, with a bar and Stop in every window. Each site still needs
  your approval. In both modes Tarn asks before a form is submitted while the agent acts (a page
  that sends with `form.submit()`, a script request or a delayed submit is asked only while a
  password or payment field holds a value), and hides from the agent what it did not type itself,
  such as a login a password manager filled. On macOS.
- Assistant chats are kept: each profile lists its chats to search, open, rename and delete, and
  Settings › AI deletes them all. An answer can be copied and retried and its question edited;
  code blocks get Copy; `/` lists the commands; the chat header picks the provider and Claude
  model. On macOS and Windows, Insert into Page types an answer into the page's focused field, as
  Insert Snippet does. Never in a private space, a burner tab or under Lockdown.
- Settings and the assistant are redesigned on every client: each pane has a short summary,
  row actions are icon buttons with tooltips, editors open from an Add button, and empty lists say
  what to do. The assistant's header names the chat and its model, the composer holds attachments
  and Send or Stop, and `/` opens a command menu you can move through with the arrow keys on macOS
  and Windows.
- Settings › AI: choose the Claude model (Opus 5.5, Sonnet 5.5, Haiku 5.5) and write your own
  commands with `{page}`, `{selection}` and `{question}`.
- Settings › Snippets: search, and a switch for `;name` expansion in the address and command bar.
- Settings › Notes: sort by last edited or title, Ask the assistant about a note, and export all
  notes as one Markdown file.

- Install with one command: `brew install --cask quavon-dev/tarn/tarn` on macOS (the cask follows
  each release; Tarn keeps updating itself), and on Windows
  `irm https://github.com/Quavon-dev/tarn-browser/releases/latest/download/install.ps1 | iex`,
  which installs for the current user after checking the installer's SHA-256.
- A portable Windows download, `Tarn-<version>-windows-x64-portable-unsigned.zip`: unzip it anywhere and
  start `tarn.exe`; profiles and site data stay in the `Data` folder beside it. It tells you when a new version
  is out instead of installing one; `install.ps1 -Portable -Path <folder>` unpacks or updates it,
  keeping `Data`.
- Windows: `tarn.exe` shows the Tarn icon in Explorer, on the taskbar and in its windows instead
  of the Chromium launcher's.
- Sites that ask for a client certificate offer the certificates they accept and send only the
  one picked; Cancel sends none (macOS and Windows). Chromium tabs no longer send the first
  certificate without asking.
- An actions page for each command bar row: → with the cursor at the end of the field (⌘K already
  opens the bar), the row's … button, or on phones its More button lists what the row can do — a
  tab: Switch, Close, Copy Link, Move to another space; a history page: Open, Open in New Tab, Copy
  Link, Remove from History; a bookmark: Open, Open in New Tab, Copy Link; a command: Run with its
  shortcut. Esc goes back to the rows.
- The empty command bar lists sections on every client: Now (commands for the current tab),
  Favorites (pinned tabs and top-level bookmarks), Recent Tabs (the five most recently used other
  tabs), Frequent (most visited pages) and Quick Actions. A private space lists no Recent Tabs and
  no Frequent pages.
- Ask Assistant about Selection on every client: selected text's menu (the context menu on macOS,
  Windows and Linux, the edit menu on iOS, the selection toolbar on Android) attaches the selection
  to the chat, and Ask Assistant to runs Summarize, Explain, Improve Writing, Fix Spelling,
  Translate or the profile's own commands on it with one choice. Answers stay in the chat and say
  which model gave them; commands use the system's on-device model where it can answer and the
  Claude API was chosen, and a local choice that cannot answer says why instead of asking the cloud.
- The assistant chat attaches another open tab of the space from Add Tab… (Attach Tab on Linux,
  iOS and Android); a sleeping tab is shown as asleep and never loaded for it. Links in an answer
  are also listed under it, reachable with Tab and opened with Enter after the usual confirmation.
- Clean Up and Group with Assistant in the phone Tabs sheet on iOS and Android.
- Assistant on macOS and Windows, off until you turn it on per profile in Settings › AI: ⇧Esc or
  the command bar's Ask and Ask About This Page open a chat column beside the page. It lists every
  page it would send and its size, sends only when you press Send, to the Claude API or Ollama on
  your own computer, and asks before opening any link in an answer. The sidebar's Group Tabs with
  the Assistant proposes groups for loose web tabs and sorts them only after you agree; Undo takes
  it back. Never in a private space, burner tab or Lockdown.
- Assistant on Linux, iOS and Android: Settings › AI turns it on per profile, picks Claude API (the
  key goes only into the system's secret store) or, on Linux, Ollama on this computer, and says what
  is sent and when. The chat opens beside the page on Linux and the iPad Mac layout and as a sheet
  on phones, from the command bar's Ask or the menu: attach the page or a note, see what a send will
  carry with its size, ask, cancel; answers stream in with formatting, and a link opens only after a
  confirmation showing its whole address. Clean Up gains Group with Assistant, applied after a
  confirmation and undoable. Never in a private space, a burner tab or on a Lockdown page; moving
  to another profile or one of those ends the chat.
- Notes: Settings › Notes keeps a profile's own notes on every client, with search, a title and
  text, edit and delete. They stay on the device, are never synced, go with the profile's export,
  Delete everything and deleting the profile, and a private space or burner tab writes none.
- The command bar answers sums ("12 * 4 + 2"), unit conversions ("5 km in mi", "1,5 km in m") and
  emoji searches (":rocket") offline on every client; picking the answer row copies it, while Enter
  alone still searches or opens what was typed. Dates, "24/7" and plain numbers get no answer.
- Undo (⌘Z, Ctrl+Z) outside a text field and the page takes back the last closed tabs, Clean Up or
  tab moved in the sidebar, one step at a time, on macOS, Windows, Linux and iPad with a keyboard; a
  toast's Undo runs the same step. A private space or burner tab keeps nothing to undo.
- Shortcut tips: after a command runs from the command bar (and, on Linux, a panel menu), a notice
  may name its keyboard shortcut, at most three times per command, two days apart and never on a
  profile's first day; Settings › Appearance › Tips turns them off on every client.
- Tabs on top: ⌥⇧⌘T (Ctrl+Alt+Shift+T), the command bar's Tabs on Top or macOS's View menu puts
  a window's tabs in a strip above the page, pinned tabs as icons first and the tabs of collapsed
  folders and groups too, and hides its sidebar;
  the same keys bring the sidebar back. On macOS, Windows, Linux and iPad with the Mac layout;
  phones keep their bottom bar. New windows start with the last choice.
- Switching spaces springs on Linux, iOS and Android as on macOS and Windows, by click, keys or a
  swipe; a second switch picks up from where the first stands, and Reduce Motion switches at once.
- Compact density: Settings › Appearance turns on shorter rows and gaps in the sidebar on every
  client.
- A page that stops responding for eight seconds shows a card with Wait and Reload on every client;
  Reload starts the page again in a new view, and on Linux in a new web process. The check reads
  nothing of the page, and a Lockdown page, which runs no script of Tarn's, is not checked.
- Capture Area (drag over the page), Capture Element (pick it as Zap Element does) and Capture Full
  Page join Take Screenshot on every client, and iOS and Android gain Take Screenshot. Captures are
  saved to Downloads and copied (not on Android, nor in a private space or burner tab); iOS and
  Android capture the visible part of a full page.
- A mini-player shows the media of a tab you left playing, on every client: its title, play or
  pause and 15 seconds back or forward; clicking the title goes back to the tab. It reads only the
  page's own title and asks the page nothing while nothing plays.
- Measure, a developer tool on macOS, Windows and Linux: rulers and a box you drag over a still
  of the page give sizes and positions in CSS pixels. It is offered where Web Inspector is
  (Settings › Developer or a Developer profile) and runs nothing on the page.
- Snippets: text you keep per profile in Settings › Snippets. Typing `;name` in the address or
  command bar puts it there, and Insert Snippet… (command bar, Edit menu, Linux tab panel, mobile menu) types it into the
  page's focused field, and only into the page the list was opened on. Deleting the profile or its
  data removes them at once; private spaces have none.

### Changed

- Less memory with many tabs on macOS and iOS, without sleeping any sooner: a WebKit tab off screen
  for a minute or two ends the web processes WebKit keeps for its earlier pages. The page you left,
  what you typed into it and its history stay; Back loads the earlier page again instead of showing
  it instantly. Back, Forward or Reload to a page a form was sent for asks before sending the form again
  (Send Again or Cancel); a page's script or a swipe never sends it.
- Less work while idle, for battery, on every client: the start page's fog and search bar effect
  hold their frame after a minute without input in the window, stop their timers, and move on from
  that frame at the next input; while Tarn is not the active app it no longer checks every two
  seconds whether the shown page still answers; extension messages, a title that did not change
  and memory samples no longer redraw the window unless the heavy tabs or the Memory page change;
  the extension timer on Linux, iOS and Android does nothing without an installed extension;
  Chromium's Shield counts are written once a minute in one transaction, and only when something
  was blocked.
- Less memory: on macOS a browser window keeps two screen buffers instead of three (16 MB less GPU
  memory for a large window), and on macOS and Linux Tarn hands memory it freed back to the system
  after tabs close or sleep and once when it leaves the front.
- The sidebar's New Tab row has one Organize Tabs button (…) in place of four: New Tab Group, New
  Folder, Clean Up and Group with Assistant are in its menu, on every client.
- Enter on an address Tarn cannot open shakes the field instead of going anywhere, on every
  client; with Reduce Motion the field stays still and says "Can’t open this address".
- New Tab on iOS and Android opens the address bar over the current page like ⌘T on macOS,
  Windows and Linux: the tab is created only when you pick a result, and Cancel creates nothing.
  Settings › New tab opens › Empty tab keeps the old behaviour, as the Start page choice does on
  desktop.
- The command bar lists the same commands on every client from one shared list. macOS and Windows
  add New Window, Enter or Exit Full Screen, Stop Loading, Reload Without Cache, Close Window,
  Manage Bookmarks and Import Browser Data; Linux calls Memory "Show Memory Use";
  macOS and Windows name Reader Show Reader or Hide Reader, as Linux does;
  a private space no longer offers snapshots on Linux, iOS and Android.
- Keyboard shortcuts come from one shared table on every client. macOS and Windows add Find in
  Tabs (⇧⌘F, Ctrl+Shift+F), which takes those keys back from a custom shortcut that used them; Linux lists the split view keys under Tabs, as macOS does. Choosing a
  shortcut's default keys again forgets the choice, and Reset All on Linux no longer refuses while
  one action holds another's default keys.
- The tab menu lists the same entries in the same order on every client. Linux's tab panel gains
  Reload or Open, Rotate Layout, Close Split View and greyed-out entries that do not apply, and
  shows the Split View, Move to Space and Add to Group entries as sections; iOS and Android group the
  split view entries under Split View.
- Address and command field suggestions rank a long history faster on every client.
- New tabs open on top of the unpinned tabs, and a tab opened from a link or pop-up opens just
  below the tab it came from, after the tabs opened from that tab before, on every client.
- Dark pages: forced dark mode leaves a site alone when its own colour scheme is dark (or follows
  the system while the system is dark), even before its background loads, and keeps dialogs,
  pop-overs and full-screen video looking right on every client.

### Fixed

- The Android APK on GitHub is no longer shipped unsigned, which Android refused as "package appears
  to be invalid" (#106): releases carry `Tarn-<tag>-android.apk`, signed with the sideload key
  whose fingerprint `SECURITY.md` lists.
- A single word with non-ASCII letters, such as `übersetzer`, is searched for instead of opened as
  a site named `xn--bersetzer-p9a`.
- Retry and Reload now work on a tab whose first page never loaded (for example a router's page
  that fails under Strict's HTTPS-only rule); they did nothing and left a blank page, also after
  the site was set to Standard.
- macOS: Check Now works right after switching to the Nightly channel, without restarting Tarn. A
  check asked for while Tarn is still checking in the background now runs once that check ends
  instead of doing nothing, and switching channels with automatic checks on checks the new channel
  in the open, unless an update of the other channel is already downloaded.
- iOS and Android: with the keyboard up, a tap on a button in a sheet, a pop-over, the assistant
  chat or the address bar's suggestions now presses it instead of only closing the keyboard, so
  New Note, a settings switch or an answer row work on the first tap.
- Settings search finds Compact density and Shortcut tips in Appearance by "density" and "tips" on
  every client.
- macOS and Windows: tabs on top, the mini player and the Notes and Snippets settings are reachable
  with Tab, and Auto-Hide Sidebar no longer shows the sidebar beside tabs on top. Settings › AI says
  what a send carries in the same words as the other clients, and a selection command is sent only
  when its selection could be attached.
- An Ollama error is no longer reported as Ollama not running. Snippets and assistant command templates are saved without
  invisible or control characters, as notes are.
- Shield leaves out `$domain=` entries of a filter list rule that are not valid internationalized
  domain names and keeps the rest of the rule; a rule limited only to such sites is left out.

## [0.1.6] - 2026-11-21

### Fixed

- iOS release signing selects the distribution identity from the provisioning profile and uses
  an isolated keychain.
- iOS release packages declare the required arm64 capability. App Store Connect validation or
  upload rejection now fails the publishing job.
- Android store uploads report which Google Play configuration is missing.

## [0.1.5] - 2026-11-21

### Added

- Settings › General › Updates shows the update channel with Check Now (macOS, Windows); once an
  update is downloaded it offers Restart to Update there and in the Tarn menu (Windows).
- Settings › Privacy › Passkeys and security keys turns passkey sign-in on or off for sites (on by
  default) (macOS, WebKit tabs).
- Making Chromium the default engine offers to reload the window's open WebKit tabs in Chromium,
  and a click on the engine name in the address bar reloads the page in the other engine (macOS).

### Changed

- Tabs move with more life: a new tab sweeps into the sidebar and lands with a small spring, a
  closed tab sweeps off before its gap closes, the active tab's highlight swells into place while
  the previous one fades, a tab's icon springs up when it starts or finishes loading, tiles rise
  in, and the rows of the address palette and the start page's suggestions rise in one after
  another (macOS, Windows). The icon spring also reaches the sidebar on Linux and on tablets (iOS,
  Android). Reduce Motion turns all of it off.
- The search bar effects are livelier on every client: flames flicker on two rhythms with a wave
  running up each tongue and twinkling embers, the aurora waves in three curtains with drifting
  rays, sparkle glides along the edge and flashes, and the glow carries a light running around
  the card. Every effect is drawn from soft, blurred glows with sharp glints for sparks instead
  of hard-edged dots.
- Pop-ups, the address palette, toasts, the space and profile cards, link previews, hover cards,
  the Library's pages, the floating sidebar, folder chevrons and switches spring into place
  instead of easing in flat, most with a small overshoot (macOS, Windows).
- Releases also carry an unsigned Android App Bundle for Google Play, and the iOS app is built with
  the iOS 26 SDK and carries a privacy manifest (iOS, Android).
- Download notices float over the page instead of pushing it down and show only on the tab that was
  in front when they appeared; a finished download's notice disappears after 5 seconds, while a
  warning (no quarantine, a file that can run code, a failed download) stays until you dismiss it
  (macOS, Windows).
- Showing or hiding the sidebar moves the page without laying it out again on every frame (macOS,
  Windows), and the page's frame is no longer set again while a spinner turns or a page fades
  (macOS).

### Fixed

- Keyboard shortcuts such as ⌘T and the menu bar keep working after a click in the floating
  sidebar; the click no longer leaves the keyboard with the sidebar's window (macOS).
- The Nightly channel gets a new release by the next night even when `main` has not changed since
  the last nightly, instead of staying on the older nightly.
- Pressing Toggle Sidebar again while the sidebar slides turns it back from where it is instead of
  jumping to the far edge (macOS, Windows).
- Allow, Visit Anyway, Keep and the other guarded buttons ignore clicks until 700 ms after the
  sidebar has finished sliding or was resized, as they already did after other layout changes (on
  every client).
- A long toast message wraps to up to three lines inside its card instead of running past the
  card's edge and hiding its button (macOS, Windows).
- The download button of the PDF viewer in a WebKit tab saves the PDF to Downloads; it did nothing
  before (macOS).

## [0.1.4] - 2026-11-20

### Added

- The Dock menu (the taskbar jump list on Windows) offers New Private Window and New Burner Window
  (macOS, Windows).
- Search shortcuts: with Settings › Search › Search shortcuts on (off by default), `!yt cats` or
  `cats !yt` searches YouTube instead of your search engine; 83 shortcuts such as `!g`, `!w`, `!gh`,
  `!a` and `!gm`. The suggestion row names the site. On every client.

### Changed

- Background tabs sleep less eagerly: ten tabs stay awake by default instead of six, the memory
  budget only sleeps tabs unused for ten minutes instead of one, and a short-of-memory system waits
  five minutes instead of one (macOS, Windows, Linux).
- A background tab with form input you typed no longer sleeps on its own, and a tab that sleeps
  scrolls back to where you left it when it wakes (macOS, Windows; not under
  Lockdown, which runs no script on the page).
- Chromium tabs run on Chromium 156.0.8078.100 (CEF 156.0.31) (macOS, Windows).

### Fixed

- With two windows open, moving the pointer to the left edge slides in the hidden sidebar only in
  the focused window, not in every window behind it (macOS, Windows).
- Library rows no longer squeeze titles down to a few letters: the rename, delete and remove buttons
  take the host's place only under the pointer or on the selected row (macOS, Windows).

## [0.1.3] - 2026-11-19

### Added

- Pointing at a link shows where it leads, or the script a `javascript:` link runs, in a bubble at the
  bottom-left of the page (macOS, Windows, Linux).
- On macOS, Windows and Linux, dragging a tab out of the window opens it in a window of its own.
  Settings › Tabs picks a temporary window, which lists only that tab's own temporary space in the
  same profile and deletes it with its tabs when the window closes, or a full window with every
  space and profile. Pinned tabs and tiles open in a full window, except from a temporary one.
  Outside the window a small preview follows the pointer and says which window letting go opens
  (macOS, Windows). On Linux the window's edge lights up with the same words as the dragged tab
  nears it, and the tab tears off as the pointer leaves the window.
- History lists pages under Today, Yesterday and Earlier with when each was last visited. Remove
  from History (row menu, the row's trash button, or ⌘⌫ on macOS and Delete on Windows) removes a
  page, and Clear browsing history in Settings › Privacy asks whether to clear the last hour, today
  or everything (macOS, Windows, Linux). On iOS and Android the History sheet groups pages by day,
  shows when each was last visited, removes one with its trash button and offers Clear History…
  with the same ranges.
- A search field in Settings finds the pane that holds a setting (macOS, Windows, Linux, iOS,
  Android).
- In the Library, F2 renames, ⌘⌫ (Delete on Windows) deletes and Shift+F10 opens the menu of the
  selected row, whose buttons stay visible; icon buttons have tooltips (macOS, Windows). On Linux, F2
  renames the focused bookmark and Delete deletes it (asking first) or removes the focused History
  row; its rows have no menu, their buttons sit on the row.
- Tablets: Settings › Appearance › Layout switches an iPad or Android tablet between the touch layout
  and a Mac layout like the macOS app: the sidebar with tiles, pinned tabs, folders, groups and tab
  menus, a toolbar with a command palette, Site settings, Downloads and Share as popovers under their
  buttons, New Space and Edit Space above the sidebar's + button, Clean Up with Undo Sort, group and
  folder icons, a Settings window, and the macOS keyboard shortcuts with a hardware keyboard (iOS,
  Android).
- Open File… shows a local file in a new tab: web pages with their images and styles, PDFs,
  images, text, SVG and video. ⌘O on macOS, Ctrl+O on Windows and Linux, and the menu on iOS and
  Android; the address bar shows the file's name (macOS, Windows, Linux, iOS, Android; no PDFs on
  Android, and on iOS and Android a page's images and styles from its folder do not load).
- Background tabs sleep, the heaviest first, once their web processes together hold more than
  1 GB, split between windows (Linux).
- The share menu has Save Page as PDF, through the save dialog and listed in Downloads (also a
  command row), and Print… (Ctrl+P) (Linux). Linux desktops have no system share sheet, so it has
  no More….
- A download from a site on the malware list waits, unsaved, until you choose Keep or Delete in the
  Downloads panel, as on macOS (Linux).
- Tab groups, Clean Up and closing unused tabs after a time set in Settings › Tabs, with an
  Archived Tabs panel next to the Reading List (Linux).
- Settings on Linux list site Shield overrides and saved zoom levels (with Remove and Reset All),
  switch localhost links from other apps, export the profile as JSON, clear each kind of data or
  delete everything in the profile, show the Tarn version and offer Make Default when Tarn is not
  the default browser (Linux).
- Malware, adult and pop-up ad domain sets stop sites in every frame, redirect and download before
  the request, with the warning page (Go Back, Visit Anyway for malware), the per-site switch for
  ad, tracker and cookie-banner blocking, pop-up rules, permission rows and Clear site data in the
  site popover, and the Privacy switches and paused-site list (Linux).
- Permission prompts offer Always Allow, saved per site and listed in Settings › Permissions, and
  every page prompt offers "Block requests from this page"; popup tabs share their opener's prompt
  and popup limits (Linux).
- Library on Linux: one search across open tabs, bookmarks, history and downloads, with links to
  History, Reading List, Downloads, Snapshots and Memory; history rows have Open in New Tab,
  snapshots can be renamed, and a download can be removed from the list or its link copied (Linux).
- Take Screenshot, a video's full screen that hides the toolbar and sidebar, full screen (F11 and a command)
  and back and forward by a two-finger swipe over the page (Linux).
- Profiles and spaces on Linux: Create and Edit Profile (name, colour, first space), Delete Profile
  with its website data retired as on macOS, the profile switcher with colour dots and Manage
  Profiles, the Settings › Profiles list with the Developer badge, the Edit Space card (icon,
  colour, name), Delete Space…, the space context menu, and Alt+1 … Alt+9 to switch to space 1–9
  (Linux).
- Settings › Developer: the developer tools switch (Web Inspector through Inspect Element, JSON
  viewer, responsive sizes, local servers) and the Developer profile; the Web Inspector never
  opens on Lockdown pages (Linux).
- Import Browser Data: history, bookmarks and cookies from Chrome, Edge, Brave, Chromium and Firefox, with
  Chromium's cookie key from the keyring (Linux).
- Filter-list updates: the signed Shield list bundle is downloaded once a day, with the same checks
  as on macOS, and Settings › Privacy shows the installed lists' date and the last error, with a
  switch to turn updates off (Linux).
- Bookmarks on Linux: Bookmark Tab… (`Ctrl+Shift+D`, the Tab panel and the command rows),
  Bookmark All Tabs (the New Tab row and the command rows), and a Bookmarks panel (`Ctrl+Alt+B`)
  with recent bookmarks, folders, search, rename, move, delete and New Folder (Linux).
- Settings › Search › Suggestions turns history suggestions and the address field's
  inline completion off, and Settings › Tabs chooses how many tabs stay awake and how
  long a background tab waits before it sleeps, as on macOS (Linux).
- Settings › Privacy › Block YouTube ads removes ads from YouTube's player data and hides ad
  slots, and Netflix keeps playing when the window loses focus (Linux).
- Tab actions: Mute Site with the Muted sites list, Rename Tab and Reset Title, Return to Pinned
  URL and Set Pinned URL, Duplicate Tab, Close All, Other and Below, Sleep Tab, Other and All
  Inactive Tabs, reopening a chosen recently closed tab, Delete Folder and the sidebar menu; closing
  a pinned tab unloads it (Linux).
- Settings › Tabs chooses whether New Tab opens the command card or the start page and
  which tab becomes active after closing one, and turns touchpad gestures off; Settings ›
  Appearance picks the accent colour and turns on Reduce motion, as on macOS (Linux).
- Compact toolbar, auto-hiding sidebar, the tab hover card with its Alt page snapshot, and link
  peek (Shift-click opens a link in a card over the page, in the opener's profile and Shield
  rules) (Linux).
- Linux: "Switch to Tab" rows for open tabs in address suggestions, an address field menu (Copy
  Link, Copy Clean Link, Paste and Go, Site Settings), Copy Link as Markdown and Copy Title, the
  Keyboard Shortcuts sheet (`Ctrl+/`), the macOS commands and shortcuts it was missing, switching
  to space 1–9 with `Alt+1`…`Alt+9`, and Settings › Privacy › Open localhost links from other apps.
- Tab groups and folders can show an icon: one of twenty symbols or a single emoji, set with
  Change Icon… in their menu (macOS, Windows, Linux; iOS and Android in the tablet Mac layout).
  Clean Up gives each group it makes the icon of its kind.
- File › Close Window (⇧⌘W), View › Stop Loading (⌘.) and Reload Without Cache (⇧⌘R); ⌘+ zooms
  in, and ⌘} ⌘{ and ⌥⌘→ ⌥⌘← go to the next and previous tab (macOS, Windows). Linux has Close
  Window (Ctrl+Shift+W), Reload Without Cache (Ctrl+Shift+R), Stop Loading (Esc) as keys and command
  rows, and Ctrl+Page Down and Ctrl+Page Up for the next and previous tab (Linux).
- Tab and ⇧Tab move the keyboard through the toolbar's buttons and the address field (macOS,
  Windows).
- F6 and Shift+F6 move the keyboard between the page, the address field and the sidebar (macOS,
  Windows, Linux).
- A link's menu offers Open Link in New Tab and Open Link in Split View, which opens the link
  beside the page, with the pop-up checks of any new tab (macOS, Windows, Linux; on iOS and Android
  in the link's long-press menu, Split View where the layout is wide enough for it).

### Changed

- The space bar at the bottom of the sidebar keeps every space in view: once their icons no longer
  fit, the current space keeps its icon and the others become dots, and past that the bar scrolls to
  the current space. Settings moved to the sidebar's top row next to Downloads, and New Space is a
  quieter button at the bar's end (macOS, Windows, Linux, iPad and Android tablets).
- ⇧⌘R reloads the page without the cache and Reader moves to ⌥⌘R (macOS, Windows as Ctrl+Shift+R and
  Ctrl+Alt+R, iOS and Android with a keyboard); on Linux Ctrl+Shift+R reloads without the cache and
  Reader is Ctrl+Alt+E.
- Settings › Profile is now Protection and holds the only Shield level choice, with each level's
  description; the profile list is only in Profiles. The card's counters and the "Counted on this
  Mac only" label are no longer repeated next to it, and a week with nothing stopped shows one line
  instead of an empty chart (macOS, Windows; on Linux the pane is Protection and holds the only
  Shield level choice; on iOS and Android it is named Protection).
- Choosing Lockdown (from Settings or the menu), clearing history, deleting a profile or everything
  in it, removing an extension or a theme, resetting zoom levels and deleting a bookmark ask first
  in a dialog that names what goes, instead of a second click on the same button (macOS, Windows;
  on Linux Lockdown and a single bookmark delete ask in place, the others already asked once more).
  On iOS and Android, choosing Lockdown and removing a page from the Reading List ask the same way.
  Removing a theme or an extension asks in a dialog on Linux, iOS and Android too, as does Clear
  site data in the Linux site popover.
- Filter-list updates, extension downloads and developer tools are switches; the search engine is
  picked from a segmented control as in the profile card; an extension's Every site switch, Forget
  Site Answers and Remove sit on a line under its name; Appearance has one Theme heading, theme
  cards fill the row and the theme's own accent swatch is marked (macOS, Windows).
- New Space and Edit Space open as one card on every client: pick a profile or start a new one,
  then name the space and give it a colour and icon; Edit Space also sets the schedule, and changes
  apply on Save. On macOS and Windows it is a popover above the sidebar's + button, drawn like the
  Library, and the profile card takes the same look; on Linux a popover like the Library; on iOS and
  Android a sheet from Spaces, or in the tablet Mac layout a popover above the sidebar's + button
  (macOS, Windows, Linux, iOS, Android).
- Clean Up sorts by what each page is: a known site decides, other pages by their address and
  title (Money and Mail and Chat take known sites only); a loose tab joins your own group that
  already holds two or more tabs of its site (a known site goes to its category's group when
  there is one), new category groups (now also Learning, Games and Food) come in a fixed order,
  tabs of one site sit together, and Undo Sort puts everything back (macOS, Windows, Linux; iOS and
  Android in the tablet Mac layout).
- Toasts have a calmer design: a tone icon, the message and a quiet text action such as Undo
  (macOS, Windows, Linux, iOS, Android).
- Tiles stretch to fill their row, so two tiles share the sidebar's width (macOS, Windows, Linux).
- Bitwarden's privileges (Touch ID unlock through the Bitwarden app, clipboard and passkeys) are
  off until you turn on Settings › Extensions › Bitwarden integration; until then Bitwarden runs
  like any other app extension (macOS).
- The macOS disk image opens on a window drawn from the Tarn icon's lake, with an arrow from Tarn
  to the Applications folder and the Tarn volume icon.
- Settings › General lists every profile and marks the one the window uses.
- The space name in the sidebar header has no chevron, and the space icons in the sidebar's bottom
  bar sit in its centre (macOS, Windows, Linux).
- The compact toolbar's address field keeps the same inset around the shield and the trailing
  buttons, which now sit inside it.

### Removed

- The profile button left the sidebar header; profiles stay in Settings › Profile and the menu
  (macOS, Windows, Linux).
- Appearance has no separate Theme picker; the Themes grid sets the theme.

### Fixed

- The Tarn mark on the start page shows with the page instead of appearing after it (macOS, Windows).
- Arrow, Home, End, Page and forward-delete keys from Universal Control or some keyboards no
  longer type a box character into the text field of a page (macOS).
- The Library opened from the sidebar that slides in over the page stays in front of it, and sits
  above the space row (macOS, Windows).
- Renaming a space shows the name as you type instead of an empty field (macOS, Windows).
- Closing the find bar removes WebKit's match marker from the page, and the bar no longer stays as
  an empty strip after Esc (macOS). On iOS closing find also hides the marker. The last match
  stays selected, as in Safari (macOS, Windows, Linux, iOS; not on Android, whose WebView clears it).
- Settings and Library questions (Lockdown, clearing history, deleting a profile, a bookmark or a
  theme) open inside their window in the app's theme, and closing the window drops the question
  instead of leaving a stray dialog behind (macOS, Windows).
- One-line labels that do not fit end in an ellipsis instead of being cut mid-letter: tab rows,
  split headers, History rows, command card rows and theme cards (macOS, Windows).
- In a narrow Settings window the Shield card's buttons sit under the card, segmented choices move
  under their description, and an installed extension's permissions wrap (macOS, Windows).
- The Shield card's mountains and waves stay clear of its text, and on its first day the card says
  "Protected since today" (all clients).
- View › Reload is greyed when no page is shown (macOS, Windows); on Linux, iOS and Android the
  Reload button is greyed then, and on Linux F5, Ctrl+R and Reload Without Cache do nothing.
- The tab preview card follows the pointer to the next row instead of staying on the previous tab,
  and Close Tabs Below closes the tabs shown below, leaving collapsed groups alone (macOS, Windows,
  Linux).
- Dragging a tab onto the lower half of a row drops it below that row, split panes list one per
  row so their titles fit, Duplicate places the copy under the original in its group, and an empty
  tab name restores the page title (macOS, Windows, Linux).
- Unloading the active pinned tab moves to its neighbour instead of reloading it, Sleep Tab is off
  for panes on screen, Rename Tab skips tiles, a double click on a group or folder header renames
  it without collapsing it, and title matches in Find in Tabs switch to the tab (macOS, Windows; on Linux the
  pinned-tab neighbour, Sleep Tab and Find in Tabs parts).
- Sidebar rows can be reached with the keyboard: Up and Down move, Return opens, Shift+F10 opens
  the tab menu (macOS, Windows, Linux).
- Stars on the night Shield card no longer sit on the profile name or the level (all clients).
- Text fields scroll to keep the caret in view, undo and redo with ⌘Z and ⇧⌘Z (Ctrl on Windows),
  select a word on a double click and everything on a triple click, place the caret where a
  password field is clicked, show a selection only while focused, and no longer crash when an
  input method selects part of its text (macOS, Windows).
- Accent-coloured text (settings group labels, Undo in toasts, Clear in Downloads, the Commands
  chip, devtools labels), the caret and keyboard focus rings stay readable with any accent and
  theme; placeholders and secondary text meet 4.5:1 in every built-in theme, red warning text is
  readable in dark mode, sleeping tabs follow the theme's secondary text colour, and site initials
  and extension badges pick a readable letter colour (macOS, Windows, Linux).
  On iOS and Android, Done, Clear and Cancel, the focused address field, sleeping tab cards and
  extension badges follow the same rules.
- Every button, segment and colour swatch can be reached with Tab and pressed with Enter or Space
  where a window moves the focus on Tab, and a button that cannot be used looks dimmed (macOS,
  Windows, Linux).
- Menu bar commands with nothing to act on are greyed on macOS, as they were on Windows: Back,
  Forward, Reopen Closed Tab, Close All Tabs, Stop Loading, and Mute Site on a page without a host.
- File › Close Tab reads Unload Tab on a pinned tab, View › Reader reads Show or Hide Reader,
  Tabs › Search Tabs… is now Show Library, and the Spaces menu lists every space, not only the
  first nine (macOS, Windows; Show or Hide Reader on Linux).
- Menus opened from the start page's space and Shield pills and the sidebar's space name drop
  from the button instead of the pointer, and entries inside submenus get their glyphs (macOS).
- In the reader, ⌘F finds on the page the reader was made from, and ⌘W closes the tab instead of
  the reader; Esc still closes the reader (macOS, Windows, Linux).
- Zooming shows the new zoom level, and says why nothing changes while Responsive Size is on
  (macOS, Windows, Linux).
- The Keyboard Shortcuts sheet scrolls with the arrow keys, Page Up and Page Down, Space, Home and
  End (macOS, Windows, Linux).
- Segments, Shield level rows, accent swatches and theme cards in Settings take the keyboard with
  Tab, Enter and Space (macOS, Windows).
- A colour typed in the theme colour editor is saved when its field loses focus, not only on
  Return, and turning on Match system moves a light theme picked before into the light slot
  (macOS, Windows).
- Reduce motion shows as on while it is on in the system settings (macOS, Windows).
- Settings show changes made in another window or the command bar; Return in the GitHub fields of
  Extensions and Appearance installs; Choose File says when the file is not a .zip or .crx; and
  extension Install and update buttons look unavailable, with the reason, while downloads are off
  (macOS, Windows).
- A profile name another profile has says so instead of only greying out Save, and a hidden
  element comes back with Show Again rather than Undo (macOS, Windows, Linux).
- The Library panel stays within a narrow sidebar, and a list taller than the window ends below a
  row instead of cutting off the next heading (macOS, Windows).
- Pages follow Tarn's light or dark theme (`prefers-color-scheme`) instead of the system's
  appearance, and switch with it (macOS, Windows, Linux, iOS, Android).
- Find in page searches as you type, shows "1 of 2" where the engine reports the current match
  (Chromium, Android), and clears its highlight when the bar closes (macOS, Windows, Linux, iOS,
  Android).
- A toast stays while the pointer is over it, wraps a long message onto a second line, and its
  button is also a command row, so it can be reached from the keyboard (macOS, Windows, Linux; on
  Linux the button is also a tab stop).
- Translating a page shows Translating… while it works and then Show Original, which reloads the
  page in its own language (macOS).
- The Reader button shows when Reader is on and then reads Exit Reader, and the Shield button's
  tooltip says how many requests it stopped on the site (macOS, Windows).
- The address field keeps Reader open behind it and shows a sleeping tab's address; its
  suggestions no longer offer the current tab, show one Switch to Tab row for tabs on the same
  address, and Enter in an empty field opens nothing (macOS, Windows, Linux).
- Show QR Code and the system share sheet are offered only for web pages; on a file or other
  address Show QR Code says why (macOS, Windows, Linux).
- Failed and cancelled downloads stay in the Downloads list, a download in progress has a Cancel
  button, Clear offers Undo, a new download no longer hides a dangerous-file warning, and the
  Downloads panel stays inside the window (macOS, Windows, Linux, iOS, Android).
- Two downloads of the same name at once each get their own file, instead of the second failing
  or replacing the first (Linux, iOS, Android).
- Settings text no longer runs under the controls beside it, and text fields clip their
  placeholder.
- The settings window's close, minimise and zoom buttons respond on their whole area.
- In a split, an unfocused pane's header uses its full width for the address.
- After closing a tab, the tab that moves under the pointer shows its close button at once.
- Library rows show their edit and delete buttons side by side inside the row on hover.
- The Shield card's actions in Settings › Profile sit in an even grid of buttons with icons
  (macOS, Windows, Linux, iOS, Android).
- The start page's space and Shield pills open the space menu and a Shield level menu (macOS,
  Windows, Linux), and the start card keeps its suggestions inside the window, scrolling when the
  window is short.
- The reload arrow turns smoothly while a page loads: about 30 even steps a second on macOS and
  Windows, the toolkit's own animation on Linux, iOS and Android.
- Dark mode for a site leaves pages that are already dark as they are instead of inverting them to
  light (macOS, Windows, Linux, iOS, Android).
- Linux: links from other apps open in Tarn. The desktop entry made Tarn a browser for http and
  https links, but the URLs it was started with were ignored; now they, and those of a later
  launch, open as new tabs in the running Tarn, under the same rules as on macOS.
- Page actions are greyed or left out while no tab is open: reader, copy link and title, duplicate,
  pin, share, QR code, screenshot, PDF, save for later, bookmark, find, zoom and split view
  (macOS, Windows, Linux; on iOS and Android Find in Page and Zoom).
- Bookmark Tab, Bookmark All Tabs and Save for Later keep the page's whole title, cleaned of
  control and bidi characters, instead of a shortened one, and renaming starts from the saved name
  (macOS, Windows, Linux; Save for Later on iOS and Android).
- A profile name longer than 48 characters is no longer cut when saved: the name field says "Use
  at most 48 characters." and Continue, Create Profile or Create Space stays off until it fits
  (macOS, Windows, Linux, iOS, Android).
- A finished download whose file was moved or deleted reads "Missing · moved or deleted" with a
  warning, and offers no Reveal or Show in Folder, in the Downloads panel and the Library
  (macOS, Windows, Linux).
- History rows show when the page was visited and its site on a second line, so the title gets
  the row's width, and ⌘L (Ctrl+L) from the Library opens the address field (macOS, Windows,
  Linux; the second line on iOS and Android).

## [0.1.2] - 2026-11-17

### Added

- About links the privacy notice, the imprint and the open-source licence list (macOS, Windows,
  Linux, iOS, Android).
- Linux, iOS and Android builds come with their third-party licence notices; Linux packages
  install them under `/usr/share/licenses/tarn` (the rpm now also ships `LICENSE` there), and on
  iOS and Android Settings › Open-source licences shows the list built into the app, searchable
  and offline.
- Tarn extensions: a package whose manifest sets `browser_specific_settings.tarn.runtime` to 1
  runs on Tarn's own runtime with content scripts, static network rules, `runtime`, `storage`,
  `tabs`, `action`, `i18n` and a background page, the same on every engine, installed from a file,
  GitHub or the official catalog with per-site grants (macOS, Windows, Linux, iOS, Android). On
  macOS they run in WebKit and Chromium tabs alike, cross-site frames included, with a toolbar
  button, badge and popup; on Windows they are the extensions Tarn can run.
- Extension store: an "Install in Tarn" link on extensions.tarnbrowser.com opens a confirmation
  in Settings › Extensions built only from Tarn's verified catalog, and nothing is downloaded
  until you press Install there; Settings › Extensions links the store (macOS, Windows, Linux,
  iOS, Android).
- Site icons in tiles, tab rows, split panes, history, bookmarks, suggestions and the site and share
  popovers on Linux, and on tab cards and the share sheet on iOS, kept per profile as on macOS.
  Android shows letter tiles and makes no icon request of its own.
- Every release carries a CycloneDX SBOM for each client (macOS, Windows, Linux, iOS, Android),
  and `SECURITY.md` explains how to verify a download's checksum, attestation and signature.
- Nightly builds: Settings › General › Nightly builds updates Tarn every day to a signed build of
  the latest changes (macOS, Windows). The `nightly` pre-release holds them and unsigned builds for
  Linux, iOS and Android.
- Releases are signed, notarised and published by CI; the Mac disk image, the Sparkle feed and the
  Windows update feed come with every release.
- The find bar counts the matches on the page ("3 matches") on macOS and Windows.
- Right click on the address shows Copy Link, Copy Clean Link, Paste and Go and Site Settings;
  every text field offers Cut, Copy, Paste and Select All, the address field also Paste and Go
  (macOS, Windows).
- Tab and Shift+Tab move through the controls of Site Settings, Downloads and Settings with a
  visible focus ring; Enter or Space acts on the focused one, and Up/Down walk the downloads list
  (macOS, Windows).
- Settings › Permissions lists the camera, microphone, location and pop-up answers a profile
  remembered, with Allow, Block and Forget (macOS, Windows, Linux, iOS, Android).
- Split view holds up to four tabs; drop a tab on another tab in the sidebar to split them
  (macOS, Windows, Linux). A window keeps several splits for the session, and selecting one of
  their tabs shows that split again. Each pane has a header to focus it, open its tab menu, remove
  or close it, or drag it onto another pane to swap the two; both dividers drag, a double click
  evens them out, Rotate Split Layout stacks the panes, and the tab menu has a Split View submenu.
  New shortcuts focus the next or previous pane (⌃⌘] / ⌃⌘[ on macOS, Ctrl+Alt+] / [ on Linux),
  swap panes, rotate and remove a tab. On iOS and Android tablets a split shows its panes side by
  side with a header each, and the Tabs sheet opens, rotates and closes it.
- macOS and Windows: `>` in the address field lists every command in a scrolling list, leaves out
  commands with nothing to act on and names Pin, Mute and Split by state; suggestions wrap at the
  ends and Page Up / Page Down jump to the first and last row; Esc declines a page's dialog or
  permission prompt and Enter accepts an alert or confirm; the tab, space and folder menus are
  regrouped (Rename Space, New Subfolder), library rows offer Copy Link, menus show colour dots
  and check marks, and a toast with a button stays 10 seconds.
- Linux: Up and Down pick address suggestions, right click opens the menu of any tab, the find bar
  counts matches and Ctrl+G / Ctrl+Shift+G step through them, icon buttons have tooltips, and Clear
  History, Clear Website Data and snapshot Delete ask for a confirmation.
- Linux: `>` lists every command in a scrolling list, leaves out commands with nothing to act on
  and names Pin and Split by state; suggestions wrap and Page Up / Page Down jump to the ends; Esc
  declines a page's dialog or permission prompt and Enter accepts an alert or confirm; the find
  bar's count clears while typing; a toast with a button stays 10 seconds; the space and folder
  panels rename (New Subfolder in a folder's), History and Reading List rows offer Copy Link, each
  panel closes from its header, both Clear buttons for downloads ask for a confirmation, the
  sidebar's space buttons are 28 points and wrap to a second row, and dragging a tab row onto
  another row's edge moves it there.
- Android: the system back gesture closes a prompt, a sheet or the address field before it goes
  back in the page; iOS and Android sheets have a Back button to the sheet they came from.
- iOS and Android tablets: a split's dividers drag and a double tap evens them out, a pane header
  dropped on another pane swaps the two, and a tap on a pane's page focuses it. With a hardware
  keyboard, Esc declines a page's dialog or permission prompt without remembering it, Enter
  accepts an alert or confirm, arrows and Page Up / Page Down pick address suggestions, and
  ⌘G / ⇧⌘G (Ctrl on Android) and Esc work in the find bar. The menu and Tabs sheet leave out
  Reopen Closed Tab, Close Duplicates and Zap Element when they have nothing to act on, every tab
  card offers Move to Space, and deleting a snapshot asks first.
- Clean Up under New Tab sorts tabs into groups on this device and archives unused tabs (macOS,
  Windows).
- Tiles arrange themselves: one row while they fit, then as few rows as fit, filled evenly; Add to
  Tiles and Remove from Tiles in a tab's menu (macOS, Windows, Linux).
- Windows: camera and microphone requests, HTTP sign-in prompts, and links to other apps
  (`mailto:`, `tel:`) ask as on macOS; Shift-click opens a link in a peek, Ctrl- and middle-click
  open it in a new tab, and the page menu offers link, image and media items.
- Windows: the floating sidebar and hover card follow the pointer over pages, a click focuses a
  split pane, Esc closes a peek, and the mouse's back and forward buttons work over pages.
- Windows: sign-in and payment pop-ups open as tabs that keep their link to the page; a video's
  full screen fills the screen; Inspect opens DevTools in a window kept away from the web; the
  menu shows colour dots and site icons; pages fade on a tab switch; two-finger swipes over the
  sidebar and toolbar switch spaces and tabs; Arc's history and bookmarks can be imported.
- Windows: a tab that sleeps, is reopened or is restored at launch keeps its back and forward
  history.
- Linux, iOS and Android apps on Native Shell over the same core crates.
- Cookie-banner blocking.
- Signed filter-list updates from this repository's releases, once a day.
- App icons for the iOS and Android apps.
- CI builds and tests Windows; a `v*` tag builds a draft release for macOS, Windows, Linux, iOS and
  Android, with a licence list for the Windows build.
- Settings › About names the licence and links the source code and the licence text.
- Themes and search bar effects on Linux, iOS and Android: the theme picker with Match system, the
  colour editor, themes from a file, the clipboard or a GitHub release, the official theme catalog,
  theme fonts, website styles per profile, withdrawals, and Shift at launch on Linux.
- Linux, iOS and Android: Open Anyway on local-network notices, page-text search after a typing
  pause, the redesigned Library, Settings and Shield card, the reload spinner, and fog, effects and
  spinners that stop in the background.
- Windows: the memory panel measures each tab and the memory budget sleeps tabs; filter-list
  element hiding reaches subframes, including cross-site ones.
- Linux: New Window (Ctrl+N), greyed sleeping tabs, two-finger space swipe, and Open in New Tab for
  blocked pop-ups.
- iOS and Android: Share sits in the address field and the toolbar gets a New Tab button that opens
  the address search.
- Windows release builds run Chromium's child processes in its sandbox (`tarn.exe` is CEF's launcher,
  Tarn loads from `tarn.dll`).
- Windows per-user installer (Inno Setup), Authenticode signing on the maintainer's machine, and an
  unsigned installer in each draft release.
- Windows updates itself from signed GitHub releases (`windows-update.json`), installing on Restart to
  Update or on quit while automatic checks are on.
- Windows app menu (toolbar button and F10), touchpad swipe navigation, rounded page corners, the
  YouTube ad script and the Netflix visibility script in Chromium tabs.
- Background tabs whose web pages together use more than 1 GB of memory sleep, the heaviest
  first, after a minute unused, pinned tabs after 30 minutes (macOS; off when Sleep background
  tabs after is Never).

### Changed

- The privacy notice names Quavon UG (haftungsbeschränkt) as controller, gives the legal basis and
  your rights, and states per client what it describes.
- Toasts are centred pills sized to their message on every client. A copied link or a saved page
  shows a green check, and a failure such as a Reading List save that did not work shows an amber
  warning.
- The Shield card follows the theme: dawn with the sun behind the peak in light themes, night
  with stars, a crescent and an aurora in dark ones; New Design still reshapes the ridges (macOS,
  Windows, Linux, iOS, Android).
- The sidebar opens with a space switcher, downloads and the profile's avatar; the selected tab is
  an outlined row with its close button, pinned and sleeping tabs show a glyph, and Library, the
  spaces, New Space and Settings sit at the bottom (macOS, Windows, Linux); Clean Up is a button
  beside New Tab Group and New Folder (macOS, Windows).
- The address field starts with a Shield chip that shows how much Shield stopped on the site and
  opens Site Settings; Split View and Share sit beside it, and Settings moved to the sidebar
  (macOS, Windows, Linux). On phones the address and the Shield chip sit in the bottom bar above
  Back, Forward, New Tab, Tabs and Menu (iOS, Android).
- Typing an address or `>` opens a centred palette over the page with sections, a glyph per row,
  shortcuts as key caps and key hints (macOS, Windows, Linux).
- Site Settings shows what Shield stopped on the site, the site's Shield switch, what the chosen
  level does and the site's options in one grouped list; rarer ones sit behind More site settings
  (macOS, Windows, Linux).
- Share opens a menu with Copy Link, Copy Clean Link, Show QR Code and, where the system offers
  them, More…, Save Page as PDF and Print… (macOS, Windows, Linux); on phones a share sheet slides
  up (iOS, Android).
- Permission prompts lead with a glyph, the site in bold and a line on what allowing means; the
  find bar is a pill at the page's top right; downloads show a file-type tile, the size and a
  progress bar (macOS, Windows, Linux, iOS, Android).
- Settings groups its panes under You and Browser; the Profile pane shows the card beside its
  numbers and Shield level with Flip, Change Design and Share Card, one chart of the week and the
  most protected sites; Appearance is a grouped list (macOS, Windows, Linux, iOS, Android).
- Menus Tarn builds show a glyph beside each entry (macOS, Windows, Linux). Popovers, sheets and
  prompts pop in and out, switches slide, tab rows grow and shrink, all with the shared timings
  and none under Reduce Motion (macOS, Windows, Linux, iOS, Android).
- A split's tabs show side by side in one row of the sidebar, and in one card of the tab grid on
  iPad and Android tablets (macOS, Windows, Linux, iOS, Android).
- The app identifier is `de.quavon.tarn` (was `dev.tarn.browser`) on macOS, iOS and Android. On
  macOS the first start moves the website data over; Tarn has to be made the default browser again,
  camera and microphone permissions are asked again, and a saved Anthropic API token has to be
  entered again.
- Pop-ups share one look and motion on macOS and Windows: toasts, the QR code card, the tab hover
  card and tooltips cast the same shadow as Site Settings and Downloads, the QR card fades out,
  the shortcuts sheet and reader rise in, and shadows follow one elevation scale. Menus opened from
  a button (the Windows menu button, "Always open in") drop from the button instead of the pointer.
  The find bar uses icon buttons with their shortcuts in tooltips. Dragging a tab over another
  shows a line where it will land. The start page's fog and search effect animate only in the
  front window.
- Tarn is now licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`).
  Only Quavon UG (haftungsbeschränkt) may distribute it through app stores
  (`LICENSE-APP-STORE.md`), and the Tarn name, logo and app icon are trademarks (`TRADEMARKS.md`).

### Fixed

- Chromium tabs on macOS count toward the memory budget and the heavy-tab dot, so heavy
  background Chromium tabs sleep like WebKit tabs instead of holding their memory.
- The loading spinner starts when a page starts loading instead of when it first draws, stops
  when a Chromium page is stopped or cancelled, and turns evenly (macOS, Windows, Linux, iOS,
  Android).
- When Tarn could not open its database, it no longer deletes Chromium's cookies and site data at
  start and quit as if their profile were gone.
- A Lockdown profile that shares another profile's website data no longer clears that data when it
  opens; it clears only its own (macOS, Windows).
- iOS and Android: Back and Forward are dimmed when there is nowhere to go, also after a page
  changes its address in place (`pushState`, a fragment); on iOS, typing in the find bar starts
  again at the first match instead of stepping forward with every key; a primary button's label
  turns dark when white would drop under 3:1 on a theme's accent (also Linux); the switch's thumb
  and off track keep their contrast in the light theme.
- macOS and Windows: the loading spinner stops when a load fails or the tab sleeps; banners show
  up to three lines; the site settings popover scrolls when it is tall; the hover card stays
  inside the window; the reader's controls stay in view while the article scrolls; a switch that
  is off is visible in the light theme and a primary button's label stays readable on any accent;
  Windows no longer leaves room for macOS window buttons.
- iOS and Android: opening a sheet or the address field no longer pauses the page's audio and
  video, and banners float over the page instead of pushing it down.
- Windows: pages without a background of their own no longer turn dark grey after a link or a
  pop-up in dark mode.
- Chromium tabs closed because no update check has verified yet, as on a new install, say so
  instead of claiming that none verified for seven days (macOS, Windows).
- Windows: a release without the signed installer carries a signed update feed for its unsigned
  installer, so installs from it open pages and receive updates.
- Sites can use the camera and microphone again on macOS: the app declares both and asks macOS;
  Chromium tabs ask through Tarn's prompt instead of refusing.
- Chromium tabs apply a site's pop-up rule and count only refused pop-ups; tracking parameters
  removed from typed addresses count on Linux, iOS and Android; more refused local-network
  pop-ups count on iOS and Android.
- Less work while pages load: spinners step 12 times a second instead of redrawing every display
  frame; new site icons no longer rebuild the menu bar; Chromium's background timer slows down
  with no Chromium page on screen.
- macOS Chromium tabs: ⌘ and ⌃ shortcuts reach Tarn again; editing keys stay with the page.
- Chromium tabs: the page menu keeps Chrome's copy, media, look-up and history items, and Inspect
  where Web Inspector is on (Settings › Developer or a developer profile).
- Closing several tabs at once reloads the sidebar once and picks the nearest tab that stays open; a
  closed Chromium page no longer lingers on screen; rows close up at once under the pointer, so
  repeated clicks close the next tab.
- File upload fields open the system file picker on macOS (WebKit and Chromium) and Android.
- Picking a tab in the sidebar, or with ⌘1–9 or Ctrl-Tab, closes an open new-tab launcher.
- ⌘T works again after closing the new-tab launcher by picking a tab in the floating sidebar.
- Switching spaces, closing tabs or groups, returning a pinned tab and adding a space from the
  floating sidebar keep the keyboard in the main window, so shortcuts and the space card's name
  field keep working.
- Shortcuts keep working after a rename in the sidebar is saved by clicking the page or switching
  spaces, and after Delete Profile Data closes an open find bar.
- Shortcuts keep working when Reader, the shortcuts sheet, an empty space or a JSON page hides an
  open find bar or a page's text or sign-in prompt.
- Switching spaces closes an open launcher, so it no longer suggests pages from the previous
  space's history, such as a private space's or a burner's.
- Esc on the new-tab start page returns to the tab it replaced.
- Closing a pinned tab that is not the current one no longer switches tabs or ends the start page.
- Closing a window closes its Settings window instead of leaving one that can no longer change
  anything.
- Windows: Ctrl+H and Ctrl+Alt+H can be assigned (they were held by the macOS-only Hide actions),
  and the shortcut reset message names keys as Windows shows them.
- A screenshot or PDF is saved under the page it was taken of, even when its tab closes first,
  and is no longer filed under a new tab that took the old tab's place.
- The Picture in Picture notice and the playing marker no longer land on a tab that replaced the
  one they were asked about.
- Closing a window during an extension install or catalog download no longer leaves extensions
  busy in every other window.
- Windows: Edit › Undo, Redo, Cut, Copy, Paste and Select All in the app menu act on the page.
- The tab preview waits at most five seconds for a page that does not answer, so it keeps
  working afterwards, and no longer shows another tab's page under a reused tab.
- ⌘T in split view keeps the split, and Esc on the start page returns to both panes.
- Extension updates queued in a window that closes carry on in another window.
- Linux, iOS and Android: a new tab that reuses a closed tab's id gets its own page instead of the
  closed tab's, which kept running and wrote its address and history to the new tab.
- Linux: switching spaces clears the start card's text and suggestions, so a private space's
  history no longer shows in another space; closing or moving a background tab keeps Reader open
  on the current one.
- iOS and Android: opening the tabs or menu sheet while editing the address closes the keyboard,
  so the address field works again afterwards.
- History opened from the menu shows at full height; Library › Downloads updates as downloads
  progress; the Memory page keeps the selection on its tab while the list re-sorts.
- Live Tabs and Auto-hide Sidebar apply to every open window.
- Site CSS follows the page when it moves to another site while the site card is open.
- Dropping a tab on a row puts it at that row after tabs were closed; a tab can no longer be
  moved into another space's folder.
- Reopening a closed tab no longer puts it into a new group that took a deleted group's place,
  archiving deletes only the groups it emptied, and private and normal folders open and close
  separately.
- The menu bar shows a changed shortcut at once, while Settings is still in front.
- A closed private tab's row no longer flashes in the matching normal space, and reopening a tab
  right after closing it no longer drops its collapsing row early.
- Windows: the installer always installs into the current user's `AppData\Local\Programs\Tarn`,
  also after the user profile moved to another drive, and a link set up with Make Default follows
  the install to its new folder. Without `LOCALAPPDATA` in its environment, Tarn keeps its data in
  the Local AppData folder Windows reports instead of the folder it was started from.

### Security

- On Android, Tarn's own requests and file downloads refuse a server whose verified certificate
  path, root included, holds an RSA key under 2048 bits or an elliptic-curve key under 224 bits.
- The cookie bridge between WebKit and Chromium no longer gives Chromium a less restricted copy of
  a cookie set without `SameSite` (macOS): WebKit reports such cookies as `SameSite=None`, and the
  bridge now reads them as `Lax`, as Chromium does. Sign-ins made in WebKit reach Chromium tabs
  again.

## [0.1.0] - 2026-11-14

### Added

- Native macOS browser: a Rust shell with a GPUI interface and the system WebKit for pages, with an
  optional Chromium engine while automatic updates are on.
- Shield privacy levels (Standard, Strict, Lockdown): tracker and ad blocking, tracking-parameter
  stripping, local-network protection, HTTPS-only and no-JavaScript modes.
- Switchable blocking for ads, trackers, YouTube ads, pop-ups, malware, phishing,
  scam and adult sites, with signed filter lists updated daily.
- Spaces and profiles with separate cookies, history and site data, and memory-only private spaces.
- One address field for URLs, search, open tabs and app actions, with configurable shortcuts.
- Split View, link peek, tab groups, pinned tabs that remember their page and sleeping tabs.

[Unreleased]: https://github.com/Quavon-dev/tarn-browser/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/Quavon-dev/tarn-browser/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.9...v0.2.0
[0.1.9]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/Quavon-dev/tarn-browser/compare/v0.1.0...v0.1.2
[0.1.0]: https://github.com/Quavon-dev/tarn-browser/releases/tag/v0.1.0

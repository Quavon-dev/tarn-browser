# Feature parity: Tarn vs Arc and Dia

Checked against the code on 2026-12-07. Evidence paths are relative to the repository root. Arc and Dia come from public sources only, cited per row (sources at the end).

Tarn status: **in** = all five clients · **desktop** = macOS and Windows only · **partly** = some clients or only part of the feature (the gap is named) · **missing** = not found in code · **not planned** = Tarn deliberately differs (AGENTS.md rule 9, PRIVACY.md: needs Tarn-run servers, accounts, or cloud AI or data retention on by default).
AI rows marked **(AI, opt-in)** exist in Tarn only behind the AI switch, off by default, with the user's own provider (Claude or OpenAI API key, the Claude Code or Codex CLI on desktop, Ollama on desktop, Apple's on-device model on macOS and iOS: `PRIVACY.md:94`, `crates/ai/src/`).

Context: Arc stops working on 22 Dec 2026 and gets no new features since May 2025 [S1][S2]; Dia is Mac-first, with a Windows build [S20].

Client names below: Mac, Win, Linux, iOS, And. "Mobile Mac layout" is the tablet layout with the desktop sidebar in `mobile/app/src/ui/mac/`.

## Decision list

What Tarn still lacks against Arc and Dia, numbered so items can be picked. 🔒 marks an item that
could reveal something about the user, so it may only come as an opt-in (AGENTS.md rule 9).

### Missing

| # | Feature | Note |
|---|---|---|
| 1 | Import Arc's Easels, Notes and Boosts | Arc exports only part of this data; the local format of its Notes is not documented |
| 2 | Browse for Me (AI reads several pages into one) | 🔒 Only with the user's own AI and search provider |

### Partly

| # | Feature | What is missing |
|---|---|---|
| 3 | Peek (preview a link over the page) | iOS and Android |
| 4 | Five-second link previews (AI summary of a link) | 🔒 iOS and Android, which need the link preview first (3) |
| 5 | Rebinding shortcuts | iOS and Android, which take shortcuts from a hardware keyboard |
| 6 | Developer Mode | The JSON viewer and the local-server list on iOS and Android |
| 7 | ChatGPT in the command bar | Starting a chat from the address field: not confirmed |
| 8 | Voice question ("Call Arc") | Windows (an offline recogniser); Android waits for a maintainer's decision on `RECORD_AUDIO`; Linux is a documented gap |
| 9 | Pinch to summarise | macOS, Windows and Linux (iOS and Android have it) |
| 10 | Little Arc (small window for links from other apps) | iPad, which needs Apple's default-browser entitlement and a scene manifest NSH does not let Tarn set; iPhone is a documented gap |
| 11 | Live Folders | Filled from a feed address only; no GitHub or Linear sign-in |
| 12 | Web Inspector docked beside the page | Windows opens DevTools in its own window; on Linux Move Inspector to Other Side is not in the command palette (WebKitGTK gap) |
| 13 | Picture in Picture that starts by itself | Linux and Android are engine gaps |
| 14 | Google Meet Picture in Picture with chat | Android: no isolated world on demand (engine gap, `docs/mobile-plan.md:352`); Linux has the chat without Picture in Picture video |
| 15 | Live calendar in the sidebar | 🔒 Windows is a documented gap (its calendar store is for packaged apps only) |
| 16 | Agent that browses for the user | iOS and Android are a documented gap (hard rule 7) |
| 17 | Easels | Live clips; clips of Chromium tabs on macOS |
| 18 | Import from Arc (history, bookmarks, spaces, open tabs, Favorites, Air Traffic Control) | macOS and Windows only: Arc never ran on Linux, and iOS and Android cannot read another app's data |

### Not done for privacy

| # | Feature | Why |
|---|---|---|
| 19 | Share a space as a hosted link | Needs a Tarn-run server (hard rule 8) |
| 20 | Sync through an account | No accounts or Tarn servers; folder sync exists instead |
| 21 | Assistant memory of the user's preferences | Keeps more about the user; only as its own opt-in |
| 22 | Connecting other apps (Google Chat and others) | Contacts new parties with the user's accounts |
| 23 | Skills gallery (shared AI prompts) | Needs a hosted catalog, a new connection (hard rule 8); skills of the user's own exist |

## 1. Summary

| Tarn status | Rows |
|---|---|
| in (all five clients) | 45 |
| desktop (macOS/Windows only) | 4 |
| partly | 15 |
| missing | 2 |
| not planned (deliberate privacy difference) | 5 |
| **Total rows** | **71** |

Counts are the rows of section 2, counted from the table by script; AI rows count under their status (in, partly, desktop). Section 4 lists what Tarn has and they don't; it is not counted.

## 2. Grouped tables

### Sidebar and tabs

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Vertical tab sidebar | Yes [S3] | Yes, optional; Arc import switches it on [S21] | in | all | `crates/browser-core/src/sidebar.rs:18`, `mobile/app/src/ui/mac/sidebar.rs` | Phones use the Gestures or Touch layout with a tab deck instead (rule 5 adaptation) |
| Tabs on top | No (not found) | Yes [S21] | in | all | `crates/app/src/tab_strip.rs`, `tab_strip` in `linux/src`, `mobile/app/src` | |
| Favorites (icon tiles above the tabs) | Yes, shared across spaces [S4] | Icon-only pinned tabs [S21] | in | all | `crates/browser-core/src/tabs.rs` (`tile_columns`), `mobile/app/src/ui/panels.rs:458` (phones), `mobile/app/src/ui/mac/sidebar.rs:1023` (Mac layout) | Phones show the tiles as a grid above the tab cards. Whether tiles are shared across spaces as in Arc: not confirmed |
| Pinned tabs that remember their page ("Back to Pinned") | Yes [S4] | Yes [S21] | in | all | `Set Pinned URL` in `CHANGELOG.md:564`; `pinned_url` hits in all three shells | |
| Folders in the sidebar, nested | Yes [S4] | Nested Tab Groups, 8 levels [S22] | in | all | `crates/import/src/arc.rs:152` (nested import, up to `MAX_DEPTH`), `folder` in `linux/src`, `mobile/app/src` | |
| Auto-archive unused tabs + Archived Tabs | Yes, 12 h to 30 days [S5][S6] | Not found | in | all | `crates/browser-core/src/closed.rs:285` (`archive_unused`), `mobile/app/src/features.rs:92` (`archive_unused_tabs`) | Tabs unused for longer than Settings › Browsing › Tabs allows move to the Archived Tabs bookmarks, also on Clean Up |
| Rename a tab | Yes [S9] | Not found | in | all | `mobile/app/src/ui/panels.rs:620` (`rename_field`, phones), `mobile/app/src/ui/mac/sidebar.rs:874` | |
| Tab hover previews | Not found | Yes [S23] | in | all (Mac layout on tablets) | `crates/app/src/hover_card.rs:133`, `mobile/app/src/ui/mac/mod.rs:86` | Phones have no pointer to hover with (rule 5) |
| Live Folders (auto-filled folder) | Yes, GitHub PRs [S4] | Live Groups [S10] | partly | all (mobile in Mac layout) | `crates/browser-core/src/live_folder.rs:40`, `mobile/app/src/ui/mac/sidebar.rs:365` (`live_source_field`) | Tarn fills from a feed address, no GitHub/Linear sign-in integration |
| Space switcher icons at the sidebar's foot | Yes [S3] | n/a | in | all | `nsh-shared/src/sidebar.rs:242` (`space_dots`), `crates/app/src/sidebar.rs:612` | |

### Spaces and profiles

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Spaces with own name, colour, icon, theme | Yes [S3] | No; each Arc space becomes a profile [S10] | in | all | `crates/app/src/spaces.rs`, `crates/browser-core/src/space_card.rs:44` (`custom_color`), `linux/src/ui/library.rs:184`, `mobile/app/src/ui/sheets.rs:550` | Custom hex colours on every client |
| Profiles (separate cookies and logins) tied to spaces | Yes [S4] | Yes [S10] | in | all | `crates/browser-core/src/profiles.rs:15` | |
| Air Traffic Control: route hosts to a space | Yes [S7] | Link Rules, partial [S1][S2] | in | all | `crates/browser-core/src/routing.rs:9`, `mobile/app/src/features.rs:540`, `mobile/app/src/ui/panels.rs:1961` (rule list) | "Always open in" in a site's settings adds a rule; private space never receives routed tabs |
| Share a space as a file | No | No | in | all | `crates/browser-core/src/space_share.rs:68`, `CHANGELOG.md:228` | Tarn's alternative to hosted sharing |
| Share a space/folder/split via hosted link (non-users can open) | Yes [S8] | Not found | not planned | — | — | Needs a Tarn-run server (PRIVACY.md, hard rule 8) |
| Incognito / private browsing | Not cited | Incognito tabs [S20] | in | all | private spaces and burner tabs (`private`/`burner` in every shell) | |

### Split View and windows

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Split View | Yes, multi-column [S3] | Yes, up to 3 [S24][S25] | in | all (tablets on mobile) | `crates/browser-core/src/split.rs:6`, `mobile/app/src/ui/split.rs`, `linux/src/browser/split.rs` | Tarn: up to four tabs; phones have no split (rule 5) |
| Focus mode / auto-hide sidebar | Hide sidebar (not cited) | Focus Mode [S20] | in | all (tablets on mobile) | `crates/browser-core/src/menus.rs:97` (`AutoHideSidebar`), `browser_core::prefs::AUTO_HIDE_SIDEBAR` | On iPad and Android tablets the sidebar button shows it where there is no pointer |

### Command bar and search

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Command bar with app actions | Yes, ⌘T [S11] | Not found | in | all | `crates/browser-core/src/palette.rs:53` (`Command`), `palette::` in `linux/src`, `mobile/app/src` | Tarn: one field, leading `>` lists actions |
| Search open tabs / Switch to Tab | Yes [S11] | Tab Search [S21] | in | all | `crates/app/src/find_tabs.rs`, `find_tabs` in `linux/src`, `mobile/app/src` | |
| Shortcut rebinding | Not found | Not found | partly | Mac, Win, Linux | `crates/browser-core/src/shortcuts.rs:324` (`rebindable`) | iOS and Android take shortcuts from a hardware keyboard (`mobile/app/src/ui/mac/settings.rs:176`) but have no rebinding |

### Little Arc / mini window / peek

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Little Arc: small window for links from other apps | Yes [S9] | Not available [S2] | partly | Mac, Win, Linux, Android | `crates/browser-core/src/prefs.rs:35` (`MINI_WINDOW`), `crates/app/src/link_peek.rs:147` (`open_mini_window`), `mobile/app/src/mini_window.rs` | iPhone: a documented gap (`docs/mobile-plan.md:446`); iPad: iOS hands web links only to an app with Apple's default-browser entitlement, and a second scene needs a scene manifest NSH does not let `nsh.json` set (`docs/port-backlog.md:201`) |
| Peek: preview a link over the page | Yes [S12][S9] | Not available [S2] | partly | Mac, Win, Linux | `crates/app/src/link_peek.rs`, `linux/src/browser/link_peek.rs:43` (`open_link_peek`) | iOS and Android: no link preview yet |

### Boosts, themes and customisation

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Boosts: per-site CSS | Yes [S13] | Not found | in | all | `crates/app/src/site_settings.rs:54`, `mobile/app/src/shell.rs:445` (`site_styles`) | |
| Boosts: per-site JavaScript | Yes, off by default since CVE-2024-45489 [S14] | Not found | in | all | `browser_core::settings::runnable_site_scripts`, `engine::page_scripts::site_script` | Off by default, isolated world (threat model S34); Arc's Boosts are not imported |
| Zap element (hide parts of a page) | Yes [S13] | Not found | in | all | `crates/app/src/zaps.rs:24`, `zaps` in `linux/src`, `mobile/app/src` | |
| Themes, colours, backdrops | Yes [S3] | Not found | in | all | `crates/browser-core/src/theme.rs:184`, `crates/browser-core/src/backdrop.rs:17` | Theme catalog, colour editor, drawn backdrops |
| Start page quick links | Not found | Not found | in | all | `crates/browser-core/src/quick_links.rs`, `mobile/app/src/ui/quick_links.rs:48`, `linux/src/ui.rs` | Not an Arc/Dia comparison point |

### Easels, Notes and Library

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Easels (canvas of clips, notes, live captures) | Yes, ZIP export Oct 2026 [S15] | Not found | partly | all | `crates/browser-core/src/easel.rs`, `crates/app/src/easel.rs`, `nsh-shared/src/easels.rs` | Notes and clips of the visible page per profile (S35); no live clips, no clips of Chromium tabs on macOS |
| Notes | Yes [S15] | Not found | in | all | `crates/browser-core/src/notes.rs:32`, `mobile/app/src/ui/panels.rs:1020` | Per profile; never sync |
| Library (downloads, media, archive, notes in one place) | Yes [S15] | Not found | in | all | `crates/browser-core/src/library.rs:13`, `library` in `linux/src`, `mobile/app/src` | Tarn: tabs, history, bookmarks, Reading List, downloads, notes |
| Screenshot capture | Yes (clips to Easels) [S16] | Not found | in | all | `crates/browser-core/src/capture.rs:12`, `capture::` in every shell | Area, element, full page (`CHANGELOG.md:1390`) |
| Live Calendars in the sidebar | Yes [S17] | Not found | partly | Mac, Linux, iOS, And | `crates/browser-core/src/calendar.rs`, `crates/platform/src/calendar.rs`, `nsh-shared/src/calendar.rs:145`, `linux/src/calendar.rs`, `mobile/ios/src/calendar.rs`, `mobile/android/rust/src/calendar.rs` | Opt-in per profile, from the operating system's calendar only (threat model S36); on a phone on the start page. Windows: a documented gap, its calendar store is for packaged apps only (`docs/windows-plan.md:382`) |

### Media and Picture in Picture

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Auto Picture in Picture when leaving a playing tab | Yes [S15] | PiP video [S24] | partly | Mac, Win, iOS | `crates/browser-core/src/prefs.rs:22`, `crates/app/src/prefs.rs:646`, `mobile/app/src/media.rs:67` | Linux and Android: engine gaps, neither WebKitGTK nor Android System WebView offers Picture in Picture (`docs/nsh-plan.md:421`, `docs/mobile-plan.md:457`) |
| Media mini player in the sidebar | Yes [S15] | Not found | in | all | `crates/browser-core/src/media.rs:73`, `mobile/app/src/media.rs:33` | |
| Google Meet PiP with chat | Yes [S15] | Not found | partly | Mac, Win, Linux, iOS | `browser_core::page_ops::meet_chat_allowed`, `engine::page_scripts::meet_chat_script` | Chat under the mini-player (threat model S37), with the video in Picture in Picture where the engine has it; Linux shows the chat without Picture in Picture video (WebKitGTK gap, `docs/nsh-plan.md:421`); Android: no isolated world on demand (`docs/mobile-plan.md:352`) |

### Sharing and sync

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| End-to-end encrypted sync | Arc Sync, needs Arc account [S9] | Yes, E2E [S26] | in | all | `crates/browser-core/src/sync.rs:29`, `docs/nsh-plan.md:190` | Off by default; passphrase; through a folder the user picks; no Tarn server |
| Account-based cloud sync | Yes [S9] | Yes [S26] | not planned | — | — | No accounts, no Tarn servers (README "privacy promise") |

### AI features

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Ask on Page / chat about the current page | Arc Max, removed Aug 2025 [S18][S19] | Yes [S20] | in (AI, opt-in) | all | `crates/browser-core/src/assistant.rs:83` (`Pill::Page`), `nsh-shared/src/assistant.rs` | |
| ChatGPT in the command bar | Arc Max [S18] | n/a | partly (AI, opt-in) | all | `crates/ai/src/` (claude_api, openai_api, cli, ollama, local), `crates/browser-core/src/palette.rs:249` (Ask Assistant) | The OpenAI API with the user's own key on every client; starting a chat from the address field: not confirmed |
| Chat across tabs (@-mention tabs) | No | Yes [S20] | in (AI, opt-in) | all | `Pill::Tab` in `crates/app`, `linux/src`, `mobile/app/src` | |
| Ask about selected text (explain, rewrite, translate) | No | Yes [S20] | in (AI, opt-in) | all | `crates/browser-core/src/assistant.rs:862` (`BUILT_IN`) | |
| Skills: saved prompts run by `/name` | No | Yes, custom + built-in [S20][S27] | in (AI, opt-in) | all | `crates/browser-core/src/assistant.rs:884` (`slash`), `nsh-shared/src/assistant.rs:452` | Built-ins: Summarize, Explain, Improve Writing, Fix Spelling, Translate |
| Skills Gallery (shared skills) | No | Yes [S27] | not planned | — | not found | Needs a hosted catalog, a new connection (hard rule 8); skills of the user's own exist |
| Chat with browsing history | No | Yes [S20] | in (AI, opt-in) | all | `crates/browser-core/src/ai_features.rs:22` (`AiFeature::History`), `nsh-shared/src/assistant.rs` | Its own switch on top of AI; at most 50 entries the user left in (threat model S38) |
| Memory (assistant remembers preferences) | No | Yes, per profile [S20] | not planned | — | — | Keeps more about the user (rule 9); only as a separate opt-in |
| Saved chats to reopen | No | Not found | in (AI, opt-in) | all | `crates/browser-core/src/assistant.rs:710` (`find_chats`), `nsh-shared/src/assistant.rs:878` (`chats_section`) | |
| Insert an answer into the page | No | Not found | in (AI, opt-in) | all | `nsh-shared/src/assistant.rs:1349`, `linux/src/ui/assistant.rs:77`, `mobile/app/src/ui/assistant.rs:81` | Typed as Insert Snippet types; never on a Lockdown page |
| Tidy Tab Titles (AI renames pinned tabs) | Arc Max [S18] | Not found | in (AI, opt-in) | all | `crates/browser-core/src/cleanup/ai.rs:48`, `crates/ai/src/titles.rs:27` | Its own switch on top of AI; sends hosts and titles of the pinned tabs it renames, with Undo (threat model S38) |
| 5-second link previews (hover-summarise a link) | Arc Max [S18] | Not found | partly (AI, opt-in) | Mac, Win, Linux | `crates/browser-core/src/ai_features.rs:24` (`AiFeature::Summary`), `crates/app/src/link_peek.rs` | Summarise in an open link preview, behind its own switch, sent only on the click (threat model S39); iOS and Android wait for the link preview |
| Agent acts in the browser for the user | No | Limited, via skills [S28] | partly | Mac, Win, Linux | `crates/browser-core/src/agent/mcp.rs:52` | Tarn: an outside agent over local MCP in its own window, off by default (S22/S31); iOS and Android: a documented gap, hard rule 7 allows the agent socket on desktop only (`docs/mobile-plan.md:408`) |
| Connect third-party apps (Google Chat, etc.) | No | Yes [S20] | not planned | — | — | Contacts new parties with the user's accounts |

### Mobile (Arc Search)

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Browse for Me (AI reads several pages, builds one) | Arc Search [S29][S30] | No mobile app found [S28] | missing | — | not found | Needs a search provider and an AI provider: opt-in with the user's own provider only |
| Pinch to Summarize | Arc Search [S31] | — | partly (AI, opt-in) | iOS, And | `crates/browser-core/src/gesture.rs:126` (`PINCH_EVENT`), `Chat::offer_page` | A pinch-in on a page zoomed all the way out attaches it with Summarize ready; Send sends it. macOS, Windows and Linux: no trackpad pinch yet |
| Call Arc (voice query) | Arc Search [S29] | — | partly (AI, opt-in) | Mac, iOS | `crates/browser-core/src/voice.rs:56`, `crates/engine/src/listen.rs` | Recognised on the device only (threat model S41). Linux: a documented gap, no on-device recogniser (`docs/nsh-plan.md` §6); Windows: no offline recogniser yet (SAPI dictation); Android: needs `RECORD_AUDIO`, which waits for a maintainer's decision (`docs/port-backlog.md:224`) |
| Ad, tracker, pop-up and cookie-banner blocking on mobile | Arc Search [S32] | — | in | iOS, And (and desktop) | Shield, `mobile/app/src/filters.rs` | |
| Blocked-count transparency | Arc Search [S33] | — | in | all | Shield card, `crates/browser-core/src/shield_card.rs` | |
| Reader mode | Arc Search [S32]; desktop beta removed Jun 2024 [S32b] | Not found | in | all | `crates/app/src/reader.rs:52`, `docs/mobile-plan.md:198` | With Read Aloud |
| Auto-archive old tabs on mobile | Arc Search, 1 day [S6] | — | in | iOS, And (and desktop) | `mobile/app/src/features.rs:92` | |

### Privacy and blocking

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Built-in ad blocker on desktop | Not found | Yes, on by default [S26] | in | all | `crates/shield/` | |
| Per-site protection levels incl. JS-off Lockdown | Not found | Not found | in | all | `crates/shield/`, README "Shield" | |
| Malware/phishing warning page | Not found | Not found (Chromium Safe Browsing likely, not cited) | in | all | `docs/filter-lists.md:34` | Lists signed and updated daily |
| Works without an account | No, Arc account for sync [S9] | Not confirmed | in | all | README "privacy promise" | |

### Import and migration from Arc

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Import Arc history and bookmarks | — | Yes [S10] | desktop | Mac, Win | `crates/import/src/lib.rs:42` (`Browser::Arc`) | Arc never ran on Linux; iOS and Android cannot read another app's data (`docs/mobile-plan.md:464`) |
| Import Arc spaces, pinned tabs, folders, Favorites | — | Yes [S10] | desktop | Mac, Win | `crates/import/src/arc.rs`, `browser_core::import::import_sidebar` | Favorites become tiles of each imported space |
| Import Arc unpinned tabs | — | Yes, 1.57 [S22] | desktop | Mac, Win | `crates/import/src/arc.rs` (`Space::open`) | Open tabs of their space |
| Import Air Traffic Control routes | — | As Link Rules [S1] | desktop | Mac, Win | `crates/import/src/arc.rs` (`StorableLinkRouting.json`), `browser_core::routing::imported_pattern` | Only rules for a bare host to a space; Tarn routes by host |
| Import Easels, Notes, Boosts | — | Not found | missing | — | not found | Arc exports some data [S34]; Notes live on Arc's servers and in a local folder whose format is not documented |

### Keyboard shortcuts and developer mode

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Shortcut for nearly every action, listed in a sheet | Command bar actions [S11] | Not found | in | all | `crates/browser-core/src/shortcuts.rs:220` (`bindings`); ⌘/ sheet in README; `mobile/app/src/ui/mac/settings.rs:176` | iOS and Android with a hardware keyboard |
| Developer Mode (URL-bar dev info, JSON formatter, hotkey) | Yes [S9][S35] | Not found | partly | Mac, Win, Linux | `crates/devkit/src/` (JSON viewer, responsive sizes, local servers), `mobile/app/src/ui/panels.rs:1869`, `mobile/app/src/features.rs:912` (Measure) | iOS and Android have the Web Inspector switch, the Developer profile and Measure, but no JSON viewer or local-server list |
| Inspector docked beside the page | DevTools (Chromium) | DevTools | partly | Mac, Linux | `docs/port-backlog.md:270` | Windows opens DevTools in a window of its own; Linux docks it from the inspector's own toolbar, but Move Inspector to Other Side is not in the command palette, a WebKitGTK gap (`docs/nsh-plan.md:469`); iOS and Android inspect from a connected computer |

## 3. Most valuable of what is left

1. **Link peek on iOS and Android** — medium: a sheet with a second web view in `mobile/app` over the engine hooks both clients already have; it also brings Summarise in a link preview (threat model S39) to them.
2. **Browse for Me** — large: multi-page fetch plus synthesis; only with the user's own AI provider and search engine, off by default, never through a Tarn server.
3. **OpenAI API provider** — medium: a provider in `crates/ai` with the user's own key in the platform secret store, as hard rule 8's exception bounds it.
4. **Developer Mode on iOS and Android** — small to medium: the JSON viewer and local-server list from `crates/devkit` in `mobile/app`.
5. **Shortcut rebinding on iOS and Android** — small: the editor the desktop has, over `browser_core::shortcuts`, for hardware keyboards.
6. **Ask by voice on Windows** — medium: an offline recogniser behind `engine::listen`.
7. **Pinch to summarise on desktop** — small, if the trackpad reports a pinch past the page's minimum zoom.

Per-site JavaScript and the calendar are built. Live Folders from GitHub or Linear would contact them with the user's account (hard rule 8), so they are not planned without a maintainer's exception.

## 4. What Tarn does that Arc and Dia do not (from code)

- Five native clients from one Rust core, including Linux and Android; Arc never shipped Linux, Dia is Mac/Windows [S28][S20].
- Per-site Shield levels up to Lockdown (no JavaScript, no site data), HTTPS-only at Strict, local-network protection, signed daily filter lists, warning pages (`crates/shield/`).
- No accounts, no telemetry; every connection the browser makes listed in `PRIVACY.md`.
- Sync through a folder the user picks, encrypted with their passphrase, no vendor server (`crates/browser-core/src/sync.rs:29`).
- AI with the user's own provider, including fully local Ollama and Apple's on-device model; off by default (`crates/ai/src/`, `crates/engine/src/foundation_models.swift`).
- Local agent control over MCP in a throwaway window with per-site approval (`crates/browser-core/src/agent/mcp.rs:52`).
- Clean Up: local sorting of loose tabs into groups with Undo, optional AI grouping (`crates/browser-core/src/cleanup.rs:110`, `crates/ai/src/grouping.rs:27`).
- Bookmarks (Arc has none [S36]), Reading List, snippets, per-site dark mode, translation on macOS, iOS and Android (`crates/app/src/translate.rs`, `mobile/app/src/translate.rs`), Read Aloud on every client, calculator and units in the command field (`crates/browser-core/src/palette.rs:33`), tab tear-off, Ctrl-Tab switcher, QR codes.
- Space sharing as a file that needs no server (`crates/browser-core/src/space_share.rs:68`).

## Sources

- [S1] https://arc.net/ (A farewell to Arc)
- [S2] https://resources.arc.net/hc/en-us/articles/44413577819159-Arc-Sunset-Frequently-Asked-Questions
- [S3] https://www.slashgear.com/1634601/best-arc-browser-features/ ; https://www.wikipedia.org/wiki/Arc_(browser)
- [S4] https://resources.arc.net/hc/en-us/sections/19211839689111-Organize
- [S5] https://resources.arc.net/hc/en-us/articles/20498463803799-Arc-for-macOS-2021-Release-Notes
- [S6] https://resources.arc.net/hc/en-us/articles/22513842649623-Arc-for-Windows-2023-2026-Release-Notes ; https://arc.net/search
- [S7] https://resources.arc.net/hc/en-us/articles/20498377604887-Arc-for-macOS-2023-Release-Notes
- [S8] https://techcrunch.com/2023/10/27/startup-browser-maker-arc-now-lets-you-share-spaces-folders-and-split-views-with-non-arc-users/
- [S9] https://resources.arc.net/hc/en-us/articles/20498293324823-Arc-for-macOS-2024-2026-Release-Notes ; https://resources.arc.net/hc/en-us/articles/22513842649623-Arc-for-Windows-2023-2026-Release-Notes
- [S10] https://resources.arc.net/hc/en-us/articles/44413129117591-Move-from-Arc-to-Dia
- [S11] https://start.arc.net/command-bar-actions
- [S12] https://tidbits.com/2023/07/27/innovative-web-browser-arc-reaches-1-0-release/
- [S13] https://start.arc.net/paint-the-internet-with-boosts ; https://resources.arc.net/hc/en-us/articles/20498417809815-Arc-for-macOS-2022-Release-Notes
- [S14] https://resources.arc.net/hc/en-us/articles/26681118599191-How-do-you-disable-Boosts ; https://arc.net/blog/CVE-2024-45489-incident-response
- [S15] https://resources.arc.net/hc/en-us/articles/20498377604887-Arc-for-macOS-2023-Release-Notes ; https://resources.arc.net/hc/en-us/articles/20498293324823-Arc-for-macOS-2024-2026-Release-Notes
- [S16] https://www.hackdesign.org/toolkit/arc-browser/
- [S17] https://resources.arc.net/hc/en-us/articles/24158102740631-Live-Calendars
- [S18] https://arc.net/max ; https://tidbits.com/2023/10/06/arc-web-browser-introduces-focused-ai-features/
- [S19] https://www.issoh.co.jp/md/column/2265 (Ask on Page removed in 1.110.0; single source)
- [S20] https://www.diabrowser.com/changelog ; https://www.igeeksblog.com/dia-ai-browser-mac-launch/
- [S21] https://www.diabrowser.com/changelog (Tabs pane, Tab Search, Back to Pinned, Arc-style pinned tabs)
- [S22] https://www.diabrowser.com/release-notes/1-57-find-your-flow
- [S23] https://www.diabrowser.com/release-notes/1-18-1-your-setup-your-way
- [S24] https://www.diabrowser.com/plans
- [S25] https://www.diabrowser.com/students
- [S26] https://www.diabrowser.com/security
- [S27] https://www.diabrowser.com/updates/0-43-0
- [S28] https://techcrunch.com/2025/06/11/the-browser-company-launches-its-ai-first-browser-dia-in-beta ; https://9to5mac.com/2025/10/08/dia-the-browser-companys-ai-powered-browser-is-now-generally-available-on-macos/
- [S29] https://apps.apple.com/us/app/arc-search-modern-ai-browser/id6472513080
- [S30] https://techcrunch.com/2024/01/28/arcs-new-iphone-browser-wants-to-be-your-search-companion
- [S31] https://techcrunch.com/2024/02/23/arc-browsers-new-ai-powered-pinch-to-summarize-feature-is-clever-but-often-miss-the-mark/
- [S32] https://arc.net/search ; [S32b] https://resources.arc.net/hc/en-us/articles/20498293324823-Arc-for-macOS-2024-2026-Release-Notes
- [S33] https://resources.arc.net/hc/en-us/articles/23528454620311-Arc-Search-for-iOS-Release-Notes
- [S34] https://resources.arc.net/hc/en-us/articles/25583851606039-How-Do-I-Export-My-Data-from-Arc
- [S35] https://arc.net/developers
- [S36] https://resources.arc.net/hc/en-us/articles/19400407903767-Where-are-Bookmarks

Caveats: Arc/Dia claims come from search-result summaries of these pages, not full reads of each; Dia's mobile status and some Dia defaults were inconsistent across sources. "Not found" means not found in the sources or code searched, not proof of absence.

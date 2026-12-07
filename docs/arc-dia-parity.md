# Feature parity: Tarn vs Arc and Dia

Researched on 2026-12-05 against `main` and the redesign and UX work pending that day (space dots, quick links, blank-tab reuse, the history list, the HTTPS page, Liquid Glass text, the Tarn backdrop). Evidence paths are relative to the repository root. Arc and Dia come from public sources only, cited per row (sources at the end).

Tarn status: **in** = all five clients · **desktop** = macOS and Windows only · **partly** = some clients or only part of the feature (the gap is named) · **missing** = not found in code · **not planned** = Tarn deliberately differs (AGENTS.md rule 9, PRIVACY.md: needs Tarn-run servers, accounts, or cloud AI or data retention on by default).
AI rows marked **(AI, opt-in)** exist in Tarn only behind the AI switch, off by default, with the user's own provider (Claude API key, the Claude Code or Codex CLI on desktop, Ollama on desktop, Apple's on-device model on macOS and iOS: `PRIVACY.md:94`, `crates/ai/src/`).

Context: Arc stops working on 22 Dec 2026 and gets no new features since May 2025 [S1][S2]; Dia is Mac-first, with a Windows build [S20].

Client names below: Mac, Win, Linux, iOS, And. "Mobile Mac layout" is the tablet layout with the desktop sidebar in `mobile/app/src/ui/mac/`.

## Decision list

What Tarn lacks against Arc and Dia, numbered so items can be picked. None of these is scheduled
yet; the choice is made after the current redesign and UX change has merged. 🔒 marks an item
that could reveal something about the user, so it may only come as an opt-in (AGENTS.md rule 9).

### Missing

| # | Feature | Note |
|---|---|---|
| 1 | Import Arc's unpinned tabs | Built on macOS and Windows, where Arc ran: open tabs of their space |
| 2 | Import Arc's Air Traffic Control routes | Built on macOS and Windows: rules for a bare host to a space |
| 3 | Import Arc's Easels, Notes and Boosts | Arc exports only part of this data |
| 4 | Auto-archive old tabs on iOS and Android | Desktop and Linux have it |
| 5 | Boosts: the user's own JavaScript per site | Bounded by threat model S34; extensions cover part of it |
| 6 | Easels: a canvas of clips and notes | Built on every client: notes and clips per profile; live clips not yet |
| 7 | Live calendar in the sidebar | 🔒 From the operating system's calendar only (threat model S36); macOS code waits for the calendars entitlement |
| 8 | Google Meet Picture in Picture with chat | |
| 9 | AI chat about browsing history | 🔒 Sends history to the AI provider |
| 10 | Tidy tab titles (AI renames pinned tabs) | Renaming by hand exists |
| 11 | Five-second link previews (AI summary of a link) | 🔒 Arc's comes on hover; Tarn's only on a gesture and sends on Summarise (threat model S39) |
| 12 | Browse for Me (AI reads several pages into one) | 🔒 Only with the user's own AI and search provider |
| 13 | Voice question ("Call Arc") | |
| 14 | Arc's Favorites imported as tiles | Built on macOS and Windows: tiles of each imported space |

### Partly

| # | Feature | What is missing |
|---|---|---|
| 15 | Favorites (tiles above the tabs) | Tablet Mac layout on iOS and Android |
| 16 | Auto-archive and Archived Tabs | iOS and Android (same work as 4) |
| 17 | Rename a tab | Phone layouts |
| 18 | Tab hover previews | Tablet Mac layout on iOS and Android |
| 19 | Live Folders | Filled from a feed address only; no GitHub or Linear sign-in |
| 20 | Rebinding shortcuts | iOS and Android |
| 21 | Little Arc (small window for links from other apps) | iPhone (documented gap) and iPad |
| 22 | Peek (preview a link over the page) | iOS and Android |
| 23 | Picture in Picture that starts by itself | iOS; Linux and Android are engine gaps |
| 24 | ChatGPT in the command bar | No OpenAI API provider yet (`AGENTS.md` hard rule 8 exception) |
| 25 | Saved AI chats | Linux, iOS and Android |
| 26 | Agent that browses for the user | iOS and Android |
| 27 | Pinch to summarise | macOS, Windows and Linux (iOS and Android have it) |
| 28 | A shortcut for nearly everything, with a list | iOS and Android (touch) |
| 29 | Developer Mode (dev info, JSON viewer) | iOS and Android |
| 30 | Web Inspector docked beside the page | Windows opens a separate window; Linux lacks the commands |
| 31 | Insert an AI answer into the page | Linux, iOS and Android |
| 32 | Import Arc history and bookmarks | macOS and Windows only (Arc never ran on Linux) |
| 33 | Import Arc spaces, pinned tabs and folders | macOS and Windows only |

### Not done for privacy

| # | Feature | Why |
|---|---|---|
| 34 | Share a space as a hosted link | Needs a Tarn-run server (hard rule 8) |
| 35 | Sync through an account | No accounts or Tarn servers; folder sync exists instead |
| 36 | Assistant memory of the user's preferences | Keeps more about the user; only as its own opt-in |
| 37 | Connecting other apps (Google Chat and others) | Contacts new parties with the user's accounts |
| 38 | Skills gallery (shared AI prompts) | Needs a hosted catalog, a new connection (hard rule 8); skills of the user's own exist |

## 1. Summary

| Tarn status | Rows |
|---|---|
| in (all five clients) | 35 (2 of them only on pending branches: space dots, quick links) |
| desktop (macOS/Windows only) | 6 |
| partly | 15 |
| missing | 10 |
| not planned (deliberate privacy difference) | 5 |
| **Total rows** | **71** |

Counts are the rows of section 2, counted from the table by script; AI rows count under their status (in, partly, desktop). Section 4 lists what Tarn has and they don't; it is not counted.

## 2. Grouped tables

### Sidebar and tabs

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Vertical tab sidebar | Yes [S3] | Yes, optional; Arc import switches it on [S21] | in | all | `crates/browser-core/src/sidebar.rs:18`, `mobile/app/src/ui/mac/sidebar.rs` | Phones use the Gestures or Touch layout with a tab deck instead (rule 5 adaptation) |
| Tabs on top | No (not found) | Yes [S21] | in | all | `crates/app/src/tab_strip.rs`, `tab_strip` in `linux/src`, `mobile/app/src` | |
| Favorites (icon tiles above the tabs) | Yes, shared across spaces [S4] | Icon-only pinned tabs [S21] | partly | Mac, Win, Linux; not iOS/And | `crates/browser-core/src/tabs.rs` (`tile_columns`), `docs/port-backlog.md:1002` | iOS/Android Mac layout lacks the tile grid (backlog). Whether tiles are shared across spaces as in Arc: not confirmed |
| Pinned tabs that remember their page ("Back to Pinned") | Yes [S4] | Yes [S21] | in | all | `Set Pinned URL` in `CHANGELOG.md:1402`; `pinned_url` hits in all three shells | |
| Folders in the sidebar, nested | Yes [S4] | Nested Tab Groups, 8 levels [S22] | in | all | `crates/import/src/arc.rs:17` (nested import), `folder` in `linux/src`, `mobile/app/src` | Folder and group icons backlog `docs/port-backlog.md:966` |
| Auto-archive unused tabs + Archived Tabs | Yes, 12 h to 30 days [S5][S6] | Not found | partly | Mac, Win, Linux | `crates/browser-core/src/cleanup.rs:110`, `docs/port-backlog.md:982` ("archives tabs unused for longer than Settings › Browsing › Tabs allows") | iOS/Android: no archive found in `mobile/` |
| Rename a tab | Yes [S9] | Not found | partly | Mac, Win, Linux; mobile Mac layout only | `mobile/app/src/ui/mac/sidebar.rs:800` (`rename_field`) | Phone layouts: not found |
| Tab hover previews | Not found | Yes [S23] | partly | Mac, Win, Linux | `crates/app/src/hover_card.rs:133`, `docs/port-backlog.md:515` | iOS/Android Mac layout: open backlog |
| Live Folders (auto-filled folder) | Yes, GitHub PRs [S4] | Live Groups [S10] | partly | all (mobile in Mac layout) | `crates/browser-core/src/live_folder.rs:40`, `mobile/app/src/ui/mac/sidebar.rs:397` | Tarn fills from a feed address, no GitHub/Linear sign-in integration |
| Space switcher icons at the sidebar's foot | Yes [S3] | n/a | in (pending branch) | all | `pr/space-dots` e2731ffc touches `crates/app`, `linux/src`, `mobile/app`, `nsh-shared` | Not on main yet |

### Spaces and profiles

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Spaces with own name, colour, icon, theme | Yes [S3] | No; each Arc space becomes a profile [S10] | in | all | `crates/app/src/spaces.rs`, `crates/browser-core/src/space_card.rs` | Custom hex colour is partly: Mac/Win only (`docs/port-backlog.md:485`) |
| Profiles (separate cookies and logins) tied to spaces | Yes [S4] | Yes [S10] | in | all | `crates/browser-core/src/profiles.rs:15` | |
| Air Traffic Control: route hosts to a space | Yes [S7] | Link Rules, partial [S1][S2] | in | all | `crates/browser-core/src/routing.rs:9`, `mobile/app/src/features.rs:444` | Rule editor UI on mobile: not confirmed; private space never receives routed tabs |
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
| Shortcut rebinding | Not found | Not found | partly | Mac, Win, Linux | `crates/browser-core/src/shortcuts.rs:77` | Mobile: "Not on mobile: shortcut rebinding" (`docs/mobile-plan.md:614`) |

### Little Arc / mini window / peek

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Little Arc: small window for links from other apps | Yes [S9] | Not available [S2] | partly | Mac, Win, Linux, Android | `crates/browser-core/src/prefs.rs:35` (`MINI_WINDOW`), `crates/app/src/link_peek.rs:137`, `mobile/app/src/mini_window.rs`, `docs/port-backlog.md:351` | iOS: iPad pending, iPhone is a documented gap |
| Peek: preview a link over the page | Yes [S12][S9] | Not available [S2] | partly | Mac, Win, Linux | `crates/app/src/link_peek.rs`, `linux/src/browser/link_peek.rs:36` | iOS/Android: "Not on mobile: ... live peek" (`docs/mobile-plan.md:614`) |

### Boosts, themes and customisation

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Boosts: per-site CSS | Yes [S13] | Not found | in | all | `crates/app/src/site_settings.rs:54`, `mobile/app/src/features.rs:553` | |
| Boosts: per-site JavaScript | Yes, off by default since CVE-2024-45489 [S14] | Not found | in | all | `browser_core::settings::runnable_site_scripts`, `engine::page_scripts::site_script` | Off by default, isolated world (threat model S34); Arc's Boosts are not imported |
| Zap element (hide parts of a page) | Yes [S13] | Not found | in | all | `crates/app/src/zaps.rs:24`, `zaps` in `linux/src`, `mobile/app/src` | |
| Themes, colours, backdrops | Yes [S3] | Not found | in | all | `crates/browser-core/src/theme.rs:184`, `crates/browser-core/src/backdrop.rs:17` | Theme catalog, colour editor; `pr/tarn-backdrop` adds a drawn backdrop |
| Start page quick links | Not found | Not found | in (pending branch) | all | `pr/quick-links` 9fc153b5 touches app, linux, mobile, nsh-shared | Not on main yet; not an Arc/Dia comparison point |

### Easels, Notes and Library

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Easels (canvas of clips, notes, live captures) | Yes, ZIP export Oct 2026 [S15] | Not found | in | all | `crates/browser-core/src/easel.rs`, `crates/app/src/easel.rs`, `nsh-shared/src/easels.rs` | Notes and clips of the visible page per profile (S35); no live clips, no clips of Chromium tabs on macOS |
| Notes | Yes [S15] | Not found | in | all | `crates/browser-core/src/notes.rs:32`, `mobile/app/src/ui/panels.rs:1020` | Per profile; never sync |
| Library (downloads, media, archive, notes in one place) | Yes [S15] | Not found | in | all | `crates/browser-core/src/library.rs:13`, `library` in `linux/src`, `mobile/app/src` | Tarn: tabs, history, bookmarks, Reading List, downloads, notes |
| Screenshot capture | Yes (clips to Easels) [S16] | Not found | in | all | `crates/browser-core/src/capture.rs:12`, `capture::` in every shell | Area, element, full page (`CHANGELOG.md:1141`) |
| Live Calendars in the sidebar | Yes [S17] | Not found | missing | — | `crates/browser-core/src/calendar.rs`, `crates/platform/src/calendar.rs` | Opt-in per profile, from the operating system's calendar only (threat model S36); the macOS code is not offered until a maintainer adds the calendars entitlement; Windows gap |

### Media and Picture in Picture

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Auto Picture in Picture when leaving a playing tab | Yes [S15] | PiP video [S24] | partly | Mac, Win | `crates/browser-core/src/prefs.rs:22`, `crates/app/src/mini_player.rs:136`, `docs/port-backlog.md:655` | Linux and Android: engine gaps (`docs/nsh-plan.md:360`, `docs/mobile-plan.md:402`); iOS: backlog |
| Media mini player in the sidebar | Yes [S15] | Not found | in | all | `crates/browser-core/src/media.rs:73`, `mobile/app/src/media.rs:33` | |
| Google Meet PiP with chat | Yes [S15] | Not found | partly | Mac, Win, Linux, iOS | `browser_core::page_ops::meet_chat_allowed`, `engine::page_scripts::meet_chat_script` | Chat under the mini-player, video by Auto Picture in Picture (threat model S37); Android: no isolated world on demand |

### Sharing and sync

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| End-to-end encrypted sync | Arc Sync, needs Arc account [S9] | Yes, E2E [S26] | in | all | `crates/browser-core/src/sync.rs:29`, `docs/nsh-plan.md:188` | Off by default; passphrase; through a folder the user picks; no Tarn server |
| Account-based cloud sync | Yes [S9] | Yes [S26] | not planned | — | — | No accounts, no Tarn servers (README "privacy promise") |

### AI features

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Ask on Page / chat about the current page | Arc Max, removed Aug 2025 [S18][S19] | Yes [S20] | in (AI, opt-in) | all | `crates/browser-core/src/assistant.rs:77` (`Pill::Page`), `nsh-shared/src/assistant.rs` | |
| ChatGPT in the command bar | Arc Max [S18] | n/a | partly (AI, opt-in) | all | `crates/ai/src/` (claude_api, cli, ollama, local) | No OpenAI API provider yet (the Codex CLI reaches OpenAI); starting a chat from the address field: not confirmed |
| Chat across tabs (@-mention tabs) | No | Yes [S20] | in (AI, opt-in) | all | `Pill::Tab` in `crates/app`, `linux/src`, `mobile/app/src` | |
| Ask about selected text (explain, rewrite, translate) | No | Yes [S20] | in (AI, opt-in) | all | `crates/browser-core/src/assistant.rs:739` (`BUILT_IN`) | |
| Skills: saved prompts run by `/name` | No | Yes, custom + built-in [S20][S27] | in (AI, opt-in) | all | `crates/browser-core/src/assistant.rs:758` (`slash`), `nsh-shared/src/assistant.rs:593` | Built-ins: Summarize, Explain, Improve Writing, Fix Spelling, Translate |
| Skills Gallery (shared skills) | No | Yes [S27] | not planned | — | not found | Needs a hosted catalog, a new connection (hard rule 8); skills of the user's own exist |
| Chat with browsing history | No | Yes [S20] | missing | — | no history pill in `assistant.rs:77` | Would send history to the provider: needs its own opt-in |
| Memory (assistant remembers preferences) | No | Yes, per profile [S20] | not planned | — | — | Keeps more about the user (rule 9); only as a separate opt-in |
| Saved chats to reopen | No | Not found | partly (AI, opt-in) | Mac, Win | `crates/browser-core/src/assistant.rs:597` (`find_chats`), `CHANGELOG.md:1055` | `find_chats`/`chat_title` not found in `linux/` or `mobile/` |
| Insert an answer into the page | No | Not found | desktop (AI, opt-in) | Mac, Win | `docs/port-backlog.md:721` | Linux/iOS/Android: open backlog |
| Tidy Tab Titles (AI renames pinned tabs) | Arc Max [S18] | Not found | missing | — | not found | Local rename exists; no AI |
| 5-second link previews (hover-summarise a link) | Arc Max [S18] | Not found | missing | — | not found | Arc's comes on hover; Tarn's only on a gesture, sent on Summarise, opt-in (threat model S39) |
| Agent acts in the browser for the user | No | Limited, via skills [S28] | partly | Mac, Win, Linux | `crates/browser-core/src/agent/mcp.rs:51`, `docs/port-backlog.md:705` | Tarn: an outside agent over local MCP in its own window, off by default (S22/S31); iOS/Android gaps |
| Connect third-party apps (Google Chat, etc.) | No | Yes [S20] | not planned | — | — | Contacts new parties with the user's accounts |

### Mobile (Arc Search)

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Browse for Me (AI reads several pages, builds one) | Arc Search [S29][S30] | No mobile app found [S28] | missing | — | not found | Needs a search provider and an AI provider: opt-in with the user's own provider only |
| Pinch to Summarize | Arc Search [S31] | — | in (AI, opt-in) | iOS, And | `browser_core::gesture::summarises`, `Chat::offer_page` | A pinch-in on a page zoomed all the way out attaches it with Summarize ready; Send sends it |
| Call Arc (voice query) | Arc Search [S29] | — | missing | — | not found | |
| Ad, tracker, pop-up and cookie-banner blocking on mobile | Arc Search [S32] | — | in | iOS, And (and desktop) | Shield, `mobile/app/src/filters.rs` | |
| Blocked-count transparency | Arc Search [S33] | — | in | all | Shield card, `crates/browser-core/src/shield_card.rs` | |
| Reader mode | Arc Search [S32]; desktop beta removed Jun 2024 [S32b] | Not found | in | all | `crates/app/src/reader.rs:52`, `docs/mobile-plan.md:605` | With Read Aloud |
| Auto-archive old tabs on mobile | Arc Search, 1 day [S6] | — | missing | — | no archive found in `mobile/` | Desktop and Linux have it |

### Privacy and blocking

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Built-in ad blocker on desktop | Not found | Yes, on by default [S26] | in | all | `crates/shield/` | |
| Per-site protection levels incl. JS-off Lockdown | Not found | Not found | in | all | `crates/shield/`, README "Shield" | |
| Malware/phishing warning page | Not found | Not found (Chromium Safe Browsing likely, not cited) | in | all | `docs/port-backlog.md:376` | Lists signed and updated daily |
| Works without an account | No, Arc account for sync [S9] | Not confirmed | in | all | README "privacy promise" | |

### Import and migration from Arc

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Import Arc history and bookmarks | — | Yes [S10] | desktop | Mac, Win | `crates/import/src/lib.rs:42` (`Browser::Arc`) | Arc never ran on Linux; mobile has no import |
| Import Arc spaces, pinned tabs, folders, Favorites | — | Yes [S10] | desktop | Mac, Win | `crates/import/src/arc.rs`, `browser_core::import::import_sidebar` | Favorites become tiles of each imported space |
| Import Arc unpinned tabs | — | Yes, 1.57 [S22] | desktop | Mac, Win | `crates/import/src/arc.rs` (`Space::open`) | Open tabs of their space |
| Import Air Traffic Control routes | — | As Link Rules [S1] | desktop | Mac, Win | `crates/import/src/arc.rs` (`StorableLinkRouting.json`), `browser_core::routing::imported_pattern` | Only rules for a bare host to a space; Tarn routes by host |
| Import Easels, Notes, Boosts | — | Not found | missing | — | not found | Arc exports some data [S34]; Notes live on Arc's servers and in a local folder whose format is not documented |

### Keyboard shortcuts and developer mode

| Feature | Arc | Dia | Tarn status | Tarn clients | Evidence | Notes |
|---|---|---|---|---|---|---|
| Shortcut for nearly every action, listed in a sheet | Command bar actions [S11] | Not found | partly | Mac, Win, Linux | `crates/browser-core/src/shortcuts.rs:77`; ⌘/ sheet in README | Mobile has no shortcuts (touch) |
| Developer Mode (URL-bar dev info, JSON formatter, hotkey) | Yes [S9][S35] | Not found | partly | Mac, Win, Linux | `docs/port-backlog.md:863` (devkit, JSON viewer, responsive sizes, local servers) | iOS/Android: open backlog |
| Inspector docked beside the page | DevTools (Chromium) | DevTools | partly | Mac (Chromium tabs) | `docs/port-backlog.md:573` | Windows still opens a separate window; Linux lacks the commands |

## 3. Most valuable missing features (top 10)

1. **Arc import completeness: unpinned tabs and Air Traffic Control routes** — built on macOS and Windows (`crates/import/src/arc.rs`, `browser_core::routing::imported_pattern`); Arc's Notes stay out, since their local format is not documented.
2. **Auto-archive on iOS and Android** — small to medium: `browser_core::cleanup` already decides; wire the setting and an Archived Tabs list into `mobile/app`; no privacy issue.
3. **Link peek on iOS and Android** — medium: a sheet with a second web view in `mobile/app` plus engine hooks; no privacy issue.
4. **Auto Picture in Picture on iOS** — small to medium: the `pictureInPicture` command in `mobile/ios` (backlog `:655`); Linux and Android stay engine gaps.
5. **Easels / a clip board for captures and notes** — built on every client (`browser_core::easel`, `store` `easels`, `nsh-shared::easels`); live clips are not built.
6. **Chat with browsing history** — medium in `browser-core::assistant` (a History pill); must be its own opt-in on top of AI, since it sends history to the provider (rule 9).
7. **Saved assistant chats on Linux, iOS and Android** — small: `find_chats`/`chat_title` exist in core, only NSH wiring is missing; local data.
8. **Hover previews and the tile grid on the mobile Mac layout** — small: backlog `:515` and `:1002`; no privacy issue.
9. **Tidy Tab Titles / 5-second link previews** — small (titles) to medium (previews); opt-in only: a preview loads on a gesture and is sent to the model only on Summarise (threat model S39).
10. **Browse for Me** — large: multi-page fetch plus synthesis; only with the user's own AI provider and search engine, off by default, never through a Tarn server.

Per-site JavaScript Boosts and Live Calendars are left out of the top 10: both open a new surface, bounded by threat model S34 and S36.

## 4. What Tarn does that Arc and Dia do not (from code)

- Five native clients from one Rust core, including Linux and Android; Arc never shipped Linux, Dia is Mac/Windows [S28][S20].
- Per-site Shield levels up to Lockdown (no JavaScript, no site data), HTTPS-only at Strict, local-network protection, signed daily filter lists, warning pages (`crates/shield/`).
- No accounts, no telemetry; every connection the browser makes listed in `PRIVACY.md`.
- Sync through a folder the user picks, encrypted with their passphrase, no vendor server (`crates/browser-core/src/sync.rs:29`).
- AI with the user's own provider, including fully local Ollama and Apple's on-device model; off by default (`crates/ai/src/`, `crates/engine/src/foundation_models.swift`).
- Local agent control over MCP in a throwaway window with per-site approval (`crates/browser-core/src/agent/mcp.rs:51`).
- Clean Up: local sorting of loose tabs into groups with Undo, optional AI grouping (`crates/browser-core/src/cleanup.rs:110`, `crates/ai/src/grouping.rs:27`).
- Bookmarks (Arc has none [S36]), Reading List, snippets, per-site dark mode, translation on Mac (`crates/app/src/translate.rs`), Read Aloud on every client, calculator and units in the command field (`crates/browser-core/src/palette.rs:33`), tab tear-off, Ctrl-Tab switcher, QR codes.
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

<div align="center">

<img src="docs/media/icon.png" width="112" alt="" />

# Tarn

**An open-source, keyboard-first browser with built-in tracker and ad blocking.**

No telemetry, no accounts, profiles kept fully apart. Written in Rust, native on macOS, Windows,
Linux, iOS and Android.

**[Download](https://tarnbrowser.com/download)** · **[Nightly](https://github.com/Quavon-dev/tarn-browser/releases/tag/nightly)** · **[Contribute](CONTRIBUTING.md)**

[![CI](https://github.com/Quavon-dev/tarn-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/Quavon-dev/tarn-browser/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Quavon-dev/tarn-browser/badge)](https://scorecard.dev/viewer/?uri=github.com/Quavon-dev/tarn-browser)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/16772/badge)](https://www.bestpractices.dev/projects/16772)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux%20%C2%B7%20iOS%20%C2%B7%20Android-1f75b0.svg)

<table>
  <tr>
    <td width="50%"><picture>
      <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-solid-light.png" />
      <img src="docs/media/hero-solid.png" alt="Tarn on macOS in the Solid style: vertical tabs in the sidebar beside a page, with the address field and Shield badge above them" width="100%" />
    </picture></td>
    <td width="50%"><picture>
      <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-light.png" />
      <img src="docs/media/hero.png" alt="Tarn on macOS in the Liquid Glass style: vertical tabs in the sidebar beside a page, with the address field and Shield badge above them" width="100%" />
    </picture></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Solid</b></sub></td>
    <td align="center"><sub><b>Liquid Glass</b></sub></td>
  </tr>
</table>

</div>

<table>
  <tr>
    <td width="33%" valign="top"><b>Private by default</b><br />Trackers and ads blocked out of the box. Anything that could reveal something about you is off until you turn it on.</td>
    <td width="33%" valign="top"><b>Keyboard first</b><br />One field for addresses, search, tabs and actions, and a shortcut for nearly everything.</td>
    <td width="33%" valign="top"><b>Native on five platforms</b><br />Each platform's own engine, one shared Rust core, the same protection everywhere.</td>
  </tr>
</table>

> [!NOTE]
> **Pre-1.0:** features, settings and stored data can change between releases.
> **Coming from Arc?** Tarn imports its spaces with their pinned and open tabs and folders, Favorites as tiles and Air Traffic Control rules: [move from Arc](https://tarnbrowser.com/guides/move-from-arc).


## Screenshots

<sub>Each pair shows the Solid style on the left and Liquid Glass on the right.</sub>

<table>
  <tr>
    <td width="50%"><img src="docs/media/address-bar-solid.png" alt="The address field suggesting a search and open tabs to switch to, in the Solid style" /></td>
    <td width="50%"><img src="docs/media/address-bar.png" alt="The address field suggesting a search and open tabs to switch to, in the Liquid Glass style" /></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub><b>One field</b> · addresses, search and Switch to Tab</sub></td>
  </tr>
  <tr>
    <td><img src="docs/media/command-bar-solid.png" alt="App actions with their shortcuts listed in the command bar, in the Solid style" /></td>
    <td><img src="docs/media/command-bar.png" alt="App actions with their shortcuts listed in the command bar, in the Liquid Glass style" /></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub><b>Commands</b> · type <code>&gt;</code> or an action name</sub></td>
  </tr>
  <tr>
    <td><img src="docs/media/site-settings-solid.png" alt="Site card with the connection, the Shield level, pop-ups, mute, dark mode and zoom for this site, in the Solid style" /></td>
    <td><img src="docs/media/site-settings.png" alt="Site card with the connection, the Shield level, pop-ups, mute, dark mode and zoom for this site, in the Liquid Glass style" /></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub><b>Site settings</b> · Shield level and permissions per site</sub></td>
  </tr>
  <tr>
    <td><img src="docs/media/reader-solid.png" alt="A WebKit blog post in Reader view, in the Solid style" /></td>
    <td><img src="docs/media/reader.png" alt="A WebKit blog post in Reader view, in the Liquid Glass style" /></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub><b>Reader</b> · <kbd>⌥⌘R</kbd>, with Read Aloud</sub></td>
  </tr>
  <tr>
    <td><img src="docs/media/split-view-solid.png" alt="Two tabs side by side in Split View, in the Solid style" /></td>
    <td><img src="docs/media/split-view.png" alt="Two tabs side by side in Split View, in the Liquid Glass style" /></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub><b>Split View</b> · <kbd>⌃⌘N</kbd></sub></td>
  </tr>
  <tr>
    <td><img src="docs/media/shortcuts-solid.png" alt="The keyboard shortcut sheet, in the Solid style" /></td>
    <td><img src="docs/media/shortcuts.png" alt="The keyboard shortcut sheet, in the Liquid Glass style" /></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub><b>Shortcut sheet</b> · <kbd>⌘/</kbd></sub></td>
  </tr>
</table>

<table>
  <tr>
    <td width="25%"><img src="docs/media/store/ios-phone/02-browse-solid.jpg" alt="Tarn on iPhone showing a Wikipedia article with the address bar at the bottom, in the Solid style" /></td>
    <td width="25%"><img src="docs/media/store/ios-phone/02-browse.jpg" alt="Tarn on iPhone showing a Wikipedia article with the address bar at the bottom, in the Liquid Glass style" /></td>
    <td width="25%"><img src="docs/media/store/ios-phone/03-shield-card-solid.jpg" alt="The Shield card on iPhone counting tracking parameters removed on this device, in the Solid style" /></td>
    <td width="25%"><img src="docs/media/store/ios-phone/03-shield-card.jpg" alt="The Shield card on iPhone counting tracking parameters removed on this device, in the Liquid Glass style" /></td>
  </tr>
  <tr>
    <td><img src="docs/media/store/android-phone/05-tabs-solid.jpg" alt="The tab grid on Android, in the Solid style" /></td>
    <td><img src="docs/media/store/android-phone/05-tabs.jpg" alt="The tab grid on Android, in the Liquid Glass style" /></td>
    <td><img src="docs/media/store/android-phone/06-themes-solid.jpg" alt="Tarn on Android in the Ember theme with the theme picker open, in the Solid style" /></td>
    <td><img src="docs/media/store/android-phone/06-themes.jpg" alt="Tarn on Android in the Ember theme with the theme picker open, in the Liquid Glass style" /></td>
  </tr>
</table>
<table>
  <tr>
    <td width="50%"><img src="docs/media/store/ios-tablet/01-split-solid.jpg" alt="Split View on iPad with the WebKit blog and a Wikipedia article side by side, in the Solid style" /></td>
    <td width="50%"><img src="docs/media/store/ios-tablet/01-split.jpg" alt="Split View on iPad with the WebKit blog and a Wikipedia article side by side, in the Liquid Glass style" /></td>
  </tr>
  <tr>
    <td><img src="docs/media/store/android-tablet/01-split-solid.jpg" alt="Split View on an Android tablet with the WebKit blog and a Wikipedia article side by side, in the Solid style" /></td>
    <td><img src="docs/media/store/android-tablet/01-split.jpg" alt="Split View on an Android tablet with the WebKit blog and a Wikipedia article side by side, in the Liquid Glass style" /></td>
  </tr>
</table>

<sub>App Store and Google Play sets at their store sizes: <a href="docs/media/store/"><code>docs/media/store/</code></a>.</sub>

<a name="demo"></a>
<details>
<summary><b>Demo</b></summary>

<img src="docs/media/demo.gif" alt="Tarn demo in the Liquid Glass style: the address field switching to an open tab, a link peek, Reader, the Shield site card, Split View, the shortcut sheet and the Appearance settings" width="100%" />

<sub><a href="https://raw.githubusercontent.com/Quavon-dev/tarn-browser/main/docs/media/demo.mp4">Download the demo video (MP4)</a></sub>

</details>


## Features

### Privacy and protection

- **Shield** blocks trackers and ads, strips tracking parameters and keeps public pages off your
  local network. **Strict** adds HTTPS-only and no cross-site referrer; **Lockdown** turns off
  JavaScript and keeps no site data. Every level can be set per site, and the Shield badge in the
  address field shows what was stopped on the page.
- **Blocking you can switch:** ads (EasyList, AdGuard and uBlock filters, placeholders hidden),
  trackers, cookie banners, YouTube ads, pop-ups and pop-up redirects, malware, phishing and scam
  sites, and adult sites if you want. Lists are signed and updated daily; dangerous sites get a
  warning page drawn by Tarn.
- **Separate by design:** profiles keep cookies, history and site data fully apart. Private spaces
  and burner tabs live in memory only.
- **Off until you turn it on:** sync, the AI assistant, agent control and anything else that could
  reveal something about you. Sync is encrypted with your passphrase and goes through a folder
  you pick, such as one in iCloud Drive or Syncthing; Tarn connects to nobody for it.

### Keyboard-first desktop

- **One field** for addresses, search, open tabs and app actions, with inline completion. An
  address already open offers Switch to Tab first; a leading `>` lists app actions with their
  shortcuts.
- **A shortcut for nearly everything,** most of them rebindable in the Keyboard Shortcuts sheet;
  <kbd>⌘</kbd><kbd>/</kbd> or Keyboard Shortcuts in the command bar opens it.
- **Tabs that stay out of the way:** vertical tabs, tabs on top or a gestures bar with a deck of
  tab cards, pinned tabs that remember their
  page, tiles, folders, tab groups, Split View with up to four tabs, link peek and a mini window for
  links from other apps. Unused tabs sleep, and the heaviest background tabs sleep once they use
  over 1 GB.
- **Spaces,** each with its own name, colour, icon and theme. A space can keep its own sign-ins, so
  you can use two accounts of one site side by side. Hosts can be routed to a space, and
  Share Space… saves a space's pinned tabs and folders as a file, and Share All Spaces… saves every
  space of a profile in one.


### Design and themes

- **A calm look on every client:** a neutral slate palette, raised buttons and sunken fields,
  pill-shaped controls and Settings in six short tabs. The previous blue look stays as the Lake
  themes.
- **Glass or Solid:** Settings › Appearance › Style › Glass turns the controls to glass, the
  system's Liquid Glass on macOS 26 and iOS 26 and a glass Tarn draws elsewhere. On macOS 26 the
  sidebar, address field and search float over the page, whose edge continues beneath them. Glass is the
  default on macOS 26 and iOS 26 until you pick a style; Solid is the default elsewhere.
- **A short first run:** five scenes bring your bookmarks, history and sign-ins over from your
  previous browser (read only once you press Continue), pick a look, show Shield at work on a
  sample page built into Tarn, and set its level. Esc skips the rest.
- **Yours to restyle:** built-in themes, a colour editor, themes from a file, the clipboard, GitHub
  or the official [catalog](https://themes.tarnbrowser.com), start-page backdrops, per-site CSS and
  dark mode. A theme is CSS only and cannot restyle Tarn's security indicators.

### iPhone, iPad and Android

- **Gestures layout,** the default for a new install: one bar at the bottom, the page on the rest of
  the screen, swipes between tabs and an overview of them all. On an iPhone it floats over the page as Liquid
  Glass in your theme's colours. On tablets a Mac layout with the desktop sidebar, and on iPhone and iPad
  Touch, are in Settings › Appearance › Layout.
- **Pull to reload** in every layout, haptics you can turn off, and a page menu that starts with the
  site and its Shield level.
- The same Shield levels, Shield card, profiles, private spaces, themes and encrypted sync as on
  the desktop.

### Assistant and library

- **AI only when you ask:** an assistant that reads the page with you, through the Claude or OpenAI
  API with your own key, your own Claude Code or Codex CLI on desktop, the system's on-device model where it can answer or, on
  desktop, Ollama on your own computer. On desktop, agents can browse in a window of their own over
  MCP (`tarn --mcp`) or shell commands (`tarn help`). Both are off until you turn them on in
  Settings › Extensions & AI, and Tarn asks before each agent and site.
- **One Library** for open tabs, history, bookmarks, Reading List and downloads, with notes per
  profile. On desktop, import history and bookmarks from Firefox, Chrome and other Chromium
  browsers, and cookies from Firefox everywhere and from Chromium browsers on macOS and Linux.
  The Rune desktop preview also imports bookmarks from an HTML file and exports a profile's to one.
  History, notes, cookies, passwords and site data never sync.
- **Password AutoFill** in macOS WebKit tabs. Turn it on in Settings › Protection to
  [import a Safari export](docs/local-passwords.md), choose a saved login at a field and
  confirm with Touch ID or the Mac login password. Entries stay in the local Keychain.
- **Easels**: canvases of notes and clips of the pages you visit, per profile and on this device
  only. Clip to Easel takes the visible page; never in a private space, a burner tab
  or on a Lockdown page.
- **Extensions** from the official [catalog](https://extensions.tarnbrowser.com), installed only
  after Tarn has checked the signed catalog and you have confirmed.


## Get Tarn

| Platform | Download | Requires | Engine |
|---|---|---|---|
| **macOS** | [DMG](https://github.com/Quavon-dev/tarn-browser/releases/latest) or `brew install --cask quavon-dev/tarn/tarn` | macOS 14+, Apple silicon | WebKit (Chromium optional) |
| **Windows** | [Setup or portable zip](https://github.com/Quavon-dev/tarn-browser/releases) (unsigned preview) | Windows 10 or 11, x64 | Chromium |
| **Linux** | `.deb`, `.rpm`, Arch package, portable `.tar.gz`, AUR, apt and dnf repositories ([releases](https://github.com/Quavon-dev/tarn-browser/releases)) | Debian 13, Ubuntu 26.04, Fedora 43 or Arch | WebKitGTK 6.0 |
| **iPhone, iPad** | [TestFlight](https://testflight.apple.com/join/UgTccKWV) (in testing) | iOS 17+ | WKWebView |
| **Android** | [Google Play testing](https://play.google.com/apps/testing/de.quavon.tarn) (in testing) | Android 9+ | System WebView |

The [Nightly](https://github.com/Quavon-dev/tarn-browser/releases/tag/nightly) is built from `main`
each night it changes; on macOS and Windows, the switch Nightly builds in Settings keeps updating to
the next one. More options: [tarnbrowser.com/download](https://tarnbrowser.com/download).

**Windows, in PowerShell** (installs for your user, no administrator rights):

```powershell
irm https://github.com/Quavon-dev/tarn-browser/releases/latest/download/install.ps1 | iex
```

<details>
<summary><b>Windows, without installing (portable)</b></summary>

Download `Tarn-<version>-windows-x64-portable-unsigned.zip` from the
newest release that lists it, unzip it anywhere (a USB stick works) and start `tarn.exe`. It keeps its profiles, history and site data in the
`Data` folder next to it. At start Tarn tries to limit that folder to you, SYSTEM and
administrators and warns when it cannot, as on FAT or exFAT sticks; a folder that already has its
own protected permissions keeps them, so unzip it where only you can write. Downloads still go to your Downloads folder and an AI key
to Windows' Credential Manager. The same script unpacks or updates it:

```powershell
& ([scriptblock]::Create((irm https://github.com/Quavon-dev/tarn-browser/releases/latest/download/install.ps1))) -Portable -Path D:\Tarn
```

The portable build tells you when a new version is out but does not update itself; run the command
again, or unzip the new version over the old folder, keeping `Data`. Chromium protects cookies and
saved passwords with your Windows account, so on another computer or account sites sign you out.

</details>


### Themes and extensions

Tarn's official themes and extensions live in repositories of their own, each with a signed catalog
that Tarn checks before it installs anything:

| | Browse | Repository |
|---|---|---|
| **Themes**, backdrops and search bar effects | [themes.tarnbrowser.com](https://themes.tarnbrowser.com) | [Quavon-dev/tarn-themes](https://github.com/Quavon-dev/tarn-themes) |
| **Extensions** | [extensions.tarnbrowser.com](https://extensions.tarnbrowser.com) | [Quavon-dev/tarn-extensions](https://github.com/Quavon-dev/tarn-extensions) |

Install in Tarn on either site opens Tarn's own confirmation; nothing is downloaded until you
confirm. To publish a theme or an extension, open a pull request in its repository; how to write
one is in [`docs/themes.md`](docs/themes.md) and the extensions repository's README.


## The privacy promise

Tarn has no accounts, no telemetry and no servers of its own; browsing data stays on your device.

- Every connection the browser makes on its own is listed in [`PRIVACY.md`](PRIVACY.md), and that
  list does not grow by accident.
- A feature that sends anything off the device, contacts a new party or keeps more about you is off
  until you turn it on, and says what leaves the device and to whom.
- Protections are the reverse: on by default, and yours to switch off.

What Tarn will not do: telemetry, analytics, accounts or crash upload; a connection the browser makes
on its own that `PRIVACY.md` does not list; a feature that reveals something about you and is on
before you turn it on.


### Benchmarks

Measured on a MacBook Pro (M2 Max) against Safari, Chrome, Brave, Arc, Dia, Helium, Firefox and
Ardia. Method, dates and every result, including the ones Tarn does not win:
[docs/benchmarks.md](docs/benchmarks.md).


<table>
  <tr>
    <td width="50%"><img src="docs/media/benchmarks/benchmark-launch.png" alt="Launch to window, lower is better: Tarn with WebKit 447 ms, Tarn with Chromium 449 ms, Ardia 485 ms, Helium 566 ms, Brave 577 ms, Chrome 600 ms, Safari 700 ms, Firefox 1,058 ms, Dia 1,772 ms, Arc 2,566 ms" /></td>
    <td width="50%"><img src="docs/media/benchmarks/benchmark-tab-switch.png" alt="Tab switch, Tarn with Reduce Motion, lower is better: Tarn with Chromium 86.0 ms, Tarn with WebKit 93.3 ms, Chrome 95.5 ms, Ardia 95.9 ms, Helium 97.5 ms, Brave 97.7 ms, Firefox 110 ms, Dia 130 ms, Safari 137 ms" /></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/media/benchmarks/benchmark-idle-power.png" alt="CPU power with 11 tabs at rest in view, lower is better: Tarn with WebKit 0.8 mW, Safari 1.2 mW, Tarn with Chromium 4.0 mW, Ardia 4.0 mW, Firefox 4.2 mW, Helium 4.9 mW, Dia 15.8 mW, Brave 17.3 mW, Chrome 20.6 mW, Arc 37.8 mW" /></td>
    <td width="50%"><img src="docs/media/benchmarks/benchmark-video-power.png" alt="CPU power playing a 720p video, lower is better: Tarn with WebKit 18.3 mW, Safari 30.0 mW, Tarn with Chromium 35.1 mW, Chrome 40.2 mW, Arc 58.6 mW, Firefox 62.1 mW, Brave 68.1 mW, Helium 74.1 mW, Dia 76.2 mW, Ardia 127 mW" /></td>
  </tr>
</table>


## Shortcuts

The macOS defaults (Windows and Linux use <kbd>Ctrl</kbd> where macOS uses <kbd>⌘</kbd>). Most can
be changed in the Keyboard Shortcuts sheet (<kbd>⌘</kbd><kbd>/</kbd>); tab and space numbers, Esc, Undo/Redo and ⌘Q stay fixed. On
Linux, Reader is <kbd>Ctrl+Alt+E</kbd>, since <kbd>Ctrl+Alt+R</kbd> rotates the split layout.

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


Full list, tab and address-field behaviour, and search shortcuts: [docs/shortcuts.md](docs/shortcuts.md).

## How it's built

GPUI draws the macOS and Windows interface, [Native Shell](https://nsh.dev/) the Linux and iOS apps and
Jetpack Compose the Android app; pages render in each platform's own engine. State, decisions and policy live once in
shared Rust crates, so Shield levels, page isolation and private-session cleanup hold the same on
all five. Architecture: [docs/architecture.md](docs/architecture.md) · contract:
[docs/shared-core.md](docs/shared-core.md) · features some clients still lack:
[docs/port-backlog.md](docs/port-backlog.md).

## Build from source

macOS needs the Xcode command line tools; rustup installs the pinned toolchain on first use.

```sh
TARN_DATA_DIR="$(mktemp -d)" cargo run -p app                                   # macOS, WebKit
linux/scripts/env.sh && linux/scripts/app.sh                                    # Linux, in Docker
cd mobile/app && nsh package --target ios-simulator                            # iOS simulator
mobile/android/build.sh                                                         # Android debug APK (ANDROID_HOME, NDK, JDK 17+)
```

### Development

Windows, the checks per workspace, startup and frame tracing, packaging and signing, and passkeys:
[docs/development.md](docs/development.md).


## Contributing

Start with a [good first issue](https://github.com/Quavon-dev/tarn-browser/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22),
read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md);
AI-assisted contributions follow [AGENTS.md](AGENTS.md). New features
are proposed as issues and voted on by the maintainers; what is planned per client is in the
[plan docs](docs/).

## Security

Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md). Trust boundaries and
their mitigations on every client: [docs/threat-model.md](docs/threat-model.md).

## Licence and trademarks

Tarn is free software under the GNU General Public License, version 3 or (at your option) any later
version (`GPL-3.0-or-later`); see [`LICENSE`](LICENSE). An additional permission in
[`LICENSE-APP-STORE.md`](LICENSE-APP-STORE.md) allows only Quavon UG (haftungsbeschränkt) to
distribute Tarn through app stores such as Apple's App Store. The Tarn name, logo and app icon are
trademarks; forks need a name and icons of their own ([`TRADEMARKS.md`](TRADEMARKS.md)).
Third-party licences shipped with the app are in
[`packaging/third-party-licenses.txt`](packaging/third-party-licenses.txt).

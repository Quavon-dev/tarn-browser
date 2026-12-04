<div align="center">

<img src="docs/media/icon.png" width="112" alt="" />

# Tarn

**An open-source, keyboard-first browser with built-in tracker and ad blocking.**

Tarn is for people who live in their browser and would rather it worked for them than for anyone
else. It blocks trackers and ads out of the box, keeps profiles fully apart, sends no telemetry and
has no accounts. It is written in Rust and runs on macOS, Windows, Linux, iOS and Android.

**[Download Tarn](https://tarnbrowser.com/download)** · **[Themes](https://themes.tarnbrowser.com)** · **[Extensions](https://extensions.tarnbrowser.com)** · **[Get the Nightly](https://github.com/Quavon-dev/tarn-browser/releases/tag/nightly)** · **[Nightly on TestFlight](https://testflight.apple.com/join/UgTccKWV)** · **[Nightly on Google Play](https://play.google.com/apps/testing/de.quavon.tarn)** · [See the demo](#demo) · [Contribute](CONTRIBUTING.md)

[![Nightly build](https://img.shields.io/badge/nightly-download-7b3fe4.svg)](https://github.com/Quavon-dev/tarn-browser/releases/tag/nightly)
[![CI](https://github.com/Quavon-dev/tarn-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/Quavon-dev/tarn-browser/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Quavon-dev/tarn-browser/badge)](https://scorecard.dev/viewer/?uri=github.com/Quavon-dev/tarn-browser)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/16772/badge)](https://www.bestpractices.dev/projects/16772)
[![OpenSSF Baseline](https://www.bestpractices.dev/projects/16772/baseline)](https://www.bestpractices.dev/projects/16772)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux%20%C2%B7%20iOS%20%C2%B7%20Android-1f75b0.svg)
<a href="https://www.opensourcealternatives.to"><img src="https://www.opensourcealternatives.to/badge-osa.svg" alt="As seen on Open Source Alternatives" height="20" /></a>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-light.png" />
  <img src="docs/media/hero.png" alt="Tarn on macOS in the Glass style: vertical tabs in the sidebar beside a page, with the address field and Shield badge above them" width="100%" />
</picture>

[Features](#features) · [Screenshots](#screenshots) · [Privacy](#the-privacy-promise) · [Get Tarn](#get-tarn) · [Build from source](#build-from-source) · [Shortcuts](#shortcuts) · [Contributing](#contributing) · [Security](#security) · [Licence](#licence-and-trademarks)

</div>

> [!NOTE]
> **Status:** pre-1.0. Features, settings and stored data can change between releases without a
> migration path.

> [!TIP]
> **Coming from Arc?** Arc stops working on 22 December 2026. Tarn has a sidebar, spaces and Split
> View with up to four tabs, and imports Arc's history, bookmarks, spaces, pinned tabs and folders on macOS and Windows:
> [move from Arc](https://tarnbrowser.com/guides/move-from-arc).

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
- **A shortcut for nearly everything,** most of them rebindable in Settings › Advanced ›
  Shortcuts; <kbd>⌘</kbd><kbd>/</kbd> lists them all.
- **Tabs that stay out of the way:** vertical tabs or tabs on top, pinned tabs that remember their
  page, tiles, folders, tab groups, Split View with up to four tabs, link peek and a mini window for
  links from other apps. Unused tabs sleep, and the heaviest background tabs sleep once they use
  over 1 GB.
- **Spaces,** each with its own name, colour, icon and theme. Hosts can be routed to a space, and
  Share Space… saves a space's pinned tabs and folders as a file.

### Five clients, one core

Tarn is native on every platform: GPUI draws the macOS and Windows interface, Native Shell the
Linux, iOS and Android apps, and pages render in each platform's own engine. State, decisions and
policy live once in shared Rust crates, so Shield levels, page isolation and private-session
cleanup hold the same on all five.

| Platform | Interface | Web engine | Requires |
|---|---|---|---|
| **macOS** (lead client) | GPUI | System WebKit (Chromium optional) | macOS 14 Sonoma or later, Apple silicon or Intel |
| **Windows** | GPUI | Chromium (CEF) | Windows 10 or 11, x64 |
| **Linux** | [Native Shell](https://nsh.dev/) | WebKitGTK 6.0 | Debian 13, Ubuntu 26.04, Fedora 43 or Arch |
| **iOS / iPadOS** | Native Shell | `WKWebView` | iOS 17 or later |
| **Android** | Native Shell | System WebView | Android 9 or later |

Shared by all of them: `browser-core` (state and decisions), `engine`, `shield` (blocking and
policy), `store` and `ai`. Contract: [`docs/shared-core.md`](docs/shared-core.md); security model
and per-platform differences: [`docs/threat-model.md`](docs/threat-model.md). Features some
clients still lack are listed in [`docs/port-backlog.md`](docs/port-backlog.md).

### Design and themes

- **A calm look on every client:** a neutral slate palette, raised buttons and sunken fields,
  pill-shaped controls and Settings in six short tabs. The previous blue look stays as the Lake
  themes.
- **Glass or Solid:** Settings › Appearance › Style › Glass turns the controls to glass, the
  system's Liquid Glass on macOS 26 and iOS 26 and a glass Tarn draws elsewhere. Glass is the
  default on macOS 26 and iOS 26 until you pick a style; Solid is the default elsewhere.
- **A short first run:** five scenes bring your bookmarks, history and sign-ins over from your
  previous browser (read only once you press Continue), pick a look, show Shield at work on a
  sample page built into Tarn, and set its level. Esc skips the rest.
- **Yours to restyle:** built-in themes, a colour editor, themes from a file, the clipboard, GitHub
  or the official [catalog](https://themes.tarnbrowser.com), start-page backdrops, per-site CSS and
  dark mode. A theme is CSS only and cannot restyle Tarn's security indicators.

### iPhone, iPad and Android

- **Gestures layout,** the default for a new install: one bar at the bottom, the page on the rest of
  the screen, swipes between tabs and a deck of tab cards. Touch and, on tablets, a Mac layout with
  the desktop sidebar remain in Settings › Appearance › Layout.
- **Pull to reload** in every layout, haptics you can turn off, and a page menu that starts with the
  site and its Shield level.
- The same Shield levels, Shield card, profiles, private spaces, themes and encrypted sync as on
  the desktop.

### Assistant and library

- **AI only when you ask:** an assistant that reads the page with you, through the Claude API, your
  own Claude Code or Codex CLI on desktop, the system's on-device model where it can answer or, on
  desktop, Ollama on your own computer. On desktop, agents can browse in a window of their own over
  MCP (`tarn --mcp`) or shell commands (`tarn help`). Both are off until you turn them on in
  Settings › Extensions & AI, and Tarn asks before each agent and site.
- **One Library** for open tabs, history, bookmarks, Reading List and downloads, with notes per
  profile. On desktop, import history and bookmarks from Firefox, Chrome and other Chromium
  browsers, and cookies from Firefox everywhere and from Chromium browsers on macOS and Linux.
  History, notes, cookies, passwords and site data never sync.
- **Extensions** from the official [catalog](https://extensions.tarnbrowser.com), installed only
  after Tarn has checked the signed catalog and you have confirmed.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/media/address-bar.png" alt="The address field suggesting a search and open tabs to switch to" /></td>
    <td width="50%"><img src="docs/media/command-bar.png" alt="App actions with their shortcuts listed in the command bar" /></td>
  </tr>
  <tr>
    <td align="center"><sub><b>One field</b> · addresses, search and Switch to Tab</sub></td>
    <td align="center"><sub><b>Commands</b> · type <code>&gt;</code> or an action name</sub></td>
  </tr>
  <tr>
    <td><img src="docs/media/site-settings.png" alt="Site card with the connection, the Shield level, pop-ups, mute, dark mode and zoom for this site" /></td>
    <td><img src="docs/media/reader.png" alt="A Wikipedia article in Reader view" /></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Site settings</b> · Shield level and permissions per site</sub></td>
    <td align="center"><sub><b>Reader</b> · <kbd>⌥⌘R</kbd>, with Read Aloud</sub></td>
  </tr>
  <tr>
    <td><img src="docs/media/split-view.png" alt="Two tabs side by side in Split View" /></td>
    <td><img src="docs/media/shortcuts.png" alt="The keyboard shortcut sheet" /></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Split View</b> · <kbd>⌃⌘N</kbd></sub></td>
    <td align="center"><sub><b>Shortcut sheet</b> · <kbd>⌘/</kbd></sub></td>
  </tr>
</table>

<table>
  <tr>
    <td width="25%"><img src="docs/media/store/ios-phone/02-browse.jpg" alt="Tarn on iPhone showing a Wikipedia article with the address bar at the bottom" /></td>
    <td width="25%"><img src="docs/media/store/ios-phone/03-shield-card.jpg" alt="The Shield card on iPhone counting tracking parameters removed on this device" /></td>
    <td width="25%"><img src="docs/media/store/android-phone/05-tabs.jpg" alt="The tab grid on Android" /></td>
    <td width="25%"><img src="docs/media/store/android-phone/06-themes.jpg" alt="Tarn on Android in the Ember theme with the theme picker open" /></td>
  </tr>
</table>
<table>
  <tr>
    <td width="50%"><img src="docs/media/store/ios-tablet/01-split.jpg" alt="Split View on iPad with the WebKit blog and a Wikipedia article side by side" /></td>
    <td width="50%"><img src="docs/media/store/android-tablet/01-split.jpg" alt="Split View on an Android tablet with the WebKit blog and a Wikipedia article side by side" /></td>
  </tr>
</table>

<sub>App Store and Google Play sets at their store sizes: <a href="docs/media/store/"><code>docs/media/store/</code></a>.</sub>

<a name="demo"></a>
<details>
<summary><b>Demo</b></summary>

<img src="docs/media/demo.gif" alt="Tarn demo: the address field switching to an open tab, Split View opening, link peek, Reader, the Shield site card, the shortcut sheet and the Ember theme" width="100%" />

<sub><a href="https://raw.githubusercontent.com/Quavon-dev/tarn-browser/main/docs/media/demo.mp4">Download the demo video (MP4)</a></sub>

</details>

### Benchmarks

On a MacBook Pro with an M2 Max, Tarn opens its window faster than Safari, Chrome, Brave, Arc, Dia,
Helium, Firefox and Ardia, switches tabs fastest of those that could be measured (Tarn with Reduce
Motion), and with WebKit uses the least CPU power with pages at rest in view and while playing
video. Every test, including the ones Tarn does not win, and why:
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

## Get Tarn

| Platform | How |
|---|---|
| **macOS** | DMG from the [latest release](https://github.com/Quavon-dev/tarn-browser/releases/latest), or Homebrew (below) |
| **Linux** | `.deb`, `.rpm` or Arch `.pkg.tar.zst` from the [newest release that lists them](https://github.com/Quavon-dev/tarn-browser/releases); also in the AUR and Tarn's apt and dnf repositories |
| **Windows** | Unsigned preview: setup `.exe` from the [newest release that lists them](https://github.com/Quavon-dev/tarn-browser/releases), PowerShell installer or portable zip (below) |
| **iOS / Android** | Still in testing; iPhone and iPad nightlies through [TestFlight](https://testflight.apple.com/join/UgTccKWV), Android nightlies through [Google Play testing](https://play.google.com/apps/testing/de.quavon.tarn) |
| **Nightly** | Built from `main` each night it changes, newer than the latest release and less tested: `Tarn-nightly.dmg` (macOS), the Windows setup `.exe` or portable zip, and the Android APK from the [nightly release](https://github.com/Quavon-dev/tarn-browser/releases/tag/nightly); on iPhone and iPad, join the [TestFlight beta](https://testflight.apple.com/join/UgTccKWV); on Android, join the [Google Play test](https://play.google.com/apps/testing/de.quavon.tarn). On macOS and Windows, Settings › Advanced › Nightly builds keeps updating to the next nightly |

More installation options are on [tarnbrowser.com/download](https://tarnbrowser.com/download).

**macOS, with Homebrew:**

```sh
brew install --cask quavon-dev/tarn/tarn
```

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

## Build from source

Each client is built from this repository. [`AGENTS.md`](AGENTS.md) has the full commands under
"Running Tarn" and "Checks"; always start a development build on throwaway data.

**macOS** needs the Xcode command line tools and the Rust toolchain pinned in
`rust-toolchain.toml` (rustup installs it on first use):

```sh
TARN_DATA_DIR="$(mktemp -d)" cargo run -p app                            # WebKit
TARN_DATA_DIR="$(mktemp -d)" cargo run -p app -- https://example.com     # open a URL in a new tab
```

**Windows** builds from Git Bash with the MSVC toolchain; Chromium comes from the pinned CEF build
(`export CEF_PATH="$(cygpath -w "$(scripts/fetch-cef.sh windows64)")"`, then as on macOS). Details,
installer and signing: [`docs/windows-plan.md`](docs/windows-plan.md).

**Linux, iOS and Android** each have their own Cargo workspace on [Native Shell](https://nsh.dev/)
0.5.0:

| Directory | What |
|---|---|
| `nsh-shared/` | Theme tokens, icons and controls shared by the three apps |
| `linux/` | The Linux desktop app, built and tested in a Fedora container, no Linux desktop needed ([`linux/README.md`](linux/README.md)) |
| `mobile/` | The phone and tablet app (`app/`), the iOS web view (`ios/`) and the Android host app (`android/`, [`mobile/android/README.md`](mobile/android/README.md)) |

```sh
docker build -t tarn-linux-fedora -f linux/docker/fedora.Dockerfile linux/docker
linux/scripts/env.sh && linux/scripts/app.sh                   # Linux app under Xvfb
cd mobile/app && nsh package --target ios-simulator            # iOS simulator app
mobile/android/build.sh                                        # debug APK (ANDROID_HOME, NDK, JDK 17+)
```

The Linux app and its packages build with free and open-source tools only: the Fedora, Debian,
Ubuntu and Arch containers (`linux/docker/`, `linux/packaging/`) bring GCC, Clang, GTK, WebKitGTK
and Rust from their distributions and rustup, and every crate has an open-source licence (`cargo
deny`). The macOS and iOS clients need Apple's SDK and the Windows client Microsoft's MSVC
toolchain. Plans per client: [`docs/nsh-plan.md`](docs/nsh-plan.md) and
[`docs/mobile-plan.md`](docs/mobile-plan.md).

Verified so far: the Linux app in Docker under Xvfb (Fedora 43; packages installed and started on
Debian 13, Ubuntu 26.04, Fedora 43 and Arch); the mobile app in the iOS simulator (iPhone 17, iPad
Pro 13-inch) and the Android emulator (phone and 10-inch tablet, Android 16). Not yet: a real Linux
desktop, HiDPI, IME, VoiceOver and TalkBack, physical iPhones, iPads or Android devices, and amd64
Linux packages.

### Development

Profile data lives in `~/Library/Application Support/Tarn` on macOS; `TARN_DATA_DIR` points Tarn at
another directory, which then also receives downloads in its `Downloads` folder. Debug builds also
read `TARN_TEST_FILTER_KEY`, a 64-digit hex Ed25519 public key that replaces the filter-list signing
key so tests can install bundles they signed themselves, and `TARN_TEST_CATALOG_KEY`, which replaces
the extension catalog's signing key in the same way; release builds ignore both.

Checks per workspace (each runs in its own directory; CI runs all of them):

| Where | Command |
|---|---|
| root (`crates/*`) | `cargo fmt --all --check && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked` |
| `nsh-shared/` | same |
| `mobile/` | same, plus `cargo clippy --target aarch64-apple-ios-sim --all-targets --locked -- -D warnings` |
| `linux/` | same, plus `linux/scripts/display-tests.sh` |
| Android build | `mobile/android/build.sh` |
| Windows (Git Bash, MSVC) | `export CEF_PATH="$(cygpath -w "$(scripts/fetch-cef.sh windows64)")"; cargo clippy --workspace --all-targets --locked -- -D warnings && cargo test --workspace --locked` |

`cargo deny check` runs where a workspace has a `deny.toml`. `unsafe` code is allowed only in
`crates/engine` and `crates/platform`, plus one export in `crates/app-dll`, and in the platform
bindings `mobile/ios` and `mobile/android/rust`; the other root crates, `linux/` and `nsh-shared/`
forbid it.

<details>
<summary><b>On-device translation</b></summary>

On-device translation is behind the `translation` feature (`cargo run -p app --features
translation`; `TARN_EXTRA_FEATURES=app/translation scripts/bundle.sh` for a bundle); it needs a
Swift toolchain with the macOS 26 SDK. Its build script reads `MACOSX_DEPLOYMENT_TARGET` (default
`14.0`) for the Swift shim, which weak-links the Translation framework, and Cargo's own `OUT_DIR`
and `CARGO_CFG_TARGET_ARCH`. `TARN_TEST_TRANSLATION=1` runs its integration test, which needs an
installed German–English language pack. The framework must stay weak-linked so the app starts on
macOS 14: `otool -l target/debug/tarn | grep -A2 LC_LOAD_WEAK_DYLIB` lists
`Translation.framework`.

</details>

<details>
<summary><b>Startup timing</b></summary>

`TARN_STARTUP_TRACE=1` makes the app print `tarn-startup <unix ms> <ms since main> <step>` to
stderr when each startup step first finishes: `main`, `store open`, `first window render`,
`built-in rules attached`, `youtube rules attached`, `filter lists attached` and `first page
commit`. Without the variable nothing is printed; the output never names a URL.
`scripts/startup-trace.sh [runs] [url]` builds the release binary, launches it `runs` times
(default 5) against a temporary data folder, restoring one tab of `url` (default
`https://example.com/`), and prints each step's median. It opens windows and loads a page over the
network, so it runs on a Mac desktop session, not in CI; compare its output before and after a
startup change on the same machine. WebKit keeps the temporary profile's website data store under
`~/Library/WebKit`.

`scripts/mem-at-rest.sh [runs] [tabs]` measures Tarn at rest on a Mac: on a temporary data folder,
with a blank window and then with `tabs` local pages, it prints the median footprint of Tarn and
the WebKit or Chromium helpers it started, their number, and their CPU seconds over 60 s idle.
`TARN_BIN` measures a given binary instead of building one, `FEATURES=chromium` builds with
Chromium, and `SETTLE` sets the seconds waited before measuring (default 30).
`linux/scripts/mem-at-rest.sh [runs] [binary]` measures Linux in its container under Xvfb (PSS instead
of footprint): a blank window and then ten pages, 30 s after the last one opened. It builds nothing and
takes no tab count, `SETTLE`, `TARN_BIN` or `FEATURES`: run `linux/scripts/cargo.sh build` first.
`binary` is the path inside the container (default the debug build, `/target/debug/tarn`, passed to the container as `BIN`)
and `TARN_LINUX_IMAGE` picks the image.

`TARN_FRAME_TRACE=1` prints `tarn-frame <section> <µs>` to stderr for every render: the time
since the previous one (`interval`), the whole render and its `sidebar`, `toolbar` and `content`
parts, and `tarn-frame resize` or `tarn-frame move` each time a web view's native frame changes size
or only position. Render times cover
building the element tree; GPUI's layout and paint show in `interval`. Every client also prints
`tab-switch`, `space-switch` and `palette-query` for each switch and each query typed into the
address or command field. The output carries section names and numbers only.
`cargo run --release -p engine --example frame-summary < log` prints each section's count, median
and 95th percentile.

</details>

<details>
<summary><b>Filter-list signing key</b></summary>

`FILTER_SIGNING_KEY` holds the base64 Ed25519 seed that `filter-bundle build` signs filter-list
bundles with. It lives only in a GitHub Actions secret used by the `Filter lists` workflow;
`filter-bundle keygen` prints it once to the terminal during setup. Never store it in the
repository. Setup and rotation: [`docs/filter-lists.md`](docs/filter-lists.md).

</details>

<details>
<summary><b>Packaging</b></summary>

```sh
TARN_SIGN_IDENTITY=<team identity> scripts/bundle.sh   # target/release/Tarn.app with CEF, helpers and pinned Sparkle
scripts/check-entitlements.sh   # fails if the signed entitlements differ from the expected set
scripts/third-party-licenses.sh # regenerates the licence lists of all five clients in packaging/ after a dependency change
linux/packaging/build-all.sh deb-debian|deb-ubuntu|rpm|arch    # .deb, .rpm, AUR package
```

`scripts/bundle.sh` builds for the Mac it runs on; there is no universal binary.
`TARN_SIGN_IDENTITY=none` leaves the bundle unsigned for CI's signing job; an ad-hoc signature
cannot load the CEF framework. The app runs without the App Sandbox (Chromium's helpers and
WebKit's content processes keep theirs): its data lives in `~/Library/Application Support/Tarn`
and `~/Library/WebKit/de.quavon.tarn`, and the first start after a sandboxed version moves it
there once. WebKit stays the default engine; Chromium is offered while automatic updates are on.
A bundle whose update feed it cannot reach (a private repository, or no release yet) never gets a
verified check and so never opens Chromium; `TARN_LOCAL_CHROMIUM=1 TARN_SIGN_IDENTITY=<identity>
scripts/bundle.sh` builds one that opens it until 28 days after its CEF release, for your own Mac.
The bundle carries Chromium's credits, CEF's and Sparkle's licences and the Rust crates' licences
(Settings › Advanced › About). Signing, notarisation and releases are described in
[`docs/release.md`](docs/release.md).

The Linux packages are `.deb` for Debian 13 and Ubuntu 26.04, `.rpm` for Fedora 43 and an AUR
`PKGBUILD`, each depending on the distribution's WebKitGTK 6.0.

</details>

## Shortcuts

The macOS defaults (Windows and Linux use <kbd>Ctrl</kbd> where macOS uses <kbd>⌘</kbd>). Most can
be changed in Settings › Advanced › Shortcuts; tab and space numbers, Esc, Undo/Redo and ⌘Q stay fixed. On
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

<details>
<summary><b>Full shortcut list</b></summary>

| Keys | Action |
|---|---|
| ⌘N | New window |
| ⌘T | New tab: the command palette opens over a shown page, otherwise the command card, with the cursor in it |
| ⌘L | Edit the current tab's address in the command palette |
| → | In the command palette, with the cursor at the end: the highlighted row's actions (Esc goes back) |
| ⌘W | Close tab (pinned tabs and tiles are unloaded, not removed) |
| ⇧⌘T | Reopen closed tab |
| ⇧⌘K | Close all tabs |
| ⌘1 … ⌘8 / ⌘9 | Select tab 1–8 / the last tab (in sidebar order) |
| ⌃⇥ / ⌃⇧⇥ | Recent-tab switcher: hold ⌃, press ⇥ to step through tabs, most recently used first; Settings › Advanced › Shortcuts › ⌃Tab can make it step down the tab list instead |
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

</details>

<details>
<summary><b>How tabs, spaces and the address field behave</b></summary>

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
  script's pop-up (which keeps its opener) and links followed inside a tab stay put. Settings › your
  profile › Profiles › Space Rules lists and removes them; the private space neither sends tabs elsewhere nor
  receives them.
- Mute Site (Tabs menu, a tab's menu or the toolbar's menu) silences a host in the profile; an
  unmute button shows in the address field while the page is muted.

**Tabs, pinned tabs and spaces**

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

</details>

### Search shortcuts

With Settings › Browsing › Search shortcuts on (it is off at first), a `!key` before or after your
words searches that site instead of your search engine: `!yt cats` or `cats !yt`. A shortcut on its
own opens the site. Common ones: `!g` Google, `!b` Bing, `!ddg` DuckDuckGo, `!yt` YouTube, `!w`
Wikipedia, `!wa` Wolfram|Alpha, `!gh` GitHub, `!so` Stack Overflow, `!mdn` MDN, `!crates`
crates.io, `!npm` npm, `!r` Reddit, `!a` Amazon, `!gm` Google Maps, `!gt` Google Translate. The
full list is `BANGS` in `crates/browser-core/src/command.rs`.

## Roadmap

For the next year, Tarn's work is to bring every feature to all five clients and to build what
the plan docs still mark as not built:

- Features some clients still lack: [`docs/port-backlog.md`](docs/port-backlog.md).
- Per client: [`docs/windows-plan.md`](docs/windows-plan.md), [`docs/nsh-plan.md`](docs/nsh-plan.md)
  (Linux) and [`docs/mobile-plan.md`](docs/mobile-plan.md) (iOS and Android).
- New features are proposed as issues and voted on by the maintainers
  ([`CONTRIBUTING.md`](CONTRIBUTING.md), "Voting").

## Contributing

Start with a [good first issue](https://github.com/Quavon-dev/tarn-browser/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)
and read [`CONTRIBUTING.md`](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md);
AI-assisted contributions follow [`AGENTS.md`](AGENTS.md). All of Tarn's code, packaging and
release automation live in this repository; no other repository is part of the codebase.

## Security

Report vulnerabilities privately as described in [`SECURITY.md`](SECURITY.md). The trust
boundaries and how each is mitigated on every client are in
[`docs/threat-model.md`](docs/threat-model.md).

### Passkeys

Settings › Protection › Passkeys and security keys (on at first) lets sites ask for a passkey or a
security key to sign you in (WebAuthn); off, WebKit tabs hide passkey sign-in from every site and
open pages follow once they reload (macOS). Passkeys saved in Apple Passwords (iCloud Keychain)
also need Apple's `com.apple.developer.web-browser.public-key-credential` entitlement in the signed
app, which Apple grants per developer team; a build without it offers security keys only. Tarn
cannot fill passwords from Apple Passwords: macOS gives third-party browsers no API to read them
(AuthenticationServices' password APIs serve credential providers and an app's own domains).

## Licence and trademarks

Tarn is free software under the GNU General Public License, version 3 or (at your option) any later
version (`GPL-3.0-or-later`); see [`LICENSE`](LICENSE). An additional permission in
[`LICENSE-APP-STORE.md`](LICENSE-APP-STORE.md) allows only Quavon UG (haftungsbeschränkt) to
distribute Tarn through app stores such as Apple's App Store. The Tarn name, logo and app icon are
trademarks; forks need a name and icons of their own ([`TRADEMARKS.md`](TRADEMARKS.md)).
Third-party licences shipped with the app are in
[`packaging/third-party-licenses.txt`](packaging/third-party-licenses.txt).

# Development

Building every client, the checks, tracing, packaging and signing. Users start at the [README](../README.md).

## Build from source

Each client is built from this repository. [`AGENTS.md`](../AGENTS.md) has the full commands under
"Running Tarn" and "Checks"; always start a development build on throwaway data.

**macOS** needs the Xcode command line tools and the Rust toolchain pinned in
`rust-toolchain.toml` (rustup installs it on first use):

```sh
TARN_DATA_DIR="$(mktemp -d)" cargo run -p app                            # WebKit
TARN_DATA_DIR="$(mktemp -d)" cargo run -p app -- https://example.com     # open a URL in a new tab
```

**Windows** builds from Git Bash with the MSVC toolchain; Chromium comes from the pinned CEF build
(`export CEF_PATH="$(cygpath -w "$(scripts/fetch-cef.sh windows64)")"`, then as on macOS). Details,
installer and signing: [`docs/windows-plan.md`](windows-plan.md).

**Linux, iOS and Android** each have their own Cargo workspace on [Native Shell](https://nsh.dev/)
0.11.0:

| Directory | What |
|---|---|
| `nsh-shared/` | Theme tokens, icons and controls shared by the three apps |
| `linux/` | The Linux desktop app, built and tested in a Fedora container, no Linux desktop needed ([`linux/README.md`](../linux/README.md)) |
| `mobile/` | The phone and tablet app (`app/`), the iOS web view (`ios/`) and the Android host app (`android/`, [`mobile/android/README.md`](../mobile/android/README.md)) |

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
toolchain. Plans per client: [`docs/nsh-plan.md`](nsh-plan.md) and
[`docs/mobile-plan.md`](mobile-plan.md).

Verified so far: the Linux app in Docker under Xvfb (Fedora 43; packages installed and started on
Debian 13, Ubuntu 26.04, Fedora 43 and Arch); the mobile app in the iOS simulator (iPhone 17, iPad
Pro 13-inch) and the Android emulator (phone and 10-inch tablet, Android 16). Not yet: a real Linux
desktop, HiDPI, IME, VoiceOver and TalkBack, physical iPhones, iPads or Android devices, and amd64
Linux packages.

## Development

Profile data lives in `~/Library/Application Support/Tarn` on macOS; `TARN_DATA_DIR` points Tarn at
another directory, which then also receives downloads in its `Downloads` folder. Without it, the Rune
shell (`desktop/`) uses the installed Tarn's folder, secrets and app id only in a build made with
`TARN_RELEASE_BUILD`; any other build keeps its own beside them (`desktop/src/own.rs`). Debug builds also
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
| `desktop/` | on macOS and Windows, and for `chromium-pages`, with `CEF_PATH` set (`scripts/fetch-cef.sh`): `cargo fmt -p tarn-desktop -p tarn-page-display -p tarn-desktop-dll --check && cargo clippy -p tarn-desktop --all-targets --locked -- -D warnings && cargo test -p tarn-desktop --locked`; on Linux run `vendor/rune/scripts/precompile-spv-shaders.sh` once before |
| Windows (Git Bash, MSVC) | `export CEF_PATH="$(cygpath -w "$(scripts/fetch-cef.sh windows64)")"; cargo clippy --workspace --all-targets --locked -- -D warnings && cargo test --workspace --locked` |

`cargo deny check` runs where a workspace has a `deny.toml`. `unsafe` code is allowed only in
`crates/engine` and `crates/platform`, plus one export in `crates/app-dll`, and in the platform
bindings `mobile/ios` and `mobile/android/rust`; the other root crates, `linux/` and `nsh-shared/`
forbid it.

### On-device translation

On-device translation is behind the `translation` feature (`cargo run -p app --features
translation`; `TARN_EXTRA_FEATURES=app/translation scripts/bundle.sh` for a bundle of `crates/app`; `desktop/` has it on
by default); it needs a
Swift toolchain with the macOS 26 SDK. Its build script reads `MACOSX_DEPLOYMENT_TARGET`
(`14.0`, set in `.cargo/config.toml` for every macOS build) for the Swift shim, which weak-links the Translation framework, and Cargo's own `OUT_DIR`
and `CARGO_CFG_TARGET_ARCH`. `TARN_TEST_TRANSLATION=1` runs its integration test, which needs an
installed German–English language pack. The framework must stay weak-linked so the app starts on
macOS 14: `otool -l target/debug/tarn | grep -A2 LC_LOAD_WEAK_DYLIB` lists
`Translation.framework`.


### Startup timing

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
building the element tree; GPUI's layout and paint show in `interval`. The shell in `desktop/` prints
the same, with Rune's layout and paint in `interval`, and `palette-query` each time it builds the
rows, which is more than once for a query. Every client also prints
`tab-switch`, `space-switch` and `palette-query` for each switch and each query typed into the
address or command field. Linux prints the startup steps without the built-in and YouTube rule
steps, which it attaches with the filter lists, and in place of render times an `update` for each
change to the shell's state; NSH's own layout and drawing are not timed. The output carries
section names and numbers only.
`cargo run --release -p engine --example frame-summary < log` prints each section's count, median
and 95th percentile.


### Filter-list signing key

`FILTER_SIGNING_KEY` holds the base64 Ed25519 seed that `filter-bundle build` signs filter-list
bundles with. It lives only in a GitHub Actions secret used by the `Filter lists` workflow;
`filter-bundle keygen` prints it once to the terminal during setup. Never store it in the
repository. Setup and rotation: [`docs/filter-lists.md`](filter-lists.md).


### Packaging

```sh
TARN_SIGN_IDENTITY=<team identity> scripts/bundle.sh   # target/release/Tarn.app with CEF, helpers and pinned Sparkle
scripts/check-entitlements.sh   # fails if the signed entitlements differ from the expected set
scripts/third-party-licenses.sh # regenerates the licence lists of every client in packaging/ after a dependency change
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
[`docs/release.md`](release.md).

The Linux packages are `.deb` for Debian 13 and Ubuntu 26.04, `.rpm` for Fedora 43 and an AUR
`PKGBUILD`, each depending on the distribution's WebKitGTK 6.0.

## Passkeys

Settings › Protection › Passkeys and security keys (on at first) lets sites ask for a passkey or a
security key to sign you in (WebAuthn); off, WebKit tabs hide passkey sign-in from every site and
open pages follow once they reload (macOS), and Chromium tabs (macOS with Chromium, Windows) once
Tarn restarts. Passkeys saved in Apple Passwords (iCloud Keychain)
also need Apple's `com.apple.developer.web-browser.public-key-credential` entitlement in the signed
app, which Apple grants per developer team; a build without it offers security keys only. Tarn
cannot fill passwords from Apple Passwords: macOS gives third-party browsers no API to read them
(AuthenticationServices' password APIs serve credential providers and an app's own domains).

On macOS, [password AutoFill](local-passwords.md) imports a user-selected export into a separate
Keychain service. It has no access to the Apple Passwords database and adds no passkey entitlement.

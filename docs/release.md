# Release process

Releases and nightly builds are built, signed, notarised and published by CI. The signing keys are
secrets of two GitHub environments that only the release workflow's `sign` job enters (threat model
S4); no Mac is needed.

## What CI produces

Every push and pull request runs `.github/workflows/ci.yml`, which builds and tests the shared crates and every client's
new app (macOS, Windows, Linux, iOS, Android; `next` in `packaging/apps.conf`) but publishes nothing. While a release ships
`current`, `release.yml` compiles those apps but no workflow tests them, except the macOS and Windows app in a Chromium update: run their tests ("Checks" in `CONTRIBUTING.md`) before it. Pushing a tag `v*` runs
`.github/workflows/release.yml`, which builds every client, signs the macOS app and both update
feeds ("Signing in CI") and publishes a GitHub release with:

- `Tarn-<tag>.dmg` and `Tarn-<tag>.zip`: the macOS app, signed with the Developer ID certificate and
  notarised; the disk image is the download, the zip what Sparkle installs. `appcast.xml`, the
  signed Sparkle feed.
- `Tarn-<tag>-unsigned.zip`: the same app as `scripts/bundle.sh` built it, before signing.
- `Tarn-<tag>-windows-x64-unsigned.zip`: `tarn.exe` (CEF's sandbox launcher), `tarn.dll` (Tarn,
  `crates/app-dll`, or `desktop/dll` in nightlies) and `tarn-cli-bridge.exe` with the CEF runtime and the licence texts (`scripts/package-windows.sh`,
  with the licence list of that app); `tarn.exe` and `tarn.dll` must carry the same
  certificate, or the launcher refuses the DLL; and
  `Tarn-<tag>-windows-x64-setup-unsigned.exe`, the Inno Setup installer of the same folder
  (`scripts/installer-windows.sh`, Inno Setup pinned by version and SHA-256 in the workflow), which
  users install and the updater downloads. `windows-update.json` and `.sig`, the signed Windows feed.
  `Tarn-<tag>-windows-x64-portable-unsigned.zip`: the same folder with a `tarn-portable` file beside
  `tarn.exe`, which runs without installing and keeps its data in `Data` there
  (`browser_core::portable_dir`). `install.ps1`, which the `assets` job fills in from
  `packaging/windows/install.ps1` (text substitution only): it names this release's installer and
  portable zip with their SHA-256 and refuses a download that differs.
- `tarn_<version>_<distribution>_amd64.deb` (Debian, Ubuntu), the Fedora `.rpm` and the Arch
  `.pkg.tar.zst`, and the portable `tarn-<version>-linux-x86_64.tar.gz`, each built in a clean container
  by `linux/packaging/build-all.sh`.
- `Tarn-<tag>-ios-unsigned.zip` (`nsh package --target ios`, or `mobile/ios/Tarn.xcodeproj` in nightlies, built with Xcode 26.3 and the iOS 26 SDK; the bundle
  carries `PrivacyInfo.xcprivacy` from `mobile/ios` and the toolchain's `DT*` Info.plist keys),
  `Tarn-<tag>-android-unsigned.aab` (`bundleRelease`, for Google Play): unsigned build outputs.
  Protected store jobs sign and upload the iOS bundle and Android AAB after verification ("Store
  submission"). `Tarn-<tag>-android.apk` (`assembleRelease`, for sideloading) is signed by the
  `sign-android` job ("Signing in CI"). Only Quavon UG
  (haftungsbeschränkt) may submit them to the app stores (`LICENSE-APP-STORE.md`).
- CycloneDX SBOMs, one per client, each listing the crates built into it for that client's target
  (`cargo cyclonedx`): `Tarn-<tag>.cdx.json` (macOS app and `tarn-cli-bridge`, plus the embedded
  Sparkle framework and CEF), `Tarn-<tag>-windows-x64.cdx.json` (the DLL crate and
  `tarn-cli-bridge`, plus CEF), `Tarn-<tag>-linux.cdx.json` (the `linux/` workspace, `desktop/` in nightlies, and
  `tarn-cli-bridge`; WebKitGTK and the other system libraries come from the distribution or
  runtime), `Tarn-<tag>-ios.cdx.json` (`mobile/app`; NSH's own platform crates, which
  `nsh package` adds in its generated workspace, are not listed; `mobile/ios` in nightlies), `Tarn-<tag>-android.cdx.json`
  (`mobile/android/rust`), and
  `Tarn-<tag>-android-java.cdx.json`, the APK's and AAB's Java dependencies from Gradle's
  `releaseRuntimeClasspath`, written by the CycloneDX
  Gradle plugin (`-Psbom`) only after the APK and AAB are uploaded; the plugin is resolved but not
  applied in their build. A macOS-only release carries the macOS SBOM alone, an engine update the
  macOS and Windows SBOMs.
- `SHA256SUMS` for every file above.
- `Tarn-<tag>.intoto.jsonl`, SLSA build provenance for the files `SHA256SUMS` lists.

Nothing is published until a maintainer approves the run's `release-signing` deployments (`sign`,
and `sign-android` when the run built Android with a pinned fingerprint). Every build
job first runs `scripts/check-version.sh <tag>` (the macOS and Windows builds skip it for engine
updates, every job for nightly builds), so a release tag needs the same version in the root, `linux/`
and `mobile/` manifests, `mobile/app/nsh.json`, the Android Gradle file, the RPM spec and the
PKGBUILD. Engine updates from `chromium-update.yml` build the macOS bundle and the Windows files,
the two clients on Chromium, so a failing Linux or mobile build never holds back a Chromium security
fix; the `fuzz` and `deny` gates still apply to them, and a failing Windows build stops the release.
A manual run, `gh workflow run release.yml --ref v1.2.3`, builds the macOS bundle alone for a
macOS-only release. It runs `check-version.sh`, so it cannot ship an engine update's tag: when an
engine update's Windows build keeps failing, the macOS fix waits too, until Windows builds again on
`main` and a new engine update or a release from GitHub ships both. It fails unless started on a `v*` tag whose `release.yml` has the `workflow_dispatch`
trigger (older tags cannot use it), and it publishes nothing while a release for that tag exists.

The build jobs hold no `id-token` permission. The macOS `build` job installs nothing unpinned (Ninja
for the Chromium build comes from `scripts/fetch-ninja.sh`, a release download checked against the
SHA-256 pinned there, as in CI); the Windows, Linux and mobile builds still install distribution
packages, Gradle dependencies and, on Arch, Rust from the distribution without a pin (the containers
are pinned by digest and rustup-init by SHA-256). The `sbom` job only writes the SBOMs. The `deny`
job runs `cargo deny check` (advisories, bans, licences, sources) on every workspace of the released
commit, engine updates included, and `sign` waits for it (`SECURITY.md`, "Dependency and code
scanning"). The `assets` job, which runs no build code, downloads each artifact by the ID its
build job reported and accepts only that job's own file names, so no job can replace another
platform's file; it fills the placeholders of `packaging/windows/install.ps1` with the Windows
installer and portable zip it took and their SHA-256 (`sed`, no script from the repository), writes
`SHA256SUMS` and attests every binary (the macOS archives included), the SBOMs, `install.ps1` and
`SHA256SUMS` itself.

The archives are attested (`actions/attest`, predicate type
`https://github.com/Quavon-dev/tarn-browser/attestations/release/v1`, predicate `{commit, tag}`).
A second attestation, SLSA build provenance over every file in `dist`, is published as
`Tarn-<tag>.intoto.jsonl`; it is the one file `assets` adds outside `SHA256SUMS`, and `publish`
verifies it before anything is uploaded.
A tag push, a manual macOS-only run and a call from `chromium-update.yml` build the same
unsandboxed bundle with `TARN_RELEASE_BUILD=1`, which turns on the one-time move out of a sandboxed
install's container.

### Reading a macOS crash report

Release and nightly binaries ship stripped, so a crash report lists Tarn's frames only as
`tarn + <offset>`. The macOS `build` job keeps `tarn.dSYM`, `tarn-chromium-helper.dSYM` and `tarn-cli-bridge.dSYM` as the
run's `dsym` artifact: not attached to the release, but downloadable from the run until its
artifacts expire. Frames of `tarn` resolve against `tarn.dSYM` (`tarn-desktop.dSYM` for a nightly), frames of the `tarn Helper`
processes (GPU, Renderer and the others) against `tarn-chromium-helper.dSYM`, frames of
`tarn-cli-bridge` against its own. Take the artifact from
the run that built the version in the report, check that `dwarfdump --uuid` on the dSYM shows the
UUID in the report's Binary Images line for that image, then resolve each frame with
`atos -o <dSYM> -arch arm64 -l <load address> <frame address>`.

## Reproducible builds

The macOS binaries, `tarn`, `tarn-chromium-helper` and `tarn-cli-bridge`, build to the same bytes from the same commit
wherever the checkout is, as long as its path, Cargo's home, the Rust sysroot and CEF contain no
whitespace or commas (`scripts/bundle.sh` refuses such paths). For a release build,
`scripts/bundle.sh` keeps every build path out of them: `--remap-path-prefix` for the checkout,
Cargo's home, the Rust sysroot and CEF, `-ffile-prefix-map` for the C code that crates build, and
the linker's `-oso_prefix` for the object paths that otherwise feed the Mach-O UUID.
`.github/workflows/reproducible.yml` builds them weekly from two checkouts at different paths, the
second with its own Cargo home, and fails if they differ. It compares the apps a release ships, not
a nightly's (`packaging/apps.conf`). The rest of the bundle and the zip are not
compared.

To rebuild a release yourself (one built since `scripts/bundle.sh` sets these flags), check out its
tag on macOS with the Xcode and Rust versions `release.yml` names, set the environment of its
`build` job (`TARN_SIGN_IDENTITY=none`, `TARN_RELEASE_BUILD=1`,
`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`, `CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO=packed`), run
`scripts/bundle.sh` and compare `target/release/Tarn.app/Contents/MacOS/tarn` and
`Contents/Frameworks/tarn Helper.app/Contents/MacOS/tarn Helper` with the same files in
`Tarn-<tag>-unsigned.zip`. The signed `Tarn-<tag>.zip` differs only by the code signature. The
Windows, Linux, iOS and Android builds are not checked for this yet.

## Nightly builds

`.github/workflows/nightly.yml` builds the head of `main` every night at 02:23 UTC with
`release.yml` (`nightly: true`), for every client. It skips the night when the `nightly` tag
already names that commit and the nightly's version (from its `windows-update.json`) is based on
the highest release, and builds nothing unless the CI run of that push to `main` succeeded. A
release therefore reaches the Nightly channel by the next night as a nightly above it, even when
`main` has not moved since.
`gh workflow run nightly.yml` builds at once, also a commit the nightly already holds, and fails
while CI on that commit has not succeeded.

Each build replaces the pre-release `nightly` and its tag with the files of a release, named
`Tarn-nightly-…`, signed and notarised in the `nightly-signing` environment without approval, with
`appcast.xml`, `windows-update.json`, `SHA256SUMS` and the attestation, whose predicate names the
tag `nightly`. Its macOS and Windows apps carry the version `<latest release>.<run number>`
(`TARN_BUILD_VERSION`, `0.0.0.<run>` before the first release); the Linux packages keep the
manifests' version. Users get nightlies through
the Nightly channel ("Update channels" below).

`packaging/apps.conf` decides for every client which apps a nightly and a release ship
(`scripts/shipped-apps.sh`). Nightlies ship the next ones: `desktop/` on macOS, Windows and Linux and
`mobile/ios/Tarn.xcodeproj` on iPhone and iPad, under the same names, app IDs, data folders and
feeds, so they install as updates; releases ship them once its `release` line says `next`. The AUR
package and the Flatpak follow the `release` line; the Flathub manifest needs
`linux/packaging/build.sh`, so its tag must name a release that contains it. A nightly Linux package has the version of the
release before it, so a package manager reinstalls rather than updates it. Android has one app. On macOS the next app keeps the site data of Chromium tabs in
a folder of its own (`Chromium-OSR`) and deletes the old one at its first start, so sign-ins there are
asked for again and what sites stored there is lost; WebKit tabs keep both. Going back from a nightly to
a release that ships `crates/app` leaves `Chromium-OSR` behind: that app does not know the folder, so
neither deleting a profile nor deleting everything reaches it, and users delete the folder by hand.

The release notes open with an install line naming
the macOS, Windows and Linux files and, while a sideload certificate is pinned, the Android APK;
the repository variables `TESTFLIGHT_NIGHTLY_URL` (a `testflight.apple.com/join/…` link) and
`PLAY_TESTING_URL` (Tarn's `play.google.com/apps/testing/de.quavon.tarn` or store page link) add
the TestFlight and Play open testing links when set, and an unset one is left out; any other value
fails the publish. The latest-release feeds never name a pre-release and
`linux-repo.yml` takes only published releases that are not pre-releases. A release the workflow
token creates starts no other workflow. The `nightly` tag is outside the `v*` ruleset, since the
workflow token moves it; anyone with write access can move it too, so the attestation, not the tag,
names the commit a file was built from. A plain `git fetch --tags` refuses the moved tag;
`scripts/publish-release.sh` fetches only `v*` tags. The workflow token cannot point a tag at a
commit whose `.github/workflows` differ from `main`'s, so when `main` changes a workflow while a
nightly builds, that build is not published (a manual run fails) and the next night builds `main`;
a change in the seconds after the last check fails the run instead. When moving the tag is refused,
the build deletes it and creates it again at the new commit, and for those seconds the pre-release
is a draft the feeds cannot reach. A run that fails there leaves the draft, which the next night
builds again, also when `main` has not moved, and publishes.

## Signing in CI

`release.yml`'s `build` job builds the macOS bundle unsigned (`TARN_SIGN_IDENTITY=none`). The
`fuzz` job builds the fuzz targets of the exact commit being released with the ClusterFuzzLite
image and runs each one for 60 seconds, three at a time, under AddressSanitizer from its seeds; a crashing input is
uploaded as the `fuzz-crashes` artifact. Every release path (tag, Start release, engine update,
nightly) goes through it, and `sign` does not start unless it passed. The `sign` job, which runs
no build code, enters the `release-signing` environment (`nightly-signing` for nightly builds)
and:

1. imports the Developer ID certificate into a temporary keychain with a random password, stores the
   notary API key as the notarytool profile `tarn-notary` in it and writes the update key to a file
   under `RUNNER_TEMP`;
2. signs the bundle inside out with `scripts/codesign-app.sh` (Sparkle, CEF, the helpers with their
   entitlements, the app; hardened runtime and a secure timestamp), checks the entitlements
   (`scripts/check-entitlements.sh`), notarises and staples it (`scripts/notarize.sh`);
3. writes `Tarn-<tag>.zip`, the disk image `Tarn-<tag>.dmg` (`scripts/dmg.sh`, signed, notarised and
   stapled) and the signed `appcast.xml` (`scripts/appcast.sh`);
4. when the run built Windows, writes `windows-update.json` and `.sig` for that run's unsigned
   installer (`scripts/windows-feed.sh`);
5. deletes the keychain and the key files.

Android installs no unsigned APK. When the run built Android, `fuzz` and `deny` passed and
`ANDROID_SIDELOAD_CERT_SHA256` in `release.yml` is set, the `sign-android` job, which runs no build
code and checks out nothing, enters the same environment and signs the `android` job's APK with
`apksigner` (build-tools 36.0.0 from the runner image, which also aligns native libraries to
16 KiB pages) and the sideload key (`ANDROID_SIDELOAD_*`). `Tarn-<tag>-android.apk` is published
only when the signature's single certificate matches that pin, and the keystore is deleted when
the job ends. Pin the fingerprint in `release.yml` and `SECURITY.md` in the same commit, before
the first release with an APK. While the pin is empty the job is skipped, the `android` job warns
and the release carries no APK; a pin without the secrets, or a certificate that differs, fails
the run. Like `sign`'s files, the signed APK is a run artifact before it is published, which
anyone who can read the run may download. Nightly and release APKs share this key and the package
name, so a nightly APK installs as an update over a sideloaded release. With a pin set, a release
needs this job's `release-signing` deployment approved as well as `sign`'s.

The `assets` job takes the signed files with the rest, writes `SHA256SUMS` and attests them, and
`publish` publishes the release, marks the highest published version as the latest release (an older
one finishing late never takes over the feeds), gives that release the newest signed Windows feed of
the recent releases (a macOS-only release carries the feed and `install.ps1` that were latest when
it started; a newer feed brings its release's `install.ps1` along), and starts `linux-repo.yml`;
the `homebrew` job then updates the cask ("Homebrew"). It does so holding the branch `release-latest-lock`, which it deletes
afterwards; delete it by hand only if a cancelled run left it behind, then re-run that run's
`publish`, which finishes a release it had already created. A tag whose message has the line
`critical` marks both feeds critical.

To release from GitHub, raise the version in every client in a pull request and rename `##
[Unreleased]` in `CHANGELOG.md` to `## [<version>] - <date>` (`scripts/check-version.sh` checks
both; that section becomes the release notes), merge it, wait for its CI on `main`, then run Actions
› Start release (tick "Security release" for a critical one). `start-release.yml` checks that CI
passed on `main`'s latest commit, that every version file carries the same version and that
`v<version>` does not exist, then calls `release.yml` for every client. Approve the run's
`release-signing` deployments, `sign` and `sign-android`, once its builds have finished (decline neither: `assets` needs both): the `sign` job creates the tag
`v<version>` with the update app (the tag ruleset lets the app create `v*` tags, not GitHub
Actions), signs, and the release is published a few minutes later. If a later job fails after the
tag exists, re-run the failed jobs; to start over, a maintainer deletes the tag first.

The same release can start from a maintainer's machine: `scripts/publish-release.sh` (with `git`
and `gh`) runs the same checks, pushes a signed tag `v<version>` (`--critical` for a security
release) and points to the run, whose `release-signing` deployments are approved the same way.

`scripts/notarize.sh` refuses an ad-hoc signature, a signature that is not "Developer ID
Application", one without a secure timestamp or without the hardened runtime, and anything
`codesign --verify --deep --strict` rejects. It submits a zip with `notarytool submit --wait`,
fails unless the status is `Accepted`, staples the ticket, runs `stapler validate`, and fails unless
`spctl -a -vv -t execute` reports `source=Notarized Developer ID`. `scripts/dmg.sh` refuses an app
`spctl` does not report as notarised, packs it beside an `Applications` link into an HFS+ disk
image named Tarn (`scripts/dmg-layout.sh` has Finder lay out the window over
`packaging/dmg-background.tiff` and adds the volume icon; it refuses while another volume named Tarn
is mounted), signs, notarises and staples the image, fails unless `spctl -t open` reports it
notarised, and mounts it to check it holds exactly those two items plus the window layout
(`.DS_Store`, `.background`, `.VolumeIcon.icns`) with the app's signature intact.
Sparkle updates use the zip.

## Updates (Sparkle)

`scripts/bundle.sh` embeds Sparkle as pinned in `packaging/sparkle.lock` (version, release date,
download host and the SHA-256 of the release archive; `scripts/fetch-sparkle.sh` refuses any other
host or hash and a framework that cannot verify a signed feed). The pinned version is 2.10.1,
whose archive digest matched the one GitHub lists for the release asset. To move to a newer
Sparkle, read its changelog and change the lock in a reviewed pull request.

The bundle carries Sparkle's installer service only (`Installer.xpc`); the downloader service is
removed because the unsandboxed app downloads updates itself. Its Info.plist sets
`SUEnableInstallerLauncherService`, `SUEnableAutomaticChecks` and `SUAutomaticallyUpdate` (daily
checks and installs without asking), `SUVerifyUpdateBeforeExtraction` and
`SURequireSignedFeed`. The app runs without the App Sandbox, so it holds none of the mach-lookup
exceptions Sparkle's sandboxing guide names.

`packaging/updates.conf` names the feed
(`https://github.com/Quavon-dev/tarn-browser/releases/latest/download/appcast.xml`, the
`appcast.xml` of the latest published release) and the public key since 2026-11-14. Update checks
stay off in a build whose `updates.conf` lacks either, and in debug bundles, which never get the
feed and key so Sparkle cannot replace them with a release; `bundle.sh`
then writes them into Info.plist as `SUFeedURL` and `SUPublicEDKey` and refuses a feed that is not
an https URL or a key that is not 44 base64 characters. The app loads Sparkle only when both are
present and valid (`platform::updater::configured`), so an unconfigured or unbundled build never
starts it, and its delegate answers `feedURLStringForUpdater:` with the Info.plist feed, which
Sparkle asks before any feed URL stored in user defaults; Settings › Advanced then shows "Not set up in this build" and Tarn › Check for Updates…
is disabled.

Tarn installs an updater delegate (`platform::updater`). It records the time of each check whose
appcast signature Sparkle verified (`signingValidationStatus` "succeeded") and whose appcast lists
an item with a `sparkle:version` at least the running `CFBundleVersion`
(`platform::updater::lists_current`: dot-separated numbers, anything else only matches itself;
kept in the setting
`update_feed_verified`, so it survives a relaunch without network; a stored time after the
launch time is dropped) and when a check found a critical update (setting
`update_critical_found`, cleared by running another version), which then waits for a relaunch. Both feed the Chromium staleness gate
(`browser_core::staleness`): no verified check yet on a new install, none for seven days, or a critical update
found and not installed after two days, closes Chromium tabs. A feed that is not signed with
`sign_update appcast.xml` therefore never counts as verified. The signature carries no date: a
replayed appcast from before the running version no longer counts, but one that lists the running
version still does and can hold back a newer (critical) release until the 28-day limit, so the
feed URL must stay https. The appcast must list each release when it ships: a build the feed does
not list yet gets no verified check: a new install of it never opens Chromium, and an update to it
loses Chromium seven days after the last verified check.
A feed Sparkle cannot fetch (the repository is private) never verifies, so such a build never
opens Chromium. `TARN_LOCAL_CHROMIUM=1` at build time (`browser_core::staleness::LOCAL_BUILD`)
treats a bundle like a debug build: each launch counts as a verified check, so only the 28-day
limit from `packaging/cef.lock`'s `release_date` closes Chromium. It is for a maintainer's own
bundles; a build with `TARN_RELEASE_BUILD` set refuses to compile with it, and the release
workflow never sets it.

The key pair was made on the maintainer's Mac on 2026-11-14 with `generate_keys --account
dev.tarn.browser`. Its private key, exported with `generate_keys --account dev.tarn.browser -x
<file>`, is the secret `SPARKLE_ED_PRIVATE_KEY` of both signing environments; keep a copy in offline
storage, since losing the key means users can no longer update.

`scripts/appcast.sh` checks the copy it signs and refuses an archive holding anything but a
`Tarn.app` folder, an app that `spctl` does not report as notarised, one not signed by team
CFV35FGSHF, another bundle ID and a version other than the tag's (`TARN_BUILD_VERSION` for the
nightly), runs `generate_appcast` with the key file in `TARN_ED_KEY_FILE` (one item, the archive's
`sparkle:edSignature` and the feed signature, since Info.plist requires a signed feed), checks the
feed with `sign_update --verify` and writes `appcast.xml` next to the archive. Users' feed is the
latest published release's `appcast.xml`; a build no published feed lists never opens Chromium on a
new install and loses it seven days after the last verified check on an updated one.

### Update channels

Settings › Advanced › Nightly builds (in `desktop/` Settings › About; macOS and Windows, setting `nightly_updates`) switches the
updater to the same feed files in the `nightly` release (`platform::updater::nightly_feed`).
Nightly builds have the version `<latest release>.<nightly run number>`, so each nightly is newer
than the release it follows and older than the next one. The nightly feeds carry their channel
inside the signed bytes (`sparkle:channel` `nightly` from `generate_appcast --channel`, and
`"channel":"nightly"` in `windows-update.json`): on the Release channel Sparkle offers no item of
that channel (`allowedChannelsForUpdater:`) and the Windows updater refuses such a feed, so a
nightly feed put into a release is never offered to Release users. Back on the Release channel a
nightly counts the release feed as current for its release version
(`platform::updater::channel_version`) and stays on until a later release, since no updater
installs a lower version. On Windows, switching channels drops an installer already downloaded
from the other one; on macOS an update Sparkle has already downloaded still installs at quit. A nightly downloaded
by hand starts on the Release channel until the switch is turned on. Linux packages update through
the package manager and iOS and Android through their stores, so they have no channel switch
(`docs/nsh-plan.md`, `docs/mobile-plan.md`).

What the pinned Sparkle does with the feed signature (headers of 2.10.1,
`SPUAppcastSigningValidationStatus.h`): with `SURequireSignedFeed` the feed is checked against
`SUPublicEDKey`. If the check fails, Sparkle still offers the feed's items in a fallback mode (no
critical or informational marking, no release notes or links); the archive itself must still carry
a valid EdDSA signature and a higher version. Sparkle reports the result per appcast
(`SUAppcast.signingValidationStatus`) to an updater delegate, which Tarn installs (above).
`SUSignedFeedFailureExpirationInterval` exists in the binary; its behaviour was not
checked and Tarn does not set it.

## Windows release (maintainer)

CI signs the update feed, not the installer (below). Authenticode signing by hand with
`scripts/sign-windows.ps1` needs the Windows SDK (`signtool.exe`), Inno Setup 6 (`ISCC.exe`,
per-user install is enough) and one of:

- a code signing certificate in the user's certificate store (`Cert:\CurrentUser\My`, a hardware
  token's certificate included), chosen by its SHA-1 thumbprint;
- Azure Trusted Signing: the `Azure.CodeSigning.Dlib.dll` of Microsoft's Trusted Signing client
  tools, a `metadata.json` naming the endpoint, account and certificate profile, and an Azure
  login the client can use (`az login`). No secret goes into the repository or a script argument.

The installer (`packaging/windows/tarn.iss`) installs per user (no administrator) into
`%LOCALAPPDATA%\Programs\Tarn` with a Start menu entry and an uninstaller. It packages whatever
folder `scripts/package-windows.sh` made, first deleting the old version's DLLs, `.pak`, `.bin`,
`.json` files and `locales`. Before it replaces files it waits up to 30 seconds for any `tarn.exe`
running from that folder to quit, and stops without changing a file if one still runs. An agent's
`tarn.exe --mcp` relay does not count: it is ended just before. With `/TARNUPDATE`
(the updater runs `<setup>.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TARNUPDATE` after Tarn
quit) it starts Tarn again when done. The uninstaller refuses while Tarn runs and keeps the data
folder `%LOCALAPPDATA%\Tarn` unless the user answers Yes to deleting it (a silent uninstall keeps
it).

Every release ships the unsigned installer CI built, `Tarn-<tag>-windows-x64-setup-unsigned.exe`.
The `sign` job signs it and writes the feed (`scripts/windows-feed.sh`): the version, the installer's
URL in this repository's release downloads, its SHA-256, length and Ed25519 signature, signed again
as a whole into `windows-update.json.sig` (`scripts/windows-feed.test.sh` covers the format and
each refusal). The client checks the Ed25519 signatures, length and SHA-256, not Authenticode.
No code-signing certificate is set up, so Windows warns about an unknown publisher on a fresh
install; `scripts/sign-windows.ps1` (Authenticode, run by hand on Windows) is kept for when one is,
but a feed for its signed installer needs the update key, which only the signing environments hold.

Windows builds read the feed from the latest published release
(`https://github.com/Quavon-dev/tarn-browser/releases/latest/download/windows-update.json`), so
every release carries all three files; an engine update (`chromium-update.yml`) builds and signs
its own. A macOS-only run builds no Windows files; its `publish` job carries the latest release's
`windows-update.json` and `.sig` over unchanged (they are not in that release's `SHA256SUMS`, which the `assets` job wrote before; their Ed25519 signature covers them), which stay valid, so Windows keeps a verified feed; without them Windows checks
fail: new installs open no page, and existing ones close Chromium seven days after their last
verified check. The same step carries the latest release's `install.ps1` over, which still names
that release's Windows files by tag and SHA-256, so the install command keeps working (it is
attested with that release, not in this release's `SHA256SUMS`); when
`publish` gives the latest release a newer Windows feed, it copies that release's `install.ps1`
along, unless the latest release's names a newer tag. Either way the script must first match the
`SHA256SUMS` attested for the tag it names, by `release.yml` run from that tag or `main` on a
GitHub-hosted runner (`scripts/attestation.sh`). Windows still needs a release with its own files
within 28 days of each Chromium update, since the staleness gate also closes Chromium by its age;
an engine update is one. Users of the Rune desktop shell may go on for 14 more days (threat model
S45), but not once a release is in the feed: one that does not bring a newer Chromium closes their
pages until they install it, and then the 14 days still count from the same limit.
`scripts/sign-windows.ps1 -Check` checks a release feed by hand; the authority is the client's own verification (`crates/platform/src/updater/windows.rs`). `scripts/sign-windows.test.ps1` (run by the
`windows` CI job) checks the Ed25519 verification against RFC 8032's test vectors and the feed
format.

## Homebrew

`brew install --cask quavon-dev/tarn/tarn` reads `Casks/tarn.rb` in the tap repository
`Quavon-dev/homebrew-tarn`. After `publish`, `release.yml`'s `homebrew` job renders the cask from
`packaging/homebrew/tarn.rb.in` (`scripts/homebrew-cask.sh`) with the disk image's SHA-256 from the
attested `SHA256SUMS`, and pushes it to the tap; it always names the latest release, so a run
replaced in the job's queue loses nothing (never a nightly). The cask sets `auto_updates true`, so Sparkle keeps updating the app and
`brew upgrade` leaves it alone. Setup, once, by a maintainer:

1. Create the public repository `Quavon-dev/homebrew-tarn` with one commit on its default branch.
2. Add a deploy key with write access there (`ssh-keygen -t ed25519 -N ''`), and nowhere else.
3. Create the `homebrew-tap` environment here (deployments from `v*` tags and `main`) holding the
   private key as `HOMEBREW_TAP_DEPLOY_KEY`.

Without the secret the job notes that the cask was not updated and succeeds. Until the tap exists,
`scripts/homebrew-cask.sh <tag> <dmg sha256> Quavon-dev/tarn-browser` prints the cask for a manual
commit.

## Store submission (protected CI)

`mobile-store.yml` signs published stable releases and submits them to App Review and the Google
Play production track, each released once Apple or Google approves it, and the `nightly`
pre-release for TestFlight external testing and Google Play open testing.
It runs only by `workflow_dispatch` on `main`, never on a release tag or pull request.
After a full release is published, `release.yml` dispatches it explicitly: GitHub suppresses release
webhooks created with `GITHUB_TOKEN`. `release-published.yml` also dispatches for releases published
outside that workflow, only when both mobile assets and `SHA256SUMS` exist; such a release goes to
App Review and Play production the same way. A release published before those files are attached
starts no store job, and attaching them later does not either: a maintainer then runs
`gh workflow run mobile-store.yml --ref main -f tag=vX.Y.Z -f platform=both`. After a nightly build,
`nightly.yml`'s `mobile-store` job, which holds only `actions: write` and `contents: read`,
dispatches it with `tag=nightly` when the published nightly carries the version that run built; no
store credential reaches `nightly.yml` or its builds. macOS-only releases never start store uploads. Publishing a stable release therefore puts it in
review on both stores without a further step (`AGENTS.md`, "Store releases"); the store listing,
screenshots and App Review information are kept up to date by hand in each console.

Each platform enters its own protected environment and checks out the dispatch's exact `main`
commit, with credentials persistence disabled. Before any signing secret is placed in a step's
process environment, `scripts/mobile-store.py` downloads that platform's unsigned artifact and
`SHA256SUMS` from the published release. Both must have valid GitHub attestations from
`release.yml`, on GitHub-hosted runners, with a signer identity at `main` or that release tag (only `main` for the nightly).
The certificate's source digest must match the resolved release commit, and the verified custom
predicate must name the requested tag and that commit; the artifact must also match the attested
checksum file. For the nightly the tag's commit must be on `main`, and its version comes from the
`windows-update.json` that the attested checksum file lists; a nightly not built on the highest
release fails. A release fails unless it is the highest release and the current nightly is not yet
built on it: a nightly built on a release carries a higher build number, so a release's store job,
which starts once the release is published, has to finish before the next nightly (02:23 UTC);
otherwise release the next patch. A release whose store job
cannot read the nightly's `windows-update.json`, or finds no `X.Y.Z.RUN` version in it, for example
while a failed run left the nightly as a draft, fails too. Each store run is named `Mobile stores <tag> <platform>`, and just before
its upload (iOS before `altool`, Android before the Play edit) each side checks the other: a release
repeats its checks and fails while a nightly store run is queued or running, and a nightly fails
unless it is still built on the highest release and no release store run is queued, waiting or
running. Whichever checks second refuses, so the two never upload out of order; run the refused
one again afterwards, unless the current nightly is by then built on the release that was refused,
which then needs the next release. Each tag has its own concurrency group. The store environments
need no reviewer's approval, so nightly store uploads run on their own after each nightly and a
release's store upload starts once the approved release is published. `nightly.yml` refuses a
full re-run, because the run number is the nightly's build number and a re-run could pair it with a
newer `main`; a re-run of only its failed jobs keeps the commit and version `find` chose, so it
publishes the nightly and starts its store upload; when a newer nightly has been published since,
that one stays and nothing is uploaded.
Do not re-run a `mobile-store` job that succeeded: it would start a second upload of the same build
number, which the stores refuse. When its `find` job failed, start the workflow again. `find` builds
the commit its run started from, as the attestation names that one. A scheduled run skips a commit
older than the one the `nightly` tag names and a manual run fails on it; a manual run may rebuild the
nightly's own commit under a new run number. The dispatch passes the nightly's version, and both
store jobs refuse at verification a nightly that has been replaced since. A release store run given
a `version` input is refused, and a malformed `version` is refused before any request. Re-running a
failed `ios-testflight` job long after its run gives testers that run's nightly, which may be older
than the current one. Drafts, prereleases other than the
nightly, moving tags and releases without both mobile files fail closed. Only the trusted script from `main` executes;
no build tools, dependency installers or released code run in any credential job.

The stores refuse a build number they already have, so `release.yml` writes it into the iOS
bundle (`CFBundleVersion`) and `mobile/android/host/build.gradle.kts` (`versionCode`) as it builds,
from `scripts/mobile-store.py build-numbers`: `(major × 10000 + minor × 100 + patch) × 100000 + run`,
where `run` is 0 for release `vX.Y.Z` and the nightly's run number for nightly `X.Y.Z.run`, which is
built on the highest release. Release 0.1.9 is 10900000, the nightly after it 10900140 and release
0.1.10 11000000, above every nightly before it. Major, minor and patch stay below 100 and the run
below 100000; Play's limit of 2100000000 is reached at 2.10.0. The hand-typed `build` and
`versionCode` serve local builds only, and a release built before this scheme (0.1.8 and earlier,
with build 9) cannot go through the store job again. A nightly's iOS version is the next patch (0.1.10 for
0.1.9.140), as Apple takes no build for a version it has released; its Android `versionName` is the
nightly's version, as on the desktop Nightly channel. The sideload APK carries the same versionCode,
so a sideloaded nightly installs over the release it is built on, but that release does not install
over the nightly: Android refuses the lower number until the next release. iOS checks the build number in `Info.plist` before signing; Android signs the AAB and compares the
expected versionCode with Play's answer after the upload, before it sets the track.
Rerunning a successful release upload is not idempotent: the stores reject an existing build
number. For a nightly whose iOS upload succeeded but whose TestFlight group step failed, re-run that
failed `ios-testflight` job: it reuses the verified upload's version. For a release whose iOS upload
succeeded but whose App Review step failed, re-run that failed `ios-app-review` job: it finds the
uploaded build and continues: it prepares the version again while it is still being prepared, adds
it to the review submission unless an earlier try already did, and submits. After one platform fails,
retry only it:

```sh
gh workflow run mobile-store.yml --ref main -f tag=vX.Y.Z -f platform=ios
# platform can also be android or both; for the nightly, -f tag=nightly -f version=X.Y.Z.RUN
```

### iOS: App Review and TestFlight

The `ios-store` environment holds base64 `IOS_DISTRIBUTION_P12` and
`IOS_PROVISIONING_PROFILE`, the P12's `IOS_DISTRIBUTION_PASSWORD`, and raw P8 `ASC_API_KEY`.
Environment variables `ASC_KEY_ID` and `ASC_ISSUER_ID` identify the App Store Connect team API key.
The configured app is `de.quavon.tarn`, App Store Connect app `6835617312`, Apple team `CFV35FGSHF`.
The dedicated team API key `Tarn GitHub Releases` uses App Manager rather than Admin. Apple team
API keys apply to every app on the team and cannot be restricted to Tarn; the `ios-store`
environment, limited to `main`, and the trusted workflow are the boundary around that wider credential.

The job validates an unexpired App Store distribution profile with the exact team and app
identifier, no debug entitlement and no development/ad-hoc device list. It rejects ZIP traversal,
links and nested code (Tarn's bundle currently has no frameworks or extensions), caps extraction at
1 GiB and 20,000 ZIP entries, checks the bundle
version and build number against the release tag or the nightly's version, and signs with the one imported identity whose certificate the
profile lists, which must be an Apple Distribution or iOS Distribution (`iPhone Distribution:`)
certificate. Before secrets are exposed, the job downloads Apple's public
[WWDR G3 intermediate](https://www.apple.com/certificateauthority/AppleWWDRCAG3.cer), verifies
SHA-256 `dcf21878c77f4198e4b4614f03d696d89c66c66008d4244e1b99161aac91601f`, and later imports it
into the temporary signing keychain alongside the leaf certificate/private key. It checks that the
leaf issuer matches G3 and requires a valid code-signing identity rather than relying on P12 import
success; both certificate kinds must be issued by G3. Apple [identifies G3 as the Apple Distribution intermediate](https://developer.apple.com/help/account/certificates/wwdr-intermediate-certificates/);
its availability is explicit rather than dependent on a runner image's Xcode initialization. `codesign` signs
only the verified bundle with the profile's entitlements; `altool` validates and uploads the IPA.
For a release, the separate `ios-app-review` job, which never sees the signing certificate,
verifies the release again on its own runner, as `ios-testflight` does for the nightly, and then waits
up to 40 minutes for the build to be processed, checks that the tag is still the highest published
release, then reuses the version's App Store version while
it is still being prepared or creates it, sets it to release once Apple approves it, attaches the
build, sets What's New in every localisation (with a link to the GitHub release) once an earlier
version is on the App Store, adds the version to the open review submission or a new one, and
submits it. It refuses an open submission that holds anything else, or more than one open
submission, so it never submits what it did not verify. A version already in or through review with
the same build is left alone; one with another build, or a rejected one, fails the job,
and a maintainer resubmits it in App Store Connect after answering App Review. App Store
Connect accepts only one version in preparation at a time, so a release fails while an earlier one
is still being prepared. For the nightly, the separate `ios-testflight` job, which never sees the signing certificate,
talks to the App Store Connect API with a JWT of at most 15 minutes, signed with the same key by `openssl` (ES256): it waits up to
40 minutes for the build to be processed and 15 for it to be ready for external testing, sets the build's What to Test text (en-US) and submits it for Beta App Review when Apple asks for one (`READY_FOR_BETA_SUBMISSION`;
a build already in or through review needs none), and adds it to the one external TestFlight group
named `Nightly`, the group `mobile-store.yml` names. It fails when that group is missing, internal
or not unique, and never calls an App Store version or review endpoint. Create the group in App
Store Connect with its testers, and fill in the Test Information that Beta App Review needs, before
the first nightly upload. The default-browser entitlement needs Apple's approval and a matching
profile before signing. Temporary keychains, profiles, keys and bundles are deleted on exit and
in an `always()` cleanup step; nothing signed is uploaded as a GitHub artifact.

### iOS: App Review information

App Review (Guideline 2.1, Information Needed) asks for the following in App Store Connect ›
the version › App Review Information › Notes, and for a screen recording. A maintainer pastes the
text and resubmits by hand. Before pasting, recheck items 2 and 4 against `PRIVACY.md` and
`docs/mobile-plan.md`: the iOS build blocks ad and tracker hosts with the signed filter lists once it
has downloaded them, and contacts GitHub for them once a day while Filter-list updates is on; the
text must say so while that holds.

The recording is made on a physical iPhone or iPad running the latest iOS, starts by launching Tarn
from the Home Screen, and shows: opening a site from the address field, a typed or pasted address
whose tracking parameters are removed and Copy Clean Link, the Shield card and switching the Shield
level, opening and switching tabs (in the Touch and the Gestures layout), a private space, Settings
› Appearance with a theme change, and clearing browsing data.

```text
1. Screen recording: attached (physical device, latest iOS, starts at app launch). Tarn has no
account registration, login or account deletion, no user-generated content and no paid content
or purchases, so none of those flows exist to show.

2. Purpose and audience: Tarn is an open-source web browser for people who want to browse
privately. Its Shield removes tracking parameters from the addresses you open and from links you
copy, and keeps web pages from reaching devices on your local network; at the Strict level it
also upgrades connections to HTTPS, and at Lockdown it turns off JavaScript. Private spaces keep
their data apart and delete it when they close. It also offers reader mode, tab spaces, themes
and a gesture-driven layout. Shield also blocks ads, trackers, cookie banners and known malware
sites with open-source filter lists (EasyList, EasyPrivacy and others), which Tarn downloads signed
from GitHub and verifies on the device. Tarn has no account, sign-in, telemetry or advertising.

3. Setup and access: no login, account or sample files are needed. Launch the app, type an
address or a search into the address field and browse. The shield button shows the Shield card
and changes the level. Settings › Appearance › Layout switches between the Touch and the
Gestures layout. The optional AI assistant is off until the user turns it on and then needs the
user's own Anthropic API key; it is not needed to review the app.

4. External services: the websites the user opens (site icons come from those sites too); the
fraudulent-website check WebKit performs through Apple, which relays Google Safe Browsing and
sees only shortened hashes of addresses; GitHub (Releases of github.com/Quavon-dev/tarn-browser)
once a day for the signed filter lists while Settings › Protection › Download filter-list updates is
on (the default), and GitHub (that repository or one the user names) when the user installs, or
checks for updates of, a theme or extension; Anthropic only if the user enables the AI assistant with their own key. There are
no data providers, authentication services, payment processors or analytics.

5. Regional differences: none. The app works the same in every region.

6. Regulated industry or third-party material: not applicable. Tarn is open source (GPL-3.0
or later, with the App Store permission in LICENSE-APP-STORE.md); Quavon UG
(haftungsbeschränkt) publishes it.
```

### Android: Play production and open testing

The nightly uploads from the `android-store` environment and a release from `android-release`. Each
holds base64 `ANDROID_UPLOAD_KEYSTORE`, `ANDROID_UPLOAD_KEYSTORE_PASSWORD`,
`ANDROID_UPLOAD_KEY_ALIAS` and `ANDROID_UPLOAD_KEY_PASSWORD`, the same upload key in both.
This is the Play upload key; Google Play App Signing retains the separate app signing key.
`jarsigner` signs only the attested AAB and verifies its signature. The sideload APK is never signed
or uploaded by this workflow; `release.yml` signs it with its own sideload key ("Signing in CI"),
whose certificate fingerprint `SECURITY.md` lists.

Google authentication uses GitHub OIDC through the official `google-github-actions/auth` action,
pinned to v3.0.0 commit `7c6bc770dae815cd3e89ee6cdf493a5fab2cc093` (Apache-2.0). This action is
needed to exchange GitHub's identity for a short-lived Google OAuth token without a stored
service-account key or custom cryptography. No credentials file is created. Environment variables
`GCP_WORKLOAD_IDENTITY_PROVIDER` and `GCP_SERVICE_ACCOUNT`, set in each environment, select the
provider and account; the job stops before downloading the release while either is unset.
The provider must restrict tokens to this repository's immutable repository/owner IDs, `main`,
the `android-store` and `android-release` environment subjects, and the exact
`Quavon-dev/tarn-browser/.github/workflows/mobile-store.yml@refs/heads/main` workflow identity.
Each environment has its own service account and `android-release` its own provider, which accepts
only that environment's subject. Grant `roles/iam.workloadIdentityUser` on each account only to its
own environment's principal, never to a repository-wide `principalSet`; with this repository's
immutable subject claims the release principal is
`principal://iam.googleapis.com/projects/<number>/locations/global/workloadIdentityPools/<pool>/subject/repo:Quavon-dev@200292274/tarn-browser@1459201560:environment:android-release`.
Enable the Android Publisher API and IAM Credentials API, and invite both emails in Play Console
with access only to Tarn: the `android-store` account gets "Release apps to testing tracks" and
nothing higher, the `android-release` account "Release to production, exclude devices, and use Play
App Signing". Play then refuses a nightly on the production track even if the script picked that
track; the workflow's choice of environment for the nightly is what keeps it on that account.

The standard-library uploader creates an edit, uploads the AAB, compares Play's returned SHA-256
with the signed file and the build number with the expected one, sets only the `production` track
for a release, at full rollout, or the open testing track (`beta`) for the nightly, validates and commits the edit. The commit
explicitly requests `changesInReviewBehavior=ERROR_IF_IN_REVIEW`, so an existing review causes failure instead of being
cancelled. Neither commit requests `changesNotSentForReview`, which Google rejects for an app
without managed publishing, so Google reviews what each commit changes, and both the production
release and the open testing release go out as `completed` once approved; Play takes no `completed` release
from an app still being set up, so the nightly's Android upload fails until that setup and the first
release are done. A nightly or release upload also fails while Google still reviews an earlier change.
Unsupported or rejected parameters fail the upload; the workflow never retries with those guards
removed. Complete any required review in Play Console. A failed edit is discarded when possible;
it otherwise expires. API errors name the failing call and report its HTTP status with Google's
error status and message (printable ASCII, at most 300 characters), never the rest of the response
or a token; the job log is public, so the message is all it shows. A successful upload means the
release is in Google's review, not yet published.
If Google requires the initial bundle/release to be uploaded in Play Console before API access,
complete that bootstrap there, then use a release with a higher version code.

Reference: [Apple build uploads](https://developer.apple.com/help/app-store-connect/manage-builds/upload-builds),
[Google federation action](https://github.com/google-github-actions/auth),
[Play tracks](https://developers.google.com/android-publisher/tracks) and
[Play edit commit](https://developers.google.com/android-publisher/api-ref/rest/v3/edits/commit).

## Repository settings (maintainer)

Applied by hand in the repository and organisation settings; no workflow changes them. Check them again after any change to the workflows or runners.

- [ ] Ruleset on `main`: require a pull request (one approval, review from Code Owners,
      approval of the most recent reviewable push, dismiss stale approvals when new commits are
      pushed, every review conversation resolved,
      CodeRabbit's included), require the status checks `check`, `macos`, `windows`, `nsh-shared`,
      `ios`, `android`, `linux`, `flatpak`, `deny`, `coverage` and `dco` from GitHub Actions (all
      in `ci.yml`, which runs on every pull request and merge queue entry; `macos`, `windows` and `linux` each stand for every desktop job; a job the change
      does not touch is skipped and counts as passed, and so is every build of a queue entry whose
      pull request holds all of `main` and whose latest run, into `main`, passed) without requiring the branch to be up to
      date, require a merge queue that merges with merge commits (`dco` exempts a clean merge
      commit, not a squash), one pull request at a time (build concurrency 1 and group size 1,
      so each push to `main` is one pull request, as `chromium-update.yml`'s `tag` job and the
      CI lookups of `nightly.yml` and `start-release.yml` expect) and "Only merge non-failing
      pull requests" on, and tests each entry on top of `main`, so a pull request is never
      pushed again, and re-approved, only to catch up with `main` (Scorecard counts the queue as
      up-to-date branches from v5.7.0, `scorecard-action` v2.6.0); require code scanning results
      from CodeQL (security alerts high or higher, alerts errors; `codeql.yml` runs on pull
      requests and on `main`, not on merge queue entries, whose merge does not wait for it), block force
      pushes, restrict deletions. No bypass, for people or apps: the update app's pull requests
      run CI and wait for review like any other. Never add GitHub Actions itself: every workflow
      token on every branch acts as GitHub Actions.
- [ ] General: "Require contributors to sign off on web-based commits" on, so commits made in the
      web editor pass the `dco` check.
- [ ] `.github/CODEOWNERS`: its teams `@Quavon-dev/tarn-maintainer` and `@Quavon-dev/maintainers`
      must exist and have write access. The first line gives every file to
      `@Quavon-dev/tarn-maintainer`, so every pull request needs that team's approval; the later
      lines give the protected paths to `@Quavon-dev/maintainers` alone. A ruleset's "required
      reviewers" would do the same but hides the "Review required" status of a pull request.
      `@Quavon-dev/maintainers` covers the file itself,
      `.github/workflows/`, `scripts/`, `packaging/`, `deny.toml`, `.cargo/`, `Cargo.toml`,
      `Cargo.lock`, `renovate.json`, build scripts, the updater, XPC, Chromium runtime and helper
      sources, the staleness gate, the filter-bundle signer, the files that instruct or configure
      AI agents (`AGENTS.md`, `CLAUDE.md`, `.claude/`, `.agents/`, `.mcp.json`), all of `.github/`,
      `docs/`, the contribution, security and privacy policies and the code that
      enforces a mitigation (`crates/ai`, `crates/import`, `crates/sync`, `crates/cli-bridge`, the engine's policy files); the file
      itself is the full list. Until then GitHub ignores
      its lines and no Code Owners review is required.
- [ ] Ruleset on tags `v*`: restrict creation, update and deletion; bypass for organisation
      admins and the update app (it creates the tag of its merge). An admin can therefore tag any
      commit and, since `release-signing` allows self-review, approve its signing: the release
      gates still run, but no second person reviews that commit. Turning on prevent-self-review
      closes this at the cost of needing a second maintainer for every release.
- [ ] Environment `release-signing` also holds the variable `CHROMIUM_UPDATE_APP_CLIENT_ID` and the
      secret `CHROMIUM_UPDATE_APP_KEY` (a private key of the update app of its own), so the `sign`
      job of a release started with `start-release.yml` can create the `v*` tag.
- [ ] Environment `release-signing`: deployment branches and tags limited to `main` and `v*`,
      required reviewers the maintainers (prevent self-review off, so a maintainer can approve their
      own release). Environment `nightly-signing`: deployments from `main` only, no reviewers. Both
      hold the secrets `MACOS_CERTIFICATE_P12` (the Developer ID Application certificate and key,
      base64 of the `.p12`), `MACOS_CERTIFICATE_PASSWORD`, `NOTARY_API_KEY` (the App Store Connect
      API key's `.p8` text), `NOTARY_API_KEY_ID`, `NOTARY_API_ISSUER` and
      `SPARKLE_ED_PRIVATE_KEY`, and the Android sideload key: `ANDROID_SIDELOAD_KEYSTORE` (base64
      of the keystore), `ANDROID_SIDELOAD_KEYSTORE_PASSWORD`, `ANDROID_SIDELOAD_KEY_ALIAS` and
      `ANDROID_SIDELOAD_KEY_PASSWORD`. Its certificate's SHA-256 is pinned in `release.yml`
      (`ANDROID_SIDELOAD_CERT_SHA256`) and listed in `SECURITY.md`; the key has an offline backup,
      since installed APKs accept updates only from it. Create both before the first run: GitHub
      creates a missing one without these rules. No repository-level secret of these names exists.
- [ ] Update app: a GitHub App owned by the organisation, installed on this repository only,
      with contents and pull requests read and write and nothing else. Environment
      `chromium-update` with deployment branches limited to `main`, holding the variable
      `CHROMIUM_UPDATE_APP_CLIENT_ID` and the secret `CHROMIUM_UPDATE_APP_KEY` (the app's private
      key); only the `open` and `tag` jobs of `chromium-update.yml` use it. Repository variable
      `CHROMIUM_UPDATE_APP_SLUG` (the app's slug), so a tag the app pushes does not start the
      tag-push build of `release.yml` as well.
- [ ] Actions › General: "Allow GitHub Actions to create and approve pull requests" stays off;
      with it, a workflow on any branch could approve its author's pull request. The update app
      opens the update pull requests.
- [ ] Environment `filter-signing` with deployment branches limited to `main`, holding
      `FILTER_SIGNING_KEY`; the repository-level secret of that name is deleted, since a
      workflow on any branch can read repository secrets.
- [ ] Organisation: two-factor authentication required for every member.
- [ ] Actions › General: default workflow permissions read-only; fork pull request workflows
      from outside collaborators need approval for all outside collaborators.
- [ ] No workflow uses self-hosted runners; every job runs on GitHub-hosted images.
- [ ] No job that pull requests, issues or comments can start enters an environment;
      `scripts/check-workflows.sh` refuses it, because those events run with `main` as their ref
      and pass an environment's branch rule.
- [ ] `scripts/check-workflows.sh` passes; it runs in the `check` job and fails when a workflow
      that outside accounts can start (pull requests, issues, comments) runs on anything but
      `ubuntu-24.04`, `macos-15`, `macos-26` or `windows-2025`, so a self-hosted label such as `ubuntu-fast` is refused too.

- [ ] `ios-store`, `android-store` and `android-release` environments: only `main` may deploy and no reviewer is
      required (AGENTS.md, store environments without approval), so nightly uploads run on their
      own and release uploads need no approval either. The store workflow checks the same branch and
      repository before entering a job. Store secrets belong only to the corresponding environment.
- [ ] Google WIF provider and Play service-account permissions follow "Store submission"; verify the
      repository/owner IDs, subject, branch and workflow identity conditions before granting access.
- [ ] In Play Console the `android-store` service account has no production permission for Tarn;
      only the `android-release` account may release to production.

## Secrets and credentials

- **Stored** only as secrets of the GitHub environments named above (`release-signing`,
  `nightly-signing`, `chromium-update`, `filter-signing`) and of `linux-repo` and `aur`
  (`linux-repo.yml`) and `homebrew-tap` (`release.yml`), never as repository secrets, in the repository, in workflow files or in logs.
  Mobile store keys live only in the separate `ios-store`, `android-store` and `android-release` environments;
  build, release assembly and nightly jobs hold none of them.
- **Accessed** only by the one job that needs each one: `sign` for the Apple and notary credentials
  and the update key (`SPARKLE_ED_PRIVATE_KEY`, which signs both the Sparkle feed and the Windows
  feed); `sign-android` for the Android sideload key; the `open` and `tag` jobs of
  `chromium-update.yml` and `sign` for the update app key; the signing job
  of `filter-lists.yml` for `FILTER_SIGNING_KEY`; the `build` job of `linux-repo.yml` for
  `LINUX_REPO_GPG_KEY` and `LINUX_REPO_GPG_PASSPHRASE`, its `aur` job for `AUR_SSH_PRIVATE_KEY`;
  the `homebrew` job of `release.yml` for `HOMEBREW_TAP_DEPLOY_KEY`.
  `release-signing` needs a maintainer's approval for every run; a maintainer may approve their own
  release. `nightly-signing` holds the same Apple credentials and update key without approval, but
  only `main` may deploy to it. Maintainers with admin rights can set secrets but cannot read them
  back.
- **Rotated** at once when a secret may have leaked, when a maintainer with access to it leaves, or
  when a workflow that reads it was compromised; otherwise the Developer ID certificate when it
  expires, and the notary API key, the update app's private key, the AUR SSH key and the tap's
  deploy key every year.
  Replacing the update key (both updaters) or the filter signing key also needs an app release
  carrying the new public key before the old key is retired, so installed apps keep verifying
  updates; a new apt/dnf repository key is published in the repository and announced in the release
  notes before the old one stops signing, since installed systems trust the old one. A rotation
  after a suspected leak is tracked in a private security advisory.

## Automatic engine updates

`.github/workflows/chromium-update.yml` checks for a new CEF build every three hours from `main`, and
runs again when a merge to `main` changes `packaging/cef.lock`:

1. `watch` reads `https://cef-builds.spotifycdn.com/index.json` and the crates.io index of `cef`
   and `cef-dll-sys`. It takes the newest `cef` crate (released with the same `cef-dll-sys`, not
   yanked, not older than the pinned one) that has a stable CEF build for macOS arm64, macOS x64,
   Windows and Linux (the Rune shell builds against it) that `cef-dll-sys` builds against, its own CEF version or an older build of its
   major.minor, and the newest such build. The build must be newer than the pinned CEF build and
   not proposed before (a branch `chromium-update/<CEF version>` exists); if it was, an older
   crate's newer-than-pinned build is taken, so a crate update waiting for code changes or
   rejected does not hold back builds of older crates, and neither does a build whose Chromium is
   older than the pinned one. Its Chromium version must be on Google's Mac stable or extended
   stable list (CEF follows either);
   the release date is Google's first serving date. It computes each archive's SHA-256.
2. `propose` writes `packaging/cef.lock` and bumps the patch version in `Cargo.toml`. When the
   crate moves, it sets the `cef = { version = "=…" }` pins in `crates/*/Cargo.toml`, runs
   `cargo update -p cef --precise` in every workspace (failing unless `cef-dll-sys` lands on the
   same version), regenerates `linux/packaging/flatpak/cargo-sources.json` with
   `update-cargo-sources.sh` and rewrites the licence lists. It refreshes every workspace's
   `Cargo.lock` and commits on `chromium-update/<CEF version>`, signed off, but pushes nothing: it
   holds only read access and hands the commit to `open` as a git bundle.
3. `open` checks that the bundle holds one commit on the run's `main` that changes only those
   files, then, with the update app's token, pushes the branch and opens its pull request, so CI runs on
   it like on any other (the workflow token's pushes start no workflows), and like any other it
   needs a maintainer's approval to merge. A maintainer reviews the `packaging/cef.lock` change
   (version, host, hashes) and, when the `cef` crate moves, its pins, the `cef` crates in the
   lockfiles, the licence lists and the Flatpak sources, and approves it. `open` turns on
   auto-merge, so the pull request merges itself once it is approved and every required check
   passes; while the repository's "Allow auto-merge" setting (which lets any pull request use
   auto-merge, each still behind its approval and checks) is off it warns instead, and a
   maintainer merges it.
4. The merge's push to `main` changes `packaging/cef.lock` and starts the workflow again: `tag`
   checks that the commit is the merge of the app's own `chromium-update/` pull request, tags it
   `v<version>` with the app, and `build` calls `release.yml` with it. Against `main` before the
   merge it refuses a change to anything but `packaging/cef.lock`, `Cargo.toml` and the lockfiles,
   any changed line in those other than a `version = "…"` line, a `cef.lock` that names another
   CEF build than its branch or a mismatched Chromium version, and a version that is already
   tagged (two update pull requests cut from the same `main`): those are released by hand after
   raising the version. Otherwise `build` makes the macOS bundle and the Windows files, which are
   signed and published once a maintainer approves its `release-signing` deployment.
   Any other change to `packaging/cef.lock` is released by hand.

Any failure, and a Chrome stable release whose Chromium is not on `main` seven days later (no usable
CEF build yet, or its update pull request still unmerged), opens an issue labelled `security`. To retry a failed `tag` or `build`, re-run the failed jobs of that
run: `tag` accepts an existing tag on the same commit. To retry a failed `open`, re-run it. A failed
`propose` pushes nothing, so the next scheduled run tries again. To reject an update, close its pull request and keep the
branch: `watch` then proposes nothing for that CEF build. When it has nothing new to propose, `watch`
takes the first open update pull request that `main` has moved past and cuts it again: `propose`
makes the same build's commit on the current `main` (with the crate its branch locks, which must
be a released one no older than the pinned one), and `open` replaces the branch's head with it only if that head is still the
one `watch` read, so CI tests the tree that merges. A new push dismisses the approval, so a
maintainer approves again. A branch that holds more than the workflow's one commit, such as a fix
for a new crate, or whose build `main` has overtaken, is left alone: update the first by hand with
signed-off commits (`git merge --signoff` or a rebase), which the `dco` check requires, and close
the second.

The pipeline moves the `cef` crate with the CEF build, a new Chromium milestone included; the
pull request's CI shows whether the new crate still builds, and one that needs code changes is
fixed on its branch. A CEF build newer than every published `cef` crate waits for the crate.
`tag` does not tag a merge whose `cef` crate differs from the latest release's, so a later lock
update does not ship an unreleased crate move either. Its file allowlist admits
`crates/*/Cargo.toml`, the licence lists and the Flatpak sources; in `crates/*/Cargo.toml` only the
version of each `cef` pin may change in place and in `Cargo.toml` only the version line, while a merge with
the released crate still allows only `version` lines in every file. It
opens an issue labelled `security`, "release pending". Before releasing, a maintainer re-runs
`linux/packaging/flatpak/update-cargo-sources.sh` and `scripts/third-party-licenses.sh` on `main`
and checks that nothing changes, then releases it as any other release from GitHub (raise the
version in every client and in `CHANGELOG.md`, then `start-release.yml`); only lock
updates within the pinned crate's CEF version are tagged and released automatically. A merge
that also changes code fails `tag` and is released the same way. A `cef` release that keeps the
pinned CEF build (such as `156.3.1+156.0.15`) is not proposed; it comes with the next CEF
build. Renovate leaves `cef` and `cef-dll-sys` to this pipeline.

## Licences in the bundle

`bundle.sh` copies Chromium's credits (`CREDITS.html` of the CEF archive), CEF's `LICENSE.txt`,
Sparkle's licence and `packaging/third-party-licenses.txt` (`third-party-licenses-desktop.txt` for `desktop/`) into `Contents/Resources`; Settings ›
Advanced › About shows them in Finder. `scripts/third-party-licenses.sh` writes that file from
`cargo metadata` (every crate compiled into the app, the Chromium helper and the CLI bridge on
`aarch64-apple-darwin`, with its licence expression and the licence files it ships); the `check`
CI job runs it with `--check`, so a dependency change must regenerate it.

## Patch process

- Renovate (`renovate.json`) opens grouped pull requests for Cargo and GitHub Actions updates
  weekly; actions stay pinned by commit SHA. A Cargo update fails the `check` job until
  `scripts/third-party-licenses.sh` is run on its branch and the regenerated
  `packaging/third-party-licenses*.txt` files (macOS, Windows, Linux, iOS, Android) are pushed.
- `.github/workflows/audit.yml` runs `cargo deny check advisories` nightly, and the `deny` job of
  `ci.yml` checks advisories with bans, licences and sources on every pull request, engine updates
  included, and `release.yml`'s `deny` job again before signing: a new advisory holds back an
  engine update until it is fixed or suppressed with a VEX statement (`SECURITY.md`), so fix it on
  `main` first and update the engine branch.
- Target for a high-severity issue in Tarn's own code: fix release within 7 days (`SECURITY.md`).

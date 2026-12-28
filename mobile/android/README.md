# Tarn for Android

Tarn's Android app: a Kotlin and Compose shell over `crates/mobile-core` (`docs/mobile-plan.md` §1 and M3).

| Path | What it is |
|---|---|
| `host/` | Gradle app `de.quavon.tarn` (debug builds `de.quavon.tarn.debug`): `BrowserActivity` (launched through the `MainActivity` and `LauncherOriginal` aliases) and `PrivateActivity` each hold one `Browser`: the web views below, the Compose chrome above. `TarnWebView`, `ExtensionPage` and `MiniActivity` are the `PageHost`s (contract v3), `SweepService` deletes a closed private session |
| `rust/` | Crate `tarn-mobile-android`, built as `libtarn.so`: `Shell` runs the `mobile_core` session, `Native` answers the web views (`nav_policy`, Shield verdicts, download names), `host` reaches back into Java, and `Data` is the `browser_core::WebsiteData` and `mobile_core` platform for Android |
| `build.sh` | `cargo build` of `rust/` with the NDK, `libtarn.so` stripped into the host, `gradle.sh clean assembleDebug` |
| `gradle.sh` | Runs Gradle 8.14.3 in `host/`, downloaded once into `build/` and checked against its pinned SHA-256; there is no wrapper jar, so point Android Studio's Gradle setting at `build/gradle-8.14.3` |
| `server.py` | Logging test server and proxy for the exit checks |
| `evidence/` | Results of the M3 exit checks on the emulator |

## How the pieces fit

- `Native` loads `libtarn.so` and calls `Native.start` before `Shell.open`; Rust reaches Java through the
  `Host` class it was given there. The shell's session lives on the main thread, and `Host.wake` brings
  work from other threads back to it.
- `Shell.call` takes a command and answers with the parts of the state that changed, the web views that
  should exist and what else to do. `shell/Core.kt` hands the parts to Compose, `Pages` makes, updates and
  destroys the `PageHost`s; neither decides anything.
- **Start:** WebView starts on a thread of its own beside the first screen. What touches WebView during start
  waits in `TarnApp.withEngine`, or Chromium starts on the main thread and holds the first frame back.
  `TarnApp.prepareEngine` sets what holds for every page, such as the service-worker client, before the first
  web view has a store.
- **Profiles:** `Data::store_id()` is the component's `profile` prop. A persistent store is the
  `ProfileStore` profile `tarn-<uuid>`. `private:<session>` is the `:private` process's own WebView
  directory there, and a throwaway profile `tarn-private-<session>` in the main process (Lockdown), deleted
  at the next launch.
- **Private space:** `open_private_space()` starts `PrivateActivity` in `:private` with a one-time
  session token. That process sets `ProcessGlobalConfig.setDirectoryBasePaths` to `private/<session>/`
  before any WebView exists, disables its Recents screenshot and sets `IME_FLAG_NO_PERSONALIZED_LEARNING`
  on every text field. Closing it (`close_private_space()`, Back at the root, or finishing the activity)
  destroys the views, asks `SweepService` in the main process to delete `private/` once the process has
  exited, and kills the process. Every main-process launch with no `:private` process running deletes
  `private/`, the unused tokens and `shared_prefs/AwOriginVisitLoggerPrefs.xml`. A private activity that
  Android restores by itself finds no token, closes and triggers the sweep.
- **Shield:** built-in rules go through `engine::content_rules` (built on a background thread at
  process start), filter lists through `shield::matcher` (`install_filters`). Service-worker requests
  of every profile are checked at Standard with no top page, which counts as third-party: the
  private-network rule and third-party filter rules apply, first-party-only rules do not, and a local
  web app's service worker cannot fetch from its own local address. Every built-in rule is understood
  by `engine::content_rules` (tested); a rule with a trigger it does not know is skipped, an exception
  included, so it can only block more. WebSocket requests are not visible to WebView clients.
- **Tarn extensions:** `tarn_ext` holds what the shell registers (gate, worlds, rule lists,
  `tarn-extension://` handlers); `Extensions` runs content scripts in each install's WebView execution
  world and `ExtensionPage` shows the extensions' pages (`docs/mobile-plan.md`, "Tarn extensions on
  Android"). `rust/tests/fixtures/tarn-ext` is a small extension the tests load.
- **Downloads** go to `files/Downloads/`; in the private space to `private/<session>/Downloads/`, which
  is deleted with the session.
- **Level changes** apply from the next navigation. A main-frame request WebView does not announce
  (a form POST) into a site whose level turns JavaScript off is refused with `blocked` reason
  `rebuild`; the shell tells the user to open it again from the address bar (a GET shell load).
  JavaScript is never switched on while a JavaScript-off page is loaded: a shell load or history step
  from such a page to a JavaScript-on page rebuilds the view first, so that tab's history starts over.
  Links followed from it keep JavaScript off (a page-started load keeps the stricter level).

## Build and run the checks

```sh
cd mobile/android
./build.sh                                   # ANDROID_HOME, the NDK, rustup with the Android target
adb install -r host/build/outputs/apk/debug/tarn-android-debug.apk
adb shell "run-as de.quavon.tarn.debug sh -c 'echo localhost:8771 > /data/user/0/de.quavon.tarn.debug/debug-proxy'"
openssl req -x509 -newkey rsa:2048 -nodes -days 7 -subj /CN=public.test \
  -addext subjectAltName=DNS:public.test -keyout key.pem -out cert.pem   # outside the repository
python3 server.py 8771 server.log cert.pem key.pem &
adb reverse tcp:8771 tcp:8771
adb logcat -s tarn
```

Build the app with `build.sh`: Gradle alone packages the `libtarn.so` of the last run, which may be older than
the Rust code.

`./gradle.sh testDebugUnitTest` runs the unit tests. The instrumented tests need a device or an emulator,
unlocked and with Tarn closed; CI only compiles them. Their own runner takes no filter and ends with
how many of them passed:

```sh
./gradle.sh assembleDebugAndroidTest         # after build.sh, which builds the app
adb install -r host/build/outputs/apk/debug/tarn-android-debug.apk
adb install -r host/build/outputs/apk/androidTest/debug/tarn-android-debug-androidTest.apk
adb shell am instrument -w de.quavon.tarn.debug.test/dev.tarn.android.cards.Runner
```

The debug build only: cleartext is allowed for `localhost`, `127.0.0.1` and `*.test`, which also trust
user-installed CA certificates (a test CA for HTTPS and Lockdown checks), and the
`debug-proxy` file sends WebView traffic through `server.py`, so `http://public.test/` pages count as
public. Release builds allow no cleartext and have no proxy hook or logging.

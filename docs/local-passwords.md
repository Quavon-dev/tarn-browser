# Local password suggestions for WebKit on macOS

Enable **Settings › Protection › Passwords › AutoFill
passwords** in a saved profile (**Settings › Privacy & Shield** in the Rune desktop shell). The switch
holds for every saved profile; each has its own logins. Click a username or password field, or focus one and run **Fill
Password…** from the command palette, choose a login and approve
with Touch ID or the Mac login password. The menu's fill and corner radius follow the
browser theme; its font sizes are fixed, and its text, icons and highlight keep Tarn's fixed
security colours. The editor and file chooser use AppKit. A new-password field offers the
site's saved logins and generation. For a manually typed login use **Add a login…** or
**Manage…**.

In the Rune desktop shell each window and each pane of split view shows its own picker, and **Fill
Password…** goes to the pane used last. It is in the Edit menu there too. A space with its own sign-ins
uses the logins of its profile. Link previews and mini windows offer none until they are kept as a tab.

## Data flow and limits

- The app attaches a local event monitor while eligible WebKit views are bound. It reacts
  to clicks or Tab, closes on typing or scrolling and performs no periodic page scans.
  After a system authentication prompt, it can wait up to about 1.3 seconds for the
  same window and web view to regain focus. There is no forced focus or repeated fill.
  It adds no resident helper, page message handler, background extension or network service.
  The event monitor never reads typed characters.
- A saved profile gets a random vault identifier even when it shares a website data store.
  Passwords are generic Keychain items on this Mac. Site and username are metadata. The
  Keychain lookup for a menu requests matching attributes only. A username-only step
  does not request the password. Disabling suggestions keeps the data.
- **Delete Everything** and removing a profile detach the vault in the same SQLite transaction
  that clears the profile. A detached token belongs to no profile and stays on disk until
  Keychain confirms removal. Tarn retries at startup if removal fails or the app quits.
  An open editor or import cannot reopen a retired vault. The tokens are excluded from
  profile export and sync. Older experimental builds used unbound row numbers. Their
  Keychain items stay on the Mac and are never adopted or erased automatically by this build.
  If you tested one of those builds, import your original export again in the correct profile.
- No suggestions for private, developer or agent-controlled views, certificate exceptions,
  Lockdown, non-HTTPS pages, cross-origin destinations or subframes. Require a matching
  committed origin and a secure active view. Check the URL, focus, visibility, controls,
  native form destinations, image buttons included, and one-use transaction again before
  filling. A login saved from the editor that cannot be filled afterwards stays saved, and Tarn
  says so. A document with a CSP sandbox has no origin and gets no picker, and neither does a form
  that asks for `GET` and names its password field; one that names no method does, since a script
  usually sends it. If the script fails, such a form puts the password in the address, as it would
  with a typed one. Focus and hit testing
  follow up to eight open shadow roots. Navigation cancels the editor even on a reload of
  the same URL. After a successful fill the page can read the values.
  On scripted login cards with no form, infer a pair only
  for two visible, aligned inputs in the same small container. Isolated-world symbols
  identify the exact nodes across authentication without keeping detached nodes alive.
  There is no page-readable marker. The code never submits the form or reads back a password.
  It does not guard against a compromised matching site or code running inside the browser.
- Tarn checks the device owner through LocalAuthentication in the app. It uses
  the local file-based login Keychain, without a biometric ACL on individual items:
  those exist only in the data protection keychain, which needs an entitlement and a provisioning
  profile Tarn's build does not have.
  Rebuilding an ad hoc signed app can cause new Keychain access prompts. Validate
  authentication, Keychain behaviour and cancellation with a disposable login first.
  This code has not been independently audited. No direct iCloud password or passkey access.
- Lockdown profiles, and profiles that use a Lockdown profile's store, take no import. **Manage…**
  stays there, and while AutoFill is off, but only deletes logins saved before.
- Import accepts a user-selected Apple CSV or a ZIP that holds one, whatever its name.
  The system unzip tool streams the ZIP's CSV through a pipe. Columns are found by their English
  or Russian names, or by Apple's order in a file that ends with Apple's OTPAuth column. The parser accepts
  UTF-8 tables up to 16 MiB and 10,000 rows, with a 32 MiB input file limit. Both validation
  and import use the same in-memory CSV snapshot. No temporary file is created.
  Existing entries are skipped. The result gives counts
  for new, duplicate, skipped and failed rows. A failed write does not roll back earlier
  additions. Only HTTPS site, username and password are used. No notes, OTPs, cookies,
  sessions, links between domains or passkeys. Remove the unencrypted source after use.

## Local checks

From the repository root with the macOS SDK and the Rust toolchain installed, run

```sh
export CARGO_BUILD_JOBS=1
export TARN_DATA_DIR="$(mktemp -d)"
cargo fmt --all --check
nice -n 15 cargo test --locked -p store -p browser-core -p engine -p app --lib -- --test-threads=1
nice -n 15 cargo build --locked -p app --bin tarn
scripts/passwords.test.sh
```

The Swift harness, which CI runs too, uses in-memory examples, temporary CSV and ZIP files, a non-persistent
WebKit page with a restrictive CSP and two offscreen AppKit menus. No Keychain operations
or real authentication are performed. Always run the test build with a throwaway data directory.

# Privacy notice

Tarn has no accounts, no telemetry and no servers of its own. Browsing data stays on your device.

Tarn is published by Quavon UG (haftungsbeschränkt), Langbehnstraße 39, 83022 Rosenheim, Germany,
contact@tarnbrowser.com ([imprint](https://tarnbrowser.com/imprint)), the controller under the GDPR
for this notice. Tarn runs on macOS, Windows, Linux, iOS and Android; paths and menus below are
macOS's unless a passage names another client. A summary, with the privacy notice of Tarn's website,
is at https://tarnbrowser.com/privacy.

## What stays on your device

On macOS, Settings › Protection › AutoFill passwords is off by default.
If enabled, a native menu can list saved usernames for the current HTTPS origin. A selected
login is filled only after device owner authentication. The site can read the filled values.
A local Keychain item holds each saved password, with the site and username as metadata. Other apps
running under your account can read that metadata without asking you, so they can see for which
sites you saved a login and under which name; the password itself stays protected by the Keychain.
Switching off suggestions leaves saved logins in place. Manage can remove them.
Deleting the profile or choosing Delete Everything also requests removal of its saved logins.
If Keychain is unavailable, the items can remain on the Mac until Tarn retries at startup.
The file selected for import remains on disk. Delete the unencrypted export after use.

History (and, only if you turn on Settings › Browsing › Search the text of visited pages, up to 4 KB
of each visited page's text), cookies, cache, open tabs (each with its Back and Forward list and what the page keeps with it, which can include data you sent in a form), permissions, downloads, favicons, settings,
how often and when each shortcut tip was shown, your snippets, your notes, the quick links you add to the start page (their names and addresses), the assistant chats you had (your questions, its answers and the addresses of the pages you attached, without query, fragment or sign-in parts, kept so content from a site you later put in Lockdown can be removed), and the Shield card's counters (tracking parameters removed, pages upgraded to HTTPS, local-network
visits blocked, pages on block lists stopped, pop-ups blocked and requests blocked by the Chromium
engine's filter; in total, per day for the last seven days and per site for the sites protected
most, unless you switch off Settings › Protection › Remember which sites Shield protected, which also
deletes that list and the per-site count in the Shield button) with its design value are stored only on your Mac, separately for each profile, in
`~/Library/Application Support/Tarn` and in WebKit's per-profile website data stores in
`~/Library/WebKit/de.quavon.tarn`; Chromium's data for the one profile that uses it lives in
`~/Library/Application Support/Tarn/Chromium`. Tarn runs without the App Sandbox, so these folders
are protected by your user account's file permissions and FileVault; Chromium's helper processes and
WebKit's content processes keep their own sandboxes. The database file is readable only by your user
account. The private space keeps everything in memory and writes none of it to disk; on Android,
whose system WebView has no in-memory store, it keeps its data in its own folder in the app's
private storage, deleted when the space closes or, after a crash or force-stop, at the next start. A
burner tab (⌥⇧⌘N) goes further: it gets its own in-memory website data store at Strict, records no
history, site icons or downloads list entries, is never restored, and everything it held is dropped
when it closes.

Importing from another browser (Library › Import) copies its history, bookmarks, Arc's spaces with
their pinned tabs and, where Tarn can read them, cookies into the profile you choose, on this device only; nothing is sent. On Windows
cookies come only from Firefox and go into that profile's Chromium cookie file.

Elements you hide with Zap Element are kept per profile and host in the database, and WebKit keeps
them as a compiled content rule list; on Windows, Chromium gets them as a style sheet held in
memory. On Windows the ad and annoyance lists also hide elements through such a style sheet, which
the page can see. Private and burner spaces keep none. Clearing a site's data
removes that site's hidden elements; clearing history or deleting the profile's data removes them all.

Session snapshots (Save Space as Snapshot) keep the addresses, titles and groups of a space's tabs
in the same database, per profile, until you delete them; they hold no page state or cookies. A
private space cannot save one. Space rules ("Always open in…") store a host and the space it opens
in; none can be made from or point to the private space or a burner tab.

A space can keep its own sign-ins (Edit Space, off by default). Its cookies, cache and site storage
then live in a separate store on this device; history, bookmarks and settings stay with the profile.
Permissions, certificate exceptions, hidden elements and Shield choices stay with the profile too,
and extensions' own pages and `cookies` calls use the profile's cookies. Switching the setting off,
deleting the space or deleting everything in the profile deletes that store once no space, page or
download uses it, on Android at the next launch if a page still does. Neither sync nor a shared
space file carries it; a profile's JSON export names the store but holds none of its data.

Uninstalling Tarn on Windows keeps `%LOCALAPPDATA%\Tarn` unless you answer Yes when asked (a silent uninstall always keeps it) and removes Tarn's registration as a browser.

On Windows a downloaded update installer waits in `%LOCALAPPDATA%\Tarn\updates` until you choose
Restart to Update; the folder is emptied at every launch.

A paused download is listed only while Tarn runs: what WebKit needs to continue it stays in memory,
and the part already saved is removed when you quit before resuming.

Read Aloud in the reader speaks the article with the system's on-device voices on every client;
nothing is sent.

Protected video and music (DRM): the content decryption module of the engine fetches its licence
from the site's own licence server, as part of the page's traffic; Tarn makes no request of its own
for it. In WebKit tabs on macOS and in the iOS app, Apple's FairPlay does this as it does in Safari,
without asking, also in a private space. On Android, Widevine in the system WebView may give the
site an identifier for your device, so Tarn asks first, per site; an answer you remember is kept with
the profile's site permissions, where you can change or remove it. Removing it does not reset the
identifier a site already got. The WebView may also have your device provisioned with Google's
Widevine provisioning service before a site's licence request. A private space, a burner tab and a Lockdown site
are never asked and get no identifier. Chromium tabs and the Linux app play no protected content:
Tarn downloads no content decryption module.

On macOS and Windows, Settings › Protection › Your data exports a profile's stored data as a JSON file
in your Downloads folder and deletes everything in a profile: spaces, tabs, snapshots, history, site
icons, site settings, Shield counters and WebKit's cookies, cache and storage; deleted rows are
overwritten in the database file. On Linux, Settings › Protection offers Clear History, Clear Download
List and Clear Website Data; none of them clears the list of recently closed tabs. On iOS and
Android, Clear Browsing Data removes history, the downloads list, closed tabs and website data; in
the private space, website data goes when the space closes. Clearing history also removes kept page
text and the Shield card's list of protected sites. Files you downloaded are not deleted.

## Connections the browser itself makes

Apart from the pages you open, Tarn's shell makes only these requests. They are listed in
Settings › Protection › Connections Tarn makes on macOS, Windows and Linux.

| Connection | Receiver | What they see | Status |
|---|---|---|---|
| Update check | GitHub (Releases of this repository) | Your IP address and Tarn version (on Windows only your IP address: Tarn fetches the signed `windows-update.json` and, when it names a later version, downloads that installer; a portable Tarn downloads nothing and offers the release page); from the `nightly` release in place of the latest one while Settings › Advanced › Nightly builds is on (in the new desktop app these settings are in Settings › About) | Once a day while Settings › Advanced › Check for updates automatically is on (the default; on Windows an hour after a check that failed), and when you choose Tarn › Check for Updates… or Settings › Advanced › Check Now, on macOS and Windows |
| Filter-list update | GitHub (Releases of this repository) | Your IP address. Every list is downloaded whatever you switched on, so the download does not reveal your blocking choices | Once a day, on macOS, Windows, Linux, iOS and Android (on iOS and Android while Tarn is open); switch off in Settings › Protection (Download filter-list updates on iOS and Android) |
| Fraudulent-website check | Apple, which relays Google Safe Browsing; done by WebKit itself, on macOS and iOS. On Android, Google directly, done by the system WebView's Safe Browsing | Shortened hashes of the addresses you visit, not the addresses | While "Block dangerous sites" is on (the default; Malware in Settings › Protection on iOS and Android); off with that switch. Windows and Linux make no such check |
| Extension catalog and downloads | GitHub (the repository you name, or the official catalog in `Quavon-dev/tarn-extensions`, not offered yet because its signing key is not set) | Your IP address and which repository or extension you install or check | Only when you click Install, Check for Updates or Show Official Extensions in Settings › Extensions & AI; an Install in Tarn link from extensions.tarnbrowser.com makes no request until you click Install on the confirmation it opens there; switch off in Settings › Protection (installing from a file keeps working) |
| Theme catalog and downloads | GitHub (the repository you name, or the official catalog in `Quavon-dev/tarn-themes`) | Your IP address and which repository, theme, search bar effect or backdrop you install or check | Only when you click Install or Check for Updates in Settings › Appearance, or Continue or Install on the confirmation an Install in Tarn link from themes.tarnbrowser.com opens there (the link itself makes no request), on every client; switch off with the same Settings › Protection switch as extensions (themes from a file or the clipboard keep working) |
| Site icon | The site you are on, or a server it already loaded from (such as its CDN, without cookies), through the tab's web engine with your Shield rules | Same as visiting the site | After a page loads over https; never under Lockdown; cleared with history |
| Translation (macOS, iOS builds with the `translation` feature, and Android 12 and later) | Nobody: Apple's Translation framework runs on your Mac, iPhone or iPad, and Android's on-device translator on your phone or tablet | Nothing. Only language packs already installed on the device are used (on the Mac, those in System Settings › General › Language & Region › Translation Languages); Tarn never downloads one | Only when you tap or click Translate on the notice; never under Lockdown |
| AI request (only if you enable AI) | Anthropic (with your API key, or through your own Claude Code CLI, signed in as you; it runs restricted, ignoring your CLI settings files, while an administrator's managed settings still apply), OpenAI's API (api.openai.com) with your API key if you choose it, asked to store no response and with its tools and web search off, or OpenAI through your own Codex CLI if you choose it (signed in as you, with your Codex settings ignored); both CLIs on macOS, Windows and Linux (not in the Flatpak), and while you have given one all access in Settings › Extensions & AI (off by default, asked twice) its own tools can also reach whatever your CLI can, and Claude Code then reads your CLI settings files; or Ollama on your own computer (loopback only, never one of Ollama's cloud models) | Your question, the earlier turns of that chat and only what you attach: a page's address without query or fragment, its title and text, or a note; with Attach calendar events on (its own switch per profile, off by default, in the Rune desktop preview on macOS), a calendar event of today that you pick with Add Calendar Event in the chat: its title, date, times and place, without links or notes (never while a CLI has all access); when you ask it to sort tabs, the host name and title of each loose web tab in the space (never a path, a local file or a home-network page); with Chat with history on (its own switch per profile, off by default), at most 50 entries of your history that match your question, each a title, an address without query or fragment and a date, only when you add them with Add Matching History in the chat (never a local file, a home-network page or a Lockdown host, and never while a CLI has all access); with Tidy Tab Titles on (its own switch, off by default), when you choose it, the host name and title of each pinned web tab you have not renamed (never a path, a local file, a home-network page or a Lockdown page); with Summarize link previews on (its own switch, off by default), when you click Summarize in a link preview, that page's address without query or fragment, its title and text (never a local file, a home-network page or a Lockdown page, and never while a CLI has all access); with Browse for Me on (its own switch, off by default), when you press Browse for Me in the chat, the address without query or fragment, title and text of at most 6 pages it read for your question: your question goes to your chosen search engine and the result pages load out of sight as a tab of the profile would, at its Shield level, without its cookies or site data and without adding to its history, so the search engine and those sites see the visit as from a new browser (never a local file, a home-network page or a Lockdown page, and never while a CLI has all access) | Only when you press Send, Retry, a command, Group with Assistant, Tidy Tab Titles, Summarize or Browse for Me (none of these three to OpenAI's API), in a profile whose switch in Settings › Extensions & AI is on; never from a private space, a burner tab or a Lockdown page. On macOS, Windows, Linux, iOS and Android (Ollama on macOS, Windows and Linux only) |

Easels' live clips are pages you clipped, not requests of the shell: a clip you mark Keep Live loads
its page again, out of sight in its own profile with that profile's cookies and Shield rules, so the
site sees a visit from you. At most 6 per easel, only when you open the easel, switch to it or choose
Refresh Live Clips; never by themselves, never on your home network or at Lockdown, and nothing is
added to your history.

A local model makes no connection beyond your own device. "Local" means Apple's on-device model
(builds with the `foundation-models` feature, on macOS and iOS; only the system's on-device model,
never Apple's cloud models) or Ollama on `127.0.0.1` with a model Ollama runs on your computer:
Tarn asks Ollama about the model first and refuses one that runs in Ollama's cloud (a `-cloud` or
`:cloud` name, or a remote host). A local choice is answered on your device or not at all.

## Agent control

Off by default. When you turn on Settings › Extensions & AI › Agent control › Let AI agents control Tarn, an AI agent on your
computer, such as Claude Code or Codex, can browse in a window of its own after you allow it there.
Tarn makes no connection for this: it listens on a local socket that only your user account can
open, and only while the switch is on. The agent's window uses a new profile that keeps nothing and
is wiped when the session ends. What the agent reads from the pages you allow goes to that agent;
where it sends it is up to the agent and its provider. Tarn keeps a list of the session's actions
and each agent tab's latest snapshot, the size, scroll position, document and a hash of its latest
screenshot, and up to 64 secrets it hid from the agent with the site that showed each (so the agent
can ask to paste one), in memory and drops them when the session ends. The `tarn`
commands keep the session's token and the number of the tab they use in the file `agent-cli` in
Tarn's data folder, readable only by your user account, so the next command continues the same
session; it holds no page content and is removed by `tarn stop` or once a command finds the
session stopped.

## Sync

Off by default. When you turn it on in Settings › your profile › Sync, Tarn syncs one
profile's spaces, folders, pinned tabs, tiles, bookmarks, Shield level and per-site Shield levels
with your other devices through a folder you pick; a live folder syncs with its source address, its
items do not. Tarn makes no connection for this: it writes one
file per device into that folder, and whatever app keeps the folder in sync (iCloud Drive, Google
Drive, Dropbox, OneDrive, Syncthing or another) carries it, under that app's terms. Each file is
encrypted on your device with a key made from your passphrase, so the folder's provider sees only
an encrypted file per device, its size, when it changes and how many devices write one. The
passphrase is not stored; the key is kept in the Keychain, Windows Credential Manager, the Secret
Service or the Android Keystore. On iOS and Android Tarn keeps a lasting grant to the one folder you
picked, which Turn Off gives up. History, cookies, passwords, site data, permissions and private spaces never sync, and sync never
turns Lockdown on or off for the whole profile. Turn Off
keeps everything on this device and deletes the key; this device's file stays in the folder until
you delete it.

## Chromium tabs

On Windows every tab uses Chromium, and its data lives in `%LOCALAPPDATA%\Tarn\Chromium`. On macOS
WebKit is the default engine. You can open a tab in Chromium instead, or make Chromium the default
in Settings › Advanced, while automatic updates are on: Chromium's security fixes reach you only
through them, and Chromium tabs close when this build's Chromium is 28 days old or no signed update
check has succeeded for seven days, or none yet on a new install. On Windows the new desktop app
lets you go on for 24 hours at a time, for at most 14 days, while only the age closed them; that
choice stays on this computer. Before the first Chromium tab,
Tarn tells you that Chromium connects to Google. When a profile uses Chromium:

- Chromium's data (cookies, cache, storage) lives in `~/Library/Application Support/Tarn/Chromium`,
  for one profile only; deleting that profile's website data or the profile deletes it, and private
  and other profiles never use Chromium. The new desktop app, which nightly builds carry, keeps it in
  `Chromium-OSR` beside that folder, apart for each profile except those you made to share cookies and
  site data. Going back to a release leaves
  `Chromium-OSR` there until you delete it yourself.
- Chromium itself writes `~/Library/Application Support/Google/RLZ/RlzStore.plist` (shared with
  Google Chrome, so Tarn leaves it alone) and a `Tarn Safe Storage` item in your login keychain,
  which encrypts its cookies.
- Logins carry over between WebKit and Chromium for sites you open in a Chromium tab yourself:
  the cookie bridge copies those sites' cookies in memory between the two engines of the same
  profile; nothing is written anywhere else, and cross-site (`SameSite=None`) cookies, which
  include partitioned ones, never move from Chromium to WebKit.
- Chromium sends its own unmodified Chrome user agent, so sites see Chrome rather than Safari.
- Chromium's time check with Google (`clients2.google.com`), made when it starts, is off unless you
  turn it on in Settings › Advanced, or in the Rune desktop preview in Settings › Privacy & Shield.
  Its check whether Google Search's AI Mode is available to you
  (`www.google.com`, with your language and country) is always off.
- Also always off are Chromium's check of downloaded files with Google Safe Browsing
  (`sb-ssl.google.com`, with the file's address, name and hash), its description of each page's form
  fields for autofill (`content-autofill.googleapis.com`), its connectivity check after a page fails
  to load (`connectivitycheck.gstatic.com` and a lookup of `google.com`) and its translation model
  (`www.gstatic.com`). Tarn's own block lists and warnings still check downloads on your device.
- Spelling uses the system's spell checker. In the Windows app built on GPUI, for a language that
  checker does not know, Chromium downloads a dictionary from Google (`redirector.gvt1.com`), which
  sees your IP address and that language.
- Chromium's background networking, component updater and search-engine choice screen are off,
  third-party cookies are blocked, and every permission that would ask (location, camera, microphone, notifications, devices and others) defaults to "block". The list of hosts
  Chromium may contact on its own is not enforced.

## Blocking

On every client, ad, tracker, cookie-banner, malware, phishing, adult-content and pop-up
blocking runs on your device against lists in the signed bundle above: EasyList, EasyPrivacy,
EasyList Cookie, AdGuard Base, uBlock Origin's filters, URLhaus, CERT Polska, the Scam Blocklist,
the Global Anti-Scam Org list, the stalkerware indicators, HaGeZi's threat, adult and pop-up lists
and OISD's adult list. `licenses.txt` in the bundle names each source and its licence. iOS and
Android have no switch for adult content, which stays off there. Which sites you visit, which ones were blocked and which
ones you let through are not sent anywhere; apart from the Shield counters above, which name the
page a block happened on, they are not logged. Ad and tracker blocks in WebKit tabs are not counted,
because WebKit does not report what its blocking rules stop. "Visit Anyway" is remembered only until
you quit.

## Search

The default search engine is DuckDuckGo. What you type in the command bar is sent to DuckDuckGo only
when you press Enter on a search; search suggestions are off, so keystrokes are not sent while you
type. No affiliate or tracking parameters are added. With Settings › Browsing › Search shortcuts on
(off by default), a `!key` such as `!yt` sends what you type to the site it names instead of your
search engine, in every space including the private space, again only when you press Enter.

Where the menu of text you select on a page has Search with and the name of your search engine, choosing it
sends the first 200 characters of that text to that search engine, in every space including the private space.
Nothing is sent before you choose it, and pages at Lockdown and burner tabs do not have it.

## Crash reports

Crash reports are kept locally. Nothing is sent unless you send it yourself. On desktop, when
Tarn stops on an internal error, it writes where in its code that happened and a backtrace to
`last-panic.txt` in its data folder, replacing the previous one; error messages that could hold a
page address are left out.

## Legal basis, recipients and your rights

Quavon receives none of the data above: what Tarn stores stays on your device, and Tarn sends
nothing to Quavon. Keeping it on your device is needed for the browser to do what you ask (section
25(2) no. 2 TDDDG); it is kept until you delete it. Uninstalling Tarn on macOS or Linux leaves its
data folders in place, and on Windows the uninstaller deletes `%LOCALAPPDATA%\Tarn` only if you
answer Yes (a silent uninstall always keeps it); on iOS and Android the system deletes the data with
the app.

The connections in the table go to the receivers named there, who process your IP address under
their own privacy terms. Update and filter-list checks keep Tarn secure and its block lists current,
a legitimate interest (Art. 6(1)(f) GDPR); you can switch them off as described. Catalog and
download requests happen because you ask for them (Art. 6(1)(b) GDPR), and so do Chromium's own
requests to Google, because you chose Chromium (on Windows, because you use Tarn). The
fraudulent-website check protects you from phishing and malware, a legitimate interest
(Art. 6(1)(f) GDPR). GitHub, Apple and Google
may process this data in the United States, which the EU–US Data Privacy Framework covers for
companies certified under it. Apple's App Store and Google Play process your store account and
download under their own terms; Quavon receives only aggregated statistics from them.

If you write to contact@tarnbrowser.com, Quavon uses your message only to answer it (Art. 6(1)(b) or
(f) GDPR) and deletes it when the matter is settled, unless the law requires keeping it. Issues and
pull requests on GitHub are public: do not put personal data or privacy requests there.

You have the right of access, rectification, erasure, restriction, data portability and to object to
processing based on legitimate interest (Art. 15 to 21 GDPR); write to contact@tarnbrowser.com. You
may complain to a data protection authority; the one responsible for Quavon is the Bayerisches
Landesamt für Datenschutzaufsicht (BayLDA), Promenade 18, 91522 Ansbach, Germany. Tarn makes no
automated decisions about you and needs no data from you to work.

## Contact

Questions about this notice: contact@tarnbrowser.com.

This notice is not legal advice; it describes how the software behaves.

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Linux desktop gives the shell, whichever engine shows the pages.

use std::path::Path;
use std::process::{Command, Stdio};

use gtk4::gio;
use gtk4::prelude::ToVariant;
use rune::NativeView;
use url::Url;

pub use engine::qr::encode as qr_code;
pub use engine::speech;

const DESKTOP_FILE: &str = "de.quavon.tarn.desktop";

/// Whether a Tarn from before the Linux app was replaced still runs with this data after an update.
/// It keeps no lock, only its name on the session bus; one that is quitting gets a moment.
pub fn earlier_runs() -> bool {
    if std::env::var_os("TARN_DATA_DIR").is_some() {
        return false;
    }
    let name = earlier_name(browser_core::portable_dir().as_deref());
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return false };
    (0..30).all(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        has_owner(&bus, &name)
    })
}

fn earlier_name(portable: Option<&Path>) -> String {
    portable.map_or(crate::APP_ID.to_owned(), |dir| format!("{}.Portable{:016x}", crate::APP_ID, engine::agent_socket::fnv(dir.as_os_str().as_encoded_bytes())))
}

fn has_owner(bus: &gio::DBusConnection, name: &str) -> bool {
    let (dbus, path, asked) = ("org.freedesktop.DBus", "/org/freedesktop/DBus", (name,).to_variant());
    let answer = bus.call_sync(Some(dbus), path, dbus, "NameHasOwner", Some(&asked), None, gio::DBusCallFlags::NONE, 1000, gio::Cancellable::NONE);
    answer.is_ok_and(|a| a.get::<(bool,)>() == Some((true,)))
}

fn quiet(program: &str) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

/// Starts a program that is not waited for; its end is noted off this thread.
fn launch(mut command: Command) -> bool {
    let started = command.spawn();
    started.map(|mut child| std::thread::spawn(move || child.wait())).is_ok()
}

pub fn open_external(url: &Url) -> bool {
    let mut command = quiet("xdg-open");
    command.arg(url.as_str());
    launch(command)
}

pub fn reveal_in_finder(path: &Path) {
    rune::reveal_path(path).ok();
}

pub fn screenshot_location() -> Option<std::path::PathBuf> {
    None
}

pub fn is_default_browser() -> bool {
    let asked = quiet("xdg-settings").args(["check", "default-web-browser", DESKTOP_FILE]).stdout(Stdio::piped()).output();
    asked.is_ok_and(|answer| answer.stdout.trim_ascii() == b"yes")
}

pub fn make_default_browser() {
    let mut command = quiet("xdg-settings");
    command.args(["set", "default-web-browser", DESKTOP_FILE]);
    launch(command);
}

/// The languages the session prefers, as BCP 47 tags.
pub fn preferred_languages() -> Vec<String> {
    let set = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()));
    let tag = |locale: &str| locale.split(['.', '@']).next().unwrap_or_default().replace('_', "-");
    let named = set.iter().flat_map(|v| v.split(':')).map(tag);
    named.filter(|tag| !matches!(tag.as_str(), "" | "C" | "POSIX")).collect()
}

pub fn confirm_owner(_: Option<&NativeView>, _: &str, done: impl FnOnce(bool) + Send + 'static) {
    done(false);
}

/// macOS looks apps up by bundle; the icons of a Linux desktop have no one place to read from.
pub fn app_icon_png(_: &[&str], _: isize) -> Option<Vec<u8>> {
    None
}

/// Wayland tells no app how long the user has been idle or which one is in front.
pub fn input_idle() -> std::time::Duration {
    std::time::Duration::ZERO
}

pub fn app_active() -> bool {
    true
}

/// Scrolling already comes in the direction the content moves.
pub fn natural_scrolling() -> bool {
    true
}

/// Shift does not reach a program before its window has the keyboard.
pub fn shift_held() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tarn_from_before_the_update_is_found_by_its_name_on_the_bus() {
        assert_eq!(earlier_name(None), "de.quavon.tarn");
        assert_eq!(earlier_name(Some(Path::new("/a/Data"))), "de.quavon.tarn.Portable1f490b3d3d88db46", "as linux/ names it");

        let dir = tempfile::tempdir().unwrap();
        let address = format!("unix:path={}", dir.path().join("bus").display());
        let mut daemon = Command::new("dbus-daemon").args(["--session", "--nofork", "--address", &address]).spawn().unwrap();
        let connect = || {
            let flags = gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
            (0..50).find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                gio::DBusConnection::for_address_sync(&address, flags, None, gio::Cancellable::NONE).inspect_err(|e| eprintln!("{e}")).ok()
            })
        };
        let (Some(ours), Some(theirs)) = (connect(), connect()) else {
            daemon.kill().unwrap();
            panic!("no session bus");
        };
        let before = has_owner(&ours, crate::APP_ID);
        let (dbus, path, name) = ("org.freedesktop.DBus", "/org/freedesktop/DBus", (crate::APP_ID, 4_u32).to_variant());
        theirs.call_sync(Some(dbus), path, dbus, "RequestName", Some(&name), None, gio::DBusCallFlags::NONE, 1000, gio::Cancellable::NONE).unwrap();
        let running = has_owner(&ours, crate::APP_ID);
        daemon.kill().unwrap();
        daemon.wait().unwrap();
        assert_eq!((before, running), (false, true));
    }
}

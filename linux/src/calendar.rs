// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Today's events from Evolution Data Server over the session bus, read only, for the sidebar
//! calendar (threat model S36). The service asks nothing, so Tarn's per-profile switch is the only
//! consent. The Flatpak build is granted no EDS bus name, so it finds no store (`docs/nsh-plan.md`).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use browser_core::calendar::ical::{self, WallClock};
use browser_core::calendar::{Access, Event};
use gio::glib::{self, Variant};
use gio::prelude::*;
use gio::{BusType, DBusCallFlags, DBusConnection};
use tarn_nsh_shared::calendar::Source;

const SOURCES: &str = "org.gnome.evolution.dataserver.Sources5";
const SOURCE_MANAGER: &str = "/org/gnome/evolution/dataserver/SourceManager";
const SOURCE: &str = "org.gnome.evolution.dataserver.Source";
const FACTORY_NAME: &str = "org.gnome.evolution.dataserver.Calendar8";
const FACTORY: &str = "/org/gnome/evolution/dataserver/CalendarFactory";
const FACTORY_INTERFACE: &str = "org.gnome.evolution.dataserver.CalendarFactory";
const CALENDAR: &str = "org.gnome.evolution.dataserver.Calendar";
const TIMEOUT_MS: i32 = 10_000;
/// The first look runs on the main thread, so a stuck bus may hold it only this long, once.
const PROBE_MS: i32 = 1_000;
const MAX_CALENDARS: usize = 50;

pub static SOURCE_EDS: Source = Source { access, request, events, utc_offset, denied: "" };

fn session() -> Option<DBusConnection> {
    gio::bus_get_sync(BusType::Session, None::<&gio::Cancellable>).ok()
}

fn call(bus: &DBusConnection, name: &str, path: &str, interface: &str, method: &str, args: Option<&Variant>) -> Option<Variant> {
    call_within(bus, name, path, interface, method, args, TIMEOUT_MS)
}

fn call_within(bus: &DBusConnection, name: &str, path: &str, interface: &str, method: &str, args: Option<&Variant>, timeout: i32) -> Option<Variant> {
    bus.call_sync(Some(name), path, interface, method, args, None, DBusCallFlags::NONE, timeout, None::<&gio::Cancellable>).ok()
}

/// Whether the session has Evolution Data Server, running or ready to start; asked once.
fn access() -> Access {
    static FOUND: OnceLock<bool> = OnceLock::new();
    let found = *FOUND.get_or_init(|| {
        let Some(bus) = session() else { return false };
        ["ListNames", "ListActivatableNames"].iter().any(|method| {
            call_within(&bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", method, None, PROBE_MS)
                .and_then(|r| r.get::<(Vec<String>,)>())
                .is_some_and(|(names,)| names.iter().any(|n| n == SOURCES))
        })
    });
    if found { Access::Granted } else { Access::Unavailable }
}

fn request(done: Box<dyn FnOnce(bool) + Send>) {
    done(access() == Access::Granted);
}

/// A key of a key file's group, as Evolution Data Server keeps a source's settings.
fn key<'a>(data: &'a str, group: &str, name: &str) -> Option<&'a str> {
    let mut inside = false;
    for line in data.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = header == group;
        } else if inside
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == name
        {
            return Some(v.trim());
        }
    }
    None
}

/// The calendars the user has enabled and shown.
fn calendars(bus: &DBusConnection) -> Vec<String> {
    let Some(objects) = call(bus, SOURCES, SOURCE_MANAGER, "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None) else { return Vec::new() };
    objects
        .child_value(0)
        .iter()
        .filter_map(|entry| entry.child_value(1).get::<HashMap<String, HashMap<String, Variant>>>())
        .filter_map(|interfaces| {
            let source = interfaces.get(SOURCE)?;
            let (uid, data) = (source.get("UID")?.get::<String>()?, source.get("Data")?.get::<String>()?);
            let is_calendar = data.lines().any(|l| l.trim() == "[Calendar]");
            let off = |group: &str, name: &str| key(&data, group, name).is_some_and(|v| v.eq_ignore_ascii_case("false"));
            (is_calendar && !off("Data Source", "Enabled") && !off("Calendar", "Selected")).then_some(uid)
        })
        .take(MAX_CALENDARS)
        .collect()
}

fn stamp(at: i64) -> String {
    glib::DateTime::from_unix_utc(at).ok().and_then(|d| d.format("%Y%m%dT%H%M%SZ").ok()).map(|s| s.to_string()).unwrap_or_default()
}

/// The objects of one calendar that occur in `[from, to)`, each repeating event with its whole
/// series while there is time `until` then; the calendar is closed again.
fn objects(bus: &DBusConnection, uid: &str, from: i64, to: i64, until: Instant) -> Vec<String> {
    let Some((path, name)) =
        call(bus, FACTORY_NAME, FACTORY, FACTORY_INTERFACE, "OpenCalendar", Some(&(uid.to_owned(),).to_variant())).and_then(|r| r.get::<(String, String)>())
    else {
        return Vec::new();
    };
    let query = format!("(occur-in-time-range? (make-time \"{}\") (make-time \"{}\"))", stamp(from), stamp(to));
    let found = call(bus, &name, &path, CALENDAR, "Open", None)
        .and_then(|_| call(bus, &name, &path, CALENDAR, "GetObjectList", Some(&(query,).to_variant())))
        .and_then(|r| r.get::<(Vec<String>,)>())
        .map(|(objects,)| {
            ical::with_series(objects, |event| {
                let left = i32::try_from(until.saturating_duration_since(Instant::now()).as_millis()).ok().filter(|ms| *ms > 0)?;
                call_within(bus, &name, &path, CALENDAR, "GetObject", Some(&(event, "").to_variant()), left)
                    .and_then(|r| r.get::<(String,)>())
                    .map(|(series,)| series)
            })
        })
        .unwrap_or_default();
    call(bus, &name, &path, CALENDAR, "Close", None);
    found
}

fn events(from: i64, to: i64) -> Vec<Event> {
    if access() != Access::Granted {
        return Vec::new();
    }
    let Some(bus) = session() else { return Vec::new() };
    let mut found: Vec<String> = Vec::new();
    let until = Instant::now() + Duration::from_millis(TIMEOUT_MS.unsigned_abs().into());
    for uid in calendars(&bus) {
        found.extend(objects(&bus, &uid, from, to, until));
        if found.len() >= ical::MAX_OBJECTS {
            break;
        }
    }
    ical::events(&found, (from, to), seconds, utc_offset)
}

/// A zone by its name, or by the longest known name an Evolution zone id ends in. glib reads a
/// name that starts with `/` or climbs with `..` as a file path, so only plain names reach it.
fn zone(id: &str) -> Option<glib::TimeZone> {
    let parts: Vec<&str> = id.split('/').collect();
    let plain = |part: &&str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "_+-".contains(c));
    (0..parts.len()).filter(|&i| parts[i..].iter().all(plain)).find_map(|i| glib::TimeZone::from_identifier(Some(&parts[i..].join("/"))))
}

fn seconds(wall: &WallClock) -> Option<i64> {
    let tz = match wall.zone {
        Some(id) => zone(id)?,
        None => glib::TimeZone::local(),
    };
    let year = i32::try_from(wall.year).ok()?;
    let part = |n: u32| i32::try_from(n).ok();
    glib::DateTime::new(&tz, year, part(wall.month)?, part(wall.day)?, part(wall.hour)?, part(wall.minute)?, f64::from(wall.second)).ok().map(|d| d.to_unix())
}

fn utc_offset(at: i64) -> i64 {
    glib::DateTime::from_unix_local(at).map_or(0, |d| d.utc_offset().as_seconds())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gio::glib::{self, Variant};
    use gio::prelude::*;

    const INTERFACES: &str = r#"<node>
      <interface name="org.freedesktop.DBus.ObjectManager"><method name="GetManagedObjects"><arg type="a{oa{sa{sv}}}" direction="out"/></method></interface>
      <interface name="org.gnome.evolution.dataserver.CalendarFactory"><method name="OpenCalendar"><arg type="s" direction="in"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method></interface>
      <interface name="org.gnome.evolution.dataserver.Calendar">
        <method name="Open"><arg type="as" direction="out"/></method>
        <method name="Close"/>
        <method name="GetObjectList"><arg type="s" direction="in"/><arg type="as" direction="out"/></method>
        <method name="GetObject"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
      </interface>
    </node>"#;

    /// Evolution Data Server's calendar names on the session bus, answering from `picked` (what
    /// the day's query returns) and `series` (each event's whole series); it records each call.
    fn fake_eds(picked: Vec<String>, series: Vec<(String, String)>) -> Arc<Mutex<Vec<String>>> {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::channel();
        let seen = calls.clone();
        std::thread::spawn(move || {
            let context = glib::MainContext::new();
            context
                .with_thread_default(|| {
                    let address = gio::dbus_address_get_for_bus_sync(gio::BusType::Session, None::<&gio::Cancellable>).unwrap();
                    let flags = gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
                    let bus = gio::DBusConnection::for_address_sync(&address, flags, None, None::<&gio::Cancellable>).unwrap();
                    let node = gio::DBusNodeInfo::for_xml(INTERFACES).unwrap();
                    let answer = move |method: &str, args: Variant| -> Variant {
                        seen.lock().unwrap().push(method.to_owned());
                        match method {
                            "GetManagedObjects" => Variant::parse(
                                None,
                                "({objectpath '/s/work': {'org.gnome.evolution.dataserver.Source': {'UID': <'work'>, 'Data': <'[Data Source]\\nEnabled=true\\n[Calendar]\\nSelected=true'>}}, \
                                  objectpath '/s/book': {'org.gnome.evolution.dataserver.Source': {'UID': <'book'>, 'Data': <'[Address Book]\\nBackendName=local'>}}},)",
                            )
                            .unwrap(),
                            "OpenCalendar" => ("/calendar/work".to_owned(), super::FACTORY_NAME.to_owned()).to_variant(),
                            "Open" => (Vec::<String>::new(),).to_variant(),
                            "GetObjectList" => (picked.clone(),).to_variant(),
                            "GetObject" => {
                                let (uid, _) = args.get::<(String, String)>().unwrap();
                                (series.iter().find(|(u, _)| *u == uid).map(|(_, s)| s.clone()).unwrap_or_default(),).to_variant()
                            }
                            _ => ().to_variant(),
                        }
                    };
                    let answer = std::rc::Rc::new(answer);
                    for (path, interface) in [
                        (super::SOURCE_MANAGER, "org.freedesktop.DBus.ObjectManager"),
                        (super::FACTORY, super::FACTORY_INTERFACE),
                        ("/calendar/work", super::CALENDAR),
                    ] {
                        let answer = answer.clone();
                        bus.register_object(path, &node.lookup_interface(interface).unwrap())
                            .method_call(move |_, _, _, _, method, args, call| call.return_value(Some(&answer(method, args))))
                            .build()
                            .unwrap();
                    }
                    for name in [super::SOURCES, super::FACTORY_NAME] {
                        let flags = 4u32;
                        super::call(&bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName", Some(&(name, flags).to_variant()))
                            .unwrap();
                    }
                    tx.send(()).unwrap();
                    glib::MainLoop::new(Some(&context), false).run();
                })
                .unwrap();
        });
        rx.recv().unwrap();
        calls
    }

    #[test]
    #[ignore = "needs a session bus; run scripts/test-display.sh"]
    fn a_repeating_events_occurrence_moved_away_from_today_is_read_with_its_series() {
        let now = glib::DateTime::now_utc().unwrap().to_unix();
        let (from, to) = browser_core::calendar::today(now, super::utc_offset);
        let day = |shift: i64| glib::DateTime::from_unix_local(from + shift * 86_400 + 12 * 3600).unwrap().format("%Y%m%d").unwrap().to_string();
        let master = format!("BEGIN:VEVENT\nUID:r\nSUMMARY:Daily\nDTSTART:{}T080000\nDURATION:PT15M\nRRULE:FREQ=DAILY\nEND:VEVENT", day(-30));
        let moved =
            format!("BEGIN:VEVENT\nUID:r\nRECURRENCE-ID:{}T080000\nSUMMARY:Daily, tomorrow\nDTSTART:{}T080000\nDURATION:PT15M\nEND:VEVENT", day(0), day(1));
        let other = format!("BEGIN:VEVENT\nUID:o\nSUMMARY:Lunch\nDTSTART:{}T120000\nDURATION:PT1H\nEND:VEVENT", day(0));
        let calls = fake_eds(vec![master.clone(), other], vec![("r".into(), format!("BEGIN:VCALENDAR\n{master}\n{moved}\nEND:VCALENDAR"))]);
        assert_eq!(super::access(), browser_core::calendar::Access::Granted);
        let titles: Vec<String> = super::events(from, to).into_iter().map(|e| e.title).collect();
        assert_eq!(titles, ["Lunch"], "the occurrence moved to tomorrow is not shown today");
        let calls = calls.lock().unwrap().clone();
        assert_eq!(calls.iter().filter(|c| *c == "OpenCalendar").count(), 1, "only the calendar source is opened: {calls:?}");
        assert_eq!(calls.last().map(String::as_str), Some("Close"), "the calendar is closed again: {calls:?}");
        assert!(calls.contains(&"GetObject".to_owned()));
    }

    #[test]
    fn a_sources_key_file_is_read_by_group() {
        let data = "[Data Source]\nDisplayName=Work\nEnabled=false\n\n[Calendar]\nBackendName=caldav\nSelected=true\n";
        assert_eq!(super::key(data, "Data Source", "Enabled"), Some("false"));
        assert_eq!(super::key(data, "Calendar", "Selected"), Some("true"));
        assert_eq!(super::key(data, "Calendar", "Enabled"), None, "only the named group");
    }

    #[test]
    fn an_evolution_zone_id_and_a_plain_one_give_the_same_moment() {
        let wall = |zone| super::WallClock { zone, year: 2026, month: 7, day: 1, hour: 12, minute: 0, second: 0 };
        let utc = 1_782_907_200;
        assert_eq!(super::seconds(&wall(Some("Europe/Berlin"))), Some(utc - 2 * 3600));
        assert_eq!(super::seconds(&wall(Some("/freeassociation.sourceforge.net/Europe/Berlin"))), Some(utc - 2 * 3600));
        assert_eq!(super::seconds(&wall(Some("UTC"))), Some(utc));
        assert_eq!(super::seconds(&wall(Some("/citadel-software/America/Argentina/Buenos_Aires"))), Some(utc + 3 * 3600));
        assert_eq!(super::seconds(&wall(Some("Mars/Olympus"))), None, "an event in an unknown zone is left out");
        for path in ["/etc/localtime", "../../etc/localtime", "Europe/../../../etc/localtime"] {
            assert_eq!(super::seconds(&wall(Some(path))), None, "{path} is not read as a file");
        }
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checking for a new Tarn (`platform::updater`): Sparkle on macOS, which shows its own windows,
//! and a signed feed on Windows, where a verified installer waits for Restart to Update. A build
//! without a signed feed has no updater and says so.

use std::sync::mpsc::{Receiver, channel};

use browser_core::onboarding::privacy::UPDATE_CHECKS;
use browser_core::prefs::Switch;
use browser_core::staleness::LOCAL_BUILD;
use platform::updater::{Report, Updater, VERSION};
use rune::{El, Tx, text};

use crate::design::{Palette, radius};
use crate::library::view::pill;
use crate::settings::{group, setting_row, switch, value_row};
use crate::state::{Core, State, check_chromium, now};

const NIGHTLY: Switch = Switch { key: "nightly_updates", default: false };

#[derive(Default)]
pub struct Updates {
    updater: Option<Updater>,
    reports: Option<Receiver<Report>>,
    checking: bool,
    /// Settings asked for the check that runs.
    from_settings: bool,
}

/// Chromium counts as looked after only while updates are checked for, which local builds need not.
fn note_checks(core: &Core, on: bool) {
    core.updates.set(browser_core::staleness::Updates { checks_on: on || LOCAL_BUILD, ..core.updates.get() });
    check_chromium(core);
}

impl Updates {
    pub fn available(&self) -> bool {
        self.updater.is_some()
    }
}

impl State {
    pub fn start_updates(&mut self) {
        let (send, reports) = channel();
        let wake = self.engine.waker.clone();
        let disk = &self.core.disk;
        let automatic = UPDATE_CHECKS.on(disk);
        let dir = crate::own::data_dir().unwrap_or_else(std::env::temp_dir).join("updates");
        self.updates.updater = Updater::start(automatic, NIGHTLY.on(disk), browser_core::portable_dir().is_some(), &dir, move |report| {
            send.send(report).ok();
            if let Some(wake) = &wake {
                wake();
            }
        });
        self.updates.reports = Some(reports);
        note_checks(&self.core, automatic && self.updates.updater.is_some());
    }

    pub fn check_for_updates(&mut self) {
        match &self.updates.updater {
            Some(updater) => {
                updater.check_now();
                self.updates.checking = true;
                self.updates.from_settings = self.in_settings;
            }
            None => self.show_toast("This build of Tarn does not update itself"),
        }
    }

    pub fn ready_version(&self) -> Option<String> {
        self.updates.updater.as_ref()?.ready_version()
    }

    pub fn update_ready(&self) -> bool {
        self.ready_version().is_some()
    }

    /// Quits the usual way; the updater then starts the verified installer, which opens Tarn again.
    pub fn restart_to_update(&mut self, tx: &mut Tx) {
        if self.updates.updater.as_ref().is_some_and(Updater::install_on_quit) {
            tx.request_quit();
        } else {
            self.warn(if self.updates.updater.is_some() { "No update is ready; check for updates first" } else { "This build of Tarn does not update itself" });
        }
    }

    /// As Tarn quits: a downloaded installer may start now.
    pub fn finish_updates(&self) {
        if let Some(updater) = &self.updates.updater {
            updater.quitting();
        }
    }

    pub fn use_nightly(&mut self, on: bool) {
        NIGHTLY.set(&self.core.disk, on);
        if let Some(updater) = &self.updates.updater {
            updater.set_nightly(on);
        }
    }

    pub fn check_automatically(&mut self, on: bool) {
        UPDATE_CHECKS.set(&self.core.disk, on);
        if let Some(updater) = &self.updates.updater {
            updater.set_automatic(on);
            note_checks(&self.core, on);
            if cfg!(target_os = "macos") && self.chromium_closed() && !on {
                self.set_default_engine(store::WebEngine::WebKit);
            }
            self.sync();
        }
    }

    /// Takes what the updater reported; true when there is something to draw.
    pub fn poll_updates(&mut self) -> bool {
        let reports: Vec<Report> = self.updates.reports.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        let any = !reports.is_empty();
        for report in reports {
            self.update_reported(report);
        }
        any
    }

    pub fn checking_updates(&self) -> bool {
        self.updates.checking
    }

    fn update_reported(&mut self, report: Report) {
        let turn = self.in_settings;
        if !matches!(report, Report::FeedVerified | Report::Newest | Report::CriticalFound) {
            self.updates.checking = false;
            self.in_settings = std::mem::take(&mut self.updates.from_settings) && self.settings_open();
        }
        match report {
            Report::FeedVerified => self.core.feed_verified(now(), false),
            Report::Newest => self.core.feed_verified(now(), true),
            Report::CriticalFound => self.core.critical_found(now()),
            Report::UpdateReady(version) => {
                self.offer(format!("Tarn {version} is ready to install"), "Restart to Update", State::restart_to_update);
                self.hold_toast();
            }
            Report::UpToDate => self.show_toast("Tarn is up to date"),
            Report::CheckFailed => self.warn("Tarn could not check for updates"),
            Report::NightlyUnavailable => {
                self.offer("The Nightly channel is unavailable right now", "Use Release", |s, _| s.use_nightly(false));
                self.tint_toast(browser_core::toast::Tone::Warning);
            }
            Report::UpdateAvailable { version, page } => match page {
                Some(page) => self.offer(format!("Tarn {version} is available"), "Download", move |s, _| s.new_tab(page.as_str())),
                None => self.show_toast(format!("Tarn {version} is available")),
            },
            // Sparkle showed the result itself.
            Report::CheckEnded(_) => {}
        }
        self.in_settings = turn;
        check_chromium(&self.core);
    }
}

/// The Updates card of Settings › About.
pub fn settings(s: &State, p: &Palette) -> El {
    let version = value_row("Version", "", text(VERSION).font(crate::design::text::BODY).color(p.ink_faint), p);
    let Some(updater) = &s.updates.updater else {
        let off = text("Not set up in this build").font(crate::design::text::BODY).color(p.ink_faint);
        return group(vec![version, value_row("Updates", "", off, p)], p);
    };
    let (automatic, nightly) = (UPDATE_CHECKS.on(&s.core.disk), NIGHTLY.on(&s.core.disk));
    let how = if cfg!(windows) {
        "Once a day from GitHub. Updates are signed; Tarn offers to restart once one is downloaded."
    } else {
        "Once a day from GitHub. Updates are signed and install when you quit Tarn."
    };
    let ready = updater.ready_version();
    let act = match &ready {
        Some(_) => pill("restart-to-update", "Restart to Update", true, p, State::restart_to_update).radius(radius::BUTTON),
        None if s.updates.checking => text("Checking…").label("Checking…").font(crate::design::text::BODY).color(p.ink_faint),
        None => pill("check-for-updates", "Check Now", true, p, |s, _| s.check_for_updates()).radius(radius::BUTTON),
    };
    let state = ready.map_or_else(String::new, |v| format!("Tarn {v} is ready to install."));
    group(
        vec![
            version,
            setting_row("Check for updates automatically", how, switch("update-checks".into(), automatic, p, move |s| s.check_automatically(!automatic)), p),
            setting_row(
                "Nightly builds",
                "Daily builds of the latest changes, before release testing. They are signed too; switching back keeps this build until a newer release.",
                switch("nightly-updates".into(), nightly, p, move |s| s.use_nightly(!nightly)),
                p,
            ),
            setting_row("Updates", &state, act, p),
        ],
        p,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_ready_update_waits_with_its_button_and_a_build_without_an_updater_says_so() {
        let mut s = fresh();
        let (send, reports) = channel();
        s.updates.reports = Some(reports);
        assert!(!s.poll_updates());
        send.send(Report::UpdateReady("9.9.9".into())).unwrap();
        assert!(s.poll_updates());
        assert!(s.expire_toast().is_none(), "it stays until answered");
        assert!(s.toast.take().unwrap().action().is_some());
        s.check_for_updates();
        assert!(s.toast.is_some() && !s.updates.checking);
    }

    #[test]
    fn nightly_builds_are_off_until_turned_on() {
        let mut s = fresh();
        assert!(!NIGHTLY.on(&s.core.disk) && UPDATE_CHECKS.on(&s.core.disk));
        s.use_nightly(true);
        assert!(NIGHTLY.on(&s.core.disk));
    }
}

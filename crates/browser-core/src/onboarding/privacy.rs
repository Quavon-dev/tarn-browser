// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use store::Store;

use super::Client;
use crate::prefs::{self, Switch};

const fn on(key: &'static str) -> Switch {
    Switch { key, default: true }
}

pub const UPDATE_CHECKS: Switch = on("update_checks");
pub const FILTER_UPDATES: Switch = on(shield::update::SETTING);
pub const BLOCK_DANGEROUS: Switch = on(crate::site::SET_SWITCHES[0].1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Leaves,
    Reaches,
    Kept,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Leaves, Group::Reaches, Group::Kept];

    pub fn title(self) -> &'static str {
        match self {
            Group::Leaves => "What leaves this device",
            Group::Reaches => "What can reach in",
            Group::Kept => "What is kept or shown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    Every,
    Desktop,
    FilterUpdates,
    Updater,
    Mac,
    Sidebar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub switch: Switch,
    pub name: &'static str,
    pub note: &'static str,
    pub group: Group,
    reach: Reach,
}

impl Choice {
    pub fn offered(&self, client: Client) -> bool {
        let desktop = client == Client::Desktop;
        match self.reach {
            Reach::Every => true,
            Reach::Desktop => desktop,
            Reach::FilterUpdates => shield::update::configured(),
            Reach::Updater => desktop && cfg!(any(target_os = "macos", windows)),
            Reach::Mac => desktop && cfg!(target_os = "macos"),
            Reach::Sidebar => client != Client::Phone,
        }
    }

    pub fn set(&self, store: &Store, on: bool) -> bool {
        prefs::set_switch(store, self.switch, on)
    }
}

pub const CHOICES: [Choice; 11] = [
    Choice {
        switch: UPDATE_CHECKS,
        name: "Check for updates daily",
        note: "GitHub sees your IP address and Tarn's version. Security fixes reach you this way.",
        group: Group::Leaves,
        reach: Reach::Updater,
    },
    Choice {
        switch: FILTER_UPDATES,
        name: "Update filter lists daily",
        note: "GitHub sees your IP address. Every list is downloaded, so your blocking choices stay private.",
        group: Group::Leaves,
        reach: Reach::FilterUpdates,
    },
    Choice {
        switch: BLOCK_DANGEROUS,
        name: "Block dangerous sites",
        note: "Warns before malware, phishing and scam sites. Where the system offers Safe Browsing, Apple or Google sees shortened hashes of the addresses you visit.",
        group: Group::Leaves,
        reach: Reach::Every,
    },
    Choice {
        switch: on(crate::extensions::EVERY_SITE_SETTING),
        name: "Extensions use every site they list",
        note: "App and Official extensions run on their sites without asking. Off: each site asks first.",
        group: Group::Reaches,
        reach: Reach::Every,
    },
    Choice {
        switch: crate::prefs::LOCALHOST_FROM_APPS,
        name: "Open localhost links from other apps",
        note: "A link to this computer from a terminal or editor opens directly. Off: Tarn refuses it, since a link in a mail could reach services running here.",
        group: Group::Reaches,
        reach: Reach::Desktop,
    },
    Choice {
        switch: on(crate::settings::PASSKEYS),
        name: "Passkeys and security keys",
        note: "Sites can ask to sign you in with a passkey or a security key.",
        group: Group::Reaches,
        reach: Reach::Mac,
    },
    Choice {
        switch: prefs::SHIELD_SITES,
        name: "Remember which sites Shield protected",
        note: "Lists them on your Shield card and counts each site in the Shield button, on this device only. Off: only the totals are counted.",
        group: Group::Kept,
        reach: Reach::Every,
    },
    Choice {
        switch: prefs::SIDEBAR_CHATS,
        name: "Assistant chats in the sidebar",
        note: "Your latest chats under the pinned sites while AI is on, visible to anyone who sees your screen.",
        group: Group::Kept,
        reach: Reach::Sidebar,
    },
    Choice {
        switch: prefs::SIDEBAR_BOOKMARKS,
        name: "Bookmarks in the sidebar",
        note: "Your bookmarks and folders, folded until you open them, visible to anyone who sees your screen.",
        group: Group::Kept,
        reach: Reach::Desktop,
    },
    Choice {
        switch: on(crate::settings::SUGGESTIONS),
        name: "Suggest open tabs and history",
        note: crate::settings::SUGGESTIONS_NOTE,
        group: Group::Kept,
        reach: Reach::Every,
    },
    Choice {
        switch: prefs::PAGE_PREVIEWS,
        name: "Page previews on tabs",
        note: "A snapshot of the page while the pointer rests on a tab, kept in memory only.",
        group: Group::Kept,
        reach: Reach::Desktop,
    },
];

pub fn choices(client: Client, group: Group) -> impl Iterator<Item = (usize, &'static Choice)> {
    CHOICES.iter().enumerate().filter(move |(_, c)| c.group == group && c.offered(client))
}

pub fn choice(switch: Switch) -> Option<&'static Choice> {
    CHOICES.iter().find(|c| c.switch == switch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_client_offers_each_group_at_todays_defaults() {
        for client in [Client::Desktop, Client::Tablet, Client::Phone] {
            for group in Group::ALL {
                assert!(choices(client, group).next().is_some(), "{client:?} {group:?}");
            }
        }
        let store = Store::open_in_memory().unwrap();
        assert!(CHOICES.iter().all(|c| c.switch.on(&store)), "the step changes no default");
        let phone: Vec<_> = choices(Client::Phone, Group::Kept).map(|(_, c)| c.switch).collect();
        assert_eq!(phone, [prefs::SHIELD_SITES, on(crate::settings::SUGGESTIONS)], "a phone has no sidebar and no pointer");
        assert_eq!(BLOCK_DANGEROUS.key, "block_malware");
    }

    #[test]
    fn turning_the_shield_site_list_off_deletes_it() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u1", false).unwrap().id;
        store.count(p, store::Counter::HttpsUpgrades, 1, Some("a.test")).unwrap();
        assert!(choice(prefs::SHIELD_SITES).unwrap().set(&store, false));
        assert!(store.shield_sites(p, 5).unwrap().is_empty());
        assert!(!prefs::SHIELD_SITES.on(&store));
    }
}

// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use rusqlite::{OptionalExtension, params};
use sync::{Bookmark, Folder, Meta, Setting, Snapshot, Space, Tab, TabKind};

use crate::db::{Result, Store};
use crate::models::Id;

const SHIELD_LEVEL: &str = "shield_level";
const SITE_OVERRIDE: &str = "site_override:";

fn clip(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut end = max;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

fn meta(updated_at: i64, device: &str) -> Meta {
    Meta { updated_at, device: device.to_owned(), deleted: false }
}

fn gone(updated_at: i64, device: &str) -> Meta {
    Meta { updated_at, device: device.to_owned(), deleted: true }
}

/// What to do with one remote item, given this device's row and tombstone for its key.
enum Act {
    Skip,
    Insert,
    Update(Id),
    Delete(Id),
    Bury,
}

fn act(remote: &Meta, row: Option<(Id, i64)>, buried: Option<i64>, own: &str) -> Act {
    let wins = |at: i64| (remote.updated_at, remote.device.as_str()) > (at, own);
    match (remote.deleted, row) {
        (true, Some((id, at))) if wins(at) => Act::Delete(id),
        (true, None) if buried.is_none_or(|at| remote.updated_at > at) => Act::Bury,
        (false, Some((id, at))) if wins(at) => Act::Update(id),
        (false, None) if buried.is_none_or(wins) => Act::Insert,
        _ => Act::Skip,
    }
}

impl Store {
    fn sync_rows(&self, sql: &str, profile_id: Id) -> Result<HashMap<String, (Id, i64)>> {
        let mut stmt = self.conn().prepare(sql)?;
        let rows = stmt.query_map([profile_id], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn tombstones(&self, profile_id: Id, kind: &str) -> Result<HashMap<String, i64>> {
        let mut stmt = self.conn().prepare("SELECT key, deleted_at FROM sync_tombstones WHERE profile_id = ?1 AND kind = ?2")?;
        let rows = stmt.query_map(params![profile_id, kind], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether `parent` is `item` or lies inside it, so making it the parent would close a loop.
    fn inside(&self, table: &str, item: Id, parent: Option<Id>) -> Result<bool> {
        let Some(parent) = parent else { return Ok(false) };
        let sql = format!(
            "WITH RECURSIVE up(id) AS (SELECT ?1 UNION SELECT t.parent_id FROM {table} t JOIN up ON t.id = up.id WHERE t.parent_id IS NOT NULL)
             SELECT EXISTS (SELECT 1 FROM up WHERE id = ?2)"
        );
        Ok(self.conn().query_row(&sql, params![parent, item], |r| r.get(0))?)
    }

    fn bury(&self, profile_id: Id, kind: &str, key: &str, at: i64) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO sync_tombstones (profile_id, kind, key, deleted_at) VALUES (?1, ?2, ?3, ?4)",
            params![profile_id, kind, key, at],
        )?;
        Ok(())
    }

    fn unbury(&self, profile_id: Id, kind: &str, key: &str) -> Result<()> {
        self.conn().execute("DELETE FROM sync_tombstones WHERE profile_id = ?1 AND kind = ?2 AND key = ?3", params![profile_id, kind, key])?;
        Ok(())
    }

    /// The profile's synced state with `device` as its writer: spaces other than temporary ones,
    /// their folders, pinned tabs and tiles but for live folder items, bookmarks, the Shield level
    /// and per-site levels, plus tombstones for deleted items. `seq` is left at 0 for the caller.
    pub fn sync_snapshot(&self, profile_id: Id, device: &str) -> Result<Snapshot> {
        let text = |s: String| clip(s, sync::MAX_TEXT_LEN);
        let conn = self.conn();
        let mut out = Snapshot { device: device.to_owned(), ..Snapshot::default() };

        let mut stmt = conn.prepare("SELECT sync_id, name, icon, color, position, updated_at FROM spaces WHERE profile_id = ?1 AND temporary = 0")?;
        out.spaces = stmt
            .query_map([profile_id], |r| {
                Ok(Space {
                    id: r.get(0)?,
                    name: text(r.get(1)?),
                    icon: clip(r.get(2)?, sync::MAX_ICON_LEN),
                    color: clip(r.get(3)?, sync::MAX_ICON_LEN),
                    position: r.get(4)?,
                    meta: meta(r.get(5)?, device),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        let mut stmt = conn.prepare(
            "SELECT f.sync_id, s.sync_id, p.sync_id, f.name, f.position, f.updated_at, CASE WHEN length(f.live_source) <= ?2 THEN f.live_source ELSE '' END
             FROM folders f JOIN spaces s ON s.id = f.space_id LEFT JOIN folders p ON p.id = f.parent_id
             WHERE s.profile_id = ?1 AND s.temporary = 0",
        )?;
        out.folders = stmt
            .query_map(params![profile_id, sync::MAX_URL_LEN as i64], |r| {
                Ok(Folder {
                    id: r.get(0)?,
                    space: r.get(1)?,
                    parent: r.get(2)?,
                    name: text(r.get(3)?),
                    live_source: r.get(6)?,
                    position: r.get(4)?,
                    meta: meta(r.get(5)?, device),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        let mut stmt = conn.prepare(
            "SELECT t.sync_id, s.sync_id, f.sync_id, t.kind, COALESCE(t.pinned_url, t.url),
                    CASE WHEN t.custom_title != '' THEN t.custom_title ELSE t.title END, t.position, t.updated_at
             FROM tabs t JOIN spaces s ON s.id = t.space_id LEFT JOIN folders f ON f.id = t.folder_id
             WHERE s.profile_id = ?1 AND s.temporary = 0 AND t.kind != 'ephemeral' AND length(COALESCE(t.pinned_url, t.url)) <= ?2
                 AND NOT EXISTS (SELECT 1 FROM live_items l WHERE l.tab_id = t.id AND l.folder_id IS t.folder_id)",
        )?;
        out.tabs = stmt
            .query_map(params![profile_id, sync::MAX_URL_LEN as i64], |r| {
                let kind: String = r.get(3)?;
                Ok(Tab {
                    id: r.get(0)?,
                    space: r.get(1)?,
                    folder: r.get(2)?,
                    kind: if kind == "tile" { TabKind::Tile } else { TabKind::Pinned },
                    url: r.get(4)?,
                    title: text(r.get(5)?),
                    position: r.get(6)?,
                    meta: meta(r.get(7)?, device),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        let mut stmt = conn.prepare(
            "SELECT b.sync_id, p.sync_id, b.url, b.title, b.position, b.updated_at FROM bookmarks b LEFT JOIN bookmarks p ON p.id = b.parent_id
             WHERE b.profile_id = ?1 AND length(COALESCE(b.url, '')) <= ?2",
        )?;
        out.bookmarks = stmt
            .query_map(params![profile_id, sync::MAX_URL_LEN as i64], |r| {
                Ok(Bookmark { id: r.get(0)?, parent: r.get(1)?, url: r.get(2)?, title: text(r.get(3)?), position: r.get(4)?, meta: meta(r.get(5)?, device) })
            })?
            .collect::<rusqlite::Result<_>>()?;

        let (level, at): (String, i64) =
            conn.query_row("SELECT shield_level, shield_updated_at FROM profiles WHERE id = ?1", [profile_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        out.settings.push(Setting { key: SHIELD_LEVEL.into(), value: level, meta: meta(at, device) });
        let mut stmt = conn.prepare("SELECT host, shield_level, updated_at FROM site_overrides WHERE profile_id = ?1")?;
        let overrides = stmt.query_map([profile_id], |r| {
            Ok(Setting { key: format!("{SITE_OVERRIDE}{}", r.get::<_, String>(0)?), value: r.get(1)?, meta: meta(r.get(2)?, device) })
        })?;
        for setting in overrides {
            out.settings.push(setting?);
        }

        // Newest first, and only as many as a peer accepts, so the snapshot still fits.
        let mut stmt = conn.prepare("SELECT kind, key, deleted_at FROM sync_tombstones WHERE profile_id = ?1 ORDER BY deleted_at DESC")?;
        let tombstones = stmt.query_map([profile_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?;
        for row in tombstones {
            let (kind, key, at) = row?;
            let meta = gone(at, device);
            match kind.as_str() {
                "space" if out.spaces.len() < sync::MAX_SPACES && !out.spaces.iter().any(|s| s.id == key) => {
                    out.spaces.push(Space { id: key, name: String::new(), icon: String::new(), color: String::new(), position: 0, meta })
                }
                "folder" if out.folders.len() < sync::MAX_FOLDERS && !out.folders.iter().any(|f| f.id == key) => {
                    out.folders.push(Folder { space: key.clone(), id: key, parent: None, name: String::new(), live_source: String::new(), position: 0, meta })
                }
                "tab" if out.tabs.len() < sync::MAX_TABS && !out.tabs.iter().any(|t| t.id == key) => out.tabs.push(Tab {
                    space: key.clone(),
                    id: key,
                    folder: None,
                    kind: TabKind::Pinned,
                    url: String::new(),
                    title: String::new(),
                    position: 0,
                    meta,
                }),
                "bookmark" if out.bookmarks.len() < sync::MAX_BOOKMARKS && !out.bookmarks.iter().any(|b| b.id == key) => {
                    out.bookmarks.push(Bookmark { id: key, parent: None, url: None, title: String::new(), position: 0, meta })
                }
                "site_override" if out.settings.len() < sync::MAX_SETTINGS => {
                    let key = format!("{SITE_OVERRIDE}{key}");
                    if !out.settings.iter().any(|s| s.key == key) {
                        out.settings.push(Setting { key, value: String::new(), meta });
                    }
                }
                _ => {}
            }
        }
        out.spaces.sort();
        out.folders.sort();
        out.tabs.sort();
        out.bookmarks.sort();
        out.settings.sort();
        Ok(out)
    }

    /// Writes every item of `merged`, a validated snapshot, that is newer than this device's copy,
    /// with its own timestamp, in one transaction. Items whose space or parent is missing here are
    /// left out until it arrives. Returns whether anything changed.
    pub fn sync_apply(&self, profile_id: Id, device: &str, merged: &Snapshot) -> Result<bool> {
        self.batch(|s| {
            let before = s.conn().total_changes();
            s.apply_spaces(profile_id, device, &merged.spaces)?;
            s.apply_folders(profile_id, device, &merged.folders)?;
            s.apply_tabs(profile_id, device, &merged.tabs)?;
            s.apply_bookmarks(profile_id, device, &merged.bookmarks)?;
            s.apply_settings(profile_id, device, &merged.settings)?;
            Ok(s.conn().total_changes() != before)
        })
    }

    fn apply_spaces(&self, profile_id: Id, device: &str, spaces: &[Space]) -> Result<()> {
        let rows = self.sync_rows("SELECT sync_id, id, updated_at FROM spaces WHERE profile_id = ?1 AND temporary = 0", profile_id)?;
        let buried = self.tombstones(profile_id, "space")?;
        for item in spaces {
            let m = &item.meta;
            match act(m, rows.get(&item.id).copied(), buried.get(&item.id).copied(), device) {
                Act::Skip => {}
                Act::Insert => {
                    self.conn().execute(
                        "INSERT OR IGNORE INTO spaces (profile_id, name, icon, color, position, sync_id, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![profile_id, item.name, item.icon, item.color, item.position, item.id, m.updated_at],
                    )?;
                    self.unbury(profile_id, "space", &item.id)?;
                }
                Act::Update(id) => {
                    self.conn().execute(
                        "UPDATE spaces SET name = ?2, icon = ?3, color = ?4, position = ?5, updated_at = ?6
                         WHERE id = ?1 AND (name IS NOT ?2 OR icon IS NOT ?3 OR color IS NOT ?4 OR position IS NOT ?5)",
                        params![id, item.name, item.icon, item.color, item.position, m.updated_at],
                    )?;
                }
                Act::Delete(id) => {
                    self.conn().execute("DELETE FROM spaces WHERE id = ?1", [id])?;
                    self.bury(profile_id, "space", &item.id, m.updated_at)?;
                }
                Act::Bury => self.bury(profile_id, "space", &item.id, m.updated_at)?,
            }
        }
        Ok(())
    }

    fn apply_folders(&self, profile_id: Id, device: &str, folders: &[Folder]) -> Result<()> {
        let spaces = self.sync_rows("SELECT sync_id, id, 0 FROM spaces WHERE profile_id = ?1 AND temporary = 0", profile_id)?;
        let buried = self.tombstones(profile_id, "folder")?;
        let mut pending: Vec<&Folder> = folders.iter().collect();
        loop {
            let rows = self.sync_rows(
                "SELECT f.sync_id, f.id, f.updated_at FROM folders f JOIN spaces s ON s.id = f.space_id WHERE s.profile_id = ?1 AND s.temporary = 0",
                profile_id,
            )?;
            let before = pending.len();
            let mut waiting = Vec::new();
            for item in pending {
                let m = &item.meta;
                let space = spaces.get(&item.space).map(|s| s.0);
                let parent = match &item.parent {
                    Some(p) => match rows.get(p) {
                        Some(row) => Some(row.0),
                        None if !m.deleted => {
                            waiting.push(item);
                            continue;
                        }
                        None => None,
                    },
                    None => None,
                };
                match (act(m, rows.get(&item.id).copied(), buried.get(&item.id).copied(), device), space) {
                    (Act::Insert, Some(space)) => {
                        self.conn().execute(
                            "INSERT OR IGNORE INTO folders (space_id, parent_id, name, position, sync_id, updated_at, live_source) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                            params![space, parent, item.name, item.position, item.id, m.updated_at, item.live_source],
                        )?;
                        self.unbury(profile_id, "folder", &item.id)?;
                    }
                    (Act::Update(id), Some(space)) => {
                        let parent = if self.inside("folders", id, parent)? { None } else { parent };
                        // The other device keeps its own items as plain tabs, which reach this one by sync.
                        self.conn().execute(
                            "DELETE FROM tabs WHERE folder_id = ?1 AND id IN (SELECT tab_id FROM live_items WHERE folder_id = ?1)
                             AND (SELECT live_source FROM folders WHERE id = ?1) IS NOT ?2",
                            params![id, item.live_source],
                        )?;
                        self.conn().execute(
                            "UPDATE folders SET space_id = ?2, parent_id = ?3, name = ?4, position = ?5, updated_at = ?6, live_source = ?7
                             WHERE id = ?1 AND (space_id IS NOT ?2 OR parent_id IS NOT ?3 OR name IS NOT ?4 OR position IS NOT ?5 OR live_source IS NOT ?7)",
                            params![id, space, parent, item.name, item.position, m.updated_at, item.live_source],
                        )?;
                    }
                    (Act::Delete(id), _) => {
                        self.conn().execute("DELETE FROM folders WHERE id = ?1", [id])?;
                        self.bury(profile_id, "folder", &item.id, m.updated_at)?;
                    }
                    (Act::Bury, _) => self.bury(profile_id, "folder", &item.id, m.updated_at)?,
                    _ => {}
                }
            }
            if waiting.is_empty() || waiting.len() == before {
                return Ok(());
            }
            pending = waiting;
        }
    }

    // A page title that differs from the winning copy's becomes the tab's own name, so titles that
    // pages set on each device settle instead of trading places.
    fn apply_tabs(&self, profile_id: Id, device: &str, tabs: &[Tab]) -> Result<()> {
        let spaces = self.sync_rows("SELECT sync_id, id, 0 FROM spaces WHERE profile_id = ?1 AND temporary = 0", profile_id)?;
        let folders = self
            .sync_rows("SELECT f.sync_id, f.id, 0 FROM folders f JOIN spaces s ON s.id = f.space_id WHERE s.profile_id = ?1 AND s.temporary = 0", profile_id)?;
        let rows = self.sync_rows(
            "SELECT t.sync_id, t.id, t.updated_at FROM tabs t JOIN spaces s ON s.id = t.space_id WHERE s.profile_id = ?1 AND s.temporary = 0",
            profile_id,
        )?;
        let buried = self.tombstones(profile_id, "tab")?;
        for item in tabs {
            let m = &item.meta;
            let space = spaces.get(&item.space).map(|s| s.0);
            let (kind, folder) = match item.kind {
                TabKind::Tile => ("tile", None),
                TabKind::Pinned => ("pinned", item.folder.as_ref().and_then(|f| folders.get(f)).map(|f| f.0)),
            };
            match (act(m, rows.get(&item.id).copied(), buried.get(&item.id).copied(), device), space) {
                (Act::Insert, Some(space)) => {
                    self.conn().execute(
                        "INSERT OR IGNORE INTO tabs (space_id, folder_id, kind, url, title, position, pinned_url, sync_id, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?4, ?7, ?8)",
                        params![space, folder, kind, item.url, item.title, item.position, item.id, m.updated_at],
                    )?;
                    self.unbury(profile_id, "tab", &item.id)?;
                }
                (Act::Update(id), Some(space)) => {
                    self.conn().execute(
                        "UPDATE tabs SET space_id = ?2, folder_id = ?3, kind = ?4, pinned_url = ?5, position = ?6, updated_at = ?8,
                             custom_title = CASE WHEN ?7 = title THEN custom_title ELSE ?7 END
                         WHERE id = ?1 AND (space_id IS NOT ?2 OR folder_id IS NOT ?3 OR kind IS NOT ?4 OR pinned_url IS NOT ?5 OR position IS NOT ?6
                             OR ?7 IS NOT (CASE WHEN custom_title != '' THEN custom_title ELSE title END))",
                        params![id, space, folder, kind, item.url, item.position, item.title, m.updated_at],
                    )?;
                }
                (Act::Delete(id), _) => {
                    self.conn().execute("DELETE FROM tabs WHERE id = ?1", [id])?;
                    self.bury(profile_id, "tab", &item.id, m.updated_at)?;
                }
                (Act::Bury, _) => self.bury(profile_id, "tab", &item.id, m.updated_at)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn apply_bookmarks(&self, profile_id: Id, device: &str, bookmarks: &[Bookmark]) -> Result<()> {
        let buried = self.tombstones(profile_id, "bookmark")?;
        let mut pending: Vec<&Bookmark> = bookmarks.iter().collect();
        loop {
            let rows = self.sync_rows("SELECT sync_id, id, updated_at FROM bookmarks WHERE profile_id = ?1", profile_id)?;
            let before = pending.len();
            let mut waiting = Vec::new();
            for item in pending {
                let m = &item.meta;
                let parent = match &item.parent {
                    Some(p) => match rows.get(p) {
                        Some(row) => Some(row.0),
                        None if !m.deleted => {
                            waiting.push(item);
                            continue;
                        }
                        None => None,
                    },
                    None => None,
                };
                match act(m, rows.get(&item.id).copied(), buried.get(&item.id).copied(), device) {
                    Act::Skip => {}
                    Act::Insert => {
                        self.conn().execute(
                            "INSERT OR IGNORE INTO bookmarks (profile_id, parent_id, url, title, position, created_at, sync_id, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6)",
                            params![profile_id, parent, item.url, item.title, item.position, m.updated_at, item.id],
                        )?;
                        self.unbury(profile_id, "bookmark", &item.id)?;
                    }
                    Act::Update(id) => {
                        let parent = if self.inside("bookmarks", id, parent)? { None } else { parent };
                        self.conn().execute(
                            "UPDATE bookmarks SET parent_id = ?2, url = ?3, title = ?4, position = ?5, updated_at = ?6
                             WHERE id = ?1 AND (parent_id IS NOT ?2 OR url IS NOT ?3 OR title IS NOT ?4 OR position IS NOT ?5)",
                            params![id, parent, item.url, item.title, item.position, m.updated_at],
                        )?;
                    }
                    Act::Delete(id) => {
                        self.conn().execute("DELETE FROM bookmarks WHERE id = ?1", [id])?;
                        self.bury(profile_id, "bookmark", &item.id, m.updated_at)?;
                    }
                    Act::Bury => self.bury(profile_id, "bookmark", &item.id, m.updated_at)?,
                }
            }
            if waiting.is_empty() || waiting.len() == before {
                return Ok(());
            }
            pending = waiting;
        }
    }

    fn apply_settings(&self, profile_id: Id, device: &str, settings: &[Setting]) -> Result<()> {
        let conn = self.conn();
        let rows = self.sync_rows("SELECT host, 0, updated_at FROM site_overrides WHERE profile_id = ?1", profile_id)?;
        let buried = self.tombstones(profile_id, "site_override")?;
        for item in settings {
            let m = &item.meta;
            if item.key == SHIELD_LEVEL {
                // Lockdown wipes the profile's website data, so only the user turns it on or off here.
                let local: Option<(i64, String)> = conn
                    .query_row("SELECT shield_updated_at, shield_level FROM profiles WHERE id = ?1", [profile_id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                let lockdown = |level: &str| level == "lockdown";
                if let (Some((at, level)), false) = (local, m.deleted)
                    && (m.updated_at, m.device.as_str()) > (at, device)
                    && lockdown(&level) == lockdown(&item.value)
                {
                    conn.execute(
                        "UPDATE profiles SET shield_level = ?2, shield_updated_at = ?3 WHERE id = ?1 AND shield_level IS NOT ?2",
                        params![profile_id, item.value, m.updated_at],
                    )?;
                    self.settings_changed();
                }
                continue;
            }
            let Some(host) = item.key.strip_prefix(SITE_OVERRIDE) else { continue };
            match act(m, rows.get(host).map(|r| (0, r.1)), buried.get(host).copied(), device) {
                Act::Skip => {}
                Act::Insert | Act::Update(_) => {
                    conn.execute(
                        "INSERT INTO site_overrides (profile_id, host, shield_level, updated_at) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT (profile_id, host) DO UPDATE SET shield_level = excluded.shield_level, updated_at = excluded.updated_at
                         WHERE shield_level IS NOT excluded.shield_level",
                        params![profile_id, host, item.value, m.updated_at],
                    )?;
                    self.unbury(profile_id, "site_override", host)?;
                }
                Act::Delete(_) => {
                    conn.execute("DELETE FROM site_overrides WHERE profile_id = ?1 AND host = ?2", params![profile_id, host])?;
                    self.bury(profile_id, "site_override", host, m.updated_at)?;
                }
                Act::Bury => self.bury(profile_id, "site_override", host, m.updated_at)?,
            }
        }
        Ok(())
    }

    /// Gives every profile but `profile_id` fresh sync ids and drops its tombstones: sync ids are
    /// unique across profiles, and a folder may hold another profile's ids from an earlier sync.
    pub fn sync_claim_ids(&self, profile_id: Id) -> Result<()> {
        self.batch(|s| {
            let others = "SELECT id FROM spaces WHERE profile_id != ?1";
            let fresh = "sync_id = lower(hex(randomblob(16)))";
            s.conn().execute(&format!("UPDATE spaces SET {fresh} WHERE profile_id != ?1"), [profile_id])?;
            s.conn().execute(&format!("UPDATE folders SET {fresh} WHERE space_id IN ({others})"), [profile_id])?;
            s.conn().execute(&format!("UPDATE tabs SET {fresh} WHERE space_id IN ({others})"), [profile_id])?;
            s.conn().execute(&format!("UPDATE bookmarks SET {fresh} WHERE profile_id != ?1"), [profile_id])?;
            s.conn().execute("DELETE FROM sync_tombstones WHERE profile_id != ?1", [profile_id])?;
            Ok(())
        })
    }

    /// Moves on when something sync carries changes, on any connection: the sum and count of the
    /// change times of the synced rows and tombstones, so any edit moves it even when a peer's
    /// clock ran ahead. Browsing (history, open tabs, favicons) leaves it alone.
    pub fn sync_revision(&self) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT
                 (SELECT COALESCE(SUM(updated_at), 0) + COUNT(*) FROM spaces WHERE temporary = 0)
               + (SELECT COALESCE(SUM(updated_at), 0) + COUNT(*) FROM folders)
               + (SELECT COALESCE(SUM(updated_at), 0) + COUNT(*) FROM tabs WHERE kind != 'ephemeral')
               + (SELECT COALESCE(SUM(updated_at), 0) + COUNT(*) FROM bookmarks)
               + (SELECT COALESCE(SUM(shield_updated_at), 0) + COUNT(*) FROM profiles)
               + (SELECT COALESCE(SUM(updated_at), 0) + COUNT(*) FROM site_overrides)
               + (SELECT COALESCE(SUM(deleted_at), 0) + COUNT(*) FROM sync_tombstones)",
            [],
            |r| r.get(0),
        )?)
    }

    /// Drops tombstones older than `before`, in milliseconds since the epoch.
    pub fn forget_sync_tombstones(&self, before: i64) -> Result<()> {
        self.conn().execute("DELETE FROM sync_tombstones WHERE deleted_at < ?1", [before])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::TabKind as StoreTabKind;
    use shield::ShieldLevel;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn store() -> (Store, Id) {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "uuid", false).unwrap();
        (store, profile.id)
    }

    fn without_device(mut s: Snapshot) -> Snapshot {
        s.device.clear();
        let strip = |m: &mut Meta| m.device.clear();
        s.spaces.iter_mut().for_each(|x| strip(&mut x.meta));
        s.folders.iter_mut().for_each(|x| strip(&mut x.meta));
        s.tabs.iter_mut().for_each(|x| strip(&mut x.meta));
        s.bookmarks.iter_mut().for_each(|x| strip(&mut x.meta));
        s.settings.iter_mut().for_each(|x| strip(&mut x.meta));
        s.spaces.sort();
        s.folders.sort();
        s.tabs.sort();
        s.bookmarks.sort();
        s.settings.sort();
        s
    }

    #[test]
    fn only_what_sync_carries_moves_its_revision() {
        let (s, p) = store();
        let space = s.create_space(p, "Work", "").unwrap();
        let wait = || std::thread::sleep(std::time::Duration::from_millis(2));
        let rev = || s.sync_revision().unwrap();
        wait();
        let seen = rev();
        let tab = s.create_tab(space.id, StoreTabKind::Ephemeral, None, "https://e.test/", "E").unwrap();
        s.update_tab_page(tab.id, "https://e.test/next", "Next").unwrap();
        s.add_history(p, "https://e.test/next", "Next", 1, false).unwrap();
        s.set_favicon(p, "e.test", b"png").unwrap();
        assert_eq!(rev(), seen, "browsing changes nothing sync carries");
        wait();
        let mark = s.add_bookmark(p, None, Some("https://b.test/"), "B", 1).unwrap();
        assert!(rev() > seen);
        let seen = rev();
        wait();
        s.delete_bookmark(mark.id).unwrap();
        assert!(rev() > seen, "a deletion moves it too");
        s.conn().execute("UPDATE spaces SET updated_at = 9999999999999 WHERE id = ?1", [space.id]).unwrap();
        let seen = rev();
        s.add_bookmark(p, None, Some("https://c.test/"), "C", 1).unwrap();
        assert_ne!(rev(), seen, "a row from a peer whose clock ran ahead does not hold it still");
    }

    #[test]
    fn writes_are_stamped_and_deletes_leave_tombstones() {
        let (s, p) = store();
        let space = s.create_space(p, "Work", "").unwrap();
        let folder = s.create_folder(space.id, None, "Docs").unwrap();
        let tab = s.create_tab(space.id, StoreTabKind::Pinned, Some(folder.id), "https://a.test/", "A").unwrap();
        s.create_tab(space.id, StoreTabKind::Ephemeral, None, "https://e.test/", "E").unwrap();
        let mark = s.add_bookmark(p, None, Some("https://b.test/"), "B", 1).unwrap();
        s.set_site_override(p, "a.test", Some(ShieldLevel::Strict)).unwrap();

        let snap = s.sync_snapshot(p, A).unwrap();
        assert_eq!((snap.spaces.len(), snap.folders.len(), snap.tabs.len(), snap.bookmarks.len(), snap.settings.len()), (1, 1, 1, 1, 2));
        assert!(snap.tabs[0].meta.updated_at > 0 && snap.tabs[0].id.len() == 32);
        assert_eq!(snap.tabs[0].folder.as_ref(), Some(&snap.folders[0].id));
        assert_eq!(snap.settings[0].meta.updated_at, 0, "an untouched Shield level loses to any chosen one");

        s.conn().execute("UPDATE spaces SET updated_at = 1", []).unwrap();
        s.conn().execute("UPDATE spaces SET name = 'Home'", []).unwrap();
        assert!(s.sync_snapshot(p, A).unwrap().spaces[0].meta.updated_at > 1);
        s.conn().execute("UPDATE spaces SET updated_at = 1", []).unwrap();
        s.conn().execute("UPDATE spaces SET name = 'Home'", []).unwrap();
        assert_eq!(s.sync_snapshot(p, A).unwrap().spaces[0].meta.updated_at, 1, "an unchanged value keeps its time");

        s.delete_tab(tab.id).unwrap();
        s.delete_bookmark(mark.id).unwrap();
        s.set_site_override(p, "a.test", None).unwrap();
        let snap = s.sync_snapshot(p, A).unwrap();
        assert!(snap.tabs.iter().all(|t| t.meta.deleted) && snap.tabs.len() == 1);
        assert!(snap.bookmarks[0].meta.deleted);
        assert!(snap.settings.iter().any(|x| x.key == "site_override:a.test" && x.meta.deleted));
        assert_eq!(sync::validate(snap.clone()).map(|v| v.tabs.len()), Ok(1));

        s.forget_sync_tombstones(i64::MAX).unwrap();
        assert!(s.sync_snapshot(p, A).unwrap().tabs.is_empty());
    }

    #[test]
    fn live_items_stay_out_of_sync_and_their_source_travels() {
        let (a, pa) = store();
        let space = a.create_space(pa, "S", "").unwrap();
        let folder = a.create_folder(space.id, None, "Feed").unwrap();
        a.create_tab(space.id, StoreTabKind::Pinned, Some(folder.id), "https://own.test/", "Own").unwrap();
        a.set_live_source(folder.id, "https://feed.test/rss").unwrap();
        let items = |n: usize| (0..n).map(|i| (format!("https://feed.test/{i}"), format!("Item {i}"))).collect::<Vec<_>>();
        a.replace_live_items(folder.id, &items(3)).unwrap();
        a.replace_live_items(folder.id, &items(1)).unwrap();
        let snap = a.sync_snapshot(pa, A).unwrap();
        let urls: Vec<_> = snap.tabs.iter().map(|t| t.url.as_str()).collect();
        assert_eq!(urls, ["https://own.test/"], "no live item and no tombstone for a dropped one");
        assert_eq!(snap.folders[0].live_source, "https://feed.test/rss");

        let (b, pb) = store();
        b.sync_apply(pb, B, &snap).unwrap();
        let b_space = b.spaces(pb).unwrap()[0].id;
        let b_folder = b.folders(b_space).unwrap()[0].id;
        assert_eq!(b.live_sources(b.tabs(b_space).unwrap()[0].id).unwrap(), [(b_folder, "https://feed.test/rss".to_owned())]);
        b.replace_live_items(b_folder, &items(2)).unwrap();
        assert_eq!(b.tabs(b_space).unwrap().len(), 3);

        a.set_live_source(folder.id, "").unwrap();
        let stopped = a.sync_snapshot(pa, A).unwrap();
        assert_eq!(stopped.tabs.len(), 2, "a stopped folder's items sync as plain tabs");
        b.sync_apply(pb, B, &stopped).unwrap();
        let mut urls: Vec<_> = b.tabs(b_space).unwrap().into_iter().filter_map(|t| t.pinned_url).collect();
        urls.sort();
        assert_eq!(urls, ["https://feed.test/0", "https://own.test/"], "this device's items give way to the other's");
        assert!(b.live_sources(b.tabs(b_space).unwrap()[0].id).unwrap().is_empty());
    }

    #[test]
    fn deleting_a_live_folder_buries_only_what_synced_and_a_moved_item_syncs() {
        let (s, p) = store();
        let space = s.create_space(p, "S", "").unwrap();
        let parent = s.create_folder(space.id, None, "Parent").unwrap();
        let folder = s.create_folder(space.id, Some(parent.id), "Feed").unwrap();
        s.create_tab(space.id, StoreTabKind::Pinned, Some(folder.id), "https://own.test/", "Own").unwrap();
        s.set_live_source(folder.id, "https://feed.test/rss").unwrap();
        s.replace_live_items(folder.id, &[("https://feed.test/1".into(), "1".into()), ("https://feed.test/2".into(), "2".into())]).unwrap();
        let moved = s.tabs(space.id).unwrap().into_iter().find(|t| t.url == "https://feed.test/2").unwrap();
        s.move_tab(moved.id, StoreTabKind::Pinned, None, 0).unwrap();
        let urls: Vec<_> = s.sync_snapshot(p, A).unwrap().tabs.into_iter().map(|t| t.url).collect();
        assert_eq!(urls.len(), 2, "the moved item is no longer live: {urls:?}");
        s.delete_folder(parent.id).unwrap();
        let tabs = s.sync_snapshot(p, A).unwrap().tabs;
        assert_eq!(tabs.iter().filter(|t| t.meta.deleted).count(), 1, "only the user's own tab leaves a tombstone");
    }

    #[test]
    fn tombstones_never_overfill_a_snapshot() {
        let (s, p) = store();
        let space = s.create_space(p, "S", "").unwrap();
        s.create_tab(space.id, StoreTabKind::Pinned, None, "https://a.test/", "A").unwrap();
        s.conn()
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?2)
                 INSERT INTO sync_tombstones SELECT ?1, 'tab', printf('%032x', i), i FROM n",
                params![p, sync::MAX_TABS as i64],
            )
            .unwrap();
        let snap = s.sync_snapshot(p, A).unwrap();
        assert_eq!(snap.tabs.len(), sync::MAX_TABS);
        assert!(snap.tabs.iter().any(|t| !t.meta.deleted));
        assert!(!snap.tabs.iter().any(|t| t.meta.updated_at == 1), "the oldest tombstone is left out");
        assert!(sync::validate(snap).is_ok());
    }

    #[test]
    fn temporary_spaces_and_profiles_leave_no_tombstones() {
        let (s, p) = store();
        let temp = s.create_temporary_space(p, "T", None).unwrap();
        s.create_tab(temp.id, StoreTabKind::Pinned, None, "https://a.test/", "A").unwrap();
        s.delete_space(temp.id).unwrap();
        assert!(s.sync_snapshot(p, A).unwrap().spaces.is_empty());
        let space = s.create_space(p, "S", "").unwrap();
        s.create_tab(space.id, StoreTabKind::Pinned, None, "https://a.test/", "A").unwrap();
        s.add_bookmark(p, None, Some("https://b.test/"), "B", 1).unwrap();
        s.delete_profile(p).unwrap();
        let left: i64 = s.conn().query_row("SELECT COUNT(*) FROM sync_tombstones", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn crossed_moves_never_close_a_loop() {
        let (s, p) = store();
        let space = s.create_space(p, "S", "").unwrap();
        let a = s.create_folder(space.id, None, "A").unwrap();
        let b = s.create_folder(space.id, Some(a.id), "B").unwrap();
        let x = s.add_bookmark(p, None, None, "X", 1).unwrap();
        let y = s.add_bookmark(p, Some(x.id), None, "Y", 1).unwrap();
        let mut snap = s.sync_snapshot(p, B).unwrap();
        let id_of = |name: &str, snap: &Snapshot| snap.folders.iter().find(|f| f.name == name).map(|f| f.id.clone());
        let (fa, fb) = (id_of("A", &snap).unwrap(), id_of("B", &snap).unwrap());
        let bx = snap.bookmarks.iter().find(|m| m.title == "X").unwrap().id.clone();
        let by = snap.bookmarks.iter().find(|m| m.title == "Y").unwrap().id.clone();
        for f in &mut snap.folders {
            if f.id == fa {
                f.parent = Some(fb.clone());
                f.meta.updated_at = i64::MAX / 2;
            }
        }
        for m in &mut snap.bookmarks {
            if m.id == bx {
                m.parent = Some(by.clone());
                m.meta.updated_at = i64::MAX / 2;
            }
        }
        s.sync_apply(p, A, &snap).unwrap();
        assert_eq!(s.folders(space.id).unwrap().into_iter().find(|f| f.id == a.id).unwrap().parent_id, None);
        assert_eq!(s.folders(space.id).unwrap().into_iter().find(|f| f.id == b.id).unwrap().parent_id, Some(a.id));
        assert_eq!(s.bookmarks(p).unwrap().into_iter().find(|m| m.id == x.id).unwrap().parent_id, None);
        assert_eq!(s.bookmarks(p).unwrap().into_iter().find(|m| m.id == y.id).unwrap().parent_id, Some(x.id));
    }

    #[test]
    fn an_id_another_profile_holds_is_skipped_and_lockdown_is_never_synced() {
        let (s, p) = store();
        let other = s.create_profile("O", "uuid-2", false).unwrap().id;
        s.create_space(other, "Theirs", "").unwrap();
        let mut snap = s.sync_snapshot(other, B).unwrap();
        snap.settings.retain(|x| x.key != SHIELD_LEVEL);
        assert!(s.sync_apply(p, A, &snap).is_ok());
        assert!(s.spaces(p).unwrap().is_empty());

        let level = |value: &str, at: i64| Snapshot {
            settings: vec![Setting { key: SHIELD_LEVEL.into(), value: value.into(), meta: Meta { updated_at: at, device: B.into(), deleted: false } }],
            ..Snapshot::default()
        };
        s.sync_apply(p, A, &level("lockdown", 5)).unwrap();
        assert_eq!(s.profile(p).unwrap().shield_level, ShieldLevel::Standard);
        s.sync_apply(p, A, &level("strict", 6)).unwrap();
        assert_eq!(s.profile(p).unwrap().shield_level, ShieldLevel::Strict);
        s.set_profile_shield_level(p, ShieldLevel::Lockdown).unwrap();
        s.sync_apply(p, A, &level("standard", i64::MAX / 2)).unwrap();
        assert_eq!(s.profile(p).unwrap().shield_level, ShieldLevel::Lockdown);
    }

    #[test]
    fn apply_converges_and_respects_newer_local_edits() {
        let (a, pa) = store();
        let (b, pb) = store();
        let space = a.create_space(pa, "Work", "").unwrap();
        let folder = a.create_folder(space.id, None, "Docs").unwrap();
        let sub = a.create_folder(space.id, Some(folder.id), "Sub").unwrap();
        a.create_tab(space.id, StoreTabKind::Pinned, Some(sub.id), "https://a.test/", "A").unwrap();
        a.create_tab(space.id, StoreTabKind::Tile, None, "https://t.test/", "T").unwrap();
        let dir = a.add_bookmark(pa, None, None, "Dir", 1).unwrap();
        a.add_bookmark(pa, Some(dir.id), Some("https://b.test/"), "B", 1).unwrap();
        a.set_site_override(pa, "a.test", Some(ShieldLevel::Lockdown)).unwrap();
        a.set_profile_shield_level(pa, ShieldLevel::Strict).unwrap();

        let from_a = a.sync_snapshot(pa, A).unwrap();
        let mut reversed = from_a.clone();
        reversed.folders.reverse();
        reversed.bookmarks.reverse();
        assert!(b.sync_apply(pb, B, &reversed).unwrap());
        assert_eq!(without_device(b.sync_snapshot(pb, B).unwrap()), without_device(from_a.clone()));
        assert!(!b.sync_apply(pb, B, &from_a).unwrap(), "applying twice changes nothing");
        assert_eq!(b.profile(pb).unwrap().shield_level, ShieldLevel::Strict);

        let b_space = b.spaces(pb).unwrap()[0].id;
        b.conn().execute("UPDATE spaces SET name = 'Mine', updated_at = ?1 WHERE id = ?2", params![i64::MAX / 2, b_space]).unwrap();
        b.sync_apply(pb, B, &from_a).unwrap();
        assert_eq!(b.spaces(pb).unwrap()[0].name, "Mine");

        a.delete_space(space.id).unwrap();
        let deleted = a.sync_snapshot(pa, A).unwrap();
        b.conn().execute("UPDATE spaces SET updated_at = 1", []).unwrap();
        b.sync_apply(pb, B, &deleted).unwrap();
        assert!(b.spaces(pb).unwrap().is_empty());
        assert!(!b.sync_apply(pb, B, &from_a).unwrap(), "a tombstone keeps an older copy out");
    }
}
